use crate::models::{Platform, PlatformConfig};
use crate::resolver::{build_ytdlp_common_network_args, build_ytdlp_format_spec, ResolvedStream};
use crate::tools::{apply_no_window_tokio, resolve_ffprobe_path_from_ffmpeg};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub const SESSION_META_FILENAME: &str = "session_meta.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecoveryMeta {
    pub session_id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub platform: Platform,
    pub streamer_slug: String,
    pub part_number: u32,
    pub started_at: String,
    pub resolved_resolution: Option<String>,
}

/// Atomically persists session metadata inside `session_dir` so interrupted sessions
/// can be accurately recovered and exported to MP4 on next startup.
pub async fn write_session_meta(
    session_dir: &Path,
    meta: &SessionRecoveryMeta,
) -> Result<(), String> {
    tokio::fs::create_dir_all(session_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục phiên tạm: {}", e))?;

    let final_path = session_dir.join(SESSION_META_FILENAME);
    let tmp_path = session_dir.join("session_meta.json.tmp");
    let json = serde_json::to_string_pretty(meta)
        .map_err(|e| format!("Không serialize được metadata phiên: {}", e))?;

    tokio::fs::write(&tmp_path, json.as_bytes())
        .await
        .map_err(|e| format!("Không ghi được metadata phiên tạm: {}", e))?;
    rename_with_windows_retry(&tmp_path, &final_path)
        .await
        .map_err(|e| format!("Không lưu được metadata phiên: {}", e))?;

    Ok(())
}

/// Reads persisted session metadata from `session_dir`, if present and valid.
pub fn read_session_meta(session_dir: &Path) -> Option<SessionRecoveryMeta> {
    let raw = std::fs::read_to_string(session_dir.join(SESSION_META_FILENAME)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Returns non-empty `seg_XXXXX.ts` segments sorted by ascending segment number.
pub fn collect_non_empty_segments(session_dir: &Path) -> Vec<(u32, PathBuf, u64)> {
    let Ok(entries) = std::fs::read_dir(session_dir) else {
        return Vec::new();
    };
    let mut segments: Vec<(u32, PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if let Some(num_str) = name_str
            .strip_prefix("seg_")
            .and_then(|s| s.strip_suffix(".ts"))
        {
            if let Ok(num) = num_str.parse::<u32>() {
                if let Ok(meta) = entry.metadata() {
                    let len = meta.len();
                    if meta.is_file() && len > 0 {
                        segments.push((num, entry.path(), len));
                    }
                }
            }
        }
    }
    segments.sort_by_key(|(num, _, _)| *num);
    segments
}

/// Infers earliest and latest segment timestamps for legacy sessions lacking `session_meta.json`.
pub fn infer_session_time_bounds(session_dir: &Path) -> (DateTime<Utc>, DateTime<Utc>) {
    let mut earliest: Option<DateTime<Utc>> = None;
    let mut latest: Option<DateTime<Utc>> = None;

    for (_, path, _) in collect_non_empty_segments(session_dir) {
        if let Ok(meta) = std::fs::metadata(&path) {
            if let Ok(dt) = meta.created().or_else(|_| meta.modified()) {
                let utc = DateTime::<Utc>::from(dt);
                earliest = Some(match earliest {
                    Some(e) => e.min(utc),
                    None => utc,
                });
            }
            if let Ok(dt) = meta.modified().or_else(|_| meta.created()) {
                let utc = DateTime::<Utc>::from(dt);
                latest = Some(match latest {
                    Some(l) => l.max(utc),
                    None => utc,
                });
            }
        }
    }

    if earliest.is_none() || latest.is_none() {
        if let Ok(meta) = std::fs::metadata(session_dir) {
            if let Ok(dt) = meta.modified().or_else(|_| meta.created()) {
                let utc = DateTime::<Utc>::from(dt);
                earliest.get_or_insert(utc);
                latest.get_or_insert(utc);
            }
        }
    }

    let now = Utc::now();
    (earliest.unwrap_or(now), latest.unwrap_or(now))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingTransport {
    HlsRelay,
    DirectFfmpeg,
    YtDlpPipe,
}

pub struct ActiveSession {
    #[allow(dead_code)]
    pub session_id: String,
    #[allow(dead_code)]
    pub channel_id: String,
    pub session_dir: PathBuf,
    pub part_number: u32,
    pub part_committed: bool,
    pub started_at: DateTime<Utc>,
    pub resolved_resolution: Option<String>,
    pub transport: RecordingTransport,
    pub stream_cache: ResolvedStream,
    pub child: Option<tokio::process::Child>,
    pub feeder_child: Option<tokio::process::Child>,
    pub stdin: Option<tokio::process::ChildStdin>,
    pub recent_stderr: Arc<StdMutex<Vec<String>>>,
    pub feeder_stderr: Arc<StdMutex<Vec<String>>>,
    pub relay_tokens: Vec<String>,
    pub stop_requested_by_user: bool,
    pub grace_deadline: Option<DateTime<Utc>>,
    pub grace_reason: Option<String>,
    pub consecutive_zero_byte_exits: u32,
    pub last_recorded_bytes: u64,
    pub last_progress_at: DateTime<Utc>,
    pub last_screenshot_attempt_at: Option<DateTime<Utc>>,
    pub last_screenshot_segment: Option<String>,
    pub last_relay_verify_at: Option<DateTime<Utc>>,
    pub offline_or_private_streak: u8,
}

fn pick_important_stderr_line(buf: &Arc<StdMutex<Vec<String>>>) -> Option<String> {
    let lines = buf.lock().ok()?;
    for line in lines.iter().rev() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("403 forbidden")
            || lower.contains("http error 403")
            || lower.contains("404 not found")
            || lower.contains("429")
            || lower.contains("error opening input")
            || lower.contains("server returned")
            || lower.contains("timed out")
            || lower.contains("connection refused")
            || lower.contains("connection reset")
            || lower.contains("getaddrinfo")
            || lower.contains("private show")
            || lower.contains("offline")
            || lower.contains("invalid data")
            || lower.contains("error:")
        {
            return Some(line.chars().take(150).collect());
        }
    }
    lines.last().map(|s| s.chars().take(150).collect())
}

#[allow(dead_code)]
pub fn summarize_ffmpeg_stderr(buf: &Arc<StdMutex<Vec<String>>>) -> Option<String> {
    pick_important_stderr_line(buf)
}

pub fn summarize_session_stderr(
    ffmpeg_buf: &Arc<StdMutex<Vec<String>>>,
    feeder_buf: &Arc<StdMutex<Vec<String>>>,
) -> Option<String> {
    let feeder_err = pick_important_stderr_line(feeder_buf);
    if let Some(ref f) = feeder_err {
        let lower = f.to_ascii_lowercase();
        if lower.contains("403")
            || lower.contains("429")
            || lower.contains("offline")
            || lower.contains("private")
            || lower.contains("getaddrinfo")
            || lower.contains("timed out")
            || lower.contains("connection")
        {
            return feeder_err;
        }
    }
    pick_important_stderr_line(ffmpeg_buf).or(feeder_err)
}

pub fn find_latest_segment(session_dir: &Path) -> Option<(String, PathBuf)> {
    let entries = std::fs::read_dir(session_dir).ok()?;
    let mut best: Option<(u32, String, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if let Some(num_str) = name_str
            .strip_prefix("seg_")
            .and_then(|s| s.strip_suffix(".ts"))
        {
            if let Ok(num) = num_str.parse::<u32>() {
                let replace = match &best {
                    Some((best_num, _, _)) => num > *best_num,
                    None => true,
                };
                if replace {
                    best = Some((num, name_str.to_string(), entry.path()));
                }
            }
        }
    }
    best.map(|(_, name, path)| (name, path))
}

pub async fn capture_latest_segment_snapshot(
    ffmpeg_path: &Path,
    session_dir: &Path,
    segment_path: &Path,
) -> Result<(), String> {
    if !segment_path.is_file() {
        return Err("Segment không tồn tại.".to_string());
    }

    let tmp_path = session_dir.join("live_snapshot.tmp.jpg");
    let final_path = session_dir.join("live_snapshot.jpg");

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(segment_path)
        .arg("-frames:v")
        .arg("1")
        .arg("-vf")
        .arg("scale='min(1280,iw)':-2")
        .arg("-q:v")
        .arg("4")
        .arg(&tmp_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let out = tokio::time::timeout(std::time::Duration::from_secs(12), cmd.output())
        .await
        .map_err(|_| "Quá thời gian chụp ảnh khung hình".to_string())?
        .map_err(|e| format!("Không chạy được FFmpeg chụp ảnh: {}", e))?;

    if !out.status.success() {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        let err_msg = String::from_utf8_lossy(&out.stderr);
        return Err(format!("FFmpeg chụp ảnh thất bại: {}", err_msg.trim()));
    }

    let valid_size = tokio::fs::metadata(&tmp_path)
        .await
        .map(|m| m.len() > 0)
        .unwrap_or(false);
    if !valid_size {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err("Ảnh chụp trống.".to_string());
    }

    rename_with_windows_retry(&tmp_path, &final_path)
        .await
        .map_err(|e| format!("Không lưu được ảnh chụp: {}", e))?;

    Ok(())
}

pub fn count_existing_segments(session_dir: &Path) -> u32 {
    let Ok(entries) = std::fs::read_dir(session_dir) else {
        return 0;
    };
    let mut max_plus_one: u32 = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if let Some(num_str) = name_str
            .strip_prefix("seg_")
            .and_then(|s| s.strip_suffix(".ts"))
        {
            if let Ok(num) = num_str.parse::<u32>() {
                if num + 1 > max_plus_one {
                    max_plus_one = num + 1;
                }
            }
        }
    }
    max_plus_one
}

pub fn get_session_metrics(session_dir: &Path) -> (u64, u64, u32) {
    let mut total_bytes: u64 = 0;
    let mut seg_count: u32 = 0;

    if let Ok(entries) = std::fs::read_dir(session_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("seg_") && name_str.ends_with(".ts") {
                seg_count += 1;
                if let Ok(meta) = entry.metadata() {
                    total_bytes += meta.len();
                }
            }
        }
    }

    // Estimate live duration from segment count (4s/segment) without opening `index.m3u8`
    // while FFmpeg is actively writing/renaming `index.m3u8.tmp -> index.m3u8` on Windows.
    let est_duration_secs = (seg_count as u64).saturating_mul(4);
    (total_bytes, est_duration_secs, seg_count)
}

/// Reads exact duration from `index.m3u8` `#EXTINF:` entries.
/// Only call this after FFmpeg recording processes for `session_dir` have stopped.
pub fn read_playlist_duration_secs(session_dir: &Path) -> u64 {
    let mut duration_secs_f64: f64 = 0.0;
    let playlist_path = session_dir.join("index.m3u8");
    if let Ok(content) = std::fs::read_to_string(&playlist_path) {
        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("#EXTINF:") {
                if let Some(dur_str) = rest.split(',').next() {
                    if let Ok(d) = dur_str.trim().parse::<f64>() {
                        duration_secs_f64 += d;
                    }
                }
            }
        }
    }
    duration_secs_f64.round().max(0.0) as u64
}

fn push_input_args(
    args: &mut Vec<String>,
    url: &str,
    headers: &std::collections::HashMap<String, String>,
    proxy_url: Option<&str>,
) {
    args.extend([
        "-fflags".to_string(),
        "+genpts+discardcorrupt".to_string(),
        "-err_detect".to_string(),
        "ignore_err".to_string(),
        "-analyzeduration".to_string(),
        "10000000".to_string(),
        "-probesize".to_string(),
        "10000000".to_string(),
    ]);

    let is_http = url.starts_with("http://") || url.starts_with("https://");
    if is_http {
        args.extend([
            "-reconnect".to_string(),
            "1".to_string(),
            "-reconnect_streamed".to_string(),
            "1".to_string(),
            "-reconnect_delay_max".to_string(),
            "5".to_string(),
            "-rw_timeout".to_string(),
            "25000000".to_string(),
        ]);
        if url.contains("/hls-relay/") {
            args.extend([
                "-allowed_extensions".to_string(),
                "ALL".to_string(),
                "-http_persistent".to_string(),
                "0".to_string(),
                "-max_reload".to_string(),
                "8".to_string(),
            ]);
        }

        if let Some(proxy) = proxy_url {
            let p = proxy.trim();
            if !p.is_empty() {
                args.push("-http_proxy".to_string());
                args.push(p.to_string());
            }
        }

        if !headers.is_empty() {
            let mut header_lines = String::new();
            for (k, v) in headers {
                let ck = k.replace(['\r', '\n'], "");
                let cv = v.replace(['\r', '\n'], "");
                if !ck.is_empty() {
                    header_lines.push_str(&format!("{}: {}\r\n", ck, cv));
                }
            }
            if !header_lines.is_empty() {
                args.push("-headers".to_string());
                args.push(header_lines);
            }
        }
    }

    args.push("-i".to_string());
    args.push(url.to_string());
}

fn push_hls_output_args(args: &mut Vec<String>, session_dir: &Path, next_segment_number: u32) {
    let hls_flags = if next_segment_number > 0 {
        "append_list+discont_start+omit_endlist+temp_file"
    } else {
        "append_list+omit_endlist+temp_file"
    };

    let seg_pattern = session_dir
        .join("seg_%05d.ts")
        .to_string_lossy()
        .to_string();
    let playlist_path = session_dir.join("index.m3u8").to_string_lossy().to_string();

    args.extend([
        "-c".to_string(),
        "copy".to_string(),
        "-max_muxing_queue_size".to_string(),
        "1024".to_string(),
        "-f".to_string(),
        "hls".to_string(),
        "-hls_time".to_string(),
        "4".to_string(),
        "-hls_list_size".to_string(),
        "0".to_string(),
        "-hls_flags".to_string(),
        hls_flags.to_string(),
        "-start_number".to_string(),
        next_segment_number.to_string(),
        "-hls_segment_filename".to_string(),
        seg_pattern,
        playlist_path,
    ]);
}

pub fn build_ffmpeg_hls_args(
    stream: &ResolvedStream,
    session_dir: &Path,
    next_segment_number: u32,
    proxy_url: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-nostats".to_string(),
    ];

    push_input_args(&mut args, &stream.stream_url, &stream.http_headers, proxy_url);

    if let Some(ref audio_url) = stream.audio_url {
        push_input_args(&mut args, audio_url, &stream.audio_headers, proxy_url);
        args.extend([
            "-map".to_string(),
            "0:v:0".to_string(),
            "-map".to_string(),
            "1:a:0?".to_string(),
        ]);
    }

    push_hls_output_args(&mut args, session_dir, next_segment_number);
    args
}

