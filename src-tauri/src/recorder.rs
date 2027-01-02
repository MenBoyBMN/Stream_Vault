use crate::models::{Platform, PlatformConfig};
use crate::resolver::{
    build_ytdlp_common_network_args, build_ytdlp_format_spec_for_platform, ResolvedStream,
};
use crate::tools::{apply_no_window_std, apply_no_window_tokio, resolve_ffprobe_path_from_ffmpeg};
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
    #[serde(default)]
    pub stream_title: Option<String>,
    #[serde(default)]
    pub peak_viewers: Option<u64>,
    #[serde(default)]
    pub min_segment_num: u32,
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

/// Returns non-empty `seg_XXXXX.ts` segments with number `>= min_seg_num`, sorted ascending,
/// surfacing `read_dir` I/O errors so callers never delete a session on transient failures.
pub fn try_collect_non_empty_segments_from(
    session_dir: &Path,
    min_seg_num: u32,
) -> Result<Vec<(u32, PathBuf, u64)>, String> {
    let entries = std::fs::read_dir(session_dir)
        .map_err(|e| format!("Không đọc được thư mục phiên tạm {}: {}", session_dir.display(), e))?;
    let mut segments: Vec<(u32, PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if let Some(num_str) = name_str
            .strip_prefix("seg_")
            .and_then(|s| s.strip_suffix(".ts"))
        {
            if let Ok(num) = num_str.parse::<u32>() {
                if num < min_seg_num {
                    continue;
                }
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
    Ok(segments)
}

/// Returns non-empty `seg_XXXXX.ts` segments sorted by ascending segment number,
/// surfacing `read_dir` I/O errors so callers never delete a session on transient failures.
pub fn try_collect_non_empty_segments(session_dir: &Path) -> Result<Vec<(u32, PathBuf, u64)>, String> {
    try_collect_non_empty_segments_from(session_dir, 0)
}

/// Computes bytes, estimated duration (4s/seg), and highest closed segment number
/// for the current Auto-Split part (`num >= split_start_seg`).
#[cfg(test)]
pub fn compute_current_part_metrics(
    session_dir: &Path,
    split_start_seg: u32,
) -> (u64, u64, Option<u32>) {
    let segs = try_collect_non_empty_segments_from(session_dir, split_start_seg).unwrap_or_default();
    let total_bytes: u64 = segs.iter().map(|(_, _, sz)| *sz).sum();
    let est_secs = (segs.len() as u64) * 4;
    let highest = segs.last().map(|(num, _, _)| *num);
    (total_bytes, est_secs, highest)
}

/// Hard-links (or copies as fallback) closed non-empty segments in `[start_seg, end_seg_exclusive)`
/// from `src_dir` into `staging_dir` AND writes a sliced VOD `index.m3u8` preserving `#EXTINF`
/// durations and `#EXT-X-DISCONTINUITY` boundaries so Auto-Split finalizes cleanly.
pub fn stage_segments_for_split(
    src_dir: &Path,
    staging_dir: &Path,
    start_seg: u32,
    end_seg_exclusive: u32,
) -> Result<(usize, u64, Vec<PathBuf>), String> {
    if end_seg_exclusive <= start_seg {
        return Ok((0, 0, Vec::new()));
    }
    std::fs::create_dir_all(staging_dir)
        .map_err(|e| format!("Không tạo được thư mục tạm chia file: {}", e))?;
    let all = try_collect_non_empty_segments_from(src_dir, start_seg)?;
    let mut staged_count = 0usize;
    let mut total_bytes = 0u64;
    let mut original_paths = Vec::new();
    let mut staged_names = std::collections::HashSet::new();
    for (num, path, len) in all {
        if num >= end_seg_exclusive {
            break;
        }
        let Some(fname) = path.file_name() else {
            continue;
        };
        let dst = staging_dir.join(fname);
        if std::fs::hard_link(&path, &dst).is_err() {
            std::fs::copy(&path, &dst).map_err(|e| {
                format!(
                    "Không sao chép được segment {} để chia file: {}",
                    path.display(),
                    e
                )
            })?;
        }
        staged_names.insert(fname.to_string_lossy().to_string());
        staged_count += 1;
        total_bytes = total_bytes.saturating_add(len);
        original_paths.push(path);
    }

    if staged_count > 0 {
        let src_playlist = src_dir.join("index.m3u8");
        let mut raw_playlist = None;
        for attempt in 0..4 {
            match std::fs::read_to_string(&src_playlist) {
                Ok(content) => {
                    raw_playlist = Some(content);
                    break;
                }
                Err(_) if attempt < 3 => {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
                Err(_) => break,
            }
        }
        if let Some(content) = raw_playlist {
            if let Some(sliced) = slice_m3u8_for_segments(&content, &staged_names) {
                let _ = std::fs::write(staging_dir.join("index.m3u8"), sliced.as_bytes());
            }
        }
    }

    Ok((staged_count, total_bytes, original_paths))
}

fn slice_m3u8_for_segments(
    playlist_content: &str,
    allowed_names: &std::collections::HashSet<String>,
) -> Option<String> {
    if allowed_names.is_empty() {
        return None;
    }
    let mut version = "3".to_string();
    let mut target_dur = 4u64;
    let mut pending_extinf: Option<String> = None;
    let mut pending_discont = false;
    let mut entries: Vec<(bool, Option<String>, String)> = Vec::new();
    let mut max_dur = 4.0f64;

    for line in playlist_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(v) = trimmed.strip_prefix("#EXT-X-VERSION:") {
            if !v.trim().is_empty() {
                version = v.trim().to_string();
            }
            continue;
        }
        if let Some(td) = trimmed.strip_prefix("#EXT-X-TARGETDURATION:") {
            if let Ok(parsed) = td.trim().parse::<u64>() {
                target_dur = parsed.max(1);
            }
            continue;
        }
        if trimmed == "#EXT-X-DISCONTINUITY" {
            if !entries.is_empty() {
                pending_discont = true;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#EXTINF:") {
            if let Some(d) = rest
                .split(',')
                .next()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|d| d.is_finite() && *d > 0.0)
            {
                if d > max_dur {
                    max_dur = d;
                }
            }
            pending_extinf = Some(trimmed.to_string());
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        let seg_name = Path::new(trimmed)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| trimmed.to_string());
        if allowed_names.contains(&seg_name) {
            entries.push((pending_discont, pending_extinf.take(), seg_name));
            pending_discont = false;
        } else {
            pending_extinf = None;
        }
    }

    if entries.is_empty() {
        return None;
    }

    let final_target = target_dur.max(max_dur.ceil() as u64).max(4);
    let mut out = format!(
        "#EXTM3U\n#EXT-X-VERSION:{}\n#EXT-X-TARGETDURATION:{}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n",
        version, final_target
    );
    for (discont, extinf, name) in entries {
        if discont {
            out.push_str("#EXT-X-DISCONTINUITY\n");
        }
        if let Some(e) = extinf {
            out.push_str(&e);
            out.push('\n');
        } else {
            out.push_str("#EXTINF:4.000000,\n");
        }
        out.push_str(&name);
        out.push('\n');
    }
    out.push_str("#EXT-X-ENDLIST\n");
    Some(out)
}

/// Returns non-empty `seg_XXXXX.ts` segments sorted by ascending segment number.
pub fn collect_non_empty_segments(session_dir: &Path) -> Vec<(u32, PathBuf, u64)> {
    try_collect_non_empty_segments(session_dir).unwrap_or_default()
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

#[derive(Debug, Clone, Default)]
pub struct SessionMetricsTracker {
    pub settled_bytes: u64,
    pub pruned_bytes: u64,
    pub settled_count: u32,
    pub next_seg_num: u32,
    pub last_full_scan_at: Option<DateTime<Utc>>,
    pub last_advance_at: Option<DateTime<Utc>>,
    pub current_part_bytes: u64,
    pub part_start_seg: u32,
    pub highest_seg_num: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct FinalizedMedia {
    pub path: PathBuf,
    pub duration_secs: u64,
    #[allow(dead_code)]
    pub width: u32,
    pub height: u32,
    pub file_size_bytes: u64,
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
    #[allow(dead_code)]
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
    pub grace_target_status: Option<crate::models::ChannelStatus>,
    pub consecutive_zero_byte_exits: u32,
    pub last_recorded_bytes: u64,
    pub last_progress_bytes: u64,
    pub last_progress_at: DateTime<Utc>,
    pub metrics_tracker: SessionMetricsTracker,
    pub last_screenshot_attempt_at: Option<DateTime<Utc>>,
    pub last_screenshot_segment: Option<String>,
    pub last_relay_verify_at: Option<DateTime<Utc>>,
    pub offline_or_private_streak: u8,
    pub pipeline_generation: u64,
    pub split_start_seg: u32,
    pub split_started_at: DateTime<Utc>,
    pub split_in_flight: bool,
    pub stop_in_flight: bool,
    pub stop_done_rx: Option<tokio::sync::watch::Receiver<bool>>,
    pub feeder_exited_at: Option<DateTime<Utc>>,
    pub stream_title: Option<String>,
    pub peak_viewers: Option<u64>,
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

pub fn find_latest_segment_fast(
    session_dir: &Path,
    highest_hint: Option<u32>,
) -> Option<(String, PathBuf)> {
    if let Some(hint) = highest_hint {
        // If `hint + 2` exists, the writer jumped ahead; fall back to full scan for the true frontier.
        let jump_path = session_dir.join(format!("seg_{:05}.ts", hint.saturating_add(2)));
        let jumped = std::fs::metadata(&jump_path)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false);
        if !jumped {
            for candidate_num in [hint.saturating_add(1), hint, hint.saturating_sub(1)] {
                let name = format!("seg_{:05}.ts", candidate_num);
                let path = session_dir.join(&name);
                if let Ok(meta) = std::fs::metadata(&path) {
                    if meta.is_file() && meta.len() > 0 {
                        return Some((name, path));
                    }
                }
            }
        }
    }
    find_latest_segment(session_dir)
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
                let is_valid = entry
                    .metadata()
                    .map(|m| m.is_file() && m.len() > 0)
                    .unwrap_or(false);
                if !is_valid {
                    continue;
                }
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
                let is_file = entry
                    .metadata()
                    .map(|m| m.is_file())
                    .unwrap_or(false);
                if !is_file {
                    continue;
                }
                let next = num.saturating_add(1);
                if next > max_plus_one {
                    max_plus_one = next;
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

/// O(1) amortized incremental metrics update for active 20h+ recording sessions.
/// Returns `(completed_bytes_monotonic, est_duration_secs, completed_seg_count, total_progress_bytes_monotonic)`.
pub fn update_session_metrics_incremental(
    session_dir: &Path,
    tracker: &mut SessionMetricsTracker,
) -> (u64, u64, u32, u64) {
    let now = Utc::now();
    let needs_initial_scan = tracker.last_full_scan_at.is_none();
    let mut advanced = false;

    if !needs_initial_scan {
        for _ in 0..64 {
            let seg_path = session_dir.join(format!("seg_{:05}.ts", tracker.next_seg_num));
            match std::fs::metadata(&seg_path) {
                Ok(meta) if meta.is_file() && meta.len() > 0 => {
                    let len = meta.len();
                    tracker.settled_bytes = tracker.settled_bytes.saturating_add(len);
                    tracker.settled_count = tracker.settled_count.saturating_add(1);
                    if tracker.next_seg_num >= tracker.part_start_seg {
                        tracker.current_part_bytes = tracker.current_part_bytes.saturating_add(len);
                    }
                    tracker.highest_seg_num = Some(
                        tracker
                            .highest_seg_num
                            .map_or(tracker.next_seg_num, |h| h.max(tracker.next_seg_num)),
                    );
                    tracker.next_seg_num = tracker.next_seg_num.saturating_add(1);
                    tracker.last_advance_at = Some(now);
                    advanced = true;
                }
                _ => break,
            }
        }
    }

    // Only trigger a full directory rescan on initial attach, when truly stalled (>=45s since last segment),
    // or when explicitly overdue (>=60s since last full scan to discover reconnect numbering gaps).
    let stalled_rescan_due = tracker
        .last_advance_at
        .map(|t| (now - t).num_seconds() >= 45)
        .unwrap_or(false)
        || tracker
            .last_full_scan_at
            .map(|t| (now - t).num_seconds() >= 60)
            .unwrap_or(true);
    let last_scan_gap_ok = tracker
        .last_full_scan_at
        .map(|t| (now - t).num_seconds() >= 30)
        .unwrap_or(true);

    if needs_initial_scan || (!advanced && stalled_rescan_due && last_scan_gap_ok) {
        let segs = collect_non_empty_segments(session_dir);
        let mut total_bytes: u64 = 0;
        let mut part_bytes: u64 = 0;
        let mut max_plus_one: u32 = tracker.part_start_seg;
        let mut highest: Option<u32> = None;
        for (num, _, len) in &segs {
            // Skip pre-split segments already accounted for in `pruned_bytes` while awaiting deletion.
            if *num < tracker.part_start_seg {
                continue;
            }
            total_bytes = total_bytes.saturating_add(*len);
            part_bytes = part_bytes.saturating_add(*len);
            highest = Some(highest.map_or(*num, |h| h.max(*num)));
            if num.saturating_add(1) > max_plus_one {
                max_plus_one = num.saturating_add(1);
            }
        }
        tracker.settled_bytes = total_bytes;
        tracker.current_part_bytes = part_bytes;
        tracker.highest_seg_num = highest;
        tracker.settled_count = segs.len() as u32;
        tracker.next_seg_num = max_plus_one;
        tracker.last_full_scan_at = Some(now);
        if needs_initial_scan && !segs.is_empty() {
            tracker.last_advance_at = Some(now);
        }
    }

    let mut in_progress_tmp_bytes: u64 = 0;
    let mut tmp_candidates = vec![tracker.next_seg_num];
    if tracker.next_seg_num > 0 {
        tmp_candidates.push(tracker.next_seg_num.saturating_sub(1));
    }
    for n in tmp_candidates {
        let tmp_path = session_dir.join(format!("seg_{:05}.ts.tmp", n));
        if let Ok(meta) = std::fs::metadata(&tmp_path) {
            if meta.is_file() {
                in_progress_tmp_bytes = in_progress_tmp_bytes.saturating_add(meta.len());
            }
        }
    }

    let monotonic_bytes = tracker.settled_bytes.saturating_add(tracker.pruned_bytes);
    let est_duration_secs = (tracker.settled_count as u64).saturating_mul(4);
    let total_progress_bytes = monotonic_bytes.saturating_add(in_progress_tmp_bytes);
    (
        monotonic_bytes,
        est_duration_secs,
        tracker.settled_count,
        total_progress_bytes,
    )
}

/// Reads exact duration from `index.m3u8` `#EXTINF:` entries.
/// Only call this after FFmpeg recording processes for `session_dir` have stopped.
#[cfg(test)]
pub fn read_playlist_duration_secs(session_dir: &Path) -> u64 {
    read_playlist_duration_secs_from(session_dir, 0)
}

/// Reads exact duration from `index.m3u8` `#EXTINF:` entries, optionally filtering
/// to segments numbered `>= min_seg_num` (so post-split tails exclude earlier parts).
/// Only call this after FFmpeg recording processes for `session_dir` have stopped
/// (or on an immutable Auto-Split staging directory).
pub fn read_playlist_duration_secs_from(session_dir: &Path, min_seg_num: u32) -> u64 {
    let mut duration_secs_f64: f64 = 0.0;
    let playlist_path = session_dir.join("index.m3u8");
    if let Ok(content) = std::fs::read_to_string(&playlist_path) {
        let mut pending_dur: Option<f64> = None;
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("#EXTINF:") {
                pending_dur = rest
                    .split(',')
                    .next()
                    .and_then(|dur_str| dur_str.trim().parse::<f64>().ok())
                    .filter(|d| d.is_finite() && *d > 0.0);
                continue;
            }
            if trimmed.starts_with('#') {
                continue;
            }
            if let Some(d) = pending_dur.take() {
                let included = if min_seg_num == 0 {
                    true
                } else {
                    trimmed
                        .strip_prefix("seg_")
                        .and_then(|s| s.strip_suffix(".ts"))
                        .and_then(|s| s.parse::<u32>().ok())
                        .is_some_and(|num| num >= min_seg_num)
                };
                if included {
                    duration_secs_f64 += d;
                }
            }
        }
        if min_seg_num == 0 {
            if let Some(d) = pending_dur {
                duration_secs_f64 += d;
            }
        }
    }
    duration_secs_f64.round().max(0.0) as u64
}

pub fn promote_orphaned_tmp_segments(session_dir: &Path) -> usize {
    let mut promoted = 0usize;
    let Ok(entries) = std::fs::read_dir(session_dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("seg_") || !name.ends_with(".ts.tmp") {
            continue;
        }
        let target_name = &name[..name.len() - 4]; // strip ".tmp"
        let target_path = session_dir.join(target_name);
        if target_path.exists() {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if len < 188 {
            continue;
        }
        // Align partial MPEG-TS file down to 188-byte packet boundary when sync byte 0x47 is present.
        let aligned_len = len - (len % 188);
        if aligned_len < len && aligned_len >= 188 {
            if let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).open(&path) {
                use std::io::Read;
                let mut first = [0u8; 1];
                if f.read_exact(&mut first).is_ok() && first[0] == 0x47 {
                    let _ = f.set_len(aligned_len);
                }
            }
        }
        let mut renamed = false;
        for attempt in 0..4 {
            if std::fs::rename(&path, &target_path).is_ok() {
                renamed = true;
                break;
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(80 * (attempt + 1) as u64));
            }
        }
        if renamed {
            promoted += 1;
            crate::logger::info(&format!(
                "Promoted orphaned tmp segment ({} bytes): {} -> {}",
                aligned_len, name, target_name
            ));
        }
    }
    promoted
}

#[derive(Debug, Clone, Copy, Default)]
struct FfmpegHlsCaps {
    extension_picky: bool,
    allowed_segment_extensions: bool,
}

fn detect_ffmpeg_hls_caps_uncached(ffmpeg_path: &Path) -> FfmpegHlsCaps {
    let mut cmd = std::process::Command::new(ffmpeg_path);
    cmd.args(["-hide_banner", "-h", "demuxer=hls"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_no_window_std(&mut cmd);
    let Ok(mut child) = cmd.spawn() else {
        return FfmpegHlsCaps::default();
    };
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut s) = stdout_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut s) = stderr_pipe {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let exited = loop {
        match child.try_wait() {
            Ok(Some(_)) => break true,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    if !exited {
        return FfmpegHlsCaps::default();
    }
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    FfmpegHlsCaps {
        extension_picky: combined.contains("-extension_picky"),
        allowed_segment_extensions: combined.contains("-allowed_segment_extensions"),
    }
}

fn cached_ffmpeg_hls_caps(ffmpeg_path: Option<&Path>) -> FfmpegHlsCaps {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<PathBuf, FfmpegHlsCaps>>,
    > = std::sync::OnceLock::new();
    let Some(path) = ffmpeg_path else {
        return FfmpegHlsCaps::default();
    };
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(&caps) = guard.get(path) {
            return caps;
        }
    }
    let caps = detect_ffmpeg_hls_caps_uncached(path);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(path.to_path_buf(), caps);
    }
    caps
}

fn push_input_args_with_caps(
    args: &mut Vec<String>,
    url: &str,
    headers: &std::collections::HashMap<String, String>,
    proxy_url: Option<&str>,
    is_hls: bool,
    is_dual_input: bool,
    hls_caps: FfmpegHlsCaps,
) {
    let lower_url = url.to_ascii_lowercase();
    let is_hls_relay = url.contains("/hls-relay/");
    let is_dash_relay = url.contains("/dash-relay/");
    let is_relay = is_hls_relay || is_dash_relay;
    let is_http = lower_url.starts_with("http://") || lower_url.starts_with("https://");
    let is_rtsp = lower_url.starts_with("rtsp://") || lower_url.starts_with("rtsps://");
    let is_rtmp = lower_url.starts_with("rtmp://") || lower_url.starts_with("rtmps://");
    let is_dash_input = is_http && (is_dash_relay || lower_url.contains(".mpd"));
    let is_hls_input =
        is_http && !is_dash_input && (is_hls_relay || is_hls || lower_url.contains(".m3u8"));

    let probe_window = if is_relay || is_dual_input {
        "4000000"
    } else {
        "5000000"
    };
    // Avoid +genpts on HLS/DASH inputs (MPEG-TS / CMAF already carry PTS; regenerating PTS from DTS
    // breaks B-frame ordering & induces VFR micro-jitter under -c copy).
    let fflags = if is_hls_input || is_dash_input {
        "+discardcorrupt"
    } else {
        "+genpts+discardcorrupt"
    };
    args.extend([
        "-fflags".to_string(),
        fflags.to_string(),
        "-err_detect".to_string(),
        "ignore_err".to_string(),
        "-analyzeduration".to_string(),
        probe_window.to_string(),
        "-probesize".to_string(),
        probe_window.to_string(),
    ]);

    if is_http {
        args.extend([
            "-reconnect".to_string(),
            "1".to_string(),
        ]);
        if !is_hls_input && !is_dash_input {
            args.extend([
                "-reconnect_streamed".to_string(),
                "1".to_string(),
            ]);
        }
        args.extend([
            "-reconnect_on_network_error".to_string(),
            "1".to_string(),
            "-reconnect_on_http_error".to_string(),
            "429,5xx".to_string(),
            "-reconnect_delay_max".to_string(),
            "5".to_string(),
            "-rw_timeout".to_string(),
            "25000000".to_string(),
        ]);
        if is_dash_input {
            args.extend([
                "-seekable".to_string(),
                "0".to_string(),
                "-allowed_extensions".to_string(),
                "ALL".to_string(),
            ]);
        }
        if is_hls_input {
            args.extend([
                "-allowed_extensions".to_string(),
                "ALL".to_string(),
            ]);
            if hls_caps.extension_picky {
                args.extend(["-extension_picky".to_string(), "0".to_string()]);
            }
            if hls_caps.allowed_segment_extensions {
                args.extend([
                    "-allowed_segment_extensions".to_string(),
                    "ALL".to_string(),
                ]);
            }
            args.extend([
                "-http_persistent".to_string(),
                "1".to_string(),
                "-seg_max_retry".to_string(),
                "3".to_string(),
                "-m3u8_hold_counters".to_string(),
                "15".to_string(),
                "-max_reload".to_string(),
                "8".to_string(),
                "-live_start_index".to_string(),
                "-3".to_string(),
            ]);
        }

        if let Some(proxy) = proxy_url {
            let p = proxy.trim();
            let p_lower = p.to_ascii_lowercase();
            if p_lower.starts_with("http://") || p_lower.starts_with("https://") {
                args.push("-http_proxy".to_string());
                args.push(p.to_string());
            }
        }

        if !headers.is_empty() {
            let mut header_lines = String::new();
            for (k, v) in headers {
                let ck = k.replace(['\r', '\n'], "");
                let cv = v.replace(['\r', '\n'], "");
                let lower_k = ck.to_ascii_lowercase();
                if matches!(
                    lower_k.as_str(),
                    "host" | "accept-encoding" | "connection" | "content-length" | "transfer-encoding"
                ) {
                    continue;
                }
                if !ck.is_empty() {
                    header_lines.push_str(&format!("{}: {}\r\n", ck, cv));
                }
            }
            if !header_lines.is_empty() {
                args.push("-headers".to_string());
                args.push(header_lines);
            }
        }
    } else if is_rtsp {
        args.extend([
            "-rtsp_transport".to_string(),
            "tcp".to_string(),
            "-timeout".to_string(),
            "25000000".to_string(),
        ]);
    } else if is_rtmp {
        args.extend(["-rw_timeout".to_string(), "25000000".to_string()]);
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
        "4096".to_string(),
        "-f".to_string(),
        "hls".to_string(),
        "-hls_segment_type".to_string(),
        "mpegts".to_string(),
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

#[cfg(test)]
pub fn build_ffmpeg_hls_args(
    stream: &ResolvedStream,
    session_dir: &Path,
    next_segment_number: u32,
    proxy_url: Option<&str>,
) -> Vec<String> {
    build_ffmpeg_hls_args_with_ffmpeg(None, stream, session_dir, next_segment_number, proxy_url)
}

pub fn build_ffmpeg_hls_args_with_ffmpeg(
    ffmpeg_path: Option<&Path>,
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

    let is_dual_input = stream.audio_url.is_some();
    let is_hls_primary = stream.is_hls
        || stream.stream_url.contains("/hls-relay/")
        || stream.stream_url.contains("/dash-relay/")
        || stream.stream_url.to_ascii_lowercase().contains(".m3u8")
        || stream.stream_url.to_ascii_lowercase().contains(".mpd");
    if is_dual_input || is_hls_primary {
        // Keep shared live broadcast timestamps (-copyts) WITHOUT -start_at_zero.
        // Also prevents FFmpeg's default 10s discontinuity collapse during single-input HLS skips.
        args.push("-copyts".to_string());
    }

    let hls_caps = cached_ffmpeg_hls_caps(ffmpeg_path);

    let video_proxy = if stream.stream_url.starts_with("http://127.0.0.1:") {
        None
    } else {
        proxy_url
    };
    push_input_args_with_caps(
        &mut args,
        &stream.stream_url,
        &stream.http_headers,
        video_proxy,
        stream.is_hls,
        is_dual_input,
        hls_caps,
    );

    if let Some(ref audio_url) = stream.audio_url {
        let a_lower = audio_url.to_ascii_lowercase();
        let audio_is_hls = a_lower.contains(".m3u8")
            || (stream.is_hls
                && !a_lower.ends_with(".mp4")
                && !a_lower.ends_with(".m4a")
                && !a_lower.ends_with(".webm")
                && !a_lower.ends_with(".flv")
                && !a_lower.ends_with(".ts"));
        let audio_proxy = if audio_url.starts_with("http://127.0.0.1:") {
            None
        } else {
            proxy_url
        };
        push_input_args_with_caps(
            &mut args,
            audio_url,
            &stream.audio_headers,
            audio_proxy,
            audio_is_hls,
            true,
            hls_caps,
        );
        args.extend([
            "-map".to_string(),
            "0:v:0".to_string(),
            "-map".to_string(),
            "1:a:0?".to_string(),
            "-max_interleave_delta".to_string(),
            "15000000".to_string(),
        ]);
    } else {
        args.extend([
            "-map".to_string(),
            "0:v:0?".to_string(),
            "-map".to_string(),
            "0:a:0?".to_string(),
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
        // Preserve native MPEG-TS PTS/B-frame ordering from `yt-dlp --hls-use-mpegts`
        // without `+genpts`, preventing VFR micro-jitter and fragment-retry A/V collapse.
        "-copyts".to_string(),
        "-fflags".to_string(),
        "+discardcorrupt".to_string(),
        "-err_detect".to_string(),
        "ignore_err".to_string(),
        "-analyzeduration".to_string(),
        "10000000".to_string(),
        "-probesize".to_string(),
        "10000000".to_string(),
        "-i".to_string(),
        "pipe:0".to_string(),
        "-map".to_string(),
        "0:v:0?".to_string(),
        "-map".to_string(),
        "0:a:0?".to_string(),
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
                    || lower.contains("not found")
                    || lower.contains("unrecognized option")
                {
                    crate::logger::warn(&format!("[{}] {}", label, trimmed));
                }
                if let Ok(mut guard) = buf.lock() {
                    if guard.len() >= 48 {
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
    if next_seg == 0 {
        let _ = tokio::fs::remove_file(session_dir.join("index.m3u8")).await;
    }
    let args = build_ffmpeg_hls_args_with_ffmpeg(Some(ffmpeg_path), stream, session_dir, next_seg, proxy_url);
    let cmd_preview = crate::activity_log::format_command_preview(
        &ffmpeg_path.to_string_lossy(),
        &args,
    );

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| {
            let msg = format!("Không khởi chạy được FFmpeg: {}", e);
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Error,
                    crate::activity_log::LogCategory::Recording,
                    "spawn_ffmpeg",
                    msg.clone(),
                )
                .error_code("FFMPEG_SPAWN_FAIL")
                .command(cmd_preview.clone()),
            );
            msg
        })?;
    crate::tools::assign_child_to_app_job(&child);
    crate::activity_log::record(
        crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Debug,
            crate::activity_log::LogCategory::Recording,
            "spawn_ffmpeg",
            format!("Đã chạy FFmpeg HLS (từ segment #{})", next_seg),
        )
        .command(cmd_preview),
    );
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

    let format_spec = build_ytdlp_format_spec_for_platform(platform, max_height, true);
    let mut yt_args = vec![
        "--no-part".to_string(),
        "--no-progress".to_string(),
        "--newline".to_string(),
    ];
    if matches!(platform, Platform::Facebook | Platform::Bigo) {
        // Use FFmpeg downloader for live Facebook DASH & Bigo Live streams instead of yt-dlp native pipe
        yt_args.extend([
            "--downloader".to_string(),
            "dash:ffmpeg".to_string(),
            "--downloader".to_string(),
            "m3u8:ffmpeg".to_string(),
        ]);
        if let Some(parent) = ffmpeg_path.parent() {
            yt_args.push("--ffmpeg-location".to_string());
            yt_args.push(parent.to_string_lossy().to_string());
        }
    } else {
        yt_args.push("--downloader".to_string());
        yt_args.push("native".to_string());
    }
    yt_args.extend([
        "--hls-use-mpegts".to_string(),
        "--socket-timeout".to_string(),
        "15".to_string(),
        "--retries".to_string(),
        "5".to_string(),
        "--fragment-retries".to_string(),
        "5".to_string(),
        "--retry-sleep".to_string(),
        "fragment:linear=1:5".to_string(),
        "-f".to_string(),
        format_spec,
    ]);
    yt_args.insert(0, "--no-playlist".to_string());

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

    let yt_cmd_preview = crate::activity_log::format_command_preview(
        &ytdlp_path.to_string_lossy(),
        &yt_args,
    );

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
        .map_err(|e| {
            let msg = format!("Không khởi chạy được yt-dlp pipe: {}", e);
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Error,
                    crate::activity_log::LogCategory::Recording,
                    "spawn_ytdlp_pipe",
                    msg.clone(),
                )
                .error_code("YTDLP_PIPE_SPAWN_FAIL")
                .command(yt_cmd_preview.clone()),
            );
            msg
        })?;
    crate::tools::assign_child_to_app_job(&ytdlp_child);
    let ytdlp_stdout = ytdlp_child
        .stdout
        .take()
        .ok_or_else(|| "Không mở được stdout của yt-dlp".to_string())?;
    let feeder_stderr = spawn_stderr_collector(ytdlp_child.stderr.take(), "ytdlp-pipe");

    let next_seg = count_existing_segments(session_dir);
    if next_seg == 0 {
        let _ = tokio::fs::remove_file(session_dir.join("index.m3u8")).await;
    }
    let ff_args = build_ffmpeg_pipe_hls_args(session_dir, next_seg);
    let ff_cmd_preview = crate::activity_log::format_command_preview(
        &ffmpeg_path.to_string_lossy(),
        &ff_args,
    );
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
            crate::tools::kill_process_tree(&mut ytdlp_child).await;
            let msg = format!("Không khởi chạy được FFmpeg pipe: {}", e);
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Error,
                    crate::activity_log::LogCategory::Recording,
                    "spawn_ffmpeg_pipe",
                    msg.clone(),
                )
                .error_code("FFMPEG_PIPE_SPAWN_FAIL")
                .command(ff_cmd_preview),
            );
            return Err(msg);
        }
    };
    crate::tools::assign_child_to_app_job(&ffmpeg_child);
    crate::activity_log::record(
        crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Debug,
            crate::activity_log::LogCategory::Recording,
            "spawn_ytdlp_pipe",
            format!("Đã chạy yt-dlp -> FFmpeg pipe (từ segment #{})", next_seg),
        )
        .command(format!("{} | {}", yt_cmd_preview, ff_cmd_preview)),
    );
    let mut ffmpeg_stdin = ffmpeg_child
        .stdin
        .take()
        .ok_or_else(|| "Không mở được stdin của FFmpeg".to_string())?;
    let recent_stderr = spawn_stderr_collector(ffmpeg_child.stderr.take(), "ffmpeg-pipe");

    tokio::spawn(async move {
        let mut reader = tokio::io::BufReader::with_capacity(256 * 1024, ytdlp_stdout);
        if let Err(e) = tokio::io::copy_buf(&mut reader, &mut ffmpeg_stdin).await {
            if !matches!(
                e.kind(),
                std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::UnexpectedEof
            ) {
                crate::logger::warn(&format!("[ytdlp-pipe] relay copy error: {}", e));
            }
        }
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
            crate::tools::kill_process_tree(&mut child).await;
        }
    }
}

pub async fn graceful_stop_session_processes(
    mut child: tokio::process::Child,
    stdin: Option<tokio::process::ChildStdin>,
    feeder_child: Option<tokio::process::Child>,
) {
    if let Some(mut feeder) = feeder_child {
        // Kill the yt-dlp process tree first so its stdout closes cleanly, allowing the
        // relay task to hit EOF and flush/shutdown FFmpeg's stdin before exiting.
        crate::tools::kill_process_tree(&mut feeder).await;
        drop(stdin);
        match tokio::time::timeout(std::time::Duration::from_secs(6), child.wait()).await {
            Ok(_) => {}
            Err(_) => {
                crate::tools::kill_process_tree(&mut child).await;
            }
        }
    } else {
        graceful_stop_ffmpeg(child, stdin).await;
    }
}

#[derive(Debug, Clone, PartialEq)]
struct SegmentSignature {
    vcodec: String,
    width: u32,
    height: u32,
    pix_fmt: Option<String>,
    profile: Option<String>,
    level: Option<i64>,
    color_primaries: Option<String>,
    color_transfer: Option<String>,
    color_space: Option<String>,
    sar: Option<String>,
    acodec: Option<String>,
    sample_rate: Option<u32>,
    audio_channels: Option<u32>,
    audio_bitrate_bps: Option<u64>,
    video_start_time: Option<f64>,
    audio_start_time: Option<f64>,
}

impl SegmentSignature {
    fn has_aac_audio(&self) -> bool {
        self.acodec
            .as_deref()
            .map(|a| a.eq_ignore_ascii_case("aac"))
            .unwrap_or(false)
    }

    fn video_compatible_with(&self, other: &Self) -> bool {
        let opt_eq = |a: &Option<String>, b: &Option<String>| -> bool {
            match (a.as_deref(), b.as_deref()) {
                (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
                _ => true,
            }
        };
        let norm_color = |s: &Option<String>| -> Option<String> {
            match s.as_deref().map(str::trim) {
                None | Some("") | Some("unknown") => None,
                Some(v) => Some(v.to_ascii_lowercase()),
            }
        };
        let norm_sar = |s: &Option<String>| -> Option<String> {
            match s.as_deref().map(str::trim) {
                None | Some("") | Some("0:1") | Some("1:1") => None,
                Some(v) => Some(v.to_string()),
            }
        };
        let level_ok = match (self.level, other.level) {
            (Some(a), Some(b)) if a > 0 && b > 0 => (a - b).abs() <= 1,
            _ => true,
        };
        self.vcodec == other.vcodec
            && self.width == other.width
            && self.height == other.height
            && opt_eq(&self.pix_fmt, &other.pix_fmt)
            && opt_eq(&self.profile, &other.profile)
            && level_ok
            && opt_eq(&norm_color(&self.color_primaries), &norm_color(&other.color_primaries))
            && opt_eq(&norm_color(&self.color_transfer), &norm_color(&other.color_transfer))
            && opt_eq(&norm_color(&self.color_space), &norm_color(&other.color_space))
            && opt_eq(&norm_sar(&self.sar), &norm_sar(&other.sar))
    }

    fn leading_video_delay_secs(&self) -> Option<f64> {
        let delta = self.video_start_time? - self.audio_start_time?;
        if delta > 0.15 && delta <= 15.0 {
            Some(delta)
        } else {
            None
        }
    }

    fn has_complete_audio(&self) -> bool {
        self.acodec.is_some() && self.sample_rate.is_some() && self.audio_channels.is_some()
    }

    fn merge_audio_from(&mut self, other: &Self) {
        if self.acodec.is_none() {
            self.acodec = other.acodec.clone();
        }
        if self.sample_rate.is_none() {
            self.sample_rate = other.sample_rate;
        }
        if self.audio_channels.is_none() {
            self.audio_channels = other.audio_channels;
        }
        if self.audio_bitrate_bps.is_none() {
            self.audio_bitrate_bps = other.audio_bitrate_bps;
        }
        if self.audio_start_time.is_none() {
            self.audio_start_time = other.audio_start_time;
        }
    }
}

fn compute_adaptive_audio_bitrate_kbps(channels: u32, source_bitrate_bps: Option<u64>) -> u32 {
    let source_kbps = source_bitrate_bps
        .map(|b| (b / 1000) as u32)
        .filter(|&k| k > 0);
    match channels {
        1 => source_kbps.map(|k| k.clamp(96, 160)).unwrap_or(128),
        6 => source_kbps.map(|k| k.clamp(320, 448)).unwrap_or(384),
        _ => source_kbps.map(|k| k.clamp(192, 320)).unwrap_or(192),
    }
}

async fn probe_run_leading_video_delay_secs(ffmpeg_path: &Path, first_seg: &Path) -> Option<f64> {
    let ffprobe = resolve_ffprobe_path_from_ffmpeg(ffmpeg_path)?;
    let mut cmd = tokio::process::Command::new(&ffprobe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type,start_time",
        "-of",
        "json",
    ])
    .arg(first_seg)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let out = tokio::time::timeout(std::time::Duration::from_secs(8), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: Value = serde_json::from_slice(&out.stdout).ok()?;
    let streams = json.get("streams")?.as_array()?;
    let mut v_start: Option<f64> = None;
    let mut a_start: Option<f64> = None;
    for s in streams {
        let ctype = s.get("codec_type").and_then(Value::as_str).unwrap_or("");
        let st = s
            .get("start_time")
            .and_then(Value::as_str)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        if ctype == "video" && v_start.is_none() {
            v_start = st;
        } else if ctype == "audio" && a_start.is_none() {
            a_start = st;
        }
    }
    let delta = v_start? - a_start?;
    if delta > 0.15 && delta <= 15.0 {
        Some(delta)
    } else {
        None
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
                        let mut pix_fmt = None;
                        let mut profile = None;
                        let mut level = None;
                        let mut color_primaries = None;
                        let mut color_transfer = None;
                        let mut color_space = None;
                        let mut sar = None;
                        let mut acodec = None;
                        let mut sample_rate = None;
                        let mut audio_channels = None;
                        let mut audio_bitrate_bps = None;
                        let mut video_start_time = None;
                        let mut audio_start_time = None;

                        for s in streams {
                            let ctype = s.get("codec_type").and_then(Value::as_str).unwrap_or("");
                            let st = s
                                .get("start_time")
                                .and_then(Value::as_str)
                                .and_then(|v| v.parse::<f64>().ok())
                                .filter(|v| v.is_finite());
                            if ctype == "video" && vcodec.is_none() {
                                vcodec = s
                                    .get("codec_name")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                width = s.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
                                height =
                                    s.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
                                pix_fmt = s
                                    .get("pix_fmt")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                profile = s
                                    .get("profile")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                level = s.get("level").and_then(Value::as_i64);
                                color_primaries = s
                                    .get("color_primaries")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                color_transfer = s
                                    .get("color_transfer")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                color_space = s
                                    .get("color_space")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                sar = s
                                    .get("sample_aspect_ratio")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_string());
                                video_start_time = st;
                            } else if ctype == "audio" && acodec.is_none() {
                                acodec = s
                                    .get("codec_name")
                                    .and_then(Value::as_str)
                                    .map(|x| x.to_ascii_lowercase());
                                sample_rate = s
                                    .get("sample_rate")
                                    .and_then(Value::as_str)
                                    .and_then(|sr| sr.parse::<u32>().ok());
                                audio_channels = s
                                    .get("channels")
                                    .and_then(Value::as_u64)
                                    .map(|c| c as u32);
                                audio_bitrate_bps = s
                                    .get("bit_rate")
                                    .and_then(Value::as_str)
                                    .and_then(|br| br.parse::<u64>().ok())
                                    .filter(|&b| b > 0);
                                audio_start_time = st;
                            }
                        }

                        if let Some(vc) = vcodec {
                            if width > 0 && height > 0 {
                                return Some(SegmentSignature {
                                    vcodec: vc,
                                    width,
                                    height,
                                    pix_fmt,
                                    profile,
                                    level,
                                    color_primaries,
                                    color_transfer,
                                    color_space,
                                    sar,
                                    acodec,
                                    sample_rate,
                                    audio_channels,
                                    audio_bitrate_bps,
                                    video_start_time,
                                    audio_start_time,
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
        pix_fmt: info.pix_fmt,
        profile: None,
        level: None,
        color_primaries: None,
        color_transfer: None,
        color_space: None,
        sar: info.sar,
        acodec: if info.has_audio {
            info.acodec.or_else(|| Some("aac".to_string()))
        } else {
            None
        },
        sample_rate: info.audio_sample_rate,
        audio_channels: info.audio_channels,
        audio_bitrate_bps: None,
        video_start_time: None,
        audio_start_time: None,
    })
}

fn parse_playlist_discontinuity_runs(
    playlist_content: &str,
    session_dir: &Path,
    min_seg_num: u32,
) -> Vec<Vec<PathBuf>> {
    let mut runs: Vec<Vec<PathBuf>> = Vec::new();
    let mut current: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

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
        if let Some(num_str) = seg_name
            .strip_prefix("seg_")
            .and_then(|s| s.strip_suffix(".ts"))
        {
            if let Ok(num) = num_str.parse::<u32>() {
                if num < min_seg_num {
                    continue;
                }
                if seen.insert(seg_name.clone()) {
                    let p = session_dir.join(&seg_name);
                    if let Ok(meta) = std::fs::metadata(&p) {
                        if meta.is_file() && meta.len() >= 188 {
                            current.push(p);
                        }
                    }
                }
            }
        }
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs
}

#[derive(Debug, Clone)]
struct ValidatedRun {
    files: Vec<PathBuf>,
    has_audio: bool,
    leading_video_delay_secs: Option<f64>,
}

#[derive(Debug, Clone)]
struct SegmentGroup {
    runs: Vec<ValidatedRun>,
    has_audio: bool,
    has_aac: bool,
    is_hevc: bool,
    source_sample_rate: Option<u32>,
    target_sample_rate: u32,
    target_audio_channels: u32,
    audio_bitrate_kbps: u32,
}

impl SegmentGroup {
    fn segment_count(&self) -> usize {
        self.runs.iter().map(|r| r.files.len()).sum()
    }

    fn all_files(&self) -> Vec<PathBuf> {
        self.runs.iter().flat_map(|r| r.files.iter().cloned()).collect()
    }

    fn all_run_paths(&self) -> Vec<Vec<PathBuf>> {
        self.runs.iter().map(|r| r.files.clone()).collect()
    }
}

fn parse_playlist_segment_durations(playlist_content: &str) -> std::collections::HashMap<String, f64> {
    let mut map = std::collections::HashMap::new();
    let mut pending_dur: Option<f64> = None;
    for line in playlist_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("#EXTINF:") {
            pending_dur = rest
                .split(',')
                .next()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .filter(|d| d.is_finite() && *d > 0.0);
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(dur) = pending_dur.take() {
            let seg_name = Path::new(trimmed)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| trimmed.to_string());
            map.insert(seg_name, dur);
        }
    }
    map
}

async fn validate_and_group_segments(
    ffmpeg_path: &Path,
    session_dir: &Path,
    all_segments: &[(u32, PathBuf, u64)],
    min_seg_num: u32,
) -> (Vec<SegmentGroup>, std::collections::HashMap<String, f64>) {
    let playlist_path = session_dir.join("index.m3u8");
    let playlist_content = if playlist_path.is_file() {
        tokio::fs::read_to_string(&playlist_path).await.ok()
    } else {
        None
    };
    let segment_durations = playlist_content
        .as_deref()
        .map(parse_playlist_segment_durations)
        .unwrap_or_default();
    let mut raw_runs = playlist_content
        .as_deref()
        .map(|content| parse_playlist_discontinuity_runs(content, session_dir, min_seg_num))
        .unwrap_or_default();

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
            // Append contiguous extras directly to the last run instead of creating a fake discontinuity.
            let extract_num = |p: &Path| -> Option<u32> {
                let stem = p.file_stem()?.to_str()?;
                stem.strip_prefix("seg_")?.parse::<u32>().ok()
            };
            let last_num_opt = raw_runs
                .last()
                .and_then(|r| r.last())
                .and_then(|p| extract_num(p));
            if let Some(mut prev_num) = last_num_opt {
                let mut current_run: Vec<PathBuf> = Vec::new();
                let mut broke_contiguity = false;
                for p in extras {
                    if !broke_contiguity {
                        if let Some(num) = extract_num(&p) {
                            if num == prev_num + 1 {
                                if let Some(last_r) = raw_runs.last_mut() {
                                    last_r.push(p);
                                    prev_num = num;
                                    continue;
                                }
                            }
                        }
                        broke_contiguity = true;
                    }
                    current_run.push(p);
                }
                if !current_run.is_empty() {
                    raw_runs.push(current_run);
                }
            } else {
                raw_runs.push(extras);
            }
        }
    }

    let mut groups: Vec<(Vec<ValidatedRun>, Option<SegmentSignature>)> = Vec::new();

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

        // Verify leading segment(s) of run (drop up to 5 corrupt leading segments left by reconnect glitches)
        let mut run_sig = if run.len() == 1 {
            last_sig.clone()
        } else {
            let mut found = None;
            let mut dropped = 0usize;
            while !run.is_empty() && dropped < 5 {
                if let Some(first_sig) = probe_segment_signature(ffmpeg_path, &run[0]).await {
                    found = Some(first_sig);
                    break;
                }
                crate::logger::warn(&format!(
                    "Dropping corrupt leading segment: {}",
                    run[0].display()
                ));
                run.remove(0);
                dropped += 1;
            }
            if run.is_empty() {
                continue;
            }
            found.or_else(|| last_sig.clone())
        };

        // Audio may start several seconds after video on dual-input live HLS reconnects;
        // enrich audio signature from run[1] / last_sig so we neither falsely split nor drop audio resync.
        if let Some(ref mut sig) = run_sig {
            if !sig.has_complete_audio() {
                if run.len() > 2 {
                    if let Some(s1) = probe_segment_signature(ffmpeg_path, &run[1]).await {
                        sig.merge_audio_from(&s1);
                    }
                }
                if !sig.has_complete_audio() {
                    if let Some(ref ls) = last_sig {
                        sig.merge_audio_from(ls);
                    }
                }
            }
        }

        let run_has_audio = run_sig
            .as_ref()
            .map(|s| s.acodec.is_some())
            .unwrap_or(false);
        let leading_video_delay_secs = if run_has_audio {
            run_sig.as_ref().and_then(|s| s.leading_video_delay_secs())
        } else {
            None
        };
        let validated_run = ValidatedRun {
            files: run,
            has_audio: run_has_audio,
            leading_video_delay_secs,
        };

        let should_merge = match (groups.last(), &run_sig) {
            (Some((_, Some(prev_sig))), Some(cur_sig)) => prev_sig.video_compatible_with(cur_sig),
            (Some((_, None)), _) | (Some(_), None) => true,
            (None, _) => false,
        };

        if should_merge {
            if let Some((prev_runs, prev_sig)) = groups.last_mut() {
                prev_runs.push(validated_run);
                match (prev_sig.as_mut(), run_sig.as_ref()) {
                    (Some(ps), Some(cs)) => {
                        if !ps.has_complete_audio() {
                            ps.merge_audio_from(cs);
                        }
                    }
                    (None, Some(_)) => {
                        *prev_sig = run_sig;
                    }
                    _ => {}
                }
            }
        } else {
            groups.push((vec![validated_run], run_sig));
        }
    }

    let groups = consolidate_and_drop_blip_groups(groups, &segment_durations);

    let out_groups = groups
        .into_iter()
        .map(|(runs, sig)| {
            let has_audio = runs.iter().any(|r| r.has_audio)
                || sig.as_ref().map(|s| s.acodec.is_some()).unwrap_or(false);
            let has_aac = sig.as_ref().map(|s| s.has_aac_audio()).unwrap_or(has_audio);
            let is_hevc = sig
                .as_ref()
                .map(|s| matches!(s.vcodec.as_str(), "hevc" | "h265"))
                .unwrap_or(false);
            let source_sample_rate = sig.as_ref().and_then(|s| s.sample_rate);
            let target_sample_rate = source_sample_rate
                .filter(|&sr| (8000..=96000).contains(&sr))
                .map(|sr| if sr < 32000 { 48000 } else { sr })
                .unwrap_or(48000);
            let target_audio_channels = sig
                .as_ref()
                .and_then(|s| s.audio_channels)
                .map(|c| match c {
                    1 => 1,
                    6 => 6,
                    _ => 2,
                })
                .unwrap_or(2);
            let audio_bitrate_kbps = compute_adaptive_audio_bitrate_kbps(
                target_audio_channels,
                sig.as_ref().and_then(|s| s.audio_bitrate_bps),
            );
            SegmentGroup {
                runs,
                has_audio,
                has_aac,
                is_hevc,
                source_sample_rate,
                target_sample_rate,
                target_audio_channels,
                audio_bitrate_kbps,
            }
        })
        .collect();
    (out_groups, segment_durations)
}

/// Drops transient short resolution/codec blip groups (e.g. <60s ad/BRB slates inside a
/// multi-minute/multi-hour stream) and re-merges newly adjacent video-compatible groups
/// so one brief quality switch does not split a recording into multiple MP4 files.
fn consolidate_and_drop_blip_groups(
    groups: Vec<(Vec<ValidatedRun>, Option<SegmentSignature>)>,
    segment_durations: &std::collections::HashMap<String, f64>,
) -> Vec<(Vec<ValidatedRun>, Option<SegmentSignature>)> {
    if groups.len() <= 1 {
        return groups;
    }

    let estimate_group_dur = |runs: &[ValidatedRun]| -> f64 {
        runs.iter()
            .flat_map(|r| r.files.iter())
            .map(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| segment_durations.get(n).copied())
                    .filter(|d| d.is_finite() && *d > 0.0)
                    .map(|d| d.min(15.0))
                    .unwrap_or(4.0)
            })
            .sum()
    };

    let durations: Vec<f64> = groups
        .iter()
        .map(|(runs, _)| estimate_group_dur(runs))
        .collect();
    let max_group_dur = durations.iter().copied().fold(0.0_f64, f64::max);

    let filtered: Vec<(Vec<ValidatedRun>, Option<SegmentSignature>)> = if max_group_dur >= 120.0 {
        groups
            .into_iter()
            .zip(durations)
            .filter_map(|(grp, dur)| {
                let is_blip = dur < 60.0 && dur < max_group_dur * 0.25;
                if is_blip {
                    let seg_count: usize = grp.0.iter().map(|r| r.files.len()).sum();
                    crate::logger::warn(&format!(
                        "Dropping transient blip group ({:.1}s, {} segments) inside {:.1}s session",
                        dur, seg_count, max_group_dur
                    ));
                    None
                } else {
                    Some(grp)
                }
            })
            .collect()
    } else {
        groups
    };

    if filtered.len() <= 1 {
        return filtered;
    }

    let mut merged: Vec<(Vec<ValidatedRun>, Option<SegmentSignature>)> =
        Vec::with_capacity(filtered.len());
    for (runs, run_sig) in filtered {
        let should_merge = match (merged.last(), &run_sig) {
            (Some((_, Some(prev_sig))), Some(cur_sig)) => prev_sig.video_compatible_with(cur_sig),
            (Some((_, None)), _) | (Some(_), None) => true,
            (None, _) => false,
        };
        if should_merge {
            if let Some((prev_runs, prev_sig)) = merged.last_mut() {
                prev_runs.extend(runs);
                match (prev_sig.as_mut(), run_sig.as_ref()) {
                    (Some(ps), Some(cs)) => {
                        if !ps.has_complete_audio() {
                            ps.merge_audio_from(cs);
                        }
                    }
                    (None, Some(_)) => {
                        *prev_sig = run_sig;
                    }
                    _ => {}
                }
            }
        } else {
            merged.push((runs, run_sig));
        }
    }
    merged
}

