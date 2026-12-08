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
use tauri::menu::{CheckMenuItem, CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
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

// Dock state
static SMART_AUTO_HIDE_ENABLED: AtomicBool = AtomicBool::new(true);
static DOCK_CURRENTLY_HIDDEN: AtomicBool = AtomicBool::new(false);
static DOCK_REVEALED_BY_HOVER: AtomicBool = AtomicBool::new(false);
static DOCK_MENU_OPEN: AtomicBool = AtomicBool::new(false);
static DOCK_IGNORING_CURSOR: AtomicBool = AtomicBool::new(false);
static DOCK_INTERACTIVE_RECT: OnceLock<Mutex<Option<(f64, f64, f64, f64)>>> = OnceLock::new();

// MenuBar auto-hide state
static AUTO_HIDE_MENUBAR_ENABLED: AtomicBool = AtomicBool::new(true);
static MENUBAR_CURRENTLY_HIDDEN: AtomicBool = AtomicBool::new(false);
static MENUBAR_OVERLAY_OPEN: AtomicBool = AtomicBool::new(false);
static MENUBAR_IGNORING_CURSOR: AtomicBool = AtomicBool::new(false);

// Widgets state
static WIDGETS_EDIT_MODE: AtomicBool = AtomicBool::new(false);
static WIDGETS_IGNORING_CURSOR: AtomicBool = AtomicBool::new(false);
static WIDGET_INTERACTIVE_RECTS: OnceLock<Mutex<Vec<(f64, f64, f64, f64)>>> = OnceLock::new();

// Tray menu check-item handles for live sync with Settings window
static TRAY_START_ITEM: OnceLock<CheckMenuItem<tauri::Wry>> = OnceLock::new();
static TRAY_RESERVE_ITEM: OnceLock<CheckMenuItem<tauri::Wry>> = OnceLock::new();
static TRAY_SMART_HIDE_ITEM: OnceLock<CheckMenuItem<tauri::Wry>> = OnceLock::new();

#[cfg(target_os = "windows")]
static ORIGINAL_MENUBAR_WNDPROC: AtomicIsize = AtomicIsize::new(0);
#[cfg(target_os = "windows")]
static MENUBAR_APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
#[cfg(target_os = "windows")]
static REPOSITION_PENDING: AtomicBool = AtomicBool::new(false);

fn cc_last_blur_hide() -> &'static Mutex<Option<Instant>> {
    CC_LAST_BLUR_HIDE.get_or_init(|| Mutex::new(None))
}

fn dock_interactive_rect() -> &'static Mutex<Option<(f64, f64, f64, f64)>> {
    DOCK_INTERACTIVE_RECT.get_or_init(|| Mutex::new(None))
}

fn widget_interactive_rects() -> &'static Mutex<Vec<(f64, f64, f64, f64)>> {
    WIDGET_INTERACTIVE_RECTS.get_or_init(|| Mutex::new(Vec::new()))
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
fn set_menubar_overlay_open(open: bool) {
    MENUBAR_OVERLAY_OPEN.store(open, Ordering::SeqCst);
}

#[tauri::command]
fn report_dock_interactive_rect(left: f64, top: f64, right: f64, bottom: f64) {
    if let Ok(mut guard) = dock_interactive_rect().lock() {
        *guard = Some((left, top, right, bottom));
    }
}

#[tauri::command]
fn report_widget_interactive_rects(rects: Vec<[f64; 4]>) {
    if let Ok(mut guard) = widget_interactive_rects().lock() {
        *guard = rects.into_iter().map(|r| (r[0], r[1], r[2], r[3])).collect();
    }
}