pub fn build_ffmpeg_pipe_hls_args(session_dir: &Path, next_segment_number: u32) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-nostats".to_string(),
        "-fflags".to_string(),
        "+genpts+discardcorrupt".to_string(),
        "-err_detect".to_string(),
        "ignore_err".to_string(),
        "-analyzeduration".to_string(),
        "10000000".to_string(),
        "-probesize".to_string(),
        "10000000".to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
    ];
    push_hls_output_args(&mut args, session_dir, next_segment_number);
    args
}

fn spawn_stderr_collector(
    stderr: Option<tokio::process::ChildStderr>,
    label: &'static str,
) -> Arc<StdMutex<Vec<String>>> {
    let recent: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));
    if let Some(err_stream) = stderr {
        let buf = Arc::clone(&recent);
        tokio::spawn(async move {
            let mut reader = BufReader::new(err_stream).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let lower = trimmed.to_ascii_lowercase();
                if lower.contains("403")
                    || lower.contains("429")
                    || lower.contains("error")
                    || lower.contains("timed out")
                    || lower.contains("failed")
                {
                    crate::logger::warn(&format!("[{}] {}", label, trimmed));
                }
                if let Ok(mut guard) = buf.lock() {
                    if guard.len() >= 12 {
                        guard.remove(0);
                    }
                    guard.push(trimmed.to_string());
                }
            }
        });
    }
    recent
}

