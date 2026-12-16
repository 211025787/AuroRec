pub mod capture;
pub mod format;
pub mod level;
pub mod microphone;
pub mod mixer;
pub mod system_audio;

use serde::{Deserialize, Serialize};

pub use level::AudioMonitor;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevices {
    pub output_devices: Vec<AudioDeviceInfo>,
    pub input_devices: Vec<AudioDeviceInfo>,
}

/// Enumerate active playback (system audio) and recording (microphone) endpoints.
pub fn enumerate_audio_devices() -> AudioDevices {
    #[cfg(target_os = "windows")]
    {
        enumerate_windows_devices().unwrap_or_default()
    }
    #[cfg(not(target_os = "windows"))]
    {
        AudioDevices::default()
    }
}

#[cfg(target_os = "windows")]
fn enumerate_windows_devices() -> Option<AudioDevices> {
    use wasapi::{initialize_mta, DeviceEnumerator, Direction};

    let _ = initialize_mta();
    let enumerator = DeviceEnumerator::new().ok()?;
    Some(AudioDevices {
        output_devices: list_devices(&enumerator, Direction::Render),
        input_devices: list_devices(&enumerator, Direction::Capture),
    })
}

#[cfg(target_os = "windows")]
fn list_devices(enumerator: &wasapi::DeviceEnumerator, direction: wasapi::Direction) -> Vec<AudioDeviceInfo> {
    let mut result = Vec::new();
    let default_id = enumerator.get_default_device(direction).ok().and_then(|device| device.get_id().ok());
    let Ok(collection) = enumerator.get_device_collection(direction) else { return result };
    for (index, device) in (&collection).into_iter().enumerate() {
        let Ok(device) = device else { continue };
        match device.get_state() {
            Ok(wasapi::DeviceState::Active) => {}
            _ => continue,
        }
        let id = device.get_id().unwrap_or_else(|_| format!("{:?}-{index}", direction));
        let name = device.get_friendlyname().unwrap_or_else(|_| format!("音频设备 {}", index + 1));
        let is_default = default_id.as_deref() == Some(id.as_str());
        result.push(AudioDeviceInfo { id, name, is_default });
    }
    result.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.name.cmp(&b.name)));
    result
}
