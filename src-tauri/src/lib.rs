use std::process::Command;
use tauri::{Manager, PhysicalPosition, PhysicalSize, Position};

#[tauri::command]
fn launch_app(path: String) -> Result<(), String> {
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

fn position_dock_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let monitor = match window.current_monitor()? {
        Some(m) => Some(m),
        None => window.primary_monitor()?,
    };

    if let Some(monitor) = monitor {
        let scale_factor = monitor.scale_factor();
        let monitor_pos = monitor.position();
        let monitor_size = monitor.size();

        let window_size = match window.outer_size() {
            Ok(size) if size.width > 0 && size.height > 0 => size,
            _ => PhysicalSize::new(
                (820.0 * scale_factor).round() as u32,
                (96.0 * scale_factor).round() as u32,
            ),
        };

        let bottom_offset = (12.0 * scale_factor).round() as i32;
        let x = monitor_pos.x + ((monitor_size.width as i32 - window_size.width as i32) / 2);
        let y =
            monitor_pos.y + monitor_size.height as i32 - window_size.height as i32 - bottom_offset;

        window.set_position(Position::Physical(PhysicalPosition::new(x, y)))?;
    }

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                position_dock_window(&window)?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![launch_app])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
