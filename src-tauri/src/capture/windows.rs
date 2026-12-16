use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor as CaptureMonitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, GraphicsCaptureItemType,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window as CaptureWindow;

use crate::capture::effects::EffectsState;
use crate::capture::processor::{build_thumbnail, FrameProcessor};
use crate::capture::traits::{CaptureBackend, CaptureConfig, CaptureSources, CaptureTarget};
use crate::capture::{FrameSlot, FrameStore};
use crate::error::{AppError, AppResult};
use crate::platform;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone)]
struct CaptureFlags {
    store: Arc<FrameStore>,
    processor: Arc<FrameProcessor>,
    stop: Arc<AtomicBool>,
}

struct CaptureHandler {
    flags: CaptureFlags,
    slot: FrameSlot,
    scratch: Vec<u8>,
    thumbnail_saved: bool,
}

impl GraphicsCaptureApiHandler for CaptureHandler {
    type Flags = CaptureFlags;
    type Error = BoxError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            flags: ctx.flags,
            slot: FrameSlot::default(),
            scratch: Vec::new(),
            thumbnail_saved: false,
        })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        if self.flags.stop.load(Ordering::Relaxed) {
            control.stop();
            return Ok(());
        }
        if self.flags.store.is_paused() {
            return Ok(());
        }
        let mut buffer = frame.buffer()?;
        self.flags.processor.process(&mut buffer, &mut self.slot, &mut self.scratch);
        if !self.thumbnail_saved && self.flags.store.needs_thumbnail() && !self.slot.data.is_empty() {
            let thumbnail = build_thumbnail(&self.slot);
            self.flags.store.set_thumbnail(thumbnail);
            self.thumbnail_saved = true;
        }
        self.flags.store.publish(&mut self.slot);
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.flags.store.mark_closed();
        Ok(())
    }
}

struct WindowsCaptureSession {
    store: Arc<FrameStore>,
    stop: Arc<AtomicBool>,
    control: Option<CaptureControl<CaptureHandler, BoxError>>,
    click_thread: Option<JoinHandle<()>>,
}

impl WindowsCaptureSession {
    fn start(config: CaptureConfig) -> AppResult<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let store = Arc::new(FrameStore::new());
        let effects = if config.click_effect || config.mouse_trail { Some(EffectsState::new()) } else { None };
        let processor = Arc::new(FrameProcessor::new(
            &config.resolved,
            config.output_width,
            config.output_height,
            effects.clone(),
        ));
        let click_thread = effects.map(|state| {
            state.spawn_tracker(stop.clone(), store.pause_flag(), config.click_effect, config.mouse_trail)
        });
        let flags = CaptureFlags { store: store.clone(), processor, stop: stop.clone() };

        let control = match &config.resolved.target {
            CaptureTarget::Monitor { monitor_id } => {
                let monitor = find_capture_monitor(monitor_id.as_deref())
                    .ok_or_else(|| AppError::capture("未找到可录制的显示器"))?;
                launch_capture(monitor, flags, config.fps, config.show_cursor)?
            }
            CaptureTarget::Region { monitor_id, .. } => {
                let monitor = find_capture_monitor(Some(monitor_id.as_str()))
                    .ok_or_else(|| AppError::capture("未找到可录制的显示器"))?;
                launch_capture(monitor, flags, config.fps, config.show_cursor)?
            }
            CaptureTarget::Window { hwnd } => {
                let window = CaptureWindow::from_raw_hwnd(*hwnd as isize as *mut c_void);
                launch_capture(window, flags, config.fps, config.show_cursor)?
            }
        };

