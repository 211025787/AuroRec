//! Window lifecycle helpers: main window, floating recording toolbar and the
//! region selection overlay.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::error::{AppError, AppResult};
use crate::platform;
use crate::config::{RecordingPrefs, RegionRect};
use crate::state::{
    AppState, EditorWindowRestore, LongMaskContext, RegionPurpose, RegionSelectorContext, ScreenshotPickerContext,
};


/// Chromium/WebView2 switches tuned to reduce memory footprint while keeping
/// hardware compositing (GPU runs inside the browser process -> one less process).
const WEBVIEW_MEMORY_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,msEdgeOnRamp,msEdgeFRE,CalculateNativeWinOcclusion --in-process-gpu --disable-background-networking --disable-component-update --disable-extensions --disable-sync --disable-breakpad --disable-crash-reporter --renderer-process-limit=1 --process-per-site --js-flags=--max-old-space-size=64";

pub const MAIN_LABEL: &str = "main";
pub const TOOLBAR_LABEL: &str = "toolbar";
pub const REGION_SELECTOR_LABEL: &str = "region-select";
pub const SHOT_OVERLAY_LABEL: &str = "shot-overlay";
pub const SCREENSHOT_PICKER_LABEL: &str = "shot-picker";
pub const LONG_MASK_LABEL: &str = "long-mask";
pub const LONG_PREVIEW_LABEL: &str = "long-preview";
pub const IMMERSIVE_LABEL: &str = "shot-immersive";
pub const WATERMARK_LABEL: &str = "watermark-overlay";
pub const ANNOTATE_LABEL: &str = "annotate";

const LONG_PREVIEW_WIDTH: f64 = 236.0;
const LONG_PREVIEW_HEIGHT: f64 = 500.0;
// QA toggle: keep false only for visual verification; final build uses true.
const EXCLUDE_LONG_PREVIEW_FROM_CAPTURE: bool = true;

const SHOT_OVERLAY_WIDTH: f64 = 360.0;
const SHOT_OVERLAY_HEIGHT: f64 = 64.0;

/// Floating toolbar window logical size (capsule + 2px transparent edge).
/// The toolbar window keeps its full expanded width at all times so expanding
/// and collapsing is a pure GPU/CSS animation with zero window resizes. The
/// collapsed transparent left area passes mouse input through via a watcher.
const TOOLBAR_WIDTH: f64 = 536.0;
const TOOLBAR_FALLBACK_CONTENT_WIDTH: f64 = 200.0;
const TOOLBAR_HEIGHT: f64 = 40.0;
/// Gap from the primary monitor's right edge and bottom edge (above taskbar).
const TOOLBAR_RIGHT_MARGIN: f64 = 16.0;
const TOOLBAR_BOTTOM_MARGIN: f64 = 64.0;


/// Remember whether the main window was open before a screenshot session, so
/// finishing/cancelling the screenshot only returns to it when it was already open.
pub fn capture_main_visibility(app: &AppHandle) {
    let visible = app
        .get_webview_window(MAIN_LABEL)
        .map(|window| {
            window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false)
        })
        .unwrap_or(false);
    if let Some(state) = app.try_state::<AppState>() {
        state.restore_main_after_screenshot.store(visible, Ordering::Relaxed);
    }
}

pub fn set_restore_main_after_screenshot(app: &AppHandle, restore: bool) {
    if let Some(state) = app.try_state::<AppState>() {
        state.restore_main_after_screenshot.store(restore, Ordering::Relaxed);
    }
}

/// Show the main window only if it was already open before the screenshot.
pub fn restore_main_after_screenshot(_app: &AppHandle) {
    // Screenshot editing no longer re-opens the main window automatically.
    // The main window stays hidden until the user opens it from the tray or
    // the "show main window" hotkey, avoiding unwanted window pops after
    // completing a screenshot / long screenshot.
}


