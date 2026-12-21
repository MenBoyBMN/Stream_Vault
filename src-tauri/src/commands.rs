use crate::activity_log::{
    build_env_snapshot, clear_logs, export_logs_to_file, get_db_summary, get_trace,
    is_debug_enabled, query_logs, set_debug_enabled, ActivityLogEntry, ActivityLogPage,
    ActivityLogQuery, ActivityLogSummary, ExportActivityLogsRequest, ExportActivityLogsResult,
    LogCategory,
};
use crate::channel_share::{
    build_share_bundle, merge_imported_groups, parse_import_source, save_avatars_for_channel,
    ChannelImportPreview, ChannelImportResult, ImportPreviewItem, SharedChannelGroup,
};
use crate::cleaner::{CleanJunkRequest, CleanJunkResult, JunkScanReport};
use crate::editor::{
    create_preview_proxy_file, detect_available_video_encoders, probe_media_file,
    remove_proxy_for_source, run_editor_export, run_editor_export_with_job_id,
    AvailableVideoEncoder, DeferredSourceDelete, EditorExportQueueJob, EditorExportRequest,
    EditorExportResult, EditorImageInfo, EditorMediaInfo, ExportEncoder,
};
use crate::models::{
    ActiveWorkStatus, AppSettings, AppStateSnapshot, BulkAddResult, BulkDeleteChannelsResult,
    BulkDeleteRecordingsResult, Channel, ChannelGroup, ChannelStatus, EnginePreference,
    EngineStatus, NetworkDiagnosticReport, Platform, PlatformSpec, QuickNote, RecordMode,
    RecordingEntry, RefreshAllResult, ResolutionCap, SaveQuickNoteRequest,
};
use crate::monitor::AppCore;
use crate::platform::{parse_channel_url, supported_platform_specs};
use crate::resolver::{probe_channel, ProbeResult};
use crate::security::{
    is_allowed_image_extension, is_allowed_video_extension, is_path_within_dir, is_safe_filename,
    is_valid_id, safe_join_under, validate_binary_override, validate_proxy_url, RwLockExt,
};
use crate::tools::{
    diagnose_adult_network, download_or_update_ffmpeg, download_or_update_ytdlp,
    is_windows_autostart_enabled, open_in_file_explorer, resolve_effective_proxy,
    resolve_ffmpeg_path, resolve_streamlink_path, resolve_ytdlp_path, set_windows_autostart,
};
use chrono::{Duration, Utc};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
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
        let map = core.channels.read_unpoisoned();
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
        avatar_images: Vec::new(),
        screenshot_enabled_override: None,
        screenshot_interval_override: None,
        last_screenshot_at: None,
        is_starred: false,
        last_live_at: None,
    };

    core.db.upsert_channel(&channel)?;
    {
        let mut map = core.channels.write_unpoisoned();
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
            let map = core.channels.read_unpoisoned();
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
            avatar_images: Vec::new(),
            screenshot_enabled_override: None,
            screenshot_interval_override: None,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
        };

        if let Err(err) = core.db.upsert_channel(&channel) {
            skipped.push(format!("{} — {}", trimmed, err));
            continue;
        }
        {
            let mut map = core.channels.write_unpoisoned();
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

#[allow(clippy::too_many_arguments)]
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
        let map = core.channels.read_unpoisoned();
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
        core.enqueue_finalize_session(
            Some(app.clone()),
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
            if ch.status != ChannelStatus::Finalizing {
                ch.status = ChannelStatus::Idle;
                ch.status_detail = Some("Đã tắt theo dõi".to_string());
            }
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
    let map = core.channels.read_unpoisoned();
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
    let img_dir = safe_join_under(&core.app_data_dir.join("channel_images"), &id)?;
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
    {
        let mut cf = core.consecutive_record_failures.lock().await;
        cf.remove(&id);
    }
    core.enqueue_finalize_session(Some(app.clone()), &id, ChannelStatus::Idle, None)
        .await;

    core.db.delete_channel(&id)?;
    {
        let mut map = core.channels.write_unpoisoned();
        map.remove(&id);
    }
    if img_dir.is_dir() {
        let _ = tokio::fs::remove_dir_all(&img_dir).await;
    }
    {
        let mut np = core.next_poll_at.lock().await;
        np.remove(&id);
    }
    core.emit_state(&app);
    core.sync_alert_window(&app);
    Ok(())
}

fn sanitize_image_ext(path: &Path) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => Ok(ext),
        _ => Err("Chỉ hỗ trợ định dạng ảnh PNG, JPG, WEBP, GIF hoặc BMP.".to_string()),
    }
}

