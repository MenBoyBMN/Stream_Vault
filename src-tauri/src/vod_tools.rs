use crate::models::{
    MergeRecordingsRequest, MergeRecordingsResult, Platform, QuickMergeFaststartMode,
    QuickMergeJob, QuickMergeQueueSnapshot, QuickMergeStatus, RecordingEntry, ResolutionCap,
    VodDownloadJob, VodDownloadStatus,
};
use crate::monitor::AppCore;
use crate::security::{validate_stream_url_arg, RwLockExt};
use crate::tools::{resolve_effective_proxy, resolve_ffmpeg_path, resolve_ytdlp_path};
use chrono::Utc;
use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{Mutex, Semaphore};
use uuid::Uuid;

const FASTSTART_MAX_MERGE_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GB
const MERGE_STALL_TIMEOUT_SECS: u64 = 300; // 5 minutes without progress or output growth
const MAX_FINISHED_MERGE_HISTORY: usize = 8;

pub(crate) fn should_use_faststart_for_merge(total_input_bytes: u64) -> bool {
    total_input_bytes <= FASTSTART_MAX_MERGE_BYTES
}

pub(crate) fn should_use_faststart_for_merge_mode(
    total_input_bytes: u64,
    mode: QuickMergeFaststartMode,
) -> bool {
    match mode {
        QuickMergeFaststartMode::Auto => should_use_faststart_for_merge(total_input_bytes),
        QuickMergeFaststartMode::Always => true,
        QuickMergeFaststartMode::Never => false,
    }
}

pub(crate) fn parse_ffmpeg_out_time_us(line: &str) -> Option<f64> {
    let trimmed = line.trim();
    if let Some(raw) = trimmed.strip_prefix("out_time_us=") {
        let us = raw.trim().parse::<i64>().ok()?;
        if us >= 0 {
            return Some(us as f64 / 1_000_000.0);
        }
    } else if let Some(raw) = trimmed.strip_prefix("out_time_ms=") {
        // FFmpeg writes microseconds under out_time_ms on most builds.
        let us = raw.trim().parse::<i64>().ok()?;
        if us >= 0 {
            return Some(us as f64 / 1_000_000.0);
        }
    }
    None
}

fn hidden_cmd(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    crate::tools::apply_low_priority_no_window_tokio(&mut cmd);
    cmd
}

pub fn build_concat_list_content(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for p in paths {
        let normalized = p.to_string_lossy().replace('\\', "/");
        let escaped = normalized.replace('\'', "'\\''");
        out.push_str(&format!("file '{}'\n", escaped));
    }
    out
}

pub fn parse_ytdlp_progress_line(line: &str) -> Option<(f32, Option<String>)> {
    static RE_PCT: OnceLock<Regex> = OnceLock::new();
    static RE_SPD: OnceLock<Regex> = OnceLock::new();
    if !line.contains("[download]") {
        return None;
    }
    let re_pct = RE_PCT.get_or_init(|| Regex::new(r"(\d+(?:\.\d+)?)%").expect("valid pct regex"));
    let re_spd =
        RE_SPD.get_or_init(|| Regex::new(r"at\s+(\S+/s)").expect("valid speed regex"));
    let pct = re_pct
        .captures(line)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<f32>().ok())?
        .clamp(0.0, 100.0);
    let spd = re_spd
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string());
    Some((pct, spd))
}

