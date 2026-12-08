use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager};

#[cfg(target_os = "windows")]
use windows::core::PCWSTR;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preferences {
    reserve_menubar_space: bool,
}

static APPBAR_REGISTERED: AtomicBool = AtomicBool::new(false);
static APPBAR_HWND_RAW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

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

pub fn load_reserve_menubar_pref(app: &AppHandle) -> bool {
    let Some(path) = preferences_file(app) else {
        return false;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    serde_json::from_str::<Preferences>(&raw)
        .map(|p| p.reserve_menubar_space)
        .unwrap_or(false)
}

fn save_reserve_menubar_pref(app: &AppHandle, reserve: bool) {
    let Some(path) = preferences_file(app) else {
        return;
    };
    let prefs = Preferences {
        reserve_menubar_space: reserve,
    };
    if let Ok(json) = serde_json::to_string_pretty(&prefs) {
        let _ = fs::write(path, json);
    }
}

pub fn set_appbar_reservation(app: &AppHandle, enabled: bool) -> bool {
    save_reserve_menubar_pref(app, enabled);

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

            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: HWND(hwnd.0),
                uCallbackMessage: 0,
                uEdge: ABE_TOP,
                rc: RECT {
                    left: pos.x,
                    top: pos.y,
                    right: pos.x + size.width as i32,
                    bottom: pos.y + bar_h,
                },
                lParam: windows::Win32::Foundation::LPARAM(0),
            };

            if !APPBAR_REGISTERED.swap(true, Ordering::SeqCst) {
                unsafe { SHAppBarMessage(ABM_NEW, &mut abd) };
            }
            APPBAR_HWND_RAW.store(hwnd.0 as isize, Ordering::SeqCst);

            unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut abd) };
            abd.rc.bottom = abd.rc.top + bar_h;
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut abd) };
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
