use crate::editor::{
    probe_media_file, run_editor_export, EditorExportRequest, EditorExportResult, EditorImageInfo,
    EditorMediaInfo,
};
use crate::models::{
    AppSettings, AppStateSnapshot, BulkAddResult, Channel, ChannelStatus, EnginePreference,
    EngineStatus, Platform, PlatformSpec, RecordMode, RecordingEntry, ResolutionCap,
};
use crate::monitor::AppCore;
use crate::platform::{parse_channel_url, supported_platform_specs};
use crate::resolver::{probe_channel, ProbeResult};
use crate::tools::{
    apply_no_window_std, download_or_update_ytdlp, is_windows_autostart_enabled,
    resolve_ffmpeg_path, resolve_streamlink_path, resolve_ytdlp_path, set_windows_autostart,
};
use chrono::{Duration, Utc};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

#[tauri::command]
pub async fn get_app_state(core: State<'_, Arc<AppCore>>) -> Result<AppStateSnapshot, String> {
    core.refresh_engine_status().await;
    Ok(core.snapshot())
}

#[tauri::command]
pub fn get_supported_platforms() -> Vec<PlatformSpec> {
    supported_platform_specs()
}

#[tauri::command]
pub async fn add_channel(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    url: String,
    display_name: Option<String>,
    resolution_override: Option<ResolutionCap>,
    engine_override: Option<EnginePreference>,
    record_mode_override: Option<RecordMode>,
) -> Result<Channel, String> {
    let parsed = parse_channel_url(&url)?;
    let custom_name = display_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(parsed.default_display_name);

    {
        let map = core.channels.read().expect("channels lock");
        if map.values().any(|c| c.url.eq_ignore_ascii_case(&parsed.normalized_url)) {
            return Err("Kênh này đã có trong danh sách theo dõi.".to_string());
        }
    }

    let channel = Channel {
        id: Uuid::new_v4().to_string(),
        url: parsed.normalized_url,
        platform: parsed.platform,
        streamer_slug: parsed.streamer_slug,
        display_name: custom_name,
        enabled: true,
        resolution_override,
        engine_override,
        record_mode_override,
        status: ChannelStatus::Monitoring,
        status_detail: Some("Sẵn sàng kiểm tra".to_string()),
        active_session_id: None,
        current_part: 0,
        recording_started_at: None,
        live_detected_at: None,
        recorded_bytes: 0,
        recorded_duration_secs: 0,
        resolved_resolution: None,
        grace_until: None,
        last_checked_at: None,
        created_at: Utc::now().to_rfc3339(),
    };

    core.db.upsert_channel(&channel)?;
    {
        let mut map = core.channels.write().expect("channels lock");
        map.insert(channel.id.clone(), channel.clone());
    }
    core.emit_state(&app);
    core.schedule_immediate_poll(&channel.id).await;
    Ok(channel)
}

#[tauri::command]
pub async fn add_channels_bulk(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    urls: Vec<String>,
    resolution_override: Option<ResolutionCap>,
    engine_override: Option<EnginePreference>,
    record_mode_override: Option<RecordMode>,
) -> Result<BulkAddResult, String> {
    let mut added = Vec::new();
    let mut skipped = Vec::new();

    for raw in urls {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed = match parse_channel_url(trimmed) {
            Ok(p) => p,
            Err(err) => {
                skipped.push(format!("{} — {}", trimmed, err));
                continue;
            }
        };

        let is_dup = {
            let map = core.channels.read().expect("channels lock");
            map.values()
                .any(|c| c.url.eq_ignore_ascii_case(&parsed.normalized_url))
        };
        if is_dup {
            skipped.push(format!("{} — Đã tồn tại", parsed.normalized_url));
            continue;
        }

        let channel = Channel {
            id: Uuid::new_v4().to_string(),
            url: parsed.normalized_url,
            platform: parsed.platform,
            streamer_slug: parsed.streamer_slug,
            display_name: parsed.default_display_name,
            enabled: true,
            resolution_override,
            engine_override,
            record_mode_override,
            status: ChannelStatus::Monitoring,
            status_detail: Some("Sẵn sàng kiểm tra".to_string()),
            active_session_id: None,
            current_part: 0,
            recording_started_at: None,
            live_detected_at: None,
            recorded_bytes: 0,
            recorded_duration_secs: 0,
            resolved_resolution: None,
            grace_until: None,
            last_checked_at: None,
            created_at: Utc::now().to_rfc3339(),
        };

        if let Err(err) = core.db.upsert_channel(&channel) {
            skipped.push(format!("{} — {}", trimmed, err));
            continue;
        }
        {
            let mut map = core.channels.write().expect("channels lock");
            map.insert(channel.id.clone(), channel.clone());
        }
        added.push(channel);
    }

    if !added.is_empty() {
        core.emit_state(&app);
        for ch in &added {
            core.schedule_immediate_poll(&ch.id).await;
        }
    }

    Ok(BulkAddResult { added, skipped })
}