fn sanitize_file_stem(raw: &str) -> String {
    let mut s: String = raw
        .trim()
        .chars()
        .map(|c| {
            if matches!(
                c,
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
            ) || c.is_control()
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    s = s.trim_matches(|c: char| c == ' ' || c == '.').to_string();
    if s.is_empty() {
        "merged_video".to_string()
    } else {
        s.chars().take(120).collect()
    }
}

pub(crate) fn check_lossless_merge_compatibility(
    ref_info: &crate::editor::ProbedMedia,
    cur: &crate::editor::ProbedMedia,
) -> Option<&'static str> {
    let opt_eq_ci = |a: &Option<String>, b: &Option<String>| -> bool {
        match (a.as_deref(), b.as_deref()) {
            (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
            _ => true,
        }
    };
    let norm_sar = |s: &Option<String>| -> Option<String> {
        match s.as_deref().map(str::trim) {
            None | Some("") | Some("0:1") | Some("1:1") => None,
            Some(v) => Some(v.to_string()),
        }
    };
    let fps_incompatible = match (ref_info.r_fps, cur.r_fps) {
        (Some(r1), Some(r2)) => (r1 - r2).abs() > 1.0,
        _ => {
            let same_tb = ref_info.time_base.is_some() && ref_info.time_base == cur.time_base;
            if same_tb {
                (ref_info.fps - cur.fps).abs() > 5.0
            } else {
                (ref_info.fps - cur.fps).abs() > 0.5
            }
        }
    };

    if !opt_eq_ci(&ref_info.vcodec, &cur.vcodec) {
        Some("khác codec hình ảnh")
    } else if ref_info.width != cur.width || ref_info.height != cur.height {
        Some("khác độ phân giải")
    } else if !opt_eq_ci(&ref_info.pix_fmt, &cur.pix_fmt) {
        Some("khác định dạng màu (pixel format)")
    } else if !opt_eq_ci(&norm_sar(&ref_info.sar), &norm_sar(&cur.sar)) {
        Some("khác tỷ lệ pixel (SAR)")
    } else if ref_info.rotation != cur.rotation {
        Some("khác góc xoay")
    } else if fps_incompatible {
        Some("khác tốc độ khung hình (FPS)")
    } else if ref_info.has_audio != cur.has_audio {
        Some("một video có âm thanh, video kia không có")
    } else if ref_info.has_audio
        && (!opt_eq_ci(&ref_info.acodec, &cur.acodec)
            || ref_info.audio_sample_rate != cur.audio_sample_rate
            || ref_info.audio_channels != cur.audio_channels)
    {
        Some("khác thông số âm thanh (codec/tần số/số kênh)")
    } else {
        None
    }
}

pub async fn merge_recordings_lossless(
    core: &Arc<AppCore>,
    app: &AppHandle,
    req: MergeRecordingsRequest,
) -> Result<MergeRecordingsResult, String> {
    let cancel_flag = Arc::new(AtomicBool::new(false));
    run_merge_recordings_internal(core, app, req, &cancel_flag, None).await
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedQuickMergeItem {
    job: QuickMergeJob,
    request: MergeRecordingsRequest,
}

#[derive(Default)]
struct QuickMergeState {
    jobs: Vec<QuickMergeJob>,
    pending_requests: HashMap<String, MergeRecordingsRequest>,
    worker_running: bool,
    shutting_down: bool,
    active_cancel_flag: Option<(String, Arc<AtomicBool>)>,
}

impl QuickMergeState {
    fn snapshot(&self) -> QuickMergeQueueSnapshot {
        let active_job = self
            .jobs
            .iter()
            .find(|j| matches!(j.status, QuickMergeStatus::Running | QuickMergeStatus::Verifying))
            .or_else(|| self.jobs.iter().find(|j| j.status == QuickMergeStatus::Queued))
            .or_else(|| self.jobs.iter().rev().find(|j| j.status == QuickMergeStatus::Paused))
            .or_else(|| self.jobs.last())
            .cloned();
        let queued_count = self
            .jobs
            .iter()
            .filter(|j| j.status == QuickMergeStatus::Queued)
            .count();
        let paused_count = self
            .jobs
            .iter()
            .filter(|j| j.status == QuickMergeStatus::Paused)
            .count();
        QuickMergeQueueSnapshot {
            active_job,
            jobs: self.jobs.clone(),
            queued_count,
            paused_count,
        }
    }

    fn trim_finished_history(&mut self) {
        let finished_count = self
            .jobs
            .iter()
            .filter(|j| {
                matches!(
                    j.status,
                    QuickMergeStatus::Done | QuickMergeStatus::Failed | QuickMergeStatus::Cancelled
                )
            })
            .count();
        if finished_count <= MAX_FINISHED_MERGE_HISTORY {
            return;
        }
        let mut to_remove = finished_count - MAX_FINISHED_MERGE_HISTORY;
        self.jobs.retain(|j| {
            if to_remove > 0
                && matches!(
                    j.status,
                    QuickMergeStatus::Done | QuickMergeStatus::Failed | QuickMergeStatus::Cancelled
                )
            {
                to_remove -= 1;
                false
            } else {
                true
            }
        });
    }

    fn persist_items(&self) -> Vec<PersistedQuickMergeItem> {
        self.jobs
            .iter()
            .filter(|j| {
                matches!(
                    j.status,
                    QuickMergeStatus::Queued
                        | QuickMergeStatus::Paused
                        | QuickMergeStatus::Running
                        | QuickMergeStatus::Verifying
                )
            })
            .filter_map(|j| {
                self.pending_requests.get(&j.job_id).map(|req| {
                    let mut saved_job = j.clone();
                    saved_job.status = QuickMergeStatus::Paused;
                    saved_job.percent = 0.0;
                    saved_job.status_text =
                        "Bị gián đoạn từ phiên trước — bấm Tiếp tục để ghép lại".to_string();
                    PersistedQuickMergeItem {
                        job: saved_job,
                        request: req.clone(),
                    }
                })
            })
            .collect()
    }
}

pub struct QuickMergeManager {
    state: Mutex<QuickMergeState>,
    persist_path: Option<PathBuf>,
}

impl Default for QuickMergeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl QuickMergeManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(QuickMergeState::default()),
            persist_path: None,
        }
    }

    pub fn new_with_persist(app_data_dir: &Path) -> Self {
        let persist_path = app_data_dir.join("quick_merge_queue.json");
        let mut state = QuickMergeState::default();
        if let Ok(raw) = std::fs::read_to_string(&persist_path) {
            if let Ok(items) = serde_json::from_str::<Vec<PersistedQuickMergeItem>>(&raw) {
                for mut item in items {
                    item.job.status = QuickMergeStatus::Paused;
                    item.job.percent = 0.0;
                    item.job.status_text =
                        "Bị gián đoạn từ phiên trước — bấm Tiếp tục để ghép lại".to_string();
                    item.job.error = None;
                    state
                        .pending_requests
                        .insert(item.job.job_id.clone(), item.request);
                    state.jobs.push(item.job);
                }
            }
        }
        Self {
            state: Mutex::new(state),
            persist_path: Some(persist_path),
        }
    }

    fn write_persisted(&self, items: &[PersistedQuickMergeItem]) {
        let Some(ref path) = self.persist_path else {
            return;
        };
        if items.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(items) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    fn emit_snapshot(app: &AppHandle, snap: &QuickMergeQueueSnapshot) {
        let _ = app.emit("quick-merge-queue-updated", snap);
        let _ = app.emit("quick-merge-updated", &snap.active_job);
    }

    pub async fn snapshot(&self) -> QuickMergeQueueSnapshot {
        self.state.lock().await.snapshot()
    }

    pub async fn status(&self) -> Option<QuickMergeJob> {
        self.state.lock().await.snapshot().active_job
    }

    pub async fn has_active_work(&self) -> bool {
        self.state.lock().await.jobs.iter().any(|j| {
            matches!(
                j.status,
                QuickMergeStatus::Running | QuickMergeStatus::Verifying | QuickMergeStatus::Queued
            )
        })
    }

    pub async fn active_source_recording_ids(&self) -> std::collections::HashSet<String> {
        let guard = self.state.lock().await;
        let mut ids = std::collections::HashSet::new();
        for job in &guard.jobs {
            if matches!(
                job.status,
                QuickMergeStatus::Running
                    | QuickMergeStatus::Verifying
                    | QuickMergeStatus::Queued
                    | QuickMergeStatus::Paused
            ) {
                if let Some(req) = guard.pending_requests.get(&job.job_id) {
                    for rid in &req.recording_ids {
                        ids.insert(rid.clone());
                    }
                }
            }
        }
        ids
    }

    pub async fn start(
        self: &Arc<Self>,
        core: Arc<AppCore>,
        app: AppHandle,
        req: MergeRecordingsRequest,
    ) -> Result<QuickMergeJob, String> {
        if req.recording_ids.len() < 2 {
            return Err("Cần chọn ít nhất 2 video để ghép.".to_string());
        }

        let mut total_duration_secs = 0u64;
        let mut total_size_bytes = 0u64;
        for rid in &req.recording_ids {
            if let Ok(Some(rec)) = core.db.get_recording(rid) {
                total_duration_secs = total_duration_secs.saturating_add(rec.duration_secs);
                total_size_bytes = total_size_bytes.saturating_add(rec.file_size_bytes);
            }
        }

        let output_label = req
            .output_title
            .as_deref()
            .map(sanitize_file_stem)
            .filter(|s| !s.is_empty())
            .map(|s| format!("{}.mp4", s))
            .unwrap_or_else(|| format!("merged_{}parts.mp4", req.recording_ids.len()));

        let job_id = Uuid::new_v4().to_string();
        let job = QuickMergeJob {
            job_id: job_id.clone(),
            status: QuickMergeStatus::Queued,
            percent: 0.0,
            status_text: "Đang chờ trong hàng đợi ghép...".to_string(),
            output_file_name: output_label,
            item_count: req.recording_ids.len(),
            total_duration_secs,
            total_size_bytes,
            faststart_mode: req.faststart_mode,
            result: None,
            error: None,
            created_at: Utc::now().to_rfc3339(),
            finished_at: None,
        };

        let (snap, persisted, should_spawn) = {
            let mut state = self.state.lock().await;
            state.pending_requests.insert(job_id.clone(), req);
            state.jobs.push(job.clone());
            state.trim_finished_history();
            let spawn = !state.worker_running;
            if spawn {
                state.worker_running = true;
            }
            (state.snapshot(), state.persist_items(), spawn)
        };
        self.write_persisted(&persisted);
        Self::emit_snapshot(&app, &snap);

        if should_spawn {
            self.spawn_worker(core, app);
        }

        Ok(job)
    }

    pub async fn resume_paused(
        self: &Arc<Self>,
        core: Arc<AppCore>,
        app: AppHandle,
    ) -> QuickMergeQueueSnapshot {
        let (snap, persisted, should_spawn) = {
            let mut state = self.state.lock().await;
            let pending_keys: std::collections::HashSet<String> =
                state.pending_requests.keys().cloned().collect();
            let mut resumed_any = false;
            for j in &mut state.jobs {
                if j.status == QuickMergeStatus::Paused && pending_keys.contains(&j.job_id) {
                    j.status = QuickMergeStatus::Queued;
                    j.percent = 0.0;
                    j.status_text = "Đang chờ tiếp tục ghép...".to_string();
                    j.error = None;
                    resumed_any = true;
                }
            }
            let spawn = resumed_any && !state.worker_running;
            if spawn {
                state.worker_running = true;
            }
            (state.snapshot(), state.persist_items(), spawn)
        };
        self.write_persisted(&persisted);
        Self::emit_snapshot(&app, &snap);
        if should_spawn {
            self.spawn_worker(core, app);
        }
        snap
    }

    fn spawn_worker(self: &Arc<Self>, core: Arc<AppCore>, app: AppHandle) {
        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                let next_opt = {
                    let mut state = mgr.state.lock().await;
                    if state.shutting_down {
                        state.worker_running = false;
                        state.active_cancel_flag = None;
                        break;
                    }
                    let idx_opt = state
                        .jobs
                        .iter()
                        .position(|j| j.status == QuickMergeStatus::Queued);
                    match idx_opt {
                        None => {
                            state.worker_running = false;
                            state.active_cancel_flag = None;
                            None
                        }
                        Some(idx) => {
                            let jid = state.jobs[idx].job_id.clone();
                            let Some(req) = state.pending_requests.get(&jid).cloned() else {
                                state.jobs[idx].status = QuickMergeStatus::Failed;
                                state.jobs[idx].error = Some("Thiếu dữ liệu yêu cầu ghép.".to_string());
                                continue;
                            };
                            let cancel_flag = Arc::new(AtomicBool::new(false));
                            state.jobs[idx].status = QuickMergeStatus::Running;
                            state.jobs[idx].status_text = "Đang kiểm tra tương thích các video...".to_string();
                            state.active_cancel_flag = Some((jid.clone(), Arc::clone(&cancel_flag)));
                            let snap = state.snapshot();
                            let persisted = state.persist_items();
                            Some((jid, req, cancel_flag, snap, persisted))
                        }
                    }
                };

                let Some((jid, req, cancel_flag, start_snap, start_persisted)) = next_opt else {
                    break;
                };
                mgr.write_persisted(&start_persisted);
                Self::emit_snapshot(&app, &start_snap);

                let outcome = run_merge_recordings_internal(
                    &core,
                    &app,
                    req,
                    &cancel_flag,
                    Some((&mgr, &jid)),
                )
                .await;

                let is_cancelled = cancel_flag.load(Ordering::SeqCst);
                let (end_snap, end_persisted) = {
                    let mut state = mgr.state.lock().await;
                    state.active_cancel_flag = None;
                    state.pending_requests.remove(&jid);
                    if let Some(j) = state.jobs.iter_mut().find(|x| x.job_id == jid) {
                        j.finished_at = Some(Utc::now().to_rfc3339());
                        match outcome {
                            _ if is_cancelled => {
                                j.status = QuickMergeStatus::Cancelled;
                                j.status_text = "Đã hủy ghép video.".to_string();
                                j.error = None;
                            }
                            Ok(res) => {
                                j.status = QuickMergeStatus::Done;
                                j.percent = 100.0;
                                j.status_text = format!("Đã ghép xong: {}", res.recording.file_name);
                                j.output_file_name = res.recording.file_name.clone();
                                j.total_duration_secs = res.recording.duration_secs;
                                j.total_size_bytes = res.recording.file_size_bytes;
                                j.result = Some(res);
                                j.error = None;
                            }
                            Err(err) => {
                                j.status = QuickMergeStatus::Failed;
                                j.status_text = "Ghép video thất bại".to_string();
                                j.error = Some(err);
                            }
                        }
                    }
                    state.trim_finished_history();
                    (state.snapshot(), state.persist_items())
                };
                mgr.write_persisted(&end_persisted);
                Self::emit_snapshot(&app, &end_snap);
            }
        });
    }

    pub async fn update_progress(
        &self,
        app: &AppHandle,
        job_id: &str,
        status: QuickMergeStatus,
        percent: f32,
        status_text: impl Into<String>,
    ) {
        let snap = {
            let mut state = self.state.lock().await;
            let mut updated = false;
            if let Some(j) = state.jobs.iter_mut().find(|x| x.job_id == job_id) {
                if matches!(j.status, QuickMergeStatus::Running | QuickMergeStatus::Verifying) {
                    j.status = status;
                    j.percent = percent.clamp(0.0, 99.0);
                    j.status_text = status_text.into();
                    updated = true;
                }
            }
            if updated {
                Some(state.snapshot())
            } else {
                None
            }
        };
        if let Some(s) = snap {
            Self::emit_snapshot(app, &s);
        }
    }

    pub async fn cancel(&self, job_id: &str, app: Option<&AppHandle>) -> Option<QuickMergeJob> {
        let (snap, persisted) = {
            let mut state = self.state.lock().await;
            let mut flag_to_trip: Option<Arc<AtomicBool>> = None;
            if let Some((ref active_id, ref flag)) = state.active_cancel_flag {
                if active_id == job_id {
                    flag_to_trip = Some(Arc::clone(flag));
                }
            }
            if let Some(flag) = flag_to_trip {
                flag.store(true, Ordering::SeqCst);
                if let Some(j) = state.jobs.iter_mut().find(|x| x.job_id == job_id) {
                    if matches!(j.status, QuickMergeStatus::Running | QuickMergeStatus::Verifying) {
                        j.status_text = "Đang hủy...".to_string();
                    }
                }
            } else if let Some(j) = state.jobs.iter_mut().find(|x| x.job_id == job_id) {
                if matches!(j.status, QuickMergeStatus::Queued | QuickMergeStatus::Paused) {
                    j.status = QuickMergeStatus::Cancelled;
                    j.status_text = "Đã hủy ghép video.".to_string();
                    j.finished_at = Some(Utc::now().to_rfc3339());
                    state.pending_requests.remove(job_id);
                }
            }
            (state.snapshot(), state.persist_items())
        };
        self.write_persisted(&persisted);
        if let Some(a) = app {
            Self::emit_snapshot(a, &snap);
        }
        snap.active_job
    }

    pub async fn clear(&self, app: Option<&AppHandle>) -> Option<QuickMergeJob> {
        let (snap, persisted) = {
            let mut state = self.state.lock().await;
            let mut removed_ids = Vec::new();
            state.jobs.retain(|j| {
                let keep = matches!(
                    j.status,
                    QuickMergeStatus::Running | QuickMergeStatus::Verifying | QuickMergeStatus::Queued
                );
                if !keep {
                    removed_ids.push(j.job_id.clone());
                }
                keep
            });
            for rid in removed_ids {
                state.pending_requests.remove(&rid);
            }
            (state.snapshot(), state.persist_items())
        };
        self.write_persisted(&persisted);
        if let Some(a) = app {
            Self::emit_snapshot(a, &snap);
        }
        snap.active_job
    }

    pub async fn cancel_all_and_wait(&self, timeout_ms: u64) {
        let (persisted, flag_opt) = {
            let mut state = self.state.lock().await;
            state.shutting_down = true;
            let persisted = state.persist_items();
            // Transition in-memory queued jobs to Paused BEFORE tripping the active flag so
            // spawn_worker never starts the next queued job during app shutdown.
            for job in &mut state.jobs {
                if job.status == QuickMergeStatus::Queued {
                    job.status = QuickMergeStatus::Paused;
                    job.status_text = "Đã tạm dừng khi thoát ứng dụng".to_string();
                }
            }
            let flag = state.active_cancel_flag.as_ref().map(|(_, f)| Arc::clone(f));
            (persisted, flag)
        };
        // Persist unfinished jobs as Paused BEFORE cancelling the active FFmpeg so they can be resumed.
        self.write_persisted(&persisted);
        if let Some(flag) = flag_opt {
            flag.store(true, Ordering::SeqCst);
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        while Instant::now() < deadline {
            let running = self.state.lock().await.worker_running;
            if !running {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // Re-write persisted items so shutdown completion didn't wipe queued/paused items.
        self.write_persisted(&persisted);
    }
}

async fn run_merge_recordings_internal(
    core: &Arc<AppCore>,
    app: &AppHandle,
    req: MergeRecordingsRequest,
    cancel_flag: &AtomicBool,
    progress_ctx: Option<(&Arc<QuickMergeManager>, &str)>,
) -> Result<MergeRecordingsResult, String> {
    if req.recording_ids.len() < 2 {
        return Err("Cần chọn ít nhất 2 video để ghép.".to_string());
    }

    let settings = core.settings.read_unpoisoned().clone();
    let ffmpeg = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg để ghép video.".to_string())?;

    let mut recs: Vec<RecordingEntry> = Vec::with_capacity(req.recording_ids.len());
    let mut paths: Vec<PathBuf> = Vec::with_capacity(req.recording_ids.len());
    let active_writes = core.active_write_paths.read_unpoisoned().clone();
    let active_exports = core.editor_export_queue.active_source_path_keys().await;
    let active_uploads = core.cloud_upload_queue.active_upload_path_keys().await;
    let mut total_input_bytes: u64 = 0;

    for rid in &req.recording_ids {
        let rec = core
            .db
            .get_recording(rid)?
            .ok_or_else(|| "Có video không còn tồn tại trong thư viện.".to_string())?;
        let p = PathBuf::from(&rec.file_path);
        if !p.is_file() {
            return Err(format!("Không tìm thấy file: {}", rec.file_name));
        }
        let key = crate::library_sync::normalize_path_key(&p);
        if active_writes.contains(&key)
            || active_exports.contains(&key)
            || active_uploads.contains(&key)
        {
            return Err(format!(
                "Video '{}' đang được ghi, đang xuất hoặc đang tải lên Drive, chưa thể ghép.",
                rec.file_name
            ));
        }
        total_input_bytes = total_input_bytes.saturating_add(
            tokio::fs::metadata(&p).await.map(|m| m.len()).unwrap_or(rec.file_size_bytes),
        );
        paths.push(p);
        recs.push(rec);
    }

    // Probe all inputs and verify codec/dimension/fps/audio compatibility before running -c copy concat.
    let mut probed_inputs = Vec::with_capacity(paths.len());
    let mut expected_total_dur_secs = 0.0f64;
    for (idx, p) in paths.iter().enumerate() {
        if cancel_flag.load(Ordering::SeqCst) {
            return Err("Đã hủy ghép video.".to_string());
        }
        if let Some((mgr, jid)) = progress_ctx {
            mgr.update_progress(
                app,
                jid,
                QuickMergeStatus::Running,
                ((idx as f32 / paths.len() as f32) * 5.0).clamp(0.0, 5.0),
                format!("Đang kiểm tra video {}/{}...", idx + 1, paths.len()),
            )
            .await;
        }
        let info = crate::editor::probe_media_file(&ffmpeg, p)
            .await
            .map_err(|e| format!("Không đọc được thông tin video '{}': {}", recs[idx].file_name, e))?;
        expected_total_dur_secs += info.duration_secs.max(recs[idx].duration_secs as f64);
        probed_inputs.push(info);
    }
    let ref_info = &probed_inputs[0];
    for (idx, cur) in probed_inputs.iter().enumerate().skip(1) {
        if let Some(reason) = check_lossless_merge_compatibility(ref_info, cur) {
            return Err(format!(
                "Không thể ghép nhanh không nén (Lossless) vì '{}' {} so với '{}'. Vui lòng mở các clip trong Trình chỉnh sửa (Video Editor) để ghép chuẩn hóa A/V.",
                recs[idx].file_name, reason, recs[0].file_name
            ));
        }
    }

    let first = &recs[0];
    let out_dir = PathBuf::from(&first.file_path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from(&settings.save_dir));
    tokio::fs::create_dir_all(&out_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục xuất: {}", e))?;

    // Ensure sufficient free disk space before creating merged MP4
    let required_bytes = total_input_bytes.saturating_add(256 * 1024 * 1024);
    let (free_bytes, total_bytes) =
        crate::tools::query_disk_space_async(&out_dir.to_string_lossy()).await;
    if total_bytes > 0 && free_bytes < required_bytes {
        return Err(format!(
            "Ổ đĩa không đủ dung lượng trống để ghép video (cần ~{:.1} GB, còn {:.1} GB).",
            required_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            free_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        ));
    }

    let base_stem = req
        .output_title
        .as_deref()
        .map(sanitize_file_stem)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let p_stem = Path::new(&first.file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("merged");
            format!("{}_merged_{}parts", sanitize_file_stem(p_stem), recs.len())
        });
    let mut file_name = format!("{}.mp4", base_stem);
    let mut out_path = out_dir.join(&file_name);
    if out_path.exists() {
        file_name = format!(
            "{}_{}.mp4",
            base_stem,
            chrono::Local::now().format("%H%M%S")
        );
        out_path = out_dir.join(&file_name);
    }
    let tmp_out = out_dir.join(format!("{}.{}.tmp.mp4", base_stem, &Uuid::new_v4().to_string()[..8]));
    let mut guard_paths: Vec<&Path> = paths.iter().map(|p| p.as_path()).collect();
    guard_paths.push(out_path.as_path());
    guard_paths.push(tmp_out.as_path());
    let _write_guard = crate::library_sync::ActiveWriteGuard::new(
        Arc::clone(&core.active_write_paths),
        &guard_paths,
    );

    let list_path = std::env::temp_dir().join(format!("sv_merge_{}.txt", Uuid::new_v4()));

    let concat_body = build_concat_list_content(&paths);
    tokio::fs::write(&list_path, concat_body.as_bytes())
        .await
        .map_err(|e| format!("Không tạo được danh sách concat: {}", e))?;

    let mut args = vec![
        "-y".to_string(),
        "-nostdin".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-progress".to_string(),
        "pipe:1".to_string(),
        "-nostats".to_string(),
        "-f".to_string(),
        "concat".to_string(),
        "-safe".to_string(),
        "0".to_string(),
        "-i".to_string(),
        list_path.to_string_lossy().to_string(),
        "-map".to_string(),
        "0:v:0".to_string(),
        "-map".to_string(),
        "0:a:0?".to_string(),
        "-c".to_string(),
        "copy".to_string(),
        "-avoid_negative_ts".to_string(),
        "make_zero".to_string(),
        "-max_muxing_queue_size".to_string(),
        "4096".to_string(),
    ];
    // MKV stores raw AAC (not ADTS); only apply aac_adtstoasc when ALL inputs are .ts/.flv.
    let all_ts_or_flv = !paths.is_empty()
        && paths.iter().all(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ts" | "flv"))
        });
    if all_ts_or_flv
        && ref_info.has_audio
        && ref_info
            .acodec
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case("aac"))
    {
        args.extend(["-bsf:a".to_string(), "aac_adtstoasc".to_string()]);
    }
    if ref_info
        .vcodec
        .as_deref()
        .is_some_and(|c| matches!(c.to_ascii_lowercase().as_str(), "hevc" | "h265"))
    {
        args.extend(["-tag:v".to_string(), "hvc1".to_string()]);
    }
    let use_faststart = should_use_faststart_for_merge_mode(total_input_bytes, req.faststart_mode);
    if use_faststart {
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }
    args.push(tmp_out.to_string_lossy().to_string());

    if let Some((mgr, jid)) = progress_ctx {
        mgr.update_progress(
            app,
            jid,
            QuickMergeStatus::Running,
            5.0,
            if use_faststart {
                "Đang ghép video (Lossless)..."
            } else {
                "Đang ghép video dài >2GB (chế độ 1-pass tối ưu HDD)..."
            },
        )
        .await;
    }

    let mut cmd = hidden_cmd(&ffmpeg);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Lỗi chạy FFmpeg ghép video: {}", e))?;
    crate::tools::assign_child_to_app_job(&child);

    let stderr_handle = child.stderr.take().map(|err| {
        tokio::spawn(async move {
            let mut lines = Vec::new();
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if lines.len() >= 25 {
                    lines.remove(0);
                }
                lines.push(line);
            }
            lines.join("\n")
        })
    });

    let last_progress_at = Arc::new(Mutex::new(Instant::now()));
    let progress_handle = child.stdout.take().map(|stdout| {
        let mgr_opt = progress_ctx.map(|(m, j)| (Arc::clone(m), j.to_string()));
        let app_c = app.clone();
        let lpa = Arc::clone(&last_progress_at);
        let expected_dur = expected_total_dur_secs.max(1.0);
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            let mut last_emit = Instant::now() - Duration::from_secs(2);
            while let Ok(Some(line)) = reader.next_line().await {
                *lpa.lock().await = Instant::now();
                if let Some(out_secs) = parse_ffmpeg_out_time_us(&line) {
                    if let Some((ref mgr, ref jid)) = mgr_opt {
                        if last_emit.elapsed() >= Duration::from_millis(500) {
                            last_emit = Instant::now();
                            let pct = ((out_secs / expected_dur) * 90.0 + 5.0).clamp(5.0, 95.0) as f32;
                            mgr.update_progress(
                                &app_c,
                                jid,
                                QuickMergeStatus::Running,
                                pct,
                                format!("Đang ghép video... ({}%)", pct.round()),
                            )
                            .await;
                        }
                    }
                }
            }
        })
    });

    let mut last_file_size: u64 = 0;
    let mut last_size_check_at = Instant::now();
    let status = loop {
        if cancel_flag.load(Ordering::SeqCst) {
            crate::tools::kill_process_tree(&mut child).await;
            if let Some(h) = progress_handle {
                let _ = h.await;
            }
            if let Some(h) = stderr_handle {
                let _ = h.await;
            }
            let _ = tokio::fs::remove_file(&list_path).await;
            let _ = tokio::fs::remove_file(&tmp_out).await;
            return Err("Đã hủy ghép video.".to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if last_size_check_at.elapsed() >= Duration::from_secs(5) {
                    last_size_check_at = Instant::now();
                    if let Ok(meta) = tokio::fs::metadata(&tmp_out).await {
                        if meta.len() > last_file_size {
                            last_file_size = meta.len();
                            *last_progress_at.lock().await = Instant::now();
                        }
                    }
                }
                if last_progress_at.lock().await.elapsed()
                    >= Duration::from_secs(MERGE_STALL_TIMEOUT_SECS)
                {
                    crate::tools::kill_process_tree(&mut child).await;
                    if let Some(h) = progress_handle {
                        let _ = h.await;
                    }
                    if let Some(h) = stderr_handle {
                        let _ = h.await;
                    }
                    let _ = tokio::fs::remove_file(&list_path).await;
                    let _ = tokio::fs::remove_file(&tmp_out).await;
                    return Err(
                        "FFmpeg ghép video bị đứng quá 5 phút không ghi thêm dữ liệu.".to_string(),
                    );
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(&list_path).await;
                let _ = tokio::fs::remove_file(&tmp_out).await;
                return Err(format!("Lỗi chờ FFmpeg ghép video: {}", e));
            }
        }
    };

    if let Some(h) = progress_handle {
        let _ = h.await;
    }
    let stderr_msg = match stderr_handle {
        Some(h) => h.await.unwrap_or_default(),
        None => String::new(),
    };
    let _ = tokio::fs::remove_file(&list_path).await;
    if !status.success() {
        let _ = tokio::fs::remove_file(&tmp_out).await;
        return Err(format!(
            "Ghép nhanh thất bại (có thể các video khác codec/độ phân giải): {}",
            stderr_msg.lines().last().unwrap_or("Lỗi FFmpeg")
        ));
    }

    if let Some((mgr, jid)) = progress_ctx {
        mgr.update_progress(
            app,
            jid,
            QuickMergeStatus::Verifying,
            97.0,
            "Đang xác minh file ghép...",
        )
        .await;
    }

    // Verify merged output integrity before replacing/deleting sources
    let probed_out = crate::editor::probe_media_file(&ffmpeg, &tmp_out)
        .await
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp_out);
            format!("File ghép không hợp lệ khi xác minh: {}", e)
        })?;
    if probed_out.width == 0 || probed_out.height == 0 || probed_out.duration_secs <= 0.1 {
        let _ = tokio::fs::remove_file(&tmp_out).await;
        return Err("File ghép tạo ra không có hình ảnh hoặc thời lượng hợp lệ.".to_string());
    }

    if let Err(e) = crate::recorder::rename_with_windows_retry(&tmp_out, &out_path).await {
        let _ = tokio::fs::remove_file(&tmp_out).await;
        return Err(format!("Không lưu được file sau khi ghép: {}", e));
    }

    let file_size_bytes = probed_out.file_size_bytes;
    let total_dur: u64 = probed_out.duration_secs.round().max(1.0) as u64;
    let now_str = Utc::now().to_rfc3339();
    let entry = RecordingEntry {
        id: Uuid::new_v4().to_string(),
        channel_id: first.channel_id.clone(),
        channel_name: first.channel_name.clone(),
        platform: first.platform,
        streamer_slug: first.streamer_slug.clone(),
        file_path: out_path.to_string_lossy().to_string(),
        file_name,
        part_number: 1,
        duration_secs: total_dur,
        file_size_bytes,
        resolution: (probed_out.height > 0)
            .then(|| format!("{}p", probed_out.height))
            .or_else(|| first.resolution.clone()),
        started_at: first.started_at.clone(),
        ended_at: now_str,
        is_edited: true,
        is_external: false,
        is_pinned: false,
        stream_title: first.stream_title.clone(),
        peak_viewers: recs.iter().filter_map(|r| r.peak_viewers).max(),
        cloud_synced_at: None,
        cloud_remote_path: None,
    };

    core.db.insert_recording(&entry)?;

    // Spawn thumbnail
    {
        let app_data_dir = core.app_data_dir.clone();
        let ffmpeg_clone = ffmpeg.clone();
        let sem = Arc::clone(&core.thumb_semaphore);
        let locks = Arc::clone(&core.thumb_locks);
        let rid = entry.id.clone();
        let vp = out_path.clone();
        let dur = entry.duration_secs;
        tokio::spawn(async move {
            let _ = crate::preview_server::ensure_recording_thumbnail(
                &app_data_dir,
                &ffmpeg_clone,
                &sem,
                &locks,
                &rid,
                &vp,
                dur,
            )
            .await;
        });
    }

    let mut deleted_source_count = 0usize;
    if req.delete_sources_after_merge {
        let now_exports = core.editor_export_queue.active_source_path_keys().await;
        let now_uploads = core.cloud_upload_queue.active_upload_path_keys().await;
        for src_rec in &recs {
            if src_rec.is_pinned {
                continue;
            }
            let src_path = Path::new(&src_rec.file_path);
            let src_key = crate::library_sync::normalize_path_key(src_path);
            if now_exports.contains(&src_key) || now_uploads.contains(&src_key) {
                continue;
            }
            let proxy_candidates = crate::editor::collect_proxy_candidates_in_roots(
                &settings.all_temp_roots(),
                src_path,
            )
            .await;
            if tokio::fs::remove_file(src_path).await.is_ok() {
                let thumb = crate::preview_server::recording_thumbnail_path(
                    &core.app_data_dir,
                    &src_rec.id,
                );
                let _ = tokio::fs::remove_file(&thumb).await;
                crate::editor::remove_proxy_candidates(proxy_candidates).await;
                let _ = core.db.delete_recording(&src_rec.id);
                deleted_source_count += 1;
            }
        }
    }

    drop(_write_guard);

    core.emit_recordings(app);
    crate::cloud_sync::maybe_trigger_post_recording_pipeline(
        Arc::clone(core),
        app.clone(),
        entry.clone(),
    );

    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::Library,
        "vod_merge",
        format!(
            "Đã ghép nhanh {} phần thành {}",
            recs.len(),
            entry.file_name
        ),
    ));

    Ok(MergeRecordingsResult {
        recording: entry,
        deleted_source_count,
    })
}

