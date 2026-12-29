mod adb;
mod discovery;
mod effects;
mod gopro;
mod installer;
mod sender;
#[cfg(target_os = "windows")]
mod standby;
mod transform;
mod updater;
mod webcam;

#[cfg(target_os = "windows")]
#[path = "vc_windows.rs"]
mod vc;

#[cfg(target_os = "linux")]
#[path = "vc_linux.rs"]
mod vc;

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn SetProcessWorkingSetSize(
        hProcess: isize,
        dwMinimumWorkingSetSize: usize,
        dwMaximumWorkingSetSize: usize,
    ) -> i32;
}

fn trim_working_set() {
    #[cfg(target_os = "windows")]
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[tauri::command]
fn set_close_to_tray(enabled: bool) {
    CLOSE_TO_TRAY.store(enabled, Ordering::Relaxed);
}

#[tauri::command]
fn hide_to_tray(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
        sender::set_window_visible(false);
        sender::set_window_focused(false);
        trim_working_set();
    }
}

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        sender::set_window_visible(true);
        sender::set_window_focused(true);
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let show_item = MenuItemBuilder::with_id("show", "Открыть Zekam").build(app)?;
            let hide_item = MenuItemBuilder::with_id("hide", "Свернуть в трей").build(app)?;
            let freeze_item = MenuItemBuilder::with_id("freeze", "Стоп-кадр").build(app)?;
            let quit_item = MenuItemBuilder::with_id("quit", "Выход").build(app)?;

            let tray_menu = MenuBuilder::new(app)
                .items(&[&show_item, &hide_item, &freeze_item, &quit_item])
                .build()?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("Zekam")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main_window(app),
                    "hide" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.hide();
                            sender::set_window_visible(false);
                            sender::set_window_focused(false);
                            trim_working_set();
                        }
                    }
                    "freeze" => {
                        let next = !transform::is_frozen();
                        transform::set_frozen_internal(next);
                        let _ = app.emit("freeze-changed", next);
                    }
                    "quit" => {
                        sender::stop_sender();
                        #[cfg(target_os = "windows")]
                        vc::stop_cam_internal();
                        app.exit(0);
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
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            if win.is_visible().unwrap_or(false) {
                                let _ = win.hide();
                                sender::set_window_visible(false);
                                sender::set_window_focused(false);
                            } else {
                                show_main_window(app);
                            }
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app)?;
            discovery::start_udp_discovery(app.handle().clone());
            effects::start_soundfx_server(app.handle().clone());
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(4));
                trim_working_set();
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    if CLOSE_TO_TRAY.load(Ordering::Relaxed) {
                        api.prevent_close();
                        let _ = window.hide();
                        sender::set_window_visible(false);
                        sender::set_window_focused(false);
                        trim_working_set();
                    } else {
                        sender::stop_sender();
                        #[cfg(target_os = "windows")]
                        vc::stop_cam_internal();
                    }
                }
                WindowEvent::Focused(focused) => {
                    sender::set_window_focused(*focused);
                    if *focused {
                        sender::set_window_visible(true);
                    }
                }
                WindowEvent::Resized(size) => {
                    if size.width == 0 || size.height == 0 {
                        sender::set_window_visible(false);
                        sender::set_window_focused(false);
                    } else if window.is_visible().unwrap_or(true) {
                        sender::set_window_visible(true);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            installer::init_installer,
            installer::check_virtual_cam_registered,
            installer::check_betterdiscord_plugin,
            installer::install_betterdiscord_plugin,
            installer::reinstall_driver,
            adb::adb_get_devices,
            adb::adb_connect_device,
            adb::adb_restart_server,
            discovery::get_discovered_phones,
            discovery::scan_wifi_phones,
            webcam::list_local_webcams,
            gopro::discover_gopro_cameras,
            gopro::gopro_start_webcam,
            gopro::gopro_stop_webcam,
            gopro::gopro_set_fov,
            gopro::gopro_check_firewall,
            gopro::gopro_allow_firewall,
            vc::init_cam,
            vc::get_virtual_cam_name,
            vc::rename_virtual_cam,
            sender::set_hw_decode_enabled,
            sender::set_preview_enabled,
            sender::get_preview_enabled,
            sender::set_preview_fps,
            sender::get_pc_debug_log,
            sender::run_pc_benchmark,
            sender::start_sender,
            sender::stop_sender,
            transform::set_transform_config,
            transform::get_transform_config,
            transform::set_freeze_frame,
            effects::set_effects_config,
            effects::trigger_sound_effect,
            updater::check_pc_update,
            updater::install_pc_update,
            set_close_to_tray,
            hide_to_tray,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
