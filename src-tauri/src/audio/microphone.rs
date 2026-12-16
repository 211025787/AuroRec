use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::audio::capture::{spawn_capture, CaptureOptions, ErrorCallback, LevelCallback};
use crate::audio::mixer::AudioQueue;

/// Spawn WASAPI capture for a microphone input device.
pub fn spawn_microphone_capture(
    device_id: Option<String>,
    queue: Arc<AudioQueue>,
    stop: Arc<AtomicBool>,
    on_level: Option<LevelCallback>,
    on_error: Option<ErrorCallback>,
) -> JoinHandle<()> {
    spawn_capture(CaptureOptions { device_id, loopback: false, queue: Some(queue), stop, on_level, on_error })
}
