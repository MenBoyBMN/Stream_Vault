use crate::models::Platform;
use crate::resolver::ResolvedStream;
use crate::tools::apply_no_window_tokio;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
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
    tokio::fs::rename(&tmp_path, &final_path)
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

pub struct ActiveSession {
    #[allow(dead_code)]
    pub session_id: String,
    #[allow(dead_code)]
    pub channel_id: String,
    pub session_dir: PathBuf,
    pub part_number: u32,
    pub started_at: DateTime<Utc>,
    pub resolved_resolution: Option<String>,
    pub child: Option<tokio::process::Child>,
    pub stdin: Option<tokio::process::ChildStdin>,
    pub recent_stderr: Arc<StdMutex<Vec<String>>>,
    pub relay_tokens: Vec<String>,
    pub stop_requested_by_user: bool,
    pub grace_deadline: Option<DateTime<Utc>>,
    pub grace_reason: Option<String>,
    pub consecutive_zero_byte_exits: u32,
    pub last_recorded_bytes: u64,
    pub last_progress_at: DateTime<Utc>,
    pub last_screenshot_attempt_at: Option<DateTime<Utc>>,
    pub last_screenshot_segment: Option<String>,
}

pub fn summarize_ffmpeg_stderr(buf: &Arc<StdMutex<Vec<String>>>) -> Option<String> {
    let lines = buf.lock().ok()?;
    for line in lines.iter().rev() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("403 forbidden")
            || lower.contains("404 not found")
            || lower.contains("429")
            || lower.contains("error opening input")
            || lower.contains("server returned")
            || lower.contains("timed out")
            || lower.contains("connection refused")
            || lower.contains("invalid data")
        {
            return Some(line.chars().take(140).collect());
        }
    }
    lines.last().map(|s| s.chars().take(140).collect())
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
        .stderr(Stdio::piped());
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

    tokio::fs::rename(&tmp_path, &final_path)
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

    (total_bytes, duration_secs_f64.round() as u64, seg_count)
}

fn push_input_args(
    args: &mut Vec<String>,
    url: &str,
    headers: &std::collections::HashMap<String, String>,
    proxy_url: Option<&str>,
) {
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
            "15000000".to_string(),
        ]);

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
            "1:a:0".to_string(),
        ]);
    }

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

    args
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
    tokio::fs::create_dir_all(session_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục phiên tạm: {}", e))?;

    let next_seg = count_existing_segments(session_dir);
    let args = build_ffmpeg_hls_args(stream, session_dir, next_seg, proxy_url);

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    apply_no_window_tokio(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không khởi chạy được FFmpeg: {}", e))?;
    let stdin = child.stdin.take();
    let recent_stderr: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));

    if let Some(stderr) = child.stderr.take() {
        let buf = Arc::clone(&recent_stderr);
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(mut guard) = buf.lock() {
                    if guard.len() >= 8 {
                        guard.remove(0);
                    }
                    guard.push(trimmed.to_string());
                }
            }
        });
    }

    Ok((child, stdin, recent_stderr))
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

    match tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await {
        Ok(_) => {}
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }
}

async fn run_ffmpeg_remux(
    ffmpeg_path: &Path,
    input_path: &Path,
    use_concat_demuxer: bool,
    output_path: &Path,
    is_mp4: bool,
) -> Result<(bool, String), String> {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("warning");

    if use_concat_demuxer {
        cmd.arg("-f")
            .arg("concat")
            .arg("-safe")
            .arg("0")
            .arg("-i")
            .arg(input_path);
    } else {
        cmd.arg("-allowed_extensions")
            .arg("ALL")
            .arg("-i")
            .arg(input_path);
    }

    cmd.arg("-c").arg("copy");
    if is_mp4 {
        cmd.arg("-movflags").arg("+faststart");
    }
    cmd.arg(output_path);
    apply_no_window_tokio(&mut cmd);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Lỗi chạy FFmpeg remux: {}", e))?;

    let valid = out.status.success()
        && tokio::fs::metadata(output_path)
            .await
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false);
    if !valid {
        let _ = tokio::fs::remove_file(output_path).await;
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Ok((valid, stderr))
}