/// Create the main application window in code so initial visibility can be
/// controlled (hidden when auto-started by Windows).
pub fn create_main_window(app: &AppHandle, visible: bool) -> AppResult<()> {
    if app.get_webview_window(MAIN_LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .inner_size(960.0, 680.0)
        .min_inner_size(760.0, 560.0)
        .center()
        // Keep the native resizable style so Windows draws the proper rounded
        // corners and DWM shadow (without WS_THICKFRAME the hidden shadow
        // insets render as a thick black border). User resizing/maximizing is
        // blocked by the Win32 subclass below instead.
        .resizable(true)
        .maximizable(false)
        .decorations(false)
        .shadow(true)
        .visible(visible)
        .build()?;
    lock_fixed_size_window(&window);
    if visible {
        let _ = window.set_focus();
    }
    Ok(())
}

/// Keep the main window visually framed (rounded corners + native shadow) while
/// prohibiting user resizing and maximizing from Win32 hit-testing / system commands.
#[cfg(target_os = "windows")]
fn lock_fixed_size_window(window: &WebviewWindow) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, FindWindowExW};

    unsafe extern "system" fn main_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        const WM_NCHITTEST: u32 = 0x0084;
        const WM_NCLBUTTONDOWN: u32 = 0x00A1;
        const WM_NCLBUTTONDBLCLK: u32 = 0x00A3;
        const WM_SYSCOMMAND: u32 = 0x0112;
        const HTCLIENT: isize = 1;
        const RESIZE_HITS: std::ops::RangeInclusive<u32> = 10..=17; // HTLEFT..HTBOTTOMRIGHT
        unsafe {
            match msg {
                WM_NCHITTEST => {
                    let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                    if RESIZE_HITS.contains(&(result.0 as u32)) {
                        return LRESULT(HTCLIENT);
                    }
                    result
                }
                WM_NCLBUTTONDOWN => {
                    let hit = wparam.0 as u32;
                    if RESIZE_HITS.contains(&hit) {
                        return LRESULT(0);
                    }
                    DefSubclassProc(hwnd, msg, wparam, lparam)
                }
                WM_NCLBUTTONDBLCLK => {
                    if wparam.0 as u32 == 2 {
                        return LRESULT(0);
                    }
                    DefSubclassProc(hwnd, msg, wparam, lparam)
                }
                WM_SYSCOMMAND => {
                    let cmd = (wparam.0 & 0xFFF0) as u32;
                    if cmd == 0xF000 || cmd == 0xF030 {
                        return LRESULT(0);
                    }
                    DefSubclassProc(hwnd, msg, wparam, lparam)
                }
                _ => DefSubclassProc(hwnd, msg, wparam, lparam),
            }
        }
    }

    if let Ok(handle) = window.hwnd() {
        let hwnd = HWND(handle.0);
        unsafe {
            // Remove Tauri's drag-resize border helper child window so edges do
            // not show resize cursors or initiate resizing.
            let class = HSTRING::from("TAURI_DRAG_RESIZE_BORDERS");
            let name = HSTRING::from("TAURI_DRAG_RESIZE_WINDOW");
            if let Ok(child) = FindWindowExW(Some(hwnd), None, &class, &name) {
                let _ = DestroyWindow(child);
            }
            let _ = SetWindowSubclass(hwnd, Some(main_subclass_proc), 1, 0);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn lock_fixed_size_window(_window: &WebviewWindow) {}

pub fn show_main_window(app: &AppHandle) {
    if app.get_webview_window(MAIN_LABEL).is_none() {
        let _ = create_main_window(app, true);
    }
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Remembers whether the main window was maximized/fullscreen before entering
/// the screenshot viewer's monitor-sized screen.
static VIEWER_WINDOW_RESTORE: std::sync::Mutex<Option<(bool, bool)>> = std::sync::Mutex::new(None);

/// Expand the main window to cover the whole monitor while the screenshot
/// viewer is open, so the viewer dialog / fullscreen mode uses the entire
/// computer screen instead of being limited to the normal app window.
pub fn enter_viewer_fullscreen(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    let was_maximized = window.is_maximized().unwrap_or(false);
    let was_fullscreen = window.is_fullscreen().unwrap_or(false);
    if let Ok(mut guard) = VIEWER_WINDOW_RESTORE.lock() {
        if guard.is_none() {
            *guard = Some((was_maximized, was_fullscreen));
        }
    }
    if was_fullscreen {
        return;
    }
    if was_maximized {
        let _ = window.unmaximize();
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    let _ = window.set_fullscreen(true);
    let _ = window.set_focus();
}

/// Restore the main window to its normal size after the screenshot viewer closes.
pub fn leave_viewer_fullscreen(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    let restore = VIEWER_WINDOW_RESTORE.lock().ok().and_then(|mut guard| guard.take());
    let (was_maximized, was_fullscreen) = restore.unwrap_or((false, false));
    if was_fullscreen {
        return;
    }
    let _ = window.set_fullscreen(false);
    if was_maximized {
        std::thread::sleep(std::time::Duration::from_millis(35));
        let _ = window.maximize();
    }
}

/// Send the app to the system tray and release all WebView memory: destroy the
/// main window and idle auxiliary windows, then recreate the main window lazily
/// when the user reopens it from the tray / hotkey.
pub fn close_main_to_tray(app: &AppHandle) {
    let busy = app
        .try_state::<AppState>()
        .map(|state| state.manager.is_busy())
        .unwrap_or(false);
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.destroy();
    }
    destroy_auxiliary_windows(app, busy);
}

/// Destroy auxiliary WebView windows to free memory. While recording, the
/// floating toolbar window is kept alive.
pub fn destroy_auxiliary_windows(app: &AppHandle, keep_toolbar: bool) {
    let labels: &[&str] = &[
        SHOT_OVERLAY_LABEL,
        LONG_PREVIEW_LABEL,
        LONG_MASK_LABEL,
        IMMERSIVE_LABEL,
        SCREENSHOT_PICKER_LABEL,
        REGION_SELECTOR_LABEL,
        ANNOTATE_LABEL,
    ];
    if !keep_toolbar {
        stop_toolbar_watcher();
        if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
            let _ = toolbar.destroy();
        }
    }
    for label in labels {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.destroy();
        }
    }
    close_all_camera_windows(app);
    hide_watermark_window(app);
    if let Some(state) = app.try_state::<AppState>() {
        *state.region_selector.lock() = None;
        *state.screenshot_picker.lock() = None;
        *state.long_mask.lock() = None;
        *state.long_preview.lock() = None;
        *state.immersive.lock() = None;
        *state.overlay_state.lock() = None;
    }
}

fn normalize_watermark_rotation(rotation: f64) -> f64 {
    if !rotation.is_finite() {
        return 0.0;
    }
    let mut value = rotation.rem_euclid(360.0);
    if value > 180.0 {
        value -= 360.0;
    }
    value
}

fn watermark_base_size(prefs: &RecordingPrefs) -> (f64, f64) {
    if prefs.watermark_type == "draw" {
        let (width, height) = if prefs.watermark_draw.is_empty() {
            (180.0, 80.0)
        } else {
            (240.0, 96.0)
        };
        return (width + 56.0, height + 64.0);
    }
    if prefs.watermark_type == "image" {
        let width = if prefs.watermark_image.is_empty() {
            180.0
        } else {
            prefs.watermark_image_width.clamp(32.0, 900.0)
        };
        let height = if prefs.watermark_image.is_empty() {
            80.0
        } else {
            prefs.watermark_image_height.clamp(24.0, 700.0)
        };
        return (width + 56.0, height + 64.0);
    }
    let font_size = prefs.watermark_font_size.clamp(8.0, 160.0) as f64;
    let mut text_w = 0.0;
    for ch in prefs.watermark_text.trim().chars() {
        text_w += if ch.is_ascii() { font_size * 0.62 } else { font_size * 1.02 };
    }
    let base_w = text_w.max(font_size * 2.0) + 64.0;
    let base_h = font_size * 1.7 + 64.0;
    (base_w, base_h)
}

fn watermark_rotated_size(base_w: f64, base_h: f64, rotation_deg: f64) -> (f64, f64) {
    let rad = rotation_deg.to_radians();
    let c = rad.cos().abs();
    let s = rad.sin().abs();
    ((base_w * c + base_h * s).ceil(), (base_w * s + base_h * c).ceil())
}

fn watermark_pixel_bounds(monitor: &platform::MonitorInfo, prefs: &RecordingPrefs) -> (f64, f64, i32, i32, i32, i32) {
    let scale = monitor.scale_factor.max(0.5);
    let rotation = normalize_watermark_rotation(prefs.watermark_rotation);
    let (base_w, base_h) = watermark_base_size(prefs);
    let (logical_w, logical_h) = watermark_rotated_size(base_w, base_h, rotation);
    let physical_w = (logical_w * scale).round().clamp(80.0, 1800.0) as i32;
    let physical_h = (logical_h * scale).round().clamp(60.0, 1400.0) as i32;
    let center_x = monitor.x as f64 + monitor.width as f64 * prefs.watermark_x.clamp(0.0, 1.0);
    let center_y = monitor.y as f64 + monitor.height as f64 * prefs.watermark_y.clamp(0.0, 1.0);
    let half_w = physical_w as f64 / 2.0;
    let half_h = physical_h as f64 / 2.0;
    let min_cx = monitor.x as f64 + half_w;
    let max_cx = (monitor.x as f64 + monitor.width as f64 - half_w).max(min_cx);
    let min_cy = monitor.y as f64 + half_h;
    let max_cy = (monitor.y as f64 + monitor.height as f64 - half_h).max(min_cy);
    let cx = center_x.clamp(min_cx, max_cx);
    let cy = center_y.clamp(min_cy, max_cy);
    (cx, cy, physical_w, physical_h, (cx - half_w).round() as i32, (cy - half_h).round() as i32)
}

static WATERMARK_WATCHER_STOP: std::sync::Mutex<Option<Arc<std::sync::atomic::AtomicBool>>> =
    std::sync::Mutex::new(None);
static WATERMARK_HOLD_INTERACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn stop_watermark_watcher() {
    if let Ok(mut guard) = WATERMARK_WATCHER_STOP.lock() {
        if let Some(stop) = guard.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
    WATERMARK_HOLD_INTERACTIVE.store(false, Ordering::Relaxed);
}

fn watermark_hit_test(
    prefs: &RecordingPrefs,
    rotation: f64,
    scale: f64,
    wx: f64,
    wy: f64,
    ww: f64,
    wh: f64,
    cx: f64,
    cy: f64,
) -> bool {
    let scale = scale.max(0.5);
    let center_x = wx + ww / 2.0;
    let center_y = wy + wh / 2.0;
    let dx = (cx - center_x) / scale;
    let dy = (cy - center_y) / scale;
    let rad = rotation.to_radians();
    let (sin_r, cos_r) = rad.sin_cos();
    let lx = dx * cos_r + dy * sin_r;
    let ly = -dx * sin_r + dy * cos_r;
    let (stage_w, stage_h) = if prefs.watermark_type == "image" {
        if prefs.watermark_image.is_empty() {
            (110.0, 34.0)
        } else {
            (prefs.watermark_image_width.clamp(32.0, 900.0), prefs.watermark_image_height.clamp(24.0, 700.0))
        }
    } else if prefs.watermark_type == "draw" {
        if prefs.watermark_draw.is_empty() {
            (110.0, 34.0)
        } else {
            (240.0, 96.0)
        }
    } else {
        let fs = prefs.watermark_font_size.clamp(8.0, 160.0) as f64;
        let text = if prefs.watermark_text.trim().is_empty() { "AuroRec" } else { prefs.watermark_text.trim() };
        let mut text_w = 0.0;
        for ch in text.chars() {
            text_w += if ch.is_ascii() { fs * 0.62 } else { fs * 1.02 };
        }
        (text_w.max(fs * 2.0) + 28.0, fs * 1.3 + 16.0)
    };
    let pad = 8.0;
    if lx.abs() <= stage_w / 2.0 + pad && ly.abs() <= stage_h / 2.0 + pad {
        return true;
    }
    let handle_x = stage_w / 2.0 + 3.0;
    let handle_y = -stage_h / 2.0 - 15.0;
    let hdx = lx - handle_x;
    let hdy = ly - handle_y;
    hdx * hdx + hdy * hdy <= 24.0 * 24.0
}

fn start_watermark_watcher(app: &AppHandle) {
    stop_watermark_watcher();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Ok(mut guard) = WATERMARK_WATCHER_STOP.lock() {
        *guard = Some(stop.clone());
    }
    let app_clone = app.clone();
    let _ = std::thread::Builder::new()
        .name("aurorec-watermark-input".into())
        .spawn(move || {
            let mut last_ignore = true;
            while !stop.load(Ordering::Relaxed) {
                let Some(window) = app_clone.get_webview_window(WATERMARK_LABEL) else {
                    break;
                };
                let hold = WATERMARK_HOLD_INTERACTIVE.load(Ordering::Relaxed);
                let inside = if hold {
                    true
                } else {
                    (|| -> Option<bool> {
                        let state = app_clone.try_state::<AppState>()?;
                        let ctx = state.watermark.lock().clone()?;
                        let prefs = state.settings.read().recording.clone();
                        let hwnd = window.hwnd().ok()?;
                        let (wx, wy, ww, wh) = platform::window_outer_rect(hwnd.0 as isize as i64)?;
                        let (cx, cy) = platform::cursor_position()?;
                        Some(watermark_hit_test(
                            &prefs,
                            ctx.rotation,
                            ctx.scale_factor,
                            wx as f64,
                            wy as f64,
                            ww as f64,
                            wh as f64,
                            cx as f64,
                            cy as f64,
                        ))
                    })()
                    .unwrap_or(false)
                };
                let ignore = !inside;
                if ignore != last_ignore {
                    last_ignore = ignore;
                    let _ = window.set_ignore_cursor_events(ignore);
                }
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
        });
}

pub fn set_watermark_interactive(active: bool) {
    WATERMARK_HOLD_INTERACTIVE.store(active, Ordering::Relaxed);
}

/// Ensure the floating watermark window matches the current watermark settings.
/// If the window already exists (live preview or active recording), it is kept
/// alive and only resized around its current center; otherwise it is created at
/// the saved normalized position. The window is intentionally NOT excluded from
/// capture so the watermark appears in fullscreen/region recordings.
pub fn ensure_watermark_window(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let prefs = state.settings.read().recording.clone();
    if !prefs.watermark_enabled {
        hide_watermark_window(app);
        return false;
    }
    let monitor = platform::find_monitor(prefs.monitor_id.as_deref()).or_else(|| platform::find_monitor(None));
    let Some(monitor) = monitor else {
        return false;
    };
    if let Some(window) = app.get_webview_window(WATERMARK_LABEL) {
        let rotation = state
            .watermark
            .lock()
            .as_ref()
            .map(|ctx| ctx.rotation)
            .unwrap_or(prefs.watermark_rotation);
        let scale = monitor.scale_factor.max(0.5);
        let (base_w, base_h) = watermark_base_size(&prefs);
        let (logical_w, logical_h) = watermark_rotated_size(base_w, base_h, rotation);
        let physical_w = ((logical_w * scale).round() as u32).clamp(80, 1800);
        let physical_h = ((logical_h * scale).round() as u32).clamp(60, 1400);
        let (old_pos, old_size) = match (window.outer_position(), window.inner_size()) {
            (Ok(pos), Ok(size)) => (pos, size),
            _ => return true,
        };
        // Keep the current center; only resize if needed.
        if old_size.width != physical_w || old_size.height != physical_h {
            let center_x = old_pos.x as f64 + old_size.width as f64 / 2.0;
            let center_y = old_pos.y as f64 + old_size.height as f64 / 2.0;
            let half_w = physical_w as f64 / 2.0;
            let half_h = physical_h as f64 / 2.0;
            let min_cx = monitor.x as f64 + half_w;
            let max_cx = (monitor.x as f64 + monitor.width as f64 - half_w).max(min_cx);
            let min_cy = monitor.y as f64 + half_h;
            let max_cy = (monitor.y as f64 + monitor.height as f64 - half_h).max(min_cy);
            let cx = center_x.clamp(min_cx, max_cx);
            let cy = center_y.clamp(min_cy, max_cy);
            let _ = window.set_size(PhysicalSize::new(physical_w, physical_h));
            let _ = window.set_position(PhysicalPosition::new((cx - half_w).round() as i32, (cy - half_h).round() as i32));
        }
        if let Some(ctx) = state.watermark.lock().as_mut() {
            ctx.rotation = rotation;
            ctx.scale_factor = scale;
            ctx.monitor_x = monitor.x;
            ctx.monitor_y = monitor.y;
            ctx.monitor_width = monitor.width;
            ctx.monitor_height = monitor.height;
        } else {
            *state.watermark.lock() = Some(crate::state::WatermarkContext {
                rotation,
                scale_factor: scale,
                monitor_x: monitor.x,
                monitor_y: monitor.y,
                monitor_width: monitor.width,
                monitor_height: monitor.height,
            });
        }
        if !window.is_visible().unwrap_or(false) {
            let _ = window.show();
        }
        let watcher_missing = WATERMARK_WATCHER_STOP.lock().map(|guard| guard.is_none()).unwrap_or(true);
        if watcher_missing {
            let _ = window.set_ignore_cursor_events(true);
            start_watermark_watcher(app);
        }
        return true;
    }
    let (cx, cy, physical_w, physical_h, x, y) = watermark_pixel_bounds(&monitor, &prefs);
    let _ = (cx, cy);
    let scale = monitor.scale_factor.max(0.5);
    *state.watermark.lock() = Some(crate::state::WatermarkContext {
        rotation: normalize_watermark_rotation(prefs.watermark_rotation),
        scale_factor: scale,
        monitor_x: monitor.x,
        monitor_y: monitor.y,
        monitor_width: monitor.width,
        monitor_height: monitor.height,
    });
    let builder = WebviewWindowBuilder::new(app, WATERMARK_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 水印")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .inner_size(physical_w as f64 / scale, physical_h as f64 / scale)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false);
    match builder.build() {
        Ok(window) => {
            let _ = window.set_position(PhysicalPosition::new(x, y));
            let _ = window.show();
            let _ = window.set_ignore_cursor_events(true);
            start_watermark_watcher(app);
            true
        }
        Err(error) => {
            tracing::warn!("failed to create watermark overlay window: {error}");
            *state.watermark.lock() = None;
            false
        }
    }
}

pub fn hide_watermark_window(app: &AppHandle) {
    stop_watermark_watcher();
    if let Some(window) = app.get_webview_window(WATERMARK_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.watermark.lock() = None;
    }
}

/// Live rotation update: keeps the window center fixed and resizes the
/// transparent overlay to the rotated bounding box so the watermark never clips.
pub fn update_watermark_rotation(app: &AppHandle, rotation_deg: f64) {
    let Some(window) = app.get_webview_window(WATERMARK_LABEL) else {
        return;
    };
    let rotation = normalize_watermark_rotation(rotation_deg);
    let (prefs, ctx_opt) = {
        let state = app.state::<AppState>();
        let prefs = state.settings.read().recording.clone();
        let ctx = state.watermark.lock().clone();
        (prefs, ctx)
    };
    let Some(mut ctx) = ctx_opt else {
        return;
    };
    let Ok(old_pos) = window.outer_position() else {
        return;
    };
    let Ok(old_size) = window.inner_size() else {
        return;
    };
    let center_x = old_pos.x as f64 + old_size.width as f64 / 2.0;
    let center_y = old_pos.y as f64 + old_size.height as f64 / 2.0;
    let scale = ctx.scale_factor.max(0.5);
    let (base_w, base_h) = watermark_base_size(&prefs);
    let (logical_w, logical_h) = watermark_rotated_size(base_w, base_h, rotation);
    let physical_w = (logical_w * scale).round().clamp(80.0, 1800.0) as u32;
    let physical_h = (logical_h * scale).round().clamp(60.0, 1400.0) as u32;
    let half_w = physical_w as f64 / 2.0;
    let half_h = physical_h as f64 / 2.0;
    let min_cx = ctx.monitor_x as f64 + half_w;
    let max_cx = (ctx.monitor_x as f64 + ctx.monitor_width as f64 - half_w).max(min_cx);
    let min_cy = ctx.monitor_y as f64 + half_h;
    let max_cy = (ctx.monitor_y as f64 + ctx.monitor_height as f64 - half_h).max(min_cy);
    let cx = center_x.clamp(min_cx, max_cx);
    let cy = center_y.clamp(min_cy, max_cy);
    let _ = window.set_size(PhysicalSize::new(physical_w, physical_h));
    let _ = window.set_position(PhysicalPosition::new((cx - half_w).round() as i32, (cy - half_h).round() as i32));
    ctx.rotation = rotation;
    if let Some(ctx_ref) = app.state::<AppState>().watermark.lock().as_mut() {
        *ctx_ref = ctx;
    }
}

/// Persist the watermark's normalized center position and (optionally) rotation
/// into recording settings after the user drags / rotates the overlay.
pub fn save_watermark_geometry(app: &AppHandle, rotation: Option<f64>) -> AppResult<()> {
    let Some(window) = app.get_webview_window(WATERMARK_LABEL) else {
        return Ok(());
    };
    let state = app.state::<AppState>();
    let Some(mut ctx) = state.watermark.lock().clone() else {
        return Ok(());
    };
    let Ok(pos) = window.outer_position() else {
        return Ok(());
    };
    let Ok(size) = window.inner_size() else {
        return Ok(());
    };
    let center_x = pos.x as f64 + size.width as f64 / 2.0;
    let center_y = pos.y as f64 + size.height as f64 / 2.0;
    let nx = ((center_x - ctx.monitor_x as f64) / ctx.monitor_width.max(1) as f64).clamp(0.0, 1.0);
    let ny = ((center_y - ctx.monitor_y as f64) / ctx.monitor_height.max(1) as f64).clamp(0.0, 1.0);
    if let Some(rot) = rotation {
        ctx.rotation = normalize_watermark_rotation(rot);
    }
    let updated = {
        let mut settings = state.settings.write();
        settings.recording.watermark_x = nx;
        settings.recording.watermark_y = ny;
        settings.recording.watermark_rotation = ctx.rotation;
        settings.normalize();
        settings.clone()
    };
    crate::commands::settings::persist_settings(&state, &updated)?;
    crate::core::event_manager::emit_settings_changed(app, &updated);
    if let Some(ctx_ref) = state.watermark.lock().as_mut() {
        ctx_ref.rotation = ctx.rotation;
    }
    Ok(())
}

/// Close every floating camera preview window and release their device state.
pub fn close_all_camera_windows(app: &AppHandle) {
    let labels: Vec<String> = app
        .webview_windows()
        .keys()
        .filter(|label| label.starts_with("camera-"))
        .cloned()
        .collect();
    for label in labels {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = window.destroy();
        }
    }
    if let Some(state) = app.try_state::<AppState>() {
        state.camera_previews.lock().clear();
    }
}

/// Create one frameless floating camera preview window (draggable/resizable by
/// the frontend). Camera windows are intentionally NOT excluded from capture,
/// so the camera overlay appears in screen recordings like other visible apps.
pub fn create_camera_window(app: &AppHandle, label: &str, name: &str, index: usize) -> AppResult<()> {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.set_title(&format!("摄像头 · {name}"));
        if !window.is_visible().unwrap_or(false) {
            let _ = window.show();
        }
        return Ok(());
    }
    let monitor = platform::find_monitor(None);
    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title(format!("摄像头 · {name}"))
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .inner_size(320.0, 240.0)
        .min_inner_size(160.0, 120.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .focused(false)
        .visible(false);
    if let Some(monitor) = &monitor {
        let scale = monitor.scale_factor.max(0.5);
        let width = 320.0 * scale;
        let height = 240.0 * scale;
        let margin = 24.0 * scale;
        let step = 28.0 * scale;
        let max_x = monitor.x as f64 + monitor.width as f64 - width - margin;
        let max_y = monitor.y as f64 + monitor.height as f64 - height - margin;
        let px = (max_x - index as f64 * step).max(monitor.x as f64 + margin);
        let py = (max_y - index as f64 * step).max(monitor.y as f64 + margin);
        builder = builder.position(px / scale, py / scale);
    }
    let window = builder.build()?;
    let _ = window.show();
    Ok(())
}

pub fn hide_main_window(app: &AppHandle) {
    // Destroy the main WebView while capturing so no background memory lingers;
    // the main window is not auto-restored after editing (reopen from tray).
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.destroy();
    }
}

/// Auxiliary windows (toolbar / region overlay) are hidden from screen capture
/// with `WDA_EXCLUDEFROMCAPTURE` so they never leak into recordings.
const EXCLUDE_AUX_FROM_CAPTURE: bool = true;

/// Exclude an auxiliary window from screen captures (WDA_EXCLUDEFROMCAPTURE).
fn exclude_window(window: &WebviewWindow) {
    if !EXCLUDE_AUX_FROM_CAPTURE {
        return;
    }
    #[cfg(target_os = "windows")]
    if let Ok(hwnd) = window.hwnd() {
        floor_exclude(hwnd.0 as isize);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
    }
}

#[cfg(target_os = "windows")]
fn floor_exclude(hwnd: isize) {
    if !platform::exclude_from_capture(hwnd) {
        tracing::warn!("could not exclude window {hwnd} from screen capture");
    }
}

/// Create the hidden floating toolbar window at application start.
pub fn setup_toolbar(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window(TOOLBAR_LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, TOOLBAR_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 录制控制")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .inner_size(TOOLBAR_WIDTH, TOOLBAR_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()?;

    if let Ok(Some(monitor)) = app.primary_monitor() {
        let scale = monitor.scale_factor();
        let size = monitor.size();
        let position = monitor.position();
        let width = TOOLBAR_WIDTH * scale;
        let height = TOOLBAR_HEIGHT * scale;
        let x = position.x as f64 + size.width as f64 - width - TOOLBAR_RIGHT_MARGIN * scale;
        let y = position.y as f64 + size.height as f64 - height - TOOLBAR_BOTTOM_MARGIN * scale;
        let _ = window.set_position(PhysicalPosition::new(
            x.round().max(position.x as f64) as i32,
            y.round().max(position.y as f64) as i32,
        ));
    }
    exclude_window(&window);
    Ok(())
}

/// Create the hidden floating overlay used for delay countdowns and long
/// screenshot progress (excluded from screen capture like the toolbar).
pub fn setup_shot_overlay(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window(SHOT_OVERLAY_LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, SHOT_OVERLAY_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 截图状态")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .inner_size(SHOT_OVERLAY_WIDTH, SHOT_OVERLAY_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()?;
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let scale = monitor.scale_factor();
        let size = monitor.size();
        let position = monitor.position();
        let width = SHOT_OVERLAY_WIDTH * scale;
        let x = position.x as f64 + (size.width as f64 - width) / 2.0;
        let y = position.y as f64 + 56.0 * scale;
        let _ = window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    }
    exclude_window(&window);
    Ok(())
}

pub fn show_shot_overlay(app: &AppHandle) {
    if app.get_webview_window(SHOT_OVERLAY_LABEL).is_none() {
        if let Err(error) = setup_shot_overlay(app) {
            tracing::warn!("failed to create shot overlay window: {error}");
            return;
        }
    }
    if let Some(window) = app.get_webview_window(SHOT_OVERLAY_LABEL) {
        let _ = window.show();
    }
}

pub fn hide_shot_overlay(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SHOT_OVERLAY_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.overlay_state.lock() = None;
    }
    crate::core::event_manager::emit(app, "screenshot://overlay-reset", ());
}


/// Pre-create the hidden fullscreen smart screenshot picker window so shortcut
/// activation is seamless (no WebView creation / transparent flash).
pub fn setup_screenshot_picker(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window(SCREENSHOT_PICKER_LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, SCREENSHOT_PICKER_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 智能截图")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false)
        .build()?;
    exclude_window(&window);
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let size = monitor.size();
        let position = monitor.position();
        let _ = window.set_size(PhysicalSize::new(size.width.max(16), size.height.max(16)));
        let _ = window.set_position(PhysicalPosition::new(position.x, position.y));
    }
    Ok(())
}

/// Open the fullscreen smart screenshot picker overlay on the monitor under the
/// cursor (or the specified monitor).
pub fn open_screenshot_picker(
    app: &AppHandle,
    monitor_id: Option<&str>,
    delay_secs: u32,
    include_cursor: bool,
) -> AppResult<()> {
    let monitors = platform::enumerate_monitors();
    if monitors.is_empty() {
        return Err(AppError::msg("未找到可用的显示器"));
    }
    let picked = monitor_id.and_then(|id| monitors.iter().find(|m| m.id == id).cloned());
    let monitor = picked
        .or_else(|| {
            let (cx, cy) = platform::cursor_position()?;
            monitors
                .iter()
                .find(|m| cx >= m.x && cy >= m.y && cx < m.x + m.width as i32 && cy < m.y + m.height as i32)
                .cloned()
        })
        .unwrap_or_else(|| {
            monitors
                .iter()
                .find(|m| m.is_primary)
                .or_else(|| monitors.first())
                .cloned()
                .unwrap()
        });

    {
        let state = app.state::<AppState>();
        *state.screenshot_picker.lock() = Some(ScreenshotPickerContext {
            monitor_id: monitor.id.clone(),
            monitor_x: monitor.x,
            monitor_y: monitor.y,
            monitor_width: monitor.width,
            monitor_height: monitor.height,
            scale_factor: monitor.scale_factor,
            delay_secs,
            include_cursor,
        });
    }

    if app.get_webview_window(SCREENSHOT_PICKER_LABEL).is_none() {
        setup_screenshot_picker(app)?;
    }
    let window = app
        .get_webview_window(SCREENSHOT_PICKER_LABEL)
        .ok_or_else(|| AppError::msg("无法创建智能截图窗口"))?;
    capture_main_visibility(app);
    hide_main_window(app);
    let _ = window.set_position(PhysicalPosition::new(monitor.x, monitor.y));
    let _ = window.set_size(PhysicalSize::new(monitor.width.max(16), monitor.height.max(16)));
    crate::core::event_manager::emit(app, "screenshot://picker-open", ());
    std::thread::sleep(std::time::Duration::from_millis(40));
    window.show()?;
    let _ = window.set_focus();
    Ok(())
}

/// Bring the smart-picker (also the picker-hosted editor) window to the
/// foreground and give it keyboard focus.
pub fn focus_screenshot_picker_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SCREENSHOT_PICKER_LABEL) {
        if let Ok(handle) = window.hwnd() {
            platform::bring_window_to_front(handle.0 as isize as i64);
        }
        let _ = window.set_focus();
    }
}

