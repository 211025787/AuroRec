use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};

use crate::audio::AudioMonitor;
use crate::config::{RegionRect, Settings};
use crate::core::recording_manager::RecordingManager;
use crate::shortcuts::ShortcutRuntime;
use crate::storage::{Database, ScreenshotRecord};
use crate::tray::TrayHandles;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RegionPurpose {
    Recording,
    Screenshot,
    LongRegion,
}

impl Default for RegionPurpose {
    fn default() -> Self {
        Self::Recording
    }
}

/// Context of the monitor currently hosting the region selection overlay.
#[derive(Clone, Debug)]
pub struct RegionSelectorContext {
    pub monitor_id: String,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale_factor: f64,
    pub main_was_visible: bool,
    pub purpose: RegionPurpose,
    pub screenshot_delay_secs: u32,
    pub include_cursor: bool,
}

/// Public DTO returned to the region selector webview.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionContext {
    pub monitor_id: String,
    pub x: i32,
    pub y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale_factor: f64,
    pub purpose: RegionPurpose,
}

impl From<RegionSelectorContext> for RegionContext {
    fn from(value: RegionSelectorContext) -> Self {
        Self {
            monitor_id: value.monitor_id,
            x: value.monitor_x,
            y: value.monitor_y,
            monitor_width: value.monitor_width,
            monitor_height: value.monitor_height,
            scale_factor: value.scale_factor,
            purpose: value.purpose,
        }
    }
}

/// Context of the monitor currently hosting the smart screenshot picker.
#[derive(Clone, Debug)]
pub struct ScreenshotPickerContext {
    pub monitor_id: String,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale_factor: f64,
    pub delay_secs: u32,
    pub include_cursor: bool,
}

/// Context for the dimmed overlay shown while a region long screenshot is active.
#[derive(Clone, Debug)]
pub struct LongMaskContext {
    pub monitor_id: String,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale_factor: f64,
    pub region_x: i32,
    pub region_y: i32,
    pub region_width: u32,
    pub region_height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkContext {
    pub rotation: f64,
    pub scale_factor: f64,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationState {
    pub active: bool,
    pub tool: String,
    pub color: String,
}

impl Default for AnnotationState {
    fn default() -> Self {
        Self { active: false, tool: "pen".to_string(), color: "#ff453a".to_string() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraPreviewContext {
    pub label: String,
    pub device_id: String,
    pub name: String,
}

/// Context for the fullscreen immersive screenshot editor window.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImmersiveContext {
    pub record: ScreenshotRecord,
    pub image_data: String,
    pub monitor_id: String,
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale_factor: f64,
    pub rect: Option<RegionRect>,
    /// Original capture target kind: "window" | "region" | "monitor".
    pub target_kind: Option<String>,
    /// Original captured window handle (only when target_kind == "window").
    pub window_id: Option<i64>,
    #[serde(skip)]
    pub host_picker: bool,
}

/// Saved main-window placement so the editor can temporarily morph the main
/// window into an in-place editor at the captured region/window position.
#[derive(Clone, Copy, Debug)]
pub struct EditorWindowRestore {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub was_maximized: bool,
    pub was_fullscreen: bool,
}

/// Application-wide state managed by Tauri.
pub struct AppState {
    pub db: Arc<Database>,
    pub data_dir: PathBuf,
    pub thumbnail_dir: PathBuf,
    /// Base directory for saved screenshots (`Pictures/AuroRec`).
    pub screenshots_dir: PathBuf,
    pub settings: RwLock<Settings>,
    pub audio_monitor: AudioMonitor,
    pub shortcuts: Mutex<ShortcutRuntime>,
    pub tray: Mutex<Option<TrayHandles>>,
    pub allow_exit: AtomicBool,
    pub manager: Arc<RecordingManager>,
    pub region_selector: Mutex<Option<RegionSelectorContext>>,
    pub screenshot_picker: Mutex<Option<ScreenshotPickerContext>>,
    pub long_mask: Mutex<Option<LongMaskContext>>,
    pub long_preview: Mutex<Option<crate::screenshot::LongPreviewEvent>>,
    pub long_shot: Mutex<Option<crate::screenshot::LongShotControl>>,
    pub editor_window_restore: Mutex<Option<EditorWindowRestore>>,
    pub immersive: Mutex<Option<ImmersiveContext>>,
    pub long_mask_ready: AtomicBool,
    /// Whether the main window was visible before the current screenshot session.
    pub restore_main_after_screenshot: AtomicBool,
    pub overlay_state: Mutex<Option<crate::screenshot::OverlayEvent>>,
    /// Last completed recording, used to restore the completion page when the
    /// main window is recreated after recording.
    pub last_completion: Mutex<Option<crate::storage::RecordingRecord>>,
    /// Device info for each floating camera preview window (keyed by window label).
    pub camera_previews: Mutex<HashMap<String, CameraPreviewContext>>,
    /// Live watermark overlay state while a recording is active.
    pub watermark: Mutex<Option<WatermarkContext>>,
    /// Screen-space bounds of the active recording target for the annotation overlay.
    pub annotation_bounds: Mutex<Option<RegionRect>>,
    /// Current live annotation tool state.
    pub annotation: Mutex<Option<AnnotationState>>,
}
