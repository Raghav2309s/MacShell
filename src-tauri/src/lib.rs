mod controls;
mod genie;
mod media;
mod metrics;
mod pinned;
mod screenshot;
mod system_integration;
mod win32;

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, RunEvent, Size,
    WindowEvent,
};
use tauri_plugin_dialog::DialogExt;

const MENUBAR_HEIGHT: u32 = 34;

static CC_LAST_BLUR_HIDE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

fn cc_last_blur_hide() -> &'static Mutex<Option<Instant>> {
    CC_LAST_BLUR_HIDE.get_or_init(|| Mutex::new(None))
}

#[tauri::command]
fn launch_app(path: String) -> Result<(), String> {
    win32::spawn_app(&path)
}

#[tauri::command]
fn set_menubar_height(app: AppHandle, height: u32) -> Result<(), String> {
    let window = app
        .get_webview_window("menubar")
        .ok_or_else(|| "menubar window not found".to_string())?;

    let clamped_height = height.clamp(MENUBAR_HEIGHT, 420);
    if let Ok(Some(monitor)) = window
        .current_monitor()
        .or_else(|_| window.primary_monitor())
    {
        let scale_factor = monitor.scale_factor();
        let width = monitor.size().width;
        let phys_height = (clamped_height as f64 * scale_factor).round() as u32;
        window
            .set_size(Size::Physical(PhysicalSize::new(width, phys_height)))
            .map_err(|e| format!("Failed to resize menubar window: {e}"))?;
    }

    Ok(())
}

fn position_menubar_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.primary_monitor()? {
        Some(m) => Some(m),
        None => window.current_monitor()?,
    };

    if let Some(monitor) = monitor {
        let scale_factor = monitor.scale_factor();
        let monitor_pos = monitor.position();
        let monitor_size = monitor.size();
        let bar_height = (MENUBAR_HEIGHT as f64 * scale_factor).round() as u32;

        window.set_position(Position::Physical(PhysicalPosition::new(
            monitor_pos.x,
            monitor_pos.y,
        )))?;
        window.set_size(Size::Physical(PhysicalSize::new(
            monitor_size.width,
            bar_height,
        )))?;
    }

    Ok(())
}

fn position_control_center_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.primary_monitor()? {
        Some(m) => Some(m),
        None => window.current_monitor()?,
    };

    if let Some(monitor) = monitor {
        let scale_factor = monitor.scale_factor();
        let monitor_pos = monitor.position();
        let monitor_size = monitor.size();

        let cc_width = (340.0 * scale_factor).round() as i32;
        let cc_height = (480.0 * scale_factor).round() as u32;
        let right_margin = (12.0 * scale_factor).round() as i32;
        let top_y = monitor_pos.y + (38.0 * scale_factor).round() as i32;
        let x = monitor_pos.x + monitor_size.width as i32 - cc_width - right_margin;

        window.set_size(Size::Physical(PhysicalSize::new(cc_width as u32, cc_height)))?;
        window.set_position(Position::Physical(PhysicalPosition::new(x, top_y)))?;
    }

    Ok(())
}

fn position_widgets_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.primary_monitor()? {
        Some(m) => Some(m),
        None => window.current_monitor()?,
    };

    if let Some(monitor) = monitor {
        let scale_factor = monitor.scale_factor();
        let monitor_pos = monitor.position();
        let work_area = monitor.work_area();

        let x = monitor_pos.x + (16.0 * scale_factor).round() as i32;
        let y = monitor_pos.y + (48.0 * scale_factor).round() as i32;
        let width = (320.0 * scale_factor).round() as u32;
        let max_height = (work_area.position.y + work_area.size.height as i32
            - y
            - (16.0 * scale_factor).round() as i32)
            .max(360) as u32;
        let height = ((680.0 * scale_factor).round() as u32).min(max_height);

        window.set_size(Size::Physical(PhysicalSize::new(width, height)))?;
        window.set_position(Position::Physical(PhysicalPosition::new(x, y)))?;
        let _ = window.set_always_on_bottom(true);
    }

    Ok(())
}

