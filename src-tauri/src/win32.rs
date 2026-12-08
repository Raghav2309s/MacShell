use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

#[cfg(target_os = "windows")]
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
#[cfg(target_os = "windows")]
use image::codecs::png::PngEncoder;
#[cfg(target_os = "windows")]
use image::{ExtendedColorType, ImageEncoder};
#[cfg(target_os = "windows")]
use windows::core::{BOOL, Interface, PCWSTR, PWSTR};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    GetObjectW, ReleaseDC, SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC, SRCCOPY,
};
#[cfg(target_os = "windows")]
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, STGM,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::{
    IShellLinkW, SHGetFileInfoW, ShellExecuteW, ShellLink, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, EnumChildWindows, EnumWindows, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetIconInfo, GetShellWindow, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    IsZoomed, PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE,
    GW_OWNER, HICON, ICONINFO, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE,
    SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, WM_CLOSE, WS_CAPTION, WS_EX_TOOLWINDOW,
};

pub fn spawn_app(path: &str) -> Result<(), String> {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return Err("Application path cannot be empty".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        std::thread::spawn(move || {
            let hr = unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            };
            let should_uninit = hr.is_ok();

            let verb = to_wide_null("open");
            let file = to_wide_null(&trimmed);
            unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR(verb.as_ptr()),
                    PCWSTR(file.as_ptr()),
                    None,
                    None,
                    SW_SHOWNORMAL,
                );
            }

            if should_uninit {
                unsafe { CoUninitialize() };
            }
        });
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = trimmed;
        Ok(())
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
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(target_os = "windows")]
fn icon_cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("MacShell").join("icon-cache");
    if !dir.exists() {
        fs::create_dir_all(&dir).ok()?;
    }
    Some(dir)
}

#[cfg(target_os = "windows")]
fn icon_cache_file_for_exe(resolved: &Path) -> Option<PathBuf> {
    let dir = icon_cache_dir()?;
    let modified_nanos: u128 = fs::metadata(resolved)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let canonical_key = format!(
        "{}|{}",
        resolved.to_string_lossy().to_lowercase(),
        modified_nanos
    );
    let hash = fnv1a_64(canonical_key.as_bytes());
    Some(dir.join(format!("{hash:016x}.png")))
}

#[cfg(target_os = "windows")]
fn hicon_to_png_bytes(hicon: HICON) -> Result<Vec<u8>, String> {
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

    Ok(png_bytes)
}

#[cfg(target_os = "windows")]
struct IconComGuard {
    should_uninit: bool,
}

#[cfg(target_os = "windows")]
impl IconComGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for IconComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

#[tauri::command]
pub fn get_exe_icon(path: String) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let _com = IconComGuard::init();
        let resolved = resolve_exe_path(&path)
            .ok_or_else(|| format!("Executable path could not be resolved for '{path}'"))?;

        let cache_file = icon_cache_file_for_exe(&resolved);
        if let Some(ref cache_path) = cache_file {
            if cache_path.is_file() {
                if let Ok(cached_png) = fs::read(cache_path) {
                    if !cached_png.is_empty() {
                        let encoded = BASE64_STANDARD.encode(&cached_png);
                        return Ok(format!("data:image/png;base64,{encoded}"));
                    }
                }
            }
        }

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

        let png_bytes = hicon_to_png_bytes(shfi.hIcon)?;
        if let Some(ref cache_path) = cache_file {
            let _ = fs::write(cache_path, &png_bytes);
        }

        let encoded = BASE64_STANDARD.encode(&png_bytes);
        Ok(format!("data:image/png;base64,{encoded}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("Icon extraction is only supported on Windows".to_string())
    }
}

#[cfg(target_os = "windows")]
fn get_window_process_full_path(hwnd: HWND) -> Option<String> {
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

    Some(String::from_utf16_lossy(&buffer[..len as usize]))
}

