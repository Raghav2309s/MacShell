use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use sysinfo::{Networks, System};

#[cfg(target_os = "windows")]
use crate::win32;
#[cfg(target_os = "windows")]
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Debug, Clone, Serialize)]
pub struct SystemMetrics {
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub net_rx_kbps: f64,
    pub battery_percent: Option<u8>,
    pub is_charging: bool,
    pub active_app_name: String,
    pub active_window_title: String,
}

struct MetricsCollector {
    system: Option<System>,
    networks: Option<Networks>,
    last_net_sample: Instant,
    last_active_app: String,
    last_window_title: String,
}

impl MetricsCollector {
    fn new() -> Self {
        let mut system = System::new().ok();
        if let Some(sys) = system.as_mut() {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
        }
        let networks = Networks::new_with_refreshed_list().ok();
        Self {
            system,
            networks,
            last_net_sample: Instant::now(),
            last_active_app: "MacShell".to_string(),
            last_window_title: String::new(),
        }
    }
}

static COLLECTOR: OnceLock<Mutex<MetricsCollector>> = OnceLock::new();

fn collector() -> &'static Mutex<MetricsCollector> {
    COLLECTOR.get_or_init(|| Mutex::new(MetricsCollector::new()))
}

fn format_friendly_app_name(exe_name: &str, class_name: &str) -> String {
    let lower = exe_name.trim().to_lowercase();
    if lower == "explorer.exe"
        && matches!(
            class_name,
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    {
        return "Finder".to_string();
    }

    match lower.as_str() {
        "explorer.exe" => "File Explorer".to_string(),
        "msedge.exe" => "Microsoft Edge".to_string(),
        "chrome.exe" => "Google Chrome".to_string(),
        "firefox.exe" => "Firefox".to_string(),
        "code.exe" => "VS Code".to_string(),
        "windowsterminal.exe" | "wt.exe" => "Terminal".to_string(),
        "notepad.exe" => "Notepad".to_string(),
        "calculatorapp.exe" | "calc.exe" => "Calculator".to_string(),
        "systemsettings.exe" => "Settings".to_string(),
        "taskmgr.exe" => "Task Manager".to_string(),
        "mspaint.exe" => "Paint".to_string(),
        _ => {
            let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Desktop".to_string(),
            }
        }
    }
}

fn read_battery_status() -> (Option<u8>, bool) {
    #[cfg(target_os = "windows")]
    {
        let mut status = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut status) }.is_ok() {
            let no_battery = (status.BatteryFlag & 128) != 0;
            let percent = if !no_battery && status.BatteryLifePercent <= 100 {
                Some(status.BatteryLifePercent)
            } else {
                None
            };
            let is_charging = (status.BatteryFlag & 8) != 0 || status.ACLineStatus == 1;
            return (percent, is_charging);
        }
        (None, false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        (None, false)
    }
}

fn is_ignored_foreground_exe(exe: &str) -> bool {
    matches!(
        exe.trim().to_lowercase().as_str(),
        "macshell.exe"
            | "snippingtool.exe"
            | "screenclippinghost.exe"
            | "screensketch.exe"
            | "searchhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "lockapp.exe"
    )
}

fn read_foreground_app(collector: &mut MetricsCollector) -> (String, String) {
    #[cfg(target_os = "windows")]
    {
        if let Some((exe, class_name, title)) = win32::get_foreground_window_info() {
            if !is_ignored_foreground_exe(&exe) {
                let friendly = format_friendly_app_name(&exe, &class_name);
                collector.last_active_app = friendly;
                collector.last_window_title = title;
            }
        }
    }

    (
        collector.last_active_app.clone(),
        collector.last_window_title.clone(),
    )
}

#[tauri::command]
pub fn get_active_app_name() -> String {
    let mut guard = collector().lock().expect("metrics collector lock poisoned");
    let (app_name, _) = read_foreground_app(&mut guard);
    app_name
}

#[tauri::command]
pub fn get_system_metrics() -> SystemMetrics {
    let mut guard = collector().lock().expect("metrics collector lock poisoned");

    let (cpu_percent, ram_percent) = if let Some(sys) = guard.system.as_mut() {
        sys.refresh_cpu_usage();
        sys.refresh_memory();

        let cpu = sys.global_cpu_usage().clamp(0.0, 100.0);
        let total_mem = sys.total_memory();
        let used_mem = sys.used_memory();
        let ram = if total_mem > 0 {
            ((used_mem as f64 / total_mem as f64) * 100.0) as f32
        } else {
            0.0
        };
        (cpu, ram)
    } else {
        (0.0, 0.0)
    };

    let elapsed_secs = guard.last_net_sample.elapsed().as_secs_f64().max(0.1);
    guard.last_net_sample = Instant::now();

    let total_rx_bytes: u64 = if let Some(networks) = guard.networks.as_mut() {
        networks.refresh(true);
        networks.iter().map(|(_iface, data)| data.received()).sum()
    } else {
        0
    };
    let net_rx_kbps = ((total_rx_bytes as f64 / 1024.0) / elapsed_secs * 10.0).round() / 10.0;

    let (battery_percent, is_charging) = read_battery_status();
    let (active_app_name, active_window_title) = read_foreground_app(&mut guard);

    SystemMetrics {
        cpu_percent,
        ram_percent,
        net_rx_kbps,
        battery_percent,
        is_charging,
        active_app_name,
        active_window_title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_system_metrics_within_bounds() {
        let metrics = get_system_metrics();
        assert!((0.0..=100.0).contains(&metrics.cpu_percent));
        assert!((0.0..=100.0).contains(&metrics.ram_percent));
        assert!(metrics.net_rx_kbps >= 0.0);
        assert!(!metrics.active_app_name.is_empty());
    }
}