/// Hide the smart picker window without emitting reset events or clearing state.
pub fn hide_screenshot_picker_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SCREENSHOT_PICKER_LABEL) {
        let _ = window.destroy();
    }
}

/// Close the smart screenshot picker overlay without changing main visibility.
pub fn close_screenshot_picker(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SCREENSHOT_PICKER_LABEL) {
        let _ = window.destroy();
    }
    crate::core::event_manager::emit(app, "screenshot://picker-reset", ());
    if let Some(state) = app.try_state::<AppState>() {
        *state.screenshot_picker.lock() = None;
    }
}



/// Dismiss whichever capture selector overlay is currently open (smart picker
/// or region selector). Called once the immersive editor has painted its image.
pub fn dismiss_capture_selectors(app: &AppHandle) {
    let state = app.state::<AppState>();
    let picker_active = state.screenshot_picker.lock().is_some();
    let selector_active = state.region_selector.lock().is_some();
    drop(state);
    if picker_active {
        close_screenshot_picker(app);
    }
    if selector_active {
        dismiss_region_selector(app);
    }
}

/// Create the hidden click-through mask window at startup so showing it during
/// a region long screenshot is instant (no WebView creation latency).
pub fn setup_long_mask(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window(LONG_MASK_LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, LONG_MASK_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 长截图选区")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false)
        .build()?;
    exclude_window(&window);
    let _ = window.set_ignore_cursor_events(true);
    Ok(())
}

/// Show the click-through fullscreen mask over the monitor while a region long
/// screenshot is active: everything outside the selected region is dimmed and
/// the selected region stays fully visible for manual scrolling.
fn set_long_mask_context(app: &AppHandle, monitor: &platform::MonitorInfo, region: RegionRect) {
    {
        let state = app.state::<AppState>();
        *state.long_mask.lock() = Some(LongMaskContext {
            monitor_id: monitor.id.clone(),
            monitor_x: monitor.x,
            monitor_y: monitor.y,
            monitor_width: monitor.width,
            monitor_height: monitor.height,
            scale_factor: monitor.scale_factor,
            region_x: region.x,
            region_y: region.y,
            region_width: region.width,
            region_height: region.height,
        });
    }
    crate::core::event_manager::emit(
        app,
        "screenshot://long-mask",
        serde_json::json!({
            "monitorId": monitor.id,
            "x": monitor.x,
            "y": monitor.y,
            "monitorWidth": monitor.width,
            "monitorHeight": monitor.height,
            "scaleFactor": monitor.scale_factor,
            "regionX": region.x,
            "regionY": region.y,
            "regionWidth": region.width,
            "regionHeight": region.height,
        }),
    );
}

/// Host the long-capture mask directly inside the already-visible region
/// selector window (in-place DOM swap), so there is no window show/hide flash.
pub fn show_long_mask_in_selector(app: &AppHandle, monitor_id: &str, region: RegionRect) -> bool {
    let Some(selector) = app.get_webview_window(REGION_SELECTOR_LABEL) else {
        return false;
    };
    let Some(monitor) = platform::find_monitor(Some(monitor_id)) else {
        return false;
    };
    let _ = selector.set_ignore_cursor_events(true);
    set_long_mask_context(app, &monitor, region);
    true
}

/// Host the long-screenshot mask inside an already-visible fullscreen window
/// (the screenshot editor or smart picker) so the editor morphs into the
/// scroll-capture overlay in place with no window swap or flash.
pub fn host_long_mask_in_window(
    app: &AppHandle,
    window_label: &str,
    monitor: &platform::MonitorInfo,
    region: RegionRect,
) -> bool {
    let Some(window) = app.get_webview_window(window_label) else {
        return false;
    };
    let _ = window.set_ignore_cursor_events(true);
    if let Some(state) = app.try_state::<AppState>() {
        state.long_mask_ready.store(false, Ordering::Relaxed);
        *state.long_preview.lock() = None;
    }
    set_long_mask_context(app, monitor, region);
    true
}

/// Keeps a hosted long-capture window click-through except while the pointer is
/// over the top confirm pill, so its buttons stay clickable while the rest of
/// the overlay lets wheel / mouse input reach the app underneath.
pub struct HostedPillGuard {
    stop: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    app: AppHandle,
    label: String,
}

impl Drop for HostedPillGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        if let Some(window) = self.app.get_webview_window(&self.label) {
            let _ = window.set_ignore_cursor_events(false);
        }
    }
}

