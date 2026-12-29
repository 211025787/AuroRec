//! Screenshot capture, scrolling long screenshots and screenshot records.

pub mod stitch;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use chrono::Local;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::capture::{
    create_backend, resolve_target, CaptureBackend, CaptureConfig, CaptureTarget, FrameStore,
};
use crate::config::{RecordMode, RegionRect};
use crate::core::event_manager::{emit, ErrorEvent, EVENT_ERROR};
use crate::core::windowing;
use crate::error::{AppError, AppResult};
use crate::platform;
use crate::state::AppState;
use crate::storage::{save_thumbnail_rgb, thumbnail_data_url, ScreenshotRecord, Database};

pub const EVENT_SCREENSHOT_CAPTURED: &str = "screenshot://captured";
pub const EVENT_SCREENSHOT_OVERLAY: &str = "screenshot://overlay";
pub const EVENT_SCREENSHOT_LONG_REQUEST: &str = "screenshot://long-request";
pub const EVENT_SCREENSHOT_LONG_REGION: &str = "screenshot://long-region";
pub const EVENT_LONG_PREVIEW: &str = "screenshot://long-preview";
pub const EVENT_IMMERSIVE_OPEN: &str = "screenshot://immersive-open";
pub const EVENT_IMMERSIVE_RESET: &str = "screenshot://immersive-reset";
pub const EVENT_RECORD_UPDATED: &str = "screenshot://record-updated";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongPreviewEvent {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
    pub step: u32,
}

fn encode_preview_jpeg(img: &image::RgbImage) -> Option<Vec<u8>> {
    use image::codecs::jpeg::JpegEncoder;
    use image::ExtendedColorType;
    let mut out = Vec::new();
    {
        let mut cursor = std::io::Cursor::new(&mut out);
        let mut encoder = JpegEncoder::new_with_quality(&mut cursor, 76);
        encoder.encode(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgb8).ok()?;
    }
    Some(out)
}

fn emit_long_preview(app: &AppHandle, rgba: &[u8], width: u32, height: u32, step: u32) {
    if width == 0 || height == 0 {
        return;
    }
    let needed = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if rgba.len() < needed {
        return;
    }
    let preview_w = width.min(240).max(1);
    let mut preview_h = ((height as f64 * preview_w as f64 / width as f64).round() as u32).max(1);
    if preview_h > 3200 {
        preview_h = 3200;
    }
    let sx = width as f32 / preview_w as f32;
    let sy = height as f32 / preview_h as f32;
    let mut rgb = vec![0u8; (preview_w as usize) * (preview_h as usize) * 3];
    for py in 0..preview_h {
        let source_y = (((py as f32 + 0.5) * sy) as u32).min(height - 1);
        let row_base = (source_y as usize) * (width as usize) * 4;
        let dst_row = (py as usize) * (preview_w as usize) * 3;
        for px in 0..preview_w {
            let source_x = (((px as f32 + 0.5) * sx) as u32).min(width - 1);
            let si = row_base + (source_x as usize) * 4;
            let di = dst_row + (px as usize) * 3;
            rgb[di] = rgba[si];
            rgb[di + 1] = rgba[si + 1];
            rgb[di + 2] = rgba[si + 2];
        }
    }
    let Some(img) = image::RgbImage::from_raw(preview_w, preview_h, rgb) else {
        return;
    };
    let Some(bytes) = encode_preview_jpeg(&img) else {
        return;
    };
    let data_url = format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes));
    let event = LongPreviewEvent { data_url, width, height, step };
    if let Some(state) = app.try_state::<AppState>() {
        *state.long_preview.lock() = Some(event.clone());
    }
    emit(app, EVENT_LONG_PREVIEW, event);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TakeScreenshotRequest {
    /// "fullscreen" | "window" | "region"
    pub mode: String,
    pub monitor_id: Option<String>,
    pub window_id: Option<i64>,
    pub region: Option<RegionRect>,
    pub delay_secs: u32,
    pub include_cursor: bool,
}

