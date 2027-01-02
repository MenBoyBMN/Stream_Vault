use crate::auth_sessions::{
    apply_candidate_to_platform_cfg, build_cookie_candidates, platform_always_requires_cookies,
    platform_display_label, strip_cookies_from_platform_cfg, CookieSourceKind,
};
use crate::cleaner::{
    clean_junk_blocking, collect_locked_thumb_ids, collect_valid_ids_from_db,
    purge_deleted_editor_media_tokens, scan_junk_blocking, CleanJunkRequest, CleanJunkResult,
    CleanerContext, JunkScanReport,
};
use crate::db::Database;
use crate::library_sync::{is_path_under_dir, sync_recordings_with_save_dir, ActiveWriteGuard};
use crate::models::{
    AppSettings, AppStateSnapshot, AuthSessionStatus, AutoPrunePreviewReport, AutoPruneResult,
    Channel, ChannelStatus, EnginePreference, EngineStatus, FolderLayoutPreset, HealthCheckItem,
    HealthCheckStatus, Platform, PlatformConfig, RecordMode, RecordingEntry, SiteDiagnosticStatus,
    SystemHealthReport, ToolAutoUpdatePhase, ToolAutoUpdateStatus,
};
use crate::notifications::{
    dispatch_notification, NotificationActionMode, NotificationEventKind, NotificationPayload,
};
use crate::preview_server::{HlsRelayEntry, ThumbLockMap};
use crate::recorder::{
    capture_latest_segment_snapshot, finalize_session_to_mp4_with_progress_from,
    find_latest_segment_fast, get_session_metrics, graceful_stop_session_processes,
    infer_session_time_bounds, promote_orphaned_tmp_segments, read_playlist_duration_secs_from,
    read_session_meta, start_or_resume_ffmpeg_monitored, start_or_resume_ytdlp_pipe_monitored,
    summarize_session_stderr, update_session_metrics_incremental, write_session_meta,
    ActiveSession, RecordingTransport, SessionMetricsTracker, SessionRecoveryMeta,
};
use crate::resolver::{
    check_cam_room_status_fast, probe_channel_skip_fast_precheck, supports_fast_room_status,
    FastRoomStatus, ProbeResult, ResolvedStream,
};
use crate::security::RwLockExt;
use crate::tools::{
    check_engine_status, compare_tool_versions, diagnose_adult_network, download_or_update_ffmpeg,
    download_or_update_ytdlp, fetch_latest_ffmpeg_version, fetch_latest_ytdlp_version,
    format_bytes_gb, query_disk_space_async, query_save_dir_video_bytes_async,
    resolve_effective_proxy, resolve_ffmpeg_path, resolve_streamlink_path, resolve_ytdlp_path,
};
use chrono::{DateTime, Duration, Local, Utc};
use rand::Rng;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{Mutex, Notify, Semaphore};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct PendingApprovalEntry {
    pub stream: ResolvedStream,
    #[allow(dead_code)]
    pub detected_at: DateTime<Utc>,
    pub last_verified_at: DateTime<Utc>,
}

pub struct DynamicConcurrencyGate {
    limit: std::sync::atomic::AtomicUsize,
    active_count: std::sync::atomic::AtomicUsize,
    active: std::sync::Mutex<usize>,
    notify: Notify,
}

pub struct DynamicConcurrencyPermit<'a> {
    gate: &'a DynamicConcurrencyGate,
}

impl Drop for DynamicConcurrencyPermit<'_> {
    fn drop(&mut self) {
        {
            let mut active = self.gate.active.lock().unwrap_or_else(|e| e.into_inner());
            *active = active.saturating_sub(1);
            self.gate
                .active_count
                .store(*active, std::sync::atomic::Ordering::Release);
        }
        self.gate.notify.notify_one();
    }
}

impl DynamicConcurrencyGate {
    pub fn new(limit: usize) -> Self {
        Self {
            limit: std::sync::atomic::AtomicUsize::new(limit.max(1)),
            active_count: std::sync::atomic::AtomicUsize::new(0),
            active: std::sync::Mutex::new(0),
            notify: Notify::new(),
        }
    }

    pub fn set_limit(&self, new_limit: usize) {
        self.limit
            .store(new_limit.max(1), std::sync::atomic::Ordering::Release);
        self.notify.notify_waiters();
    }

    pub fn available_permits(&self) -> usize {
        let lim = self.limit.load(std::sync::atomic::Ordering::Acquire);
        let act = self.active_count.load(std::sync::atomic::Ordering::Acquire);
        lim.saturating_sub(act)
    }

    pub async fn acquire(&self) -> DynamicConcurrencyPermit<'_> {
        loop {
            let notified = self.notify.notified();
            {
                let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
                let lim = self.limit.load(std::sync::atomic::Ordering::Acquire);
                if *active < lim {
                    *active += 1;
                    self.active_count
                        .store(*active, std::sync::atomic::Ordering::Release);
                    return DynamicConcurrencyPermit { gate: self };
                }
            }
            notified.await;
        }
    }
}

const SCRATCH_CRITICAL_FREE_BYTES: u64 = 8 * 1024 * 1024 * 1024; // 8 GiB

pub(crate) fn compute_staggered_split_secs(session_id: &str, max_mins: u64) -> u64 {
    if max_mins == 0 {
        return 0;
    }
    let base = max_mins.saturating_mul(60);
    if max_mins < 20 {
        return base;
    }
    let mut hash: u64 = 14695981039346656037;
    for b in session_id.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    let max_jitter = (base / 10).min(300) as i64; // ±10%, capped at ±5 minutes
    if max_jitter <= 0 {
        return base;
    }
    let span = (max_jitter as u64).saturating_mul(2).saturating_add(1);
    let offset = (hash % span) as i64 - max_jitter;
    (base as i64 + offset).max(60) as u64
}

async fn resolve_new_session_temp_root(settings: &AppSettings) -> (PathBuf, bool) {
    if !settings.has_distinct_scratch_dir() {
        return (PathBuf::from(&settings.save_dir), false);
    }
    let scratch_str = settings.effective_scratch_dir().to_string();
    let (mut free_bytes, total_bytes) = query_disk_space_async(&scratch_str).await;
    if total_bytes > 0 && free_bytes < SCRATCH_CRITICAL_FREE_BYTES {
        let scratch_prune = scratch_str.clone();
        let freed = tokio::task::spawn_blocking(move || {
            crate::editor::prune_proxy_cache_lru(&scratch_prune, 0, &[])
        })
        .await
        .unwrap_or(0);
        if freed > 0 {
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Library,
                "scratch_proxy_prune",
                format!(
                    "SSD tạm sắp đầy — đã tự động dọn {:.1} MB cache Proxy để mở phiên ghi mới",
                    freed as f64 / (1024.0 * 1024.0)
                ),
            ));
        }
        let (recheck_free, _) = query_disk_space_async(&scratch_str).await;
        free_bytes = recheck_free;
    }
    if total_bytes > 0 && free_bytes < SCRATCH_CRITICAL_FREE_BYTES {
        crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Warn,
            crate::activity_log::LogCategory::Library,
            "scratch_spillover_hdd",
            format!(
                "SSD tạm còn trống {:.1} GB (< 8 GB) — tạm thời chuyển phiên ghi mới về HDD để không rớt hình",
                free_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
            ),
        ));
        return (PathBuf::from(&settings.save_dir), true);
    }
    let tmp_sessions_dir = PathBuf::from(&scratch_str).join(".tmp_sessions");
    if let Err(e) = tokio::fs::create_dir_all(&tmp_sessions_dir).await {
        crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Warn,
            crate::activity_log::LogCategory::Library,
            "scratch_spillover_hdd",
            format!(
                "Không thể tạo thư mục tạm trên SSD ({}) — tạm thời ghi về HDD: {}",
                scratch_str, e
            ),
        ));
        return (PathBuf::from(&settings.save_dir), true);
    }
    (PathBuf::from(&scratch_str), false)
}

type AnalysisCancelMap =
    Arc<Mutex<HashMap<String, (String, tokio::sync::watch::Sender<bool>)>>>;
type PendingPostFinalizeMap = Arc<Mutex<HashMap<String, (ChannelStatus, Option<String>)>>>;

pub struct AppCore {
    pub db: Arc<Database>,
    pub app_data_dir: PathBuf,
    pub settings: Arc<RwLock<AppSettings>>,
    pub channels: Arc<RwLock<HashMap<String, Channel>>>,
    pub sessions: Arc<Mutex<HashMap<String, ActiveSession>>>,
    pub starting_channels: Arc<Mutex<HashSet<String>>>,
    pub starting_session_ids: Arc<Mutex<HashSet<String>>>,
    pub polling_in_flight: Arc<Mutex<HashSet<String>>>,
    pub is_shutting_down: Arc<std::sync::atomic::AtomicBool>,
    pub shutdown_once: Arc<tokio::sync::OnceCell<()>>,
    pub boss_key_hidden: Arc<std::sync::atomic::AtomicBool>,
    pub app_locked: Arc<std::sync::atomic::AtomicBool>,
    pub recovery_done: Arc<Notify>,
    pub recovery_completed: Arc<std::sync::atomic::AtomicBool>,
    pub pending_approvals: Arc<Mutex<HashMap<String, PendingApprovalEntry>>>,
    pub declined_offline_streak: Arc<Mutex<HashMap<String, u8>>>,
    pub next_poll_at: Arc<Mutex<HashMap<String, DateTime<Utc>>>>,
    pub probe_semaphore: Arc<Semaphore>,
    pub priority_probe_semaphore: Arc<Semaphore>,
    pub fast_status_semaphore: Arc<Semaphore>,
    pub platform_semaphores: Arc<Mutex<HashMap<Platform, Arc<Semaphore>>>>,
    pub preview_port: u16,
    pub engine_status: Arc<RwLock<EngineStatus>>,
    pub wake_notify: Arc<Notify>,
    pub notif_wake_notify: Arc<Notify>,
    pub state_dirty: Arc<std::sync::atomic::AtomicBool>,
    pub state_emit_notify: Arc<Notify>,
    pub save_dir_bytes_cache: Arc<Mutex<Option<(String, std::time::Instant, u64)>>>,
    pub editor_media: Arc<RwLock<HashMap<String, PathBuf>>>,
    pub editor_media_order: Arc<std::sync::Mutex<std::collections::VecDeque<String>>>,
    pub active_editor_paths: Arc<RwLock<HashSet<String>>>,
    pub editor_export_queue: Arc<crate::editor::EditorExportQueue>,
    pub cloud_upload_queue: Arc<crate::cloud_sync::CloudUploadQueue>,
    pub vod_download_queue: Arc<crate::vod_tools::VodDownloadQueue>,
    pub quick_merge_manager: Arc<crate::vod_tools::QuickMergeManager>,
    pub pending_local_deletes: Arc<crate::cloud_sync::PendingLocalDeleteStore>,
    pub system_perf_sampler: Arc<std::sync::Mutex<crate::system_perf::SystemPerfSampler>>,
    pub editor_analysis_cancels: AnalysisCancelMap,
    pub editor_analysis_semaphore: Arc<Semaphore>,
    pub thumb_semaphore: Arc<Semaphore>,
    pub thumb_locks: ThumbLockMap,
    pub screenshot_in_flight: Arc<Mutex<HashSet<String>>>,
    pub screenshot_semaphore: Arc<Semaphore>,
    pub hls_relays: Arc<RwLock<HashMap<String, HlsRelayEntry>>>,
    pub active_write_paths: Arc<RwLock<HashSet<String>>>,
    pub consecutive_record_failures: Arc<Mutex<HashMap<String, u32>>>,
    pub library_sync_lock: Arc<Mutex<()>>,
    pub recovery_lock: Arc<Mutex<()>>,
    pub finalize_gate: Arc<DynamicConcurrencyGate>,
    pub finalizing_sessions: Arc<Mutex<HashSet<String>>>,
    pub pending_post_finalize_status: PendingPostFinalizeMap,
    pub relay_verify_in_flight: Arc<Mutex<HashSet<String>>>,
    pub channels_needing_cookies: Arc<Mutex<HashSet<String>>>,
    pub tool_update_lock: Arc<Mutex<()>>,
    pub tool_update_wake: Arc<Notify>,
    pub tools_update_in_progress: Arc<std::sync::atomic::AtomicBool>,
    pub self_heal_last_ytdlp_at: Arc<Mutex<Option<DateTime<Utc>>>>,
    pub self_heal_parse_fail_streak: Arc<Mutex<u32>>,
    pub self_heal_engine_swapped_channels: Arc<Mutex<HashSet<String>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolAutoUpdateOutcome {
    Skipped,
    UpToDate,
    Updated,
    UpdateAvailableManual,
    DeferredBusy,
    NetworkError,
}

impl AppCore {
    pub fn snapshot(&self) -> AppStateSnapshot {
        let mut channels_vec: Vec<Channel> = {
            let map = self.channels.read_unpoisoned();
            map.values().cloned().collect()
        };
        channels_vec.sort_by(|a, b| a.created_at.cmp(&b.created_at));

        let settings = self.settings.read_unpoisoned().redacted_for_frontend();
        let engine_status = self.engine_status.read_unpoisoned().clone();

        AppStateSnapshot {
            channels: channels_vec,
            settings,
            preview_port: self.preview_port,
            engine_status,
        }
    }

    pub fn emit_state(&self, app: &AppHandle) {
        self.state_dirty
            .store(false, std::sync::atomic::Ordering::Release);
        let snap = self.snapshot();
        let _ = app.emit("state-updated", snap);
    }

    /// Coalesced state emitter for high-frequency polling/progress/screenshot updates
    /// so 100+ channels never flood Tauri IPC with back-to-back full JSON snapshots.
    pub fn emit_state_throttled(&self) {
        if !self
            .state_dirty
            .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            self.state_emit_notify.notify_one();
        }
    }

    pub fn emit_recordings(&self, app: &AppHandle) {
        if let Ok(list) = self.db.list_recordings() {
            let save_dir = self.settings.read_unpoisoned().save_dir.clone();
            let save_dir_path = std::path::Path::new(&save_dir);
            let save_dir_canon = std::fs::canonicalize(save_dir_path).ok();
            let filtered: Vec<RecordingEntry> = list
                .into_iter()
                .filter(|r| {
                    if let Some(ref base_canon) = save_dir_canon {
                        std::fs::canonicalize(std::path::Path::new(&r.file_path))
                            .map(|p| p.starts_with(base_canon))
                            .unwrap_or(false)
                    } else {
                        is_path_under_dir(std::path::Path::new(&r.file_path), save_dir_path)
                    }
                })
                .collect();
            let _ = app.emit("recordings-updated", filtered);
        }
    }

    pub async fn sync_library_with_save_dir(
        &self,
        app: Option<&AppHandle>,
        force_emit: bool,
    ) -> Result<Vec<RecordingEntry>, String> {
        let _sync_guard = self.library_sync_lock.lock().await;
        let settings = self.settings.read_unpoisoned().clone();
        let ffmpeg_opt = resolve_ffmpeg_path(&settings, &self.app_data_dir);
        let (entries, changed) = sync_recordings_with_save_dir(
            &self.db,
            &self.app_data_dir,
            ffmpeg_opt.as_deref(),
            &settings.save_dir,
            &self.active_write_paths,
            &self.thumb_semaphore,
            &self.thumb_locks,
        )
        .await?;

        if let Some(a) = app {
            if changed || force_emit {
                let _ = a.emit("recordings-updated", &entries);
            }
        }
        Ok(entries)
    }

    pub async fn refresh_engine_status(&self) -> EngineStatus {
        let settings = self.settings.read_unpoisoned().clone();
        let mut status = check_engine_status(&settings, &self.app_data_dir).await;
        {
            let mut lock = self.engine_status.write_unpoisoned();
            let mut preserved = lock.tool_auto_update.clone();
            if preserved.last_checked_at.is_none() {
                preserved.last_checked_at = settings.last_tools_update_check_at.clone();
            }
            status.tool_auto_update = preserved;
            *lock = status.clone();
        }
        status
    }