#[tauri::command]
fn update_preferences(
    app: AppHandle,
    prefs: system_integration::MacShellPreferences,
) -> Result<system_integration::MacShellPreferences, String> {
    let mut normalized = prefs;
    normalized.dock_icon_size = normalized.dock_icon_size.clamp(32, 64);
    normalized.dock_glass_opacity = normalized.dock_glass_opacity.clamp(5, 80);

    system_integration::save_preferences(&app, &normalized);

    AUTO_HIDE_MENUBAR_ENABLED.store(normalized.auto_hide_menubar, Ordering::SeqCst);
    SMART_AUTO_HIDE_ENABLED.store(normalized.smart_auto_hide_dock, Ordering::SeqCst);
    WIDGETS_EDIT_MODE.store(normalized.widgets_edit_mode, Ordering::SeqCst);

    let should_reserve_appbar = !normalized.auto_hide_menubar && normalized.reserve_menubar_space;
    system_integration::set_appbar_reservation(&app, should_reserve_appbar);

    if let Some(item) = TRAY_RESERVE_ITEM.get() {
        let _ = item.set_checked(normalized.reserve_menubar_space);
    }
    if let Some(item) = TRAY_SMART_HIDE_ITEM.get() {
        let _ = item.set_checked(normalized.smart_auto_hide_dock);
    }

    if !normalized.auto_hide_menubar {
        MENUBAR_CURRENTLY_HIDDEN.store(false, Ordering::SeqCst);
        MENUBAR_IGNORING_CURSOR.store(false, Ordering::SeqCst);
        if let Some(mb) = app.get_webview_window("menubar") {
            let _ = mb.set_ignore_cursor_events(false);
            let _ = mb.emit("menubar-autohide-changed", false);
        }
    }

    if !normalized.smart_auto_hide_dock {
        DOCK_CURRENTLY_HIDDEN.store(false, Ordering::SeqCst);
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.emit("dock-autohide-changed", false);
        }
    }

    reposition_all_shell_windows(&app);
    let _ = app.emit(system_integration::PREFERENCES_UPDATED_EVENT, &normalized);
    Ok(normalized)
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
        let width = (400.0 * scale_factor).round() as u32;
        let max_height = (work_area.position.y + work_area.size.height as i32
            - y
            - (16.0 * scale_factor).round() as i32)
            .max(360) as u32;
        let height = ((720.0 * scale_factor).round() as u32).min(max_height);

        window.set_size(Size::Physical(PhysicalSize::new(width, height)))?;
        window.set_position(Position::Physical(PhysicalPosition::new(x, y)))?;
        let _ = window.set_always_on_bottom(true);
    }

    Ok(())
}

fn position_centered_modal(
    window: &tauri::WebviewWindow,
    logical_w: f64,
    logical_h: f64,
) -> tauri::Result<()> {
    let monitor = match window.primary_monitor()? {
        Some(m) => Some(m),
        None => window.current_monitor()?,
    };

    if let Some(monitor) = monitor {
        let sf = monitor.scale_factor();
        let pos = monitor.position();
        let size = monitor.size();
        let pw = (logical_w * sf).round() as u32;
        let ph = (logical_h * sf).round() as u32;
        let x = pos.x + ((size.width as i32 - pw as i32) / 2);
        let y = pos.y + ((size.height as i32 - ph as i32) / 2);
        window.set_size(Size::Physical(PhysicalSize::new(pw, ph)))?;
        window.set_position(Position::Physical(PhysicalPosition::new(x, y)))?;
    }

    Ok(())
}

