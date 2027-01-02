use crate::library_sync::{normalize_path_key, ActiveWriteGuard};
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
    #[serde(default)]
    pub display_width: u32,
    #[serde(default)]
    pub display_height: u32,
    pub fps: f64,
    pub has_audio: bool,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub audio_sample_rate: Option<u32>,
    pub audio_channels: Option<u32>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportEncoder {
    #[default]
    Auto,
    Amf,
    Nvenc,
    Qsv,
    Cpu,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableVideoEncoder {
    pub id: ExportEncoder,
    pub label: String,
    pub codec: String,
    pub hardware: bool,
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
    #[serde(default)]
    pub encoder: ExportEncoder,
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
    pub encoder_used: String,
    pub recording: Option<RecordingEntry>,
    pub deleted_sources: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditorExportJobStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorExportQueueJob {
    pub id: String,
    pub output_file_name: String,
    pub output_dir: String,
    pub clip_count: usize,
    pub segment_count: usize,
    pub frame_accurate: bool,
    pub quality: ExportQuality,
    pub encoder: ExportEncoder,
    pub delete_sources_after: bool,
    pub status: EditorExportJobStatus,
    pub percent: f64,
    pub status_text: String,
    pub mode: String,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub result: Option<EditorExportResult>,
    pub error: Option<String>,
    pub source_paths: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DeferredSourceDelete {
    pub owner_job_id: String,
    pub output_path: String,
    pub file_path: String,
    pub recording_id: Option<String>,
}

#[derive(Debug, Clone)]
struct QueuedExportItem {
    job: EditorExportQueueJob,
    request: EditorExportRequest,
}

#[derive(Default)]
struct ExportQueueState {
    items: Vec<QueuedExportItem>,
    active_job_id: Option<String>,
    active_cancel: Option<watch::Sender<bool>>,
    worker_running: bool,
    deferred_deletes: Vec<DeferredSourceDelete>,
}

pub struct EditorExportQueue {
    inner: tokio::sync::Mutex<ExportQueueState>,
}

impl Default for EditorExportQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorExportQueue {
    pub fn new() -> Self {
        Self {
            inner: tokio::sync::Mutex::new(ExportQueueState::default()),
        }
    }

    pub async fn has_active_work(&self) -> bool {
        let state = self.inner.lock().await;
        state.active_cancel.is_some()
            || state.items.iter().any(|item| {
                matches!(
                    item.job.status,
                    EditorExportJobStatus::Queued | EditorExportJobStatus::Running
                )
            })
    }

    pub async fn list_jobs(&self) -> Vec<EditorExportQueueJob> {
        let state = self.inner.lock().await;
        state.items.iter().map(|i| i.job.clone()).collect()
    }

    pub async fn enqueue(
        &self,
        request: EditorExportRequest,
        default_save_dir: &str,
    ) -> Result<(EditorExportQueueJob, Vec<EditorExportQueueJob>, bool), String> {
        if request.clips.is_empty() {
            return Err("Vui lòng thêm ít nhất 1 video để xuất.".to_string());
        }

        let display_stem = sanitize_filename_segment(
            request
                .output_file_name
                .trim()
                .strip_suffix(".mp4")
                .or_else(|| request.output_file_name.trim().strip_suffix(".MP4"))
                .unwrap_or_else(|| request.output_file_name.trim()),
        );
        let display_name = if display_stem.is_empty() {
            "edited_video.mp4".to_string()
        } else {
            format!("{}.mp4", display_stem)
        };

        let out_dir = match request
            .output_dir
            .as_deref()
            .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').trim())
        {
            Some(d) if !d.is_empty() => PathBuf::from(d),
            _ => PathBuf::from(default_save_dir).join("Edited"),
        };

        let mut seen_sources = HashSet::new();
        let mut source_paths = Vec::new();
        let mut segment_count = 0usize;
        for clip in &request.clips {
            segment_count += clip.segments.len().max(1);
            let trimmed = clip.file_path.trim();
            let norm = normalize_path_key(Path::new(trimmed));
            if !norm.is_empty() && seen_sources.insert(norm) {
                source_paths.push(trimmed.to_string());
            }
        }

        let initial_mode = if request.frame_accurate {
            "reencode".to_string()
        } else {
            "fastCopy".to_string()
        };

        let job = EditorExportQueueJob {
            id: Uuid::new_v4().to_string(),
            output_file_name: display_name,
            output_dir: out_dir.to_string_lossy().to_string(),
            clip_count: request.clips.len(),
            segment_count,
            frame_accurate: request.frame_accurate,
            quality: request.quality,
            encoder: request.encoder,
            delete_sources_after: request.delete_sources_after,
            status: EditorExportJobStatus::Queued,
            percent: 0.0,
            status_text: "Đang chờ trong hàng đợi...".to_string(),
            mode: initial_mode,
            created_at: chrono::Utc::now().to_rfc3339(),
            started_at: None,
            finished_at: None,
            result: None,
            error: None,
            source_paths,
        };

        let mut state = self.inner.lock().await;
        state.items.push(QueuedExportItem {
            job: job.clone(),
            request,
        });

        while state.items.len() > 50 {
            let protected_owners: HashSet<String> = state
                .deferred_deletes
                .iter()
                .map(|d| d.owner_job_id.clone())
                .collect();
            if let Some(rm_idx) = state.items.iter().position(|item| {
                matches!(
                    item.job.status,
                    EditorExportJobStatus::Completed
                        | EditorExportJobStatus::Failed
                        | EditorExportJobStatus::Cancelled
                ) && !protected_owners.contains(&item.job.id)
            }) {
                state.items.remove(rm_idx);
            } else {
                break;
            }
        }

        let should_spawn = !state.worker_running;
        if should_spawn {
            state.worker_running = true;
        }
        let snapshot = state.items.iter().map(|i| i.job.clone()).collect();
        Ok((job, snapshot, should_spawn))
    }

    pub async fn take_next_queued(
        &self,
    ) -> Option<(
        String,
        EditorExportRequest,
        watch::Receiver<bool>,
        Vec<EditorExportQueueJob>,
    )> {
        let mut state = self.inner.lock().await;
        let next_idx = state
            .items
            .iter()
            .position(|item| item.job.status == EditorExportJobStatus::Queued);

        let Some(idx) = next_idx else {
            state.worker_running = false;
            state.active_job_id = None;
            state.active_cancel = None;
            return None;
        };

        let (tx, rx) = watch::channel(false);
        let job_id = {
            let item = &mut state.items[idx];
            item.job.status = EditorExportJobStatus::Running;
            item.job.percent = 1.0;
            item.job.status_text = "Đang chuẩn bị xuất video...".to_string();
            item.job.started_at = Some(chrono::Utc::now().to_rfc3339());
            item.job.id.clone()
        };
        let req = state.items[idx].request.clone();
        state.active_job_id = Some(job_id.clone());
        state.active_cancel = Some(tx);
        let snapshot = state.items.iter().map(|i| i.job.clone()).collect();
        Some((job_id, req, rx, snapshot))
    }

    fn drain_eligible_deferred_deletes(state: &mut ExportQueueState) -> Vec<DeferredSourceDelete> {
        let blocked_paths: HashSet<String> = state
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.job.status,
                    EditorExportJobStatus::Queued
                        | EditorExportJobStatus::Running
                        | EditorExportJobStatus::Failed
                )
            })
            .flat_map(|item| {
                item.job
                    .source_paths
                    .iter()
                    .map(|p| normalize_path_key(Path::new(p)))
            })
            .collect();

        let mut ready = Vec::new();
        let mut remaining = Vec::new();
        for entry in state.deferred_deletes.drain(..) {
            let norm = normalize_path_key(Path::new(&entry.file_path));
            if blocked_paths.contains(&norm) {
                remaining.push(entry);
            } else {
                ready.push(entry);
            }
        }
        state.deferred_deletes = remaining;
        ready
    }

    pub async fn finish_running_job(
        &self,
        job_id: &str,
        outcome: Result<EditorExportResult, (bool, String)>,
    ) -> (Vec<DeferredSourceDelete>, Vec<EditorExportQueueJob>) {
        let mut state = self.inner.lock().await;
        let now = chrono::Utc::now().to_rfc3339();

        let mut new_deferred_deletes = Vec::new();
        if let Some(item) = state.items.iter_mut().find(|i| i.job.id == job_id) {
            match outcome {
                Ok(result) => {
                    item.job.status = EditorExportJobStatus::Completed;
                    item.job.percent = 100.0;
                    item.job.finished_at = Some(now);
                    item.job.status_text = "Xuất video hoàn tất!".to_string();
                    item.job.mode = if result.used_fast_copy {
                        "fastCopy".to_string()
                    } else {
                        "reencode".to_string()
                    };
                    item.job.error = None;

                    if item.request.delete_sources_after
                        && (!item.request.add_to_library || result.recording.is_some())
                        && result.file_size_bytes > 0
                        && Path::new(&result.output_path).is_file()
                    {
                        let out_key = normalize_path_key(Path::new(&result.output_path));
                        for clip in &item.request.clips {
                            let trimmed = clip.file_path.trim();
                            if !trimmed.is_empty()
                                && normalize_path_key(Path::new(trimmed)) != out_key
                            {
                                new_deferred_deletes.push(DeferredSourceDelete {
                                    owner_job_id: job_id.to_string(),
                                    output_path: result.output_path.clone(),
                                    file_path: trimmed.to_string(),
                                    recording_id: clip.recording_id.clone(),
                                });
                            }
                        }
                    }

                    item.job.result = Some(result);
                }
                Err((true, _)) => {
                    item.job.status = EditorExportJobStatus::Cancelled;
                    item.job.finished_at = Some(now);
                    item.job.status_text = "Đã hủy xuất video.".to_string();
                    item.job.error = None;
                }
                Err((false, msg)) => {
                    item.job.status = EditorExportJobStatus::Failed;
                    item.job.finished_at = Some(now);
                    item.job.status_text = "Xuất video thất bại".to_string();
                    item.job.error = Some(msg);
                }
            }
        }
        state.deferred_deletes.extend(new_deferred_deletes);

        if state.active_job_id.as_deref() == Some(job_id) {
            state.active_job_id = None;
            state.active_cancel = None;
        }

        let ready_deletes = Self::drain_eligible_deferred_deletes(&mut state);
        let has_pending_for_job = state
            .deferred_deletes
            .iter()
            .any(|d| d.owner_job_id == job_id);
        if has_pending_for_job {
            if let Some(item) = state.items.iter_mut().find(|i| i.job.id == job_id) {
                if item.job.status == EditorExportJobStatus::Completed {
                    item.job.status_text =
                        "Xuất xong (chờ job khác dùng chung file gốc)".to_string();
                }
            }
        }

        let snapshot = state.items.iter().map(|i| i.job.clone()).collect();
        (ready_deletes, snapshot)
    }

    pub async fn record_deleted_sources(
        &self,
        deleted_counts_by_owner: &HashMap<String, usize>,
    ) -> Vec<EditorExportQueueJob> {
        let mut state = self.inner.lock().await;
        let still_pending: HashSet<String> = state
            .deferred_deletes
            .iter()
            .map(|d| d.owner_job_id.clone())
            .collect();
        for item in &mut state.items {
            if let Some(count) = deleted_counts_by_owner.get(&item.job.id) {
                if let Some(ref mut res) = item.job.result {
                    res.deleted_sources += *count;
                }
            }
            if item.job.status == EditorExportJobStatus::Completed
                && !still_pending.contains(&item.job.id)
                && item.job.status_text.contains("chờ job khác")
            {
                item.job.status_text = "Xuất video hoàn tất!".to_string();
            }
        }
        state.items.iter().map(|i| i.job.clone()).collect()
    }

    pub async fn cancel_or_remove_job(
        &self,
        job_id: &str,
    ) -> (Vec<DeferredSourceDelete>, Vec<EditorExportQueueJob>) {
        let mut state = self.inner.lock().await;
        if state.active_job_id.as_deref() == Some(job_id) {
            if let Some(ref tx) = state.active_cancel {
                let _ = tx.send(true);
            }
            if let Some(item) = state.items.iter_mut().find(|i| i.job.id == job_id) {
                item.job.status_text = "Đang hủy...".to_string();
            }
            let snapshot = state.items.iter().map(|i| i.job.clone()).collect();
            return (Vec::new(), snapshot);
        }

        state.items.retain(|i| i.job.id != job_id);
        state.deferred_deletes.retain(|d| d.owner_job_id != job_id);
        let ready = Self::drain_eligible_deferred_deletes(&mut state);
        let snapshot = state.items.iter().map(|i| i.job.clone()).collect();
        (ready, snapshot)
    }

    pub async fn retry_job(
        &self,
        job_id: &str,
    ) -> Result<(Vec<EditorExportQueueJob>, bool), String> {
        let mut state = self.inner.lock().await;
        let idx = state
            .items
            .iter()
            .position(|i| i.job.id == job_id)
            .ok_or_else(|| "Không tìm thấy job trong hàng đợi.".to_string())?;

        let status = state.items[idx].job.status;
        if !matches!(
            status,
            EditorExportJobStatus::Failed | EditorExportJobStatus::Cancelled
        ) {
            return Err("Chỉ có thể thử lại các job bị lỗi hoặc đã hủy.".to_string());
        }

        let mut item = state.items.remove(idx);
        item.job.status = EditorExportJobStatus::Queued;
        item.job.percent = 0.0;
        item.job.status_text = "Đang chờ trong hàng đợi...".to_string();
        item.job.error = None;
        item.job.result = None;
        item.job.started_at = None;
        item.job.finished_at = None;
        state.items.push(item);

        let should_spawn = !state.worker_running;
        if should_spawn {
            state.worker_running = true;
        }
        let snapshot = state.items.iter().map(|i| i.job.clone()).collect();
        Ok((snapshot, should_spawn))
    }

    pub async fn clear_finished(
        &self,
    ) -> (Vec<DeferredSourceDelete>, Vec<EditorExportQueueJob>) {
        let mut state = self.inner.lock().await;
        state.items.retain(|i| {
            matches!(
                i.job.status,
                EditorExportJobStatus::Queued
                    | EditorExportJobStatus::Running
                    | EditorExportJobStatus::Failed
            )
        });
        let active_ids: HashSet<String> = state.items.iter().map(|i| i.job.id.clone()).collect();
        // Keep deferred deletes for completed jobs only if they are still waiting on an active job?
        // Actually, keep deferred deletes that still exist so cleanup still runs once active jobs finish!
        let _ = active_ids;
        let ready = Self::drain_eligible_deferred_deletes(&mut state);
        let snapshot = state.items.iter().map(|i| i.job.clone()).collect();
        (ready, snapshot)
    }

    pub async fn cancel_all(&self) -> Vec<EditorExportQueueJob> {
        let mut state = self.inner.lock().await;
        if let Some(ref tx) = state.active_cancel {
            let _ = tx.send(true);
        }
        let now = chrono::Utc::now().to_rfc3339();
        for item in &mut state.items {
            match item.job.status {
                EditorExportJobStatus::Queued => {
                    item.job.status = EditorExportJobStatus::Cancelled;
                    item.job.finished_at = Some(now.clone());
                    item.job.status_text = "Đã hủy xuất video.".to_string();
                }
                EditorExportJobStatus::Running => {
                    item.job.status_text = "Đang hủy...".to_string();
                }
                EditorExportJobStatus::Completed
                    if item.job.status_text.contains("chờ job khác") =>
                {
                    item.job.status_text = "Xuất video hoàn tất!".to_string();
                }
                _ => {}
            }
        }
        state.deferred_deletes.clear();
        state.items.iter().map(|i| i.job.clone()).collect()
    }

    pub async fn update_running_progress(
        &self,
        job_id: &str,
        percent: f64,
        status_text: &str,
        mode: &str,
    ) {
        let mut state = self.inner.lock().await;
        if let Some(item) = state.items.iter_mut().find(|i| i.job.id == job_id) {
            if item.job.status == EditorExportJobStatus::Running {
                item.job.percent = percent.clamp(0.0, 99.0);
                item.job.status_text = status_text.to_string();
                if !mode.is_empty() {
                    item.job.mode = mode.to_string();
                }
            }
        }
    }

    /// Returns normalized source path keys referenced by any `Queued` or `Running` export job.
    pub async fn active_source_path_keys(&self) -> HashSet<String> {
        let state = self.inner.lock().await;
        let mut keys = HashSet::new();
        for item in &state.items {
            if !matches!(
                item.job.status,
                EditorExportJobStatus::Queued | EditorExportJobStatus::Running
            ) {
                continue;
            }
            for p in &item.job.source_paths {
                let k = normalize_path_key(Path::new(p));
                if !k.is_empty() {
                    keys.insert(k);
                }
            }
        }
        keys
    }

    /// Returns a human-readable reason if `source_path` is referenced by any
    /// `Queued` or `Running` export job (preventing accidental deletion mid-export).
    pub async fn active_source_lock_for_path(&self, source_path: &Path) -> Option<String> {
        let target_key = normalize_path_key(source_path);
        if target_key.is_empty() {
            return None;
        }
        let state = self.inner.lock().await;
        let mut is_running = false;
        let mut matched_names: Vec<String> = Vec::new();
        for item in &state.items {
            if !matches!(
                item.job.status,
                EditorExportJobStatus::Queued | EditorExportJobStatus::Running
            ) {
                continue;
            }
            let references_path = item
                .job
                .source_paths
                .iter()
                .any(|p| normalize_path_key(Path::new(p)) == target_key);
            if references_path {
                if item.job.status == EditorExportJobStatus::Running {
                    is_running = true;
                }
                if !matched_names.contains(&item.job.output_file_name) {
                    matched_names.push(item.job.output_file_name.clone());
                }
            }
        }
        if matched_names.is_empty() {
            return None;
        }
        let state_label = if is_running { "đang xuất" } else { "đang chờ xuất" };
        let preview = matched_names
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let suffix = if matched_names.len() > 2 {
            format!(" và {} tác vụ khác", matched_names.len() - 2)
        } else {
            String::new()
        };
        Some(format!(
            "Video {} sau chỉnh sửa ({}{}), không thể xóa lúc này.",
            state_label, preview, suffix
        ))
    }
}