pub fn start_hosted_pill_watcher(app: &AppHandle, window_label: &'static str) -> HostedPillGuard {
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_for_thread = stop.clone();
    let app_for_thread = app.clone();
    let label_owned = window_label.to_string();
    let handle = std::thread::Builder::new()
        .name("aurorec-pill-input".into())
        .spawn(move || {
            let mut last_inside = false;
            while !stop_for_thread.load(Ordering::Relaxed) {
                let Some(window) = app_for_thread.get_webview_window(&label_owned) else {
                    break;
                };
                let inside = (|| -> Option<bool> {
                    let hwnd = window.hwnd().ok()?;
                    let (wx, wy, ww, wh) = platform::window_outer_rect(hwnd.0 as isize as i64)?;
                    let scale = platform::find_monitor(None).map(|m| m.scale_factor).unwrap_or(1.0).max(0.5);
                    let (cx, cy) = platform::cursor_position()?;
                    let center_x = wx as f64 + ww as f64 / 2.0;
                    let pill_top = wy as f64 + 6.0 * scale;
                    let half_w = 330.0 * scale;
                    let height = 86.0 * scale;
                    Some((cx as f64) >= center_x - half_w && (cx as f64) <= center_x + half_w && (cy as f64) >= pill_top && (cy as f64) <= pill_top + height)
                })()
                .unwrap_or(false);
                if inside != last_inside {
                    last_inside = inside;
                    let _ = window.set_ignore_cursor_events(!inside);
                }
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
        })
        .ok();
    HostedPillGuard { stop, handle, app: app.clone(), label: window_label.to_string() }
}

pub fn open_long_mask(app: &AppHandle, monitor_id: &str, region: RegionRect) -> AppResult<()> {
    let monitor = platform::find_monitor(Some(monitor_id)).ok_or_else(|| AppError::msg("未找到区域所在显示器"))?;
    set_long_mask_context(app, &monitor, region);
    if app.get_webview_window(LONG_MASK_LABEL).is_none() {
        setup_long_mask(app)?;
    }
    if let Some(window) = app.get_webview_window(LONG_MASK_LABEL) {
        let _ = window.set_ignore_cursor_events(true);
        let _ = window.set_position(PhysicalPosition::new(monitor.x, monitor.y));
        let _ = window.set_size(PhysicalSize::new(monitor.width.max(16), monitor.height.max(16)));
        let _ = window.show();
        if let Ok(handle) = window.hwnd() {
            platform::raise_window_topmost(handle.0 as isize as i64);
        }
    }
    Ok(())
}

pub fn close_long_mask(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LONG_MASK_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.long_mask.lock() = None;
    }
}


