pub mod settings;

pub use settings::{
    is_supported_fps, QualityPreset, RecordMode, RecordingPrefs, RegionRect, ResolutionPreset, Settings,
    ShortcutSettings, SUPPORTED_FPS, VARIABLE_FPS,
};

pub fn normalize_output_format(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "mov" => "mov".to_string(),
        "gif" => "gif".to_string(),
        _ => "mp4".to_string(),
    }
}

pub fn normalize_audio_file_format(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "aac" => "aac".to_string(),
        "wav" => "wav".to_string(),
        "flac" => "flac".to_string(),
        _ => "mp3".to_string(),
    }
}
