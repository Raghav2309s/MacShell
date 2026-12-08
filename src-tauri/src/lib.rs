mod controls;
mod genie;
mod media;
mod metrics;
mod pinned;
mod screenshot;
mod system_integration;
mod win32;

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, RunEvent, Size,
    WindowEvent,
};
use tauri_plugin_dialog::DialogExt;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::ABN_POSCHANGED;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC, WM_DISPLAYCHANGE,
    WM_SETTINGCHANGE, WNDPROC,
};

const MENUBAR_HEIGHT: u32 = 34;

static CC_LAST_BLUR_HIDE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
static SMART_AUTO_HIDE_ENABLED: AtomicBool = AtomicBool::new(true);
static DOCK_CURRENTLY_HIDDEN: AtomicBool = AtomicBool::new(false);
static DOCK_REVEALED_BY_HOVER: AtomicBool = AtomicBool::new(false);
static DOCK_MENU_OPEN: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
static ORIGINAL_MENUBAR_WNDPROC: AtomicIsize = AtomicIsize::new(0);
#[cfg(target_os = "windows")]
static MENUBAR_APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
#[cfg(target_os = "windows")]
static REPOSITION_PENDING: AtomicBool = AtomicBool::new(false);

fn cc_last_blur_hide() -> &'static Mutex<Option<Instant>> {
    CC_LAST_BLUR_HIDE.get_or_init(|| Mutex::new(None))
}

#[tauri::command]
fn launch_app(path: String) -> Result<(), String> {
    win32::spawn_app(&path)
}

#[tauri::command]
fn set_dock_menu_open(open: bool) {
    DOCK_MENU_OPEN.store(open, Ordering::SeqCst);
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

fn reposition_all_shell_windows(app: &AppHandle) {
    if system_integration::load_reserve_menubar_pref(app) {
        system_integration::set_appbar_reservation(app, true);
    }
    if let Some(menubar_win) = app.get_webview_window("menubar") {
        let _ = position_menubar_window(&menubar_win);
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = position_dock_window(&main_win);
    }
    if let Some(widgets_win) = app.get_webview_window("widgets") {
        let _ = position_widgets_window(&widgets_win);
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn menubar_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let is_work_area_event = msg == WM_SETTINGCHANGE
        || msg == WM_DISPLAYCHANGE
        || (msg == system_integration::APPBAR_CALLBACK_MSG && wparam.0 == ABN_POSCHANGED as usize);

    if is_work_area_event && !system_integration::is_updating_appbar() {
        if !REPOSITION_PENDING.swap(true, Ordering::SeqCst) {
            if let Some(app) = MENUBAR_APP_HANDLE.get() {
                let app_clone = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(80));
                    REPOSITION_PENDING.store(false, Ordering::SeqCst);
                    let app_inner = app_clone.clone();
                    let _ = app_clone.run_on_main_thread(move || {
                        reposition_all_shell_windows(&app_inner);
                    });
                });
            } else {
                REPOSITION_PENDING.store(false, Ordering::SeqCst);
            }
        }
    }

    let prev = ORIGINAL_MENUBAR_WNDPROC.load(Ordering::SeqCst);
    if prev != 0 {
        let prev_fn: WNDPROC = unsafe { std::mem::transmute(prev) };
        unsafe { CallWindowProcW(prev_fn, hwnd, msg, wparam, lparam) }
    } else {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(target_os = "windows")]
fn install_menubar_wndproc(app: &AppHandle, menubar_win: &tauri::WebviewWindow) {
    let _ = MENUBAR_APP_HANDLE.set(app.clone());
    if let Ok(hwnd) = menubar_win.hwnd() {
        let prev = unsafe {
            SetWindowLongPtrW(
                HWND(hwnd.0),
                GWLP_WNDPROC,
                menubar_subclass_proc as *const () as isize,
            )
        };
        if prev != 0 {
            ORIGINAL_MENUBAR_WNDPROC.store(prev, Ordering::SeqCst);
        }
    }
}