const FASTSTART_MAX_INPUT_BYTES: u64 = 1536 * 1024 * 1024;
const REMUX_IDLE_TIMEOUT_SECS: u64 = 240;
const REMUX_MIN_CAP_SECS: u64 = 600;
const REMUX_MAX_CAP_SECS: u64 = 10800;

pub(crate) fn compute_remux_max_timeout_secs(total_input_bytes: u64) -> u64 {
    // Allow ~1 MB/s conservative floor across HDD/antivirus/multi-recording load, clamped to [10m, 180m].
    (total_input_bytes / (1024 * 1024)).clamp(REMUX_MIN_CAP_SECS, REMUX_MAX_CAP_SECS)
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
async fn choose_remux_temp_path(
    session_dir: &Path,
    target_path: &Path,
    idx: usize,
    group_input_bytes: u64,
    suffix: &str,
) -> (PathBuf, bool) {
    let target_parent = target_path.parent().unwrap_or_else(|| Path::new("."));
    let session_root = session_dir
        .ancestors()
        .find(|p| p.parent().is_none())
        .unwrap_or(session_dir);
    let target_root = target_parent
        .ancestors()
        .find(|p| p.parent().is_none())
        .unwrap_or(target_parent);
    let different_drive = crate::library_sync::normalize_path_key(session_root)
        != crate::library_sync::normalize_path_key(target_root);

    if different_drive {
        let needed = group_input_bytes
            .saturating_mul(2)
            .saturating_add(4 * 1024 * 1024 * 1024);
        let (free_bytes, total_bytes) =
            crate::tools::query_disk_space_async(&session_dir.to_string_lossy()).await;
        if total_bytes > 0 && free_bytes < needed {
            let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
            let dst_tmp = target_parent.join(format!(".remux_{}_g{}.{}", short_id, idx, suffix));
            return (dst_tmp, true);
        }
    }

    (session_dir.join(format!("remux_group_{}.{}", idx, suffix)), false)
}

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

async fn verify_output_media_with_expectations(
    ffmpeg_path: &Path,
    media_path: &Path,
    expected_has_audio: bool,
    expected_min_duration_secs: Option<f64>,
) -> Result<crate::editor::ProbedMedia, String> {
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
    if info.used_fallback_defaults && resolve_ffprobe_path_from_ffmpeg(ffmpeg_path).is_some() {
        return Err("ffprobe không đọc được file đầu ra (từ chối thông số mặc định)".to_string());
    }
    if info.width == 0 || info.height == 0 || info.duration_secs <= 0.05 {
        return Err(format!(
            "metadata media không hợp lệ ({}x{}, {:.2}s)",
            info.width, info.height, info.duration_secs
        ));
    }
    if expected_has_audio && !info.has_audio {
        return Err("file đầu ra bị mất âm thanh so với nguồn gốc".to_string());
    }
    if let Some(min_expected) = expected_min_duration_secs {
        if min_expected >= 20.0 && info.duration_secs < min_expected * 0.50 {
            return Err(format!(
                "file đầu ra bị cắt cụt bất thường ({:.1}s / kỳ vọng ~{:.1}s)",
                info.duration_secs, min_expected
            ));
        }
    }

    let decode_timeout_secs = if meta.len() > 10 * 1024 * 1024 * 1024 {
        90
    } else if meta.len() > 1024 * 1024 * 1024 {
        60
    } else {
        30
    };

    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args(["-v", "error", "-i"])
        .arg(media_path)
        .args(["-frames:v", "1", "-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    match tokio::time::timeout(std::time::Duration::from_secs(decode_timeout_secs), cmd.output())
        .await
    {
        Ok(Ok(out)) if out.status.success() => Ok(info),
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
        Err(_) => Err(format!(
            "quá thời gian xác minh khung hình đầu ({}s)",
            decode_timeout_secs
        )),
    }
}

#[cfg(test)]
async fn verify_output_media(
    ffmpeg_path: &Path,
    media_path: &Path,
) -> Result<crate::editor::ProbedMedia, String> {
    verify_output_media_with_expectations(ffmpeg_path, media_path, false, None).await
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RemuxAudioMode {
    ResyncAac,
    CopyWithAdtsBsf,
    CopyRaw,
}

#[derive(Debug, Clone, Copy)]
struct RemuxOptions {
    dts_delta_threshold_secs: Option<u32>,
    leading_trim_secs: Option<f64>,
    target_sample_rate: u32,
    target_audio_channels: u32,
    audio_bitrate_kbps: u32,
    pad_trailing_audio: bool,
    synthesize_silent_audio: bool,
    is_hevc: bool,
    video_track_timescale: Option<u32>,
    expected_has_audio: bool,
    expected_min_duration_secs: Option<f64>,
    verify_tight_av_sync: bool,
}

impl Default for RemuxOptions {
    fn default() -> Self {
        Self {
            dts_delta_threshold_secs: None,
            leading_trim_secs: None,
            target_sample_rate: 48000,
            target_audio_channels: 2,
            audio_bitrate_kbps: 192,
            pad_trailing_audio: false,
            synthesize_silent_audio: false,
            is_hevc: false,
            video_track_timescale: None,
            expected_has_audio: false,
            expected_min_duration_secs: None,
            verify_tight_av_sync: false,
        }
    }
}

pub type FinalizeProgressCallback = Arc<dyn Fn(u8) + Send + Sync>;

fn make_scaled_progress(
    parent: Option<&FinalizeProgressCallback>,
    start_pct: f64,
    end_pct: f64,
) -> Option<FinalizeProgressCallback> {
    let cb = Arc::clone(parent?);
    let span = (end_pct - start_pct).max(0.0);
    Some(Arc::new(move |local_pct: u8| {
        let scaled = (start_pct + (local_pct.min(100) as f64 / 100.0) * span)
            .round()
            .clamp(0.0, 99.0) as u8;
        cb(scaled);
    }))
}

async fn verify_tight_av_sync_for_copy_mp4(ffmpeg_path: &Path, media_path: &Path) -> Result<(), String> {
    let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(ffmpeg_path) else {
        return Err("ffprobe không sẵn có để xác minh đồng bộ A/V lossless".to_string());
    };
    let mut cmd = tokio::process::Command::new(&ffprobe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type,start_time,duration,nb_frames,sample_rate",
        "-of",
        "json",
    ])
    .arg(media_path)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    let out = tokio::time::timeout(std::time::Duration::from_secs(12), cmd.output())
        .await
        .map_err(|_| "quá thời gian kiểm tra đồng bộ A/V".to_string())?
        .map_err(|e| format!("lỗi chạy ffprobe kiểm tra A/V: {}", e))?;
    if !out.status.success() {
        return Err("ffprobe không đọc được timing A/V".to_string());
    }
    let json: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("lỗi parse JSON timing A/V: {}", e))?;
    let streams = json
        .get("streams")
        .and_then(Value::as_array)
        .ok_or_else(|| "thiếu danh sách stream khi kiểm tra A/V".to_string())?;

    let mut v_start = None;
    let mut v_dur = None;
    let mut a_start = None;
    let mut a_dur = None;
    let mut a_pcm_dur = None;
    for st in streams {
        let ct = st.get("codec_type").and_then(Value::as_str).unwrap_or("");
        let start = st
            .get("start_time")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let dur = st
            .get("duration")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        if ct == "video" && v_dur.is_none() {
            v_start = start;
            v_dur = dur;
        } else if ct == "audio" && a_dur.is_none() {
            a_start = start;
            a_dur = dur;
            let nb_frames = st
                .get("nb_frames")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|&v| v > 0.0);
            let sr = st
                .get("sample_rate")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|&v| v > 0.0);
            if let (Some(nf), Some(rate)) = (nb_frames, sr) {
                a_pcm_dur = Some((nf * 1024.0) / rate);
            }
        }
    }

    let (Some(vd), Some(ad)) = (v_dur, a_dur) else {
        return Err("thiếu thời lượng video/audio để xác minh lossless".to_string());
    };
    if let (Some(vs), Some(ast)) = (v_start, a_start) {
        if (vs - ast).abs() > 0.15 {
            return Err(format!("lệch điểm bắt đầu A/V ({:.3}s vs {:.3}s)", vs, ast));
        }
    }
    if (vd - ad).abs() > 0.25 {
        return Err(format!("lệch thời lượng A/V ({:.3}s vs {:.3}s)", vd, ad));
    }
    if let Some(pcm_d) = a_pcm_dur {
        if (vd - pcm_d).abs() > 0.35 {
            return Err(format!(
                "phát hiện khoảng trống âm thanh (video {:.3}s vs PCM audio {:.3}s)",
                vd, pcm_d
            ));
        }
    } else {
        return Err("không xác minh được số khung PCM audio cho lossless copy".to_string());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_ffmpeg_remux_input(
    ffmpeg_path: &Path,
    input_manifest_path: &Path,
    use_hls_demuxer: bool,
    output_path: &Path,
    is_mp4: bool,
    audio_mode: RemuxAudioMode,
    use_faststart: bool,
    total_input_bytes: u64,
    options: RemuxOptions,
    expected_duration_secs: Option<f64>,
    on_progress: Option<FinalizeProgressCallback>,
) -> Result<(bool, String, Option<crate::editor::ProbedMedia>), String> {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "warning",
        "-nostats",
        "-progress",
        "pipe:1",
    ]);

    if let Some(threshold) = options.dts_delta_threshold_secs {
        // Prevent FFmpeg's default 10s ts_discontinuity_detect from collapsing
        // asymmetric video/audio HTTP-410 skips independently and creating drift.
        cmd.args(["-dts_delta_threshold", &threshold.to_string()]);
    }

    if use_hls_demuxer {
        // Use FFmpeg's native HLS demuxer on a VOD playlist so continuous MPEG-TS PTS/DTS
        // across segments are preserved without per-segment concat duration drift.
        // Larger probe window ensures audio is discovered even if seg_00000.ts starts video-only.
        cmd.args([
            "-fflags",
            "+discardcorrupt",
            "-analyzeduration",
            "15000000",
            "-probesize",
            "15000000",
            "-f",
            "hls",
            "-allowed_extensions",
            "ALL",
            "-i",
        ])
        .arg(input_manifest_path);
    } else {
        cmd.args([
            "-fflags",
            "+discardcorrupt",
            "-analyzeduration",
            "15000000",
            "-probesize",
            "15000000",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
        ])
        .arg(input_manifest_path);
    }

    let sample_rate = options.target_sample_rate.clamp(8000, 96000);
    let audio_channels = match options.target_audio_channels {
        1 => 1,
        6 => 6,
        _ => 2,
    };

    if options.synthesize_silent_audio {
        let ch_layout = match audio_channels {
            1 => "mono",
            6 => "5.1",
            _ => "stereo",
        };
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            &format!(
                "anullsrc=channel_layout={}:sample_rate={}",
                ch_layout, sample_rate
            ),
        ]);
    }

    if let Some(trim_secs) = options.leading_trim_secs {
        if trim_secs.is_finite() && trim_secs > 0.15 && trim_secs <= 15.0 {
            // Back off by 20ms so rounding never overshoots video's first keyframe when copying video.
            let safe_trim = (trim_secs - 0.020).max(0.0);
            cmd.args(["-ss", &format!("{:.3}", safe_trim)]);
        }
    }

    if options.synthesize_silent_audio {
        cmd.args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            &sample_rate.to_string(),
            "-ac",
            &audio_channels.to_string(),
            "-shortest",
        ]);
    } else {
        cmd.args(["-map", "0:v:0?", "-map", "0:a:0?"]);

        match audio_mode {
            RemuxAudioMode::ResyncAac => {
                // Preserve bit-exact original video (-c:v copy) while repairing leading A/V offsets,
                // small clock drift (async=1000), and dropped HLS audio chunks via silence padding.
                let af = if options.pad_trailing_audio {
                    "aresample=async=1000:min_hard_comp=0.100:first_pts=0,apad"
                } else {
                    "aresample=async=1000:min_hard_comp=0.100:first_pts=0"
                };
                let adaptive_br = format!("{}k", options.audio_bitrate_kbps.clamp(96, 448));
                cmd.args([
                    "-c:v",
                    "copy",
                    "-af",
                    af,
                    "-c:a",
                    "aac",
                    "-b:a",
                    &adaptive_br,
                    "-ar",
                    &sample_rate.to_string(),
                    "-ac",
                    &audio_channels.to_string(),
                ]);
                if options.pad_trailing_audio {
                    cmd.arg("-shortest");
                }
            }
            RemuxAudioMode::CopyWithAdtsBsf | RemuxAudioMode::CopyRaw => {
                cmd.args(["-c", "copy"]);
            }
        }
    }

    cmd.args([
        "-avoid_negative_ts",
        "make_zero",
        "-max_muxing_queue_size",
        "4096",
    ]);

    if is_mp4 {
        if !options.synthesize_silent_audio && audio_mode == RemuxAudioMode::CopyWithAdtsBsf {
            cmd.args(["-bsf:a", "aac_adtstoasc"]);
        }
        if options.is_hevc {
            cmd.args(["-tag:v", "hvc1"]);
        }
        if let Some(ts) = options.video_track_timescale {
            cmd.args(["-video_track_timescale", &ts.to_string()]);
        }
        if use_faststart {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.args(["-f", "mp4"]);
    } else if output_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ts"))
    {
        cmd.args(["-f", "mpegts"]);
    } else {
        cmd.args(["-f", "matroska"]);
    }

    cmd.arg(output_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::tools::apply_low_priority_no_window_tokio(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Lỗi khởi chạy FFmpeg remux: {}", e))?;
    crate::tools::assign_child_to_app_job(&child);

    let started_at = std::time::Instant::now();
    let last_progress_at = Arc::new(StdMutex::new(started_at));
    let saw_progress_end = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stderr_lines: Arc<StdMutex<Vec<String>>> = Arc::new(StdMutex::new(Vec::new()));

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let progress_ts = Arc::clone(&last_progress_at);
    let progress_end_flag = Arc::clone(&saw_progress_end);
    let expected_total_us = expected_duration_secs
        .filter(|d| d.is_finite() && *d > 0.0)
        .map(|d| d * 1_000_000.0);
    let progress_cb = on_progress.clone();
    if let Some(ref cb) = progress_cb {
        cb(0);
    }
    let stdout_task = tokio::spawn(async move {
        let Some(out) = stdout_pipe else {
            return;
        };
        let mut lines = BufReader::new(out).lines();
        let mut max_frame: u64 = 0;
        let mut max_out_time: u64 = 0;
        let mut max_total_size: u64 = 0;
        let mut last_reported_pct: Option<u8> = Some(0);
        let mut last_reported_at = std::time::Instant::now();
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            let Some((key, val)) = trimmed.split_once('=') else {
                continue;
            };
            let v_str = val.trim();
            let mut time_or_size_updated = false;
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
                        time_or_size_updated = true;
                        true
                    } else {
                        false
                    }
                }),
                "total_size" => v_str.parse::<u64>().ok().is_some_and(|v| {
                    if v > max_total_size {
                        max_total_size = v;
                        time_or_size_updated = true;
                        true
                    } else {
                        false
                    }
                }),
                "progress" if v_str == "end" => {
                    progress_end_flag.store(true, std::sync::atomic::Ordering::Release);
                    true
                }
                _ => false,
            };
            if advanced {
                if let Ok(mut guard) = progress_ts.lock() {
                    *guard = std::time::Instant::now();
                }
            }
            if time_or_size_updated {
                if let Some(ref cb) = progress_cb {
                    let pct_opt = if let Some(total_us) = expected_total_us {
                        if max_out_time > 0 {
                            Some(((max_out_time as f64 / total_us) * 100.0).round().clamp(0.0, 99.0) as u8)
                        } else {
                            None
                        }
                    } else if total_input_bytes > 0 && max_total_size > 0 {
                        Some(((max_total_size as f64 / total_input_bytes as f64) * 100.0).round().clamp(0.0, 95.0) as u8)
                    } else {
                        None
                    };
                    if let Some(pct) = pct_opt {
                        let should_emit = last_reported_pct.is_none_or(|prev| pct > prev)
                            && (pct >= 99 || last_reported_at.elapsed() >= std::time::Duration::from_millis(200));
                        if should_emit {
                            last_reported_pct = Some(pct);
                            last_reported_at = std::time::Instant::now();
                            cb(pct);
                        }
                    }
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
                // Allow extra headroom during faststart moov-relocation pass after progress=end on slow HDDs.
                let effective_idle_limit = if saw_progress_end.load(std::sync::atomic::Ordering::Acquire) {
                    REMUX_IDLE_TIMEOUT_SECS.saturating_mul(2)
                } else {
                    REMUX_IDLE_TIMEOUT_SECS
                };

                if idle_secs >= effective_idle_limit {
                    crate::tools::kill_process_tree(&mut child).await;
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
                    crate::tools::kill_process_tree(&mut child).await;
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
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Warn,
                crate::activity_log::LogCategory::Finalize,
                "remux_ffmpeg_attempt_fail",
                format!(
                    "FFmpeg remux thử nghiệm thất bại (exit {:?}): {}",
                    exit_status.code(),
                    stderr_tail
                ),
            )
            .error_code("REMUX_ATTEMPT_FAIL")
            .exit_code_opt(exit_status.code())
            .duration_ms(started_at.elapsed().as_millis() as i64)
            .details(format!(
                "Input: {} | Output: {} | Mode: {:?} (hls_demuxer={}) | stderr:\n{}",
                input_manifest_path.display(),
                output_path.display(),
                audio_mode,
                use_hls_demuxer,
                stderr_tail
            )),
        );
        return Ok((
            false,
            format!("ffmpeg exit {:?}{}", exit_status.code(), stderr_suffix),
            None,
        ));
    }

    match verify_output_media_with_expectations(
        ffmpeg_path,
        output_path,
        options.expected_has_audio,
        options.expected_min_duration_secs,
    )
    .await
    {
        Ok(probed) => {
            if options.verify_tight_av_sync && options.expected_has_audio {
                if let Err(sync_err) = verify_tight_av_sync_for_copy_mp4(ffmpeg_path, output_path).await {
                    let _ = tokio::fs::remove_file(output_path).await;
                    return Ok((
                        false,
                        format!("lossless copy không đạt kiểm tra đồng bộ A/V: {}", sync_err),
                        None,
                    ));
                }
            }
            Ok((true, stderr_tail, Some(probed)))
        }
        Err(verify_err) => {
            let _ = tokio::fs::remove_file(output_path).await;
            Ok((
                false,
                format!("xác minh đầu ra thất bại: {}{}", verify_err, stderr_suffix),
                None,
            ))
        }
    }
}

