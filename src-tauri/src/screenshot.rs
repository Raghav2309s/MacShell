use serde::Serialize;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Size};

#[cfg(target_os = "windows")]
use crate::win32;
#[cfg(target_os = "windows")]
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
#[cfg(target_os = "windows")]
use image::codecs::png::PngEncoder;
#[cfg(target_os = "windows")]
use image::{ExtendedColorType, ImageEncoder};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    SRCCOPY,
};

#[derive(Debug, Clone, Serialize)]
pub struct ScreenshotResult {
    pub file_path: String,
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    pub preview_data_url: String,
}

#[tauri::command]
pub fn start_screenshot_overlay(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("screenshot-overlay")
        .ok_or_else(|| "screenshot-overlay window not found".to_string())?;

    if let Ok(Some(monitor)) = window
        .primary_monitor()
        .or_else(|_| window.current_monitor())
    {
        let pos = monitor.position();
        let size = monitor.size();
        let _ = window.set_position(Position::Physical(PhysicalPosition::new(pos.x, pos.y)));
        let _ = window.set_size(Size::Physical(PhysicalSize::new(size.width, size.height)));
    }

    let _ = window.emit("screenshot-overlay-reset", ());
    window
        .show()
        .map_err(|e| format!("Failed to show screenshot-overlay: {e}"))?;
    let _ = window.set_focus();
    Ok(())
}

#[tauri::command]
pub fn cancel_screenshot_overlay(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("screenshot-overlay") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
pub fn hide_screenshot_preview(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("screenshot-preview") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
pub fn open_screenshot_file(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win32::spawn_app(&path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
struct CaptureCleanup {
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
}

#[cfg(target_os = "windows")]
impl Drop for CaptureCleanup {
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
fn capture_region_png_bytes(x: i32, y: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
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

    let _cleanup = CaptureCleanup {
        screen_dc,
        mem_dc,
        bitmap,
    };

    let old_obj = unsafe { SelectObject(mem_dc, bitmap.into()) };
    let bitblt_res = unsafe {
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
    unsafe { SelectObject(mem_dc, old_obj) };

    if bitblt_res.is_err() {
        return Err("BitBlt failed to capture screen region".to_string());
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
    if lines == 0 {
        return Err("GetDIBits failed to read captured pixels".to_string());
    }

    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }

    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| format!("Failed to encode screenshot PNG: {e}"))?;

    Ok(png_bytes)
}

fn resolve_pictures_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .picture_dir()
        .or_else(|_| app.path().desktop_dir())
        .unwrap_or_else(|_| std::env::temp_dir())
}

#[tauri::command]
pub fn capture_screen_region(
    app: AppHandle,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Result<ScreenshotResult, String> {
    if let Some(overlay) = app.get_webview_window("screenshot-overlay") {
        let _ = overlay.hide();
    }

    // Give DWM a brief frame window to clear the overlay scrim before capturing.
    std::thread::sleep(Duration::from_millis(85));

    #[cfg(target_os = "windows")]
    {
        let monitor = app
            .get_webview_window("screenshot-overlay")
            .and_then(|w| w.primary_monitor().ok().flatten())
            .or_else(|| {
                app.get_webview_window("main")
                    .and_then(|w| w.primary_monitor().ok().flatten())
            });

        let (scale_factor, origin_x, origin_y) = match monitor {
            Some(m) => (m.scale_factor(), m.position().x, m.position().y),
            None => (1.0, 0, 0),
        };

        let phys_x = origin_x + (x * scale_factor).round() as i32;
        let phys_y = origin_y + (y * scale_factor).round() as i32;
        let phys_w = (width * scale_factor).round().max(1.0) as u32;
        let phys_h = (height * scale_factor).round().max(1.0) as u32;

        let png_bytes = capture_region_png_bytes(phys_x, phys_y, phys_w, phys_h)?;

        let pictures_dir = resolve_pictures_dir(&app);
        if !pictures_dir.exists() {
            fs::create_dir_all(&pictures_dir)
                .map_err(|e| format!("Failed to create Pictures folder: {e}"))?;
        }

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let file_name = format!("MacShell_Screenshot_{ts}.png");
        let save_path = pictures_dir.join(&file_name);
        fs::write(&save_path, &png_bytes)
            .map_err(|e| format!("Failed to save screenshot to {}: {e}", save_path.display()))?;

        let saved_name = file_name.clone();
        let b64 = BASE64_STANDARD.encode(&png_bytes);
        let preview_data_url = format!("data:image/png;base64,{b64}");
        let result = ScreenshotResult {
            file_path: save_path.to_string_lossy().to_string(),
            file_name,
            width: phys_w,
            height: phys_h,
            preview_data_url,
        };

        let _ = app.emit("screenshot-captured", &result);
        crate::notifications::record_notification(
            Some(&app),
            "Screenshot",
            "Screenshot Saved",
            &format!("{saved_name} ({phys_w}×{phys_h})"),
            "camera",
        );

        if let Some(preview_win) = app.get_webview_window("screenshot-preview") {
            if let Ok(Some(m)) = preview_win
                .primary_monitor()
                .or_else(|_| preview_win.current_monitor())
            {
                let sf = m.scale_factor();
                let wa = m.work_area();
                let pw = (224.0 * sf).round() as i32;
                let ph = (156.0 * sf).round() as i32;
                let margin = (16.0 * sf).round() as i32;
                let px = wa.position.x + wa.size.width as i32 - pw - margin;
                let py = wa.position.y + wa.size.height as i32 - ph - margin;
                let _ = preview_win.set_position(Position::Physical(PhysicalPosition::new(px, py)));
            }
            let _ = preview_win.show();
            let _ = preview_win.emit("screenshot-preview-show", &result);
        }

        Ok(result)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (x, y, width, height);
        Err("Screen capture is only supported on Windows".to_string())
    }
}