pub struct VodDownloadQueue {
    jobs: Mutex<Vec<VodDownloadJob>>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    semaphore: Arc<Semaphore>,
}

impl VodDownloadQueue {
    pub fn new() -> Self {
        Self {
            jobs: Mutex::new(Vec::new()),
            cancels: Mutex::new(HashMap::new()),
            semaphore: Arc::new(Semaphore::new(2)),
        }
    }

    pub async fn list(&self) -> Vec<VodDownloadJob> {
        self.jobs.lock().await.clone()
    }

    pub async fn has_active_work(&self) -> bool {
        let jobs = self.jobs.lock().await;
        jobs.iter().any(|j| {
            matches!(
                j.status,
                VodDownloadStatus::Queued
                    | VodDownloadStatus::Downloading
                    | VodDownloadStatus::Processing
            )
        })
    }

    pub async fn cancel(&self, job_id: &str, app: Option<&AppHandle>) -> Vec<VodDownloadJob> {
        if let Some(flag) = self.cancels.lock().await.get(job_id) {
            flag.store(true, Ordering::SeqCst);
        }
        let snap = {
            let mut jobs = self.jobs.lock().await;
            if let Some(j) = jobs.iter_mut().find(|j| j.job_id == job_id) {
                if matches!(
                    j.status,
                    VodDownloadStatus::Queued
                        | VodDownloadStatus::Downloading
                        | VodDownloadStatus::Processing
                ) {
                    j.status = VodDownloadStatus::Cancelled;
                }
            }
            jobs.clone()
        };
        if let Some(a) = app {
            let _ = a.emit("vod-download-queue-updated", &snap);
        }
        snap
    }