fn position_long_preview(window: &WebviewWindow, monitor: &platform::MonitorInfo, region: Option<RegionRect>) {
    let scale = monitor.scale_factor.max(0.5);
    let width = LONG_PREVIEW_WIDTH * scale;
    let height = LONG_PREVIEW_HEIGHT * scale;
    let (mut x, mut y) = if let Some(region) = region {
        let gap = 12.0 * scale;
        let edge = 8.0 * scale;
        let monitor_left = monitor.x as f64 + edge;
        let monitor_right = monitor.x as f64 + monitor.width as f64 - edge;
        let region_left = region.x as f64;
        let region_right = region.x as f64 + region.width as f64;
        let right_space = monitor_right - region_right - gap;
        let left_space = region_left - monitor_left - gap;
        let right_fits = right_space >= width;
        let left_fits = left_space >= width;
        // Prefer the side with more free space; near the right screen edge the
        // preview flips to the left of the selection region.
        let prefer_left = left_space > right_space;
        let on_left = if prefer_left {
            left_fits || !right_fits
        } else {
            !right_fits && left_fits
        };
        let px = if on_left {
            region_left - gap - width
        } else {
            region_right + gap
        };
        (
            px,
            region.y as f64 + region.height as f64 / 2.0 - height / 2.0,
        )
    } else {
        (
            monitor.x as f64 + monitor.width as f64 - width - 16.0 * scale,
            monitor.y as f64 + 92.0 * scale,
        )
    };
    let min_x = monitor.x as f64 + 8.0 * scale;
    let max_x = (monitor.x as f64 + monitor.width as f64 - width - 8.0 * scale).max(min_x);
    let min_y = monitor.y as f64 + 8.0 * scale;
    let max_y = (monitor.y as f64 + monitor.height as f64 - height - 8.0 * scale).max(min_y);
    x = x.clamp(min_x, max_x);
    y = y.clamp(min_y, max_y);
    let _ = window.set_size(PhysicalSize::new(width.round() as u32, height.round() as u32));
    let _ = window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

/// Create the hidden live-preview panel shown at the right edge while a region
/// long screenshot is being captured.
pub fn setup_long_preview(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window(LONG_PREVIEW_LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, LONG_PREVIEW_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 长截图预览")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .inner_size(LONG_PREVIEW_WIDTH, LONG_PREVIEW_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()?;
    if EXCLUDE_LONG_PREVIEW_FROM_CAPTURE {
        exclude_window(&window);
    }
    let _ = window.set_ignore_cursor_events(true);
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let scale = monitor.scale_factor();
        let size = monitor.size();
        let position = monitor.position();
        let info = platform::MonitorInfo {
            id: String::new(),
            name: String::new(),
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
            scale_factor: scale,
            is_primary: true,
        };
        position_long_preview(&window, &info, None);
    }
    Ok(())
}

pub fn open_long_preview(app: &AppHandle, monitor_id: Option<&str>, region: Option<RegionRect>) {
    if app.get_webview_window(LONG_PREVIEW_LABEL).is_none() {
        if let Err(error) = setup_long_preview(app) {
            tracing::warn!("failed to create long preview window: {error}");
            return;
        }
    }
    if let Some(window) = app.get_webview_window(LONG_PREVIEW_LABEL) {
        if let Some(monitor) = platform::find_monitor(monitor_id) {
            position_long_preview(&window, &monitor, region);
        }
        let _ = window.show();
        crate::core::event_manager::emit(app, "screenshot://long-preview-open", ());
    }
}

pub fn close_long_preview(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LONG_PREVIEW_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.long_preview.lock() = None;
    }
    crate::core::event_manager::emit(app, "screenshot://long-preview-reset", ());
}


