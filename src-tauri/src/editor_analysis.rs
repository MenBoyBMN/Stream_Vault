use crate::editor::probe_media_file;
use crate::library_sync::normalize_path_key;
use crate::tools::apply_low_priority_no_window_tokio;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::watch;

pub const ANALYSIS_SCHEMA_VERSION: u32 = 1;
pub const SPRITE_COLS: u32 = 10;
pub const SPRITE_ROWS: u32 = 10;
pub const SPRITE_FRAMES_PER_SHEET: u32 = SPRITE_COLS * SPRITE_ROWS;
pub const THUMB_WIDTH: u32 = 160;
pub const THUMB_HEIGHT: u32 = 90;
const GRAY_WIDTH: usize = 48;
const GRAY_HEIGHT: usize = 27;
const GRAY_FRAME_BYTES: usize = GRAY_WIDTH * GRAY_HEIGHT;
const AUDIO_SAMPLE_RATE: usize = 2000;
const AUDIO_BYTES_PER_SAMPLE: usize = 2; // s16le

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpriteSheetInfo {
    pub file_name: String,
    pub cols: u32,
    pub rows: u32,
    pub thumb_width: u32,
    pub thumb_height: u32,
    pub frame_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoAnalysisResult {
    pub schema_version: u32,
    pub cache_key: String,
    pub file_path: String,
    pub duration_secs: f64,
    pub sample_interval_secs: f64,
    pub sample_count: usize,
    pub motion_scores: Vec<f32>,
    pub scene_change_scores: Vec<f32>,
    pub freeze_flags: Vec<bool>,
    pub audio_db: Vec<f32>,
    pub waveform_peaks: Vec<u8>,
    pub person_scores: Option<Vec<f32>>,
    pub sprites: Vec<SpriteSheetInfo>,
    pub has_audio: bool,
    pub from_cache: bool,
    pub analyzed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorAnalysisProgress {
    pub file_path: String,
    pub cache_key: String,
    pub percent: f64,
    pub stage: String,
    pub status_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameMetrics {
    pub luma_std: f32,
    pub motion_score: f32,
    pub scene_change_score: f32,
    pub freeze_flag: bool,
}

pub fn analysis_cache_root(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("editor_analysis")
}

pub fn is_valid_analysis_cache_key(key: &str) -> bool {
    let len = key.len();
    (16..=64).contains(&len)
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn is_valid_sprite_filename(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("sprite_") else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(".jpg") else {
        return false;
    };
    (3..=5).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

pub fn compute_analysis_cache_key(file_path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(file_path)
        .map_err(|e| format!("Không đọc được thông tin tệp '{}': {}", file_path.display(), e))?;
    let len = meta.len();
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t: SystemTime| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let norm = normalize_path_key(file_path);
    let payload = format!("{}|{}|{}", norm, len, mtime_secs);
    let digest = Sha256::digest(payload.as_bytes());
    let mut hex = String::with_capacity(24);
    for byte in &digest[..12] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{:02x}", byte);
    }
    Ok(hex)
}

pub fn choose_sample_interval(duration_secs: f64) -> f64 {
    if !duration_secs.is_finite() || duration_secs <= 900.0 {
        1.0
    } else if duration_secs <= 3600.0 {
        2.0
    } else if duration_secs <= 10800.0 {
        3.0
    } else if duration_secs <= 16200.0 {
        4.0
    } else {
        let needed = (duration_secs / 3600.0).ceil();
        needed.max(5.0)
    }
}

pub fn compute_frame_metrics(prev: Option<&[u8]>, curr: &[u8]) -> FrameMetrics {
    if curr.is_empty() {
        return FrameMetrics {
            luma_std: 0.0,
            motion_score: 0.0,
            scene_change_score: 0.0,
            freeze_flag: true,
        };
    }

    let n = curr.len() as f64;
    let sum: f64 = curr.iter().map(|&b| b as f64).sum();
    let mean = sum / n;
    let var: f64 = curr
        .iter()
        .map(|&b| {
            let d = b as f64 - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    let luma_std = var.sqrt() as f32;

    let Some(prev_frame) = prev.filter(|p| p.len() == curr.len()) else {
        return FrameMetrics {
            luma_std,
            motion_score: 0.0,
            scene_change_score: 0.0,
            freeze_flag: luma_std < 6.0,
        };
    };

    let mut diff_sum: u64 = 0;
    let mut changed_pixels: usize = 0;
    for (&p, &c) in prev_frame.iter().zip(curr.iter()) {
        let d = p.abs_diff(c);
        diff_sum += d as u64;
        if d > 18 {
            changed_pixels += 1;
        }
    }

    let mad = diff_sum as f32 / curr.len() as f32;
    let changed_ratio = changed_pixels as f32 / curr.len() as f32;
    let motion_score = (mad / 22.0).clamp(0.0, 1.0);
    let scene_change_score = ((mad / 45.0) * 0.7 + (changed_ratio * 0.5)).clamp(0.0, 1.0);
    // Avoid false-positive freezes on dark scenes that still have clear motion.
    let freeze_flag = (mad < 1.8 && changed_ratio < 0.015) || (luma_std < 2.0 && mad < 3.0);

    FrameMetrics {
        luma_std,
        motion_score,
        scene_change_score,
        freeze_flag,
    }
}

pub fn downsample_waveform_peaks(raw_peaks: &[f32], target_bars: usize) -> Vec<u8> {
    if target_bars == 0 || raw_peaks.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(target_bars);
    let src_len = raw_peaks.len();
    for bar in 0..target_bars {
        let start = (bar * src_len) / target_bars;
        let end = (((bar + 1) * src_len) / target_bars).max(start + 1).min(src_len);
        let mut peak = 0.0_f32;
        for &val in &raw_peaks[start..end] {
            if val > peak {
                peak = val;
            }
        }
        out.push((peak.clamp(0.0, 1.0) * 100.0).round() as u8);
    }
    out
}

pub fn try_load_cached_analysis(app_data_dir: &Path, file_path: &Path) -> Option<VideoAnalysisResult> {
    if !file_path.is_file() {
        return None;
    }
    let cache_key = compute_analysis_cache_key(file_path).ok()?;
    let cache_dir = analysis_cache_root(app_data_dir).join(&cache_key);
    let json_path = cache_dir.join("analysis_v1.json");
    let raw = std::fs::read_to_string(&json_path).ok()?;
    let mut result: VideoAnalysisResult = serde_json::from_str(&raw).ok()?;
    if result.schema_version != ANALYSIS_SCHEMA_VERSION {
        return None;
    }
    if result.cache_key != cache_key {
        return None;
    }
    if !result.duration_secs.is_finite() || result.duration_secs <= 0.0 {
        return None;
    }
    if result.motion_scores.len() != result.sample_count
        || result.scene_change_scores.len() != result.sample_count
        || result.freeze_flags.len() != result.sample_count
        || result.audio_db.len() != result.sample_count
    {
        return None;
    }
    for sprite in &result.sprites {
        if !is_valid_sprite_filename(&sprite.file_name) {
            return None;
        }
        if !cache_dir.join(&sprite.file_name).is_file() {
            return None;
        }
    }
    result.file_path = file_path.to_string_lossy().to_string();
    result.from_cache = true;
    Some(result)
}

fn emit_progress(
    app: Option<&AppHandle>,
    file_path: &str,
    cache_key: &str,
    percent: f64,
    stage: &str,
    status_text: impl Into<String>,
) {
    if let Some(app_handle) = app {
        let _ = app_handle.emit(
            "editor-analysis-progress",
            EditorAnalysisProgress {
                file_path: file_path.to_string(),
                cache_key: cache_key.to_string(),
                percent: percent.clamp(0.0, 100.0),
                stage: stage.to_string(),
                status_text: status_text.into(),
            },
        );
    }
}

fn build_audio_args(file_path: &Path) -> Vec<String> {
    vec![
        "-nostdin".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-threads".to_string(),
        "2".to_string(),
        "-i".to_string(),
        file_path.to_string_lossy().to_string(),
        "-vn".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-af".to_string(),
        "aresample=async=1:first_pts=0".to_string(),
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        AUDIO_SAMPLE_RATE.to_string(),
        "-f".to_string(),
        "s16le".to_string(),
        "pipe:1".to_string(),
    ]
}

fn build_visual_args(file_path: &Path, interval_secs: f64, sprite_pattern: &Path) -> Vec<String> {
    let filter = format!(
        "[0:v]fps=1/{:.4}:start_time=0,scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black,split=2[thumb][raw];[thumb]tile={cols}x{rows}[sprites];[raw]scale={gw}:{gh},format=gray[gray]",
        interval_secs,
        w = THUMB_WIDTH,
        h = THUMB_HEIGHT,
        cols = SPRITE_COLS,
        rows = SPRITE_ROWS,
        gw = GRAY_WIDTH,
        gh = GRAY_HEIGHT
    );
    let mut args = vec![
        "-nostdin".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-threads".to_string(),
        "2".to_string(),
        "-skip_loop_filter".to_string(),
        "all".to_string(),
    ];
    // Note: Do NOT pass `-skip_frame nokey` here — livestreams commonly have 4-10s GOPs,
    // which duplicates keyframes across fps buckets and causes massive false-positive freezes.
    let _ = interval_secs;
    args.extend([
        "-i".to_string(),
        file_path.to_string_lossy().to_string(),
        "-an".to_string(),
        "-sn".to_string(),
        "-dn".to_string(),
        "-filter_complex".to_string(),
        filter,
        "-map".to_string(),
        "[sprites]".to_string(),
        "-fps_mode".to_string(),
        "passthrough".to_string(),
        "-q:v".to_string(),
        "6".to_string(),
        "-start_number".to_string(),
        "0".to_string(),
        sprite_pattern.to_string_lossy().to_string(),
        "-map".to_string(),
        "[gray]".to_string(),
        "-fps_mode".to_string(),
        "passthrough".to_string(),
        "-f".to_string(),
        "rawvideo".to_string(),
        "pipe:1".to_string(),
    ]);
    args
}

fn spawn_bounded_stderr_reader(
    stderr: Option<tokio::process::ChildStderr>,
) -> Option<tokio::task::JoinHandle<String>> {
    stderr.map(|err| {
        tokio::spawn(async move {
            let mut lines = Vec::new();
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if lines.len() >= 40 {
                    lines.remove(0);
                }
                lines.push(line);
            }
            lines.join("\n")
        })
    })
}

async fn run_audio_pass(
    ffmpeg_path: &Path,
    file_path: &Path,
    duration_secs: f64,
    interval_secs: f64,
    cache_key: &str,
    app: Option<&AppHandle>,
    cancel_rx: &mut watch::Receiver<bool>,
) -> Result<(Vec<f32>, Vec<u8>), String> {
    let expected_audio_samples = (duration_secs * AUDIO_SAMPLE_RATE as f64).max(1.0);
    let bucket_samples = (interval_secs * AUDIO_SAMPLE_RATE as f64).round().max(1.0) as usize;
    let target_waveform_bars = (duration_secs.ceil() as usize).clamp(120, 1000);
    let wave_bucket_samples = (expected_audio_samples / target_waveform_bars as f64)
        .ceil()
        .max(1.0) as usize;

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    apply_low_priority_no_window_tokio(&mut cmd);
    cmd.args(build_audio_args(file_path))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không khởi chạy được FFmpeg (âm thanh): {}", e))?;
    crate::tools::assign_child_to_app_job(&child);
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Không mở được luồng dữ liệu âm thanh FFmpeg.".to_string())?;
    let stderr_handle = spawn_bounded_stderr_reader(child.stderr.take());

    let mut audio_db: Vec<f32> = Vec::new();
    let mut raw_wave_peaks: Vec<f32> = Vec::new();
    let mut db_sq_sum: f64 = 0.0;
    let mut db_count: usize = 0;
    let mut wave_peak: f32 = 0.0;
    let mut wave_count: usize = 0;
    let mut total_samples: usize = 0;
    let mut leftover: Option<u8> = None;
    let mut buf = vec![0u8; 32 * 1024];
    let mut last_emit = Instant::now();
    let file_path_str = file_path.to_string_lossy().to_string();
    const PASS_STALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

    loop {
        if *cancel_rx.borrow() {
            crate::tools::kill_process_tree(&mut child).await;
            if let Some(h) = stderr_handle {
                let _ = h.await;
            }
            return Err("Đã hủy quét video.".to_string());
        }

        let read_res = tokio::select! {
            r = tokio::time::timeout(PASS_STALL_TIMEOUT, stdout.read(&mut buf)) => {
                match r {
                    Ok(inner) => inner,
                    Err(_) => {
                        crate::tools::kill_process_tree(&mut child).await;
                        if let Some(h) = stderr_handle {
                            let _ = h.await;
                        }
                        return Err("FFmpeg phân tích âm thanh không phản hồi trong 3 phút.".to_string());
                    }
                }
            }
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    crate::tools::kill_process_tree(&mut child).await;
                    if let Some(h) = stderr_handle {
                        let _ = h.await;
                    }
                    return Err("Đã hủy quét video.".to_string());
                }
                continue;
            }
        };

        let n = match read_res {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                crate::tools::kill_process_tree(&mut child).await;
                if let Some(h) = stderr_handle {
                    let _ = h.await;
                }
                return Err(format!("Lỗi đọc luồng âm thanh: {}", e));
            }
        };

        let mut slice_start = 0usize;
        if let Some(prev_byte) = leftover.take() {
            if n > 0 {
                let sample = i16::from_le_bytes([prev_byte, buf[0]]) as f32 / 32768.0;
                let abs_s = sample.abs();
                db_sq_sum += (sample as f64) * (sample as f64);
                db_count += 1;
                if db_count >= bucket_samples {
                    let rms = (db_sq_sum / db_count as f64).sqrt() as f32;
                    let db = (20.0 * rms.max(1e-3).log10()).clamp(-60.0, 0.0);
                    audio_db.push(db);
                    db_sq_sum = 0.0;
                    db_count = 0;
                }
                if abs_s > wave_peak {
                    wave_peak = abs_s;
                }
                wave_count += 1;
                if wave_count >= wave_bucket_samples {
                    raw_wave_peaks.push(wave_peak);
                    wave_peak = 0.0;
                    wave_count = 0;
                }
                total_samples += 1;
                slice_start = 1;
            }
        }

        let rem = n - slice_start;
        let full_pairs = rem / AUDIO_BYTES_PER_SAMPLE;
        let consumed = full_pairs * AUDIO_BYTES_PER_SAMPLE;
        for chunk in buf[slice_start..slice_start + consumed].as_chunks::<2>().0 {
            let sample = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0;
            let abs_s = sample.abs();
            db_sq_sum += (sample as f64) * (sample as f64);
            db_count += 1;
            if db_count >= bucket_samples {
                let rms = (db_sq_sum / db_count as f64).sqrt() as f32;
                let db = (20.0 * rms.max(1e-3).log10()).clamp(-60.0, 0.0);
                audio_db.push(db);
                db_sq_sum = 0.0;
                db_count = 0;
            }
            if abs_s > wave_peak {
                wave_peak = abs_s;
            }
            wave_count += 1;
            if wave_count >= wave_bucket_samples {
                raw_wave_peaks.push(wave_peak);
                wave_peak = 0.0;
                wave_count = 0;
            }
            total_samples += 1;
        }
        if slice_start + consumed < n {
            leftover = Some(buf[n - 1]);
        }

        if last_emit.elapsed().as_millis() >= 250 {
            let ratio = (total_samples as f64 / expected_audio_samples).clamp(0.0, 1.0);
            let pct = 2.0 + ratio * 13.0;
            emit_progress(
                app,
                &file_path_str,
                cache_key,
                pct,
                "audio",
                format!("Đang phân tích sóng âm ({}%)...", (ratio * 100.0).round() as u32),
            );
            last_emit = Instant::now();
        }
    }

    if db_count > 0 {
        let rms = (db_sq_sum / db_count as f64).sqrt() as f32;
        let db = (20.0 * rms.max(1e-3).log10()).clamp(-60.0, 0.0);
        audio_db.push(db);
    }
    if wave_count > 0 {
        raw_wave_peaks.push(wave_peak);
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Lỗi chờ tiến trình FFmpeg (âm thanh): {}", e))?;
    let stderr_text = match stderr_handle {
        Some(h) => h.await.unwrap_or_default(),
        None => String::new(),
    };
    if !status.success() {
        if !stderr_text.trim().is_empty() {
            return Err(format!("FFmpeg lỗi khi phân tích âm thanh: {}", stderr_text.trim()));
        }
        return Err("FFmpeg thất bại khi phân tích âm thanh.".to_string());
    }

    let waveform_peaks = downsample_waveform_peaks(&raw_wave_peaks, target_waveform_bars);
    Ok((audio_db, waveform_peaks))
}

#[allow(clippy::too_many_arguments)]
async fn run_visual_pass(
    ffmpeg_path: &Path,
    file_path: &Path,
    duration_secs: f64,
    interval_secs: f64,
    cache_key: &str,
    work_dir: &Path,
    app: Option<&AppHandle>,
    cancel_rx: &mut watch::Receiver<bool>,
) -> Result<(Vec<f32>, Vec<f32>, Vec<bool>, usize), String> {
    let escaped_dir = work_dir.to_string_lossy().replace('%', "%%");
    let sprite_pattern = PathBuf::from(escaped_dir).join("sprite_%03d.jpg");
    let expected_frames = (duration_secs / interval_secs).ceil().max(1.0);

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    apply_low_priority_no_window_tokio(&mut cmd);
    cmd.args(build_visual_args(file_path, interval_secs, &sprite_pattern))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không khởi chạy được FFmpeg (hình ảnh): {}", e))?;
    crate::tools::assign_child_to_app_job(&child);
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Không mở được luồng dữ liệu hình ảnh FFmpeg.".to_string())?;
    let stderr_handle = spawn_bounded_stderr_reader(child.stderr.take());

    let mut motion_scores: Vec<f32> = Vec::new();
    let mut scene_change_scores: Vec<f32> = Vec::new();
    let mut freeze_flags: Vec<bool> = Vec::new();
    let mut prev_frame: Option<Vec<u8>> = None;
    let mut curr_frame = vec![0u8; GRAY_FRAME_BYTES];
    let mut read_buf = vec![0u8; GRAY_FRAME_BYTES * 8];
    let mut filled: usize = 0;
    let mut last_emit = Instant::now();
    let file_path_str = file_path.to_string_lossy().to_string();
    const PASS_STALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

    loop {
        if *cancel_rx.borrow() {
            crate::tools::kill_process_tree(&mut child).await;
            if let Some(h) = stderr_handle {
                let _ = h.await;
            }
            return Err("Đã hủy quét video.".to_string());
        }

        let read_res = tokio::select! {
            r = tokio::time::timeout(PASS_STALL_TIMEOUT, stdout.read(&mut read_buf)) => {
                match r {
                    Ok(inner) => inner,
                    Err(_) => {
                        crate::tools::kill_process_tree(&mut child).await;
                        if let Some(h) = stderr_handle {
                            let _ = h.await;
                        }
                        return Err("FFmpeg quét hình ảnh không phản hồi trong 3 phút.".to_string());
                    }
                }
            }
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    crate::tools::kill_process_tree(&mut child).await;
                    if let Some(h) = stderr_handle {
                        let _ = h.await;
                    }
                    return Err("Đã hủy quét video.".to_string());
                }
                continue;
            }
        };

        let n = match read_res {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                crate::tools::kill_process_tree(&mut child).await;
                if let Some(h) = stderr_handle {
                    let _ = h.await;
                }
                return Err(format!("Lỗi đọc khung hình phân tích: {}", e));
            }
        };

        let mut offset = 0usize;
        while offset < n {
            let need = GRAY_FRAME_BYTES - filled;
            let take = need.min(n - offset);
            curr_frame[filled..filled + take].copy_from_slice(&read_buf[offset..offset + take]);
            filled += take;
            offset += take;

            if filled == GRAY_FRAME_BYTES {
                let metrics = compute_frame_metrics(prev_frame.as_deref(), &curr_frame);
                motion_scores.push(metrics.motion_score);
                scene_change_scores.push(metrics.scene_change_score);
                freeze_flags.push(metrics.freeze_flag);
                prev_frame = Some(curr_frame.clone());
                filled = 0;

                if last_emit.elapsed().as_millis() >= 250 {
                    let count = motion_scores.len();
                    let ratio = (count as f64 / expected_frames).clamp(0.0, 1.0);
                    let pct = 15.0 + ratio * 83.0;
                    emit_progress(
                        app,
                        &file_path_str,
                        cache_key,
                        pct,
                        "visual",
                        format!(
                            "Đang quét hình ảnh & tạo lưới cảnh ({}/{} mẫu)...",
                            count,
                            expected_frames.round() as usize
                        ),
                    );
                    last_emit = Instant::now();
                }
            }
        }
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Lỗi chờ tiến trình FFmpeg (hình ảnh): {}", e))?;
    let stderr_text = match stderr_handle {
        Some(h) => h.await.unwrap_or_default(),
        None => String::new(),
    };
    if !status.success() {
        if !stderr_text.trim().is_empty() {
            return Err(format!("FFmpeg lỗi khi quét hình ảnh: {}", stderr_text.trim()));
        }
        return Err("FFmpeg thất bại khi quét hình ảnh.".to_string());
    }

    if motion_scores.len() >= 2 {
        motion_scores[0] = motion_scores[1];
        scene_change_scores[0] = scene_change_scores[1];
    }
    if freeze_flags.len() >= 2 {
        freeze_flags[0] = freeze_flags[1];
    }

    let sample_count = motion_scores.len();
    Ok((motion_scores, scene_change_scores, freeze_flags, sample_count))
}

fn parse_sprite_sheet_index(name: &str) -> u32 {
    name.strip_prefix("sprite_")
        .and_then(|s| s.strip_suffix(".jpg"))
        .and_then(|d| d.parse::<u32>().ok())
        .unwrap_or(u32::MAX)
}

fn collect_sprite_sheets(work_dir: &Path, total_frames: usize) -> Vec<SpriteSheetInfo> {
    if total_frames == 0 {
        return Vec::new();
    }
    let mut sheet_names: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(work_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if is_valid_sprite_filename(&name) && entry.path().is_file() {
                sheet_names.push(name);
            }
        }
    }
    sheet_names.sort_by(|a, b| {
        parse_sprite_sheet_index(a)
            .cmp(&parse_sprite_sheet_index(b))
            .then_with(|| a.cmp(b))
    });

    let total_sheets = sheet_names.len();
    sheet_names
        .into_iter()
        .enumerate()
        .map(|(idx, file_name)| {
            let remaining = total_frames.saturating_sub(idx * SPRITE_FRAMES_PER_SHEET as usize);
            let frame_count = if idx + 1 == total_sheets {
                (remaining as u32).clamp(1, SPRITE_FRAMES_PER_SHEET)
            } else {
                SPRITE_FRAMES_PER_SHEET
            };
            SpriteSheetInfo {
                file_name,
                cols: SPRITE_COLS,
                rows: SPRITE_ROWS,
                thumb_width: THUMB_WIDTH,
                thumb_height: THUMB_HEIGHT,
                frame_count,
            }
        })
        .collect()
}

