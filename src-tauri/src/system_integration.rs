use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use tauri::{AppHandle, Manager};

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

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(default = "default_true")]
    pub reserve_menubar_space: bool,
    #[serde(default = "default_true")]
    pub smart_auto_hide_dock: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            reserve_menubar_space: true,
            smart_auto_hide_dock: true,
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
    let dir = app.path().app_config_dir().ok()?;
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }
    Some(dir.join("preferences.json"))
}

pub fn load_preferences(app: &AppHandle) -> Preferences {
    let Some(path) = preferences_file(app) else {
        return Preferences::default();
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        let defaults = Preferences::default();
        save_preferences(app, &defaults);
        return defaults;
    };
    serde_json::from_str::<Preferences>(&raw).unwrap_or_default()
}

pub fn save_preferences(app: &AppHandle, prefs: &Preferences) {
    let Some(path) = preferences_file(app) else {
        return;
    };
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = fs::write(path, json);
    }
}

pub fn load_reserve_menubar_pref(app: &AppHandle) -> bool {
    load_preferences(app).reserve_menubar_space
}

pub fn load_smart_auto_hide_pref(app: &AppHandle) -> bool {
    load_preferences(app).smart_auto_hide_dock
}

pub fn set_smart_auto_hide_pref(app: &AppHandle, enabled: bool) -> bool {
    let mut prefs = load_preferences(app);
    prefs.smart_auto_hide_dock = enabled;
    save_preferences(app, &prefs);
    enabled
}

pub fn is_updating_appbar() -> bool {
    UPDATING_APPBAR.load(Ordering::SeqCst)
}

pub fn set_appbar_reservation(app: &AppHandle, enabled: bool) -> bool {
    let mut prefs = load_preferences(app);
    prefs.reserve_menubar_space = enabled;
    save_preferences(app, &prefs);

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
