mod activity_log;
mod auth_sessions;
mod auto_prune;
mod channel_share;
mod cleaner;
mod cloud_sync;
mod commands;
mod db;
mod editor;
mod editor_analysis;
mod filename_template;
mod library_sync;
mod live_clips;
mod logger;
mod mfc;
mod models;
mod monitor;
mod notifications;
mod platform;
mod preview_server;
mod recorder;
mod resolver;
mod security;
mod sinparty;
mod system_perf;
mod tools;
mod uninstaller;
mod vod_tools;

use crate::db::Database;
use crate::models::{Channel, EngineStatus};
use crate::monitor::{spawn_monitor_loop, AppCore};
use crate::preview_server::{
    build_default_relay_client, start_preview_server, PreviewServerState,
};
use crate::security::RwLockExt;
use crate::tools::sync_windows_autostart_on_startup;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, LogicalSize, Manager, PhysicalPosition, WindowEvent, Wry};
use tokio::sync::{Mutex, Notify, Semaphore};

pub(crate) struct TrayAutostartMenuItem(pub CheckMenuItem<Wry>);
pub(crate) struct TrayIconHandle(pub TrayIcon<Wry>);

pub(crate) fn show_main_window(app: &tauri::AppHandle) {
    let was_boss_hidden = app
        .try_state::<Arc<AppCore>>()
        .map(|core| {
            core.boss_key_hidden
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        })
        .unwrap_or(false);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit("main-window-shown", ());
    }
    if was_boss_hidden {
        if let Some(core) = app.try_state::<Arc<AppCore>>() {
            if !core.app_locked.load(std::sync::atomic::Ordering::Acquire) {
                core.sync_alert_window(app);
            }
        }
    }
}

pub(crate) fn hide_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

pub(crate) fn sync_tray_ghost_appearance(app: &tauri::AppHandle, ghost_mode: bool) {
    if let Some(tray_state) = app.try_state::<TrayIconHandle>() {
        let tooltip = if ghost_mode {
            "Background Sync"
        } else {
            "StreamVault"
        };
        let _ = tray_state.0.set_tooltip(Some(tooltip));
    }
}

pub(crate) fn position_and_show_alert_window(
    app: &tauri::AppHandle,
    pending_count: usize,
    trigger_payload: Option<(String, bool)>,
) {
    if pending_count == 0 {
        hide_alert_window(app);
        return;
    }
    if let Some(core) = app.try_state::<Arc<AppCore>>() {
        if core.boss_key_hidden.load(std::sync::atomic::Ordering::Acquire)
            || core.app_locked.load(std::sync::atomic::Ordering::Acquire)
        {
            return;
        }
    }
    if let Some(win) = app.get_webview_window("live-alert") {
        let width = 380.0_f64;
        let count_clamped = pending_count.clamp(1, 3) as f64;
        let extra = if pending_count > 1 { 46.0 } else { 8.0 };
        let height = (60.0 + count_clamped * 96.0 + extra).min(420.0);
        let _ = win.set_size(LogicalSize::new(width, height));

        if let Ok(Some(monitor)) = win.primary_monitor() {
            let scale = monitor.scale_factor();
            let wa = monitor.work_area();
            let win_w = (width * scale).round() as i32;
            let win_h = (height * scale).round() as i32;
            let margin = (16.0 * scale).round() as i32;
            let x = wa.position.x + wa.size.width as i32 - win_w - margin;
            let y = wa.position.y + wa.size.height as i32 - win_h - margin;
            let _ = win.set_position(PhysicalPosition::new(
                x.max(wa.position.x),
                y.max(wa.position.y),
            ));
        }

        let _ = win.show();
    }

    if let Some((channel_id, play_sound)) = trigger_payload {
        let _ = app.emit(
            "live-alert-triggered",
            serde_json::json!({
                "channelId": channel_id,
                "playSound": play_sound,
            }),
        );
    }
}

pub(crate) fn hide_alert_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("live-alert") {
        let _ = win.hide();
    }
}

