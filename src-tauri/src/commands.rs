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
    create_preview_proxy_file_with_options, detect_available_video_encoders, probe_media_file,
    remove_proxy_for_source_in_roots, resolve_editor_temp_subdir,
    run_editor_export_with_temp_root,
    AvailableVideoEncoder, DeferredSourceDelete, EditorExportQueueJob, EditorExportRequest,
    EditorExportResult, EditorImageInfo, EditorMediaInfo, ExportEncoder,
};
use crate::models::{
    ActiveWorkStatus, AppSettings, AppStateSnapshot, AuthSessionStatus, BulkAddResult,
    BulkDeleteChannelsResult, BulkDeleteRecordingsResult, Channel, ChannelGroup, ChannelStatus,
    EnginePreference, EngineStatus, NetworkDiagnosticReport, OpenLoginWindowResult, Platform,
    PlatformAuthSession, PlatformSpec, QuickNote, RecordMode, RecordingEntry, RefreshAllResult,
    ResolutionCap, SaveQuickNoteRequest,
};
use crate::monitor::AppCore;
use crate::platform::{parse_channel_url, resolve_channel_url_async, supported_platform_specs};
use crate::security::{
    is_allowed_image_extension, is_allowed_video_extension, is_path_within_dir, is_safe_filename,
    is_valid_id, safe_join_under, validate_binary_override, validate_proxy_url, RwLockExt,
};
use crate::tools::{
    diagnose_adult_network, download_or_update_ffmpeg, download_or_update_ytdlp,
    is_windows_autostart_enabled, open_in_file_explorer, resolve_effective_proxy,
    resolve_ffmpeg_path, set_windows_autostart,
};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

#[tauri::command]
pub fn get_app_state(core: State<'_, Arc<AppCore>>) -> Result<AppStateSnapshot, String> {
    Ok(core.snapshot())
}

#[tauri::command]
pub fn get_supported_platforms() -> Vec<PlatformSpec> {
    supported_platform_specs()
}