impl Default for TakeScreenshotRequest {
    fn default() -> Self {
        Self {
            mode: "fullscreen".into(),
            monitor_id: None,
            window_id: None,
            region: None,
            delay_secs: 0,
            include_cursor: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LongShotRequest {
    /// "window" (default) or "region" (custom selected screen area).
    pub target: Option<String>,
    pub window_id: Option<i64>,
    pub monitor_id: Option<String>,
    pub region: Option<RegionRect>,
    /// "auto" (software scrolls) or "manual" (user scrolls, assisted capture).
    pub mode: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LongRegionPayload {
    pub monitor_id: String,
    pub region: RegionRect,
}

#[derive(Clone, Copy, Debug)]
enum LongAnchor {
    Window(i64),
    Point(i32, i32),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotView {
    #[serde(flatten)]
    pub record: ScreenshotRecord,
    pub thumbnail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_data: Option<String>,
}

impl ScreenshotView {
    pub fn from_record(record: ScreenshotRecord) -> Self {
        let thumbnail = record
            .thumbnail_path
            .as_ref()
            .and_then(|path| thumbnail_data_url(Path::new(path)));
        Self { record, thumbnail, image_data: None }
    }
}

fn png_data_url(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayEvent {
    /// "countdown" | "long-progress"
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_capture: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub enum LongAction {
    Next,
    Finish,
    Cancel,
}

pub struct LongShotControl {
    pub stop: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
    pub action_tx: Mutex<Option<Sender<LongAction>>>,
}

#[derive(Clone)]
struct RawImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

struct ShotSession {
    backend: Option<Box<dyn CaptureBackend>>,
    store: Option<Arc<FrameStore>>,
    gdi_rect: Option<(i32, i32, u32, u32)>,
    include_cursor: bool,
    width: u32,
    height: u32,
}

impl ShotSession {
    fn start(resolved: &ResolvedTargetLike, include_cursor: bool) -> AppResult<Self> {
        // Region captures use fast GDI BitBlt (instant startup, low latency)
        // instead of spinning up a WGC pipeline.
        if let CaptureTarget::Region { region, .. } = &resolved.0.target {
            if region.width >= 16 && region.height >= 16 {
                return Ok(Self {
                    backend: None,
                    store: None,
                    gdi_rect: Some((region.x, region.y, region.width, region.height)),
                    include_cursor,
                    width: region.width,
                    height: region.height,
                });
            }
        }
        let mut backend = create_backend();
        let config = CaptureConfig {
            resolved: resolved.0.clone(),
            fps: 30,
            output_width: resolved.0.source_width,
            output_height: resolved.0.source_height,
            show_cursor: include_cursor,
            click_effect: false,
            mouse_trail: false,
        };
        backend.start(config)?;
        backend.wait_until_ready(Duration::from_secs(6))?;
        let store = backend.store().ok_or_else(|| AppError::capture("采集存储初始化失败"))?;
        Ok(Self {
            backend: Some(backend),
            store: Some(store),
            gdi_rect: None,
            include_cursor,
            width: resolved.0.source_width,
            height: resolved.0.source_height,
        })
    }

    fn snapshot(&self) -> AppResult<RawImage> {
        if let Some((x, y, w, h)) = self.gdi_rect {
            let rgba = platform::capture_screen_gdi(x, y, w, h, self.include_cursor)
                .ok_or_else(|| AppError::capture("未获取到截图画面"))?;
            return Ok(RawImage { width: w, height: h, rgba });
        }
        let store = self.store.as_ref().ok_or_else(|| AppError::capture("采集存储初始化失败"))?;
        frame_to_raw(store, self.width, self.height)
    }

    #[allow(dead_code)]
    fn version(&self) -> u64 {
        self.store.as_ref().map(|store| store.version()).unwrap_or(0)
    }

    fn is_closed(&self) -> bool {
        self.store.as_ref().map(|store| store.is_closed()).unwrap_or(false)
    }
}

struct ResolvedTargetLike(crate::capture::traits::ResolvedTarget);

impl Drop for ShotSession {
    fn drop(&mut self) {
        if let Some(backend) = self.backend.as_mut() {
            let _ = backend.stop();
        }
    }
}

fn frame_to_raw(store: &FrameStore, width: u32, height: u32) -> AppResult<RawImage> {
    let mut result = None;
    store.read_latest(|frame| {
        let Some(frame) = frame else { return };
        let w = width as usize;
        let h = height as usize;
        if frame.width != width || frame.height != height || frame.data.len() < w * h * 4 {
            return;
        }
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            let src_row = h - 1 - y;
            let src = &frame.data[src_row * w * 4..(src_row + 1) * w * 4];
            let dst = &mut rgba[y * w * 4..(y + 1) * w * 4];
            for x in 0..w {
                let i = x * 4;
                dst[i] = src[i + 2];
                dst[i + 1] = src[i + 1];
                dst[i + 2] = src[i];
                dst[i + 3] = 255;
            }
        }
        result = Some(RawImage { width, height, rgba });
    });
    result.ok_or_else(|| AppError::capture("未获取到截图画面"))
}

fn resolve_request(
    mode: &str,
    monitor_id: Option<&str>,
    window_id: Option<i64>,
    region: Option<RegionRect>,
) -> AppResult<crate::capture::traits::ResolvedTarget> {
    match mode {
        "fullscreen" => resolve_target(RecordMode::Fullscreen, monitor_id, None, None),
        "window" => resolve_target(RecordMode::Window, None, window_id, None),
        "region" => {
            let region = region.ok_or_else(|| AppError::msg("缺少截图区域"))?;
            resolve_target(RecordMode::Region, monitor_id, None, Some(region))
        }
        _ => Err(AppError::msg("未知的截图方式")),
    }
}

fn unique_file_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}.{ext}"));
    let mut index = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}_{index}.{ext}"));
        index += 1;
    }
    candidate
}

fn png_bytes_from_image(img: &image::RgbaImage) -> AppResult<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut bytes = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut bytes);
    let encoder = PngEncoder::new_with_quality(&mut cursor, CompressionType::Fast, FilterType::Sub);
    encoder
        .write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)
        .map_err(|error| AppError::msg(format!("PNG 编码失败：{error}")))?;
    Ok(bytes)
}

fn save_thumbnail_for(state: &AppState, id: &str, img: &image::RgbaImage) -> AppResult<Option<PathBuf>> {
    let width = img.width().max(1);
    let height = img.height().max(1);
    // Fit inside 480x640 so very tall long screenshots don't produce slow,
    // enormous thumbnails on the save critical path.
    let scale = (480.0 / width as f32).min(640.0 / height as f32).min(1.0);
    let tw = ((width as f32 * scale).round() as u32).clamp(1, width);
    let th = ((height as f32 * scale).round() as u32).clamp(1, height);
    let thumb = image::imageops::thumbnail(img, tw, th);
    let mut rgb = Vec::with_capacity((tw * th * 3) as usize);
    for pixel in thumb.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
    }
    let path = save_thumbnail_rgb(&state.thumbnail_dir, &format!("shot_{id}"), tw, th, &rgb)?;
    Ok(Some(path))
}

pub fn save_raw_image(app: &AppHandle, raw: &RawImage, kind: &str) -> AppResult<(ScreenshotView, Vec<u8>)> {
    let state = app.state::<AppState>();
    let subdir = if kind == "long" { "LongScreenshots" } else { "Screenshots" };
    let dir = state.screenshots_dir.join(subdir);
    std::fs::create_dir_all(&dir)?;
    let id = uuid::Uuid::new_v4().to_string();
    let stamp = Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let label = if kind == "long" { "长截图" } else { "截图" };
    let path = unique_file_path(&dir, &format!("{stamp}_{label}"), "png");
    let filename = path.file_name().map(|v| v.to_string_lossy().into_owned()).unwrap_or_default();
    let img = image::RgbaImage::from_raw(raw.width, raw.height, raw.rgba.clone())
        .ok_or_else(|| AppError::msg("截图数据尺寸无效"))?;
    let bytes = png_bytes_from_image(&img)?;
    std::fs::write(&path, &bytes)?;
    let thumbnail_path = save_thumbnail_for(&state, &id, &img).ok().flatten();
    let record = ScreenshotRecord {
        id: id.clone(),
        filename,
        file_path: path.to_string_lossy().into_owned(),
        thumbnail_path: thumbnail_path.map(|p| p.to_string_lossy().into_owned()),
        width: raw.width,
        height: raw.height,
        file_size: bytes.len() as u64,
        kind: kind.to_string(),
        created_at: Local::now().to_rfc3339(),
    };
    state.db.insert_screenshot(&record)?;
    Ok((ScreenshotView::from_record(record), bytes))
}

fn emit_overlay(app: &AppHandle, event: OverlayEvent) {
    if let Some(state) = app.try_state::<AppState>() {
        *state.overlay_state.lock() = Some(event.clone());
    }
    emit(app, EVENT_SCREENSHOT_OVERLAY, event);
}

fn overlay_countdown(seconds: u32) -> OverlayEvent {
    OverlayEvent { kind: "countdown".into(), seconds: Some(seconds), ..Default::default() }
}

fn overlay_long(
    mode: bool,
    step: u32,
    height: u32,
    status: &str,
    message: Option<&str>,
    auto_capture: bool,
) -> OverlayEvent {
    OverlayEvent {
        kind: "long-progress".into(),
        mode: Some(if mode { "manual".into() } else { "auto".into() }),
        step: Some(step),
        height: Some(height),
        status: Some(status.into()),
        message: message.map(|v| v.to_string()),
        auto_capture: if mode { Some(auto_capture) } else { None },
        ..Default::default()
    }
}