#[derive(Debug, Clone)]
pub struct ProbedMedia {
    pub duration_secs: f64,
    pub start_time_secs: f64,
    pub width: u32,
    pub height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub fps: f64,
    pub r_fps: Option<f64>,
    pub time_base: Option<String>,
    pub profile: Option<String>,
    pub level: Option<i64>,
    pub color_primaries: Option<String>,
    pub color_transfer: Option<String>,
    pub color_space: Option<String>,
    pub sar: Option<String>,
    pub rotation: i32,
    pub has_audio: bool,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub audio_sample_rate: Option<u32>,
    pub audio_channels: Option<u32>,
    pub pix_fmt: Option<String>,
    pub file_size_bytes: u64,
    pub used_fallback_defaults: bool,
}

pub fn autorotated_dimensions(width: u32, height: u32, rotation: i32) -> (u32, u32) {
    let norm = rotation.rem_euclid(360);
    if (45..135).contains(&norm) || (225..315).contains(&norm) {
        (height, width)
    } else {
        (width, height)
    }
}

fn parse_ffprobe_rate(raw: Option<&str>) -> Option<f64> {
    let s = raw?.trim();
    if s.is_empty() || s == "0/0" {
        return None;
    }
    if let Some((num_s, den_s)) = s.split_once('/') {
        let num: f64 = num_s.parse().ok()?;
        let den: f64 = den_s.parse().ok()?;
        if den > 0.0 && num > 0.0 {
            let val = num / den;
            if val.is_finite() && (5.0..=120.0).contains(&val) {
                return Some(val);
            }
        }
        return None;
    }
    let val: f64 = s.parse().ok()?;
    if val.is_finite() && (5.0..=120.0).contains(&val) {
        Some(val)
    } else {
        None
    }
}

fn normalize_target_fps(raw_fps: f64) -> f64 {
    if !raw_fps.is_finite() || raw_fps < 10.0 {
        return 30.0;
    }
    let clamped = raw_fps.clamp(15.0, 60.0);
    // Preserve exact NTSC broadcast rates when source closely matches them.
    for ntsc_fps in [24000.0 / 1001.0, 30000.0 / 1001.0, 60000.0 / 1001.0] {
        if (clamped - ntsc_fps).abs() <= 0.015 {
            return ntsc_fps;
        }
    }
    // Snap near-standard broadcast rates to clean CFR values
    for std_fps in [24.0, 25.0, 30.0, 50.0, 60.0] {
        if (clamped - std_fps).abs() <= 0.35 {
            return std_fps;
        }
    }
    (clamped * 100.0).round() / 100.0
}

fn fps_to_ffmpeg_expr(fps: f64) -> String {
    if (fps - 24000.0 / 1001.0).abs() <= 0.005 {
        "24000/1001".to_string()
    } else if (fps - 30000.0 / 1001.0).abs() <= 0.005 {
        "30000/1001".to_string()
    } else if (fps - 60000.0 / 1001.0).abs() <= 0.005 {
        "60000/1001".to_string()
    } else {
        format!("{:.3}", fps)
    }
}

fn normalized_sar(sar: Option<&str>) -> Option<(u32, u32)> {
    let s = sar?.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("n/a") {
        return Some((1, 1));
    }
    let (n_s, d_s) = s.split_once(':')?;
    let n: u32 = n_s.parse().ok()?;
    let d: u32 = d_s.parse().ok()?;
    if n == 0 || d == 0 {
        return Some((1, 1));
    }
    Some((n, d))
}

fn is_non_square_sar(sar: Option<&str>) -> bool {
    let Some((n, d)) = normalized_sar(sar) else {
        return false;
    };
    let ratio = n as f64 / d as f64;
    ratio.is_finite() && (ratio - 1.0).abs() > 0.01
}

pub fn escape_ffmpeg_filter_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\'' => out.push_str("'\\\\\\''"),
            ':' | '[' | ']' | ';' | ',' => {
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

    let probe_timeout_secs = if file_size_bytes > 10 * 1024 * 1024 * 1024 {
        90
    } else if file_size_bytes > 1024 * 1024 * 1024 {
        45
    } else {
        15
    };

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
        tokio::time::timeout(std::time::Duration::from_secs(probe_timeout_secs), probe_cmd.output())
            .await
    {
        if out.status.success() {
            if let Ok(json) = serde_json::from_slice::<Value>(&out.stdout) {
                let mut duration_secs = json
                    .get("format")
                    .and_then(|f| f.get("duration"))
                    .and_then(|d| d.as_str())
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|d| d.is_finite())
                    .unwrap_or(0.0);
                let format_start_time = json
                    .get("format")
                    .and_then(|f| f.get("start_time"))
                    .and_then(|d| d.as_str())
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|t| t.is_finite())
                    .unwrap_or(0.0);

                let mut width = 0u32;
                let mut height = 0u32;
                let mut fps = 30.0_f64;
                let mut r_fps: Option<f64> = None;
                let mut start_time_secs = format_start_time;
                let mut time_base = None;
                let mut profile = None;
                let mut level = None;
                let mut color_primaries = None;
                let mut color_transfer = None;
                let mut color_space = None;
                let mut sar = None;
                let mut rotation = 0i32;
                let mut has_audio = false;
                let mut vcodec = None;
                let mut acodec = None;
                let mut audio_sample_rate = None;
                let mut audio_channels = None;
                let mut pix_fmt = None;

                if let Some(streams) = json.get("streams").and_then(|s| s.as_array()) {
                    for st in streams {
                        let codec_type = st.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
                        if codec_type == "video" && width == 0 {
                            let is_attached_pic = st
                                .get("disposition")
                                .and_then(|d| d.get("attached_pic"))
                                .and_then(|v| v.as_i64())
                                .unwrap_or(0)
                                == 1;
                            if is_attached_pic {
                                continue;
                            }
                            width = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            height = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                            let avg_raw = st.get("avg_frame_rate").and_then(|v| v.as_str());
                            let r_raw = st.get("r_frame_rate").and_then(|v| v.as_str());
                            r_fps = parse_ffprobe_rate(r_raw).map(normalize_target_fps);
                            if let Some(rate) = parse_ffprobe_rate(avg_raw) {
                                fps = normalize_target_fps(rate);
                            } else if let Some(rate) = parse_ffprobe_rate(r_raw) {
                                fps = normalize_target_fps(rate);
                            }
                            if let Some(st_time) = st
                                .get("start_time")
                                .and_then(|v| v.as_str())
                                .and_then(|s| s.parse::<f64>().ok())
                                .filter(|t| t.is_finite())
                            {
                                start_time_secs = st_time;
                            }
                            sar = st
                                .get("sample_aspect_ratio")
                                .and_then(|v| v.as_str())
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty());
                            rotation = st
                                .get("tags")
                                .and_then(|t| t.get("rotate"))
                                .and_then(|r| {
                                    r.as_i64()
                                        .or_else(|| r.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                                })
                                .or_else(|| {
                                    st.get("side_data_list")
                                        .and_then(|a| a.as_array())
                                        .and_then(|arr| {
                                            arr.iter().find_map(|sd| {
                                                sd.get("rotation").and_then(|r| {
                                                    r.as_i64().or_else(|| {
                                                        r.as_f64().map(|f| f.round() as i64)
                                                    })
                                                })
                                            })
                                        })
                                })
                                .map(|r| r.rem_euclid(360) as i32)
                                .unwrap_or(0);
                            vcodec = st
                                .get("codec_name")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_ascii_lowercase());
                            pix_fmt = st
                                .get("pix_fmt")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_ascii_lowercase());
                            time_base = st
                                .get("time_base")
                                .and_then(|v| v.as_str())
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty());
                            profile = st
                                .get("profile")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_ascii_lowercase())
                                .filter(|s| !s.is_empty());
                            level = st.get("level").and_then(|v| v.as_i64());
                            color_primaries = st
                                .get("color_primaries")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_ascii_lowercase())
                                .filter(|s| !s.is_empty() && s != "unknown");
                            color_transfer = st
                                .get("color_transfer")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_ascii_lowercase())
                                .filter(|s| !s.is_empty() && s != "unknown");
                            color_space = st
                                .get("color_space")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_ascii_lowercase())
                                .filter(|s| !s.is_empty() && s != "unknown");
                            if duration_secs <= 0.0 {
                                if let Some(sd) = st
                                    .get("duration")
                                    .and_then(|d| d.as_str())
                                    .and_then(|s| s.parse::<f64>().ok())
                                    .filter(|d| d.is_finite())
                                {
                                    duration_secs = sd;
                                }
                            }
                        } else if codec_type == "audio" && !has_audio {
                            has_audio = true;
                            acodec = st
                                .get("codec_name")
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_ascii_lowercase());
                            audio_sample_rate = st
                                .get("sample_rate")
                                .and_then(|v| v.as_str())
                                .and_then(|s| s.parse::<u32>().ok());
                            audio_channels = st
                                .get("channels")
                                .and_then(|v| v.as_u64())
                                .map(|c| c as u32);
                        }
                    }
                }

                if width > 0 && height > 0 {
                    let (display_width, display_height) =
                        autorotated_dimensions(width, height, rotation);
                    return Ok(ProbedMedia {
                        duration_secs: duration_secs.max(0.1),
                        start_time_secs,
                        width,
                        height,
                        display_width,
                        display_height,
                        fps,
                        r_fps,
                        time_base,
                        profile,
                        level,
                        color_primaries,
                        color_transfer,
                        color_space,
                        sar,
                        rotation,
                        has_audio,
                        vcodec,
                        acodec,
                        audio_sample_rate,
                        audio_channels,
                        pix_fmt,
                        file_size_bytes,
                        used_fallback_defaults: false,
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

    let out = tokio::time::timeout(
        std::time::Duration::from_secs(probe_timeout_secs),
        cmd.output(),
    )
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

    let duration_opt = dur_re
        .captures(&stderr)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_hms_duration(m.as_str()));

    let res_caps = res_re.captures(&stderr);
    if duration_opt.is_none() && res_caps.is_none() {
        return Err(
            "Không đọc được thông tin video (file có thể bị hỏng hoặc chưa hoàn tất).".to_string(),
        );
    }

    let duration_secs = duration_opt.unwrap_or(1.0);
    let (vcodec, width, height) = res_caps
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

    static AUDIO_STREAM_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let audio_re = AUDIO_STREAM_RE.get_or_init(|| {
        Regex::new(r"Stream #\d+:\d+.*?: Audio:").expect("valid regex")
    });
    let has_audio = audio_re.is_match(&stderr);

    Ok(ProbedMedia {
        duration_secs: duration_secs.max(0.1),
        start_time_secs: 0.0,
        width,
        height,
        display_width: width,
        display_height: height,
        fps: 30.0,
        r_fps: None,
        time_base: None,
        profile: None,
        level: None,
        color_primaries: None,
        color_transfer: None,
        color_space: None,
        sar: None,
        rotation: 0,
        has_audio,
        vcodec,
        acodec: None,
        audio_sample_rate: None,
        audio_channels: None,
        pix_fmt: None,
        file_size_bytes,
        used_fallback_defaults: true,
    })
}

fn find_windows_unicode_font() -> Option<PathBuf> {
    let win_dir = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let fonts_dir = win_dir.join("Fonts");
    for name in ["segoeui.ttf", "arial.ttf", "tahoma.ttf", "calibri.ttf"] {
        let p = fonts_dir.join(name);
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
    const ALLOWED_NAMES: &[&str] = &[
        "white", "black", "red", "green", "blue", "yellow", "cyan", "magenta", "orange", "purple",
        "pink", "gray", "grey", "gold", "silver", "navy", "teal", "lime", "maroon", "olive",
        "aqua", "fuchsia",
    ];
    let lower = trimmed.to_ascii_lowercase();
    if ALLOWED_NAMES.contains(&lower.as_str()) {
        return lower;
    }
    "#ffffff".to_string()
}

fn build_unique_output_path(dir: &Path, raw_name: &str) -> PathBuf {
    let base_input = raw_name.trim();
    let without_ext =
        if base_input.len() >= 4 && base_input[base_input.len() - 4..].eq_ignore_ascii_case(".mp4")
        {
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
    source_duration_secs: f64,
    source_start_time_secs: f64,
    file_size_bytes: u64,
    has_audio: bool,
    width: u32,
    height: u32,
    sar: Option<String>,
}

type EncoderCacheMap = HashMap<PathBuf, (std::time::Instant, Vec<AvailableVideoEncoder>)>;

static ENCODER_CACHE: std::sync::OnceLock<tokio::sync::Mutex<EncoderCacheMap>> =
    std::sync::OnceLock::new();

static AMF_QVBR_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<HashMap<PathBuf, bool>>,
> = std::sync::OnceLock::new();

static PROXY_DEDUP_LOCKS: std::sync::OnceLock<
    tokio::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
> = std::sync::OnceLock::new();

static PROXY_CANCEL_FLAGS: std::sync::OnceLock<
    tokio::sync::Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>,
> = std::sync::OnceLock::new();

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorProxyProgress {
    pub file_path: String,
    pub percent: f64,
    pub encoder_used: String,
    pub status_text: String,
}

pub async fn cancel_preview_proxy_for_file(file_path: &Path) {
    let key = normalize_path_key(file_path);
    if key.is_empty() {
        return;
    }
    let map = PROXY_CANCEL_FLAGS.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
    let guard = map.lock().await;
    if let Some(flag) = guard.get(&key) {
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

fn select_proxy_encoder(available: &[AvailableVideoEncoder]) -> ExportEncoder {
    for candidate in [ExportEncoder::Amf, ExportEncoder::Nvenc, ExportEncoder::Qsv] {
        if available.iter().any(|e| e.id == candidate) {
            return candidate;
        }
    }
    ExportEncoder::Cpu
}

fn build_proxy_video_filter(source_fps: Option<f64>) -> String {
    let skip_fps = source_fps.is_some_and(|f| f.is_finite() && f > 0.0 && f <= 25.0);
    if skip_fps {
        "scale='min(854,iw)':'min(480,ih)':force_original_aspect_ratio=decrease:flags=fast_bilinear,scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=fast_bilinear".to_string()
    } else {
        "fps=24,scale='min(854,iw)':'min(480,ih)':force_original_aspect_ratio=decrease:flags=fast_bilinear,scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=fast_bilinear".to_string()
    }
}

fn proxy_hwaccel_input_args(encoder: ExportEncoder) -> &'static [&'static str] {
    #[cfg(windows)]
    {
        match encoder {
            ExportEncoder::Nvenc => &["-hwaccel", "cuda"],
            ExportEncoder::Amf | ExportEncoder::Qsv => &["-hwaccel", "d3d11va"],
            ExportEncoder::Cpu | ExportEncoder::Auto => &[],
        }
    }
    #[cfg(not(windows))]
    {
        let _ = encoder;
        &[]
    }
}

fn can_copy_proxy_audio(acodec: Option<&str>) -> bool {
    matches!(
        acodec.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("aac" | "mp3")
    )
}

fn compute_proxy_cpu_threads(is_recording_active: bool, logical_cores: usize) -> usize {
    let cores = logical_cores.max(1);
    if is_recording_active {
        (cores / 2).clamp(2, 6)
    } else {
        (cores * 3 / 4).clamp(4, 12)
    }
}

fn build_proxy_encoder_args(encoder: ExportEncoder) -> Vec<String> {
    let raw: &[&str] = match encoder {
        ExportEncoder::Amf => &[
            "-c:v",
            "h264_amf",
            "-usage",
            "transcoding",
            "-quality",
            "speed",
            "-rc",
            "cqp",
            "-qp_i",
            "28",
            "-qp_p",
            "28",
            "-g",
            "24",
            "-bf",
            "0",
            "-pix_fmt",
            "yuv420p",
        ],
        ExportEncoder::Nvenc => &[
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p1",
            "-rc",
            "vbr",
            "-cq",
            "30",
            "-b:v",
            "0",
            "-g",
            "24",
            "-bf",
            "0",
            "-pix_fmt",
            "yuv420p",
        ],
        ExportEncoder::Qsv => &[
            "-c:v",
            "h264_qsv",
            "-preset",
            "veryfast",
            "-global_quality",
            "29",
            "-g",
            "24",
            "-bf",
            "0",
            "-pix_fmt",
            "nv12",
        ],
        ExportEncoder::Cpu | ExportEncoder::Auto => &[
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-tune",
            "fastdecode",
            "-crf",
            "29",
            "-g",
            "24",
            "-keyint_min",
            "24",
            "-bf",
            "0",
            "-sc_threshold",
            "0",
            "-pix_fmt",
            "yuv420p",
        ],
    };
    raw.iter().map(|s| (*s).to_string()).collect()
}

fn encoder_short_name(encoder: ExportEncoder) -> &'static str {
    match encoder {
        ExportEncoder::Amf => "amf",
        ExportEncoder::Nvenc => "nvenc",
        ExportEncoder::Qsv => "qsv",
        ExportEncoder::Cpu | ExportEncoder::Auto => "cpu",
    }
}

fn encoder_status_label(encoder: ExportEncoder) -> &'static str {
    match encoder {
        ExportEncoder::Amf => "Đang xuất bằng GPU AMD (AMF)...",
        ExportEncoder::Nvenc => "Đang xuất bằng GPU NVIDIA (NVENC)...",
        ExportEncoder::Qsv => "Đang xuất bằng GPU Intel (Quick Sync)...",
        ExportEncoder::Cpu | ExportEncoder::Auto => "Đang xử lý & mã hóa MP4 (CPU)...",
    }
}

pub fn build_video_encoder_args(encoder: ExportEncoder, quality: ExportQuality) -> Vec<String> {
    build_video_encoder_args_with_amf_mode(encoder, quality, false)
}

pub fn build_video_encoder_args_with_amf_mode(
    encoder: ExportEncoder,
    quality: ExportQuality,
    amf_use_qvbr: bool,
) -> Vec<String> {
    let raw: &[&str] = match encoder {
        ExportEncoder::Amf if amf_use_qvbr => match quality {
            ExportQuality::High => &[
                "-c:v",
                "h264_amf",
                "-usage",
                "transcoding",
                "-profile:v",
                "high",
                "-quality",
                "quality",
                "-rc",
                "qvbr",
                "-qvbr_quality_level",
                "19",
            ],
            ExportQuality::Balanced => &[
                "-c:v",
                "h264_amf",
                "-usage",
                "transcoding",
                "-profile:v",
                "high",
                "-quality",
                "quality",
                "-rc",
                "qvbr",
                "-qvbr_quality_level",
                "23",
            ],
            ExportQuality::Light => &[
                "-c:v",
                "h264_amf",
                "-usage",
                "transcoding",
                "-profile:v",
                "high",
                "-quality",
                "balanced",
                "-rc",
                "qvbr",
                "-qvbr_quality_level",
                "28",
            ],
        },
        ExportEncoder::Amf => match quality {
            ExportQuality::High => &[
                "-c:v",
                "h264_amf",
                "-usage",
                "transcoding",
                "-profile:v",
                "high",
                "-quality",
                "quality",
                "-rc",
                "cqp",
                "-qp_i",
                "18",
                "-qp_p",
                "18",
            ],
            ExportQuality::Balanced => &[
                "-c:v",
                "h264_amf",
                "-usage",
                "transcoding",
                "-profile:v",
                "high",
                "-quality",
                "quality",
                "-rc",
                "cqp",
                "-qp_i",
                "21",
                "-qp_p",
                "21",
            ],
            ExportQuality::Light => &[
                "-c:v",
                "h264_amf",
                "-usage",
                "transcoding",
                "-profile:v",
                "high",
                "-quality",
                "balanced",
                "-rc",
                "cqp",
                "-qp_i",
                "26",
                "-qp_p",
                "26",
            ],
        },
        ExportEncoder::Nvenc => match quality {
            ExportQuality::High => &[
                "-c:v",
                "h264_nvenc",
                "-profile:v",
                "high",
                "-preset",
                "p5",
                "-spatial-aq",
                "1",
                "-rc",
                "vbr",
                "-cq",
                "19",
                "-b:v",
                "0",
            ],
            ExportQuality::Balanced => &[
                "-c:v",
                "h264_nvenc",
                "-profile:v",
                "high",
                "-preset",
                "p4",
                "-spatial-aq",
                "1",
                "-rc",
                "vbr",
                "-cq",
                "23",
                "-b:v",
                "0",
            ],
            ExportQuality::Light => &[
                "-c:v",
                "h264_nvenc",
                "-profile:v",
                "high",
                "-preset",
                "p2",
                "-spatial-aq",
                "1",
                "-rc",
                "vbr",
                "-cq",
                "28",
                "-b:v",
                "0",
            ],
        },
        ExportEncoder::Qsv => match quality {
            ExportQuality::High => &[
                "-c:v",
                "h264_qsv",
                "-profile:v",
                "high",
                "-preset",
                "medium",
                "-global_quality",
                "19",
            ],
            ExportQuality::Balanced => &[
                "-c:v",
                "h264_qsv",
                "-profile:v",
                "high",
                "-preset",
                "faster",
                "-global_quality",
                "23",
            ],
            ExportQuality::Light => &[
                "-c:v",
                "h264_qsv",
                "-profile:v",
                "high",
                "-preset",
                "veryfast",
                "-global_quality",
                "28",
            ],
        },
        ExportEncoder::Cpu | ExportEncoder::Auto => match quality {
            ExportQuality::High => &["-c:v", "libx264", "-preset", "fast", "-crf", "18"],
            ExportQuality::Balanced => &["-c:v", "libx264", "-preset", "veryfast", "-crf", "22"],
            ExportQuality::Light => &["-c:v", "libx264", "-preset", "superfast", "-crf", "27"],
        },
    };
    raw.iter().map(|s| (*s).to_string()).collect()
}

fn encoder_probe_pix_fmt(encoder: ExportEncoder) -> &'static str {
    match encoder {
        ExportEncoder::Qsv => "nv12",
        _ => "yuv420p",
    }
}

async fn probe_hardware_encoder_with_args(
    ffmpeg_path: &Path,
    encoder: ExportEncoder,
    enc_args: &[String],
) -> bool {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:r=30",
        "-frames:v",
        "1",
        "-pix_fmt",
        encoder_probe_pix_fmt(encoder),
    ])
    .args(enc_args)
    .args(["-f", "null", "-"])
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    apply_no_window_tokio(&mut cmd);

    match tokio::time::timeout(std::time::Duration::from_secs(10), cmd.output()).await {
        Ok(Ok(out)) => out.status.success(),
        _ => false,
    }
}