#[tauri::command]
pub async fn update_channel(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    display_name: Option<String>,
    resolution_override: Option<ResolutionCap>,
    engine_override: Option<EnginePreference>,
    record_mode_override: Option<RecordMode>,
    enabled: bool,
) -> Result<Channel, String> {
    let prev_enabled = {
        let map = core.channels.read().expect("channels lock");
        map.get(&id)
            .map(|c| c.enabled)
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?
    };

    if prev_enabled && !enabled {
        // User turned off monitoring -> finalize active session if any
        {
            let mut lock = core.sessions.lock().await;
            if let Some(sess) = lock.get_mut(&id) {
                sess.stop_requested_by_user = true;
            }
        }
        {
            let mut pa = core.pending_approvals.lock().await;
            pa.remove(&id);
        }
        {
            let mut ds = core.declined_offline_streak.lock().await;
            ds.remove(&id);
        }
        core.finalize_and_clear_session(
            Some(&app),
            &id,
            ChannelStatus::Idle,
            Some("Đã tắt theo dõi".to_string()),
        )
        .await;
    }

    core.update_channel_state(&id, |ch| {
        if let Some(ref name) = display_name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                ch.display_name = trimmed.to_string();
            }
        }
        ch.resolution_override = resolution_override;
        ch.engine_override = engine_override;
        ch.record_mode_override = record_mode_override;
        ch.enabled = enabled;
        if !enabled {
            ch.status = ChannelStatus::Idle;
            ch.status_detail = Some("Đã tắt theo dõi".to_string());
            ch.live_detected_at = None;
        } else if !prev_enabled && enabled {
            ch.status = ChannelStatus::Monitoring;
            ch.status_detail = Some("Đang theo dõi".to_string());
        }
    });

    if !prev_enabled && enabled {
        core.schedule_immediate_poll(&id).await;
    }

    core.emit_state(&app);
    core.sync_alert_window(&app);
    let map = core.channels.read().expect("channels lock");
    map.get(&id)
        .cloned()
        .ok_or_else(|| "Không tìm thấy kênh.".to_string())
}