fn frames_similar(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut sum: u64 = 0;
    let mut count: u64 = 0;
    let mut i = 1usize;
    while i + 2 < a.len() {
        sum += (a[i] as i32 - b[i] as i32).unsigned_abs() as u64;
        count += 1;
        i += 4 * 89;
    }
    if count == 0 {
        true
    } else {
        (sum as f32 / count as f32) < 0.8
    }
}

pub fn run_countdown(app: &AppHandle, secs: u32) {
    if secs == 0 {
        return;
    }
    windowing::show_shot_overlay(app);
    for remaining in (1..=secs).rev() {
        emit_overlay(app, overlay_countdown(remaining));
        thread::sleep(Duration::from_secs(1));
    }
    windowing::hide_shot_overlay(app);
}


fn editor_capture_rect(resolved: &crate::capture::traits::ResolvedTarget) -> Option<(i32, i32, u32, u32)> {
    match resolved.target {
        CaptureTarget::Window { .. } | CaptureTarget::Region { .. } => Some((
            resolved.click_map.origin_x.round() as i32,
            resolved.click_map.origin_y.round() as i32,
            resolved.source_width,
            resolved.source_height,
        )),
        CaptureTarget::Monitor { .. } => None,
    }
}

fn rect_inside_any_monitor(x: i32, y: i32, width: u32, height: u32) -> bool {
    platform::enumerate_monitors().iter().any(|monitor| {
        x >= monitor.x
            && y >= monitor.y
            && x + width as i32 <= monitor.x + monitor.width as i32
            && y + height as i32 <= monitor.y + monitor.height as i32
    })
}


fn monitor_for_rect_or_id(rect: Option<&RegionRect>, monitor_id: Option<&str>) -> crate::platform::MonitorInfo {
    let monitors = platform::enumerate_monitors();
    if let Some(rect) = rect {
        let cx = rect.x + rect.width as i32 / 2;
        let cy = rect.y + rect.height as i32 / 2;
        if let Some(monitor) = monitors.iter().find(|m| {
            cx >= m.x && cy >= m.y && cx < m.x + m.width as i32 && cy < m.y + m.height as i32
        }) {
            return monitor.clone();
        }
    }
    if let Some(id) = monitor_id {
        if let Some(monitor) = monitors.iter().find(|m| m.id == id) {
            return monitor.clone();
        }
    }
    if let Some((cx, cy)) = platform::cursor_position() {
        if let Some(monitor) = monitors.iter().find(|m| {
            cx >= m.x && cy >= m.y && cx < m.x + m.width as i32 && cy < m.y + m.height as i32
        }) {
            return monitor.clone();
        }
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .cloned()
        .unwrap_or(crate::platform::MonitorInfo {
            id: "primary".into(),
            name: "显示器".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale_factor: 1.0,
            is_primary: true,
        })
}

/// Open the fullscreen immersive editor window for a freshly captured (or
/// existing) screenshot, keeping the main window untouched.
pub fn open_immersive_editor(
    app: &AppHandle,
    record: ScreenshotRecord,
    image_data: String,
    rect: Option<RegionRect>,
    monitor_id: Option<&str>,
    target_kind: Option<&str>,
    window_id: Option<i64>,
) -> AppResult<()> {
    let monitor = monitor_for_rect_or_id(rect.as_ref(), monitor_id);
    let state_for_picker = app.state::<AppState>();
    let picker_active = state_for_picker.screenshot_picker.lock().is_some();
    drop(state_for_picker);
    {
        let state = app.state::<AppState>();
        *state.immersive.lock() = Some(crate::state::ImmersiveContext {
            record,
            image_data,
            monitor_id: monitor.id.clone(),
            monitor_x: monitor.x,
            monitor_y: monitor.y,
            monitor_width: monitor.width,
            monitor_height: monitor.height,
            scale_factor: monitor.scale_factor,
            rect,
            target_kind: target_kind.map(|value| value.to_string()),
            window_id,
            host_picker: picker_active,
        });
    }
    if let Some(window) = app.get_webview_window(windowing::SCREENSHOT_PICKER_LABEL) {
        let _ = window.set_ignore_cursor_events(false);
    }
    if let Some(window) = app.get_webview_window(windowing::IMMERSIVE_LABEL) {
        let _ = window.set_ignore_cursor_events(false);
    }
    if picker_active {
        // Reuse the already visible smart-picker window as the editor surface:
        // it swaps its own UI to the immersive editor in place, so there is no
        // window hide/show or compositor surface switch at all.
        emit(app, EVENT_IMMERSIVE_OPEN, ());
        // Window capture activation may have moved foreground to the target
        // window; bring the picker-hosted editor back to the foreground so
        // wheel / keyboard / drag input reaches it.
        windowing::focus_screenshot_picker_window(app);
        return Ok(());
    }
    emit(app, EVENT_IMMERSIVE_OPEN, ());
    thread::sleep(Duration::from_millis(40));
    windowing::show_immersive_window(app, &monitor)?;
    // Keep any region selector visible on top until the editor image is ready.
    let fallback = app.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(1800));
        windowing::dismiss_capture_selectors(&fallback);
        windowing::cleanup_long_capture_windows(&fallback);
    });
    Ok(())
}

/// Open the immersive editor for an existing screenshot record (records page).
pub fn open_immersive_for_record(app: &AppHandle, id: &str) -> AppResult<()> {
    windowing::capture_main_visibility(app);
    let record = get_record(app, id)?;
    let bytes = std::fs::read(&record.file_path)
        .map_err(|error| AppError::msg(format!("读取截图文件失败：{error}")))?;
    let image_data = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes));
    open_immersive_editor(app, record, image_data, None, None, None, None)
}

