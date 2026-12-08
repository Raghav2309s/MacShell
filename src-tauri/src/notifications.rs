use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
pub struct NotificationItem {
    pub id: String,
    pub app: String,
    pub title: String,
    pub body: String,
    pub timestamp_ms: u64,
    pub kind: String,
}

const MAX_NOTIFICATIONS: usize = 30;

static NOTIFICATIONS: OnceLock<Mutex<VecDeque<NotificationItem>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn store() -> &'static Mutex<VecDeque<NotificationItem>> {
    NOTIFICATIONS.get_or_init(|| {
        let mut initial = VecDeque::new();
        initial.push_back(NotificationItem {
            id: "seed-1".to_string(),
            app: "MacShell".to_string(),
            title: "Welcome to MacShell v2.0".to_string(),
            body: "Click the Notch for Media, Notes, Timer, Camera, and File Shelf. Press Ctrl+Up for Mission Control.".to_string(),
            timestamp_ms: now_epoch_ms(),
            kind: "system".to_string(),
        });
        Mutex::new(initial)
    })
}

pub fn record_notification(
    app_handle: Option<&AppHandle>,
    app: &str,
    title: &str,
    body: &str,
    kind: &str,
) -> NotificationItem {
    let id_num = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let item = NotificationItem {
        id: format!("notif-{id_num}"),
        app: app.trim().to_string(),
        title: title.trim().to_string(),
        body: body.trim().to_string(),
        timestamp_ms: now_epoch_ms(),
        kind: kind.trim().to_string(),
    };

    if let Ok(mut guard) = store().lock() {
        guard.push_front(item.clone());
        while guard.len() > MAX_NOTIFICATIONS {
            guard.pop_back();
        }
    }

    if let Some(handle) = app_handle {
        let _ = handle.emit("notifications-updated", ());
    }

    item
}

#[tauri::command]
pub fn get_notifications() -> Vec<NotificationItem> {
    store()
        .lock()
        .map(|guard| guard.iter().cloned().collect())
        .unwrap_or_default()
}

#[tauri::command]
pub fn push_notification(
    app_handle: AppHandle,
    app: String,
    title: String,
    body: String,
    kind: Option<String>,
) -> NotificationItem {
    record_notification(
        Some(&app_handle),
        &app,
        &title,
        &body,
        kind.as_deref().unwrap_or("info"),
    )
}

#[tauri::command]
pub fn clear_notification(app_handle: AppHandle, id: String) -> Vec<NotificationItem> {
    let list = store()
        .lock()
        .map(|mut guard| {
            guard.retain(|item| item.id != id);
            guard.iter().cloned().collect()
        })
        .unwrap_or_default();
    let _ = app_handle.emit("notifications-updated", ());
    list
}

#[tauri::command]
pub fn clear_all_notifications(app_handle: AppHandle) -> Vec<NotificationItem> {
    if let Ok(mut guard) = store().lock() {
        guard.clear();
    }
    let _ = app_handle.emit("notifications-updated", ());
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_caps_notifications() {
        for idx in 0..35 {
            record_notification(None, "Test", &format!("Title {idx}"), "Body", "info");
        }
        let items = get_notifications();
        assert!(items.len() <= MAX_NOTIFICATIONS);
        assert_eq!(items.first().map(|i| i.title.as_str()), Some("Title 34"));
    }
}
