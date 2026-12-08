mod controls;
mod genie;
mod media;
mod metrics;
mod notifications;
mod pinned;
mod quicklook;
mod screenshot;
mod spotlight;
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
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    VK_LBUTTON, VK_OEM_3, VK_SPACE, VK_UP,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::ABN_POSCHANGED;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GetMessageW, SetWindowLongPtrW, GWLP_WNDPROC, MSG,
    WM_DISPLAYCHANGE, WM_HOTKEY, WM_SETTINGCHANGE, WNDPROC,
};

const MENUBAR_HEIGHT: u32 = 34;
const SPOTLIGHT_HOTKEY_ID: i32 = 1001;
const MISSION_CONTROL_HOTKEY_ID: i32 = 1002;
const SWITCHER_HOTKEY_ID: i32 = 1003;

static CC_LAST_BLUR_HIDE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
static SPOTLIGHT_LAST_BLUR_HIDE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
static NOTIFICATION_DRAWER_LAST_BLUR_HIDE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
static MISSION_CONTROL_LAST_BLUR_HIDE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
static MISSION_CONTROL_ACTIVE_MODE: OnceLock<Mutex<String>> = OnceLock::new();

// Dock state
static SMART_AUTO_HIDE_ENABLED: AtomicBool = AtomicBool::new(true);
static DOCK_CURRENTLY_HIDDEN: AtomicBool = AtomicBool::new(false);
static DOCK_REVEALED_BY_HOVER: AtomicBool = AtomicBool::new(false);
static DOCK_MENU_OPEN: AtomicBool = AtomicBool::new(false);
static DOCK_IGNORING_CURSOR: AtomicBool = AtomicBool::new(false);
static DOCK_INTERACTIVE_RECT: OnceLock<Mutex<Option<(f64, f64, f64, f64)>>> = OnceLock::new();

// MenuBar auto-hide state with 350ms leave grace period
static AUTO_HIDE_MENUBAR_ENABLED: AtomicBool = AtomicBool::new(true);
static MENUBAR_CURRENTLY_HIDDEN: AtomicBool = AtomicBool::new(false);
static MENUBAR_OVERLAY_OPEN: AtomicBool = AtomicBool::new(false);
static MENUBAR_IGNORING_CURSOR: AtomicBool = AtomicBool::new(false);
static MENUBAR_LEAVE_SINCE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

// Widgets state (full-desktop canvas with strict per-card hit-testing)
static WIDGETS_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
static WIDGETS_IGNORING_CURSOR: AtomicBool = AtomicBool::new(false);
static WIDGET_INTERACTIVE_RECTS: OnceLock<Mutex<Vec<(f64, f64, f64, f64)>>> = OnceLock::new();
static DESKTOP_FOCUSED_STATE: AtomicBool = AtomicBool::new(true);
static THUMB_CACHE_BUSY: AtomicBool = AtomicBool::new(false);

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

fn blur_guard_slot(slot: &OnceLock<Mutex<Option<Instant>>>) -> &Mutex<Option<Instant>> {
    slot.get_or_init(|| Mutex::new(None))
}

fn was_recently_blur_hidden(slot: &OnceLock<Mutex<Option<Instant>>>) -> bool {
    if let Ok(mut guard) = blur_guard_slot(slot).lock() {
        if let Some(hidden_at) = guard.take() {
            return hidden_at.elapsed() < Duration::from_millis(220);
        }
    }
    false
}

fn attach_blur_auto_hide(
    window: &tauri::WebviewWindow,
    slot: &'static OnceLock<Mutex<Option<Instant>>>,
) {
    let win_clone = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            if win_clone.is_visible().unwrap_or(false) {
                if let Ok(mut guard) = blur_guard_slot(slot).lock() {
                    *guard = Some(Instant::now());
                }
                let _ = win_clone.hide();
            }
        }
    });
}

fn menubar_leave_since() -> &'static Mutex<Option<Instant>> {
    MENUBAR_LEAVE_SINCE.get_or_init(|| Mutex::new(None))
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
    if open {
        if let Ok(mut guard) = menubar_leave_since().lock() {
            *guard = None;
        }
    }
}

