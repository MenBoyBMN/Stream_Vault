use crate::models::{
    AppSettings, AppStateSnapshot, BulkAddResult, Channel, ChannelStatus, EnginePreference,
    EngineStatus, PlatformSpec, RecordingEntry, ResolutionCap,
};
use crate::monitor::AppCore;
use crate::platform::{parse_channel_url, supported_platform_specs};
use crate::tools::{apply_no_window_std, download_or_update_ytdlp, set_windows_autostart};
use chrono::Utc;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};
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
        status: ChannelStatus::Monitoring,
        status_detail: Some("Sẵn sàng kiểm tra".to_string()),
        active_session_id: None,
        current_part: 0,
        recording_started_at: None,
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
            status: ChannelStatus::Monitoring,
            status_detail: Some("Sẵn sàng kiểm tra".to_string()),
            active_session_id: None,
            current_part: 0,
            recording_started_at: None,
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
        ch.enabled = enabled;
        if !enabled {
            ch.status = ChannelStatus::Idle;
            ch.status_detail = Some("Đã tắt theo dõi".to_string());
        } else if !prev_enabled && enabled {
            ch.status = ChannelStatus::Monitoring;
            ch.status_detail = Some("Đang theo dõi".to_string());
        }
    });

    if !prev_enabled && enabled {
        core.schedule_immediate_poll(&id).await;
    }

    core.emit_state(&app);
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
        }
    });
    core.emit_state(&app);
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
    core.finalize_and_clear_session(
        Some(&app),
        &id,
        ChannelStatus::PausedByUser,
        Some("Đã ngừng quay theo yêu cầu".to_string()),
    )
    .await;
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

    let prev_autostart = {
        core.settings.read().expect("settings lock").auto_start
    };
    if prev_autostart != settings.auto_start {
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
    core.refresh_engine_status().await;
    core.emit_state(&app);
    Ok(settings)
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
    core.emit_state(&app);
    Ok(ver)
}
