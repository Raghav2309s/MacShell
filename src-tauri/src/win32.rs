use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
#[cfg(target_os = "windows")]
use image::codecs::png::PngEncoder;
#[cfg(target_os = "windows")]
use image::{ExtendedColorType, ImageEncoder};
#[cfg(target_os = "windows")]
use windows::core::{BOOL, PCWSTR, PWSTR};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, EnumChildWindows, EnumWindows, GetClassNameW,
    GetForegroundWindow, GetIconInfo, GetShellWindow, GetWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER, HICON, ICONINFO, SW_RESTORE, SW_SHOW,
    WS_EX_TOOLWINDOW,
};

pub fn spawn_app(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Application path cannot be empty".to_string());
    }

    match Command::new(trimmed).spawn() {
        Ok(_) => Ok(()),
        Err(primary_err) => {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;

                Command::new("cmd")
                    .args(["/C", "start", "", trimmed])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map(|_| ())
                    .map_err(|fallback_err| {
                        format!(
                            "Failed to launch '{}': {} (fallback: {})",
                            trimmed, primary_err, fallback_err
                        )
                    })
            }
            #[cfg(not(target_os = "windows"))]
            {
                Err(format!("Failed to launch '{}': {}", trimmed, primary_err))
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "windows")]
fn resolve_exe_path(input: &str) -> Option<PathBuf> {
    let trimmed = input.trim();
    if trimmed.eq_ignore_ascii_case("ms-settings:") {
        let settings_exe = PathBuf::from(r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe");
        if settings_exe.is_file() {
            return Some(settings_exe);
        }
    }
    if trimmed.is_empty() || trimmed.ends_with(':') {
        return None;
    }

    let direct = Path::new(trimmed);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }

    let with_ext = if direct.extension().is_none() {
        format!("{trimmed}.exe")
    } else {
        trimmed.to_string()
    };

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(&with_ext);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    // Check common Windows App Paths locations not always present in %PATH%
    let lower = with_ext.to_lowercase();
    if lower == "msedge.exe" {
        for base in [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        ] {
            let p = Path::new(base);
            if p.is_file() {
                return Some(p.to_path_buf());
            }
        }
    }

    None
}

#[cfg(target_os = "windows")]
struct IconCleanup {
    hicon: HICON,
    hbm_color: HBITMAP,
    hbm_mask: HBITMAP,
    hdc: HDC,
}

#[cfg(target_os = "windows")]
impl Drop for IconCleanup {
    fn drop(&mut self) {
        unsafe {
            if !self.hdc.is_invalid() {
                let _ = DeleteDC(self.hdc);
            }
            if !self.hbm_color.is_invalid() {
                let _ = DeleteObject(self.hbm_color.into());
            }
            if !self.hbm_mask.is_invalid() {
                let _ = DeleteObject(self.hbm_mask.into());
            }
            if !self.hicon.is_invalid() {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn hicon_to_png_data_url(hicon: HICON) -> Result<String, String> {
    let mut cleanup = IconCleanup {
        hicon,
        hbm_color: HBITMAP::default(),
        hbm_mask: HBITMAP::default(),
        hdc: HDC::default(),
    };

    let mut icon_info = ICONINFO::default();
    unsafe { GetIconInfo(hicon, &mut icon_info) }
        .map_err(|e| format!("GetIconInfo failed: {e}"))?;

    cleanup.hbm_color = icon_info.hbmColor;
    cleanup.hbm_mask = icon_info.hbmMask;

    if cleanup.hbm_color.is_invalid() {
        return Err("Icon does not have a color bitmap".to_string());
    }

    let mut bmp = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            cleanup.hbm_color.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut BITMAP as *mut _),
        )
    };
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight == 0 {
        return Err("Failed to inspect icon bitmap dimensions".to_string());
    }

    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight.unsigned_abs();

    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        return Err("CreateCompatibleDC failed".to_string());
    }
    cleanup.hdc = hdc;

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let buf_len = (width * height * 4) as usize;
    let mut pixels = vec![0u8; buf_len];

