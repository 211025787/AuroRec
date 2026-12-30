pub mod database;
pub mod file_manager;
pub mod thumbnail;

use serde::{Deserialize, Serialize};

pub use database::Database;
pub use file_manager::{
    check_disk_space, ensure_output_dir, sanitize_filename, temp_path_for, unique_audio_path, unique_output_path,
};
pub use thumbnail::{save_thumbnail_rgb, thumbnail_data_url};

/// Metadata row of a recorded video. Mirrors the `recordings` table.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordingRecord {
    pub id: String,
    pub filename: String,
    pub file_path: String,
    pub thumbnail_path: Option<String>,
    /// Duration in seconds.
    pub duration: u32,
    pub file_size: u64,
    pub width: u32,
    pub height: u32,
    pub frame_rate: u32,
    pub format: String,
    pub audio_enabled: bool,
    /// Path of the extra standalone audio file, when enabled.
    #[serde(default)]
    pub audio_file_path: Option<String>,
    /// ISO-8601 local timestamp.
    pub created_at: String,
}

/// Metadata row of a saved screenshot. Mirrors the `screenshots` table.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotRecord {
    pub id: String,
    pub filename: String,
    pub file_path: String,
    pub thumbnail_path: Option<String>,
    pub width: u32,
    pub height: u32,
    pub file_size: u64,
    /// `screenshot` for normal captures, `long` for scrolling screenshots.
    pub kind: String,
    /// ISO-8601 local timestamp.
    pub created_at: String,
}