#[tauri::command]
pub async fn add_channel_images(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    channel_id: String,
    source_paths: Vec<String>,
) -> Result<Channel, String> {
    const MAX_AVATAR_IMAGES: usize = 3;

    let current_count = {
        let map = core.channels.read_unpoisoned();
        let ch = map
            .get(&channel_id)
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?;
        ch.avatar_images.len()
    };

    if current_count >= MAX_AVATAR_IMAGES {
        return Err("Mỗi kênh chỉ lưu tối đa 3 hình ảnh.".to_string());
    }

    let remaining = MAX_AVATAR_IMAGES - current_count;
    let target_dir = safe_join_under(&core.app_data_dir.join("channel_images"), &channel_id)?;
    tokio::fs::create_dir_all(&target_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục lưu ảnh kênh: {}", e))?;

    let mut added_names: Vec<String> = Vec::new();
    for raw_path in source_paths.into_iter().take(remaining) {
        let src = PathBuf::from(raw_path.trim());
        if !src.is_file() {
            continue;
        }
        let ext = sanitize_image_ext(&src)?;
        let file_name = format!("{}.{}", Uuid::new_v4(), ext);
        let dest = target_dir.join(&file_name);
        tokio::fs::copy(&src, &dest)
            .await
            .map_err(|e| format!("Không sao chép được hình ảnh: {}", e))?;
        added_names.push(file_name);
    }

    if added_names.is_empty() {
        return Err("Không có tệp hình ảnh hợp lệ nào được chọn.".to_string());
    }

    core.update_channel_state(&channel_id, |ch| {
        for name in &added_names {
            if ch.avatar_images.len() < MAX_AVATAR_IMAGES {
                ch.avatar_images.push(name.clone());
            }
        }
    });

    core.emit_state(&app);
    let map = core.channels.read_unpoisoned();
    map.get(&channel_id)
        .cloned()
        .ok_or_else(|| "Không tìm thấy kênh.".to_string())
}

#[tauri::command]
pub async fn remove_channel_image(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    channel_id: String,
    image_name: String,
) -> Result<Channel, String> {
    if !is_valid_id(&channel_id) {
        return Err("Định danh kênh không hợp lệ.".to_string());
    }
    if !is_safe_filename(&image_name) {
        return Err("Tên tệp ảnh không hợp lệ.".to_string());
    }

    let existed = {
        let map = core.channels.read_unpoisoned();
        let ch = map
            .get(&channel_id)
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?;
        ch.avatar_images.iter().any(|n| n == &image_name)
    };

    if existed {
        core.update_channel_state(&channel_id, |ch| {
            ch.avatar_images.retain(|n| n != &image_name);
        });
        let ch_dir = safe_join_under(&core.app_data_dir.join("channel_images"), &channel_id)?;
        let img_path = ch_dir.join(&image_name);
        if img_path.is_file() {
            let _ = tokio::fs::remove_file(&img_path).await;
        }
        core.emit_state(&app);
    }

    let map = core.channels.read_unpoisoned();
    map.get(&channel_id)
        .cloned()
        .ok_or_else(|| "Không tìm thấy kênh.".to_string())
}

#[tauri::command]
pub async fn set_channel_screenshot_config(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    enabled_override: Option<bool>,
    interval_override: Option<u64>,
) -> Result<Channel, String> {
    let clamped_interval = interval_override.map(|v| v.clamp(4, 3600));

    core.update_channel_state(&id, |ch| {
        ch.screenshot_enabled_override = enabled_override;
        ch.screenshot_interval_override = clamped_interval;
    });

    let default_live_ss = core.settings.read_unpoisoned().live_screenshot_enabled;
    let (is_recording, effective_enabled) = {
        let map = core.channels.read_unpoisoned();
        let ch = map
            .get(&id)
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?;
        let rec = ch.status == ChannelStatus::Recording;
        let en = ch.screenshot_enabled_override.unwrap_or(default_live_ss);
        (rec, en)
    };

    if is_recording && effective_enabled {
        {
            let mut sessions = core.sessions.lock().await;
            if let Some(sess) = sessions.get_mut(&id) {
                sess.last_screenshot_attempt_at = Some(Utc::now());
            }
        }
        let core_cloned = Arc::clone(core.inner());
        let app_cloned = app.clone();
        let cid = id.clone();
        tauri::async_runtime::spawn(async move {
            let _ = core_cloned
                .trigger_channel_screenshot(&app_cloned, &cid, true)
                .await;
        });
    }

    core.emit_state(&app);
    let map = core.channels.read_unpoisoned();
    map.get(&id)
        .cloned()
        .ok_or_else(|| "Không tìm thấy kênh.".to_string())
}

#[tauri::command]
pub async fn capture_channel_screenshot_now(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    core.trigger_channel_screenshot(&app, &id, true).await
}

#[tauri::command]
pub async fn check_channel_now(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    {
        let mut cf = core.consecutive_record_failures.lock().await;
        cf.remove(&id);
    }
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
pub async fn check_all_channels_now(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<RefreshAllResult, String> {
    let paused = core
        .settings
        .read_unpoisoned()
        .global_monitoring_paused;
    if paused {
        let total = core.channels.read_unpoisoned().len();
        return Ok(RefreshAllResult {
            queued: 0,
            skipped: total,
        });
    }

    let (updated_channels, queued_ids, skipped) = {
        let mut map = core.channels.write_unpoisoned();
        let mut updated = Vec::new();
        let mut queued = Vec::new();
        let mut skipped_count = 0usize;

        for ch in map.values_mut() {
            if AppCore::is_channel_refreshable(ch) {
                ch.status = ChannelStatus::Monitoring;
                ch.status_detail = Some("Đang kiểm tra ngay...".to_string());
                ch.live_detected_at = None;
                queued.push(ch.id.clone());
                updated.push(ch.clone());
            } else {
                skipped_count += 1;
            }
        }
        (updated, queued, skipped_count)
    };

    for ch in &updated_channels {
        let _ = core.db.upsert_channel(ch);
    }

    if !queued_ids.is_empty() {
        {
            let mut cf = core.consecutive_record_failures.lock().await;
            for qid in &queued_ids {
                cf.remove(qid);
            }
        }
        core.emit_state(&app);
        core.schedule_immediate_polls(&queued_ids).await;
    }

    Ok(RefreshAllResult {
        queued: queued_ids.len(),
        skipped,
    })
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
    {
        let mut cf = core.consecutive_record_failures.lock().await;
        cf.remove(&id);
    }
    core.enqueue_finalize_session(
        Some(app.clone()),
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
    {
        let mut cf = core.consecutive_record_failures.lock().await;
        cf.remove(&id);
    }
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
    let settings = core.settings.read_unpoisoned().clone();
    let ch = {
        let map = core.channels.read_unpoisoned();
        map.get(&id)
            .cloned()
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?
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
    {
        let mut cf = core.consecutive_record_failures.lock().await;
        cf.remove(&id);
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
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir);
    let cap = ch
        .resolution_override
        .unwrap_or(settings.default_resolution)
        .max_height();
    let platform_cfg = settings.platforms.get(&ch.platform).cloned();
    let effective_proxy = resolve_effective_proxy(&settings, ch.platform);

    let probe = probe_channel(
        ytdlp_path.as_deref(),
        streamlink_path.as_deref(),
        ffmpeg_path.as_deref(),
        &ch,
        cap,
        platform_cfg.as_ref(),
        effective_proxy.as_deref(),
        settings.force_ipv4,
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
                c.status = ChannelStatus::Private;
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
    core.sync_library_with_save_dir(None, false).await
}

async fn remove_recording_thumbnail(core: &AppCore, recording_id: &str) {
    let thumb_path =
        crate::preview_server::recording_thumbnail_path(&core.app_data_dir, recording_id);
    if thumb_path.is_file() {
        let _ = tokio::fs::remove_file(&thumb_path).await;
    }
    let mut locks = core.thumb_locks.lock().await;
    locks.remove(recording_id);
}

#[tauri::command]
pub async fn set_channel_starred(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    starred: bool,
) -> Result<(), String> {
    let exists = {
        let map = core.channels.read_unpoisoned();
        map.contains_key(&id)
    };
    if !exists {
        return Err("Không tìm thấy kênh.".to_string());
    }
    core.update_channel_state(&id, |ch| {
        ch.is_starred = starred;
    });
    core.emit_state(&app);
    Ok(())
}

#[tauri::command]
pub async fn delete_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    delete_file: bool,
) -> Result<(), String> {
    if let Some(rec) = core.db.get_recording(&id)? {
        if let Some(lock_msg) = core
            .editor_export_queue
            .active_source_lock_for_path(Path::new(&rec.file_path))
            .await
        {
            return Err(lock_msg);
        }
    }
    let path_opt = core.db.delete_recording(&id)?;
    remove_recording_thumbnail(&core, &id).await;
    if delete_file {
        if let Some(p) = path_opt {
            let path = Path::new(&p);
            let save_dir = core.settings.read_unpoisoned().save_dir.clone();
            remove_proxy_for_source(&save_dir, path).await;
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
    open_in_file_explorer(&rec.file_path)
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.poll_interval_secs = settings.poll_interval_secs.clamp(15, 3600);
    settings.grace_period_secs = settings.grace_period_secs.clamp(30, 1800);
    settings.max_concurrent_recordings = settings.max_concurrent_recordings.clamp(1, 60);
    settings.min_free_disk_gb = settings.min_free_disk_gb.clamp(1, 500);
    settings.max_folder_size_gb = settings.max_folder_size_gb.clamp(0, 100_000);
    settings.live_screenshot_interval_secs = settings.live_screenshot_interval_secs.clamp(4, 3600);
    settings.ffmpeg_path_override =
        validate_binary_override(settings.ffmpeg_path_override.as_deref(), &["ffmpeg"], "FFmpeg")?;
    settings.ytdlp_path_override = validate_binary_override(
        settings.ytdlp_path_override.as_deref(),
        &["yt-dlp", "yt_dlp"],
        "yt-dlp",
    )?;
    settings.streamlink_path_override = validate_binary_override(
        settings.streamlink_path_override.as_deref(),
        &["streamlink"],
        "Streamlink",
    )?;
    settings.global_proxy_url = validate_proxy_url(settings.global_proxy_url.as_deref())?;
    settings.adult_proxy_url = validate_proxy_url(settings.adult_proxy_url.as_deref())?;
    for cfg in settings.platforms.values_mut() {
        cfg.proxy_url = validate_proxy_url(cfg.proxy_url.as_deref())?;
    }
    settings.ensure_all_platforms();

    let (prev_autostart, prev_ghost_mode) = {
        let lock = core.settings.read_unpoisoned();
        (lock.auto_start, lock.ghost_mode)
    };
    if settings.ghost_mode {
        settings.auto_start = true;
        settings.minimize_to_tray = true;
    }

    if prev_autostart != settings.auto_start
        || (settings.auto_start && !is_windows_autostart_enabled())
    {
        set_windows_autostart(settings.auto_start)?;
    }

    if !settings.save_dir.trim().is_empty() {
        if let Err(e) = std::fs::create_dir_all(&settings.save_dir) {
            crate::logger::warn(&format!(
                "Could not create save_dir '{}': {}",
                settings.save_dir, e
            ));
        }
    }

    core.db.save_settings(&settings)?;
    {
        let mut lock = core.settings.write_unpoisoned();
        *lock = settings.clone();
    }
    if let Some(menu_state) = app.try_state::<crate::TrayAutostartMenuItem>() {
        let _ = menu_state.0.set_checked(settings.auto_start);
    }
    crate::sync_tray_ghost_appearance(&app, settings.ghost_mode);

    core.refresh_engine_status().await;
    core.recover_storage_full_channels(&app).await;
    {
        let core_recovery = Arc::clone(core.inner());
        let app_recovery = app.clone();
        tauri::async_runtime::spawn(async move {
            core_recovery
                .recover_orphaned_sessions(Some(&app_recovery))
                .await;
        });
    }
    let _ = core.sync_library_with_save_dir(Some(&app), true).await;
    core.emit_state(&app);

    if !prev_ghost_mode && settings.ghost_mode {
        crate::hide_alert_window(&app);
        crate::hide_main_window(&app);
        let core_cloned = Arc::clone(core.inner());
        let app_cloned = app.clone();
        tauri::async_runtime::spawn(async move {
            core_cloned.flush_pending_approvals_for_ghost_mode(&app_cloned).await;
        });
    } else if settings.ghost_mode {
        crate::hide_alert_window(&app);
    }

    Ok(settings)
}

#[tauri::command]
pub async fn set_auto_start(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    enabled: bool,
) -> Result<bool, String> {
    let ghost = core.settings.read_unpoisoned().ghost_mode;
    let effective = if ghost { true } else { enabled };
    set_windows_autostart(effective)?;
    let updated = {
        let mut lock = core.settings.write_unpoisoned();
        lock.auto_start = effective;
        lock.clone()
    };
    core.db.save_settings(&updated)?;
    if let Some(menu_state) = app.try_state::<crate::TrayAutostartMenuItem>() {
        let _ = menu_state.0.set_checked(effective);
    }
    core.emit_state(&app);
    Ok(effective)
}

#[tauri::command]
pub async fn toggle_global_monitoring(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    paused: bool,
) -> Result<(), String> {
    let updated = {
        let mut lock = core.settings.write_unpoisoned();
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
    let proxy = {
        let s = core.settings.read_unpoisoned();
        resolve_effective_proxy(&s, Platform::Generic)
    };
    let ver = download_or_update_ytdlp(&core.app_data_dir, proxy.as_deref()).await?;
    core.refresh_engine_status().await;
    core.recover_storage_full_channels(&app).await;
    core.emit_state(&app);
    Ok(ver)
}

#[tauri::command]
pub async fn download_or_update_ffmpeg_cmd(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<String, String> {
    let proxy = {
        let s = core.settings.read_unpoisoned();
        resolve_effective_proxy(&s, Platform::Generic)
    };
    let ver = download_or_update_ffmpeg(&core.app_data_dir, proxy.as_deref()).await?;
    core.refresh_engine_status().await;
    core.recover_storage_full_channels(&app).await;
    core.emit_state(&app);
    Ok(ver)
}

#[tauri::command]
pub async fn diagnose_adult_network_cmd(
    core: State<'_, Arc<AppCore>>,
) -> Result<NetworkDiagnosticReport, String> {
    let settings = core.settings.read_unpoisoned().clone();
    Ok(diagnose_adult_network(&settings).await)
}

#[tauri::command]
pub fn open_logs_folder(core: State<'_, Arc<AppCore>>) -> Result<(), String> {
    let logs_dir = crate::logger::log_dir_path().unwrap_or_else(|| core.app_data_dir.join("logs"));
    let _ = std::fs::create_dir_all(&logs_dir);
    open_in_file_explorer(&logs_dir.to_string_lossy())
}

fn register_media_token(core: &AppCore, path: &Path) -> String {
    let target_str = path.to_string_lossy().to_string();
    let mut map = core.editor_media.write_unpoisoned();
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

    let settings = core.settings.read_unpoisoned().clone();
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())?;

    let probed = probe_media_file(&ffmpeg_path, &path).await.map_err(|err| {
        crate::activity_log::record(
            crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Error,
                crate::activity_log::LogCategory::Editor,
                "editor_probe_fail",
                format!("Không đọc được thông tin media '{}': {}", trimmed, err),
            )
            .error_code("EDITOR_PROBE_FAIL")
            .details(err.clone()),
        );
        err
    })?;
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
        fps: probed.fps,
        has_audio: probed.has_audio,
        vcodec: probed.vcodec,
        acodec: probed.acodec,
        audio_sample_rate: probed.audio_sample_rate,
        audio_channels: probed.audio_channels,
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
    if !is_allowed_image_extension(&path) {
        return Err("Chỉ hỗ trợ định dạng ảnh PNG, JPG, WEBP, GIF hoặc BMP.".to_string());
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

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorProxyInfo {
    pub token: String,
    pub file_path: String,
}

#[tauri::command]
pub async fn create_editor_preview_proxy(
    core: State<'_, Arc<AppCore>>,
    file_path: String,
) -> Result<EditorProxyInfo, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Đường dẫn video không hợp lệ.".to_string());
    }
    let path = PathBuf::from(trimmed);
    if !path.is_file() {
        return Err(format!("Không tìm thấy file video: {}", trimmed));
    }

    let settings = core.settings.read_unpoisoned().clone();
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())?;

    let proxy_path = create_preview_proxy_file(&ffmpeg_path, &settings.save_dir, &path)
        .await
        .map_err(|err| {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Error,
                    crate::activity_log::LogCategory::Editor,
                    "editor_proxy_fail",
                    format!("Tạo proxy xem trước thất bại: {}", err),
                )
                .error_code("EDITOR_PROXY_FAIL")
                .details(format!("File: {}\nLỗi: {}", trimmed, err)),
            );
            err
        })?;
    let token = register_media_token(&core, &proxy_path);

    Ok(EditorProxyInfo {
        token,
        file_path: proxy_path.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub async fn get_editor_video_encoders(
    core: State<'_, Arc<AppCore>>,
) -> Result<Vec<AvailableVideoEncoder>, String> {
    let settings = core.settings.read_unpoisoned().clone();
    let Some(ffmpeg_path) = resolve_ffmpeg_path(&settings, &core.app_data_dir) else {
        return Ok(vec![AvailableVideoEncoder {
            id: ExportEncoder::Cpu,
            label: "CPU (libx264)".to_string(),
            codec: "libx264".to_string(),
            hardware: false,
        }]);
    };
    Ok(detect_available_video_encoders(&ffmpeg_path).await)
}

#[tauri::command]
pub async fn get_cached_editor_analysis(
    core: State<'_, Arc<AppCore>>,
    file_path: String,
) -> Result<Option<crate::editor_analysis::VideoAnalysisResult>, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(trimmed);
    if !path.is_file() {
        return Ok(None);
    }
    let app_data_dir = core.app_data_dir.clone();
    let res = tokio::task::spawn_blocking(move || {
        crate::editor_analysis::try_load_cached_analysis(&app_data_dir, &path)
    })
    .await
    .map_err(|e| format!("Lỗi đọc cache phân tích: {}", e))?;
    Ok(res)
}

#[tauri::command]
pub async fn analyze_editor_media(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    file_path: String,
    force_rescan: Option<bool>,
) -> Result<crate::editor_analysis::VideoAnalysisResult, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Đường dẫn video không hợp lệ.".to_string());
    }
    let path = PathBuf::from(trimmed);
    if !path.is_file() {
        return Err(format!("Không tìm thấy file video: {}", trimmed));
    }

    let settings = core.settings.read_unpoisoned().clone();
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())?;

    let key = crate::library_sync::normalize_path_key(&path);
    let scan_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = tokio::sync::watch::channel(false);
    {
        let mut cancels = core.editor_analysis_cancels.lock().await;
        if let Some((_, prev_tx)) = cancels.insert(key.clone(), (scan_id.clone(), tx)) {
            let _ = prev_tx.send(true);
        }
    }

    let result = crate::editor_analysis::analyze_video_file(
        Some(&app),
        &ffmpeg_path,
        &core.app_data_dir,
        &path,
        force_rescan.unwrap_or(false),
        rx,
    )
    .await;

    {
        let mut cancels = core.editor_analysis_cancels.lock().await;
        if cancels
            .get(&key)
            .map(|(active_id, _)| active_id == &scan_id)
            .unwrap_or(false)
        {
            cancels.remove(&key);
        }
    }

    result
}

#[tauri::command]
pub async fn cancel_editor_analysis(
    core: State<'_, Arc<AppCore>>,
    file_path: Option<String>,
) -> Result<(), String> {
    let mut cancels = core.editor_analysis_cancels.lock().await;
    match file_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(fp) => {
            let key = crate::library_sync::normalize_path_key(Path::new(fp));
            if let Some((_, tx)) = cancels.remove(&key) {
                let _ = tx.send(true);
            }
        }
        None => {
            for (_, (_, tx)) in cancels.drain() {
                let _ = tx.send(true);
            }
        }
    }
    Ok(())
}

fn emit_export_queue(app: &AppHandle, jobs: &[EditorExportQueueJob]) {
    let _ = app.emit("editor-export-queue-updated", jobs);
}

fn insert_exported_recording_entry(
    core: &Arc<AppCore>,
    ffmpeg_path: &Path,
    request: &EditorExportRequest,
    result: &mut EditorExportResult,
) {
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
        is_external: false,
    };
    match core.db.insert_recording(&entry) {
        Ok(()) => {
            let app_data_dir = core.app_data_dir.clone();
            let ffmpeg_clone = ffmpeg_path.to_path_buf();
            let thumb_sem = Arc::clone(&core.thumb_semaphore);
            let thumb_locks = Arc::clone(&core.thumb_locks);
            let rec_id = entry.id.clone();
            let video_path = PathBuf::from(&entry.file_path);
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
            result.recording = Some(entry);
        }
        Err(e) => {
            crate::logger::error(&format!(
                "Failed to insert exported recording '{}': {}",
                entry.file_path, e
            ));
        }
    }
}

async fn execute_deferred_source_deletes(
    core: &Arc<AppCore>,
    save_dir: &str,
    deletes: Vec<DeferredSourceDelete>,
) -> HashMap<String, usize> {
    let mut deleted_counts_by_owner: HashMap<String, usize> = HashMap::new();
    let mut seen_rec_ids = HashSet::new();
    let mut seen_paths = HashSet::new();
    let save_dir_path = Path::new(save_dir);

    for item in deletes {
        let out_check = Path::new(&item.output_path);
        if !out_check.is_file() {
            continue;
        }
        let mut matched_tracked_path: Option<String> = None;
        if let Some(ref rid) = item.recording_id {
            if let Ok(Some(rec)) = core.db.get_recording(rid) {
                matched_tracked_path = Some(rec.file_path);
            }
        }
        let p_norm = crate::library_sync::normalize_path_key(Path::new(&item.file_path));
        let out_norm = crate::library_sync::normalize_path_key(out_check);
        if p_norm.is_empty() || p_norm == out_norm || !seen_paths.insert(p_norm.clone()) {
            continue;
        }

        let p = Path::new(&item.file_path);
        let is_tracked_match = matched_tracked_path
            .as_deref()
            .map(|tp| crate::library_sync::normalize_path_key(Path::new(tp)) == p_norm)
            .unwrap_or(false);
        let is_safe_save_dir_video =
            is_path_within_dir(p, save_dir_path) && is_allowed_video_extension(p);
        if !is_tracked_match && !is_safe_save_dir_video {
            continue;
        }

        remove_proxy_for_source(save_dir, p).await;
        let removed_ok = if p.is_file() {
            match tokio::fs::remove_file(p).await {
                Ok(()) => true,
                Err(e) => {
                    crate::logger::warn(&format!(
                        "Could not remove source file '{}' after export (keeping DB row): {}",
                        p.display(),
                        e
                    ));
                    false
                }
            }
        } else {
            true
        };

        if removed_ok {
            if p_norm != out_norm {
                *deleted_counts_by_owner
                    .entry(item.owner_job_id)
                    .or_insert(0) += 1;
            }
            if let Some(ref rid) = item.recording_id {
                if seen_rec_ids.insert(rid.clone()) {
                    let _ = core.db.delete_recording(rid);
                    remove_recording_thumbnail(core, rid).await;
                }
            }
        }
    }

    deleted_counts_by_owner
}

fn spawn_export_queue_worker(app: AppHandle, core: Arc<AppCore>) {
    tokio::spawn(async move {
        while let Some((job_id, request, mut cancel_rx, running_snap)) =
            core.editor_export_queue.take_next_queued().await
        {
            emit_export_queue(&app, &running_snap);
            let export_started = std::time::Instant::now();
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Info,
                    crate::activity_log::LogCategory::Editor,
                    "export_job_started",
                    format!(
                        "Bắt đầu xuất video '{}' ({} clip, encoder={:?})",
                        request.output_file_name,
                        request.clips.len(),
                        request.encoder
                    ),
                )
                .job(job_id.clone()),
            );

            let settings = core.settings.read_unpoisoned().clone();
            let outcome: Result<EditorExportResult, (bool, String)> =
                match resolve_ffmpeg_path(&settings, &core.app_data_dir) {
                    None => Err((false, "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())),
                    Some(ffmpeg_path) => {
                        match run_editor_export_with_job_id(
                            &ffmpeg_path,
                            &settings.save_dir,
                            &request,
                            Some(&app),
                            Some(&mut cancel_rx),
                            Some(&core.active_write_paths),
                            Some(&job_id),
                        )
                        .await
                        {
                            Ok(mut res) => {
                                if request.add_to_library {
                                    insert_exported_recording_entry(
                                        &core,
                                        &ffmpeg_path,
                                        &request,
                                        &mut res,
                                    );
                                }
                                Ok(res)
                            }
                            Err(err) => {
                                let was_cancelled = *cancel_rx.borrow() || err.contains("Đã hủy");
                                Err((was_cancelled, err))
                            }
                        }
                    }
                };

            let elapsed_ms = export_started.elapsed().as_millis() as i64;
            match &outcome {
                Ok(res) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Info,
                            crate::activity_log::LogCategory::Editor,
                            "export_job_done",
                            format!(
                                "Xuất video hoàn tất '{}' ({:.1} MB, encoder={})",
                                res.file_name,
                                res.file_size_bytes as f64 / (1024.0 * 1024.0),
                                res.encoder_used
                            ),
                        )
                        .job(job_id.clone())
                        .duration_ms(elapsed_ms),
                    );
                }
                Err((true, _)) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Warn,
                            crate::activity_log::LogCategory::Editor,
                            "export_job_cancelled",
                            format!("Đã hủy tác vụ xuất '{}'", request.output_file_name),
                        )
                        .job(job_id.clone())
                        .duration_ms(elapsed_ms),
                    );
                }
                Err((false, err)) => {
                    crate::activity_log::record(
                        crate::activity_log::ActivityLogInput::new(
                            crate::activity_log::LogLevel::Error,
                            crate::activity_log::LogCategory::Editor,
                            "export_job_failed",
                            format!(
                                "Xuất video '{}' thất bại: {}",
                                request.output_file_name, err
                            ),
                        )
                        .job(job_id.clone())
                        .error_code("EDITOR_EXPORT_FAIL")
                        .duration_ms(elapsed_ms)
                        .details(err.clone()),
                    );
                }
            }

            let (ready_deletes, mut finished_snap) = core
                .editor_export_queue
                .finish_running_job(&job_id, outcome)
                .await;

            if !ready_deletes.is_empty() {
                let deleted_counts =
                    execute_deferred_source_deletes(&core, &settings.save_dir, ready_deletes).await;
                finished_snap = core
                    .editor_export_queue
                    .record_deleted_sources(&deleted_counts)
                    .await;
            }

            emit_export_queue(&app, &finished_snap);
            core.refresh_engine_status().await;
            core.recover_storage_full_channels(&app).await;
            core.emit_recordings(&app);
            core.emit_state(&app);
        }
    });
}