#[tauri::command]
fn open_app_library(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("app-library")
        .ok_or_else(|| "app-library window not found".to_string())?;
    let _ = position_centered_modal(&window, 680.0, 500.0);
    window
        .show()
        .map_err(|e| format!("Failed to show app-library: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit("app-library-opened", ());
    Ok(())
}

#[tauri::command]
fn hide_app_library(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("app-library") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
fn open_settings_window(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("settings")
        .ok_or_else(|| "settings window not found".to_string())?;
    let _ = position_centered_modal(&window, 700.0, 520.0);
    window
        .show()
        .map_err(|e| format!("Failed to show settings: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit("settings-opened", ());
    Ok(())
}

#[tauri::command]
fn hide_settings_window(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.hide();
    }
    Ok(())
}

fn reposition_all_shell_windows(app: &AppHandle) {
    let prefs = system_integration::load_preferences(app);
    let should_reserve = !prefs.auto_hide_menubar && prefs.reserve_menubar_space;
    system_integration::set_appbar_reservation(app, should_reserve);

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
fn poll_menubar_autohide(app: &AppHandle, cursor: Option<(i32, i32)>) {
    let Some(mb_win) = app.get_webview_window("menubar") else {
        return;
    };
    if !mb_win.is_visible().unwrap_or(true) {
        return;
    }

    if !AUTO_HIDE_MENUBAR_ENABLED.load(Ordering::SeqCst) {
        if MENUBAR_CURRENTLY_HIDDEN.swap(false, Ordering::SeqCst) {
            let _ = mb_win.emit("menubar-autohide-changed", false);
        }
        if MENUBAR_IGNORING_CURSOR.swap(false, Ordering::SeqCst) {
            let _ = mb_win.set_ignore_cursor_events(false);
        }
        return;
    }

    let cc_visible = app
        .get_webview_window("control-center")
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false);
    let overlay_open = MENUBAR_OVERLAY_OPEN.load(Ordering::SeqCst) || cc_visible;

    let monitor = mb_win
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| mb_win.current_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };

    let sf = monitor.scale_factor();
    let monitor_pos = monitor.position();
    let monitor_size = monitor.size();

    let mb_pos = mb_win
        .outer_position()
        .unwrap_or(PhysicalPosition::new(monitor_pos.x, monitor_pos.y));
    let mb_size = mb_win
        .outer_size()
        .unwrap_or(PhysicalSize::new(monitor_size.width, 34));

    let top_trigger_px = (3.0 * sf).round().max(3.0) as i32;
    let (at_top_edge, inside_mb) = match cursor {
        Some((cx, cy)) => {
            let top_hit = cy <= monitor_pos.y + top_trigger_px
                && cx >= monitor_pos.x
                && cx <= monitor_pos.x + monitor_size.width as i32;
            let in_mb = cx >= mb_pos.x
                && cx <= mb_pos.x + mb_size.width as i32
                && cy >= mb_pos.y
                && cy <= mb_pos.y + mb_size.height as i32;
            (top_hit, in_mb)
        }
        None => (false, false),
    };

    let was_hidden = MENUBAR_CURRENTLY_HIDDEN.load(Ordering::SeqCst);
    let should_hide = if overlay_open || at_top_edge {
        false
    } else if !was_hidden && inside_mb {
        false
    } else {
        true
    };

    if was_hidden != should_hide {
        MENUBAR_CURRENTLY_HIDDEN.store(should_hide, Ordering::SeqCst);
        let _ = mb_win.emit("menubar-autohide-changed", should_hide);
    }

    if MENUBAR_IGNORING_CURSOR.swap(should_hide, Ordering::SeqCst) != should_hide {
        let _ = mb_win.set_ignore_cursor_events(should_hide);
    }
}

#[cfg(target_os = "windows")]
fn poll_dock_state(app: &AppHandle, cursor: Option<(i32, i32)>, check_overlap: bool) {
    let Some(main_win) = app.get_webview_window("main") else {
        return;
    };
    if !main_win.is_visible().unwrap_or(true) {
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
        .unwrap_or(PhysicalSize::new(1024, 260));

    let dock_left = dock_pos.x;
    let dock_top = dock_pos.y;
    let dock_right = dock_pos.x + dock_size.width as i32;
    let dock_bottom = dock_pos.y + dock_size.height as i32;

    let bottom_trigger_px = (4.0 * sf).round().max(4.0) as i32;

    let (at_bottom_edge, inside_interactive_pill) = match cursor {
        Some((cx, cy)) => {
            let bottom_hit = cy >= monitor_bottom - bottom_trigger_px
                && cx >= dock_left
                && cx <= dock_right;

            let lx = (cx - dock_left) as f64 / sf;
            let ly = (cy - dock_top) as f64 / sf;
            let in_pill = dock_interactive_rect()
                .lock()
                .ok()
                .and_then(|g| *g)
                .map(|(l, t, r, b)| lx >= l - 4.0 && lx <= r + 4.0 && ly >= t - 4.0 && ly <= b + 4.0)
                .unwrap_or_else(|| {
                    cy >= dock_bottom - (76.0 * sf) as i32 && cx >= dock_left && cx <= dock_right
                });

            (bottom_hit, in_pill)
        }
        None => (false, false),
    };

    if SMART_AUTO_HIDE_ENABLED.load(Ordering::SeqCst) {
        let overlapped = if check_overlap {
            let pill_top = dock_bottom - (74.0 * sf).round() as i32;
            win32::has_window_overlapping_rect(dock_left, pill_top, dock_right, dock_bottom)
        } else {
            DOCK_CURRENTLY_HIDDEN.load(Ordering::SeqCst)
        };

        let should_hide = if DOCK_MENU_OPEN.load(Ordering::SeqCst) {
            false
        } else if at_bottom_edge {
            DOCK_REVEALED_BY_HOVER.store(true, Ordering::SeqCst);
            false
        } else if DOCK_REVEALED_BY_HOVER.load(Ordering::SeqCst) {
            if inside_interactive_pill {
                false
            } else {
                DOCK_REVEALED_BY_HOVER.store(false, Ordering::SeqCst);
                overlapped
            }
        } else {
            overlapped
        };

        if DOCK_CURRENTLY_HIDDEN.swap(should_hide, Ordering::SeqCst) != should_hide {
            let _ = main_win.emit("dock-autohide-changed", should_hide);
        }
    } else if DOCK_CURRENTLY_HIDDEN.swap(false, Ordering::SeqCst) {
        let _ = main_win.emit("dock-autohide-changed", false);
    }

    let is_hidden = DOCK_CURRENTLY_HIDDEN.load(Ordering::SeqCst);
    let should_ignore_cursor = if is_hidden {
        !at_bottom_edge
    } else {
        !inside_interactive_pill && !DOCK_MENU_OPEN.load(Ordering::SeqCst)
    };

    if DOCK_IGNORING_CURSOR.swap(should_ignore_cursor, Ordering::SeqCst) != should_ignore_cursor {
        let _ = main_win.set_ignore_cursor_events(should_ignore_cursor);
    }
}

#[cfg(target_os = "windows")]
fn poll_widgets_click_through(app: &AppHandle, cursor: Option<(i32, i32)>) {
    let Some(widgets_win) = app.get_webview_window("widgets") else {
        return;
    };
    if !widgets_win.is_visible().unwrap_or(true) {
        return;
    }

    let edit_mode = WIDGETS_EDIT_MODE.load(Ordering::SeqCst);
    let sf = widgets_win
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);

    let w_pos = widgets_win
        .outer_position()
        .unwrap_or(PhysicalPosition::new(16, 48));

    let inside_card = match cursor {
        Some((cx, cy)) => {
            let lx = (cx - w_pos.x) as f64 / sf;
            let ly = (cy - w_pos.y) as f64 / sf;
            if edit_mode {
                let w_size = widgets_win
                    .outer_size()
                    .unwrap_or(PhysicalSize::new(400, 720));
                lx >= 0.0
                    && lx <= w_size.width as f64 / sf
                    && ly >= 0.0
                    && ly <= w_size.height as f64 / sf
            } else {
                widget_interactive_rects()
                    .lock()
                    .ok()
                    .map(|rects| {
                        rects.iter().any(|&(l, t, r, b)| {
                            lx >= l - 2.0 && lx <= r + 2.0 && ly >= t - 2.0 && ly <= b + 2.0
                        })
                    })
                    .unwrap_or(false)
            }
        }
        None => false,
    };

    let should_ignore = !inside_card;
    if WIDGETS_IGNORING_CURSOR.swap(should_ignore, Ordering::SeqCst) != should_ignore {
        let _ = widgets_win.set_ignore_cursor_events(should_ignore);
    }
}

#[cfg(target_os = "windows")]
fn start_window_guard_thread(app: AppHandle) {
    std::thread::spawn(move || {
        let mut tick: u32 = 0;
        loop {
            std::thread::sleep(Duration::from_millis(45));
            tick = tick.wrapping_add(1);

            let cursor = win32::get_cursor_pos();

            poll_menubar_autohide(&app, cursor);
            poll_dock_state(&app, cursor, tick % 3 == 0);
            poll_widgets_click_through(&app, cursor);

            if tick % 6 == 0 && !AUTO_HIDE_MENUBAR_ENABLED.load(Ordering::SeqCst) {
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
            }
        }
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
                (1024.0 * scale_factor).round() as u32,
                (260.0 * scale_factor).round() as u32,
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
            DOCK_IGNORING_CURSOR.store(false, Ordering::SeqCst);
            let _ = window.set_ignore_cursor_events(false);
            let _ = position_dock_window(&window);
            let _ = window.show();
            let _ = window.set_focus();
            let _ = window.emit("dock-autohide-changed", false);
        }
    }
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let prefs = system_integration::load_preferences(app.handle());
    AUTO_HIDE_MENUBAR_ENABLED.store(prefs.auto_hide_menubar, Ordering::SeqCst);
    SMART_AUTO_HIDE_ENABLED.store(prefs.smart_auto_hide_dock, Ordering::SeqCst);
    WIDGETS_EDIT_MODE.store(prefs.widgets_edit_mode, Ordering::SeqCst);

    let toggle_item = MenuItemBuilder::with_id("toggle_dock", "Show/Hide Dock").build(app)?;
    let toggle_widgets_item =
        MenuItemBuilder::with_id("toggle_widgets", "Show/Hide Widgets").build(app)?;
    let pin_item = MenuItemBuilder::with_id("pin_app", "Pin App...").build(app)?;
    let settings_item = MenuItemBuilder::with_id("open_settings", "Settings...").build(app)?;

    let start_checked = system_integration::is_start_with_windows_enabled();
    let start_with_windows_item =
        CheckMenuItemBuilder::with_id("start_with_windows", "Start with Windows")
            .checked(start_checked)
            .build(app)?;

    let reserve_menubar_item =
        CheckMenuItemBuilder::with_id("reserve_menubar_space", "Reserve Top Menu Bar Space")
            .checked(prefs.reserve_menubar_space)
            .build(app)?;

    let smart_autohide_item =
        CheckMenuItemBuilder::with_id("smart_auto_hide_dock", "Smart Auto-Hide Dock")
            .checked(prefs.smart_auto_hide_dock)
            .build(app)?;

    let quit_item = MenuItemBuilder::with_id("quit", "Quit MacShell").build(app)?;

    let _ = TRAY_START_ITEM.set(start_with_windows_item.clone());
    let _ = TRAY_RESERVE_ITEM.set(reserve_menubar_item.clone());
    let _ = TRAY_SMART_HIDE_ITEM.set(smart_autohide_item.clone());

    let menu = MenuBuilder::new(app)
        .item(&toggle_item)
        .item(&toggle_widgets_item)
        .item(&pin_item)
        .item(&settings_item)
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
            "open_settings" => {
                let _ = open_settings_window(app.clone());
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
                let mut current_prefs = system_integration::load_preferences(app);
                current_prefs.reserve_menubar_space = !current_prefs.reserve_menubar_space;
                let _ = reserve_item_handle.set_checked(current_prefs.reserve_menubar_space);
                let _ = update_preferences(app.clone(), current_prefs);
            }
            "smart_auto_hide_dock" => {
                let current = SMART_AUTO_HIDE_ENABLED.load(Ordering::SeqCst);
                let applied = system_integration::set_smart_auto_hide_pref(app, !current);
                SMART_AUTO_HIDE_ENABLED.store(applied, Ordering::SeqCst);
                let _ = smart_hide_handle.set_checked(applied);
                if !applied {
                    if let Some(main_win) = app.get_webview_window("main") {
                        DOCK_CURRENTLY_HIDDEN.store(false, Ordering::SeqCst);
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
            let prefs = system_integration::load_preferences(app.handle());
            if let Some(menubar_window) = app.get_webview_window("menubar") {
                position_menubar_window(&menubar_window)?;
                if !prefs.auto_hide_menubar && prefs.reserve_menubar_space {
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
            set_menubar_overlay_open,
            report_dock_interactive_rect,
            report_widget_interactive_rects,
            update_preferences,
            set_menubar_height,
            toggle_control_center,
            hide_control_center,
            toggle_widgets,
            toggle_dock,
            open_app_library,
            hide_app_library,
            open_settings_window,
            hide_settings_window,
            quit_app,
            system_integration::get_preferences,
            system_integration::get_start_with_windows,
            system_integration::toggle_start_with_windows,
            win32::get_exe_icon,
            win32::get_running_apps,
            win32::focus_or_launch_app,
            win32::get_window_preview,
            win32::close_app_window,
            win32::scan_installed_apps,
            win32::resolve_process_candidates,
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