pub async fn start_or_resume_ffmpeg_monitored(
    ffmpeg_path: &Path,
    session_dir: &Path,
    stream: &ResolvedStream,
    proxy_url: Option<&str>,
) -> Result<
    (
        tokio::process::Child,
        Option<tokio::process::ChildStdin>,
        Arc<StdMutex<Vec<String>>>,
    ),
    String,
> {
    let check_input_arg = |u: &str| -> Result<(), String> {
        let t = u.trim();
        if t.is_empty() || t.starts_with('-') || t.contains(['\0', '\r', '\n']) {
            return Err("URL luồng chứa ký tự không hợp lệ.".to_string());
        }
        #[cfg(not(test))]
        crate::security::validate_stream_url_arg(t)?;
        Ok(())
    };
    check_input_arg(&stream.stream_url)?;
    if let Some(ref audio) = stream.audio_url {
        check_input_arg(audio)?;
    }

    tokio::fs::create_dir_all(session_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục phiên tạm: {}", e))?;

    let next_seg = count_existing_segments(session_dir);
    let args = build_ffmpeg_hls_args(stream, session_dir, next_seg, proxy_url);

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không khởi chạy được FFmpeg: {}", e))?;
    let stdin = child.stdin.take();
    let recent_stderr = spawn_stderr_collector(child.stderr.take(), "ffmpeg-hls");

    Ok((child, stdin, recent_stderr))
}

#[allow(clippy::too_many_arguments)]
pub async fn start_or_resume_ytdlp_pipe_monitored(
    ytdlp_path: &Path,
    ffmpeg_path: &Path,
    session_dir: &Path,
    channel_url: &str,
    platform: Platform,
    max_height: u32,
    platform_cfg: Option<&PlatformConfig>,
    effective_proxy: Option<&str>,
    force_ipv4: bool,
    skip_browser_cookies: bool,
) -> Result<
    (
        tokio::process::Child,
        tokio::process::Child,
        Arc<StdMutex<Vec<String>>>,
        Arc<StdMutex<Vec<String>>>,
    ),
    String,
> {
    #[cfg(not(test))]
    crate::security::validate_stream_url_arg(channel_url)?;

    tokio::fs::create_dir_all(session_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục phiên tạm: {}", e))?;

    let format_spec = build_ytdlp_format_spec(max_height, true);
    let mut yt_args = vec![
        "--no-playlist".to_string(),
        "--no-part".to_string(),
        "--no-progress".to_string(),
        "--newline".to_string(),
        "--no-warnings".to_string(),
        "--downloader".to_string(),
        "native".to_string(),
        "--hls-use-mpegts".to_string(),
        "--socket-timeout".to_string(),
        "15".to_string(),
        "--retries".to_string(),
        "5".to_string(),
        "--fragment-retries".to_string(),
        "5".to_string(),
        "--retry-sleep".to_string(),
        "fragment:1:5".to_string(),
        "-f".to_string(),
        format_spec,
    ];

    let (net_args, _) = build_ytdlp_common_network_args(
        platform,
        channel_url,
        platform_cfg,
        effective_proxy,
        force_ipv4,
        !skip_browser_cookies,
    );
    yt_args.extend(net_args);
    yt_args.push("-o".to_string());
    yt_args.push("-".to_string());
    yt_args.push("--".to_string());
    yt_args.push(channel_url.to_string());

    let mut yt_cmd = tokio::process::Command::new(ytdlp_path);
    yt_cmd
        .args(&yt_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut yt_cmd);

    let mut ytdlp_child = yt_cmd
        .spawn()
        .map_err(|e| format!("Không khởi chạy được yt-dlp pipe: {}", e))?;
    let mut ytdlp_stdout = ytdlp_child
        .stdout
        .take()
        .ok_or_else(|| "Không mở được stdout của yt-dlp".to_string())?;
    let feeder_stderr = spawn_stderr_collector(ytdlp_child.stderr.take(), "ytdlp-pipe");

    let next_seg = count_existing_segments(session_dir);
    let ff_args = build_ffmpeg_pipe_hls_args(session_dir, next_seg);
    let mut ff_cmd = tokio::process::Command::new(ffmpeg_path);
    ff_cmd
        .args(&ff_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut ff_cmd);

    let mut ffmpeg_child = match ff_cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = ytdlp_child.kill().await;
            let _ = ytdlp_child.wait().await;
            return Err(format!("Không khởi chạy được FFmpeg pipe: {}", e));
        }
    };
    let mut ffmpeg_stdin = ffmpeg_child
        .stdin
        .take()
        .ok_or_else(|| "Không mở được stdin của FFmpeg".to_string())?;
    let recent_stderr = spawn_stderr_collector(ffmpeg_child.stderr.take(), "ffmpeg-pipe");

    tokio::spawn(async move {
        let _ = tokio::io::copy(&mut ytdlp_stdout, &mut ffmpeg_stdin).await;
        let _ = ffmpeg_stdin.shutdown().await;
    });

    Ok((ffmpeg_child, ytdlp_child, recent_stderr, feeder_stderr))
}