    let scanlines = unsafe {
        GetDIBits(
            hdc,
            cleanup.hbm_color,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if scanlines == 0 {
        return Err("GetDIBits failed for color bitmap".to_string());
    }

    // Legacy 32-bit icons may leave alpha all zero and rely on the 1-bit mask bitmap.
    if pixels.chunks_exact(4).all(|px| px[3] == 0) && !cleanup.hbm_mask.is_invalid() {
        let mut mask_pixels = vec![0u8; buf_len];
        let mask_lines = unsafe {
            GetDIBits(
                hdc,
                cleanup.hbm_mask,
                0,
                height,
                Some(mask_pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if mask_lines > 0 {
            for (px, mask) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                px[3] = if mask[0] == 0 { 255 } else { 0 };
            }
        }
    }

    // Convert BGRA -> RGBA
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encoding failed: {e}"))?;

    let encoded = BASE64_STANDARD.encode(&png_bytes);
    Ok(format!("data:image/png;base64,{encoded}"))
}

#[tauri::command]
pub fn get_exe_icon(path: String) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let resolved = resolve_exe_path(&path)
            .ok_or_else(|| format!("Executable path could not be resolved for '{path}'"))?;
        let wide_path = to_wide_null(&resolved.to_string_lossy());

        let mut shfi = SHFILEINFOW::default();
        let res = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide_path.as_ptr()),
                Default::default(),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };

        if res == 0 || shfi.hIcon.is_invalid() {
            return Err(format!("SHGetFileInfoW failed for '{}'", resolved.display()));
        }

        hicon_to_png_data_url(shfi.hIcon)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("Icon extraction is only supported on Windows".to_string())
    }
}

#[cfg(target_os = "windows")]
fn get_window_process_exe(hwnd: HWND) -> Option<String> {
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = vec![0u16; 1024];
    let mut len = buffer.len() as u32;

    let result = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }

    if result.is_err() || len == 0 {
        return None;
    }

    let full_path = String::from_utf16_lossy(&buffer[..len as usize]);
    Path::new(&full_path)
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
}

#[cfg(target_os = "windows")]
pub(crate) fn get_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn get_foreground_window_info() -> Option<(String, String, String)> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }

    let exe_name = resolve_window_exe(hwnd)?;
    let class_name = get_window_class(hwnd);

    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    let title = if title_len > 0 {
        let mut buf = vec![0u16; (title_len + 1) as usize];
        let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if copied > 0 {
            String::from_utf16_lossy(&buf[..copied as usize])
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    Some((exe_name, class_name, title))
}

#[cfg(target_os = "windows")]
fn is_app_window(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if hwnd == GetShellWindow() {
            return false;
        }
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            if !owner.is_invalid() {
                return false;
            }
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
            return false;
        }
        GetWindowTextLengthW(hwnd) > 0
    }
}

#[cfg(target_os = "windows")]
struct UwpChildSearch {
    host_pid: u32,
    app_exe: Option<String>,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn enum_uwp_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut child_pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut child_pid)) };
    let search = unsafe { &mut *(lparam.0 as *mut UwpChildSearch) };
    if child_pid != 0 && child_pid != search.host_pid {
        if let Some(exe) = get_window_process_exe(hwnd) {
            search.app_exe = Some(exe);
            return BOOL(0);
        }
    }
    BOOL(1)
}

#[cfg(target_os = "windows")]
fn resolve_window_exe(hwnd: HWND) -> Option<String> {
    let exe_name = get_window_process_exe(hwnd)?;
    if exe_name == "applicationframehost.exe" {
        let mut host_pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut host_pid)) };
        let mut search = UwpChildSearch {
            host_pid,
            app_exe: None,
        };
        unsafe {
            let _ = EnumChildWindows(
                Some(hwnd),
                Some(enum_uwp_child_proc),
                LPARAM(&mut search as *mut UwpChildSearch as isize),
            );
        }
        return search.app_exe.or(Some(exe_name));
    }
    Some(exe_name)
}