    pub async fn cancel_all_and_wait(&self, timeout_ms: u64) {
        {
            let cancels = self.cancels.lock().await;
            for flag in cancels.values() {
                flag.store(true, Ordering::SeqCst);
            }
        }
        let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
        while std::time::Instant::now() < deadline {
            if self.cancels.lock().await.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub async fn clear_finished(&self, app: Option<&AppHandle>) -> Vec<VodDownloadJob> {
        let snap = {
            let mut jobs = self.jobs.lock().await;
            jobs.retain(|j| {
                matches!(
                    j.status,
                    VodDownloadStatus::Queued
                        | VodDownloadStatus::Downloading
                        | VodDownloadStatus::Processing
                )
            });
            jobs.clone()
        };
        if let Some(a) = app {
            let _ = a.emit("vod-download-queue-updated", &snap);
        }
        snap
    }

    async fn emit_snapshot(&self, app: &AppHandle) {
        let snap = self.jobs.lock().await.clone();
        let _ = app.emit("vod-download-queue-updated", &snap);
    }

    async fn mutate_job<F: FnOnce(&mut VodDownloadJob)>(
        &self,
        job_id: &str,
        app: &AppHandle,
        f: F,
    ) {
        {
            let mut jobs = self.jobs.lock().await;
            if let Some(j) = jobs.iter_mut().find(|j| j.job_id == job_id) {
                f(j);
            }
            const MAX_VOD_FINISHED: usize = 60;
            if jobs.len() > MAX_VOD_FINISHED {
                let mut kept = Vec::with_capacity(jobs.len());
                let mut finished_seen = 0usize;
                for job in jobs.iter().rev() {
                    let is_active = matches!(
                        job.status,
                        VodDownloadStatus::Queued
                            | VodDownloadStatus::Downloading
                            | VodDownloadStatus::Processing
                    );
                    if is_active || finished_seen < MAX_VOD_FINISHED {
                        if !is_active {
                            finished_seen += 1;
                        }
                        kept.push(job.clone());
                    }
                }
                kept.reverse();
                *jobs = kept;
            }
        }
        self.emit_snapshot(app).await;
    }

    pub async fn enqueue_batch(
        self: &Arc<Self>,
        core: Arc<AppCore>,
        app: AppHandle,
        urls: Vec<String>,
        resolution_cap: ResolutionCap,
    ) -> Result<Vec<VodDownloadJob>, String> {
        // Validate ALL URLs before mutating state or spawning any downloads.
        let mut valid_urls: Vec<String> = Vec::new();
        for raw_url in urls {
            let trimmed = raw_url.trim();
            if trimmed.is_empty() {
                continue;
            }
            validate_stream_url_arg(trimmed)?;
            valid_urls.push(trimmed.to_string());
        }
        if valid_urls.is_empty() {
            return Err("Chưa nhập URL video nào hợp lệ.".to_string());
        }

        let mut created = Vec::with_capacity(valid_urls.len());
        for trimmed in valid_urls {
            let job_id = Uuid::new_v4().to_string();
            let cancel_flag = Arc::new(AtomicBool::new(false));
            let job = VodDownloadJob {
                job_id: job_id.clone(),
                url: trimmed.clone(),
                title: trimmed.clone(),
                resolution_cap,
                status: VodDownloadStatus::Queued,
                percent: 0.0,
                speed_text: None,
                output_path: None,
                recording_id: None,
                error: None,
                created_at: Utc::now().to_rfc3339(),
            };
            self.jobs.lock().await.insert(0, job.clone());
            self.cancels
                .lock()
                .await
                .insert(job_id.clone(), Arc::clone(&cancel_flag));
            created.push(job);

            let q = Arc::clone(self);
            let core_c = Arc::clone(&core);
            let app_c = app.clone();
            let url_owned = trimmed;
            tokio::spawn(async move {
                let _permit = q.semaphore.acquire().await.ok();
                if cancel_flag.load(Ordering::SeqCst) {
                    q.cancels.lock().await.remove(&job_id);
                    return;
                }
                q.mutate_job(&job_id, &app_c, |j| {
                    j.status = VodDownloadStatus::Downloading;
                })
                .await;

                let res =
                    run_single_vod_download(&q, &core_c, &app_c, &job_id, &url_owned, resolution_cap, &cancel_flag)
                        .await;
                q.cancels.lock().await.remove(&job_id);
                match res {
                    Ok(rec) => {
                        q.mutate_job(&job_id, &app_c, |j| {
                            j.status = VodDownloadStatus::Done;
                            j.percent = 100.0;
                            j.title = rec.file_name.clone();
                            j.output_path = Some(rec.file_path.clone());
                            j.recording_id = Some(rec.id.clone());
                        })
                        .await;
                        core_c.emit_recordings(&app_c);
                        crate::cloud_sync::maybe_trigger_post_recording_pipeline(
                            core_c,
                            app_c,
                            rec,
                        );
                    }
                    Err(err_msg) => {
                        let is_cancel = cancel_flag.load(Ordering::SeqCst);
                        q.mutate_job(&job_id, &app_c, |j| {
                            j.status = if is_cancel {
                                VodDownloadStatus::Cancelled
                            } else {
                                VodDownloadStatus::Failed
                            };
                            j.error = if is_cancel { None } else { Some(err_msg) };
                        })
                        .await;
                    }
                }
            });
        }
        self.emit_snapshot(&app).await;
        Ok(created)
    }
}

async fn run_single_vod_download(
    queue: &Arc<VodDownloadQueue>,
    core: &Arc<AppCore>,
    app: &AppHandle,
    job_id: &str,
    url: &str,
    resolution_cap: ResolutionCap,
    cancel_flag: &AtomicBool,
) -> Result<RecordingEntry, String> {
    let settings = core.settings.read_unpoisoned().clone();
    let ytdlp = resolve_ytdlp_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy yt-dlp để tải video lẻ.".to_string())?;
    let ffmpeg_opt = resolve_ffmpeg_path(&settings, &core.app_data_dir);
    let downloads_dir = PathBuf::from(&settings.save_dir).join("Downloads");
    tokio::fs::create_dir_all(&downloads_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục Downloads: {}", e))?;

    let fmt_expr = match resolution_cap {
        ResolutionCap::Best => "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b",
        ResolutionCap::P1080 => {
            "bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[height<=1080][ext=mp4]/bv*[height<=1080]+ba/b[height<=1080]/b"
        }
        ResolutionCap::P720 => {
            "bv*[height<=720][ext=mp4]+ba[ext=m4a]/b[height<=720][ext=mp4]/bv*[height<=720]+ba/b[height<=720]/b"
        }
        ResolutionCap::P480 => {
            "bv*[height<=480][ext=mp4]+ba[ext=m4a]/b[height<=480][ext=mp4]/bv*[height<=480]+ba/b[height<=480]/b"
        }
        ResolutionCap::P360 => {
            "bv*[height<=360][ext=mp4]+ba[ext=m4a]/b[height<=360][ext=mp4]/bv*[height<=360]+ba/b[height<=360]/b"
        }
    };

    let output_tpl = downloads_dir.join("%(title).100s [%(id)s].%(ext)s");
    let mut args = vec![
        "--no-playlist".to_string(),
        "--newline".to_string(),
        "--progress".to_string(),
        "--merge-output-format".to_string(),
        "mp4".to_string(),
        "-f".to_string(),
        fmt_expr.to_string(),
        "-o".to_string(),
        output_tpl.to_string_lossy().to_string(),
        "--print".to_string(),
        "after_move:filepath".to_string(),
    ];
    if let Some(ref ff) = ffmpeg_opt {
        args.push("--ffmpeg-location".to_string());
        args.push(ff.to_string_lossy().to_string());
    }
    let platform = crate::platform::parse_channel_url(url)
        .map(|p| p.platform)
        .unwrap_or(Platform::Generic);
    let inapp_cookie_path =
        crate::auth_sessions::auth_cookie_file_path(&core.app_data_dir, platform);
    let _ = crate::auth_sessions::repair_netscape_cookie_file_if_needed(&inapp_cookie_path);
    let cookie_candidates =
        crate::auth_sessions::build_cookie_candidates(&settings, &core.app_data_dir, platform);
    let mut _vod_cookie_guard: Option<crate::auth_sessions::TempCookieFileGuard> = None;
    if let Some(cand) = cookie_candidates.first() {
        if let Some(ref cpath) = cand.cookies_path {
            let trimmed = cpath.trim();
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                if let Some(guard) =
                    crate::auth_sessions::clone_cookie_file_for_subprocess(Path::new(trimmed))
                {
                    args.push("--cookies".to_string());
                    args.push(guard.path.to_string_lossy().to_string());
                    _vod_cookie_guard = Some(guard);
                } else {
                    args.push("--cookies".to_string());
                    args.push(trimmed.to_string());
                }
            }
        } else if let Some(ref browser) = cand.cookies_from_browser {
            let b = browser.trim().to_ascii_lowercase();
            if matches!(
                b.as_str(),
                "chrome" | "edge" | "firefox" | "brave" | "opera" | "vivaldi" | "chromium" | "safari"
            ) {
                args.push("--cookies-from-browser".to_string());
                args.push(b);
            }
        }
    }
    if let Some(proxy) = resolve_effective_proxy(&settings, platform) {
        args.push("--proxy".to_string());
        args.push(proxy);
    }
    if settings.force_ipv4 {
        args.push("-4".to_string());
    }
    args.extend(crate::resolver::build_ytdlp_js_runtime_args(platform, url));
    args.push("--".to_string());
    args.push(url.to_string());

    let mut child = hidden_cmd(&ytdlp)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Không chạy được yt-dlp: {}", e))?;
    crate::tools::assign_child_to_app_job(&child);

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let final_path_holder = Arc::new(Mutex::new(None::<String>));
    let stderr_tail = Arc::new(Mutex::new(String::new()));
    let last_activity_at = Arc::new(std::sync::atomic::AtomicU64::new(
        Utc::now().timestamp().max(0) as u64,
    ));

    let out_task = stdout.map(|so| {
        let q = Arc::clone(queue);
        let a = app.clone();
        let jid = job_id.to_string();
        let fp = Arc::clone(&final_path_holder);
        let act = Arc::clone(&last_activity_at);
        tokio::spawn(async move {
            let mut lines = BufReader::new(so).lines();
            let mut last_emit = Instant::now() - Duration::from_secs(1);
            while let Ok(Some(line)) = lines.next_line().await {
                act.store(Utc::now().timestamp().max(0) as u64, Ordering::Relaxed);
                if let Some((pct, spd)) = parse_ytdlp_progress_line(&line) {
                    let is_processing = pct >= 99.9;
                    if is_processing || last_emit.elapsed() >= Duration::from_millis(350) {
                        last_emit = Instant::now();
                        q.mutate_job(&jid, &a, |j| {
                            if matches!(
                                j.status,
                                VodDownloadStatus::Done
                                    | VodDownloadStatus::Failed
                                    | VodDownloadStatus::Cancelled
                            ) {
                                return;
                            }
                            j.percent = pct;
                            j.speed_text = spd;
                            if is_processing {
                                j.status = VodDownloadStatus::Processing;
                            }
                        })
                        .await;
                    }
                } else {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                        *fp.lock().await = Some(trimmed.to_string());
                    }
                }
            }
        })
    });

    let err_task = stderr.map(|se| {
        let t = Arc::clone(&stderr_tail);
        let act = Arc::clone(&last_activity_at);
        tokio::spawn(async move {
            let mut lines = BufReader::new(se).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                act.store(Utc::now().timestamp().max(0) as u64, Ordering::Relaxed);
                if !line.trim().is_empty() {
                    let mut guard = t.lock().await;
                    if guard.len() > 1500 {
                        guard.clear();
                    }
                    guard.push_str(&line);
                    guard.push('\n');
                }
            }
        })
    });