/// Blocking screenshot capture used by async commands and global shortcuts.
pub fn take_screenshot_blocking(app: &AppHandle, req: &TakeScreenshotRequest) -> AppResult<ScreenshotView> {
    let resolved = resolve_request(&req.mode, req.monitor_id.as_deref(), req.window_id, req.region)?;
    let monitor_id = match &resolved.target {
        CaptureTarget::Monitor { monitor_id } => monitor_id.clone(),
        CaptureTarget::Region { monitor_id, .. } => Some(monitor_id.clone()),
        CaptureTarget::Window { .. } => None,
    };
    let (source_target_kind, source_window_id) = match &resolved.target {
        CaptureTarget::Window { hwnd } => (Some("window".to_string()), Some(*hwnd)),
        CaptureTarget::Region { .. } => (Some("region".to_string()), None),
        CaptureTarget::Monitor { .. } => (Some("monitor".to_string()), None),
    };
    let result = (|| -> AppResult<ScreenshotView> {
        if req.delay_secs > 0 {
            run_countdown(app, req.delay_secs.min(30));
        }
        // Window captures: bring the target to the foreground so it is visible
        // and freshly painted (occluded/background windows can capture blank).
        if let CaptureTarget::Window { hwnd } = resolved.target {
            platform::restore_window_if_minimized(hwnd);
            platform::bring_window_to_front(hwnd);
            thread::sleep(Duration::from_millis(140));
        }
        // Hidden overlays (picker/selector) are already excluded from capture;
        // only wait for DWM to hide the main window if it was actually visible.
        let main_visible = app
            .get_webview_window(windowing::MAIN_LABEL)
            .and_then(|window| window.is_visible().ok())
            .unwrap_or(false);
        let overlays_active = {
            let state = app.state::<AppState>();
            let picker = state.screenshot_picker.lock().is_some();
            let selector = state.region_selector.lock().is_some();
            picker || selector
        };
        if !overlays_active {
            windowing::capture_main_visibility(app);
        }
        windowing::hide_main_window(app);
        if main_visible {
            thread::sleep(Duration::from_millis(50));
        }
        // Fast instant path via GDI for monitor / region captures, and for
        // foreground window captures whose frame is fully on-screen (window is
        // already raised to the top). Falls back to WGC otherwise.
        let capture_rect = (
            resolved.click_map.origin_x.round() as i32,
            resolved.click_map.origin_y.round() as i32,
            resolved.source_width,
            resolved.source_height,
        );
        let fast_rect = rect_inside_any_monitor(capture_rect.0, capture_rect.1, capture_rect.2, capture_rect.3)
            .then_some(capture_rect);
        let fast_raw = fast_rect.and_then(|(ox, oy, fw, fh)| {
            platform::capture_screen_gdi(ox, oy, fw, fh, req.include_cursor)
                .map(|rgba| RawImage { width: fw, height: fh, rgba })
        });
        let raw = match fast_raw {
            Some(raw) => raw,
            None => {
                let session = ShotSession::start(&ResolvedTargetLike(resolved), req.include_cursor)?;
                thread::sleep(Duration::from_millis(10));
                let frame = session.snapshot()?;
                drop(session);
                frame
            }
        };
        let (mut view, bytes) = save_raw_image(app, &raw, "screenshot")?;
        view.image_data = None;
        let image_data = png_data_url(&bytes);
        let display_rect = Some(RegionRect {
            x: capture_rect.0,
            y: capture_rect.1,
            width: capture_rect.2,
            height: capture_rect.3,
        });
        open_immersive_editor(
            app,
            view.record.clone(),
            image_data,
            display_rect,
            monitor_id.as_deref(),
            source_target_kind.as_deref(),
            source_window_id,
        )?;
        Ok(view)
    })();
    windowing::hide_shot_overlay(app);
    if result.is_err() {
        windowing::restore_main_after_screenshot(app);
    }
    if let Ok(view) = &result {
        emit(app, EVENT_SCREENSHOT_CAPTURED, view.clone());
    }
    result
}

/// Region screenshot helper (region selector overlay already dismissed).
pub fn take_screenshot_region_blocking(app: &AppHandle, req: &TakeScreenshotRequest) -> AppResult<ScreenshotView> {
    take_screenshot_blocking(app, req)
}

fn append_tail(acc: &mut Vec<u8>, width: usize, height: usize, next_rgba: &[u8], shift: usize) {
    let start_row = height.saturating_sub(shift);
    let start = start_row * width * 4;
    let end = height * width * 4;
    if end <= next_rgba.len() && start < end {
        acc.extend_from_slice(&next_rgba[start..end]);
    }
}

fn finish_long(
    app: &AppHandle,
    acc: &[u8],
    acc_height: u32,
    width: u32,
    editor_rect: Option<(i32, i32, u32, u32)>,
) -> AppResult<ScreenshotView> {
    // Keep the dim mask + live preview visible while encoding/saving so the
    // desktop never flashes; the overlays are dismissed right after the
    // centered immersive editor window is shown on top.
    let raw = RawImage { width, height: acc_height, rgba: acc.to_vec() };
    let (mut view, bytes) = save_raw_image(app, &raw, "long")?;
    view.image_data = None;
    let image_data = png_data_url(&bytes);
    let anchor_rect = editor_rect.map(|(x, y, w, h)| RegionRect { x, y, width: w, height: h });
    let monitor_id = anchor_rect
        .as_ref()
        .map(|rect| monitor_for_rect_or_id(Some(rect), None).id);
    // Long screenshots are not pinned to the original region position: the
    // immersive editor centers the stitched image at native screen pixel scale.
    open_immersive_editor(app, view.record.clone(), image_data, None, monitor_id.as_deref(), None, None)?;
    // Give the immersive window a couple of frames to present its placeholder
    // before the worker cleanup hides the long mask/preview underneath it.
    thread::sleep(Duration::from_millis(90));
    Ok(view)
}

/// Start a scrolling (long) screenshot from the currently open normal
/// screenshot editor, reusing its original target (window or custom region).
/// The editor stays visible while the long-capture overlay starts and animates
/// in, then is dismissed afterwards so there is no flash between the two UIs.
pub fn start_long_from_editor(app: &AppHandle, mode: &str) -> AppResult<()> {
    if mode != "auto" && mode != "manual" {
        return Err(AppError::msg("未知的滚动截图模式"));
    }
    let (target_kind, window_id, monitor_id, rect) = {
        let state = app.state::<AppState>();
        let guard = state.immersive.lock();
        let ctx = guard
            .as_ref()
            .ok_or_else(|| AppError::msg("当前没有正在编辑的截图"))?;
        (ctx.target_kind.clone(), ctx.window_id, ctx.monitor_id.clone(), ctx.rect)
    };
    let req = match target_kind.as_deref() {
        Some("window") => {
            let wid = window_id.ok_or_else(|| AppError::msg("未找到原始目标窗口，请重新截图后再试"))?;
            crate::capture::resolve_target(RecordMode::Window, None, Some(wid), None)
                .map_err(|error| AppError::msg(format!("目标窗口已不可用：{error}")))?;
            LongShotRequest {
                target: Some("window".into()),
                window_id: Some(wid),
                monitor_id: None,
                region: None,
                mode: Some(mode.to_string()),
            }
        }
        Some("region") => {
            let region = rect.ok_or_else(|| AppError::msg("未找到原始截图区域，请重新截图后再试"))?;
            if region.width < 16 || region.height < 16 {
                return Err(AppError::msg("原始截图区域过小，无法进行滚动截图"));
            }
            crate::capture::resolve_target(RecordMode::Region, Some(monitor_id.as_str()), None, Some(region))
                .map_err(|error| AppError::msg(format!("原始截图区域已不可用：{error}")))?;
            LongShotRequest {
                target: Some("region".into()),
                window_id: None,
                monitor_id: Some(monitor_id),
                region: Some(region),
                mode: Some(mode.to_string()),
            }
        }
        _ => return Err(AppError::msg("当前截图类型不支持滚动截图")),
    };
    // Host the long-capture mask/preview/confirm pill inside the same editor
    // window so the transition happens in place without any window swap.
    start_long_shot_inner(app, req, true)
}

