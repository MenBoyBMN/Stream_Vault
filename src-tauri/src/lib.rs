mod activity_log;
mod channel_share;
mod cleaner;
mod commands;
mod db;
mod editor;
mod editor_analysis;
mod library_sync;
mod logger;
mod models;
mod monitor;
mod platform;
mod preview_server;
mod recorder;
mod resolver;
mod security;
mod tools;
mod uninstaller;

use crate::db::Database;
use crate::models::{Channel, EngineStatus};
use crate::monitor::{spawn_monitor_loop, AppCore};
use crate::preview_server::{
    build_default_relay_client, start_preview_server, PreviewServerState,
};
use crate::security::RwLockExt;
use crate::tools::{check_engine_status, sync_windows_autostart_on_startup};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, LogicalSize, Manager, PhysicalPosition, WindowEvent, Wry};
use tokio::sync::{Mutex, Notify, Semaphore};

pub(crate) struct TrayAutostartMenuItem(pub CheckMenuItem<Wry>);
pub(crate) struct TrayIconHandle(pub TrayIcon<Wry>);

pub(crate) fn show_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit("main-window-shown", ());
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--minimized") {
                show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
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

            let initial_engine = tauri::async_runtime::block_on(async {
                check_engine_status(&settings, &app_data_dir).await
            });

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
                recovery_done: Arc::new(Notify::new()),
                recovery_completed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                pending_approvals: Arc::new(Mutex::new(HashMap::new())),
                declined_offline_streak: Arc::new(Mutex::new(HashMap::new())),
                next_poll_at: Arc::new(Mutex::new(HashMap::new())),
                probe_semaphore: Arc::new(Semaphore::new(8)),
                fast_status_semaphore: Arc::new(Semaphore::new(16)),
                platform_semaphores: Arc::new(Mutex::new(HashMap::new())),
                preview_port,
                engine_status: Arc::new(RwLock::new(EngineStatus {
                    ..initial_engine
                })),
                wake_notify: Arc::new(Notify::new()),
                editor_media,
                editor_export_queue: Arc::new(editor::EditorExportQueue::new()),
                editor_analysis_cancels: Arc::new(Mutex::new(HashMap::new())),
                thumb_semaphore,
                thumb_locks,
                screenshot_in_flight: Arc::new(Mutex::new(HashSet::new())),
                screenshot_semaphore: Arc::new(Semaphore::new(3)),
                hls_relays,
                active_write_paths: Arc::new(RwLock::new(HashSet::new())),
                consecutive_record_failures: Arc::new(Mutex::new(HashMap::new())),
                library_sync_lock: Arc::new(Mutex::new(())),
                recovery_lock: Arc::new(Mutex::new(())),
                finalize_semaphore: Arc::new(Semaphore::new(2)),
                finalizing_sessions: Arc::new(Mutex::new(HashSet::new())),
                relay_verify_in_flight: Arc::new(Mutex::new(HashSet::new())),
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
                            let _ = core.editor_export_queue.cancel_all().await;
                            let _ = tokio::time::timeout(
                                std::time::Duration::from_secs(20),
                                core.shutdown_all_recordings(),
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

            // Main window starts hidden in tauri.conf.json (`visible: false`);
            // only show it when launched normally without `--minimized`.
            if !start_minimized {
                show_main_window(app.handle());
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
                        .run_auto_cleanup_if_enabled(Some(&app_recovery))
                        .await;

                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
                        core_recovery
                            .run_auto_cleanup_if_enabled(Some(&app_recovery))
                            .await;
                    }
                });
            }

            // Spawn background monitor loop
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
                    if minimize_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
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
            commands::delete_recording,
            commands::open_recording_in_folder,
            commands::update_settings,
            commands::set_auto_start,
            commands::toggle_global_monitoring,
            commands::refresh_engine_status,
            commands::download_or_update_ytdlp_cmd,
            commands::download_or_update_ffmpeg_cmd,
            commands::diagnose_adult_network_cmd,
            commands::open_logs_folder,
            commands::probe_and_register_editor_media,
            commands::register_editor_image,
            commands::create_editor_preview_proxy,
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
                        let _ = core.editor_export_queue.cancel_all().await;
                        {
                            let mut cancels = core.editor_analysis_cancels.lock().await;
                            for (_, (_, tx)) in cancels.drain() {
                                let _ = tx.send(true);
                            }
                        }
                        if core.has_active_sessions().await {
                            let _ = tokio::time::timeout(
                                std::time::Duration::from_secs(15),
                                core.shutdown_all_recordings(),
                            )
                            .await;
                        }
                    });
                }
            }
        });
}