async fn write_hls_vod_playlist_for_group(
    playlist_path: &Path,
    runs: &[Vec<PathBuf>],
    durations: &std::collections::HashMap<String, f64>,
) -> Result<(), String> {
    let mut max_dur: f64 = 4.0;
    for run in runs {
        for seg_path in run {
            if let Some(name) = seg_path.file_name().and_then(|n| n.to_str()) {
                if let Some(&d) = durations.get(name) {
                    if d > max_dur {
                        max_dur = d;
                    }
                }
            }
        }
    }
    let target_dur = (max_dur.ceil() as u64).max(4);
    let mut body = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:{}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n",
        target_dur
    );
    for (run_idx, run) in runs.iter().enumerate() {
        if run_idx > 0 {
            body.push_str("#EXT-X-DISCONTINUITY\n");
        }
        for seg_path in run {
            if let Some(name) = seg_path.file_name().and_then(|n| n.to_str()) {
                let dur = durations.get(name).copied().unwrap_or(4.0);
                body.push_str(&format!("#EXTINF:{:.6},\n{}\n", dur, name));
            }
        }
    }
    body.push_str("#EXT-X-ENDLIST\n");
    tokio::fs::write(playlist_path, body)
        .await
        .map_err(|e| format!("Không tạo được playlist đóng gói segment: {}", e))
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
    let items =
        finalize_session_to_mp4_with_guard(ffmpeg_path, session_dir, output_mp4_path, None).await?;
    Ok(items.into_iter().map(|m| m.path).collect())
}

