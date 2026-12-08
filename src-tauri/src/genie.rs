use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Size};

#[cfg(target_os = "windows")]
use crate::{pinned, win32};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HWND;

#[derive(Debug, Clone, Serialize)]
pub struct GeniePayload {
    pub hwnd_id: isize,
    pub image_data_url: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub target_x: f64,
    pub target_y: f64,
}

#[cfg(target_os = "windows")]
fn start_genie_for_hwnd(
    app: &AppHandle,
    hwnd: HWND,
    dock_target_x: f64,
    dock_target_y: f64,
) -> Result<(), String> {
    let (phys_x, phys_y, phys_w, phys_h) = win32::get_window_bounds(hwnd)
        .ok_or_else(|| "Failed to read target window bounds".to_string())?;

    win32::cache_window_thumbnail_for_hwnd(hwnd);

    let snapshot_url =
        win32::capture_window_snapshot_data_url(hwnd, phys_x, phys_y, phys_w, phys_h)?;

    let overlay = app
        .get_webview_window("genie-overlay")
        .ok_or_else(|| "genie-overlay window not found".to_string())?;

    let (scale_factor, monitor_x, monitor_y, monitor_w, monitor_h) = overlay
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            (
                m.scale_factor(),
                m.position().x,
                m.position().y,
                m.size().width,
                m.size().height,
            )
        })
        .unwrap_or((1.0, 0, 0, 1920, 1080));

    let _ = overlay.set_position(Position::Physical(PhysicalPosition::new(
        monitor_x, monitor_y,
    )));
    let _ = overlay.set_size(Size::Physical(PhysicalSize::new(monitor_w, monitor_h)));

    let payload = GeniePayload {
        hwnd_id: hwnd.0 as isize,
        image_data_url: snapshot_url,
        x: (phys_x - monitor_x) as f64 / scale_factor,
        y: (phys_y - monitor_y) as f64 / scale_factor,
        width: phys_w as f64 / scale_factor,
        height: phys_h as f64 / scale_factor,
        target_x: dock_target_x,
        target_y: dock_target_y,
    };

    let _ = overlay.show();
    let _ = overlay.emit("genie-start", payload);
    Ok(())
}

#[cfg(target_os = "windows")]
fn dock_target_coords(app: &AppHandle, icon_viewport_x: Option<f64>) -> (f64, f64) {
    let fallback = (960.0, 1020.0);
    let Some(dock_win) = app.get_webview_window("main") else {
        return fallback;
    };

    let monitor = dock_win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| dock_win.primary_monitor().ok().flatten());
    let (scale_factor, monitor_x, monitor_y) = monitor
        .map(|m| (m.scale_factor(), m.position().x, m.position().y))
        .unwrap_or((1.0, 0, 0));

    let dock_pos = dock_win
        .outer_position()
        .unwrap_or(PhysicalPosition::new(0, 0));
    let dock_size = dock_win
        .outer_size()
        .unwrap_or(PhysicalSize::new(1160, 260));

    let dock_left_logical = (dock_pos.x - monitor_x) as f64 / scale_factor;
    let dock_top_logical = (dock_pos.y - monitor_y) as f64 / scale_factor;
    let dock_w_logical = dock_size.width as f64 / scale_factor;
    let dock_h_logical = dock_size.height as f64 / scale_factor;

    let target_x = dock_left_logical + icon_viewport_x.unwrap_or(dock_w_logical / 2.0);
    let target_y = dock_top_logical + dock_h_logical - 36.0;
    (target_x, target_y)
}

#[tauri::command]
pub fn dock_or_minimize_app(
    app: AppHandle,
    path: String,
    icon_center_x: f64,
) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        if let Some(hwnd) = win32::find_matching_window(&path) {
            if win32::is_window_minimized(hwnd) {
                win32::focus_window_hwnd(hwnd);
                return Ok("focused".to_string());
            }

            let is_topmost = win32::topmost_non_macshell_window()
                .map(|(top_hwnd, _)| top_hwnd == hwnd)
                .unwrap_or(false);

            if is_topmost {
                let (target_x, target_y) = dock_target_coords(&app, Some(icon_center_x));
                if start_genie_for_hwnd(&app, hwnd, target_x, target_y).is_ok() {
                    return Ok("minimizing".to_string());
                }
                win32::minimize_window_hwnd(hwnd);
                return Ok("minimized".to_string());
            }

            win32::focus_window_hwnd(hwnd);
            return Ok("focused".to_string());
        }
    }

    win32::spawn_app(&path)?;
    Ok("launched".to_string())
}

#[tauri::command]
pub fn minimize_active_window(app: AppHandle) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        let Some((hwnd, exe_name)) = win32::topmost_non_macshell_window() else {
            return Ok(false);
        };

        let icon_offset_x = estimate_dock_icon_offset_x(&app, &exe_name);
        let (target_x, target_y) = dock_target_coords(&app, icon_offset_x);

        if start_genie_for_hwnd(&app, hwnd, target_x, target_y).is_err() {
            win32::minimize_window_hwnd(hwnd);
        }
        return Ok(true);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        Ok(false)
    }
}

#[cfg(target_os = "windows")]
fn estimate_dock_icon_offset_x(app: &AppHandle, exe_name: &str) -> Option<f64> {
    let apps = pinned::get_pinned_apps(app.clone()).ok()?;
    let lower_exe = exe_name.to_lowercase();
    let idx = apps.iter().position(|item| {
        let p = item.path.trim().to_lowercase();
        if p == "ms-settings:" {
            return lower_exe == "systemsettings.exe";
        }
        if p == "wt.exe" || p == "wt" {
            return lower_exe == "wt.exe" || lower_exe == "windowsterminal.exe";
        }
        if p == "calc.exe" || p == "calc" {
            return lower_exe == "calc.exe"
                || lower_exe == "calculatorapp.exe"
                || lower_exe == "calculator.exe";
        }
        std::path::Path::new(&p)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(p)
            == lower_exe
    })?;

    // Approximate horizontal center of item `idx` inside the 820px-wide centered dock pill.
    let total_items = apps.len() + 2; // pinned apps + screenshot + pin button
    let slot = 52.0; // 42px icon + 10px gap
    let pill_width = total_items as f64 * slot + 28.0;
    let pill_left = (820.0 - pill_width) / 2.0;
    Some(pill_left + 14.0 + idx as f64 * slot + 21.0)
}

#[tauri::command]
pub fn finish_genie_minimize(app: AppHandle, hwnd_id: isize) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        if hwnd_id != 0 {
            let hwnd = HWND(hwnd_id as *mut core::ffi::c_void);
            win32::minimize_window_hwnd(hwnd);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd_id;
    }

    if let Some(overlay) = app.get_webview_window("genie-overlay") {
        let _ = overlay.hide();
    }

    Ok(())
}