pub fn start_long_shot(app: &AppHandle, req: LongShotRequest) -> AppResult<()> {
    start_long_shot_inner(app, req, false)
}

fn start_long_shot_inner(app: &AppHandle, req: LongShotRequest, from_editor: bool) -> AppResult<()> {
    let state = app.state::<AppState>();
    if state.long_shot.lock().is_some() {
        return Err(AppError::msg("当前已有滚动长截图任务进行中"));
    }
    let manual = req.mode.as_deref() == Some("manual");
    let target_kind = req.target.as_deref().unwrap_or("window");
    let (resolved, anchor) = match target_kind {
        "region" => {
            let region = req.region.ok_or_else(|| AppError::msg("请先框选要滚动截图的区域"))?;
            let resolved = resolve_target(RecordMode::Region, req.monitor_id.as_deref(), None, Some(region))?;
            let cx = (resolved.click_map.origin_x + resolved.click_map.screen_w / 2.0) as i32;
            let cy = (resolved.click_map.origin_y + resolved.click_map.screen_h / 2.0) as i32;
            (resolved, LongAnchor::Point(cx, cy))
        }
        _ => {
            let window_id = req.window_id.ok_or_else(|| AppError::msg("请选择要滚动截图的目标窗口"))?;
            let resolved = resolve_target(RecordMode::Window, None, Some(window_id), None)?;
            let hwnd = match resolved.target {
                CaptureTarget::Window { hwnd } => hwnd,
                _ => window_id,
            };
            (resolved, LongAnchor::Window(hwnd))
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<LongAction>();
    let control = LongShotControl {
        stop: stop.clone(),
        cancel: cancel.clone(),
        action_tx: Mutex::new(if manual { Some(tx) } else { None }),
    };
    *state.long_shot.lock() = Some(control);
    {
        let picker = state.screenshot_picker.lock().is_some();
        let selector = state.region_selector.lock().is_some();
        if !picker && !selector {
            windowing::capture_main_visibility(app);
        }
    }

    let app_clone = app.clone();
    thread::Builder::new()
        .name("aurorec-longshot".into())
        .spawn(move || {
            let result = run_long_worker(&app_clone, resolved, anchor, manual, rx, stop, cancel, from_editor);
            if let Some(state) = app_clone.try_state::<AppState>() {
                *state.long_shot.lock() = None;
            }
            match result {
                Ok(Some(view)) => {
                    // Keep the mask/preview/selector visible until the editor
                    // confirms its image is painted (cleanup happens there),
                    // so lazily creating the editor window never flashes.
                    emit(&app_clone, EVENT_SCREENSHOT_CAPTURED, view);
                }
                Ok(None) => {
                    windowing::cleanup_long_capture_windows(&app_clone);
                    windowing::restore_main_after_screenshot(&app_clone);
                    if from_editor {
                        // Cancelled: return to the normal screenshot editor in place.
                        emit(&app_clone, EVENT_IMMERSIVE_OPEN, ());
                    }
                }
                Err(error) => {
                    windowing::cleanup_long_capture_windows(&app_clone);
                    windowing::restore_main_after_screenshot(&app_clone);
                    if from_editor {
                        emit(&app_clone, EVENT_IMMERSIVE_OPEN, ());
                    }
                    emit(
                        &app_clone,
                        EVENT_ERROR,
                        ErrorEvent { code: "screenshot-error".into(), message: error.to_string() },
                    );
                }
            }
        })
        .map_err(|error| AppError::msg(format!("启动长截图线程失败：{error}")))?;
    Ok(())
}

fn run_long_worker(
    app: &AppHandle,
    resolved: crate::capture::traits::ResolvedTarget,
    anchor: LongAnchor,
    manual: bool,
    rx: Receiver<LongAction>,
    stop: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    from_editor: bool,
) -> AppResult<Option<ScreenshotView>> {
    let region_mask = match &resolved.target {
        CaptureTarget::Region { monitor_id, region } => Some((monitor_id.clone(), *region)),
        _ => None,
    };
    windowing::hide_main_window(app);
    // Resolve and focus the underlying app window *before* our overlays exist,
    // because the fullscreen click-through mask would otherwise be returned by
    // WindowFromPoint and steal mouse-wheel focus.
    let focus_hwnd = match anchor {
        LongAnchor::Window(hwnd) => {
            platform::restore_window_if_minimized(hwnd);
            platform::bring_window_to_front(hwnd);
            Some(hwnd)
        }
        LongAnchor::Point(x, y) => {
            let target = platform::pickable_window_at_point(x, y);
            if let Some(hwnd) = target {
                platform::bring_window_to_front(hwnd);
            }
            target
        }
    };
    // ---- Choose where the mask / preview / confirm pill are rendered --------
    // When started from the screenshot editor, host the whole long-capture UI
    // inside that same fullscreen editor/picker window (in-place morph, zero
    // window swap). Otherwise use the region-selector host or standalone
    // overlay windows.
    let editor_host_label: Option<&'static str> = if from_editor {
        let picker_has_window = app.get_webview_window(windowing::SCREENSHOT_PICKER_LABEL).is_some()
            && app
                .try_state::<AppState>()
                .map(|state| state.screenshot_picker.lock().is_some())
                .unwrap_or(false);
        if picker_has_window {
            Some(windowing::SCREENSHOT_PICKER_LABEL)
        } else if app.get_webview_window(windowing::IMMERSIVE_LABEL).is_some() {
            Some(windowing::IMMERSIVE_LABEL)
        } else {
            None
        }
    } else {
        None
    };
    let mut editor_hosts_mask = false;
    let mut selector_hosts_mask = false;
    let mut pill_guard: Option<windowing::HostedPillGuard> = None;
    let mut preview_active = region_mask.is_some();
    if let Some(label) = editor_host_label {
        // Resolve the mask region: original custom region, or the target
        // window's on-screen bounds for window captures.
        let host_region = match &resolved.target {
            CaptureTarget::Region { monitor_id, region } => platform::find_monitor(Some(monitor_id))
                .map(|monitor| (monitor, *region)),
            CaptureTarget::Window { hwnd } => platform::window_frame(*hwnd).and_then(|(x, y, w, h)| {
                let rect = RegionRect { x, y, width: w, height: h };
                let cx = x + w as i32 / 2;
                let cy = y + h as i32 / 2;
                let monitors = platform::enumerate_monitors();
                let monitor = monitors
                    .iter()
                    .find(|m| cx >= m.x && cy >= m.y && cx < m.x + m.width as i32 && cy < m.y + m.height as i32)
                    .cloned()
                    .or_else(|| platform::find_monitor(None))?;
                Some((monitor, rect))
            }),
            _ => None,
        };
        if let Some((monitor, region)) = host_region {
            if windowing::host_long_mask_in_window(app, label, &monitor, region) {
                editor_hosts_mask = true;
                preview_active = true;
                pill_guard = Some(windowing::start_hosted_pill_watcher(app, label));
                crate::core::event_manager::emit(app, "screenshot://long-preview-open", ());
            }
        }
    }
    if !editor_hosts_mask {
        if let Some((monitor_id, region)) = &region_mask {
            if let Some(state) = app.try_state::<AppState>() {
                state.long_mask_ready.store(false, Ordering::Relaxed);
                *state.long_preview.lock() = None;
            }
            selector_hosts_mask = windowing::show_long_mask_in_selector(app, monitor_id, *region);
            if selector_hosts_mask {
                pill_guard = Some(windowing::start_hosted_pill_watcher(app, windowing::REGION_SELECTOR_LABEL));
                crate::core::event_manager::emit(app, "screenshot://long-preview-open", ());
            } else {
                if let Err(error) = windowing::open_long_mask(app, monitor_id, *region) {
                    tracing::warn!("failed to open long screenshot mask: {error}");
                }
                windowing::open_long_preview(app, Some(monitor_id), Some(*region));
            }
        }
    }
    let hosted_mask = editor_hosts_mask || selector_hosts_mask;
    let editor_rect = editor_capture_rect(&resolved);
    if !hosted_mask {
        windowing::show_shot_overlay(app);
    }
    if preview_active {
        // Wait briefly for the hosted mask DOM swap / standalone mask window to
        // paint before capturing the first frame.
        let wait_start = Instant::now();
        while wait_start.elapsed() < Duration::from_millis(700) {
            let ready = app
                .try_state::<AppState>()
                .map(|state| state.long_mask_ready.load(Ordering::Relaxed))
                .unwrap_or(true);
            if ready {
                break;
            }
            if cancel.load(Ordering::Relaxed) {
                if !hosted_mask {
                    windowing::dismiss_region_selector(app);
                }
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(8));
        }
        thread::sleep(Duration::from_millis(16));
        if !hosted_mask {
            windowing::dismiss_region_selector(app);
        }
    }
    let _keep_pill_guard = pill_guard;
    thread::sleep(Duration::from_millis(15));
    // Overlay windows may briefly steal focus; return focus to the stored target
    // window so mouse-wheel scrolling reaches the app underneath.
    if let Some(hwnd) = focus_hwnd {
        platform::bring_window_to_front(hwnd);
    }
    thread::sleep(Duration::from_millis(35));

    let session = ShotSession::start(&ResolvedTargetLike(resolved), false)?;
    thread::sleep(Duration::from_millis(35));
    let mut frame = session.snapshot()?;
    let width = frame.width as usize;
    let height = frame.height as usize;
    let max_height = ((32_000_000usize / width.max(1)).max(height * 2)).min(16_000) as u32;
    let mut acc: Vec<u8> = Vec::with_capacity(frame.rgba.len());
    acc.extend_from_slice(&frame.rgba);
    let mut acc_height = frame.height;
    let mut step = 1u32;
    let auto_capture_manual = manual && matches!(anchor, LongAnchor::Point(..));
    emit_overlay(
        app,
        overlay_long(
            manual,
            step,
            acc_height,
            "ready",
            if auto_capture_manual {
                Some("在框选区域内向下滚动鼠标滚轮即可自动拼接，完成后按 Enter 或点击“确定”")
            } else if manual {
                Some("在目标区域手动向下滚动，然后点击“拼下一屏”")
            } else {
                None
            },
            auto_capture_manual,
        ),
    );
    if preview_active {
        emit_long_preview(app, &acc, width as u32, acc_height, step);
    }

    if manual && auto_capture_manual {
        // Region manual mode: user simply scrolls with the mouse wheel inside
        // the selected area. We poll captured frames frequently and stitch any
        // incremental scroll shift immediately (while smooth-scroll animation is
        // still running), so fast scrolling doesn't skip content; finish on
        // Enter or the "确定" button.
        let mut last_enter = platform::enter_key_down();
        let mut last_right = platform::mouse_right_down();
        let mut last_esc = platform::escape_key_down();
        let mut last_poll = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let right_now = platform::mouse_right_down();
            let esc_now = platform::escape_key_down();
            if (right_now && !last_right) || (esc_now && !last_esc) {
                return Ok(None);
            }
            last_right = right_now;
            last_esc = esc_now;
            match rx.try_recv() {
                Ok(LongAction::Cancel) => return Ok(None),
                Ok(LongAction::Finish) => return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?)),
                Ok(LongAction::Next) | Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => return Ok(None),
            }
            let enter_now = platform::enter_key_down();
            if enter_now && !last_enter {
                return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
            }
            last_enter = enter_now;

            if last_poll.elapsed() < Duration::from_millis(45) {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            last_poll = Instant::now();
            let snap = match session.snapshot() {
                Ok(value) => value,
                Err(_) => continue,
            };
            if frames_similar(&snap.rgba, &frame.rgba) {
                continue;
            }
            if let Some(shift) = stitch::estimate_scroll_shift(&frame.rgba, &snap.rgba, width, height) {
                if acc_height + shift as u32 > max_height {
                    return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
                }
                append_tail(&mut acc, width, height, &snap.rgba, shift);
                acc_height += shift as u32;
                frame = snap;
                step += 1;
                emit_overlay(
                    app,
                    overlay_long(manual, step, acc_height, "ready", Some("已自动拼接，继续向下滚动；完成后按 Enter 或点击“确定”"), true),
                );
                if preview_active {
                    emit_long_preview(app, &acc, width as u32, acc_height, step);
                }
            }
        }
    }

    if manual {
        let mut last_right = platform::mouse_right_down();
        let mut last_esc = platform::escape_key_down();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let right_now = platform::mouse_right_down();
            let esc_now = platform::escape_key_down();
            if (right_now && !last_right) || (esc_now && !last_esc) {
                return Ok(None);
            }
            last_right = right_now;
            last_esc = esc_now;
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(LongAction::Cancel) => return Ok(None),
                Ok(LongAction::Finish) => {
                    let view = finish_long(app, &acc, acc_height, width as u32, editor_rect)?;
                    return Ok(Some(view));
                }
                Ok(LongAction::Next) => {
                    thread::sleep(Duration::from_millis(200));
                    let next = match session.snapshot() {
                        Ok(value) => value,
                        Err(_) => continue,
                    };
                    if let Some(shift) = stitch::estimate_scroll_shift(&frame.rgba, &next.rgba, width, height) {
                        if acc_height + shift as u32 > max_height {
                            emit_overlay(
                                app,
                                overlay_long(manual, step, acc_height, "ready", Some("已达到最大长图高度，请点击确定"), false),
                            );
                            continue;
                        }
                        append_tail(&mut acc, width, height, &next.rgba, shift);
                        acc_height += shift as u32;
                        frame = next;
                        step += 1;
                        emit_overlay(
                            app,
                            overlay_long(manual, step, acc_height, "ready", Some("已拼接，请继续滚动目标内容"), false),
                        );
                        if preview_active {
                            emit_long_preview(app, &acc, width as u32, acc_height, step);
                        }
                    } else {
                        emit_overlay(
                            app,
                            overlay_long(
                                manual,
                                step,
                                acc_height,
                                "ready",
                                Some("未检测到足够的滚动重叠，请先在目标区域向下滚动"),
                                false,
                            ),
                        );
                    }
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
    }

    // Smaller wheel steps keep a large overlap for reliable detection even in
    // apps that scroll aggressively per notch; more steps are allowed below.
    let notches = if height > 900 { 2 } else { 1 };
    let started = Instant::now();
    let mut last_right = platform::mouse_right_down();
    let mut last_esc = platform::escape_key_down();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let right_now = platform::mouse_right_down();
        let esc_now = platform::escape_key_down();
        if (right_now && !last_right) || (esc_now && !last_esc) {
            return Ok(None);
        }
        last_right = right_now;
        last_esc = esc_now;
        if stop.load(Ordering::Relaxed) {
            return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
        }
        if step >= 80
            || acc_height + stitch::MIN_OVERLAP as u32 >= max_height
            || started.elapsed() > Duration::from_secs(180)
            || session.is_closed()
        {
            return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
        }
        let scroll_point = match anchor {
            LongAnchor::Window(hwnd) => {
                let Some((x, y, w, h)) = platform::window_frame(hwnd) else {
                    return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
                };
                platform::bring_window_to_front(hwnd);
                (x + w as i32 / 2, y + h as i32 / 2)
            }
            LongAnchor::Point(x, y) => {
                if let Some(hwnd) = focus_hwnd {
                    platform::bring_window_to_front(hwnd);
                }
                (x, y)
            }
        };
        platform::scroll_wheel_at(scroll_point.0, scroll_point.1, -120 * notches);
        // Wait for the scrolled frame to settle using snapshot stability rather
        // than frame counters (WGC frame callbacks are not tied to animation).
        let settle_start = Instant::now();
        let mut previous: Option<RawImage> = None;
        let mut stable: Option<RawImage> = None;
        while settle_start.elapsed() < Duration::from_millis(1800) {
            thread::sleep(Duration::from_millis(65));
            let snap = match session.snapshot() {
                Ok(value) => value,
                Err(_) => continue,
            };
            if frames_similar(&snap.rgba, &frame.rgba) {
                // No movement yet; if the page can't scroll further stop early.
                if settle_start.elapsed() >= Duration::from_millis(520) {
                    stable = Some(snap);
                    break;
                }
                continue;
            }
            let is_stable = previous
                .as_ref()
                .map(|prev| frames_similar(&prev.rgba, &snap.rgba))
                .unwrap_or(false);
            if is_stable {
                stable = Some(snap);
                break;
            }
            previous = Some(snap);
        }
        let mut next = match stable.or_else(|| session.snapshot().ok()) {
            Some(value) => value,
            None => return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?)),
        };
        if frames_similar(&next.rgba, &frame.rgba) {
            return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
        }
        let mut shift = stitch::estimate_scroll_shift(&frame.rgba, &next.rgba, width, height);
        if shift.is_none() {
            // One retry in case the first snapshot caught a transient repaint.
            thread::sleep(Duration::from_millis(240));
            if let Ok(retry) = session.snapshot() {
                if let Some(value) = stitch::estimate_scroll_shift(&frame.rgba, &retry.rgba, width, height) {
                    next = retry;
                    shift = Some(value);
                }
            }
        }
        let Some(shift) = shift else {
            return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
        };
        if acc_height + shift as u32 > max_height {
            return Ok(Some(finish_long(app, &acc, acc_height, width as u32, editor_rect)?));
        }
        append_tail(&mut acc, width, height, &next.rgba, shift);
        acc_height += shift as u32;
        frame = next;
        step += 1;
        emit_overlay(app, overlay_long(manual, step, acc_height, "capturing", None, false));
        if preview_active {
            emit_long_preview(app, &acc, width as u32, acc_height, step);
        }
    }
}

