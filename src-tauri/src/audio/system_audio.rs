use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::audio::capture::{spawn_capture, CaptureOptions, ErrorCallback, LevelCallback};
use crate::audio::mixer::AudioQueue;

/// Spawn WASAPI loopback capture for system playback audio.
pub fn spawn_system_capture(
    device_id: Option<String>,
    queue: Arc<AudioQueue>,
    stop: Arc<AtomicBool>,
    on_level: Option<LevelCallback>,
    on_error: Option<ErrorCallback>,
) -> JoinHandle<()> {
    spawn_capture(CaptureOptions { device_id, loopback: true, queue: Some(queue), stop, on_level, on_error })
}