        Ok(Self { store, stop, control: Some(control), click_thread })
    }

    fn is_finished(&self) -> bool {
        self.control.as_ref().map(|c| c.is_finished()).unwrap_or(true)
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(control) = self.control.take() {
            if let Err(error) = control.stop() {
                tracing::warn!("capture stop returned an error: {error}");
            }
        }
        if let Some(handle) = self.click_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WindowsCaptureSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn find_capture_monitor(id: Option<&str>) -> Option<CaptureMonitor> {
    let monitors = CaptureMonitor::enumerate().ok()?;
    if let Some(id) = id {
        if let Some(found) = monitors.iter().find(|m| m.device_name().ok().as_deref() == Some(id)) {
            return Some(*found);
        }
    }
    CaptureMonitor::primary().ok().or_else(|| monitors.first().copied())
}

fn build_settings<T>(
    item: T,
    flags: CaptureFlags,
    fps: u32,
    show_cursor: bool,
    safe_mode: bool,
) -> Settings<CaptureFlags, T>
where
    T: TryInto<GraphicsCaptureItemType>,
{
    let cursor = if safe_mode {
        CursorCaptureSettings::Default
    } else if show_cursor {
        CursorCaptureSettings::WithCursor
    } else {
        CursorCaptureSettings::WithoutCursor
    };
    let border = if safe_mode { DrawBorderSettings::Default } else { DrawBorderSettings::WithoutBorder };
    let minimum_interval = if safe_mode {
        MinimumUpdateIntervalSettings::Default
    } else {
        MinimumUpdateIntervalSettings::Custom(Duration::from_micros(1_000_000 / fps.max(1) as u64))
    };
    Settings::new(
        item,
        cursor,
        border,
        SecondaryWindowSettings::Default,
        minimum_interval,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        flags,
    )
}

fn launch_capture<T>(
    item: T,
    flags: CaptureFlags,
    fps: u32,
    show_cursor: bool,
) -> AppResult<CaptureControl<CaptureHandler, BoxError>>
where
    T: Copy + Send + 'static + TryInto<GraphicsCaptureItemType, Error = windows::core::Error>,
{
    let first = CaptureHandler::start_free_threaded(build_settings(item, flags.clone(), fps, show_cursor, false));
    match first {
        Ok(control) => Ok(control),
        Err(first_error) => {
            tracing::warn!("preferred capture settings rejected ({first_error}); retrying with safe defaults");
            CaptureHandler::start_free_threaded(build_settings(item, flags, fps, show_cursor, true))
                .map_err(|error| AppError::capture(format!("无法启动屏幕采集：{error}")))
        }
    }
}

/// Windows implementation of the capture backend (Windows Graphics Capture).
pub struct WindowsCaptureBackend {
    session: Option<WindowsCaptureSession>,
}

impl WindowsCaptureBackend {
    pub fn new() -> Self {
        Self { session: None }
    }
}

impl Default for WindowsCaptureBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureBackend for WindowsCaptureBackend {
    fn enumerate_sources(&self) -> AppResult<CaptureSources> {
        Ok(CaptureSources { monitors: platform::enumerate_monitors(), windows: platform::enumerate_windows() })
    }

    fn start(&mut self, config: CaptureConfig) -> AppResult<()> {
        self.stop()?;
        self.session = Some(WindowsCaptureSession::start(config)?);
        Ok(())
    }

    fn stop(&mut self) -> AppResult<()> {
        if let Some(mut session) = self.session.take() {
            session.stop();
        }
        Ok(())
    }

    fn store(&self) -> Option<Arc<FrameStore>> {
        self.session.as_ref().map(|s| s.store.clone())
    }

    fn wait_until_ready(&self, timeout: Duration) -> AppResult<()> {
        let Some(session) = &self.session else {
            return Err(AppError::capture("采集尚未启动"));
        };
        let started = Instant::now();
        while started.elapsed() < timeout {
            if session.store.is_closed() {
                return Err(AppError::capture("录制的窗口已关闭，无法继续"));
            }
            if session.store.version() > 0 {
                return Ok(());
            }
            if session.is_finished() {
                return Err(AppError::capture("屏幕采集意外终止，请检查系统图形捕获权限或显示器状态"));
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err(AppError::capture("获取屏幕画面超时，请重试"))
    }

    fn is_closed(&self) -> bool {
        self.session.as_ref().map(|s| s.store.is_closed()).unwrap_or(false)
    }
}