pub fn long_shot_action(app: &AppHandle, action: &str) -> AppResult<()> {
    let state = app.state::<AppState>();
    let guard = state.long_shot.lock();
    let Some(control) = guard.as_ref() else {
        return Err(AppError::msg("当前没有正在进行的滚动长截图"));
    };
    match action {
        "next" => {
            let sender = control.action_tx.lock();
            sender
                .as_ref()
                .ok_or_else(|| AppError::msg("当前模式不支持手动拼接"))?
                .send(LongAction::Next)
                .map_err(|_| AppError::msg("长截图任务已结束"))?;
        }
        "finish" | "stop" => {
            control.stop.store(true, Ordering::SeqCst);
            if let Some(sender) = control.action_tx.lock().as_ref() {
                let _ = sender.send(LongAction::Finish);
            }
        }
        "cancel" => {
            control.cancel.store(true, Ordering::SeqCst);
            if let Some(sender) = control.action_tx.lock().as_ref() {
                let _ = sender.send(LongAction::Cancel);
            }
        }
        _ => return Err(AppError::msg("未知的长截图操作")),
    }
    Ok(())
}

pub fn list_views(app: &AppHandle) -> AppResult<Vec<ScreenshotView>> {
    let db = app.state::<AppState>().db.clone();
    let records = db.list_screenshots()?;
    let mut alive = Vec::with_capacity(records.len());
    for record in records {
        if std::path::Path::new(&record.file_path).exists() {
            alive.push(ScreenshotView::from_record(record));
        } else {
            // The screenshot was removed outside the app: drop the stale DB
            // row and leftover thumbnail so the list stays in sync with disk.
            let _ = db.delete_screenshot_row(&record.id);
            if let Some(thumb) = &record.thumbnail_path {
                let thumb_path = std::path::Path::new(thumb);
                if thumb_path.exists() {
                    let _ = std::fs::remove_file(thumb_path);
                }
            }
        }
    }
    Ok(alive)
}

