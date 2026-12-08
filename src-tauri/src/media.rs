use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[cfg(target_os = "windows")]
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
#[cfg(target_os = "windows")]
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
#[cfg(target_os = "windows")]
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
#[cfg(target_os = "windows")]
use windows::Win32::Media::Audio::{
    eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::StructuredStorage::PropVariantToString;
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, STGM_READ,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};

#[derive(Debug, Clone, Serialize)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub has_session: bool,
    pub album_art_data_url: Option<String>,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub source_app: String,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            title: "Nothing Playing".to_string(),
            artist: "Play audio in any app".to_string(),
            is_playing: false,
            has_session: false,
            album_art_data_url: None,
            position_secs: 0.0,
            duration_secs: 0.0,
            source_app: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

static ALBUM_ART_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn detect_image_mime(bytes: &[u8], fallback_content_type: &str) -> &'static str {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if fallback_content_type.contains("png") {
        "image/png"
    } else if fallback_content_type.contains("webp") {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

#[cfg(target_os = "windows")]
fn read_thumbnail_data_url(
    thumb_ref: Option<IRandomAccessStreamReference>,
    cache_key: &str,
) -> Option<String> {
    let cache = ALBUM_ART_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(existing) = guard.get(cache_key) {
            return Some(existing.clone());
        }
    }

    let thumb = thumb_ref?;
    let stream = thumb.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 2 * 1024 * 1024 {
        return None;
    }

    let content_type = stream
        .ContentType()
        .ok()
        .map(|s| s.to_string().to_lowercase())
        .unwrap_or_default();

    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
    if loaded == 0 {
        return None;
    }
    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;

    let mime = detect_image_mime(&bytes, &content_type);
    let data_url = format!("data:{mime};base64,{}", BASE64_STANDARD.encode(&bytes));

    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 32 {
            guard.clear();
        }
        guard.insert(cache_key.to_string(), data_url.clone());
    }

    Some(data_url)
}

#[cfg(target_os = "windows")]
fn query_gsmtc_media_info() -> Option<MediaInfo> {
    std::thread::spawn(|| {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let should_uninit = hr.is_ok();

        let res = (|| -> Option<MediaInfo> {
            let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()?
                .join()
                .ok()?;
            let session = manager.GetCurrentSession().ok()?;
            let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
            let playback = session.GetPlaybackInfo().ok()?;
            let status = playback.PlaybackStatus().ok()?;

            let raw_title = props.Title().ok().map(|s| s.to_string()).unwrap_or_default();
            let raw_artist = props.Artist().ok().map(|s| s.to_string()).unwrap_or_default();
            let is_playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

            if raw_title.trim().is_empty() && raw_artist.trim().is_empty() {
                return None;
            }

            let title = if raw_title.trim().is_empty() {
                "Unknown Track".to_string()
            } else {
                raw_title
            };
            let artist = if raw_artist.trim().is_empty() {
                "Unknown Artist".to_string()
            } else {
                raw_artist
            };

            let (position_secs, duration_secs) = session
                .GetTimelineProperties()
                .ok()
                .map(|tl| {
                    let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
                    let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
                    let pos = tl.Position().map(|t| t.Duration).unwrap_or(0);
                    let dur = ((end - start).max(0) as f64) / 10_000_000.0;
                    let cur = if dur > 0.0 {
                        (((pos - start).max(0) as f64) / 10_000_000.0).min(dur)
                    } else {
                        ((pos.max(0) as f64) / 10_000_000.0).max(0.0)
                    };
                    (cur, dur)
                })
                .unwrap_or((0.0, 0.0));

            let source_app = session
                .SourceAppUserModelId()
                .ok()
                .map(|s| s.to_string())
                .unwrap_or_default();

            let cache_key = format!("{title}|{artist}");
            let album_art_data_url = read_thumbnail_data_url(props.Thumbnail().ok(), &cache_key);

            Some(MediaInfo {
                title,
                artist,
                is_playing,
                has_session: true,
                album_art_data_url,
                position_secs,
                duration_secs,
                source_app,
            })
        })();

        if should_uninit {
            unsafe { CoUninitialize() };
        }
        res
    })
    .join()
    .ok()
    .flatten()
}