#[tauri::command]
fn set_widget_drag_active(active: bool) {
    WIDGETS_DRAG_ACTIVE.store(active, Ordering::SeqCst);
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
        if let Ok(mut guard) = menubar_leave_since().lock() {
            *guard = None;
        }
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

        // Flush alignment: monitor_width - 320 - 12
        let cc_width = (320.0 * scale_factor).round() as i32;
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
        let work_area = monitor.work_area();
        window.set_position(Position::Physical(PhysicalPosition::new(
            work_area.position.x,
            work_area.position.y,
        )))?;
        window.set_size(Size::Physical(PhysicalSize::new(
            work_area.size.width.max(360),
            work_area.size.height.max(360),
        )))?;
        let _ = window.set_always_on_bottom(true);
    }

    Ok(())
}

fn position_centered_modal(
    window: &tauri::WebviewWindow,
    logical_w: f64,
    logical_h: f64,
    vertical_ratio: Option<f64>,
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
        let y = match vertical_ratio {
            Some(ratio) => pos.y + ((size.height as f64 * ratio).round() as i32),
            None => pos.y + ((size.height as i32 - ph as i32) / 2),
        };
        window.set_size(Size::Physical(PhysicalSize::new(pw, ph)))?;
        window.set_position(Position::Physical(PhysicalPosition::new(x, y)))?;
    }

    Ok(())
}

