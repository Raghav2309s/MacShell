use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use tauri::{AppHandle, Emitter, Manager};

#[cfg(target_os = "windows")]
use windows::core::PCWSTR;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

#[cfg(target_os = "windows")]
pub const APPBAR_CALLBACK_MSG: u32 = WM_APP + 101;
pub const PREFERENCES_UPDATED_EVENT: &str = "preferences-updated";

fn default_true() -> bool {
    true
}

fn default_dock_icon_size() -> u32 {
    42
}

fn default_dock_glass_opacity() -> u8 {
    15
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetPosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetEnabledMap {
    #[serde(default = "default_true")]
    pub calendar: bool,
    #[serde(default = "default_true")]
    pub clock: bool,
    #[serde(default = "default_true")]
    pub timer: bool,
    #[serde(default = "default_true")]
    pub media: bool,
}

impl Default for WidgetEnabledMap {
    fn default() -> Self {
        Self {
            calendar: true,
            clock: true,
            timer: true,
            media: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuBarToolItem {
    pub id: String,
    pub label: String,
    pub kind: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub fn default_menubar_items() -> Vec<MenuBarToolItem> {
    vec![
        MenuBarToolItem {
            id: "island".into(),
            label: "Dynamic Island".into(),
            kind: "metric".into(),
            path: None,
            enabled: true,
        },
        MenuBarToolItem {
            id: "network".into(),
            label: "Network Speed".into(),
            kind: "metric".into(),
            path: None,
            enabled: true,
        },
        MenuBarToolItem {
            id: "cpu".into(),
            label: "CPU %".into(),
            kind: "metric".into(),
            path: None,
            enabled: true,
        },
        MenuBarToolItem {
            id: "ram".into(),
            label: "RAM %".into(),
            kind: "metric".into(),
            path: None,
            enabled: true,
        },
        MenuBarToolItem {
            id: "battery".into(),
            label: "Battery".into(),
            kind: "metric".into(),
            path: None,
            enabled: true,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacShellPreferences {
    #[serde(default = "default_true")]
    pub reserve_menubar_space: bool,
    #[serde(default = "default_true")]
    pub auto_hide_menubar: bool,
    #[serde(default = "default_true")]
    pub smart_auto_hide_dock: bool,

    #[serde(default = "default_dock_icon_size")]
    pub dock_icon_size: u32,
    #[serde(default = "default_true")]
    pub dock_magnification: bool,
    #[serde(default = "default_dock_glass_opacity")]
    pub dock_glass_opacity: u8,
    #[serde(default = "default_true")]
    pub dock_show_recents: bool,

    #[serde(default = "default_menubar_items")]
    pub menubar_items: Vec<MenuBarToolItem>,

    #[serde(default)]
    pub widgets_enabled: WidgetEnabledMap,
    #[serde(default)]
    pub widgets_edit_mode: bool,
    #[serde(default)]
    pub widget_positions: HashMap<String, WidgetPosition>,
}

impl Default for MacShellPreferences {
    fn default() -> Self {
        Self {
            reserve_menubar_space: true,
            auto_hide_menubar: true,
            smart_auto_hide_dock: true,
            dock_icon_size: 42,
            dock_magnification: true,
            dock_glass_opacity: 15,
            dock_show_recents: true,
            menubar_items: default_menubar_items(),
            widgets_enabled: WidgetEnabledMap::default(),
            widgets_edit_mode: false,
            widget_positions: HashMap::new(),
        }
    }
}

static APPBAR_REGISTERED: AtomicBool = AtomicBool::new(false);
static APPBAR_HWND_RAW: AtomicIsize = AtomicIsize::new(0);
static UPDATING_APPBAR: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(target_os = "windows")]
const RUN_VALUE_NAME: &str = "MacShell";

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_start_with_windows_enabled() -> bool {
    #[cfg(target_os = "windows")]
    {
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(RUN_VALUE_NAME);
        let mut hkey = HKEY::default();

        let open_res = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_READ,
                &mut hkey,
            )
        };
        if open_res.is_err() {
            return false;
        }

        let mut size = 0u32;
        let query_res = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                None,
                None,
                None,
                Some(&mut size),
            )
        };
        let _ = unsafe { RegCloseKey(hkey) };
        query_res.is_ok() && size > 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn set_start_with_windows(enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(RUN_VALUE_NAME);

        if enabled {
            let exe_path = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve current_exe path: {e}"))?;
            let command_line = format!("\"{}\"", exe_path.display());
            let wide_cmd = to_wide_null(&command_line);
            let bytes: &[u8] = unsafe {
                std::slice::from_raw_parts(wide_cmd.as_ptr() as *const u8, wide_cmd.len() * 2)
            };

            let mut hkey = HKEY::default();
            unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(subkey.as_ptr()),
                    Some(0),
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    None,
                    &mut hkey,
                    None,
                )
            }
            .ok()
            .map_err(|e| format!("Failed to open HKCU Run key: {e}"))?;

            let set_res = unsafe {
                RegSetValueExW(
                    hkey,
                    PCWSTR(value_name.as_ptr()),
                    Some(0),
                    REG_SZ,
                    Some(bytes),
                )
            };
            let _ = unsafe { RegCloseKey(hkey) };

            if set_res.is_err() {
                return Err(format!("Failed to write HKCU Run entry: {:?}", set_res));
            }
            Ok(true)
        } else {
            let mut hkey = HKEY::default();
            let open_res = unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(subkey.as_ptr()),
                    Some(0),
                    KEY_WRITE,
                    &mut hkey,
                )
            };
            if open_res.is_ok() {
                let _ = unsafe { RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr())) };
                let _ = unsafe { RegCloseKey(hkey) };
            }
            Ok(false)
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(enabled)
    }
}

