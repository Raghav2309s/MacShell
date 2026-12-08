use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct QuickLookPayload {
    pub kind: String,
    pub name: String,
    pub path: String,
    pub extension: String,
    pub size_bytes: u64,
    pub modified: String,
    pub mime: String,
    pub text_content: Option<String>,
    pub data_url: Option<String>,
    pub error: Option<String>,
}

const MAX_TEXT_BYTES: usize = 256 * 1024;
const MAX_MEDIA_BYTES: u64 = 20 * 1024 * 1024;

fn format_system_time(time: std::time::SystemTime) -> String {
    let Ok(elapsed) = time.duration_since(std::time::UNIX_EPOCH) else {
        return "Unknown".to_string();
    };
    let secs = elapsed.as_secs();
    let mins_ago = secs / 60;
    if mins_ago == 0 {
        "Just now".to_string()
    } else {
        format!("Epoch +{secs}s")
    }
}

fn classify_extension(ext: &str) -> (&'static str, &'static str) {
    match ext {
        "png" => ("image", "image/png"),
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "gif" => ("image", "image/gif"),
        "webp" => ("image", "image/webp"),
        "bmp" => ("image", "image/bmp"),
        "ico" => ("image", "image/x-icon"),
        "svg" => ("image", "image/svg+xml"),
        "pdf" => ("pdf", "application/pdf"),
        "mp3" => ("audio", "audio/mpeg"),
        "wav" => ("audio", "audio/wav"),
        "ogg" => ("audio", "audio/ogg"),
        "m4a" => ("audio", "audio/mp4"),
        "flac" => ("audio", "audio/flac"),
        "aac" => ("audio", "audio/aac"),
        "mp4" => ("video", "video/mp4"),
        "webm" => ("video", "video/webm"),
        "mov" => ("video", "video/quicktime"),
        "txt" | "md" | "markdown" | "json" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs"
        | "rs" | "py" | "css" | "scss" | "html" | "htm" | "toml" | "yaml" | "yml" | "xml"
        | "csv" | "log" | "ini" | "cfg" | "conf" | "ps1" | "sh" | "bat" | "cmd" | "sql"
        | "c" | "h" | "cpp" | "hpp" | "go" | "java" | "cs" | "env" => ("text", "text/plain"),
        _ => ("other", "application/octet-stream"),
    }
}

#[tauri::command]
pub fn inspect_file_for_quicklook(path: String) -> QuickLookPayload {
    let trimmed = path.trim();
    let file_path = Path::new(trimmed);
    let name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| trimmed.to_string());
    let extension = file_path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    let Ok(meta) = fs::metadata(file_path) else {
        return QuickLookPayload {
            kind: "error".to_string(),
            name,
            path: trimmed.to_string(),
            extension,
            size_bytes: 0,
            modified: String::new(),
            mime: String::new(),
            text_content: None,
            data_url: None,
            error: Some("File not found or inaccessible.".to_string()),
        };
    };

    let modified = meta
        .modified()
        .map(format_system_time)
        .unwrap_or_else(|_| "Unknown".to_string());

    if meta.is_dir() {
        let count = fs::read_dir(file_path)
            .map(|rd| rd.filter_map(Result::ok).count())
            .unwrap_or(0);
        return QuickLookPayload {
            kind: "folder".to_string(),
            name,
            path: trimmed.to_string(),
            extension,
            size_bytes: count as u64,
            modified,
            mime: "inode/directory".to_string(),
            text_content: Some(format!("Folder containing {count} top-level item(s).")),
            data_url: None,
            error: None,
        };
    }

    let size_bytes = meta.len();
    let (mut kind, mut mime) = classify_extension(&extension);

    if kind == "text" {
        match fs::read(file_path) {
            Ok(bytes) => {
                let slice = &bytes[..bytes.len().min(MAX_TEXT_BYTES)];
                let text = String::from_utf8_lossy(slice).to_string();
                return QuickLookPayload {
                    kind: "text".to_string(),
                    name,
                    path: trimmed.to_string(),
                    extension,
                    size_bytes,
                    modified,
                    mime: mime.to_string(),
                    text_content: Some(text),
                    data_url: None,
                    error: None,
                };
            }
            Err(e) => {
                return QuickLookPayload {
                    kind: "error".to_string(),
                    name,
                    path: trimmed.to_string(),
                    extension,
                    size_bytes,
                    modified,
                    mime: mime.to_string(),
                    text_content: None,
                    data_url: None,
                    error: Some(format!("Failed to read file: {e}")),
                };
            }
        }
    }

    if matches!(kind, "image" | "pdf" | "audio" | "video") {
        if size_bytes > MAX_MEDIA_BYTES {
            return QuickLookPayload {
                kind: kind.to_string(),
                name,
                path: trimmed.to_string(),
                extension,
                size_bytes,
                modified,
                mime: mime.to_string(),
                text_content: None,
                data_url: None,
                error: Some("File exceeds 20 MB inline preview limit. Open with default app.".to_string()),
            };
        }

        match fs::read(file_path) {
            Ok(bytes) => {
                let data_url = format!("data:{mime};base64,{}", BASE64_STANDARD.encode(&bytes));
                return QuickLookPayload {
                    kind: kind.to_string(),
                    name,
                    path: trimmed.to_string(),
                    extension,
                    size_bytes,
                    modified,
                    mime: mime.to_string(),
                    text_content: None,
                    data_url: Some(data_url),
                    error: None,
                };
            }
            Err(e) => {
                return QuickLookPayload {
                    kind: "error".to_string(),
                    name,
                    path: trimmed.to_string(),
                    extension,
                    size_bytes,
                    modified,
                    mime: mime.to_string(),
                    text_content: None,
                    data_url: None,
                    error: Some(format!("Failed to load preview: {e}")),
                };
            }
        }
    }

    // Unknown extension: sniff small non-binary files as UTF-8 text preview.
    if size_bytes <= MAX_TEXT_BYTES as u64 {
        if let Ok(bytes) = fs::read(file_path) {
            if !bytes.contains(&0) {
                if let Ok(text) = String::from_utf8(bytes) {
                    kind = "text";
                    mime = "text/plain";
                    return QuickLookPayload {
                        kind: kind.to_string(),
                        name,
                        path: trimmed.to_string(),
                        extension,
                        size_bytes,
                        modified,
                        mime: mime.to_string(),
                        text_content: Some(text),
                        data_url: None,
                        error: None,
                    };
                }
            }
        }
    }

    QuickLookPayload {
        kind: "other".to_string(),
        name,
        path: trimmed.to_string(),
        extension,
        size_bytes,
        modified,
        mime: mime.to_string(),
        text_content: None,
        data_url: None,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_missing_file_gracefully() {
        let payload = inspect_file_for_quicklook(r"C:\__definitely_missing_quicklook_test__.txt".to_string());
        assert_eq!(payload.kind, "error");
        assert!(payload.error.is_some());
    }

    #[test]
    fn inspects_cargo_toml_as_text() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let payload = inspect_file_for_quicklook(manifest.to_string_lossy().to_string());
        assert_eq!(payload.kind, "text");
        assert!(payload
            .text_content
            .as_deref()
            .unwrap_or_default()
            .contains("macshell"));
    }
}