/// Move/resize the (hidden) main window to match the captured window/region so
/// the screenshot editor appears directly in place when revealed. Remembers the
/// original placement once and restores it when the editor is closed.
pub fn prepare_editor_window(app: &AppHandle, rect: (i32, i32, u32, u32)) {
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        return;
    };
    let state = app.state::<AppState>();
    {
        let mut restore = state.editor_window_restore.lock();
        if restore.is_none() {
            let was_maximized = window.is_maximized().unwrap_or(false);
            let was_fullscreen = window.is_fullscreen().unwrap_or(false);
            if was_maximized {
                let _ = window.unmaximize();
            }
            if was_fullscreen {
                let _ = window.set_fullscreen(false);
            }
            if was_maximized || was_fullscreen {
                std::thread::sleep(std::time::Duration::from_millis(35));
            }
            let saved_rect = window
                .hwnd()
                .ok()
                .and_then(|handle| platform::window_outer_rect(handle.0 as isize as i64))
                .or_else(|| {
                    let size = window.outer_size().ok()?;
                    let position = window.outer_position().ok()?;
                    Some((position.x, position.y, size.width, size.height))
                });
            if let Some((x, y, width, height)) = saved_rect {
                *restore = Some(EditorWindowRestore {
                    x,
                    y,
                    width,
                    height,
                    was_maximized,
                    was_fullscreen,
                });
            }
        }
    }

    let monitors = platform::enumerate_monitors();
    let center_x = rect.0 + rect.2 as i32 / 2;
    let center_y = rect.1 + rect.3 as i32 / 2;
    let monitor = monitors
        .iter()
        .find(|m| {
            center_x >= m.x
                && center_y >= m.y
                && center_x < m.x + m.width as i32
                && center_y < m.y + m.height as i32
        })
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first());
    let Some(monitor) = monitor else {
        return;
    };
    let scale = monitor.scale_factor.max(0.5);
    let min_w = (760.0 * scale).round() as u32;
    let min_h = (560.0 * scale).round() as u32;
    let mut width = rect.2.max(min_w).min(monitor.width.max(1));
    let mut height = rect.3.max(min_h).min(monitor.height.max(1));
    let mut x = rect.0;
    let mut y = rect.1;
    if width > rect.2 {
        x -= ((width - rect.2) / 2) as i32;
    }
    if height > rect.3 {
        y -= ((height - rect.3) / 2) as i32;
    }
    let max_x = monitor.x + monitor.width as i32 - width as i32;
    let max_y = monitor.y + monitor.height as i32 - height as i32;
    x = x.clamp(monitor.x, max_x.max(monitor.x));
    y = y.clamp(monitor.y, max_y.max(monitor.y));
    if let Ok(handle) = window.hwnd() {
        platform::set_window_outer_rect(handle.0 as isize as i64, x, y, width, height);
    } else {
        let _ = window.set_size(PhysicalSize::new(width, height));
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
}