#[allow(dead_code)]
pub async fn start_or_resume_ffmpeg(
    ffmpeg_path: &Path,
    session_dir: &Path,
    stream: &ResolvedStream,
    proxy_url: Option<&str>,
) -> Result<(tokio::process::Child, Option<tokio::process::ChildStdin>), String> {
    let (child, stdin, _) =
        start_or_resume_ffmpeg_monitored(ffmpeg_path, session_dir, stream, proxy_url).await?;
    Ok((child, stdin))
}

pub async fn graceful_stop_ffmpeg(
    mut child: tokio::process::Child,
    mut stdin: Option<tokio::process::ChildStdin>,
) {
    if let Some(ref mut s) = stdin {
        let _ = s.write_all(b"q\n").await;
        let _ = s.flush().await;
    }
    drop(stdin);

    match tokio::time::timeout(std::time::Duration::from_secs(6), child.wait()).await {
        Ok(_) => {}
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

pub async fn graceful_stop_session_processes(
    mut child: tokio::process::Child,
    stdin: Option<tokio::process::ChildStdin>,
    feeder_child: Option<tokio::process::Child>,
) {
    if let Some(mut feeder) = feeder_child {
        let _ = feeder.kill().await;
        let _ = feeder.wait().await;
        drop(stdin);
        match tokio::time::timeout(std::time::Duration::from_secs(6), child.wait()).await {
            Ok(_) => {}
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }
    } else {
        graceful_stop_ffmpeg(child, stdin).await;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SegmentSignature {
    vcodec: String,
    width: u32,
    height: u32,
    acodec: Option<String>,
    sample_rate: Option<u32>,
}

impl SegmentSignature {
    fn has_aac_audio(&self) -> bool {
        self.acodec
            .as_deref()
            .map(|a| a.eq_ignore_ascii_case("aac"))
            .unwrap_or(false)
    }
}

async fn probe_segment_signature(ffmpeg_path: &Path, seg_path: &Path) -> Option<SegmentSignature> {
    if let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(ffmpeg_path) {
        let mut cmd = tokio::process::Command::new(&ffprobe);
        cmd.args([
            "-v",
            "error",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(seg_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
        apply_no_window_tokio(&mut cmd);

        if let Ok(Ok(out)) =
            tokio::time::timeout(std::time::Duration::from_secs(8), cmd.output()).await
        {
            if out.status.success() {
                if let Ok(json) = serde_json::from_slice::<Value>(&out.stdout) {
                    if let Some(streams) = json.get("streams").and_then(Value::as_array) {
                        let mut vcodec = None;
                        let mut width = 0u32;
                        let mut height = 0u32;
                        let mut acodec = None;
                        let mut sample_rate = None;

                        for s in streams {
                            let ctype = s.get("codec_type").and_then(Value::as_str).unwrap_or("");
                            if ctype == "video" && vcodec.is_none() {
                                vcodec = s
                                    .get("codec_name")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                width = s.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
                                height =
                                    s.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
                            } else if ctype == "audio" && acodec.is_none() {
                                acodec = s
                                    .get("codec_name")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                sample_rate = s
                                    .get("sample_rate")
                                    .and_then(Value::as_str)
                                    .and_then(|sr| sr.parse::<u32>().ok());
                            }
                        }

                        if let Some(vc) = vcodec {
                            if width > 0 && height > 0 {
                                return Some(SegmentSignature {
                                    vcodec: vc,
                                    width,
                                    height,
                                    acodec,
                                    sample_rate,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let info = crate::editor::probe_media_file(ffmpeg_path, seg_path)
        .await
        .ok()?;
    if info.width == 0 || info.height == 0 {
        return None;
    }
    Some(SegmentSignature {
        vcodec: info
            .vcodec
            .unwrap_or_else(|| "h264".to_string())
            .to_ascii_lowercase(),
        width: info.width,
        height: info.height,
        acodec: if info.has_audio {
            Some("aac".to_string())
        } else {
            None
        },
        sample_rate: None,
    })
}

fn parse_playlist_discontinuity_runs(
    playlist_content: &str,
    session_dir: &Path,
) -> Vec<Vec<PathBuf>> {
    let mut runs: Vec<Vec<PathBuf>> = Vec::new();
    let mut current: Vec<PathBuf> = Vec::new();

    for line in playlist_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "#EXT-X-DISCONTINUITY" {
            if !current.is_empty() {
                runs.push(std::mem::take(&mut current));
            }
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        let seg_name = Path::new(trimmed)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| trimmed.to_string());
        if seg_name.starts_with("seg_") && seg_name.ends_with(".ts") {
            let p = session_dir.join(&seg_name);
            if let Ok(meta) = std::fs::metadata(&p) {
                if meta.is_file() && meta.len() >= 188 {
                    current.push(p);
                }
            }
        }
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs
}

async fn validate_and_group_segments(
    ffmpeg_path: &Path,
    session_dir: &Path,
    all_segments: &[(u32, PathBuf, u64)],
) -> Vec<(Vec<PathBuf>, bool)> {
    let playlist_path = session_dir.join("index.m3u8");
    let mut raw_runs = if playlist_path.is_file() {
        if let Ok(content) = tokio::fs::read_to_string(&playlist_path).await {
            parse_playlist_discontinuity_runs(&content, session_dir)
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    if raw_runs.is_empty() {
        let fallback_run: Vec<PathBuf> = all_segments
            .iter()
            .filter(|(_, _, sz)| *sz >= 188)
            .map(|(_, p, _)| p.clone())
            .collect();
        if !fallback_run.is_empty() {
            raw_runs.push(fallback_run);
        }
    } else {
        // Include any valid seg_*.ts on disk not yet flushed to index.m3u8 (e.g. crash recovery)
        let mut seen: std::collections::HashSet<PathBuf> =
            raw_runs.iter().flatten().cloned().collect();
        let mut extras = Vec::new();
        for (_, p, sz) in all_segments {
            if *sz >= 188 && !seen.contains(p) {
                seen.insert(p.clone());
                extras.push(p.clone());
            }
        }
        if !extras.is_empty() {
            raw_runs.push(extras);
        }
    }

    let mut groups: Vec<(Vec<PathBuf>, Option<SegmentSignature>)> = Vec::new();

    for mut run in raw_runs {
        // Trim any corrupt trailing segment(s) left by abrupt kill
        let mut last_sig: Option<SegmentSignature> = None;
        while let Some(last_path) = run.last() {
            if let Some(sig) = probe_segment_signature(ffmpeg_path, last_path).await {
                last_sig = Some(sig);
                break;
            }
            crate::logger::warn(&format!(
                "Dropping corrupt trailing segment: {}",
                last_path.display()
            ));
            run.pop();
        }
        if run.is_empty() {
            continue;
        }

        // Verify first segment of run if different from last
        let run_sig = if run.len() == 1 {
            last_sig
        } else {
            match probe_segment_signature(ffmpeg_path, &run[0]).await {
                Some(first_sig) => Some(first_sig),
                None => {
                    crate::logger::warn(&format!(
                        "Dropping corrupt leading segment: {}",
                        run[0].display()
                    ));
                    run.remove(0);
                    if run.is_empty() {
                        continue;
                    }
                    probe_segment_signature(ffmpeg_path, &run[0])
                        .await
                        .or(last_sig)
                }
            }
        };

        let should_merge = match (groups.last(), &run_sig) {
            (Some((_, Some(prev_sig))), Some(cur_sig)) => prev_sig == cur_sig,
            (Some((_, None)), _) | (Some(_), None) => true,
            (None, _) => false,
        };

        if should_merge {
            if let Some((prev_files, prev_sig)) = groups.last_mut() {
                prev_files.extend(run);
                if prev_sig.is_none() {
                    *prev_sig = run_sig;
                }
            }
        } else {
            groups.push((run, run_sig));
        }
    }

    groups
        .into_iter()
        .map(|(files, sig)| {
            let has_aac = sig.as_ref().map(|s| s.has_aac_audio()).unwrap_or(true);
            (files, has_aac)
        })
        .collect()
}

const FASTSTART_MAX_INPUT_BYTES: u64 = 512 * 1024 * 1024;
const REMUX_IDLE_TIMEOUT_SECS: u64 = 120;
const REMUX_MIN_CAP_SECS: u64 = 300;
const REMUX_MAX_CAP_SECS: u64 = 3600;

pub(crate) fn compute_remux_max_timeout_secs(total_input_bytes: u64) -> u64 {
    // Allow ~2 MB/s conservative floor across HDD/antivirus load, clamped to [5m, 60m].
    (total_input_bytes / (2 * 1024 * 1024)).clamp(REMUX_MIN_CAP_SECS, REMUX_MAX_CAP_SECS)
}

fn is_retryable_windows_lock_error(err: &std::io::Error) -> bool {
    matches!(err.raw_os_error(), Some(32) | Some(33) | Some(5))
        || err.kind() == std::io::ErrorKind::PermissionDenied
}

fn is_cross_device_error(err: &std::io::Error) -> bool {
    // Windows ERROR_NOT_SAME_DEVICE (17), Unix EXDEV (18)
    matches!(err.raw_os_error(), Some(17) | Some(18))
}

async fn rename_same_fs_with_retry(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    const RETRY_DELAYS_MS: [u64; 8] = [250, 500, 1000, 1500, 2000, 2500, 3000, 4000];
    let mut attempt = 0usize;
    loop {
        match tokio::fs::rename(src, dst).await {
            Ok(()) => return Ok(()),
            Err(err) if is_retryable_windows_lock_error(&err) && attempt < RETRY_DELAYS_MS.len() => {
                let delay_ms = RETRY_DELAYS_MS[attempt];
                crate::logger::warn(&format!(
                    "Rename lock retry {}/{} ({} -> {}) after {}ms: {}",
                    attempt + 1,
                    RETRY_DELAYS_MS.len(),
                    src.display(),
                    dst.display(),
                    delay_ms,
                    err
                ));
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

/// Renames `src` to `dst` with exponential backoff on Windows file-lock errors
/// (`os error 32` sharing violation, `33` lock violation, `5` access denied),
/// falling back to copy + atomic sibling rename across volumes (`EXDEV`).
pub async fn rename_with_windows_retry(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    match rename_same_fs_with_retry(src, dst).await {
        Ok(()) => Ok(()),
        Err(err) if is_cross_device_error(&err) => {
            let parent = dst.parent().unwrap_or_else(|| Path::new("."));
            let staging = parent.join(format!(".{}.staging.tmp", uuid::Uuid::new_v4()));
            if let Err(copy_err) = tokio::fs::copy(src, &staging).await {
                let _ = tokio::fs::remove_file(&staging).await;
                return Err(copy_err);
            }
            if let Err(ren_err) = rename_same_fs_with_retry(&staging, dst).await {
                let _ = tokio::fs::remove_file(&staging).await;
                return Err(ren_err);
            }
            let _ = tokio::fs::remove_file(src).await;
            Ok(())
        }
        Err(err) => Err(err),
    }
}

async fn verify_output_media(ffmpeg_path: &Path, media_path: &Path) -> Result<(), String> {
    let meta = tokio::fs::metadata(media_path)
        .await
        .map_err(|e| format!("không đọc được file đầu ra: {}", e))?;
    if !meta.is_file() || meta.len() <= 256 {
        return Err(format!(
            "file đầu ra quá nhỏ hoặc không hợp lệ ({} bytes)",
            meta.len()
        ));
    }

    let info = crate::editor::probe_media_file(ffmpeg_path, media_path)
        .await
        .map_err(|e| format!("probe thất bại: {}", e))?;
    if info.width == 0 || info.height == 0 || info.duration_secs <= 0.05 {
        return Err(format!(
            "metadata media không hợp lệ ({}x{}, {:.2}s)",
            info.width, info.height, info.duration_secs
        ));
    }

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args(["-v", "error", "-i"])
        .arg(media_path)
        .args(["-frames:v", "1", "-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    match tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => Ok(()),
        Ok(Ok(out)) => {
            let err_text = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let tail: String = err_text.chars().take(240).collect();
            if tail.is_empty() {
                Err(format!(
                    "giải mã khung hình đầu thất bại (exit {:?})",
                    out.status.code()
                ))
            } else {
                Err(format!(
                    "giải mã khung hình đầu thất bại (exit {:?}): {}",
                    out.status.code(),
                    tail
                ))
            }
        }
        Ok(Err(e)) => Err(format!("không chạy được FFmpeg xác minh: {}", e)),
        Err(_) => Err("quá thời gian xác minh khung hình đầu (30s)".to_string()),
    }
}

fn format_remux_stderr_tail(buf: &Arc<StdMutex<Vec<String>>>) -> String {
    let Ok(guard) = buf.lock() else {
        return String::new();
    };
    if guard.is_empty() {
        return String::new();
    }
    let start = guard.len().saturating_sub(5);
    let joined = guard[start..].join(" | ");
    let mut truncated: String = joined.chars().take(480).collect();
    if joined.chars().count() > 480 {
        truncated.push_str("...");
    }
    truncated
}

async fn run_ffmpeg_remux_concat(
    ffmpeg_path: &Path,
    concat_path: &Path,
    output_path: &Path,
    is_mp4: bool,
    use_aac_bsf: bool,
    use_faststart: bool,
    total_input_bytes: u64,
) -> Result<(bool, String), String> {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "warning",
        "-nostats",
        "-progress",
        "pipe:1",
        "-fflags",
        "+genpts+discardcorrupt",
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
    ])
    .arg(concat_path)
    .args([
        "-map",
        "0:v:0?",
        "-map",
        "0:a:0?",
        "-c",
        "copy",
        "-avoid_negative_ts",
        "make_zero",
        "-max_muxing_queue_size",
        "1024",
    ]);

    if is_mp4 {
        if use_aac_bsf {
            cmd.args(["-bsf:a", "aac_adtstoasc"]);
        }
        if use_faststart {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.args(["-f", "mp4"]);
    } else {
        cmd.args(["-f", "matroska"]);
    }

    cmd.arg(output_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Lỗi khởi chạy FFmpeg remux: {}", e))?;

    let started_at = std::time::Instant::now();
    let last_progress_at = Arc::new(StdMutex::new(started_at));
    let stderr_lines: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let progress_ts = Arc::clone(&last_progress_at);
    let stdout_task = tokio::spawn(async move {
        let Some(out) = stdout_pipe else {
            return;
        };
        let mut lines = BufReader::new(out).lines();
        let mut max_frame: u64 = 0;
        let mut max_out_time: u64 = 0;
        let mut max_total_size: u64 = 0;
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            let Some((key, val)) = trimmed.split_once('=') else {
                continue;
            };
            let v_str = val.trim();
            let advanced = match key.trim() {
                "frame" => v_str.parse::<u64>().ok().is_some_and(|v| {
                    if v > max_frame {
                        max_frame = v;
                        true
                    } else {
                        false
                    }
                }),
                "out_time_us" | "out_time_ms" => v_str.parse::<u64>().ok().is_some_and(|v| {
                    if v > max_out_time {
                        max_out_time = v;
                        true
                    } else {
                        false
                    }
                }),
                "total_size" => v_str.parse::<u64>().ok().is_some_and(|v| {
                    if v > max_total_size {
                        max_total_size = v;
                        true
                    } else {
                        false
                    }
                }),
                "progress" => v_str == "end",
                _ => false,
            };
            if advanced {
                if let Ok(mut guard) = progress_ts.lock() {
                    *guard = std::time::Instant::now();
                }
            }
        }
    });

    let stderr_buf = Arc::clone(&stderr_lines);
    let stderr_task = tokio::spawn(async move {
        let Some(err) = stderr_pipe else {
            return;
        };
        let mut lines = BufReader::new(err).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(mut guard) = stderr_buf.lock() {
                if guard.len() >= 30 {
                    guard.remove(0);
                }
                guard.push(trimmed.to_string());
            }
        }
    });

    let max_cap_secs = compute_remux_max_timeout_secs(total_input_bytes);
    let mut last_disk_size: u64 = 0;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(3));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await;

    let exit_status = loop {
        tokio::select! {
            wait_res = child.wait() => {
                break wait_res.map_err(|e| format!("Lỗi chờ FFmpeg remux: {}", e))?;
            }
            _ = tick.tick() => {
                if let Ok(meta) = tokio::fs::metadata(output_path).await {
                    let cur_sz = meta.len();
                    if cur_sz > last_disk_size {
                        last_disk_size = cur_sz;
                        if let Ok(mut guard) = last_progress_at.lock() {
                            *guard = std::time::Instant::now();
                        }
                    }
                }
                let idle_secs = last_progress_at
                    .lock()
                    .map(|t| t.elapsed().as_secs())
                    .unwrap_or(0);
                let total_secs = started_at.elapsed().as_secs();

                if idle_secs >= REMUX_IDLE_TIMEOUT_SECS {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), stderr_task).await;
                    stdout_task.abort();
                    let _ = tokio::fs::remove_file(output_path).await;
                    let tail = format_remux_stderr_tail(&stderr_lines);
                    let tail_note = if tail.is_empty() {
                        String::new()
                    } else {
                        format!(" | stderr: {}", tail)
                    };
                    return Err(format!(
                        "FFmpeg remux không tiến triển trong {}s (đã chạy {}s, output {:.1} MB){}",
                        idle_secs,
                        total_secs,
                        last_disk_size as f64 / (1024.0 * 1024.0),
                        tail_note
                    ));
                }

                if total_secs >= max_cap_secs {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), stderr_task).await;
                    stdout_task.abort();
                    let _ = tokio::fs::remove_file(output_path).await;
                    let tail = format_remux_stderr_tail(&stderr_lines);
                    let tail_note = if tail.is_empty() {
                        String::new()
                    } else {
                        format!(" | stderr: {}", tail)
                    };
                    return Err(format!(
                        "Quá giới hạn thời gian đóng gói video ({}s cho {:.1} MB){}",
                        max_cap_secs,
                        total_input_bytes as f64 / (1024.0 * 1024.0),
                        tail_note
                    ));
                }
            }
        }
    };

    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), stdout_task).await;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), stderr_task).await;
    let stderr_tail = format_remux_stderr_tail(&stderr_lines);
    let stderr_suffix = if stderr_tail.is_empty() {
        String::new()
    } else {
        format!(" | stderr: {}", stderr_tail)
    };

    if !exit_status.success() {
        let _ = tokio::fs::remove_file(output_path).await;
        return Ok((
            false,
            format!("ffmpeg exit {:?}{}", exit_status.code(), stderr_suffix),
        ));
    }

    match verify_output_media(ffmpeg_path, output_path).await {
        Ok(()) => Ok((true, stderr_tail)),
        Err(verify_err) => {
            let _ = tokio::fs::remove_file(output_path).await;
            Ok((
                false,
                format!("xác minh đầu ra thất bại: {}{}", verify_err, stderr_suffix),
            ))
        }
    }
}

async fn write_concat_file_for_group(
    concat_path: &Path,
    segments: &[PathBuf],
) -> Result<(), String> {
    let mut body = String::new();
    for seg_path in segments {
        if let Some(name) = seg_path.file_name().and_then(|n| n.to_str()) {
            let escaped = name.replace('\'', "'\\''");
            body.push_str(&format!("file '{}'\n", escaped));
        }
    }
    tokio::fs::write(concat_path, body)
        .await
        .map_err(|e| format!("Không tạo được danh sách khôi phục segment: {}", e))
}

fn make_group_output_path(base_mp4_path: &Path, group_idx: usize) -> PathBuf {
    if group_idx == 0 {
        return base_mp4_path.to_path_buf();
    }
    let parent = base_mp4_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = base_mp4_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("recording");
    parent.join(format!("{}_seg{}.mp4", stem, group_idx + 1))
}

#[allow(dead_code)]
pub async fn finalize_session_to_mp4(
    ffmpeg_path: &Path,
    session_dir: &Path,
    output_mp4_path: &Path,
) -> Result<Vec<PathBuf>, String> {
    finalize_session_to_mp4_with_guard(ffmpeg_path, session_dir, output_mp4_path, None).await
}

pub async fn finalize_session_to_mp4_with_guard(
    ffmpeg_path: &Path,
    session_dir: &Path,
    output_mp4_path: &Path,
    mut write_guard: Option<&mut crate::library_sync::ActiveWriteGuard>,
) -> Result<Vec<PathBuf>, String> {
    let segments = collect_non_empty_segments(session_dir);
    if segments.is_empty() {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Vec::new());
    }

    if let Some(parent) = output_mp4_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Không tạo được thư mục lưu video: {}", e))?;
    }

    let groups = validate_and_group_segments(ffmpeg_path, session_dir, &segments).await;
    if groups.is_empty() {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Vec::new());
    }

    let mut finalized_paths: Vec<PathBuf> = Vec::new();
    let mut mp4_errors: Vec<String> = Vec::new();
    let mut mkv_errors: Vec<String> = Vec::new();
    let group_total = groups.len();

    for (idx, (group_files, has_aac)) in groups.iter().enumerate() {
        let target_mp4 = make_group_output_path(output_mp4_path, idx);
        let tmp_mp4 = session_dir.join(format!("remux_group_{}.tmp.mp4", idx));
        let _ = tokio::fs::remove_file(&tmp_mp4).await;
        let concat_path = session_dir.join(format!("concat_group_{}.txt", idx));
        write_concat_file_for_group(&concat_path, group_files).await?;

        let group_input_bytes: u64 = group_files
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let use_faststart = group_input_bytes <= FASTSTART_MAX_INPUT_BYTES;
        let max_cap_secs = compute_remux_max_timeout_secs(group_input_bytes);
        crate::logger::info(&format!(
            "Starting remux group {}/{}: {} segments ({:.1} MB), faststart={}, cap={}s -> {}",
            idx + 1,
            group_total,
            group_files.len(),
            group_input_bytes as f64 / (1024.0 * 1024.0),
            use_faststart,
            max_cap_secs,
            target_mp4.display()
        ));

        let (mut ok, mut err) = run_ffmpeg_remux_concat(
            ffmpeg_path,
            &concat_path,
            &tmp_mp4,
            true,
            *has_aac,
            use_faststart,
            group_input_bytes,
        )
        .await?;
        if !ok && *has_aac {
            mp4_errors.push(if err.is_empty() {
                "MP4 (aac_adtstoasc) thất bại không rõ chi tiết".to_string()
            } else {
                err.clone()
            });
            let (ok_retry, err_retry) = run_ffmpeg_remux_concat(
                ffmpeg_path,
                &concat_path,
                &tmp_mp4,
                true,
                false,
                use_faststart,
                group_input_bytes,
            )
            .await?;
            ok = ok_retry;
            err = err_retry;
        }

        if ok {
            if let Some(ref mut guard) = write_guard {
                guard.track(&target_mp4);
            }
            rename_with_windows_retry(&tmp_mp4, &target_mp4)
                .await
                .map_err(|e| format!("Không hoàn tất đổi tên file MP4: {}", e))?;
            crate::logger::info(&format!(
                "Finalized verified MP4 ({} segments, {:.1} MB, faststart={}): {}",
                group_files.len(),
                group_input_bytes as f64 / (1024.0 * 1024.0),
                use_faststart,
                target_mp4.display()
            ));
            finalized_paths.push(target_mp4);
            continue;
        }
        mp4_errors.push(if err.is_empty() {
            "MP4 remux thất bại không có chi tiết".to_string()
        } else {
            err
        });

        let target_mkv = target_mp4.with_extension("mkv");
        let tmp_mkv = session_dir.join(format!("remux_group_{}.tmp.mkv", idx));
        let _ = tokio::fs::remove_file(&tmp_mkv).await;
        let (mkv_ok, mkv_err) = run_ffmpeg_remux_concat(
            ffmpeg_path,
            &concat_path,
            &tmp_mkv,
            false,
            false,
            false,
            group_input_bytes,
        )
        .await?;
        if mkv_ok {
            if let Some(ref mut guard) = write_guard {
                guard.track(&target_mkv);
            }
            rename_with_windows_retry(&tmp_mkv, &target_mkv)
                .await
                .map_err(|e| format!("Không hoàn tất đổi tên file MKV: {}", e))?;
            crate::logger::warn(&format!(
                "Finalized MKV fallback ({} segments, {:.1} MB): {}",
                group_files.len(),
                group_input_bytes as f64 / (1024.0 * 1024.0),
                target_mkv.display()
            ));
            finalized_paths.push(target_mkv);
        } else {
            mkv_errors.push(if mkv_err.is_empty() {
                "MKV fallback thất bại không có chi tiết".to_string()
            } else {
                mkv_err
            });
        }
    }

    if finalized_paths.is_empty() {
        let mp4_detail = if mp4_errors.is_empty() {
            "không có chi tiết".to_string()
        } else {
            mp4_errors.join(" ; ")
        };
        let mkv_detail = if mkv_errors.is_empty() {
            "không có chi tiết".to_string()
        } else {
            mkv_errors.join(" ; ")
        };
        return Err(format!(
            "Không thể đóng gói video hợp lệ. MP4: {} | MKV: {}",
            mp4_detail, mkv_detail
        ));
    }

    let _ = tokio::fs::remove_dir_all(session_dir).await;
    Ok(finalized_paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn session_meta_roundtrip_and_segment_collection() {
        let root = std::env::temp_dir().join(format!("sv_rec_test_{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&root).await.unwrap();

        let meta = SessionRecoveryMeta {
            session_id: "sess-1".into(),
            channel_id: "ch-1".into(),
            channel_name: "Streamer A".into(),
            platform: Platform::YouTube,
            streamer_slug: "streamera".into(),
            part_number: 2,
            started_at: "2026-12-11T15:00:00Z".into(),
            resolved_resolution: Some("1080p".into()),
        };
        write_session_meta(&root, &meta).await.unwrap();
        let loaded = read_session_meta(&root).expect("Expected persisted session_meta.json");
        assert_eq!(loaded.session_id, "sess-1");
        assert_eq!(loaded.channel_id, "ch-1");
        assert_eq!(loaded.part_number, 2);
        assert_eq!(loaded.resolved_resolution.as_deref(), Some("1080p"));

        // Create segments out of order, plus a 0-byte segment and an incomplete .tmp file
        tokio::fs::write(root.join("seg_00010.ts"), b"ten")
            .await
            .unwrap();
        tokio::fs::write(root.join("seg_00002.ts"), b"two")
            .await
            .unwrap();
        tokio::fs::write(root.join("seg_00003.ts"), b"")
            .await
            .unwrap();
        tokio::fs::write(root.join("seg_00011.ts.tmp"), b"partial")
            .await
            .unwrap();

        let segs = collect_non_empty_segments(&root);
        let nums: Vec<u32> = segs.iter().map(|(n, _, _)| *n).collect();
        assert_eq!(nums, vec![2, 10]);

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[tokio::test]
    async fn finalize_recovers_corrupt_tail_and_splits_on_resolution_change() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };

        let root = std::env::temp_dir().join(format!("sv_split_test_{}", uuid::Uuid::new_v4()));
        let sess_dir = root.join(".tmp_sessions").join("s1");
        tokio::fs::create_dir_all(&sess_dir).await.unwrap();

        let make_ts = |out: PathBuf, size: &'static str| {
            let ff = ffmpeg.clone();
            async move {
                let mut cmd = tokio::process::Command::new(&ff);
                cmd.args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("testsrc=size={}:rate=30:duration=2", size),
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=2",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-c:a",
                    "aac",
                    out.to_str().unwrap(),
                ]);
                apply_no_window_tokio(&mut cmd);
                assert!(cmd.output().await.unwrap().status.success());
            }
        };

        // 1. Corrupt trailing segment should be dropped automatically
        let s0 = sess_dir.join("seg_00000.ts");
        let s1 = sess_dir.join("seg_00001.ts");
        make_ts(s0, "320x240").await;
        tokio::fs::write(&s1, vec![0xAAu8; 400]).await.unwrap();
        tokio::fs::write(
            sess_dir.join("index.m3u8"),
            "#EXTM3U\n#EXTINF:2.0,\nseg_00000.ts\n#EXTINF:2.0,\nseg_00001.ts\n",
        )
        .await
        .unwrap();

        let out_mp4 = root.join("clip_corrupt.mp4");
        let res = finalize_session_to_mp4(&ffmpeg, &sess_dir, &out_mp4)
            .await
            .unwrap();
        assert_eq!(res.len(), 1);
        assert!(verify_output_media(&ffmpeg, &res[0]).await.is_ok());

        // 2. Resolution change across discontinuity should split into 2 verified MP4 files
        let sess_dir2 = root.join(".tmp_sessions").join("s2");
        tokio::fs::create_dir_all(&sess_dir2).await.unwrap();
        make_ts(sess_dir2.join("seg_00000.ts"), "320x240").await;
        make_ts(sess_dir2.join("seg_00001.ts"), "480x360").await;
        tokio::fs::write(
            sess_dir2.join("index.m3u8"),
            "#EXTM3U\n#EXTINF:2.0,\nseg_00000.ts\n#EXT-X-DISCONTINUITY\n#EXTINF:2.0,\nseg_00001.ts\n",
        )
        .await
        .unwrap();

        let out_mp4_2 = root.join("clip_res.mp4");
        let res2 = finalize_session_to_mp4(&ffmpeg, &sess_dir2, &out_mp4_2)
            .await
            .unwrap();
        assert_eq!(res2.len(), 2);
        assert!(verify_output_media(&ffmpeg, &res2[0]).await.is_ok());
        assert!(verify_output_media(&ffmpeg, &res2[1]).await.is_ok());

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[test]
    fn compute_remux_max_timeout_secs_scales_and_clamps() {
        assert_eq!(compute_remux_max_timeout_secs(0), 300);
        assert_eq!(compute_remux_max_timeout_secs(100 * 1024 * 1024), 300);
        assert_eq!(compute_remux_max_timeout_secs(2 * 1024 * 1024 * 1024), 1024);
        assert_eq!(compute_remux_max_timeout_secs(20 * 1024 * 1024 * 1024), 3600);
    }

    #[tokio::test]
    async fn rename_with_windows_retry_moves_file_and_recovers_after_transient_lock() {
        let root = std::env::temp_dir().join(format!("sv_rename_test_{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&root).await.unwrap();

        let src = root.join("video.tmp.mp4");
        let dst = root.join("video.mp4");
        tokio::fs::write(&src, b"test-video-data").await.unwrap();

        rename_with_windows_retry(&src, &dst).await.unwrap();
        assert!(!src.exists());
        assert_eq!(tokio::fs::read(&dst).await.unwrap(), b"test-video-data");

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let src2 = root.join("locked.tmp.mp4");
            let dst2 = root.join("locked.mp4");
            tokio::fs::write(&src2, b"locked-data").await.unwrap();

            // Hold file open without FILE_SHARE_DELETE (default share read/write only) to trigger os error 32,
            // then drop handle after 350ms so retry succeeds.
            let handle = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1) // FILE_SHARE_READ only (no delete)
                .open(&src2)
                .unwrap();

            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                drop(handle);
            });

            rename_with_windows_retry(&src2, &dst2).await.unwrap();
            assert!(!src2.exists());
            assert_eq!(tokio::fs::read(&dst2).await.unwrap(), b"locked-data");
        }

        let _ = tokio::fs::remove_dir_all(&root).await;
    }
}