    pub async fn tools_update_long_busy_reason(&self) -> Option<&'static str> {
        if self.has_active_sessions().await {
            return Some("đang ghi hình livestream");
        }
        if !self.starting_channels.lock().await.is_empty() {
            return Some("đang khởi động ghi hình");
        }
        if self.finalizing_session_count().await > 0 {
            return Some("đang hoàn tất video");
        }
        if self.editor_export_queue.has_active_work().await {
            return Some("đang xuất video");
        }
        if !self.editor_analysis_cancels.lock().await.is_empty() {
            return Some("đang phân tích video");
        }
        if !self.hls_relays.read_unpoisoned().is_empty() {
            return Some("đang xem trước live");
        }
        None
    }

    async fn wait_for_short_tool_activity(&self, max_wait_ms: u64) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(max_wait_ms);
        loop {
            if self
                .is_shutting_down
                .load(std::sync::atomic::Ordering::Acquire)
            {
                return false;
            }
            if self.tools_update_long_busy_reason().await.is_some() {
                return false;
            }
            let polling_empty = self.polling_in_flight.lock().await.is_empty();
            let screenshot_empty = self.screenshot_in_flight.lock().await.is_empty();
            if polling_empty && screenshot_empty {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        }
    }

    fn set_tool_auto_update_status(
        &self,
        app: &AppHandle,
        updater: impl FnOnce(&mut ToolAutoUpdateStatus),
    ) {
        {
            let mut lock = self.engine_status.write_unpoisoned();
            updater(&mut lock.tool_auto_update);
        }
        self.emit_state(app);
    }

    fn persist_last_tools_update_check_at(&self, ts: &str) {
        let updated = {
            let mut lock = self.settings.write_unpoisoned();
            lock.last_tools_update_check_at = Some(ts.to_string());
            lock.clone()
        };
        if let Err(e) = self.db.save_settings(&updated) {
            crate::logger::warn(&format!(
                "Failed to persist last_tools_update_check_at: {}",
                e
            ));
        }
    }

    pub async fn run_tools_auto_update_cycle(
        &self,
        app: &AppHandle,
        force_remote_check: bool,
        retry_deferred: bool,
    ) -> ToolAutoUpdateOutcome {
        if self
            .is_shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return ToolAutoUpdateOutcome::Skipped;
        }

        let Ok(_guard) = self.tool_update_lock.try_lock() else {
            return ToolAutoUpdateOutcome::Skipped;
        };

        let settings = self.settings.read_unpoisoned().clone();
        if !force_remote_check {
            if !settings.auto_update_tools {
                return ToolAutoUpdateOutcome::Skipped;
            }
            if !retry_deferred {
                if let Some(ref raw_ts) = settings.last_tools_update_check_at {
                    if let Ok(last_dt) = DateTime::parse_from_rfc3339(raw_ts) {
                        let age = Utc::now().signed_duration_since(last_dt.with_timezone(&Utc));
                        if age >= Duration::zero() && age < Duration::hours(24) {
                            return ToolAutoUpdateOutcome::Skipped;
                        }
                    }
                }
            }
        }

        let mut engine_status = self.engine_status.read_unpoisoned().clone();
        if !engine_status.ytdlp_available && !engine_status.ffmpeg_available {
            engine_status = self.refresh_engine_status().await;
        }

        let ytdlp_eligible = engine_status.ytdlp_available && engine_status.ytdlp_managed;
        let ffmpeg_eligible = engine_status.ffmpeg_available && engine_status.ffmpeg_managed;
        let prev_phase = engine_status.tool_auto_update.phase;

        if !ytdlp_eligible && !ffmpeg_eligible {
            let now = Utc::now().to_rfc3339();
            self.persist_last_tools_update_check_at(&now);
            self.set_tool_auto_update_status(app, |st| {
                st.phase = ToolAutoUpdatePhase::Idle;
                st.message = if force_remote_check {
                    Some(
                        "Chỉ tự kiểm tra bản mới cho công cụ do ứng dụng quản lý (trong thư mục tools)."
                            .to_string(),
                    )
                } else {
                    None
                };
                st.last_checked_at = Some(now);
            });
            return ToolAutoUpdateOutcome::UpToDate;
        }

        let proxy = resolve_effective_proxy(&settings, Platform::Generic);
        self.set_tool_auto_update_status(app, |st| {
            st.phase = ToolAutoUpdatePhase::Checking;
            st.message = Some("Đang kiểm tra phiên bản mới cho yt-dlp và FFmpeg...".to_string());
        });

        let proxy_ref = proxy.as_deref();
        let (ytdlp_res, ffmpeg_res) = tokio::join!(
            async {
                if ytdlp_eligible {
                    Some(fetch_latest_ytdlp_version(proxy_ref).await)
                } else {
                    None
                }
            },
            async {
                if ffmpeg_eligible {
                    Some(fetch_latest_ffmpeg_version(proxy_ref).await)
                } else {
                    None
                }
            }
        );

        let mut err_details: Vec<String> = Vec::new();
        let mut any_success = false;
        let mut ytdlp_latest: Option<String> = None;
        let mut ffmpeg_latest: Option<String> = None;

        if let Some(res) = ytdlp_res {
            match res {
                Ok(v) => {
                    any_success = true;
                    ytdlp_latest = Some(v);
                }
                Err(e) => err_details.push(format!("yt-dlp: {}", e)),
            }
        }
        if let Some(res) = ffmpeg_res {
            match res {
                Ok(v) => {
                    any_success = true;
                    ffmpeg_latest = Some(v);
                }
                Err(e) => err_details.push(format!("FFmpeg: {}", e)),
            }
        }

        if !any_success {
            let joined_err = err_details.join("; ");
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::System,
                    "tools_auto_update",
                    "Không kiểm tra được phiên bản mới cho yt-dlp / FFmpeg",
                )
                .error_code("TOOLS_CHECK_FAILED")
                .details(joined_err),
            );
            self.set_tool_auto_update_status(app, |st| {
                if force_remote_check {
                    st.phase = ToolAutoUpdatePhase::Error;
                    st.message = Some(
                        "Không kiểm tra được phiên bản mới (kiểm tra kết nối mạng).".to_string(),
                    );
                } else {
                    st.phase = ToolAutoUpdatePhase::Idle;
                    st.message = None;
                }
            });
            return ToolAutoUpdateOutcome::NetworkError;
        }

        if !err_details.is_empty() {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::System,
                    "tools_auto_update",
                    "Một phần kiểm tra phiên bản công cụ ghi hình thất bại",
                )
                .error_code("TOOLS_CHECK_FAILED")
                .details(err_details.join("; ")),
            );
        }

        let now = Utc::now().to_rfc3339();
        self.persist_last_tools_update_check_at(&now);
        self.set_tool_auto_update_status(app, |st| {
            st.last_checked_at = Some(now.clone());
            if ytdlp_latest.is_some() {
                st.ytdlp_latest_version = ytdlp_latest.clone();
            }
            if ffmpeg_latest.is_some() {
                st.ffmpeg_latest_version = ffmpeg_latest.clone();
            }
        });

        let ytdlp_local = engine_status.ytdlp_version.clone();
        let ffmpeg_local = engine_status.ffmpeg_short_version.clone();

        let ytdlp_needs_update = match (ytdlp_local.as_deref(), ytdlp_latest.as_deref()) {
            (Some(local), Some(remote)) => {
                compare_tool_versions(local, remote) == Some(std::cmp::Ordering::Less)
            }
            _ => false,
        };
        let ffmpeg_needs_update = match (ffmpeg_local.as_deref(), ffmpeg_latest.as_deref()) {
            (Some(local), Some(remote)) => {
                compare_tool_versions(local, remote) == Some(std::cmp::Ordering::Less)
            }
            _ => false,
        };

        if !ytdlp_needs_update && !ffmpeg_needs_update {
            self.set_tool_auto_update_status(app, |st| {
                st.phase = ToolAutoUpdatePhase::Idle;
                st.message = None;
            });
            if force_remote_check {
                crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::System,
                    "tools_auto_update",
                    "Công cụ ghi hình (yt-dlp & FFmpeg) đã ở phiên bản mới nhất",
                ));
            }
            return ToolAutoUpdateOutcome::UpToDate;
        }

        let mut available_parts: Vec<String> = Vec::new();
        if ytdlp_needs_update {
            if let Some(ref v) = ytdlp_latest {
                available_parts.push(format!("yt-dlp {}", v));
            }
        }
        if ffmpeg_needs_update {
            if let Some(ref v) = ffmpeg_latest {
                available_parts.push(format!("FFmpeg {}", v));
            }
        }

        let auto_update_enabled = self.settings.read_unpoisoned().auto_update_tools;
        if !auto_update_enabled {
            let msg = format!("Có bản mới: {}", available_parts.join(", "));
            self.set_tool_auto_update_status(app, |st| {
                st.phase = ToolAutoUpdatePhase::Idle;
                st.message = Some(msg);
            });
            return ToolAutoUpdateOutcome::UpdateAvailableManual;
        }

        if let Some(reason) = self.tools_update_long_busy_reason().await {
            if prev_phase != ToolAutoUpdatePhase::DeferredBusy {
                crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::System,
                    "tools_auto_update",
                    format!(
                        "Có bản mới ({}) — hoãn tự cập nhật do {} và sẽ thử lại khi rảnh",
                        available_parts.join(", "),
                        reason
                    ),
                ));
            }
            let msg = format!("Có bản mới — đang chờ rảnh để cập nhật ({})", reason);
            self.set_tool_auto_update_status(app, |st| {
                st.phase = ToolAutoUpdatePhase::DeferredBusy;
                st.message = Some(msg);
            });
            return ToolAutoUpdateOutcome::DeferredBusy;
        }

        let mut updated_parts: Vec<String> = Vec::new();
        let mut failed_parts: Vec<String> = Vec::new();

        if ytdlp_needs_update {
            if !self.wait_for_short_tool_activity(8_000).await {
                let reason = self
                    .tools_update_long_busy_reason()
                    .await
                    .unwrap_or("đang kiểm tra kênh / chụp ảnh");
                if prev_phase != ToolAutoUpdatePhase::DeferredBusy {
                    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::System,
                        "tools_auto_update",
                        format!(
                            "Hoãn tự cập nhật yt-dlp do {} — sẽ thử lại khi rảnh",
                            reason
                        ),
                    ));
                }
                self.set_tool_auto_update_status(app, |st| {
                    st.phase = ToolAutoUpdatePhase::DeferredBusy;
                    st.message = Some(format!(
                        "Có bản mới — đang chờ rảnh để cập nhật ({})",
                        reason
                    ));
                });
                return ToolAutoUpdateOutcome::DeferredBusy;
            }

            let old_ver = ytdlp_local.as_deref().unwrap_or("cũ");
            let new_ver = ytdlp_latest.as_deref().unwrap_or("mới");
            self.set_tool_auto_update_status(app, |st| {
                st.phase = ToolAutoUpdatePhase::UpdatingYtdlp;
                st.message = Some(format!(
                    "Đang tự động cập nhật yt-dlp ({} → {})...",
                    old_ver, new_ver
                ));
            });

            self.tools_update_in_progress
                .store(true, std::sync::atomic::Ordering::Release);
            let dl_res = download_or_update_ytdlp(&self.app_data_dir, proxy_ref).await;
            self.tools_update_in_progress
                .store(false, std::sync::atomic::Ordering::Release);
            match dl_res {
                Ok(installed_ver) => {
                    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::System,
                        "tools_auto_update",
                        format!(
                            "Đã tự động cập nhật yt-dlp: {} → {}",
                            old_ver, installed_ver
                        ),
                    ));
                    updated_parts.push(format!("yt-dlp {}", installed_ver));
                }
                Err(err) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Warn,
                            crate::activity_log::LogCategory::System,
                            "tools_auto_update",
                            format!("Tự động cập nhật yt-dlp thất bại: {}", err),
                        )
                        .error_code("TOOL_UPDATE_YTDLP_FAIL")
                        .details(err.clone()),
                    );
                    failed_parts.push(format!("yt-dlp ({})", err));
                }
            }
        }

        if ffmpeg_needs_update {
            if !self.wait_for_short_tool_activity(8_000).await {
                let reason = self
                    .tools_update_long_busy_reason()
                    .await
                    .unwrap_or("đang kiểm tra kênh / chụp ảnh");
                if !updated_parts.is_empty() {
                    self.refresh_engine_status().await;
                }
                crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::System,
                    "tools_auto_update",
                    format!(
                        "Hoãn tự cập nhật FFmpeg do {} — sẽ thử lại khi rảnh",
                        reason
                    ),
                ));
                self.set_tool_auto_update_status(app, |st| {
                    st.phase = ToolAutoUpdatePhase::DeferredBusy;
                    st.message = Some(format!(
                        "Có bản mới — đang chờ rảnh để cập nhật ({})",
                        reason
                    ));
                    if !updated_parts.is_empty() {
                        st.last_updated_at = Some(Utc::now().to_rfc3339());
                    }
                });
                return ToolAutoUpdateOutcome::DeferredBusy;
            }

            let old_ver = ffmpeg_local.as_deref().unwrap_or("cũ");
            let new_ver = ffmpeg_latest.as_deref().unwrap_or("mới");
            self.set_tool_auto_update_status(app, |st| {
                st.phase = ToolAutoUpdatePhase::UpdatingFfmpeg;
                st.message = Some(format!(
                    "Đang tự động cập nhật FFmpeg ({} → {})...",
                    old_ver, new_ver
                ));
            });

            self.tools_update_in_progress
                .store(true, std::sync::atomic::Ordering::Release);
            let dl_res = download_or_update_ffmpeg(&self.app_data_dir, proxy_ref).await;
            self.tools_update_in_progress
                .store(false, std::sync::atomic::Ordering::Release);
            match dl_res {
                Ok(raw_ver) => {
                    let short_ver = crate::tools::parse_ffmpeg_short_version(&raw_ver)
                        .unwrap_or_else(|| new_ver.to_string());
                    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::System,
                        "tools_auto_update",
                        format!("Đã tự động cập nhật FFmpeg: {} → {}", old_ver, short_ver),
                    ));
                    updated_parts.push(format!("FFmpeg {}", short_ver));
                }
                Err(err) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Warn,
                            crate::activity_log::LogCategory::System,
                            "tools_auto_update",
                            format!("Tự động cập nhật FFmpeg thất bại: {}", err),
                        )
                        .error_code("TOOL_UPDATE_FFMPEG_FAIL")
                        .details(err.clone()),
                    );
                    failed_parts.push(format!("FFmpeg ({})", err));
                }
            }
        }

        self.refresh_engine_status().await;

        if !updated_parts.is_empty() {
            let summary = format!("Đã tự cập nhật {}", updated_parts.join(", "));
            let full_msg = if failed_parts.is_empty() {
                summary
            } else {
                format!("{} (lỗi: {})", summary, failed_parts.join("; "))
            };
            self.set_tool_auto_update_status(app, |st| {
                st.phase = ToolAutoUpdatePhase::Idle;
                st.last_updated_at = Some(Utc::now().to_rfc3339());
                st.message = Some(full_msg);
            });
            return ToolAutoUpdateOutcome::Updated;
        }

        if !failed_parts.is_empty() {
            let err_summary = format!("Cập nhật thất bại: {}", failed_parts.join("; "));
            self.set_tool_auto_update_status(app, |st| {
                if force_remote_check {
                    st.phase = ToolAutoUpdatePhase::Error;
                    st.message = Some(err_summary);
                } else {
                    st.phase = ToolAutoUpdatePhase::Idle;
                    st.message = None;
                }
            });
            return ToolAutoUpdateOutcome::NetworkError;
        }

        self.set_tool_auto_update_status(app, |st| {
            st.phase = ToolAutoUpdatePhase::Idle;
            st.message = None;
        });
        ToolAutoUpdateOutcome::UpToDate
    }

    pub async fn build_auto_prune_context(&self) -> crate::auto_prune::AutoPruneContext {
        let settings = self.settings.read_unpoisoned().clone();
        let current_used_bytes = query_save_dir_video_bytes_async(&settings.save_dir).await;
        {
            let mut eng = self.engine_status.write_unpoisoned();
            eng.save_dir_used_bytes = current_used_bytes;
        }
        let active_write_paths = self.active_write_paths.read_unpoisoned().clone();
        let export_locked_paths = self.editor_export_queue.active_source_path_keys().await;
        let upload_locked_paths = self.cloud_upload_queue.active_upload_path_keys().await;
        let merge_ids = self.quick_merge_manager.active_source_recording_ids().await;
        let quick_merge_locked_paths: HashSet<String> = if merge_ids.is_empty() {
            HashSet::new()
        } else {
            let db = Arc::clone(&self.db);
            tokio::task::spawn_blocking(move || {
                db.list_recordings()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|r| merge_ids.contains(&r.id))
                    .map(|r| crate::library_sync::normalize_path_key(std::path::Path::new(&r.file_path)))
                    .filter(|k| !k.is_empty())
                    .collect()
            })
            .await
            .unwrap_or_default()
        };
        let editor_open_paths: HashSet<String> = self
            .active_editor_paths
            .read_unpoisoned()
            .iter()
            .cloned()
            .collect();
        let starred_channel_ids: HashSet<String> = {
            let map = self.channels.read_unpoisoned();
            map.values()
                .filter(|c| c.is_starred)
                .map(|c| c.id.clone())
                .collect()
        };
        crate::auto_prune::AutoPruneContext::from_settings(
            &settings,
            self.app_data_dir.clone(),
            current_used_bytes,
            active_write_paths,
            export_locked_paths,
            upload_locked_paths,
            quick_merge_locked_paths,
            editor_open_paths,
            starred_channel_ids,
        )
    }

    pub async fn preview_auto_prune(&self) -> AutoPrunePreviewReport {
        let ctx = self.build_auto_prune_context().await;
        let db = Arc::clone(&self.db);
        tokio::task::spawn_blocking(move || {
            let recs = db.list_recordings().unwrap_or_default();
            crate::auto_prune::compute_preview(&recs, &ctx)
        })
        .await
        .unwrap_or(AutoPrunePreviewReport {
            eligible_count: 0,
            eligible_bytes: 0,
            protected_count: 0,
            protected_bytes: 0,
            starred_eligible_count: 0,
            current_used_bytes: 0,
            max_bytes: 0,
            target_bytes: 0,
        })
    }

    pub async fn run_auto_prune(
        &self,
        app: Option<&AppHandle>,
        include_quota: bool,
        include_age: bool,
    ) -> Result<AutoPruneResult, String> {
        let ctx = self.build_auto_prune_context().await;
        let db = Arc::clone(&self.db);
        let res = tokio::task::spawn_blocking(move || {
            crate::auto_prune::execute_prune_blocking(&db, &ctx, include_quota, include_age)
        })
        .await
        .map_err(|e| format!("Lỗi tác vụ dọn tự động: {}", e))??;

        if res.deleted_count > 0 {
            self.invalidate_save_dir_bytes_cache().await;
            let save_dir = self.settings.read_unpoisoned().save_dir.clone();
            let used_after = query_save_dir_video_bytes_async(&save_dir).await;
            {
                let mut eng = self.engine_status.write_unpoisoned();
                eng.save_dir_used_bytes = used_after;
            }
            if let Some(a) = app {
                self.emit_recordings(a);
                self.emit_state(a);
                if let Some(core_state) = a.try_state::<Arc<AppCore>>() {
                    dispatch_notification(
                        core_state.inner().clone(),
                        NotificationPayload {
                            kind: NotificationEventKind::AutoPruned,
                            channel_id: None,
                            channel_name: String::new(),
                            platform: None,
                            is_adult: false,
                            headline: format!("Auto-Prune đã dọn {} video cũ", res.deleted_count),
                            body: format!(
                                "Giải phóng {:.2} GB dung lượng (còn {} video bảo vệ).",
                                res.freed_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                                res.eligible_remaining_count
                            ),
                            stream_title: None,
                            resolution: None,
                            duration_secs: None,
                            file_size_bytes: Some(res.freed_bytes),
                            snapshot_path: None,
                            snapshot_fallback_path: None,
                            snapshot_wait_secs: 0,
                            actions: NotificationActionMode::None,
                        },
                    );
                }
            }
        }
        Ok(res)
    }

    pub async fn try_auto_prune_for_quota(&self, app: Option<&AppHandle>) -> bool {
        let enabled = self.settings.read_unpoisoned().auto_prune_enabled;
        if !enabled {
            return false;
        }
        match self.run_auto_prune(app, true, false).await {
            Ok(res) => res.deleted_count > 0,
            Err(_) => false,
        }
    }

    pub async fn try_auto_prune_by_age(&self, app: Option<&AppHandle>) -> bool {
        let (enabled, max_age) = {
            let s = self.settings.read_unpoisoned();
            (s.auto_prune_enabled, s.auto_prune_max_age_days)
        };
        if !enabled || max_age == 0 {
            return false;
        }
        match self.run_auto_prune(app, false, true).await {
            Ok(res) => res.deleted_count > 0,
            Err(_) => false,
        }
    }

    pub async fn stop_channel_recording_internal(
        self: &Arc<Self>,
        app: &AppHandle,
        id: &str,
    ) -> Result<(), String> {
        {
            let mut lock = self.sessions.lock().await;
            if let Some(sess) = lock.get_mut(id) {
                sess.stop_requested_by_user = true;
            }
        }
        {
            let mut pa = self.pending_approvals.lock().await;
            pa.remove(id);
        }
        {
            let mut ds = self.declined_offline_streak.lock().await;
            ds.remove(id);
        }
        {
            let mut cf = self.consecutive_record_failures.lock().await;
            cf.remove(id);
        }
        self.enqueue_finalize_session(
            Some(app.clone()),
            id,
            ChannelStatus::PausedByUser,
            Some("Đã ngừng quay theo yêu cầu".to_string()),
        )
        .await;
        self.sync_alert_window(app);
        Ok(())
    }

    pub async fn decline_channel_recording_internal(
        &self,
        app: &AppHandle,
        id: &str,
    ) -> Result<(), String> {
        {
            let mut pa = self.pending_approvals.lock().await;
            pa.remove(id);
        }
        {
            let mut ds = self.declined_offline_streak.lock().await;
            ds.insert(id.to_string(), 0);
        }
        self.update_channel_state(id, |c| {
            c.status = ChannelStatus::DeclinedLive;
            c.status_detail = Some("Đã bỏ qua buổi live hiện tại".to_string());
            c.live_detected_at = None;
            c.resolved_resolution = None;
        });
        {
            let mut np = self.next_poll_at.lock().await;
            np.insert(id.to_string(), Utc::now() + Duration::seconds(60));
        }
        self.emit_state(app);
        self.sync_alert_window(app);
        Ok(())
    }

    pub async fn approve_channel_recording_internal(
        &self,
        app: &AppHandle,
        id: &str,
    ) -> Result<(), String> {
        let settings = self.settings.read_unpoisoned().clone();
        let ch = {
            let map = self.channels.read_unpoisoned();
            map.get(id)
                .cloned()
                .ok_or_else(|| "Không tìm thấy kênh.".to_string())?
        };
        if matches!(
            ch.status,
            ChannelStatus::Recording | ChannelStatus::Finalizing | ChannelStatus::GraceWait
        ) {
            return Ok(());
        }
        if ch.status == ChannelStatus::PausedByUser {
            self.update_channel_state(id, |c| {
                c.status = ChannelStatus::Checking;
                c.status_detail = Some("Đang kiểm tra để ghi lại...".to_string());
            });
            self.emit_state(app);
        }
        {
            let mut ds = self.declined_offline_streak.lock().await;
            ds.remove(id);
        }
        {
            let mut cf = self.consecutive_record_failures.lock().await;
            cf.remove(id);
        }
        let cached_opt = {
            let pa = self.pending_approvals.lock().await;
            pa.get(id).cloned()
        };
        if let Some(cached) = cached_opt {
            if Utc::now() - cached.last_verified_at <= Duration::seconds(30) {
                match self
                    .start_fresh_recording(app, id, &cached.stream, Utc::now().to_rfc3339(), true)
                    .await
                {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        if err.contains("song song tối đa")
                            || err.contains("Ổ cứng")
                            || err.contains("Quá tải")
                        {
                            return Err(err);
                        }
                    }
                }
            }
        }
        let prev_status = if ch.status == ChannelStatus::Checking {
            ChannelStatus::Monitoring
        } else {
            ch.status
        };
        let prev_detail = if ch.status == ChannelStatus::Checking {
            None
        } else {
            ch.status_detail.clone()
        };
        self.update_channel_state(id, |c| {
            c.status_detail = Some("Đang lấy luồng để ghi hình...".to_string());
        });
        self.emit_state(app);

        let ytdlp_path = resolve_ytdlp_path(&settings, &self.app_data_dir);
        let streamlink_path = resolve_streamlink_path(&settings, &self.app_data_dir);
        let ffmpeg_path = resolve_ffmpeg_path(&settings, &self.app_data_dir);
        let cap = ch
            .resolution_override
            .unwrap_or(settings.default_resolution)
            .max_height();
        let effective_proxy = resolve_effective_proxy(&settings, ch.platform);

        let probe = {
            let Ok(_priority_permit) = self.priority_probe_semaphore.acquire().await else {
                return Err("Hệ thống đang dừng.".to_string());
            };
            self.probe_channel_with_smart_cookies(
                app,
                ytdlp_path.as_deref(),
                streamlink_path.as_deref(),
                ffmpeg_path.as_deref(),
                &ch,
                cap,
                effective_proxy.as_deref(),
                settings.force_ipv4,
            )
            .await
        };
        let probe = if ch.platform == Platform::Stripchat
            && matches!(probe, ProbeResult::AwayOrPrivate(_))
        {
            let fast_status =
                check_cam_room_status_fast(&ch, effective_proxy.as_deref(), settings.force_ipv4)
                    .await;
            reconcile_stripchat_probe_with_fast_status(ch.platform, Some(&fast_status), probe)
        } else {
            probe
        };
        let now_str = Utc::now().to_rfc3339();

        match probe {
            ProbeResult::Live(fresh_stream) => {
                match self
                    .start_fresh_recording(app, id, &fresh_stream, now_str, true)
                    .await
                {
                    Ok(()) => Ok(()),
                    Err(err) => {
                        if !err.contains("Ổ cứng") && !err.contains("Quá tải") {
                            self.update_channel_state(id, |c| {
                                c.status = prev_status;
                                c.status_detail = prev_detail;
                            });
                            self.emit_state(app);
                        }
                        Err(err)
                    }
                }
            }
            ProbeResult::Offline => {
                {
                    let mut pa = self.pending_approvals.lock().await;
                    pa.remove(id);
                }
                self.update_channel_state(id, |c| {
                    c.status = ChannelStatus::Monitoring;
                    c.status_detail = Some("Buổi live đã kết thúc".to_string());
                    c.live_detected_at = None;
                    c.live_title = None;
                    c.live_viewer_count = None;
                    c.live_category = None;
                    c.resolved_resolution = None;
                    c.last_checked_at = Some(now_str);
                });
                self.emit_state(app);
                self.sync_alert_window(app);
                Err("Kênh đã tắt livestream.".to_string())
            }
            ProbeResult::AwayOrPrivate(reason) => {
                {
                    let mut pa = self.pending_approvals.lock().await;
                    pa.remove(id);
                }
                self.update_channel_state(id, |c| {
                    c.status = ChannelStatus::Private;
                    c.status_detail = Some(reason.clone());
                    c.live_detected_at = None;
                    c.live_title = None;
                    c.live_viewer_count = None;
                    c.live_category = None;
                    c.resolved_resolution = None;
                    c.last_checked_at = Some(now_str);
                });
                self.emit_state(app);
                self.sync_alert_window(app);
                Err(reason)
            }
            ProbeResult::RateLimited(msg)
            | ProbeResult::LoginRequired(msg)
            | ProbeResult::GeoBlocked(msg)
            | ProbeResult::Error(msg) => {
                self.update_channel_state(id, |c| {
                    c.status = prev_status;
                    c.status_detail = prev_detail;
                    c.last_checked_at = Some(now_str);
                });
                self.emit_state(app);
                Err(msg)
            }
        }
    }

    pub async fn check_folder_quota_status(&self, settings: &AppSettings) -> Option<(u64, u64)> {
        let current_dir = settings.save_dir.clone();
        let cached = {
            let guard = self.save_dir_bytes_cache.lock().await;
            guard.as_ref().and_then(|(cached_dir, ts, bytes)| {
                if cached_dir == &current_dir && ts.elapsed() < std::time::Duration::from_secs(30) {
                    Some(*bytes)
                } else {
                    None
                }
            })
        };
        let used_bytes = match cached {
            Some(b) => b,
            None => {
                let b = query_save_dir_video_bytes_async(&current_dir).await;
                {
                    let mut guard = self.save_dir_bytes_cache.lock().await;
                    *guard = Some((current_dir, std::time::Instant::now(), b));
                }
                {
                    let mut eng = self.engine_status.write_unpoisoned();
                    eng.save_dir_used_bytes = b;
                }
                b
            }
        };
        if settings.max_folder_size_gb > 0 {
            let max_bytes = settings
                .max_folder_size_gb
                .saturating_mul(1024 * 1024 * 1024);
            if used_bytes > max_bytes {
                return Some((used_bytes, max_bytes));
            }
        }
        None
    }

    pub async fn invalidate_save_dir_bytes_cache(&self) {
        let mut guard = self.save_dir_bytes_cache.lock().await;
        *guard = None;
    }

    pub async fn recover_storage_full_channels(&self, app: &AppHandle) {
        let settings = self.settings.read_unpoisoned().clone();
        if self.check_folder_quota_status(&settings).await.is_some() {
            return;
        }

        let affected_ids: Vec<String> = {
            let map = self.channels.read_unpoisoned();
            map.values()
                .filter(|ch| ch.enabled && ch.status == ChannelStatus::StorageFull)
                .map(|ch| ch.id.clone())
                .collect()
        };

        if affected_ids.is_empty() {
            return;
        }

        for id in &affected_ids {
            self.update_channel_state(id, |ch| {
                ch.status = ChannelStatus::Monitoring;
                ch.status_detail = Some(
                    "Dung lượng thư mục đã khả dụng, đang kiểm tra lại...".to_string(),
                );
            });
            self.schedule_immediate_poll(id).await;
        }
        self.emit_state(app);
    }

    pub async fn schedule_immediate_poll(&self, channel_id: &str) {
        {
            let mut lock = self.next_poll_at.lock().await;
            lock.insert(channel_id.to_string(), Utc::now());
        }
        self.wake_notify.notify_one();
    }

    pub async fn schedule_immediate_polls(&self, channel_ids: &[String]) {
        if channel_ids.is_empty() {
            return;
        }
        let now = Utc::now();
        {
            let mut lock = self.next_poll_at.lock().await;
            for id in channel_ids {
                lock.insert(id.clone(), now);
            }
        }
        self.wake_notify.notify_one();
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn probe_channel_with_smart_cookies(
        &self,
        app: &AppHandle,
        ytdlp_path: Option<&std::path::Path>,
        streamlink_path: Option<&std::path::Path>,
        ffmpeg_path: Option<&std::path::Path>,
        channel: &Channel,
        max_height: u32,
        effective_proxy: Option<&str>,
        force_ipv4: bool,
    ) -> ProbeResult {
        let settings = self.settings.read_unpoisoned().clone();
        let base_cfg = settings.platforms.get(&channel.platform);

        let candidates = build_cookie_candidates(&settings, &self.app_data_dir, channel.platform);

        if !settings.auto_cookie_on_demand {
            let eff_cfg = candidates
                .first()
                .map(|cand| apply_candidate_to_platform_cfg(base_cfg, channel.platform, cand));
            let probe_cfg = eff_cfg.as_ref().or(base_cfg);
            let res = probe_channel_skip_fast_precheck(
                ytdlp_path,
                streamlink_path,
                ffmpeg_path,
                channel,
                max_height,
                probe_cfg,
                effective_proxy,
                force_ipv4,
            )
            .await;
            return match res {
                ProbeResult::Live(mut stream) => {
                    if let Some(cfg) = probe_cfg {
                        stream.resolved_cookie_path = cfg.cookies_path.clone();
                        stream.resolved_cookie_browser = cfg.cookies_from_browser.clone();
                    }
                    ProbeResult::Live(stream)
                }
                other => other,
            };
        }

        let expired_in_app_session = settings
            .platform_auth_sessions
            .get(&channel.platform)
            .map(|s| s.status == AuthSessionStatus::Expired)
            .unwrap_or(false);
        let has_explicit_platform_cookie = candidates.iter().any(|c| {
            matches!(
                c.kind,
                CookieSourceKind::PerPlatformOverride | CookieSourceKind::InAppSession
            )
        });
        let known_needs_cookie = platform_always_requires_cookies(channel.platform)
            || self.channels_needing_cookies.lock().await.contains(&channel.id)
            || (has_explicit_platform_cookie
                && crate::auth_sessions::platform_prefers_explicit_cookies(channel.platform));

        let mut last_login_err: Option<String> = None;
        let mut phase_a_rate_limited: Option<String> = None;

        // Phase A: Probe anonymously first unless platform/channel prefers or requires cookies
        if !known_needs_cookie || candidates.is_empty() {
            let anon_cfg = strip_cookies_from_platform_cfg(base_cfg, channel.platform);
            let res = probe_channel_skip_fast_precheck(
                ytdlp_path,
                streamlink_path,
                ffmpeg_path,
                channel,
                max_height,
                Some(&anon_cfg),
                effective_proxy,
                force_ipv4,
            )
            .await;
            match res {
                ProbeResult::LoginRequired(msg) => {
                    last_login_err = Some(msg);
                    if candidates.is_empty() {
                        let final_msg = if expired_in_app_session {
                            format!(
                                "Phiên đăng nhập {} đã hết hạn — bấm Đăng nhập lại để tiếp tục",
                                platform_display_label(channel.platform)
                            )
                        } else {
                            last_login_err.unwrap_or_else(|| {
                                "Kênh yêu cầu đăng nhập / Cookie".to_string()
                            })
                        };
                        return ProbeResult::LoginRequired(final_msg);
                    }
                }
                ProbeResult::RateLimited(msg) if !candidates.is_empty() => {
                    // Retry with saved cookies (e.g. Cloudflare cf_clearance from in-app login).
                    phase_a_rate_limited = Some(msg);
                }
                other => return other,
            }
        }

        // Phase B: Try candidates in priority order (PerPlatformOverride -> InAppSession -> GlobalFallback)
        let mut just_expired = false;
        let mut last_rate_limit_err: Option<String> = phase_a_rate_limited;
        for cand in candidates {
            let eff_cfg = apply_candidate_to_platform_cfg(base_cfg, channel.platform, &cand);
            let res = probe_channel_skip_fast_precheck(
                ytdlp_path,
                streamlink_path,
                ffmpeg_path,
                channel,
                max_height,
                Some(&eff_cfg),
                effective_proxy,
                force_ipv4,
            )
            .await;
            match res {
                ProbeResult::RateLimited(msg) => {
                    // Rate-limit / WAF is NOT an authentication failure: do not expire the session.
                    last_rate_limit_err = Some(msg);
                }
                ProbeResult::LoginRequired(msg) => {
                    let msg_lower = msg.to_ascii_lowercase();
                    // Per-channel access restrictions (members-only / subscriber-only / age-gated)
                    // do NOT mean the platform-wide In-App session cookie expired.
                    let is_channel_scoped = msg_lower.contains("members")
                        || msg_lower.contains("hội viên")
                        || msg_lower.contains("subscriber")
                        || msg_lower.contains("age-restricted")
                        || msg_lower.contains("age-gated")
                        || msg_lower.contains("18+")
                        || msg_lower.contains("19+");
                    if cand.kind == CookieSourceKind::InAppSession && !is_channel_scoped {
                        let mut updated_to_save: Option<AppSettings> = None;
                        let mut transitioned_expired = false;
                        {
                            let mut lock = self.settings.write_unpoisoned();
                            if let Some(sess) = lock.platform_auth_sessions.get_mut(&channel.platform)
                            {
                                sess.consecutive_auth_failures =
                                    sess.consecutive_auth_failures.saturating_add(1);
                                sess.last_error = Some(msg.clone());
                                if sess.consecutive_auth_failures >= 2
                                    && sess.status != AuthSessionStatus::Expired
                                {
                                    sess.status = AuthSessionStatus::Expired;
                                    transitioned_expired = true;
                                }
                                updated_to_save = Some(lock.clone());
                            }
                        }
                        if let Some(s) = updated_to_save {
                            let _ = self.db.save_settings(&s);
                            if transitioned_expired {
                                just_expired = true;
                                crate::activity_log::record(
                                    crate::activity_log::ActivityLogInput::new(
                                        crate::activity_log::LogLevel::Warn,
                                        crate::activity_log::LogCategory::Signal,
                                        "auth_session_expired",
                                        format!(
                                            "Phiên đăng nhập {} đã hết hạn sau 2 lần lỗi xác thực liên tiếp",
                                            platform_display_label(channel.platform)
                                        ),
                                    )
                                    .channel(
                                        channel.id.clone(),
                                        channel.display_name.clone(),
                                        channel.platform.as_str(),
                                    ),
                                );
                                if let Some(core_state) = app.try_state::<Arc<AppCore>>() {
                                    dispatch_notification(
                                        core_state.inner().clone(),
                                        NotificationPayload {
                                            kind: NotificationEventKind::AuthExpired,
                                            channel_id: Some(channel.id.clone()),
                                            channel_name: channel.display_name.clone(),
                                            platform: Some(channel.platform),
                                            is_adult: channel.platform.is_adult(),
                                            headline: format!(
                                                "Phiên đăng nhập {} đã hết hạn",
                                                platform_display_label(channel.platform)
                                            ),
                                            body: "Hãy mở StreamVault và đăng nhập lại để tiếp tục theo dõi.".to_string(),
                                            stream_title: None,
                                            resolution: None,
                                            duration_secs: None,
                                            file_size_bytes: None,
                                            snapshot_path: self.resolve_channel_avatar_path(&channel.id),
                                            snapshot_fallback_path: None,
                                            snapshot_wait_secs: 0,
                                            actions: NotificationActionMode::None,
                                        },
                                    );
                                }
                            }
                            self.emit_state(app);
                        }
                    }
                    last_login_err = Some(msg);
                }
                other => {
                    // Only cache cookie necessity and reset auth-session health on an actual Live hit;
                    // Offline/Error must not permanently stick cookie probing or clear Expired warnings.
                    if matches!(other, ProbeResult::Live(_)) {
                        {
                            let mut cache = self.channels_needing_cookies.lock().await;
                            cache.insert(channel.id.clone());
                        }
                        if cand.kind == CookieSourceKind::InAppSession {
                            let mut updated_to_save: Option<AppSettings> = None;
                            {
                                let mut lock = self.settings.write_unpoisoned();
                                if let Some(sess) =
                                    lock.platform_auth_sessions.get_mut(&channel.platform)
                                {
                                    if sess.consecutive_auth_failures != 0
                                        || sess.status != AuthSessionStatus::Active
                                        || sess.last_error.is_some()
                                    {
                                        sess.consecutive_auth_failures = 0;
                                        sess.status = AuthSessionStatus::Active;
                                        sess.last_error = None;
                                        updated_to_save = Some(lock.clone());
                                    }
                                }
                            }
                            if let Some(s) = updated_to_save {
                                let _ = self.db.save_settings(&s);
                                self.emit_state(app);
                            }
                        }
                    }
                    return match other {
                        ProbeResult::Live(mut stream) => {
                            stream.resolved_cookie_path = cand.cookies_path.clone();
                            stream.resolved_cookie_browser = cand.cookies_from_browser.clone();
                            ProbeResult::Live(stream)
                        }
                        rest => rest,
                    };
                }
            }
        }

        if last_login_err.is_none() && !just_expired {
            if let Some(rl_msg) = last_rate_limit_err {
                return ProbeResult::RateLimited(rl_msg);
            }
        }
        let final_msg = if just_expired || expired_in_app_session {
            format!(
                "Phiên đăng nhập {} đã hết hạn — bấm Đăng nhập lại để tiếp tục",
                platform_display_label(channel.platform)
            )
        } else {
            last_login_err.unwrap_or_else(|| "Kênh yêu cầu đăng nhập / Cookie".to_string())
        };
        ProbeResult::LoginRequired(final_msg)
    }

    pub fn is_channel_refreshable(ch: &Channel) -> bool {
        ch.enabled
            && matches!(
                ch.status,
                ChannelStatus::Monitoring
                    | ChannelStatus::Private
                    | ChannelStatus::FilteredOut
                    | ChannelStatus::Error
                    | ChannelStatus::RateLimited
                    | ChannelStatus::LoginRequired
                    | ChannelStatus::GeoBlocked
                    | ChannelStatus::DiskFull
                    | ChannelStatus::StorageFull
            )
    }

    pub fn count_pending_approvals(&self) -> usize {
        let map = self.channels.read_unpoisoned();
        map.values()
            .filter(|ch| ch.status == ChannelStatus::PendingApproval)
            .count()
    }

    pub fn sync_alert_window(&self, app: &AppHandle) {
        let ghost = self.settings.read_unpoisoned().ghost_mode;
        if ghost {
            crate::hide_alert_window(app);
            return;
        }
        let count = self.count_pending_approvals();
        if count == 0 {
            crate::hide_alert_window(app);
        } else if let Some(win) = app.get_webview_window("live-alert") {
            if win.is_visible().unwrap_or(false) {
                crate::position_and_show_alert_window(app, count, None);
            }
        }
    }

    pub async fn flush_pending_approvals_for_ghost_mode(&self, app: &AppHandle) {
        crate::hide_alert_window(app);
        let pending_ids: Vec<String> = {
            let map = self.channels.read_unpoisoned();
            map.values()
                .filter(|ch| ch.status == ChannelStatus::PendingApproval)
                .map(|ch| ch.id.clone())
                .collect()
        };
        if pending_ids.is_empty() {
            return;
        }

        let now = Utc::now();
        let now_str = now.to_rfc3339();
        for cid in pending_ids {
            let cached_opt = {
                let mut pa = self.pending_approvals.lock().await;
                pa.remove(&cid)
            };
            if let Some(cached) = cached_opt {
                if now - cached.last_verified_at <= Duration::seconds(30)
                    && self
                        .start_fresh_recording(app, &cid, &cached.stream, now_str.clone(), false)
                        .await
                        .is_ok()
                {
                    continue;
                }
            }
            self.update_channel_state(&cid, |c| {
                c.status = ChannelStatus::Monitoring;
                c.status_detail = Some("Chuyển sang tự động ghi hình ngầm...".to_string());
                c.live_detected_at = None;
            });
            self.schedule_immediate_poll(&cid).await;
        }
        self.emit_state(app);
    }

    pub fn choose_recording_transport(
        channel: &Channel,
        stream: &ResolvedStream,
        ytdlp_available: bool,
        prefer_fallback_pipe: bool,
        is_socks_proxy: bool,
    ) -> RecordingTransport {
        let pref = channel.engine_override.unwrap_or(EnginePreference::Auto);
        if channel.platform == Platform::DirectStream || pref == EnginePreference::DirectFfmpeg {
            return RecordingTransport::DirectFfmpeg;
        }
        let is_hls = stream.is_hls || stream.stream_url.contains(".m3u8");
        if pref == EnginePreference::Streamlink {
            return if is_hls {
                RecordingTransport::HlsRelay
            } else {
                RecordingTransport::DirectFfmpeg
            };
        }
        if is_hls {
            if prefer_fallback_pipe
                && channel.platform.is_adult()
                && !matches!(channel.platform, Platform::MyFreeCams | Platform::SinParty)
                && ytdlp_available
                && stream.audio_url.is_none()
            {
                return RecordingTransport::YtDlpPipe;
            }
            return RecordingTransport::HlsRelay;
        }
        if channel.platform.is_adult()
            && !matches!(channel.platform, Platform::MyFreeCams | Platform::SinParty)
            && ytdlp_available
            && stream.audio_url.is_none()
        {
            return RecordingTransport::YtDlpPipe;
        }
        if channel.platform == Platform::Facebook
            && stream.stream_url.to_ascii_lowercase().contains(".mpd")
        {
            return RecordingTransport::HlsRelay;
        }
        if stream.is_dash_segments && ytdlp_available && !stream.resolved_by_streamlink {
            return RecordingTransport::YtDlpPipe;
        }
        if is_socks_proxy
            && !is_hls
            && ytdlp_available
            && stream.audio_url.is_none()
            && !stream.resolved_by_streamlink
        {
            return RecordingTransport::YtDlpPipe;
        }
        RecordingTransport::DirectFfmpeg
    }

    pub fn prepare_stream_for_ffmpeg(
        &self,
        platform: Platform,
        impersonate_browser: bool,
        stream: &ResolvedStream,
        proxy_url: Option<&str>,
        force_ipv4: bool,
        max_height: u32,
    ) -> (ResolvedStream, Vec<String>, bool) {
        let is_socks_proxy = proxy_url
            .map(|p| {
                let l = p.trim().to_ascii_lowercase();
                l.starts_with("socks")
            })
            .unwrap_or(false);
        // For Bigo Live, prefer DirectFfmpeg unless SOCKS proxy requires local relay.
        let should_relay_platform = is_socks_proxy
            || platform.is_adult()
            || (impersonate_browser && platform != Platform::Bigo)
            || matches!(
                platform,
                Platform::Kick
                    | Platform::TikTok
                    | Platform::Facebook
                    | Platform::Bilibili
            );
        let is_hls = stream.is_hls || stream.stream_url.contains(".m3u8");
        let is_dash_mpd = !is_hls && stream.stream_url.to_ascii_lowercase().contains(".mpd");
        if self.preview_port != 0 && is_dash_mpd && (should_relay_platform || platform == Platform::Facebook) {
            let proxy_owned = proxy_url.map(|s| s.to_string());
            let Some(dash_entry) = HlsRelayEntry::from_url(
                &stream.stream_url,
                stream.http_headers.clone(),
                proxy_owned,
                force_ipv4,
                false,
            )
            .map(|e| e.with_max_height(max_height)) else {
                return (stream.clone(), Vec::new(), false);
            };
            let dash_tok = Uuid::new_v4().to_string();
            {
                let mut map = self.hls_relays.write_unpoisoned();
                map.insert(dash_tok.clone(), dash_entry);
            }
            let manifest_url = format!(
                "http://127.0.0.1:{}/dash-relay/{}/manifest.mpd",
                self.preview_port, dash_tok
            );
            let relayed = ResolvedStream {
                stream_url: manifest_url,
                http_headers: HashMap::new(),
                audio_url: None,
                audio_headers: HashMap::new(),
                resolution_label: stream.resolution_label.clone(),
                height: stream.height,
                skip_browser_cookies: stream.skip_browser_cookies,
                is_hls: false,
                is_dash_segments: true,
                resolved_by_streamlink: stream.resolved_by_streamlink,
                resolved_cookie_path: stream.resolved_cookie_path.clone(),
                resolved_cookie_browser: stream.resolved_cookie_browser.clone(),
                stream_title: stream.stream_title.clone(),
                viewer_count: stream.viewer_count,
                category: stream.category.clone(),
            };
            return (relayed, vec![dash_tok], true);
        }
        if self.preview_port == 0 || !should_relay_platform || !is_hls {
            return (stream.clone(), Vec::new(), false);
        }

        let prefer_http1 = platform.is_adult()
            || stream.stream_url.contains("mmcdn.com")
            || stream.stream_url.contains("doppiocdn.");

        let mut tokens = Vec::new();
        let proxy_owned = proxy_url.map(|s| s.to_string());

        let Some(video_entry) = HlsRelayEntry::from_url(
            &stream.stream_url,
            stream.http_headers.clone(),
            proxy_owned.clone(),
            force_ipv4,
            prefer_http1,
        ) else {
            return (stream.clone(), Vec::new(), false);
        };
        let shared_tls_profile = video_entry.tls_profile;
        let shared_client = video_entry.client.clone();

        let video_tok = Uuid::new_v4().to_string();
        {
            let mut map = self.hls_relays.write_unpoisoned();
            map.insert(video_tok.clone(), video_entry);
        }
        tokens.push(video_tok.clone());
        let video_url = format!(
            "http://127.0.0.1:{}/hls-relay/{}/playlist.m3u8",
            self.preview_port, video_tok
        );

        let mut audio_was_relayed = false;
        let audio_url = match &stream.audio_url {
            Some(a_url) => {
                let a_lower = a_url.to_ascii_lowercase();
                let audio_looks_hls = a_lower.contains(".m3u8")
                    || (stream.is_hls
                        && !a_lower.ends_with(".mp4")
                        && !a_lower.ends_with(".m4a")
                        && !a_lower.ends_with(".webm")
                        && !a_lower.ends_with(".flv")
                        && !a_lower.ends_with(".ts"));
                if audio_looks_hls {
                    if let Some(entry) = HlsRelayEntry::from_url_with_client(
                        a_url,
                        stream.audio_headers.clone(),
                        proxy_owned,
                        force_ipv4,
                        shared_tls_profile,
                        shared_client,
                    ) {
                        let tok = Uuid::new_v4().to_string();
                        {
                            let mut map = self.hls_relays.write_unpoisoned();
                            map.insert(tok.clone(), entry);
                        }
                        tokens.push(tok.clone());
                        audio_was_relayed = true;
                        Some(format!(
                            "http://127.0.0.1:{}/hls-relay/{}/playlist.m3u8",
                            self.preview_port, tok
                        ))
                    } else {
                        Some(a_url.clone())
                    }
                } else {
                    Some(a_url.clone())
                }
            }
            None => None,
        };

        let relayed = ResolvedStream {
            stream_url: video_url,
            http_headers: HashMap::new(),
            audio_url,
            audio_headers: if audio_was_relayed {
                HashMap::new()
            } else {
                stream.audio_headers.clone()
            },
            resolution_label: stream.resolution_label.clone(),
            height: stream.height,
            skip_browser_cookies: stream.skip_browser_cookies,
            is_hls: true,
            is_dash_segments: false,
            resolved_by_streamlink: stream.resolved_by_streamlink,
            resolved_cookie_path: stream.resolved_cookie_path.clone(),
            resolved_cookie_browser: stream.resolved_cookie_browser.clone(),
            stream_title: stream.stream_title.clone(),
            viewer_count: stream.viewer_count,
            category: stream.category.clone(),
        };
        (relayed, tokens, true)
    }

    #[allow(clippy::type_complexity)]
    pub async fn spawn_session_pipeline(
        &self,
        settings: &AppSettings,
        channel: &Channel,
        stream: &ResolvedStream,
        session_dir: &std::path::Path,
        ffmpeg_path: &std::path::Path,
        force_transport: Option<RecordingTransport>,
    ) -> Result<
        (
            RecordingTransport,
            tokio::process::Child,
            Option<tokio::process::Child>,
            Option<tokio::process::ChildStdin>,
            Arc<std::sync::Mutex<Vec<String>>>,
            Arc<std::sync::Mutex<Vec<String>>>,
            Vec<String>,
        ),
        String,
    > {
        let ytdlp_opt = resolve_ytdlp_path(settings, &self.app_data_dir);
        let mut effective_platform_cfg = settings
            .platforms
            .get(&channel.platform)
            .cloned()
            .unwrap_or_else(|| PlatformConfig::default_for(channel.platform));
        if stream.resolved_cookie_path.is_some() || stream.resolved_cookie_browser.is_some() {
            effective_platform_cfg.cookies_path = stream.resolved_cookie_path.clone();
            effective_platform_cfg.cookies_from_browser = stream.resolved_cookie_browser.clone();
        }
        let platform_cfg = Some(&effective_platform_cfg);
        let effective_proxy = resolve_effective_proxy(settings, channel.platform);
        let proxy_ref = effective_proxy.as_deref();
        let is_socks_proxy = proxy_ref
            .map(|p| p.trim().to_ascii_lowercase().starts_with("socks"))
            .unwrap_or(false);
        let transport = force_transport.unwrap_or_else(|| {
            Self::choose_recording_transport(
                channel,
                stream,
                ytdlp_opt.is_some(),
                false,
                is_socks_proxy,
            )
        });
        let max_height = channel
            .resolution_override
            .unwrap_or(settings.default_resolution)
            .max_height();

        if transport == RecordingTransport::YtDlpPipe {
            if let Some(ref ytdlp_path) = ytdlp_opt {
                // Copy cookie file into the session dir so long-running yt-dlp never race-overwrites
                // the canonical auth_cookies/<platform>.txt file shared by concurrent probes.
                if let Some(ref orig_cookie_path) = effective_platform_cfg.cookies_path {
                    if let Some(local_copy) = crate::auth_sessions::copy_cookie_file_into_dir(
                        std::path::Path::new(orig_cookie_path),
                        session_dir,
                        ".ytdlp_cookies.tmp",
                    ) {
                        effective_platform_cfg.cookies_path =
                            Some(local_copy.to_string_lossy().to_string());
                    }
                }
                let pipe_platform_cfg = Some(&effective_platform_cfg);
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::Recording,
                        "pipeline_start",
                        format!(
                            "Khởi chạy luồng yt-dlp pipe (proxy: {})",
                            proxy_ref.unwrap_or("không")
                        ),
                    )
                    .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str()),
                );
                let (ff_child, yt_child, ff_err, yt_err) = start_or_resume_ytdlp_pipe_monitored(
                    ytdlp_path,
                    ffmpeg_path,
                    session_dir,
                    &channel.url,
                    channel.platform,
                    max_height,
                    pipe_platform_cfg,
                    proxy_ref,
                    settings.force_ipv4,
                    stream.skip_browser_cookies,
                )
                .await?;
                return Ok((
                    RecordingTransport::YtDlpPipe,
                    ff_child,
                    Some(yt_child),
                    None,
                    ff_err,
                    yt_err,
                    Vec::new(),
                ));
            }
        }

        let use_impersonate = platform_cfg
            .map(|p| p.impersonate_browser)
            .unwrap_or_else(|| channel.platform.default_impersonate());
        let (effective_stream, relay_tokens, used_relay) = self.prepare_stream_for_ffmpeg(
            channel.platform,
            use_impersonate,
            stream,
            proxy_ref,
            settings.force_ipv4,
            max_height,
        );
        // Never fall back to DirectFfmpeg when a SOCKS proxy is configured because FFmpeg's
        // -http_proxy ignores socks*:// and would leak the user's real IP.
        let audio_unrelayed_remote = effective_stream
            .audio_url
            .as_deref()
            .is_some_and(|u| !u.starts_with("http://127.0.0.1:"));
        if is_socks_proxy && (!used_relay || audio_unrelayed_remote) {
            if let Some(ref ytdlp_path) = ytdlp_opt {
                if channel.platform != Platform::DirectStream {
                    if !relay_tokens.is_empty() {
                        self.release_hls_relays(&relay_tokens);
                    }
                    crate::logger::warn(&format!(
                        "HLS relay unavailable for all inputs with SOCKS proxy for [{}]; switching to yt-dlp pipe to prevent IP leak",
                        channel.display_name
                    ));
                    if let Some(ref orig_cookie_path) = effective_platform_cfg.cookies_path {
                        if let Some(local_copy) = crate::auth_sessions::copy_cookie_file_into_dir(
                            std::path::Path::new(orig_cookie_path),
                            session_dir,
                            ".ytdlp_cookies.tmp",
                        ) {
                            effective_platform_cfg.cookies_path =
                                Some(local_copy.to_string_lossy().to_string());
                        }
                    }
                    let pipe_platform_cfg = Some(&effective_platform_cfg);
                    let (ff_child, yt_child, ff_err, yt_err) = start_or_resume_ytdlp_pipe_monitored(
                        ytdlp_path,
                        ffmpeg_path,
                        session_dir,
                        &channel.url,
                        channel.platform,
                        max_height,
                        pipe_platform_cfg,
                        proxy_ref,
                        settings.force_ipv4,
                        stream.skip_browser_cookies,
                    )
                    .await?;
                    return Ok((
                        RecordingTransport::YtDlpPipe,
                        ff_child,
                        Some(yt_child),
                        None,
                        ff_err,
                        yt_err,
                        Vec::new(),
                    ));
                }
            }
            if !relay_tokens.is_empty() {
                self.release_hls_relays(&relay_tokens);
            }
            return Err("Không thể khởi tạo HLS relay qua SOCKS Proxy (đã chặn kết nối trực tiếp để tránh lộ IP thật).".to_string());
        }
        let actual_transport = if used_relay {
            RecordingTransport::HlsRelay
        } else {
            RecordingTransport::DirectFfmpeg
        };
        let ffmpeg_proxy = if used_relay && !audio_unrelayed_remote {
            None
        } else {
            proxy_ref
        };

        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Recording,
                "pipeline_start",
                format!(
                    "Khởi chạy luồng {:?} (proxy: {})",
                    actual_transport,
                    proxy_ref.unwrap_or("không")
                ),
            )
            .channel(channel.id.clone(), channel.display_name.clone(), channel.platform.as_str()),
        );

        match start_or_resume_ffmpeg_monitored(
            ffmpeg_path,
            session_dir,
            &effective_stream,
            ffmpeg_proxy,
        )
        .await
        {
            Ok((child, stdin, recent_stderr)) => Ok((
                actual_transport,
                child,
                None,
                stdin,
                recent_stderr,
                Arc::new(std::sync::Mutex::new(Vec::new())),
                relay_tokens,
            )),
            Err(err) => {
                self.release_hls_relays(&relay_tokens);
                Err(err)
            }
        }
    }

    pub fn cancel_hls_relays(&self, tokens: &[String]) {
        if tokens.is_empty() {
            return;
        }
        let map = self.hls_relays.read_unpoisoned();
        for tok in tokens {
            if let Some(entry) = map.get(tok) {
                entry
                    .cancelled
                    .store(true, std::sync::atomic::Ordering::Release);
            }
        }
    }

    pub fn release_hls_relays(&self, tokens: &[String]) {
        if tokens.is_empty() {
            return;
        }
        let mut map = self.hls_relays.write_unpoisoned();
        for tok in tokens {
            if let Some(entry) = map.remove(tok) {
                entry
                    .cancelled
                    .store(true, std::sync::atomic::Ordering::Release);
            }
        }
    }

    pub fn max_relay_playlist_denied(&self, tokens: &[String]) -> u32 {
        if tokens.is_empty() {
            return 0;
        }
        let map = self.hls_relays.read_unpoisoned();
        tokens
            .iter()
            .filter_map(|tok| map.get(tok))
            .map(|entry| {
                let pl = entry
                    .consecutive_playlist_denied
                    .load(std::sync::atomic::Ordering::Relaxed);
                let seg = entry
                    .consecutive_segment_denied
                    .load(std::sync::atomic::Ordering::Relaxed);
                pl.max(if seg >= 4 { seg } else { 0 })
            })
            .max()
            .unwrap_or(0)
    }

    pub fn any_relay_mouflon_protected(&self, tokens: &[String]) -> bool {
        if tokens.is_empty() {
            return false;
        }
        let map = self.hls_relays.read_unpoisoned();
        tokens.iter().filter_map(|tok| map.get(tok)).any(|entry| {
            entry
                .mouflon_protected
                .load(std::sync::atomic::Ordering::Acquire)
        })
    }

    pub fn reset_relay_playlist_denied(&self, tokens: &[String]) {
        if tokens.is_empty() {
            return;
        }
        let map = self.hls_relays.read_unpoisoned();
        for tok in tokens {
            if let Some(entry) = map.get(tok) {
                entry
                    .consecutive_playlist_denied
                    .store(0, std::sync::atomic::Ordering::Relaxed);
                entry
                    .consecutive_segment_denied
                    .store(0, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    pub async fn start_fresh_recording(
        &self,
        app: &AppHandle,
        channel_id: &str,
        stream: &ResolvedStream,
        now_str: String,
        from_manual_approval: bool,
    ) -> Result<(), String> {
        let settings = self.settings.read_unpoisoned().clone();
        let current_ch = {
            let map = self.channels.read_unpoisoned();
            map.get(channel_id).cloned()
        }
        .ok_or_else(|| "Không tìm thấy kênh.".to_string())?;

        // Disk space guard before starting recording
        let (free_bytes, total_bytes) = query_disk_space_async(&settings.save_dir).await;
        let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
        if total_bytes > 0 && free_bytes < min_bytes {
            let msg = format!("Ổ cứng còn dưới {} GB", settings.min_free_disk_gb);
            self.update_channel_state(channel_id, |c| {
                c.status = ChannelStatus::DiskFull;
                c.status_detail = Some(msg.clone());
                c.live_detected_at = None;
                c.last_checked_at = Some(now_str);
            });
            {
                let mut pa = self.pending_approvals.lock().await;
                pa.remove(channel_id);
            }
            self.emit_state(app);
            self.sync_alert_window(app);
            return Err(msg);
        }

        // Folder quota guard before starting a new recording (try Auto-Prune first if enabled)
        if self.check_folder_quota_status(&settings).await.is_some() {
            let _ = self.try_auto_prune_for_quota(Some(app)).await;
        }
        if let Some((used_bytes, _)) = self.check_folder_quota_status(&settings).await {
            let msg = format!(
                "Quá tải thư mục lưu ({} / {} GB)",
                format_bytes_gb(used_bytes),
                settings.max_folder_size_gb
            );
            self.update_channel_state(channel_id, |c| {
                c.status = ChannelStatus::StorageFull;
                c.status_detail = Some(msg.clone());
                c.live_detected_at = None;
                c.resolved_resolution = None;
                c.last_checked_at = Some(now_str);
            });
            {
                let mut pa = self.pending_approvals.lock().await;
                pa.remove(channel_id);
            }
            self.emit_state(app);
            self.sync_alert_window(app);
            if let Some(core_state) = app.try_state::<Arc<AppCore>>() {
                dispatch_notification(
                    core_state.inner().clone(),
                    NotificationPayload {
                        kind: NotificationEventKind::StorageFull,
                        channel_id: Some(current_ch.id.clone()),
                        channel_name: current_ch.display_name.clone(),
                        platform: Some(current_ch.platform),
                        is_adult: current_ch.platform.is_adult(),
                        headline: "Thư mục lưu đã chạm hạn mức".to_string(),
                        body: msg.clone(),
                        stream_title: None,
                        resolution: None,
                        duration_secs: None,
                        file_size_bytes: Some(used_bytes),
                        snapshot_path: None,
                        snapshot_fallback_path: None,
                        snapshot_wait_secs: 0,
                        actions: NotificationActionMode::None,
                    },
                );
            }
            return Err(msg);
        }

        if self.is_shutting_down.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Ứng dụng đang tắt, không khởi chạy phiên ghi hình mới.".to_string());
        }

        // Reserve concurrency slot atomically before spawning FFmpeg (TOCTOU fix)
        let reserved_slot = {
            let sessions = self.sessions.lock().await;
            let mut starting = self.starting_channels.lock().await;
            if sessions.contains_key(channel_id) || starting.contains(channel_id) {
                let has_live_child = sessions
                    .get(channel_id)
                    .and_then(|s| s.child.as_ref())
                    .is_some();
                let in_sessions = sessions.contains_key(channel_id);
                drop(starting);
                drop(sessions);
                // Prevent channels from staying stuck in `Checking` or zombie `Recording` (child=None)
                self.update_channel_state(channel_id, |c| {
                    if c.status == ChannelStatus::Checking {
                        c.status = if has_live_child {
                            ChannelStatus::Recording
                        } else if in_sessions {
                            ChannelStatus::GraceWait
                        } else {
                            ChannelStatus::Monitoring
                        };
                    }
                });
                self.emit_state(app);
                return Ok(());
            }
            let active_total = (sessions.len() + starting.len()) as u32;
            if active_total >= settings.max_concurrent_recordings {
                false
            } else {
                starting.insert(channel_id.to_string());
                true
            }
        };
        if !reserved_slot {
            if from_manual_approval {
                return Err(
                    "Đã đạt số kênh quay song song tối đa, vui lòng dừng bớt kênh khác hoặc tăng giới hạn trong Cài đặt."
                        .to_string(),
                );
            }
            self.update_channel_state(channel_id, |c| {
                c.status = ChannelStatus::Monitoring;
                c.status_detail = Some("Đang live, chờ slot quay trống".to_string());
                c.last_checked_at = Some(now_str);
            });
            self.emit_state(app);
            return Ok(());
        }

        let spawn_result: Result<(), String> = async {
            let Some(ffmpeg_path) = resolve_ffmpeg_path(&settings, &self.app_data_dir) else {
                let msg = "Chưa tìm thấy FFmpeg trên hệ thống".to_string();
                if !from_manual_approval {
                    self.update_channel_state(channel_id, |c| {
                        c.status = ChannelStatus::Error;
                        c.status_detail = Some(msg.clone());
                        c.last_checked_at = Some(now_str.clone());
                    });
                    self.emit_state(app);
                }
                return Err(msg);
            };

            let session_id = Uuid::new_v4().to_string();
            {
                let mut ssid = self.starting_session_ids.lock().await;
                ssid.insert(session_id.clone());
            }
            let (session_temp_root, _spilled_to_hdd) = resolve_new_session_temp_root(&settings).await;
            let session_dir = session_temp_root
                .join(".tmp_sessions")
                .join(&session_id);
            let provisional_part = current_ch.current_part.saturating_add(1);

            let res = match self
                .spawn_session_pipeline(
                    &settings,
                    &current_ch,
                    stream,
                    &session_dir,
                    &ffmpeg_path,
                    None,
                )
                .await
            {
                Ok((
                    transport,
                    child,
                    feeder_child,
                    stdin,
                    recent_stderr,
                    feeder_stderr,
                    relay_tokens,
                )) => {
                    // Guard against channel deletion/disable/pause or app shutdown while FFmpeg was spawning
                    let still_allowed = !self
                        .is_shutting_down
                        .load(std::sync::atomic::Ordering::Acquire)
                        && {
                            let map = self.channels.read_unpoisoned();
                            map.get(channel_id)
                                .map(|c| c.enabled && c.status != ChannelStatus::PausedByUser)
                                .unwrap_or(false)
                        };
                    if !still_allowed {
                        self.cancel_hls_relays(&relay_tokens);
                        graceful_stop_session_processes(child, stdin, feeder_child).await;
                        self.release_hls_relays(&relay_tokens);
                        let _ = tokio::fs::remove_dir_all(&session_dir).await;
                        Ok(())
                    } else {
                        let started_at = Utc::now();
                        let recovery_meta = SessionRecoveryMeta {
                            session_id: session_id.clone(),
                            channel_id: channel_id.to_string(),
                            channel_name: current_ch.display_name.clone(),
                            platform: current_ch.platform,
                            streamer_slug: current_ch.streamer_slug.clone(),
                            part_number: provisional_part,
                            started_at: started_at.to_rfc3339(),
                            resolved_resolution: stream.resolution_label.clone(),
                            stream_title: stream.stream_title.clone(),
                            peak_viewers: stream.viewer_count,
                            min_segment_num: 0,
                        };
                        if let Err(err) = write_session_meta(&session_dir, &recovery_meta).await {
                            crate::logger::warn(&format!(
                                "Could not write session_meta.json for {}: {}",
                                session_id, err
                            ));
                        }
                        // Re-check channel state AFTER async write_session_meta so a concurrent
                        // delete/disable/pause cannot produce an orphaned ghost recording.
                        let still_allowed_after_meta = !self
                            .is_shutting_down
                            .load(std::sync::atomic::Ordering::Acquire)
                            && {
                                let map = self.channels.read_unpoisoned();
                                map.get(channel_id)
                                    .map(|c| c.enabled && c.status != ChannelStatus::PausedByUser)
                                    .unwrap_or(false)
                            };
                        if !still_allowed_after_meta {
                            self.cancel_hls_relays(&relay_tokens);
                            graceful_stop_session_processes(child, stdin, feeder_child).await;
                            self.release_hls_relays(&relay_tokens);
                            let _ = tokio::fs::remove_dir_all(&session_dir).await;
                            Ok(())
                        } else {
                        let active = ActiveSession {
                            session_id: session_id.clone(),
                            channel_id: channel_id.to_string(),
                            session_dir: session_dir.clone(),
                            part_number: provisional_part,
                            part_committed: false,
                            started_at,
                            resolved_resolution: stream.resolution_label.clone(),
                            transport,
                            stream_cache: stream.clone(),
                            child: Some(child),
                            feeder_child,
                            stdin,
                            recent_stderr,
                            feeder_stderr,
                            relay_tokens,
                            stop_requested_by_user: false,
                            grace_deadline: None,
                            grace_reason: None,
                            grace_target_status: None,
                            consecutive_zero_byte_exits: 0,
                            last_recorded_bytes: 0,
                            last_progress_bytes: 0,
                            last_progress_at: started_at,
                            metrics_tracker: SessionMetricsTracker::default(),
                            last_screenshot_attempt_at: None,
                            last_screenshot_segment: None,
                            last_relay_verify_at: None,
                            offline_or_private_streak: 0,
                            pipeline_generation: 0,
                            split_start_seg: 0,
                            split_started_at: started_at,
                            split_in_flight: false,
                            stop_in_flight: false,
                            stop_done_rx: None,
                            feeder_exited_at: None,
                            stream_title: stream.stream_title.clone(),
                            peak_viewers: stream.viewer_count,
                        };
                        {
                            let mut lock = self.sessions.lock().await;
                            lock.insert(channel_id.to_string(), active);
                        }
                        {
                            let mut pa = self.pending_approvals.lock().await;
                            pa.remove(channel_id);
                        }
                        {
                            let mut ds = self.declined_offline_streak.lock().await;
                            ds.remove(channel_id);
                        }
                        self.update_channel_state(channel_id, |c| {
                            c.status = ChannelStatus::Recording;
                            c.status_detail = Some(match transport {
                                RecordingTransport::YtDlpPipe => {
                                    "Đang kết nối & ghi hình (yt-dlp pipe)".to_string()
                                }
                                _ => "Đang ghi hình".to_string(),
                            });
                            c.active_session_id = Some(session_id.clone());
                            c.recording_started_at = Some(started_at.to_rfc3339());
                            c.live_detected_at = None;
                            c.recorded_bytes = 0;
                            c.recorded_duration_secs = 0;
                            c.resolved_resolution = stream.resolution_label.clone();
                            c.grace_until = None;
                            c.last_checked_at = Some(now_str);
                            c.last_screenshot_at = None;
                            c.last_live_at = Some(started_at.to_rfc3339());
                            c.live_title = stream.stream_title.clone();
                            c.live_viewer_count = stream.viewer_count;
                            c.live_category = stream.category.clone();
                        });
                        self.emit_state(app);
                        self.sync_alert_window(app);
                        crate::activity_log::record(
                            crate::activity_log::ActivityLogInput::new(
                                crate::activity_log::LogLevel::Info,
                                crate::activity_log::LogCategory::Recording,
                                "recording_started",
                                format!(
                                    "Bắt đầu ghi hình Part #{} ({:?}, {})",
                                    provisional_part,
                                    transport,
                                    stream.resolution_label.as_deref().unwrap_or("gốc")
                                ),
                            )
                            .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str())
                            .session(session_id.clone()),
                        );
                        if let Some(core_state) = app.try_state::<Arc<AppCore>>() {
                            let avatar_snap = self.resolve_channel_avatar_path(&current_ch.id);
                            let ss_enabled = current_ch
                                .screenshot_enabled_override
                                .unwrap_or(settings.live_screenshot_enabled);
                            let (primary_snap, fallback_snap, wait_secs) = if ss_enabled {
                                (Some(session_dir.join("live_snapshot.jpg")), avatar_snap, 6)
                            } else {
                                (avatar_snap, None, 0)
                            };
                            dispatch_notification(
                                core_state.inner().clone(),
                                NotificationPayload {
                                    kind: NotificationEventKind::RecordingStarted,
                                    channel_id: Some(current_ch.id.clone()),
                                    channel_name: current_ch.display_name.clone(),
                                    platform: Some(current_ch.platform),
                                    is_adult: current_ch.platform.is_adult(),
                                    headline: format!("Bắt đầu ghi hình Part #{}", provisional_part),
                                    body: String::new(),
                                    stream_title: stream.stream_title.clone(),
                                    resolution: stream.resolution_label.clone(),
                                    duration_secs: None,
                                    file_size_bytes: None,
                                    snapshot_path: primary_snap,
                                    snapshot_fallback_path: fallback_snap,
                                    snapshot_wait_secs: wait_secs,
                                    actions: NotificationActionMode::ActiveRecording {
                                        channel_id: current_ch.id.clone(),
                                    },
                                },
                            );
                        }
                        Ok(())
                        }
                    }
                }
                Err(err) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Error,
                            crate::activity_log::LogCategory::Recording,
                            "recording_spawn_fail",
                            format!("Không thể khởi chạy ghi hình: {}", err),
                        )
                        .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str())
                        .session(session_id.clone())
                        .error_code("RECORD_SPAWN_FAIL")
                        .details(err.clone()),
                    );
                    if !from_manual_approval {
                        self.update_channel_state(channel_id, |c| {
                            c.status = ChannelStatus::Error;
                            c.status_detail = Some(err.clone());
                            c.last_checked_at = Some(now_str);
                        });
                        self.emit_state(app);
                    }
                    Err(err)
                }
            };
            {
                let mut ssid = self.starting_session_ids.lock().await;
                ssid.remove(&session_id);
            }
            res
        }
        .await;

        {
            let mut starting = self.starting_channels.lock().await;
            starting.remove(channel_id);
        }

        spawn_result
    }

    pub async fn enqueue_finalize_session(
        self: &Arc<Self>,
        app: Option<AppHandle>,
        channel_id: &str,
        target_status: ChannelStatus,
        target_detail: Option<String>,
    ) {
        let session_opt = {
            let mut lock = self.sessions.lock().await;
            if let Some(sess) = lock.remove(channel_id) {
                // Insert into finalizing_sessions BEFORE releasing `sessions` lock so orphan
                // recovery / junk cleaner can never observe the session_dir unprotected.
                let mut fin = self.finalizing_sessions.lock().await;
                fin.insert(sess.session_id.clone());
                Some(sess)
            } else {
                None
            }
        };

        let Some(mut session) = session_opt else {
            let already_finalizing = {
                let map = self.channels.read_unpoisoned();
                map.get(channel_id)
                    .map(|c| c.status == ChannelStatus::Finalizing)
                    .unwrap_or(false)
            };
            if !already_finalizing {
                self.update_channel_state(channel_id, |ch| {
                    ch.status = target_status;
                    ch.status_detail = target_detail.clone();
                    ch.active_session_id = None;
                    ch.recording_started_at = None;
                    ch.live_detected_at = None;
                    ch.resolved_resolution = None;
                    ch.recorded_bytes = 0;
                    ch.recorded_duration_secs = 0;
                    ch.grace_until = None;
                    ch.last_screenshot_at = None;
                    ch.finalize_progress = None;
                });
                if let Some(ref a) = app {
                    self.emit_state(a);
                }
            } else if target_status == ChannelStatus::PausedByUser {
                let mut pending = self.pending_post_finalize_status.lock().await;
                pending.insert(channel_id.to_string(), (target_status, target_detail));
            }
            return;
        };

        let channel_snap = {
            let map = self.channels.read_unpoisoned();
            map.get(channel_id).cloned()
        };

        // Mark finalizing immediately so monitor loop / UI stay responsive while remux runs in background
        let last_live_ts = (session.last_recorded_bytes > 0)
            .then(|| session.last_progress_at.to_rfc3339());
        self.update_channel_state(channel_id, |ch| {
            ch.status = ChannelStatus::Finalizing;
            ch.status_detail = Some("Đang dừng ghi & chờ đóng gói MP4...".to_string());
            ch.finalize_progress = Some(0);
            ch.active_session_id = None;
            ch.recording_started_at = None;
            ch.grace_until = None;
            ch.last_screenshot_at = None;
            if let Some(ts) = last_live_ts {
                ch.last_live_at = Some(ts);
            }
        });
        if let Some(ref a) = app {
            self.emit_state(a);
        }

        let core = Arc::clone(self);
        let channel_id_owned = channel_id.to_string();
        tokio::spawn(async move {
            // Wait for any in-flight detached stop task (stall / Mouflon / relay 403) before
            // touching `session_dir` so old FFmpeg never races against orphan promotion / remux.
            if let Some(mut rx) = session.stop_done_rx.take() {
                let _ = tokio::time::timeout(std::time::Duration::from_secs(7), async {
                    while !*rx.borrow_and_update() {
                        if rx.changed().await.is_err() {
                            break;
                        }
                    }
                })
                .await;
            }
            // Cancel in-flight relay requests BEFORE stopping FFmpeg so FFmpeg unblocks
            // from HTTP reads and closes the current segment cleanly on stdin 'q'.
            core.cancel_hls_relays(&session.relay_tokens);
            if let Some(child) = session.child.take() {
                graceful_stop_session_processes(
                    child,
                    session.stdin.take(),
                    session.feeder_child.take(),
                )
                .await;
            } else if let Some(mut feeder) = session.feeder_child.take() {
                crate::tools::kill_process_tree(&mut feeder).await;
            }
            core.release_hls_relays(&session.relay_tokens);

            let (bytes_before, est_dur, _) = get_session_metrics(&session.session_dir);
            let playlist_dur =
                read_playlist_duration_secs_from(&session.session_dir, session.split_start_seg);
            let dur_secs = if playlist_dur > 0 { playlist_dur } else { est_dur };
            let settings = core.settings.read_unpoisoned().clone();
            let ffmpeg_opt = resolve_ffmpeg_path(&settings, &core.app_data_dir);
            let mut finalize_err_msg: Option<String> = None;

            if let (Some(ffmpeg), Some(ch)) = (ffmpeg_opt, channel_snap.as_ref()) {
                if core.finalize_gate.available_permits() == 0 {
                    let mut updated = false;
                    core.update_channel_state(&channel_id_owned, |c| {
                        if c.status == ChannelStatus::Finalizing {
                            c.status_detail = Some("Đang chờ lượt đóng gói MP4...".to_string());
                            updated = true;
                        }
                    });
                    if updated {
                        if let Some(ref a) = app {
                            core.emit_state(a);
                        }
                    }
                }

                let _finalize_permit = core.finalize_gate.acquire().await;
                {
                    let mut updated = false;
                    core.update_channel_state(&channel_id_owned, |c| {
                        if c.status == ChannelStatus::Finalizing {
                            c.status_detail = Some("Đang đóng gói MP4... (0%)".to_string());
                            c.finalize_progress = Some(0);
                            updated = true;
                        }
                    });
                    if updated {
                        if let Some(ref a) = app {
                            core.emit_state(a);
                        }
                    }
                }

                let meta = SessionRecoveryMeta {
                    session_id: session.session_id.clone(),
                    channel_id: ch.id.clone(),
                    channel_name: ch.display_name.clone(),
                    platform: ch.platform,
                    streamer_slug: ch.streamer_slug.clone(),
                    part_number: session.part_number,
                    started_at: session.split_started_at.to_rfc3339(),
                    resolved_resolution: session.resolved_resolution.clone(),
                    stream_title: session.stream_title.clone(),
                    peak_viewers: session.peak_viewers,
                    min_segment_num: session.split_start_seg,
                };
                let progress_cb = app.as_ref().cloned().map(|_app_handle| {
                    let core_ref = Arc::clone(&core);
                    let cid = channel_id_owned.clone();
                    let last_pct = Arc::new(std::sync::atomic::AtomicU8::new(255));
                    let cb: crate::recorder::FinalizeProgressCallback = Arc::new(move |pct: u8| {
                        let clamped = pct.min(99);
                        if last_pct.swap(clamped, std::sync::atomic::Ordering::Relaxed) == clamped {
                            return;
                        }
                        let mut changed = false;
                        core_ref.update_channel_state(&cid, |c| {
                            if c.status == ChannelStatus::Finalizing {
                                c.finalize_progress = Some(clamped);
                                c.status_detail =
                                    Some(format!("Đang đóng gói MP4... ({}%)", clamped));
                                changed = true;
                            }
                        });
                        if changed {
                            core_ref.emit_state_throttled();
                        }
                    });
                    cb
                });

                match core
                    .finalize_session_dir_and_record(
                        app.as_ref(),
                        &ffmpeg,
                        &settings.save_dir,
                        &session.session_dir,
                        &meta,
                        dur_secs,
                        bytes_before,
                        Utc::now().to_rfc3339(),
                        progress_cb,
                        should_enforce_min_duration_for_finalize_end(
                            session.stop_requested_by_user,
                            session.split_start_seg,
                            settings.min_duration_skip_split_and_recovery,
                        ),
                        true,
                    )
                    .await
                {
                    Ok(created_entries) => {
                        if let Some(ref a) = app {
                            for rec in created_entries {
                                crate::cloud_sync::maybe_trigger_post_recording_pipeline(
                                    Arc::clone(&core),
                                    a.clone(),
                                    rec,
                                );
                            }
                        }
                    }
                    Err(err) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Error,
                            crate::activity_log::LogCategory::Finalize,
                            "finalize_fail",
                            format!("Đóng gói MP4 thất bại (đã giữ file tạm để khôi phục): {}", err),
                        )
                        .channel(ch.id.clone(), ch.display_name.clone(), ch.platform.as_str())
                        .session(session.session_id.clone())
                        .error_code("FINALIZE_FAIL")
                        .details(format!(
                            "Thư mục tạm: {}\nThời lượng ước tính: {}s\nDung lượng tạm: {} bytes\nLỗi: {}",
                            session.session_dir.display(),
                            dur_secs,
                            bytes_before,
                            err
                        )),
                    );
                    finalize_err_msg = Some(err);
                    }
                }
            } else {
                let _ = promote_orphaned_tmp_segments(&session.session_dir);
                let (_, _, seg_count) = get_session_metrics(&session.session_dir);
                if seg_count == 0 && bytes_before == 0 {
                    let _ = tokio::fs::remove_dir_all(&session.session_dir).await;
                } else {
                    let msg = "Chưa tìm thấy FFmpeg hoặc thông tin kênh để đóng gói MP4 (đã giữ file tạm để khôi phục)".to_string();
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Error,
                            crate::activity_log::LogCategory::Finalize,
                            "finalize_skipped_keep_tmp",
                            msg.clone(),
                        )
                        .channel_opt(
                            channel_snap.as_ref().map(|c| c.id.clone()),
                            channel_snap.as_ref().map(|c| c.display_name.clone()),
                            channel_snap.as_ref().map(|c| c.platform.as_str().to_string()),
                        )
                        .session(session.session_id.clone())
                        .error_code("FINALIZE_SKIPPED_KEEP_TMP"),
                    );
                    finalize_err_msg = Some(msg);
                }
            }

            {
                let mut fin = core.finalizing_sessions.lock().await;
                fin.remove(&session.session_id);
            }

            core.invalidate_save_dir_bytes_cache().await;
            let used_after = query_save_dir_video_bytes_async(&settings.save_dir).await;
            {
                let mut eng = core.engine_status.write_unpoisoned();
                eng.save_dir_used_bytes = used_after;
            }

            let final_detail = match finalize_err_msg {
                Some(err) => Some(format!(
                    "Đóng gói MP4 lỗi (đã giữ file tạm để khôi phục): {}",
                    err
                )),
                None => target_detail,
            };

            let override_post = {
                let mut pending = core.pending_post_finalize_status.lock().await;
                pending.remove(&channel_id_owned)
            };

            let mut transitioned = false;
            core.update_channel_state(&channel_id_owned, |ch| {
                if ch.status == ChannelStatus::Finalizing {
                    if !ch.enabled {
                        ch.status = ChannelStatus::Idle;
                        ch.status_detail = final_detail;
                    } else if let Some((ov_status, ov_detail)) = override_post {
                        ch.status = ov_status;
                        ch.status_detail = ov_detail.or(final_detail);
                    } else {
                        ch.status = target_status;
                        ch.status_detail = final_detail;
                    }
                    ch.recorded_bytes = 0;
                    ch.recorded_duration_secs = 0;
                    ch.resolved_resolution = None;
                    ch.finalize_progress = None;
                    transitioned = true;
                }
            });

            if transitioned {
                // Wake channels waiting for a free recording slot immediately now that this slot opened.
                let waiting_ids: Vec<String> = {
                    let map = core.channels.read_unpoisoned();
                    map.values()
                        .filter(|c| {
                            c.enabled
                                && c.status == ChannelStatus::Monitoring
                                && c.status_detail
                                    .as_deref()
                                    .is_some_and(|d| d.contains("chờ slot quay trống"))
                        })
                        .map(|c| c.id.clone())
                        .collect()
                };
                if !waiting_ids.is_empty() {
                    core.schedule_immediate_polls(&waiting_ids).await;
                } else {
                    core.wake_notify.notify_one();
                }
                if let Some(ref a) = app {
                    core.emit_state(a);
                }
            }
        });
    }

    fn build_unique_recording_output_path_avoiding(
        save_dir: &str,
        preset: FolderLayoutPreset,
        template: &str,
        meta: &SessionRecoveryMeta,
        active_write_paths: &HashSet<String>,
    ) -> PathBuf {
        let parsed_started = DateTime::parse_from_rfc3339(&meta.started_at)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());
        let local_started: DateTime<Local> = parsed_started.with_timezone(&Local);
        let tpl_ctx = crate::filename_template::FilenameTemplateContext {
            platform: meta.platform,
            channel_name: &meta.channel_name,
            streamer_slug: &meta.streamer_slug,
            title: meta.stream_title.as_deref(),
            part_number: meta.part_number,
            resolution: meta.resolved_resolution.as_deref(),
            started_at_local: local_started,
        };
        let out_dir = crate::filename_template::build_output_dir(save_dir, preset, &tpl_ctx);

        let is_free = |cand: &PathBuf| -> bool {
            let mkv = cand.with_extension("mkv");
            !cand.exists()
                && !mkv.exists()
                && !active_write_paths
                    .contains(&crate::library_sync::normalize_path_key(cand))
                && !active_write_paths
                    .contains(&crate::library_sync::normalize_path_key(&mkv))
        };

        let base_stem = crate::filename_template::clamp_stem_for_max_path(
            &out_dir,
            &crate::filename_template::render_filename_stem(template, &tpl_ctx),
            ".mp4",
        );
        let candidate = out_dir.join(format!("{}.mp4", base_stem));
        if is_free(&candidate) {
            return candidate;
        }

        for idx in 2..=999u32 {
            let next_candidate = out_dir.join(format!("{}_r{}.mp4", base_stem, idx));
            if is_free(&next_candidate) {
                return next_candidate;
            }
        }

        out_dir.join(format!("{}_{}.mp4", base_stem, Uuid::new_v4().simple()))
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_channel_avatar_path(&self, channel_id: &str) -> Option<PathBuf> {
        let first_img = {
            let map = self.channels.read_unpoisoned();
            map.get(channel_id)
                .and_then(|c| c.avatar_images.first())
                .cloned()?
        };
        let ch_dir = crate::security::safe_join_under(
            &self.app_data_dir.join("channel_images"),
            channel_id,
        )
        .ok()?;
        let img_path = crate::security::safe_join_under(&ch_dir, &first_img).ok()?;
        img_path.is_file().then_some(img_path)
    }

    #[allow(clippy::too_many_arguments)]
    async fn finalize_session_dir_and_record(
        &self,
        app: Option<&AppHandle>,
        ffmpeg: &std::path::Path,
        save_dir: &str,
        session_dir: &std::path::Path,
        meta: &SessionRecoveryMeta,
        dur_secs_hint: u64,
        bytes_hint: u64,
        ended_at_iso: String,
        on_progress: Option<crate::recorder::FinalizeProgressCallback>,
        enforce_min_duration: bool,
        emit_finished_notification: bool,
    ) -> Result<Vec<RecordingEntry>, String> {
        let started_inst = std::time::Instant::now();
        let (preset, template, min_dur_secs_pre) = {
            let s = self.settings.read_unpoisoned();
            (
                s.folder_layout_preset,
                s.filename_template.clone(),
                s.min_recording_duration_secs,
            )
        };
        // Fast-path: skip expensive ffprobe/remux only when exact playlist duration is clearly below min threshold.
        let exact_playlist_dur = if enforce_min_duration && min_dur_secs_pre > 0 {
            read_playlist_duration_secs_from(session_dir, meta.min_segment_num)
        } else {
            0
        };
        if enforce_min_duration
            && min_dur_secs_pre > 0
            && exact_playlist_dur > 0
            && exact_playlist_dur.saturating_add(15) < min_dur_secs_pre
        {
            let bm_key = crate::live_clips::bookmark_session_key(&meta.session_id, meta.part_number);
            let _ = self.db.delete_unlinked_bookmarks_for_session(&bm_key);
            let _ = tokio::fs::remove_dir_all(session_dir).await;
            let min_mins = (min_dur_secs_pre as f64 / 60.0).ceil() as u64;
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::Finalize,
                    "finalize_discard_short",
                    format!(
                        "Đã bỏ qua nhanh video ngắn ~{}s (< ngưỡng {} phút) trước khi đóng gói MP4",
                        exact_playlist_dur, min_mins
                    ),
                )
                .channel(
                    meta.channel_id.clone(),
                    meta.channel_name.clone(),
                    meta.platform.as_str(),
                )
                .session(meta.session_id.clone()),
            );
            return Ok(Vec::new());
        }
        let (out_path, mut write_guard) = ActiveWriteGuard::reserve_unique(
            Arc::clone(&self.active_write_paths),
            |active| {
                Self::build_unique_recording_output_path_avoiding(
                    save_dir,
                    preset,
                    &template,
                    meta,
                    active,
                )
            },
        );

        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Finalize,
                "finalize_start",
                format!(
                    "Bắt đầu đóng gói Part #{} ({:.1} MB ước tính)",
                    meta.part_number,
                    bytes_hint as f64 / (1024.0 * 1024.0)
                ),
            )
            .channel(meta.channel_id.clone(), meta.channel_name.clone(), meta.platform.as_str())
            .session(meta.session_id.clone()),
        );

        let final_items = finalize_session_to_mp4_with_progress_from(
            ffmpeg,
            session_dir,
            &out_path,
            Some(&mut write_guard),
            on_progress,
            Some(meta.min_segment_num),
        )
        .await?;
        if final_items.is_empty() {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Finalize,
                    "finalize_empty",
                    "Không có phân đoạn video hợp lệ nào để tạo MP4 (0 segment)".to_string(),
                )
                .channel(meta.channel_id.clone(), meta.channel_name.clone(), meta.platform.as_str())
                .session(meta.session_id.clone())
                .error_code("FINALIZE_EMPTY_SEGMENTS")
                .duration_ms(started_inst.elapsed().as_millis() as i64),
            );
            return Ok(Vec::new());
        }

        let min_dur_secs = self.settings.read_unpoisoned().min_recording_duration_secs;
        let mut discarded_short_count = 0usize;
        let mut inserted = Vec::with_capacity(final_items.len());
        for (idx, item) in final_items.into_iter().enumerate() {
            let final_path = item.path;
            let final_size = if item.file_size_bytes > 0 {
                item.file_size_bytes
            } else if idx == 0 {
                bytes_hint
            } else {
                0
            };
            let final_name = final_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "recording.mp4".to_string());

            // Use ffprobe's real duration directly when available so short 1-3s clips
            // are not inflated to coarse 4s segment multiples.
            let duration_secs = if item.duration_secs > 0 {
                item.duration_secs
            } else {
                dur_secs_hint.max(1)
            };
            if enforce_min_duration && min_dur_secs > 0 && duration_secs < min_dur_secs {
                let _ = tokio::fs::remove_file(&final_path).await;
                discarded_short_count += 1;
                let min_mins = (min_dur_secs as f64 / 60.0).ceil() as u64;
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::Finalize,
                        "finalize_discard_short",
                        format!(
                            "Đã bỏ qua video ngắn {}s (< ngưỡng {} phút): {}",
                            duration_secs, min_mins, final_name
                        ),
                    )
                    .channel(meta.channel_id.clone(), meta.channel_name.clone(), meta.platform.as_str())
                    .session(meta.session_id.clone()),
                );
                continue;
            }
            let resolution = (item.height > 0)
                .then(|| format!("{}p", item.height))
                .or_else(|| meta.resolved_resolution.clone());

            let entry = RecordingEntry {
                id: Uuid::new_v4().to_string(),
                channel_id: meta.channel_id.clone(),
                channel_name: meta.channel_name.clone(),
                platform: meta.platform,
                streamer_slug: meta.streamer_slug.clone(),
                file_path: final_path.to_string_lossy().to_string(),
                file_name: final_name,
                part_number: meta.part_number.saturating_add(inserted.len() as u32),
                duration_secs,
                file_size_bytes: final_size,
                resolution,
                started_at: meta.started_at.clone(),
                ended_at: ended_at_iso.clone(),
                is_edited: false,
                is_external: false,
                is_pinned: false,
                stream_title: meta.stream_title.clone(),
                peak_viewers: meta.peak_viewers,
                cloud_synced_at: None,
                cloud_remote_path: None,
            };

            self.db.insert_recording(&entry)?;
            {
                let app_data_dir = self.app_data_dir.clone();
                let ffmpeg_clone = ffmpeg.to_path_buf();
                let thumb_sem = Arc::clone(&self.thumb_semaphore);
                let thumb_locks = Arc::clone(&self.thumb_locks);
                let rec_id = entry.id.clone();
                let video_path = final_path;
                let dur = entry.duration_secs;
                tokio::spawn(async move {
                    let _ = crate::preview_server::ensure_recording_thumbnail(
                        &app_data_dir,
                        &ffmpeg_clone,
                        &thumb_sem,
                        &thumb_locks,
                        &rec_id,
                        &video_path,
                        dur,
                    )
                    .await;
                });
            }
            inserted.push(entry);
        }

        let bm_key = crate::live_clips::bookmark_session_key(&meta.session_id, meta.part_number);
        if let Some(first_kept) = inserted.first() {
            let _ = self
                .db
                .link_session_bookmarks_to_recording(&bm_key, &first_kept.id);
        } else if discarded_short_count > 0 {
            let _ = self.db.delete_unlinked_bookmarks_for_session(&bm_key);
        }

        if meta.channel_id != "recovered" && !inserted.is_empty() {
            let highest = meta.part_number.saturating_add((inserted.len() - 1) as u32);
            self.update_channel_state(&meta.channel_id, |ch| {
                if highest > ch.current_part {
                    ch.current_part = highest;
                }
            });
        }

        if let Some(a) = app {
            self.emit_recordings(a);
        }

        if inserted.is_empty() && discarded_short_count > 0 {
            return Ok(Vec::new());
        }

        let total_out_bytes: u64 = inserted.iter().map(|r| r.file_size_bytes).sum();
        let file_names = inserted
            .iter()
            .map(|r| r.file_name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Finalize,
                "finalize_done",
                format!(
                    "Đóng gói hoàn tất {} file ({:.1} MB): {}",
                    inserted.len(),
                    total_out_bytes as f64 / (1024.0 * 1024.0),
                    file_names
                ),
            )
            .channel(meta.channel_id.clone(), meta.channel_name.clone(), meta.platform.as_str())
            .session(meta.session_id.clone())
            .duration_ms(started_inst.elapsed().as_millis() as i64),
        );

        if emit_finished_notification && meta.channel_id != "recovered" && !inserted.is_empty() {
            if let Some(a) = app {
                if let Some(core_state) = a.try_state::<Arc<AppCore>>() {
                    let total_dur: u64 = inserted.iter().map(|r| r.duration_secs).sum();
                    let primary_snap = inserted.first().map(|r| {
                        crate::preview_server::recording_thumbnail_path(&self.app_data_dir, &r.id)
                    });
                    let fallback_snap = self.resolve_channel_avatar_path(&meta.channel_id);
                    dispatch_notification(
                        core_state.inner().clone(),
                        NotificationPayload {
                            kind: NotificationEventKind::RecordingFinished,
                            channel_id: Some(meta.channel_id.clone()),
                            channel_name: meta.channel_name.clone(),
                            platform: Some(meta.platform),
                            is_adult: meta.platform.is_adult(),
                            headline: format!("Hoàn tất ghi hình Part #{}", meta.part_number),
                            body: file_names,
                            stream_title: meta.stream_title.clone(),
                            resolution: inserted.first().and_then(|r| r.resolution.clone()),
                            duration_secs: Some(total_dur),
                            file_size_bytes: Some(total_out_bytes),
                            snapshot_path: primary_snap,
                            snapshot_fallback_path: fallback_snap,
                            snapshot_wait_secs: 5,
                            actions: NotificationActionMode::None,
                        },
                    );
                }
            }
        }

        Ok(inserted)
    }

    pub async fn recover_orphaned_sessions(&self, app: Option<&AppHandle>) -> usize {
        let _recovery_guard = self.recovery_lock.lock().await;
        let settings = self.settings.read_unpoisoned().clone();
        let temp_roots = settings.all_temp_roots();
        let mut candidate_dirs: Vec<(String, PathBuf)> = Vec::new();
        for root in &temp_roots {
            let tmp_root = root.join(".tmp_sessions");
            if !tmp_root.is_dir() {
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(&tmp_root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    let session_id = entry.file_name().to_string_lossy().to_string();
                    candidate_dirs.push((session_id, path));
                }
            }
        }
        if candidate_dirs.is_empty() {
            return 0;
        }

        let Some(ffmpeg) = resolve_ffmpeg_path(&settings, &self.app_data_dir) else {
            return 0;
        };

        let mut active_session_ids: HashSet<String> = {
            let lock = self.sessions.lock().await;
            lock.values().map(|s| s.session_id.clone()).collect()
        };
        {
            let fin = self.finalizing_sessions.lock().await;
            active_session_ids.extend(fin.iter().cloned());
        }
        {
            let starting = self.starting_session_ids.lock().await;
            active_session_ids.extend(starting.iter().cloned());
        }

        candidate_dirs.retain(|(sid, _)| !active_session_ids.contains(sid));
        if candidate_dirs.is_empty() {
            return 0;
        }

        let mut recovered_count: usize = 0;
        for (session_id, session_dir) in candidate_dirs {
            // Re-check active and finalizing sessions before touching each folder
            {
                let lock = self.sessions.lock().await;
                if lock.values().any(|s| s.session_id == session_id) {
                    continue;
                }
            }
            {
                let fin = self.finalizing_sessions.lock().await;
                if fin.contains(&session_id) {
                    continue;
                }
            }
            {
                let starting = self.starting_session_ids.lock().await;
                if starting.contains(&session_id) {
                    continue;
                }
            }

            // Rescue any non-empty seg_00000.ts.tmp BEFORE deciding whether the orphan dir is empty.
            let _ = promote_orphaned_tmp_segments(&session_dir);
            let (bytes_before, est_dur, seg_count) = get_session_metrics(&session_dir);
            if seg_count == 0 || bytes_before == 0 {
                let _ = tokio::fs::remove_dir_all(&session_dir).await;
                continue;
            }

            let _finalize_permit = self.finalize_gate.acquire().await;

            let (earliest_utc, latest_utc) = infer_session_time_bounds(&session_dir);
            let mut meta = read_session_meta(&session_dir).unwrap_or_else(|| SessionRecoveryMeta {
                session_id: session_id.clone(),
                channel_id: "recovered".to_string(),
                channel_name: "Recovered".to_string(),
                platform: Platform::Generic,
                streamer_slug: "recovered".to_string(),
                part_number: 1,
                started_at: earliest_utc.to_rfc3339(),
                resolved_resolution: None,
                stream_title: None,
                peak_viewers: None,
                min_segment_num: 0,
            });
            let playlist_dur = read_playlist_duration_secs_from(&session_dir, meta.min_segment_num);
            let dur_secs = playlist_dur.max(est_dur);

            // Refresh channel display name if channel still exists in DB/memory
            if meta.channel_id != "recovered" {
                let ch_opt = {
                    let map = self.channels.read_unpoisoned();
                    map.get(&meta.channel_id).cloned()
                };
                if let Some(ch) = ch_opt {
                    meta.channel_name = ch.display_name;
                    meta.platform = ch.platform;
                    meta.streamer_slug = ch.streamer_slug;
                }
            }

            match self
                .finalize_session_dir_and_record(
                    app,
                    &ffmpeg,
                    &settings.save_dir,
                    &session_dir,
                    &meta,
                    dur_secs,
                    bytes_before,
                    latest_utc.to_rfc3339(),
                    None,
                    !settings.min_duration_skip_split_and_recovery,
                    false,
                )
                .await
            {
                Ok(entries) if !entries.is_empty() => {
                    recovered_count += entries.len();
                    if let Some(a) = app {
                        if let Some(core_state) = a.try_state::<Arc<AppCore>>() {
                            for rec in &entries {
                                crate::cloud_sync::maybe_trigger_post_recording_pipeline(
                                    core_state.inner().clone(),
                                    a.clone(),
                                    rec.clone(),
                                );
                            }
                        }
                    }
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Info,
                            crate::activity_log::LogCategory::Finalize,
                            "orphan_recovery_ok",
                            format!(
                                "Đã khôi phục {} file từ phiên bị gián đoạn trước đó",
                                entries.len()
                            ),
                        )
                        .channel(meta.channel_id.clone(), meta.channel_name.clone(), meta.platform.as_str())
                        .session(session_id.clone()),
                    );
                }
                Ok(_) => {}
                Err(err) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Error,
                            crate::activity_log::LogCategory::Finalize,
                            "orphan_recovery_fail",
                            format!("Khôi phục phiên treo {} thất bại: {}", session_id, err),
                        )
                        .channel(meta.channel_id.clone(), meta.channel_name.clone(), meta.platform.as_str())
                        .session(session_id.clone())
                        .error_code("ORPHAN_RECOVERY_FAIL")
                        .details(err),
                    );
                }
            }
        }

        if recovered_count > 0 {
            self.invalidate_save_dir_bytes_cache().await;
            let used_after = query_save_dir_video_bytes_async(&settings.save_dir).await;
            {
                let mut eng = self.engine_status.write_unpoisoned();
                eng.save_dir_used_bytes = used_after;
            }
            if let Some(a) = app {
                self.emit_state(a);
            }
        }

        recovered_count
    }

    pub async fn build_cleaner_context(&self) -> CleanerContext {
        let (save_dir, temp_roots) = {
            let s = self.settings.read_unpoisoned();
            (s.save_dir.clone(), s.all_temp_roots())
        };
        let mut active_session_ids: HashSet<String> = {
            let lock = self.sessions.lock().await;
            lock.values().map(|s| s.session_id.clone()).collect()
        };
        {
            let fin = self.finalizing_sessions.lock().await;
            active_session_ids.extend(fin.iter().cloned());
        }
        {
            let starting = self.starting_session_ids.lock().await;
            active_session_ids.extend(starting.iter().cloned());
        }
        let export_active = self.editor_export_queue.has_active_work().await;
        let analysis_active = self.editor_analysis_semaphore.available_permits() < 2;
        let mem_channel_ids: HashSet<String> = {
            let map = self.channels.read_unpoisoned();
            map.keys().cloned().collect()
        };
        let (valid_recording_ids, valid_channel_ids) =
            collect_valid_ids_from_db(&self.db, mem_channel_ids);
        let locked_thumb_ids = collect_locked_thumb_ids(&self.thumb_locks).await;

        CleanerContext {
            save_dir,
            temp_roots,
            app_data_dir: self.app_data_dir.clone(),
            active_session_ids,
            export_active,
            analysis_active,
            valid_recording_ids,
            valid_channel_ids,
            locked_thumb_ids,
        }
    }

    pub async fn scan_system_junk(&self) -> JunkScanReport {
        let ctx = self.build_cleaner_context().await;
        tokio::task::spawn_blocking(move || scan_junk_blocking(&ctx))
            .await
            .unwrap_or_else(|_| JunkScanReport {
                scanned_at: Utc::now().to_rfc3339(),
                categories: Vec::new(),
                total_bytes: 0,
                total_files: 0,
                active_recordings_skipped: 0,
                active_export_skipped: false,
            })
    }

    pub async fn clean_system_junk(
        &self,
        app: Option<&AppHandle>,
        req: CleanJunkRequest,
        smart_auto: bool,
    ) -> CleanJunkResult {
        let ctx = self.build_cleaner_context().await;
        let res = tokio::task::spawn_blocking(move || clean_junk_blocking(&ctx, &req, smart_auto))
            .await
            .unwrap_or_else(|_| CleanJunkResult {
                cleaned_at: Utc::now().to_rfc3339(),
                removed_files: 0,
                removed_dirs: 0,
                freed_bytes: 0,
                removed_proxy_paths: Vec::new(),
                remaining: JunkScanReport {
                    scanned_at: Utc::now().to_rfc3339(),
                    categories: Vec::new(),
                    total_bytes: 0,
                    total_files: 0,
                    active_recordings_skipped: 0,
                    active_export_skipped: false,
                },
            });

        if !res.removed_proxy_paths.is_empty() {
            purge_deleted_editor_media_tokens(&self.editor_media, &res.removed_proxy_paths);
            if let Some(a) = app {
                let _ = a.emit("editor-proxies-cleared", &res.removed_proxy_paths);
            }
        }

        if res.removed_files > 0 || res.removed_dirs > 0 {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::Library,
                    if smart_auto { "auto_cleanup" } else { "manual_cleanup" },
                    format!(
                        "Dọn dẹp hệ thống: xóa {} file, {} thư mục, giải phóng {:.1} MB",
                        res.removed_files,
                        res.removed_dirs,
                        res.freed_bytes as f64 / (1024.0 * 1024.0)
                    ),
                ),
            );
        }

        if res.freed_bytes > 0 {
            self.invalidate_save_dir_bytes_cache().await;
            self.refresh_engine_status().await;
            if let Some(a) = app {
                self.recover_storage_full_channels(a).await;
                self.emit_state(a);
            }
        }

        res
    }

    pub async fn run_auto_cleanup_if_enabled(&self, app: Option<&AppHandle>) -> Option<CleanJunkResult> {
        let enabled = {
            let s = self.settings.read_unpoisoned();
            s.auto_cleanup_junk
        };
        if !enabled {
            return None;
        }
        Some(self.clean_system_junk(app, CleanJunkRequest::all(), true).await)
    }

    pub async fn has_active_sessions(&self) -> bool {
        let lock = self.sessions.lock().await;
        !lock.is_empty()
    }

    pub async fn active_session_count(&self) -> usize {
        let lock = self.sessions.lock().await;
        lock.len()
    }

    pub async fn finalizing_session_count(&self) -> usize {
        let lock = self.finalizing_sessions.lock().await;
        lock.len()
    }

    pub async fn shutdown_all_recordings(&self) {
        self.is_shutting_down
            .store(true, std::sync::atomic::Ordering::Release);
        let drained: Vec<ActiveSession> = {
            let mut lock = self.sessions.lock().await;
            lock.drain().map(|(_, s)| s).collect()
        };
        let count = drained.len();
        if !drained.is_empty() {
            futures_util::future::join_all(drained.into_iter().map(|mut session| async move {
                if let Some(mut rx) = session.stop_done_rx.take() {
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(7), async {
                        while !*rx.borrow_and_update() {
                            if rx.changed().await.is_err() {
                                break;
                            }
                        }
                    })
                    .await;
                }
                // Cancel HLS relays first so FFmpeg stdin 'q' is not blocked on HTTP read timeout.
                self.cancel_hls_relays(&session.relay_tokens);
                if let Some(child) = session.child.take() {
                    graceful_stop_session_processes(
                        child,
                        session.stdin.take(),
                        session.feeder_child.take(),
                    )
                    .await;
                } else if let Some(mut feeder) = session.feeder_child.take() {
                    crate::tools::kill_process_tree(&mut feeder).await;
                }
                self.release_hls_relays(&session.relay_tokens);
            }))
            .await;
        }
        // Wait for any in-flight spawns or finalizations to finish cleanly (matches exit budget)
        let wait_deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
        while std::time::Instant::now() < wait_deadline {
            let starting_empty = self.starting_channels.lock().await.is_empty();
            let finalizing_empty = self.finalizing_sessions.lock().await.is_empty();
            if starting_empty && finalizing_empty {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        if count > 0 {
            crate::logger::info(&format!(
                "Gracefully stopped {} active recording(s) on app exit; remux deferred to next startup recovery.",
                count
            ));
        }
    }

    pub async fn shutdown_everything(&self) {
        self.is_shutting_down
            .store(true, std::sync::atomic::Ordering::Release);
        self.shutdown_once
            .get_or_init(|| async {
                self.notif_wake_notify.notify_waiters();
                self.editor_export_queue.cancel_all().await;
                {
                    let map = self.editor_analysis_cancels.lock().await;
                    for (_, tx) in map.values() {
                        let _ = tx.send(true);
                    }
                }
                let (_, _, _) = tokio::join!(
                    self.cloud_upload_queue.cancel_all_and_wait(3_500),
                    self.vod_download_queue.cancel_all_and_wait(3_500),
                    self.quick_merge_manager.cancel_all_and_wait(3_500),
                );
                self.shutdown_all_recordings().await;
                let export_deadline =
                    std::time::Instant::now() + std::time::Duration::from_secs(3);
                while std::time::Instant::now() < export_deadline {
                    let export_idle = !self.editor_export_queue.has_active_work().await;
                    let analysis_idle = self.editor_analysis_cancels.lock().await.is_empty();
                    if export_idle && analysis_idle {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                crate::activity_log::flush_and_shutdown();
                self.db.checkpoint_wal();
            })
            .await;
    }

    pub fn update_channel_state<F>(&self, channel_id: &str, f: F)
    where
        F: FnOnce(&mut Channel),
    {
        let updated = {
            let mut map = self.channels.write_unpoisoned();
            if let Some(ch) = map.get_mut(channel_id) {
                f(ch);
                Some(ch.clone())
            } else {
                None
            }
        };
        if let Some(ch) = updated {
            // Use UPDATE-only so a concurrent background state update can NEVER resurrect
            // a channel that was just deleted by the user.
            if let Err(e) = self.db.update_channel_existing(&ch) {
                crate::logger::error(&format!(
                    "Failed to persist channel state for {}: {}",
                    channel_id, e
                ));
            }
        }
    }

    pub fn update_channel_runtime_only<F>(&self, channel_id: &str, f: F) -> bool
    where
        F: FnOnce(&mut Channel),
    {
        let mut map = self.channels.write_unpoisoned();
        if let Some(ch) = map.get_mut(channel_id) {
            f(ch);
            true
        } else {
            false
        }
    }

    pub async fn trigger_channel_screenshot(
        &self,
        app: &AppHandle,
        channel_id: &str,
        force: bool,
    ) -> Result<(), String> {
        {
            let mut in_flight = self.screenshot_in_flight.lock().await;
            if in_flight.contains(channel_id) {
                return Ok(());
            }
            in_flight.insert(channel_id.to_string());
        }

        let res = self
            .run_channel_screenshot_inner(app, channel_id, force)
            .await;

        {
            let mut in_flight = self.screenshot_in_flight.lock().await;
            in_flight.remove(channel_id);
        }

        res
    }

    async fn run_channel_screenshot_inner(
        &self,
        _app: &AppHandle,
        channel_id: &str,
        force: bool,
    ) -> Result<(), String> {
        let Ok(_permit) = self.screenshot_semaphore.acquire().await else {
            return Err("Không lấy được slot chụp ảnh.".to_string());
        };

        let settings = self.settings.read_unpoisoned().clone();
        let ffmpeg_path = resolve_ffmpeg_path(&settings, &self.app_data_dir)
            .ok_or_else(|| "Chưa tìm thấy FFmpeg để chụp ảnh.".to_string())?;

        let (session_id, session_dir, last_seg, highest_seg_hint) = {
            let sessions = self.sessions.lock().await;
            let Some(sess) = sessions.get(channel_id) else {
                return Err("Kênh hiện không ghi hình.".to_string());
            };
            (
                sess.session_id.clone(),
                sess.session_dir.clone(),
                sess.last_screenshot_segment.clone(),
                (sess.metrics_tracker.next_seg_num > 0)
                    .then(|| sess.metrics_tracker.next_seg_num.saturating_sub(1)),
            )
        };

        let Some((seg_name, seg_path)) = find_latest_segment_fast(&session_dir, highest_seg_hint)
        else {
            if force {
                return Err("Đang chờ hoàn thành phân đoạn video đầu tiên (4 giây)...".to_string());
            }
            return Ok(());
        };

        if !force && last_seg.as_deref() == Some(seg_name.as_str()) {
            return Ok(());
        }

        capture_latest_segment_snapshot(&ffmpeg_path, &session_dir, &seg_path).await?;

        let captured_at = Utc::now();
        let captured_str = captured_at.to_rfc3339();
        let mut still_same_session = false;
        {
            let mut sessions = self.sessions.lock().await;
            if let Some(sess) = sessions.get_mut(channel_id) {
                if sess.session_id == session_id {
                    sess.last_screenshot_segment = Some(seg_name);
                    sess.last_screenshot_attempt_at = Some(captured_at);
                    still_same_session = true;
                }
            }
        }

        if still_same_session {
            let updated = self.update_channel_runtime_only(channel_id, |ch| {
                if ch.active_session_id.as_deref() == Some(session_id.as_str()) {
                    ch.last_screenshot_at = Some(captured_str);
                }
            });
            if updated {
                self.emit_state_throttled();
            }
        }

        Ok(())
    }
}

pub fn spawn_monitor_loop(core: Arc<AppCore>, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Register notified future BEFORE checking flag to prevent lost-wakeup race.
        let notified = core.recovery_done.notified();
        tokio::pin!(notified);
        if !core
            .recovery_completed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(15), notified).await;
        }
        let mut last_disk_check_at = std::time::Instant::now();
        let mut last_folder_check_at = std::time::Instant::now();
        let mut last_library_sync_at = std::time::Instant::now();
        let mut last_scratch_guard_at = std::time::Instant::now();
        loop {
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                _ = core.wake_notify.notified() => {}
            }

            // 1. Check active sessions: process exit, stall watchdog, real-time relay 403/404 & live metrics
            const RECORDING_STALL_TIMEOUT_SECS: i64 = 40;
            const RECORDING_INITIAL_STALL_TIMEOUT_SECS: i64 = 65;
            const RELAY_DENIED_TRIGGER_THRESHOLD: u32 = 3;
            let mut unexpected_exits: Vec<(String, String, Option<String>, Option<i32>)> = Vec::new();
            let mut fatal_zero_byte_exits: Vec<(String, String, Option<String>, Option<i32>)> = Vec::new();
            let mut exited_feeders: Vec<tokio::process::Child> = Vec::new();
            let mut relay_verify_targets: Vec<(String, String)> = Vec::new();
            type StalledSessionItem = (
                String,
                String,
                tokio::process::Child,
                Option<tokio::process::ChildStdin>,
                Option<tokio::process::Child>,
                Vec<String>,
                Option<String>,
                tokio::sync::watch::Sender<bool>,
            );
            let mut stalled_sessions: Vec<StalledSessionItem> = Vec::new();
            let mut committed_parts: Vec<(String, u32)> = Vec::new();
            let mut expired_grace: Vec<(String, ChannelStatus, String)> = Vec::new();
            type MetricUpdate = (String, u64, u64, Option<String>, Option<String>);
            let mut metrics_updates: Vec<MetricUpdate> = Vec::new();

            let grace_secs = core.settings.read_unpoisoned().grace_period_secs;
            let (default_ss_enabled, default_ss_interval) = {
                let s = core.settings.read_unpoisoned();
                (
                    s.live_screenshot_enabled,
                    s.live_screenshot_interval_secs.clamp(4, 3600),
                )
            };
            let channel_ss_prefs: HashMap<String, (bool, u64)> = {
                let map = core.channels.read_unpoisoned();
                map.iter()
                    .map(|(id, ch)| {
                        let en = ch
                            .screenshot_enabled_override
                            .unwrap_or(default_ss_enabled);
                        let iv = ch
                            .screenshot_interval_override
                            .unwrap_or(default_ss_interval)
                            .clamp(4, 3600);
                        (id.clone(), (en, iv))
                    })
                    .collect()
            };
            let mut due_screenshots: Vec<String> = Vec::new();
            type DueAutoSplit = (
                String,
                String,
                PathBuf,
                u32,
                u32,
                u32,
                DateTime<Utc>,
                Option<String>,
                Option<String>,
                Option<u64>,
            );
            let mut due_splits: Vec<DueAutoSplit> = Vec::new();
            let now = Utc::now();

            let (global_split_mins, global_split_mb) = {
                let s = core.settings.read_unpoisoned();
                (s.auto_split_max_minutes, s.auto_split_max_mb)
            };
            let channel_split_prefs: HashMap<String, (u64, u64)> = {
                let map = core.channels.read_unpoisoned();
                map.iter()
                    .map(|(id, ch)| {
                        let mins = ch.auto_split_max_minutes_override.unwrap_or(global_split_mins);
                        let mb = ch.auto_split_max_mb_override.unwrap_or(global_split_mb);
                        (id.clone(), (mins, mb))
                    })
                    .collect()
            };

            let session_snapshots: Vec<(String, PathBuf, SessionMetricsTracker)> = {
                let sessions = core.sessions.lock().await;
                sessions
                    .iter()
                    .map(|(cid, sess)| {
                        (
                            cid.clone(),
                            sess.session_dir.clone(),
                            sess.metrics_tracker.clone(),
                        )
                    })
                    .collect()
            };
            let active_count = session_snapshots.len();
            let metrics_map: HashMap<String, (u64, u64, u32, u64, SessionMetricsTracker)> =
                if session_snapshots.is_empty() {
                    HashMap::new()
                } else {
                    tokio::task::spawn_blocking(move || {
                        session_snapshots
                            .into_iter()
                            .map(|(cid, dir, mut tracker)| {
                                let (bytes, dur, seg_cnt, progress_bytes) =
                                    update_session_metrics_incremental(&dir, &mut tracker);
                                (cid, (bytes, dur, seg_cnt, progress_bytes, tracker))
                            })
                            .collect()
                    })
                    .await
                    .unwrap_or_default()
                };

            {
                let mut sessions = core.sessions.lock().await;
                for (cid, sess) in sessions.iter_mut() {
                    let (bytes, dur, _, progress_bytes) = match metrics_map.get(cid) {
                        Some((b, d, cnt, pb, updated_tracker)) => {
                            sess.metrics_tracker = updated_tracker.clone();
                            (*b, *d, *cnt, *pb)
                        }
                        None => (sess.last_recorded_bytes, 0, 0, sess.last_progress_bytes),
                    };
                    // Only reset zero-byte exit counter and grace deadline when an ACTUAL completed
                    // `.ts` segment grows (`bytes > last_recorded_bytes`). Growth in `.ts.tmp`
                    // only feeds the stall watchdog so failing <4s loops cannot spin forever.
                    if bytes > sess.last_recorded_bytes {
                        sess.last_recorded_bytes = bytes;
                        sess.last_progress_bytes = sess.last_progress_bytes.max(progress_bytes);
                        sess.last_progress_at = now;
                        sess.consecutive_zero_byte_exits = 0;
                        sess.offline_or_private_streak = 0;
                        sess.grace_deadline = None;
                        sess.grace_reason = None;
                        sess.grace_target_status = None;
                        sess.feeder_exited_at = None;
                    } else if progress_bytes > sess.last_progress_bytes {
                        sess.last_progress_bytes = progress_bytes;
                        sess.last_progress_at = now;
                        sess.feeder_exited_at = None;
                    }
                    // Poll yt-dlp feeder exit so grandchild processes holding stdout open cannot stall 40-65s.
                    let feeder_dead_and_idle = if let Some(ref mut feeder) = sess.feeder_child {
                        match feeder.try_wait() {
                            Ok(Some(_)) => {
                                let exited_at = *sess.feeder_exited_at.get_or_insert(now);
                                (now - exited_at).num_seconds() >= 6
                                    && (now - sess.last_progress_at).num_seconds() >= 6
                            }
                            _ => false,
                        }
                    } else {
                        false
                    };
                    if bytes > 0 && !sess.part_committed {
                        sess.part_committed = true;
                        committed_parts.push((cid.clone(), sess.part_number));
                    }

                    if let Some(ref mut child) = sess.child {
                        match child.try_wait() {
                            Ok(Some(exit_status)) => {
                                sess.child = None;
                                sess.stdin = None;
                                if let Some(feeder) = sess.feeder_child.take() {
                                    exited_feeders.push(feeder);
                                }
                                if !sess.stop_requested_by_user {
                                    let exit_code = exit_status.code();
                                    let ff_err = summarize_session_stderr(
                                        &sess.recent_stderr,
                                        &sess.feeder_stderr,
                                    );
                                    if bytes == 0 {
                                        sess.consecutive_zero_byte_exits =
                                            sess.consecutive_zero_byte_exits.saturating_add(1);
                                    }
                                    if bytes == 0 && sess.consecutive_zero_byte_exits >= 3 {
                                        fatal_zero_byte_exits.push((
                                            cid.clone(),
                                            sess.session_id.clone(),
                                            ff_err,
                                            exit_code,
                                        ));
                                    } else {
                                        if sess.grace_deadline.is_none() {
                                            sess.grace_deadline =
                                                Some(now + Duration::seconds(grace_secs as i64));
                                        }
                                        sess.grace_reason = ff_err.clone();
                                        unexpected_exits.push((
                                            cid.clone(),
                                            sess.session_id.clone(),
                                            ff_err,
                                            exit_code,
                                        ));
                                    }
                                }
                            }
                            Ok(None) => {
                                // Still running — check if FFmpeg stalled with zero new bytes,
                                // or hit an expired HLS decryption key (e.g. HTTP 403 key).
                                let elapsed_stall = (now - sess.last_progress_at).num_seconds();
                                let has_key_403 = elapsed_stall >= 10
                                    && sess
                                        .recent_stderr
                                        .lock()
                                        .ok()
                                        .map(|lines| {
                                            lines.iter().rev().take(20).any(|l| {
                                                let lower = l.to_ascii_lowercase();
                                                lower.contains("unable to open key file")
                                                    && (lower.contains("403")
                                                        || lower.contains("forbidden"))
                                            })
                                        })
                                        .unwrap_or(false);
                                let stall_limit = if sess.last_progress_bytes == 0 {
                                    RECORDING_INITIAL_STALL_TIMEOUT_SECS
                                } else {
                                    RECORDING_STALL_TIMEOUT_SECS
                                };
                                if !sess.stop_requested_by_user
                                    && (has_key_403 || feeder_dead_and_idle || elapsed_stall >= stall_limit)
                                {
                                    let ff_err = if has_key_403 {
                                        Some(
                                            "Key mã hóa HLS hết hạn (403) — đang lấy key mới..."
                                                .to_string(),
                                        )
                                    } else if feeder_dead_and_idle {
                                        Some(
                                            "Tiến trình yt-dlp pipe đã thoát — đang nối lại..."
                                                .to_string(),
                                        )
                                    } else {
                                        summarize_session_stderr(
                                            &sess.recent_stderr,
                                            &sess.feeder_stderr,
                                        )
                                    };
                                    if bytes == 0 {
                                        sess.consecutive_zero_byte_exits =
                                            sess.consecutive_zero_byte_exits.saturating_add(1);
                                    }
                                    if bytes == 0 && sess.consecutive_zero_byte_exits >= 3 {
                                        // Leave child/stdin/feeder inside `sess` so `enqueue_finalize_session`
                                        // stops them cleanly BEFORE releasing relays and touching `session_dir`.
                                        fatal_zero_byte_exits.push((
                                            cid.clone(),
                                            sess.session_id.clone(),
                                            ff_err,
                                            None,
                                        ));
                                    } else if let Some(hung_child) = sess.child.take() {
                                        let hung_stdin = sess.stdin.take();
                                        let hung_feeder = sess.feeder_child.take();
                                        let relay_tokens = sess.relay_tokens.clone();
                                        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
                                        sess.stop_in_flight = true;
                                        sess.stop_done_rx = Some(stop_rx);
                                        if sess.grace_deadline.is_none() {
                                            sess.grace_deadline =
                                                Some(now + Duration::seconds(grace_secs as i64));
                                        }
                                        sess.grace_reason = ff_err
                                            .clone()
                                            .or_else(|| Some("Luồng bị đứng".to_string()));
                                        stalled_sessions.push((
                                            cid.clone(),
                                            sess.session_id.clone(),
                                            hung_child,
                                            hung_stdin,
                                            hung_feeder,
                                            relay_tokens,
                                            ff_err,
                                            stop_tx,
                                        ));
                                    }
                                } else if !sess.stop_requested_by_user {
                                    // Stripchat #EXT-X-MOUFLON detected by HLS relay -> switch to YtDlpPipe promptly
                                    if sess.transport == RecordingTransport::HlsRelay
                                        && core.any_relay_mouflon_protected(&sess.relay_tokens)
                                    {
                                        if let Some(hung_child) = sess.child.take() {
                                            let hung_stdin = sess.stdin.take();
                                            let hung_feeder = sess.feeder_child.take();
                                            let relay_tokens = sess.relay_tokens.clone();
                                            let (stop_tx, stop_rx) =
                                                tokio::sync::watch::channel(false);
                                            sess.stop_in_flight = true;
                                            sess.stop_done_rx = Some(stop_rx);
                                            if sess.grace_deadline.is_none() {
                                                sess.grace_deadline = Some(
                                                    now + Duration::seconds(grace_secs as i64),
                                                );
                                            }
                                            sess.grace_reason = Some(
                                                "Luồng Stripchat có mã hóa Mouflon — chuyển sang yt-dlp pipe"
                                                    .to_string(),
                                            );
                                            stalled_sessions.push((
                                                cid.clone(),
                                                sess.session_id.clone(),
                                                hung_child,
                                                hung_stdin,
                                                hung_feeder,
                                                relay_tokens,
                                                Some("EXT-X-MOUFLON".to_string()),
                                                stop_tx,
                                            ));
                                        }
                                    } else {
                                    // Real-time HLS relay 403/404/401/406/451 signal -> fast room-status check (~3-4s)
                                    let denied_count = core.max_relay_playlist_denied(&sess.relay_tokens);
                                    if denied_count >= RELAY_DENIED_TRIGGER_THRESHOLD {
                                        let verify_due = sess
                                            .last_relay_verify_at
                                            .map(|t| (now - t).num_seconds() >= 10)
                                            .unwrap_or(true);
                                        if verify_due {
                                            sess.last_relay_verify_at = Some(now);
                                            relay_verify_targets
                                                .push((cid.clone(), sess.session_id.clone()));
                                        }
                                    }
                                    }

                                    if let Some(&(ss_enabled, ss_interval)) =
                                        channel_ss_prefs.get(cid)
                                    {
                                        if ss_enabled {
                                            let adaptive_interval = if active_count > 25 {
                                                ss_interval.max(45)
                                            } else if active_count > 12 {
                                                ss_interval.max(30)
                                            } else {
                                                ss_interval
                                            };
                                            let wait_secs = if sess.last_screenshot_segment.is_none() {
                                                4
                                            } else {
                                                adaptive_interval as i64
                                            };
                                            let is_due = match sess.last_screenshot_attempt_at {
                                                None => true,
                                                Some(last_at) => {
                                                    now >= last_at + Duration::seconds(wait_secs)
                                                }
                                            };
                                            if is_due {
                                                sess.last_screenshot_attempt_at = Some(now);
                                                due_screenshots.push(cid.clone());
                                            }
                                        }
                                    }

                                    // Zero-drop Auto-Split rollover check (uses O(1) incremental metrics — zero sync fs inside sessions lock)
                                    if !sess.split_in_flight {
                                        if let Some(&(max_mins, max_mb)) = channel_split_prefs.get(cid) {
                                            if max_mins > 0 || max_mb > 0 {
                                                let part_dur_secs = (now - sess.split_started_at).num_seconds().max(0) as u64;
                                                let target_split_secs = compute_staggered_split_secs(&sess.session_id, max_mins);
                                                let dur_hit = max_mins > 0 && part_dur_secs >= target_split_secs;
                                                let mb_hit = max_mb > 0
                                                    && sess.metrics_tracker.current_part_bytes
                                                        >= max_mb.saturating_mul(1024 * 1024);
                                                if dur_hit || mb_hit {
                                                    if let Some(highest) = sess.metrics_tracker.highest_seg_num {
                                                        if highest > sess.split_start_seg.saturating_add(1) {
                                                            sess.split_in_flight = true;
                                                            due_splits.push((
                                                                cid.clone(),
                                                                sess.session_id.clone(),
                                                                sess.session_dir.clone(),
                                                                sess.part_number,
                                                                sess.split_start_seg,
                                                                highest,
                                                                sess.split_started_at,
                                                                sess.resolved_resolution.clone(),
                                                                sess.stream_title.clone(),
                                                                sess.peak_viewers,
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Err(_) => {}
                        }
                    } else if let Some(deadline) = sess.grace_deadline {
                        if now >= deadline {
                            let target_status = sess
                                .grace_target_status
                                .unwrap_or(ChannelStatus::Monitoring);
                            let detail = sess
                                .grace_reason
                                .clone()
                                .unwrap_or_else(|| "Phiên live đã kết thúc".to_string());
                            expired_grace.push((cid.clone(), target_status, detail));
                        }
                    }

                    let grace_str = sess.grace_deadline.map(|d| d.to_rfc3339());
                    metrics_updates.push((
                        cid.clone(),
                        bytes,
                        dur,
                        grace_str,
                        sess.grace_reason.clone(),
                    ));
                }
            }

            for (cid, expected_session_id) in relay_verify_targets {
                let core_cloned = Arc::clone(&core);
                let app_cloned = app.clone();
                tauri::async_runtime::spawn(async move {
                    verify_active_recording_on_relay_denied(
                        core_cloned,
                        app_cloned,
                        cid,
                        expected_session_id,
                    )
                    .await;
                });
            }

            for cid in due_screenshots {
                let core_cloned = Arc::clone(&core);
                let app_cloned = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = core_cloned
                        .trigger_channel_screenshot(&app_cloned, &cid, false)
                        .await;
                });
            }

            for (cid, active_sid, session_dir, part_num, start_seg, cut_end, part_started_at, res_label, stream_title, peak_viewers) in due_splits {
                let core_cloned = Arc::clone(&core);
                let app_cloned = app.clone();
                tauri::async_runtime::spawn(async move {
                    run_auto_split_rollover(
                        core_cloned,
                        app_cloned,
                        cid,
                        active_sid,
                        session_dir,
                        part_num,
                        start_seg,
                        cut_end,
                        part_started_at,
                        res_label,
                        stream_title,
                        peak_viewers,
                        false,
                    )
                    .await;
                });
            }

            let mut changed = !unexpected_exits.is_empty()
                || !fatal_zero_byte_exits.is_empty()
                || !stalled_sessions.is_empty()
                || !committed_parts.is_empty()
                || !expired_grace.is_empty();

            for (cid, part_num) in committed_parts {
                {
                    let mut cf = core.consecutive_record_failures.lock().await;
                    cf.remove(&cid);
                }
                core.update_channel_state(&cid, |ch| {
                    ch.current_part = part_num;
                    if ch.status == ChannelStatus::Recording {
                        ch.status_detail = Some("Đang ghi hình".to_string());
                    }
                });
            }

            for mut feeder in exited_feeders {
                tauri::async_runtime::spawn(async move {
                    crate::tools::kill_process_tree(&mut feeder).await;
                });
            }

            for (cid, sid, ff_err, exit_code) in fatal_zero_byte_exits {
                let fail_count = {
                    let mut cf = core.consecutive_record_failures.lock().await;
                    let entry = cf.entry(cid.clone()).or_insert(0);
                    *entry = entry.saturating_add(1);
                    *entry
                };
                let backoff_secs = match fail_count {
                    1 => 30i64,
                    2 => 60i64,
                    3 => 180i64,
                    _ => 300i64,
                };
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(cid.clone(), now + Duration::seconds(backoff_secs));
                }

                let is_403 = ff_err
                    .as_deref()
                    .map(|s| {
                        let l = s.to_ascii_lowercase();
                        l.contains("403") || l.contains("forbidden") || l.contains("access denied")
                    })
                    .unwrap_or(false);

                let (target_status, detail) = if is_403 {
                    (
                        ChannelStatus::RateLimited,
                        format!(
                            "CDN từ chối 403 (đã thử pipe & relay — kiểm tra Proxy/WARP, thử lại sau {}s)",
                            backoff_secs
                        ),
                    )
                } else {
                    let base = match ff_err {
                        Some(ref e) => format!("Không ghi được luồng: {}", e),
                        None => "Không mở được luồng sau nhiều lần thử".to_string(),
                    };
                    (
                        ChannelStatus::Error,
                        format!("{} (thử lại sau {}s)", base, backoff_secs),
                    )
                };

                let ch_meta = {
                    let map = core.channels.read_unpoisoned();
                    map.get(&cid)
                        .map(|c| (c.display_name.clone(), c.platform.as_str().to_string()))
                };
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Error,
                        crate::activity_log::LogCategory::Recording,
                        "fatal_zero_byte_exit",
                        format!("Lỗi ghi hình 0 byte lần #{}: {}", fail_count, detail),
                    )
                    .channel_opt(
                        Some(cid.clone()),
                        ch_meta.as_ref().map(|m| m.0.clone()),
                        ch_meta.as_ref().map(|m| m.1.clone()),
                    )
                    .session(sid)
                    .error_code(if is_403 { "RECORD_CDN_403" } else { "RECORD_ZERO_BYTE_FATAL" })
                    .exit_code_opt(exit_code)
                    .details_opt(ff_err),
                );
                dispatch_notification(
                    Arc::clone(&core),
                    NotificationPayload {
                        kind: NotificationEventKind::Error,
                        channel_id: Some(cid.clone()),
                        channel_name: ch_meta
                            .as_ref()
                            .map(|m| m.0.clone())
                            .unwrap_or_else(|| "Kênh".to_string()),
                        platform: ch_meta.as_ref().map(|m| Platform::from_str_lossy(&m.1)),
                        is_adult: ch_meta
                            .as_ref()
                            .map(|m| Platform::from_str_lossy(&m.1).is_adult())
                            .unwrap_or(false),
                        headline: format!("Lỗi ghi hình nghiêm trọng (lần #{})", fail_count),
                        body: detail.clone(),
                        stream_title: None,
                        resolution: None,
                        duration_secs: None,
                        file_size_bytes: None,
                        snapshot_path: core.resolve_channel_avatar_path(&cid),
                        snapshot_fallback_path: None,
                        snapshot_wait_secs: 0,
                        actions: NotificationActionMode::None,
                    },
                );

                core.maybe_self_heal_channel_engine(&app, &cid, fail_count)
                    .await;

                core.enqueue_finalize_session(Some(app.clone()), &cid, target_status, Some(detail))
                    .await;
            }

            for (cid, sid, hung_child, hung_stdin, hung_feeder, relay_tokens, ff_err, stop_tx) in
                stalled_sessions
            {
                let deadline = now + Duration::seconds(grace_secs as i64);
                let detail = ff_err
                    .as_ref()
                    .map(|e| format!("{} — đang tự nối lại...", e))
                    .unwrap_or_else(|| "Luồng bị đứng, đang tự nối lại...".to_string());
                let ch_meta = {
                    let map = core.channels.read_unpoisoned();
                    map.get(&cid)
                        .map(|c| (c.display_name.clone(), c.platform.as_str().to_string()))
                };
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Recording,
                        "recording_stalled",
                        detail.clone(),
                    )
                    .channel_opt(
                        Some(cid.clone()),
                        ch_meta.as_ref().map(|m| m.0.clone()),
                        ch_meta.as_ref().map(|m| m.1.clone()),
                    )
                    .session(sid.clone())
                    .error_code("RECORD_STALL")
                    .details_opt(ff_err),
                );
                core.update_channel_state(&cid, |ch| {
                    ch.status = ChannelStatus::GraceWait;
                    ch.status_detail = Some(detail);
                    if ch.grace_until.is_none() {
                        ch.grace_until = Some(deadline.to_rfc3339());
                    }
                });
                {
                    // Set fallback poll after stop timeout; immediate poll fires once old FFmpeg exits cleanly.
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(cid.clone(), now + Duration::seconds(15));
                }
                let core_cloned = Arc::clone(&core);
                tauri::async_runtime::spawn(async move {
                    core_cloned.cancel_hls_relays(&relay_tokens);
                    graceful_stop_session_processes(hung_child, hung_stdin, hung_feeder).await;
                    let _ = stop_tx.send(true);
                    {
                        let mut sessions = core_cloned.sessions.lock().await;
                        if let Some(s) = sessions.get_mut(&cid) {
                            if s.session_id == sid {
                                s.stop_in_flight = false;
                                s.stop_done_rx = None;
                            }
                        }
                    }
                    core_cloned.schedule_immediate_poll(&cid).await;
                });
            }

            for (cid, sid, ff_err, exit_code) in unexpected_exits {
                let deadline = now + Duration::seconds(grace_secs as i64);
                let detail = ff_err
                    .as_ref()
                    .map(|e| format!("{} — chờ nối lại...", e))
                    .unwrap_or_else(|| "Mất luồng, đang chờ nối lại...".to_string());
                let ch_meta = {
                    let map = core.channels.read_unpoisoned();
                    map.get(&cid)
                        .map(|c| (c.display_name.clone(), c.platform.as_str().to_string()))
                };
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Recording,
                        "recording_unexpected_exit",
                        detail.clone(),
                    )
                    .channel_opt(
                        Some(cid.clone()),
                        ch_meta.as_ref().map(|m| m.0.clone()),
                        ch_meta.as_ref().map(|m| m.1.clone()),
                    )
                    .session(sid)
                    .error_code("RECORD_UNEXPECTED_EXIT")
                    .exit_code_opt(exit_code)
                    .details_opt(ff_err),
                );
                core.update_channel_state(&cid, |ch| {
                    ch.status = ChannelStatus::GraceWait;
                    ch.status_detail = Some(detail);
                    if ch.grace_until.is_none() {
                        ch.grace_until = Some(deadline.to_rfc3339());
                    }
                });
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(cid, now + Duration::seconds(8));
                }
            }

            for (cid, bytes, dur, grace_str, grace_reason) in metrics_updates {
                core.update_channel_runtime_only(&cid, |ch| {
                    if ch.recorded_bytes != bytes || ch.recorded_duration_secs != dur {
                        changed = true;
                    }
                    ch.recorded_bytes = bytes;
                    ch.recorded_duration_secs = dur;
                    if ch.status == ChannelStatus::GraceWait {
                        if let Some(ref g) = grace_str {
                            ch.grace_until = Some(g.clone());
                            if let Ok(dt) = DateTime::parse_from_rfc3339(g) {
                                let rem = (dt.with_timezone(&Utc) - now).num_seconds().max(0);
                                let mins = rem / 60;
                                let secs = rem % 60;
                                let prefix = grace_reason
                                    .as_deref()
                                    .unwrap_or("Tạm gián đoạn");
                                let new_detail = Some(format!(
                                    "{}, chờ nối lại ({:02}:{:02})",
                                    prefix, mins, secs
                                ));
                                if ch.status_detail != new_detail {
                                    ch.status_detail = new_detail;
                                    changed = true;
                                }
                            }
                        }
                    }
                });
            }

            for (cid, target_status, detail) in expired_grace {
                core.enqueue_finalize_session(
                    Some(app.clone()),
                    &cid,
                    target_status,
                    Some(detail),
                )
                .await;
            }

            // 1b. SSD 120GB scratch anti-overflow guard (~15s while recording on distinct scratch_dir)
            if last_scratch_guard_at.elapsed() >= std::time::Duration::from_secs(15) {
                last_scratch_guard_at = std::time::Instant::now();
                let settings = core.settings.read_unpoisoned().clone();
                if settings.has_distinct_scratch_dir() {
                    let scratch_str = settings.effective_scratch_dir().to_string();
                    let scratch_root = PathBuf::from(&scratch_str);
                    let scratch_norm = crate::library_sync::normalize_path_key(&scratch_root);
                    let has_scratch_session = {
                        let lock = core.sessions.lock().await;
                        lock.values().any(|s| {
                            crate::library_sync::normalize_path_key(&s.session_dir)
                                .starts_with(&scratch_norm)
                        })
                    };
                    if has_scratch_session {
                        let min_scratch_bytes =
                            settings.scratch_min_free_gb.max(5).saturating_mul(1024 * 1024 * 1024);
                        let (mut free_bytes, _) = query_disk_space_async(&scratch_str).await;
                        if free_bytes > 0 && free_bytes < min_scratch_bytes {
                            // Tier 1: Evict cached preview proxies (oldest first)
                            let scratch_prune = scratch_str.clone();
                            let freed = tokio::task::spawn_blocking(move || {
                                crate::editor::prune_proxy_cache_lru(&scratch_prune, 0, &[])
                            })
                            .await
                            .unwrap_or(0);
                            if freed > 0 {
                                crate::activity_log::record(
                                    crate::activity_log::ActivityLogInput::new(
                                        crate::activity_log::LogLevel::Info,
                                        crate::activity_log::LogCategory::Library,
                                        "scratch_proxy_prune",
                                        format!(
                                            "SSD tạm còn trống {:.1} GB (< {} GB) — đã tự động dọn {:.1} MB cache Proxy",
                                            free_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                                            settings.scratch_min_free_gb.max(5),
                                            freed as f64 / (1024.0 * 1024.0)
                                        ),
                                    ),
                                );
                                free_bytes = query_disk_space_async(&scratch_str).await.0;
                            }
                            // Tier 2: Emergency Early Rollover on the largest active session on SSD
                            if free_bytes > 0 && free_bytes < min_scratch_bytes {
                                let candidate = {
                                    let mut lock = core.sessions.lock().await;
                                    let best_cid = lock
                                        .iter()
                                        .filter(|(_, s)| {
                                            !s.split_in_flight
                                                && !s.stop_requested_by_user
                                                && crate::library_sync::normalize_path_key(&s.session_dir)
                                                    .starts_with(&scratch_norm)
                                                && s.metrics_tracker
                                                    .highest_seg_num
                                                    .is_some_and(|h| h > s.split_start_seg.saturating_add(1))
                                                && (s.metrics_tracker.current_part_bytes
                                                    >= 64 * 1024 * 1024
                                                    || (s.metrics_tracker
                                                        .highest_seg_num
                                                        .is_some_and(|h| {
                                                            h >= s.split_start_seg.saturating_add(15)
                                                        })
                                                        && s.metrics_tracker.current_part_bytes
                                                            >= 16 * 1024 * 1024))
                                        })
                                        .max_by_key(|(_, s)| s.metrics_tracker.current_part_bytes)
                                        .map(|(cid, _)| cid.clone());
                                    best_cid.and_then(|cid| {
                                        let sess = lock.get_mut(&cid)?;
                                        let highest = sess.metrics_tracker.highest_seg_num?;
                                        sess.split_in_flight = true;
                                        Some((
                                            cid,
                                            sess.session_id.clone(),
                                            sess.session_dir.clone(),
                                            sess.part_number,
                                            sess.split_start_seg,
                                            highest,
                                            sess.split_started_at,
                                            sess.resolved_resolution.clone(),
                                            sess.stream_title.clone(),
                                            sess.peak_viewers,
                                            sess.metrics_tracker.current_part_bytes,
                                        ))
                                    })
                                };
                                if let Some((
                                    cid,
                                    active_sid,
                                    session_dir,
                                    part_num,
                                    start_seg,
                                    cut_end,
                                    part_started_at,
                                    res_label,
                                    stream_title,
                                    peak_viewers,
                                    part_bytes,
                                )) = candidate
                                {
                                    let (ch_name_log, ch_plat_log) = {
                                        let map = core.channels.read_unpoisoned();
                                        map.get(&cid)
                                            .map(|c| (c.display_name.clone(), c.platform.as_str().to_string()))
                                            .unwrap_or_else(|| (cid.clone(), "unknown".to_string()))
                                    };
                                    crate::activity_log::record(
                                        crate::activity_log::ActivityLogInput::new(
                                            crate::activity_log::LogLevel::Warn,
                                            crate::activity_log::LogCategory::Library,
                                            "scratch_emergency_split",
                                            format!(
                                                "SSD tạm còn trống {:.1} GB (< {} GB) — tự động tách sớm phiên {:.0} MB để giải phóng SSD",
                                                free_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                                                settings.scratch_min_free_gb.max(5),
                                                part_bytes as f64 / (1024.0 * 1024.0)
                                            ),
                                        )
                                        .channel(cid.clone(), ch_name_log, ch_plat_log),
                                    );
                                    let core_cloned = Arc::clone(&core);
                                    let app_cloned = app.clone();
                                    tauri::async_runtime::spawn(async move {
                                        run_auto_split_rollover(
                                            core_cloned,
                                            app_cloned,
                                            cid,
                                            active_sid,
                                            session_dir,
                                            part_num,
                                            start_seg,
                                            cut_end,
                                            part_started_at,
                                            res_label,
                                            stream_title,
                                            peak_viewers,
                                            true,
                                        )
                                        .await;
                                    });
                                }
                            }
                        }
                    }
                }
            }

            // 2. Disk space guard (~14s while recording) & folder usage refresh (~28s)
            if last_disk_check_at.elapsed() >= std::time::Duration::from_secs(14) {
                last_disk_check_at = std::time::Instant::now();
                let settings = core.settings.read_unpoisoned().clone();
                let active_ids: Vec<String> = {
                    let lock = core.sessions.lock().await;
                    lock.keys().cloned().collect()
                };
                if !active_ids.is_empty()
                    || last_folder_check_at.elapsed() >= std::time::Duration::from_secs(28)
                {
                    last_folder_check_at = std::time::Instant::now();
                    let (free_bytes, total_bytes) = query_disk_space_async(&settings.save_dir).await;
                    let used_bytes = query_save_dir_video_bytes_async(&settings.save_dir).await;
                    let scratch_active = settings.has_distinct_scratch_dir();
                    let (scratch_free, scratch_total) = if scratch_active {
                        query_disk_space_async(settings.effective_scratch_dir()).await
                    } else {
                        (0, 0)
                    };
                    {
                        let mut eng = core.engine_status.write_unpoisoned();
                        if eng.disk_free_bytes != free_bytes
                            || eng.disk_total_bytes != total_bytes
                            || eng.save_dir_used_bytes != used_bytes
                            || eng.scratch_dir_active != scratch_active
                            || eng.scratch_disk_free_bytes != scratch_free
                            || eng.scratch_disk_total_bytes != scratch_total
                        {
                            changed = true;
                        }
                        eng.disk_free_bytes = free_bytes;
                        eng.disk_total_bytes = total_bytes;
                        eng.save_dir_used_bytes = used_bytes;
                        eng.scratch_dir_active = scratch_active;
                        eng.scratch_disk_free_bytes = scratch_free;
                        eng.scratch_disk_total_bytes = scratch_total;
                    }
                    let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
                    let hdd_disk_full = total_bytes > 0 && free_bytes < min_bytes;
                    let scratch_critical = scratch_active
                        && scratch_total > 0
                        && scratch_free < (2 * 1024 * 1024 * 1024u64);
                    if !active_ids.is_empty() && hdd_disk_full {
                        crate::activity_log::record(
                            crate::activity_log::ActivityLogInput::new(
                                crate::activity_log::LogLevel::Error,
                                crate::activity_log::LogCategory::Library,
                                "disk_full_guard",
                                format!(
                                    "Ổ đĩa còn dưới {} GB ({} kênh đang quay bị dừng an toàn)",
                                    settings.min_free_disk_gb,
                                    active_ids.len()
                                ),
                            )
                            .error_code("DISK_FULL"),
                        );
                        dispatch_notification(
                            Arc::clone(&core),
                            NotificationPayload {
                                kind: NotificationEventKind::DiskFull,
                                channel_id: None,
                                channel_name: String::new(),
                                platform: None,
                                is_adult: false,
                                headline: "Cảnh báo: Ổ đĩa gần đầy!".to_string(),
                                body: format!(
                                    "Ổ đĩa còn dưới {} GB — đã tự động dừng an toàn {} kênh đang quay.",
                                    settings.min_free_disk_gb,
                                    active_ids.len()
                                ),
                                stream_title: None,
                                resolution: None,
                                duration_secs: None,
                                file_size_bytes: Some(free_bytes),
                                snapshot_path: None,
                                snapshot_fallback_path: None,
                                snapshot_wait_secs: 0,
                                actions: NotificationActionMode::None,
                            },
                        );
                        for cid in active_ids {
                            core.enqueue_finalize_session(
                                Some(app.clone()),
                                &cid,
                                ChannelStatus::DiskFull,
                                Some(format!(
                                    "Ổ cứng còn dưới {} GB, đã tự dừng an toàn",
                                    settings.min_free_disk_gb
                                )),
                            )
                            .await;
                        }
                        changed = true;
                    } else if !active_ids.is_empty() && scratch_critical {
                        let scratch_norm = crate::library_sync::normalize_path_key(&PathBuf::from(
                            settings.effective_scratch_dir(),
                        ));
                        let ssd_active_ids: Vec<String> = {
                            let lock = core.sessions.lock().await;
                            lock.iter()
                                .filter(|(_, s)| {
                                    crate::library_sync::normalize_path_key(&s.session_dir)
                                        .starts_with(&scratch_norm)
                                })
                                .map(|(cid, _)| cid.clone())
                                .collect()
                        };
                        if !ssd_active_ids.is_empty() {
                            crate::activity_log::record(
                                crate::activity_log::ActivityLogInput::new(
                                    crate::activity_log::LogLevel::Error,
                                    crate::activity_log::LogCategory::Library,
                                    "scratch_disk_full_guard",
                                    format!(
                                        "SSD tạm còn dưới 2 GB ({} kênh đang ghi trên SSD bị dừng an toàn)",
                                        ssd_active_ids.len()
                                    ),
                                )
                                .error_code("SCRATCH_DISK_FULL"),
                            );
                            dispatch_notification(
                                Arc::clone(&core),
                                NotificationPayload {
                                    kind: NotificationEventKind::DiskFull,
                                    channel_id: None,
                                    channel_name: String::new(),
                                    platform: None,
                                    is_adult: false,
                                    headline: "Cảnh báo: SSD tạm gần đầy!".to_string(),
                                    body: format!(
                                        "SSD tạm còn dưới 2 GB — đã tự động dừng an toàn {} kênh đang ghi trên SSD.",
                                        ssd_active_ids.len()
                                    ),
                                    stream_title: None,
                                    resolution: None,
                                    duration_secs: None,
                                    file_size_bytes: Some(scratch_free),
                                    snapshot_path: None,
                                    snapshot_fallback_path: None,
                                    snapshot_wait_secs: 0,
                                    actions: NotificationActionMode::None,
                                },
                            );
                            for cid in ssd_active_ids {
                                core.enqueue_finalize_session(
                                    Some(app.clone()),
                                    &cid,
                                    ChannelStatus::DiskFull,
                                    Some("SSD tạm còn dưới 2 GB, đã tự dừng an toàn".to_string()),
                                )
                                .await;
                            }
                            changed = true;
                        }
                    } else if free_bytes >= min_bytes.saturating_add(512 * 1024 * 1024) {
                        let disk_full_ids: Vec<String> = {
                            let map = core.channels.read_unpoisoned();
                            map.values()
                                .filter(|c| c.enabled && c.status == ChannelStatus::DiskFull)
                                .map(|c| c.id.clone())
                                .collect()
                        };
                        if !disk_full_ids.is_empty() {
                            for cid in &disk_full_ids {
                                core.update_channel_state(cid, |c| {
                                    c.status = ChannelStatus::Monitoring;
                                    c.status_detail = Some(
                                        "Dung lượng ổ cứng đã đủ, tiếp tục theo dõi...".to_string(),
                                    );
                                });
                            }
                            core.schedule_immediate_polls(&disk_full_ids).await;
                            changed = true;
                        }
                    }

                    if settings.max_folder_size_gb == 0
                        || used_bytes
                            <= settings
                                .max_folder_size_gb
                                .saturating_mul(1024 * 1024 * 1024)
                    {
                        let has_storage_full = {
                            let map = core.channels.read_unpoisoned();
                            map.values()
                                .any(|c| c.enabled && c.status == ChannelStatus::StorageFull)
                        };
                        if has_storage_full {
                            core.recover_storage_full_channels(&app).await;
                        }
                    }
                }
            }

            if changed {
                core.emit_state_throttled();
            }

            // Periodically keep Library synced with files in `save_dir` (~10s) without blocking the 2s monitor loop
            if last_library_sync_at.elapsed() >= std::time::Duration::from_secs(10) {
                last_library_sync_at = std::time::Instant::now();
                if let Ok(_probe_guard) = core.library_sync_lock.try_lock() {
                    drop(_probe_guard);
                    let core_sync = Arc::clone(&core);
                    let app_sync = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = core_sync.sync_library_with_save_dir(Some(&app_sync), false).await {
                            crate::logger::warn(&format!("Periodic library sync error: {}", e));
                        }
                    });
                }
            }

            // 3. Staggered polling for due channels (GraceWait & PendingApproval stay active even when global paused)
            let settings = core.settings.read_unpoisoned().clone();
            let global_paused = settings.global_monitoring_paused;

            let due_channels: Vec<Channel> = {
                let eligible: Vec<Channel> = {
                    let channels_map = core.channels.read_unpoisoned();
                    channels_map
                        .values()
                        .filter(|ch| {
                            if !ch.enabled {
                                return false;
                            }
                            if global_paused {
                                return matches!(
                                    ch.status,
                                    ChannelStatus::GraceWait | ChannelStatus::PendingApproval
                                );
                            }
                            matches!(
                                ch.status,
                                ChannelStatus::Monitoring
                                    | ChannelStatus::Private
                                    | ChannelStatus::FilteredOut
                                    | ChannelStatus::PendingApproval
                                    | ChannelStatus::DeclinedLive
                                    | ChannelStatus::GraceWait
                                    | ChannelStatus::RateLimited
                                    | ChannelStatus::LoginRequired
                                    | ChannelStatus::GeoBlocked
                                    | ChannelStatus::StorageFull
                                    | ChannelStatus::Error
                            )
                        })
                        .cloned()
                        .collect()
                };
                let np = core.next_poll_at.lock().await;
                eligible
                    .into_iter()
                    .filter(|ch| match np.get(&ch.id) {
                        Some(t) => now >= *t,
                        None => true,
                    })
                    .collect()
            };

            // Batch-schedule next poll times under a single mutex lock instead of N locks.
            if !due_channels.is_empty() {
                let schedule_now = Utc::now();
                let mut np = core.next_poll_at.lock().await;
                for ch in &due_channels {
                    let interval = match ch.status {
                        ChannelStatus::GraceWait => 12i64,
                        ChannelStatus::Private => {
                            let jitter: f64 = rand::thread_rng().gen_range(0.85..1.15);
                            (17.0 * jitter) as i64
                        }
                        ChannelStatus::PendingApproval
                        | ChannelStatus::DeclinedLive
                        | ChannelStatus::FilteredOut => 60i64,
                        ChannelStatus::RateLimited
                        | ChannelStatus::LoginRequired
                        | ChannelStatus::GeoBlocked => 300i64,
                        ChannelStatus::StorageFull => 180i64,
                        _ => {
                            let min_for_platform = ch.platform.min_poll_secs();
                            let base = settings.poll_interval_secs.max(min_for_platform) as f64;
                            let jitter: f64 = rand::thread_rng().gen_range(0.85..1.20);
                            (base * jitter) as i64
                        }
                    };
                    np.insert(ch.id.clone(), schedule_now + Duration::seconds(interval));
                }
            }

            for ch in due_channels {
                let core_cloned = Arc::clone(&core);
                let app_cloned = app.clone();
                tauri::async_runtime::spawn(async move {
                    poll_single_channel(core_cloned, app_cloned, ch.id).await;
                });
            }
        }
    });
}