pub(crate) fn toggle_boss_key_windows(app: &tauri::AppHandle, core: &Arc<AppCore>) {
    let lock_on_boss = {
        let s = core.settings.read_unpoisoned();
        s.app_pin_enabled && s.pin_lock_on_boss_key
    };
    if let Some(main_win) = app.get_webview_window("main") {
        let is_visible = main_win.is_visible().unwrap_or(false);
        if is_visible {
            core.boss_key_hidden
                .store(true, std::sync::atomic::Ordering::Release);
            let _ = main_win.hide();
            hide_alert_window(app);
            // Close any open platform login WebView2 windows so PlatformLoginModal never hangs invisible.
            for (label, w) in app.webview_windows() {
                if label.starts_with("auth-login-") {
                    let _ = w.close();
                }
            }
            let _ = app.emit(
                "boss-key-triggered",
                serde_json::json!({
                    "hidden": true,
                    "lockPin": lock_on_boss,
                }),
            );
        } else {
            core.boss_key_hidden
                .store(false, std::sync::atomic::Ordering::Release);
            show_main_window(app);
            let _ = app.emit(
                "boss-key-triggered",
                serde_json::json!({
                    "hidden": false,
                    "lockPin": false,
                }),
            );
        }
    }
}

pub(crate) fn register_boss_key_shortcut(
    app: &tauri::AppHandle,
    core: &Arc<AppCore>,
) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
    let (enabled, shortcut_str) = {
        let s = core.settings.read_unpoisoned();
        (s.boss_key_enabled, s.boss_key_shortcut.clone())
    };
    let parsed_opt: Option<Shortcut> = if !enabled || shortcut_str.trim().is_empty() {
        None
    } else {
        // Parse & validate BEFORE unregistering the existing working shortcut.
        Some(
            shortcut_str
                .trim()
                .parse()
                .map_err(|e| format!("Tổ hợp phím Boss Key không hợp lệ '{}': {}", shortcut_str, e))?,
        )
    };

    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let Some(parsed) = parsed_opt else {
        return Ok(());
    };

    let app_clone = app.clone();
    let core_clone = Arc::clone(core);
    let reg_res = gs.on_shortcut(parsed, move |_app, _shortcut, event| {
        if event.state() == ShortcutState::Pressed {
            toggle_boss_key_windows(&app_clone, &core_clone);
        }
    });
    match reg_res {
        Ok(()) => {
            if let Ok(mut last) = last_boss_shortcut().lock() {
                *last = Some(shortcut_str.trim().to_string());
            }
            Ok(())
        }
        Err(e) => {
            let msg = format!(
                "Không đăng ký được phím tắt Boss Key '{}' (có thể trùng với ứng dụng khác): {}",
                shortcut_str, e
            );
            activity_log::record(activity_log::ActivityLogInput::new(
                activity_log::LogLevel::Warn,
                activity_log::LogCategory::System,
                "boss_key",
                msg.clone(),
            ));
            // Restore previously working shortcut so a conflicting edit doesn't kill Boss Key.
            let prev_opt = last_boss_shortcut().lock().ok().and_then(|g| g.clone());
            if let Some(prev_str) = prev_opt {
                if let Ok(prev_parsed) = prev_str.parse::<Shortcut>() {
                    let app_r = app.clone();
                    let core_r = Arc::clone(core);
                    let _ = gs.on_shortcut(prev_parsed, move |_app, _shortcut, event| {
                        if event.state() == ShortcutState::Pressed {
                            toggle_boss_key_windows(&app_r, &core_r);
                        }
                    });
                }
            }
            Err(msg)
        }
    }
}