#[cfg(target_os = "windows")]
fn try_gsmtc_action(action: &str) -> bool {
    let action_owned = action.to_string();
    std::thread::spawn(move || {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let should_uninit = hr.is_ok();

        let ok = (|| -> Option<bool> {
            let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()?
                .join()
                .ok()?;
            let session = manager.GetCurrentSession().ok()?;
            let handled = match action_owned.as_str() {
                "play_pause" => session.TryTogglePlayPauseAsync().ok()?.join().ok()?,
                "next" => session.TrySkipNextAsync().ok()?.join().ok()?,
                "prev" => session.TrySkipPreviousAsync().ok()?.join().ok()?,
                _ => false,
            };
            Some(handled)
        })()
        .unwrap_or(false);

        if should_uninit {
            unsafe { CoUninitialize() };
        }
        ok
    })
    .join()
    .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn send_media_key(vk: VIRTUAL_KEY) -> Result<(), String> {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];

    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent != inputs.len() as u32 {
        Err("SendInput failed to dispatch media key".to_string())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub fn get_media_info() -> MediaInfo {
    #[cfg(target_os = "windows")]
    {
        query_gsmtc_media_info().unwrap_or_default()
    }
    #[cfg(not(target_os = "windows"))]
    {
        MediaInfo::default()
    }
}

#[tauri::command]
pub fn media_control(action: String) -> Result<(), String> {
    let normalized = action.trim().to_lowercase();
    #[cfg(target_os = "windows")]
    {
        let vk = match normalized.as_str() {
            "play_pause" => VK_MEDIA_PLAY_PAUSE,
            "next" => VK_MEDIA_NEXT_TRACK,
            "prev" => VK_MEDIA_PREV_TRACK,
            _ => return Err(format!("Unknown media action: '{action}'")),
        };

        if !try_gsmtc_action(&normalized) {
            send_media_key(vk)?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = normalized;
        Ok(())
    }
}

#[tauri::command]
pub fn seek_media(position_secs: f64) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        let target_secs = position_secs.max(0.0);
        let ok = std::thread::spawn(move || {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let should_uninit = hr.is_ok();

            let sought = (|| -> Option<bool> {
                let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .ok()?
                    .join()
                    .ok()?;
                let session = manager.GetCurrentSession().ok()?;
                let start_ticks = session
                    .GetTimelineProperties()
                    .ok()
                    .and_then(|tl| tl.StartTime().ok())
                    .map(|t| t.Duration)
                    .unwrap_or(0);
                let requested = start_ticks + (target_secs * 10_000_000.0) as i64;
                session
                    .TryChangePlaybackPositionAsync(requested)
                    .ok()?
                    .join()
                    .ok()
            })()
            .unwrap_or(false);

            if should_uninit {
                unsafe { CoUninitialize() };
            }
            sought
        })
        .join()
        .unwrap_or(false);

        Ok(ok)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = position_secs;
        Ok(false)
    }
}

#[cfg(target_os = "windows")]
unsafe fn pwstr_to_string_and_free(pwstr: windows::core::PWSTR) -> String {
    if pwstr.is_null() {
        return String::new();
    }
    let value = unsafe { pwstr.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void)) };
    value
}

#[tauri::command]
pub fn get_audio_outputs() -> Vec<AudioOutputDevice> {
    #[cfg(target_os = "windows")]
    {
        std::thread::spawn(|| {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let should_uninit = hr.is_ok();

            let result = (|| -> Option<Vec<AudioOutputDevice>> {
                let enumerator: IMMDeviceEnumerator =
                    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;

                let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
                    .ok()
                    .and_then(|dev| unsafe { dev.GetId() }.ok())
                    .map(|pw| unsafe { pwstr_to_string_and_free(pw) })
                    .unwrap_or_default();

                let collection =
                    unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }.ok()?;
                let count = unsafe { collection.GetCount() }.ok()?;
                let mut devices = Vec::with_capacity(count as usize);

                for idx in 0..count {
                    let Ok(device) = (unsafe { collection.Item(idx) }) else {
                        continue;
                    };
                    let id = unsafe { device.GetId() }
                        .ok()
                        .map(|pw| unsafe { pwstr_to_string_and_free(pw) })
                        .unwrap_or_default();
                    if id.is_empty() {
                        continue;
                    }

                    let mut name = String::new();
                    if let Ok(store) = unsafe { device.OpenPropertyStore(STGM_READ) } {
                        if let Ok(prop) = unsafe { store.GetValue(&PKEY_Device_FriendlyName) } {
                            let mut buf = [0u16; 256];
                            if unsafe { PropVariantToString(&prop, &mut buf) }.is_ok() {
                                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                                name = String::from_utf16_lossy(&buf[..len]).trim().to_string();
                            }
                        }
                    }
                    if name.is_empty() {
                        name = format!("Audio Output {}", idx + 1);
                    }

                    devices.push(AudioOutputDevice {
                        is_default: id == default_id,
                        id,
                        name,
                    });
                }

                Some(devices)
            })()
            .unwrap_or_default();

            if should_uninit {
                unsafe { CoUninitialize() };
            }
            result
        })
        .join()
        .unwrap_or_default()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_info_default_is_idle() {
        let info = MediaInfo::default();
        assert!(!info.has_session);
        assert!(!info.is_playing);
        assert_eq!(info.position_secs, 0.0);
        assert!(info.album_art_data_url.is_none());
    }

    #[test]
    fn detects_common_image_headers() {
        assert_eq!(detect_image_mime(&[0x89, 0x50, 0x4E, 0x47, 0x0D], ""), "image/png");
        assert_eq!(detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0], ""), "image/jpeg");
        assert_eq!(
            detect_image_mime(b"RIFF\x00\x00\x00\x00WEBP", ""),
            "image/webp"
        );
    }
}
