use crate::db::Database;
use crate::models::{
    AppSettings, AppStateSnapshot, Channel, ChannelStatus, EngineStatus, Platform, RecordMode,
    RecordingEntry,
};
use crate::platform::sanitize_filename_segment;
use crate::recorder::{
    finalize_session_to_mp4, get_session_metrics, graceful_stop_ffmpeg, start_or_resume_ffmpeg,
    ActiveSession,
};
use crate::resolver::{probe_channel, ProbeResult, ResolvedStream};
use crate::tools::{
    check_engine_status, format_bytes_gb, query_disk_space, query_save_dir_video_bytes_async,
    resolve_ffmpeg_path, resolve_streamlink_path, resolve_ytdlp_path,
};
use chrono::{DateTime, Duration, Local, Utc};
use rand::Rng;
use std::collections::HashMap;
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
    pub pending_approvals: Arc<Mutex<HashMap<String, PendingApprovalEntry>>>,
    pub declined_offline_streak: Arc<Mutex<HashMap<String, u8>>>,
    pub next_poll_at: Arc<Mutex<HashMap<String, DateTime<Utc>>>>,
    pub probe_semaphore: Arc<Semaphore>,
    pub platform_semaphores: Arc<Mutex<HashMap<Platform, Arc<Semaphore>>>>,
    pub preview_port: u16,
    pub engine_status: Arc<RwLock<EngineStatus>>,
    pub wake_notify: Arc<Notify>,
    pub editor_media: Arc<RwLock<HashMap<String, PathBuf>>>,
    pub editor_export_cancel: Arc<Mutex<Option<tokio::sync::watch::Sender<bool>>>>,
}

