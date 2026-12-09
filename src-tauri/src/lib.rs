mod commands;
mod db;
mod models;
mod monitor;
mod platform;
mod preview_server;
mod recorder;
mod resolver;
mod tools;

use crate::db::Database;
use crate::models::{Channel, EngineStatus};
use crate::monitor::{spawn_monitor_loop, AppCore};
use crate::preview_server::{start_preview_server, PreviewServerState};
use crate::tools::check_engine_status;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};
use tokio::sync::{Mutex, Notify, Semaphore};

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve app_data_dir");
            let default_save_dir = app
                .path()
                .video_dir()
                .map(|p| p.join("StreamVault"))
                .unwrap_or_else(|_| app_data_dir.join("Recordings"));

            let _ = std::fs::create_dir_all(&default_save_dir);

            let db_path = app_data_dir.join("streamvault.db");
            let db = Arc::new(Database::open(&db_path).expect("Failed to open SQLite DB"));

            let settings = db
                .load_settings(&default_save_dir.to_string_lossy())
                .expect("Failed to load settings");
            let _ = std::fs::create_dir_all(&settings.save_dir);

            let initial_channels = db.list_channels().unwrap_or_default();
            let mut channel_map: HashMap<String, Channel> = HashMap::new();
            for ch in initial_channels {
                channel_map.insert(ch.id.clone(), ch);
            }

            let settings_arc = Arc::new(RwLock::new(settings.clone()));

            let preview_port = tauri::async_runtime::block_on(async {
                start_preview_server(PreviewServerState {
                    settings: Arc::clone(&settings_arc),
                    db: Arc::clone(&db),
                })
                .await
                .unwrap_or(0)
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
                next_poll_at: Arc::new(Mutex::new(HashMap::new())),
                probe_semaphore: Arc::new(Semaphore::new(4)),
                platform_semaphores: Arc::new(Mutex::new(HashMap::new())),
                preview_port,
                engine_status: Arc::new(RwLock::new(EngineStatus {
                    ..initial_engine
                })),
                wake_notify: Arc::new(Notify::new()),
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
            let quit_item = MenuItem::with_id(app, "quit", "Thoát hẳn", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &toggle_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("StreamVault")
                .show_menu_on_left_click(false);

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }

            tray_builder
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        show_main_window(app);
                    }
                    "toggle_monitor" => {
                        let core = app.state::<Arc<AppCore>>().inner().clone();
                        let updated = {
                            let mut lock = core.settings.write().expect("settings lock");
                            lock.global_monitoring_paused = !lock.global_monitoring_paused;
                            lock.clone()
                        };
                        let _ = core.db.save_settings(&updated);
                        core.emit_state(app);
                        if !updated.global_monitoring_paused {
                            core.wake_notify.notify_one();
                        }
                    }
                    "quit" => {
                        let app_handle = app.clone();
                        let core = app.state::<Arc<AppCore>>().inner().clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = tokio::time::timeout(
                                std::time::Duration::from_secs(12),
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
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            // Start hidden if launched with --minimized
            if start_minimized {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }

            // Spawn background monitor loop
            spawn_monitor_loop(core, app.handle().clone());

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let core = window.state::<Arc<AppCore>>();
                let minimize_to_tray = {
                    core.settings
                        .read()
                        .expect("settings lock")
                        .minimize_to_tray
                };
                if minimize_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_state,
            commands::get_supported_platforms,
            commands::add_channel,
            commands::add_channels_bulk,
            commands::update_channel,
            commands::delete_channel,
            commands::check_channel_now,
            commands::stop_channel_recording,
            commands::resume_channel_recording,
            commands::list_recordings,
            commands::delete_recording,
            commands::open_recording_in_folder,
            commands::update_settings,
            commands::toggle_global_monitoring,
            commands::refresh_engine_status,
            commands::download_or_update_ytdlp_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