#[tauri::command]
fn toggle_control_center(app: AppHandle) -> Result<bool, String> {
    let window = app
        .get_webview_window("control-center")
        .ok_or_else(|| "control-center window not found".to_string())?;

    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return Ok(false);
    }

    // Avoid reopening immediately if blur auto-hide just hid it from clicking the MenuBar toggle.
    if let Ok(mut guard) = cc_last_blur_hide().lock() {
        if let Some(hidden_at) = guard.take() {
            if hidden_at.elapsed() < Duration::from_millis(220) {
                return Ok(false);
            }
        }
    }

    position_control_center_window(&window)
        .map_err(|e| format!("Failed to position control-center: {e}"))?;
    window
        .show()
        .map_err(|e| format!("Failed to show control-center: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit("control-center-opened", ());
    Ok(true)
}

#[tauri::command]
fn hide_control_center(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("control-center") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
fn toggle_widgets(app: AppHandle) -> Result<bool, String> {
    let window = app
        .get_webview_window("widgets")
        .ok_or_else(|| "widgets window not found".to_string())?;

    if window.is_visible().unwrap_or(true) {
        let _ = window.hide();
        Ok(false)
    } else {
        let _ = position_widgets_window(&window);
        let _ = window.show();
        Ok(true)
    }
}

#[tauri::command]
fn toggle_dock(app: AppHandle) -> Result<(), String> {
    toggle_dock_visibility(&app);
    Ok(())
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    system_integration::cleanup_appbar();
    app.exit(0);
}

fn position_dock_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.current_monitor()? {
        Some(m) => Some(m),
        None => window.primary_monitor()?,
    };

    if let Some(monitor) = monitor {
        let scale_factor = monitor.scale_factor();
        let monitor_pos = monitor.position();
        let work_area = monitor.work_area();

        let window_size = match window.outer_size() {
            Ok(size) if size.width > 0 && size.height > 0 => size,
            _ => PhysicalSize::new(
                (820.0 * scale_factor).round() as u32,
                (120.0 * scale_factor).round() as u32,
            ),
        };

        let menubar_bottom = monitor_pos.y + (MENUBAR_HEIGHT as f64 * scale_factor).round() as i32;
        let top_safe_y = work_area.position.y.max(menubar_bottom);
        let bottom_offset = (10.0 * scale_factor).round() as i32;

        let x =
            work_area.position.x + ((work_area.size.width as i32 - window_size.width as i32) / 2);
        let desired_y = work_area.position.y + work_area.size.height as i32
            - window_size.height as i32
            - bottom_offset;
        let y = desired_y.max(top_safe_y);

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
    let toggle_widgets_item =
        MenuItemBuilder::with_id("toggle_widgets", "Show/Hide Widgets").build(app)?;
    let pin_item = MenuItemBuilder::with_id("pin_app", "Pin App").build(app)?;

    let start_checked = system_integration::is_start_with_windows_enabled();
    let start_with_windows_item =
        CheckMenuItemBuilder::with_id("start_with_windows", "Start with Windows")
            .checked(start_checked)
            .build(app)?;

    let reserve_checked = system_integration::load_reserve_menubar_pref(app.handle());
    let reserve_menubar_item =
        CheckMenuItemBuilder::with_id("reserve_menubar_space", "Reserve Top Menu Bar Space")
            .checked(reserve_checked)
            .build(app)?;

    let quit_item = MenuItemBuilder::with_id("quit", "Quit MacShell").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&toggle_item)
        .item(&toggle_widgets_item)
        .item(&pin_item)
        .separator()
        .item(&start_with_windows_item)
        .item(&reserve_menubar_item)
        .separator()
        .item(&quit_item)
        .build()?;

    let start_item_handle = start_with_windows_item.clone();
    let reserve_item_handle = reserve_menubar_item.clone();

    let mut tray_builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("MacShell")
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "toggle_dock" => toggle_dock_visibility(app),
            "toggle_widgets" => {
                let _ = toggle_widgets(app.clone());
            }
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
            "start_with_windows" => {
                let next = !system_integration::is_start_with_windows_enabled();
                if let Ok(applied) = system_integration::set_start_with_windows(next) {
                    let _ = start_item_handle.set_checked(applied);
                }
            }
            "reserve_menubar_space" => {
                let current = system_integration::load_reserve_menubar_pref(app);
                let applied = system_integration::set_appbar_reservation(app, !current);
                let _ = reserve_item_handle.set_checked(applied);
                if let Some(main_win) = app.get_webview_window("main") {
                    let _ = position_dock_window(&main_win);
                }
                if let Some(widgets_win) = app.get_webview_window("widgets") {
                    let _ = position_widgets_window(&widgets_win);
                }
            }
            "quit" => {
                system_integration::cleanup_appbar();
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
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Some(menubar_window) = app.get_webview_window("menubar") {
                position_menubar_window(&menubar_window)?;
                if system_integration::load_reserve_menubar_pref(app.handle()) {
                    system_integration::set_appbar_reservation(app.handle(), true);
                }
            }
            if let Some(main_window) = app.get_webview_window("main") {
                position_dock_window(&main_window)?;
            }
            if let Some(widgets_window) = app.get_webview_window("widgets") {
                position_widgets_window(&widgets_window)?;
            }
            if let Some(cc_window) = app.get_webview_window("control-center") {
                let _ = position_control_center_window(&cc_window);
                let cc_clone = cc_window.clone();
                cc_window.on_window_event(move |event| {
                    if let WindowEvent::Focused(false) = event {
                        if cc_clone.is_visible().unwrap_or(false) {
                            if let Ok(mut guard) = cc_last_blur_hide().lock() {
                                *guard = Some(Instant::now());
                            }
                            let _ = cc_clone.hide();
                        }
                    }
                });
            }
            setup_tray(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            launch_app,
            set_menubar_height,
            toggle_control_center,
            hide_control_center,
            toggle_widgets,
            toggle_dock,
            quit_app,
            win32::get_exe_icon,
            win32::get_running_apps,
            win32::focus_or_launch_app,
            pinned::get_pinned_apps,
            pinned::add_pinned_app,
            pinned::remove_pinned_app,
            metrics::get_system_metrics,
            metrics::get_active_app_name,
            controls::get_control_center_state,
            controls::set_volume,
            controls::set_muted,
            controls::set_brightness,
            controls::set_dark_mode,
            controls::open_settings_page,
            media::get_media_info,
            media::media_control,
            screenshot::start_screenshot_overlay,
            screenshot::cancel_screenshot_overlay,
            screenshot::hide_screenshot_preview,
            screenshot::open_screenshot_file,
            screenshot::capture_screen_region,
            genie::dock_or_minimize_app,
            genie::minimize_active_window,
            genie::finish_genie_minimize
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|_app_handle, event| {
        if let RunEvent::Exit = event {
            system_integration::cleanup_appbar();
        }
    });
}