#[tauri::command]
pub async fn enqueue_editor_export(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    request: EditorExportRequest,
) -> Result<EditorExportQueueJob, String> {
    let settings = core.settings.read_unpoisoned().clone();
    if resolve_ffmpeg_path(&settings, &core.app_data_dir).is_none() {
        return Err("Chưa tìm thấy FFmpeg trên hệ thống.".to_string());
    }

    let (job, snapshot, should_spawn) = core
        .editor_export_queue
        .enqueue(request, &settings.save_dir)
        .await?;
    crate::activity_log::record(
        crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Info,
            crate::activity_log::LogCategory::Editor,
            "export_job_queued",
            format!("Đã xếp hàng xuất video '{}'", job.output_file_name),
        )
        .job(job.id.clone()),
    );
    emit_export_queue(&app, &snapshot);

    if should_spawn {
        spawn_export_queue_worker(app, core.inner().clone());
    }

    Ok(job)
}

#[tauri::command]
pub async fn list_editor_export_queue(
    core: State<'_, Arc<AppCore>>,
) -> Result<Vec<EditorExportQueueJob>, String> {
    Ok(core.editor_export_queue.list_jobs().await)
}

#[tauri::command]
pub async fn cancel_editor_export_job(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    job_id: String,
) -> Result<Vec<EditorExportQueueJob>, String> {
    let (ready_deletes, mut snapshot) = core
        .editor_export_queue
        .cancel_or_remove_job(&job_id)
        .await;
    if !ready_deletes.is_empty() {
        let save_dir = core.settings.read_unpoisoned().save_dir.clone();
        let deleted_counts =
            execute_deferred_source_deletes(core.inner(), &save_dir, ready_deletes).await;
        snapshot = core
            .editor_export_queue
            .record_deleted_sources(&deleted_counts)
            .await;
        core.refresh_engine_status().await;
        core.emit_recordings(&app);
        core.emit_state(&app);
    }
    emit_export_queue(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub async fn retry_editor_export_job(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    job_id: String,
) -> Result<Vec<EditorExportQueueJob>, String> {
    let (snapshot, should_spawn) = core.editor_export_queue.retry_job(&job_id).await?;
    emit_export_queue(&app, &snapshot);
    if should_spawn {
        spawn_export_queue_worker(app, core.inner().clone());
    }
    Ok(snapshot)
}

#[tauri::command]
pub async fn clear_finished_editor_export_jobs(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<Vec<EditorExportQueueJob>, String> {
    let (ready_deletes, mut snapshot) = core.editor_export_queue.clear_finished().await;
    if !ready_deletes.is_empty() {
        let save_dir = core.settings.read_unpoisoned().save_dir.clone();
        let deleted_counts =
            execute_deferred_source_deletes(core.inner(), &save_dir, ready_deletes).await;
        snapshot = core
            .editor_export_queue
            .record_deleted_sources(&deleted_counts)
            .await;
        core.refresh_engine_status().await;
        core.emit_recordings(&app);
        core.emit_state(&app);
    }
    emit_export_queue(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub async fn export_edited_video(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    request: EditorExportRequest,
) -> Result<EditorExportResult, String> {
    let settings = core.settings.read_unpoisoned().clone();
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())?;

    let mut result = run_editor_export(
        &ffmpeg_path,
        &settings.save_dir,
        &request,
        Some(&app),
        None,
        Some(&core.active_write_paths),
    )
    .await?;

    if request.add_to_library {
        insert_exported_recording_entry(&core, &ffmpeg_path, &request, &mut result);
    }

    if request.delete_sources_after && result.file_size_bytes > 0 {
        if request.add_to_library && result.recording.is_none() {
            crate::logger::warn(
                "Skipping delete_sources_after on direct export because add_to_library DB insert failed.",
            );
        } else {
            let mut deletes: Vec<DeferredSourceDelete> = Vec::new();
            for c in &request.clips {
                if core
                    .editor_export_queue
                    .active_source_lock_for_path(Path::new(&c.file_path))
                    .await
                    .is_some()
                {
                    crate::logger::warn(&format!(
                        "Skipping delete_sources_after for '{}' because it is locked by export queue.",
                        c.file_path
                    ));
                    continue;
                }
                deletes.push(DeferredSourceDelete {
                    owner_job_id: "direct".to_string(),
                    output_path: result.output_path.clone(),
                    file_path: c.file_path.clone(),
                    recording_id: c.recording_id.clone(),
                });
            }
            let counts =
                execute_deferred_source_deletes(core.inner(), &settings.save_dir, deletes).await;
            result.deleted_sources = counts.values().sum();
        }
    }

    core.refresh_engine_status().await;
    core.recover_storage_full_channels(&app).await;
    core.emit_recordings(&app);
    core.emit_state(&app);

    Ok(result)
}

#[tauri::command]
pub async fn cancel_editor_export(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<(), String> {
    let snapshot = core.editor_export_queue.cancel_all().await;
    emit_export_queue(&app, &snapshot);
    Ok(())
}

#[tauri::command]
pub async fn open_path_in_folder(file_path: String) -> Result<(), String> {
    open_in_file_explorer(&file_path)
}

#[tauri::command]
pub async fn scan_system_junk(core: State<'_, Arc<AppCore>>) -> Result<JunkScanReport, String> {
    Ok(core.scan_system_junk().await)
}

#[tauri::command]
pub async fn clean_system_junk(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    request: CleanJunkRequest,
) -> Result<CleanJunkResult, String> {
    Ok(core.clean_system_junk(Some(&app), request, false).await)
}

#[tauri::command]
pub async fn export_channels_bundle(
    core: State<'_, Arc<AppCore>>,
    channel_ids: Vec<String>,
    include_avatars: bool,
    include_groups: Option<bool>,
) -> Result<String, String> {
    let channels: Vec<Channel> = {
        let map = core.channels.read_unpoisoned();
        map.values().cloned().collect()
    };
    let include_groups = include_groups.unwrap_or(true);
    let groups = if include_groups {
        core.db.load_channel_groups().unwrap_or_default()
    } else {
        Vec::new()
    };
    let app_data_dir = core.app_data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let bundle = build_share_bundle(
            &channels,
            &groups,
            &channel_ids,
            include_avatars,
            include_groups,
            &app_data_dir,
        );
        serde_json::to_string_pretty(&bundle)
            .map_err(|e| format!("Không tạo được dữ liệu JSON: {}", e))
    })
    .await
    .map_err(|e| format!("Lỗi xử lý xuất kênh: {}", e))?
}

#[tauri::command]
pub async fn export_channels_to_file(
    core: State<'_, Arc<AppCore>>,
    file_path: String,
    channel_ids: Vec<String>,
    include_avatars: bool,
    include_groups: Option<bool>,
) -> Result<usize, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Đường dẫn file xuất không hợp lệ.".to_string());
    }
    let channels: Vec<Channel> = {
        let map = core.channels.read_unpoisoned();
        map.values().cloned().collect()
    };
    let include_groups = include_groups.unwrap_or(true);
    let groups = if include_groups {
        core.db.load_channel_groups().unwrap_or_default()
    } else {
        Vec::new()
    };
    let app_data_dir = core.app_data_dir.clone();
    let (count, json) = tokio::task::spawn_blocking(move || {
        let bundle = build_share_bundle(
            &channels,
            &groups,
            &channel_ids,
            include_avatars,
            include_groups,
            &app_data_dir,
        );
        let count = bundle.channels.len();
        let json = serde_json::to_string_pretty(&bundle)
            .map_err(|e| format!("Không tạo được dữ liệu JSON: {}", e))?;
        Ok::<(usize, String), String>((count, json))
    })
    .await
    .map_err(|e| format!("Lỗi xử lý xuất kênh: {}", e))??;

    let path = PathBuf::from(trimmed);
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    tokio::fs::write(&path, json.as_bytes())
        .await
        .map_err(|e| format!("Không ghi được file xuất: {}", e))?;

    Ok(count)
}

#[tauri::command]
pub async fn preview_channels_import(
    core: State<'_, Arc<AppCore>>,
    source: String,
    is_file: bool,
) -> Result<ChannelImportPreview, String> {
    const MAX_IMPORT_FILE_BYTES: u64 = 20 * 1024 * 1024;
    let raw_text = if is_file {
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return Err("Đường dẫn file nạp không hợp lệ.".to_string());
        }
        let path = PathBuf::from(trimmed);
        if !path.is_file() {
            return Err(format!("Không tìm thấy file: {}", trimmed));
        }
        let ext_ok = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| matches!(s.to_ascii_lowercase().as_str(), "json" | "txt" | "svchannels"))
            .unwrap_or(false);
        if !ext_ok {
            return Err("Chỉ hỗ trợ đọc file .json, .txt hoặc .svchannels.".to_string());
        }
        let meta = tokio::fs::metadata(&path)
            .await
            .map_err(|e| format!("Không kiểm tra được file chia sẻ: {}", e))?;
        if meta.len() > MAX_IMPORT_FILE_BYTES {
            return Err("File chia sẻ vượt quá giới hạn tối đa 20 MB.".to_string());
        }
        tokio::fs::read_to_string(&path)
            .await
            .map_err(|e| format!("Không đọc được file chia sẻ: {}", e))?
    } else {
        source
    };

    let existing: Vec<Channel> = {
        let map = core.channels.read_unpoisoned();
        map.values().cloned().collect()
    };
    parse_import_source(&raw_text, &existing)
}