fn last_boss_shortcut() -> &'static std::sync::Mutex<Option<String>> {
    static LAST: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    LAST.get_or_init(|| std::sync::Mutex::new(None))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--minimized") {
                if let Some(core) = app.try_state::<Arc<AppCore>>() {
                    let (ghost, lock_on_boss) = {
                        let s = core.settings.read_unpoisoned();
                        (s.ghost_mode, s.app_pin_enabled && s.pin_lock_on_boss_key)
                    };
                    if ghost {
                        return;
                    }
                    let was_hidden = app
                        .get_webview_window("main")
                        .and_then(|w| w.is_visible().ok())
                        .map(|v| !v)
                        .unwrap_or(false);
                    core.boss_key_hidden
                        .store(false, std::sync::atomic::Ordering::Release);
                    show_main_window(app);
                    if was_hidden && lock_on_boss {
                        let _ = app.emit(
                            "boss-key-triggered",
                            serde_json::json!({
                                "hidden": false,
                                "lockPin": true,
                            }),
                        );
                    }
                } else {
                    show_main_window(app);
                }
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve app_data_dir");
            logger::init(&app_data_dir);
            activity_log::init(&app_data_dir);
            activity_log::attach_app_handle(app.handle().clone());
            activity_log::record(
                activity_log::ActivityLogInput::new(
                    activity_log::LogLevel::Info,
                    activity_log::LogCategory::System,
                    "startup",
                    format!(
                        "StreamVault v{} khởi động ({}/{})",
                        app.package_info().version,
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ),
                ),
            );
            let default_save_dir = app
                .path()
                .video_dir()
                .map(|p| p.join("StreamVault"))
                .unwrap_or_else(|_| app_data_dir.join("Recordings"));

            let _ = std::fs::create_dir_all(&default_save_dir);

            let db_path = app_data_dir.join("streamvault.db");
            let db = Arc::new(Database::open(&db_path).expect("Failed to open SQLite DB"));

            let mut settings = db
                .load_settings(&default_save_dir.to_string_lossy())
                .expect("Failed to load settings");
            let _ = std::fs::create_dir_all(&settings.save_dir);

            // Auto-remove legacy channels & auth artifacts for the 8 removed platforms (preserving all MP4 recordings)
            if let Ok(removed_ids) = db.purge_removed_platform_channels() {
                if !removed_ids.is_empty() {
                    let img_root = app_data_dir.join("channel_images");
                    for cid in &removed_ids {
                        if let Ok(dir) = crate::security::safe_join_under(&img_root, cid) {
                            let _ = std::fs::remove_dir_all(dir);
                        }
                    }
                    activity_log::record(activity_log::ActivityLogInput::new(
                        activity_log::LogLevel::Info,
                        activity_log::LogCategory::System,
                        "purge_removed_platforms",
                        format!(
                            "Đã tự động dọn {} kênh thuộc các nền tảng ngừng hỗ trợ (video MP4 cũ trong Thư viện vẫn được giữ nguyên).",
                            removed_ids.len()
                        ),
                    ));
                }
            }
            for removed_slug in crate::models::Platform::REMOVED_SLUGS {
                let cookie_file = app_data_dir
                    .join(auth_sessions::AUTH_COOKIES_DIR)
                    .join(format!("{}.txt", removed_slug));
                if cookie_file.exists() {
                    let _ = std::fs::remove_file(&cookie_file);
                }
                let webview_dir = app_data_dir
                    .join(auth_sessions::AUTH_WEBVIEWS_DIR)
                    .join(removed_slug);
                if webview_dir.exists() {
                    let _ = std::fs::remove_dir_all(&webview_dir);
                }
            }

            if settings.ghost_mode && (!settings.auto_start || !settings.minimize_to_tray) {
                settings.auto_start = true;
                settings.minimize_to_tray = true;
                let _ = db.save_settings(&settings);
            }

            let synced_autostart = sync_windows_autostart_on_startup(settings.auto_start);
            if synced_autostart != settings.auto_start {
                settings.auto_start = synced_autostart;
                let _ = db.save_settings(&settings);
            }

            // Prune any saved in-app auth sessions whose cookie file no longer exists on disk
            let missing_auth_platforms: Vec<crate::models::Platform> = settings
                .platform_auth_sessions
                .keys()
                .copied()
                .filter(|p| !auth_sessions::auth_cookie_file_path(&app_data_dir, *p).is_file())
                .collect();
            if !missing_auth_platforms.is_empty() {
                for p in missing_auth_platforms {
                    settings.platform_auth_sessions.remove(&p);
                }
                let _ = db.save_settings(&settings);
            }

            let initial_channels = db.list_channels().unwrap_or_else(|e| {
                logger::error(&format!("Failed to load initial channels: {}", e));
                Vec::new()
            });
            let mut channel_map: HashMap<String, Channel> = HashMap::new();
            for ch in initial_channels {
                channel_map.insert(ch.id.clone(), ch);
            }

            let settings_arc = Arc::new(RwLock::new(settings.clone()));
            let editor_media = Arc::new(RwLock::new(HashMap::new()));
            let thumb_semaphore = Arc::new(Semaphore::new(4));
            let thumb_locks = Arc::new(Mutex::new(HashMap::new()));
            let hls_relays = Arc::new(RwLock::new(HashMap::new()));

            let preview_port = tauri::async_runtime::block_on(async {
                match start_preview_server(PreviewServerState {
                    settings: Arc::clone(&settings_arc),
                    db: Arc::clone(&db),
                    editor_media: Arc::clone(&editor_media),
                    app_data_dir: app_data_dir.clone(),
                    thumb_semaphore: Arc::clone(&thumb_semaphore),
                    thumb_locks: Arc::clone(&thumb_locks),
                    hls_relays: Arc::clone(&hls_relays),
                    relay_client: build_default_relay_client(),
                    live_m3u8_cache: Arc::new(Mutex::new(HashMap::new())),
                })
                .await
                {
                    Ok(port) => port,
                    Err(e) => {
                        logger::error(&format!("Failed to start preview server: {}", e));
                        0
                    }
                }
            });

            let quick_merge_manager = Arc::new(vod_tools::QuickMergeManager::new_with_persist(&app_data_dir));
            let pending_local_deletes = Arc::new(cloud_sync::PendingLocalDeleteStore::load(&app_data_dir));
            let finalize_gate = Arc::new(monitor::DynamicConcurrencyGate::new(
                settings.max_concurrent_finalizes.clamp(1, 4) as usize,
            ));

            let core = Arc::new(AppCore {
                db,
                app_data_dir,
                settings: settings_arc,
                channels: Arc::new(RwLock::new(channel_map)),
                sessions: Arc::new(Mutex::new(HashMap::new())),
                starting_channels: Arc::new(Mutex::new(HashSet::new())),
                starting_session_ids: Arc::new(Mutex::new(HashSet::new())),
                polling_in_flight: Arc::new(Mutex::new(HashSet::new())),
                is_shutting_down: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                shutdown_once: Arc::new(tokio::sync::OnceCell::new()),
                boss_key_hidden: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                app_locked: Arc::new(std::sync::atomic::AtomicBool::new(settings.app_pin_enabled)),
                recovery_done: Arc::new(Notify::new()),
                recovery_completed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                pending_approvals: Arc::new(Mutex::new(HashMap::new())),
                declined_offline_streak: Arc::new(Mutex::new(HashMap::new())),
                next_poll_at: Arc::new(Mutex::new(HashMap::new())),
                probe_semaphore: Arc::new(Semaphore::new(
                    std::thread::available_parallelism()
                        .map(|n| n.get().saturating_mul(2))
                        .unwrap_or(12)
                        .clamp(8, 16),
                )),
                priority_probe_semaphore: Arc::new(Semaphore::new(6)),
                fast_status_semaphore: Arc::new(Semaphore::new(16)),
                platform_semaphores: Arc::new(Mutex::new(HashMap::new())),
                preview_port,
                engine_status: Arc::new(RwLock::new(EngineStatus::default())),
                wake_notify: Arc::new(Notify::new()),
                notif_wake_notify: Arc::new(Notify::new()),
                state_dirty: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                state_emit_notify: Arc::new(Notify::new()),
                save_dir_bytes_cache: Arc::new(Mutex::new(None)),
                editor_media,
                editor_media_order: Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
                active_editor_paths: Arc::new(RwLock::new(HashSet::new())),
                editor_export_queue: Arc::new(editor::EditorExportQueue::new()),
                cloud_upload_queue: Arc::new(cloud_sync::CloudUploadQueue::new()),
                vod_download_queue: Arc::new(vod_tools::VodDownloadQueue::new()),
                quick_merge_manager,
                pending_local_deletes,
                system_perf_sampler: Arc::new(std::sync::Mutex::new(
                    system_perf::SystemPerfSampler::new(),
                )),
                editor_analysis_cancels: Arc::new(Mutex::new(HashMap::new())),
                editor_analysis_semaphore: Arc::new(Semaphore::new(2)),
                thumb_semaphore,
                thumb_locks,
                screenshot_in_flight: Arc::new(Mutex::new(HashSet::new())),
                screenshot_semaphore: Arc::new(Semaphore::new(3)),
                hls_relays,
                active_write_paths: Arc::new(RwLock::new(HashSet::new())),
                consecutive_record_failures: Arc::new(Mutex::new(HashMap::new())),
                library_sync_lock: Arc::new(Mutex::new(())),
                recovery_lock: Arc::new(Mutex::new(())),
                finalize_gate,
                finalizing_sessions: Arc::new(Mutex::new(HashSet::new())),
                pending_post_finalize_status: Arc::new(Mutex::new(HashMap::new())),
                relay_verify_in_flight: Arc::new(Mutex::new(HashSet::new())),
                channels_needing_cookies: Arc::new(Mutex::new(HashSet::new())),
                tool_update_lock: Arc::new(Mutex::new(())),
                tool_update_wake: Arc::new(Notify::new()),
                tools_update_in_progress: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                self_heal_last_ytdlp_at: Arc::new(Mutex::new(None)),
                self_heal_parse_fail_streak: Arc::new(Mutex::new(0)),
                self_heal_engine_swapped_channels: Arc::new(Mutex::new(HashSet::new())),
            });

            app.manage(Arc::clone(&core));

            // System Tray setup
            let open_item = MenuItem::with_id(app, "open", "Mở StreamVault", true, None::<&str>)?;
            let toggle_item = MenuItem::with_id(
                app,
                "toggle_monitor",
                "Tạm dừng / Tiếp tục theo dõi",
                true,
                None::<&str>,
            )?;
            let autostart_item = CheckMenuItem::with_id(
                app,
                "toggle_autostart",
                "Khởi động ngầm cùng Windows",
                true,
                settings.auto_start,
                None::<&str>,
            )?;
            let quit_item = MenuItem::with_id(app, "quit", "Thoát hẳn", true, None::<&str>)?;
            let tray_menu =
                Menu::with_items(app, &[&open_item, &toggle_item, &autostart_item, &quit_item])?;

            app.manage(TrayAutostartMenuItem(autostart_item.clone()));

            let initial_tooltip = if settings.ghost_mode {
                "Background Sync"
            } else {
                "StreamVault"
            };
            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip(initial_tooltip)
                .show_menu_on_left_click(false);

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }

            let tray_icon = tray_builder
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        show_main_window(app);
                    }
                    "toggle_monitor" => {
                        let core = app.state::<Arc<AppCore>>().inner().clone();
                        let updated = {
                            let mut lock = core.settings.write_unpoisoned();
                            lock.global_monitoring_paused = !lock.global_monitoring_paused;
                            lock.clone()
                        };
                        let _ = core.db.save_settings(&updated);
                        core.emit_state(app);
                        if !updated.global_monitoring_paused {
                            core.wake_notify.notify_one();
                        }
                    }
                    "toggle_autostart" => {
                        let core = app.state::<Arc<AppCore>>().inner().clone();
                        let (prev, ghost) = {
                            let s = core.settings.read_unpoisoned();
                            (s.auto_start, s.ghost_mode)
                        };
                        let next = if ghost { true } else { !prev };
                        if crate::tools::set_windows_autostart(next).is_ok() {
                            let updated = {
                                let mut lock = core.settings.write_unpoisoned();
                                lock.auto_start = next;
                                lock.clone()
                            };
                            let _ = core.db.save_settings(&updated);
                            if let Some(menu_state) = app.try_state::<TrayAutostartMenuItem>() {
                                let _ = menu_state.0.set_checked(next);
                            }
                            core.emit_state(app);
                        } else if let Some(menu_state) = app.try_state::<TrayAutostartMenuItem>() {
                            let _ = menu_state.0.set_checked(prev);
                        }
                    }
                    "quit" => {
                        let app_handle = app.clone();
                        let core = app.state::<Arc<AppCore>>().inner().clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = tokio::time::timeout(
                                std::time::Duration::from_secs(20),
                                core.shutdown_everything(),
                            )
                            .await;
                            app_handle.exit(0);
                        });
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app_handle = tray.app_handle();
                        let ghost = app_handle
                            .try_state::<Arc<AppCore>>()
                            .map(|c| c.settings.read_unpoisoned().ghost_mode)
                            .unwrap_or(false);
                        if !ghost {
                            show_main_window(app_handle);
                        }
                    }
                })
                .build(app)?;

            app.manage(TrayIconHandle(tray_icon));

            // Initialize WebView2 background transparent so native DWM blur can show through cleanly.
            if let Some(main_win) = app.get_webview_window("main") {
                let _ = main_win.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));
            }

            // Main window starts hidden in tauri.conf.json (`visible: false`);
            // only show it when launched normally without `--minimized`.
            if !start_minimized {
                show_main_window(app.handle());
            }

            // Repair legacy Netscape cookie files once at startup (never per-poll) and sweep stale temp cookies.
            {
                let _ = auth_sessions::sweep_stale_temp_cookie_files();
                let auth_dir = core.app_data_dir.join("auth_cookies");
                if let Ok(rd) = std::fs::read_dir(&auth_dir) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        if p.extension().and_then(|e| e.to_str()) == Some("txt") {
                            let _ = auth_sessions::repair_netscape_cookie_file_if_needed(&p);
                        }
                    }
                }
            }

            cloud_sync::spawn_pending_local_deletes_sweeper(
                Arc::clone(&core),
                app.handle().clone(),
            );

            // Coalesced state emitter task (~180ms debounce) prevents IPC storms at 100+ channels.
            {
                let core_emit = Arc::clone(&core);
                let app_emit = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        core_emit.state_emit_notify.notified().await;
                        tokio::time::sleep(std::time::Duration::from_millis(180)).await;
                        if core_emit
                            .state_dirty
                            .swap(false, std::sync::atomic::Ordering::AcqRel)
                        {
                            let snap = core_emit.snapshot();
                            let _ = app_emit.emit("state-updated", snap);
                        }
                    }
                });
            }

            // Recover any interrupted recording sessions left in `.tmp_sessions`,
            // then run smart startup junk cleanup and a 6-hour periodic cleaner.
            {
                let core_recovery = Arc::clone(&core);
                let app_recovery = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    core_recovery
                        .recover_orphaned_sessions(Some(&app_recovery))
                        .await;
                    core_recovery
                        .recovery_completed
                        .store(true, std::sync::atomic::Ordering::Release);
                    core_recovery.recovery_done.notify_waiters();
                    core_recovery
                        .cloud_upload_queue
                        .restore_pending_jobs(Arc::clone(&core_recovery), app_recovery.clone())
                        .await;
                    core_recovery
                        .run_auto_cleanup_if_enabled(Some(&app_recovery))
                        .await;
                    let _ = core_recovery
                        .try_auto_prune_by_age(Some(&app_recovery))
                        .await;

                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
                        core_recovery
                            .run_auto_cleanup_if_enabled(Some(&app_recovery))
                            .await;
                        let _ = core_recovery
                            .try_auto_prune_by_age(Some(&app_recovery))
                            .await;
                    }
                });
            }

            // Probe tools (FFmpeg/yt-dlp/Streamlink) and disk usage in the background
            // so `app.manage(core)` finishes immediately without blocking startup IPC,
            // then run the periodic background auto-updater for app-managed yt-dlp & FFmpeg.
            {
                let core_engine = Arc::clone(&core);
                let app_engine = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    core_engine.refresh_engine_status().await;
                    core_engine.emit_state(&app_engine);

                    tokio::select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(20)) => {},
                        _ = core_engine.tool_update_wake.notified() => {},
                    }

                    let mut retry_deferred = false;
                    loop {
                        if core_engine
                            .is_shutting_down
                            .load(std::sync::atomic::Ordering::Acquire)
                        {
                            break;
                        }
                        let outcome = core_engine
                            .run_tools_auto_update_cycle(&app_engine, false, retry_deferred)
                            .await;
                        retry_deferred =
                            matches!(outcome, crate::monitor::ToolAutoUpdateOutcome::DeferredBusy);
                        let wait_secs = match outcome {
                            crate::monitor::ToolAutoUpdateOutcome::DeferredBusy => 180,
                            crate::monitor::ToolAutoUpdateOutcome::NetworkError => 1800,
                            _ => 3600,
                        };
                        tokio::select! {
                            _ = tokio::time::sleep(std::time::Duration::from_secs(wait_secs)) => {},
                            _ = core_engine.tool_update_wake.notified() => {},
                        }
                    }
                });
            }

            // Spawn background monitor loop & optional Telegram 2-way polling loop
            let _ = register_boss_key_shortcut(app.handle(), &core);
            notifications::spawn_telegram_polling_loop(Arc::clone(&core), app.handle().clone());
            spawn_monitor_loop(core, app.handle().clone());

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "live-alert" {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                if window.label() == "main" {
                    let core = window.state::<Arc<AppCore>>();
                    let minimize_to_tray = core.settings.read_unpoisoned().minimize_to_tray;
                    api.prevent_close();
                    if minimize_to_tray {
                        let _ = window.hide();
                    } else {
                        let app_handle = window.app_handle().clone();
                        let core_cloned = Arc::clone(core.inner());
                        let _ = window.hide();
                        hide_alert_window(&app_handle);
                        tauri::async_runtime::spawn(async move {
                            let _ = tokio::time::timeout(
                                std::time::Duration::from_secs(20),
                                core_cloned.shutdown_everything(),
                            )
                            .await;
                            app_handle.exit(0);
                        });
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::get_supported_platforms,
            commands::add_channel,
            commands::add_channels_bulk,
            commands::update_channel,
            commands::update_channel_automation,
            commands::preview_filename_template,
            commands::set_channel_starred,
            commands::delete_channel,
            commands::add_channel_images,
            commands::remove_channel_image,
            commands::set_channel_screenshot_config,
            commands::capture_channel_screenshot_now,
            commands::check_channel_now,
            commands::check_all_channels_now,
            commands::stop_channel_recording,
            commands::resume_channel_recording,
            commands::approve_channel_recording,
            commands::decline_channel_recording,
            commands::dismiss_alert_popup,
            commands::show_main_window_cmd,
            commands::list_recordings,
            commands::set_recording_pinned,
            commands::delete_recording,
            commands::open_recording_in_folder,
            commands::update_settings,
            commands::set_auto_start,
            commands::toggle_global_monitoring,
            commands::refresh_engine_status,
            commands::download_or_update_ytdlp_cmd,
            commands::download_or_update_ffmpeg_cmd,
            commands::diagnose_adult_network_cmd,
            commands::run_system_health_check_cmd,
            commands::recover_orphaned_sessions_cmd,
            commands::set_auto_self_heal_cmd,
            commands::get_rclone_status_cmd,
            commands::download_rclone_cmd,
            commands::connect_gdrive_rclone_cmd,
            commands::disconnect_gdrive_rclone_cmd,
            commands::enqueue_cloud_upload_cmd,
            commands::enqueue_cloud_upload_bulk_cmd,
            commands::list_cloud_upload_queue_cmd,
            commands::cancel_cloud_upload_job_cmd,
            commands::retry_cloud_upload_job_cmd,
            commands::clear_finished_cloud_upload_jobs_cmd,
            commands::merge_recordings_lossless_cmd,
            commands::start_quick_merge_cmd,
            commands::get_quick_merge_status_cmd,
            commands::cancel_quick_merge_cmd,
            commands::clear_quick_merge_status_cmd,
            commands::get_quick_merge_queue_cmd,
            commands::resume_quick_merge_queue_cmd,
            commands::list_pending_local_deletes_cmd,
            commands::cancel_pending_local_delete_cmd,
            commands::cancel_all_pending_local_deletes_cmd,
            commands::enqueue_vod_downloads_cmd,
            commands::list_vod_download_queue_cmd,
            commands::cancel_vod_download_job_cmd,
            commands::clear_finished_vod_download_jobs_cmd,
            commands::add_live_bookmark_cmd,
            commands::list_session_bookmarks_cmd,
            commands::delete_session_bookmark_cmd,
            commands::create_instant_replay_clip_cmd,
            commands::update_boss_key_cmd,
            commands::set_app_pin_cmd,
            commands::disable_app_pin_cmd,
            commands::verify_app_pin_cmd,
            commands::trigger_boss_key_cmd,
            commands::open_logs_folder,
            commands::probe_and_register_editor_media,
            commands::register_editor_image,
            commands::create_editor_preview_proxy,
            commands::cancel_editor_preview_proxy,
            commands::get_system_perf_metrics,
            commands::get_editor_video_encoders,
            commands::get_cached_editor_analysis,
            commands::analyze_editor_media,
            commands::cancel_editor_analysis,
            commands::enqueue_editor_export,
            commands::list_editor_export_queue,
            commands::cancel_editor_export_job,
            commands::retry_editor_export_job,
            commands::clear_finished_editor_export_jobs,
            commands::export_edited_video,
            commands::cancel_editor_export,
            commands::open_path_in_folder,
            commands::scan_system_junk,
            commands::clean_system_junk,
            commands::preview_auto_prune,
            commands::run_auto_prune_now,
            commands::test_notification_channel,
            commands::export_channels_bundle,
            commands::export_channels_to_file,
            commands::preview_channels_import,
            commands::import_channels_bundle,
            commands::get_channel_groups,
            commands::save_channel_groups,
            commands::get_active_work_status,
            commands::prepare_for_update,
            commands::query_activity_logs,
            commands::get_activity_log_summary,
            commands::get_activity_log_trace,
            commands::set_activity_log_debug_mode,
            commands::clear_activity_logs,
            commands::export_activity_logs_to_file,
            commands::list_notes,
            commands::save_note,
            commands::delete_note,
            commands::export_notes_to_file,
            commands::delete_channels_bulk,
            commands::delete_recordings_bulk,
            commands::get_uninstall_preview,
            commands::execute_full_uninstall,
            commands::set_window_backdrop_effect,
            commands::open_platform_login_window,
            commands::complete_platform_login,
            commands::cancel_platform_login,
            commands::logout_platform_auth,
            commands::set_app_locked,
            commands::set_active_editor_media_paths,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(core) = app_handle.try_state::<Arc<AppCore>>() {
                    activity_log::record(activity_log::ActivityLogInput::new(
                        activity_log::LogLevel::Info,
                        activity_log::LogCategory::System,
                        "shutdown",
                        "StreamVault đang thoát, dọn tiến trình ghi hình và xuất video",
                    ));
                    let core = core.inner().clone();
                    tauri::async_runtime::block_on(async move {
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_secs(18),
                            core.shutdown_everything(),
                        )
                        .await;
                    });
                }
            }
        });
}