#[cfg(target_os = "windows")]
fn update_dock_auto_hide_state(app: &AppHandle) {
    let Some(main_win) = app.get_webview_window("main") else {
        return;
    };
    if !main_win.is_visible().unwrap_or(true) {
        return;
    }

    if !SMART_AUTO_HIDE_ENABLED.load(Ordering::SeqCst) {
        DOCK_REVEALED_BY_HOVER.store(false, Ordering::SeqCst);
        if DOCK_CURRENTLY_HIDDEN.swap(false, Ordering::SeqCst) {
            let _ = main_win.set_ignore_cursor_events(false);
            let _ = main_win.emit("dock-autohide-changed", false);
        }
        return;
    }

    let monitor = main_win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| main_win.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };

    let sf = monitor.scale_factor();
    let monitor_pos = monitor.position();
    let monitor_size = monitor.size();
    let monitor_bottom = monitor_pos.y + monitor_size.height as i32;

    let dock_pos = main_win
        .outer_position()
        .unwrap_or(PhysicalPosition::new(0, 0));
    let dock_size = main_win
        .outer_size()
        .unwrap_or(PhysicalSize::new(820, 120));

    let dock_left = dock_pos.x;
    let dock_top = dock_pos.y;
    let dock_right = dock_pos.x + dock_size.width as i32;
    let dock_bottom = dock_pos.y + dock_size.height as i32;

    let pill_top = dock_top + (36.0 * sf).round() as i32;
    let overlapped = win32::has_window_overlapping_rect(dock_left, pill_top, dock_right, dock_bottom);

    let bottom_trigger_px = (4.0 * sf).round().max(4.0) as i32;
    let cursor = win32::get_cursor_pos();

    let (at_bottom_edge, inside_dock) = match cursor {
        Some((cx, cy)) => {
            let bottom_hit = cy >= monitor_bottom - bottom_trigger_px
                && cx >= monitor_pos.x
                && cx <= monitor_pos.x + monitor_size.width as i32;
            let in_dock = cx >= dock_left && cx <= dock_right && cy >= dock_top && cy <= dock_bottom;
            (bottom_hit, in_dock)
        }
        None => (false, false),
    };

    let should_hide = if DOCK_MENU_OPEN.load(Ordering::SeqCst) {
        false
    } else if at_bottom_edge {
        DOCK_REVEALED_BY_HOVER.store(true, Ordering::SeqCst);
        false
    } else if DOCK_REVEALED_BY_HOVER.load(Ordering::SeqCst) {
        if inside_dock {
            false
        } else {
            DOCK_REVEALED_BY_HOVER.store(false, Ordering::SeqCst);
            overlapped
        }
    } else {
        overlapped
    };

    let was_hidden = DOCK_CURRENTLY_HIDDEN.swap(should_hide, Ordering::SeqCst);
    if was_hidden != should_hide {
        let _ = main_win.set_ignore_cursor_events(should_hide);
        let _ = main_win.emit("dock-autohide-changed", should_hide);
    }
}

#[cfg(target_os = "windows")]
fn start_window_guard_thread(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(140));

        if let Some(menubar_win) = app.get_webview_window("menubar") {
            if menubar_win.is_visible().unwrap_or(true) {
                if let Ok(Some(monitor)) = menubar_win
                    .primary_monitor()
                    .or_else(|_| menubar_win.current_monitor())
                {
                    let sf = monitor.scale_factor();
                    let pos = monitor.position();
                    let size = monitor.size();
                    let min_top_y = pos.y + (MENUBAR_HEIGHT as f64 * sf).round() as i32;
                    win32::clamp_windows_below_menubar(
                        pos.x,
                        pos.y,
                        size.width as i32,
                        size.height as i32,
                        min_top_y,
                    );
                }
            }
        }

        update_dock_auto_hide_state(&app);
    });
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
            DOCK_CURRENTLY_HIDDEN.store(false, Ordering::SeqCst);
            let _ = window.set_ignore_cursor_events(false);
            let _ = position_dock_window(&window);
            let _ = window.show();
            let _ = window.set_focus();
            let _ = window.emit("dock-autohide-changed", false);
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

    let smart_hide_checked = system_integration::load_smart_auto_hide_pref(app.handle());
    SMART_AUTO_HIDE_ENABLED.store(smart_hide_checked, Ordering::SeqCst);
    let smart_autohide_item =
        CheckMenuItemBuilder::with_id("smart_auto_hide_dock", "Smart Auto-Hide Dock")
            .checked(smart_hide_checked)
            .build(app)?;

    let quit_item = MenuItemBuilder::with_id("quit", "Quit MacShell").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&toggle_item)
        .item(&toggle_widgets_item)
        .item(&pin_item)
        .separator()
        .item(&start_with_windows_item)
        .item(&reserve_menubar_item)
        .item(&smart_autohide_item)
        .separator()
        .item(&quit_item)
        .build()?;

    let start_item_handle = start_with_windows_item.clone();
    let reserve_item_handle = reserve_menubar_item.clone();
    let smart_hide_handle = smart_autohide_item.clone();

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
                reposition_all_shell_windows(app);
            }
            "smart_auto_hide_dock" => {
                let current = SMART_AUTO_HIDE_ENABLED.load(Ordering::SeqCst);
                let applied = system_integration::set_smart_auto_hide_pref(app, !current);
                SMART_AUTO_HIDE_ENABLED.store(applied, Ordering::SeqCst);
                let _ = smart_hide_handle.set_checked(applied);
                if !applied {
                    if let Some(main_win) = app.get_webview_window("main") {
                        DOCK_CURRENTLY_HIDDEN.store(false, Ordering::SeqCst);
                        let _ = main_win.set_ignore_cursor_events(false);
                        let _ = main_win.emit("dock-autohide-changed", false);
                    }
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
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        system_integration::cleanup_appbar();
        prev_hook(info);
    }));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Some(menubar_window) = app.get_webview_window("menubar") {
                position_menubar_window(&menubar_window)?;
                if system_integration::load_reserve_menubar_pref(app.handle()) {
                    system_integration::set_appbar_reservation(app.handle(), true);
                }
                #[cfg(target_os = "windows")]
                install_menubar_wndproc(app.handle(), &menubar_window);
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
            #[cfg(target_os = "windows")]
            start_window_guard_thread(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            launch_app,
            set_dock_menu_open,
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