    const VOD_STALL_TIMEOUT_SECS: u64 = 300;
    let status = loop {
        if cancel_flag.load(Ordering::SeqCst) {
            crate::tools::kill_process_tree(&mut child).await;
            if let Some(t) = out_task {
                let _ = t.await;
            }
            if let Some(t) = err_task {
                let _ = t.await;
            }
            return Err("Đã hủy tải video.".to_string());
        }
        let now_secs = Utc::now().timestamp().max(0) as u64;
        if now_secs.saturating_sub(last_activity_at.load(Ordering::Relaxed)) > VOD_STALL_TIMEOUT_SECS {
            crate::tools::kill_process_tree(&mut child).await;
            if let Some(t) = out_task {
                let _ = t.await;
            }
            if let Some(t) = err_task {
                let _ = t.await;
            }
            return Err("Quá thời gian tải video (yt-dlp không phản hồi quá 5 phút).".to_string());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => tokio::time::sleep(Duration::from_millis(250)).await,
            Err(e) => {
                crate::tools::kill_process_tree(&mut child).await;
                if let Some(t) = out_task {
                    let _ = t.await;
                }
                if let Some(t) = err_task {
                    let _ = t.await;
                }
                return Err(format!("Lỗi tiến trình yt-dlp: {}", e));
            }
        }
    };