pub fn get_image_data_url(app: &AppHandle, id: &str) -> AppResult<String> {
    let state = app.state::<AppState>();
    let record = state
        .db
        .get_screenshot(id)?
        .ok_or_else(|| AppError::msg("截图记录不存在，可能已被删除"))?;
    let bytes = std::fs::read(&record.file_path).map_err(|e| AppError::msg(format!("读取截图文件失败：{e}")))?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn decode_data_url(input: &str) -> AppResult<Vec<u8>> {
    let payload = input.split_once(',').map(|(_, data)| data).unwrap_or(input);
    base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|error| AppError::msg(format!("图片数据解码失败：{error}")))
}

pub fn update_existing_image(app: &AppHandle, id: &str, png_base64: &str) -> AppResult<ScreenshotView> {
    let state = app.state::<AppState>();
    let record = state
        .db
        .get_screenshot(id)?
        .ok_or_else(|| AppError::msg("截图记录不存在，可能已被删除"))?;
    let bytes = decode_data_url(png_base64)?;
    let decoded = image::load_from_memory(&bytes).map_err(|error| AppError::msg(format!("无效的图片数据：{error}")))?;
    let img = decoded.to_rgba8();
    let png = png_bytes_from_image(&img)?;
    std::fs::write(&record.file_path, &png)?;
    let thumbnail_path = save_thumbnail_for(&state, &record.id, &img).ok().flatten();
    let thumb_str = thumbnail_path.as_ref().map(|p| p.to_string_lossy().into_owned());
    state.db.update_screenshot_meta(&record.id, img.width(), img.height(), png.len() as u64, thumb_str.as_deref())?;
    let mut updated = record;
    updated.width = img.width();
    updated.height = img.height();
    updated.file_size = png.len() as u64;
    updated.thumbnail_path = thumb_str;
    Ok(ScreenshotView::from_record(updated))
}