#[tauri::command]
pub async fn import_channels_bundle(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    items: Vec<ImportPreviewItem>,
    overwrite_duplicates: bool,
    groups: Option<Vec<SharedChannelGroup>>,
) -> Result<ChannelImportResult, String> {
    let mut enabled_added_ids: Vec<String> = Vec::new();
    let mut added_count = 0usize;
    let mut updated_count = 0usize;
    let mut skipped_count = 0usize;
    let mut errors: Vec<String> = Vec::new();
    let mut changed = false;

    let incoming_groups = groups.unwrap_or_default();
    let existing_groups = if !incoming_groups.is_empty() {
        core.db.load_channel_groups().unwrap_or_default()
    } else {
        Vec::new()
    };
    let already_grouped_ids: HashSet<String> = existing_groups
        .iter()
        .flat_map(|g| g.channel_ids.iter().cloned())
        .collect();
    let mut eligible_url_to_id: HashMap<String, String> = HashMap::new();

    for item in items {
        if !item.valid {
            skipped_count += 1;
            continue;
        }
        let candidate_url = item
            .normalized_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| item.raw_url.trim());
        let parsed = match parse_channel_url(candidate_url) {
            Ok(p) => p,
            Err(err) => {
                errors.push(format!("{} — {}", candidate_url, err));
                skipped_count += 1;
                continue;
            }
        };
        let norm_url = parsed.normalized_url;
        let platform = parsed.platform;
        let streamer_slug = parsed.streamer_slug;

        let existing_match: Option<(String, bool)> = {
            let map = core.channels.read_unpoisoned();
            map.values()
                .find(|c| c.url.eq_ignore_ascii_case(&norm_url))
                .map(|c| (c.id.clone(), c.avatar_images.is_empty()))
        };

        if let Some((existing_id, no_avatars)) = existing_match {
            if !overwrite_duplicates {
                if !already_grouped_ids.contains(&existing_id) {
                    eligible_url_to_id.insert(norm_url.to_ascii_lowercase(), existing_id);
                }
                skipped_count += 1;
                continue;
            }
            let saved_avatars = if no_avatars && !item.avatars.is_empty() {
                save_avatars_for_channel(&core.app_data_dir, &existing_id, &item.avatars).await
            } else {
                Vec::new()
            };
            let display_name = item.display_name.trim().to_string();
            core.update_channel_state(&existing_id, |ch| {
                if !display_name.is_empty() {
                    ch.display_name = display_name.clone();
                }
                ch.enabled = item.enabled;
                ch.resolution_override = item.resolution_override;
                ch.engine_override = item.engine_override;
                ch.record_mode_override = item.record_mode_override;
                ch.screenshot_enabled_override = item.screenshot_enabled_override;
                ch.screenshot_interval_override = item.screenshot_interval_override;
                if !saved_avatars.is_empty() && ch.avatar_images.is_empty() {
                    ch.avatar_images = saved_avatars.clone();
                }
                if !ch.enabled && ch.status != ChannelStatus::Recording {
                    ch.status = ChannelStatus::Idle;
                    ch.status_detail = Some("Đã tắt theo dõi".to_string());
                } else if ch.enabled && ch.status == ChannelStatus::Idle {
                    ch.status = ChannelStatus::Monitoring;
                    ch.status_detail = Some("Sẵn sàng kiểm tra".to_string());
                }
            });
            eligible_url_to_id.insert(norm_url.to_ascii_lowercase(), existing_id);
            updated_count += 1;
            changed = true;
            continue;
        }

        let new_id = Uuid::new_v4().to_string();
        let saved_avatars = if !item.avatars.is_empty() {
            save_avatars_for_channel(&core.app_data_dir, &new_id, &item.avatars).await
        } else {
            Vec::new()
        };

        let display_name = if item.display_name.trim().is_empty() {
            parsed.default_display_name
        } else {
            item.display_name.trim().to_string()
        };

        let channel = Channel {
            id: new_id.clone(),
            url: norm_url.clone(),
            platform,
            streamer_slug,
            display_name,
            enabled: item.enabled,
            resolution_override: item.resolution_override,
            engine_override: item.engine_override,
            record_mode_override: item.record_mode_override,
            status: if item.enabled {
                ChannelStatus::Monitoring
            } else {
                ChannelStatus::Idle
            },
            status_detail: Some(if item.enabled {
                "Sẵn sàng kiểm tra".to_string()
            } else {
                "Đã tắt theo dõi".to_string()
            }),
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
            avatar_images: saved_avatars,
            screenshot_enabled_override: item.screenshot_enabled_override,
            screenshot_interval_override: item.screenshot_interval_override,
            last_screenshot_at: None,
            is_starred: false,
            last_live_at: None,
        };

        if let Err(err) = core.db.upsert_channel(&channel) {
            errors.push(format!("{} — {}", channel.url, err));
            skipped_count += 1;
            continue;
        }
        {
            let mut map = core.channels.write_unpoisoned();
            map.insert(channel.id.clone(), channel.clone());
        }
        eligible_url_to_id.insert(norm_url.to_ascii_lowercase(), new_id);
        added_count += 1;
        if channel.enabled {
            enabled_added_ids.push(channel.id);
        }
        changed = true;
    }

    let mut groups_added_count = 0usize;
    let mut groups_updated_count = 0usize;
    if !incoming_groups.is_empty() {
        let merged = merge_imported_groups(&existing_groups, &incoming_groups, &eligible_url_to_id);
        if merged.changed {
            if let Err(err) = core.db.save_channel_groups(&merged.groups) {
                errors.push(format!("Không lưu được nhóm kênh: {}", err));
            } else {
                groups_added_count = merged.groups_added_count;
                groups_updated_count = merged.groups_updated_count;
                let _ = app.emit("channel-groups-updated", &merged.groups);
            }
        }
    }

    if changed {
        core.emit_state(&app);
        for ch_id in enabled_added_ids {
            core.schedule_immediate_poll(&ch_id).await;
        }
    }

    Ok(ChannelImportResult {
        added_count,
        updated_count,
        skipped_count,
        groups_added_count,
        groups_updated_count,
        errors,
    })
}