pub async fn analyze_video_file(
    app: Option<&AppHandle>,
    ffmpeg_path: &Path,
    app_data_dir: &Path,
    file_path: &Path,
    force_rescan: bool,
    mut cancel_rx: watch::Receiver<bool>,
) -> Result<VideoAnalysisResult, String> {
    if !file_path.is_file() {
        return Err(format!("Không tìm thấy tệp video: {}", file_path.display()));
    }

    if !force_rescan {
        let app_data_owned = app_data_dir.to_path_buf();
        let file_owned = file_path.to_path_buf();
        if let Ok(Some(cached)) = tokio::task::spawn_blocking(move || {
            try_load_cached_analysis(&app_data_owned, &file_owned)
        })
        .await
        {
            emit_progress(
                app,
                &cached.file_path,
                &cached.cache_key,
                100.0,
                "done",
                "Đã tải kết quả phân tích từ bộ nhớ đệm.",
            );
            return Ok(cached);
        }
    }

    let file_for_key = file_path.to_path_buf();
    let cache_key = tokio::task::spawn_blocking(move || compute_analysis_cache_key(&file_for_key))
        .await
        .map_err(|e| format!("Lỗi đọc thông tin tệp: {}", e))??;
    let cache_root = analysis_cache_root(app_data_dir);
    let final_dir = cache_root.join(&cache_key);
    let temp_dir = cache_root.join(format!("{}.tmp_{}", cache_key, uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&temp_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục cache phân tích: {}", e))?;

    let file_path_str = file_path.to_string_lossy().to_string();
    emit_progress(
        app,
        &file_path_str,
        &cache_key,
        1.0,
        "probe",
        "Đang đọc thông tin video...",
    );

    let probed = match probe_media_file(ffmpeg_path, file_path).await {
        Ok(p) => p,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(e);
        }
    };

    let duration_secs = probed.duration_secs.max(0.1);
    let interval_secs = choose_sample_interval(duration_secs);
    let mut audio_available = probed.has_audio;

    let (mut audio_db, waveform_peaks) = if probed.has_audio {
        emit_progress(
            app,
            &file_path_str,
            &cache_key,
            2.0,
            "audio",
            "Đang phân tích sóng âm & khoảng lặng...",
        );
        match run_audio_pass(
            ffmpeg_path,
            file_path,
            duration_secs,
            interval_secs,
            &cache_key,
            app,
            &mut cancel_rx,
        )
        .await
        {
            Ok(res) => res,
            Err(e) => {
                if *cancel_rx.borrow() {
                    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
                    return Err(e);
                }
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Editor,
                        "analysis_audio_fallback",
                        format!("Bỏ qua phân tích âm thanh lỗi cho '{}'", file_path.display()),
                    )
                    .details(e),
                );
                audio_available = false;
                (Vec::new(), Vec::new())
            }
        }
    } else {
        (Vec::new(), Vec::new())
    };

    emit_progress(
        app,
        &file_path_str,
        &cache_key,
        15.0,
        "visual",
        "Đang quét hình ảnh & tạo lưới cảnh...",
    );

    let (motion_scores, scene_change_scores, freeze_flags, sample_count) = match run_visual_pass(
        ffmpeg_path,
        file_path,
        duration_secs,
        interval_secs,
        &cache_key,
        &temp_dir,
        app,
        &mut cancel_rx,
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(e);
        }
    };

    if sample_count == 0 {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err("Không trích xuất được khung hình nào để phân tích.".to_string());
    }

    if !audio_available {
        audio_db = vec![-60.0; sample_count];
    } else if audio_db.len() < sample_count {
        audio_db.resize(sample_count, -60.0);
    } else if audio_db.len() > sample_count {
        audio_db.truncate(sample_count);
    }

    let temp_dir_for_sprites = temp_dir.clone();
    let sprites = tokio::task::spawn_blocking(move || {
        collect_sprite_sheets(&temp_dir_for_sprites, sample_count)
    })
    .await
    .unwrap_or_default();
    if sprites.is_empty() {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err("Không tạo được ảnh lưới cảnh (sprite sheet).".to_string());
    }

    let result = VideoAnalysisResult {
        schema_version: ANALYSIS_SCHEMA_VERSION,
        cache_key: cache_key.clone(),
        file_path: file_path_str.clone(),
        duration_secs,
        sample_interval_secs: interval_secs,
        sample_count,
        motion_scores,
        scene_change_scores,
        freeze_flags,
        audio_db,
        waveform_peaks,
        person_scores: None,
        sprites,
        has_audio: audio_available,
        from_cache: false,
        analyzed_at: chrono::Utc::now().to_rfc3339(),
    };

    let json_bytes = match serde_json::to_vec(&result) {
        Ok(b) => b,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&temp_dir).await;
            return Err(format!("Lỗi mã hóa kết quả phân tích: {}", e));
        }
    };
    let json_tmp = temp_dir.join("analysis_v1.json.tmp");
    let json_name = temp_dir.join("analysis_v1.json");
    if let Err(e) = tokio::fs::write(&json_tmp, json_bytes).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(format!("Không ghi được file cache phân tích: {}", e));
    }
    if let Err(e) = crate::recorder::rename_with_windows_retry(&json_tmp, &json_name).await {
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(format!("Không hoàn tất được file cache phân tích: {}", e));
    }

    // Atomic cache directory swap so readers never observe a half-deleted cache folder.
    let backup_dir = cache_root.join(format!("{}.old_{}", cache_key, uuid::Uuid::new_v4()));
    let moved_old = if final_dir.exists() {
        match crate::recorder::rename_with_windows_retry(&final_dir, &backup_dir).await {
            Ok(()) => true,
            Err(e) => {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Editor,
                        "analysis_cache_swap_warn",
                        "Không thể di chuyển thư mục cache phân tích cũ sang vị trí tạm.",
                    )
                    .details(e.to_string()),
                );
                false
            }
        }
    } else {
        false
    };

    if let Err(e) = crate::recorder::rename_with_windows_retry(&temp_dir, &final_dir).await {
        if moved_old {
            let _ = crate::recorder::rename_with_windows_retry(&backup_dir, &final_dir).await;
        }
        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
        return Err(format!("Không lưu được thư mục cache phân tích: {}", e));
    }
    if moved_old {
        let _ = tokio::fs::remove_dir_all(&backup_dir).await;
    }

    emit_progress(
        app,
        &file_path_str,
        &cache_key,
        100.0,
        "done",
        "Phân tích video hoàn tất!",
    );

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_sample_interval_scales_with_duration() {
        assert_eq!(choose_sample_interval(60.0), 1.0);
        assert_eq!(choose_sample_interval(900.0), 1.0);
        assert_eq!(choose_sample_interval(1800.0), 2.0);
        assert_eq!(choose_sample_interval(7200.0), 3.0);
        assert_eq!(choose_sample_interval(14400.0), 4.0);
        assert!(choose_sample_interval(18000.0) >= 5.0);
    }

    #[test]
    fn frame_metrics_detect_solid_static_motion_and_cut() {
        let solid = vec![16u8; GRAY_FRAME_BYTES];
        let solid_metrics = compute_frame_metrics(None, &solid);
        assert!(solid_metrics.freeze_flag);
        assert!(solid_metrics.luma_std < 6.0);

        let mut base = vec![0u8; GRAY_FRAME_BYTES];
        for (i, px) in base.iter_mut().enumerate() {
            *px = ((i * 7) % 256) as u8;
        }
        let same_metrics = compute_frame_metrics(Some(&base), &base);
        assert!(same_metrics.freeze_flag);
        assert_eq!(same_metrics.motion_score, 0.0);

        let mut slight = base.clone();
        for (i, px) in slight.iter_mut().enumerate() {
            if i % 3 == 0 {
                *px = px.saturating_add(30);
            }
        }
        let motion_metrics = compute_frame_metrics(Some(&base), &slight);
        assert!(!motion_metrics.freeze_flag);
        assert!(motion_metrics.motion_score > 0.2);

        let inverted: Vec<u8> = base.iter().map(|&b| 255 - b).collect();
        let cut_metrics = compute_frame_metrics(Some(&base), &inverted);
        assert!(!cut_metrics.freeze_flag);
        assert!(cut_metrics.scene_change_score > 0.7);
    }

    #[test]
    fn downsamples_waveform_peaks_accurately() {
        let raw = vec![0.1, 0.9, 0.2, 0.3, 0.5, 0.4];
        let bars = downsample_waveform_peaks(&raw, 3);
        assert_eq!(bars, vec![90, 30, 50]);
    }

    #[test]
    fn validates_cache_keys_and_sprite_filenames_strictly() {
        assert!(is_valid_analysis_cache_key("0123456789abcdef01234567"));
        assert!(!is_valid_analysis_cache_key("../etc/passwd"));
        assert!(!is_valid_analysis_cache_key("0123456789ABCDEF01234567"));
        assert!(!is_valid_analysis_cache_key("short"));

        assert!(is_valid_sprite_filename("sprite_000.jpg"));
        assert!(is_valid_sprite_filename("sprite_0123.jpg"));
        assert!(!is_valid_sprite_filename("../sprite_000.jpg"));
        assert!(!is_valid_sprite_filename("sprite_0.jpg"));
        assert!(!is_valid_sprite_filename("sprite_000.png"));
    }

    #[tokio::test]
    async fn end_to_end_analysis_and_cache_when_ffmpeg_available() {
        let ffmpeg_probe = std::process::Command::new("ffmpeg")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !matches!(ffmpeg_probe, Ok(s) if s.success()) {
            return;
        }

        let tmp_dir = std::env::temp_dir().join(format!("sv_analysis_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let sample_mp4 = tmp_dir.join("synthetic.mp4");
        let gen_status = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=15:duration=6",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=6",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&sample_mp4)
            .status()
            .unwrap();
        assert!(gen_status.success());

        let app_data_dir = tmp_dir.join("appdata");
        std::fs::create_dir_all(&app_data_dir).unwrap();
        let (_tx, rx) = watch::channel(false);
        let result = analyze_video_file(
            None,
            Path::new("ffmpeg"),
            &app_data_dir,
            &sample_mp4,
            false,
            rx,
        )
        .await
        .expect("analysis should succeed");

        assert!(!result.from_cache);
        assert!(result.sample_count >= 5);
        assert_eq!(result.motion_scores.len(), result.sample_count);
        assert_eq!(result.audio_db.len(), result.sample_count);
        assert!(!result.waveform_peaks.is_empty());
        assert!(!result.sprites.is_empty());
        assert!(result.person_scores.is_none());

        let cached = try_load_cached_analysis(&app_data_dir, &sample_mp4)
            .expect("cache should load cleanly");
        assert!(cached.from_cache);
        assert_eq!(cached.cache_key, result.cache_key);
        assert_eq!(cached.sample_count, result.sample_count);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
