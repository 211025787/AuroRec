use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tauri::AppHandle;

use crate::audio::capture::{spawn_capture, CaptureOptions, ErrorCallback, LevelCallback};
use crate::core::event_manager::{emit_audio_level, AudioLevelEvent};

struct MonitorInner {
    stop: Option<Arc<AtomicBool>>,
    handle: Option<JoinHandle<()>>,
    active_device: Option<String>,
}

/// Lightweight microphone level monitor shown on the recorder page before a
/// recording starts. It never mixes or stores audio.
pub struct AudioMonitor {
    inner: Mutex<MonitorInner>,
}

impl AudioMonitor {
    pub fn new() -> Self {
        Self { inner: Mutex::new(MonitorInner { stop: None, handle: None, active_device: None }) }
    }

    pub fn active_device(&self) -> Option<String> {
        self.inner.lock().active_device.clone()
    }

    /// Start (or restart) monitoring the given device. `None` uses the default microphone.
    pub fn start(&self, app: AppHandle, device_id: Option<String>) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));

        let level_app = app.clone();
        let level_stop = stop.clone();
        let level_last = last_emit.clone();
        let on_level: LevelCallback = Arc::new(move |level: f32| {
            let mut last = level_last.lock();
            if last.elapsed() < Duration::from_millis(45) {
                return;
            }
            *last = Instant::now();
            let stopped = level_stop.load(Ordering::Relaxed);
            drop(last);
            if !stopped {
                emit_audio_level(&level_app, &AudioLevelEvent { source: "microphone".into(), level });
            }
        });

        let error_app = app.clone();
        let error_stop = stop.clone();
        let on_error: ErrorCallback = Arc::new(move |message: String| {
            tracing::warn!("microphone monitor error: {message}");
            if !error_stop.load(Ordering::Relaxed) {
                emit_audio_level(&error_app, &AudioLevelEvent { source: "microphone".into(), level: 0.0 });
            }
        });

        let options = CaptureOptions {
            device_id: device_id.clone(),
            loopback: false,
            queue: None,
            stop: stop.clone(),
            on_level: Some(on_level),
            on_error: Some(on_error),
        };
        let handle = spawn_capture(options);

        let mut inner = self.inner.lock();
        inner.stop = Some(stop);
        inner.handle = Some(handle);
        inner.active_device = device_id;
    }

    /// Stop monitoring and wait for the capture thread to exit.
    pub fn stop(&self) {
        let (stop, handle) = {
            let mut inner = self.inner.lock();
            inner.active_device = None;
            (inner.stop.take(), inner.handle.take())
        };
        if let Some(stop) = stop {
            stop.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Default for AudioMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}