fn resolve_proxy_for_raw_url(settings: &AppSettings, raw_url: &str) -> Option<String> {
    if let Ok(parsed) = crate::platform::parse_channel_url(raw_url) {
        return resolve_effective_proxy(settings, parsed.platform);
    }
    let lower = raw_url.trim().to_ascii_lowercase();
    if lower.contains("stripchat")
        || lower.contains("chaturbate")
        || lower.contains("bongacams")
        || lower.contains("cam4")
        || lower.contains("camsoda")
        || lower.contains("myfreecams")
        || lower.contains("mfc.im")
        || lower.contains("sinparty")
    {
        return resolve_effective_proxy(settings, Platform::Stripchat);
    }
    settings
        .global_proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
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
    let (effective_proxy, force_ipv4) = {
        let settings = core.settings.read_unpoisoned();
        (resolve_proxy_for_raw_url(&settings, &url), settings.force_ipv4)
    };
    let parsed = resolve_channel_url_async(&url, effective_proxy.as_deref(), force_ipv4).await?;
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
        finalize_progress: None,
        live_title: None,
        live_viewer_count: None,
        live_category: None,
        title_include_keywords: Vec::new(),
        title_exclude_keywords: Vec::new(),
        auto_split_max_minutes_override: None,
        auto_split_max_mb_override: None,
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

    let settings_snapshot = core.settings.read_unpoisoned().clone();
    let force_ipv4 = settings_snapshot.force_ipv4;

    for raw in urls {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let effective_proxy = resolve_proxy_for_raw_url(&settings_snapshot, trimmed);
        let parsed =
            match resolve_channel_url_async(trimmed, effective_proxy.as_deref(), force_ipv4).await
            {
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
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: Vec::new(),
            title_exclude_keywords: Vec::new(),
            auto_split_max_minutes_override: None,
            auto_split_max_mb_override: None,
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
        // Persist enabled = false BEFORE finalizing so a concurrent start_fresh_recording sees it immediately.
        core.update_channel_state(&id, |ch| {
            ch.enabled = false;
            ch.live_detected_at = None;
        });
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
    {
        core.channels_needing_cookies.lock().await.remove(&id);
        core.self_heal_engine_swapped_channels.lock().await.remove(&id);
        core.pending_post_finalize_status.lock().await.remove(&id);
    }
    core.enqueue_finalize_session(Some(app.clone()), &id, ChannelStatus::Idle, None)
        .await;

    // Remove from in-memory map FIRST so concurrent update_channel_state calls cannot see it.
    {
        let mut map = core.channels.write_unpoisoned();
        map.remove(&id);
    }
    core.db.delete_channel(&id)?;
    if let Ok(groups) = core.db.load_channel_groups() {
        let _ = app.emit("channel-groups-updated", &groups);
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

    const MAX_AVATAR_BYTES: u64 = 10 * 1024 * 1024;
    let mut added_names: Vec<String> = Vec::new();
    for raw_path in source_paths.into_iter().take(remaining) {
        let src = PathBuf::from(raw_path.trim());
        if !src.is_file() {
            continue;
        }
        let ext = sanitize_image_ext(&src)?;
        let meta = tokio::fs::metadata(&src)
            .await
            .map_err(|e| format!("Không đọc được kích thước ảnh: {}", e))?;
        if meta.len() > MAX_AVATAR_BYTES {
            return Err("Ảnh đại diện kênh vượt quá giới hạn 10 MB.".to_string());
        }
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
    {
        core.channels_needing_cookies.lock().await.remove(&id);
        core.self_heal_engine_swapped_channels.lock().await.remove(&id);
        core.pending_post_finalize_status.lock().await.remove(&id);
    }
    let mut skip_poll = false;
    core.update_channel_state(&id, |ch| {
        ch.enabled = true;
        match ch.status {
            ChannelStatus::Recording | ChannelStatus::Finalizing | ChannelStatus::Checking => {
                skip_poll = true;
            }
            ChannelStatus::GraceWait => {
                // Keep GraceWait status & session intact; immediate poll retries reconnect.
                ch.status_detail = Some("Đang thử nối lại ngay...".to_string());
            }
            _ => {
                ch.status = ChannelStatus::Monitoring;
                ch.status_detail = Some("Đang kiểm tra ngay...".to_string());
                ch.live_detected_at = None;
            }
        }
    });
    core.emit_state(&app);
    core.sync_alert_window(&app);
    if !skip_poll {
        core.schedule_immediate_poll(&id).await;
    }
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
                // Preserve Private badge so refresh does not flash Private rooms to Monitoring.
                if ch.status != ChannelStatus::Private {
                    ch.status = ChannelStatus::Monitoring;
                }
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

    if !updated_channels.is_empty() {
        let _ = core.db.update_channels_batch(&updated_channels);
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
    core.inner().stop_channel_recording_internal(&app, &id).await
}

#[tauri::command]
pub async fn resume_channel_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    let cur_status = {
        let map = core.channels.read_unpoisoned();
        map.get(&id).map(|c| c.status)
    };
    if matches!(
        cur_status,
        Some(ChannelStatus::Recording) | Some(ChannelStatus::Finalizing)
    ) {
        return Ok(());
    }
    {
        let mut cf = core.consecutive_record_failures.lock().await;
        cf.remove(&id);
    }
    {
        core.channels_needing_cookies.lock().await.remove(&id);
        core.self_heal_engine_swapped_channels.lock().await.remove(&id);
        core.pending_post_finalize_status.lock().await.remove(&id);
    }
    if cur_status == Some(ChannelStatus::GraceWait) {
        core.schedule_immediate_poll(&id).await;
        return Ok(());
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
    core.approve_channel_recording_internal(&app, &id).await
}

#[tauri::command]
pub async fn decline_channel_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
) -> Result<(), String> {
    core.decline_channel_recording_internal(&app, &id).await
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
pub async fn update_channel_automation(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    title_include_keywords: Vec<String>,
    title_exclude_keywords: Vec<String>,
    auto_split_max_minutes_override: Option<u64>,
    auto_split_max_mb_override: Option<u64>,
) -> Result<Channel, String> {
    let inc = crate::filename_template::normalize_keywords(&title_include_keywords);
    let exc = crate::filename_template::normalize_keywords(&title_exclude_keywords);
    let min_ov = auto_split_max_minutes_override.filter(|&v| v > 0);
    let mb_ov = auto_split_max_mb_override.filter(|&v| v > 0);

    let exists = {
        let map = core.channels.read_unpoisoned();
        map.contains_key(&id)
    };
    if !exists {
        return Err("Không tìm thấy kênh.".to_string());
    }

    let was_filtered = {
        let map = core.channels.read_unpoisoned();
        map.get(&id)
            .map(|c| c.status == ChannelStatus::FilteredOut)
            .unwrap_or(false)
    };

    core.update_channel_state(&id, |ch| {
        ch.title_include_keywords = inc.clone();
        ch.title_exclude_keywords = exc.clone();
        ch.auto_split_max_minutes_override = min_ov;
        ch.auto_split_max_mb_override = mb_ov;
    });
    let updated = {
        let map = core.channels.read_unpoisoned();
        map.get(&id)
            .cloned()
            .ok_or_else(|| "Không tìm thấy kênh.".to_string())?
    };
    core.emit_state(&app);
    if was_filtered && updated.enabled {
        core.schedule_immediate_poll(&id).await;
    }
    Ok(updated)
}

#[tauri::command]
pub fn preview_filename_template(
    core: State<'_, Arc<AppCore>>,
    save_dir: Option<String>,
    preset: crate::models::FolderLayoutPreset,
    template: String,
) -> String {
    let dir = save_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| core.settings.read_unpoisoned().save_dir.clone());
    crate::filename_template::preview_filename(&dir, preset, &template)
}

#[tauri::command]
pub async fn set_recording_pinned(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    pinned: bool,
) -> Result<(), String> {
    core.db.set_recording_pinned(&id, pinned)?;
    core.emit_recordings(&app);
    Ok(())
}

#[tauri::command]
pub async fn delete_recording(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    id: String,
    delete_file: bool,
) -> Result<(), String> {
    let rec_opt = core.db.get_recording(&id)?;
    if let Some(ref rec) = rec_opt {
        let p = Path::new(&rec.file_path);
        let key = crate::library_sync::normalize_path_key(p);
        if core.active_write_paths.read_unpoisoned().contains(&key) {
            return Err("Video đang được ghi hoặc xử lý, không thể xóa lúc này.".to_string());
        }
        if let Some(lock_msg) = core
            .editor_export_queue
            .active_source_lock_for_path(p)
            .await
        {
            return Err(lock_msg);
        }
        if core
            .cloud_upload_queue
            .active_upload_path_keys()
            .await
            .contains(&key)
        {
            return Err("Video đang trong hàng đợi tải lên Google Drive. Hãy hủy upload trước khi xóa.".to_string());
        }
        if core
            .quick_merge_manager
            .active_source_recording_ids()
            .await
            .contains(&rec.id)
        {
            return Err("Video đang nằm trong hàng đợi ghép nhanh. Hãy hủy ghép trước khi xóa.".to_string());
        }
    }

    // Delete disk file FIRST when delete_file == true so a Windows sharing violation never
    // leaves an orphaned video on disk that gets re-imported as External without metadata.
    if delete_file {
        if let Some(ref rec) = rec_opt {
            let path = Path::new(&rec.file_path);
            let temp_roots = core.settings.read_unpoisoned().all_temp_roots();
            // Collect proxy paths BEFORE deleting the video (proxy key hashes file size + mtime).
            let proxy_candidates =
                crate::editor::collect_proxy_candidates_in_roots(&temp_roots, path).await;
            if path.is_file() {
                tokio::fs::remove_file(path)
                    .await
                    .map_err(|e| format!("Không thể xóa file video (đang được mở bởi ứng dụng khác?): {}", e))?;
            }
            crate::editor::remove_proxy_candidates(proxy_candidates).await;
            // Evict any registered editor_media tokens pointing to this deleted file
            let norm = crate::library_sync::normalize_path_key(path);
            core.editor_media
                .write_unpoisoned()
                .retain(|_, v| crate::library_sync::normalize_path_key(v) != norm);
        }
    }

    let _ = core.db.delete_recording(&id)?;
    remove_recording_thumbnail(&core, &id).await;
    if delete_file {
        core.invalidate_save_dir_bytes_cache().await;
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
    settings.min_recording_duration_secs = settings.min_recording_duration_secs.clamp(0, 3600);
    settings.scratch_dir = settings
        .scratch_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    settings.scratch_min_free_gb = settings.scratch_min_free_gb.clamp(5, 100);
    settings.proxy_max_cache_gb = settings.proxy_max_cache_gb.clamp(0, 200);
    settings.max_concurrent_finalizes = settings.max_concurrent_finalizes.clamp(1, 4);
    settings.internet_speed_mbps = settings.internet_speed_mbps.clamp(0, 100_000);
    settings.auto_prune_target_percent = settings.auto_prune_target_percent.clamp(50, 98);
    settings.cloud_sync.max_concurrent_uploads = settings.cloud_sync.max_concurrent_uploads.clamp(1, 5);
    settings.cloud_sync.local_drive_delete_delay_mins =
        settings.cloud_sync.local_drive_delete_delay_mins.clamp(0, 180);
    settings.max_concurrent_recordings = settings.max_concurrent_recordings.clamp(1, 120);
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
    if settings.save_dir.trim().is_empty() {
        return Err("Thư mục lưu video không được để trống.".to_string());
    }
    if settings.notifications.discord.enabled
        && !settings.notifications.discord.webhook_url.trim().is_empty()
    {
        crate::notifications::validate_discord_webhook_url(
            &settings.notifications.discord.webhook_url,
        )?;
    }
    if settings.notifications.custom_webhook.enabled
        && !settings.notifications.custom_webhook.url.trim().is_empty()
    {
        crate::notifications::validate_custom_webhook_url(
            &settings.notifications.custom_webhook.url,
        )?;
    }
    let check_cookie_arg = |val: Option<&str>, label: &str| -> Result<(), String> {
        if let Some(s) = val {
            if s.starts_with('-') || s.contains('\0') || s.contains('\r') || s.contains('\n') {
                return Err(format!("Giá trị {} chứa ký tự không hợp lệ.", label));
            }
        }
        Ok(())
    };
    settings.global_cookies_path = settings
        .global_cookies_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    settings.global_cookies_from_browser = settings
        .global_cookies_from_browser
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    check_cookie_arg(settings.global_cookies_path.as_deref(), "cookies_path")?;
    check_cookie_arg(
        settings.global_cookies_from_browser.as_deref(),
        "cookies_from_browser",
    )?;
    for cfg in settings.platforms.values_mut() {
        cfg.proxy_url = validate_proxy_url(cfg.proxy_url.as_deref())?;
        cfg.cookies_path = cfg
            .cookies_path
            .take()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        cfg.cookies_from_browser = cfg
            .cookies_from_browser
            .take()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        check_cookie_arg(cfg.cookies_path.as_deref(), "platform cookies_path")?;
        check_cookie_arg(
            cfg.cookies_from_browser.as_deref(),
            "platform cookies_from_browser",
        )?;
    }
    // Always preserve migration flag so omitted JSON fields cannot reset user impersonate choices.
    settings.adult_impersonate_migrated = true;
    settings.ensure_all_platforms();

    let (
        prev_autostart,
        prev_ghost_mode,
        prev_poll_interval,
        prev_max_conc,
        prev_record_mode,
        prev_auto_update_tools,
        network_or_tool_changed,
        notifications_changed,
        backend_auth_sessions,
        backend_last_tools_check,
        backend_pin_enabled,
        backend_pin_hash,
        backend_pin_salt,
        backend_impersonate_v2_migrated,
    ) = {
        let lock = core.settings.read_unpoisoned();
        let net_changed = lock.global_proxy_url != settings.global_proxy_url
            || lock.adult_proxy_url != settings.adult_proxy_url
            || lock.force_ipv4 != settings.force_ipv4
            || lock.use_system_proxy != settings.use_system_proxy
            || lock.ffmpeg_path_override != settings.ffmpeg_path_override
            || lock.ytdlp_path_override != settings.ytdlp_path_override
            || lock.streamlink_path_override != settings.streamlink_path_override
            || lock.auto_cookie_on_demand != settings.auto_cookie_on_demand
            || lock.global_cookies_path != settings.global_cookies_path
            || lock.global_cookies_from_browser != settings.global_cookies_from_browser
            || lock.platforms != settings.platforms;
        let notif_changed = lock.notifications.enabled != settings.notifications.enabled
            || lock.notifications.telegram.enabled != settings.notifications.telegram.enabled
            || lock.notifications.telegram.bot_token != settings.notifications.telegram.bot_token
            || lock.notifications.telegram.chat_id != settings.notifications.telegram.chat_id
            || lock.notifications.telegram.interactive_bot_enabled
                != settings.notifications.telegram.interactive_bot_enabled
            || lock.global_proxy_url != settings.global_proxy_url
            || lock.use_system_proxy != settings.use_system_proxy
            || lock.force_ipv4 != settings.force_ipv4;
        (
            lock.auto_start,
            lock.ghost_mode,
            lock.poll_interval_secs,
            lock.max_concurrent_recordings,
            lock.default_record_mode,
            lock.auto_update_tools,
            net_changed,
            notif_changed,
            lock.platform_auth_sessions.clone(),
            lock.last_tools_update_check_at.clone(),
            lock.app_pin_enabled,
            lock.app_pin_hash.clone(),
            lock.app_pin_salt.clone(),
            lock.platform_impersonate_v2_migrated,
        )
    };
    // Preserve backend-managed fields so stale frontend drafts cannot overwrite them.
    settings.platform_auth_sessions = backend_auth_sessions;
    settings.last_tools_update_check_at = backend_last_tools_check;
    settings.app_pin_enabled = backend_pin_enabled;
    settings.app_pin_hash = backend_pin_hash;
    settings.app_pin_salt = backend_pin_salt;
    settings.platform_impersonate_v2_migrated = backend_impersonate_v2_migrated;
    if settings.ghost_mode {
        settings.auto_start = true;
        settings.minimize_to_tray = true;
    }

    let (prev_save_dir, prev_scratch_dir, prev_boss_enabled, prev_boss_shortcut) = {
        let lock = core.settings.read_unpoisoned();
        (
            lock.save_dir.clone(),
            lock.scratch_dir.clone(),
            lock.boss_key_enabled,
            lock.boss_key_shortcut.clone(),
        )
    };
    let storage_dir_changed =
        prev_save_dir != settings.save_dir || prev_scratch_dir != settings.scratch_dir;
    let boss_key_changed =
        prev_boss_enabled != settings.boss_key_enabled || prev_boss_shortcut != settings.boss_key_shortcut;

    std::fs::create_dir_all(&settings.save_dir).map_err(|e| {
        format!(
            "Không thể tạo hoặc truy cập thư mục lưu video '{}': {}",
            settings.save_dir, e
        )
    })?;
    if let Some(ref scratch) = settings.scratch_dir {
        tokio::fs::create_dir_all(scratch).await.map_err(|e| {
            format!(
                "Không thể tạo hoặc truy cập thư mục tạm SSD '{}': {}",
                scratch, e
            )
        })?;
    }

    // Persist DB BEFORE mutating Windows Registry autostart so failures never drift Registry vs DB.
    let prev_settings_snapshot = core.settings.read_unpoisoned().clone();
    core.db.save_settings(&settings)?;
    if prev_autostart != settings.auto_start
        || (settings.auto_start && !is_windows_autostart_enabled())
    {
        if let Err(e) = set_windows_autostart(settings.auto_start) {
            let _ = core.db.save_settings(&prev_settings_snapshot);
            return Err(e);
        }
    }
    {
        let mut lock = core.settings.write_unpoisoned();
        *lock = settings.clone();
    }
    if boss_key_changed {
        let _ = crate::register_boss_key_shortcut(&app, &core);
    }
    if prev_settings_snapshot.save_dir != settings.save_dir {
        core.invalidate_save_dir_bytes_cache().await;
    }
    core.finalize_gate
        .set_limit(settings.max_concurrent_finalizes as usize);
    if notifications_changed {
        core.notif_wake_notify.notify_waiters();
    }
    if let Some(menu_state) = app.try_state::<crate::TrayAutostartMenuItem>() {
        let _ = menu_state.0.set_checked(settings.auto_start);
    }
    crate::sync_tray_ghost_appearance(&app, settings.ghost_mode);

    core.refresh_engine_status().await;
    if !prev_auto_update_tools && settings.auto_update_tools {
        core.tool_update_wake.notify_one();
    }
    core.recover_storage_full_channels(&app).await;
    // Only run expensive orphaned-session recovery and full library resync when storage paths change.
    if storage_dir_changed {
        let core_recovery = Arc::clone(core.inner());
        let app_recovery = app.clone();
        tauri::async_runtime::spawn(async move {
            core_recovery
                .recover_orphaned_sessions(Some(&app_recovery))
                .await;
        });
        let _ = core.sync_library_with_save_dir(Some(&app), true).await;
    }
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

    // Wake affected channels immediately when network/tool/poll/concurrency/record-mode settings change.
    let mut wake_ids: Vec<String> = Vec::new();
    if network_or_tool_changed || settings.poll_interval_secs < prev_poll_interval {
        let map = core.channels.read_unpoisoned();
        for ch in map.values() {
            if ch.enabled
                && matches!(
                    ch.status,
                    ChannelStatus::Error
                        | ChannelStatus::RateLimited
                        | ChannelStatus::LoginRequired
                        | ChannelStatus::GeoBlocked
                )
            {
                wake_ids.push(ch.id.clone());
            }
        }
    }
    if settings.max_concurrent_recordings > prev_max_conc {
        let map = core.channels.read_unpoisoned();
        for ch in map.values() {
            if ch.enabled
                && ch.status == ChannelStatus::Monitoring
                && ch
                    .status_detail
                    .as_deref()
                    .map(|d| d.contains("chờ slot"))
                    .unwrap_or(false)
            {
                wake_ids.push(ch.id.clone());
            }
        }
    }
    if !wake_ids.is_empty() {
        core.schedule_immediate_polls(&wake_ids).await;
    }

    if prev_record_mode != crate::models::RecordMode::Auto
        && settings.default_record_mode == crate::models::RecordMode::Auto
    {
        let auto_pending_ids: Vec<String> = {
            let map = core.channels.read_unpoisoned();
            map.values()
                .filter(|c| {
                    c.enabled
                        && c.status == ChannelStatus::PendingApproval
                        && c.record_mode_override.is_none()
                })
                .map(|c| c.id.clone())
                .collect()
        };
        if !auto_pending_ids.is_empty() {
            for cid in &auto_pending_ids {
                core.update_channel_state(cid, |c| {
                    c.status = ChannelStatus::Monitoring;
                    c.status_detail = Some("Chuyển sang tự động ghi hình...".to_string());
                });
            }
            core.schedule_immediate_polls(&auto_pending_ids).await;
            core.emit_state(&app);
            core.sync_alert_window(&app);
        }
    }

    Ok(settings.redacted_for_frontend())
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
    check_remote_updates: Option<bool>,
) -> Result<EngineStatus, String> {
    let status = core.refresh_engine_status().await;
    core.emit_state(&app);
    if check_remote_updates.unwrap_or(false) {
        let core_cloned = Arc::clone(core.inner());
        let app_cloned = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = core_cloned
                .run_tools_auto_update_cycle(&app_cloned, true, true)
                .await;
        });
    }
    Ok(status)
}

#[tauri::command]
pub async fn download_or_update_ytdlp_cmd(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<String, String> {
    let _guard = core.tool_update_lock.lock().await;
    let proxy = {
        let s = core.settings.read_unpoisoned();
        resolve_effective_proxy(&s, Platform::Generic)
    };
    let ver = match download_or_update_ytdlp(&core.app_data_dir, proxy.as_deref()).await {
        Ok(v) => {
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                LogCategory::System,
                "tools_manual_update",
                format!("Đã cài đặt / cập nhật thủ công yt-dlp ({})", v),
            ));
            v
        }
        Err(e) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    LogCategory::System,
                    "tools_manual_update",
                    format!("Cập nhật thủ công yt-dlp thất bại: {}", e),
                )
                .error_code("TOOL_UPDATE_YTDLP_FAIL")
                .details(e.clone()),
            );
            return Err(e);
        }
    };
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
    let _guard = core.tool_update_lock.lock().await;
    let proxy = {
        let s = core.settings.read_unpoisoned();
        resolve_effective_proxy(&s, Platform::Generic)
    };
    let ver = match download_or_update_ffmpeg(&core.app_data_dir, proxy.as_deref()).await {
        Ok(v) => {
            let short = crate::tools::parse_ffmpeg_short_version(&v).unwrap_or_else(|| v.clone());
            crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
                crate::activity_log::LogLevel::Info,
                LogCategory::System,
                "tools_manual_update",
                format!("Đã cài đặt / cập nhật thủ công FFmpeg ({})", short),
            ));
            v
        }
        Err(e) => {
            crate::activity_log::record(
                crate::activity_log::ActivityLogInput::new(
                    crate::activity_log::LogLevel::Warn,
                    LogCategory::System,
                    "tools_manual_update",
                    format!("Cập nhật thủ công FFmpeg thất bại: {}", e),
                )
                .error_code("TOOL_UPDATE_FFMPEG_FAIL")
                .details(e.clone()),
            );
            return Err(e);
        }
    };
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

