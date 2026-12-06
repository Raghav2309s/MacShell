mod pinned;
mod win32;

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, Position};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
fn launch_app(path: String) -> Result<(), String> {
    win32::spawn_app(&path)
}

fn position_dock_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.current_monitor()? {
        Some(m) => Some(m),
        None => window.primary_monitor()?,
    };

    if let Some(monitor) = monitor {
        let scale_factor = monitor.scale_factor();
        let work_area = monitor.work_area();

        let window_size = match window.outer_size() {
            Ok(size) if size.width > 0 && size.height > 0 => size,
            _ => PhysicalSize::new(
                (820.0 * scale_factor).round() as u32,
                (120.0 * scale_factor).round() as u32,
            ),
        };

        let bottom_offset = (10.0 * scale_factor).round() as i32;
        let x =
            work_area.position.x + ((work_area.size.width as i32 - window_size.width as i32) / 2);
        let y = work_area.position.y + work_area.size.height as i32
            - window_size.height as i32
            - bottom_offset;

        window.set_position(Position::Physical(PhysicalPosition::new(x, y)))?;
    }

    Ok(())
}

fn toggle_dock_visibility(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let is_visible = window.is_visible().unwrap_or(true);
        if is_visible {
            let _ = window.hide();
        } else {
            let _ = position_dock_window(&window);
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let toggle_item = MenuItemBuilder::with_id("toggle_dock", "Show/Hide Dock").build(app)?;
    let pin_item = MenuItemBuilder::with_id("pin_app", "Pin App").build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Quit MacShell").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&toggle_item)
        .item(&pin_item)
        .separator()
        .item(&quit_item)
        .build()?;

    let mut tray_builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("MacShell")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle_dock" => toggle_dock_visibility(app),
            "pin_app" => {
                let app_handle = app.clone();
                app.dialog()
                    .file()
                    .set_title("Pin Application to MacShell")
                    .add_filter("Executable Files", &["exe"])
                    .pick_file(move |file_path| {
                        if let Some(fp) = file_path {
                            if let Ok(path_buf) = fp.into_path() {
                                let name = path_buf
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| "Pinned App".to_string());
                                let path_str = path_buf.to_string_lossy().to_string();
                                let _ = pinned::add_pinned_app_internal(
                                    &app_handle,
                                    name,
                                    path_str,
                                );
                            }
                        }
                    });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_dock_visibility(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        tray_builder = tray_builder.icon(icon.clone());
    }

    tray_builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                position_dock_window(&window)?;
            }
            setup_tray(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            launch_app,
            win32::get_exe_icon,
            win32::get_running_apps,
            win32::focus_or_launch_app,
            pinned::get_pinned_apps,
            pinned::add_pinned_app,
            pinned::remove_pinned_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