#[cfg(target_os = "windows")]
fn get_window_process_exe(hwnd: HWND) -> Option<String> {
    let full_path = get_window_process_full_path(hwnd)?;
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
static LNK_TARGET_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

#[cfg(target_os = "windows")]
fn resolve_lnk_target_exe(lnk_path: &str) -> Option<String> {
    let cache = LNK_TARGET_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = lnk_path.to_lowercase();
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
    }

    let _com = IconComGuard::init();
    let resolved = (|| -> Option<String> {
        let shell_link: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let persist_file: IPersistFile = shell_link.cast().ok()?;
        let wide = to_wide_null(lnk_path);
        unsafe { persist_file.Load(PCWSTR(wide.as_ptr()), STGM(0)) }.ok()?;

        let mut buf = [0u16; 1024];
        unsafe { shell_link.GetPath(&mut buf, std::ptr::null_mut(), 0) }.ok()?;
        let nul_pos = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let target = String::from_utf16_lossy(&buf[..nul_pos]);
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return None;
        }
        Path::new(trimmed)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
    })();

    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, resolved.clone());
    }
    resolved
}

#[cfg(target_os = "windows")]
pub(crate) fn target_exe_candidates(path: &str) -> Vec<String> {
    let trimmed = path.trim().to_lowercase();
    if trimmed == "ms-settings:" {
        return vec!["systemsettings.exe".to_string()];
    }

    if trimmed.ends_with(".lnk") {
        if let Some(target_exe) = resolve_lnk_target_exe(path.trim()) {
            return vec![target_exe];
        }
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

#[tauri::command]
pub fn resolve_process_candidates(paths: Vec<String>) -> HashMap<String, Vec<String>> {
    let mut map = HashMap::new();
    #[cfg(target_os = "windows")]
    {
        for p in paths {
            let cands = target_exe_candidates(&p);
            map.insert(p, cands);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for p in paths {
            map.insert(p, Vec::new());
        }
    }
    map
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
        if let Some(hwnd) = find_matching_window(&path) {
            focus_hwnd(hwnd);
            return Ok(());
        }
    }

    spawn_app(&path)
}

#[cfg(target_os = "windows")]
pub(crate) fn find_matching_window(path: &str) -> Option<HWND> {
    let targets = target_exe_candidates(path);
    if targets.is_empty() {
        return None;
    }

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
    state.found
}

#[cfg(target_os = "windows")]
struct TopmostAppState {
    found: Option<(HWND, String)>,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn topmost_non_macshell_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd) || unsafe { IsIconic(hwnd) }.as_bool() {
        return BOOL(1);
    }

    if let Some(exe_name) = resolve_window_exe(hwnd) {
        if exe_name.eq_ignore_ascii_case("macshell.exe") {
            return BOOL(1);
        }
        if exe_name == "explorer.exe" {
            let class_name = get_window_class(hwnd);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return BOOL(1);
            }
        }
        let state = unsafe { &mut *(lparam.0 as *mut TopmostAppState) };
        state.found = Some((hwnd, exe_name));
        return BOOL(0);
    }

    BOOL(1)
}

#[cfg(target_os = "windows")]
pub(crate) fn topmost_non_macshell_window() -> Option<(HWND, String)> {
    let mut state = TopmostAppState { found: None };
    unsafe {
        let _ = EnumWindows(
            Some(topmost_non_macshell_proc),
            LPARAM(&mut state as *mut TopmostAppState as isize),
        );
    }
    state.found
}

#[cfg(target_os = "windows")]
pub(crate) fn is_window_minimized(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd) }.as_bool()
}

#[cfg(target_os = "windows")]
pub(crate) fn focus_window_hwnd(hwnd: HWND) {
    focus_hwnd(hwnd);
}

#[cfg(target_os = "windows")]
pub(crate) fn minimize_window_hwnd(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn get_window_bounds(hwnd: HWND) -> Option<(i32, i32, u32, u32)> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    let width = (rect.right - rect.left).max(1) as u32;
    let height = (rect.bottom - rect.top).max(1) as u32;
    Some((rect.left, rect.top, width, height))
}

#[cfg(target_os = "windows")]
struct SnapshotCleanup {
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
}