/// Restore the main window placement saved before the in-place editor opened.
pub fn restore_main_window_layout(app: &AppHandle) {
    let state = app.state::<AppState>();
    let restore = state.editor_window_restore.lock().take();
    let Some(restore) = restore else {
        return;
    };
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        if let Ok(handle) = window.hwnd() {
            platform::set_window_outer_rect(
                handle.0 as isize as i64,
                restore.x,
                restore.y,
                restore.width,
                restore.height,
            );
        } else {
            let _ = window.set_size(PhysicalSize::new(restore.width, restore.height));
            let _ = window.set_position(PhysicalPosition::new(restore.x, restore.y));
        }
        if restore.was_fullscreen {
            let _ = window.set_fullscreen(true);
        } else if restore.was_maximized {
            let _ = window.maximize();
        }
    }
}

/// Reveal the main window only if it is still hidden (fallback / editor ready).
pub fn show_main_window_if_hidden(app: &AppHandle) {
    if app.get_webview_window(MAIN_LABEL).is_none() {
        show_main_window(app);
        return;
    }
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        if !window.is_visible().unwrap_or(false) {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}


/// Pre-create the hidden fullscreen immersive editor window so showing it after
/// capture is instantaneous.
pub fn setup_immersive_window(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window(IMMERSIVE_LABEL).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, IMMERSIVE_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 截图编辑")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false)
        .build()?;
    const EXCLUDE_IMMERSIVE_FROM_CAPTURE: bool = true;
    if EXCLUDE_IMMERSIVE_FROM_CAPTURE {
        exclude_window(&window);
    }
    if let Ok(Some(monitor)) = app.primary_monitor() {
        let size = monitor.size();
        let position = monitor.position();
        let _ = window.set_size(PhysicalSize::new(size.width.max(16), size.height.max(16)));
        let _ = window.set_position(PhysicalPosition::new(position.x, position.y));
    }
    Ok(())
}

pub fn show_immersive_window(app: &AppHandle, monitor: &platform::MonitorInfo) -> AppResult<()> {
    if app.get_webview_window(IMMERSIVE_LABEL).is_none() {
        setup_immersive_window(app)?;
    }
    let window = app
        .get_webview_window(IMMERSIVE_LABEL)
        .ok_or_else(|| AppError::msg("无法创建沉浸式编辑窗口"))?;
    let _ = window.set_position(PhysicalPosition::new(monitor.x, monitor.y));
    let _ = window.set_size(PhysicalSize::new(monitor.width.max(16), monitor.height.max(16)));
    window.show()?;
    let _ = window.set_focus();
    Ok(())
}

pub fn hide_immersive_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(IMMERSIVE_LABEL) {
        let _ = window.destroy();
    }
}

/// Minimize the main window so it does not appear in the first captured frames.
pub fn minimize_main_window(app: &AppHandle) {
    if let Some(main) = app.get_webview_window(MAIN_LABEL) {
        let _ = main.minimize();
    }
}

static TOOLBAR_WATCHER_STOP: std::sync::Mutex<Option<Arc<std::sync::atomic::AtomicBool>>> =
    std::sync::Mutex::new(None);
static TOOLBAR_EXPANDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Current visible capsule width (CSS px bits) reported by the toolbar UI.
static TOOLBAR_CONTENT_WIDTH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn set_toolbar_content_width(width: f64) {
    let bits = if width.is_finite() && width > 0.0 { width.to_bits() } else { 0 };
    TOOLBAR_CONTENT_WIDTH.store(bits, Ordering::Relaxed);
}

fn toolbar_content_width() -> f64 {
    let bits = TOOLBAR_CONTENT_WIDTH.load(Ordering::Relaxed);
    if bits == 0 {
        TOOLBAR_FALLBACK_CONTENT_WIDTH
    } else {
        f64::from_bits(bits)
    }
}