#[tauri::command]
fn toggle_spotlight(app: AppHandle, tab: Option<String>) -> Result<bool, String> {
    let window = app
        .get_webview_window("spotlight")
        .ok_or_else(|| "spotlight window not found".to_string())?;

    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return Ok(false);
    }

    if was_recently_blur_hidden(&SPOTLIGHT_LAST_BLUR_HIDE) {
        return Ok(false);
    }

    position_centered_modal(&window, 640.0, 460.0, Some(0.18))
        .map_err(|e| format!("Failed to position spotlight: {e}"))?;
    window
        .show()
        .map_err(|e| format!("Failed to show spotlight: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit("spotlight-opened", tab.unwrap_or_else(|| "apps".into()));
    Ok(true)
}

#[tauri::command]
fn hide_spotlight(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("spotlight") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
fn open_app_library(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("app-library")
        .ok_or_else(|| "app-library window not found".to_string())?;
    let _ = position_centered_modal(&window, 680.0, 500.0, None);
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

fn position_notification_drawer_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.primary_monitor()? {
        Some(m) => Some(m),
        None => window.current_monitor()?,
    };

    if let Some(monitor) = monitor {
        let sf = monitor.scale_factor();
        let monitor_pos = monitor.position();
        let monitor_size = monitor.size();
        let work_area = monitor.work_area();

        let drawer_width = (356.0 * sf).round() as i32;
        let right_margin = (8.0 * sf).round() as i32;
        let top_y = monitor_pos.y + (38.0 * sf).round() as i32;
        let bottom_limit = work_area.position.y + work_area.size.height as i32 - (8.0 * sf).round() as i32;
        let drawer_height = (bottom_limit - top_y).max((420.0 * sf).round() as i32) as u32;
        let x = monitor_pos.x + monitor_size.width as i32 - drawer_width - right_margin;

        window.set_size(Size::Physical(PhysicalSize::new(
            drawer_width as u32,
            drawer_height,
        )))?;
        window.set_position(Position::Physical(PhysicalPosition::new(x, top_y)))?;
    }

    Ok(())
}

fn position_mission_control_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.primary_monitor()? {
        Some(m) => Some(m),
        None => window.current_monitor()?,
    };

    if let Some(monitor) = monitor {
        let pos = monitor.position();
        let size = monitor.size();
        window.set_position(Position::Physical(PhysicalPosition::new(pos.x, pos.y)))?;
        window.set_size(Size::Physical(PhysicalSize::new(
            size.width.max(640),
            size.height.max(480),
        )))?;
    }

    Ok(())
}

#[tauri::command]
fn toggle_notification_drawer(app: AppHandle) -> Result<bool, String> {
    if let Some(cc) = app.get_webview_window("control-center") {
        let _ = cc.hide();
    }

    let window = app
        .get_webview_window("notification-drawer")
        .ok_or_else(|| "notification-drawer window not found".to_string())?;

    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return Ok(false);
    }

    if was_recently_blur_hidden(&NOTIFICATION_DRAWER_LAST_BLUR_HIDE) {
        return Ok(false);
    }

    position_notification_drawer_window(&window)
        .map_err(|e| format!("Failed to position notification-drawer: {e}"))?;
    window
        .show()
        .map_err(|e| format!("Failed to show notification-drawer: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit("notification-drawer-opened", ());
    Ok(true)
}

#[tauri::command]
fn hide_notification_drawer(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("notification-drawer") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
fn open_mission_control(app: AppHandle, mode: Option<String>) -> Result<bool, String> {
    let next_mode = mode.unwrap_or_else(|| "expose".to_string());
    let window = app
        .get_webview_window("mission-control")
        .ok_or_else(|| "mission-control window not found".to_string())?;

    let is_visible = window.is_visible().unwrap_or(false);
    if is_visible {
        let current_mode = MISSION_CONTROL_ACTIVE_MODE
            .get_or_init(|| Mutex::new("expose".to_string()))
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "expose".to_string());

        if next_mode == "switcher" && current_mode == "switcher" {
            let _ = window.emit("mission-control-cycle", ());
            let _ = window.set_focus();
            return Ok(true);
        }

        if next_mode == current_mode {
            let _ = window.hide();
            return Ok(false);
        }
    }

    if !is_visible && was_recently_blur_hidden(&MISSION_CONTROL_LAST_BLUR_HIDE) {
        return Ok(false);
    }

    if let Ok(mut guard) = MISSION_CONTROL_ACTIVE_MODE
        .get_or_init(|| Mutex::new("expose".to_string()))
        .lock()
    {
        *guard = next_mode.clone();
    }

    position_mission_control_window(&window)
        .map_err(|e| format!("Failed to position mission-control: {e}"))?;
    window
        .show()
        .map_err(|e| format!("Failed to show mission-control: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit("mission-control-opened", next_mode);
    Ok(true)
}

#[tauri::command]
fn hide_mission_control(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("mission-control") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
fn open_quicklook(app: AppHandle, path: String) -> Result<(), String> {
    let window = app
        .get_webview_window("quicklook")
        .ok_or_else(|| "quicklook window not found".to_string())?;
    let _ = position_centered_modal(&window, 740.0, 540.0, None);
    window
        .show()
        .map_err(|e| format!("Failed to show quicklook: {e}"))?;
    let _ = window.set_focus();
    let _ = window.emit("quicklook-open", path);
    Ok(())
}

#[tauri::command]
fn hide_quicklook(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("quicklook") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
fn open_settings_window(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("settings")
        .ok_or_else(|| "settings window not found".to_string())?;
    let _ = position_centered_modal(&window, 700.0, 520.0, None);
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
        if let Ok(mut guard) = menubar_leave_since().lock() {
            *guard = None;
        }
        return;
    }

    let cc_visible = app
        .get_webview_window("control-center")
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false);
    let spotlight_visible = app
        .get_webview_window("spotlight")
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false);
    let nd_visible = app
        .get_webview_window("notification-drawer")
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false);
    let overlay_open = MENUBAR_OVERLAY_OPEN.load(Ordering::SeqCst)
        || cc_visible
        || spotlight_visible
        || nd_visible;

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
    let drag_active = unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 };
    let center_x = monitor_pos.x + (monitor_size.width as i32 / 2);
    let notch_half_w = (230.0 * sf).round() as i32;
    let drag_top_px = (28.0 * sf).round() as i32;

    let (at_top_edge, inside_mb) = match cursor {
        Some((cx, cy)) => {
            let normal_hit = cy <= monitor_pos.y + top_trigger_px
                && cx >= monitor_pos.x
                && cx <= monitor_pos.x + monitor_size.width as i32;
            let drag_notch_hit = drag_active
                && cy <= monitor_pos.y + drag_top_px
                && cx >= center_x - notch_half_w
                && cx <= center_x + notch_half_w;
            let top_hit = normal_hit || drag_notch_hit;
            let in_mb = cx >= mb_pos.x
                && cx <= mb_pos.x + mb_size.width as i32
                && cy >= mb_pos.y
                && cy <= mb_pos.y + mb_size.height as i32;
            (top_hit, in_mb)
        }
        None => (false, false),
    };

    let was_hidden = MENUBAR_CURRENTLY_HIDDEN.load(Ordering::SeqCst);
    let should_hide = if overlay_open || at_top_edge || (!was_hidden && inside_mb) {
        if let Ok(mut guard) = menubar_leave_since().lock() {
            *guard = None;
        }
        false
    } else if !was_hidden {
        // 350ms hover-leave grace period so moving down into menus/Dynamic Island doesn't collapse it.
        if let Ok(mut guard) = menubar_leave_since().lock() {
            let start = guard.get_or_insert_with(Instant::now);
            start.elapsed() >= Duration::from_millis(350)
        } else {
            true
        }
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
        .unwrap_or(PhysicalSize::new(1160, 260));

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

    let sf = widgets_win
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);

    let w_pos = widgets_win
        .outer_position()
        .unwrap_or(PhysicalPosition::new(0, 0));

    let inside_card = if WIDGETS_DRAG_ACTIVE.load(Ordering::SeqCst) {
        true
    } else {
        match cursor {
            Some((cx, cy)) => {
                let lx = (cx - w_pos.x) as f64 / sf;
                let ly = (cy - w_pos.y) as f64 / sf;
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
            None => false,
        }
    };

    let should_ignore = !inside_card;
    if WIDGETS_IGNORING_CURSOR.swap(should_ignore, Ordering::SeqCst) != should_ignore {
        let _ = widgets_win.set_ignore_cursor_events(should_ignore);
    }
}

#[cfg(target_os = "windows")]
fn start_spotlight_hotkey_thread(app: AppHandle) {
    std::thread::spawn(move || {
        let spot_ok = unsafe {
            RegisterHotKey(None, SPOTLIGHT_HOTKEY_ID, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32)
        }
        .is_ok();
        let mc_ok = unsafe {
            RegisterHotKey(
                None,
                MISSION_CONTROL_HOTKEY_ID,
                MOD_CONTROL | MOD_NOREPEAT,
                VK_UP.0 as u32,
            )
        }
        .is_ok();
        let switcher_ok = unsafe {
            RegisterHotKey(
                None,
                SWITCHER_HOTKEY_ID,
                MOD_ALT | MOD_NOREPEAT,
                VK_OEM_3.0 as u32,
            )
        }
        .is_ok();

        if !spot_ok && !mc_ok && !switcher_ok {
            return;
        }

        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            if msg.message == WM_HOTKEY {
                let id = msg.wParam.0 as i32;
                let app_clone = app.clone();
                if id == SPOTLIGHT_HOTKEY_ID {
                    let _ = app.run_on_main_thread(move || {
                        let _ = toggle_spotlight(app_clone, None);
                    });
                } else if id == MISSION_CONTROL_HOTKEY_ID {
                    let _ = app.run_on_main_thread(move || {
                        let _ = open_mission_control(app_clone, Some("expose".to_string()));
                    });
                } else if id == SWITCHER_HOTKEY_ID {
                    let _ = app.run_on_main_thread(move || {
                        let _ = open_mission_control(app_clone, Some("switcher".to_string()));
                    });
                }
            }
        }

        unsafe {
            if spot_ok {
                let _ = UnregisterHotKey(None, SPOTLIGHT_HOTKEY_ID);
            }
            if mc_ok {
                let _ = UnregisterHotKey(None, MISSION_CONTROL_HOTKEY_ID);
            }
            if switcher_ok {
                let _ = UnregisterHotKey(None, SWITCHER_HOTKEY_ID);
            }
        }
    });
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

            if tick % 3 == 0 {
                let desk_focused = win32::is_desktop_focused();
                if DESKTOP_FOCUSED_STATE.swap(desk_focused, Ordering::SeqCst) != desk_focused {
                    if let Some(w) = app.get_webview_window("widgets") {
                        let _ = w.emit("desktop-focus-changed", desk_focused);
                    }
                }
            }

            // Pre-cache active app window thumbnail periodically so minimizing via native `-` shows a real preview.
            if tick % 24 == 0 && !THUMB_CACHE_BUSY.swap(true, Ordering::SeqCst) {
                std::thread::spawn(|| {
                    win32::cache_topmost_window_thumbnail();
                    THUMB_CACHE_BUSY.store(false, Ordering::SeqCst);
                });
            }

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
    if let Some(nd) = app.get_webview_window("notification-drawer") {
        let _ = nd.hide();
    }

    let window = app
        .get_webview_window("control-center")
        .ok_or_else(|| "control-center window not found".to_string())?;

    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return Ok(false);
    }

    if was_recently_blur_hidden(&CC_LAST_BLUR_HIDE) {
        return Ok(false);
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
                (1160.0 * scale_factor).round() as u32,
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

    let toggle_item = MenuItemBuilder::with_id("toggle_dock", "Show/Hide Dock").build(app)?;
    let toggle_widgets_item =
        MenuItemBuilder::with_id("toggle_widgets", "Show/Hide Widgets").build(app)?;
    let spotlight_item =
        MenuItemBuilder::with_id("open_spotlight", "Spotlight Search (Alt+Space)").build(app)?;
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
        .item(&spotlight_item)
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
            "open_spotlight" => {
                let _ = toggle_spotlight(app.clone(), None);
            }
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
                attach_blur_auto_hide(&cc_window, &CC_LAST_BLUR_HIDE);
            }
            if let Some(spot_window) = app.get_webview_window("spotlight") {
                let _ = position_centered_modal(&spot_window, 640.0, 460.0, Some(0.18));
                attach_blur_auto_hide(&spot_window, &SPOTLIGHT_LAST_BLUR_HIDE);
            }
            if let Some(nd_window) = app.get_webview_window("notification-drawer") {
                let _ = position_notification_drawer_window(&nd_window);
                attach_blur_auto_hide(&nd_window, &NOTIFICATION_DRAWER_LAST_BLUR_HIDE);
            }
            if let Some(mc_window) = app.get_webview_window("mission-control") {
                let _ = position_mission_control_window(&mc_window);
                attach_blur_auto_hide(&mc_window, &MISSION_CONTROL_LAST_BLUR_HIDE);
            }

            setup_tray(app)?;
            spotlight::start_clipboard_monitor();
            #[cfg(target_os = "windows")]
            start_spotlight_hotkey_thread(app.handle().clone());
            #[cfg(target_os = "windows")]
            start_window_guard_thread(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            launch_app,
            set_dock_menu_open,
            set_menubar_overlay_open,
            set_widget_drag_active,
            report_dock_interactive_rect,
            report_widget_interactive_rects,
            update_preferences,
            set_menubar_height,
            toggle_control_center,
            hide_control_center,
            toggle_spotlight,
            hide_spotlight,
            toggle_notification_drawer,
            hide_notification_drawer,
            open_mission_control,
            hide_mission_control,
            open_quicklook,
            hide_quicklook,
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
            win32::get_running_apps_detailed,
            win32::get_minimized_windows,
            win32::get_all_window_previews,
            win32::close_window_by_hwnd,
            win32::get_bluetooth_battery_devices,
            win32::focus_window_by_hwnd,
            win32::focus_or_launch_app,
            win32::maximize_active_window,
            win32::close_active_window,
            win32::is_desktop_focused,
            win32::get_user_folders,
            win32::get_window_preview,
            win32::close_app_window,
            win32::scan_installed_apps,
            win32::resolve_process_candidates,
            spotlight::search_files,
            spotlight::get_clipboard_history,
            spotlight::copy_clipboard_item,
            spotlight::lock_workstation,
            spotlight::open_recycle_bin,
            spotlight::empty_recycle_bin,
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
            media::seek_media,
            media::get_audio_outputs,
            notifications::get_notifications,
            notifications::push_notification,
            notifications::clear_notification,
            notifications::clear_all_notifications,
            quicklook::inspect_file_for_quicklook,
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