#[cfg(target_os = "windows")]
impl Drop for SnapshotCleanup {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
            }
            if !self.screen_dc.is_invalid() {
                let _ = ReleaseDC(None, self.screen_dc);
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn capture_window_snapshot_data_url(
    hwnd: HWND,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<String, String> {
    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.is_invalid() {
        return Err("GetDC(None) failed".to_string());
    }

    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    if mem_dc.is_invalid() {
        unsafe { ReleaseDC(None, screen_dc) };
        return Err("CreateCompatibleDC failed".to_string());
    }

    let bitmap = unsafe { CreateCompatibleBitmap(screen_dc, width as i32, height as i32) };
    if bitmap.is_invalid() {
        unsafe {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
        }
        return Err("CreateCompatibleBitmap failed".to_string());
    }

    let _cleanup = SnapshotCleanup {
        screen_dc,
        mem_dc,
        bitmap,
    };

    let old_obj = unsafe { SelectObject(mem_dc, bitmap.into()) };
    // PW_RENDERFULLCONTENT = 2 captures modern DWM/DirectComposition windows reliably.
    let printed = unsafe { PrintWindow(hwnd, mem_dc, PRINT_WINDOW_FLAGS(2)) }.as_bool();
    if !printed {
        let _ = unsafe {
            BitBlt(
                mem_dc,
                0,
                0,
                width as i32,
                height as i32,
                Some(screen_dc),
                x,
                y,
                SRCCOPY,
            )
        };
    }
    unsafe { SelectObject(mem_dc, old_obj) };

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

    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        GetDIBits(
            mem_dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return Err("GetDIBits failed for window snapshot".to_string());
    }

    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }

    let rgba = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "Invalid snapshot pixel buffer".to_string())?;

    // Downscale large snapshots so the Genie warp animation runs smoothly at 60fps.
    let max_dim = 680u32;
    let final_img = if width > max_dim || height > max_dim {
        let scale = (max_dim as f32 / width.max(height) as f32).min(1.0);
        let nw = (width as f32 * scale).round().max(1.0) as u32;
        let nh = (height as f32 * scale).round().max(1.0) as u32;
        image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        rgba
    };

    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(
            final_img.as_raw(),
            final_img.width(),
            final_img.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("Failed to encode snapshot PNG: {e}"))?;

    let b64 = BASE64_STANDARD.encode(&png_bytes);
    Ok(format!("data:image/png;base64,{b64}"))
}

#[cfg(target_os = "windows")]
struct ClampWindowsState {
    primary_x: i32,
    primary_y: i32,
    primary_w: i32,
    primary_h: i32,
    min_top_y: i32,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn clamp_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd)
        || unsafe { IsIconic(hwnd) }.as_bool()
        || unsafe { IsZoomed(hwnd) }.as_bool()
    {
        return BOOL(1);
    }

    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    if (style & WS_CAPTION.0) != WS_CAPTION.0 {
        return BOOL(1);
    }

    if let Some(exe_name) = resolve_window_exe(hwnd) {
        if exe_name.eq_ignore_ascii_case("macshell.exe") {
            return BOOL(1);
        }
        if exe_name == "explorer.exe" {
            let class_name = get_window_class(hwnd);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return BOOL(1);
            }
        }
    }

    let state = unsafe { &*(lparam.0 as *const ClampWindowsState) };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return BOOL(1);
    }

    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    if w <= 0 || h <= 0 || (w >= state.primary_w && h >= state.primary_h) {
        return BOOL(1);
    }

    let center_x = rect.left + w / 2;
    let on_primary_x = center_x >= state.primary_x && center_x < state.primary_x + state.primary_w;
    if on_primary_x && rect.top >= state.primary_y - 32 && rect.top < state.min_top_y {
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                rect.left,
                state.min_top_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    BOOL(1)
}

#[cfg(target_os = "windows")]
pub(crate) fn clamp_windows_below_menubar(
    primary_x: i32,
    primary_y: i32,
    primary_w: i32,
    primary_h: i32,
    min_top_y: i32,
) {
    // Do not fight the user while they are actively dragging a window.
    let lbutton_down = (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000) != 0;
    if lbutton_down {
        return;
    }

    let state = ClampWindowsState {
        primary_x,
        primary_y,
        primary_w,
        primary_h,
        min_top_y,
    };
    unsafe {
        let _ = EnumWindows(
            Some(clamp_window_proc),
            LPARAM(&state as *const ClampWindowsState as isize),
        );
    }
}

#[cfg(target_os = "windows")]
struct OverlapSearchState {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    overlaps: bool,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn check_overlap_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd) || unsafe { IsIconic(hwnd) }.as_bool() {
        return BOOL(1);
    }

    if let Some(exe_name) = resolve_window_exe(hwnd) {
        if exe_name.eq_ignore_ascii_case("macshell.exe") {
            return BOOL(1);
        }
        if exe_name == "explorer.exe" {
            let class_name = get_window_class(hwnd);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return BOOL(1);
            }
        }
    }

    let state = unsafe { &mut *(lparam.0 as *mut OverlapSearchState) };
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return BOOL(1);
    }

    let intersects = rect.left < state.right
        && rect.right > state.left
        && rect.top < state.bottom
        && rect.bottom > state.top;
    if intersects {
        state.overlaps = true;
        return BOOL(0);
    }

    BOOL(1)
}