pub fn save_png_base64_as_new(app: &AppHandle, png_base64: &str) -> AppResult<ScreenshotView> {
    let bytes = decode_data_url(png_base64)?;
    let decoded = image::load_from_memory(&bytes).map_err(|error| AppError::msg(format!("无效的图片数据：{error}")))?;
    let img = decoded.to_rgba8();
    let raw = RawImage { width: img.width(), height: img.height(), rgba: img.into_raw() };
    let (view, _) = save_raw_image(app, &raw, "screenshot")?;
    Ok(view)
}

#[cfg(target_os = "windows")]
fn write_dib_to_clipboard(width: u32, height: u32, rgba: &[u8]) -> AppResult<()> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return Err(AppError::msg("无效的图片数据"));
    }
    let data_size = w * h * 4;
    let total = 40 + data_size;
    let mut dib = vec![0u8; total];
    dib[0..4].copy_from_slice(&40u32.to_le_bytes());
    dib[4..8].copy_from_slice(&(w as i32).to_le_bytes());
    let bh = height as i32;
    dib[8..12].copy_from_slice(&bh.to_le_bytes());
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&32u16.to_le_bytes());
    dib[16..20].copy_from_slice(&0u32.to_le_bytes());
    dib[20..24].copy_from_slice(&(data_size as u32).to_le_bytes());
    for y in 0..h {
        let src_y = h - 1 - y;
        let src_row = src_y * w * 4;
        let dst_row = 40 + y * w * 4;
        for x in 0..w {
            let s = src_row + x * 4;
            let d = dst_row + x * 4;
            dib[d] = rgba[s + 2];
            dib[d + 1] = rgba[s + 1];
            dib[d + 2] = rgba[s];
            dib[d + 3] = 255;
        }
    }
    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !opened {
            return Err(AppError::msg("剪贴板正被其他程序占用，请稍后重试"));
        }
        let result = (|| -> windows::core::Result<()> {
            EmptyClipboard()?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE, total)?;
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                let _ = GlobalFree(Some(hmem));
                return Err(windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY));
            }
            std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr as *mut u8, total);
            let _ = GlobalUnlock(hmem);
            if SetClipboardData(8, Some(HANDLE(hmem.0))).is_err() {
                let _ = GlobalFree(Some(HGLOBAL(hmem.0)));
                return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        result.map_err(|error| AppError::msg(format!("写入剪贴板失败：{error}")))
    }
}

#[cfg(not(target_os = "windows"))]
fn write_dib_to_clipboard(_width: u32, _height: u32, _rgba: &[u8]) -> AppResult<()> {
    Err(AppError::Unsupported("当前平台暂不支持复制图片".into()))
}

pub fn copy_png_base64_to_clipboard(png_base64: &str) -> AppResult<()> {
    let bytes = decode_data_url(png_base64)?;
    let decoded = image::load_from_memory(&bytes).map_err(|error| AppError::msg(format!("无效的图片数据：{error}")))?;
    let img = decoded.to_rgba8();
    let (width, height) = img.dimensions();
    write_dib_to_clipboard(width, height, img.as_raw())
}

pub fn delete_record(app: &AppHandle, id: &str) -> AppResult<()> {
    let state = app.state::<AppState>();
    let record = state
        .db
        .delete_screenshot_row(id)?
        .ok_or_else(|| AppError::msg("截图记录不存在，可能已被删除"))?;
    let _ = std::fs::remove_file(&record.file_path);
    if let Some(thumb) = &record.thumbnail_path {
        let _ = std::fs::remove_file(thumb);
    }
    Ok(())
}

pub fn get_record(app: &AppHandle, id: &str) -> AppResult<ScreenshotRecord> {
    app.state::<AppState>()
        .db
        .get_screenshot(id)?
        .ok_or_else(|| AppError::msg("截图记录不存在，可能已被删除"))
}

pub fn trigger_region_screenshot(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        if let Err(error) = windowing::open_screenshot_region_selector(&app, None, 0, true) {
            tracing::warn!("shortcut region screenshot failed: {error}");
        }
    });
}

pub fn trigger_fullscreen_screenshot(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let req = TakeScreenshotRequest { include_cursor: true, ..Default::default() };
        if let Err(error) = take_screenshot_blocking(&app, &req) {
            tracing::warn!("shortcut fullscreen screenshot failed: {error}");
            windowing::restore_main_after_screenshot(&app);
            emit(
                &app,
                EVENT_ERROR,
                ErrorEvent { code: "screenshot-error".into(), message: error.to_string() },
            );
        }
    });
}

/// Shortcut entry for long screenshots: jump straight into region selection;
/// once framed, capture starts immediately without returning to the main UI.
pub fn trigger_long_screenshot(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        if let Err(error) = windowing::open_long_region_selector(&app, None) {
            tracing::warn!("shortcut long screenshot failed: {error}");
            windowing::restore_main_after_screenshot(&app);
            emit(
                &app,
                EVENT_ERROR,
                ErrorEvent { code: "screenshot-error".into(), message: error.to_string() },
            );
        }
    });
}

/// Unified smart screenshot shortcut (ordinary screenshots): hover a window and
/// click to capture it, hover desktop and click for fullscreen, or drag to
/// select a custom region.
pub fn trigger_smart_screenshot(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        if let Err(error) = windowing::open_screenshot_picker(&app, None, 0, true) {
            tracing::warn!("shortcut smart screenshot failed: {error}");
            windowing::restore_main_after_screenshot(&app);
            emit(
                &app,
                EVENT_ERROR,
                ErrorEvent { code: "screenshot-error".into(), message: error.to_string() },
            );
        }
    });
}