#[tauri::command]
pub async fn delete_channel(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    {
        let mut lock = core.sessions.lock().await;
        if let Some(sess) = lock.get_mut(&id) {
            sess.stop_requested_by_user = true;
        }
    }
    {
        let mut pa = core.pending_approvals.lock().await;
        pa.remove(&id);
    }
    {
        let mut ds = core.declined_offline_streak.lock().await;
        ds.remove(&id);
    }
    core.finalize_and_clear_session(Some(&app), &id, ChannelStatus::Idle, None)
        .await;

    core.db.delete_channel(&id)?;
    {
        let mut map = core.channels.write().expect("channels lock");
        map.remove(&id);
    }
    {
        let mut np = core.next_poll_at.lock().await;
        np.remove(&id);
    }
    core.emit_state(&app);
    core.sync_alert_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn check_channel_now(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    core.update_channel_state(&id, |ch| {
        ch.enabled = true;
        if !matches!(ch.status, ChannelStatus::Recording | ChannelStatus::Finalizing) {
            ch.status = ChannelStatus::Monitoring;
            ch.status_detail = Some("Đang kiểm tra ngay...".to_string());
            ch.live_detected_at = None;
        }
    });
    core.emit_state(&app);
    core.sync_alert_window(&app);
    core.schedule_immediate_poll(&id).await;
    Ok(())
}

#[tauri::command]
pub async fn stop_channel_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    {
        let mut lock = core.sessions.lock().await;
        if let Some(sess) = lock.get_mut(&id) {
            sess.stop_requested_by_user = true;
        }
    }
    {
        let mut pa = core.pending_approvals.lock().await;
        pa.remove(&id);
    }
    {
        let mut ds = core.declined_offline_streak.lock().await;
        ds.remove(&id);
    }
    core.finalize_and_clear_session(
        Some(&app),
        &id,
        ChannelStatus::PausedByUser,
        Some("Đã ngừng quay theo yêu cầu".to_string()),
    )
    .await;
    core.sync_alert_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn resume_channel_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    core.update_channel_state(&id, |ch| {
        ch.enabled = true;
        ch.status = ChannelStatus::Monitoring;
        ch.status_detail = Some("Đang kết nối lại để quay tiếp...".to_string());
    });
    core.emit_state(&app);
    core.schedule_immediate_poll(&id).await;
    Ok(())
}

#[tauri::command]
pub async fn approve_channel_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    let (ch, settings) = {
        let map = core.channels.read().expect("channels lock");
        let ch = map
            .get(&id)
            .cloned()
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?;
        let s = core.settings.read().expect("settings lock").clone();
        (ch, s)
    };

    if matches!(
        ch.status,
        ChannelStatus::Recording | ChannelStatus::Finalizing
    ) {
        return Ok(());
    }

    {
        let mut ds = core.declined_offline_streak.lock().await;
        ds.remove(&id);
    }

    let cached_opt = {
        let pa = core.pending_approvals.lock().await;
        pa.get(&id).cloned()
    };

    if let Some(cached) = cached_opt {
        if Utc::now() - cached.last_verified_at <= Duration::seconds(30) {
            match core
                .start_fresh_recording(&app, &id, &cached.stream, Utc::now().to_rfc3339(), true)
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
                    // Stale stream token or transient FFmpeg spawn error -> fall through to re-probe
                }
            }
        }
    }

    let prev_status = ch.status;
    let prev_detail = ch.status_detail.clone();
    core.update_channel_state(&id, |c| {
        c.status_detail = Some("Đang lấy luồng để ghi hình...".to_string());
    });
    core.emit_state(&app);

    let ytdlp_path = resolve_ytdlp_path(&settings, &core.app_data_dir);
    let streamlink_path = resolve_streamlink_path(&settings, &core.app_data_dir);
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

    match probe {
        ProbeResult::Live(fresh_stream) => {
            match core
                .start_fresh_recording(&app, &id, &fresh_stream, now_str, true)
                .await
            {
                Ok(()) => Ok(()),
                Err(err) => {
                    if !err.contains("Ổ cứng") && !err.contains("Quá tải") {
                        core.update_channel_state(&id, |c| {
                            c.status = prev_status;
                            c.status_detail = prev_detail;
                        });
                        core.emit_state(&app);
                    }
                    Err(err)
                }
            }
        }
        ProbeResult::Offline => {
            {
                let mut pa = core.pending_approvals.lock().await;
                pa.remove(&id);
            }
            core.update_channel_state(&id, |c| {
                c.status = ChannelStatus::Monitoring;
                c.status_detail = Some("Buổi live đã kết thúc".to_string());
                c.live_detected_at = None;
                c.resolved_resolution = None;
                c.last_checked_at = Some(now_str);
            });
            core.emit_state(&app);
            core.sync_alert_window(&app);
            Err("Kênh đã tắt livestream.".to_string())
        }
        ProbeResult::AwayOrPrivate(reason) => {
            {
                let mut pa = core.pending_approvals.lock().await;
                pa.remove(&id);
            }
            core.update_channel_state(&id, |c| {
                c.status = ChannelStatus::Monitoring;
                c.status_detail = Some(reason.clone());
                c.live_detected_at = None;
                c.resolved_resolution = None;
                c.last_checked_at = Some(now_str);
            });
            core.emit_state(&app);
            core.sync_alert_window(&app);
            Err(reason)
        }
        ProbeResult::RateLimited(msg)
        | ProbeResult::LoginRequired(msg)
        | ProbeResult::GeoBlocked(msg)
        | ProbeResult::Error(msg) => {
            core.update_channel_state(&id, |c| {
                c.status = prev_status;
                c.status_detail = prev_detail;
                c.last_checked_at = Some(now_str);
            });
            core.emit_state(&app);
            Err(msg)
        }
    }
}

