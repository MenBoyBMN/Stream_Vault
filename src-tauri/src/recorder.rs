use crate::resolver::ResolvedStream;
use crate::tools::apply_no_window_tokio;
use chrono::{DateTime, Utc};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::AsyncWriteExt;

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
    pub stop_requested_by_user: bool,
    pub grace_deadline: Option<DateTime<Utc>>,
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

pub async fn start_or_resume_ffmpeg(
    ffmpeg_path: &Path,
    session_dir: &Path,
    stream: &ResolvedStream,
    proxy_url: Option<&str>,
) -> Result<(tokio::process::Child, Option<tokio::process::ChildStdin>), String> {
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

pub async fn finalize_session_to_mp4(
    ffmpeg_path: &Path,
    session_dir: &Path,
    output_mp4_path: &Path,
) -> Result<Option<PathBuf>, String> {
    let (_, _, seg_count) = get_session_metrics(session_dir);
    if seg_count == 0 {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(None);
    }

    let playlist_path = session_dir.join("index.m3u8");
    if !playlist_path.is_file() {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(None);
    }

    if let Ok(mut content) = tokio::fs::read_to_string(&playlist_path).await {
        if !content.contains("#EXT-X-ENDLIST") {
            if !content.ends_with('\n') {
                content.push('\n');
            }
            content.push_str("#EXT-X-ENDLIST\n");
            let _ = tokio::fs::write(&playlist_path, content).await;
        }
    }

    if let Some(parent) = output_mp4_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Không tạo được thư mục lưu video: {}", e))?;
    }

    // First try remux to .mp4 with faststart
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("warning")
        .arg("-allowed_extensions")
        .arg("ALL")
        .arg("-i")
        .arg(&playlist_path)
        .arg("-c")
        .arg("copy")
        .arg("-movflags")
        .arg("+faststart")
        .arg(output_mp4_path);
    apply_no_window_tokio(&mut cmd);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Lỗi chạy FFmpeg remux: {}", e))?;

    if out.status.success() && output_mp4_path.is_file() {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Some(output_mp4_path.to_path_buf()));
    }

    // Fallback to .mkv so recordings are never lost on unusual audio/video codecs
    let mkv_path = output_mp4_path.with_extension("mkv");
    let mut mkv_cmd = tokio::process::Command::new(ffmpeg_path);
    mkv_cmd
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("warning")
        .arg("-allowed_extensions")
        .arg("ALL")
        .arg("-i")
        .arg(&playlist_path)
        .arg("-c")
        .arg("copy")
        .arg(&mkv_path);
    apply_no_window_tokio(&mut mkv_cmd);

    let mkv_out = mkv_cmd
        .output()
        .await
        .map_err(|e| format!("Lỗi chạy FFmpeg remux MKV: {}", e))?;

    if mkv_out.status.success() && mkv_path.is_file() {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Some(mkv_path));
    }

    let mp4_err = String::from_utf8_lossy(&out.stderr);
    let mkv_err = String::from_utf8_lossy(&mkv_out.stderr);
    Err(format!(
        "Không thể đóng gói video. MP4: {} | MKV: {}",
        mp4_err.trim(),
        mkv_err.trim()
    ))
}