    if let Some(t) = out_task {
        let _ = t.await;
    }
    if let Some(t) = err_task {
        let _ = t.await;
    }

    if !status.success() {
        let err = stderr_tail.lock().await.trim().to_string();
        return Err(if err.is_empty() {
            "Tải video lẻ thất bại.".to_string()
        } else {
            crate::activity_log::redact_secrets(&err)
        });
    }

    let path_str = final_path_holder
        .lock()
        .await
        .clone()
        .ok_or_else(|| "Không xác định được đường dẫn file đã tải.".to_string())?;
    let path = PathBuf::from(&path_str);
    let _write_guard = crate::library_sync::ActiveWriteGuard::new(
        Arc::clone(&core.active_write_paths),
        &[path.as_path()],
    );
    let file_size_bytes = tokio::fs::metadata(&path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    let probed_vod = if let Some(ref ff) = ffmpeg_opt {
        crate::editor::probe_media_file(ff, &path).await.ok()
    } else {
        None
    };
    let duration_secs = probed_vod
        .as_ref()
        .map(|p| p.duration_secs.round().max(1.0) as u64)
        .unwrap_or(1);
    let actual_res = probed_vod
        .as_ref()
        .filter(|p| p.height > 0)
        .map(|p| format!("{}p", p.height))
        .or_else(|| match resolution_cap {
            ResolutionCap::Best => None,
            ResolutionCap::P1080 => Some("1080p".into()),
            ResolutionCap::P720 => Some("720p".into()),
            ResolutionCap::P480 => Some("480p".into()),
            ResolutionCap::P360 => Some("360p".into()),
        });
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("vod.mp4")
        .to_string();
    let now_str = Utc::now().to_rfc3339();
    let entry = RecordingEntry {
        id: Uuid::new_v4().to_string(),
        channel_id: "vod_download".to_string(),
        channel_name: "Tải lẻ (VOD)".to_string(),
        platform,
        streamer_slug: "vod".to_string(),
        file_path: path_str,
        file_name: file_name.clone(),
        part_number: 1,
        duration_secs,
        file_size_bytes,
        resolution: actual_res,
        started_at: now_str.clone(),
        ended_at: now_str,
        is_edited: false,
        is_external: false,
        is_pinned: false,
        stream_title: Some(file_name),
        peak_viewers: None,
        cloud_synced_at: None,
        cloud_remote_path: None,
    };

    core.db.insert_recording(&entry)?;
    if let Some(ff) = ffmpeg_opt {
        let app_data_dir = core.app_data_dir.clone();
        let sem = Arc::clone(&core.thumb_semaphore);
        let locks = Arc::clone(&core.thumb_locks);
        let rid = entry.id.clone();
        let vp = path.clone();
        let dur = entry.duration_secs;
        tokio::spawn(async move {
            let _ = crate::preview_server::ensure_recording_thumbnail(
                &app_data_dir,
                &ff,
                &sem,
                &locks,
                &rid,
                &vp,
                dur,
            )
            .await;
        });
    }

    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concat_list_escapes_windows_paths_and_quotes() {
        let paths = vec![
            PathBuf::from(r"D:\Videos\Streamer's Clip\part1.mp4"),
            PathBuf::from(r"D:\Videos\part2.mp4"),
        ];
        let body = build_concat_list_content(&paths);
        assert!(body.contains("file 'D:/Videos/Streamer'\\''s Clip/part1.mp4'"));
        assert!(body.contains("file 'D:/Videos/part2.mp4'"));
    }

    #[test]
    fn parses_ytdlp_progress_lines() {
        assert_eq!(
            parse_ytdlp_progress_line("[download]  42.3% of  150.00MiB at    5.23MiB/s ETA 00:16"),
            Some((42.3, Some("5.23MiB/s".to_string())))
        );
        assert_eq!(parse_ytdlp_progress_line("[Merger] Merging formats"), None);
    }

    fn sample_probed(fps: f64, r_fps: Option<f64>, time_base: Option<&str>) -> crate::editor::ProbedMedia {
        crate::editor::ProbedMedia {
            duration_secs: 60.0,
            start_time_secs: 0.0,
            width: 720,
            height: 1280,
            display_width: 720,
            display_height: 1280,
            fps,
            r_fps,
            time_base: time_base.map(str::to_string),
            profile: Some("High".to_string()),
            level: Some(31),
            color_primaries: None,
            color_transfer: None,
            color_space: None,
            sar: Some("1:1".to_string()),
            rotation: 0,
            has_audio: true,
            vcodec: Some("h264".to_string()),
            acodec: Some("aac".to_string()),
            audio_sample_rate: Some(48000),
            audio_channels: Some(2),
            pix_fmt: Some("yuvj420p".to_string()),
            file_size_bytes: 1024,
            used_fallback_defaults: false,
        }
    }

    #[test]
    fn lossless_merge_compatibility_handles_vfr_avg_fps_drift() {
        // Same 30fps TikTok stream with VFR avg_frame_rate drift (30.83 vs 30.00)
        let p1 = sample_probed(30.83, Some(30.0), Some("1/90000"));
        let p2 = sample_probed(30.0, Some(30.0), Some("1/90000"));
        assert_eq!(check_lossless_merge_compatibility(&p1, &p2), None);

        // Same 60fps stream with reconnect stall drift (40.62 vs 60.00)
        let s1 = sample_probed(40.62, Some(60.0), Some("1/90000"));
        let s2 = sample_probed(60.0, Some(60.0), Some("1/90000"));
        assert_eq!(check_lossless_merge_compatibility(&s1, &s2), None);

        // Genuine FPS mismatch (30 vs 60)
        let m1 = sample_probed(30.0, Some(30.0), Some("1/90000"));
        let m2 = sample_probed(60.0, Some(60.0), Some("1/90000"));
        assert_eq!(
            check_lossless_merge_compatibility(&m1, &m2),
            Some("khác tốc độ khung hình (FPS)")
        );

        // Fallback when r_fps is None and time_base matches
        let f1 = sample_probed(30.83, None, Some("1/90000"));
        let f2 = sample_probed(30.0, None, Some("1/90000"));
        assert_eq!(check_lossless_merge_compatibility(&f1, &f2), None);

        let f3 = sample_probed(60.0, None, Some("1/90000"));
        assert_eq!(
            check_lossless_merge_compatibility(&f2, &f3),
            Some("khác tốc độ khung hình (FPS)")
        );
    }

    #[test]
    fn faststart_disabled_above_2gb_and_ffmpeg_progress_parses() {
        assert!(should_use_faststart_for_merge(500 * 1024 * 1024));
        assert!(should_use_faststart_for_merge(2 * 1024 * 1024 * 1024));
        assert!(!should_use_faststart_for_merge(2 * 1024 * 1024 * 1024 + 1));
        assert!(should_use_faststart_for_merge_mode(
            5 * 1024 * 1024 * 1024,
            QuickMergeFaststartMode::Always
        ));
        assert!(!should_use_faststart_for_merge_mode(
            100 * 1024 * 1024,
            QuickMergeFaststartMode::Never
        ));

        assert_eq!(parse_ffmpeg_out_time_us("out_time_us=12500000"), Some(12.5));
        assert_eq!(parse_ffmpeg_out_time_us("out_time_ms=3000000"), Some(3.0));
        assert_eq!(parse_ffmpeg_out_time_us("out_time_us=-1"), None);
        assert_eq!(parse_ffmpeg_out_time_us("progress=continue"), None);
    }

    #[tokio::test]
    async fn quick_merge_manager_persists_and_restores_as_paused() {
        let dir = std::env::temp_dir().join(format!("sv_qm_persist_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mgr = QuickMergeManager::new_with_persist(&dir);
        let sample_item = PersistedQuickMergeItem {
            job: QuickMergeJob {
                job_id: "job-1".to_string(),
                status: QuickMergeStatus::Queued,
                percent: 0.0,
                status_text: "Đang chờ...".to_string(),
                output_file_name: "out.mp4".to_string(),
                item_count: 2,
                total_duration_secs: 3600,
                total_size_bytes: 1_000_000,
                faststart_mode: QuickMergeFaststartMode::Auto,
                result: None,
                error: None,
                created_at: Utc::now().to_rfc3339(),
                finished_at: None,
            },
            request: MergeRecordingsRequest {
                recording_ids: vec!["r1".to_string(), "r2".to_string()],
                output_title: Some("out".to_string()),
                delete_sources_after_merge: false,
                faststart_mode: QuickMergeFaststartMode::Auto,
            },
        };
        mgr.write_persisted(&[sample_item]);

        let reloaded = QuickMergeManager::new_with_persist(&dir);
        let snap = reloaded.snapshot().await;
        assert_eq!(snap.paused_count, 1);
        assert_eq!(snap.queued_count, 0);
        assert_eq!(snap.jobs[0].status, QuickMergeStatus::Paused);

        // Cancel paused job removes it from persisted file
        let _ = reloaded.cancel("job-1", None).await;
        let snap2 = reloaded.snapshot().await;
        assert_eq!(snap2.paused_count, 0);
        assert_eq!(snap2.jobs[0].status, QuickMergeStatus::Cancelled);
        assert!(!dir.join("quick_merge_queue.json").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn quick_merge_cancel_all_marks_queued_jobs_paused_and_sets_shutdown() {
        let dir = std::env::temp_dir().join(format!("sv_qm_shut_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mgr = QuickMergeManager::new_with_persist(&dir);
        {
            let mut st = mgr.state.lock().await;
            st.jobs.push(QuickMergeJob {
                job_id: "q1".to_string(),
                status: QuickMergeStatus::Queued,
                percent: 0.0,
                status_text: "Đang chờ".to_string(),
                output_file_name: "a.mp4".to_string(),
                item_count: 2,
                total_duration_secs: 10,
                total_size_bytes: 100,
                faststart_mode: QuickMergeFaststartMode::Auto,
                result: None,
                error: None,
                created_at: Utc::now().to_rfc3339(),
                finished_at: None,
            });
        }
        mgr.cancel_all_and_wait(200).await;
        let snap = mgr.snapshot().await;
        assert_eq!(snap.queued_count, 0);
        assert_eq!(snap.paused_count, 1);
        assert_eq!(snap.jobs[0].status, QuickMergeStatus::Paused);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