#[tauri::command]
pub async fn decline_channel_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    {
        let mut pa = core.pending_approvals.lock().await;
        pa.remove(&id);
    }
    {
        let mut ds = core.declined_offline_streak.lock().await;
        ds.insert(id.clone(), 0);
    }

    core.update_channel_state(&id, |c| {
        c.status = ChannelStatus::DeclinedLive;
        c.status_detail = Some("Đã bỏ qua buổi live hiện tại".to_string());
        c.live_detected_at = None;
        c.resolved_resolution = None;
    });
    {
        let mut np = core.next_poll_at.lock().await;
        np.insert(id, Utc::now() + Duration::seconds(60));
    }

    core.emit_state(&app);
    core.sync_alert_window(&app);
    Ok(())
}

#[tauri::command]
pub fn dismiss_alert_popup(app: AppHandle) {
    crate::hide_alert_window(&app);
}

#[tauri::command]
pub fn show_main_window_cmd(app: AppHandle) {
    crate::show_main_window(&app);
}

#[tauri::command]
pub async fn list_recordings(core: State<'_, Arc<AppCore>>) -> Result<Vec<RecordingEntry>, String> {
    core.db.list_recordings()
}

#[tauri::command]
pub async fn delete_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    delete_file: bool,
) -> Result<(), String> {
    let path_opt = core.db.delete_recording(&id)?;
    if delete_file {
        if let Some(p) = path_opt {
            let path = Path::new(&p);
            if path.is_file() {
                let _ = tokio::fs::remove_file(path).await;
            }
        }
        core.refresh_engine_status().await;
        core.recover_storage_full_channels(&app).await;
        core.emit_state(&app);
    }
    core.emit_recordings(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_recording_in_folder(
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    let rec = core
        .db
        .get_recording(&id)?
        .ok_or_else(|| "Không tìm thấy bản ghi.".to_string())?;
    let path = Path::new(&rec.file_path);

    #[cfg(windows)]
    {
        if path.exists() {
            let mut cmd = std::process::Command::new("explorer.exe");
            cmd.arg(format!("/select,{}", rec.file_path));
            apply_no_window_std(&mut cmd);
            cmd.spawn()
                .map_err(|e| format!("Không mở được Explorer: {}", e))?;
        } else if let Some(parent) = path.parent() {
            let mut cmd = std::process::Command::new("explorer.exe");
            cmd.arg(parent);
            apply_no_window_std(&mut cmd);
            cmd.spawn()
                .map_err(|e| format!("Không mở được thư mục: {}", e))?;
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.poll_interval_secs = settings.poll_interval_secs.clamp(15, 3600);
    settings.grace_period_secs = settings.grace_period_secs.clamp(30, 1800);
    settings.max_concurrent_recordings = settings.max_concurrent_recordings.clamp(1, 20);
    settings.min_free_disk_gb = settings.min_free_disk_gb.clamp(1, 500);
    settings.max_folder_size_gb = settings.max_folder_size_gb.clamp(0, 100_000);

    let prev_autostart = {
        core.settings.read().expect("settings lock").auto_start
    };
    if prev_autostart != settings.auto_start
        || (settings.auto_start && !is_windows_autostart_enabled())
    {
        set_windows_autostart(settings.auto_start)?;
    }

    if !settings.save_dir.trim().is_empty() {
        let _ = std::fs::create_dir_all(&settings.save_dir);
    }

    core.db.save_settings(&settings)?;
    {
        let mut lock = core.settings.write().expect("settings lock");
        *lock = settings.clone();
    }
    if let Some(menu_state) = app.try_state::<crate::TrayAutostartMenuItem>() {
        let _ = menu_state.0.set_checked(settings.auto_start);
    }
    core.refresh_engine_status().await;
    core.recover_storage_full_channels(&app).await;
    core.emit_state(&app);
    Ok(settings)
}

#[tauri::command]
pub async fn set_auto_start(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    enabled: bool,
) -> Result<bool, String> {
    set_windows_autostart(enabled)?;
    let updated = {
        let mut lock = core.settings.write().expect("settings lock");
        lock.auto_start = enabled;
        lock.clone()
    };
    core.db.save_settings(&updated)?;
    if let Some(menu_state) = app.try_state::<crate::TrayAutostartMenuItem>() {
        let _ = menu_state.0.set_checked(enabled);
    }
    core.emit_state(&app);
    Ok(enabled)
}

#[tauri::command]
pub async fn toggle_global_monitoring(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    paused: bool,
) -> Result<(), String> {
    let updated = {
        let mut lock = core.settings.write().expect("settings lock");
        lock.global_monitoring_paused = paused;
        lock.clone()
    };
    core.db.save_settings(&updated)?;
    core.emit_state(&app);
    if !paused {
        core.wake_notify.notify_one();
    }
    Ok(())
}

#[tauri::command]
pub async fn refresh_engine_status(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<EngineStatus, String> {
    let status = core.refresh_engine_status().await;
    core.emit_state(&app);
    Ok(status)
}

#[tauri::command]
pub async fn download_or_update_ytdlp_cmd(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<String, String> {
    let ver = download_or_update_ytdlp(&core.app_data_dir).await?;
    core.refresh_engine_status().await;
    core.recover_storage_full_channels(&app).await;
    core.emit_state(&app);
    Ok(ver)
}

fn register_media_token(core: &AppCore, path: &Path) -> String {
    let target_str = path.to_string_lossy().to_string();
    let mut map = core.editor_media.write().expect("editor_media lock");
    for (tok, existing) in map.iter() {
        if existing.to_string_lossy().eq_ignore_ascii_case(&target_str) {
            return tok.clone();
        }
    }
    let token = Uuid::new_v4().to_string();
    map.insert(token.clone(), path.to_path_buf());
    token
}

#[tauri::command]
pub async fn probe_and_register_editor_media(
    core: State<'_, Arc<AppCore>>,
    file_path: String,
) -> Result<EditorMediaInfo, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Đường dẫn video không hợp lệ.".to_string());
    }
    let path = PathBuf::from(trimmed);
    if !path.is_file() {
        return Err(format!("Không tìm thấy file video: {}", trimmed));
    }

    let settings = core.settings.read().expect("settings lock").clone();
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())?;

    let probed = probe_media_file(&ffmpeg_path, &path).await?;
    let token = register_media_token(&core, &path);
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "video.mp4".to_string());

    Ok(EditorMediaInfo {
        token,
        file_path: path.to_string_lossy().to_string(),
        file_name,
        duration_secs: probed.duration_secs,
        width: probed.width,
        height: probed.height,
        has_audio: probed.has_audio,
        vcodec: probed.vcodec,
        file_size_bytes: probed.file_size_bytes,
    })
}

#[tauri::command]
pub async fn register_editor_image(
    core: State<'_, Arc<AppCore>>,
    file_path: String,
) -> Result<EditorImageInfo, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Đường dẫn ảnh không hợp lệ.".to_string());
    }
    let path = PathBuf::from(trimmed);
    if !path.is_file() {
        return Err(format!("Không tìm thấy file ảnh: {}", trimmed));
    }

    let token = register_media_token(&core, &path);
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "logo.png".to_string());

    Ok(EditorImageInfo {
        token,
        file_path: path.to_string_lossy().to_string(),
        file_name,
    })
}