async fn probe_hardware_encoder(ffmpeg_path: &Path, encoder: ExportEncoder) -> bool {
    let enc_args = build_video_encoder_args(encoder, ExportQuality::Balanced);
    probe_hardware_encoder_with_args(ffmpeg_path, encoder, &enc_args).await
}

async fn amf_supports_qvbr(ffmpeg_path: &Path) -> bool {
    let cache = AMF_QVBR_CACHE.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
    let key = ffmpeg_path.to_path_buf();
    {
        let guard = cache.lock().await;
        if let Some(&cached) = guard.get(&key) {
            return cached;
        }
    }
    let qvbr_args = build_video_encoder_args_with_amf_mode(
        ExportEncoder::Amf,
        ExportQuality::Balanced,
        true,
    );
    let supported = probe_hardware_encoder_with_args(ffmpeg_path, ExportEncoder::Amf, &qvbr_args).await;
    let mut guard = cache.lock().await;
    guard.insert(key, supported);
    supported
}

pub async fn detect_available_video_encoders(ffmpeg_path: &Path) -> Vec<AvailableVideoEncoder> {
    let cache = ENCODER_CACHE.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
    let key = ffmpeg_path.to_path_buf();
    {
        let guard = cache.lock().await;
        if let Some((cached_at, cached)) = guard.get(&key) {
            let has_hw = cached.iter().any(|e| e.hardware);
            if has_hw || cached_at.elapsed() < std::time::Duration::from_secs(300) {
                return cached.clone();
            }
        }
    }

    let mut list_cmd = tokio::process::Command::new(ffmpeg_path);
    list_cmd
        .args(["-hide_banner", "-encoders"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    apply_no_window_tokio(&mut list_cmd);

    let (list_ok, enc_text) = match tokio::time::timeout(
        std::time::Duration::from_secs(8),
        list_cmd.output(),
    )
    .await
    {
        Ok(Ok(out)) if out.status.success() => {
            (true, String::from_utf8_lossy(&out.stdout).to_string())
        }
        _ => (false, String::new()),
    };

    let has_nvenc_compiled = enc_text.contains("h264_nvenc");
    let has_amf_compiled = enc_text.contains("h264_amf");
    let has_qsv_compiled = enc_text.contains("h264_qsv");

    let (nvenc_ok, amf_ok, qsv_ok) = tokio::join!(
        async {
            if has_nvenc_compiled {
                probe_hardware_encoder(ffmpeg_path, ExportEncoder::Nvenc).await
            } else {
                false
            }
        },
        async {
            if has_amf_compiled {
                if amf_supports_qvbr(ffmpeg_path).await {
                    true
                } else {
                    probe_hardware_encoder(ffmpeg_path, ExportEncoder::Amf).await
                }
            } else {
                false
            }
        },
        async {
            if has_qsv_compiled {
                probe_hardware_encoder(ffmpeg_path, ExportEncoder::Qsv).await
            } else {
                false
            }
        }
    );

    let mut result = Vec::new();
    if nvenc_ok {
        result.push(AvailableVideoEncoder {
            id: ExportEncoder::Nvenc,
            label: "GPU NVIDIA (NVENC)".to_string(),
            codec: "h264_nvenc".to_string(),
            hardware: true,
        });
    }
    if amf_ok {
        result.push(AvailableVideoEncoder {
            id: ExportEncoder::Amf,
            label: "GPU AMD (AMF)".to_string(),
            codec: "h264_amf".to_string(),
            hardware: true,
        });
    }
    if qsv_ok {
        result.push(AvailableVideoEncoder {
            id: ExportEncoder::Qsv,
            label: "GPU Intel (Quick Sync)".to_string(),
            codec: "h264_qsv".to_string(),
            hardware: true,
        });
    }
    result.push(AvailableVideoEncoder {
        id: ExportEncoder::Cpu,
        label: "CPU (libx264)".to_string(),
        codec: "libx264".to_string(),
        hardware: false,
    });

    if list_ok {
        let mut guard = cache.lock().await;
        guard.insert(key, (std::time::Instant::now(), result.clone()));
    }
    result
}

pub struct SegmentFilterSpec {
    pub idx: usize,
    pub seg_w: u32,
    pub seg_h: u32,
    pub base_w: u32,
    pub base_h: u32,
    pub target_fps: f64,
    pub duration_secs: f64,
    pub multi_segment: bool,
    pub sar: Option<String>,
}

pub fn build_segment_video_filter(spec: &SegmentFilterSpec) -> String {
    let mut parts = vec![format!(
        "[{}:v]fps={}:start_time=0",
        spec.idx,
        fps_to_ffmpeg_expr(spec.target_fps)
    )];
    let non_square = is_non_square_sar(spec.sar.as_deref());
    let needs_scale_pad = non_square || spec.seg_w != spec.base_w || spec.seg_h != spec.base_h;
    if non_square {
        parts.push("scale=trunc(iw*sar/2)*2:ih".to_string());
    }
    if needs_scale_pad {
        parts.push(format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black",
            w = spec.base_w,
            h = spec.base_h
        ));
    }
    if spec.multi_segment || needs_scale_pad {
        parts.push("setsar=1".to_string());
    }
    if spec.multi_segment {
        parts.push(format!(
            "tpad=stop_mode=clone:stop_duration={:.6}",
            spec.duration_secs
        ));
    }
    parts.push(format!(
        "trim=start=0:duration={:.6},setpts=PTS-STARTPTS[v{}]",
        spec.duration_secs, spec.idx
    ));
    parts.join(",")
}

impl FlatSegment {
    fn is_trimmed(&self) -> bool {
        self.start_secs > 0.05 || (self.start_secs + self.duration_secs) < (self.source_duration_secs - 0.1)
    }
}

struct FfmpegProgressContext<'a> {
    expected_secs: f64,
    offset_secs: f64,
    job_id: &'a str,
    mode_label: &'a str,
    status_text: &'a str,
    app: Option<&'a AppHandle>,
    progress_range: (f64, f64),
    progress_queue: Option<&'a EditorExportQueue>,
}

async fn run_ffmpeg_with_progress(
    ffmpeg_path: &Path,
    args: &[String],
    ctx: FfmpegProgressContext<'_>,
    mut cancel_rx: Option<&mut watch::Receiver<bool>>,
) -> Result<(), String> {
    let FfmpegProgressContext {
        expected_secs,
        offset_secs,
        job_id,
        mode_label,
        status_text,
        app,
        progress_range,
        progress_queue,
    } = ctx;
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    if !args.iter().any(|a| a == "-nostdin") {
        cmd.arg("-nostdin");
    }
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::tools::apply_low_priority_no_window_tokio(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không khởi chạy được FFmpeg: {}", e))?;
    crate::tools::assign_child_to_app_job(&child);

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
    let mut timed_out = false;
    let mut saw_progress_end = false;
    const STALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);
    let total_us = (expected_secs.max(0.2) * 1_000_000.0).max(1.0);
    let offset_us = (offset_secs.max(0.0) * 1_000_000.0).max(0.0);
    let mut last_emit_at = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);
    let mut last_emit_pct = -1.0_f64;

    let (range_start, range_end) = progress_range;
    let range_span = (range_end - range_start).max(0.0);
    let mut last_queue_persist_at = last_emit_at;

    loop {
        if let Some(ref mut rx) = cancel_rx {
            if *rx.borrow() {
                cancelled = true;
                break;
            }
        }
        let cur_timeout = if saw_progress_end {
            STALL_TIMEOUT.saturating_mul(2)
        } else {
            STALL_TIMEOUT
        };

        let next_line_opt = match (&mut out_reader, cancel_rx.as_deref_mut()) {
            (Some(reader), Some(rx)) => {
                tokio::select! {
                    _ = rx.changed() => {
                        if *rx.borrow() {
                            cancelled = true;
                            break;
                        }
                        continue;
                    }
                    res = tokio::time::timeout(cur_timeout, reader.next_line()) => {
                        match res {
                            Ok(Ok(Some(line))) => Some(line),
                            Err(_) => {
                                timed_out = true;
                                break;
                            }
                            _ => break,
                        }
                    }
                }
            }
            (Some(reader), None) => {
                match tokio::time::timeout(cur_timeout, reader.next_line()).await {
                    Ok(Ok(Some(line))) => Some(line),
                    Err(_) => {
                        timed_out = true;
                        break;
                    }
                    _ => break,
                }
            }
            (None, _) => break,
        };

        if let Some(line) = next_line_opt {
            if line.trim() == "progress=end" {
                saw_progress_end = true;
                let pct = range_end.clamp(0.0, 99.0);
                emit_progress(app, job_id, pct, status_text, mode_label);
                if let Some(q) = progress_queue {
                    q.update_running_progress(job_id, pct, status_text, mode_label)
                        .await;
                }
                continue;
            }
            if let Some(raw_pct) = parse_progress_line_with_offset(&line, total_us, offset_us) {
                let pct = (range_start + (raw_pct / 100.0) * range_span).clamp(0.0, 99.0);
                let now_inst = std::time::Instant::now();
                if (pct - last_emit_pct).abs() >= 1.0
                    || now_inst.duration_since(last_emit_at) >= std::time::Duration::from_millis(200)
                {
                    last_emit_pct = pct;
                    last_emit_at = now_inst;
                    emit_progress(app, job_id, pct, status_text, mode_label);
                    if let Some(q) = progress_queue {
                        if now_inst.duration_since(last_queue_persist_at)
                            >= std::time::Duration::from_millis(500)
                            || pct >= 98.0
                        {
                            last_queue_persist_at = now_inst;
                            q.update_running_progress(job_id, pct, status_text, mode_label)
                                .await;
                        }
                    }
                }
            }
        }
    }

    if cancelled || timed_out {
        crate::tools::kill_process_tree(&mut child).await;
        let _ = stderr_handle.await;
        if cancelled {
            return Err("Đã hủy xuất video.".to_string());
        }
        return Err("FFmpeg không phản hồi trong 5 phút và đã bị dừng.".to_string());
    }

    let wait_timeout = if saw_progress_end {
        STALL_TIMEOUT
    } else {
        std::time::Duration::from_secs(60)
    };
    let wait_deadline = tokio::time::Instant::now() + wait_timeout;
    let status = if let Some(ref mut rx) = cancel_rx {
        loop {
            if *rx.borrow() {
                crate::tools::kill_process_tree(&mut child).await;
                let _ = stderr_handle.await;
                return Err("Đã hủy xuất video.".to_string());
            }
            tokio::select! {
                _ = rx.changed() => {
                    if *rx.borrow() {
                        crate::tools::kill_process_tree(&mut child).await;
                        let _ = stderr_handle.await;
                        return Err("Đã hủy xuất video.".to_string());
                    }
                }
                res = tokio::time::timeout_at(wait_deadline, child.wait()) => {
                    match res {
                        Ok(Ok(s)) => break s,
                        Ok(Err(e)) => return Err(format!("Lỗi chờ tiến trình FFmpeg: {}", e)),
                        Err(_) => {
                            crate::tools::kill_process_tree(&mut child).await;
                            let _ = stderr_handle.await;
                            return Err("FFmpeg không thoát sau khi xử lý xong và đã bị dừng.".to_string());
                        }
                    }
                }
            }
        }
    } else {
        match tokio::time::timeout_at(wait_deadline, child.wait()).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return Err(format!("Lỗi chờ tiến trình FFmpeg: {}", e)),
            Err(_) => {
                crate::tools::kill_process_tree(&mut child).await;
                let _ = stderr_handle.await;
                return Err("FFmpeg không thoát sau khi xử lý xong và đã bị dừng.".to_string());
            }
        }
    };
    let stderr_tail = stderr_handle.await.unwrap_or_default();

    if !status.success() {
        let msg = stderr_tail
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("FFmpeg thoát với lỗi")
            .to_string();
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Error,
                crate::activity_log::LogCategory::Editor,
                "editor_ffmpeg_fail",
                format!("FFmpeg xuất video thất bại: {}", msg),
            )
            .job(job_id)
            .error_code("EDITOR_FFMPEG_FAIL")
            .exit_code_opt(status.code())
            .command(crate::activity_log::format_command_preview(
                &ffmpeg_path.to_string_lossy(),
                args,
            ))
            .details(stderr_tail),
        );
        return Err(format!("Xuất video thất bại: {}", msg));
    }

    Ok(())
}

