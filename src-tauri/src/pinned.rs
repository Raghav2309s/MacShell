use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};

pub const PINNED_APPS_UPDATED_EVENT: &str = "pinned-apps-updated";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PinnedApp {
    pub name: String,
    pub path: String,
}

pub fn default_pinned_apps() -> Vec<PinnedApp> {
    vec![
        PinnedApp {
            name: "File Explorer".into(),
            path: "explorer.exe".into(),
        },
        PinnedApp {
            name: "Microsoft Edge".into(),
            path: "msedge.exe".into(),
        },
        PinnedApp {
            name: "Terminal".into(),
            path: "wt.exe".into(),
        },
        PinnedApp {
            name: "Notepad".into(),
            path: "notepad.exe".into(),
        },
        PinnedApp {
            name: "Calculator".into(),
            path: "calc.exe".into(),
        },
        PinnedApp {
            name: "Paint".into(),
            path: "mspaint.exe".into(),
        },
        PinnedApp {
            name: "Task Manager".into(),
            path: "taskmgr.exe".into(),
        },
        PinnedApp {
            name: "Settings".into(),
            path: "ms-settings:".into(),
        },
    ]
}

fn pinned_apps_file(app: &AppHandle) -> Result<PathBuf, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("Failed to resolve app_config_dir: {e}"))?;

    if !config_dir.exists() {
        fs::create_dir_all(&config_dir)
            .map_err(|e| format!("Failed to create app config directory: {e}"))?;
    }

    Ok(config_dir.join("pinned_apps.json"))
}

fn save_apps(file_path: &Path, apps: &[PinnedApp]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(apps)
        .map_err(|e| format!("Failed to serialize pinned apps: {e}"))?;
    fs::write(file_path, json)
        .map_err(|e| format!("Failed to write {}: {e}", file_path.display()))
}

fn load_or_seed(file_path: &Path) -> Result<Vec<PinnedApp>, String> {
    if !file_path.exists() {
        let defaults = default_pinned_apps();
        save_apps(file_path, &defaults)?;
        return Ok(defaults);
    }

    let content = fs::read_to_string(file_path)
        .map_err(|e| format!("Failed to read {}: {e}", file_path.display()))?;
    serde_json::from_str::<Vec<PinnedApp>>(&content)
        .map_err(|e| format!("Failed to parse {}: {e}", file_path.display()))
}

pub fn add_pinned_app_internal(
    app: &AppHandle,
    name: String,
    path: String,
) -> Result<Vec<PinnedApp>, String> {
    let trimmed_name = name.trim().to_string();
    let trimmed_path = path.trim().to_string();

    if trimmed_name.is_empty() {
        return Err("App name cannot be empty".to_string());
    }
    if trimmed_path.is_empty() {
        return Err("App path cannot be empty".to_string());
    }

    let file_path = pinned_apps_file(app)?;
    let mut apps = load_or_seed(&file_path)?;

    if !apps
        .iter()
        .any(|existing| existing.path.eq_ignore_ascii_case(&trimmed_path))
    {
        apps.push(PinnedApp {
            name: trimmed_name,
            path: trimmed_path,
        });
        save_apps(&file_path, &apps)?;
        let _ = app.emit(PINNED_APPS_UPDATED_EVENT, &apps);
    }

    Ok(apps)
}

#[tauri::command]
pub fn get_pinned_apps(app: AppHandle) -> Result<Vec<PinnedApp>, String> {
    let file_path = pinned_apps_file(&app)?;
    load_or_seed(&file_path)
}

#[tauri::command]
pub fn add_pinned_app(
    app: AppHandle,
    name: String,
    path: String,
) -> Result<Vec<PinnedApp>, String> {
    add_pinned_app_internal(&app, name, path)
}

#[tauri::command]
pub fn remove_pinned_app(app: AppHandle, path: String) -> Result<Vec<PinnedApp>, String> {
    let trimmed_path = path.trim();
    if trimmed_path.is_empty() {
        return Err("App path cannot be empty".to_string());
    }

    let file_path = pinned_apps_file(&app)?;
    let mut apps = load_or_seed(&file_path)?;
    let before_len = apps.len();
    apps.retain(|item| !item.path.eq_ignore_ascii_case(trimmed_path));

    if apps.len() != before_len {
        save_apps(&file_path, &apps)?;
        let _ = app.emit(PINNED_APPS_UPDATED_EVENT, &apps);
    }

    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_and_persists_pinned_apps_in_temp_dir() {
        let temp_dir = std::env::temp_dir().join(format!(
            "macshell_pinned_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();
        let file_path = temp_dir.join("pinned_apps.json");

        let seeded = load_or_seed(&file_path).unwrap();
        assert_eq!(seeded, default_pinned_apps());
        assert!(file_path.exists());

        let mut updated = seeded.clone();
        updated.push(PinnedApp {
            name: "Custom App".into(),
            path: r"C:\Apps\custom.exe".into(),
        });
        save_apps(&file_path, &updated).unwrap();

        let reloaded = load_or_seed(&file_path).unwrap();
        assert_eq!(reloaded.len(), seeded.len() + 1);
        assert_eq!(reloaded.last().unwrap().name, "Custom App");

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