fn stop_toolbar_watcher() {
    if let Ok(mut guard) = TOOLBAR_WATCHER_STOP.lock() {
        if let Some(stop) = guard.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
    TOOLBAR_EXPANDED.store(false, Ordering::Relaxed);
    TOOLBAR_CONTENT_WIDTH.store(0, Ordering::Relaxed);
}

/// The toolbar window is a fixed-width transparent host; when collapsed, its
/// left transparent region should let clicks pass through to apps underneath.
fn start_toolbar_watcher(app: &AppHandle) {
    stop_toolbar_watcher();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Ok(mut guard) = TOOLBAR_WATCHER_STOP.lock() {
        *guard = Some(stop.clone());
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("aurorec-toolbar-input".into())
        .spawn(move || {
            let mut last_ignore: Option<bool> = None;
            while !stop.load(Ordering::Relaxed) {
                let Some(window) = app.get_webview_window(TOOLBAR_LABEL) else {
                    break;
                };
                let ignore = (|| -> Option<bool> {
                    let hwnd = window.hwnd().ok()?;
                    let (wx, _wy, ww, _wh) = platform::window_outer_rect(hwnd.0 as isize as i64)?;
                    let (cx, _cy) = platform::cursor_position()?;
                    let scale = window.scale_factor().ok().unwrap_or(1.0);
                    let capsule_left = wx as f64 + ww as f64 - (toolbar_content_width() + 2.0) * scale;
                    Some((cx as f64) < capsule_left)
                })()
                .unwrap_or(false);
                if last_ignore != Some(ignore) {
                    last_ignore = Some(ignore);
                    let _ = window.set_ignore_cursor_events(ignore);
                }
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        });
}

/// Called once the pipeline is recording: reveal the floating toolbar.
/// The main window is minimized earlier, before capture starts.
pub fn on_recording_started(app: &AppHandle) {
    if app.get_webview_window(TOOLBAR_LABEL).is_none() {
        if let Err(error) = setup_toolbar(app) {
            tracing::warn!("failed to create toolbar window: {error}");
            return;
        }
    }
    TOOLBAR_EXPANDED.store(false, Ordering::Relaxed);
    if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
        let _ = toolbar.show();
        let _ = toolbar.set_ignore_cursor_events(false);
    }
    start_toolbar_watcher(app);
    hide_annotation_overlay(app);
}

/// Ensure the transparent annotation overlay covers the current recording target.
pub fn show_annotation_overlay(app: &AppHandle) -> AppResult<()> {
    if let Some(window) = app.get_webview_window(ANNOTATE_LABEL) {
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let bounds = app
        .try_state::<AppState>()
        .and_then(|state| *state.annotation_bounds.lock())
        .or_else(|| {
            app.primary_monitor().ok().flatten().map(|monitor| {
                let size = monitor.size();
                let position = monitor.position();
                RegionRect { x: position.x, y: position.y, width: size.width, height: size.height }
            })
        })
        .unwrap_or(RegionRect { x: 0, y: 0, width: 960, height: 600 });
    let window = WebviewWindowBuilder::new(app, ANNOTATE_LABEL, WebviewUrl::App("index.html".into()))
        .title("AuroRec 标注")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .inner_size(64.0, 64.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(false)
        .skip_taskbar(true)
        .focused(true)
        .visible(false)
        .build()?;
    let _ = window.set_position(PhysicalPosition::new(bounds.x, bounds.y));
    let _ = window.set_size(PhysicalSize::new(bounds.width.max(16), bounds.height.max(16)));
    let _ = window.show();
    let _ = window.set_focus();
    // Keep the always-on-top recording toolbar above the annotation canvas.
    if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
        let _ = toolbar.show();
        #[cfg(target_os = "windows")]
        if let Ok(hwnd) = toolbar.hwnd() {
            let _ = platform::set_window_topmost(hwnd.0 as isize as i64, true);
        }
    }
    Ok(())
}

pub fn hide_annotation_overlay(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(ANNOTATE_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.annotation.lock() = None;
    }
}

/// Toggle the toolbar's expanded annotation palette. The window itself never
/// resizes: the capsule width/opacity transition is handled in CSS, and the
/// click-through watcher stops ignoring mouse input while expanded.
pub fn set_toolbar_expanded(app: &AppHandle, expanded: bool) {
    TOOLBAR_EXPANDED.store(expanded, Ordering::Relaxed);
    if expanded {
        // Until the frontend reports the final measured width after the CSS
        // transition, keep the whole window interactive to avoid dead clicks.
        TOOLBAR_CONTENT_WIDTH.store(TOOLBAR_WIDTH.to_bits(), Ordering::Relaxed);
        if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
            let _ = toolbar.set_ignore_cursor_events(false);
        }
    }
}

/// Called after recording stops (success, failure or fatal): hide toolbar and
/// bring the main window back so the completion page can be shown.
pub fn on_recording_ended(app: &AppHandle) {
    crate::core::highlight::clear_highlight();
    stop_toolbar_watcher();
    hide_annotation_overlay(app);
    if let Some(state) = app.try_state::<AppState>() {
        *state.annotation_bounds.lock() = None;
    }
    if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
        let _ = toolbar.destroy();
    }
    show_main_window(app);
}

/// Open the fullscreen transparent region selection overlay on the given monitor.
pub fn open_region_selector(app: &AppHandle, monitor_id: Option<&str>) -> AppResult<RegionSelectorContext> {
    open_region_selector_ex(app, monitor_id, RegionPurpose::Recording, 0, false)
}

/// Open the region selector to pick the area for a scrolling long screenshot.
pub fn open_long_region_selector(app: &AppHandle, monitor_id: Option<&str>) -> AppResult<RegionSelectorContext> {
    open_region_selector_ex(app, monitor_id, RegionPurpose::LongRegion, 0, false)
}

/// Open the region selector for taking a screenshot instead of recording.
pub fn open_screenshot_region_selector(
    app: &AppHandle,
    monitor_id: Option<&str>,
    delay_secs: u32,
    include_cursor: bool,
) -> AppResult<RegionSelectorContext> {
    open_region_selector_ex(app, monitor_id, RegionPurpose::Screenshot, delay_secs, include_cursor)
}

fn open_region_selector_ex(
    app: &AppHandle,
    monitor_id: Option<&str>,
    purpose: RegionPurpose,
    screenshot_delay_secs: u32,
    include_cursor: bool,
) -> AppResult<RegionSelectorContext> {
    let monitor = platform::find_monitor(monitor_id).ok_or_else(|| AppError::msg("未找到可用的显示器"))?;
    let context = RegionSelectorContext {
        monitor_id: monitor.id.clone(),
        monitor_x: monitor.x,
        monitor_y: monitor.y,
        monitor_width: monitor.width,
        monitor_height: monitor.height,
        scale_factor: monitor.scale_factor,
        main_was_visible: app
            .get_webview_window(MAIN_LABEL)
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(true),
        purpose,
        screenshot_delay_secs,
        include_cursor,
    };
    if matches!(purpose, RegionPurpose::Screenshot | RegionPurpose::LongRegion) {
        set_restore_main_after_screenshot(app, context.main_was_visible);
    }
    {
        let state = app.state::<AppState>();
        *state.region_selector.lock() = Some(context.clone());
    }

    if let Some(existing) = app.get_webview_window(REGION_SELECTOR_LABEL) {
        let _ = existing.destroy();
    }
    // Destroy the main window WebView so it does not obstruct selection and
    // does not consume memory during capture.
    hide_main_window(app);

    let window = WebviewWindowBuilder::new(app, REGION_SELECTOR_LABEL, WebviewUrl::App("index.html".into()))
        .title("选择录制区域")
        .additional_browser_args(WEBVIEW_MEMORY_ARGS)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(true)
        .visible(false)
        .build()?;
    let _ = window.set_position(PhysicalPosition::new(monitor.x, monitor.y));
    let _ = window.set_size(PhysicalSize::new(monitor.width.max(16), monitor.height.max(16)));
    exclude_window(&window);
    window.show()?;
    let _ = window.set_focus();
    Ok(context)
}


/// Tear down any lingering long-screenshot overlay/mask/preview/selector
/// windows after the editor has painted (frees WebView2 memory).
pub fn cleanup_long_capture_windows(app: &AppHandle) {
    close_long_mask(app);
    close_long_preview(app);
    hide_shot_overlay(app);
    dismiss_region_selector(app);
}

/// Destroy the selection overlay without touching main-window visibility.
pub fn dismiss_region_selector(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(REGION_SELECTOR_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.region_selector.lock() = None;
    }
}

/// Destroy the selection overlay and restore the main window.
pub fn close_region_selector(app: &AppHandle) {
    let purpose = app
        .try_state::<AppState>()
        .and_then(|state| state.region_selector.lock().as_ref().map(|ctx| ctx.purpose));
    if let Some(window) = app.get_webview_window(REGION_SELECTOR_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.region_selector.lock() = None;
    }
    match purpose {
        Some(RegionPurpose::Screenshot) | Some(RegionPurpose::LongRegion) => restore_main_after_screenshot(app),
        _ => show_main_window(app),
    }
}

/// Restore main window after cancel without touching the stored rectangle.
pub fn cancel_region_selector(app: &AppHandle) {
    close_region_selector(app);
}