#[tauri::command]
pub fn get_channel_groups(core: State<'_, Arc<AppCore>>) -> Result<Vec<ChannelGroup>, String> {
    core.db.load_channel_groups()
}

#[tauri::command]
pub fn save_channel_groups(
    core: State<'_, Arc<AppCore>>,
    groups: Vec<ChannelGroup>,
) -> Result<Vec<ChannelGroup>, String> {
    let mut seen_group_ids = HashSet::new();
    let mut seen_channel_ids = HashSet::new();
    let mut cleaned = Vec::with_capacity(groups.len());

    for mut g in groups {
        let id = g.id.trim().to_string();
        if id.is_empty() || !seen_group_ids.insert(id.clone()) {
            continue;
        }
        let name = g.name.trim().to_string();
        g.id = id;
        g.name = if name.is_empty() {
            "Nhóm mới".to_string()
        } else {
            name
        };
        g.channel_ids.retain(|cid| {
            let trimmed = cid.trim();
            !trimmed.is_empty() && seen_channel_ids.insert(trimmed.to_string())
        });
        cleaned.push(g);
    }

    core.db.save_channel_groups(&cleaned)?;
    Ok(cleaned)
}

#[tauri::command]
pub async fn get_active_work_status(
    core: State<'_, Arc<AppCore>>,
) -> Result<ActiveWorkStatus, String> {
    let active_recordings =
        core.active_session_count().await + core.finalizing_session_count().await;
    let active_editor_export = core.editor_export_queue.has_active_work().await;
    Ok(ActiveWorkStatus {
        active_recordings,
        active_editor_export,
    })
}

