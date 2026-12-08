use serde::Serialize;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "windows")]
use crate::win32;
#[cfg(target_os = "windows")]
use windows::core::PCWSTR;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::SHEmptyRecycleBinW;

const CF_UNICODETEXT_FMT: u32 = 13;
const MAX_CLIPBOARD_ITEMS: usize = 30;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub parent_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    pub id: String,
    pub text: String,
    pub preview: String,
    pub timestamp_secs: u64,
}

static CLIPBOARD_HISTORY: OnceLock<Mutex<VecDeque<ClipboardEntry>>> = OnceLock::new();
static LAST_CLIPBOARD_SEQ: AtomicU32 = AtomicU32::new(0);
static CLIPBOARD_MONITOR_STARTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn clipboard_history() -> &'static Mutex<VecDeque<ClipboardEntry>> {
    CLIPBOARD_HISTORY.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_CLIPBOARD_ITEMS)))
}

#[cfg(target_os = "windows")]
fn read_clipboard_text_win32() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
    }

    let text = (|| -> Option<String> {
        let handle = unsafe { GetClipboardData(CF_UNICODETEXT_FMT) }.ok()?;
        let hglobal = HGLOBAL(handle.0);
        let ptr = unsafe { GlobalLock(hglobal) } as *const u16;
        if ptr.is_null() {
            return None;
        }

        let mut len = 0usize;
        while len < 16_384 && unsafe { *ptr.add(len) } != 0 {
            len += 1;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        let value = String::from_utf16_lossy(slice);
        let _ = unsafe { GlobalUnlock(hglobal) };
        Some(value)
    })();

    unsafe {
        let _ = CloseClipboard();
    }

    text
}

fn push_clipboard_entry(raw: String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }

    let stored = if trimmed.chars().count() > 2000 {
        trimmed.chars().take(2000).collect::<String>()
    } else {
        trimmed.to_string()
    };

    let preview = stored
        .replace(['\r', '\n', '\t'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let preview_short = if preview.chars().count() > 110 {
        format!("{}...", preview.chars().take(110).collect::<String>())
    } else {
        preview
    };

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Ok(mut guard) = clipboard_history().lock() {
        if guard.front().map(|e| e.text == stored).unwrap_or(false) {
            return;
        }
        guard.retain(|e| e.text != stored);
        if guard.len() >= MAX_CLIPBOARD_ITEMS {
            guard.pop_back();
        }
        let next_idx = guard.len();
        guard.push_front(ClipboardEntry {
            id: format!("clip-{ts}-{next_idx}"),
            text: stored,
            preview: preview_short,
            timestamp_secs: ts,
        });
    }
}

pub fn start_clipboard_monitor() {
    if CLIPBOARD_MONITOR_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(initial) = read_clipboard_text_win32() {
            push_clipboard_entry(initial);
        }
        LAST_CLIPBOARD_SEQ.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);

        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_millis(400));
            let seq = unsafe { GetClipboardSequenceNumber() };
            let prev = LAST_CLIPBOARD_SEQ.swap(seq, Ordering::SeqCst);
            if seq != prev {
                if let Some(text) = read_clipboard_text_win32() {
                    push_clipboard_entry(text);
                }
            }
        });
    }
}

#[tauri::command]
pub fn get_clipboard_history() -> Vec<ClipboardEntry> {
    clipboard_history()
        .lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default()
}

#[tauri::command]
pub fn copy_clipboard_item(text: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = wide.len() * std::mem::size_of::<u16>();

        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }
            .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
        let ptr = unsafe { GlobalLock(hmem) } as *mut u16;
        if ptr.is_null() {
            return Err("GlobalLock failed".to_string());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
        }

        unsafe {
            OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))?;
        }
        let set_res = unsafe {
            let _ = EmptyClipboard();
            SetClipboardData(CF_UNICODETEXT_FMT, Some(HANDLE(hmem.0)))
        };
        unsafe {
            let _ = CloseClipboard();
        }
        set_res.map_err(|e| format!("SetClipboardData failed: {e}"))?;
        push_clipboard_entry(text);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        push_clipboard_entry(text);
        Ok(())
    }
}

fn collect_files_recursive(
    dir: &Path,
    depth: usize,
    query_lower: &str,
    out: &mut Vec<FileSearchEntry>,
) {
    if depth > 3 || out.len() >= 40 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if out.len() >= 40 {
            break;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.')
            || matches!(
                name.to_lowercase().as_str(),
                "node_modules" | "target" | ".git" | "desktop.ini" | "thumbs.db"
            )
        {
            continue;
        }

        let is_dir = path.is_dir();
        if query_lower.is_empty() || name.to_lowercase().contains(query_lower) {
            let parent_name = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("User")
                .to_string();
            out.push(FileSearchEntry {
                name: name.to_string(),
                path: path.to_string_lossy().to_string(),
                is_dir,
                parent_name,
            });
        }

        if is_dir {
            collect_files_recursive(&path, depth + 1, query_lower, out);
        }
    }
}

#[tauri::command]
pub async fn search_files(query: String) -> Result<Vec<FileSearchEntry>, String> {
    let query_lower = query.trim().to_lowercase();
    tauri::async_runtime::spawn_blocking(move || {
        let profile = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"));

        let roots = [
            profile.join("Desktop"),
            profile.join("Documents"),
            profile.join("Downloads"),
            profile.join("Pictures"),
        ];

        let mut results = Vec::new();
        for root in roots {
            if root.is_dir() {
                collect_files_recursive(&root, 0, &query_lower, &mut results);
            }
        }

        if !query_lower.is_empty() {
            results.sort_by(|a, b| {
                let a_prefix = a.name.to_lowercase().starts_with(&query_lower);
                let b_prefix = b.name.to_lowercase().starts_with(&query_lower);
                b_prefix
                    .cmp(&a_prefix)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        }
        results.truncate(24);
        results
    })
    .await
    .map_err(|e| format!("File search failed: {e}"))
}

#[tauri::command]
pub fn lock_workstation() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32.exe")
            .args(["user32.dll,LockWorkStation"])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to lock workstation: {e}"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

#[tauri::command]
pub fn open_recycle_bin() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win32::spawn_app("shell:RecycleBinFolder")
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

#[tauri::command]
pub fn empty_recycle_bin() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::thread::spawn(|| {
            let _ = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 0) };
        });
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}
