use crate::cleaner::{
    clean_junk_blocking, collect_locked_thumb_ids, collect_valid_ids_from_db,
    purge_deleted_editor_media_tokens, scan_junk_blocking, CleanJunkRequest, CleanJunkResult,
    CleanerContext, JunkScanReport,
};
use crate::db::Database;
use crate::library_sync::{is_path_under_dir, sync_recordings_with_save_dir, ActiveWriteGuard};
use crate::models::{
    AppSettings, AppStateSnapshot, Channel, ChannelStatus, EnginePreference, EngineStatus,
    Platform, RecordMode, RecordingEntry,
};
use crate::platform::sanitize_filename_segment;
use crate::preview_server::{HlsRelayEntry, ThumbLockMap};
use crate::recorder::{
    capture_latest_segment_snapshot, finalize_session_to_mp4_with_guard, find_latest_segment_fast,
    get_session_metrics, graceful_stop_session_processes, infer_session_time_bounds,
    read_playlist_duration_secs, read_session_meta, start_or_resume_ffmpeg_monitored,
    start_or_resume_ytdlp_pipe_monitored, summarize_session_stderr,
    update_session_metrics_incremental, write_session_meta, ActiveSession, RecordingTransport,
    SessionMetricsTracker, SessionRecoveryMeta,
};
use crate::resolver::{
    check_cam_room_status_fast, probe_channel_skip_fast_precheck, supports_fast_room_status,
    FastRoomStatus, ProbeResult, ResolvedStream,
};
use crate::security::RwLockExt;
use crate::tools::{
    check_engine_status, format_bytes_gb, query_disk_space_async, query_save_dir_video_bytes_async,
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
    pub recovery_done: Arc<Notify>,
    pub recovery_completed: Arc<std::sync::atomic::AtomicBool>,
    pub pending_approvals: Arc<Mutex<HashMap<String, PendingApprovalEntry>>>,
    pub declined_offline_streak: Arc<Mutex<HashMap<String, u8>>>,
    pub next_poll_at: Arc<Mutex<HashMap<String, DateTime<Utc>>>>,
    pub probe_semaphore: Arc<Semaphore>,
    pub fast_status_semaphore: Arc<Semaphore>,
    pub platform_semaphores: Arc<Mutex<HashMap<Platform, Arc<Semaphore>>>>,
    pub preview_port: u16,
    pub engine_status: Arc<RwLock<EngineStatus>>,
    pub wake_notify: Arc<Notify>,
    pub editor_media: Arc<RwLock<HashMap<String, PathBuf>>>,
    pub editor_export_queue: Arc<crate::editor::EditorExportQueue>,
    pub editor_analysis_cancels: Arc<Mutex<HashMap<String, (String, tokio::sync::watch::Sender<bool>)>>>,
    pub thumb_semaphore: Arc<Semaphore>,
    pub thumb_locks: ThumbLockMap,
    pub screenshot_in_flight: Arc<Mutex<HashSet<String>>>,
    pub screenshot_semaphore: Arc<Semaphore>,
    pub hls_relays: Arc<RwLock<HashMap<String, HlsRelayEntry>>>,
    pub active_write_paths: Arc<RwLock<HashSet<String>>>,
    pub consecutive_record_failures: Arc<Mutex<HashMap<String, u32>>>,
    pub library_sync_lock: Arc<Mutex<()>>,
    pub recovery_lock: Arc<Mutex<()>>,
    pub finalize_semaphore: Arc<Semaphore>,
    pub finalizing_sessions: Arc<Mutex<HashSet<String>>>,
    pub relay_verify_in_flight: Arc<Mutex<HashSet<String>>>,
}