#[tauri::command]
pub async fn prepare_for_update(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<(), String> {
    crate::logger::info("Preparing app for update: pausing monitor and stopping active work");
    {
        // Pause monitoring in memory only (not saved to DB) so no new recordings start mid-update
        let mut settings = core.settings.write_unpoisoned();
        settings.global_monitoring_paused = true;
    }
    let _ = core.editor_export_queue.cancel_all().await;
    if core.has_active_sessions().await {
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            core.shutdown_all_recordings(),
        )
        .await;
    }
    core.emit_state(&app);
    Ok(())
}

#[tauri::command]
pub async fn query_activity_logs(
    filter: Option<ActivityLogQuery>,
) -> Result<ActivityLogPage, String> {
    let q = filter.unwrap_or_default();
    tokio::task::spawn_blocking(move || query_logs(&q))
        .await
        .map_err(|e| format!("Lỗi tác vụ đọc nhật ký: {}", e))?
}

#[tauri::command]
pub async fn get_activity_log_summary(
    core: State<'_, Arc<AppCore>>,
    since_hours: Option<u32>,
) -> Result<ActivityLogSummary, String> {
    let hours = since_hours.unwrap_or(24).clamp(1, 24 * 30);
    let (total_entries, error_count_24h, warn_count_24h, latest_error_id, category_counts, issue_clusters) =
        tokio::task::spawn_blocking(move || get_db_summary(hours))
            .await
            .map_err(|e| format!("Lỗi tác vụ tổng hợp nhật ký: {}", e))??;

    let active_recordings = core.active_session_count().await;
    let finalizing_sessions = core.finalizing_session_count().await;
    let pending_approvals = core.count_pending_approvals();
    let active_export_jobs = core
        .editor_export_queue
        .list_jobs()
        .await
        .into_iter()
        .filter(|j| {
            matches!(
                j.status,
                crate::editor::EditorExportJobStatus::Running
                    | crate::editor::EditorExportJobStatus::Queued
            )
        })
        .count();
    let global_monitoring_paused = core.settings.read_unpoisoned().global_monitoring_paused;

    Ok(ActivityLogSummary {
        total_entries,
        error_count_24h,
        warn_count_24h,
        latest_error_id,
        debug_mode: is_debug_enabled(),
        category_counts,
        issue_clusters,
        active_recordings,
        finalizing_sessions,
        pending_approvals,
        active_export_jobs,
        global_monitoring_paused,
    })
}

