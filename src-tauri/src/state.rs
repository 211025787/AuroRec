use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};

use crate::audio::AudioMonitor;
use crate::config::Settings;
use crate::core::recording_manager::RecordingManager;
use crate::shortcuts::ShortcutRuntime;
use crate::storage::Database;
use crate::tray::TrayHandles;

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
        }
    }
}

/// Application-wide state managed by Tauri.
pub struct AppState {
    pub db: Arc<Database>,
    pub data_dir: PathBuf,
    pub thumbnail_dir: PathBuf,
    pub settings: RwLock<Settings>,
    pub audio_monitor: AudioMonitor,
    pub shortcuts: Mutex<ShortcutRuntime>,
    pub tray: Mutex<Option<TrayHandles>>,
    pub allow_exit: AtomicBool,
    pub manager: Arc<RecordingManager>,
    pub region_selector: Mutex<Option<RegionSelectorContext>>,
}