fn parse_progress_line_with_offset(line: &str, total_us: f64, offset_us: f64) -> Option<f64> {
    let trimmed = line.trim();
    if let Some(val) = trimmed.strip_prefix("out_time_us=") {
        if let Ok(us) = val.parse::<f64>() {
            let rel = (us - offset_us).max(0.0);
            return Some(((rel / total_us) * 100.0).clamp(0.0, 99.0));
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

fn compute_proxy_hash_with_version(
    source_path: &Path,
    file_len: u64,
    modified_secs: u64,
    version_prefix: &str,
) -> u64 {
    let key_str = if version_prefix.is_empty() {
        format!(
            "{}|{}|{}",
            source_path.to_string_lossy().to_lowercase(),
            file_len,
            modified_secs
        )
    } else {
        format!(
            "{}|{}|{}|{}",
            version_prefix,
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

/// Computes existing cached preview proxy file paths for `source_path` BEFORE deleting `source_path`.
/// Necessary because the proxy cache key depends on `source_path`'s size and mtime.
pub fn collect_proxy_candidates_in_roots_sync(roots: &[PathBuf], source_path: &Path) -> Vec<PathBuf> {
    let Ok(meta) = std::fs::metadata(source_path) else {
        return Vec::new();
    };
    let modified_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut out = Vec::new();
    for root in roots {
        let root_str = root.to_string_lossy();
        let base_dir = proxy_cache_dir(&root_str);
        if !base_dir.is_dir() {
            continue;
        }
        for prefix in ["v3_480p_scrub", "v2", ""] {
            let hash =
                compute_proxy_hash_with_version(source_path, meta.len(), modified_secs, prefix);
            let candidate = base_dir.join(format!("proxy_{:016x}.mp4", hash));
            if candidate.is_file() {
                out.push(candidate);
            }
        }
    }
    out
}

/// Removes previously collected proxy candidate files (safe to call after source file deletion).
pub fn remove_proxy_candidates_sync(candidates: &[PathBuf]) {
    for candidate in candidates {
        if candidate.is_file() {
            let _ = std::fs::remove_file(candidate);
        }
    }
}

/// Removes any cached preview proxy (v3_480p_scrub, v2, or legacy v1) associated with `source_path`
/// across all provided temp roots (e.g. SSD scratch dir and HDD save dir).
/// Note: Call while `source_path` still exists, or use `collect_proxy_candidates_in_roots_sync` before delete.
pub fn remove_proxy_for_source_in_roots_sync(roots: &[PathBuf], source_path: &Path) {
    let candidates = collect_proxy_candidates_in_roots_sync(roots, source_path);
    remove_proxy_candidates_sync(&candidates);
}

pub async fn remove_proxy_candidates(candidates: Vec<PathBuf>) {
    if candidates.is_empty() {
        return;
    }
    let _ = tokio::task::spawn_blocking(move || {
        remove_proxy_candidates_sync(&candidates);
    })
    .await;
}

pub async fn collect_proxy_candidates_in_roots(roots: &[PathBuf], source_path: &Path) -> Vec<PathBuf> {
    let roots_owned = roots.to_vec();
    let src_owned = source_path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        collect_proxy_candidates_in_roots_sync(&roots_owned, &src_owned)
    })
    .await
    .unwrap_or_default()
}

pub async fn remove_proxy_for_source_in_roots(roots: &[PathBuf], source_path: &Path) {
    let roots_owned = roots.to_vec();
    let src_owned = source_path.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        remove_proxy_for_source_in_roots_sync(&roots_owned, &src_owned);
    })
    .await;
}

/// Evicts oldest cached preview proxy files (`proxy_*.mp4`) until total cache size is `<= max_bytes`.
/// Skips files in `protected_paths`, files modified less than 60s ago, and files currently locked.
/// Returns total bytes freed.
pub fn prune_proxy_cache_lru(temp_root: &str, max_bytes: u64, protected_paths: &[PathBuf]) -> u64 {
    let base_dir = proxy_cache_dir(temp_root);
    if !base_dir.is_dir() {
        return 0;
    }
    let protected_keys: HashSet<String> = protected_paths
        .iter()
        .map(|p| normalize_path_key(p))
        .collect();
    let now = std::time::SystemTime::now();
    let mut entries: Vec<(PathBuf, u64, std::time::SystemTime, bool)> = Vec::new();
    let mut total_bytes: u64 = 0;

    let Ok(rd) = std::fs::read_dir(&base_dir) else {
        return 0;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with("proxy_") || !name.ends_with(".mp4") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        total_bytes = total_bytes.saturating_add(len);
        let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        let is_recent = now
            .duration_since(mtime)
            .map(|d| d < std::time::Duration::from_secs(60))
            .unwrap_or(false);
        let is_protected = is_recent || protected_keys.contains(&normalize_path_key(&path));
        entries.push((path, len, mtime, is_protected));
    }

    if total_bytes <= max_bytes {
        return 0;
    }

    entries.sort_by_key(|(_, _, mtime, _)| *mtime);
    let mut freed: u64 = 0;
    for (path, len, _, is_protected) in entries {
        if total_bytes <= max_bytes {
            break;
        }
        if is_protected {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
            freed = freed.saturating_add(len);
        }
    }
    freed
}

pub async fn create_preview_proxy_file_with_options(
    ffmpeg_path: &Path,
    temp_root: &str,
    source_path: &Path,
    proxy_max_cache_gb: u64,
    is_recording_active: bool,
    app: Option<&AppHandle>,
) -> Result<PathBuf, String> {
    let save_dir = temp_root;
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

    let hash = compute_proxy_hash_with_version(
        source_path,
        meta.len(),
        modified_secs,
        "v3_480p_scrub",
    );

    // Deduplicate concurrent proxy generation requests for the same source hash.
    let dedup_key = format!("{:016x}", hash);
    let path_lock = {
        let map = PROXY_DEDUP_LOCKS.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
        let mut guard = map.lock().await;
        if guard.len() > 256 {
            guard.retain(|_, v| Arc::strong_count(v) > 1);
        }
        Arc::clone(
            guard
                .entry(dedup_key)
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    };
    let _proxy_guard = path_lock.lock().await;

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

    let cancel_key = normalize_path_key(source_path);
    let cancel_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let map = PROXY_CANCEL_FLAGS.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
        map.lock().await.insert(cancel_key.clone(), Arc::clone(&cancel_flag));
    }

    struct ProxyCancelCleanup(String);
    impl Drop for ProxyCancelCleanup {
        fn drop(&mut self) {
            let key = self.0.clone();
            if let Some(map) = PROXY_CANCEL_FLAGS.get() {
                if let Ok(mut guard) = map.try_lock() {
                    guard.remove(&key);
                } else {
                    tokio::spawn(async move {
                        if let Some(m) = PROXY_CANCEL_FLAGS.get() {
                            m.lock().await.remove(&key);
                        }
                    });
                }
            }
        }
    }
    let _cancel_cleanup = ProxyCancelCleanup(cancel_key.clone());

    let (free_bytes, _) =
        crate::tools::query_disk_space_async(&base_dir.to_string_lossy()).await;
    if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("Đã hủy tạo bản xem trước mượt.".to_string());
    }
    if free_bytes > 0 && free_bytes < 512 * 1024 * 1024 {
        return Err(format!(
            "Không đủ dung lượng trống để tạo bản xem trước mượt (còn {:.0} MB, cần tối thiểu 512 MB).",
            free_bytes as f64 / (1024.0 * 1024.0)
        ));
    }

    let probed = probe_media_file(ffmpeg_path, source_path).await.ok();
    if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("Đã hủy tạo bản xem trước mượt.".to_string());
    }
    let source_has_audio = probed.as_ref().map(|p| p.has_audio).unwrap_or(true);
    let source_fps = probed.as_ref().map(|p| p.fps);
    let source_acodec = probed.as_ref().and_then(|p| p.acodec.as_deref());
    let total_dur_secs = probed
        .as_ref()
        .map(|p| p.duration_secs.max(1.0))
        .unwrap_or(1.0);

    let available_encoders = detect_available_video_encoders(ffmpeg_path).await;
    let preferred_encoder = select_proxy_encoder(&available_encoders);
    let prefer_audio_copy = source_has_audio && can_copy_proxy_audio(source_acodec);
    let mut attempt_order: Vec<(ExportEncoder, bool, bool)> = Vec::new();
    if preferred_encoder != ExportEncoder::Cpu {
        if !proxy_hwaccel_input_args(preferred_encoder).is_empty() {
            attempt_order.push((preferred_encoder, true, prefer_audio_copy));
        }
        attempt_order.push((preferred_encoder, false, false));
        attempt_order.push((ExportEncoder::Cpu, false, false));
    } else if prefer_audio_copy {
        attempt_order.push((ExportEncoder::Cpu, false, true));
        attempt_order.push((ExportEncoder::Cpu, false, false));
    } else {
        attempt_order.push((ExportEncoder::Cpu, false, false));
    }

    let video_filter = build_proxy_video_filter(source_fps);
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let total_attempts = attempt_order.len();

    let tmp_path = base_dir.join(format!("proxy_{:016x}_{}.tmp.mp4", hash, Uuid::new_v4()));
    let src_path_str = source_path.to_string_lossy().to_string();
    let mut last_err = String::new();
    let mut succeeded = false;

    for (attempt_idx, (enc, use_hwaccel, copy_audio)) in attempt_order.into_iter().enumerate() {
        if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err("Đã hủy tạo bản xem trước mượt.".to_string());
        }
        let _ = tokio::fs::remove_file(&tmp_path).await;
        let enc_label = encoder_short_name(enc).to_string();
        let mode_display = if enc == ExportEncoder::Cpu {
            "CPU".to_string()
        } else if use_hwaccel {
            format!("{} GPU", enc_label.to_uppercase())
        } else {
            format!("{} (SW decode)", enc_label.to_uppercase())
        };

        if let Some(a) = app {
            let _ = a.emit(
                "editor-proxy-progress",
                EditorProxyProgress {
                    file_path: src_path_str.clone(),
                    percent: 0.0,
                    encoder_used: enc_label.clone(),
                    status_text: if attempt_idx == 0 {
                        format!("Đang tạo Proxy 480p ({})...", mode_display)
                    } else if enc == ExportEncoder::Cpu {
                        "GPU không khả dụng, đang thử lại bằng CPU...".to_string()
                    } else {
                        format!("Đang thử lại Proxy 480p ({})...", mode_display)
                    },
                },
            );
        }

        let mut cmd = tokio::process::Command::new(ffmpeg_path);
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-progress",
            "pipe:1",
            "-nostats",
        ]);
        if use_hwaccel {
            let hw_args = proxy_hwaccel_input_args(enc);
            if !hw_args.is_empty() {
                cmd.args(hw_args);
            }
        }
        if enc == ExportEncoder::Cpu {
            let threads = compute_proxy_cpu_threads(is_recording_active, logical_cores);
            cmd.args(["-threads", &threads.to_string()]);
        } else if !use_hwaccel && is_recording_active {
            let threads = compute_proxy_cpu_threads(true, logical_cores);
            cmd.args(["-threads", &threads.to_string()]);
        }
        cmd.arg("-i").arg(source_path).args([
            "-map",
            "0:v:0",
            "-vf",
            &video_filter,
        ]);
        cmd.args(build_proxy_encoder_args(enc));
        if source_has_audio {
            cmd.args(["-map", "0:a:0?"]);
            if copy_audio {
                cmd.args(["-c:a", "copy"]);
                if needs_aac_adtstoasc_bsf(source_path, source_acodec) {
                    cmd.args(["-bsf:a", "aac_adtstoasc"]);
                }
            } else {
                cmd.args(["-af", "aresample=async=1", "-c:a", "aac", "-b:a", "96k"]);
            }
        } else {
            cmd.arg("-an");
        }
        cmd.args(["-sn", "-dn", "-movflags", "+faststart"])
            .arg(&tmp_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if is_recording_active {
            crate::tools::apply_low_priority_no_window_tokio(&mut cmd);
        } else {
            crate::tools::apply_no_window_tokio(&mut cmd);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                last_err = format!("Không chạy được FFmpeg tạo proxy ({}): {}", enc_label, e);
                continue;
            }
        };
        crate::tools::assign_child_to_app_job(&child);

        let stderr_handle = child.stderr.take().map(|err| {
            tokio::spawn(async move {
                let mut lines = Vec::new();
                let mut reader = BufReader::new(err).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if lines.len() >= 20 {
                        lines.remove(0);
                    }
                    lines.push(line);
                }
                lines.join("\n")
            })
        });

        let last_progress_at = Arc::new(tokio::sync::Mutex::new(std::time::Instant::now()));
        let progress_handle = child.stdout.take().map(|stdout| {
            let app_opt = app.cloned();
            let sp = src_path_str.clone();
            let el = enc_label.clone();
            let md = mode_display.clone();
            let lpa = Arc::clone(&last_progress_at);
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                let mut last_emit =
                    std::time::Instant::now() - std::time::Duration::from_secs(2);
                while let Ok(Some(line)) = reader.next_line().await {
                    *lpa.lock().await = std::time::Instant::now();
                    if let Some(out_secs) = crate::vod_tools::parse_ffmpeg_out_time_us(&line) {
                        if last_emit.elapsed() >= std::time::Duration::from_millis(500) {
                            last_emit = std::time::Instant::now();
                            let pct = ((out_secs / total_dur_secs) * 99.0).clamp(0.0, 99.0);
                            if let Some(ref a) = app_opt {
                                let _ = a.emit(
                                    "editor-proxy-progress",
                                    EditorProxyProgress {
                                        file_path: sp.clone(),
                                        percent: pct,
                                        encoder_used: el.clone(),
                                        status_text: format!(
                                            "Đang tạo Proxy 480p ({})... {}%",
                                            md,
                                            pct.round()
                                        ),
                                    },
                                );
                            }
                        }
                    }
                }
            })
        });

        const PROXY_STALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);
        let status = loop {
            if cancel_flag.load(std::sync::atomic::Ordering::SeqCst) {
                crate::tools::kill_process_tree(&mut child).await;
                if let Some(h) = progress_handle {
                    let _ = h.await;
                }
                if let Some(h) = stderr_handle {
                    let _ = h.await;
                }
                let _ = tokio::fs::remove_file(&tmp_path).await;
                return Err("Đã hủy tạo bản xem trước mượt.".to_string());
            }
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) => {
                    if last_progress_at.lock().await.elapsed() >= PROXY_STALL_TIMEOUT {
                        crate::tools::kill_process_tree(&mut child).await;
                        break Err(
                            "Tạo bản xem trước mượt bị đứng quá 3 phút không có tiến trình."
                                .to_string(),
                        );
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                Err(e) => break Err(format!("Lỗi chờ tiến trình FFmpeg tạo proxy: {}", e)),
            }
        };

        if let Some(h) = progress_handle {
            let _ = h.await;
        }
        let err_msg = match stderr_handle {
            Some(h) => h.await.unwrap_or_default(),
            None => String::new(),
        };

        match status {
            Ok(st) if st.success() && tmp_path.is_file() => {
                succeeded = true;
                if let Some(a) = app {
                    let _ = a.emit(
                        "editor-proxy-progress",
                        EditorProxyProgress {
                            file_path: src_path_str.clone(),
                            percent: 100.0,
                            encoder_used: enc_label,
                            status_text: "Đã tạo xong bản xem trước mượt!".to_string(),
                        },
                    );
                }
                break;
            }
            Ok(_) => {
                last_err = format!(
                    "Tạo bản xem trước mượt thất bại ({}): {}",
                    mode_display,
                    err_msg.trim()
                );
                if attempt_idx + 1 < total_attempts {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Warn,
                            crate::activity_log::LogCategory::Editor,
                            "editor_proxy_attempt_fallback",
                            format!(
                                "Tạo Proxy 480p bằng {} thất bại — tự động thử phương án dự phòng",
                                mode_display
                            ),
                        )
                        .details(format!(
                            "File: {}\nhwaccel={}\ncopy_audio={}\nLỗi: {}",
                            src_path_str,
                            use_hwaccel,
                            copy_audio,
                            err_msg.trim()
                        )),
                    );
                }
            }
            Err(e) => {
                last_err = e.clone();
                if attempt_idx + 1 < total_attempts {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Warn,
                            crate::activity_log::LogCategory::Editor,
                            "editor_proxy_attempt_fallback",
                            format!(
                                "Tạo Proxy 480p bằng {} gặp lỗi — tự động thử phương án dự phòng",
                                mode_display
                            ),
                        )
                        .details(format!(
                            "File: {}\nhwaccel={}\ncopy_audio={}\nLỗi: {}",
                            src_path_str, use_hwaccel, copy_audio, e
                        )),
                    );
                }
            }
        }
    }

    if !succeeded {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(if last_err.is_empty() {
            "Tạo bản xem trước mượt thất bại.".to_string()
        } else {
            last_err
        });
    }

    if tokio::fs::rename(&tmp_path, &proxy_path).await.is_err() {
        if proxy_path.is_file() {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Ok(proxy_path);
        }
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err("Không lưu được file proxy xem trước.".to_string());
    }

    if proxy_max_cache_gb > 0 {
        let root_owned = temp_root.to_string();
        let max_bytes = proxy_max_cache_gb.saturating_mul(1024 * 1024 * 1024);
        let keep = vec![proxy_path.clone()];
        let _ = tokio::task::spawn_blocking(move || {
            prune_proxy_cache_lru(&root_owned, max_bytes, &keep)
        })
        .await;
    }

    Ok(proxy_path)
}

#[cfg(test)]
pub async fn run_editor_export(
    ffmpeg_path: &Path,
    save_dir: &str,
    req: &EditorExportRequest,
    app: Option<&AppHandle>,
    cancel_rx: Option<&mut watch::Receiver<bool>>,
    active_write_paths: Option<&Arc<RwLock<HashSet<String>>>>,
) -> Result<EditorExportResult, String> {
    run_editor_export_with_job_id(
        ffmpeg_path,
        save_dir,
        req,
        app,
        cancel_rx,
        active_write_paths,
        None,
    )
    .await
}

pub async fn resolve_editor_temp_subdir(
    preferred_root: &str,
    fallback_save_dir: &str,
    rel_parts: &[&str],
    min_free_bytes: u64,
    purpose: &str,
) -> Result<(String, PathBuf, bool), String> {
    let join_rel = |base: &str| {
        let mut p = PathBuf::from(base);
        for part in rel_parts {
            p.push(part);
        }
        p
    };

    let primary_trimmed = preferred_root.trim();
    let fallback_trimmed = fallback_save_dir.trim();
    let primary_root = if primary_trimmed.is_empty() {
        fallback_trimmed
    } else {
        primary_trimmed
    };
    if primary_root.is_empty() {
        return Err("Chưa cấu hình thư mục lưu video hoặc thư mục tạm.".to_string());
    }

    let has_distinct_fallback = !fallback_trimmed.is_empty()
        && normalize_path_key(Path::new(primary_root))
            != normalize_path_key(Path::new(fallback_trimmed));

    if has_distinct_fallback {
        if min_free_bytes > 0 {
            let (mut free_bytes, total_bytes) =
                crate::tools::query_disk_space_async(primary_root).await;
            if total_bytes > 0 && free_bytes < min_free_bytes {
                let prune_root = primary_root.to_string();
                let freed = tokio::task::spawn_blocking(move || {
                    prune_proxy_cache_lru(&prune_root, 0, &[])
                })
                .await
                .unwrap_or(0);
                if freed > 0 {
                    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::Editor,
                        "editor_scratch_proxy_prune",
                        format!(
                            "SSD tạm sắp đầy — đã tự động dọn {:.1} MB cache Proxy trước khi {}",
                            freed as f64 / (1024.0 * 1024.0),
                            purpose
                        ),
                    ));
                    free_bytes = crate::tools::query_disk_space_async(primary_root).await.0;
                }
            }
            if total_bytes > 0 && free_bytes < min_free_bytes {
                crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Editor,
                    "editor_scratch_spillover_hdd",
                    format!(
                        "SSD tạm còn trống {:.1} MB (< {:.1} MB) — tạm thời chuyển {} về HDD",
                        free_bytes as f64 / (1024.0 * 1024.0),
                        min_free_bytes as f64 / (1024.0 * 1024.0),
                        purpose
                    ),
                ));
                let fb_dir = join_rel(fallback_trimmed);
                tokio::fs::create_dir_all(&fb_dir)
                    .await
                    .map_err(|e| format!("Không tạo được thư mục tạm: {}", e))?;
                return Ok((fallback_trimmed.to_string(), fb_dir, true));
            }
        }

        let primary_dir = join_rel(primary_root);
        match tokio::fs::create_dir_all(&primary_dir).await {
            Ok(()) => return Ok((primary_root.to_string(), primary_dir, false)),
            Err(e) => {
                crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Editor,
                    "editor_scratch_spillover_hdd",
                    format!(
                        "Không thể tạo thư mục tạm {} trên SSD ({}) — tạm thời chuyển về HDD: {}",
                        purpose, primary_root, e
                    ),
                ));
                let fb_dir = join_rel(fallback_trimmed);
                tokio::fs::create_dir_all(&fb_dir)
                    .await
                    .map_err(|fe| format!("Không tạo được thư mục tạm: {}", fe))?;
                return Ok((fallback_trimmed.to_string(), fb_dir, true));
            }
        }
    }

    let dir = join_rel(primary_root);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục tạm: {}", e))?;
    Ok((primary_root.to_string(), dir, false))
}