pub async fn finalize_session_to_mp4_with_guard(
    ffmpeg_path: &Path,
    session_dir: &Path,
    output_mp4_path: &Path,
    write_guard: Option<&mut crate::library_sync::ActiveWriteGuard>,
) -> Result<Vec<FinalizedMedia>, String> {
    finalize_session_to_mp4_with_progress(
        ffmpeg_path,
        session_dir,
        output_mp4_path,
        write_guard,
        None,
    )
    .await
}

pub async fn finalize_session_to_mp4_with_progress(
    ffmpeg_path: &Path,
    session_dir: &Path,
    output_mp4_path: &Path,
    write_guard: Option<&mut crate::library_sync::ActiveWriteGuard>,
    on_progress: Option<FinalizeProgressCallback>,
) -> Result<Vec<FinalizedMedia>, String> {
    finalize_session_to_mp4_with_progress_from(
        ffmpeg_path,
        session_dir,
        output_mp4_path,
        write_guard,
        on_progress,
        None,
    )
    .await
}

pub async fn finalize_session_to_mp4_with_progress_from(
    ffmpeg_path: &Path,
    session_dir: &Path,
    output_mp4_path: &Path,
    mut write_guard: Option<&mut crate::library_sync::ActiveWriteGuard>,
    on_progress: Option<FinalizeProgressCallback>,
    min_seg_num_override: Option<u32>,
) -> Result<Vec<FinalizedMedia>, String> {
    // Rescue any non-empty seg_XXXXX.ts.tmp left behind when FFmpeg stopped mid-segment
    // (critical for <1-minute recordings whose first segment had not yet been renamed).
    let _promoted = promote_orphaned_tmp_segments(session_dir);

    let min_seg_num = min_seg_num_override
        .or_else(|| read_session_meta(session_dir).map(|m| m.min_segment_num))
        .unwrap_or(0);
    let segments = try_collect_non_empty_segments_from(session_dir, min_seg_num)?;
    if segments.is_empty() {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Vec::new());
    }

    if let Some(parent) = output_mp4_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Không tạo được thư mục lưu video: {}", e))?;
    }

    let (groups, segment_durations) =
        validate_and_group_segments(ffmpeg_path, session_dir, &segments, min_seg_num).await;
    if groups.is_empty() {
        if resolve_ffprobe_path_from_ffmpeg(ffmpeg_path).is_none() {
            return Err(
                "Không tìm thấy ffprobe để xác minh các phân đoạn tạm (đã giữ nguyên file tạm)."
                    .to_string(),
            );
        }
        // Only remove if segments exist yet ffprobe confirmed none are valid; keep if any file is large
        let has_substantial_file = segments.iter().any(|(_, _, sz)| *sz >= 64 * 1024);
        if has_substantial_file {
            return Err(
                "Không xác minh được phân đoạn video hợp lệ dù dữ liệu tạm còn lớn (đã giữ nguyên file tạm để khôi phục)."
                    .to_string(),
            );
        }
        let _ = tokio::fs::remove_dir_all(session_dir).await;
        return Ok(Vec::new());
    }

    let mut finalized_items: Vec<FinalizedMedia> = Vec::new();
    let mut mp4_errors: Vec<String> = Vec::new();
    let mut mkv_errors: Vec<String> = Vec::new();
    let group_total = groups.len();

    for (idx, group) in groups.iter().enumerate() {
        let target_mp4 = make_group_output_path(output_mp4_path, idx);
        let group_run_paths = group.all_run_paths();
        let hls_playlist_path = session_dir.join(format!("remux_group_{}.m3u8", idx));
        write_hls_vod_playlist_for_group(&hls_playlist_path, &group_run_paths, &segment_durations)
            .await?;
        let group_files = group.all_files();
        let concat_path = session_dir.join(format!("concat_group_{}.txt", idx));
        write_concat_file_for_group(&concat_path, &group_files).await?;

        let group_input_bytes: u64 = group_files
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
            .sum();
        let (tmp_mp4, tmp_mp4_on_target) =
            choose_remux_temp_path(session_dir, &target_mp4, idx, group_input_bytes, "tmp.mp4")
                .await;
        if tmp_mp4_on_target {
            if let Some(ref mut guard) = write_guard {
                guard.track(&tmp_mp4);
            }
        }
        let _ = tokio::fs::remove_file(&tmp_mp4).await;
        let use_faststart = group_input_bytes <= FASTSTART_MAX_INPUT_BYTES;
        let max_cap_secs = compute_remux_max_timeout_secs(group_input_bytes);
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Finalize,
                "remux_start",
                format!(
                    "Bắt đầu đóng gói nhóm {}/{}: {} segment ({} runs, {:.1} MB, faststart={})",
                    idx + 1,
                    group_total,
                    group.segment_count(),
                    group.runs.len(),
                    group_input_bytes as f64 / (1024.0 * 1024.0),
                    use_faststart
                ),
            )
            .details(format!(
                "Đích: {}\nTimeout trần: {}s",
                target_mp4.display(),
                max_cap_secs
            )),
        );

        let primary_audio_mode = if group.has_audio {
            RemuxAudioMode::ResyncAac
        } else {
            RemuxAudioMode::CopyRaw
        };

        let mut ok = false;
        let mut err = String::new();
        let mut probed_opt: Option<crate::editor::ProbedMedia> = None;

        let has_real_durations = !group_files.is_empty()
            && group_files.iter().all(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| segment_durations.contains_key(n))
            });
        let clamp_extinf = |p: &Path| -> f64 {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string());
            match name.and_then(|n| segment_durations.get(&n).copied()) {
                Some(d) if d.is_finite() && d > 0.0 => d.min(15.0),
                _ => 4.0,
            }
        };
        let group_expected_dur_secs: f64 = group_files.iter().map(|p| clamp_extinf(p)).sum();
        // Only enforce the 50% truncation rejection when durations came from real `#EXTINF` entries,
        // avoiding false MP4 rejection on LL-HLS / <2s segment streams missing `index.m3u8`.
        let group_min_dur_opt =
            (has_real_durations && group_expected_dur_secs >= 20.0).then_some(group_expected_dur_secs);

        let cap_leading_trim = |raw: Option<f64>, expected_dur: f64| -> Option<f64> {
            let t = raw?;
            if expected_dur <= 2.5 {
                return None;
            }
            let max_trim = 15.0_f64.min((expected_dur * 0.35).min(expected_dur - 2.0));
            if max_trim <= 0.15 {
                return None;
            }
            Some(t.min(max_trim))
        };
        let adjust_expected_min = |expected: Option<f64>, trim: Option<f64>| -> Option<f64> {
            let e = expected?;
            let rem = (e - trim.unwrap_or(0.0)).max(0.0);
            (rem >= 10.0).then_some(rem)
        };

        let group_start_pct = (idx as f64 / group_total as f64) * 100.0;
        let group_end_pct = ((idx + 1) as f64 / group_total as f64) * 100.0;
        let group_span_pct = group_end_pct - group_start_pct;
        let group_progress = make_scaled_progress(on_progress.as_ref(), group_start_pct, group_end_pct);

        // Multi-run path: normalize each discontinuity run individually into MPEG-TS (preserving Annex-B
        // SPS/PPS with zero MP4 `elst` priming accumulation, independent PTS reset, leading trim,
        // trailing apad/-shortest, or silent audio synthesis if a run lacked audio) then stitch with
        // `-c:v copy` and a SINGLE audio AAC encode pass so discontinuities never accumulate A/V drift.
        if group.runs.len() > 1 {
            let mut run_ts_paths: Vec<PathBuf> = Vec::with_capacity(group.runs.len());
            let mut run_m3u8_paths: Vec<PathBuf> = Vec::with_capacity(group.runs.len());
            let mut any_run_ok = false;
            let mut multi_err = String::new();
            let runs_total_dur: f64 = group
                .runs
                .iter()
                .map(|r| r.files.iter().map(|p| clamp_extinf(p)).sum::<f64>().max(0.1))
                .sum();
            let mut run_cursor_pct = group_start_pct;
            let runs_band_pct = group_span_pct * 0.80;

            for (r_idx, run) in group.runs.iter().enumerate() {
                let run_m3u8 = session_dir.join(format!("remux_group_{}_run_{}.m3u8", idx, r_idx));
                let run_ts = session_dir.join(format!("remux_group_{}_run_{}.tmp.ts", idx, r_idx));
                let _ = tokio::fs::remove_file(&run_ts).await;
                if let Err(e) = write_hls_vod_playlist_for_group(
                    &run_m3u8,
                    std::slice::from_ref(&run.files),
                    &segment_durations,
                )
                .await
                {
                    multi_err = e;
                    continue;
                }
                run_m3u8_paths.push(run_m3u8.clone());

                let run_bytes: u64 = run
                    .files
                    .iter()
                    .filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len()))
                    .sum();
                let run_expected_dur_secs: f64 = run.files.iter().map(|p| clamp_extinf(p)).sum();
                let run_has_real_durs = !run.files.is_empty()
                    && run.files.iter().all(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| segment_durations.contains_key(n))
                    });
                let run_slice_pct = if runs_total_dur > 0.0 {
                    (run_expected_dur_secs.max(0.1) / runs_total_dur) * runs_band_pct
                } else {
                    runs_band_pct / group.runs.len() as f64
                };
                let run_progress = make_scaled_progress(
                    on_progress.as_ref(),
                    run_cursor_pct,
                    run_cursor_pct + run_slice_pct,
                );
                run_cursor_pct += run_slice_pct;

                let leading_trim = if run.has_audio {
                    let raw = match run.leading_video_delay_secs {
                        Some(d) => Some(d),
                        None => match run.files.first() {
                            Some(first) => probe_run_leading_video_delay_secs(ffmpeg_path, first).await,
                            None => None,
                        },
                    };
                    cap_leading_trim(raw, run_expected_dur_secs)
                } else {
                    None
                };
                let synthesize_silent = group.has_audio && !run.has_audio;
                let run_opts = RemuxOptions {
                    dts_delta_threshold_secs: Some(60),
                    leading_trim_secs: leading_trim,
                    target_sample_rate: group.target_sample_rate,
                    target_audio_channels: group.target_audio_channels,
                    audio_bitrate_kbps: group.audio_bitrate_kbps.max(256),
                    pad_trailing_audio: group.has_audio && run.has_audio,
                    synthesize_silent_audio: synthesize_silent,
                    is_hevc: group.is_hevc,
                    video_track_timescale: None,
                    expected_has_audio: group.has_audio,
                    expected_min_duration_secs: adjust_expected_min(
                        (run_has_real_durs && run_expected_dur_secs >= 20.0)
                            .then_some(run_expected_dur_secs),
                        leading_trim,
                    ),
                    verify_tight_av_sync: false,
                };
                let run_mode = if run.has_audio {
                    RemuxAudioMode::ResyncAac
                } else {
                    RemuxAudioMode::CopyRaw
                };

                let (r_ok, r_err, _) = match run_ffmpeg_remux_input(
                    ffmpeg_path,
                    &run_m3u8,
                    true,
                    &run_ts,
                    false,
                    run_mode,
                    false,
                    run_bytes,
                    run_opts,
                    Some((run_expected_dur_secs - leading_trim.unwrap_or(0.0)).max(0.5)),
                    run_progress,
                )
                .await
                {
                    Ok(res) => res,
                    Err(e) => (false, e, None),
                };
                if r_ok {
                    any_run_ok = true;
                    run_ts_paths.push(run_ts);
                } else {
                    let _ = tokio::fs::remove_file(&run_ts).await;
                    let note = format!("run {}/{} bỏ qua do lỗi: {}", r_idx + 1, group.runs.len(), r_err);
                    crate::logger::warn(&format!("Per-run TS normalization: {}", note));
                    if multi_err.is_empty() {
                        multi_err = note;
                    } else {
                        multi_err.push_str(" | ");
                        multi_err.push_str(&note);
                    }
                }
            }

            let concat_norm_path = session_dir.join(format!("concat_norm_group_{}.txt", idx));
            if any_run_ok && !run_ts_paths.is_empty() {
                if let Err(e) = write_concat_file_for_group(&concat_norm_path, &run_ts_paths).await {
                    err = e;
                } else {
                    let concat_progress = make_scaled_progress(
                        on_progress.as_ref(),
                        group_start_pct + runs_band_pct,
                        group_end_pct,
                    );
                    // Single final concat pass: copy video bitstream directly and encode audio ONCE
                    // across all runs so there is only 1 AAC priming delay for the entire output MP4.
                    let final_stitch_mode = if group.has_audio {
                        RemuxAudioMode::ResyncAac
                    } else {
                        RemuxAudioMode::CopyRaw
                    };
                    let (c_ok, c_err, c_probed) = match run_ffmpeg_remux_input(
                        ffmpeg_path,
                        &concat_norm_path,
                        false,
                        &tmp_mp4,
                        true,
                        final_stitch_mode,
                        use_faststart,
                        group_input_bytes,
                        RemuxOptions {
                            is_hevc: group.is_hevc,
                            target_sample_rate: group.target_sample_rate,
                            target_audio_channels: group.target_audio_channels,
                            audio_bitrate_kbps: group.audio_bitrate_kbps,
                            expected_has_audio: group.has_audio,
                            expected_min_duration_secs: if run_ts_paths.len() == group.runs.len() {
                                group_min_dur_opt
                            } else {
                                None
                            },
                            ..RemuxOptions::default()
                        },
                        Some(group_expected_dur_secs),
                        concat_progress,
                    )
                    .await
                    {
                        Ok(res) => res,
                        Err(e) => (false, e, None),
                    };
                    ok = c_ok;
                    err = c_err;
                    probed_opt = c_probed;
                }
            } else {
                err = multi_err;
            }

            let _ = tokio::fs::remove_file(&concat_norm_path).await;
            for p in run_ts_paths {
                let _ = tokio::fs::remove_file(&p).await;
            }
            for p in run_m3u8_paths {
                let _ = tokio::fs::remove_file(&p).await;
            }
            if !ok && !err.is_empty() {
                mp4_errors.push(format!("MP4 per-run normalize: {}", err));
            }
        }

        // Single-run primary (or fallback when multi-run stitch fails):
        // Try lossless `-c copy -bsf:a aac_adtstoasc` FIRST on clean single-run AAC streams,
        // verifying tight A/V duration & PCM frame-count alignment before accepting.
        if !ok {
            let leading_trim = if group.has_audio {
                let raw = match group.runs.first().and_then(|r| r.leading_video_delay_secs) {
                    Some(d) => Some(d),
                    None => match group.runs.first().and_then(|r| r.files.first()) {
                        Some(first) => probe_run_leading_video_delay_secs(ffmpeg_path, first).await,
                        None => None,
                    },
                };
                cap_leading_trim(raw, group_expected_dur_secs)
            } else {
                None
            };

            let lossless_eligible = group.runs.len() == 1
                && group.has_audio
                && group.has_aac
                && leading_trim.is_none()
                && group.source_sample_rate.is_some_and(|sr| sr >= 32000);
            if lossless_eligible {
                let lossless_opts = RemuxOptions {
                    dts_delta_threshold_secs: Some(60),
                    leading_trim_secs: None,
                    target_sample_rate: group.target_sample_rate,
                    target_audio_channels: group.target_audio_channels,
                    audio_bitrate_kbps: group.audio_bitrate_kbps,
                    pad_trailing_audio: false,
                    synthesize_silent_audio: false,
                    is_hevc: group.is_hevc,
                    video_track_timescale: None,
                    expected_has_audio: true,
                    expected_min_duration_secs: group_min_dur_opt,
                    verify_tight_av_sync: true,
                };
                let (ok_lossless, err_lossless, probed_lossless) = match run_ffmpeg_remux_input(
                    ffmpeg_path,
                    &hls_playlist_path,
                    true,
                    &tmp_mp4,
                    true,
                    RemuxAudioMode::CopyWithAdtsBsf,
                    use_faststart,
                    group_input_bytes,
                    lossless_opts,
                    Some(group_expected_dur_secs.max(0.5)),
                    group_progress.clone(),
                )
                .await
                {
                    Ok(res) => res,
                    Err(e) => (false, e, None),
                };
                if ok_lossless {
                    ok = true;
                    err = err_lossless;
                    probed_opt = probed_lossless;
                } else {
                    crate::logger::info(&format!(
                        "Lossless copy skipped ({}); falling back to ResyncAac",
                        err_lossless
                    ));
                }
            }
        }

        if !ok {
            let leading_trim = if group.has_audio {
                let raw = match group.runs.first().and_then(|r| r.leading_video_delay_secs) {
                    Some(d) => Some(d),
                    None => match group.runs.first().and_then(|r| r.files.first()) {
                        Some(first) => probe_run_leading_video_delay_secs(ffmpeg_path, first).await,
                        None => None,
                    },
                };
                cap_leading_trim(raw, group_expected_dur_secs)
            } else {
                None
            };
            let single_opts = RemuxOptions {
                dts_delta_threshold_secs: Some(60),
                leading_trim_secs: leading_trim,
                target_sample_rate: group.target_sample_rate,
                target_audio_channels: group.target_audio_channels,
                audio_bitrate_kbps: group.audio_bitrate_kbps,
                pad_trailing_audio: false,
                synthesize_silent_audio: false,
                is_hevc: group.is_hevc,
                video_track_timescale: None,
                expected_has_audio: group.has_audio,
                expected_min_duration_secs: adjust_expected_min(group_min_dur_opt, leading_trim),
                verify_tight_av_sync: false,
            };

            let (ok_hls, err_hls, probed_hls) = match run_ffmpeg_remux_input(
                ffmpeg_path,
                &hls_playlist_path,
                true,
                &tmp_mp4,
                true,
                primary_audio_mode,
                use_faststart,
                group_input_bytes,
                single_opts,
                Some((group_expected_dur_secs - leading_trim.unwrap_or(0.0)).max(0.5)),
                group_progress.clone(),
            )
            .await
            {
                Ok(res) => res,
                Err(e) => (false, e, None),
            };
            ok = ok_hls;
            err = err_hls;
            probed_opt = probed_hls;

            if !ok && group.has_audio {
                mp4_errors.push(if err.is_empty() {
                    "MP4 HLS (aresample AAC) thất bại không rõ chi tiết".to_string()
                } else {
                    err.clone()
                });
                let retry_mode = if group.has_aac {
                    RemuxAudioMode::CopyWithAdtsBsf
                } else {
                    RemuxAudioMode::CopyRaw
                };
                // Clear leading_trim_secs on `-c copy` retries to avoid misaligned GOP cuts
                let copy_retry_opts = RemuxOptions {
                    leading_trim_secs: None,
                    ..single_opts
                };
                let (ok_retry, err_retry, probed_retry) = match run_ffmpeg_remux_input(
                    ffmpeg_path,
                    &hls_playlist_path,
                    true,
                    &tmp_mp4,
                    true,
                    retry_mode,
                    use_faststart,
                    group_input_bytes,
                    copy_retry_opts,
                    Some(group_expected_dur_secs),
                    group_progress.clone(),
                )
                .await
                {
                    Ok(res) => res,
                    Err(e) => (false, e, None),
                };
                ok = ok_retry;
                err = err_retry;
                probed_opt = probed_retry;
            }
            // Fallback: concat demuxer if HLS demuxer rejects unusual segments
            if !ok {
                mp4_errors.push(if err.is_empty() {
                    "MP4 HLS remux thất bại không rõ chi tiết".to_string()
                } else {
                    err.clone()
                });
                let concat_opts = RemuxOptions {
                    dts_delta_threshold_secs: None,
                    leading_trim_secs: None,
                    target_sample_rate: group.target_sample_rate,
                    target_audio_channels: group.target_audio_channels,
                    audio_bitrate_kbps: group.audio_bitrate_kbps,
                    pad_trailing_audio: false,
                    synthesize_silent_audio: false,
                    is_hevc: group.is_hevc,
                    video_track_timescale: None,
                    expected_has_audio: group.has_audio,
                    expected_min_duration_secs: group_min_dur_opt,
                    verify_tight_av_sync: false,
                };
                let (ok_concat, err_concat, probed_concat) = match run_ffmpeg_remux_input(
                    ffmpeg_path,
                    &concat_path,
                    false,
                    &tmp_mp4,
                    true,
                    primary_audio_mode,
                    use_faststart,
                    group_input_bytes,
                    concat_opts,
                    Some(group_expected_dur_secs),
                    group_progress.clone(),
                )
                .await
                {
                    Ok(res) => res,
                    Err(e) => (false, e, None),
                };
                ok = ok_concat;
                err = err_concat;
                probed_opt = probed_concat;
            }
            if !ok && group.has_aac {
                mp4_errors.push(if err.is_empty() {
                    "MP4 concat (aresample AAC) thất bại không rõ chi tiết".to_string()
                } else {
                    err.clone()
                });
                let (ok_concat_copy, err_concat_copy, probed_concat_copy) =
                    match run_ffmpeg_remux_input(
                        ffmpeg_path,
                        &concat_path,
                        false,
                        &tmp_mp4,
                        true,
                        RemuxAudioMode::CopyWithAdtsBsf,
                        use_faststart,
                        group_input_bytes,
                        RemuxOptions {
                            is_hevc: group.is_hevc,
                            expected_has_audio: group.has_audio,
                            expected_min_duration_secs: group_min_dur_opt,
                            ..RemuxOptions::default()
                        },
                        Some(group_expected_dur_secs),
                        group_progress.clone(),
                    )
                    .await
                    {
                        Ok(res) => res,
                        Err(e) => (false, e, None),
                    };
                ok = ok_concat_copy;
                err = err_concat_copy;
                probed_opt = probed_concat_copy;
            }
        }

        if ok {
            if let Some(ref mut guard) = write_guard {
                guard.track(&target_mp4);
            }
            if let Err(e) = rename_with_windows_retry(&tmp_mp4, &target_mp4).await {
                let _ = tokio::fs::remove_file(&tmp_mp4).await;
                return Err(format!("Không hoàn tất đổi tên file MP4: {}", e));
            }
            let probed = probed_opt.ok_or_else(|| {
                "Không có metadata hợp lệ sau khi xác minh file MP4.".to_string()
            })?;
            let _ = tokio::fs::remove_file(&hls_playlist_path).await;
            let _ = tokio::fs::remove_file(&concat_path).await;
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::Finalize,
                    "remux_mp4_ok",
                    format!(
                        "Đóng gói MP4 hoàn tất ({} segment, {:.1} MB): {}",
                        group.segment_count(),
                        probed.file_size_bytes as f64 / (1024.0 * 1024.0),
                        target_mp4
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("recording.mp4")
                    ),
                )
                .details(format!("Đường dẫn: {}", target_mp4.display())),
            );
            finalized_items.push(FinalizedMedia {
                path: target_mp4,
                duration_secs: probed.duration_secs.round().max(1.0) as u64,
                width: probed.width,
                height: probed.height,
                file_size_bytes: probed.file_size_bytes,
            });
            // Remove this completed group's segments so a later group failure cannot cause
            // orphan recovery to infinitely re-export already finalized groups.
            if group_total > 1 {
                for p in &group_files {
                    let _ = tokio::fs::remove_file(p).await;
                }
            }
            continue;
        }
        mp4_errors.push(if err.is_empty() {
            "MP4 remux thất bại không có chi tiết".to_string()
        } else {
            err
        });

        let target_mkv = target_mp4.with_extension("mkv");
        let (tmp_mkv, tmp_mkv_on_target) =
            choose_remux_temp_path(session_dir, &target_mkv, idx, group_input_bytes, "tmp.mkv")
                .await;
        if tmp_mkv_on_target {
            if let Some(ref mut guard) = write_guard {
                guard.track(&tmp_mkv);
            }
        }
        let _ = tokio::fs::remove_file(&tmp_mkv).await;
        let (mut mkv_ok, mut mkv_err, mut mkv_probed) = match run_ffmpeg_remux_input(
            ffmpeg_path,
            &hls_playlist_path,
            true,
            &tmp_mkv,
            false,
            RemuxAudioMode::CopyRaw,
            false,
            group_input_bytes,
            RemuxOptions {
                dts_delta_threshold_secs: Some(60),
                expected_has_audio: group.has_audio,
                // Safety-net fallback: never discard playable video on estimated duration mismatch.
                expected_min_duration_secs: None,
                ..RemuxOptions::default()
            },
            Some(group_expected_dur_secs),
            group_progress.clone(),
        )
        .await
        {
            Ok(res) => res,
            Err(e) => (false, e, None),
        };
        if !mkv_ok {
            let (ok_c, err_c, probed_c) = match run_ffmpeg_remux_input(
                ffmpeg_path,
                &concat_path,
                false,
                &tmp_mkv,
                false,
                RemuxAudioMode::CopyRaw,
                false,
                group_input_bytes,
                RemuxOptions {
                    expected_has_audio: group.has_audio,
                    expected_min_duration_secs: None,
                    ..RemuxOptions::default()
                },
                Some(group_expected_dur_secs),
                group_progress.clone(),
            )
            .await
            {
                Ok(res) => res,
                Err(e) => (false, e, None),
            };
            mkv_ok = ok_c;
            mkv_err = err_c;
            mkv_probed = probed_c;
        }
        let _ = tokio::fs::remove_file(&hls_playlist_path).await;
        let _ = tokio::fs::remove_file(&concat_path).await;
        if mkv_ok {
            if let Some(ref mut guard) = write_guard {
                guard.track(&target_mkv);
            }
            if let Err(e) = rename_with_windows_retry(&tmp_mkv, &target_mkv).await {
                let _ = tokio::fs::remove_file(&tmp_mkv).await;
                let _ = tokio::fs::remove_file(&tmp_mp4).await;
                return Err(format!("Không hoàn tất đổi tên file MKV: {}", e));
            }
            let probed = mkv_probed.ok_or_else(|| {
                "Không có metadata hợp lệ sau khi xác minh file MKV.".to_string()
            })?;
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Finalize,
                    "remux_mkv_fallback",
                    format!(
                        "Đóng gói MP4 thất bại, chuyển sang MKV dự phòng ({} segment, {:.1} MB)",
                        group.segment_count(),
                        probed.file_size_bytes as f64 / (1024.0 * 1024.0)
                    ),
                )
                .error_code("MP4_REMUX_FALLBACK_MKV")
                .details(format!(
                    "Đích MKV: {}\nLý do MP4 thất bại:\n{}",
                    target_mkv.display(),
                    mp4_errors.join("\n")
                )),
            );
            finalized_items.push(FinalizedMedia {
                path: target_mkv,
                duration_secs: probed.duration_secs.round().max(1.0) as u64,
                width: probed.width,
                height: probed.height,
                file_size_bytes: probed.file_size_bytes,
            });
            if group_total > 1 {
                for p in &group_files {
                    let _ = tokio::fs::remove_file(p).await;
                }
            }
        } else {
            let _ = tokio::fs::remove_file(&tmp_mkv).await;
            mkv_errors.push(if mkv_err.is_empty() {
                "MKV fallback thất bại không có chi tiết".to_string()
            } else {
                mkv_err
            });
        }
        let _ = tokio::fs::remove_file(&tmp_mp4).await;
    }

    if finalized_items.is_empty() {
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

    if finalized_items.len() == group_total {
        let _ = tokio::fs::remove_dir_all(session_dir).await;
    } else {
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Error,
                crate::activity_log::LogCategory::Finalize,
                "finalize_partial_failure",
                format!(
                    "Chỉ đóng gói được {}/{} nhóm video — đã giữ nguyên thư mục tạm để tránh mất dữ liệu.",
                    finalized_items.len(),
                    group_total
                ),
            )
            .error_code("FINALIZE_PARTIAL_FAILURE")
            .details(format!(
                "Thư mục tạm: {}\nMP4 lỗi: {}\nMKV lỗi: {}",
                session_dir.display(),
                mp4_errors.join(" ; "),
                mkv_errors.join(" ; ")
            )),
        );
    }
    Ok(finalized_items)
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
            stream_title: Some("Test title".into()),
            peak_viewers: Some(123),
            min_segment_num: 0,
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
        assert_eq!(compute_remux_max_timeout_secs(0), 600);
        assert_eq!(compute_remux_max_timeout_secs(100 * 1024 * 1024), 600);
        assert_eq!(compute_remux_max_timeout_secs(2 * 1024 * 1024 * 1024), 2048);
        assert_eq!(compute_remux_max_timeout_secs(20 * 1024 * 1024 * 1024), 10800);
        assert_eq!(compute_remux_max_timeout_secs(60 * 1024 * 1024 * 1024), 10800);
    }

    #[test]
    fn incremental_session_metrics_tracks_segments_tmp_and_gaps() {
        let root = std::env::temp_dir().join(format!("sv_inc_metrics_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();

        let mut tracker = SessionMetricsTracker::default();
        let (b0, d0, c0, p0) = update_session_metrics_incremental(&root, &mut tracker);
        assert_eq!((b0, d0, c0, p0), (0, 0, 0, 0));

        std::fs::write(root.join("seg_00000.ts"), vec![1u8; 500]).unwrap();
        std::fs::write(root.join("seg_00001.ts.tmp"), vec![2u8; 200]).unwrap();

        let (b1, d1, c1, p1) = update_session_metrics_incremental(&root, &mut tracker);
        assert_eq!(b1, 500);
        assert_eq!(d1, 4);
        assert_eq!(c1, 1);
        assert_eq!(p1, 700);
        assert_eq!(tracker.next_seg_num, 1);

        // Simulate reconnect jump (skipping seg_00001..00002 to seg_00003) and forcing periodic rescan
        std::fs::write(root.join("seg_00003.ts"), vec![3u8; 900]).unwrap();
        tracker.last_full_scan_at = Some(Utc::now() - chrono::Duration::seconds(60));
        let (b2, d2, c2, p2) = update_session_metrics_incremental(&root, &mut tracker);
        assert_eq!(b2, 1400);
        assert_eq!(d2, 8);
        assert_eq!(c2, 2);
        assert_eq!(p2, 1400);
        assert_eq!(tracker.next_seg_num, 4);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn segment_signature_detects_audio_channel_changes() {
        let stereo = SegmentSignature {
            vcodec: "h264".into(),
            width: 1920,
            height: 1080,
            pix_fmt: None,
            profile: None,
            level: None,
            color_primaries: None,
            color_transfer: None,
            color_space: None,
            sar: None,
            acodec: Some("aac".into()),
            sample_rate: Some(48000),
            audio_channels: Some(2),
            audio_bitrate_bps: None,
            video_start_time: None,
            audio_start_time: None,
        };
        let mono = SegmentSignature {
            audio_channels: Some(1),
            ..stereo.clone()
        };
        let lower_res = SegmentSignature {
            width: 1280,
            height: 720,
            ..stereo.clone()
        };
        assert_ne!(stereo, mono);
        assert!(stereo.video_compatible_with(&mono));
        assert!(!stereo.video_compatible_with(&lower_res));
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

    #[tokio::test]
    async fn finalize_hls_remux_preserves_exact_av_sync_without_concat_drift() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(&ffmpeg) else {
            return;
        };

        let root = std::env::temp_dir().join(format!("sv_av_sync_test_{}", uuid::Uuid::new_v4()));
        let sess_dir = root.join(".tmp_sessions").join("sync1");
        tokio::fs::create_dir_all(&sess_dir).await.unwrap();

        // Produce 4x 4-second B-frame HLS segments (16s total) just like live recording
        let mut gen = tokio::process::Command::new(&ffmpeg);
        gen.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=16:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=16",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-bf",
            "2",
            "-g",
            "60",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-f",
            "hls",
            "-hls_time",
            "4",
            "-hls_list_size",
            "0",
            "-hls_flags",
            "append_list+omit_endlist",
            "-hls_segment_filename",
            sess_dir.join("seg_%05d.ts").to_str().unwrap(),
            sess_dir.join("index.m3u8").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut gen);
        assert!(gen.output().await.unwrap().status.success());

        let out_mp4 = root.join("synced.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &sess_dir, &out_mp4)
            .await
            .unwrap();
        assert_eq!(finalized.len(), 1);

        let mut probe = tokio::process::Command::new(&ffprobe);
        probe
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,duration",
                "-of",
                "json",
            ])
            .arg(&finalized[0]);
        apply_no_window_tokio(&mut probe);
        let out = probe.output().await.unwrap();
        assert!(out.status.success());
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut v_dur = 0.0_f64;
        let mut a_dur = 0.0_f64;
        for st in json["streams"].as_array().unwrap() {
            let ct = st["codec_type"].as_str().unwrap_or("");
            let d = st["duration"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            if ct == "video" {
                v_dur = d;
            } else if ct == "audio" {
                a_dur = d;
            }
        }
        assert!(
            (v_dur - 16.0).abs() < 0.05 && (a_dur - 16.0).abs() < 0.08 && (v_dur - a_dur).abs() < 0.08,
            "Expected exact 16s without concat drift, got v={:.3}s a={:.3}s",
            v_dur,
            a_dur
        );

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[test]
    fn dual_stream_hls_args_preserve_shared_clock_without_start_at_zero() {
        let stream = ResolvedStream {
            stream_url: "http://127.0.0.1:9000/hls-relay/tok1/playlist.m3u8".to_string(),
            http_headers: std::collections::HashMap::new(),
            audio_url: Some("http://127.0.0.1:9000/hls-relay/tok2/playlist.m3u8".to_string()),
            audio_headers: std::collections::HashMap::new(),
            resolution_label: Some("1080p".to_string()),
            height: Some(1080),
            skip_browser_cookies: false,
            is_hls: true,
            is_dash_segments: false,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: None,
            viewer_count: None,
            category: None,
        };
        let args = build_ffmpeg_hls_args(&stream, Path::new("C:\\temp\\sess"), 0, None);
        assert!(args.contains(&"-copyts".to_string()));
        assert!(!args.contains(&"-start_at_zero".to_string()));
        let delta_idx = args
            .iter()
            .position(|a| a == "-max_interleave_delta")
            .expect("missing -max_interleave_delta");
        assert_eq!(args[delta_idx + 1], "15000000");
        let live_idx = args
            .iter()
            .position(|a| a == "-live_start_index")
            .expect("missing -live_start_index");
        assert_eq!(args[live_idx + 1], "-3");
    }

    #[tokio::test]
    async fn finalize_hls_remux_fills_audio_gaps_so_pcm_duration_matches_video() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(&ffmpeg) else {
            return;
        };

        let root = std::env::temp_dir().join(format!("sv_audio_gap_test_{}", uuid::Uuid::new_v4()));
        let sess_dir = root.join(".tmp_sessions").join("gap1");
        tokio::fs::create_dir_all(&sess_dir).await.unwrap();

        // seg_00000: 2.0s video + 2.0s audio starting at t=0.0s
        let mut g0 = tokio::process::Command::new(&ffmpeg);
        g0.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2.0:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=2.0",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-output_ts_offset",
            "0.0",
            sess_dir.join("seg_00000.ts").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut g0);
        assert!(g0.output().await.unwrap().status.success());

        // seg_00001: 2.0s video starting at t=2.0s, but audio starts at t=3.6s (1.6s dropped chunk!)
        let mut g1 = tokio::process::Command::new(&ffmpeg);
        g1.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2.0:size=320x240:rate=30",
            "-itsoffset",
            "1.6",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=0.4",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-output_ts_offset",
            "2.0",
            sess_dir.join("seg_00001.ts").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut g1);
        assert!(g1.output().await.unwrap().status.success());

        tokio::fs::write(
            sess_dir.join("index.m3u8"),
            "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXTINF:2.0,\nseg_00000.ts\n#EXTINF:2.0,\nseg_00001.ts\n#EXT-X-ENDLIST\n",
        )
        .await
        .unwrap();

        let out_mp4 = root.join("gap_repaired.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &sess_dir, &out_mp4)
            .await
            .unwrap();
        assert_eq!(finalized.len(), 1);

        let mut probe = tokio::process::Command::new(&ffprobe);
        probe
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,duration,nb_frames,sample_rate",
                "-of",
                "json",
            ])
            .arg(&finalized[0]);
        apply_no_window_tokio(&mut probe);
        let out = probe.output().await.unwrap();
        assert!(out.status.success());
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut v_dur = 0.0_f64;
        let mut a_dur = 0.0_f64;
        let mut a_pcm_dur = 0.0_f64;
        for st in json["streams"].as_array().unwrap() {
            let ct = st["codec_type"].as_str().unwrap_or("");
            let d = st["duration"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0);
            if ct == "video" {
                v_dur = d;
            } else if ct == "audio" {
                a_dur = d;
                let nb = st["nb_frames"]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);
                let sr = st["sample_rate"]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(48000.0);
                a_pcm_dur = nb * 1024.0 / sr;
            }
        }
        assert!(
            (v_dur - 4.0).abs() < 0.15
                && (a_dur - 4.0).abs() < 0.15
                && (a_pcm_dur - v_dur).abs() < 0.15,
            "Expected repaired PCM audio to fill 1.6s gap and match video: v={:.3}s a={:.3}s pcm={:.3}s",
            v_dur,
            a_dur,
            a_pcm_dur
        );

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    async fn probe_stream_timing(ffprobe: &Path, media_path: &Path) -> (f64, f64, f64, f64) {
        let mut probe = tokio::process::Command::new(ffprobe);
        probe
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,start_time,duration",
                "-of",
                "json",
            ])
            .arg(media_path);
        apply_no_window_tokio(&mut probe);
        let out = probe.output().await.unwrap();
        assert!(out.status.success());
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut v_start = 0.0_f64;
        let mut v_dur = 0.0_f64;
        let mut a_start = 0.0_f64;
        let mut a_dur = 0.0_f64;
        for st in json["streams"].as_array().unwrap() {
            let ct = st["codec_type"].as_str().unwrap_or("");
            let s = st["start_time"]
                .as_str()
                .and_then(|x| x.parse::<f64>().ok())
                .unwrap_or(0.0);
            let d = st["duration"]
                .as_str()
                .and_then(|x| x.parse::<f64>().ok())
                .unwrap_or(0.0);
            if ct == "video" {
                v_start = s;
                v_dur = d;
            } else if ct == "audio" {
                a_start = s;
                a_dur = d;
            }
        }
        (v_start, v_dur, a_start, a_dur)
    }

    #[tokio::test]
    async fn finalize_asymmetric_gt10s_video_skip_stays_in_sync() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(&ffmpeg) else {
            return;
        };

        let root = std::env::temp_dir().join(format!("sv_asym_skip_{}", uuid::Uuid::new_v4()));
        let src_dir = root.join("src");
        let sess_dir = root.join(".tmp_sessions").join("asym1");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&sess_dir).await.unwrap();

        let mut gv = tokio::process::Command::new(&ffmpeg);
        gv.current_dir(&src_dir).args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=30:size=160x120:rate=30",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "60",
            "-keyint_min",
            "60",
            "-sc_threshold",
            "0",
            "-f",
            "hls",
            "-hls_segment_type",
            "fmp4",
            "-hls_time",
            "2",
            "-hls_list_size",
            "0",
            "-hls_fmp4_init_filename",
            "v_init.mp4",
            "-hls_segment_filename",
            "v_%03d.m4s",
            "v.m3u8",
        ]);
        apply_no_window_tokio(&mut gv);
        assert!(gv.output().await.unwrap().status.success());

        let mut ga = tokio::process::Command::new(&ffmpeg);
        ga.current_dir(&src_dir).args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='if(between(t,2.0,2.2)+between(t,26.0,26.2),sin(2*PI*1000*t),0)':s=48000:d=30",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-f",
            "hls",
            "-hls_segment_type",
            "fmp4",
            "-hls_time",
            "2",
            "-hls_list_size",
            "0",
            "-hls_fmp4_init_filename",
            "a_init.mp4",
            "-hls_segment_filename",
            "a_%03d.m4s",
            "a.m3u8",
        ]);
        apply_no_window_tokio(&mut ga);
        assert!(ga.output().await.unwrap().status.success());

        // Drop 12s of video (004..009) and 8s of audio (005..008) -> >10s asymmetric jump
        let v_raw = tokio::fs::read_to_string(src_dir.join("v.m3u8")).await.unwrap();
        let a_raw = tokio::fs::read_to_string(src_dir.join("a.m3u8")).await.unwrap();
        let strip_segs = |body: &str, drop_names: &[&str]| -> String {
            let mut out = String::new();
            let mut skip_next = false;
            let lines: Vec<&str> = body.lines().collect();
            let mut i = 0;
            while i < lines.len() {
                if lines[i].starts_with("#EXTINF:") && i + 1 < lines.len() {
                    let next = lines[i + 1].trim();
                    if drop_names.contains(&next) {
                        i += 2;
                        skip_next = true;
                        continue;
                    }
                }
                if !skip_next || !lines[i].trim().is_empty() {
                    out.push_str(lines[i]);
                    out.push('\n');
                }
                skip_next = false;
                i += 1;
            }
            out
        };
        tokio::fs::write(
            src_dir.join("v_gap.m3u8"),
            strip_segs(
                &v_raw,
                &[
                    "v_004.m4s",
                    "v_005.m4s",
                    "v_006.m4s",
                    "v_007.m4s",
                    "v_008.m4s",
                    "v_009.m4s",
                ],
            ),
        )
        .await
        .unwrap();
        tokio::fs::write(
            src_dir.join("a_gap.m3u8"),
            strip_segs(&a_raw, &["a_005.m4s", "a_006.m4s", "a_007.m4s", "a_008.m4s"]),
        )
        .await
        .unwrap();

        let mut rec = tokio::process::Command::new(&ffmpeg);
        rec.current_dir(&src_dir).args([
            "-y",
            "-loglevel",
            "warning",
            "-copyts",
            "-fflags",
            "+genpts+discardcorrupt",
            "-allowed_extensions",
            "ALL",
            "-i",
            "v_gap.m3u8",
            "-fflags",
            "+genpts+discardcorrupt",
            "-allowed_extensions",
            "ALL",
            "-i",
            "a_gap.m3u8",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0?",
            "-max_interleave_delta",
            "5000000",
            "-c",
            "copy",
            "-max_muxing_queue_size",
            "4096",
            "-f",
            "hls",
            "-hls_segment_type",
            "mpegts",
            "-hls_time",
            "4",
            "-hls_list_size",
            "0",
            "-hls_flags",
            "append_list+omit_endlist",
            "-start_number",
            "0",
            "-hls_segment_filename",
            sess_dir.join("seg_%05d.ts").to_str().unwrap(),
            sess_dir.join("index.m3u8").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut rec);
        assert!(rec.output().await.unwrap().status.success());

        let out_mp4 = root.join("asym_fixed.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &sess_dir, &out_mp4)
            .await
            .unwrap();
        assert_eq!(finalized.len(), 1);

        let (_, v_dur, _, a_dur) = probe_stream_timing(&ffprobe, &finalized[0]).await;
        assert!(
            (v_dur - 30.0).abs() < 0.2 && (a_dur - 30.0).abs() < 0.2 && (v_dur - a_dur).abs() < 0.15,
            "Expected asymmetric >10s skip to stay synced near 30s, got v={:.3}s a={:.3}s",
            v_dur,
            a_dur
        );

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[tokio::test]
    async fn finalize_trims_leading_audio_when_video_starts_late() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(&ffmpeg) else {
            return;
        };

        let root = std::env::temp_dir().join(format!("sv_lead_trim_{}", uuid::Uuid::new_v4()));
        let src_dir = root.join("src");
        let sess_dir = root.join(".tmp_sessions").join("trim1");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&sess_dir).await.unwrap();

        let mut gv = tokio::process::Command::new(&ffmpeg);
        gv.args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=9:size=160x120:rate=30",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "30",
            "-output_ts_offset",
            "103.0",
            src_dir.join("v.ts").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut gv);
        assert!(gv.output().await.unwrap().status.success());

        let mut ga = tokio::process::Command::new(&ffmpeg);
        ga.args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=12",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-output_ts_offset",
            "100.0",
            src_dir.join("a.ts").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut ga);
        assert!(ga.output().await.unwrap().status.success());

        let mut rec = tokio::process::Command::new(&ffmpeg);
        rec.args([
            "-y",
            "-loglevel",
            "error",
            "-copyts",
            "-fflags",
            "+genpts+discardcorrupt",
            "-i",
            src_dir.join("v.ts").to_str().unwrap(),
            "-fflags",
            "+genpts+discardcorrupt",
            "-i",
            src_dir.join("a.ts").to_str().unwrap(),
            "-map",
            "0:v:0",
            "-map",
            "1:a:0?",
            "-max_interleave_delta",
            "5000000",
            "-c",
            "copy",
            "-f",
            "hls",
            "-hls_segment_type",
            "mpegts",
            "-hls_time",
            "4",
            "-hls_list_size",
            "0",
            "-hls_flags",
            "append_list+omit_endlist",
            "-start_number",
            "0",
            "-hls_segment_filename",
            sess_dir.join("seg_%05d.ts").to_str().unwrap(),
            sess_dir.join("index.m3u8").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut rec);
        assert!(rec.output().await.unwrap().status.success());

        let out_mp4 = root.join("trimmed.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &sess_dir, &out_mp4)
            .await
            .unwrap();
        assert_eq!(finalized.len(), 1);

        let (v_start, v_dur, a_start, a_dur) = probe_stream_timing(&ffprobe, &finalized[0]).await;
        assert!(
            v_start < 0.25 && a_start < 0.25 && (v_dur - a_dur).abs() < 0.15,
            "Expected leading audio trimmed so both start near 0s: v_start={:.3} v_dur={:.3} a_start={:.3} a_dur={:.3}",
            v_start,
            v_dur,
            a_start,
            a_dur
        );

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[tokio::test]
    async fn finalize_multi_run_missing_audio_in_run0_merges_into_single_synced_mp4() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(&ffmpeg) else {
            return;
        };

        let root = std::env::temp_dir().join(format!("sv_multirun_{}", uuid::Uuid::new_v4()));
        let src_dir = root.join("src");
        let sess_dir = root.join(".tmp_sessions").join("mr1");
        tokio::fs::create_dir_all(&src_dir).await.unwrap();
        tokio::fs::create_dir_all(&sess_dir).await.unwrap();

        let make_ts = |args: Vec<String>| {
            let ff = ffmpeg.clone();
            async move {
                let mut cmd = tokio::process::Command::new(&ff);
                cmd.args(&args);
                apply_no_window_tokio(&mut cmd);
                assert!(cmd.output().await.unwrap().status.success());
            }
        };

        // Run 1: 100..108s video (8s), audio stops 2s early (100..106s)
        make_ts(vec![
            "-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=8:size=160x120:rate=30",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-output_ts_offset", "100.0",
            src_dir.join("r1_v.ts").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;
        make_ts(vec![
            "-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=6",
            "-c:a", "aac", "-b:a", "128k", "-output_ts_offset", "100.0",
            src_dir.join("r1_a.ts").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;
        make_ts(vec![
            "-y", "-loglevel", "error", "-copyts", "-i", src_dir.join("r1_v.ts").to_str().unwrap(),
            "-i", src_dir.join("r1_a.ts").to_str().unwrap(),
            "-map", "0:v:0", "-map", "1:a:0", "-c", "copy",
            "-f", "hls", "-hls_segment_type", "mpegts", "-hls_time", "4", "-hls_list_size", "0",
            "-hls_flags", "append_list+omit_endlist",
            "-start_number", "0",
            "-hls_segment_filename", sess_dir.join("seg_%05d.ts").to_str().unwrap(),
            sess_dir.join("index.m3u8").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;

        let n1 = count_existing_segments(&sess_dir);

        // Run 2: 155..163s video (8s), audio starts 4.5s late (159.5..163s -> first segment has NO audio!)
        make_ts(vec![
            "-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=8:size=160x120:rate=30",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-output_ts_offset", "155.0",
            src_dir.join("r2_v.ts").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;
        make_ts(vec![
            "-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:duration=3.5",
            "-c:a", "aac", "-b:a", "128k", "-output_ts_offset", "159.5",
            src_dir.join("r2_a.ts").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;
        make_ts(vec![
            "-y", "-loglevel", "error", "-copyts", "-i", src_dir.join("r2_v.ts").to_str().unwrap(),
            "-i", src_dir.join("r2_a.ts").to_str().unwrap(),
            "-map", "0:v:0", "-map", "1:a:0", "-c", "copy",
            "-f", "hls", "-hls_segment_type", "mpegts", "-hls_time", "4", "-hls_list_size", "0",
            "-hls_flags", "append_list+discont_start+omit_endlist",
            "-start_number", &n1.to_string(),
            "-hls_segment_filename", sess_dir.join("seg_%05d.ts").to_str().unwrap(),
            sess_dir.join("index.m3u8").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;

        let n2 = count_existing_segments(&sess_dir);

        // Run 3: backward PTS reset (10..16s), video starts 2s late (12..16s) vs audio (10..16s)
        make_ts(vec![
            "-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=4:size=160x120:rate=30",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-output_ts_offset", "12.0",
            src_dir.join("r3_v.ts").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;
        make_ts(vec![
            "-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000:duration=6",
            "-c:a", "aac", "-b:a", "128k", "-output_ts_offset", "10.0",
            src_dir.join("r3_a.ts").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;
        make_ts(vec![
            "-y", "-loglevel", "error", "-copyts", "-i", src_dir.join("r3_v.ts").to_str().unwrap(),
            "-i", src_dir.join("r3_a.ts").to_str().unwrap(),
            "-map", "0:v:0", "-map", "1:a:0", "-c", "copy",
            "-f", "hls", "-hls_segment_type", "mpegts", "-hls_time", "4", "-hls_list_size", "0",
            "-hls_flags", "append_list+discont_start+omit_endlist",
            "-start_number", &n2.to_string(),
            "-hls_segment_filename", sess_dir.join("seg_%05d.ts").to_str().unwrap(),
            sess_dir.join("index.m3u8").to_str().unwrap(),
        ].into_iter().map(String::from).collect()).await;

        let out_mp4 = root.join("merged_3runs.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &sess_dir, &out_mp4)
            .await
            .unwrap();
        assert_eq!(
            finalized.len(),
            1,
            "Expected 3 same-resolution runs to merge into 1 MP4 even when run 2 starts without audio, got {:?}",
            finalized
        );
        assert!(verify_output_media(&ffmpeg, &finalized[0]).await.is_ok());

        let (v_start, v_dur, a_start, a_dur) = probe_stream_timing(&ffprobe, &finalized[0]).await;
        assert!(
            v_start < 0.25 && a_start < 0.25 && (v_dur - a_dur).abs() < 0.20,
            "Expected merged multi-run MP4 to stay synced: v_start={:.3} v_dur={:.3} a_start={:.3} a_dur={:.3}",
            v_start,
            v_dur,
            a_start,
            a_dur
        );

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[test]
    fn push_input_args_handles_rtsp_socks_and_headers_cleanly() {
        let mut headers = std::collections::HashMap::new();
        headers.insert("Referer".to_string(), "https://kick.com/".to_string());
        headers.insert("Host".to_string(), "evil.example".to_string());
        headers.insert("Accept-Encoding".to_string(), "gzip".to_string());
        headers.insert("Connection".to_string(), "keep-alive".to_string());

        let stream_http = ResolvedStream {
            stream_url: "https://cdn.kick.com/live/master".to_string(),
            http_headers: headers,
            audio_url: None,
            audio_headers: std::collections::HashMap::new(),
            resolution_label: Some("1080p".to_string()),
            height: Some(1080),
            skip_browser_cookies: false,
            is_hls: true,
            is_dash_segments: false,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: None,
            viewer_count: None,
            category: None,
        };
        let args_http = build_ffmpeg_hls_args(
            &stream_http,
            Path::new("C:\\temp\\s"),
            0,
            Some("socks5://127.0.0.1:1080"),
        );
        assert!(!args_http.contains(&"-http_proxy".to_string()));
        assert!(args_http.contains(&"-allowed_extensions".to_string()));
        assert!(args_http.contains(&"-max_reload".to_string()));
        let h_idx = args_http.iter().position(|a| a == "-headers").unwrap();
        let h_val = &args_http[h_idx + 1];
        assert!(h_val.contains("Referer: https://kick.com/"));
        assert!(!h_val.contains("Host:"));
        assert!(!h_val.contains("Accept-Encoding:"));
        assert!(!h_val.contains("Connection:"));

        let stream_rtsp = ResolvedStream {
            stream_url: "rtsp://cam.example.com/live/1".to_string(),
            http_headers: std::collections::HashMap::new(),
            audio_url: None,
            audio_headers: std::collections::HashMap::new(),
            resolution_label: Some("720p".to_string()),
            height: Some(720),
            skip_browser_cookies: false,
            is_hls: false,
            is_dash_segments: false,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: None,
            viewer_count: None,
            category: None,
        };
        let args_rtsp = build_ffmpeg_hls_args(&stream_rtsp, Path::new("C:\\temp\\s"), 0, None);
        assert!(args_rtsp.windows(2).any(|w| w[0] == "-rtsp_transport" && w[1] == "tcp"));
        assert!(args_rtsp.windows(2).any(|w| w[0] == "-timeout" && w[1] == "25000000"));
        assert!(args_rtsp.windows(2).any(|w| w[0] == "-analyzeduration" && w[1] == "5000000"));
    }

    #[test]
    fn push_input_args_dash_relay_omits_hls_only_options() {
        let caps = FfmpegHlsCaps {
            extension_picky: true,
            allowed_segment_extensions: true,
        };
        let dash_url = "http://127.0.0.1:64545/dash-relay/tok-123/manifest.mpd";
        let headers = std::collections::HashMap::new();

        for is_hls_flag in [false, true] {
            let mut input_args = Vec::new();
            push_input_args_with_caps(&mut input_args, dash_url, &headers, None, is_hls_flag, false, caps);

            assert!(input_args.windows(2).any(|w| w[0] == "-seekable" && w[1] == "0"));
            assert!(input_args.windows(2).any(|w| w[0] == "-allowed_extensions" && w[1] == "ALL"));
            assert!(input_args.windows(2).any(|w| w[0] == "-fflags" && w[1] == "+discardcorrupt"));
            assert!(input_args.windows(2).any(|w| w[0] == "-analyzeduration" && w[1] == "4000000"));

            for forbidden in [
                "-live_start_index",
                "-m3u8_hold_counters",
                "-seg_max_retry",
                "-http_persistent",
                "-extension_picky",
                "-allowed_segment_extensions",
                "-reconnect_streamed",
                "-max_reload",
            ] {
                assert!(
                    !input_args.contains(&forbidden.to_string()),
                    "unexpected HLS-only/override flag {} on DASH input (is_hls={})",
                    forbidden,
                    is_hls_flag
                );
            }
        }

        let dash_stream = ResolvedStream {
            stream_url: dash_url.to_string(),
            http_headers: headers.clone(),
            audio_url: None,
            audio_headers: std::collections::HashMap::new(),
            resolution_label: Some("1080p".to_string()),
            height: Some(1080),
            skip_browser_cookies: false,
            is_hls: false,
            is_dash_segments: true,
            resolved_by_streamlink: false,
            resolved_cookie_path: None,
            resolved_cookie_browser: None,
            stream_title: None,
            viewer_count: None,
            category: None,
        };
        let full_dash_args = build_ffmpeg_hls_args(&dash_stream, Path::new("C:\\temp\\s"), 0, None);
        assert!(full_dash_args.contains(&"-copyts".to_string()));
        assert!(full_dash_args.windows(2).any(|w| w[0] == "-seekable" && w[1] == "0"));
        assert!(full_dash_args.windows(2).any(|w| w[0] == "-allowed_extensions" && w[1] == "ALL"));
        assert!(!full_dash_args.contains(&"-live_start_index".to_string()));

        // Ensure HLS relay still receives all HLS-only options when caps are enabled
        let mut hls_args = Vec::new();
        push_input_args_with_caps(
            &mut hls_args,
            "http://127.0.0.1:64545/hls-relay/tok-123/playlist.m3u8",
            &headers,
            None,
            true,
            false,
            caps,
        );
        for required in [
            "-live_start_index",
            "-m3u8_hold_counters",
            "-seg_max_retry",
            "-http_persistent",
            "-extension_picky",
            "-allowed_segment_extensions",
            "-max_reload",
        ] {
            assert!(
                hls_args.contains(&required.to_string()),
                "missing HLS option {} on HLS relay input",
                required
            );
        }
    }

    #[tokio::test]
    async fn finalize_hevc_sets_hvc1_and_upsamples_8khz_audio_to_48khz() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let Some(ffprobe) = resolve_ffprobe_path_from_ffmpeg(&ffmpeg) else {
            return;
        };

        let root = std::env::temp_dir().join(format!("sv_hevc_8k_{}", uuid::Uuid::new_v4()));
        let sess_dir = root.join(".tmp_sessions").join("s_hevc");
        tokio::fs::create_dir_all(&sess_dir).await.unwrap();

        let mut gen = tokio::process::Command::new(&ffmpeg);
        gen.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=160x120:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=8000:duration=2",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            "-ar",
            "8000",
            "-f",
            "mpegts",
            sess_dir.join("seg_00000.ts").to_str().unwrap(),
        ]);
        apply_no_window_tokio(&mut gen);
        if !gen.output().await.map(|o| o.status.success()).unwrap_or(false) {
            let _ = tokio::fs::remove_dir_all(&root).await;
            return;
        }
        tokio::fs::write(
            sess_dir.join("index.m3u8"),
            "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXTINF:2.0,\nseg_00000.ts\n#EXT-X-ENDLIST\n",
        )
        .await
        .unwrap();

        let out_mp4 = root.join("hevc_8k.mp4");
        let finalized = finalize_session_to_mp4(&ffmpeg, &sess_dir, &out_mp4)
            .await
            .unwrap();
        assert_eq!(finalized.len(), 1);

        let mut probe = tokio::process::Command::new(&ffprobe);
        probe
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,codec_tag_string,sample_rate",
                "-of",
                "json",
            ])
            .arg(&finalized[0]);
        apply_no_window_tokio(&mut probe);
        let out = probe.output().await.unwrap();
        assert!(out.status.success());
        let json: Value = serde_json::from_slice(&out.stdout).unwrap();
        let mut saw_hvc1 = false;
        let mut saw_48k = false;
        for st in json["streams"].as_array().unwrap() {
            let ct = st["codec_type"].as_str().unwrap_or("");
            if ct == "video" {
                saw_hvc1 = st["codec_tag_string"].as_str() == Some("hvc1");
            } else if ct == "audio" {
                saw_48k = st["sample_rate"].as_str() == Some("48000");
            }
        }
        assert!(saw_hvc1, "Expected HEVC MP4 codec tag hvc1, got {}", json);
        assert!(saw_48k, "Expected 8kHz audio upsampled to 48000 Hz, got {}", json);

        let _ = tokio::fs::remove_dir_all(&root).await;
    }

    #[test]
    fn regression_playlist_duration_ignores_nan_inf_and_missing_dir_errors() {
        let root = std::env::temp_dir().join(format!("sv_rec_reg_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("index.m3u8"),
            "#EXTM3U\n#EXTINF:NaN,\nseg_0.ts\n#EXTINF:inf,\nseg_1.ts\n#EXTINF:2.5,\nseg_2.ts\n#EXTINF:3.5,\nseg_3.ts\n",
        )
        .unwrap();
        assert_eq!(read_playlist_duration_secs(&root), 6);
        assert_eq!(read_playlist_duration_secs_from(&root, 0), 6);
        assert_eq!(read_playlist_duration_secs_from(&root, 2), 6);
        assert_eq!(read_playlist_duration_secs_from(&root, 3), 4);

        let padded = root.join("padded");
        std::fs::create_dir_all(&padded).unwrap();
        std::fs::write(
            padded.join("index.m3u8"),
            "#EXTM3U\r\n#EXTINF:4.0,\r\nseg_00000.ts\r\n#EXTINF:4.0,\r\nseg_00001.ts\r\n#EXTINF:5.2,\r\nseg_00002.ts\r\n#EXTINF:6.8,\r\nseg_00003.ts\r\n",
        )
        .unwrap();
        assert_eq!(read_playlist_duration_secs_from(&padded, 0), 20);
        assert_eq!(read_playlist_duration_secs_from(&padded, 2), 12);

        let missing = root.join("does_not_exist");
        assert!(try_collect_non_empty_segments(&missing).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn regression_verify_output_media_rejects_missing_expected_audio() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let root = std::env::temp_dir().join(format!("sv_verify_aud_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let silent_mp4 = root.join("video_only.mp4");
        let mut gen = tokio::process::Command::new(&ffmpeg);
        gen.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=160x120:rate=15",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-an",
        ])
        .arg(&silent_mp4);
        apply_no_window_tokio(&mut gen);
        assert!(gen.output().await.unwrap().status.success());

        let res = verify_output_media_with_expectations(&ffmpeg, &silent_mp4, true, None).await;
        assert!(res.is_err(), "expected error when expected_has_audio=true on silent video");

        let ok_res = verify_output_media_with_expectations(&ffmpeg, &silent_mp4, false, None).await;
        assert!(ok_res.is_ok(), "expected ok when expected_has_audio=false: {:?}", ok_res);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn promote_orphaned_tmp_segments_rescues_short_recording() {
        let root = std::env::temp_dir().join(format!("sv_promote_tmp_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let tmp_seg = root.join("seg_00000.ts.tmp");
        let tiny_tmp = root.join("seg_00001.ts.tmp");
        std::fs::write(&tmp_seg, vec![0x47u8; 1024]).unwrap();
        std::fs::write(&tiny_tmp, vec![0x47u8; 32]).unwrap();

        let promoted = promote_orphaned_tmp_segments(&root);
        assert_eq!(promoted, 1);
        assert!(root.join("seg_00000.ts").is_file());
        assert!(!tmp_seg.exists());
        assert!(tiny_tmp.is_file(), "tiny <188B tmp segment must not be promoted");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn push_input_args_handles_facebook_dash_mpd_cleanly() {
        let mut args = Vec::new();
        let headers = std::collections::HashMap::new();
        push_input_args_with_caps(
            &mut args,
            "https://video.xx.fbcdn.net/live/stream.mpd?token=1",
            &headers,
            None,
            false,
            false,
            FfmpegHlsCaps {
                extension_picky: true,
                allowed_segment_extensions: true,
            },
        );
        let seekable_pos = args.iter().position(|a| a == "-seekable").expect("-seekable missing");
        assert_eq!(args.get(seekable_pos + 1).map(String::as_str), Some("0"));
        assert!(args.contains(&"-allowed_extensions".to_string()));
        assert!(args.contains(&"ALL".to_string()));
        assert!(
            !args.contains(&"-extension_picky".to_string()),
            "DASH .mpd must not pass -extension_picky (unsupported by FFmpeg dash demuxer)"
        );
        assert!(
            !args.contains(&"-reconnect_streamed".to_string()),
            "DASH .mpd must not pass -reconnect_streamed"
        );
    }

    #[test]
    fn auto_split_stage_and_part_metrics_filter_by_segment_range() {
        let root = std::env::temp_dir().join(format!("sv_split_test_{}", uuid::Uuid::new_v4()));
        let src = root.join("src");
        let staging = root.join("staging");
        std::fs::create_dir_all(&src).unwrap();
        for i in 0..5u32 {
            std::fs::write(src.join(format!("seg_{:05}.ts", i)), vec![0x47u8; 1024 * (i as usize + 1)]).unwrap();
        }

        let (bytes_from_2, est_secs, highest) = compute_current_part_metrics(&src, 2);
        assert_eq!(bytes_from_2, 1024 * (3 + 4 + 5));
        assert_eq!(est_secs, 12);
        assert_eq!(highest, Some(4));

        let (count, staged_bytes, originals) = stage_segments_for_split(&src, &staging, 1, 4).unwrap();
        assert_eq!(count, 3);
        assert_eq!(staged_bytes, 1024 * (2 + 3 + 4));
        assert_eq!(originals.len(), 3);
        assert!(!staging.join("seg_00000.ts").exists());
        assert!(staging.join("seg_00001.ts").is_file());
        assert!(staging.join("seg_00003.ts").is_file());
        assert!(!staging.join("seg_00004.ts").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn auto_split_preserves_m3u8_and_min_seg_num_filters_runs() {
        let root = std::env::temp_dir().join(format!("sv_m3u8_slice_{}", uuid::Uuid::new_v4()));
        let src = root.join("src");
        let staging = root.join("staging");
        std::fs::create_dir_all(&src).unwrap();
        for i in 0..5u32 {
            std::fs::write(src.join(format!("seg_{:05}.ts", i)), vec![0x47u8; 512]).unwrap();
        }
        let playlist = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:2
#EXTINF:1.600000,
seg_00000.ts
#EXTINF:1.600000,
seg_00001.ts
#EXT-X-DISCONTINUITY
#EXTINF:1.800000,
seg_00002.ts
#EXTINF:1.700000,
seg_00003.ts
#EXTINF:1.900000,
seg_00004.ts
";
        std::fs::write(src.join("index.m3u8"), playlist).unwrap();

        let (count, _, _) = stage_segments_for_split(&src, &staging, 1, 4).unwrap();
        assert_eq!(count, 3);
        let sliced = std::fs::read_to_string(staging.join("index.m3u8")).unwrap();
        assert!(sliced.contains("#EXT-X-DISCONTINUITY"));
        assert!(sliced.contains("#EXTINF:1.600000,\nseg_00001.ts"));
        assert!(sliced.contains("#EXTINF:1.800000,\nseg_00002.ts"));
        assert!(sliced.contains("#EXTINF:1.700000,\nseg_00003.ts"));
        assert!(!sliced.contains("seg_00000.ts"));
        assert!(!sliced.contains("seg_00004.ts"));
        assert!(sliced.ends_with("#EXT-X-ENDLIST\n"));

        let runs_filtered = parse_playlist_discontinuity_runs(playlist, &src, 2);
        assert_eq!(runs_filtered.len(), 1);
        assert_eq!(runs_filtered[0].len(), 3);
        assert!(runs_filtered[0][0].ends_with("seg_00002.ts"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn monotonic_metrics_tracker_survives_auto_split_pruning() {
        let root = std::env::temp_dir().join(format!("sv_mono_metrics_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("seg_00000.ts"), vec![0x47u8; 1000]).unwrap();
        std::fs::write(root.join("seg_00001.ts"), vec![0x47u8; 1000]).unwrap();

        let mut tracker = SessionMetricsTracker::default();
        let (b1, _, _, pb1) = update_session_metrics_incremental(&root, &mut tracker);
        assert_eq!(b1, 2000);
        assert_eq!(pb1, 2000);

        // Simulate Auto-Split deleting seg_00000 & seg_00001 while adding seg_00002
        std::fs::remove_file(root.join("seg_00000.ts")).unwrap();
        std::fs::remove_file(root.join("seg_00001.ts")).unwrap();
        tracker.pruned_bytes = tracker.pruned_bytes.saturating_add(2000);
        tracker.settled_bytes = tracker.settled_bytes.saturating_sub(2000);
        tracker.part_start_seg = 2;
        tracker.current_part_bytes = 0;
        std::fs::write(root.join("seg_00002.ts"), vec![0x47u8; 500]).unwrap();

        let (b2, _, _, pb2) = update_session_metrics_incremental(&root, &mut tracker);
        assert_eq!(b2, 2500, "monotonic bytes must not drop after Auto-Split pruning");
        assert!(pb2 >= pb1);
        assert_eq!(tracker.current_part_bytes, 500);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pipe_hls_args_use_copyts_without_genpts_and_adaptive_bitrate() {
        let args = build_ffmpeg_pipe_hls_args(Path::new("C:\\temp\\s"), 0);
        assert!(args.contains(&"-copyts".to_string()));
        assert!(args.contains(&"+discardcorrupt".to_string()));
        assert!(!args.iter().any(|a| a.contains("+genpts")));
        assert_eq!(compute_adaptive_audio_bitrate_kbps(1, None), 128);
        assert_eq!(compute_adaptive_audio_bitrate_kbps(2, None), 192);
        assert_eq!(compute_adaptive_audio_bitrate_kbps(2, Some(256_000)), 256);
        assert_eq!(compute_adaptive_audio_bitrate_kbps(6, None), 384);
    }

    #[test]
    fn consolidate_drops_short_blip_and_remerges_adjacent_compatible_groups() {
        let make_sig = |w: u32, h: u32| SegmentSignature {
            vcodec: "h264".to_string(),
            width: w,
            height: h,
            pix_fmt: Some("yuv420p".to_string()),
            profile: Some("High".to_string()),
            level: Some(40),
            color_primaries: None,
            color_transfer: None,
            color_space: None,
            sar: Some("1:1".to_string()),
            acodec: Some("aac".to_string()),
            sample_rate: Some(48000),
            audio_channels: Some(2),
            audio_bitrate_bps: Some(192_000),
            video_start_time: None,
            audio_start_time: None,
        };
        let make_run = |prefix: &str, count: usize| ValidatedRun {
            files: (0..count)
                .map(|i| PathBuf::from(format!("{}_{:03}.ts", prefix, i)))
                .collect(),
            has_audio: true,
            leading_video_delay_secs: None,
        };
        let durs = std::collections::HashMap::new(); // fallback 4s/segment
        // Group A: 40 segs = 160s (1080p)
        // Group B: 5 segs = 20s (480p blip)
        // Group C: 35 segs = 140s (1080p)
        let groups = vec![
            (vec![make_run("a", 40)], Some(make_sig(1920, 1080))),
            (vec![make_run("b", 5)], Some(make_sig(854, 480))),
            (vec![make_run("c", 35)], Some(make_sig(1920, 1080))),
        ];

        let out = consolidate_and_drop_blip_groups(groups, &durs);
        assert_eq!(out.len(), 1, "adjacent 1080p groups should re-merge after dropping 20s blip");
        assert_eq!(out[0].0.len(), 2);
        let total_segs: usize = out[0].0.iter().map(|r| r.files.len()).sum();
        assert_eq!(total_segs, 75);
    }
}
