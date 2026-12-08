use serde::Serialize;

#[cfg(target_os = "windows")]
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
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
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            title: "Nothing Playing".to_string(),
            artist: "Play audio in any app".to_string(),
            is_playing: false,
            has_session: false,
        }
    }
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

            let title = props.Title().ok().map(|s| s.to_string()).unwrap_or_default();
            let artist = props.Artist().ok().map(|s| s.to_string()).unwrap_or_default();
            let is_playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;

            if title.trim().is_empty() && artist.trim().is_empty() {
                return None;
            }

            Some(MediaInfo {
                title: if title.trim().is_empty() {
                    "Unknown Track".to_string()
                } else {
                    title
                },
                artist: if artist.trim().is_empty() {
                    "Unknown Artist".to_string()
                } else {
                    artist
                },
                is_playing,
                has_session: true,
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