#[tauri::command]
pub async fn get_activity_log_trace(
    session_id: Option<String>,
    job_id: Option<String>,
) -> Result<Vec<ActivityLogEntry>, String> {
    tokio::task::spawn_blocking(move || get_trace(session_id.as_deref(), job_id.as_deref()))
        .await
        .map_err(|e| format!("Lỗi truy vết chuỗi phiên: {}", e))?
}

#[tauri::command]
pub fn set_activity_log_debug_mode(enabled: bool) -> Result<bool, String> {
    let val = set_debug_enabled(enabled);
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        LogCategory::System,
        "debug_mode_toggle",
        if val {
            "Đã bật chế độ Debug chi tiết cho nhật ký".to_string()
        } else {
            "Đã tắt chế độ Debug chi tiết".to_string()
        },
    ));
    Ok(val)
}

#[tauri::command]
pub async fn clear_activity_logs(category: Option<LogCategory>) -> Result<u64, String> {
    tokio::task::spawn_blocking(move || clear_logs(category))
        .await
        .map_err(|e| format!("Lỗi xóa nhật ký: {}", e))?
}

#[tauri::command]
pub async fn export_activity_logs_to_file(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    request: ExportActivityLogsRequest,
) -> Result<ExportActivityLogsResult, String> {
    let trimmed_path = request.file_path.trim();
    if trimmed_path.is_empty() {
        return Err("Đường dẫn file xuất log không hợp lệ.".to_string());
    }

    let engine = core.refresh_engine_status().await;
    let settings = core.settings.read_unpoisoned().clone();
    let (total_channels, enabled_channels, recording_channels, issue_channels) = {
        let map = core.channels.read_unpoisoned();
        let total = map.len();
        let enabled = map.values().filter(|c| c.enabled).count();
        let recording = map
            .values()
            .filter(|c| matches!(c.status, ChannelStatus::Recording | ChannelStatus::GraceWait))
            .count();
        let issues = map
            .values()
            .filter(|c| {
                matches!(
                    c.status,
                    ChannelStatus::Error
                        | ChannelStatus::RateLimited
                        | ChannelStatus::LoginRequired
                        | ChannelStatus::GeoBlocked
                        | ChannelStatus::DiskFull
                        | ChannelStatus::StorageFull
                )
            })
            .count();
        (total, enabled, recording, issues)
    };

    let proxy_configured = settings
        .global_proxy_url
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || settings
            .adult_proxy_url
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || settings
            .platforms
            .values()
            .any(|p| p.proxy_url.as_deref().is_some_and(|s| !s.trim().is_empty()));

    let env = build_env_snapshot(
        app.package_info().version.to_string(),
        &engine,
        settings.save_dir.clone(),
        total_channels,
        enabled_channels,
        recording_channels,
        issue_channels,
        settings.max_concurrent_recordings,
        settings.poll_interval_secs,
        settings.grace_period_secs,
        settings.force_ipv4,
        settings.use_system_proxy,
        proxy_configured,
    );

    tokio::task::spawn_blocking(move || export_logs_to_file(&request, env))
        .await
        .map_err(|e| format!("Lỗi tác vụ xuất file log: {}", e))?
}

#[tauri::command]
pub fn list_notes(core: State<'_, Arc<AppCore>>) -> Result<Vec<QuickNote>, String> {
    core.db.list_notes()
}

#[tauri::command]
pub fn save_note(
    core: State<'_, Arc<AppCore>>,
    request: SaveQuickNoteRequest,
) -> Result<QuickNote, String> {
    let now = Utc::now().to_rfc3339();
    let trimmed_id = request
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let existing = match trimmed_id {
        Some(id) => core.db.get_note(id)?,
        None => None,
    };

    let (id, created_at) = match existing {
        Some(prev) => (prev.id, prev.created_at),
        None => (
            trimmed_id
                .map(str::to_string)
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
            now.clone(),
        ),
    };

    let note = QuickNote {
        id,
        title: request.title.trim().to_string(),
        content: request.content,
        tag: request.tag,
        pinned: request.pinned,
        created_at,
        updated_at: now,
    };

    core.db.upsert_note(&note)?;
    Ok(note)
}

#[tauri::command]
pub fn delete_note(core: State<'_, Arc<AppCore>>, id: String) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err("Mã ghi chú không hợp lệ.".to_string());
    }
    core.db.delete_note(trimmed)
}

#[tauri::command]
pub fn export_notes_to_file(file_path: String, content: String) -> Result<(), String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Đường dẫn file xuất ghi chú không hợp lệ.".to_string());
    }
    let path = Path::new(trimmed);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Không tạo được thư mục lưu ghi chú: {}", e))?;
    }
    std::fs::write(path, content.as_bytes())
        .map_err(|e| format!("Không ghi được file ghi chú: {}", e))
}