#[allow(clippy::too_many_arguments)]
pub async fn run_editor_export_with_temp_root(
    ffmpeg_path: &Path,
    save_dir: &str,
    temp_root: &str,
    req: &EditorExportRequest,
    app: Option<&AppHandle>,
    cancel_rx: Option<&mut watch::Receiver<bool>>,
    active_write_paths: Option<&Arc<RwLock<HashSet<String>>>>,
    job_id_override: Option<&str>,
    progress_queue: Option<&EditorExportQueue>,
) -> Result<EditorExportResult, String> {
    run_editor_export_inner(
        ffmpeg_path,
        save_dir,
        Some(temp_root),
        req,
        app,
        cancel_rx,
        active_write_paths,
        job_id_override,
        progress_queue,
    )
    .await
}

static FILTER_SCRIPT_FLAG_CACHE: std::sync::OnceLock<
    tokio::sync::Mutex<HashMap<PathBuf, bool>>,
> = std::sync::OnceLock::new();

async fn supports_legacy_filter_complex_script(ffmpeg_path: &Path) -> bool {
    let cache =
        FILTER_SCRIPT_FLAG_CACHE.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
    let key = ffmpeg_path.to_path_buf();
    {
        let guard = cache.lock().await;
        if let Some(&cached) = guard.get(&key) {
            return cached;
        }
    }
    let mut help_cmd = tokio::process::Command::new(ffmpeg_path);
    apply_no_window_tokio(&mut help_cmd);
    help_cmd
        .args(["-hide_banner", "-h", "long"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let (probe_ok, supports_legacy) = match tokio::time::timeout(
        std::time::Duration::from_secs(10),
        help_cmd.output(),
    )
    .await
    {
        Ok(Ok(o)) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            (true, text.contains("filter_complex_script"))
        }
        _ => (false, false),
    };
    if probe_ok {
        let mut guard = cache.lock().await;
        guard.insert(key, supports_legacy);
    }
    supports_legacy
}

fn is_mp4_safe_vcodec(codec: Option<&str>) -> bool {
    matches!(
        codec.map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("h264" | "hevc" | "h265" | "av1")
    )
}

fn is_mp4_safe_acodec(codec: Option<&str>) -> bool {
    matches!(
        codec.map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("aac" | "mp3")
    )
}

fn is_likely_hardware_encoder_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    const NON_HW_PATTERNS: &[&str] = &[
        "no space left",
        "not enough space",
        "disk full",
        "permission denied",
        "access is denied",
        "no such file or directory",
        "cannot find the file",
        "no such filter",
        "error initializing complex filters",
        "error initializing filter",
        "drawtext",
        "filtergraph",
        "đã hủy",
        "không phản hồi",
    ];
    if NON_HW_PATTERNS.iter().any(|p| lower.contains(p)) {
        return false;
    }
    const HW_PATTERNS: &[&str] = &[
        "nvenc",
        "amf",
        "qsv",
        "mfx",
        "cuda",
        "d3d11",
        "dxva",
        "hwaccel",
        "opencl",
        "no capable devices",
        "unsupported device",
        "cannot load",
        "error while opening encoder",
        "failed to initialise",
        "failed to initialize",
        "device creation failed",
        "invalid argument",
        "generic error in an external library",
        "encoder",
        "out of memory",
        "unknown error",
    ];
    HW_PATTERNS.iter().any(|p| lower.contains(p))
}

fn needs_aac_adtstoasc_bsf(path: &Path, acodec: Option<&str>) -> bool {
    let ext_is_ts_or_flv = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("ts") || e.eq_ignore_ascii_case("flv"))
        .unwrap_or(false);
    ext_is_ts_or_flv && acodec.map(|s| s.eq_ignore_ascii_case("aac")).unwrap_or(false)
}

fn validate_export_request(req: &EditorExportRequest) -> Result<(), String> {
    if req.clips.is_empty() {
        return Err("Vui lòng thêm ít nhất 1 video để xuất.".to_string());
    }
    if !req.speed.is_finite() || !req.volume.is_finite() {
        return Err("Thông số tốc độ hoặc âm lượng không hợp lệ.".to_string());
    }
    for clip in &req.clips {
        for seg in &clip.segments {
            if !seg.start_secs.is_finite() || !seg.end_secs.is_finite() {
                return Err("Mốc thời gian cắt không hợp lệ.".to_string());
            }
        }
    }
    if let Some(ref c) = req.crop {
        if !c.x.is_finite() || !c.y.is_finite() || !c.width.is_finite() || !c.height.is_finite() {
            return Err("Thông số cắt khung hình (crop) không hợp lệ.".to_string());
        }
    }
    if let Some(ref t) = req.text_overlay {
        if !t.opacity.is_finite() {
            return Err("Độ mờ chữ chèn không hợp lệ.".to_string());
        }
    }
    if let Some(ref l) = req.logo_overlay {
        if !l.width_percent.is_finite() || !l.opacity.is_finite() {
            return Err("Thông số logo chèn không hợp lệ.".to_string());
        }
        if l.enabled && !Path::new(&l.image_path).is_file() {
            return Err(format!(
                "Không tìm thấy tệp ảnh logo: {}",
                l.image_path.trim()
            ));
        }
    }
    Ok(())
}

struct BatchEncodeParams<'a> {
    ffmpeg_path: &'a Path,
    tmp_dir: &'a Path,
    batch_tag: &'a str,
    segments: &'a [FlatSegment],
    output_path: &'a Path,
    req: &'a EditorExportRequest,
    base_w: u32,
    base_h: u32,
    target_fps: f64,
    speed: f64,
    volume: f64,
    has_any_audio_global: bool,
    logo_active: bool,
    text_active: bool,
    use_faststart: bool,
    force_timescale_90k: bool,
    lossless_audio: bool,
    amf_use_qvbr: bool,
    color_primaries: Option<&'a str>,
    color_transfer: Option<&'a str>,
    color_space: Option<&'a str>,
    expected_output_secs: f64,
    job_id: &'a str,
    mode_label: &'a str,
    progress_range: (f64, f64),
    app: Option<&'a AppHandle>,
    progress_queue: Option<&'a EditorExportQueue>,
}

