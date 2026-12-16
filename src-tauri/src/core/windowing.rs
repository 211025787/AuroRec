//! Window lifecycle helpers: main window, floating recording toolbar and the
//! region selection overlay.

use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::error::{AppError, AppResult};
use crate::platform;
use crate::state::{AppState, RegionSelectorContext};

pub const MAIN_LABEL: &str = "main";
pub const TOOLBAR_LABEL: &str = "toolbar";
pub const REGION_SELECTOR_LABEL: &str = "region-select";

/// Floating toolbar window logical size (capsule + 2px transparent edge).
const TOOLBAR_WIDTH: f64 = 194.0;
const TOOLBAR_HEIGHT: f64 = 40.0;
/// Gap from the primary monitor's right edge and bottom edge (above taskbar).
const TOOLBAR_RIGHT_MARGIN: f64 = 16.0;
const TOOLBAR_BOTTOM_MARGIN: f64 = 64.0;

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn hide_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.hide();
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

/// Minimize the main window so it does not appear in the first captured frames.
pub fn minimize_main_window(app: &AppHandle) {
    if let Some(main) = app.get_webview_window(MAIN_LABEL) {
        let _ = main.minimize();
    }
}

/// Called once the pipeline is recording: reveal the floating toolbar.
/// The main window is minimized earlier, before capture starts.
pub fn on_recording_started(app: &AppHandle) {
    if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
        let _ = toolbar.show();
    }
}

/// Called after recording stops (success, failure or fatal): hide toolbar and
/// bring the main window back so the completion page can be shown.
pub fn on_recording_ended(app: &AppHandle) {
    if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
        let _ = toolbar.hide();
    }
    show_main_window(app);
}

/// Open the fullscreen transparent region selection overlay on the given monitor.
pub fn open_region_selector(app: &AppHandle, monitor_id: Option<&str>) -> AppResult<RegionSelectorContext> {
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
    };
    {
        let state = app.state::<AppState>();
        *state.region_selector.lock() = Some(context.clone());
    }

    if let Some(existing) = app.get_webview_window(REGION_SELECTOR_LABEL) {
        let _ = existing.destroy();
    }
    // Hide the main window so it does not obstruct the selection.
    if let Some(main) = app.get_webview_window(MAIN_LABEL) {
        let _ = main.hide();
    }

    let window = WebviewWindowBuilder::new(app, REGION_SELECTOR_LABEL, WebviewUrl::App("index.html".into()))
        .title("选择录制区域")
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

/// Destroy the selection overlay and restore the main window.
pub fn close_region_selector(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(REGION_SELECTOR_LABEL) {
        let _ = window.destroy();
    }
    if let Some(state) = app.try_state::<AppState>() {
        *state.region_selector.lock() = None;
    }
    show_main_window(app);
}

/// Restore main window after cancel without touching the stored rectangle.
pub fn cancel_region_selector(app: &AppHandle) {
    close_region_selector(app);
}
