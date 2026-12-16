pub mod effects;
pub mod processor;
pub mod traits;

#[cfg(target_os = "windows")]
pub mod windows;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;

pub use processor::compute_output_dimensions;
pub use traits::{resolve_target, CaptureBackend, CaptureConfig, CaptureSources, CaptureTarget};

/// Reusable pixel buffer for the capture handler.
#[derive(Default)]
pub struct FrameSlot {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Pre-rendered thumbnail (top-down RGB).
#[derive(Clone)]
pub struct ThumbFrame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

pub struct FrameData {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

struct FrameStoreInner {
    latest: Option<FrameData>,
    version: u64,
}

/// Thread-safe hand-off between the capture callback and the encoder ticker.
/// Buffers are swapped (never allocated) in steady state and the latest frame
/// is resent when the screen is static, producing a steady frame cadence.
pub struct FrameStore {
    inner: Mutex<FrameStoreInner>,
    thumbnail: Mutex<Option<ThumbFrame>>,
    closed: AtomicBool,
    paused: Arc<AtomicBool>,
}

impl FrameStore {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(FrameStoreInner { latest: None, version: 0 }),
            thumbnail: Mutex::new(None),
            closed: AtomicBool::new(false),
            paused: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn pause_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.paused)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    /// Publish a processed frame. The slot's buffer is swapped with the
    /// previous latest buffer so callers can reuse it for the next frame.
    pub fn publish(&self, slot: &mut FrameSlot) {
        if slot.data.is_empty() {
            return;
        }
        let mut inner = self.inner.lock();
        let incoming = FrameData { width: slot.width, height: slot.height, data: std::mem::take(&mut slot.data) };
        if let Some(old) = inner.latest.replace(incoming) {
            slot.data = old.data;
        }
        inner.version += 1;
    }

    pub fn version(&self) -> u64 {
        self.inner.lock().version
    }

    /// Read the latest frame under lock (keeps the lock only for the closure).
    pub fn read_latest<R>(&self, f: impl FnOnce(Option<&FrameData>) -> R) -> R {
        let inner = self.inner.lock();
        f(inner.latest.as_ref())
    }

    pub fn needs_thumbnail(&self) -> bool {
        self.thumbnail.lock().is_none()
    }

    pub fn set_thumbnail(&self, thumbnail: ThumbFrame) {
        let mut slot = self.thumbnail.lock();
        if slot.is_none() {
            *slot = Some(thumbnail);
        }
    }

    pub fn take_thumbnail(&self) -> Option<ThumbFrame> {
        self.thumbnail.lock().take()
    }

    pub fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

impl Default for FrameStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Create the capture backend for the current platform.
pub fn create_backend() -> Box<dyn CaptureBackend> {
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsCaptureBackend::new())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Box::new(traits::UnsupportedBackend)
    }
}