async fn encode_segment_batch(
    params: &BatchEncodeParams<'_>,
    encoder: ExportEncoder,
    cancel_rx: &mut Option<&mut watch::Receiver<bool>>,
) -> Result<(), String> {
    let BatchEncodeParams {
        ffmpeg_path,
        tmp_dir,
        batch_tag,
        segments,
        output_path,
        req,
        base_w,
        base_h,
        target_fps,
        speed,
        volume,
        has_any_audio_global,
        logo_active,
        text_active,
        use_faststart,
        force_timescale_90k,
        lossless_audio,
        amf_use_qvbr,
        color_primaries,
        color_transfer,
        color_space,
        expected_output_secs,
        job_id,
        mode_label,
        progress_range,
        app,
        progress_queue,
    } = *params;

    let mut base_args: Vec<String> = vec!["-y".to_string()];
    for seg in segments {
        if seg.start_secs > 0.0 {
            base_args.push("-ss".to_string());
            base_args.push(format!("{:.6}", seg.start_secs));
        } else if seg.source_start_time_secs.abs() > 0.5 {
            // Rebase non-zero TS start PTS to 0 so filtergraph trim aligns accurately.
            base_args.push("-ss".to_string());
            base_args.push("0".to_string());
        }
        // Read slightly past the segment duration so filtergraph trim/atrim cuts both
        // streams to the exact millisecond without demuxer interleaving truncation.
        base_args.push("-t".to_string());
        base_args.push(format!("{:.6}", seg.duration_secs + 0.5));
        base_args.push("-i".to_string());
        base_args.push(seg.file_path.to_string_lossy().to_string());
    }

    let logo_input_idx = segments.len();
    if logo_active {
        if let Some(ref logo) = req.logo_overlay {
            base_args.push("-i".to_string());
            base_args.push(logo.image_path.clone());
        }
    }

    let multi_segment = segments.len() > 1;
    let include_audio = !req.muted && has_any_audio_global;
    let mut filters: Vec<String> = Vec::new();
    for (idx, seg) in segments.iter().enumerate() {
        filters.push(build_segment_video_filter(&SegmentFilterSpec {
            idx,
            seg_w: seg.width,
            seg_h: seg.height,
            base_w,
            base_h,
            target_fps,
            duration_secs: seg.duration_secs,
            multi_segment,
            sar: seg.sar.clone(),
        }));
        if include_audio {
            if seg.has_audio {
                // aresample=async=1:first_pts=0 preserves initial A/V offset and fills
                // livestream timestamp gaps with silence before exact duration trimming.
                // Clamp apad with whole_dur so silence padding can never run unbounded.
                filters.push(format!(
                    "[{i}:a]aresample=async=1:first_pts=0,aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,apad=whole_dur={dur:.6},atrim=start=0:duration={dur:.6},asetpts=PTS-STARTPTS[a{i}]",
                    i = idx,
                    dur = seg.duration_secs
                ));
            } else {
                filters.push(format!(
                    "anullsrc=channel_layout=stereo:sample_rate=48000,atrim=start=0:duration={dur:.6},asetpts=PTS-STARTPTS[a{i}]",
                    dur = seg.duration_secs,
                    i = idx
                ));
            }
        }
    }

    let seg_count = segments.len();
    let (mut v_label, mut a_label) = if seg_count > 1 {
        if !include_audio {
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
    } else if !include_audio {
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

    // 3. Crop (relative to post-rotate/flip frame; keep offsets even for chroma planes)
    if let Some(ref c) = req.crop {
        let cx = c.x.clamp(0.0, 0.95);
        let cy = c.y.clamp(0.0, 0.95);
        let cw = c.width.clamp(0.05, 1.0 - cx);
        let ch = c.height.clamp(0.05, 1.0 - cy);
        let px_w = (((cur_w as f64) * cw) as u32 / 2 * 2).max(16).min(cur_w);
        let px_h = (((cur_h as f64) * ch) as u32 / 2 * 2).max(16).min(cur_h);
        let px_x = (((cur_w as f64) * cx).round().max(0.0) as u32 / 2 * 2)
            .min(cur_w.saturating_sub(px_w));
        let px_y = (((cur_h as f64) * cy).round().max(0.0) as u32 / 2 * 2)
            .min(cur_h.saturating_sub(px_h));
        v_chain.push(format!("crop={}:{}:{}:{}", px_w, px_h, px_x, px_y));
        cur_w = px_w;
        cur_h = px_h;
    }

    // 4. Speed
    if (speed - 1.0).abs() >= 0.001 {
        v_chain.push(format!("setpts=PTS/{:.6}", speed));
        v_chain.push(format!("fps={}", fps_to_ffmpeg_expr(target_fps)));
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
                "[{}:v]format=rgba,colorchannelmixer=aa={:.3},scale={}:-2[wm_logo]",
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
            let text_file = tmp_dir.join(format!("overlay_text_{}.txt", batch_tag));
            tokio::fs::write(&text_file, txt.text.trim())
                .await
                .map_err(|e| format!("Không ghi được file chữ chèn: {}", e))?;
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

    // Final video even dimensions + encoder-preferred pixel format (nv12 for QSV, yuv420p otherwise)
    let out_pix_fmt = if encoder == ExportEncoder::Qsv {
        "nv12"
    } else {
        "yuv420p"
    };
    if !cur_w.is_multiple_of(2) || !cur_h.is_multiple_of(2) {
        filters.push(format!(
            "[{}]scale=trunc(iw/2)*2:trunc(ih/2)*2,format={}[vout]",
            v_label, out_pix_fmt
        ));
    } else {
        filters.push(format!("[{}]format={}[vout]", v_label, out_pix_fmt));
    }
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

    let filter_graph = filters.join(";");
    if filter_graph.len() <= 8192 {
        base_args.push("-filter_complex".to_string());
        base_args.push(filter_graph);
    } else {
        let filter_script_path = tmp_dir.join(format!("filter_complex_{}.txt", batch_tag));
        tokio::fs::write(&filter_script_path, &filter_graph)
            .await
            .map_err(|e| format!("Không ghi được script bộ lọc video: {}", e))?;
        let supports_legacy = supports_legacy_filter_complex_script(ffmpeg_path).await;
        base_args.push(if supports_legacy {
            "-filter_complex_script".to_string()
        } else {
            "-/filter_complex".to_string()
        });
        base_args.push(filter_script_path.to_string_lossy().to_string());
    }

    base_args.push("-map".to_string());
    base_args.push(format!("[{}]", v_label));

    if let Some(ref al) = a_label {
        base_args.push("-map".to_string());
        base_args.push(format!("[{}]", al));
        if lossless_audio {
            // Use lossless PCM inside MKV chunks so multi-chunk exports perform only ONE AAC encode.
            base_args.extend([
                "-c:a".to_string(),
                "pcm_s16le".to_string(),
                "-ar".to_string(),
                "48000".to_string(),
                "-ac".to_string(),
                "2".to_string(),
            ]);
        } else {
            base_args.extend([
                "-c:a".to_string(),
                "aac".to_string(),
                "-ar".to_string(),
                "48000".to_string(),
                "-ac".to_string(),
                "2".to_string(),
                "-b:a".to_string(),
                "192k".to_string(),
            ]);
        }
    } else {
        base_args.push("-an".to_string());
    }

    let gop = ((target_fps * 2.0).round() as u32).clamp(24, 240).to_string();
    base_args.extend(build_video_encoder_args_with_amf_mode(
        encoder,
        req.quality,
        amf_use_qvbr,
    ));
    base_args.extend(["-fps_mode".to_string(), "cfr".to_string()]);
    if let Some(cp) = color_primaries {
        base_args.extend(["-color_primaries".to_string(), cp.to_string()]);
    }
    if let Some(ct) = color_transfer {
        base_args.extend(["-color_trc".to_string(), ct.to_string()]);
    }
    if let Some(cs) = color_space {
        base_args.extend(["-colorspace".to_string(), cs.to_string()]);
    }
    base_args.extend(["-g".to_string(), gop]);
    if force_timescale_90k && !lossless_audio {
        base_args.extend(["-video_track_timescale".to_string(), "90000".to_string()]);
    }
    base_args.extend(["-max_muxing_queue_size".to_string(), "4096".to_string()]);
    if use_faststart && !lossless_audio {
        base_args.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }
    base_args.extend([
        "-progress".to_string(),
        "pipe:1".to_string(),
        "-nostats".to_string(),
        output_path.to_string_lossy().to_string(),
    ]);

    let status_label = encoder_status_label(encoder);
    run_ffmpeg_with_progress(
        ffmpeg_path,
        &base_args,
        FfmpegProgressContext {
            expected_secs: expected_output_secs,
            offset_secs: 0.0,
            job_id,
            mode_label,
            status_text: status_label,
            app,
            progress_range,
            progress_queue,
        },
        cancel_rx.as_deref_mut(),
    )
    .await
}

#[cfg(test)]
pub async fn run_editor_export_with_job_id(
    ffmpeg_path: &Path,
    save_dir: &str,
    req: &EditorExportRequest,
    app: Option<&AppHandle>,
    cancel_rx: Option<&mut watch::Receiver<bool>>,
    active_write_paths: Option<&Arc<RwLock<HashSet<String>>>>,
    job_id_override: Option<&str>,
) -> Result<EditorExportResult, String> {
    run_editor_export_inner(
        ffmpeg_path,
        save_dir,
        None,
        req,
        app,
        cancel_rx,
        active_write_paths,
        job_id_override,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_editor_export_inner(
    ffmpeg_path: &Path,
    save_dir: &str,
    temp_root_override: Option<&str>,
    req: &EditorExportRequest,
    app: Option<&AppHandle>,
    mut cancel_rx: Option<&mut watch::Receiver<bool>>,
    active_write_paths: Option<&Arc<RwLock<HashSet<String>>>>,
    job_id_override: Option<&str>,
    progress_queue: Option<&EditorExportQueue>,
) -> Result<EditorExportResult, String> {
    validate_export_request(req)?;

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
                    source_duration_secs: info.duration_secs,
                    source_start_time_secs: info.start_time_secs,
                    file_size_bytes: info.file_size_bytes,
                    has_audio: info.has_audio,
                    width: info.display_width,
                    height: info.display_height,
                    sar: info.sar.clone(),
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

    let first_seg_key = flat_segments[0].file_path.to_string_lossy().to_string();
    let first_info = probed_cache
        .get(&first_seg_key)
        .ok_or_else(|| "Thiếu thông tin video đầu tiên.".to_string())?;
    let multi_clip = probed_cache.len() > 1;
    let first_sar = normalized_sar(first_info.sar.as_deref());
    let first_ext = flat_segments
        .first()
        .and_then(|s| s.file_path.extension())
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let all_same_container = !multi_clip
        || flat_segments.iter().all(|s| {
            let ext = s
                .file_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            let a_adts = matches!(first_ext.as_str(), "ts" | "flv");
            let b_adts = matches!(ext.as_str(), "ts" | "flv");
            a_adts == b_adts
        });
    let all_same_format = all_same_container
        && (!multi_clip
            || probed_cache.values().all(|m| !m.used_fallback_defaults))
        && probed_cache.values().all(|m| {
            is_mp4_safe_vcodec(m.vcodec.as_deref())
                && (!m.has_audio || is_mp4_safe_acodec(m.acodec.as_deref()))
                && m.width == first_info.width
                && m.height == first_info.height
                && m.vcodec == first_info.vcodec
                && m.pix_fmt == first_info.pix_fmt
                && m.has_audio == first_info.has_audio
                && (!multi_clip
                    || !m.has_audio
                    || (m.acodec.is_some()
                        && m.audio_sample_rate.is_some()
                        && m.audio_channels.is_some()))
                && (!multi_clip
                    || (m.time_base == first_info.time_base
                        && m.profile == first_info.profile
                        && m.level == first_info.level
                        && m.color_primaries == first_info.color_primaries
                        && m.color_transfer == first_info.color_transfer
                        && m.color_space == first_info.color_space))
                && m.acodec == first_info.acodec
                && m.audio_sample_rate == first_info.audio_sample_rate
                && m.audio_channels == first_info.audio_channels
                && normalized_sar(m.sar.as_deref()) == first_sar
                && m.rotation == first_info.rotation
                && match (m.r_fps, first_info.r_fps) {
                    (Some(a), Some(b)) => (a - b).abs() <= 1.0,
                    _ => (m.fps - first_info.fps).abs() <= 0.5,
                }
        });

    let total_estimated_bytes: u64 = flat_segments
        .iter()
        .map(|seg| {
            let frac = (seg.duration_secs / seg.source_duration_secs.max(0.1)).clamp(0.0, 1.0);
            ((seg.file_size_bytes as f64) * frac).round() as u64
        })
        .sum();
    let use_faststart =
        expected_output_secs <= 3600.0 && total_estimated_bytes <= 2 * 1024 * 1024 * 1024;

    let text_active = req
        .text_overlay
        .as_ref()
        .map(|t| t.enabled && !t.text.trim().is_empty())
        .unwrap_or(false);
    let logo_active = req
        .logo_overlay
        .as_ref()
        .map(|l| {
            let p = Path::new(&l.image_path);
            l.enabled && p.is_file() && crate::security::is_allowed_image_extension(p)
        })
        .unwrap_or(false);

    // Multi-segment stream-copy with non-keyframe trims causes severe A/V desync when
    // concatenating parts (video snaps to GOP keyframes while audio cuts at exact timestamps).
    // Only allow fast-copy on multi-segment exports when concatenating full, untrimmed clips.
    let has_multi_segment_trim =
        flat_segments.len() > 1 && flat_segments.iter().any(FlatSegment::is_trimmed);

    let normalized_rotate = ((req.rotate_deg % 360) + 360) % 360;
    let effective_rotate = if matches!(normalized_rotate, 90 | 180 | 270) {
        normalized_rotate
    } else {
        0
    };
    let can_fast_copy = !req.frame_accurate
        && !has_multi_segment_trim
        && req.crop.is_none()
        && effective_rotate == 0
        && !req.flip_h
        && !req.flip_v
        && (speed - 1.0).abs() < 0.001
        && !req.muted
        && (volume - 1.0).abs() < 0.001
        && !text_active
        && !logo_active
        && all_same_format;

    // 3. Prepare output path & temp dir
    let out_dir = match req
        .output_dir
        .as_deref()
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').trim())
    {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(save_dir).join("Edited"),
    };
    tokio::fs::create_dir_all(&out_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục xuất {}: {}", out_dir.display(), e))?;

    // Check available disk space before starting FFmpeg.
    let is_chunked_reencode = !can_fast_copy && flat_segments.len() > 12;
    let required_multiplier: u64 = if is_chunked_reencode { 2 } else { 1 };
    let min_required_bytes = total_estimated_bytes
        .saturating_mul(required_multiplier)
        .saturating_add(256 * 1024 * 1024);
    let (free_bytes, _) =
        crate::tools::query_disk_space_async(&out_dir.to_string_lossy()).await;
    if free_bytes > 0 && free_bytes < min_required_bytes {
        return Err(format!(
            "Không đủ dung lượng ổ đĩa để xuất video (còn {:.1} MB, cần tối thiểu {:.1} MB).",
            free_bytes as f64 / (1024.0 * 1024.0),
            min_required_bytes as f64 / (1024.0 * 1024.0)
        ));
    }
    let out_path = build_unique_output_path(&out_dir, &req.output_file_name);
    let _write_guard = active_write_paths.map(|set| ActiveWriteGuard::new(Arc::clone(set), &[&out_path]));
    let job_id = job_id_override
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let short_id: String = job_id.chars().take(8).collect();
    let out_stem = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("edited");
    let tmp_out_path = out_dir.join(format!(".{}.{}.tmp.mp4", out_stem, short_id));
    let _ = tokio::fs::remove_file(&tmp_out_path).await;

    let preferred_temp_root = temp_root_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(save_dir);
    let min_tmp_free = if is_chunked_reencode {
        min_required_bytes
    } else {
        0
    };
    let (effective_temp_root, tmp_dir, fell_back_to_hdd) = resolve_editor_temp_subdir(
        preferred_temp_root,
        save_dir,
        &[".tmp_editor", &job_id],
        min_tmp_free,
        "xuất video",
    )
    .await?;

    if is_chunked_reencode && !effective_temp_root.trim().is_empty() {
        let tmp_root_norm = normalize_path_key(Path::new(&effective_temp_root));
        let out_dir_norm = normalize_path_key(&out_dir);
        if tmp_root_norm != out_dir_norm && (fell_back_to_hdd || tmp_root_norm == normalize_path_key(Path::new(save_dir))) {
            let (tmp_free_bytes, tmp_total_bytes) =
                crate::tools::query_disk_space_async(&effective_temp_root).await;
            if tmp_total_bytes > 0 && tmp_free_bytes < min_required_bytes {
                let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
                return Err(format!(
                    "Không đủ dung lượng tạm để xuất nhiều đoạn (còn {:.1} MB, cần tối thiểu {:.1} MB).",
                    tmp_free_bytes as f64 / (1024.0 * 1024.0),
                    min_required_bytes as f64 / (1024.0 * 1024.0)
                ));
            }
        }
    }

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

    let mut used_encoder_name = "copy".to_string();

    let exec_result: Result<(), String> = if can_fast_copy {
        if flat_segments.len() == 1 {
            let seg = &flat_segments[0];
            let copyts_active = seg.start_secs > 0.05 && seg.is_trimmed();
            let copyts_base = if copyts_active {
                seg.source_start_time_secs.max(0.0)
            } else {
                0.0
            };
            let mut args = vec!["-y".to_string()];
            if seg.start_secs > 0.05 {
                args.push("-ss".to_string());
                args.push(format!("{:.3}", seg.start_secs));
                if copyts_active {
                    // Keep input timestamps with -to so keyframe snap does not truncate the tail.
                    args.push("-copyts".to_string());
                }
            }
            args.push("-i".to_string());
            args.push(seg.file_path.to_string_lossy().to_string());
            if seg.is_trimmed() {
                if copyts_active {
                    args.push("-to".to_string());
                    args.push(format!("{:.3}", copyts_base + seg.start_secs + seg.duration_secs));
                } else {
                    args.push("-t".to_string());
                    args.push(format!("{:.3}", seg.duration_secs));
                }
            }
            args.extend([
                "-map".to_string(),
                "0:v:0".to_string(),
                "-map".to_string(),
                "0:a:0?".to_string(),
                "-c".to_string(),
                "copy".to_string(),
            ]);
            if matches!(
                first_info.vcodec.as_deref().map(|s| s.to_ascii_lowercase()).as_deref(),
                Some("hevc") | Some("h265")
            ) {
                args.extend(["-tag:v".to_string(), "hvc1".to_string()]);
            }
            if needs_aac_adtstoasc_bsf(&seg.file_path, first_info.acodec.as_deref()) {
                args.extend(["-bsf:a".to_string(), "aac_adtstoasc".to_string()]);
            }
            args.extend([
                "-avoid_negative_ts".to_string(),
                "make_zero".to_string(),
                "-max_muxing_queue_size".to_string(),
                "4096".to_string(),
            ]);
            if use_faststart {
                args.extend(["-movflags".to_string(), "+faststart".to_string()]);
            }
            args.extend([
                "-progress".to_string(),
                "pipe:1".to_string(),
                "-nostats".to_string(),
                tmp_out_path.to_string_lossy().to_string(),
            ]);
            run_ffmpeg_with_progress(
                ffmpeg_path,
                &args,
                FfmpegProgressContext {
                    expected_secs: expected_output_secs,
                    offset_secs: if copyts_active {
                        copyts_base + seg.start_secs
                    } else {
                        0.0
                    },
                    job_id: &job_id,
                    mode_label,
                    status_text: "Đang cắt giữ nguyên chất lượng gốc...",
                    app,
                    progress_range: (2.0, 99.0),
                    progress_queue,
                },
                cancel_rx.as_deref_mut(),
            )
            .await
        } else {
            // Pure full-clip concatenation (no trimmed segments): concat source files directly.
            let mut concat_lines = Vec::new();
            for seg in &flat_segments {
                let raw_path = seg.file_path.to_string_lossy();
                if !seg.file_path.is_absolute()
                    || raw_path.contains('\r')
                    || raw_path.contains('\n')
                    || raw_path.contains('\0')
                {
                    let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
                    return Err(format!(
                        "Đường dẫn nguồn không hợp lệ để ghép: {}",
                        seg.file_path.display()
                    ));
                }
                let escaped = raw_path.replace('\\', "/").replace('\'', "'\\''");
                concat_lines.push(format!("file '{}'", escaped));
            }

            let concat_txt = tmp_dir.join("concat.txt");
            if let Err(e) = tokio::fs::write(&concat_txt, concat_lines.join("\n")).await {
                let _ = tokio::fs::remove_dir_all(&tmp_dir).await;
                return Err(format!("Không tạo được danh sách ghép: {}", e));
            }

            let mut args = vec![
                "-y".to_string(),
                "-f".to_string(),
                "concat".to_string(),
                "-safe".to_string(),
                "0".to_string(),
                "-i".to_string(),
                concat_txt.to_string_lossy().to_string(),
                "-map".to_string(),
                "0:v:0".to_string(),
                "-map".to_string(),
                "0:a:0?".to_string(),
                "-c".to_string(),
                "copy".to_string(),
            ];
            if flat_segments
                .iter()
                .any(|s| needs_aac_adtstoasc_bsf(&s.file_path, first_info.acodec.as_deref()))
            {
                args.extend(["-bsf:a".to_string(), "aac_adtstoasc".to_string()]);
            }
            args.extend([
                "-avoid_negative_ts".to_string(),
                "make_zero".to_string(),
                "-max_muxing_queue_size".to_string(),
                "4096".to_string(),
            ]);
            if use_faststart {
                args.extend(["-movflags".to_string(), "+faststart".to_string()]);
            }
            args.extend([
                "-progress".to_string(),
                "pipe:1".to_string(),
                "-nostats".to_string(),
                tmp_out_path.to_string_lossy().to_string(),
            ]);
            emit_progress(app, &job_id, 20.0, "Đang ghép các đoạn thành MP4...", mode_label);
            run_ffmpeg_with_progress(
                ffmpeg_path,
                &args,
                FfmpegProgressContext {
                    expected_secs: expected_output_secs,
                    offset_secs: 0.0,
                    job_id: &job_id,
                    mode_label,
                    status_text: "Đang ghép các đoạn thành MP4...",
                    app,
                    progress_range: (20.0, 99.0),
                    progress_queue,
                },
                cancel_rx.as_deref_mut(),
            )
            .await
        }
    } else {
        // Re-encode pipeline via filter_complex with CFR normalization and async audio resampling
        // so VFR livestreams, timestamp gaps, and multi-segment cuts stay strictly A/V synced.
        let primary_encoder = match req.encoder {
            ExportEncoder::Cpu => ExportEncoder::Cpu,
            ExportEncoder::Auto => {
                let avail = detect_available_video_encoders(ffmpeg_path).await;
                avail
                    .into_iter()
                    .next()
                    .map(|e| e.id)
                    .unwrap_or(ExportEncoder::Cpu)
            }
            requested => {
                let avail = detect_available_video_encoders(ffmpeg_path).await;
                if avail.iter().any(|e| e.id == requested) {
                    requested
                } else {
                    ExportEncoder::Cpu
                }
            }
        };

        let base_w = ((first_info.display_width.max(320) / 2) * 2).max(320);
        let base_h = ((first_info.display_height.max(240) / 2) * 2).max(240);
        let target_fps = normalize_target_fps(first_info.fps);
        let has_any_audio_global = flat_segments.iter().any(|s| s.has_audio);
        let amf_use_qvbr = if primary_encoder == ExportEncoder::Amf {
            amf_supports_qvbr(ffmpeg_path).await
        } else {
            false
        };

        if flat_segments.len() <= 12 {
            let status_label = encoder_status_label(primary_encoder);
            emit_progress(app, &job_id, 3.0, status_label, mode_label);
            used_encoder_name = encoder_short_name(primary_encoder).to_string();

            let params = BatchEncodeParams {
                ffmpeg_path,
                tmp_dir: &tmp_dir,
                batch_tag: "single",
                segments: &flat_segments,
                output_path: &tmp_out_path,
                req,
                base_w,
                base_h,
                target_fps,
                speed,
                volume,
                has_any_audio_global,
                logo_active,
                text_active,
                use_faststart,
                force_timescale_90k: false,
                lossless_audio: false,
                amf_use_qvbr,
                color_primaries: first_info.color_primaries.as_deref(),
                color_transfer: first_info.color_transfer.as_deref(),
                color_space: first_info.color_space.as_deref(),
                expected_output_secs,
                job_id: &job_id,
                mode_label,
                progress_range: (3.0, 99.0),
                app,
                progress_queue,
            };

            let primary_res =
                encode_segment_batch(&params, primary_encoder, &mut cancel_rx).await;
            match primary_res {
                Ok(()) => Ok(()),
                Err(err)
                    if primary_encoder != ExportEncoder::Cpu
                        && is_likely_hardware_encoder_error(&err)
                        && !cancel_rx.as_ref().map(|rx| *rx.borrow()).unwrap_or(false) =>
                {
                    let _ = tokio::fs::remove_file(&tmp_out_path).await;
                    let fallback_status = "GPU gặp lỗi, đang tự chuyển sang CPU (libx264)...";
                    emit_progress(app, &job_id, 5.0, fallback_status, mode_label);
                    used_encoder_name = "cpu".to_string();
                    encode_segment_batch(&params, ExportEncoder::Cpu, &mut cancel_rx).await
                }
                Err(err) => Err(err),
            }
        } else {
            // Chunked multi-segment re-encode for > 12 cuts: encodes batches of 8 segments into
            // MKV chunks with lossless PCM audio so the final concat performs only ONE AAC encode.
            const CHUNK_SIZE: usize = 8;
            let chunks: Vec<&[FlatSegment]> = flat_segments.chunks(CHUNK_SIZE).collect();
            let total_chunks = chunks.len();
            let include_audio_final = !req.muted && has_any_audio_global;
            let mut active_encoder = primary_encoder;
            let mut restarted_on_cpu = false;
            used_encoder_name = encoder_short_name(active_encoder).to_string();
            let mut chunk_paths: Vec<PathBuf> = Vec::with_capacity(total_chunks);
            let mut chunk_err: Option<String>;

            loop {
                chunk_paths.clear();
                chunk_err = None;
                let mut should_restart_cpu = false;

                for (c_idx, chunk) in chunks.iter().enumerate() {
                    let chunk_out = tmp_dir.join(format!("chunk_{:03}.mkv", c_idx));
                    let chunk_input_secs: f64 = chunk.iter().map(|s| s.duration_secs).sum();
                    let chunk_expected_secs = (chunk_input_secs / speed).max(0.1);
                    let p_start = 3.0 + (c_idx as f64 / total_chunks as f64) * 87.0;
                    let p_end = 3.0 + ((c_idx + 1) as f64 / total_chunks as f64) * 87.0;
                    let batch_tag = format!("chunk_{:03}", c_idx);

                    emit_progress(
                        app,
                        &job_id,
                        p_start,
                        &format!("Đang mã hóa phần {}/{}...", c_idx + 1, total_chunks),
                        mode_label,
                    );

                    let params = BatchEncodeParams {
                        ffmpeg_path,
                        tmp_dir: &tmp_dir,
                        batch_tag: &batch_tag,
                        segments: chunk,
                        output_path: &chunk_out,
                        req,
                        base_w,
                        base_h,
                        target_fps,
                        speed,
                        volume,
                        has_any_audio_global,
                        logo_active,
                        text_active,
                        use_faststart: false,
                        force_timescale_90k: false,
                        lossless_audio: include_audio_final,
                        amf_use_qvbr,
                        color_primaries: first_info.color_primaries.as_deref(),
                        color_transfer: first_info.color_transfer.as_deref(),
                        color_space: first_info.color_space.as_deref(),
                        expected_output_secs: chunk_expected_secs,
                        job_id: &job_id,
                        mode_label,
                        progress_range: (p_start, p_end),
                        app,
                        progress_queue,
                    };

                    match encode_segment_batch(&params, active_encoder, &mut cancel_rx).await {
                        Ok(()) => {
                            chunk_paths.push(chunk_out);
                        }
                        Err(err)
                            if active_encoder != ExportEncoder::Cpu
                                && !restarted_on_cpu
                                && is_likely_hardware_encoder_error(&err)
                                && !cancel_rx.as_ref().map(|rx| *rx.borrow()).unwrap_or(false) =>
                        {
                            let _ = tokio::fs::remove_file(&chunk_out).await;
                            for prev in chunk_paths.drain(..) {
                                let _ = tokio::fs::remove_file(&prev).await;
                            }
                            emit_progress(
                                app,
                                &job_id,
                                3.0,
                                "GPU gặp lỗi, đang dọn file tạm và xuất lại từ đầu bằng CPU (libx264)...",
                                mode_label,
                            );
                            active_encoder = ExportEncoder::Cpu;
                            used_encoder_name = "cpu".to_string();
                            restarted_on_cpu = true;
                            should_restart_cpu = true;
                            break;
                        }
                        Err(err) => {
                            chunk_err = Some(err);
                            break;
                        }
                    }
                }

                if !should_restart_cpu {
                    break;
                }
            }

            if let Some(err) = chunk_err {
                Err(err)
            } else {
                let mut concat_lines = Vec::with_capacity(chunk_paths.len());
                for cp in &chunk_paths {
                    let escaped = cp.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
                    concat_lines.push(format!("file '{}'", escaped));
                }
                let concat_txt = tmp_dir.join("concat_chunks.txt");
                if let Err(e) = tokio::fs::write(&concat_txt, concat_lines.join("\n")).await {
                    Err(format!("Không tạo được danh sách ghép phần: {}", e))
                } else {
                    let mut concat_args = vec![
                        "-y".to_string(),
                        "-f".to_string(),
                        "concat".to_string(),
                        "-safe".to_string(),
                        "0".to_string(),
                        "-i".to_string(),
                        concat_txt.to_string_lossy().to_string(),
                        "-map".to_string(),
                        "0:v:0".to_string(),
                        "-c:v".to_string(),
                        "copy".to_string(),
                        "-video_track_timescale".to_string(),
                        "90000".to_string(),
                    ];
                    if include_audio_final {
                        concat_args.extend([
                            "-map".to_string(),
                            "0:a:0?".to_string(),
                            "-c:a".to_string(),
                            "aac".to_string(),
                            "-ar".to_string(),
                            "48000".to_string(),
                            "-ac".to_string(),
                            "2".to_string(),
                            "-b:a".to_string(),
                            "192k".to_string(),
                        ]);
                    } else {
                        concat_args.push("-an".to_string());
                    }
                    concat_args.extend([
                        "-avoid_negative_ts".to_string(),
                        "make_zero".to_string(),
                        "-max_muxing_queue_size".to_string(),
                        "4096".to_string(),
                    ]);
                    if use_faststart {
                        concat_args.extend(["-movflags".to_string(), "+faststart".to_string()]);
                    }
                    concat_args.extend([
                        "-progress".to_string(),
                        "pipe:1".to_string(),
                        "-nostats".to_string(),
                        tmp_out_path.to_string_lossy().to_string(),
                    ]);
                    emit_progress(app, &job_id, 91.0, "Đang ghép các phần thành MP4...", mode_label);
                    run_ffmpeg_with_progress(
                        ffmpeg_path,
                        &concat_args,
                        FfmpegProgressContext {
                            expected_secs: expected_output_secs,
                            offset_secs: 0.0,
                            job_id: &job_id,
                            mode_label,
                            status_text: "Đang ghép các phần thành MP4...",
                            app,
                            progress_range: (91.0, 99.0),
                            progress_queue,
                        },
                        cancel_rx,
                    )
                    .await
                }
            }
        }
    };

    let _ = tokio::fs::remove_dir_all(&tmp_dir).await;

    if let Err(err) = exec_result {
        let _ = tokio::fs::remove_file(&tmp_out_path).await;
        return Err(err);
    }

    if !tmp_out_path.is_file() {
        return Err("Không tìm thấy file MP4 tạm sau khi xuất.".to_string());
    }

    if let Err(e) = crate::recorder::rename_with_windows_retry(&tmp_out_path, &out_path).await {
        let _ = tokio::fs::remove_file(&tmp_out_path).await;
        return Err(format!("Không thể hoàn tất lưu file MP4: {}", e));
    }

    if !out_path.is_file() {
        return Err("Không tìm thấy file MP4 đầu ra sau khi xuất.".to_string());
    }

    let out_probed = match probe_media_file(ffmpeg_path, &out_path).await {
        Ok(info) if info.width > 0 && info.height > 0 && info.duration_secs > 0.05 => info,
        Ok(_) => {
            let _ = tokio::fs::remove_file(&out_path).await;
            return Err("File MP4 đầu ra không hợp lệ (thiếu luồng hình ảnh hoặc thời lượng 0).".to_string());
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&out_path).await;
            return Err(format!("Xác minh file MP4 đầu ra thất bại: {}", e));
        }
    };

    emit_progress(app, &job_id, 100.0, "Xuất video hoàn tất!", mode_label);

    let file_size_bytes = tokio::fs::metadata(&out_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let duration_secs = out_probed.duration_secs.round().max(1.0) as u64;
    let resolution = Some(format!("{}p", out_probed.height));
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
        encoder_used: used_encoder_name,
        recording: None,
        deleted_sources: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn probe_av_durations(ffmpeg: &Path, media_path: &Path) -> (f64, f64) {
        let ffprobe = resolve_ffprobe_path(ffmpeg);
        let mut cmd = tokio::process::Command::new(&ffprobe);
        cmd.args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,duration",
            "-of",
            "json",
        ])
        .arg(media_path);
        apply_no_window_tokio(&mut cmd);
        let out = cmd.output().await.unwrap();
        assert!(out.status.success(), "ffprobe failed");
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
        (v_dur, a_dur)
    }

    #[test]
    fn escapes_windows_paths_for_ffmpeg_filters() {
        let p = Path::new("C:\\Windows\\Fonts\\segoe[ui];a,b'c.ttf");
        assert_eq!(
            escape_ffmpeg_filter_path(p),
            "C\\:/Windows/Fonts/segoe\\[ui\\]\\;a\\,b'\\\\\\''c.ttf"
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

        // Synthesize a 4-second 640x360 MP4 with B-frames and 2s GOP + audio
        let mut gen = tokio::process::Command::new(&ffmpeg);
        gen.args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=4:size=640x360:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=4",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-bf",
            "2",
            "-g",
            "60",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&src_mp4);
        apply_no_window_tokio(&mut gen);
        let gen_out = gen.output().await.unwrap();
        assert!(gen_out.status.success(), "failed to generate test mp4");

        // 1. Single-segment fast stream copy
        let single_fast_req = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_mp4.to_string_lossy().to_string(),
                recording_id: None,
                segments: vec![TrimSegment {
                    start_secs: 0.0,
                    end_secs: 2.0,
                }],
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
            encoder: ExportEncoder::Auto,
            output_dir: Some(temp_root.join("out").to_string_lossy().to_string()),
            output_file_name: "fast_single_out".to_string(),
            add_to_library: false,
            delete_sources_after: false,
        };
        let single_fast_res = run_editor_export(
            &ffmpeg,
            &temp_root.to_string_lossy(),
            &single_fast_req,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(single_fast_res.used_fast_copy);
        assert_eq!(single_fast_res.encoder_used, "copy");
        assert!(Path::new(&single_fast_res.output_path).is_file());
        assert!(single_fast_res.file_size_bytes > 1000);

        // 2. Multi-segment non-keyframe trim automatically uses accurate re-encode to prevent A/V desync
        let multi_trim_req = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_mp4.to_string_lossy().to_string(),
                recording_id: None,
                segments: vec![
                    TrimSegment {
                        start_secs: 0.3,
                        end_secs: 1.4,
                    },
                    TrimSegment {
                        start_secs: 2.2,
                        end_secs: 3.5,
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
            quality: ExportQuality::Light,
            encoder: ExportEncoder::Auto,
            output_dir: Some(temp_root.join("out").to_string_lossy().to_string()),
            output_file_name: "multi_trim_synced".to_string(),
            add_to_library: false,
            delete_sources_after: false,
        };
        let multi_res = run_editor_export(
            &ffmpeg,
            &temp_root.to_string_lossy(),
            &multi_trim_req,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(!multi_res.used_fast_copy);
        assert!(!multi_res.encoder_used.is_empty());
        let (v_dur, a_dur) = probe_av_durations(&ffmpeg, Path::new(&multi_res.output_path)).await;
        assert!(
            (v_dur - 2.4).abs() < 0.12 && (a_dur - 2.4).abs() < 0.12 && (v_dur - a_dur).abs() < 0.08,
            "multi-segment trim A/V duration drift too large: v={:.3}s a={:.3}s",
            v_dur,
            a_dur
        );

        // 3. Re-encode with crop + rotate + flip + speed + volume + Vietnamese drawtext
        let re_req = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_mp4.to_string_lossy().to_string(),
                recording_id: None,
                segments: vec![TrimSegment {
                    start_secs: 0.25,
                    end_secs: 3.25,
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
            encoder: ExportEncoder::Auto,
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
        assert!(!re_res.encoder_used.is_empty());
        assert!(Path::new(&re_res.output_path).is_file());
        assert!(re_res.file_size_bytes > 1000);
        let (re_v, re_a) = probe_av_durations(&ffmpeg, Path::new(&re_res.output_path)).await;
        assert!(
            (re_v - 2.0).abs() < 0.12 && (re_a - 2.0).abs() < 0.12 && (re_v - re_a).abs() < 0.08,
            "re-encode speed=1.5 A/V drift too large: v={:.3}s a={:.3}s",
            re_v,
            re_a
        );

        // 4. Mismatched audio sample rates (48kHz vs 44.1kHz) must auto-disable fast copy & stay synced
        let src_44k = temp_root.join("src_44k.mp4");
        let mut gen2 = tokio::process::Command::new(&ffmpeg);
        gen2.args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=640x360:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880:sample_rate=44100:duration=2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&src_44k);
        apply_no_window_tokio(&mut gen2);
        assert!(gen2.output().await.unwrap().status.success());

        let mismatch_req = EditorExportRequest {
            clips: vec![
                EditorClipInput {
                    file_path: src_mp4.to_string_lossy().to_string(),
                    recording_id: None,
                    segments: vec![TrimSegment {
                        start_secs: 0.0,
                        end_secs: 4.0,
                    }],
                },
                EditorClipInput {
                    file_path: src_44k.to_string_lossy().to_string(),
                    recording_id: None,
                    segments: vec![TrimSegment {
                        start_secs: 0.0,
                        end_secs: 2.0,
                    }],
                },
            ],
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
            quality: ExportQuality::Light,
            encoder: ExportEncoder::Auto,
            output_dir: Some(temp_root.join("out").to_string_lossy().to_string()),
            output_file_name: "mixed_audio_rate_out".to_string(),
            add_to_library: false,
            delete_sources_after: false,
        };
        let mismatch_res = run_editor_export(
            &ffmpeg,
            &temp_root.to_string_lossy(),
            &mismatch_req,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(!mismatch_res.used_fast_copy);
        assert!(!mismatch_res.encoder_used.is_empty());
        let (mv, ma) = probe_av_durations(&ffmpeg, Path::new(&mismatch_res.output_path)).await;
        assert!(
            (mv - 6.0).abs() < 0.15 && (ma - 6.0).abs() < 0.15 && (mv - ma).abs() < 0.10,
            "mismatched audio sample-rate concat A/V drift too large: v={:.3}s a={:.3}s",
            mv,
            ma
        );

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn builds_amf_nvenc_qsv_cpu_encoder_args_safely() {
        let amf = build_video_encoder_args(ExportEncoder::Amf, ExportQuality::Balanced);
        assert!(amf.contains(&"h264_amf".to_string()));
        assert!(amf.contains(&"cqp".to_string()));
        assert!(amf.contains(&"-qp_i".to_string()));
        assert!(amf.contains(&"-qp_p".to_string()));
        assert!(!amf.contains(&"-bf".to_string()));
        assert!(!amf.contains(&"-preanalysis".to_string()));

        let nvenc = build_video_encoder_args(ExportEncoder::Nvenc, ExportQuality::High);
        assert!(nvenc.contains(&"h264_nvenc".to_string()));
        assert!(nvenc.contains(&"-cq".to_string()));

        let qsv = build_video_encoder_args(ExportEncoder::Qsv, ExportQuality::Light);
        assert!(qsv.contains(&"h264_qsv".to_string()));
        assert!(qsv.contains(&"-global_quality".to_string()));

        let cpu = build_video_encoder_args(ExportEncoder::Cpu, ExportQuality::Balanced);
        assert_eq!(
            cpu,
            vec!["-c:v", "libx264", "-preset", "veryfast", "-crf", "22"]
        );
    }

    #[test]
    fn omits_redundant_scale_pad_when_segment_matches_base_dimensions() {
        let same_single = build_segment_video_filter(&SegmentFilterSpec {
            idx: 0,
            seg_w: 1920,
            seg_h: 1080,
            base_w: 1920,
            base_h: 1080,
            target_fps: 30.0,
            duration_secs: 10.0,
            multi_segment: false,
            sar: None,
        });
        assert!(!same_single.contains("scale="));
        assert!(!same_single.contains("pad="));
        assert!(!same_single.contains("setsar=1"));
        assert!(same_single.starts_with("[0:v]fps=30.000:start_time=0,trim=start=0:duration=10.000000"));

        let same_multi = build_segment_video_filter(&SegmentFilterSpec {
            idx: 1,
            seg_w: 1920,
            seg_h: 1080,
            base_w: 1920,
            base_h: 1080,
            target_fps: 60.0,
            duration_secs: 5.0,
            multi_segment: true,
            sar: None,
        });
        assert!(!same_multi.contains("scale="));
        assert!(!same_multi.contains(",pad=") && !same_multi.starts_with("pad="));
        assert!(same_multi.contains("setsar=1"));
        assert!(same_multi.contains("tpad=stop_mode=clone:stop_duration=5.000000"));

        let diff_dims = build_segment_video_filter(&SegmentFilterSpec {
            idx: 0,
            seg_w: 1280,
            seg_h: 720,
            base_w: 1920,
            base_h: 1080,
            target_fps: 30.0,
            duration_secs: 4.0,
            multi_segment: false,
            sar: None,
        });
        assert!(diff_dims.contains("scale=1920:1080:force_original_aspect_ratio=decrease"));
        assert!(diff_dims.contains("pad=1920:1080:(ow-iw)/2:(oh-ih)/2:black"));
        assert!(diff_dims.contains("setsar=1"));
    }

    #[tokio::test]
    async fn detects_encoders_with_cpu_fallback_and_explicit_cpu_export() {
        let ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
            .expect("ffmpeg.exe must be available on PATH for e2e editor test");

        let encoders = detect_available_video_encoders(&ffmpeg).await;
        assert!(encoders.iter().any(|e| e.id == ExportEncoder::Cpu && !e.hardware));

        let temp_root = std::env::temp_dir().join(format!("sv_enc_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let src_mp4 = temp_root.join("src.mp4");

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
            "sine=frequency=440:sample_rate=48000:duration=2",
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
        assert!(gen.output().await.unwrap().status.success());

        let cpu_req = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_mp4.to_string_lossy().to_string(),
                recording_id: None,
                segments: vec![TrimSegment {
                    start_secs: 0.2,
                    end_secs: 1.6,
                }],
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
            frame_accurate: true,
            quality: ExportQuality::Balanced,
            encoder: ExportEncoder::Cpu,
            output_dir: Some(temp_root.join("out").to_string_lossy().to_string()),
            output_file_name: "explicit_cpu_out".to_string(),
            add_to_library: false,
            delete_sources_after: false,
        };

        let cpu_res = run_editor_export(
            &ffmpeg,
            &temp_root.to_string_lossy(),
            &cpu_req,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(!cpu_res.used_fast_copy);
        assert_eq!(cpu_res.encoder_used, "cpu");
        assert!(Path::new(&cpu_res.output_path).is_file());

        for enc in encoders.iter().filter(|e| e.hardware) {
            let mut hw_req = cpu_req.clone();
            hw_req.encoder = enc.id;
            hw_req.output_file_name = format!("hw_{}_out", encoder_short_name(enc.id));
            let hw_res = run_editor_export(
                &ffmpeg,
                &temp_root.to_string_lossy(),
                &hw_req,
                None,
                None,
                None,
            )
            .await
            .unwrap();
            assert!(!hw_res.used_fast_copy);
            assert_eq!(hw_res.encoder_used, encoder_short_name(enc.id));
            assert!(Path::new(&hw_res.output_path).is_file());
            assert!(hw_res.file_size_bytes > 1000);
            let (v_dur, a_dur) = probe_av_durations(&ffmpeg, Path::new(&hw_res.output_path)).await;
            assert!(
                (v_dur - 1.4).abs() < 0.15 && (a_dur - 1.4).abs() < 0.15 && (v_dur - a_dur).abs() < 0.10,
                "hw encoder {} A/V drift too large: v={:.3}s a={:.3}s",
                hw_res.encoder_used,
                v_dur,
                a_dur
            );
        }

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    async fn export_queue_runs_sequentially_and_defers_source_delete_until_last_job() {
        let queue = EditorExportQueue::new();
        let temp_root = std::env::temp_dir().join(format!("sv_queue_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let out1 = temp_root.join("out1.mp4");
        let out2 = temp_root.join("out2.mp4");
        std::fs::write(&out1, vec![1u8; 2048]).unwrap();
        std::fs::write(&out2, vec![1u8; 2048]).unwrap();

        let src_a = temp_root.join("source_a.mp4").to_string_lossy().to_string();
        let req1 = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_a.clone(),
                recording_id: Some("rec_a".to_string()),
                segments: vec![TrimSegment {
                    start_secs: 0.0,
                    end_secs: 10.0,
                }],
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
            frame_accurate: true,
            quality: ExportQuality::Balanced,
            encoder: ExportEncoder::Auto,
            output_dir: Some(temp_root.to_string_lossy().to_string()),
            output_file_name: "clip_part1".to_string(),
            add_to_library: false,
            delete_sources_after: true,
        };
        let mut req2 = req1.clone();
        req2.output_file_name = "clip_part2".to_string();
        req2.delete_sources_after = false;

        let (j1, snap1, spawn1) = queue
            .enqueue(req1, &temp_root.to_string_lossy())
            .await
            .unwrap();
        assert!(spawn1);
        assert_eq!(snap1.len(), 1);
        assert_eq!(j1.status, EditorExportJobStatus::Queued);

        let (j2, snap2, spawn2) = queue
            .enqueue(req2, &temp_root.to_string_lossy())
            .await
            .unwrap();
        assert!(!spawn2);
        assert_eq!(snap2.len(), 2);
        assert!(queue.has_active_work().await);

        let (taken1_id, _, _, running_snap) = queue.take_next_queued().await.unwrap();
        assert_eq!(taken1_id, j1.id);
        assert_eq!(running_snap[0].status, EditorExportJobStatus::Running);
        assert_eq!(running_snap[1].status, EditorExportJobStatus::Queued);

        // Job 1 completes with delete_sources_after = true, but Job 2 is still queued using src_a -> must defer!
        let (ready1, after1) = queue
            .finish_running_job(
                &j1.id,
                Ok(EditorExportResult {
                    output_path: out1.to_string_lossy().to_string(),
                    file_name: "clip_part1.mp4".to_string(),
                    duration_secs: 10,
                    file_size_bytes: 2048,
                    resolution: Some("1080p".to_string()),
                    used_fast_copy: false,
                    encoder_used: "cpu".to_string(),
                    recording: None,
                    deleted_sources: 0,
                }),
            )
            .await;
        assert!(ready1.is_empty(), "must defer delete while Job 2 is queued");
        assert!(after1[0].status_text.contains("chờ job khác"));

        // Job 2 runs and fails -> source must STILL stay protected for retry!
        let (taken2_id, _, _, _) = queue.take_next_queued().await.unwrap();
        assert_eq!(taken2_id, j2.id);
        let (ready2_fail, _) = queue
            .finish_running_job(&j2.id, Err((false, "disk error".to_string())))
            .await;
        assert!(ready2_fail.is_empty(), "must keep source when Job 2 failed");

        // Retry Job 2 and complete -> now deferred delete from Job 1 must unlock!
        let (_, spawn_retry) = queue.retry_job(&j2.id).await.unwrap();
        assert!(!spawn_retry); // worker_running is still true until take_next_queued sees no queued
        let (taken2_retry_id, _, _, _) = queue.take_next_queued().await.unwrap();
        assert_eq!(taken2_retry_id, j2.id);
        let (ready2_ok, _) = queue
            .finish_running_job(
                &j2.id,
                Ok(EditorExportResult {
                    output_path: out2.to_string_lossy().to_string(),
                    file_name: "clip_part2.mp4".to_string(),
                    duration_secs: 10,
                    file_size_bytes: 2048,
                    resolution: Some("1080p".to_string()),
                    used_fast_copy: false,
                    encoder_used: "cpu".to_string(),
                    recording: None,
                    deleted_sources: 0,
                }),
            )
            .await;
        assert_eq!(ready2_ok.len(), 1);
        assert_eq!(ready2_ok[0].file_path, src_a);
        assert_eq!(ready2_ok[0].owner_job_id, j1.id);

        assert!(queue.take_next_queued().await.is_none());
        assert!(!queue.has_active_work().await);

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    async fn export_queue_cancel_queued_and_cancel_all() {
        let queue = EditorExportQueue::new();
        let temp_root = std::env::temp_dir().join(format!("sv_qcancel_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let out1 = temp_root.join("out1.mp4");
        std::fs::write(&out1, vec![1u8; 2048]).unwrap();
        let src_a = temp_root.join("src.mp4").to_string_lossy().to_string();

        let make_req = |name: &str, del: bool| EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_a.clone(),
                recording_id: None,
                segments: vec![TrimSegment {
                    start_secs: 0.0,
                    end_secs: 5.0,
                }],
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
            frame_accurate: true,
            quality: ExportQuality::Balanced,
            encoder: ExportEncoder::Auto,
            output_dir: Some(temp_root.to_string_lossy().to_string()),
            output_file_name: name.to_string(),
            add_to_library: false,
            delete_sources_after: del,
        };

        let (j1, _, _) = queue
            .enqueue(make_req("a", true), &temp_root.to_string_lossy())
            .await
            .unwrap();
        let (j2, _, _) = queue
            .enqueue(make_req("b", false), &temp_root.to_string_lossy())
            .await
            .unwrap();

        let (_, _, _, _) = queue.take_next_queued().await.unwrap();
        let (ready1, _) = queue
            .finish_running_job(
                &j1.id,
                Ok(EditorExportResult {
                    output_path: out1.to_string_lossy().to_string(),
                    file_name: "a.mp4".to_string(),
                    duration_secs: 5,
                    file_size_bytes: 2048,
                    resolution: None,
                    used_fast_copy: false,
                    encoder_used: "cpu".to_string(),
                    recording: None,
                    deleted_sources: 0,
                }),
            )
            .await;
        assert!(ready1.is_empty());

        // Removing queued j2 unblocks j1's deferred delete
        let (unblocked, snap_after_rm) = queue.cancel_or_remove_job(&j2.id).await;
        assert_eq!(unblocked.len(), 1);
        assert_eq!(snap_after_rm.len(), 1);

        // Enqueue 2 more jobs, run j3, then cancel_all marks j4 Cancelled and signals j3 cancel
        let (j3, _, _) = queue
            .enqueue(make_req("c", false), &temp_root.to_string_lossy())
            .await
            .unwrap();
        let (j4, _, _) = queue
            .enqueue(make_req("d", false), &temp_root.to_string_lossy())
            .await
            .unwrap();
        let (_, _, rx3, _) = queue.take_next_queued().await.unwrap();
        let snap_all = queue.cancel_all().await;
        assert!(*rx3.borrow());
        let j4_state = snap_all.iter().find(|j| j.id == j4.id).unwrap();
        assert_eq!(j4_state.status, EditorExportJobStatus::Cancelled);
        let j3_state = snap_all.iter().find(|j| j.id == j3.id).unwrap();
        assert_eq!(j3_state.status_text, "Đang hủy...");

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    async fn active_source_lock_tracks_queued_running_and_clears_when_finished() {
        let temp_root = std::env::temp_dir().join(format!("sv_export_lock_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let src_path = temp_root.join("SourceVideo.mp4");
        std::fs::write(&src_path, b"video").unwrap();
        let other_path = temp_root.join("OtherVideo.mp4");
        std::fs::write(&other_path, b"other").unwrap();

        let make_req = |name: &str, src: &Path| EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src.to_string_lossy().to_string(),
                recording_id: Some("rec-1".to_string()),
                segments: vec![TrimSegment {
                    start_secs: 0.0,
                    end_secs: 10.0,
                }],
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
            encoder: ExportEncoder::Cpu,
            output_dir: Some(temp_root.to_string_lossy().to_string()),
            output_file_name: format!("{}.mp4", name),
            add_to_library: false,
            delete_sources_after: false,
        };

        let queue = EditorExportQueue::new();
        assert!(queue.active_source_lock_for_path(&src_path).await.is_none());

        // Enqueue -> Queued lock
        let (job, _, _) = queue
            .enqueue(make_req("out_1", &src_path), &temp_root.to_string_lossy())
            .await
            .unwrap();
        let queued_lock = queue.active_source_lock_for_path(&src_path).await.unwrap();
        assert!(queued_lock.contains("đang chờ xuất"));
        assert!(queued_lock.contains("out_1.mp4"));
        assert!(queue.active_source_lock_for_path(&other_path).await.is_none());

        #[cfg(windows)]
        {
            let variant = PathBuf::from(src_path.to_string_lossy().replace('\\', "/").to_lowercase());
            assert!(queue.active_source_lock_for_path(&variant).await.is_some());
        }

        // Start -> Running lock
        let _ = queue.take_next_queued().await.unwrap();
        let running_lock = queue.active_source_lock_for_path(&src_path).await.unwrap();
        assert!(running_lock.contains("đang xuất"));

        // Finish -> lock released
        let _ = queue
            .finish_running_job(&job.id, Err((true, "cancelled".to_string())))
            .await;
        assert!(queue.active_source_lock_for_path(&src_path).await.is_none());

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn regression_mp4_safe_codec_helpers_reject_vp9_and_opus() {
        assert!(is_mp4_safe_vcodec(Some("h264")));
        assert!(is_mp4_safe_vcodec(Some("hevc")));
        assert!(!is_mp4_safe_vcodec(Some("vp9")));
        assert!(!is_mp4_safe_vcodec(Some("vp8")));
        assert!(is_mp4_safe_acodec(Some("aac")));
        assert!(is_mp4_safe_acodec(Some("mp3")));
        assert!(!is_mp4_safe_acodec(Some("opus")));
        assert!(!is_mp4_safe_acodec(Some("vorbis")));
    }

    #[tokio::test]
    async fn regression_drawtext_works_in_directory_with_apostrophe() {
        let Some(ffmpeg) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|d| d.join("ffmpeg.exe"))
            .find(|p| p.is_file())
        else {
            return;
        };
        let temp_root = std::env::temp_dir().join(format!("sv_apos'dir_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let src_mp4 = temp_root.join("src.mp4");

        let mut gen = tokio::process::Command::new(&ffmpeg);
        gen.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=1:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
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
        assert!(gen.output().await.unwrap().status.success());

        let req = EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: src_mp4.to_string_lossy().to_string(),
                recording_id: None,
                segments: vec![TrimSegment {
                    start_secs: 0.0,
                    end_secs: 1.0,
                }],
            }],
            crop: None,
            rotate_deg: 0,
            flip_h: false,
            flip_v: false,
            speed: 1.0,
            volume: 1.0,
            muted: false,
            text_overlay: Some(TextOverlayConfig {
                enabled: true,
                text: "Hello O'Brien".to_string(),
                position: "bottomRight".to_string(),
                font_size: 20,
                color: "#ffffff".to_string(),
                opacity: 0.9,
            }),
            logo_overlay: None,
            frame_accurate: true,
            quality: ExportQuality::Light,
            encoder: ExportEncoder::Cpu,
            output_dir: Some(temp_root.to_string_lossy().to_string()),
            output_file_name: "apos_out".to_string(),
            add_to_library: false,
            delete_sources_after: false,
        };
        let res = run_editor_export(
            &ffmpeg,
            &temp_root.to_string_lossy(),
            &req,
            None,
            None,
            None,
        )
        .await;
        assert!(
            res.is_ok(),
            "drawtext export in path containing apostrophe failed: {:?}",
            res.err()
        );
        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[tokio::test]
    async fn regression_queue_normalizes_paths_for_deferred_delete_and_library_guard() {
        let queue = EditorExportQueue::new();
        let temp_root = std::env::temp_dir().join(format!("sv_qnorm_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_root).unwrap();
        let out1 = temp_root.join("out1.mp4");
        std::fs::write(&out1, vec![1u8; 2048]).unwrap();
        let src = temp_root.join("VideoOne.mp4");
        let src_variant = src.to_string_lossy().replace('\\', "/").to_uppercase();

        let make_req = |name: &str, fp: String, del: bool, add_lib: bool| EditorExportRequest {
            clips: vec![EditorClipInput {
                file_path: fp,
                recording_id: None,
                segments: vec![TrimSegment {
                    start_secs: 0.0,
                    end_secs: 2.0,
                }],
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
            frame_accurate: true,
            quality: ExportQuality::Light,
            encoder: ExportEncoder::Cpu,
            output_dir: Some(temp_root.to_string_lossy().to_string()),
            output_file_name: name.to_string(),
            add_to_library: add_lib,
            delete_sources_after: del,
        };

        // 1. Deferred delete must NOT fire if add_to_library=true but recording=None
        let (j_lib, _, _) = queue
            .enqueue(
                make_req("lib_fail", src.to_string_lossy().to_string(), true, true),
                &temp_root.to_string_lossy(),
            )
            .await
            .unwrap();
        let _ = queue.take_next_queued().await.unwrap();
        let (ready_lib, _) = queue
            .finish_running_job(
                &j_lib.id,
                Ok(EditorExportResult {
                    output_path: out1.to_string_lossy().to_string(),
                    file_name: "lib_fail.mp4".to_string(),
                    duration_secs: 2,
                    file_size_bytes: 2048,
                    resolution: Some("720p".to_string()),
                    used_fast_copy: false,
                    encoder_used: "cpu".to_string(),
                    recording: None,
                    deleted_sources: 0,
                }),
            )
            .await;
        assert!(ready_lib.is_empty(), "must not delete source when add_to_library failed");

        // 2. Path normalization blocks delete across slash/case variants
        #[cfg(windows)]
        {
            let (j1, _, _) = queue
                .enqueue(
                    make_req("a", src.to_string_lossy().to_string(), true, false),
                    &temp_root.to_string_lossy(),
                )
                .await
                .unwrap();
            let (_j2, _, _) = queue
                .enqueue(
                    make_req("b", src_variant, false, false),
                    &temp_root.to_string_lossy(),
                )
                .await
                .unwrap();
            let _ = queue.take_next_queued().await.unwrap();
            let (ready1, _) = queue
                .finish_running_job(
                    &j1.id,
                    Ok(EditorExportResult {
                        output_path: out1.to_string_lossy().to_string(),
                        file_name: "a.mp4".to_string(),
                        duration_secs: 2,
                        file_size_bytes: 2048,
                        resolution: Some("720p".to_string()),
                        used_fast_copy: false,
                        encoder_used: "cpu".to_string(),
                        recording: None,
                        deleted_sources: 0,
                    }),
                )
                .await;
            assert!(
                ready1.is_empty(),
                "normalized slash/case variant must still block deferred delete"
            );
        }

        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn proxy_encoder_prefers_amf_and_uses_fast_scrub_keyframes() {
        let with_amf = vec![
            AvailableVideoEncoder {
                id: ExportEncoder::Amf,
                label: "GPU AMD (AMF)".to_string(),
                codec: "h264_amf".to_string(),
                hardware: true,
            },
            AvailableVideoEncoder {
                id: ExportEncoder::Cpu,
                label: "CPU (libx264)".to_string(),
                codec: "libx264".to_string(),
                hardware: false,
            },
        ];
        assert_eq!(select_proxy_encoder(&with_amf), ExportEncoder::Amf);

        let amf_args = build_proxy_encoder_args(ExportEncoder::Amf);
        assert!(amf_args.contains(&"h264_amf".to_string()));
        assert!(amf_args.contains(&"-g".to_string()));
        assert!(amf_args.contains(&"24".to_string()));
        assert!(amf_args.contains(&"-bf".to_string()));
        assert!(amf_args.contains(&"0".to_string()));

        let cpu_only = vec![AvailableVideoEncoder {
            id: ExportEncoder::Cpu,
            label: "CPU (libx264)".to_string(),
            codec: "libx264".to_string(),
            hardware: false,
        }];
        assert_eq!(select_proxy_encoder(&cpu_only), ExportEncoder::Cpu);
    }

    #[test]
    fn proxy_video_filter_drops_fps_before_fast_bilinear_scale() {
        let f60 = build_proxy_video_filter(Some(60.0));
        assert!(f60.starts_with("fps=24,"));
        assert!(f60.find("fps=24").unwrap() < f60.find("scale=").unwrap());
        assert!(f60.contains("flags=fast_bilinear"));

        let f_unknown = build_proxy_video_filter(None);
        assert!(f_unknown.starts_with("fps=24,"));
        assert!(f_unknown.contains("flags=fast_bilinear"));

        let f24 = build_proxy_video_filter(Some(24.0));
        assert!(!f24.contains("fps="));
        assert!(f24.contains("flags=fast_bilinear"));

        let f25 = build_proxy_video_filter(Some(25.0));
        assert!(!f25.contains("fps="));
    }

    #[test]
    fn proxy_audio_copy_and_cpu_thread_scaling() {
        assert!(can_copy_proxy_audio(Some("aac")));
        assert!(can_copy_proxy_audio(Some(" AAC ")));
        assert!(can_copy_proxy_audio(Some("mp3")));
        assert!(!can_copy_proxy_audio(Some("opus")));
        assert!(!can_copy_proxy_audio(Some("pcm_s16le")));
        assert!(!can_copy_proxy_audio(None));

        assert_eq!(compute_proxy_cpu_threads(false, 2), 4);
        assert_eq!(compute_proxy_cpu_threads(false, 8), 6);
        assert_eq!(compute_proxy_cpu_threads(false, 16), 12);
        assert_eq!(compute_proxy_cpu_threads(false, 32), 12);

        assert_eq!(compute_proxy_cpu_threads(true, 2), 2);
        assert_eq!(compute_proxy_cpu_threads(true, 8), 4);
        assert_eq!(compute_proxy_cpu_threads(true, 16), 6);
        assert_eq!(compute_proxy_cpu_threads(true, 32), 6);
    }

    #[test]
    fn prune_proxy_cache_lru_evicts_oldest_and_respects_protected() {
        let root = std::env::temp_dir().join(format!("sv_lru_test_{}", Uuid::new_v4()));
        let proxies = proxy_cache_dir(&root.to_string_lossy());
        std::fs::create_dir_all(&proxies).unwrap();

        let p_old = proxies.join("proxy_0000000000000001.mp4");
        let p_prot = proxies.join("proxy_0000000000000002.mp4");
        let p_mid = proxies.join("proxy_0000000000000003.mp4");
        std::fs::write(&p_old, vec![0u8; 4000]).unwrap();
        std::fs::write(&p_prot, vec![0u8; 4000]).unwrap();
        std::fs::write(&p_mid, vec![0u8; 4000]).unwrap();

        let now = std::time::SystemTime::now();
        let set_age = |p: &Path, secs: u64| {
            let f = std::fs::OpenOptions::new().write(true).open(p).unwrap();
            f.set_modified(now - std::time::Duration::from_secs(secs)).unwrap();
        };
        set_age(&p_old, 600);
        set_age(&p_prot, 500);
        set_age(&p_mid, 300);

        // Max 4500 bytes, protect p_prot -> p_old (4000) and p_mid (4000) evicted, p_prot kept (4000 <= 4500).
        let freed = prune_proxy_cache_lru(
            &root.to_string_lossy(),
            4500,
            std::slice::from_ref(&p_prot),
        );
        assert_eq!(freed, 8000);
        assert!(!p_old.exists());
        assert!(!p_mid.exists());
        assert!(p_prot.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn resolve_editor_temp_subdir_falls_back_to_save_dir_when_scratch_missing() {
        let hdd_root = std::env::temp_dir().join(format!("sv_hdd_fb_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&hdd_root).unwrap();
        let hdd_str = hdd_root.to_string_lossy().to_string();

        // Simulate disconnected external USB drive (or unwritable path).
        let missing_scratch = r"Z:\__streamvault_nonexistent_usb_drive__";
        let (chosen_root, chosen_dir, fell_back) = resolve_editor_temp_subdir(
            missing_scratch,
            &hdd_str,
            &[".tmp_editor", "job_fb_test"],
            0,
            "xuất video",
        )
        .await
        .unwrap();

        assert!(fell_back);
        assert_eq!(chosen_root, hdd_str);
        assert_eq!(chosen_dir, hdd_root.join(".tmp_editor").join("job_fb_test"));
        assert!(chosen_dir.is_dir());

        // When scratch directory IS reachable, it must be preferred without fallback.
        let ssd_root = std::env::temp_dir().join(format!("sv_ssd_ok_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&ssd_root).unwrap();
        let ssd_str = ssd_root.to_string_lossy().to_string();
        let (chosen_root2, chosen_dir2, fell_back2) = resolve_editor_temp_subdir(
            &ssd_str,
            &hdd_str,
            &[".tmp_editor", "proxies"],
            0,
            "tạo proxy",
        )
        .await
        .unwrap();

        assert!(!fell_back2);
        assert_eq!(chosen_root2, ssd_str);
        assert_eq!(chosen_dir2, ssd_root.join(".tmp_editor").join("proxies"));
        assert!(chosen_dir2.is_dir());

        let _ = std::fs::remove_dir_all(&hdd_root);
        let _ = std::fs::remove_dir_all(&ssd_root);
    }
}