fn should_enforce_min_duration_for_finalize_end(
    stop_requested_by_user: bool,
    split_start_seg: u32,
    skip_split_and_recovery: bool,
) -> bool {
    !stop_requested_by_user && !(split_start_seg > 0 && skip_split_and_recovery)
}

fn should_enforce_min_duration_for_auto_split(
    is_emergency_split: bool,
    skip_split_and_recovery: bool,
) -> bool {
    if is_emergency_split {
        !skip_split_and_recovery
    } else {
        true
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_auto_split_rollover(
    core: Arc<AppCore>,
    app: AppHandle,
    channel_id: String,
    expected_session_id: String,
    session_dir: PathBuf,
    part_number: u32,
    start_seg: u32,
    cut_end: u32,
    part_started_at: DateTime<Utc>,
    resolved_resolution: Option<String>,
    stream_title: Option<String>,
    peak_viewers: Option<u64>,
    is_emergency_split: bool,
) {
    let settings = core.settings.read_unpoisoned().clone();
    let Some(ffmpeg) = resolve_ffmpeg_path(&settings, &core.app_data_dir) else {
        let mut sessions = core.sessions.lock().await;
        if let Some(s) = sessions.get_mut(&channel_id) {
            if s.session_id == expected_session_id {
                s.split_in_flight = false;
            }
        }
        return;
    };

    let ch_opt = {
        let map = core.channels.read_unpoisoned();
        map.get(&channel_id).cloned()
    };
    let Some(ch) = ch_opt else {
        let mut sessions = core.sessions.lock().await;
        if let Some(s) = sessions.get_mut(&channel_id) {
            if s.session_id == expected_session_id {
                s.split_in_flight = false;
            }
        }
        return;
    };

    let split_sid = format!("{}_split_p{}", expected_session_id, part_number);
    let staging_dir = session_dir
        .parent()
        .map(|p| p.join(&split_sid))
        .unwrap_or_else(|| {
            PathBuf::from(settings.effective_scratch_dir())
                .join(".tmp_sessions")
                .join(&split_sid)
        });
    {
        let mut fin = core.finalizing_sessions.lock().await;
        fin.insert(split_sid.clone());
    }

    let src_dir_clone = session_dir.clone();
    let staging_clone = staging_dir.clone();
    let stage_res = tokio::task::spawn_blocking(move || {
        crate::recorder::stage_segments_for_split(&src_dir_clone, &staging_clone, start_seg, cut_end)
    })
    .await;

    let (staged_count, staged_bytes, original_paths) = match stage_res {
        Ok(Ok(tuple)) if tuple.0 > 0 => tuple,
        Ok(Ok(_)) => {
            let _ = tokio::fs::remove_dir_all(&staging_dir).await;
            core.finalizing_sessions.lock().await.remove(&split_sid);
            let mut sessions = core.sessions.lock().await;
            if let Some(s) = sessions.get_mut(&channel_id) {
                if s.session_id == expected_session_id {
                    s.split_in_flight = false;
                }
            }
            return;
        }
        Ok(Err(err)) => {
            crate::logger::warn(&format!("Auto-Split staging failed [{}]: {}", ch.display_name, err));
            let _ = tokio::fs::remove_dir_all(&staging_dir).await;
            core.finalizing_sessions.lock().await.remove(&split_sid);
            let mut sessions = core.sessions.lock().await;
            if let Some(s) = sessions.get_mut(&channel_id) {
                if s.session_id == expected_session_id {
                    s.split_in_flight = false;
                }
            }
            return;
        }
        Err(_) => {
            let _ = tokio::fs::remove_dir_all(&staging_dir).await;
            core.finalizing_sessions.lock().await.remove(&split_sid);
            let mut sessions = core.sessions.lock().await;
            if let Some(s) = sessions.get_mut(&channel_id) {
                if s.session_id == expected_session_id {
                    s.split_in_flight = false;
                }
            }
            return;
        }
    };

    let split_now = Utc::now();
    let split_meta = SessionRecoveryMeta {
        session_id: split_sid.clone(),
        channel_id: ch.id.clone(),
        channel_name: ch.display_name.clone(),
        platform: ch.platform,
        streamer_slug: ch.streamer_slug.clone(),
        part_number,
        started_at: part_started_at.to_rfc3339(),
        resolved_resolution: resolved_resolution.clone(),
        stream_title: stream_title.clone(),
        peak_viewers,
        min_segment_num: start_seg,
    };
    let _ = write_session_meta(&staging_dir, &split_meta).await;

    // Advance active session state BEFORE finalizing staging dir so FFmpeg continues uninterrupted.
    // Abort immediately if the session already stopped/finalized while staging to prevent duplicate MP4s.
    let next_part_num = part_number.saturating_add(1);
    let active_meta_opt = {
        let mut sessions = core.sessions.lock().await;
        if let Some(sess) = sessions.get_mut(&channel_id) {
            if sess.session_id == expected_session_id {
                sess.split_start_seg = cut_end;
                sess.split_started_at = split_now;
                sess.part_number = next_part_num;
                sess.part_committed = true;
                // Keep monotonic byte totals across Auto-Split so stall watchdog never sees a drop!
                sess.metrics_tracker.part_start_seg = cut_end;
                sess.metrics_tracker.current_part_bytes =
                    sess.metrics_tracker.current_part_bytes.saturating_sub(staged_bytes);
                sess.metrics_tracker.pruned_bytes =
                    sess.metrics_tracker.pruned_bytes.saturating_add(staged_bytes);
                sess.metrics_tracker.settled_bytes =
                    sess.metrics_tracker.settled_bytes.saturating_sub(staged_bytes);
                sess.metrics_tracker.settled_count =
                    sess.metrics_tracker.settled_count.saturating_sub(staged_count as u32);
                Some(SessionRecoveryMeta {
                    session_id: sess.session_id.clone(),
                    channel_id: sess.channel_id.clone(),
                    channel_name: ch.display_name.clone(),
                    platform: ch.platform,
                    streamer_slug: ch.streamer_slug.clone(),
                    part_number: next_part_num,
                    started_at: split_now.to_rfc3339(),
                    resolved_resolution: sess.resolved_resolution.clone(),
                    stream_title: sess.stream_title.clone(),
                    peak_viewers: sess.peak_viewers,
                    min_segment_num: cut_end,
                })
            } else {
                None
            }
        } else {
            None
        }
    };
    let Some(updated_active_meta) = active_meta_opt else {
        // Session ended/changed during staging — abort without finalizing a duplicate MP4.
        let _ = tokio::fs::remove_dir_all(&staging_dir).await;
        core.finalizing_sessions.lock().await.remove(&split_sid);
        return;
    };
    // Persist new min_segment_num BEFORE clearing split_in_flight so any subsequent finalize sees it.
    if let Err(e) = write_session_meta(&session_dir, &updated_active_meta).await {
        crate::logger::warn(&format!(
            "Failed to persist updated session_meta.json after Auto-Split for '{}': {}",
            channel_id, e
        ));
    }
    {
        let mut sessions = core.sessions.lock().await;
        if let Some(sess) = sessions.get_mut(&channel_id) {
            if sess.session_id == expected_session_id {
                sess.split_in_flight = false;
            }
        }
    }
    core.update_channel_state(&channel_id, |c| {
        if c.active_session_id.as_deref() == Some(expected_session_id.as_str()) {
            c.current_part = next_part_num;
            c.status_detail = Some(format!(
                "Đang ghi hình Part #{} (đã tự chia Part #{})",
                next_part_num, part_number
            ));
        }
    });
    core.emit_state(&app);

    let playlist_dur = read_playlist_duration_secs_from(&staging_dir, start_seg);
    let wall_dur = (split_now - part_started_at).num_seconds().max(0) as u64;
    let est_dur_secs = if playlist_dur > 0 {
        playlist_dur
    } else {
        ((staged_count as u64) * 4).max(wall_dur)
    };
    let finalize_res = {
        let _permit = core.finalize_gate.acquire().await;
        core.finalize_session_dir_and_record(
            Some(&app),
            &ffmpeg,
            &settings.save_dir,
            &staging_dir,
            &split_meta,
            est_dur_secs,
            staged_bytes,
            split_now.to_rfc3339(),
            None,
            should_enforce_min_duration_for_auto_split(
                is_emergency_split,
                settings.min_duration_skip_split_and_recovery,
            ),
            false,
        )
        .await
    };

            match finalize_res {
                Ok(entries) => {
                    if !entries.is_empty() {
                        core.invalidate_save_dir_bytes_cache().await;
                    }
                    for rec in &entries {
                crate::cloud_sync::maybe_trigger_post_recording_pipeline(
                    Arc::clone(&core),
                    app.clone(),
                    rec.clone(),
                );
            }
            // finalize_session_to_mp4_with_progress_from removes staging_dir on full success and
            // intentionally preserves it when a resolution/codec sub-group fails to remux.
            if staging_dir.exists() {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Warn,
                        crate::activity_log::LogCategory::Recording,
                        "auto_split_partial_preserve",
                        format!(
                            "Auto-Split Part #{} chỉ đóng gói một phần — giữ nguyên thư mục tạm '{}' để khôi phục an toàn.",
                            part_number,
                            staging_dir.display()
                        ),
                    )
                    .channel(channel_id.clone(), ch.display_name.clone(), ch.platform.as_str()),
                );
            }
            for orig in original_paths {
                let _ = tokio::fs::remove_file(orig).await;
            }
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::Finalize,
                    "auto_split_part",
                    format!(
                        "Tự động chia file Part #{} ({} segment, {:.1} MB) — FFmpeg tiếp tục ghi Part #{}",
                        part_number,
                        staged_count,
                        staged_bytes as f64 / (1024.0 * 1024.0),
                        next_part_num
                    ),
                )
                .channel(ch.id.clone(), ch.display_name.clone(), ch.platform.as_str())
                .session(expected_session_id),
            );
            let real_dur_secs: u64 = if !entries.is_empty() {
                entries.iter().map(|r| r.duration_secs).sum()
            } else {
                est_dur_secs
            };
            let real_size_bytes: u64 = if !entries.is_empty() {
                entries.iter().map(|r| r.file_size_bytes).sum()
            } else {
                staged_bytes
            };
            let split_file_names = entries
                .iter()
                .map(|r| r.file_name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let primary_snap = entries.first().map(|r| {
                crate::preview_server::recording_thumbnail_path(&core.app_data_dir, &r.id)
            });
            let live_snap = session_dir.join("live_snapshot.jpg");
            let fallback_snap = if live_snap.is_file() {
                Some(live_snap)
            } else {
                core.resolve_channel_avatar_path(&ch.id)
            };
            dispatch_notification(
                Arc::clone(&core),
                NotificationPayload {
                    kind: NotificationEventKind::AutoSplitPart,
                    channel_id: Some(ch.id.clone()),
                    channel_name: ch.display_name.clone(),
                    platform: Some(ch.platform),
                    is_adult: ch.platform.is_adult(),
                    headline: format!("Đã tự chia Part #{} (tiếp tục Part #{})", part_number, next_part_num),
                    body: if split_file_names.is_empty() {
                        format!("Đã cắt liền mạch {} phân đoạn.", staged_count)
                    } else {
                        split_file_names
                    },
                    stream_title,
                    resolution: entries
                        .first()
                        .and_then(|r| r.resolution.clone())
                        .or(resolved_resolution),
                    duration_secs: Some(real_dur_secs),
                    file_size_bytes: Some(real_size_bytes),
                    snapshot_path: primary_snap,
                    snapshot_fallback_path: fallback_snap,
                    snapshot_wait_secs: 5,
                    actions: NotificationActionMode::None,
                },
            );
            let _ = entries;
        }
        Err(err) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Error,
                    crate::activity_log::LogCategory::Finalize,
                    "auto_split_fail",
                    format!("Đóng gói Auto-Split Part #{} lỗi (đã giữ thư mục tạm để khôi phục): {}", part_number, err),
                )
                .channel(ch.id.clone(), ch.display_name.clone(), ch.platform.as_str())
                .session(split_sid.clone())
                .error_code("AUTO_SPLIT_FAIL"),
            );
        }
    }

    core.finalizing_sessions.lock().await.remove(&split_sid);
    let used_after = query_save_dir_video_bytes_async(&settings.save_dir).await;
    {
        let mut eng = core.engine_status.write_unpoisoned();
        eng.save_dir_used_bytes = used_after;
    }
    core.emit_state(&app);
}