#[cfg(target_os = "windows")]
pub(crate) fn has_window_overlapping_rect(left: i32, top: i32, right: i32, bottom: i32) -> bool {
    let mut state = OverlapSearchState {
        left,
        top,
        right,
        bottom,
        overlaps: false,
    };
    unsafe {
        let _ = EnumWindows(
            Some(check_overlap_proc),
            LPARAM(&mut state as *mut OverlapSearchState as isize),
        );
    }
    state.overlaps
}

#[cfg(target_os = "windows")]
pub(crate) fn get_cursor_pos() -> Option<(i32, i32)> {
    let mut pt = windows::Win32::Foundation::POINT::default();
    unsafe { GetCursorPos(&mut pt) }.ok()?;
    Some((pt.x, pt.y))
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowPreview {
    pub hwnd_id: isize,
    pub title: String,
    pub thumbnail_data_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningAppInfo {
    pub exe_name: String,
    pub display_name: String,
    pub hwnd_id: isize,
    pub is_minimized: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserFolders {
    pub downloads: String,
    pub documents: String,
    pub pictures: String,
}

#[cfg(target_os = "windows")]
static WINDOW_THUMBNAIL_CACHE: OnceLock<Mutex<HashMap<isize, String>>> = OnceLock::new();
#[cfg(target_os = "windows")]
static EXE_THUMBNAIL_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
#[cfg(target_os = "windows")]
static INSTALLED_APPS_CACHE: OnceLock<Mutex<Option<Vec<InstalledApp>>>> = OnceLock::new();

#[cfg(target_os = "windows")]
fn window_thumbnail_cache() -> &'static Mutex<HashMap<isize, String>> {
    WINDOW_THUMBNAIL_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(target_os = "windows")]
fn exe_thumbnail_cache() -> &'static Mutex<HashMap<String, String>> {
    EXE_THUMBNAIL_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(target_os = "windows")]
fn read_window_title(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if copied > 0 {
        String::from_utf16_lossy(&buf[..copied as usize])
    } else {
        String::new()
    }
}

#[cfg(target_os = "windows")]
fn capture_scaled_window_thumbnail(
    hwnd: HWND,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    max_w: u32,
    max_h: u32,
) -> Result<String, String> {
    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.is_invalid() {
        return Err("GetDC(None) failed".to_string());
    }

    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    if mem_dc.is_invalid() {
        unsafe { ReleaseDC(None, screen_dc) };
        return Err("CreateCompatibleDC failed".to_string());
    }

    let bitmap = unsafe { CreateCompatibleBitmap(screen_dc, width as i32, height as i32) };
    if bitmap.is_invalid() {
        unsafe {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
        }
        return Err("CreateCompatibleBitmap failed".to_string());
    }

    let _cleanup = SnapshotCleanup {
        screen_dc,
        mem_dc,
        bitmap,
    };

    let old_obj = unsafe { SelectObject(mem_dc, bitmap.into()) };
    let printed = unsafe { PrintWindow(hwnd, mem_dc, PRINT_WINDOW_FLAGS(2)) }.as_bool();
    if !printed {
        let _ = unsafe {
            BitBlt(
                mem_dc,
                0,
                0,
                width as i32,
                height as i32,
                Some(screen_dc),
                x,
                y,
                SRCCOPY,
            )
        };
    }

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

    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        GetDIBits(
            mem_dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };

    // Some GPU-accelerated windows return all-zero RGB via PrintWindow; fall back to BitBlt.
    let all_black = lines > 0 && pixels.chunks_exact(4).take(1200).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0);
    if all_black && printed {
        let _ = unsafe {
            BitBlt(
                mem_dc,
                0,
                0,
                width as i32,
                height as i32,
                Some(screen_dc),
                x,
                y,
                SRCCOPY,
            )
        };
        let _ = unsafe {
            GetDIBits(
                mem_dc,
                bitmap,
                0,
                height,
                Some(pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
    }

    unsafe { SelectObject(mem_dc, old_obj) };

    if lines == 0 {
        return Err("GetDIBits failed for preview".to_string());
    }

    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }

    let rgba = image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| "Invalid preview pixel buffer".to_string())?;

    let scale = (max_w as f32 / width as f32)
        .min(max_h as f32 / height as f32)
        .min(1.0);
    let tw = (width as f32 * scale).round().max(1.0) as u32;
    let th = (height as f32 * scale).round().max(1.0) as u32;
    let resized = image::imageops::resize(&rgba, tw, th, image::imageops::FilterType::Triangle);

    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(
            resized.as_raw(),
            resized.width(),
            resized.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("Failed to encode preview PNG: {e}"))?;

    let b64 = BASE64_STANDARD.encode(&png_bytes);
    Ok(format!("data:image/png;base64,{b64}"))
}

#[cfg(target_os = "windows")]
fn store_thumbnail_cache(hwnd: HWND, exe_name: Option<&str>, data_url: &str) {
    if data_url.is_empty() {
        return;
    }
    if let Ok(mut guard) = window_thumbnail_cache().lock() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(hwnd.0 as isize, data_url.to_string());
    }
    if let Some(exe) = exe_name {
        if let Ok(mut guard) = exe_thumbnail_cache().lock() {
            if guard.len() > 64 {
                guard.clear();
            }
            guard.insert(exe.to_lowercase(), data_url.to_string());
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn cache_window_thumbnail_for_hwnd(hwnd: HWND) {
    if is_window_minimized(hwnd) {
        return;
    }
    let Some((wx, wy, ww, wh)) = get_window_bounds(hwnd) else {
        return;
    };
    if ww < 80 || wh < 80 {
        return;
    }
    if let Ok(url) = capture_scaled_window_thumbnail(hwnd, wx, wy, ww, wh, 220, 135) {
        let exe = resolve_window_exe(hwnd);
        store_thumbnail_cache(hwnd, exe.as_deref(), &url);
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn cache_topmost_window_thumbnail() {
    if let Some((hwnd, exe_name)) = topmost_non_macshell_window() {
        if let Some((wx, wy, ww, wh)) = get_window_bounds(hwnd) {
            if ww >= 80 && wh >= 80 {
                if let Ok(url) = capture_scaled_window_thumbnail(hwnd, wx, wy, ww, wh, 220, 135) {
                    store_thumbnail_cache(hwnd, Some(&exe_name), &url);
                }
            }
        }
    }
}

#[tauri::command]
pub async fn get_window_preview(path: String) -> Result<Option<WindowPreview>, String> {
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let Some(hwnd) = find_matching_window(&path) else {
                return Ok(None);
            };

            let title = read_window_title(hwnd);
            let exe_name = resolve_window_exe(hwnd);

            if is_window_minimized(hwnd) {
                let cached = window_thumbnail_cache()
                    .lock()
                    .ok()
                    .and_then(|g| g.get(&(hwnd.0 as isize)).cloned())
                    .or_else(|| {
                        exe_name.as_deref().and_then(|exe| {
                            exe_thumbnail_cache()
                                .lock()
                                .ok()
                                .and_then(|g| g.get(&exe.to_lowercase()).cloned())
                        })
                    })
                    .unwrap_or_default();

                return Ok(Some(WindowPreview {
                    hwnd_id: hwnd.0 as isize,
                    title: if title.is_empty() { path } else { title },
                    thumbnail_data_url: cached,
                }));
            }

            let Some((wx, wy, ww, wh)) = get_window_bounds(hwnd) else {
                return Ok(None);
            };

            let thumbnail_data_url =
                capture_scaled_window_thumbnail(hwnd, wx, wy, ww, wh, 220, 135)
                    .unwrap_or_default();

            store_thumbnail_cache(hwnd, exe_name.as_deref(), &thumbnail_data_url);

            Ok(Some(WindowPreview {
                hwnd_id: hwnd.0 as isize,
                title: if title.is_empty() { path } else { title },
                thumbnail_data_url,
            }))
        })
        .await
        .map_err(|e| format!("Preview task failed: {e}"))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(None)
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn enum_detailed_apps_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !is_app_window(hwnd) {
        return BOOL(1);
    }

    if let Some(exe_name) = resolve_window_exe(hwnd) {
        if exe_name.eq_ignore_ascii_case("macshell.exe") {
            return BOOL(1);
        }
        let class_name = get_window_class(hwnd);
        if exe_name == "explorer.exe"
            && matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            )
        {
            return BOOL(1);
        }

        let title = read_window_title(hwnd);
        let display_name = if !title.trim().is_empty() {
            title
        } else {
            exe_name
                .strip_suffix(".exe")
                .unwrap_or(&exe_name)
                .to_string()
        };

        let list = unsafe { &mut *(lparam.0 as *mut Vec<RunningAppInfo>) };
        list.push(RunningAppInfo {
            exe_name,
            display_name,
            hwnd_id: hwnd.0 as isize,
            is_minimized: is_window_minimized(hwnd),
        });
    }

    BOOL(1)
}

#[tauri::command]
pub fn get_running_apps_detailed() -> Vec<RunningAppInfo> {
    #[cfg(target_os = "windows")]
    {
        let mut list = Vec::new();
        unsafe {
            let _ = EnumWindows(
                Some(enum_detailed_apps_proc),
                LPARAM(&mut list as *mut Vec<RunningAppInfo> as isize),
            );
        }
        list
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[tauri::command]
pub fn get_minimized_windows() -> Vec<WindowPreview> {
    #[cfg(target_os = "windows")]
    {
        let apps = get_running_apps_detailed();
        apps.into_iter()
            .filter(|a| a.is_minimized)
            .map(|a| {
                let cached = window_thumbnail_cache()
                    .lock()
                    .ok()
                    .and_then(|g| g.get(&a.hwnd_id).cloned())
                    .or_else(|| {
                        exe_thumbnail_cache()
                            .lock()
                            .ok()
                            .and_then(|g| g.get(&a.exe_name).cloned())
                    })
                    .unwrap_or_default();
                WindowPreview {
                    hwnd_id: a.hwnd_id,
                    title: a.display_name,
                    thumbnail_data_url: cached,
                }
            })
            .collect()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[tauri::command]
pub fn focus_window_by_hwnd(hwnd_id: isize) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if hwnd_id != 0 {
            let hwnd = HWND(hwnd_id as *mut core::ffi::c_void);
            focus_hwnd(hwnd);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_id;
    }
    Ok(())
}

#[tauri::command]
pub fn maximize_active_window() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        if let Some((hwnd, _)) = topmost_non_macshell_window() {
            unsafe {
                if IsZoomed(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                }
            }
            return Ok(true);
        }
        Ok(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(false)
    }
}

#[tauri::command]
pub fn close_active_window() -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        if let Some((hwnd, _)) = topmost_non_macshell_window() {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return Ok(true);
        }
        Ok(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(false)
    }
}

#[tauri::command]
pub fn is_desktop_focused() -> bool {
    #[cfg(target_os = "windows")]
    {
        let fg = unsafe { GetForegroundWindow() };
        if fg.is_invalid() || fg == unsafe { GetShellWindow() } {
            return true;
        }
        if let Some(exe) = get_window_process_exe(fg) {
            if exe == "explorer.exe" {
                let cls = get_window_class(fg);
                if matches!(
                    cls.as_str(),
                    "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                ) {
                    return true;
                }
            }
            if exe.eq_ignore_ascii_case("macshell.exe") {
                return true;
            }
            return false;
        }
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

#[tauri::command]
pub fn get_user_folders() -> UserFolders {
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"));
    UserFolders {
        downloads: profile.join("Downloads").to_string_lossy().to_string(),
        documents: profile.join("Documents").to_string_lossy().to_string(),
        pictures: profile.join("Pictures").to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub fn close_app_window(hwnd_id: isize) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if hwnd_id != 0 {
            let hwnd = HWND(hwnd_id as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_id;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub name: String,
    pub path: String,
    pub icon_data_url: Option<String>,
}

#[cfg(target_os = "windows")]
fn collect_shortcuts_recursive(
    dir: &Path,
    depth: usize,
    by_name: &mut HashMap<String, (String, PathBuf)>,
) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_shortcuts_recursive(&path, depth + 1, by_name);
            continue;
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();
        if ext != "lnk" && ext != "exe" {
            continue;
        }

        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let display_name = stem.trim().to_string();
        if display_name.is_empty() {
            continue;
        }

        let lower = display_name.to_lowercase();
        if lower.contains("uninstall")
            || lower.contains("readme")
            || lower.contains("release notes")
            || lower.contains("documentation")
            || lower.contains("website")
            || lower.contains("license")
        {
            continue;
        }

        by_name.entry(lower).or_insert((display_name, path));
    }
}

#[tauri::command]
pub async fn scan_installed_apps() -> Result<Vec<InstalledApp>, String> {
    #[cfg(target_os = "windows")]
    {
        let cache = INSTALLED_APPS_CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(guard) = cache.lock() {
            if let Some(ref cached) = *guard {
                return Ok(cached.clone());
            }
        }

        let apps = tauri::async_runtime::spawn_blocking(|| {
            let _com = IconComGuard::init();
            let mut by_name: HashMap<String, (String, PathBuf)> = HashMap::new();

            for env_var in ["ProgramData", "APPDATA"] {
                if let Some(base) = std::env::var_os(env_var) {
                    let start_dir = PathBuf::from(base)
                        .join("Microsoft")
                        .join("Windows")
                        .join("Start Menu")
                        .join("Programs");
                    if start_dir.is_dir() {
                        collect_shortcuts_recursive(&start_dir, 0, &mut by_name);
                    }
                }
            }

            let mut items: Vec<(String, PathBuf)> = by_name.into_values().collect();
            items.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

            items
                .into_iter()
                .map(|(name, path)| {
                    let path_str = path.to_string_lossy().to_string();
                    let icon_data_url = get_exe_icon(path_str.clone()).ok();
                    InstalledApp {
                        name,
                        path: path_str,
                        icon_data_url,
                    }
                })
                .collect::<Vec<InstalledApp>>()
        })
        .await
        .map_err(|e| format!("Start Menu scan failed: {e}"))?;

        if let Ok(mut guard) = cache.lock() {
            *guard = Some(apps.clone());
        }
        Ok(apps)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Vec::new())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowOverviewItem {
    pub hwnd_id: isize,
    pub exe_name: String,
    pub app_name: String,
    pub title: String,
    pub is_minimized: bool,
    pub is_focused: bool,
    pub thumbnail_data_url: String,
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BluetoothBatteryDevice {
    pub name: String,
    pub percent: u8,
    pub kind: String,
}

#[cfg(target_os = "windows")]
fn resolve_window_full_path(hwnd: HWND) -> Option<String> {
    let exe_name = get_window_process_exe(hwnd)?;
    if exe_name != "applicationframehost.exe" {
        return get_window_process_full_path(hwnd);
    }
    struct PathSearch {
        host_pid: u32,
        path: Option<String>,
    }
    unsafe extern "system" fn enum_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut child_pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut child_pid)) };
        let search = unsafe { &mut *(lparam.0 as *mut PathSearch) };
        if child_pid != 0 && child_pid != search.host_pid {
            if let Some(p) = get_window_process_full_path(hwnd) {
                search.path = Some(p);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut host_pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut host_pid)) };
    let mut search = PathSearch {
        host_pid,
        path: None,
    };
    unsafe {
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(enum_child),
            LPARAM(&mut search as *mut PathSearch as isize),
        );
    }
    search.path.or_else(|| get_window_process_full_path(hwnd))
}

#[cfg(target_os = "windows")]
fn friendly_app_label(exe_name: &str) -> String {
    let stem = exe_name.strip_suffix(".exe").unwrap_or(exe_name);
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().to_string() + chars.as_str(),
        None => "App".to_string(),
    }
}

#[tauri::command]
pub async fn get_all_window_previews() -> Result<Vec<WindowOverviewItem>, String> {
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let fg_hwnd = unsafe { GetForegroundWindow() }.0 as isize;
            let apps = get_running_apps_detailed();
            let mut items = Vec::with_capacity(apps.len().min(24));

            for app in apps.into_iter().take(24) {
                let hwnd = HWND(app.hwnd_id as *mut core::ffi::c_void);
                let title = read_window_title(hwnd);
                let icon_source = resolve_window_full_path(hwnd).unwrap_or_else(|| app.exe_name.clone());
                let icon_data_url = get_exe_icon(icon_source)
                    .or_else(|_| get_exe_icon(app.exe_name.clone()))
                    .ok();

                let cached_thumb = || {
                    window_thumbnail_cache()
                        .lock()
                        .ok()
                        .and_then(|g| g.get(&app.hwnd_id).cloned())
                        .or_else(|| {
                            exe_thumbnail_cache()
                                .lock()
                                .ok()
                                .and_then(|g| g.get(&app.exe_name.to_lowercase()).cloned())
                        })
                        .unwrap_or_default()
                };

                let thumbnail_data_url = if app.is_minimized {
                    cached_thumb()
                } else if let Some((wx, wy, ww, wh)) = get_window_bounds(hwnd) {
                    if ww >= 80 && wh >= 80 {
                        let live = capture_scaled_window_thumbnail(hwnd, wx, wy, ww, wh, 320, 200)
                            .unwrap_or_else(|_| cached_thumb());
                        store_thumbnail_cache(hwnd, Some(&app.exe_name), &live);
                        live
                    } else {
                        cached_thumb()
                    }
                } else {
                    cached_thumb()
                };

                items.push(WindowOverviewItem {
                    hwnd_id: app.hwnd_id,
                    app_name: friendly_app_label(&app.exe_name),
                    exe_name: app.exe_name,
                    title: if title.trim().is_empty() {
                        app.display_name
                    } else {
                        title
                    },
                    is_minimized: app.is_minimized,
                    is_focused: app.hwnd_id == fg_hwnd,
                    thumbnail_data_url,
                    icon_data_url,
                });
            }

            Ok(items)
        })
        .await
        .map_err(|e| format!("Window overview scan failed: {e}"))?
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Vec::new())
    }
}