impl AppCore {
    pub fn snapshot(&self) -> AppStateSnapshot {
        let mut channels_vec: Vec<Channel> = {
            let map = self.channels.read_unpoisoned();
            map.values().cloned().collect()
        };
        channels_vec.sort_by(|a, b| a.created_at.cmp(&b.created_at));

        let settings = self.settings.read_unpoisoned().clone();
        let engine_status = self.engine_status.read_unpoisoned().clone();

        AppStateSnapshot {
            channels: channels_vec,
            settings,
            preview_port: self.preview_port,
            engine_status,
        }
    }

    pub fn emit_state(&self, app: &AppHandle) {
        let snap = self.snapshot();
        let _ = app.emit("state-updated", snap);
    }

    pub fn emit_recordings(&self, app: &AppHandle) {
        if let Ok(list) = self.db.list_recordings() {
            let save_dir = self.settings.read_unpoisoned().save_dir.clone();
            let save_dir_path = std::path::Path::new(&save_dir);
            let filtered: Vec<RecordingEntry> = list
                .into_iter()
                .filter(|r| is_path_under_dir(std::path::Path::new(&r.file_path), save_dir_path))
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
        let active_snapshot = {
            self.active_write_paths
                .read_unpoisoned()
                .clone()
        };

        let (entries, changed) = sync_recordings_with_save_dir(
            &self.db,
            &self.app_data_dir,
            ffmpeg_opt.as_deref(),
            &settings.save_dir,
            &active_snapshot,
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
        let status = check_engine_status(&settings, &self.app_data_dir).await;
        {
            let mut lock = self.engine_status.write_unpoisoned();
            *lock = status.clone();
        }
        status
    }

    pub async fn check_folder_quota_status(&self, settings: &AppSettings) -> Option<(u64, u64)> {
        let used_bytes = query_save_dir_video_bytes_async(&settings.save_dir).await;
        {
            let mut eng = self.engine_status.write_unpoisoned();
            eng.save_dir_used_bytes = used_bytes;
        }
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

    pub fn is_channel_refreshable(ch: &Channel) -> bool {
        ch.enabled
            && matches!(
                ch.status,
                ChannelStatus::Monitoring
                    | ChannelStatus::Private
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
                && ytdlp_available
                && stream.audio_url.is_none()
            {
                return RecordingTransport::YtDlpPipe;
            }
            return RecordingTransport::HlsRelay;
        }
        if channel.platform.is_adult() && ytdlp_available && stream.audio_url.is_none() {
            return RecordingTransport::YtDlpPipe;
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
    ) -> (ResolvedStream, Vec<String>, bool) {
        let is_socks_proxy = proxy_url
            .map(|p| {
                let l = p.trim().to_ascii_lowercase();
                l.starts_with("socks")
            })
            .unwrap_or(false);
        let should_relay_platform = impersonate_browser
            || is_socks_proxy
            || platform.is_adult()
            || matches!(
                platform,
                Platform::Kick
                    | Platform::TikTok
                    | Platform::Douyin
                    | Platform::Facebook
                    | Platform::Instagram
                    | Platform::Bilibili
                    | Platform::Soop
                    | Platform::Bigo
                    | Platform::Rumble
            );
        let is_hls = stream.is_hls || stream.stream_url.contains(".m3u8");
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
        let platform_cfg = settings.platforms.get(&channel.platform);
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
                    platform_cfg,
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
        );
        let actual_transport = if used_relay {
            RecordingTransport::HlsRelay
        } else {
            RecordingTransport::DirectFfmpeg
        };
        let ffmpeg_proxy = if used_relay { None } else { proxy_ref };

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

    pub fn release_hls_relays(&self, tokens: &[String]) {
        if tokens.is_empty() {
            return;
        }
        let mut map = self.hls_relays.write_unpoisoned();
        for tok in tokens {
            map.remove(tok);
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
                entry
                    .consecutive_playlist_denied
                    .load(std::sync::atomic::Ordering::Relaxed)
            })
            .max()
            .unwrap_or(0)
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
        let (free_bytes, _) = query_disk_space_async(&settings.save_dir).await;
        let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
        if free_bytes > 0 && free_bytes < min_bytes {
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

        // Folder quota guard before starting a new recording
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
                let in_sessions = sessions.contains_key(channel_id);
                drop(starting);
                drop(sessions);
                // Prevent channels from staying stuck in `Checking` when skipped transiently
                self.update_channel_state(channel_id, |c| {
                    if c.status == ChannelStatus::Checking {
                        c.status = if in_sessions {
                            ChannelStatus::Recording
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
            let session_dir = PathBuf::from(&settings.save_dir)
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
                        };
                        if let Err(err) = write_session_meta(&session_dir, &recovery_meta).await {
                            crate::logger::warn(&format!(
                                "Could not write session_meta.json for {}: {}",
                                session_id, err
                            ));
                        }
                        let active = ActiveSession {
                            session_id: session_id.clone(),
                            channel_id: channel_id.to_string(),
                            session_dir,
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
                        Ok(())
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
            lock.remove(channel_id)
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
                    ch.recorded_bytes = 0;
                    ch.recorded_duration_secs = 0;
                    ch.grace_until = None;
                    ch.last_screenshot_at = None;
                });
                if let Some(ref a) = app {
                    self.emit_state(a);
                }
            }
            return;
        };

        let channel_snap = {
            let map = self.channels.read_unpoisoned();
            map.get(channel_id).cloned()
        };

        {
            let mut fin = self.finalizing_sessions.lock().await;
            fin.insert(session.session_id.clone());
        }

        // Mark finalizing immediately so monitor loop / UI stay responsive while remux runs in background
        let last_live_ts = (session.last_recorded_bytes > 0)
            .then(|| session.last_progress_at.to_rfc3339());
        self.update_channel_state(channel_id, |ch| {
            ch.status = ChannelStatus::Finalizing;
            ch.status_detail = Some("Đang dừng ghi & chờ đóng gói MP4...".to_string());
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
            let playlist_dur = read_playlist_duration_secs(&session.session_dir);
            let dur_secs = if playlist_dur > 0 { playlist_dur } else { est_dur };
            let settings = core.settings.read_unpoisoned().clone();
            let ffmpeg_opt = resolve_ffmpeg_path(&settings, &core.app_data_dir);
            let mut finalize_err_msg: Option<String> = None;

            if let (Some(ffmpeg), Some(ch)) = (ffmpeg_opt, channel_snap.as_ref()) {
                if core.finalize_semaphore.available_permits() == 0 {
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

                let _finalize_permit = core.finalize_semaphore.acquire().await;
                {
                    let mut updated = false;
                    core.update_channel_state(&channel_id_owned, |c| {
                        if c.status == ChannelStatus::Finalizing {
                            c.status_detail = Some("Đang đóng gói MP4...".to_string());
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
                    started_at: session.started_at.to_rfc3339(),
                    resolved_resolution: session.resolved_resolution.clone(),
                };
                if let Err(err) = core
                    .finalize_session_dir_and_record(
                        app.as_ref(),
                        &ffmpeg,
                        &settings.save_dir,
                        &session.session_dir,
                        &meta,
                        dur_secs,
                        bytes_before,
                        Utc::now().to_rfc3339(),
                    )
                    .await
                {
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
            } else {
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

            let mut transitioned = false;
            core.update_channel_state(&channel_id_owned, |ch| {
                if ch.status == ChannelStatus::Finalizing {
                    ch.status = target_status;
                    ch.status_detail = final_detail;
                    ch.recorded_bytes = 0;
                    ch.recorded_duration_secs = 0;
                    ch.resolved_resolution = None;
                    transitioned = true;
                }
            });

            if transitioned {
                if let Some(ref a) = app {
                    core.emit_state(a);
                }
            }
        });
    }

    fn build_unique_recording_output_path(
        save_dir: &str,
        meta: &SessionRecoveryMeta,
    ) -> PathBuf {
        let parsed_started = DateTime::parse_from_rfc3339(&meta.started_at)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());
        let local_started: DateTime<Local> = parsed_started.with_timezone(&Local);
        let ts = local_started.format("%Y-%m-%d_%H-%M-%S").to_string();
        let folder_source = if meta.channel_name.trim().is_empty() {
            &meta.streamer_slug
        } else {
            &meta.channel_name
        };
        let folder_name = sanitize_filename_segment(folder_source);
        let out_dir = PathBuf::from(save_dir)
            .join(meta.platform.as_str())
            .join(&folder_name);

        let base_stem = format!("{}_p{}", ts, meta.part_number);
        let candidate = out_dir.join(format!("{}.mp4", base_stem));
        if !candidate.exists() && !candidate.with_extension("mkv").exists() {
            return candidate;
        }

        for idx in 2..=999u32 {
            let next_candidate = out_dir.join(format!("{}_r{}.mp4", base_stem, idx));
            if !next_candidate.exists() && !next_candidate.with_extension("mkv").exists() {
                return next_candidate;
            }
        }

        out_dir.join(format!("{}_{}.mp4", base_stem, Uuid::new_v4().simple()))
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
    ) -> Result<Vec<RecordingEntry>, String> {
        let started_inst = std::time::Instant::now();
        let out_path = Self::build_unique_recording_output_path(save_dir, meta);
        let mkv_fallback = out_path.with_extension("mkv");
        let mut write_guard = ActiveWriteGuard::new(
            Arc::clone(&self.active_write_paths),
            &[&out_path, &mkv_fallback],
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

        let final_items =
            finalize_session_to_mp4_with_guard(ffmpeg, session_dir, &out_path, Some(&mut write_guard))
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

        let mut inserted = Vec::with_capacity(final_items.len());
        let multi = final_items.len() > 1;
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

            let duration_secs = if item.duration_secs > 0 {
                if !multi && dur_secs_hint > 0 {
                    item.duration_secs.max(dur_secs_hint)
                } else {
                    item.duration_secs
                }
            } else {
                dur_secs_hint.max(1)
            };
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
                part_number: meta.part_number.saturating_add(idx as u32),
                duration_secs,
                file_size_bytes: final_size,
                resolution,
                started_at: meta.started_at.clone(),
                ended_at: ended_at_iso.clone(),
                is_edited: false,
                is_external: false,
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

        Ok(inserted)
    }

    pub async fn recover_orphaned_sessions(&self, app: Option<&AppHandle>) -> usize {
        let _recovery_guard = self.recovery_lock.lock().await;
        let settings = self.settings.read_unpoisoned().clone();
        let tmp_root = PathBuf::from(&settings.save_dir).join(".tmp_sessions");
        if !tmp_root.is_dir() {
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

        let Ok(entries) = std::fs::read_dir(&tmp_root) else {
            return 0;
        };
        let mut candidate_dirs: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let session_id = entry.file_name().to_string_lossy().to_string();
            if active_session_ids.contains(&session_id) {
                continue;
            }
            candidate_dirs.push((session_id, path));
        }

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

            let (bytes_before, est_dur, seg_count) = get_session_metrics(&session_dir);
            if seg_count == 0 || bytes_before == 0 {
                let _ = tokio::fs::remove_dir_all(&session_dir).await;
                continue;
            }

            let _finalize_permit = self.finalize_semaphore.acquire().await;
            let dur_secs = read_playlist_duration_secs(&session_dir).max(est_dur);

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
            });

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
                )
                .await
            {
                Ok(entries) if !entries.is_empty() => {
                    recovered_count += entries.len();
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
        let save_dir = {
            let s = self.settings.read_unpoisoned();
            s.save_dir.clone()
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
        let mem_channel_ids: HashSet<String> = {
            let map = self.channels.read_unpoisoned();
            map.keys().cloned().collect()
        };
        let (valid_recording_ids, valid_channel_ids) =
            collect_valid_ids_from_db(&self.db, mem_channel_ids);
        let locked_thumb_ids = collect_locked_thumb_ids(&self.thumb_locks).await;

        CleanerContext {
            save_dir,
            app_data_dir: self.app_data_dir.clone(),
            active_session_ids,
            export_active,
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
        // Wait briefly for any in-flight spawns or finalizations to finish cleanly
        let wait_deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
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
            if let Err(e) = self.db.upsert_channel(&ch) {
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
        app: &AppHandle,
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
                self.emit_state(app);
            }
        }

        Ok(())
    }
}

pub fn spawn_monitor_loop(core: Arc<AppCore>, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Wait briefly for startup orphan recovery so new recordings never race it
        if !core
            .recovery_completed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(15),
                core.recovery_done.notified(),
            )
            .await;
        }
        let mut tick_counter: u64 = 0;
        loop {
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                _ = core.wake_notify.notified() => {}
            }
            tick_counter = tick_counter.wrapping_add(1);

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
                Option<String>,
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
            let now = Utc::now();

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
                    if bytes > sess.last_recorded_bytes || progress_bytes > sess.last_progress_bytes
                    {
                        sess.last_recorded_bytes = sess.last_recorded_bytes.max(bytes);
                        sess.last_progress_bytes = sess.last_progress_bytes.max(progress_bytes);
                        sess.last_progress_at = now;
                        sess.consecutive_zero_byte_exits = 0;
                        sess.offline_or_private_streak = 0;
                        sess.grace_deadline = None;
                        sess.grace_reason = None;
                        sess.grace_target_status = None;
                    }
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
                                // Still running — check if FFmpeg stalled with zero new bytes
                                let stall_limit = if sess.last_progress_bytes == 0 {
                                    RECORDING_INITIAL_STALL_TIMEOUT_SECS
                                } else {
                                    RECORDING_STALL_TIMEOUT_SECS
                                };
                                if !sess.stop_requested_by_user
                                    && (now - sess.last_progress_at).num_seconds() >= stall_limit
                                {
                                    let ff_err = summarize_session_stderr(
                                        &sess.recent_stderr,
                                        &sess.feeder_stderr,
                                    );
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
                                            ff_err,
                                        ));
                                    }
                                } else if !sess.stop_requested_by_user {
                                    // Real-time HLS relay 403/404 signal -> fast room-status check (~3-4s)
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
                            "CDN từ chối 403 (đã thử pipe & relay — kiểm tra Proxy 18+/WARP, thử lại sau {}s)",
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

                core.enqueue_finalize_session(Some(app.clone()), &cid, target_status, Some(detail))
                    .await;
            }

            for (cid, sid, hung_child, hung_stdin, hung_feeder, ff_err) in stalled_sessions {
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
                    .session(sid)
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
                    graceful_stop_session_processes(hung_child, hung_stdin, hung_feeder).await;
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
                                ch.status_detail = Some(format!(
                                    "{}, chờ nối lại ({:02}:{:02})",
                                    prefix, mins, secs
                                ));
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

            // 2. Disk space guard (~14s while recording) & folder usage refresh (~28s)
            if tick_counter.is_multiple_of(7) {
                let settings = core.settings.read_unpoisoned().clone();
                let active_ids: Vec<String> = {
                    let lock = core.sessions.lock().await;
                    lock.keys().cloned().collect()
                };
                if !active_ids.is_empty() || tick_counter.is_multiple_of(14) {
                    let (free_bytes, total_bytes) = query_disk_space_async(&settings.save_dir).await;
                    let used_bytes = query_save_dir_video_bytes_async(&settings.save_dir).await;
                    {
                        let mut eng = core.engine_status.write_unpoisoned();
                        if eng.disk_free_bytes != free_bytes
                            || eng.disk_total_bytes != total_bytes
                            || eng.save_dir_used_bytes != used_bytes
                        {
                            changed = true;
                        }
                        eng.disk_free_bytes = free_bytes;
                        eng.disk_total_bytes = total_bytes;
                        eng.save_dir_used_bytes = used_bytes;
                    }
                    let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
                    if !active_ids.is_empty() && free_bytes > 0 && free_bytes < min_bytes {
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
                core.emit_state(&app);
            }

            // Periodically keep Library synced with files in `save_dir` (~10s) without blocking the 2s monitor loop
            if tick_counter.is_multiple_of(5) {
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

            // 3. Staggered polling for due channels
            let settings = core.settings.read_unpoisoned().clone();
            if settings.global_monitoring_paused {
                continue;
            }

            let due_channels: Vec<Channel> = {
                let eligible: Vec<Channel> = {
                    let channels_map = core.channels.read_unpoisoned();
                    channels_map
                        .values()
                        .filter(|ch| {
                            ch.enabled
                                && matches!(
                                    ch.status,
                                    ChannelStatus::Monitoring
                                        | ChannelStatus::Private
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

            for ch in due_channels {
                // Pre-schedule next poll with jitter so same channel isn't re-queued on next 2s tick
                let interval = match ch.status {
                    ChannelStatus::GraceWait => 12i64,
                    ChannelStatus::Private => {
                        let jitter: f64 = rand::thread_rng().gen_range(0.85..1.15);
                        (17.0 * jitter) as i64
                    }
                    ChannelStatus::PendingApproval | ChannelStatus::DeclinedLive => 60i64,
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
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(ch.id.clone(), Utc::now() + Duration::seconds(interval));
                }

                let core_cloned = Arc::clone(&core);
                let app_cloned = app.clone();
                tauri::async_runtime::spawn(async move {
                    poll_single_channel(core_cloned, app_cloned, ch.id).await;
                });
            }
        }
    });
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
        let proxy_owned = effective_proxy.clone();
        let force_ipv4 = settings.force_ipv4;
        let ytdlp_path = resolve_ytdlp_path(&settings, &core.app_data_dir);
        let streamlink_path = resolve_streamlink_path(&settings, &core.app_data_dir);
        let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir);
        let cap = ch_ref
            .resolution_override
            .unwrap_or(settings.default_resolution)
            .max_height();
        let platform_cfg = settings.platforms.get(&ch_ref.platform).cloned();
        let ch_cloned = ch_ref.clone();
        async move {
            if supports_fast_room_status(ch_cloned.platform) {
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
            match probe_channel_skip_fast_precheck(
                ytdlp_path.as_deref(),
                streamlink_path.as_deref(),
                ffmpeg_path.as_deref(),
                &ch_cloned,
                cap,
                platform_cfg.as_ref(),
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

    let bytes_snapshot_1 = {
        let sessions = core.sessions.lock().await;
        match sessions.get(channel_id) {
            Some(s) if s.session_id == expected_session_id && !s.stop_requested_by_user => {
                s.last_recorded_bytes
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

            // Abort if session ended, changed, or resumed writing new bytes during the 6s wait
            {
                let sessions = core.sessions.lock().await;
                match sessions.get(channel_id) {
                    Some(s)
                        if s.session_id == expected_session_id
                            && !s.stop_requested_by_user
                            && s.last_recorded_bytes == bytes_snapshot_1 => {}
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
                    child: Option<tokio::process::Child>,
                    stdin: Option<tokio::process::ChildStdin>,
                    feeder: Option<tokio::process::Child>,
                },
            }

            let action = {
                let mut sessions = core.sessions.lock().await;
                match sessions.get_mut(channel_id) {
                    Some(sess)
                        if sess.session_id == expected_session_id
                            && !sess.stop_requested_by_user =>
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
                            RelayConfirmAction::EnterGrace {
                                deadline,
                                child,
                                stdin,
                                feeder,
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

                    if let Some(child_proc) = child {
                        graceful_stop_session_processes(child_proc, stdin, feeder).await;
                    } else if let Some(mut feeder_proc) = feeder {
                        crate::tools::kill_process_tree(&mut feeder_proc).await;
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
                        if sess.grace_deadline.is_none() {
                            sess.grace_deadline =
                                Some(Utc::now() + Duration::seconds(grace_secs as i64));
                        }
                        sess.grace_reason = Some("CDN hết hạn token — đang làm mới".to_string());
                        Some((child, stdin, feeder))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            if let Some((child_opt, stdin_opt, feeder_opt)) = taken {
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

                // Wait for the old FFmpeg/feeder processes to exit cleanly BEFORE starting the new one.
                if let Some(child) = child_opt {
                    graceful_stop_session_processes(child, stdin_opt, feeder_opt).await;
                } else if let Some(mut feeder) = feeder_opt {
                    crate::tools::kill_process_tree(&mut feeder).await;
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

    let was_grace = ch.status == ChannelStatus::GraceWait;
    let was_private = ch.status == ChannelStatus::Private;
    let was_pending = ch.status == ChannelStatus::PendingApproval;
    let was_declined = ch.status == ChannelStatus::DeclinedLive;
    let was_storage_full = ch.status == ChannelStatus::StorageFull;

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
        core.update_channel_state(&channel_id, |c| {
            c.status = ChannelStatus::Checking;
            c.status_detail = Some("Đang kiểm tra trạng thái...".to_string());
        });
        core.emit_state(&app);
    }

    let cap = ch
        .resolution_override
        .unwrap_or(settings.default_resolution)
        .max_height();
    let platform_cfg = settings.platforms.get(&ch.platform).cloned();
    let effective_proxy = resolve_effective_proxy(&settings, ch.platform);

    // Fast (~300ms) cam pre-check BEFORE acquiring heavy yt-dlp `probe_semaphore`
    // so 40 offline/private cam rooms resolve quickly without queuing behind yt-dlp processes.
    let pref = ch.engine_override.unwrap_or(EnginePreference::Auto);
    let fast_early_result = if matches!(pref, EnginePreference::Auto | EnginePreference::YtDlp)
        && supports_fast_room_status(ch.platform)
    {
        let Ok(_fast_permit) = core.fast_status_semaphore.acquire().await else {
            return;
        };
        match check_cam_room_status_fast(&ch, effective_proxy.as_deref(), settings.force_ipv4).await
        {
            FastRoomStatus::Offline => Some(ProbeResult::Offline),
            FastRoomStatus::Private(reason) => Some(ProbeResult::AwayOrPrivate(reason)),
            FastRoomStatus::Public | FastRoomStatus::Unknown => None,
        }
    } else {
        None
    };

    let probe = if let Some(early) = fast_early_result {
        early
    } else {
        let Ok(_global_permit) = core.probe_semaphore.acquire().await else {
            return;
        };
        // Channels in GraceWait get priority (bypass per-platform offline queue) so reconnect is fast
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

        probe_channel_skip_fast_precheck(
            ytdlp_path.as_deref(),
            streamlink_path.as_deref(),
            Some(&ffmpeg_path),
            &ch,
            cap,
            platform_cfg.as_ref(),
            effective_proxy.as_deref(),
            settings.force_ipv4,
        )
        .await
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

    let is_pending_now = current_ch.status == ChannelStatus::PendingApproval;
    let is_declined_now = current_ch.status == ChannelStatus::DeclinedLive;

    match probe {
        ProbeResult::Live(stream) => {
            if was_grace {
                // Check disk guard before reconnecting
                let (free_bytes, _) = query_disk_space_async(&settings.save_dir).await;
                let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
                if free_bytes > 0 && free_bytes < min_bytes {
                    core.enqueue_finalize_session(
                        Some(app.clone()),
                        &channel_id,
                        ChannelStatus::DiskFull,
                        Some("Ổ cứng đầy, đã lưu phần đã quay".to_string()),
                    )
                    .await;
                    return;
                }

                // Reconnect into SAME session directory; if 0 bytes recorded so far (or repeated relay failures), switch transport automatically!
                let session_info_opt = {
                    let lock = core.sessions.lock().await;
                    lock.get(&channel_id).map(|s| {
                        (
                            s.session_id.clone(),
                            s.session_dir.clone(),
                            s.transport,
                            s.last_recorded_bytes,
                            s.consecutive_zero_byte_exits,
                        )
                    })
                };
                if let Some((
                    expected_session_id,
                    session_dir,
                    prev_transport,
                    prev_bytes,
                    zero_byte_exits,
                )) = session_info_opt
                {
                    let forced_transport = if prev_bytes == 0 || (prev_transport == RecordingTransport::HlsRelay && zero_byte_exits >= 2) {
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
                                    && current_ch.platform != Platform::DirectStream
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
                                        sess.metrics_tracker.last_full_scan_at = None;
                                        sess.last_recorded_bytes = cur_bytes;
                                        sess.last_progress_bytes = cur_bytes;
                                        sess.last_progress_at = Utc::now();
                                        if sess.resolved_resolution.is_none() {
                                            sess.resolved_resolution =
                                                stream.resolution_label.clone();
                                        }
                                        let updated_meta = SessionRecoveryMeta {
                                            session_id: sess.session_id.clone(),
                                            channel_id: sess.channel_id.clone(),
                                            channel_name: current_ch.display_name.clone(),
                                            platform: current_ch.platform,
                                            streamer_slug: current_ch.streamer_slug.clone(),
                                            part_number: sess.part_number,
                                            started_at: sess.started_at.to_rfc3339(),
                                            resolved_resolution: sess.resolved_resolution.clone(),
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
                                if c.resolved_resolution.is_none() {
                                    c.resolved_resolution = stream.resolution_label.clone();
                                }
                            });
                            core.emit_state(&app);
                            return;
                        }
                        Err(err) => {
                            core.update_channel_state(&channel_id, |c| {
                                c.status = ChannelStatus::GraceWait;
                                c.status_detail = Some(format!("Lỗi nối lại: {}", err));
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
                });
                core.emit_state(&app);
                return;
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
                    c.status_detail = Some(msg);
                    c.live_detected_at = None;
                    c.resolved_resolution = None;
                    c.last_checked_at = Some(now_str);
                });
                core.emit_state(&app);
                core.sync_alert_window(&app);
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
                    c.last_checked_at = Some(now_str);
                });
                core.emit_state(&app);
                let pending_count = core.count_pending_approvals();
                crate::position_and_show_alert_window(
                    &app,
                    pending_count,
                    Some((channel_id.clone(), settings.alert_sound_enabled)),
                );
                return;
            }

            let _ = core
                .start_fresh_recording(&app, &channel_id, &stream, now_str, false)
                .await;
        }
        ProbeResult::Offline => {
            if !was_grace && !is_pending_now && !is_declined_now && current_ch.status != ChannelStatus::Monitoring {
                crate::activity_log::record(
                    crate::activity_log::ActivityLogInput::new(
                        crate::activity_log::LogLevel::Info,
                        crate::activity_log::LogCategory::Signal,
                        "status_transition",
                        format!("Chuyển trạng thái {:?} -> Đang theo dõi (ngoại tuyến)", current_ch.status),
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
                        sess.grace_target_status = Some(ChannelStatus::Monitoring);
                        sess.grace_reason = Some(reason_text.clone());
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
            } else {
                core.update_channel_state(&channel_id, |c| {
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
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
        };
        assert_eq!(
            AppCore::choose_recording_transport(&ch, &dash_stream, true, false, false),
            RecordingTransport::YtDlpPipe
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
    }
}