async fn verify_active_recording_on_relay_denied(
    core: Arc<AppCore>,
    app: AppHandle,
    channel_id: String,
    expected_session_id: String,
) {
    {
        let mut in_flight = core.relay_verify_in_flight.lock().await;
        if in_flight.contains(&channel_id) {
            return;
        }
        in_flight.insert(channel_id.clone());
    }

    verify_active_recording_on_relay_denied_inner(
        &core,
        &app,
        &channel_id,
        &expected_session_id,
    )
    .await;

    {
        let mut in_flight = core.relay_verify_in_flight.lock().await;
        in_flight.remove(&channel_id);
    }
}

async fn verify_active_recording_on_relay_denied_inner(
    core: &Arc<AppCore>,
    app: &AppHandle,
    channel_id: &str,
    expected_session_id: &str,
) {
    let settings = core.settings.read_unpoisoned().clone();
    let ch = {
        let map = core.channels.read_unpoisoned();
        let Some(c) = map.get(channel_id).cloned() else {
            return;
        };
        c
    };
    let effective_proxy = resolve_effective_proxy(&settings, ch.platform);

    let check_once = |ch_ref: &Channel| {
        let core_ref = Arc::clone(core);
        let app_ref = app.clone();
        let proxy_owned = effective_proxy.clone();
        let force_ipv4 = settings.force_ipv4;
        let ytdlp_path = resolve_ytdlp_path(&settings, &core.app_data_dir);
        let streamlink_path = resolve_streamlink_path(&settings, &core.app_data_dir);
        let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir);
        let cap = ch_ref
            .resolution_override
            .unwrap_or(settings.default_resolution)
            .max_height();
        let ch_cloned = ch_ref.clone();
        async move {
            if supports_fast_room_status(ch_cloned.platform) {
                if let Ok(_fast_permit) = core_ref.fast_status_semaphore.acquire().await {
                    let fast = check_cam_room_status_fast(
                        &ch_cloned,
                        proxy_owned.as_deref(),
                        force_ipv4,
                    )
                    .await;
                    if fast != FastRoomStatus::Unknown {
                        return fast;
                    }
                }
            }
            let Ok(_probe_permit) = core_ref.probe_semaphore.acquire().await else {
                return FastRoomStatus::Unknown;
            };
            match core_ref
                .probe_channel_with_smart_cookies(
                    &app_ref,
                    ytdlp_path.as_deref(),
                    streamlink_path.as_deref(),
                    ffmpeg_path.as_deref(),
                    &ch_cloned,
                    cap,
                    proxy_owned.as_deref(),
                    force_ipv4,
                )
                .await
            {
                ProbeResult::Live(_) => FastRoomStatus::Public,
                ProbeResult::Offline => FastRoomStatus::Offline,
                ProbeResult::AwayOrPrivate(r) => FastRoomStatus::Private(r),
                _ => FastRoomStatus::Unknown,
            }
        }
    };

    let expected_gen = {
        let sessions = core.sessions.lock().await;
        match sessions.get(channel_id) {
            Some(s)
                if s.session_id == expected_session_id
                    && !s.stop_requested_by_user
                    && s.child.is_some() =>
            {
                s.pipeline_generation
            }
            _ => return,
        }
    };

    let first_status = check_once(&ch).await;
    match first_status {
        FastRoomStatus::Offline | FastRoomStatus::Private(_) => {
            crate::logger::info(&format!(
                "HLS relay 403/404 fast-check #1 [{}]: {:?} — re-checking in 6s",
                ch.display_name, first_status
            ));
            tokio::time::sleep(std::time::Duration::from_secs(6)).await;

            // Abort only if session stopped/changed/reconnected, OR if upstream relay denial counter
            // reset (meaning live segments genuinely resumed 200 OK). A single final buffered segment
            // flushing to disk after streamer goes offline must NOT cancel 2/2 confirmation.
            {
                let sessions = core.sessions.lock().await;
                match sessions.get(channel_id) {
                    Some(s)
                        if s.session_id == expected_session_id
                            && !s.stop_requested_by_user
                            && s.child.is_some()
                            && s.pipeline_generation == expected_gen
                            && core.max_relay_playlist_denied(&s.relay_tokens) > 0 => {}
                    _ => return,
                }
            }

            let second_status = check_once(&ch).await;
            let (target_status, reason_text) = match second_status {
                FastRoomStatus::Private(reason) => (ChannelStatus::Private, reason),
                FastRoomStatus::Offline => (
                    ChannelStatus::Monitoring,
                    "Phiên live đã kết thúc (Offline)".to_string(),
                ),
                _ => return,
            };

            let grace_secs = settings.grace_period_secs;
            enum RelayConfirmAction {
                Ignore,
                FinalizeNow,
                EnterGrace {
                    deadline: DateTime<Utc>,
                    child: Box<Option<tokio::process::Child>>,
                    stdin: Option<tokio::process::ChildStdin>,
                    feeder: Box<Option<tokio::process::Child>>,
                    relay_tokens: Vec<String>,
                    stop_tx: Option<tokio::sync::watch::Sender<bool>>,
                },
            }

            let action = {
                let mut sessions = core.sessions.lock().await;
                match sessions.get_mut(channel_id) {
                    Some(sess)
                        if sess.session_id == expected_session_id
                            && !sess.stop_requested_by_user
                            && sess.child.is_some()
                            && sess.pipeline_generation == expected_gen =>
                    {
                        if grace_secs == 0 || sess.last_recorded_bytes == 0 {
                            RelayConfirmAction::FinalizeNow
                        } else {
                            let deadline = sess
                                .grace_deadline
                                .unwrap_or_else(|| Utc::now() + Duration::seconds(grace_secs as i64));
                            sess.grace_deadline = Some(deadline);
                            sess.grace_target_status = Some(target_status);
                            sess.grace_reason = Some(reason_text.clone());
                            let child = sess.child.take();
                            let stdin = sess.stdin.take();
                            let feeder = sess.feeder_child.take();
                            let relay_tokens = sess.relay_tokens.clone();
                            let has_procs = child.is_some() || feeder.is_some();
                            let stop_tx = if has_procs {
                                let (tx, rx) = tokio::sync::watch::channel(false);
                                sess.stop_in_flight = true;
                                sess.stop_done_rx = Some(rx);
                                Some(tx)
                            } else {
                                sess.stop_in_flight = false;
                                None
                            };
                            RelayConfirmAction::EnterGrace {
                                deadline,
                                child: Box::new(child),
                                stdin,
                                feeder: Box::new(feeder),
                                relay_tokens,
                                stop_tx,
                            }
                        }
                    }
                    _ => RelayConfirmAction::Ignore,
                }
            };

            match action {
                RelayConfirmAction::Ignore => {}
                RelayConfirmAction::FinalizeNow => {
                    crate::logger::info(&format!(
                        "Confirmed {:?} [{}] (2/2 checks, grace=0/0B) — finalizing recording immediately",
                        target_status, ch.display_name
                    ));
                    if target_status == ChannelStatus::Private {
                        let mut np = core.next_poll_at.lock().await;
                        np.insert(channel_id.to_string(), Utc::now() + Duration::seconds(15));
                    }
                    core.enqueue_finalize_session(
                        Some(app.clone()),
                        channel_id,
                        target_status,
                        Some(reason_text),
                    )
                    .await;
                }
                RelayConfirmAction::EnterGrace {
                    deadline,
                    child,
                    stdin,
                    feeder,
                    relay_tokens,
                    stop_tx,
                } => {
                    crate::logger::info(&format!(
                        "Confirmed {:?} [{}] (2/2 checks) — entering GraceWait until {} ({}s)",
                        target_status,
                        ch.display_name,
                        deadline.to_rfc3339(),
                        grace_secs
                    ));
                    core.update_channel_state(channel_id, |c| {
                        c.status = ChannelStatus::GraceWait;
                        c.status_detail = Some(format!("{} — chờ nối lại...", reason_text));
                        if c.grace_until.is_none() {
                            c.grace_until = Some(deadline.to_rfc3339());
                        }
                    });
                    {
                        let mut np = core.next_poll_at.lock().await;
                        np.insert(channel_id.to_string(), Utc::now() + Duration::seconds(15));
                    }
                    core.emit_state(app);

                    core.cancel_hls_relays(&relay_tokens);
                    if let Some(child_proc) = *child {
                        graceful_stop_session_processes(child_proc, stdin, *feeder).await;
                    } else if let Some(mut feeder_proc) = *feeder {
                        crate::tools::kill_process_tree(&mut feeder_proc).await;
                    }
                    if let Some(tx) = stop_tx {
                        let _ = tx.send(true);
                    }
                    {
                        let mut sessions = core.sessions.lock().await;
                        if let Some(s) = sessions.get_mut(channel_id) {
                            if s.session_id == expected_session_id {
                                s.stop_in_flight = false;
                                s.stop_done_rx = None;
                            }
                        }
                    }
                }
            }
        }
        FastRoomStatus::Public => {
            // Streamer is still Public; CDN edge/token expired -> seamlessly trigger fast reconnect into same session
            let grace_secs = settings.grace_period_secs;
            let taken = {
                let mut sessions = core.sessions.lock().await;
                if let Some(sess) = sessions.get_mut(channel_id) {
                    if sess.session_id == expected_session_id
                        && !sess.stop_requested_by_user
                        && core.max_relay_playlist_denied(&sess.relay_tokens) >= 3
                    {
                        core.reset_relay_playlist_denied(&sess.relay_tokens);
                        sess.offline_or_private_streak = 0;
                        let child = sess.child.take();
                        let stdin = sess.stdin.take();
                        let feeder = sess.feeder_child.take();
                        let relay_tokens = sess.relay_tokens.clone();
                        let has_procs = child.is_some() || feeder.is_some();
                        let stop_tx = if has_procs {
                            let (tx, rx) = tokio::sync::watch::channel(false);
                            sess.stop_in_flight = true;
                            sess.stop_done_rx = Some(rx);
                            Some(tx)
                        } else {
                            sess.stop_in_flight = false;
                            None
                        };
                        if sess.grace_deadline.is_none() {
                            sess.grace_deadline =
                                Some(Utc::now() + Duration::seconds(grace_secs as i64));
                        }
                        sess.grace_reason = Some("CDN hết hạn token — đang làm mới".to_string());
                        Some((child, stdin, feeder, relay_tokens, stop_tx))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            if let Some((child_opt, stdin_opt, feeder_opt, relay_tokens, stop_tx)) = taken {
                crate::logger::info(&format!(
                    "HLS relay 403/404 [{}] but room is still Public — refreshing stream URL",
                    ch.display_name
                ));
                let deadline = Utc::now() + Duration::seconds(grace_secs as i64);
                core.update_channel_state(channel_id, |c| {
                    c.status = ChannelStatus::GraceWait;
                    c.status_detail = Some("CDN hết hạn token — đang nối lại...".to_string());
                    if c.grace_until.is_none() {
                        c.grace_until = Some(deadline.to_rfc3339());
                    }
                });
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(channel_id.to_string(), Utc::now() + Duration::seconds(15));
                }
                core.emit_state(app);

                // Cancel relays first and wait for old FFmpeg/feeder to exit BEFORE starting the new one.
                core.cancel_hls_relays(&relay_tokens);
                if let Some(child) = child_opt {
                    graceful_stop_session_processes(child, stdin_opt, feeder_opt).await;
                } else if let Some(mut feeder) = feeder_opt {
                    crate::tools::kill_process_tree(&mut feeder).await;
                }
                if let Some(tx) = stop_tx {
                    let _ = tx.send(true);
                }
                {
                    let mut sessions = core.sessions.lock().await;
                    if let Some(s) = sessions.get_mut(channel_id) {
                        if s.session_id == expected_session_id {
                            s.stop_in_flight = false;
                            s.stop_done_rx = None;
                        }
                    }
                }
                core.schedule_immediate_poll(channel_id).await;
            }
        }
        FastRoomStatus::Unknown => {}
    }
}

struct PollingGuard {
    set: Arc<Mutex<HashSet<String>>>,
    channel_id: String,
}

impl Drop for PollingGuard {
    fn drop(&mut self) {
        let cid = self.channel_id.clone();
        let removed_sync = match self.set.try_lock() {
            Ok(mut guard) => {
                guard.remove(&cid);
                true
            }
            Err(_) => false,
        };
        if !removed_sync {
            let set = Arc::clone(&self.set);
            tauri::async_runtime::spawn(async move {
                let mut guard = set.lock().await;
                guard.remove(&cid);
            });
        }
    }
}

async fn poll_single_channel(core: Arc<AppCore>, app: AppHandle, channel_id: String) {
    {
        let mut in_flight = core.polling_in_flight.lock().await;
        if !in_flight.insert(channel_id.clone()) {
            return;
        }
    }
    let _polling_guard = PollingGuard {
        set: Arc::clone(&core.polling_in_flight),
        channel_id: channel_id.clone(),
    };

    poll_single_channel_inner(Arc::clone(&core), app, channel_id.clone()).await;

    // Prevent zero-cooldown polling storms after slow semaphore/yt-dlp waits:
    // if next_poll_at already expired while probing, push it forward from NOW.
    let reschedule_secs = {
        let map = core.channels.read_unpoisoned();
        let settings = core.settings.read_unpoisoned();
        map.get(&channel_id).and_then(|c| {
            if !c.enabled {
                return None;
            }
            Some(match c.status {
                ChannelStatus::GraceWait => 12i64,
                ChannelStatus::Private => {
                    let jitter: f64 = rand::thread_rng().gen_range(0.85..1.15);
                    (17.0 * jitter) as i64
                }
                                ChannelStatus::PendingApproval
                | ChannelStatus::DeclinedLive
                | ChannelStatus::FilteredOut => 60i64,
                ChannelStatus::RateLimited
                | ChannelStatus::LoginRequired
                | ChannelStatus::GeoBlocked => 300i64,
                ChannelStatus::StorageFull => 180i64,
                ChannelStatus::Monitoring | ChannelStatus::Error => {
                    let base = settings
                        .poll_interval_secs
                        .max(c.platform.min_poll_secs()) as f64;
                    let jitter: f64 = rand::thread_rng().gen_range(0.85..1.20);
                    (base * jitter) as i64
                }
                _ => return None,
            })
        })
    };
    if let Some(secs) = reschedule_secs {
        let now = Utc::now();
        let mut np = core.next_poll_at.lock().await;
        let expired = np.get(&channel_id).map(|t| *t <= now).unwrap_or(true);
        if expired {
            np.insert(channel_id, now + Duration::seconds(secs));
        }
    }
}

pub(crate) fn reconcile_stripchat_probe_with_fast_status(
    platform: Platform,
    fast_status: Option<&FastRoomStatus>,
    probe: ProbeResult,
) -> ProbeResult {
    if platform == Platform::Stripchat
        && matches!(fast_status, Some(FastRoomStatus::Public))
        && matches!(probe, ProbeResult::AwayOrPrivate(_))
    {
        return ProbeResult::Error(
            "Stripchat đang Public nhưng extractor yt-dlp báo nhầm Private (lỗi tương thích yt-dlp / lớp bảo vệ Mouflon của Stripchat)".to_string(),
        );
    }
    probe
}

async fn poll_single_channel_inner(core: Arc<AppCore>, app: AppHandle, channel_id: String) {

    let settings = core.settings.read_unpoisoned().clone();
    let ch = {
        let map = core.channels.read_unpoisoned();
        let Some(c) = map.get(&channel_id).cloned() else {
            return;
        };
        c
    };

    if !ch.enabled
        || matches!(
            ch.status,
            ChannelStatus::Recording | ChannelStatus::PausedByUser | ChannelStatus::Finalizing
        )
    {
        return;
    }

    let orig_status = ch.status;
    let was_grace = orig_status == ChannelStatus::GraceWait;
    let was_private = orig_status == ChannelStatus::Private;
    let was_pending = orig_status == ChannelStatus::PendingApproval;
    let was_declined = orig_status == ChannelStatus::DeclinedLive;
    let was_storage_full = orig_status == ChannelStatus::StorageFull;
    let was_filtered_out = orig_status == ChannelStatus::FilteredOut;

    if was_storage_full {
        if let Some((used_bytes, _)) = core.check_folder_quota_status(&settings).await {
            let now_str = Utc::now().to_rfc3339();
            let msg = format!(
                "Quá tải thư mục lưu ({} / {} GB)",
                format_bytes_gb(used_bytes),
                settings.max_folder_size_gb
            );
            core.update_channel_state(&channel_id, |c| {
                c.status_detail = Some(msg);
                c.last_checked_at = Some(now_str);
            });
            core.emit_state(&app);
            return;
        }
    }
    let ytdlp_path = resolve_ytdlp_path(&settings, &core.app_data_dir);
    let streamlink_path = resolve_streamlink_path(&settings, &core.app_data_dir);
    let Some(ffmpeg_path) = resolve_ffmpeg_path(&settings, &core.app_data_dir) else {
        core.update_channel_state(&channel_id, |c| {
            c.status = ChannelStatus::Error;
            c.status_detail = Some("Chưa tìm thấy FFmpeg trên hệ thống".to_string());
        });
        core.emit_state(&app);
        return;
    };

    if !was_grace && !was_private && !was_pending && !was_declined && !was_storage_full {
        // Defer setting `Checking` until after acquiring semaphore permits so queued channels
        // don't stay stuck showing "Đang kiểm tra..." for minutes on 100-channel sweeps.
    }

    let cap = ch
        .resolution_override
        .unwrap_or(settings.default_resolution)
        .max_height();
    let effective_proxy = resolve_effective_proxy(&settings, ch.platform);

    // Fast (~300ms) cam pre-check BEFORE acquiring heavy yt-dlp `probe_semaphore`
    // so 40 offline/private cam rooms resolve quickly without queuing behind yt-dlp processes.
    let pref = ch.engine_override.unwrap_or(EnginePreference::Auto);
    let mut fast_status: Option<FastRoomStatus> = None;
    let fast_early_result = if matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp)
        && supports_fast_room_status(ch.platform)
    {
        let Ok(_fast_permit) = core.fast_status_semaphore.acquire().await else {
            return;
        };
        let status =
            check_cam_room_status_fast(&ch, effective_proxy.as_deref(), settings.force_ipv4).await;
        let early = match &status {
            FastRoomStatus::Offline => Some(ProbeResult::Offline),
            FastRoomStatus::Private(reason) => Some(ProbeResult::AwayOrPrivate(reason.clone())),
            FastRoomStatus::Public | FastRoomStatus::Unknown => None,
        };
        fast_status = Some(status);
        early
    } else {
        None
    };

    let probe = if let Some(early) = fast_early_result {
        early
    } else if core
        .tools_update_in_progress
        .load(std::sync::atomic::Ordering::Acquire)
    {
        return;
    } else {
        // INVERTED lock order: acquire per-platform semaphore FIRST, then global probe semaphore
        // so 8 slow channels on 1 platform can NEVER starve the other 17 platforms!
        // GraceWait reconnects bypass per-platform queue and use a dedicated priority semaphore.
        let _plat_permit = if was_grace {
            None
        } else {
            let platform_sem = {
                let mut lock = core.platform_semaphores.lock().await;
                Arc::clone(lock.entry(ch.platform).or_insert_with(|| {
                    let permits = if ch.platform.default_impersonate() { 2 } else { 3 };
                    Arc::new(Semaphore::new(permits))
                }))
            };
            let Ok(permit) = platform_sem.acquire_owned().await else {
                return;
            };
            Some(permit)
        };
        let _global_permit = if was_grace {
            match core.priority_probe_semaphore.acquire().await {
                Ok(p) => p,
                Err(_) => return,
            }
        } else {
            match core.probe_semaphore.acquire().await {
                Ok(p) => p,
                Err(_) => return,
            }
        };

        if !was_grace
            && !was_private
            && !was_pending
            && !was_declined
            && !was_storage_full
            && !was_filtered_out
        {
            core.update_channel_runtime_only(&channel_id, |c| {
                c.status = ChannelStatus::Checking;
                c.status_detail = Some("Đang kiểm tra trạng thái...".to_string());
            });
            core.emit_state_throttled();
        }

        let raw_probe = core
            .probe_channel_with_smart_cookies(
                &app,
                ytdlp_path.as_deref(),
                streamlink_path.as_deref(),
                Some(&ffmpeg_path),
                &ch,
                cap,
                effective_proxy.as_deref(),
                settings.force_ipv4,
            )
            .await;
        reconcile_stripchat_probe_with_fast_status(ch.platform, fast_status.as_ref(), raw_probe)
    };
    let now_str = Utc::now().to_rfc3339();

    // Verify channel was not paused/deleted/started manually while yt-dlp was probing
    let current_ch = {
        let map = core.channels.read_unpoisoned();
        map.get(&channel_id).cloned()
    };
    let Some(current_ch) = current_ch else {
        return;
    };
    if !current_ch.enabled
        || matches!(
            current_ch.status,
            ChannelStatus::Recording | ChannelStatus::PausedByUser | ChannelStatus::Finalizing
        )
    {
        return;
    }

    let is_grace_now = current_ch.status == ChannelStatus::GraceWait;
    if was_grace != is_grace_now {
        // Session lifecycle changed while we were awaiting the probe; discard stale result.
        return;
    }
    let is_pending_now = current_ch.status == ChannelStatus::PendingApproval;
    let is_declined_now = current_ch.status == ChannelStatus::DeclinedLive;

    match probe {
        ProbeResult::Live(stream) => {
            // Reset global yt-dlp parse-fail self-heal streak on any successful Live probe.
            if let Ok(mut streak) = core.self_heal_parse_fail_streak.try_lock() {
                *streak = 0;
            }
            if was_grace {
                // Check disk guard before reconnecting
                let (free_bytes, total_bytes) = query_disk_space_async(&settings.save_dir).await;
                let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
                if total_bytes > 0 && free_bytes < min_bytes {
                    core.enqueue_finalize_session(
                        Some(app.clone()),
                        &channel_id,
                        ChannelStatus::DiskFull,
                        Some("Ổ cứng đầy, đã lưu phần đã quay".to_string()),
                    )
                    .await;
                    return;
                }

                // Reconnect into SAME session directory; skip while old FFmpeg is still stopping
                // so two FFmpeg processes never write into the same `session_dir` concurrently.
                let session_info_opt = {
                    let lock = core.sessions.lock().await;
                    lock.get(&channel_id).and_then(|s| {
                        if s.stop_in_flight {
                            return None;
                        }
                        let mouflon = core.any_relay_mouflon_protected(&s.relay_tokens)
                            || s.grace_reason
                                .as_deref()
                                .map(|r| r.to_ascii_lowercase().contains("mouflon"))
                                .unwrap_or(false);
                        Some((
                            s.session_id.clone(),
                            s.session_dir.clone(),
                            s.transport,
                            s.last_recorded_bytes,
                            s.consecutive_zero_byte_exits,
                            mouflon,
                        ))
                    })
                };
                if let Some((
                    expected_session_id,
                    session_dir,
                    prev_transport,
                    prev_bytes,
                    zero_byte_exits,
                    mouflon_flagged,
                )) = session_info_opt
                {
                    let forced_transport = if mouflon_flagged
                        && ytdlp_path.is_some()
                        && current_ch.platform != Platform::DirectStream
                        && current_ch.engine_override != Some(EnginePreference::DirectFfmpeg)
                        && current_ch.engine_override != Some(EnginePreference::Streamlink)
                    {
                        crate::logger::warn(&format!(
                            "Switching transport [{}] {:?} -> YtDlpPipe due to Stripchat #EXT-X-MOUFLON",
                            current_ch.display_name, prev_transport
                        ));
                        Some(RecordingTransport::YtDlpPipe)
                    } else if prev_bytes == 0
                        || (prev_transport == RecordingTransport::HlsRelay && zero_byte_exits >= 1)
                    {
                        match prev_transport {
                            RecordingTransport::YtDlpPipe => {
                                crate::logger::warn(&format!(
                                    "Switching transport [{}] YtDlpPipe -> HlsRelay after 0-byte exit",
                                    current_ch.display_name
                                ));
                                Some(if stream.is_hls || stream.stream_url.contains(".m3u8") {
                                    RecordingTransport::HlsRelay
                                } else {
                                    RecordingTransport::DirectFfmpeg
                                })
                            }
                            RecordingTransport::HlsRelay | RecordingTransport::DirectFfmpeg
                                if ytdlp_path.is_some()
                                    && stream.audio_url.is_none()
                                    && !stream.resolved_by_streamlink
                                    && !matches!(
                                        current_ch.platform,
                                        Platform::DirectStream
                                            | Platform::MyFreeCams
                                            | Platform::SinParty
                                    )
                                    && !(current_ch.platform == Platform::Facebook
                                        && (current_ch
                                            .url
                                            .to_ascii_lowercase()
                                            .trim_end_matches('/')
                                            .ends_with("/live")
                                            || stream
                                                .stream_url
                                                .to_ascii_lowercase()
                                                .contains(".mpd")))
                                    && current_ch.engine_override
                                        != Some(EnginePreference::DirectFfmpeg)
                                    && current_ch.engine_override
                                        != Some(EnginePreference::Streamlink) =>
                            {
                                crate::logger::warn(&format!(
                                    "Switching transport [{}] {:?} -> YtDlpPipe after 0-byte exit",
                                    current_ch.display_name, prev_transport
                                ));
                                Some(RecordingTransport::YtDlpPipe)
                            }
                            _ => None,
                        }
                    } else {
                        Some(prev_transport)
                    };

                    match core
                        .spawn_session_pipeline(
                            &settings,
                            &current_ch,
                            &stream,
                            &session_dir,
                            &ffmpeg_path,
                            forced_transport,
                        )
                        .await
                    {
                        Ok((
                            new_transport,
                            child,
                            feeder_child,
                            stdin,
                            recent_stderr,
                            feeder_stderr,
                            new_relay_tokens,
                        )) => {
                            let dir_for_metrics = session_dir.clone();
                            let (cur_bytes, _, _) = tokio::task::spawn_blocking(move || {
                                get_session_metrics(&dir_for_metrics)
                            })
                            .await
                            .unwrap_or((prev_bytes, 0, 0));

                            let attach_res = {
                                let mut lock = core.sessions.lock().await;
                                if let Some(sess) = lock.get_mut(&channel_id) {
                                    if sess.session_id == expected_session_id && sess.child.is_none()
                                    {
                                        let prev = std::mem::replace(
                                            &mut sess.relay_tokens,
                                            new_relay_tokens,
                                        );
                                        sess.transport = new_transport;
                                        sess.stream_cache = stream.clone();
                                        sess.child = Some(child);
                                        sess.feeder_child = feeder_child;
                                        sess.stdin = stdin;
                                        sess.recent_stderr = recent_stderr;
                                        sess.feeder_stderr = feeder_stderr;
                                        sess.grace_deadline = None;
                                        sess.grace_reason = None;
                                        sess.grace_target_status = None;
                                        sess.offline_or_private_streak = 0;
                                        sess.last_relay_verify_at = None;
                                        sess.pipeline_generation = sess.pipeline_generation.wrapping_add(1);
                                        sess.metrics_tracker.last_full_scan_at = None;
                                        let monotonic_bytes = cur_bytes
                                            .saturating_add(sess.metrics_tracker.pruned_bytes);
                                        sess.last_recorded_bytes = monotonic_bytes;
                                        sess.last_progress_bytes = monotonic_bytes;
                                        sess.last_progress_at = Utc::now();
                                        if sess.resolved_resolution.is_none() {
                                            sess.resolved_resolution =
                                                stream.resolution_label.clone();
                                        }
                                        if stream.stream_title.is_some() {
                                            sess.stream_title = stream.stream_title.clone();
                                        }
                                        if let Some(vc) = stream.viewer_count {
                                            sess.peak_viewers = Some(
                                                sess.peak_viewers.map_or(vc, |prev| prev.max(vc)),
                                            );
                                        }
                                        let updated_meta = SessionRecoveryMeta {
                                            session_id: sess.session_id.clone(),
                                            channel_id: sess.channel_id.clone(),
                                            channel_name: current_ch.display_name.clone(),
                                            platform: current_ch.platform,
                                            streamer_slug: current_ch.streamer_slug.clone(),
                                            part_number: sess.part_number,
                                            started_at: sess.split_started_at.to_rfc3339(),
                                            resolved_resolution: sess.resolved_resolution.clone(),
                                            stream_title: sess.stream_title.clone(),
                                            peak_viewers: sess.peak_viewers,
                                            min_segment_num: sess.split_start_seg,
                                        };
                                        Ok((prev, sess.session_dir.clone(), updated_meta))
                                    } else {
                                        Err((new_relay_tokens, child, stdin, feeder_child))
                                    }
                                } else {
                                    Err((new_relay_tokens, child, stdin, feeder_child))
                                }
                            };
                            match attach_res {
                                Ok((prev_tokens, dir, meta)) => {
                                    let _ = write_session_meta(&dir, &meta).await;
                                    core.release_hls_relays(&prev_tokens);
                                }
                                Err((unused_tokens, orphan_child, orphan_stdin, orphan_feeder)) => {
                                    core.release_hls_relays(&unused_tokens);
                                    graceful_stop_session_processes(
                                        orphan_child,
                                        orphan_stdin,
                                        orphan_feeder,
                                    )
                                    .await;
                                    return;
                                }
                            }
                            core.update_channel_state(&channel_id, |c| {
                                c.status = ChannelStatus::Recording;
                                c.status_detail = Some(if new_transport == RecordingTransport::YtDlpPipe {
                                    "Đã nối lại luồng (yt-dlp pipe)".to_string()
                                } else {
                                    "Đã nối lại luồng thành công".to_string()
                                });
                                c.grace_until = None;
                                c.last_checked_at = Some(now_str.clone());
                                c.last_live_at = Some(now_str.clone());
                                if stream.stream_title.is_some() {
                                    c.live_title = stream.stream_title.clone();
                                }
                                if stream.viewer_count.is_some() {
                                    c.live_viewer_count = stream.viewer_count;
                                }
                                if stream.category.is_some() {
                                    c.live_category = stream.category.clone();
                                }
                                if c.resolved_resolution.is_none() {
                                    c.resolved_resolution = stream.resolution_label.clone();
                                }
                            });
                            core.emit_state(&app);
                            return;
                        }
                        Err(err) => {
                            let reason = format!("Lỗi nối lại: {}", err);
                            {
                                let mut lock = core.sessions.lock().await;
                                if let Some(sess) = lock.get_mut(&channel_id) {
                                    sess.grace_reason = Some(reason.clone());
                                }
                            }
                            core.update_channel_state(&channel_id, |c| {
                                c.status = ChannelStatus::GraceWait;
                                c.status_detail = Some(reason);
                                c.last_checked_at = Some(now_str.clone());
                            });
                            core.emit_state(&app);
                            return;
                        }
                    }
                }
            }

            if is_declined_now {
                {
                    let mut ds = core.declined_offline_streak.lock().await;
                    ds.insert(channel_id.clone(), 0);
                }
                core.update_channel_state(&channel_id, |c| {
                    c.last_checked_at = Some(now_str);
                    c.live_title = stream.stream_title.clone();
                    c.live_viewer_count = stream.viewer_count;
                    c.live_category = stream.category.clone();
                });
                core.emit_state(&app);
                return;
            }

            // Apply per-channel title keyword include/exclude filter before approval or auto-recording
            let filter_match = crate::filename_template::evaluate_title_filter(
                stream.stream_title.as_deref(),
                &current_ch.title_include_keywords,
                &current_ch.title_exclude_keywords,
            );
            if !filter_match.allowed {
                let reason = filter_match
                    .reason
                    .unwrap_or_else(|| "Bỏ qua theo bộ lọc từ khóa tiêu đề".to_string());
                {
                    let mut pa = core.pending_approvals.lock().await;
                    pa.remove(&channel_id);
                }
                if orig_status != ChannelStatus::FilteredOut {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Info,
                            crate::activity_log::LogCategory::Signal,
                            "live_filtered_out",
                            reason.clone(),
                        )
                        .channel(
                            current_ch.id.clone(),
                            current_ch.display_name.clone(),
                            current_ch.platform.as_str(),
                        ),
                    );
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::FilteredOut;
                    c.status_detail = Some(reason);
                    c.live_detected_at = Some(now_str.clone());
                    c.last_live_at = Some(now_str.clone());
                    c.last_checked_at = Some(now_str);
                    c.resolved_resolution = stream.resolution_label.clone();
                    c.live_title = stream.stream_title.clone();
                    c.live_viewer_count = stream.viewer_count;
                    c.live_category = stream.category.clone();
                });
                core.emit_state(&app);
                core.sync_alert_window(&app);
                return;
            }

            if core.check_folder_quota_status(&settings).await.is_some() {
                let _ = core.try_auto_prune_for_quota(Some(&app)).await;
            }
            if let Some((used_bytes, _)) = core.check_folder_quota_status(&settings).await {
                let msg = format!(
                    "Quá tải thư mục lưu ({} / {} GB)",
                    format_bytes_gb(used_bytes),
                    settings.max_folder_size_gb
                );
                {
                    let mut pa = core.pending_approvals.lock().await;
                    pa.remove(&channel_id);
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::StorageFull;
                    c.status_detail = Some(msg.clone());
                    c.live_detected_at = None;
                    c.resolved_resolution = None;
                    c.last_checked_at = Some(now_str);
                });
                core.emit_state(&app);
                core.sync_alert_window(&app);
                dispatch_notification(
                    Arc::clone(&core),
                    NotificationPayload {
                        kind: NotificationEventKind::StorageFull,
                        channel_id: Some(current_ch.id.clone()),
                        channel_name: current_ch.display_name.clone(),
                        platform: Some(current_ch.platform),
                        is_adult: current_ch.platform.is_adult(),
                        headline: "Thư mục lưu đã chạm hạn mức".to_string(),
                        body: msg,
                        stream_title: stream.stream_title.clone(),
                        resolution: stream.resolution_label.clone(),
                        duration_secs: None,
                        file_size_bytes: Some(used_bytes),
                        snapshot_path: None,
                        snapshot_fallback_path: None,
                        snapshot_wait_secs: 0,
                        actions: NotificationActionMode::None,
                    },
                );
                return;
            }

            if is_pending_now && !settings.ghost_mode {
                let now_utc = Utc::now();
                {
                    let mut pa = core.pending_approvals.lock().await;
                    let detected_at = pa
                        .get(&channel_id)
                        .map(|e| e.detected_at)
                        .unwrap_or(now_utc);
                    pa.insert(
                        channel_id.clone(),
                        PendingApprovalEntry {
                            stream: stream.clone(),
                            detected_at,
                            last_verified_at: now_utc,
                        },
                    );
                }
                core.update_channel_state(&channel_id, |c| {
                    c.resolved_resolution = stream.resolution_label.clone();
                    c.live_title = stream.stream_title.clone();
                    c.live_viewer_count = stream.viewer_count;
                    c.live_category = stream.category.clone();
                    c.last_checked_at = Some(now_str);
                });
                core.emit_state(&app);
                return;
            }

            let effective_mode = if settings.ghost_mode {
                RecordMode::Auto
            } else {
                current_ch
                    .record_mode_override
                    .unwrap_or(settings.default_record_mode)
            };

            if effective_mode == RecordMode::AskApproval {
                let now_utc = Utc::now();
                if current_ch.status != ChannelStatus::PendingApproval {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Info,
                            crate::activity_log::LogCategory::Signal,
                            "live_pending_approval",
                            format!(
                                "Phát hiện đang live ({}) — chờ duyệt ghi hình",
                                stream.resolution_label.as_deref().unwrap_or("gốc")
                            ),
                        )
                        .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str()),
                    );
                }
                {
                    let mut pa = core.pending_approvals.lock().await;
                    pa.insert(
                        channel_id.clone(),
                        PendingApprovalEntry {
                            stream: stream.clone(),
                            detected_at: now_utc,
                            last_verified_at: now_utc,
                        },
                    );
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::PendingApproval;
                    c.status_detail =
                        Some("Đang livestream — chờ bạn duyệt ghi hình".to_string());
                    c.live_detected_at = Some(now_str.clone());
                    c.last_live_at = Some(now_str.clone());
                    c.resolved_resolution = stream.resolution_label.clone();
                    c.live_title = stream.stream_title.clone();
                    c.live_viewer_count = stream.viewer_count;
                    c.live_category = stream.category.clone();
                    c.last_checked_at = Some(now_str);
                });
                core.emit_state(&app);
                let pending_count = core.count_pending_approvals();
                crate::position_and_show_alert_window(
                    &app,
                    pending_count,
                    Some((channel_id.clone(), settings.alert_sound_enabled)),
                );
                dispatch_notification(
                    Arc::clone(&core),
                    NotificationPayload {
                        kind: NotificationEventKind::LiveDetected,
                        channel_id: Some(current_ch.id.clone()),
                        channel_name: current_ch.display_name.clone(),
                        platform: Some(current_ch.platform),
                        is_adult: current_ch.platform.is_adult(),
                        headline: "Phát hiện livestream chờ duyệt".to_string(),
                        body: "Bấm nút bên dưới để bắt đầu ghi hình hoặc bỏ qua.".to_string(),
                        stream_title: stream.stream_title.clone(),
                        resolution: stream.resolution_label.clone(),
                        duration_secs: None,
                        file_size_bytes: None,
                        snapshot_path: core.resolve_channel_avatar_path(&current_ch.id),
                        snapshot_fallback_path: None,
                        snapshot_wait_secs: 0,
                        actions: NotificationActionMode::Approval {
                            channel_id: current_ch.id.clone(),
                        },
                    },
                );
                return;
            }

            let _ = core
                .start_fresh_recording(&app, &channel_id, &stream, now_str, false)
                .await;
        }
        ProbeResult::Offline => {
            if !was_grace && !is_pending_now && !is_declined_now && orig_status != ChannelStatus::Monitoring {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::Signal,
                        "status_transition",
                        format!("Chuyển trạng thái {:?} -> Đang theo dõi (ngoại tuyến)", orig_status),
                    )
                    .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str()),
                );
            } else {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Debug,
                        crate::activity_log::LogCategory::Signal,
                        "poll_offline",
                        "Kiểm tra định kỳ: kênh vẫn ngoại tuyến".to_string(),
                    )
                    .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str()),
                );
            }
            if was_grace {
                let reason_text = "Phiên live đã kết thúc (Offline)".to_string();
                let (streak, should_finalize_now) = {
                    let mut lock = core.sessions.lock().await;
                    if let Some(sess) = lock.get_mut(&channel_id) {
                        sess.offline_or_private_streak =
                            sess.offline_or_private_streak.saturating_add(1);
                        // Require 2 consecutive Offline checks before downgrading a confirmed Private target.
                        if sess.grace_target_status != Some(ChannelStatus::Private)
                            || sess.offline_or_private_streak >= 2
                        {
                            sess.grace_target_status = Some(ChannelStatus::Monitoring);
                            sess.grace_reason = Some(reason_text.clone());
                        }
                        let deadline_expired = sess
                            .grace_deadline
                            .map(|d| Utc::now() >= d)
                            .unwrap_or(true);
                        let immediate_empty = sess.offline_or_private_streak >= 2
                            && (sess.last_recorded_bytes == 0 || settings.grace_period_secs == 0);
                        (
                            sess.offline_or_private_streak,
                            deadline_expired || immediate_empty,
                        )
                    } else {
                        (0, true)
                    }
                };
                if should_finalize_now {
                    crate::logger::info(&format!(
                        "GraceWait finalized Offline [{}] (streak={}) — finalizing recording",
                        current_ch.display_name, streak
                    ));
                    core.enqueue_finalize_session(
                        Some(app.clone()),
                        &channel_id,
                        ChannelStatus::Monitoring,
                        Some(reason_text),
                    )
                    .await;
                    return;
                }
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(channel_id.clone(), Utc::now() + Duration::seconds(15));
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status_detail = Some("Nghi ngờ đã Offline — chờ nối lại...".to_string());
                    c.last_checked_at = Some(now_str);
                });
            } else if is_pending_now {
                {
                    let mut pa = core.pending_approvals.lock().await;
                    pa.remove(&channel_id);
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::Monitoring;
                    c.status_detail =
                        Some("Buổi live đã kết thúc trước khi duyệt".to_string());
                    c.live_detected_at = None;
                    c.resolved_resolution = None;
                    c.last_checked_at = Some(now_str);
                });
                core.emit_state(&app);
                core.sync_alert_window(&app);
                return;
            } else if is_declined_now {
                let streak = {
                    let mut ds = core.declined_offline_streak.lock().await;
                    let entry = ds.entry(channel_id.clone()).or_insert(0);
                    *entry = entry.saturating_add(1);
                    *entry
                };
                if streak >= 2 {
                    {
                        let mut ds = core.declined_offline_streak.lock().await;
                        ds.remove(&channel_id);
                    }
                    core.update_channel_state(&channel_id, |c| {
                        c.status = ChannelStatus::Monitoring;
                        c.status_detail = Some("Đang ngoại tuyến".to_string());
                        c.last_checked_at = Some(now_str);
                    });
                } else {
                    core.update_channel_state(&channel_id, |c| {
                        c.last_checked_at = Some(now_str);
                    });
                }
            } else {
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::Monitoring;
                    c.status_detail = Some("Đang ngoại tuyến".to_string());
                    c.live_title = None;
                    c.live_viewer_count = None;
                    c.live_category = None;
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
        }
        ProbeResult::AwayOrPrivate(reason) => {
            if !was_grace && !is_pending_now && !is_declined_now && current_ch.status != ChannelStatus::Private {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::Signal,
                        "room_private",
                        format!("Phòng chuyển sang chế độ riêng tư/tạm nghỉ: {}", reason),
                    )
                    .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str()),
                );
            }
            if was_grace {
                let (streak, should_finalize_now) = {
                    let mut lock = core.sessions.lock().await;
                    if let Some(sess) = lock.get_mut(&channel_id) {
                        sess.offline_or_private_streak =
                            sess.offline_or_private_streak.saturating_add(1);
                        sess.grace_target_status = Some(ChannelStatus::Private);
                        sess.grace_reason = Some(reason.clone());
                        let deadline_expired = sess
                            .grace_deadline
                            .map(|d| Utc::now() >= d)
                            .unwrap_or(true);
                        let immediate_empty = sess.offline_or_private_streak >= 2
                            && (sess.last_recorded_bytes == 0 || settings.grace_period_secs == 0);
                        (
                            sess.offline_or_private_streak,
                            deadline_expired || immediate_empty,
                        )
                    } else {
                        (0, true)
                    }
                };
                if should_finalize_now {
                    crate::logger::info(&format!(
                        "GraceWait finalized Private/Away [{}] (streak={}) — finalizing recording",
                        current_ch.display_name, streak
                    ));
                    {
                        let mut np = core.next_poll_at.lock().await;
                        np.insert(channel_id.clone(), Utc::now() + Duration::seconds(15));
                    }
                    core.enqueue_finalize_session(
                        Some(app.clone()),
                        &channel_id,
                        ChannelStatus::Private,
                        Some(reason),
                    )
                    .await;
                    return;
                }
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(channel_id.clone(), Utc::now() + Duration::seconds(15));
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status_detail = Some(format!("{} — chờ nối lại...", reason));
                    c.last_checked_at = Some(now_str);
                });
            } else if is_pending_now {
                {
                    let mut pa = core.pending_approvals.lock().await;
                    pa.remove(&channel_id);
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::Private;
                    c.status_detail = Some(reason);
                    c.live_detected_at = None;
                    c.resolved_resolution = None;
                    c.last_checked_at = Some(now_str);
                });
                core.emit_state(&app);
                core.sync_alert_window(&app);
                return;
            } else if is_declined_now {
                let streak = {
                    let mut ds = core.declined_offline_streak.lock().await;
                    let entry = ds.entry(channel_id.clone()).or_insert(0);
                    *entry = entry.saturating_add(1);
                    *entry
                };
                if streak >= 2 {
                    {
                        let mut ds = core.declined_offline_streak.lock().await;
                        ds.remove(&channel_id);
                    }
                    core.update_channel_state(&channel_id, |c| {
                        c.status = ChannelStatus::Private;
                        c.status_detail = Some(reason);
                        c.last_checked_at = Some(now_str);
                    });
                } else {
                    core.update_channel_state(&channel_id, |c| {
                        c.last_checked_at = Some(now_str);
                    });
                }
            } else {
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::Private;
                    c.status_detail = Some(reason);
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
        }
        ProbeResult::RateLimited(msg) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Signal,
                    "rate_limited",
                    format!("Bị giới hạn tần suất (Rate limit): {}", msg),
                )
                .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str())
                .error_code("SIGNAL_RATE_LIMIT")
                .details(msg.clone()),
            );
            {
                let mut np = core.next_poll_at.lock().await;
                let backoff_secs = if was_grace { 20 } else { 300 };
                np.insert(channel_id.clone(), Utc::now() + Duration::seconds(backoff_secs));
            }
            if !was_grace && !is_pending_now && !is_declined_now {
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::RateLimited;
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else if was_grace {
                {
                    let mut lock = core.sessions.lock().await;
                    if let Some(sess) = lock.get_mut(&channel_id) {
                        sess.grace_reason = Some(msg.clone());
                    }
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else {
                core.update_channel_state(&channel_id, |c| {
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
        }
        ProbeResult::LoginRequired(msg) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Signal,
                    "login_required",
                    format!("Yêu cầu đăng nhập/cookie: {}", msg),
                )
                .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str())
                .error_code("SIGNAL_LOGIN_REQUIRED")
                .details(msg.clone()),
            );
            {
                let mut np = core.next_poll_at.lock().await;
                let backoff_secs = if was_grace { 20 } else { 300 };
                np.insert(channel_id.clone(), Utc::now() + Duration::seconds(backoff_secs));
            }
            if !was_grace && !is_pending_now && !is_declined_now {
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::LoginRequired;
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else if was_grace {
                {
                    let mut lock = core.sessions.lock().await;
                    if let Some(sess) = lock.get_mut(&channel_id) {
                        sess.grace_reason = Some(msg.clone());
                    }
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else {
                core.update_channel_state(&channel_id, |c| {
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
        }
        ProbeResult::GeoBlocked(msg) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    crate::activity_log::LogCategory::Signal,
                    "geo_blocked",
                    format!("Bị chặn khu vực/IP: {}", msg),
                )
                .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str())
                .error_code("SIGNAL_GEO_BLOCKED")
                .details(msg.clone()),
            );
            {
                let mut np = core.next_poll_at.lock().await;
                let backoff_secs = if was_grace { 20 } else { 300 };
                np.insert(channel_id.clone(), Utc::now() + Duration::seconds(backoff_secs));
            }
            if !was_grace && !is_pending_now && !is_declined_now {
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::GeoBlocked;
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else if was_grace {
                {
                    let mut lock = core.sessions.lock().await;
                    if let Some(sess) = lock.get_mut(&channel_id) {
                        sess.grace_reason = Some(msg.clone());
                    }
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else {
                core.update_channel_state(&channel_id, |c| {
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
        }
        ProbeResult::Error(msg) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Error,
                    crate::activity_log::LogCategory::Signal,
                    "probe_error",
                    format!("Kiểm tra kênh lỗi: {}", msg),
                )
                .channel(current_ch.id.clone(), current_ch.display_name.clone(), current_ch.platform.as_str())
                .error_code("SIGNAL_PROBE_ERROR")
                .details(msg.clone()),
            );
            core.maybe_self_heal_ytdlp_on_probe_error(app.clone(), &msg)
                .await;
            if !was_grace && !is_pending_now && !is_declined_now {
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(channel_id.clone(), Utc::now() + Duration::seconds(120));
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::Error;
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else if was_grace {
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(channel_id.clone(), Utc::now() + Duration::seconds(15));
                }
                {
                    let mut lock = core.sessions.lock().await;
                    if let Some(sess) = lock.get_mut(&channel_id) {
                        sess.grace_reason = Some(msg.clone());
                    }
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status_detail = Some(msg);
                    c.last_checked_at = Some(now_str);
                });
            } else {
                core.update_channel_state(&channel_id, |c| {
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
        }
    }
}

impl AppCore {
    pub async fn maybe_self_heal_ytdlp_on_probe_error(
        self: &Arc<Self>,
        app: AppHandle,
        err_msg: &str,
    ) {
        if !self.settings.read_unpoisoned().auto_self_heal_enabled {
            return;
        }
        // Only self-heal app-managed yt-dlp binaries and never trigger while active work is running.
        {
            let eng = self.engine_status.read_unpoisoned();
            if !eng.ytdlp_available || !eng.ytdlp_managed {
                return;
            }
        }
        if !self.sessions.lock().await.is_empty()
            || !self.starting_channels.lock().await.is_empty()
            || !self.finalizing_sessions.lock().await.is_empty()
        {
            return;
        }
        let lower = err_msg.to_ascii_lowercase();
        // Never self-trigger on our own Stripchat Mouflon reconciliation message.
        if lower.contains("mouflon") || lower.contains("báo nhầm private") {
            return;
        }
        let looks_like_extractor_issue = lower.contains("parse")
            || lower.contains("extractor")
            || lower.contains("unsupported")
            || lower.contains("unable to extract")
            || lower.contains("json");
        if !looks_like_extractor_issue {
            return;
        }

        let should_update = {
            let mut streak = self.self_heal_parse_fail_streak.lock().await;
            *streak = streak.saturating_add(1);
            if *streak < 3 {
                false
            } else {
                let mut last_at = self.self_heal_last_ytdlp_at.lock().await;
                let now = Utc::now();
                let cooldown_ok = last_at
                    .map(|prev| now.signed_duration_since(prev) >= Duration::hours(6))
                    .unwrap_or(true);
                if cooldown_ok {
                    *streak = 0;
                    *last_at = Some(now);
                    true
                } else {
                    false
                }
            }
        };

        if !should_update {
            return;
        }

        let core = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::System,
                    "self_heal",
                    "Tự sửa ngầm: Phát hiện lỗi đọc luồng lặp lại, đang tự cập nhật yt-dlp...",
                )
                .error_code("SELF_HEAL_YTDLP_UPDATE"),
            );
            let _guard = core.tool_update_lock.lock().await;
            // Re-check long-running busy state after acquiring lock so we don't overwrite yt-dlp mid-record.
            if core.tools_update_long_busy_reason().await.is_some()
                || !core.starting_channels.lock().await.is_empty()
            {
                return;
            }
            // Wait for concurrent short yt-dlp probes to drain before replacing the binary.
            if !core.wait_for_short_tool_activity(8_000).await {
                return;
            }
            let proxy = {
                let s = core.settings.read_unpoisoned();
                resolve_effective_proxy(&s, Platform::Generic)
            };
            core.tools_update_in_progress
                .store(true, std::sync::atomic::Ordering::Release);
            let dl_res = download_or_update_ytdlp(&core.app_data_dir, proxy.as_deref()).await;
            core.tools_update_in_progress
                .store(false, std::sync::atomic::Ordering::Release);
            match dl_res {
                Ok(ver) => {
                    core.refresh_engine_status().await;
                    core.emit_state(&app);
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Info,
                            crate::activity_log::LogCategory::System,
                            "self_heal",
                            format!("Tự sửa ngầm hoàn tất: Đã cập nhật yt-dlp lên bản {}", ver),
                        )
                        .error_code("SELF_HEAL_YTDLP_UPDATE"),
                    );
                }
                Err(e) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Warn,
                            crate::activity_log::LogCategory::System,
                            "self_heal",
                            format!("Tự sửa ngầm thất bại khi cập nhật yt-dlp: {}", e),
                        )
                        .error_code("TOOL_UPDATE_YTDLP_FAIL"),
                    );
                }
            }
        });
    }

    pub async fn maybe_self_heal_channel_engine(
        &self,
        app: &AppHandle,
        channel_id: &str,
        fail_count: u32,
    ) {
        if fail_count < 2 || !self.settings.read_unpoisoned().auto_self_heal_enabled {
            return;
        }
        if !self.engine_status.read_unpoisoned().streamlink_available {
            return;
        }
        {
            let swapped = self.self_heal_engine_swapped_channels.lock().await;
            if swapped.contains(channel_id) {
                return;
            }
        }

        let updated_ch = {
            let mut map = self.channels.write_unpoisoned();
            let Some(ch) = map.get_mut(channel_id) else {
                return;
            };
            if !ch.platform.supports_streamlink() {
                return;
            }
            let current_override = ch.engine_override.unwrap_or(EnginePreference::Auto);
            if current_override == EnginePreference::Streamlink {
                return;
            }
            ch.engine_override = Some(EnginePreference::Streamlink);
            ch.clone()
        };

        {
            let mut swapped = self.self_heal_engine_swapped_channels.lock().await;
            swapped.insert(channel_id.to_string());
        }

        let _ = self.db.update_channel_existing(&updated_ch);
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                crate::activity_log::LogCategory::Recording,
                "self_heal",
                format!(
                    "Tự sửa ngầm: Đã chuyển kênh '{}' sang Engine dự phòng Streamlink sau {} lỗi liên tiếp",
                    updated_ch.display_name, fail_count
                ),
            )
            .channel(
                updated_ch.id.clone(),
                updated_ch.display_name.clone(),
                updated_ch.platform.as_str(),
            )
            .error_code("SELF_HEAL_ENGINE_FALLBACK"),
        );
        self.emit_state(app);
    }

    pub async fn count_orphaned_sessions(&self) -> usize {
        let temp_roots = self.settings.read_unpoisoned().all_temp_roots();
        let mut active_ids: HashSet<String> = {
            let lock = self.sessions.lock().await;
            lock.values().map(|s| s.session_id.clone()).collect()
        };
        {
            let fin = self.finalizing_sessions.lock().await;
            active_ids.extend(fin.iter().cloned());
        }
        {
            let starting = self.starting_session_ids.lock().await;
            active_ids.extend(starting.iter().cloned());
        }
        let mut count = 0usize;
        for root in temp_roots {
            let tmp_root = root.join(".tmp_sessions");
            if !tmp_root.is_dir() {
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(&tmp_root) {
                count += entries
                    .flatten()
                    .filter(|e| {
                        let p = e.path();
                        if !p.is_dir() {
                            return false;
                        }
                        let sid = e.file_name().to_string_lossy().to_string();
                        !active_ids.contains(&sid)
                    })
                    .count();
            }
        }
        count
    }

    pub async fn run_system_health_check(&self, check_network: bool) -> SystemHealthReport {
        self.refresh_engine_status().await;
        let settings = self.settings.read_unpoisoned().clone();
        let eng = self.engine_status.read_unpoisoned().clone();
        let mut items: Vec<HealthCheckItem> = Vec::new();

        // 1. Tools check
        if !eng.ffmpeg_available {
            items.push(HealthCheckItem {
                id: "tools".to_string(),
                title: "Công cụ ghi hình (FFmpeg / yt-dlp)".to_string(),
                status: HealthCheckStatus::Error,
                summary: "Chưa tìm thấy FFmpeg — không thể ghi hình hoặc đóng gói MP4.".to_string(),
                detail: None,
                fix_action_id: Some("install_ffmpeg".to_string()),
                fix_label: Some("Tải FFmpeg ngay".to_string()),
                settings_category: Some("engines".to_string()),
                affected_platform: None,
                affected_channel_id: None,
            });
        } else if !eng.ytdlp_available {
            items.push(HealthCheckItem {
                id: "tools".to_string(),
                title: "Công cụ ghi hình (FFmpeg / yt-dlp)".to_string(),
                status: HealthCheckStatus::Error,
                summary: "Chưa tìm thấy yt-dlp — không thể bắt tín hiệu nhiều nền tảng.".to_string(),
                detail: None,
                fix_action_id: Some("install_ytdlp".to_string()),
                fix_label: Some("Tải yt-dlp ngay".to_string()),
                settings_category: Some("engines".to_string()),
                affected_platform: None,
                affected_channel_id: None,
            });
        } else {
            let sl_note = if eng.streamlink_available {
                "Streamlink: sẵn sàng"
            } else {
                "Streamlink: chưa cài (tùy chọn)"
            };
            items.push(HealthCheckItem {
                id: "tools".to_string(),
                title: "Công cụ ghi hình (FFmpeg / yt-dlp)".to_string(),
                status: HealthCheckStatus::Ok,
                summary: format!(
                    "FFmpeg {} • yt-dlp {} • {}",
                    eng.ffmpeg_version.as_deref().unwrap_or("OK"),
                    eng.ytdlp_version.as_deref().unwrap_or("OK"),
                    sl_note
                ),
                detail: None,
                fix_action_id: None,
                fix_label: None,
                settings_category: Some("engines".to_string()),
                affected_platform: None,
                affected_channel_id: None,
            });
        }

        // 2. Storage check
        let min_free_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
        let max_folder_bytes = settings.max_folder_size_gb.saturating_mul(1024 * 1024 * 1024);
        let near_quota = max_folder_bytes > 0
            && eng.save_dir_used_bytes.saturating_mul(100) >= max_folder_bytes.saturating_mul(90);

        if min_free_bytes > 0 && eng.disk_free_bytes < min_free_bytes {
            items.push(HealthCheckItem {
                id: "storage".to_string(),
                title: "Dung lượng ổ đĩa lưu trữ".to_string(),
                status: HealthCheckStatus::Error,
                summary: format!(
                    "Ổ đĩa chỉ còn trống {} (ngưỡng an toàn {} GB).",
                    format_bytes_gb(eng.disk_free_bytes),
                    settings.min_free_disk_gb
                ),
                detail: Some(settings.save_dir.clone()),
                fix_action_id: Some("clean_junk".to_string()),
                fix_label: Some("Dọn rác hệ thống".to_string()),
                settings_category: Some("recording".to_string()),
                affected_platform: None,
                affected_channel_id: None,
            });
        } else if near_quota {
            items.push(HealthCheckItem {
                id: "storage".to_string(),
                title: "Dung lượng ổ đĩa lưu trữ".to_string(),
                status: HealthCheckStatus::Warn,
                summary: format!(
                    "Thư mục đã dùng {} / {} GB (≥ 90% hạn mức).",
                    format_bytes_gb(eng.save_dir_used_bytes),
                    settings.max_folder_size_gb
                ),
                detail: Some(settings.save_dir.clone()),
                fix_action_id: Some("run_auto_prune".to_string()),
                fix_label: Some("Chạy Auto-Prune".to_string()),
                settings_category: Some("recording".to_string()),
                affected_platform: None,
                affected_channel_id: None,
            });
        } else {
            items.push(HealthCheckItem {
                id: "storage".to_string(),
                title: "Dung lượng ổ đĩa lưu trữ".to_string(),
                status: HealthCheckStatus::Ok,
                summary: format!(
                    "Còn trống {} • Thư mục đang dùng {}.",
                    format_bytes_gb(eng.disk_free_bytes),
                    format_bytes_gb(eng.save_dir_used_bytes)
                ),
                detail: Some(settings.save_dir.clone()),
                fix_action_id: None,
                fix_label: None,
                settings_category: Some("recording".to_string()),
                affected_platform: None,
                affected_channel_id: None,
            });
        }

        // 3. Orphaned sessions check
        let orphaned_session_count = self.count_orphaned_sessions().await;
        if orphaned_session_count > 0 {
            items.push(HealthCheckItem {
                id: "orphaned_sessions".to_string(),
                title: "Phiên ghi hình tạm (.ts) chưa đóng gói".to_string(),
                status: HealthCheckStatus::Warn,
                summary: format!(
                    "Phát hiện {} phiên tạm chưa được ghép thành MP4.",
                    orphaned_session_count
                ),
                detail: None,
                fix_action_id: Some("recover_orphaned_sessions".to_string()),
                fix_label: Some(format!("Khôi phục {} phiên", orphaned_session_count)),
                settings_category: None,
                affected_platform: None,
                affected_channel_id: None,
            });
        } else {
            items.push(HealthCheckItem {
                id: "orphaned_sessions".to_string(),
                title: "Phiên ghi hình tạm (.ts) chưa đóng gói".to_string(),
                status: HealthCheckStatus::Ok,
                summary: "Không có phiên tạm nào bị kẹt.".to_string(),
                detail: None,
                fix_action_id: None,
                fix_label: None,
                settings_category: None,
                affected_platform: None,
                affected_channel_id: None,
            });
        }

        // 4. Channels health check
        let (issue_channel_count, login_ch, geo_ch) = {
            let map = self.channels.read_unpoisoned();
            let mut issues = 0usize;
            let mut login_target: Option<(String, String)> = None;
            let mut geo_target: Option<(String, String)> = None;
            for ch in map.values() {
                match ch.status {
                    ChannelStatus::LoginRequired => {
                        issues += 1;
                        if login_target.is_none() {
                            login_target =
                                Some((ch.id.clone(), ch.platform.as_str().to_string()));
                        }
                    }
                    ChannelStatus::GeoBlocked => {
                        issues += 1;
                        if geo_target.is_none() {
                            geo_target =
                                Some((ch.id.clone(), ch.platform.as_str().to_string()));
                        }
                    }
                    ChannelStatus::Error
                    | ChannelStatus::RateLimited
                    | ChannelStatus::DiskFull
                    | ChannelStatus::StorageFull => {
                        issues += 1;
                    }
                    _ => {}
                }
            }
            (issues, login_target, geo_target)
        };

        if let Some((cid, plat)) = login_ch {
            items.push(HealthCheckItem {
                id: "channels_health".to_string(),
                title: "Trạng thái các kênh theo dõi".to_string(),
                status: HealthCheckStatus::Warn,
                summary: format!(
                    "Có {} kênh cần chú ý, trong đó có kênh cần đăng nhập lại.",
                    issue_channel_count
                ),
                detail: None,
                fix_action_id: Some("open_platform_login".to_string()),
                fix_label: Some("Đăng nhập lại nền tảng".to_string()),
                settings_category: Some("accounts".to_string()),
                affected_platform: Some(plat),
                affected_channel_id: Some(cid),
            });
        } else if let Some((cid, plat)) = geo_ch {
            items.push(HealthCheckItem {
                id: "channels_health".to_string(),
                title: "Trạng thái các kênh theo dõi".to_string(),
                status: HealthCheckStatus::Warn,
                summary: format!(
                    "Có {} kênh lỗi / bị chặn vùng địa lý.",
                    issue_channel_count
                ),
                detail: None,
                fix_action_id: Some("open_settings_network".to_string()),
                fix_label: Some("Mở cài đặt Proxy".to_string()),
                settings_category: Some("network".to_string()),
                affected_platform: Some(plat),
                affected_channel_id: Some(cid),
            });
        } else if issue_channel_count > 0 {
            items.push(HealthCheckItem {
                id: "channels_health".to_string(),
                title: "Trạng thái các kênh theo dõi".to_string(),
                status: HealthCheckStatus::Warn,
                summary: format!("Có {} kênh đang ở trạng thái lỗi / giới hạn quét.", issue_channel_count),
                detail: None,
                fix_action_id: Some("recheck_all_channels".to_string()),
                fix_label: Some("Quét lại tất cả kênh".to_string()),
                settings_category: None,
                affected_platform: None,
                affected_channel_id: None,
            });
        } else {
            items.push(HealthCheckItem {
                id: "channels_health".to_string(),
                title: "Trạng thái các kênh theo dõi".to_string(),
                status: HealthCheckStatus::Ok,
                summary: "Tất cả kênh đang hoạt động bình thường.".to_string(),
                detail: None,
                fix_action_id: None,
                fix_label: None,
                settings_category: None,
                affected_platform: None,
                affected_channel_id: None,
            });
        }

        // 5. Network diagnostic (optional)
        if check_network {
            let report = diagnose_adult_network(&settings).await;
            let blocked_count = report
                .results
                .iter()
                .filter(|r| !matches!(r.status, SiteDiagnosticStatus::Ok))
                .count();
            if blocked_count > 0 {
                items.push(HealthCheckItem {
                    id: "network_adult".to_string(),
                    title: "Kết nối mạng & vượt chặn DNS/SNI".to_string(),
                    status: HealthCheckStatus::Warn,
                    summary: report.summary.clone(),
                    detail: Some(
                        report
                            .results
                            .iter()
                            .filter(|r| !matches!(r.status, SiteDiagnosticStatus::Ok))
                            .map(|r| format!("{}: {}", r.label, r.detail))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                    fix_action_id: Some("open_settings_network".to_string()),
                    fix_label: Some("Mở cấu hình Mạng & Proxy".to_string()),
                    settings_category: Some("network".to_string()),
                    affected_platform: None,
                    affected_channel_id: None,
                });
            } else {
                items.push(HealthCheckItem {
                    id: "network_adult".to_string(),
                    title: "Kết nối mạng & vượt chặn DNS/SNI".to_string(),
                    status: HealthCheckStatus::Ok,
                    summary: report.summary,
                    detail: None,
                    fix_action_id: None,
                    fix_label: None,
                    settings_category: Some("network".to_string()),
                    affected_platform: None,
                    affected_channel_id: None,
                });
            }
        }

        let overall_status = items.iter().fold(HealthCheckStatus::Ok, |acc, item| {
            match (acc, item.status) {
                (HealthCheckStatus::Error, _) | (_, HealthCheckStatus::Error) => {
                    HealthCheckStatus::Error
                }
                (HealthCheckStatus::Warn, _) | (_, HealthCheckStatus::Warn) => {
                    HealthCheckStatus::Warn
                }
                _ => HealthCheckStatus::Ok,
            }
        });

        SystemHealthReport {
            checked_at: Utc::now().to_rfc3339(),
            overall_status,
            items,
            orphaned_session_count,
            issue_channel_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_channel(enabled: bool, status: ChannelStatus) -> Channel {
        Channel {
            id: "c1".into(),
            url: "https://chaturbate.com/test/".into(),
            platform: Platform::Chaturbate,
            streamer_slug: "test".into(),
            display_name: "test".into(),
            enabled,
            resolution_override: None,
            engine_override: None,
            record_mode_override: None,
            status,
            status_detail: None,
            active_session_id: None,
            current_part: 0,
            recording_started_at: None,
            live_detected_at: None,
            recorded_bytes: 0,
            recorded_duration_secs: 0,
            resolved_resolution: None,
            grace_until: None,
            last_checked_at: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            avatar_images: Vec::new(),
            screenshot_enabled_override: None,
            screenshot_interval_override: None,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: Vec::new(),
            title_exclude_keywords: Vec::new(),
            auto_split_max_minutes_override: None,
            auto_split_max_mb_override: None,
        }
    }

    #[test]
    fn refreshable_filter_skips_unrefreshable_channels() {
        assert!(AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::Monitoring
        )));
        assert!(AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::Error
        )));
        assert!(AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::RateLimited
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            false,
            ChannelStatus::Monitoring
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::Recording
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::GraceWait
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::Finalizing
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::Checking
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::PausedByUser
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::PendingApproval
        )));
        assert!(!AppCore::is_channel_refreshable(&sample_channel(
            true,
            ChannelStatus::DeclinedLive
        )));
    }

    #[test]
    fn choose_recording_transport_routes_dash_and_socks_non_hls_to_ytdlp_pipe() {
        let mut ch = sample_channel(true, ChannelStatus::Monitoring);
        ch.platform = Platform::YouTube;
        ch.url = "https://www.youtube.com/@demo/live".into();

        let dash_stream = ResolvedStream {
            stream_url: "https://manifest.example.com/video.mpd".into(),
            http_headers: HashMap::new(),
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: Some("1080p".into()),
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
        assert_eq!(
            AppCore::choose_recording_transport(&ch, &dash_stream, true, false, false),
            RecordingTransport::YtDlpPipe
        );

        let fb_ch = Channel {
            platform: Platform::Facebook,
            url: "https://www.facebook.com/Sparta/live".into(),
            ..ch.clone()
        };
        assert_eq!(
            AppCore::choose_recording_transport(&fb_ch, &dash_stream, true, false, false),
            RecordingTransport::HlsRelay
        );
        assert_eq!(
            AppCore::choose_recording_transport(&fb_ch, &dash_stream, true, false, true),
            RecordingTransport::HlsRelay
        );

        let flv_stream = ResolvedStream {
            stream_url: "https://pull.example.com/live/room.flv".into(),
            http_headers: HashMap::new(),
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: Some("720p".into()),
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
        assert_eq!(
            AppCore::choose_recording_transport(&ch, &flv_stream, true, false, true),
            RecordingTransport::YtDlpPipe
        );
        assert_eq!(
            AppCore::choose_recording_transport(&ch, &flv_stream, true, false, false),
            RecordingTransport::DirectFfmpeg
        );

        let sl_stream = ResolvedStream {
            resolved_by_streamlink: true,
            ..flv_stream
        };
        assert_eq!(
            AppCore::choose_recording_transport(&ch, &sl_stream, true, false, true),
            RecordingTransport::DirectFfmpeg
        );

        let mfc_ch = Channel {
            platform: Platform::MyFreeCams,
            ..ch
        };
        let mfc_hls = ResolvedStream {
            stream_url: "https://video887.myfreecams.com/NxServer/ngrp:mfc_123456.f4v_cmaf/playlist.m3u8".into(),
            http_headers: HashMap::new(),
            audio_url: None,
            audio_headers: HashMap::new(),
            resolution_label: Some("720p".into()),
            height: Some(720),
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
        assert_eq!(
            AppCore::choose_recording_transport(&mfc_ch, &mfc_hls, true, true, false),
            RecordingTransport::HlsRelay
        );

        let sp_ch = Channel {
            platform: Platform::SinParty,
            ..mfc_ch
        };
        assert_eq!(
            AppCore::choose_recording_transport(&sp_ch, &mfc_hls, true, true, false),
            RecordingTransport::HlsRelay
        );
    }

    #[test]
    fn stripchat_public_fast_status_reconciles_false_private_probe() {
        let priv_probe = ProbeResult::AwayOrPrivate("Phòng đang ở chế độ riêng tư (Private)".into());

        // Stripchat Public + AwayOrPrivate -> explicit compatibility Error
        let reconciled = reconcile_stripchat_probe_with_fast_status(
            Platform::Stripchat,
            Some(&FastRoomStatus::Public),
            priv_probe.clone(),
        );
        assert!(matches!(
            reconciled,
            ProbeResult::Error(msg) if msg.contains("Stripchat đang Public") && msg.contains("Mouflon")
        ));

        // Stripchat Unknown / None / Private + AwayOrPrivate -> keep AwayOrPrivate
        for status in [
            None,
            Some(FastRoomStatus::Unknown),
            Some(FastRoomStatus::Private("Private".into())),
        ] {
            let res = reconcile_stripchat_probe_with_fast_status(
                Platform::Stripchat,
                status.as_ref(),
                priv_probe.clone(),
            );
            assert!(matches!(res, ProbeResult::AwayOrPrivate(_)));
        }

        // Non-Stripchat (e.g. Chaturbate) Public + AwayOrPrivate -> keep AwayOrPrivate
        let cb_res = reconcile_stripchat_probe_with_fast_status(
            Platform::Chaturbate,
            Some(&FastRoomStatus::Public),
            priv_probe,
        );
        assert!(matches!(cb_res, ProbeResult::AwayOrPrivate(_)));
    }

    #[test]
    fn compute_staggered_split_secs_is_deterministic_and_bounded() {
        assert_eq!(compute_staggered_split_secs("s1", 0), 0);
        // Under 20 min: no jitter
        assert_eq!(compute_staggered_split_secs("s1", 10), 600);
        assert_eq!(compute_staggered_split_secs("s2", 15), 900);
        // 45 min (2700s): ±10% = ±270s
        let v1 = compute_staggered_split_secs("session-alpha", 45);
        let v1_again = compute_staggered_split_secs("session-alpha", 45);
        assert_eq!(v1, v1_again);
        assert!((2430..=2970).contains(&v1));
        // 120 min (7200s): capped at ±300s (5 min)
        let v2 = compute_staggered_split_secs("session-beta", 120);
        assert!((6900..=7500).contains(&v2));
    }

    #[tokio::test]
    async fn dynamic_concurrency_gate_enforces_and_updates_limits() {
        let gate = Arc::new(DynamicConcurrencyGate::new(1));
        assert_eq!(gate.available_permits(), 1);
        let p1 = gate.acquire().await;
        assert_eq!(gate.available_permits(), 0);

        let g2 = Arc::clone(&gate);
        let waiter = tokio::spawn(async move {
            let _p = g2.acquire().await;
        });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());

        // Raising limit to 2 wakes the waiter immediately
        gate.set_limit(2);
        tokio::time::timeout(std::time::Duration::from_secs(2), waiter)
            .await
            .expect("waiter should acquire after set_limit(2)")
            .expect("waiter task ok");
        assert_eq!(gate.available_permits(), 1);

        // Lowering limit back to 1 while p1 is still held leaves 0 permits and doesn't deadlock
        gate.set_limit(1);
        assert_eq!(gate.available_permits(), 0);
        drop(p1);
        assert_eq!(gate.available_permits(), 1);
    }

    #[test]
    fn min_duration_enforcement_rules_match_user_setting_semantics() {
        // Manual stop always keeps recording regardless of split or checkbox.
        assert!(!should_enforce_min_duration_for_finalize_end(true, 0, false));
        assert!(!should_enforce_min_duration_for_finalize_end(true, 0, true));
        assert!(!should_enforce_min_duration_for_finalize_end(true, 10, true));

        // Non-split automatic end (live ended / dropped) ALWAYS enforces min duration.
        assert!(should_enforce_min_duration_for_finalize_end(false, 0, true));
        assert!(should_enforce_min_duration_for_finalize_end(false, 0, false));

        // Auto-Split tail respects skip_split_and_recovery checkbox.
        assert!(!should_enforce_min_duration_for_finalize_end(false, 12, true));
        assert!(should_enforce_min_duration_for_finalize_end(false, 12, false));

        // Normal Auto-Split part ALWAYS enforces min duration (so resolution-split sub-clips < 5m are dropped).
        assert!(should_enforce_min_duration_for_auto_split(false, true));
        assert!(should_enforce_min_duration_for_auto_split(false, false));

        // Emergency SSD rollover respects skip_split_and_recovery checkbox.
        assert!(!should_enforce_min_duration_for_auto_split(true, true));
        assert!(should_enforce_min_duration_for_auto_split(true, false));
    }
}