fn preferences_file(app: &AppHandle) -> Option<PathBuf> {
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("MacShell"))
        .or_else(|| app.path().app_config_dir().ok())?;

    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }

    let target = dir.join("preferences.json");
    if !target.exists() {
        // Migrate legacy Phase A preferences file if present
        if let Ok(legacy_dir) = app.path().app_config_dir() {
            let legacy_file = legacy_dir.join("preferences.json");
            if legacy_file.is_file() && legacy_file != target {
                let _ = fs::copy(&legacy_file, &target);
            }
        }
    }
    Some(target)
}

pub fn load_preferences(app: &AppHandle) -> MacShellPreferences {
    let Some(path) = preferences_file(app) else {
        return MacShellPreferences::default();
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        let defaults = MacShellPreferences::default();
        save_preferences(app, &defaults);
        return defaults;
    };
    let mut prefs = serde_json::from_str::<MacShellPreferences>(&raw).unwrap_or_default();
    if prefs.menubar_items.is_empty() {
        prefs.menubar_items = default_menubar_items();
    }
    prefs.dock_icon_size = prefs.dock_icon_size.clamp(32, 64);
    prefs.dock_glass_opacity = prefs.dock_glass_opacity.clamp(5, 80);
    prefs
}

pub fn save_preferences(app: &AppHandle, prefs: &MacShellPreferences) {
    let Some(path) = preferences_file(app) else {
        return;
    };
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = fs::write(path, json);
    }
}

pub fn set_smart_auto_hide_pref(app: &AppHandle, enabled: bool) -> bool {
    let mut prefs = load_preferences(app);
    prefs.smart_auto_hide_dock = enabled;
    save_preferences(app, &prefs);
    let _ = app.emit(PREFERENCES_UPDATED_EVENT, &prefs);
    enabled
}

pub fn is_updating_appbar() -> bool {
    UPDATING_APPBAR.load(Ordering::SeqCst)
}

pub fn set_appbar_reservation(app: &AppHandle, enabled: bool) -> bool {
    #[cfg(target_os = "windows")]
    {
        if enabled {
            let Some(menubar_win) = app.get_webview_window("menubar") else {
                return false;
            };
            let Ok(hwnd) = menubar_win.hwnd() else {
                return false;
            };
            let monitor = menubar_win
                .primary_monitor()
                .ok()
                .flatten()
                .or_else(|| menubar_win.current_monitor().ok().flatten());
            let Some(monitor) = monitor else {
                return false;
            };

            let sf = monitor.scale_factor();
            let pos = monitor.position();
            let size = monitor.size();
            let bar_h = (34.0 * sf).round() as i32;

            UPDATING_APPBAR.store(true, Ordering::SeqCst);

            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: HWND(hwnd.0),
                uCallbackMessage: APPBAR_CALLBACK_MSG,
                uEdge: ABE_TOP,
                rc: RECT {
                    left: pos.x,
                    top: pos.y,
                    right: pos.x + size.width as i32,
                    bottom: pos.y + bar_h,
                },
                lParam: LPARAM(0),
            };

            if !APPBAR_REGISTERED.swap(true, Ordering::SeqCst) {
                unsafe { SHAppBarMessage(ABM_NEW, &mut abd) };
            }
            APPBAR_HWND_RAW.store(hwnd.0 as isize, Ordering::SeqCst);

            unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut abd) };
            abd.rc.bottom = abd.rc.top + bar_h;
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut abd) };

            UPDATING_APPBAR.store(false, Ordering::SeqCst);
            true
        } else {
            cleanup_appbar();
            false
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        enabled
    }
}

pub fn cleanup_appbar() {
    #[cfg(target_os = "windows")]
    {
        if APPBAR_REGISTERED.swap(false, Ordering::SeqCst) {
            let raw = APPBAR_HWND_RAW.swap(0, Ordering::SeqCst);
            if raw != 0 {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: HWND(raw as *mut core::ffi::c_void),
                    ..Default::default()
                };
                unsafe { SHAppBarMessage(ABM_REMOVE, &mut abd) };
            }
        }
    }
}

#[tauri::command]
pub fn get_preferences(app: AppHandle) -> MacShellPreferences {
    load_preferences(&app)
}

#[tauri::command]
pub fn get_start_with_windows() -> bool {
    is_start_with_windows_enabled()
}

#[tauri::command]
pub fn toggle_start_with_windows(enabled: bool) -> Result<bool, String> {
    set_start_with_windows(enabled)
}
