use tauri::{AppHandle, Manager};

use crate::audio::{enumerate_audio_devices, AudioDevices};
use crate::state::AppState;

#[tauri::command]
pub async fn get_audio_devices() -> AudioDevices {
    tauri::async_runtime::spawn_blocking(enumerate_audio_devices).await.unwrap_or_default()
}

/// Start (Some(device_id), empty string = default device) or stop (None)
/// the pre-recording microphone level monitor.
#[tauri::command]
pub async fn set_mic_monitor(app: AppHandle, device_id: Option<String>) -> Result<(), String> {
    let state = app.state::<AppState>();
    match device_id {
        Some(id) => {
            let target = if id.trim().is_empty() { None } else { Some(id) };
            state.audio_monitor.start(app.clone(), target);
        }
        None => state.audio_monitor.stop(),
    }
    Ok(())
}