fn register_media_token_in(
    media_map: &std::sync::RwLock<std::collections::HashMap<String, PathBuf>>,
    media_order: &std::sync::Mutex<std::collections::VecDeque<String>>,
    path: &Path,
    max_tokens: usize,
) -> String {
    let target_str = path.to_string_lossy().to_string();
    let mut map = media_map.write_unpoisoned();
    for (tok, existing) in map.iter() {
        if existing.to_string_lossy().eq_ignore_ascii_case(&target_str) {
            return tok.clone();
        }
    }
    let mut order = media_order.lock().unwrap_or_else(|e| e.into_inner());
    while map.len() >= max_tokens {
        if let Some(evict_key) = order.pop_front() {
            map.remove(&evict_key);
        } else {
            break;
        }
    }
    let token = Uuid::new_v4().to_string();
    map.insert(token.clone(), path.to_path_buf());
    order.push_back(token.clone());
    token
}

fn register_media_token(core: &AppCore, path: &Path) -> String {
    const MAX_EDITOR_MEDIA_TOKENS: usize = 512;
    register_media_token_in(
        &core.editor_media,
        &core.editor_media_order,
        path,
        MAX_EDITOR_MEDIA_TOKENS,
    )
}

#[tauri::command]
pub async fn set_app_locked(
    locked: bool,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<(), String> {
    let core = state.inner();
    core.app_locked
        .store(locked, std::sync::atomic::Ordering::Release);
    if locked {
        crate::hide_alert_window(&app);
    } else if !core
        .boss_key_hidden
        .load(std::sync::atomic::Ordering::Acquire)
    {
        core.sync_alert_window(&app);
    }
    Ok(())
}

#[tauri::command]
pub async fn set_active_editor_media_paths(
    paths: Vec<String>,
    state: State<'_, Arc<AppCore>>,
) -> Result<(), String> {
    let mut normalized = HashSet::new();
    for raw in paths {
        let t = raw.trim();
        if !t.is_empty() {
            let key = crate::library_sync::normalize_path_key(Path::new(t));
            if !key.is_empty() {
                normalized.insert(key);
            }
        }
    }
    let mut active = state.active_editor_paths.write_unpoisoned();
    *active = normalized;
    Ok(())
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
    if !crate::security::is_allowed_video_extension(&path) {
        return Err("Định dạng tệp video không được hỗ trợ.".to_string());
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
        display_width: probed.display_width,
        display_height: probed.display_height,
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
    app: AppHandle,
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
    if !crate::security::is_allowed_video_extension(&path) {
        return Err("Định dạng tệp video không được hỗ trợ.".to_string());
    }

    let settings = core.settings.read_unpoisoned().clone();
    let ffmpeg_path = resolve_ffmpeg_path(&settings, &core.app_data_dir)
        .ok_or_else(|| "Chưa tìm thấy FFmpeg trên hệ thống.".to_string())?;

    let (proxy_root, _, _) = resolve_editor_temp_subdir(
        settings.effective_scratch_dir(),
        &settings.save_dir,
        &[".tmp_editor", "proxies"],
        2 * 1024 * 1024 * 1024,
        "tạo proxy",
    )
    .await?;

    let is_recording_active = !core.sessions.lock().await.is_empty();
    let proxy_path = create_preview_proxy_file_with_options(
        &ffmpeg_path,
        &proxy_root,
        &path,
        settings.proxy_max_cache_gb,
        is_recording_active,
        Some(&app),
    )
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
pub async fn cancel_editor_preview_proxy(file_path: String) -> Result<(), String> {
    let trimmed = file_path.trim();
    if !trimmed.is_empty() {
        crate::editor::cancel_preview_proxy_for_file(Path::new(trimmed)).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn get_system_perf_metrics(
    core: State<'_, Arc<AppCore>>,
) -> Result<crate::models::SystemPerfMetrics, String> {
    let (save_dir, scratch_dir, internet_speed_mbps) = {
        let s = core.settings.read_unpoisoned();
        let scratch = if s.has_distinct_scratch_dir() {
            Some(s.effective_scratch_dir().to_string())
        } else {
            None
        };
        (s.save_dir.clone(), scratch, s.internet_speed_mbps)
    };
    let sampler = Arc::clone(&core.system_perf_sampler);
    tokio::task::spawn_blocking(move || {
        let mut guard = sampler
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.sample_with_context(&save_dir, scratch_dir.as_deref(), internet_speed_mbps)
    })
    .await
    .map_err(|e| format!("Lỗi đọc hiệu năng hệ thống: {}", e))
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
    if !crate::security::is_allowed_video_extension(&path) {
        return Err("Định dạng tệp video không được hỗ trợ.".to_string());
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

    let _analysis_permit = core
        .editor_analysis_semaphore
        .acquire()
        .await
        .map_err(|_| "Hệ thống phân tích đang bận.".to_string())?;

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
    app: &AppHandle,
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
        is_pinned: false,
        stream_title: None,
        peak_viewers: None,
        cloud_synced_at: None,
        cloud_remote_path: None,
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
            crate::cloud_sync::maybe_trigger_post_recording_pipeline(
                Arc::clone(core),
                app.clone(),
                entry.clone(),
            );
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

    let active_upload_keys = core.cloud_upload_queue.active_upload_path_keys().await;
    for item in deletes {
        let out_check = Path::new(&item.output_path);
        if !out_check.is_file() {
            continue;
        }
        let mut matched_tracked_path: Option<String> = None;
        if let Some(ref rid) = item.recording_id {
            if let Ok(Some(rec)) = core.db.get_recording(rid) {
                if rec.is_pinned {
                    crate::logger::info(&format!(
                        "Skipped deferred source delete for pinned recording '{}'",
                        rec.file_name
                    ));
                    continue;
                }
                matched_tracked_path = Some(rec.file_path);
            }
        }
        let p_norm = crate::library_sync::normalize_path_key(Path::new(&item.file_path));
        let out_norm = crate::library_sync::normalize_path_key(out_check);
        if p_norm.is_empty() || p_norm == out_norm || !seen_paths.insert(p_norm.clone()) {
            continue;
        }
        if active_upload_keys.contains(&p_norm)
            || core.active_write_paths.read_unpoisoned().contains(&p_norm)
        {
            crate::logger::info(&format!(
                "Skipped deferred source delete for uploading/active file '{}'",
                item.file_path
            ));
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

        let temp_roots = core.settings.read_unpoisoned().all_temp_roots();
        remove_proxy_for_source_in_roots(&temp_roots, p).await;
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
            core.editor_media
                .write_unpoisoned()
                .retain(|_, v| crate::library_sync::normalize_path_key(v) != p_norm);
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
                        match run_editor_export_with_temp_root(
                            &ffmpeg_path,
                            &settings.save_dir,
                            settings.effective_scratch_dir(),
                            &request,
                            Some(&app),
                            Some(&mut cancel_rx),
                            Some(&core.active_write_paths),
                            Some(&job_id),
                            Some(&core.editor_export_queue),
                        )
                        .await
                        {
                            Ok(mut res) => {
                                if request.add_to_library {
                                    insert_exported_recording_entry(
                                        &core,
                                        &app,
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

    let mut result = run_editor_export_with_temp_root(
        &ffmpeg_path,
        &settings.save_dir,
        settings.effective_scratch_dir(),
        &request,
        Some(&app),
        None,
        Some(&core.active_write_paths),
        None,
        None,
    )
    .await?;

    if request.add_to_library {
        insert_exported_recording_entry(&core, &app, &ffmpeg_path, &request, &mut result);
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
pub async fn preview_auto_prune(
    core: State<'_, Arc<AppCore>>,
) -> Result<crate::models::AutoPrunePreviewReport, String> {
    Ok(core.preview_auto_prune().await)
}

#[tauri::command]
pub async fn run_auto_prune_now(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
) -> Result<crate::models::AutoPruneResult, String> {
    core.run_auto_prune(Some(&app), true, true).await
}

#[tauri::command]
pub async fn test_notification_channel(
    core: State<'_, Arc<AppCore>>,
    target: String,
    override_config: Option<crate::models::NotificationSettings>,
) -> Result<String, String> {
    let settings = core.settings.read_unpoisoned().clone();
    let cfg = override_config.unwrap_or(settings.notifications);
    let proxy = settings
        .global_proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if settings.use_system_proxy {
                crate::tools::detect_system_proxy()
            } else {
                None
            }
        });
    crate::notifications::send_test_notification(
        &cfg,
        settings.alert_mask_details,
        proxy.as_deref(),
        settings.use_system_proxy,
        settings.force_ipv4,
        &target,
    )
    .await
}

fn has_allowed_extension(path: &Path, allowed: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| allowed.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

#[tauri::command]
pub async fn open_path_in_folder(
    core: State<'_, Arc<AppCore>>,
    file_path: String,
) -> Result<(), String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Đường dẫn không hợp lệ.".to_string());
    }
    let target = PathBuf::from(trimmed);
    let settings = core.settings.read_unpoisoned().clone();
    let in_save = !settings.save_dir.trim().is_empty()
        && crate::security::is_path_within_dir(&target, Path::new(&settings.save_dir));
    let in_app_data = crate::security::is_path_within_dir(&target, &core.app_data_dir);
    let in_cloud_local = settings
        .cloud_sync
        .local_drive_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|d| crate::security::is_path_within_dir(&target, Path::new(d)))
        .unwrap_or(false);
    let known_recording = core
        .db
        .exists_recording_with_path(&target.to_string_lossy())
        .unwrap_or(false);
    let known_export = if !(in_save || in_app_data || in_cloud_local || known_recording) {
        let target_key = crate::library_sync::normalize_path_key(&target);
        let export_jobs = core.editor_export_queue.list_jobs().await;
        export_jobs.iter().any(|j| {
            j.result
                .as_ref()
                .map(|r| crate::library_sync::normalize_path_key(Path::new(&r.output_path)) == target_key)
                .unwrap_or(false)
        }) || core.vod_download_queue.list().await.iter().any(|j| {
            j.output_path
                .as_deref()
                .map(|p| crate::library_sync::normalize_path_key(Path::new(p)) == target_key)
                .unwrap_or(false)
        })
    } else {
        false
    };
    if !(in_save || in_app_data || in_cloud_local || known_recording || known_export) {
        return Err("Chỉ cho phép mở tệp nằm trong thư mục lưu, thư mục dữ liệu hoặc bản xuất đã tạo.".to_string());
    }
    open_in_file_explorer(trimmed)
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
    if !has_allowed_extension(Path::new(trimmed), &["json", "txt"]) {
        return Err("Chỉ hỗ trợ xuất danh sách kênh ra tệp .json hoặc .txt.".to_string());
    }
    if crate::security::is_path_within_dir(Path::new(trimmed), &core.app_data_dir) {
        return Err("Không cho phép ghi đè tệp bên trong thư mục dữ liệu ứng dụng.".to_string());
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
        if crate::security::is_path_within_dir(&path, &core.app_data_dir) {
            return Err("Không cho phép đọc tệp từ bên trong thư mục dữ liệu ứng dụng.".to_string());
        }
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
        if source.len() as u64 > MAX_IMPORT_FILE_BYTES {
            return Err("Dữ liệu dán vượt quá giới hạn tối đa 20 MB.".to_string());
        }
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
            let norm_inc = crate::filename_template::normalize_keywords(&item.title_include_keywords);
            let norm_exc = crate::filename_template::normalize_keywords(&item.title_exclude_keywords);
            let mut should_stop_active = false;
            let mut should_wake_enabled = false;
            core.update_channel_state(&existing_id, |ch| {
                let was_enabled = ch.enabled;
                if !display_name.is_empty() {
                    ch.display_name = display_name.clone();
                }
                ch.enabled = item.enabled;
                ch.resolution_override = item.resolution_override;
                ch.engine_override = item.engine_override;
                ch.record_mode_override = item.record_mode_override;
                ch.screenshot_enabled_override = item.screenshot_enabled_override;
                ch.screenshot_interval_override = item.screenshot_interval_override;
                if let Some(starred) = item.is_starred {
                    ch.is_starred = starred;
                }
                ch.title_include_keywords = norm_inc.clone();
                ch.title_exclude_keywords = norm_exc.clone();
                ch.auto_split_max_minutes_override = item
                    .auto_split_max_minutes_override
                    .filter(|&v| v > 0);
                ch.auto_split_max_mb_override =
                    item.auto_split_max_mb_override.filter(|&v| v > 0);
                if !saved_avatars.is_empty() && ch.avatar_images.is_empty() {
                    ch.avatar_images = saved_avatars.clone();
                }
                if was_enabled && !ch.enabled {
                    should_stop_active = true;
                } else if !was_enabled && ch.enabled && ch.status == ChannelStatus::Idle {
                    ch.status = ChannelStatus::Monitoring;
                    ch.status_detail = Some("Sẵn sàng kiểm tra".to_string());
                    should_wake_enabled = true;
                }
            });
            if should_stop_active {
                {
                    let mut pa = core.pending_approvals.lock().await;
                    pa.remove(&existing_id);
                }
                {
                    let mut ds = core.declined_offline_streak.lock().await;
                    ds.remove(&existing_id);
                }
                {
                    let mut lock = core.sessions.lock().await;
                    if let Some(sess) = lock.get_mut(&existing_id) {
                        sess.stop_requested_by_user = true;
                    }
                }
                core.enqueue_finalize_session(
                    Some(app.clone()),
                    &existing_id,
                    ChannelStatus::Idle,
                    Some("Đã tắt theo dõi".to_string()),
                )
                .await;
                core.sync_alert_window(&app);
            } else if should_wake_enabled {
                enabled_added_ids.push(existing_id.clone());
            }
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
            is_starred: item.is_starred.unwrap_or(false),
            last_live_at: None,
            finalize_progress: None,
            live_title: None,
            live_viewer_count: None,
            live_category: None,
            title_include_keywords: crate::filename_template::normalize_keywords(&item.title_include_keywords),
            title_exclude_keywords: crate::filename_template::normalize_keywords(&item.title_exclude_keywords),
            auto_split_max_minutes_override: item
                .auto_split_max_minutes_override
                .filter(|&v| v > 0),
            auto_split_max_mb_override: item.auto_split_max_mb_override.filter(|&v| v > 0),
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
    let active_cloud_uploads = core.cloud_upload_queue.has_active_work().await;
    let active_vod_downloads =
        core.vod_download_queue.has_active_work().await
            || core.quick_merge_manager.has_active_work().await;
    Ok(ActiveWorkStatus {
        active_recordings,
        active_editor_export,
        active_cloud_uploads,
        active_vod_downloads,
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
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        core.shutdown_everything(),
    )
    .await;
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
    if !has_allowed_extension(Path::new(trimmed_path), &["md", "json", "txt"]) {
        return Err("Chỉ hỗ trợ xuất nhật ký ra tệp .md, .json hoặc .txt.".to_string());
    }
    if crate::security::is_path_within_dir(Path::new(trimmed_path), &core.app_data_dir) {
        return Err("Không cho phép ghi đè tệp bên trong thư mục dữ liệu ứng dụng.".to_string());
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
pub fn export_notes_to_file(
    core: State<'_, Arc<AppCore>>,
    file_path: String,
    content: String,
) -> Result<(), String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("Đường dẫn file xuất ghi chú không hợp lệ.".to_string());
    }
    if !has_allowed_extension(Path::new(trimmed), &["md", "txt", "json"]) {
        return Err("Chỉ hỗ trợ xuất ghi chú ra tệp .md, .txt hoặc .json.".to_string());
    }
    if crate::security::is_path_within_dir(Path::new(trimmed), &core.app_data_dir) {
        return Err("Không cho phép ghi đè tệp bên trong thư mục dữ liệu ứng dụng.".to_string());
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

    let mut deleted_ids = Vec::new();
    let mut img_dirs_to_remove = Vec::new();
    let mut deleted_count = 0usize;
    let mut errors = Vec::new();

    for id in &target_ids {
        let img_dir = match safe_join_under(&core.app_data_dir.join("channel_images"), id) {
            Ok(p) => p,
            Err(err) => {
                errors.push(format!("{}: {}", id, err));
                continue;
            }
        };

        let existed = core.channels.read_unpoisoned().contains_key(id);
        if !existed {
            continue;
        }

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
        {
            core.channels_needing_cookies.lock().await.remove(id);
            core.self_heal_engine_swapped_channels.lock().await.remove(id);
            core.pending_post_finalize_status.lock().await.remove(id);
        }
        core.enqueue_finalize_session(Some(app.clone()), id, ChannelStatus::Idle, None)
            .await;

        {
            let mut map = core.channels.write_unpoisoned();
            map.remove(id);
        }
        deleted_ids.push(id.clone());
        img_dirs_to_remove.push(img_dir);
        deleted_count += 1;
        let mut np = core.next_poll_at.lock().await;
        np.remove(id);
    }

    if !deleted_ids.is_empty() {
        if let Err(err) = core.db.delete_channels_batch(&deleted_ids) {
            errors.push(err);
            deleted_count = 0;
        }
        for dir in img_dirs_to_remove {
            if dir.is_dir() {
                let _ = tokio::fs::remove_dir_all(&dir).await;
            }
        }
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

    let temp_roots = core.settings.read_unpoisoned().all_temp_roots();
    let active_upload_keys = core.cloud_upload_queue.active_upload_path_keys().await;
    let merge_ids = core.quick_merge_manager.active_source_recording_ids().await;
    let mut deleted_ids: Vec<String> = Vec::new();
    let mut deleted_count = 0usize;
    let mut freed_bytes = 0u64;
    let mut errors = Vec::new();

    for id in &target_ids {
        let Some(rec) = core.db.get_recording(id).ok().flatten() else {
            continue;
        };
        let path = Path::new(&rec.file_path);
        let key = crate::library_sync::normalize_path_key(path);
        if core.active_write_paths.read_unpoisoned().contains(&key) {
            errors.push(format!("{}: Video đang được ghi hoặc xử lý", rec.file_name));
            continue;
        }
        if let Some(lock_msg) = core
            .editor_export_queue
            .active_source_lock_for_path(path)
            .await
        {
            errors.push(format!("{}: {}", rec.file_name, lock_msg));
            continue;
        }
        if active_upload_keys.contains(&key) {
            errors.push(format!(
                "{}: Video đang trong hàng đợi tải lên Google Drive",
                rec.file_name
            ));
            continue;
        }
        if merge_ids.contains(&rec.id) {
            errors.push(format!(
                "{}: Video đang nằm trong hàng đợi ghép nhanh",
                rec.file_name
            ));
            continue;
        }
        if delete_files {
            let proxy_candidates =
                crate::editor::collect_proxy_candidates_in_roots(&temp_roots, path).await;
            if path.is_file() {
                let size = tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0);
                match tokio::fs::remove_file(path).await {
                    Ok(()) => {
                        freed_bytes = freed_bytes.saturating_add(size);
                        crate::editor::remove_proxy_candidates(proxy_candidates).await;
                        core.editor_media
                            .write_unpoisoned()
                            .retain(|_, v| crate::library_sync::normalize_path_key(v) != key);
                    }
                    Err(err) => {
                        errors.push(format!("{}: {}", rec.file_name, err));
                        continue;
                    }
                }
            }
        }
        deleted_ids.push(id.clone());
        deleted_count += 1;
    }

    if !deleted_ids.is_empty() {
        if let Err(err) = core.db.delete_recordings_batch(&deleted_ids) {
            errors.push(format!("Lỗi xóa dữ liệu thư viện: {}", err));
            deleted_count = 0;
        } else {
            for id in &deleted_ids {
                remove_recording_thumbnail(&core, id).await;
            }
        }
    }

    if deleted_count > 0 {
        if delete_files {
            core.invalidate_save_dir_bytes_cache().await;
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
    let active_cloud_uploads = core.cloud_upload_queue.has_active_work().await;
    let active_vod_downloads =
        core.vod_download_queue.has_active_work().await
            || core.quick_merge_manager.has_active_work().await;
    crate::uninstaller::UninstallActiveBlocker {
        active_recordings,
        finalizing_sessions,
        starting_recordings,
        active_editor_export,
        active_analysis,
        active_cloud_uploads,
        active_vod_downloads,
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
    let (save_dir, extra_temp_roots) = {
        let s = core.settings.read_unpoisoned();
        (s.save_dir.clone(), s.all_temp_roots())
    };
    let channel_count = core.channels.read_unpoisoned().len();
    let app_data_dir = core.app_data_dir.clone();
    let default_video_dir = app.path().video_dir().ok().map(|p| p.join("StreamVault"));
    let current_exe_path = std::env::current_exe()
        .map_err(|e| format!("Không xác định được đường dẫn file thực thi: {}", e))?;

    tokio::task::spawn_blocking(move || {
        crate::uninstaller::build_uninstall_preview_with_extra_roots(
            &app_data_dir,
            &save_dir,
            &extra_temp_roots,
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

    // Freeze monitoring BEFORE checking blockers so no new job can slip in during TOCTOU window.
    let prev_shutting_down = core
        .is_shutting_down
        .swap(true, std::sync::atomic::Ordering::SeqCst);
    let prev_paused = {
        let mut settings = core.settings.write_unpoisoned();
        let prev = settings.global_monitoring_paused;
        settings.global_monitoring_paused = true;
        prev
    };

    let (report, script_cfg) = match compute_uninstall_bundle(&app, core.inner()).await {
        Ok(b) => b,
        Err(e) => {
            core.is_shutting_down
                .store(prev_shutting_down, std::sync::atomic::Ordering::SeqCst);
            core.settings.write_unpoisoned().global_monitoring_paused = prev_paused;
            return Err(e);
        }
    };
    if !report.can_proceed {
        core.is_shutting_down
            .store(prev_shutting_down, std::sync::atomic::Ordering::SeqCst);
        core.settings.write_unpoisoned().global_monitoring_paused = prev_paused;
        return Err(report.blocker_message.unwrap_or_else(|| {
            "Vui lòng dừng toàn bộ phiên ghi hình và tác vụ xuất video trước khi xóa StreamVault."
                .to_string()
        }));
    }

    let prev_autostart = crate::tools::is_windows_autostart_enabled();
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

    if let Err(e) = crate::uninstaller::spawn_detached_cleanup_script(&script_cfg) {
        core.is_shutting_down
            .store(prev_shutting_down, std::sync::atomic::Ordering::SeqCst);
        core.settings.write_unpoisoned().global_monitoring_paused = prev_paused;
        if prev_autostart {
            let _ = crate::tools::set_windows_autostart(true);
        }
        return Err(e);
    }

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

#[cfg(target_os = "windows")]
mod win_backdrop {
    use std::ffi::c_void;

    #[repr(C)]
    struct Margins {
        cx_left_width: i32,
        cx_right_width: i32,
        cy_top_height: i32,
        cy_bottom_height: i32,
    }

    #[repr(C)]
    struct DwmBlurBehind {
        dw_flags: u32,
        f_enable: i32,
        h_rgn_blur: *mut c_void,
        f_transition_on_maximized: i32,
    }

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut c_void,
        cb_data: usize,
    }

    const DWM_BB_ENABLE: u32 = 1;
    const DWM_BB_BLURREGION: u32 = 2;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWCP_ROUND: u32 = 2;
    const DWMSBT_NONE: u32 = 1;

    const ACCENT_DISABLED: u32 = 0;
    const WCA_ACCENT_POLICY: u32 = 0x13;

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> *mut c_void;
        fn DeleteObject(ho: *mut c_void) -> i32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmEnableBlurBehindWindow(hwnd: *mut c_void, p_blur_behind: *const DwmBlurBehind) -> i32;
        fn DwmExtendFrameIntoClientArea(hwnd: *mut c_void, p_mar_inset: *const Margins) -> i32;
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            dw_attribute: u32,
            pv_attribute: *const c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowPos(
            hwnd: *mut c_void,
            hwnd_insert_after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleA(lp_module_name: *const std::ffi::c_char) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const std::ffi::c_char) -> *mut c_void;
    }

    unsafe fn set_swca_accent(hwnd: *mut c_void, accent_state: u32, rgba: (u8, u8, u8, u8)) {
        type SetWindowCompositionAttributeFn =
            unsafe extern "system" fn(*mut c_void, *mut WindowCompositionAttribData) -> i32;

        let module = GetModuleHandleA(c"user32.dll".as_ptr());
        if module.is_null() {
            return;
        }
        let proc = GetProcAddress(module, c"SetWindowCompositionAttribute".as_ptr());
        if proc.is_null() {
            return;
        }
        let func: SetWindowCompositionAttributeFn = std::mem::transmute(proc);

        let mut policy = AccentPolicy {
            accent_state,
            accent_flags: 0,
            gradient_color: (rgba.0 as u32)
                | ((rgba.1 as u32) << 8)
                | ((rgba.2 as u32) << 16)
                | ((rgba.3 as u32) << 24),
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: WCA_ACCENT_POLICY,
            pv_data: (&mut policy as *mut AccentPolicy).cast(),
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        let _ = func(hwnd, &mut data);
    }

    pub unsafe fn apply(hwnd: *mut c_void, enabled: bool, is_dark: bool, _opacity: u8) {
        let dark_val: u32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );

        // Always keep DWMSBT_NONE & ACCENT_DISABLED so Windows 11 Build 26300 never
        // paints its opaque #545454/#D8D8D8 fallback fill over our translucent window.
        let none_backdrop = DWMSBT_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&none_backdrop as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        set_swca_accent(hwnd, ACCENT_DISABLED, (0, 0, 0, 0));

        if enabled {
            // Restore/ensure tao's empty-region DwmEnableBlurBehindWindow for native per-pixel alpha.
            let rgn = CreateRectRgn(0, 0, -1, -1);
            let bb = DwmBlurBehind {
                dw_flags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                f_enable: 1,
                h_rgn_blur: rgn,
                f_transition_on_maximized: 0,
            };
            let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
            if !rgn.is_null() {
                let _ = DeleteObject(rgn);
            }
        }

        let shadow_margins = Margins {
            cx_left_width: 1,
            cx_right_width: 1,
            cy_top_height: 1,
            cy_bottom_height: 1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &shadow_margins);

        let _ = SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

#[tauri::command]
pub fn set_window_backdrop_effect(
    app: AppHandle,
    enabled: bool,
    is_dark: bool,
    opacity: Option<u8>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if let Some(win) = app.get_webview_window("main") {
            let pct = opacity.unwrap_or(82).clamp(50, 96);
            let win_clone = win.clone();
            win.run_on_main_thread(move || {
                let _ = win_clone.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));
                if let Ok(hwnd) = win_clone.hwnd() {
                    unsafe {
                        win_backdrop::apply(hwnd.0, enabled, is_dark, pct);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, enabled, is_dark, opacity);
    }
    Ok(())
}

#[tauri::command]
pub async fn open_platform_login_window(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    platform: Platform,
) -> Result<OpenLoginWindowResult, String> {
    let login_url_str = crate::auth_sessions::platform_login_url(platform).ok_or_else(|| {
        "Nền tảng này không hỗ trợ cửa sổ đăng nhập trực tiếp trong ứng dụng.".to_string()
    })?;
    let parsed_url = tauri::Url::parse(login_url_str)
        .map_err(|e| format!("URL đăng nhập không hợp lệ: {}", e))?;
    let label = crate::auth_sessions::login_window_label(platform);
    let caveat = crate::auth_sessions::platform_webview_caveat(platform).map(|s| s.to_string());

    let settings = core.settings.read_unpoisoned().clone();
    let effective_proxy = resolve_effective_proxy(&settings, platform);
    let normalized_proxy =
        crate::auth_sessions::normalize_webview_proxy_url(effective_proxy.as_deref());
    let proxy_applied = normalized_proxy.is_some();

    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(OpenLoginWindowResult {
            platform,
            login_url: login_url_str.to_string(),
            proxy_applied,
            caveat,
        });
    }

    let data_dir = crate::auth_sessions::auth_webview_data_dir(&core.app_data_dir, platform);
    tokio::fs::create_dir_all(&data_dir)
        .await
        .map_err(|e| format!("Không tạo được thư mục dữ liệu đăng nhập: {}", e))?;

    let plat_label = crate::auth_sessions::platform_display_label(platform);
    let mut builder = tauri::WebviewWindowBuilder::new(
        &app,
        &label,
        tauri::WebviewUrl::External(parsed_url),
    )
    .title(format!("Đăng nhập {} — StreamVault", plat_label))
    .inner_size(540.0, 720.0)
    .center()
    .resizable(true)
    .data_directory(data_dir);

    if let Some(proxy_url) = normalized_proxy {
        builder = builder.proxy_url(proxy_url);
    }

    let app_handle_for_event = app.clone();
    let app_data_for_event = core.app_data_dir.clone();
    let window = builder
        .build()
        .map_err(|e| format!("Không mở được cửa sổ đăng nhập WebView2: {}", e))?;

    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let _ = app_handle_for_event.emit(
                "platform-login-closed",
                serde_json::json!({ "platform": platform }),
            );
            let data_dir_clone = app_data_for_event.clone();
            tauri::async_runtime::spawn(async move {
                crate::auth_sessions::cleanup_webview_heavy_caches_after_close(
                    data_dir_clone,
                    platform,
                )
                .await;
            });
        }
    });

    let _ = window.set_focus();

    Ok(OpenLoginWindowResult {
        platform,
        login_url: login_url_str.to_string(),
        proxy_applied,
        caveat,
    })
}

#[tauri::command]
pub async fn complete_platform_login(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    platform: Platform,
    trigger_channel_id: Option<String>,
) -> Result<PlatformAuthSession, String> {
    let label = crate::auth_sessions::login_window_label(platform);
    let win = app.get_webview_window(&label).ok_or_else(|| {
        "Cửa sổ đăng nhập hiện chưa mở. Vui lòng mở lại cửa sổ đăng nhập rồi thử lại.".to_string()
    })?;

    // Extract cookies off the synchronous main thread to avoid Windows WebView2 deadlock (wry#583).
    let win_for_cookies = win.clone();
    let raw_cookies = tokio::task::spawn_blocking(move || win_for_cookies.cookies())
        .await
        .map_err(|e| format!("Lỗi tác vụ đọc cookie: {}", e))?
        .map_err(|e| format!("Không đọc được cookie từ cửa sổ đăng nhập: {}", e))?;

    let exportable = crate::auth_sessions::filter_cookies_for_platform(
        crate::auth_sessions::from_tauri_cookies(&raw_cookies),
        platform,
    );
    let (_cookie_path, cookie_count) = crate::auth_sessions::write_netscape_cookie_file(
        &core.app_data_dir,
        platform,
        &exportable,
    )?;

    let _ = win.destroy();
    let app_data_cleanup = core.app_data_dir.clone();
    tauri::async_runtime::spawn(async move {
        crate::auth_sessions::cleanup_webview_heavy_caches_after_close(app_data_cleanup, platform)
            .await;
    });

    let session = PlatformAuthSession {
        status: AuthSessionStatus::Active,
        cookie_count,
        updated_at: Utc::now().to_rfc3339(),
        consecutive_auth_failures: 0,
        last_error: None,
    };

    let updated_settings = {
        let mut lock = core.settings.write_unpoisoned();
        lock.platform_auth_sessions.insert(platform, session.clone());
        lock.clone()
    };
    core.db.save_settings(&updated_settings)?;

    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::System,
        "auth_login_saved",
        format!(
            "Đã lưu phiên đăng nhập {} ({} cookie)",
            crate::auth_sessions::platform_display_label(platform),
            cookie_count
        ),
    ));

    // Automatically re-poll channels of this platform waiting for login (plus optional trigger channel)
    let trigger_id_clean = trigger_channel_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let affected_ids: Vec<String> = {
        let map = core.channels.read_unpoisoned();
        map.values()
            .filter(|ch| {
                ch.enabled
                    && ch.platform == platform
                    && (ch.status == ChannelStatus::LoginRequired
                        || trigger_id_clean == Some(ch.id.as_str()))
            })
            .map(|ch| ch.id.clone())
            .collect()
    };

    if !affected_ids.is_empty() {
        {
            let mut cache = core.channels_needing_cookies.lock().await;
            for cid in &affected_ids {
                cache.insert(cid.clone());
            }
        }
        for cid in &affected_ids {
            core.update_channel_state(cid, |ch| {
                if !matches!(
                    ch.status,
                    ChannelStatus::Recording | ChannelStatus::Finalizing | ChannelStatus::GraceWait
                ) {
                    ch.status = ChannelStatus::Monitoring;
                    ch.status_detail =
                        Some("Đã lưu phiên đăng nhập, đang kiểm tra lại...".to_string());
                }
            });
        }
        core.emit_state(&app);
        core.schedule_immediate_polls(&affected_ids).await;
    } else {
        core.emit_state(&app);
    }

    Ok(session)
}

#[tauri::command]
pub async fn cancel_platform_login(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    platform: Platform,
) -> Result<(), String> {
    let label = crate::auth_sessions::login_window_label(platform);
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.destroy();
        let app_data_cleanup = core.app_data_dir.clone();
        tauri::async_runtime::spawn(async move {
            crate::auth_sessions::cleanup_webview_heavy_caches_after_close(
                app_data_cleanup,
                platform,
            )
            .await;
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn logout_platform_auth(
    app: AppHandle,
    core: State<'_, Arc<AppCore>>,
    platform: Platform,
) -> Result<AppSettings, String> {
    let label = crate::auth_sessions::login_window_label(platform);
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.destroy();
    }

    let updated_settings = {
        let mut lock = core.settings.write_unpoisoned();
        lock.platform_auth_sessions.remove(&platform);
        lock.clone()
    };
    core.db.save_settings(&updated_settings)?;

    let platform_ch_ids: Vec<String> = {
        let map = core.channels.read_unpoisoned();
        map.values()
            .filter(|ch| ch.platform == platform)
            .map(|ch| ch.id.clone())
            .collect()
    };
    if !platform_ch_ids.is_empty() {
        let mut cache = core.channels_needing_cookies.lock().await;
        for cid in platform_ch_ids {
            cache.remove(&cid);
        }
    }

    crate::auth_sessions::purge_platform_auth_storage(core.app_data_dir.clone(), platform).await;

    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::System,
        "auth_logout",
        format!(
            "Đã đăng xuất và xóa cookie phiên {}",
            crate::auth_sessions::platform_display_label(platform)
        ),
    ));

    core.emit_state(&app);
    Ok(updated_settings.redacted_for_frontend())
}

#[tauri::command]
pub async fn run_system_health_check_cmd(
    check_network: Option<bool>,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::SystemHealthReport, String> {
    let core = state.inner().clone();
    Ok(core
        .run_system_health_check(check_network.unwrap_or(true))
        .await)
}

#[tauri::command]
pub async fn recover_orphaned_sessions_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<usize, String> {
    let core = state.inner().clone();
    let count = core.recover_orphaned_sessions(Some(&app)).await;
    core.emit_state(&app);
    core.emit_recordings(&app);
    Ok(count)
}

#[tauri::command]
pub async fn set_auto_self_heal_cmd(
    enabled: bool,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<AppSettings, String> {
    let core = state.inner().clone();
    let updated = {
        let mut lock = core.settings.write_unpoisoned();
        lock.auto_self_heal_enabled = enabled;
        lock.clone()
    };
    core.db.save_settings(&updated)?;
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::System,
        "self_heal",
        if enabled {
            "Đã bật chế độ Tự sửa ngầm an toàn (Self-Healing)"
        } else {
            "Đã tắt chế độ Tự sửa ngầm an toàn (Self-Healing)"
        },
    ));
    core.emit_state(&app);
    Ok(updated.redacted_for_frontend())
}

// ---------- Phase 1: Cloud Sync (Google Drive / Rclone / Local Drive Folder) ----------

#[tauri::command]
pub async fn get_rclone_status_cmd(
    remote_name: Option<String>,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::RcloneAuthStatus, String> {
    let core = state.inner().clone();
    let name = remote_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| core.settings.read_unpoisoned().cloud_sync.remote_name.clone());
    Ok(crate::cloud_sync::check_rclone_auth_status(&core.app_data_dir, &name).await)
}

#[tauri::command]
pub async fn download_rclone_cmd(
    state: State<'_, Arc<AppCore>>,
) -> Result<String, String> {
    let core = state.inner().clone();
    let proxy = {
        let s = core.settings.read_unpoisoned();
        resolve_effective_proxy(&s, Platform::Generic)
    };
    crate::cloud_sync::download_or_update_rclone(&core.app_data_dir, proxy.as_deref()).await
}

#[tauri::command]
pub async fn connect_gdrive_rclone_cmd(
    remote_name: Option<String>,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::RcloneAuthStatus, String> {
    let core = state.inner().clone();
    let name = remote_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| core.settings.read_unpoisoned().cloud_sync.remote_name.clone());
    crate::cloud_sync::connect_google_drive_rclone(&core.app_data_dir, &name).await
}

#[tauri::command]
pub async fn disconnect_gdrive_rclone_cmd(
    remote_name: Option<String>,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::RcloneAuthStatus, String> {
    let core = state.inner().clone();
    let name = remote_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| core.settings.read_unpoisoned().cloud_sync.remote_name.clone());
    crate::cloud_sync::disconnect_google_drive_rclone(&core.app_data_dir, &name).await
}

#[tauri::command]
pub async fn enqueue_cloud_upload_cmd(
    recording_id: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::CloudUploadJob, String> {
    let core = state.inner().clone();
    let rec = core
        .db
        .get_recording(&recording_id)?
        .ok_or_else(|| "Không tìm thấy video trong thư viện.".to_string())?;
    core.cloud_upload_queue
        .enqueue(Arc::clone(&core), app, rec, true)
        .await
}

#[tauri::command]
pub async fn enqueue_cloud_upload_bulk_cmd(
    recording_ids: Vec<String>,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::CloudUploadJob>, String> {
    let core = state.inner().clone();
    let mut created = Vec::new();
    for rid in recording_ids {
        if let Ok(Some(rec)) = core.db.get_recording(&rid) {
            if let Ok(job) = core
                .cloud_upload_queue
                .enqueue(Arc::clone(&core), app.clone(), rec, true)
                .await
            {
                created.push(job);
            }
        }
    }
    if created.is_empty() {
        return Err("Không có video nào được đưa vào hàng đợi Drive.".to_string());
    }
    Ok(created)
}

#[tauri::command]
pub async fn list_cloud_upload_queue_cmd(
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::CloudUploadJob>, String> {
    Ok(state.cloud_upload_queue.list().await)
}

#[tauri::command]
pub async fn cancel_cloud_upload_job_cmd(
    job_id: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::CloudUploadJob>, String> {
    Ok(state
        .cloud_upload_queue
        .cancel(&job_id, Some(&app), Some(&state.db))
        .await)
}

#[tauri::command]
pub async fn retry_cloud_upload_job_cmd(
    job_id: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::CloudUploadJob, String> {
    let core = state.inner().clone();
    let rec_id = core
        .cloud_upload_queue
        .list()
        .await
        .into_iter()
        .find(|j| j.job_id == job_id)
        .map(|j| j.recording_id)
        .ok_or_else(|| "Không tìm thấy tác vụ upload.".to_string())?;
    let rec = core
        .db
        .get_recording(&rec_id)?
        .ok_or_else(|| "Video không còn tồn tại trong thư viện.".to_string())?;
    // Enqueue the replacement job BEFORE removing the failed job so errors never lose the job.
    let new_job = core
        .cloud_upload_queue
        .enqueue(Arc::clone(&core), app.clone(), rec, true)
        .await?;
    core.cloud_upload_queue
        .remove_job(&job_id, Some(&app), Some(&core.db))
        .await;
    Ok(new_job)
}

#[tauri::command]
pub async fn clear_finished_cloud_upload_jobs_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::CloudUploadJob>, String> {
    Ok(state
        .cloud_upload_queue
        .clear_finished(Some(&app), Some(&state.db))
        .await)
}

// ---------- Phase 2: Quick Merge & One-off VOD Downloader ----------

#[tauri::command]
pub async fn merge_recordings_lossless_cmd(
    request: crate::models::MergeRecordingsRequest,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::MergeRecordingsResult, String> {
    let core = state.inner().clone();
    crate::vod_tools::merge_recordings_lossless(&core, &app, request).await
}

#[tauri::command]
pub async fn start_quick_merge_cmd(
    request: crate::models::MergeRecordingsRequest,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::QuickMergeJob, String> {
    let core = state.inner().clone();
    core.quick_merge_manager
        .start(Arc::clone(&core), app, request)
        .await
}

#[tauri::command]
pub async fn get_quick_merge_status_cmd(
    state: State<'_, Arc<AppCore>>,
) -> Result<Option<crate::models::QuickMergeJob>, String> {
    Ok(state.quick_merge_manager.status().await)
}

#[tauri::command]
pub async fn cancel_quick_merge_cmd(
    job_id: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Option<crate::models::QuickMergeJob>, String> {
    Ok(state.quick_merge_manager.cancel(&job_id, Some(&app)).await)
}

#[tauri::command]
pub async fn clear_quick_merge_status_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Option<crate::models::QuickMergeJob>, String> {
    Ok(state.quick_merge_manager.clear(Some(&app)).await)
}

#[tauri::command]
pub async fn get_quick_merge_queue_cmd(
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::QuickMergeQueueSnapshot, String> {
    Ok(state.quick_merge_manager.snapshot().await)
}

#[tauri::command]
pub async fn resume_quick_merge_queue_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::QuickMergeQueueSnapshot, String> {
    let core = state.inner().clone();
    Ok(state.quick_merge_manager.resume_paused(core, app).await)
}

#[tauri::command]
pub async fn list_pending_local_deletes_cmd(
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::PendingLocalDelete>, String> {
    Ok(state.pending_local_deletes.list())
}

#[tauri::command]
pub async fn cancel_pending_local_delete_cmd(
    id: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::PendingLocalDelete>, String> {
    let list = state.pending_local_deletes.cancel(&id);
    let _ = app.emit("pending-local-deletes-updated", &list);
    Ok(list)
}

#[tauri::command]
pub async fn cancel_all_pending_local_deletes_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::PendingLocalDelete>, String> {
    let list = state.pending_local_deletes.cancel_all();
    let _ = app.emit("pending-local-deletes-updated", &list);
    Ok(list)
}

#[tauri::command]
pub async fn enqueue_vod_downloads_cmd(
    urls: Vec<String>,
    resolution_cap: ResolutionCap,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::VodDownloadJob>, String> {
    let core = state.inner().clone();
    core.vod_download_queue
        .enqueue_batch(Arc::clone(&core), app, urls, resolution_cap)
        .await
}

#[tauri::command]
pub async fn list_vod_download_queue_cmd(
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::VodDownloadJob>, String> {
    Ok(state.vod_download_queue.list().await)
}

#[tauri::command]
pub async fn cancel_vod_download_job_cmd(
    job_id: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::VodDownloadJob>, String> {
    Ok(state.vod_download_queue.cancel(&job_id, Some(&app)).await)
}

#[tauri::command]
pub async fn clear_finished_vod_download_jobs_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::VodDownloadJob>, String> {
    Ok(state.vod_download_queue.clear_finished(Some(&app)).await)
}

// ---------- Phase 3: Live Bookmarks & Instant Replay ----------

#[tauri::command]
pub async fn add_live_bookmark_cmd(
    channel_id: String,
    label: Option<String>,
    state: State<'_, Arc<AppCore>>,
) -> Result<crate::models::SessionBookmark, String> {
    let core = state.inner().clone();
    crate::live_clips::add_live_bookmark(&core, &channel_id, label).await
}

#[tauri::command]
pub async fn list_session_bookmarks_cmd(
    session_id: Option<String>,
    recording_id: Option<String>,
    state: State<'_, Arc<AppCore>>,
) -> Result<Vec<crate::models::SessionBookmark>, String> {
    if let Some(rid) = recording_id.filter(|s| !s.trim().is_empty()) {
        return state.db.list_bookmarks_for_recording(&rid);
    }
    if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
        return state.db.list_bookmarks_for_session(&sid);
    }
    Ok(Vec::new())
}

#[tauri::command]
pub async fn delete_session_bookmark_cmd(
    bookmark_id: String,
    state: State<'_, Arc<AppCore>>,
) -> Result<(), String> {
    state.db.delete_session_bookmark(&bookmark_id)
}

#[tauri::command]
pub async fn create_instant_replay_clip_cmd(
    channel_id: String,
    window_secs: u64,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<RecordingEntry, String> {
    let core = state.inner().clone();
    crate::live_clips::create_instant_replay_clip(&core, &app, &channel_id, window_secs).await
}

// ---------- Phase 4: Global Boss Key & App PIN Lock ----------

#[tauri::command]
pub async fn update_boss_key_cmd(
    enabled: bool,
    shortcut: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<AppSettings, String> {
    let core = state.inner().clone();
    let trimmed = shortcut.trim().to_string();
    if enabled && trimmed.is_empty() {
        return Err("Tổ hợp phím Boss Key không được để trống.".to_string());
    }
    let next_shortcut = if trimmed.is_empty() {
        "Ctrl+Shift+H".to_string()
    } else {
        trimmed
    };
    let (prev_enabled, prev_shortcut) = {
        let mut lock = core.settings.write_unpoisoned();
        let prev = (lock.boss_key_enabled, lock.boss_key_shortcut.clone());
        lock.boss_key_enabled = enabled;
        lock.boss_key_shortcut = next_shortcut;
        prev
    };
    if let Err(err) = crate::register_boss_key_shortcut(&app, &core) {
        let mut lock = core.settings.write_unpoisoned();
        lock.boss_key_enabled = prev_enabled;
        lock.boss_key_shortcut = prev_shortcut;
        return Err(format!("Không thể đăng ký phím tắt Boss Key: {}", err));
    }
    let updated = core.settings.read_unpoisoned().clone();
    core.db.save_settings(&updated)?;
    core.emit_state(&app);
    Ok(updated.redacted_for_frontend())
}

#[derive(Default)]
struct PinRateLimitState {
    failures: u32,
    locked_until: Option<std::time::Instant>,
}

static PIN_RATE_LIMIT: std::sync::OnceLock<tokio::sync::Mutex<PinRateLimitState>> =
    std::sync::OnceLock::new();

/// Shared rate-limited PIN verifier holding the limiter mutex across lockout check,
/// blocking PBKDF2 computation, and failure tracking to stop concurrent brute-force attempts.
async fn verify_pin_rate_limited(core: &Arc<AppCore>, pin: &str) -> Result<bool, String> {
    let limiter =
        PIN_RATE_LIMIT.get_or_init(|| tokio::sync::Mutex::new(PinRateLimitState::default()));
    let mut rl = limiter.lock().await;
    if let Some(until) = rl.locked_until {
        let now = std::time::Instant::now();
        if now < until {
            let rem = (until - now).as_secs().max(1);
            return Err(format!(
                "Nhập sai PIN quá nhiều lần. Vui lòng thử lại sau {} giây.",
                rem
            ));
        }
        rl.locked_until = None;
        rl.failures = 0;
    }

    let (enabled, salt, hash) = {
        let s = core.settings.read_unpoisoned();
        (
            s.app_pin_enabled,
            s.app_pin_salt.clone().unwrap_or_default(),
            s.app_pin_hash.clone().unwrap_or_default(),
        )
    };
    if !enabled {
        return Ok(true);
    }

    let pin_owned = pin.to_string();
    let salt_owned = salt.clone();
    let hash_owned = hash.clone();
    let ok = tokio::task::spawn_blocking(move || {
        crate::security::verify_app_pin(&pin_owned, &salt_owned, &hash_owned)
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ kiểm tra PIN: {}", e))?;

    if ok {
        rl.failures = 0;
        rl.locked_until = None;
        if crate::security::is_legacy_pin_hash(&hash) {
            let pin_up = pin.to_string();
            let salt_up = salt.clone();
            if let Ok(new_hash) = tokio::task::spawn_blocking(move || {
                crate::security::hash_app_pin(&pin_up, &salt_up)
            })
            .await
            {
                let updated = {
                    let mut lock = core.settings.write_unpoisoned();
                    if lock.app_pin_enabled && lock.app_pin_hash.as_deref() == Some(hash.as_str()) {
                        lock.app_pin_hash = Some(new_hash);
                        Some(lock.clone())
                    } else {
                        None
                    }
                };
                if let Some(u) = updated {
                    let _ = core.db.save_settings(&u);
                }
            }
        }
        Ok(true)
    } else {
        rl.failures = rl.failures.saturating_add(1);
        if rl.failures >= 5 {
            rl.locked_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            rl.failures = 0;
            return Err("Nhập sai PIN 5 lần liên tiếp. Đã tạm khóa 30 giây.".to_string());
        }
        Ok(false)
    }
}

#[tauri::command]
pub async fn set_app_pin_cmd(
    current_pin: Option<String>,
    new_pin: String,
    idle_lock_minutes: u32,
    lock_on_boss_key: bool,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<AppSettings, String> {
    crate::security::validate_pin_format(&new_pin)?;
    let core = state.inner().clone();
    let pin_enabled = core.settings.read_unpoisoned().app_pin_enabled;
    if pin_enabled {
        let cur = current_pin.as_deref().unwrap_or("");
        if !verify_pin_rate_limited(&core, cur).await? {
            return Err("Mã PIN hiện tại không chính xác.".to_string());
        }
    }
    let salt = uuid::Uuid::new_v4().to_string();
    let new_pin_owned = new_pin.clone();
    let salt_owned = salt.clone();
    let hash = tokio::task::spawn_blocking(move || {
        crate::security::hash_app_pin(&new_pin_owned, &salt_owned)
    })
    .await
    .map_err(|e| format!("Lỗi mã hóa PIN: {}", e))?;
    let updated = {
        let mut lock = core.settings.write_unpoisoned();
        lock.app_pin_enabled = true;
        lock.app_pin_salt = Some(salt);
        lock.app_pin_hash = Some(hash);
        lock.pin_idle_lock_minutes = idle_lock_minutes.min(120);
        lock.pin_lock_on_boss_key = lock_on_boss_key;
        lock.clone()
    };
    core.db.save_settings(&updated)?;
    crate::activity_log::record(crate::activity_log::ActivityLogInput::new(
        crate::activity_log::LogLevel::Info,
        crate::activity_log::LogCategory::System,
        "app_pin",
        "Đã thiết lập/cập nhật khóa PIN ứng dụng.",
    ));
    core.emit_state(&app);
    Ok(updated.redacted_for_frontend())
}

#[tauri::command]
pub async fn disable_app_pin_cmd(
    current_pin: String,
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<AppSettings, String> {
    let core = state.inner().clone();
    let pin_enabled = core.settings.read_unpoisoned().app_pin_enabled;
    if pin_enabled && !verify_pin_rate_limited(&core, &current_pin).await? {
        return Err("Mã PIN hiện tại không chính xác.".to_string());
    }
    let updated = {
        let mut lock = core.settings.write_unpoisoned();
        lock.app_pin_enabled = false;
        lock.app_pin_salt = None;
        lock.app_pin_hash = None;
        lock.clone()
    };
    core.db.save_settings(&updated)?;
    core.emit_state(&app);
    Ok(updated.redacted_for_frontend())
}

#[tauri::command]
pub async fn verify_app_pin_cmd(
    pin: String,
    state: State<'_, Arc<AppCore>>,
) -> Result<bool, String> {
    verify_pin_rate_limited(state.inner(), &pin).await
}

#[tauri::command]
pub async fn trigger_boss_key_cmd(
    app: AppHandle,
    state: State<'_, Arc<AppCore>>,
) -> Result<(), String> {
    crate::toggle_boss_key_windows(&app, state.inner());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn register_media_token_works_inside_tokio_runtime_and_evicts_fifo() {
        let map = std::sync::RwLock::new(std::collections::HashMap::new());
        let order = std::sync::Mutex::new(std::collections::VecDeque::new());

        let t1 = register_media_token_in(&map, &order, Path::new(r"C:\videos\a.mp4"), 2);
        let t1_dup = register_media_token_in(&map, &order, Path::new(r"C:\VIDEOS\A.MP4"), 2);
        assert_eq!(t1, t1_dup);

        let t2 = register_media_token_in(&map, &order, Path::new(r"C:\videos\b.mp4"), 2);
        let t3 = register_media_token_in(&map, &order, Path::new(r"C:\videos\c.mp4"), 2);

        let guard = map.read_unpoisoned();
        assert_eq!(guard.len(), 2);
        assert!(!guard.contains_key(&t1));
        assert!(guard.contains_key(&t2));
        assert!(guard.contains_key(&t3));
    }
}