#[tauri::command]
pub async fn export_edited_video(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    request: EditorExportRequest,
) -> Result<EditorExportResult, String> {
    let settings = core.settings.read().expect("settings lock").clone();
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())?;

    let (tx, mut rx) = tokio::sync::watch::channel(false);
    {
        let mut cancel_slot = core.editor_export_cancel.lock().await;
        if cancel_slot.is_some() {
            return Err("Đang có một tiến trình xuất video khác chạy, vui lòng đợi hoặc hủy trước.".to_string());
        }
        *cancel_slot = Some(tx);
    }

    let export_res = run_editor_export(
        &ffmpeg_path,
        &settings.save_dir,
        &request,
        Some(&app),
        Some(&mut rx),
    )
    .await;

    {
        let mut cancel_slot = core.editor_export_cancel.lock().await;
        *cancel_slot = None;
    }

    let mut result = export_res?;

    if request.add_to_library {
        let first_rec = request
            .clips
            .first()
            .and_then(|c| c.recording_id.as_deref())
            .and_then(|rid| core.db.get_recording(rid).ok().flatten());

        let (channel_id, channel_name, platform, streamer_slug) = match first_rec {
            Some(ref r) => (
                r.channel_id.clone(),
                r.channel_name.clone(),
                r.platform,
                r.streamer_slug.clone(),
            ),
            None => (
                "edited".to_string(),
                "Video đã chỉnh sửa".to_string(),
                Platform::Generic,
                "edited".to_string(),
            ),
        };

        let now_str = Utc::now().to_rfc3339();
        let entry = RecordingEntry {
            id: Uuid::new_v4().to_string(),
            channel_id,
            channel_name,
            platform,
            streamer_slug,
            file_path: result.output_path.clone(),
            file_name: result.file_name.clone(),
            part_number: 1,
            duration_secs: result.duration_secs.max(1),
            file_size_bytes: result.file_size_bytes,
            resolution: result.resolution.clone(),
            started_at: now_str.clone(),
            ended_at: now_str,
            is_edited: true,
        };
        if core.db.insert_recording(&entry).is_ok() {
            result.recording = Some(entry);
        }
    }

    if request.delete_sources_after {
        let out_check = Path::new(&result.output_path);
        if out_check.is_file() && result.file_size_bytes > 0 {
            let mut seen_rec_ids = HashSet::new();
            let mut seen_paths = HashSet::new();
            let mut deleted_count = 0usize;

            for clip in &request.clips {
                if let Some(ref rid) = clip.recording_id {
                    if seen_rec_ids.insert(rid.clone()) {
                        let _ = core.db.delete_recording(rid);
                    }
                }
                let p_norm = clip.file_path.trim().to_lowercase();
                if !p_norm.is_empty()
                    && p_norm != result.output_path.trim().to_lowercase()
                    && seen_paths.insert(p_norm)
                {
                    let p = Path::new(&clip.file_path);
                    if p.is_file() && tokio::fs::remove_file(p).await.is_ok() {
                        deleted_count += 1;
                    }
                }
            }
            result.deleted_sources = deleted_count;
        }
    }

    core.refresh_engine_status().await;
    core.recover_storage_full_channels(&app).await;
    core.emit_recordings(&app);
    core.emit_state(&app);

    Ok(result)
}

#[tauri::command]
pub async fn cancel_editor_export(core: State<'_, Arc<AppCore>>) -> Result<(), String> {
    let slot = core.editor_export_cancel.lock().await;
    if let Some(ref tx) = *slot {
        let _ = tx.send(true);
    }
    Ok(())
}

#[tauri::command]
pub async fn open_path_in_folder(file_path: String) -> Result<(), String> {
    let path = Path::new(&file_path);

    #[cfg(windows)]
    {
        if path.exists() {
            let mut cmd = std::process::Command::new("explorer.exe");
            cmd.arg(format!("/select,{}", file_path));
            apply_no_window_std(&mut cmd);
            cmd.spawn()
                .map_err(|e| format!("Không mở được Explorer: {}", e))?;
        } else if let Some(parent) = path.parent() {
            let mut cmd = std::process::Command::new("explorer.exe");
            cmd.arg(parent);
            apply_no_window_std(&mut cmd);
            cmd.spawn()
                .map_err(|e| format!("Không mở được thư mục: {}", e))?;
        }
    }

    Ok(())
}
