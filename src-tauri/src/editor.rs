use crate::library_sync::ActiveWriteGuard;
use crate::models::RecordingEntry;
use crate::platform::sanitize_filename_segment;
use crate::tools::apply_no_window_tokio;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, RwLock};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorMediaInfo {
    pub token: String,
    pub file_path: String,
    pub file_name: String,
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub vcodec: Option<String>,
    pub file_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorImageInfo {
    pub token: String,
    pub file_path: String,
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimSegment {
    pub start_secs: f64,
    pub end_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorClipInput {
    pub file_path: String,
    pub recording_id: Option<String>,
    pub segments: Vec<TrimSegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropConfig {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextOverlayConfig {
    pub enabled: bool,
    pub text: String,
    pub position: String,
    pub font_size: u32,
    pub color: String,
    pub opacity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoOverlayConfig {
    pub enabled: bool,
    pub image_path: String,
    pub position: String,
    pub width_percent: f64,
    pub opacity: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportQuality {
    High,
    Balanced,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorExportRequest {
    pub clips: Vec<EditorClipInput>,
    pub crop: Option<CropConfig>,
    pub rotate_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    pub speed: f64,
    pub volume: f64,
    pub muted: bool,
    pub text_overlay: Option<TextOverlayConfig>,
    pub logo_overlay: Option<LogoOverlayConfig>,
    pub frame_accurate: bool,
    pub quality: ExportQuality,
    pub output_dir: Option<String>,
    pub output_file_name: String,
    pub add_to_library: bool,
    pub delete_sources_after: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorExportProgress {
    pub job_id: String,
    pub percent: f64,
    pub status_text: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorExportResult {
    pub output_path: String,
    pub file_name: String,
    pub duration_secs: u64,
    pub file_size_bytes: u64,
    pub resolution: Option<String>,
    pub used_fast_copy: bool,
    pub recording: Option<RecordingEntry>,
    pub deleted_sources: usize,
}

#[derive(Debug, Clone)]
pub struct ProbedMedia {
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
    pub vcodec: Option<String>,
    pub file_size_bytes: u64,
}

pub fn escape_ffmpeg_filter_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            ':' | '\'' | '[' | ']' | ';' | ',' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn resolve_ffprobe_path(ffmpeg_path: &Path) -> PathBuf {
    if let Some(parent) = ffmpeg_path.parent() {
        let sibling = parent.join(if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        });
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" })
}

fn parse_hms_duration(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec: f64 = parts[2].parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

pub async fn probe_media_file(ffmpeg_path: &Path, file_path: &Path) -> Result<ProbedMedia, String> {
    if !file_path.is_file() {
        return Err(format!("Không tìm thấy file: {}", file_path.display()));
    }
    let file_size_bytes = tokio::fs::metadata(file_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);

    let ffprobe = resolve_ffprobe_path(ffmpeg_path);
    let mut probe_cmd = tokio::process::Command::new(&ffprobe);
    probe_cmd
        .arg("-v")
        .arg("quiet")
        .arg("-print_format")
        .arg("json")
        .arg("-show_format")
        .arg("-show_streams")
        .arg(file_path)
        .kill_on_drop(true);
    apply_no_window_tokio(&mut probe_cmd);

    if let Ok(Ok(out)) =
        tokio::time::timeout(std::time::Duration::from_secs(15), probe_cmd.output()).await
    {
        if out.status.success() {
            if let Ok(json) = serde_json::from_slice::<Value>(&out.stdout) {
                let mut duration_secs = json
                    .get("format")
                    .and_then(|f| f.get("duration"))
                    .and_then(|d| d.as_str())
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);

                let mut width = 0u32;
                let mut height = 0u32;
                let mut has_audio = false;
                let mut vcodec = None;

                if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
                    for st in streams {
                        let codec_type = st.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
                        if codec_type == "video" && width == 0 {
                            width = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            height = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            vcodec = st
                                .get("codec_name")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_string());
                            if duration_secs <= 0.0 {
                                if let Some(sd) = st
                                    .get("duration")
                                    .and_then(|d| d.as_str())
                                    .and_then(|s| s.parse::<f64>().ok())
                                {
                                    duration_secs = sd;
                                }
                            }
                        } else if codec_type == "audio" {
                            has_audio = true;
                        }
                    }
                }

                if width > 0 && height > 0 {
                    return Ok(ProbedMedia {
                        duration_secs: duration_secs.max(0.1),
                        width,
                        height,
                        has_audio,
                        vcodec,
                        file_size_bytes,
                    });
                }
            }
        }
    }

    // Fallback: parse `ffmpeg -i <file>` stderr
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.arg("-hide_banner")
        .arg("-i")
        .arg(file_path)
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let out = tokio::time::timeout(std::time::Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| "Quá thời gian đọc thông tin video.".to_string())?
        .map_err(|e| format!("Không chạy được FFmpeg: {}", e))?;

    let stderr = String::from_utf8_lossy(&out.stderr);
    static DUR_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    static RES_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let dur_re = DUR_RE.get_or_init(|| {
        Regex::new(r"Duration:\s*(\d+:\d+:\d+(?:\.\d+)?)").expect("valid regex")
    });
    let res_re = RES_RE.get_or_init(|| {
        Regex::new(r"Video:\s*([a-zA-Z0-9_]+).*?(\d{2,5})x(\d{2,5})").expect("valid regex")
    });

    let duration_secs = dur_re
        .captures(&stderr)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_hms_duration(m.as_str()))
        .unwrap_or(1.0);

    let (vcodec, width, height) = res_re
        .captures(&stderr)
        .map(|c| {
            let vc = c.get(1).map(|m| m.as_str().to_lowercase());
            let w = c
                .get(2)
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .unwrap_or(1280);
            let h = c
                .get(3)
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .unwrap_or(720);
            (vc, w, h)
        })
        .unwrap_or((None, 1280, 720));

    let has_audio = stderr.contains("Audio:");

    Ok(ProbedMedia {
        duration_secs: duration_secs.max(0.1),
        width,
        height,
        has_audio,
        vcodec,
        file_size_bytes,
    })
}

fn find_windows_unicode_font() -> Option<PathBuf> {
    let candidates = [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "C:\\Windows\\Fonts\\tahoma.ttf",
        "C:\\Windows\\Fonts\\calibri.ttf",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn overlay_position_expr(pos: &str, margin: u32, is_text: bool) -> (String, String) {
    let (w_sym, h_sym) = if is_text {
        ("tw", "th")
    } else {
        ("overlay_w", "overlay_h")
    };
    let m = margin;
    match pos {
        "topLeft" => (format!("{}", m), format!("{}", m)),
        "topRight" => (format!("W-{}-{}", w_sym, m), format!("{}", m)),
        "bottomLeft" => (format!("{}", m), format!("H-{}-{}", h_sym, m)),
        "center" => (format!("(W-{})/2", w_sym), format!("(H-{})/2", h_sym)),
        _ => (
            format!("W-{}-{}", w_sym, m),
            format!("H-{}-{}", h_sym, m),
        ),
    }
}

fn sanitize_hex_color(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('#')
        && (trimmed.len() == 7 || trimmed.len() == 4)
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        return trimmed.to_string();
    }
    if trimmed.chars().all(|c| c.is_ascii_alphanumeric()) && !trimmed.is_empty() {
        return trimmed.to_string();
    }
    "#ffffff".to_string()
}

fn build_unique_output_path(dir: &Path, raw_name: &str) -> PathBuf {
    let base_input = raw_name.trim();
    let without_ext = if base_input.to_lowercase().ends_with(".mp4") {
        &base_input[..base_input.len() - 4]
    } else {
        base_input
    };
    let clean_stem = sanitize_filename_segment(if without_ext.is_empty() {
        "edited_video"
    } else {
        without_ext
    });

    let candidate = dir.join(format!("{}.mp4", clean_stem));
    if !candidate.exists() {
        return candidate;
    }

    for idx in 1..=999 {
        let next = dir.join(format!("{}_{}.mp4", clean_stem, idx));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{}_{}.mp4", clean_stem, Uuid::new_v4()))
}

#[derive(Debug, Clone)]
struct FlatSegment {
    file_path: PathBuf,
    start_secs: f64,
    duration_secs: f64,
    has_audio: bool,
}

struct FfmpegProgressContext<'a> {
    expected_secs: f64,
    job_id: &'a str,
    mode_label: &'a str,
    status_text: &'a str,
    app: Option<&'a AppHandle>,
}

async fn run_ffmpeg_with_progress(
    ffmpeg_path: &Path,
    args: &[String],
    ctx: FfmpegProgressContext<'_>,
    mut cancel_rx: Option<&mut watch::Receiver<bool>>,
) -> Result<(), String> {
    let FfmpegProgressContext {
        expected_secs,
        job_id,
        mode_label,
        status_text,
        app,
    } = ctx;
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không khởi chạy được FFmpeg: {}", e))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stderr_handle = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(err_stream) = stderr {
            let mut reader = BufReader::new(err_stream).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if lines.len() >= 30 {
                    lines.remove(0);
                }
                lines.push(line);
            }
        }
        lines.join("\n")
    });

    let mut out_reader = stdout.map(|s| BufReader::new(s).lines());
    let mut cancelled = false;
    let total_us = (expected_secs.max(0.2) * 1_000_000.0).max(1.0);

    loop {
        if let Some(ref mut rx) = cancel_rx {
            if *rx.borrow() {
                cancelled = true;
                break;
            }
        }

        match (&mut out_reader, cancel_rx.as_deref_mut()) {
            (Some(reader), Some(rx)) => {
                tokio::select! {
                    _ = rx.changed() => {
                        if *rx.borrow() {
                            cancelled = true;
                            break;
                        }
                    }
                    res = reader.next_line() => {
                        match res {
                            Ok(Some(line)) => {
                                if let Some(pct) = parse_progress_line(&line, total_us) {
                                    emit_progress(app, job_id, pct, status_text, mode_label);
                                }
                            }
                            _ => break,
                        }
                    }
                }
            }
            (Some(reader), None) => {
                match reader.next_line().await {
                    Ok(Some(line)) => {
                        if let Some(pct) = parse_progress_line(&line, total_us) {
                            emit_progress(app, job_id, pct, status_text, mode_label);
                        }
                    }
                    _ => break,
                }
            }
            (None, _) => break,
        }
    }

    if cancelled {
        let _ = child.kill().await;
        let _ = child.wait().await;
        let _ = stderr_handle.await;
        return Err("Đã hủy xuất video.".to_string());
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Lỗi chờ tiến trình FFmpeg: {}", e))?;
    let stderr_tail = stderr_handle.await.unwrap_or_default();

    if !status.success() {
        let msg = stderr_tail
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("FFmpeg thoát với lỗi")
            .to_string();
        return Err(format!("Xuất video thất bại: {}", msg));
    }

    Ok(())
}

fn parse_progress_line(line: &str, total_us: f64) -> Option<f64> {
    let trimmed = line.trim();
    if let Some(val) = trimmed.strip_prefix("out_time_us=") {
        if let Ok(us) = val.parse::<f64>() {
            return Some(((us / total_us) * 100.0).clamp(0.0, 99.0));
        }
    } else if let Some(val) = trimmed.strip_prefix("out_time_ms=") {
        if let Ok(us) = val.parse::<f64>() {
            // Note: FFmpeg's -progress `out_time_ms` is actually in microseconds
            return Some(((us / total_us) * 100.0).clamp(0.0, 99.0));
        }
    }
    None
}

fn emit_progress(
    app: Option<&AppHandle>,
    job_id: &str,
    percent: f64,
    status_text: &str,
    mode: &str,
) {
    if let Some(a) = app {
        let _ = a.emit(
            "editor-export-progress",
            EditorExportProgress {
                job_id: job_id.to_string(),
                percent,
                status_text: status_text.to_string(),
                mode: mode.to_string(),
            },
        );
    }
}

pub fn proxy_cache_dir(save_dir: &str) -> PathBuf {
    if !save_dir.trim().is_empty() {
        PathBuf::from(save_dir).join(".tmp_editor").join("proxies")
    } else {
        std::env::temp_dir().join("streamvault_proxies")
    }
}

fn compute_proxy_hash(source_path: &Path, file_len: u64, modified_secs: u64, legacy_v1: bool) -> u64 {
    let key_str = if legacy_v1 {
        format!(
            "{}|{}|{}",
            source_path.to_string_lossy().to_lowercase(),
            file_len,
            modified_secs
        )
    } else {
        format!(
            "v2|{}|{}|{}",
            source_path.to_string_lossy().to_lowercase(),
            file_len,
            modified_secs
        )
    };
    let mut hash: u64 = 14695981039346656037;
    for b in key_str.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    hash
}

/// Removes any cached preview proxy (v2 or legacy v1) associated with `source_path`.
pub async fn remove_proxy_for_source(save_dir: &str, source_path: &Path) {
    let Ok(meta) = tokio::fs::metadata(source_path).await else {
        return;
    };
    let modified_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let base_dir = proxy_cache_dir(save_dir);
    if !base_dir.is_dir() {
        return;
    }
    for legacy_v1 in [false, true] {
        let hash = compute_proxy_hash(source_path, meta.len(), modified_secs, legacy_v1);
        let candidate = base_dir.join(format!("proxy_{:016x}.mp4", hash));
        if candidate.is_file() {
            let _ = tokio::fs::remove_file(&candidate).await;
        }
    }
}

pub async fn create_preview_proxy_file(
    ffmpeg_path: &Path,
    save_dir: &str,
    source_path: &Path,
) -> Result<PathBuf, String> {
    if !source_path.is_file() {
        return Err(format!("Không tìm thấy file nguồn: {}", source_path.display()));
    }

    let meta = tokio::fs::metadata(source_path)
        .await
        .map_err(|e| format!("Không đọc được file nguồn: {}", e))?;
    let modified_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let hash = compute_proxy_hash(source_path, meta.len(), modified_secs, false);

    let base_dir = proxy_cache_dir(save_dir);
    tokio::fs::create_dir_all(&base_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục proxy: {}", e))?;

    let proxy_path = base_dir.join(format!("proxy_{:016x}.mp4", hash));
    if proxy_path.is_file() {
        if let Ok(pm) = tokio::fs::metadata(&proxy_path).await {
            if pm.len() > 1024 {
                // Refresh mtime so actively used proxies are not aged out by auto-cleanup.
                let touched = proxy_path.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&touched) {
                        let _ = f.set_modified(std::time::SystemTime::now());
                    }
                })
                .await;
                return Ok(proxy_path);
            }
        }
    }

    let tmp_path = base_dir.join(format!("proxy_{:016x}_{}.tmp.mp4", hash, Uuid::new_v4()));
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
    ])
    .arg(source_path)
    .args([
        "-vf",
        "scale='min(1280,iw)':'min(720,ih)':force_original_aspect_ratio=decrease,scale=trunc(iw/2)*2:trunc(ih/2)*2,fps=30",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-tune",
        "fastdecode",
        "-crf",
        "26",
        "-g",
        "6",
        "-keyint_min",
        "6",
        "-bf",
        "0",
        "-sc_threshold",
        "0",
        "-pix_fmt",
        "yuv420p",
        "-af",
        "aresample=async=1",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        "-movflags",
        "+faststart",
    ])
    .arg(&tmp_path)
    .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Không chạy được FFmpeg tạo proxy: {}", e))?;

    if !out.status.success() || !tmp_path.is_file() {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        let err_msg = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Tạo bản xem trước mượt thất bại: {}", err_msg.trim()));
    }

    if tokio::fs::rename(&tmp_path, &proxy_path).await.is_err() {
        if proxy_path.is_file() {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Ok(proxy_path);
        }
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err("Không lưu được file proxy xem trước.".to_string());
    }

    Ok(proxy_path)
}

pub async fn run_editor_export(
    ffmpeg_path: &Path,
    save_dir: &str,
    req: &EditorExportRequest,
    app: Option<&AppHandle>,
    mut cancel_rx: Option<&mut watch::Receiver<bool>>,
    active_write_paths: Option<&Arc<RwLock<HashSet<String>>>>,
) -> Result<EditorExportResult, String> {
    if req.clips.is_empty() {
        return Err("Vui lòng thêm ít nhất 1 video để xuất.".to_string());
    }

    // 1. Probe all unique input files
    let mut probed_cache: HashMap<String, ProbedMedia> = HashMap::new();
    for clip in &req.clips {
        if !probed_cache.contains_key(&clip.file_path) {
            let p = Path::new(&clip.file_path);
            let info = probe_media_file(ffmpeg_path, p).await?;
            probed_cache.insert(clip.file_path.clone(), info);
        }
    }

    // 2. Flatten validated segments
    let mut flat_segments: Vec<FlatSegment> = Vec::new();
    let mut expected_input_secs = 0.0_f64;

    for clip in &req.clips {
        let info = probed_cache
            .get(&clip.file_path)
            .ok_or_else(|| "Thiếu thông tin file nguồn.".to_string())?;

        let raw_segs = if clip.segments.is_empty() {
            vec![TrimSegment {
                start_secs: 0.0,
                end_secs: info.duration_secs,
            }]
        } else {
            clip.segments.clone()
        };

        for seg in raw_segs {
            let start = seg.start_secs.max(0.0).min(info.duration_secs);
            let end = seg.end_secs.max(0.0).min(info.duration_secs);
            let dur = end - start;
            if dur >= 0.05 {
                expected_input_secs += dur;
                flat_segments.push(FlatSegment {
                    file_path: PathBuf::from(&clip.file_path),
                    start_secs: start,
                    duration_secs: dur,
                    has_audio: info.has_audio,
                });
            }
        }
    }

    if flat_segments.is_empty() {
        return Err("Không có đoạn cắt hợp lệ (mỗi đoạn phải dài ít nhất 0.05 giây).".to_string());
    }

    let speed = req.speed.clamp(0.5, 2.0);
    let volume = req.volume.clamp(0.0, 2.0);
    let expected_output_secs = (expected_input_secs / speed).max(0.1);

    let first_info = probed_cache
        .get(&req.clips[0].file_path)
        .ok_or_else(|| "Thiếu thông tin video đầu tiên.".to_string())?;
    let all_same_format = probed_cache.values().all(|m| {
        m.width == first_info.width
            && m.height == first_info.height
            && m.vcodec == first_info.vcodec
            && m.has_audio == first_info.has_audio
    });

    let text_active = req
        .text_overlay
        .as_ref()
        .map(|t| t.enabled && !t.text.trim().is_empty())
        .unwrap_or(false);
    let logo_active = req
        .logo_overlay
        .as_ref()
        .map(|l| l.enabled && Path::new(&l.image_path).is_file())
        .unwrap_or(false);

    let can_fast_copy = !req.frame_accurate
        && req.crop.is_none()
        && req.rotate_deg.is_multiple_of(360)
        && !req.flip_h
        && !req.flip_v
        && (speed - 1.0).abs() < 0.001
        && !req.muted
        && (volume - 1.0).abs() < 0.001
        && !text_active
        && !logo_active
        && all_same_format;

    // 3. Prepare output path & temp dir
    let out_dir = match req.output_dir.as_deref().map(str::trim) {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(save_dir).join("Edited"),
    };
    tokio::fs::create_dir_all(&out_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục xuất {}: {}", out_dir.display(), e))?;

    let out_path = build_unique_output_path(&out_dir, &req.output_file_name);
    let _write_guard = active_write_paths.map(|set| ActiveWriteGuard::new(Arc::clone(set), &[&out_path]));
    let job_id = Uuid::new_v4().to_string();
    let tmp_dir = PathBuf::from(save_dir).join(".tmp_editor").join(&job_id);
    tokio::fs::create_dir_all(&tmp_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục tạm: {}", e))?;

    let mode_label = if can_fast_copy { "fastCopy" } else { "reencode" };
    emit_progress(
        app,
        &job_id,
        2.0,
        if can_fast_copy {
            "Đang xuất nhanh (không nén lại)..."
        } else {
            "Đang xử lý & mã hóa MP4..."
        },
        mode_label,
    );

    let exec_result: Result<(), String> = if can_fast_copy {
        if flat_segments.len() == 1 {
            let seg = &flat_segments[0];
            let args = vec![
                "-y".to_string(),
                "-ss".to_string(),
                format!("{:.3}", seg.start_secs),
                "-t".to_string(),
                format!("{:.3}", seg.duration_secs),
                "-i".to_string(),
                seg.file_path.to_string_lossy().to_string(),
                "-c".to_string(),
                "copy".to_string(),
                "-avoid_negative_ts".to_string(),
                "make_zero".to_string(),
                "-movflags".to_string(),
                "+faststart".to_string(),
                "-progress".to_string(),
                "pipe:1".to_string(),
                "-nostats".to_string(),
                out_path.to_string_lossy().to_string(),
            ];
            run_ffmpeg_with_progress(
                ffmpeg_path,
                &args,
                FfmpegProgressContext {
                    expected_secs: expected_output_secs,
                    job_id: &job_id,
                    mode_label,
                    status_text: "Đang cắt giữ nguyên chất lượng gốc...",
                    app,
                },
                cancel_rx,
            )
            .await
        } else {
            let mut concat_lines = Vec::new();
            let total_parts = flat_segments.len();
            for (idx, seg) in flat_segments.iter().enumerate() {
                if let Some(ref rx) = cancel_rx {
                    if *rx.borrow() {
                        return cleanup_and_err(&tmp_dir, &out_path, "Đã hủy xuất video.".to_string()).await;
                    }
                }
                let part_path = tmp_dir.join(format!("part_{:03}.mp4", idx));
                let args = vec![
                    "-y".to_string(),
                    "-ss".to_string(),
                    format!("{:.3}", seg.start_secs),
                    "-t".to_string(),
                    format!("{:.3}", seg.duration_secs),
                    "-i".to_string(),
                    seg.file_path.to_string_lossy().to_string(),
                    "-c".to_string(),
                    "copy".to_string(),
                    "-avoid_negative_ts".to_string(),
                    "make_zero".to_string(),
                    "-progress".to_string(),
                    "pipe:1".to_string(),
                    "-nostats".to_string(),
                    part_path.to_string_lossy().to_string(),
                ];
                let pct = ((idx as f64) / (total_parts as f64 + 1.0)) * 90.0;
                emit_progress(
                    app,
                    &job_id,
                    pct,
                    &format!("Đang tách đoạn {}/{}...", idx + 1, total_parts),
                    mode_label,
                );
                if let Err(e) = run_ffmpeg_with_progress(
                    ffmpeg_path,
                    &args,
                    FfmpegProgressContext {
                        expected_secs: seg.duration_secs,
                        job_id: &job_id,
                        mode_label,
                        status_text: &format!("Đang tách đoạn {}/{}...", idx + 1, total_parts),
                        app: None,
                    },
                    cancel_rx.as_deref_mut(),
                )
                .await
                {
                    let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
                    let _ = tokio::fs::remove_file(&out_path).await;
                    return Err(e);
                }
                let escaped = part_path.to_string_lossy().replace('\'', "'\\''");
                concat_lines.push(format!("file '{}'", escaped));
            }

            let concat_txt = tmp_dir.join("concat.txt");
            if let Err(e) = tokio::fs::write(&concat_txt, concat_lines.join("\n")).await {
                let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
                return Err(format!("Không tạo được danh sách ghép: {}", e));
            }

            let args = vec![
                "-y".to_string(),
                "-f".to_string(),
                "concat".to_string(),
                "-safe".to_string(),
                "0".to_string(),
                "-i".to_string(),
                concat_txt.to_string_lossy().to_string(),
                "-c".to_string(),
                "copy".to_string(),
                "-movflags".to_string(),
                "+faststart".to_string(),
                "-progress".to_string(),
                "pipe:1".to_string(),
                "-nostats".to_string(),
                out_path.to_string_lossy().to_string(),
            ];
            emit_progress(app, &job_id, 90.0, "Đang ghép các đoạn thành MP4...", mode_label);
            run_ffmpeg_with_progress(
                ffmpeg_path,
                &args,
                FfmpegProgressContext {
                    expected_secs: expected_output_secs,
                    job_id: &job_id,
                    mode_label,
                    status_text: "Đang ghép các đoạn thành MP4...",
                    app,
                },
                cancel_rx,
            )
            .await
        }
    } else {
        // Re-encode pipeline via filter_complex
        let base_w = ((first_info.width.max(320) / 2) * 2).max(320);
        let base_h = ((first_info.height.max(240) / 2) * 2).max(240);

        let mut args: Vec<String> = vec!["-y".to_string()];
        for seg in &flat_segments {
            args.push("-ss".to_string());
            args.push(format!("{:.3}", seg.start_secs));
            args.push("-t".to_string());
            args.push(format!("{:.3}", seg.duration_secs));
            args.push("-i".to_string());
            args.push(seg.file_path.to_string_lossy().to_string());
        }

        let logo_input_idx = flat_segments.len();
        if logo_active {
            if let Some(ref logo) = req.logo_overlay {
                args.push("-i".to_string());
                args.push(logo.image_path.clone());
            }
        }

        let mut filters: Vec<String> = Vec::new();
        for (idx, seg) in flat_segments.iter().enumerate() {
            filters.push(format!(
                "[{i}:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black,setsar=1,setpts=PTS-STARTPTS[v{i}]",
                i = idx,
                w = base_w,
                h = base_h
            ));
            if !req.muted {
                if seg.has_audio {
                    filters.push(format!(
                        "[{i}:a]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,asetpts=PTS-STARTPTS[a{i}]",
                        i = idx
                    ));
                } else {
                    filters.push(format!(
                        "anullsrc=channel_layout=stereo:sample_rate=48000,atrim=duration={dur:.3},asetpts=PTS-STARTPTS[a{i}]",
                        dur = seg.duration_secs,
                        i = idx
                    ));
                }
            }
        }

        let seg_count = flat_segments.len();
        let (mut v_label, mut a_label) = if seg_count > 1 {
            if req.muted {
                let inputs: String = (0..seg_count).map(|i| format!("[v{}]", i)).collect();
                filters.push(format!("{}concat=n={}:v=1:a=0[vcat]", inputs, seg_count));
                ("vcat".to_string(), None)
            } else {
                let inputs: String = (0..seg_count)
                    .map(|i| format!("[v{}][a{}]", i, i))
                    .collect();
                filters.push(format!(
                    "{}concat=n={}:v=1:a=1[vcat][acat]",
                    inputs, seg_count
                ));
                ("vcat".to_string(), Some("acat".to_string()))
            }
        } else if req.muted {
            ("v0".to_string(), None)
        } else {
            ("v0".to_string(), Some("a0".to_string()))
        };

        // Track post-transform pixel dimensions
        let (mut cur_w, mut cur_h) = (base_w, base_h);
        let mut v_chain: Vec<String> = Vec::new();

        // 1. Rotate
        match req.rotate_deg % 360 {
            90 => {
                v_chain.push("transpose=1".to_string());
                std::mem::swap(&mut cur_w, &mut cur_h);
            }
            180 => {
                v_chain.push("transpose=1".to_string());
                v_chain.push("transpose=1".to_string());
            }
            270 => {
                v_chain.push("transpose=2".to_string());
                std::mem::swap(&mut cur_w, &mut cur_h);
            }
            _ => {}
        }

        // 2. Flip
        if req.flip_h {
            v_chain.push("hflip".to_string());
        }
        if req.flip_v {
            v_chain.push("vflip".to_string());
        }

        // 3. Crop (relative to post-rotate/flip frame)
        if let Some(ref c) = req.crop {
            let cx = c.x.clamp(0.0, 0.95);
            let cy = c.y.clamp(0.0, 0.95);
            let cw = c.width.clamp(0.05, 1.0 - cx);
            let ch = c.height.clamp(0.05, 1.0 - cy);
            let px_w = (((cur_w as f64) * cw) as u32 / 2 * 2).max(16).min(cur_w);
            let px_h = (((cur_h as f64) * ch) as u32 / 2 * 2).max(16).min(cur_h);
            let px_x = ((cur_w as f64) * cx).round().max(0.0) as u32;
            let px_y = ((cur_h as f64) * cy).round().max(0.0) as u32;
            let px_x = px_x.min(cur_w.saturating_sub(px_w));
            let px_y = px_y.min(cur_h.saturating_sub(px_h));
            v_chain.push(format!("crop={}:{}:{}:{}", px_w, px_h, px_x, px_y));
            cur_w = px_w;
            cur_h = px_h;
        }

        // 4. Speed
        if (speed - 1.0).abs() >= 0.001 {
            v_chain.push(format!("setpts=PTS/{:.4}", speed));
        }

        if !v_chain.is_empty() {
            filters.push(format!("[{}]{}[vxf]", v_label, v_chain.join(",")));
            v_label = "vxf".to_string();
        }

        // 5. Logo watermark
        if logo_active {
            if let Some(ref logo) = req.logo_overlay {
                let wp = logo.width_percent.clamp(3.0, 60.0);
                let logo_w = (((cur_w as f64) * wp / 100.0).round() as u32 / 2 * 2).max(16);
                let opacity = logo.opacity.clamp(0.1, 1.0);
                let margin = ((cur_w.min(cur_h) as f64) * 0.025).round().max(12.0) as u32;
                let (ox, oy) = overlay_position_expr(&logo.position, margin, false);
                filters.push(format!(
                    "[{}:v]format=rgba,colorchannelmixer=aa={:.3},scale={}:-1[wm_logo]",
                    logo_input_idx, opacity, logo_w
                ));
                filters.push(format!(
                    "[{}][wm_logo]overlay={}:{}[vlogo]",
                    v_label, ox, oy
                ));
                v_label = "vlogo".to_string();
            }
        }

        // 6. Text watermark
        if text_active {
            if let Some(ref txt) = req.text_overlay {
                let text_file = tmp_dir.join("overlay_text.txt");
                if let Err(e) = tokio::fs::write(&text_file, txt.text.trim()).await {
                    let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
                    return Err(format!("Không ghi được file chữ chèn: {}", e));
                }
                let font_opt = find_windows_unicode_font();
                let font_part = match font_opt {
                    Some(ref fp) => format!("fontfile='{}':", escape_ffmpeg_filter_path(fp)),
                    None => String::new(),
                };
                let font_size = txt.font_size.clamp(12, 160);
                let color = sanitize_hex_color(&txt.color);
                let opacity = txt.opacity.clamp(0.1, 1.0);
                let margin = ((cur_w.min(cur_h) as f64) * 0.03).round().max(14.0) as u32;
                let (tx, ty) = overlay_position_expr(&txt.position, margin, true);

                filters.push(format!(
                    "[{}]drawtext={}textfile='{}':expansion=none:fontsize={}:fontcolor={}@{:.2}:shadowcolor=black@0.65:shadowx=2:shadowy=2:x={}:y={}[vtxt]",
                    v_label,
                    font_part,
                    escape_ffmpeg_filter_path(&text_file),
                    font_size,
                    color,
                    opacity,
                    tx,
                    ty
                ));
                v_label = "vtxt".to_string();
            }
        }

        // Final video even dimensions + pixel format
        filters.push(format!(
            "[{}]scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p[vout]",
            v_label
        ));
        v_label = "vout".to_string();

        // Audio speed & volume
        if let Some(ref curr_a) = a_label.clone() {
            let mut a_chain: Vec<String> = Vec::new();
            if (speed - 1.0).abs() >= 0.001 {
                a_chain.push(format!("atempo={:.4}", speed));
            }
            if (volume - 1.0).abs() >= 0.001 {
                a_chain.push(format!("volume={:.3}", volume));
            }
            if !a_chain.is_empty() {
                filters.push(format!("[{}]{}[aout]", curr_a, a_chain.join(",")));
                a_label = Some("aout".to_string());
            }
        }

        args.push("-filter_complex".to_string());
        args.push(filters.join(";"));
        args.push("-map".to_string());
        args.push(format!("[{}]", v_label));

        if let Some(ref al) = a_label {
            args.push("-map".to_string());
            args.push(format!("[{}]", al));
            args.push("-c:a".to_string());
            args.push("aac".to_string());
            args.push("-b:a".to_string());
            args.push("192k".to_string());
        } else {
            args.push("-an".to_string());
        }

        let (preset, crf) = match req.quality {
            ExportQuality::High => ("medium", "18"),
            ExportQuality::Balanced => ("fast", "23"),
            ExportQuality::Light => ("veryfast", "28"),
        };

        args.extend([
            "-c:v".to_string(),
            "libx264".to_string(),
            "-preset".to_string(),
            preset.to_string(),
            "-crf".to_string(),
            crf.to_string(),
            "-movflags".to_string(),
            "+faststart".to_string(),
            "-progress".to_string(),
            "pipe:1".to_string(),
            "-nostats".to_string(),
            out_path.to_string_lossy().to_string(),
        ]);

        run_ffmpeg_with_progress(
            ffmpeg_path,
            &args,
            FfmpegProgressContext {
                expected_secs: expected_output_secs,
                job_id: &job_id,
                mode_label,
                status_text: "Đang xử lý & mã hóa MP4...",
                app,
            },
            cancel_rx,
        )
        .await
    };

    let _ = tokio::fs::remove_dir_all(&tmp_dir).await;

    if let Err(err) = exec_result {
        let _ = tokio::fs::remove_file(&out_path).await;
        return Err(err);
    }

    if !out_path.is_file() {
        return Err("Không tìm thấy file MP4 đầu ra sau khi xuất.".to_string());
    }

    emit_progress(app, &job_id, 100.0, "Xuất video hoàn tất!", mode_label);

    let out_probed = probe_media_file(ffmpeg_path, &out_path).await.ok();
    let file_size_bytes = tokio::fs::metadata(&out_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let duration_secs = out_probed
        .as_ref()
        .map(|p| p.duration_secs.round().max(1.0) as u64)
        .unwrap_or_else(|| expected_output_secs.round().max(1.0) as u64);
    let resolution = out_probed.map(|p| format!("{}p", p.height));
    let file_name = out_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "edited.mp4".to_string());

    Ok(EditorExportResult {
        output_path: out_path.to_string_lossy().to_string(),
        file_name,
        duration_secs,
        file_size_bytes,
        resolution,
        used_fast_copy: can_fast_copy,
        recording: None,
        deleted_sources: 0,
    })
}

async fn cleanup_and_err<T>(tmp_dir: &Path, out_path: &Path, err: String) -> Result<T, String> {
    let _ = tokio::fs::remove_dir_all(tmp_dir).await;
    let _ = tokio::fs::remove_file(out_path).await;
    Err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_windows_paths_for_ffmpeg_filters() {
        let p = Path::new("C:\\Windows\\Fonts\\segoe[ui];a,b'c.ttf");
        assert_eq!(
            escape_ffmpeg_filter_path(p),
            "C\\:/Windows/Fonts/segoe\\[ui\\]\\;a\\,b\\'c.ttf"
        );
    }

    #[tokio::test]
    async fn e2e_editor_fast_copy_and_reencode_filters() {
        let ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
            .expect("ffmpeg.exe must be available on PATH for e2e editor test");

        let temp_root = std::env::temp_dir().join(format!("sv_editor_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let src_mp4 = temp_root.join("src.mp4");

        // Synthesize a 2-second 640x360 MP4 with audio
        let mut gen = tokio::process::Command::new(&ffmpeg);
        gen.args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=640x360:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&src_mp4);
        apply_no_window_tokio(&mut gen);
        let gen_out = gen.output().await.unwrap();
        assert!(gen_out.status.success(), "failed to generate test mp4");

        // 1. Fast stream copy multi-segment trim
        let fast_req = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_mp4.to_string_lossy().to_string(),
                recording_id: None,
                segments: vec![
                    TrimSegment {
                        start_secs: 0.0,
                        end_secs: 0.8,
                    },
                    TrimSegment {
                        start_secs: 1.0,
                        end_secs: 1.8,
                    },
                ],
            }],
            crop: None,
            rotate_deg: 0,
            flip_h: false,
            flip_v: false,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            text_overlay: None,
            logo_overlay: None,
            frame_accurate: false,
            quality: ExportQuality::Balanced,
            output_dir: Some(temp_root.join("out").to_string_lossy().to_string()),
            output_file_name: "fast_out".to_string(),
            add_to_library: false,
            delete_sources_after: false,
        };
        let fast_res = run_editor_export(
            &ffmpeg,
            &temp_root.to_string_lossy(),
            &fast_req,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(fast_res.used_fast_copy);
        assert!(Path::new(&fast_res.output_path).is_file());
        assert!(fast_res.file_size_bytes > 1000);

        // 2. Re-encode with crop + rotate + flip + speed + volume + Vietnamese drawtext
        let re_req = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_mp4.to_string_lossy().to_string(),
                recording_id: None,
                segments: vec![TrimSegment {
                    start_secs: 0.1,
                    end_secs: 1.6,
                }],
            }],
            crop: Some(CropConfig {
                x: 0.1,
                y: 0.1,
                width: 0.75,
                height: 0.75,
            }),
            rotate_deg: 90,
            flip_h: true,
            flip_v: false,
            speed: 1.5,
            volume: 1.2,
            muted: false,
            text_overlay: Some(TextOverlayConfig {
                enabled: true,
                text: "StreamVault Đã Chỉnh Sửa".to_string(),
                position: "bottomRight".to_string(),
                font_size: 24,
                color: "#ffffff".to_string(),
                opacity: 0.9,
            }),
            logo_overlay: None,
            frame_accurate: true,
            quality: ExportQuality::Light,
            output_dir: Some(temp_root.join("out").to_string_lossy().to_string()),
            output_file_name: "reencode_out.mp4".to_string(),
            add_to_library: false,
            delete_sources_after: false,
        };
        let re_res = run_editor_export(
            &ffmpeg,
            &temp_root.to_string_lossy(),
            &re_req,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(!re_res.used_fast_copy);
        assert!(Path::new(&re_res.output_path).is_file());
        assert!(re_res.file_size_bytes > 1000);

        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