#[tauri::command]
pub async fn delete_channels_bulk(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    ids: Vec<String>,
) -> Result<BulkDeleteChannelsResult, String> {
    let mut seen = HashSet::new();
    let target_ids: Vec<String> = ids
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();

    if target_ids.is_empty() {
        return Ok(BulkDeleteChannelsResult {
            deleted_count: 0,
            errors: Vec::new(),
        });
    }

    let mut deleted_count = 0usize;
    let mut errors = Vec::new();

    for id in &target_ids {
        let img_dir = match safe_join_under(&core.app_data_dir.join("channel_images"), id) {
            Ok(p) => Some(p),
            Err(err) => {
                errors.push(format!("{}: {}", id, err));
                None
            }
        };

        {
            let mut lock = core.sessions.lock().await;
            if let Some(sess) = lock.get_mut(id) {
                sess.stop_requested_by_user = true;
            }
        }
        {
            let mut pa = core.pending_approvals.lock().await;
            pa.remove(id);
        }
        {
            let mut ds = core.declined_offline_streak.lock().await;
            ds.remove(id);
        }
        {
            let mut cf = core.consecutive_record_failures.lock().await;
            cf.remove(id);
        }
        core.enqueue_finalize_session(Some(app.clone()), id, ChannelStatus::Idle, None)
            .await;

        if let Err(err) = core.db.delete_channel(id) {
            errors.push(format!("{}: {}", id, err));
            continue;
        }
        {
            let mut map = core.channels.write_unpoisoned();
            map.remove(id);
        }
        if let Some(dir) = img_dir {
            if dir.is_dir() {
                let _ = tokio::fs::remove_dir_all(&dir).await;
            }
        }
        {
            let mut np = core.next_poll_at.lock().await;
            np.remove(id);
        }
        deleted_count += 1;
    }

    if deleted_count > 0 {
        if let Ok(groups) = core.db.load_channel_groups() {
            let _ = app.emit("channel-groups-updated", &groups);
        }
        crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Info,
            LogCategory::System,
            "bulk_delete_channels",
            format!("Đã xóa hàng loạt {} kênh khỏi danh sách theo dõi", deleted_count),
        ));
        core.emit_state(&app);
        core.sync_alert_window(&app);
    }

    Ok(BulkDeleteChannelsResult {
        deleted_count,
        errors,
    })
}

#[tauri::command]
pub async fn delete_recordings_bulk(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    ids: Vec<String>,
    delete_files: bool,
) -> Result<BulkDeleteRecordingsResult, String> {
    let mut seen = HashSet::new();
    let target_ids: Vec<String> = ids
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .collect();

    if target_ids.is_empty() {
        return Ok(BulkDeleteRecordingsResult {
            deleted_count: 0,
            freed_bytes: 0,
            errors: Vec::new(),
        });
    }

    let save_dir = core.settings.read_unpoisoned().save_dir.clone();
    let mut deleted_count = 0usize;
    let mut freed_bytes = 0u64;
    let mut errors = Vec::new();

    for id in &target_ids {
        if let Ok(Some(rec)) = core.db.get_recording(id) {
            if let Some(lock_msg) = core
                .editor_export_queue
                .active_source_lock_for_path(Path::new(&rec.file_path))
                .await
            {
                errors.push(format!("{}: {}", rec.file_name, lock_msg));
                continue;
            }
        }
        let path_opt = match core.db.delete_recording(id) {
            Ok(p) => p,
            Err(err) => {
                errors.push(format!("{}: {}", id, err));
                continue;
            }
        };
        remove_recording_thumbnail(&core, id).await;
        if delete_files {
            if let Some(p) = path_opt {
                let path = Path::new(&p);
                remove_proxy_for_source(&save_dir, path).await;
                if path.is_file() {
                    let size = tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0);
                    match tokio::fs::remove_file(path).await {
                        Ok(()) => {
                            freed_bytes = freed_bytes.saturating_add(size);
                        }
                        Err(err) => {
                            errors.push(format!("{}: {}", p, err));
                        }
                    }
                }
            }
        }
        deleted_count += 1;
    }

    if deleted_count > 0 {
        if delete_files {
            core.refresh_engine_status().await;
            core.recover_storage_full_channels(&app).await;
            core.emit_state(&app);
        }
        core.emit_recordings(&app);
        crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
            crate::activity_log::LogLevel::Info,
            LogCategory::Library,
            "bulk_delete_recordings",
            format!(
                "Đã xóa hàng loạt {} video ({:.1} MB giải phóng, deleteFiles={})",
                deleted_count,
                freed_bytes as f64 / (1024.0 * 1024.0),
                delete_files
            ),
        ));
    }

    Ok(BulkDeleteRecordingsResult {
        deleted_count,
        freed_bytes,
        errors,
    })
}

async fn collect_uninstall_blockers(
    core: &Arc<AppCore>,
) -> crate::uninstaller::UninstallActiveBlocker {
    let active_recordings = core.active_session_count().await;
    let finalizing_sessions = core.finalizing_session_count().await;
    let starting_recordings = core.starting_channels.lock().await.len();
    let active_editor_export = core.editor_export_queue.has_active_work().await;
    let active_analysis = !core.editor_analysis_cancels.lock().await.is_empty();
    crate::uninstaller::UninstallActiveBlocker {
        active_recordings,
        finalizing_sessions,
        starting_recordings,
        active_editor_export,
        active_analysis,
    }
}

async fn compute_uninstall_bundle(
    app: &AppHandle,
    core: &Arc<AppCore>,
) -> Result<
    (
        crate::uninstaller::UninstallPreviewReport,
        crate::uninstaller::UninstallScriptConfig,
    ),
    String,
> {
    let blockers = collect_uninstall_blockers(core).await;
    let save_dir = core.settings.read_unpoisoned().save_dir.clone();
    let channel_count = core.channels.read_unpoisoned().len();
    let app_data_dir = core.app_data_dir.clone();
    let default_video_dir = app.path().video_dir().ok().map(|p| p.join("StreamVault"));
    let current_exe_path = std::env::current_exe()
        .map_err(|e| format!("Không xác định được đường dẫn file thực thi: {}", e))?;

    tokio::task::spawn_blocking(move || {
        crate::uninstaller::build_uninstall_preview(
            &app_data_dir,
            &save_dir,
            default_video_dir.as_deref(),
            &current_exe_path,
            blockers,
            channel_count,
        )
    })
    .await
    .map_err(|e| format!("Lỗi quét thông tin gỡ cài đặt: {}", e))
}

#[tauri::command]
pub async fn get_uninstall_preview(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<crate::uninstaller::UninstallPreviewReport, String> {
    let (report, _) = compute_uninstall_bundle(&app, core.inner()).await?;
    Ok(report)
}

#[tauri::command]
pub async fn execute_full_uninstall(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    confirmation: String,
) -> Result<crate::uninstaller::UninstallLaunchResult, String> {
    if !confirmation.trim().eq_ignore_ascii_case("XOA") {
        return Err("Vui lòng nhập đúng \"XOA\" để xác nhận xóa StreamVault.".to_string());
    }

    let (report, script_cfg) = compute_uninstall_bundle(&app, core.inner()).await?;
    if !report.can_proceed {
        return Err(report.blocker_message.unwrap_or_else(|| {
            "Vui lòng dừng toàn bộ phiên ghi hình và tác vụ xuất video trước khi xóa StreamVault."
                .to_string()
        }));
    }

    // Freeze monitoring immediately so no new recording or job starts before exit.
    core.is_shutting_down
        .store(true, std::sync::atomic::Ordering::SeqCst);
    {
        let mut settings = core.settings.write_unpoisoned();
        settings.global_monitoring_paused = true;
    }

    let _ = crate::tools::set_windows_autostart(false);

    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Warn,
        LogCategory::System,
        "full_uninstall_start",
        format!(
            "Bắt đầu gỡ bỏ hoàn toàn StreamVault (installKind={:?})",
            report.install_kind
        ),
    ));

    crate::uninstaller::spawn_detached_cleanup_script(&script_cfg)?;

    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        app_handle.exit(0);
    });

    Ok(crate::uninstaller::UninstallLaunchResult {
        install_kind: report.install_kind,
        scheduled: true,
        message: "StreamVault sẽ đóng lại và tự động xóa sạch dữ liệu liên quan.".to_string(),
    })
}
