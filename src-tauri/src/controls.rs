use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
use std::process::Command;

#[cfg(target_os = "windows")]
use crate::win32;
#[cfg(target_os = "windows")]
use windows::core::PCWSTR;
#[cfg(target_os = "windows")]
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
#[cfg(target_os = "windows")]
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
#[cfg(target_os = "windows")]
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

#[derive(Debug, Clone, Serialize)]
pub struct ControlCenterState {
    pub volume_percent: u8,
    pub is_muted: bool,
    pub brightness_percent: Option<u8>,
    pub brightness_supported: bool,
    pub dark_mode: bool,
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
struct ComGuard {
    should_uninit: bool,
}

#[cfg(target_os = "windows")]
impl ComGuard {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr.0 == 0x80010106u32 as i32 {
            // RPC_E_CHANGED_MODE: COM already initialized on this thread with another model.
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("CoInitializeEx failed: {hr:?}"))
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(target_os = "windows")]
fn with_endpoint_volume<T>(
    f: impl FnOnce(&IAudioEndpointVolume) -> Result<T, String>,
) -> Result<T, String> {
    let _com = ComGuard::init()?;
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("Failed to create MMDeviceEnumerator: {e}"))?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|e| format!("Failed to get default audio endpoint: {e}"))?;
    let endpoint_volume: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| format!("Failed to activate IAudioEndpointVolume: {e}"))?;
    f(&endpoint_volume)
}

#[cfg(target_os = "windows")]
fn read_audio_state() -> (u8, bool) {
    with_endpoint_volume(|vol| {
        let scalar = unsafe { vol.GetMasterVolumeLevelScalar() }
            .map_err(|e| format!("GetMasterVolumeLevelScalar failed: {e}"))?;
        let muted = unsafe { vol.GetMute() }
            .map_err(|e| format!("GetMute failed: {e}"))?
            .as_bool();
        let percent = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
        Ok((percent, muted))
    })
    .unwrap_or((50, false))
}

#[tauri::command]
pub fn set_volume(percent: u8) -> Result<u8, String> {
    #[cfg(target_os = "windows")]
    {
        let clamped = percent.min(100);
        with_endpoint_volume(|vol| {
            let scalar = (clamped as f32) / 100.0;
            unsafe { vol.SetMasterVolumeLevelScalar(scalar, std::ptr::null()) }
                .map_err(|e| format!("SetMasterVolumeLevelScalar failed: {e}"))?;
            if clamped > 0 {
                let _ = unsafe { vol.SetMute(false, std::ptr::null()) };
            }
            Ok(clamped)
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(percent.min(100))
    }
}

#[tauri::command]
pub fn set_muted(muted: bool) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        with_endpoint_volume(|vol| {
            unsafe { vol.SetMute(muted, std::ptr::null()) }
                .map_err(|e| format!("SetMute failed: {e}"))?;
            Ok(muted)
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(muted)
    }
}

#[cfg(target_os = "windows")]
fn dxva2_get_brightness() -> Option<u8> {
    let hmonitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut count: u32 = 0;
    if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmonitor, &mut count) }.is_err()
        || count == 0
    {
        return None;
    }

    let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
    if unsafe { GetPhysicalMonitorsFromHMONITOR(hmonitor, &mut monitors) }.is_err() {
        return None;
    }

    let mut min_b = 0u32;
    let mut cur_b = 0u32;
    let mut max_b = 0u32;
    let ok = unsafe {
        GetMonitorBrightness(
            monitors[0].hPhysicalMonitor,
            &mut min_b,
            &mut cur_b,
            &mut max_b,
        )
    } != 0;

    let _ = unsafe { DestroyPhysicalMonitors(&monitors) };

    if ok && max_b > min_b {
        let pct = (((cur_b.saturating_sub(min_b)) as f64 / (max_b - min_b) as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;
        Some(pct)
    } else if ok && max_b == 100 {
        Some(cur_b.min(100) as u8)
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn dxva2_set_brightness(percent: u8) -> bool {
    let hmonitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut count: u32 = 0;
    if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmonitor, &mut count) }.is_err()
        || count == 0
    {
        return false;
    }

    let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
    if unsafe { GetPhysicalMonitorsFromHMONITOR(hmonitor, &mut monitors) }.is_err() {
        return false;
    }

    let mut min_b = 0u32;
    let mut cur_b = 0u32;
    let mut max_b = 0u32;
    let got_range = unsafe {
        GetMonitorBrightness(
            monitors[0].hPhysicalMonitor,
            &mut min_b,
            &mut cur_b,
            &mut max_b,
        )
    } != 0;

    let target = if got_range && max_b > min_b {
        min_b + (((percent.min(100) as f64 / 100.0) * (max_b - min_b) as f64).round() as u32)
    } else {
        percent.min(100) as u32
    };

    let set_ok = unsafe { SetMonitorBrightness(monitors[0].hPhysicalMonitor, target) } != 0;
    let _ = unsafe { DestroyPhysicalMonitors(&monitors) };
    set_ok
}

#[cfg(target_os = "windows")]
fn wmi_get_brightness() -> Option<u8> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1).CurrentBrightness",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.trim().parse::<u8>().ok().map(|v| v.min(100))
}