#[tauri::command]
pub fn close_window_by_hwnd(hwnd_id: isize) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        if hwnd_id == 0 {
            return Ok(false);
        }
        let hwnd = HWND(hwnd_id as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        Ok(true)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_id;
        Ok(false)
    }
}

#[tauri::command]
pub async fn get_bluetooth_battery_devices() -> Vec<BluetoothBatteryDevice> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$items = Get-PnpDevice -Class Bluetooth -Status OK | ForEach-Object {
  $prop = $_ | Get-PnpDeviceProperty -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2'
  if ($prop -and $null -ne $prop.Data) {
    $pct = [int]$prop.Data
    if ($pct -ge 0 -and $pct -le 100) {
      [pscustomobject]@{ Name = $_.FriendlyName; Percent = $pct }
    }
  }
}
if ($items) { $items | ConvertTo-Json -Compress }
"#;

        tauri::async_runtime::spawn_blocking(move || {
            let Ok(output) = Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            else {
                return Vec::new();
            };

            if !output.status.success() {
                return Vec::new();
            }

            let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if raw.is_empty() {
                return Vec::new();
            }

            let parsed: serde_json::Value = match serde_json::from_str(&raw) {
                Ok(v) => v,
                Err(_) => return Vec::new(),
            };

            let rows = match parsed {
                serde_json::Value::Array(arr) => arr,
                obj @ serde_json::Value::Object(_) => vec![obj],
                _ => return Vec::new(),
            };

            rows.into_iter()
                .filter_map(|row| {
                    let name = row.get("Name")?.as_str()?.trim().to_string();
                    let percent = row.get("Percent")?.as_u64()? as u8;
                    if name.is_empty() {
                        return None;
                    }
                    let lower = name.to_lowercase();
                    let kind = if lower.contains("mouse") {
                        "mouse"
                    } else if lower.contains("keyboard") || lower.contains("key") {
                        "keyboard"
                    } else {
                        "audio"
                    };
                    Some(BluetoothBatteryDevice {
                        name,
                        percent: percent.min(100),
                        kind: kind.to_string(),
                    })
                })
                .take(4)
                .collect()
        })
        .await
        .unwrap_or_default()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_caches_notepad_icon_on_disk() {
        let resolved = resolve_exe_path("notepad.exe").expect("resolve notepad.exe");
        let cache_file = icon_cache_file_for_exe(&resolved).expect("cache path");
        let data_url = get_exe_icon("notepad.exe".to_string()).expect("notepad.exe icon");
        assert!(data_url.starts_with("data:image/png;base64,"));
        assert!(data_url.len() > 100);
        assert!(cache_file.is_file());

        // Second call should read seamlessly from disk cache.
        let cached_url = get_exe_icon("notepad.exe".to_string()).expect("cached icon");
        assert_eq!(data_url, cached_url);
    }

    #[test]
    fn extracts_settings_icon_when_available() {
        let settings_path = Path::new(r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe");
        if settings_path.is_file() {
            let data_url = get_exe_icon("ms-settings:".to_string()).expect("settings icon");
            assert!(data_url.starts_with("data:image/png;base64,"));
        }
    }

    #[test]
    fn enumerates_running_windows_without_panicking() {
        let apps = get_running_apps();
        assert!(apps.iter().all(|name| name == &name.to_lowercase()));
    }
}