impl AppCore {
    pub fn snapshot(&self) -> AppStateSnapshot {
        let mut channels_vec: Vec<Channel> = {
            let map = self.channels.read().expect("channels lock");
            map.values().cloned().collect()
        };
        channels_vec.sort_by(|a, b| a.created_at.cmp(&b.created_at));

        let settings = self.settings.read().expect("settings lock").clone();
        let engine_status = self.engine_status.read().expect("engine lock").clone();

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
            let _ = app.emit("recordings-updated", list);
        }
    }

    pub async fn refresh_engine_status(&self) -> EngineStatus {
        let settings = self.settings.read().expect("settings lock").clone();
        let status = check_engine_status(&settings, &self.app_data_dir).await;
        {
            let mut lock = self.engine_status.write().expect("engine lock");
            *lock = status.clone();
        }
        status
    }

    pub async fn check_folder_quota_status(&self, settings: &AppSettings) -> Option<(u64, u64)> {
        let used_bytes = query_save_dir_video_bytes_async(&settings.save_dir).await;
        {
            let mut eng = self.engine_status.write().expect("engine lock");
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
        let settings = self.settings.read().expect("settings lock").clone();
        if self.check_folder_quota_status(&settings).await.is_some() {
            return;
        }

        let affected_ids: Vec<String> = {
            let map = self.channels.read().expect("channels lock");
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

    pub fn count_pending_approvals(&self) -> usize {
        let map = self.channels.read().expect("channels lock");
        map.values()
            .filter(|ch| ch.status == ChannelStatus::PendingApproval)
            .count()
    }

    pub fn sync_alert_window(&self, app: &AppHandle) {
        let count = self.count_pending_approvals();
        if count == 0 {
            crate::hide_alert_window(app);
        } else if let Some(win) = app.get_webview_window("live-alert") {
            if win.is_visible().unwrap_or(false) {
                crate::position_and_show_alert_window(app, count, None);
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
        let settings = self.settings.read().expect("settings lock").clone();
        let current_ch = {
            let map = self.channels.read().expect("channels lock");
            map.get(channel_id).cloned()
        }
        .ok_or_else(|| "Không tìm thấy kênh.".to_string())?;

        // Disk space guard before starting recording
        let (free_bytes, _) = query_disk_space(&settings.save_dir);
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

        // Concurrency limit check
        let active_recording_count = {
            let lock = self.sessions.lock().await;
            lock.len() as u32
        };
        if active_recording_count >= settings.max_concurrent_recordings {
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

        let Some(ffmpeg_path) = resolve_ffmpeg_path(&settings, &self.app_data_dir) else {
            let msg = "Chưa tìm thấy FFmpeg trên hệ thống".to_string();
            if !from_manual_approval {
                self.update_channel_state(channel_id, |c| {
                    c.status = ChannelStatus::Error;
                    c.status_detail = Some(msg.clone());
                    c.last_checked_at = Some(now_str);
                });
                self.emit_state(app);
            }
            return Err(msg);
        };

        let platform_cfg = settings.platforms.get(&current_ch.platform).cloned();
        let proxy_ref = platform_cfg.as_ref().and_then(|p| p.proxy_url.as_deref());

        let session_id = Uuid::new_v4().to_string();
        let session_dir = PathBuf::from(&settings.save_dir)
            .join(".tmp_sessions")
            .join(&session_id);
        let next_part = current_ch.current_part.saturating_add(1);

        match start_or_resume_ffmpeg(&ffmpeg_path, &session_dir, stream, proxy_ref).await {
            Ok((child, stdin)) => {
                let started_at = Utc::now();
                let active = ActiveSession {
                    session_id: session_id.clone(),
                    channel_id: channel_id.to_string(),
                    session_dir,
                    part_number: next_part,
                    started_at,
                    resolved_resolution: stream.resolution_label.clone(),
                    child: Some(child),
                    stdin,
                    stop_requested_by_user: false,
                    grace_deadline: None,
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
                    c.status_detail = Some("Đang ghi hình".to_string());
                    c.active_session_id = Some(session_id.clone());
                    c.current_part = next_part;
                    c.recording_started_at = Some(started_at.to_rfc3339());
                    c.live_detected_at = None;
                    c.recorded_bytes = 0;
                    c.recorded_duration_secs = 0;
                    c.resolved_resolution = stream.resolution_label.clone();
                    c.grace_until = None;
                    c.last_checked_at = Some(now_str);
                });
                self.emit_state(app);
                self.sync_alert_window(app);
                Ok(())
            }
            Err(err) => {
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
        }
    }

    pub async fn finalize_and_clear_session(
        &self,
        app: Option<&AppHandle>,
        channel_id: &str,
        target_status: ChannelStatus,
        target_detail: Option<String>,
    ) {
        let session_opt = {
            let mut lock = self.sessions.lock().await;
            lock.remove(channel_id)
        };

        let Some(mut session) = session_opt else {
            self.update_channel_state(channel_id, |ch| {
                ch.status = target_status;
                ch.status_detail = target_detail.clone();
                ch.active_session_id = None;
                ch.recording_started_at = None;
                ch.recorded_bytes = 0;
                ch.recorded_duration_secs = 0;
                ch.grace_until = None;
            });
            if let Some(a) = app {
                self.emit_state(a);
            }
            return;
        };

        // Mark finalizing
        self.update_channel_state(channel_id, |ch| {
            ch.status = ChannelStatus::Finalizing;
            ch.status_detail = Some("Đang đóng gói MP4...".to_string());
        });
        if let Some(a) = app {
            self.emit_state(a);
        }

        if let Some(child) = session.child.take() {
            graceful_stop_ffmpeg(child, session.stdin.take()).await;
        }

        let (bytes_before, dur_secs, _) = get_session_metrics(&session.session_dir);
        let settings = self.settings.read().expect("settings lock").clone();
        let ffmpeg_opt = resolve_ffmpeg_path(&settings, &self.app_data_dir);

        let channel_snap = {
            let map = self.channels.read().expect("channels lock");
            map.get(channel_id).cloned()
        };

        if let (Some(ffmpeg), Some(ch)) = (ffmpeg_opt, channel_snap) {
            let local_started: DateTime<Local> = session.started_at.with_timezone(&Local);
            let ts = local_started.format("%Y-%m-%d_%H-%M-%S").to_string();
            let folder_source = if ch.display_name.trim().is_empty() {
                &ch.streamer_slug
            } else {
                &ch.display_name
            };
            let folder_name = sanitize_filename_segment(folder_source);
            let out_dir = PathBuf::from(&settings.save_dir)
                .join(ch.platform.as_str())
                .join(&folder_name);
            let out_file_name = format!("{}_p{}.mp4", ts, session.part_number);
            let out_path = out_dir.join(&out_file_name);

            match finalize_session_to_mp4(&ffmpeg, &session.session_dir, &out_path).await {
                Ok(Some(final_path)) => {
                    let final_size = tokio::fs::metadata(&final_path)
                        .await
                        .map(|m| m.len())
                        .unwrap_or(bytes_before);
                    let final_name = final_path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or(out_file_name);
                    let entry = RecordingEntry {
                        id: Uuid::new_v4().to_string(),
                        channel_id: ch.id.clone(),
                        channel_name: ch.display_name.clone(),
                        platform: ch.platform,
                        streamer_slug: ch.streamer_slug.clone(),
                        file_path: final_path.to_string_lossy().to_string(),
                        file_name: final_name,
                        part_number: session.part_number,
                        duration_secs: dur_secs.max(1),
                        file_size_bytes: final_size,
                        resolution: session.resolved_resolution.clone(),
                        started_at: session.started_at.to_rfc3339(),
                        ended_at: Utc::now().to_rfc3339(),
                        is_edited: false,
                    };
                    let _ = self.db.insert_recording(&entry);
                    if let Some(a) = app {
                        self.emit_recordings(a);
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    eprintln!("Finalize failed for {}: {}", channel_id, err);
                }
            }
        } else {
            let _ = tokio::fs::remove_dir_all(&session.session_dir).await;
        }

        let used_after = query_save_dir_video_bytes_async(&settings.save_dir).await;
        {
            let mut eng = self.engine_status.write().expect("engine lock");
            eng.save_dir_used_bytes = used_after;
        }

        self.update_channel_state(channel_id, |ch| {
            ch.status = target_status;
            ch.status_detail = target_detail;
            ch.active_session_id = None;
            ch.recording_started_at = None;
            ch.recorded_bytes = 0;
            ch.recorded_duration_secs = 0;
            ch.resolved_resolution = None;
            ch.grace_until = None;
        });

        if let Some(a) = app {
            self.emit_state(a);
        }
    }

    pub async fn shutdown_all_recordings(&self) {
        let ids: Vec<String> = {
            let lock = self.sessions.lock().await;
            lock.keys().cloned().collect()
        };
        for id in ids {
            self.finalize_and_clear_session(None, &id, ChannelStatus::Monitoring, None)
                .await;
        }
    }

    pub fn update_channel_state<F>(&self, channel_id: &str, f: F)
    where
        F: FnOnce(&mut Channel),
    {
        let updated = {
            let mut map = self.channels.write().expect("channels lock");
            if let Some(ch) = map.get_mut(channel_id) {
                f(ch);
                Some(ch.clone())
            } else {
                None
            }
        };
        if let Some(ch) = updated {
            let _ = self.db.upsert_channel(&ch);
        }
    }
}

pub fn spawn_monitor_loop(core: Arc<AppCore>, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick_counter: u64 = 0;
        loop {
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                _ = core.wake_notify.notified() => {}
            }
            tick_counter = tick_counter.wrapping_add(1);

            // 1. Check active sessions: process exit & live metrics
            let mut unexpected_exits: Vec<String> = Vec::new();
            let mut expired_grace: Vec<String> = Vec::new();
            let mut metrics_updates: Vec<(String, u64, u64, Option<String>)> = Vec::new();

            let grace_secs = {
                core.settings.read().expect("settings lock").grace_period_secs
            };
            let now = Utc::now();

            {
                let mut sessions = core.sessions.lock().await;
                for (cid, sess) in sessions.iter_mut() {
                    if let Some(ref mut child) = sess.child {
                        match child.try_wait() {
                            Ok(Some(_exit_status)) => {
                                sess.child = None;
                                sess.stdin = None;
                                if !sess.stop_requested_by_user {
                                    let deadline = now + Duration::seconds(grace_secs as i64);
                                    sess.grace_deadline = Some(deadline);
                                    unexpected_exits.push(cid.clone());
                                }
                            }
                            Ok(None) => {
                                // Still running
                            }
                            Err(_) => {}
                        }
                    } else if let Some(deadline) = sess.grace_deadline {
                        if now >= deadline {
                            expired_grace.push(cid.clone());
                        }
                    }

                    let (bytes, dur, _) = get_session_metrics(&sess.session_dir);
                    let grace_str = sess.grace_deadline.map(|d| d.to_rfc3339());
                    metrics_updates.push((cid.clone(), bytes, dur, grace_str));
                }
            }

            let mut changed = !unexpected_exits.is_empty() || !expired_grace.is_empty();

            for cid in unexpected_exits {
                let deadline = now + Duration::seconds(grace_secs as i64);
                core.update_channel_state(&cid, |ch| {
                    ch.status = ChannelStatus::GraceWait;
                    ch.status_detail = Some("Mất luồng, đang chờ nối lại...".to_string());
                    ch.grace_until = Some(deadline.to_rfc3339());
                });
                {
                    let mut np = core.next_poll_at.lock().await;
                    np.insert(cid, now + Duration::seconds(10));
                }
            }

            for (cid, bytes, dur, grace_str) in metrics_updates {
                core.update_channel_state(&cid, |ch| {
                    if ch.recorded_bytes != bytes || ch.recorded_duration_secs != dur {
                        changed = true;
                    }
                    ch.recorded_bytes = bytes;
                    ch.recorded_duration_secs = dur;
                    if let Some(ref g) = grace_str {
                        ch.grace_until = Some(g.clone());
                        if let Ok(dt) = DateTime::parse_from_rfc3339(g) {
                            let rem = (dt.with_timezone(&Utc) - now).num_seconds().max(0);
                            let mins = rem / 60;
                            let secs = rem % 60;
                            ch.status_detail = Some(format!(
                                "Tạm gián đoạn, chờ nối lại ({:02}:{:02})",
                                mins, secs
                            ));
                        }
                    }
                });
            }

            for cid in expired_grace {
                core.finalize_and_clear_session(
                    Some(&app),
                    &cid,
                    ChannelStatus::Monitoring,
                    Some("Phiên live đã kết thúc".to_string()),
                )
                .await;
            }

            // 2. Disk space guard (~14s while recording) & folder usage refresh (~28s)
            if tick_counter % 7 == 0 {
                let settings = core.settings.read().expect("settings lock").clone();
                let active_ids: Vec<String> = {
                    let lock = core.sessions.lock().await;
                    lock.keys().cloned().collect()
                };
                if !active_ids.is_empty() || tick_counter % 14 == 0 {
                    let (free_bytes, total_bytes) = query_disk_space(&settings.save_dir);
                    let used_bytes = query_save_dir_video_bytes_async(&settings.save_dir).await;
                    {
                        let mut eng = core.engine_status.write().expect("engine lock");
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
                    if !active_ids.is_empty() {
                        let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
                        if free_bytes > 0 && free_bytes < min_bytes {
                            for cid in active_ids {
                                core.finalize_and_clear_session(
                                    Some(&app),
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
                        }
                    }

                    if settings.max_folder_size_gb == 0
                        || used_bytes
                            <= settings
                                .max_folder_size_gb
                                .saturating_mul(1024 * 1024 * 1024)
                    {
                        let has_storage_full = {
                            let map = core.channels.read().expect("channels lock");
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

            // 3. Staggered polling for due channels
            let settings = core.settings.read().expect("settings lock").clone();
            if settings.global_monitoring_paused {
                continue;
            }

            let due_channels: Vec<Channel> = {
                let eligible: Vec<Channel> = {
                    let channels_map = core.channels.read().expect("channels lock");
                    channels_map
                        .values()
                        .filter(|ch| {
                            ch.enabled
                                && matches!(
                                    ch.status,
                                    ChannelStatus::Monitoring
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
                    ChannelStatus::GraceWait => 15i64,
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

async fn poll_single_channel(core: Arc<AppCore>, app: AppHandle, channel_id: String) {
    let (ch, settings) = {
        let map = core.channels.read().expect("channels lock");
        let Some(c) = map.get(&channel_id).cloned() else {
            return;
        };
        let s = core.settings.read().expect("settings lock").clone();
        (c, s)
    };

    // Acquire per-platform semaphore first to avoid hammering a single site, then global semaphore
    let platform_sem = {
        let mut lock = core.platform_semaphores.lock().await;
        Arc::clone(lock.entry(ch.platform).or_insert_with(|| {
            let permits = if ch.platform.default_impersonate() { 1 } else { 2 };
            Arc::new(Semaphore::new(permits))
        }))
    };
    let Ok(_plat_permit) = platform_sem.acquire().await else {
        return;
    };
    let Ok(_global_permit) = core.probe_semaphore.acquire().await else {
        return;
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

    if !was_grace && !was_pending && !was_declined && !was_storage_full {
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

    let probe = probe_channel(
        ytdlp_path.as_deref(),
        streamlink_path.as_deref(),
        &ch,
        cap,
        platform_cfg.as_ref(),
    )
    .await;
    let now_str = Utc::now().to_rfc3339();

    // Verify channel was not paused/deleted/started manually while yt-dlp was probing
    let current_ch = {
        let map = core.channels.read().expect("channels lock");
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
                let (free_bytes, _) = query_disk_space(&settings.save_dir);
                let min_bytes = settings.min_free_disk_gb.saturating_mul(1024 * 1024 * 1024);
                if free_bytes > 0 && free_bytes < min_bytes {
                    core.finalize_and_clear_session(
                        Some(&app),
                        &channel_id,
                        ChannelStatus::DiskFull,
                        Some("Ổ cứng đầy, đã lưu phần đã quay".to_string()),
                    )
                    .await;
                    return;
                }

                let proxy_ref = platform_cfg.as_ref().and_then(|p| p.proxy_url.as_deref());
                // Reconnect FFmpeg into SAME session directory without re-asking approval
                let session_dir_opt = {
                    let lock = core.sessions.lock().await;
                    lock.get(&channel_id).map(|s| s.session_dir.clone())
                };
                if let Some(session_dir) = session_dir_opt {
                    match start_or_resume_ffmpeg(&ffmpeg_path, &session_dir, &stream, proxy_ref)
                        .await
                    {
                        Ok((child, stdin)) => {
                            {
                                let mut lock = core.sessions.lock().await;
                                if let Some(sess) = lock.get_mut(&channel_id) {
                                    sess.child = Some(child);
                                    sess.stdin = stdin;
                                    sess.grace_deadline = None;
                                    if sess.resolved_resolution.is_none() {
                                        sess.resolved_resolution = stream.resolution_label.clone();
                                    }
                                }
                            }
                            core.update_channel_state(&channel_id, |c| {
                                c.status = ChannelStatus::Recording;
                                c.status_detail = Some("Đã nối lại luồng thành công".to_string());
                                c.grace_until = None;
                                c.last_checked_at = Some(now_str.clone());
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

            if is_pending_now {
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

            let effective_mode = current_ch
                .record_mode_override
                .unwrap_or(settings.default_record_mode);

            if effective_mode == RecordMode::AskApproval {
                let now_utc = Utc::now();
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
            if was_grace {
                core.update_channel_state(&channel_id, |c| {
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
            if was_grace {
                core.update_channel_state(&channel_id, |c| {
                    c.status_detail = Some(reason);
                    c.last_checked_at = Some(now_str);
                });
            } else if is_pending_now {
                {
                    let mut pa = core.pending_approvals.lock().await;
                    pa.remove(&channel_id);
                }
                core.update_channel_state(&channel_id, |c| {
                    c.status = ChannelStatus::Monitoring;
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
                        c.status = ChannelStatus::Monitoring;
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
                    c.status = ChannelStatus::Monitoring;
                    c.status_detail = Some(reason);
                    c.last_checked_at = Some(now_str);
                });
            }
            core.emit_state(&app);
        }
        ProbeResult::RateLimited(msg) => {
            {
                let mut np = core.next_poll_at.lock().await;
                np.insert(channel_id.clone(), Utc::now() + Duration::seconds(300));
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
            {
                let mut np = core.next_poll_at.lock().await;
                np.insert(channel_id.clone(), Utc::now() + Duration::seconds(300));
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
            {
                let mut np = core.next_poll_at.lock().await;
                np.insert(channel_id.clone(), Utc::now() + Duration::seconds(300));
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