#[cfg(target_os = "windows")]
fn wmi_set_brightness(percent: u8) -> bool {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let level = percent.min(100);
    let script = format!(
        "$m = Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1; if ($m) {{ Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{ Timeout = 1; Brightness = {level} }} | Out-Null; exit 0 }} else {{ exit 1 }}"
    );

    Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn read_brightness() -> Option<u8> {
    dxva2_get_brightness().or_else(wmi_get_brightness)
}

#[tauri::command]
pub fn set_brightness(percent: u8) -> Result<Option<u8>, String> {
    let clamped = percent.min(100);
    #[cfg(target_os = "windows")]
    {
        if dxva2_set_brightness(clamped) || wmi_set_brightness(clamped) {
            Ok(Some(clamped))
        } else {
            Ok(None)
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Some(clamped))
    }
}

#[cfg(target_os = "windows")]
const PERSONALIZE_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

#[cfg(target_os = "windows")]
fn read_dark_mode() -> bool {
    let subkey = to_wide_null(PERSONALIZE_SUBKEY);
    let value_name = to_wide_null("AppsUseLightTheme");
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
        return true;
    }

    let mut data: u32 = 0;
    let mut data_size: u32 = std::mem::size_of::<u32>() as u32;
    let query_res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut data_size),
        )
    };
    let _ = unsafe { RegCloseKey(hkey) };

    if query_res.is_ok() {
        data == 0
    } else {
        true
    }
}

#[tauri::command]
pub fn set_dark_mode(app: AppHandle, enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        let subkey = to_wide_null(PERSONALIZE_SUBKEY);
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
        .map_err(|e| format!("Failed to open Personalize registry key: {e}"))?;

        let dword_val: u32 = if enabled { 0 } else { 1 };
        let bytes = dword_val.to_le_bytes();

        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            let wide_name = to_wide_null(name);
            let res = unsafe {
                RegSetValueExW(
                    hkey,
                    PCWSTR(wide_name.as_ptr()),
                    Some(0),
                    REG_DWORD,
                    Some(&bytes),
                )
            };
            if res.is_err() {
                let _ = unsafe { RegCloseKey(hkey) };
                return Err(format!("Failed to write {name}: {:?}", res));
            }
        }

        let _ = unsafe { RegCloseKey(hkey) };

        let immersive = to_wide_null("ImmersiveColorSet");
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(immersive.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                500,
                None,
            );
        }

        let _ = app.emit("theme-changed", enabled);
        Ok(enabled)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app.emit("theme-changed", enabled);
        Ok(enabled)
    }
}

#[tauri::command]
pub fn get_control_center_state() -> ControlCenterState {
    #[cfg(target_os = "windows")]
    {
        let (volume_percent, is_muted) = read_audio_state();
        let brightness_percent = read_brightness();
        let dark_mode = read_dark_mode();
        ControlCenterState {
            volume_percent,
            is_muted,
            brightness_supported: brightness_percent.is_some(),
            brightness_percent,
            dark_mode,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        ControlCenterState {
            volume_percent: 50,
            is_muted: false,
            brightness_percent: Some(80),
            brightness_supported: true,
            dark_mode: true,
        }
    }
}

#[tauri::command]
pub fn open_settings_page(uri: String) -> Result<(), String> {
    let trimmed = uri.trim();
    let allowed = matches!(
        trimmed,
        "ms-settings:"
            | "ms-settings:nightlight"
            | "ms-settings:bluetooth"
            | "ms-settings:network-wifi"
            | "ms-settings:quiethours"
            | "ms-settings:notifications"
            | "ms-settings:sound"
    );
    if !allowed {
        return Err(format!("Unsupported settings URI: '{trimmed}'"));
    }

    #[cfg(target_os = "windows")]
    {
        win32::spawn_app(trimmed)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn reads_control_center_state_without_panicking() {
        let state = get_control_center_state();
        assert!(state.volume_percent <= 100);
        if let Some(b) = state.brightness_percent {
            assert!(b <= 100);
        }
    }
}