async fn write_recovery_concat_list(
    session_dir: &Path,
    segments: &[(u32, PathBuf, u64)],
) -> Result<PathBuf, String> {
    let concat_path = session_dir.join("recovery_concat.txt");
    let mut body = String::new();
    for (_, seg_path, _) in segments {
        if let Some(name) = seg_path.file_name().and_then(|n| n.to_str()) {
            let escaped = name.replace('\'', "'\\''");
            body.push_str(&format!("file '{}'\n", escaped));
        }
    }
    tokio::fs::write(&concat_path, body)
        .await
        .map_err(|e| format!("Không tạo được danh sách khôi phục segment: {}", e))?;
    Ok(concat_path)
}

pub async fn finalize_session_to_mp4(
    ffmpeg_path: &Path,
    session_dir: &Path,
    output_mp4_path: &Path,
) -> Result<Option<PathBuf>, String> {
    let segments = collect_non_empty_segments(session_dir);
    if segments.is_empty() {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(None);
    }

    if let Some(parent) = output_mp4_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Không tạo được thư mục lưu video: {}", e))?;
    }

    let playlist_path = session_dir.join("index.m3u8");
    let has_valid_playlist = if playlist_path.is_file() {
        if let Ok(mut content) = tokio::fs::read_to_string(&playlist_path).await {
            let has_ts = content.lines().any(|l| l.trim().ends_with(".ts"));
            if has_ts && !content.contains("#EXT-X-ENDLIST") {
                if !content.ends_with('\n') {
                    content.push('\n');
                }
                content.push_str("#EXT-X-ENDLIST\n");
                let _ = tokio::fs::write(&playlist_path, &content).await;
            }
            has_ts
        } else {
            false
        }
    } else {
        false
    };

    let mut mp4_errors: Vec<String> = Vec::new();

    // 1. Try remuxing from index.m3u8 to .mp4 (+faststart)
    if has_valid_playlist {
        let (ok, err) = run_ffmpeg_remux(ffmpeg_path, &playlist_path, false, output_mp4_path, true).await?;
        if ok {
            let _ = tokio::fs::remove_dir_all(session_dir).await;
            return Ok(Some(output_mp4_path.to_path_buf()));
        }
        if !err.is_empty() {
            mp4_errors.push(err);
        }
    }

    // 2. Fallback: remux directly from sorted non-empty seg_*.ts via concat demuxer
    //    (recovers sessions whose index.m3u8 was missing or damaged during abrupt shutdown)
    let concat_path = write_recovery_concat_list(session_dir, &segments).await?;
    let (concat_mp4_ok, concat_mp4_err) =
        run_ffmpeg_remux(ffmpeg_path, &concat_path, true, output_mp4_path, true).await?;
    if concat_mp4_ok {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Some(output_mp4_path.to_path_buf()));
    }
    if !concat_mp4_err.is_empty() {
        mp4_errors.push(concat_mp4_err);
    }

    // 3. Fallback to .mkv so recordings are never lost on unusual audio/video codecs
    let mkv_path = output_mp4_path.with_extension("mkv");
    let mut mkv_errors: Vec<String> = Vec::new();
    if has_valid_playlist {
        let (ok, err) = run_ffmpeg_remux(ffmpeg_path, &playlist_path, false, &mkv_path, false).await?;
        if ok {
            let _ = tokio::fs::remove_dir_all(session_dir).await;
            return Ok(Some(mkv_path));
        }
        if !err.is_empty() {
            mkv_errors.push(err);
        }
    }

    let (concat_mkv_ok, concat_mkv_err) =
        run_ffmpeg_remux(ffmpeg_path, &concat_path, true, &mkv_path, false).await?;
    if concat_mkv_ok {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Some(mkv_path));
    }
    if !concat_mkv_err.is_empty() {
        mkv_errors.push(concat_mkv_err);
    }

    Err(format!(
        "Không thể đóng gói video. MP4: {} | MKV: {}",
        mp4_errors.join(" ; "),
        mkv_errors.join(" ; ")
    ))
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
}
