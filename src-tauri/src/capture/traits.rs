use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;

use crate::capture::FrameStore;
use crate::config::{RecordMode, RegionRect};
use crate::error::{AppError, AppResult};
use crate::platform::{self, MonitorInfo, WindowInfo};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSources {
    pub monitors: Vec<MonitorInfo>,
    pub windows: Vec<WindowInfo>,
}

/// Where a recording comes from.
#[derive(Clone, Debug)]
pub enum CaptureTarget {
    Monitor { monitor_id: Option<String> },
    Region { monitor_id: String, region: RegionRect },
    Window { hwnd: i64 },
}

/// Maps global physical screen coordinates into processed frame coordinates.
#[derive(Clone, Copy, Debug)]
pub struct ClickMap {
    pub origin_x: f64,
    pub origin_y: f64,
    pub screen_w: f64,
    pub screen_h: f64,
}

/// Result of validating a requested recording mode against the actual desktop.
#[derive(Clone, Debug)]
pub struct ResolvedTarget {
    pub target: CaptureTarget,
    pub mode: RecordMode,
    /// Size of the captured content in source pixels (before resolution preset).
    pub source_width: u32,
    pub source_height: u32,
    /// DPI scale of the display that hosts the content.
    pub monitor_scale: f64,
    pub click_map: ClickMap,
}

fn monitor_containing(x: i32, y: i32, monitors: &[MonitorInfo]) -> Option<&MonitorInfo> {
    monitors
        .iter()
        .find(|m| x >= m.x && y >= m.y && x < m.x + m.width as i32 && y < m.y + m.height as i32)
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first())
}

/// Validate a recording request and resolve it against current displays/windows.
pub fn resolve_target(
    mode: RecordMode,
    monitor_id: Option<&str>,
    window_id: Option<i64>,
    region: Option<RegionRect>,
) -> AppResult<ResolvedTarget> {
    match mode {
        RecordMode::Fullscreen => {
            let monitor = platform::find_monitor(monitor_id).ok_or_else(|| AppError::msg("未找到可录制的显示器"))?;
            if monitor.width < 16 || monitor.height < 16 {
                return Err(AppError::msg("显示器分辨率无效"));
            }
            Ok(ResolvedTarget {
                target: CaptureTarget::Monitor { monitor_id: Some(monitor.id.clone()) },
                mode,
                source_width: monitor.width,
                source_height: monitor.height,
                monitor_scale: monitor.scale_factor,
                click_map: ClickMap {
                    origin_x: monitor.x as f64,
                    origin_y: monitor.y as f64,
                    screen_w: monitor.width as f64,
                    screen_h: monitor.height as f64,
                },
            })
        }
        RecordMode::Window => {
            let hwnd = window_id.ok_or_else(|| AppError::msg("请选择要录制的窗口"))?;
            platform::restore_window_if_minimized(hwnd);
            let mut frame = None;
            for _ in 0..20 {
                frame = platform::window_frame(hwnd);
                if frame.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let (x, y, width, height) =
                frame.ok_or_else(|| AppError::msg("目标窗口已关闭或不可录制"))?;
            if width < 64 || height < 64 {
                return Err(AppError::msg("目标窗口尺寸过小，无法录制"));
            }
            let monitors = platform::enumerate_monitors();
            let scale = monitor_containing(x + (width as i32) / 2, y + (height as i32) / 2, &monitors)
                .map(|m| m.scale_factor)
                .unwrap_or(1.0);
            Ok(ResolvedTarget {
                target: CaptureTarget::Window { hwnd },
                mode,
                source_width: width,
                source_height: height,
                monitor_scale: scale,
                click_map: ClickMap {
                    origin_x: x as f64,
                    origin_y: y as f64,
                    screen_w: width as f64,
                    screen_h: height as f64,
                },
            })
        }
        RecordMode::Region => {
            let region = region.ok_or_else(|| AppError::msg("请先框选要录制的区域"))?;
            if !region.is_valid() {
                return Err(AppError::msg("录制区域过小，请重新框选"));
            }
            let monitors = platform::enumerate_monitors();
            if monitors.is_empty() {
                return Err(AppError::msg("未找到可录制的显示器"));
            }
            let mut best: Option<(&MonitorInfo, i64)> = None;
            for m in &monitors {
                let ix0 = region.x.max(m.x);
                let iy0 = region.y.max(m.y);
                let ix1 = region.max_x().min(m.x + m.width as i32);
                let iy1 = region.max_y().min(m.y + m.height as i32);
                let iw = (ix1 - ix0).max(0) as i64;
                let ih = (iy1 - iy0).max(0) as i64;
                let area = iw * ih;
                if best.map(|(_, current)| area > current).unwrap_or(true) {
                    best = Some((m, area));
                }
            }
            let Some((monitor, intersection)) = best else {
                return Err(AppError::msg("未找到可录制的显示器"));
            };
            let region_area = region.width as i64 * region.height as i64;
            if intersection * 100 < region_area * 95 {
                return Err(AppError::msg("录制区域超出有效显示区域，请重新框选"));
            }
            Ok(ResolvedTarget {
                target: CaptureTarget::Region { monitor_id: monitor.id.clone(), region },
                mode,
                source_width: region.width,
                source_height: region.height,
                monitor_scale: monitor.scale_factor,
                click_map: ClickMap {
                    origin_x: region.x as f64,
                    origin_y: region.y as f64,
                    screen_w: region.width as f64,
                    screen_h: region.height as f64,
                },
            })
        }
    }
}

/// Fully resolved capture parameters handed to the platform backend.
#[derive(Clone, Debug)]
pub struct CaptureConfig {
    pub resolved: ResolvedTarget,
    pub fps: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub show_cursor: bool,
    pub click_effect: bool,
    pub mouse_trail: bool,
}

/// Unified capture backend interface implemented per platform
/// (Windows Graphics Capture on Windows; further platforms later).
pub trait CaptureBackend: Send {
    fn enumerate_sources(&self) -> AppResult<CaptureSources>;
    fn start(&mut self, config: CaptureConfig) -> AppResult<()>;
    fn stop(&mut self) -> AppResult<()>;
    fn store(&self) -> Option<Arc<FrameStore>>;
    fn wait_until_ready(&self, timeout: Duration) -> AppResult<()>;
    fn is_closed(&self) -> bool;
}

/// Placeholder backend for platforms without capture support yet.
pub struct UnsupportedBackend;

impl CaptureBackend for UnsupportedBackend {
    fn enumerate_sources(&self) -> AppResult<CaptureSources> {
        Ok(CaptureSources { monitors: Vec::new(), windows: Vec::new() })
    }

    fn start(&mut self, _config: CaptureConfig) -> AppResult<()> {
        Err(AppError::Unsupported("当前平台暂不支持屏幕录制".into()))
    }

    fn stop(&mut self) -> AppResult<()> {
        Ok(())
    }

    fn store(&self) -> Option<Arc<FrameStore>> {
        None
    }

    fn wait_until_ready(&self, _timeout: Duration) -> AppResult<()> {
        Err(AppError::Unsupported("当前平台暂不支持屏幕录制".into()))
    }

    fn is_closed(&self) -> bool {
        false
    }
}