#[cfg(target_os = "windows")]
struct EnumAppsState {
    seen: HashSet<String>,
    apps: Vec<String>,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn enum_running_apps_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd) {
        return BOOL(1);
    }

    if let Some(exe_name) = resolve_window_exe(hwnd) {
        // Ignore the desktop shell window (Progman/WorkerW/Shell_TrayWnd)
        let class_name = get_window_class(hwnd);
        if exe_name == "explorer.exe"
            && matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            )
        {
            return BOOL(1);
        }

        let state = unsafe { &mut *(lparam.0 as *mut EnumAppsState) };
        if state.seen.insert(exe_name.clone()) {
            state.apps.push(exe_name);
        }
    }

    BOOL(1)
}

#[tauri::command]
pub fn get_running_apps() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        let mut state = EnumAppsState {
            seen: HashSet::new(),
            apps: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_running_apps_proc),
                LPARAM(&mut state as *mut EnumAppsState as isize),
            );
        }
        state.apps
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "windows")]
fn target_exe_candidates(path: &str) -> Vec<String> {
    let trimmed = path.trim().to_lowercase();
    if trimmed == "ms-settings:" {
        return vec!["systemsettings.exe".to_string()];
    }

    let file_name = Path::new(&trimmed)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(trimmed);

    match file_name.as_str() {
        "wt.exe" | "wt" => vec!["wt.exe".into(), "windowsterminal.exe".into()],
        "calc.exe" | "calc" => vec![
            "calc.exe".into(),
            "calculatorapp.exe".into(),
            "calculator.exe".into(),
        ],
        other => {
            if other.ends_with(".exe") {
                vec![other.to_string()]
            } else {
                vec![other.to_string(), format!("{other}.exe")]
            }
        }
    }
}

#[cfg(target_os = "windows")]
struct FindWindowState {
    targets: Vec<String>,
    found: Option<HWND>,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn find_matching_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd) {
        return BOOL(1);
    }

    let state = unsafe { &mut *(lparam.0 as *mut FindWindowState) };
    if let Some(exe_name) = resolve_window_exe(hwnd) {
        if exe_name == "explorer.exe" {
            let class_name = get_window_class(hwnd);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return BOOL(1);
            }
        }

        if state.targets.iter().any(|target| target == &exe_name) {
            state.found = Some(hwnd);
            return BOOL(0);
        }
    }

    BOOL(1)
}

#[cfg(target_os = "windows")]
fn focus_hwnd(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        let fg_hwnd = GetForegroundWindow();
        let fg_thread = if !fg_hwnd.is_invalid() {
            GetWindowThreadProcessId(fg_hwnd, None)
        } else {
            0
        };
        let current_thread = GetCurrentThreadId();

        let attached = if fg_thread != 0 && fg_thread != current_thread {
            AttachThreadInput(current_thread, fg_thread, true).as_bool()
        } else {
            false
        };

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if attached {
            let _ = AttachThreadInput(current_thread, fg_thread, false);
        }
    }
}

#[tauri::command]
pub fn focus_or_launch_app(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let targets = target_exe_candidates(&path);
        if !targets.is_empty() {
            let mut state = FindWindowState {
                targets,
                found: None,
            };
            unsafe {
                let _ = EnumWindows(
                    Some(find_matching_window_proc),
                    LPARAM(&mut state as *mut FindWindowState as isize),
                );
            }
            if let Some(hwnd) = state.found {
                focus_hwnd(hwnd);
                return Ok(());
            }
        }
    }

    spawn_app(&path)
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn extracts_notepad_icon_as_png_data_url() {
        let data_url = get_exe_icon("notepad.exe".to_string()).expect("notepad.exe icon");
        assert!(data_url.starts_with("data:image/png;base64,"));
        assert!(data_url.len() > 100);
    }

    #[test]
    fn enumerates_running_windows_without_panicking() {
        let apps = get_running_apps();
        assert!(apps.iter().all(|name| name == &name.to_lowercase()));
    }
}
