use serde::{Deserialize, Serialize};

/// Recording range type.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum RecordMode {
    #[default]
    Fullscreen,
    Window,
    Region,
}

impl RecordMode {
    /// Label used in output filenames: `YYYY-MM-DD_HH-mm-ss_录制类型.mp4`.
    pub fn label(&self) -> &'static str {
        match self {
            RecordMode::Fullscreen => "全屏",
            RecordMode::Window => "窗口",
            RecordMode::Region => "区域",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ResolutionPreset {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "1440p")]
    P1440,
    #[serde(rename = "2160p")]
    P2160,
}

impl ResolutionPreset {
    /// Bounding box (width, height) for the preset, `None` means follow the source.
    pub fn bounding_box(&self) -> Option<(u32, u32)> {
        match self {
            ResolutionPreset::Auto => None,
            ResolutionPreset::P720 => Some((1280, 720)),
            ResolutionPreset::P1080 => Some((1920, 1080)),
            ResolutionPreset::P1440 => Some((2560, 1440)),
            ResolutionPreset::P2160 => Some((3840, 2160)),
        }
    }
}

/// Frame rates selectable in the recorder UI.
pub const SUPPORTED_FPS: [u32; 4] = [24, 30, 60, 120];
/// Sentinel value meaning variable frame rate (follow screen content changes).
pub const VARIABLE_FPS: u32 = 0;

pub fn is_supported_fps(fps: u32) -> bool {
    fps == VARIABLE_FPS || SUPPORTED_FPS.contains(&fps)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum QualityPreset {
    Smooth,
    #[default]
    Standard,
    High,
}

impl QualityPreset {
    /// Base video bitrate (bit/s) for 1080p30. Scaled by pixel count and frame rate.
    pub fn base_bitrate_1080p30(&self) -> u32 {
        match self {
            QualityPreset::Smooth => 4_000_000,
            QualityPreset::Standard => 8_000_000,
            QualityPreset::High => 14_000_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeSetting {
    #[default]
    Light,
    Dark,
    System,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutSettings {
    pub toggle_recording: String,
    pub toggle_pause: String,
    pub show_window: String,
    /// Region screenshot (default Ctrl+Shift+A).
    pub screenshot_region: String,
    /// Fullscreen screenshot (default Ctrl+Shift+S).
    pub screenshot_fullscreen: String,
    /// Open scrolling long screenshot (default Ctrl+Shift+L).
    pub screenshot_long: String,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        Self {
            toggle_recording: "Ctrl+Shift+R".to_string(),
            toggle_pause: "Ctrl+Shift+P".to_string(),
            // Ctrl+Shift+A is reserved for region screenshot by default.
            show_window: "Ctrl+Shift+Alt+W".to_string(),
            screenshot_region: "Ctrl+Shift+A".to_string(),
            screenshot_fullscreen: "Ctrl+Shift+S".to_string(),
            screenshot_long: "Ctrl+Shift+L".to_string(),
        }
    }
}

/// Region rectangle in global physical screen pixels.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegionRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl RegionRect {
    pub fn is_valid(&self) -> bool {
        self.width >= 16 && self.height >= 16
    }

    pub fn max_x(&self) -> i32 {
        self.x + self.width as i32
    }

    pub fn max_y(&self) -> i32 {
        self.y + self.height as i32
    }
}

/// Parameters of the recording page. Persisted as "last used" defaults.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RecordingPrefs {
    pub mode: RecordMode,
    pub monitor_id: Option<String>,
    pub window_id: Option<i64>,
    pub window_title: Option<String>,
    pub region: Option<RegionRect>,
    pub fps: u32,
    pub resolution: ResolutionPreset,
    pub quality: QualityPreset,
    /// Video output container: "mp4" | "mov" | "gif".
    pub output_format: String,
    /// Also export the mixed audio as a standalone file after recording.
    pub save_audio_file: bool,
    /// Standalone audio format: "mp3" | "aac" | "wav" | "flac".
    pub audio_file_format: String,
    pub system_audio: bool,
    pub microphone: bool,
    pub system_device_id: Option<String>,
    pub mic_device_id: Option<String>,
    pub show_cursor: bool,
    pub click_effect: bool,
    /// Show a fading trail following the mouse path.
    pub mouse_trail: bool,
    /// Show floating camera preview windows while recording.
    pub camera_enabled: bool,
    /// Browser device ids of the selected camera devices.
    pub camera_devices: Vec<String>,
    /// Show a customizable watermark on screen (live preview + recording).
    pub watermark_enabled: bool,
    /// "text" | "draw" | "image"
    pub watermark_type: String,
    /// PNG data URL for hand-drawn watermarks.
    pub watermark_draw: String,
    /// PNG/JPEG data URL for uploaded image watermarks.
    pub watermark_image: String,
    /// Display size (logical px) of drawn / image watermark.
    pub watermark_image_width: f64,
    pub watermark_image_height: f64,
    pub watermark_text: String,
    pub watermark_color: String,
    pub watermark_opacity: f32,
    pub watermark_font: String,
    pub watermark_font_size: f32,
    /// Normalized center position (0..1) relative to the target monitor.
    pub watermark_x: f64,
    pub watermark_y: f64,
    /// Rotation in degrees.
    pub watermark_rotation: f64,
}

impl Default for RecordingPrefs {
    fn default() -> Self {
        Self {
            mode: RecordMode::Fullscreen,
            monitor_id: None,
            window_id: None,
            window_title: None,
            region: None,
            fps: 30,
            resolution: ResolutionPreset::Auto,
            quality: QualityPreset::Standard,
            output_format: "mp4".to_string(),
            save_audio_file: false,
            audio_file_format: "mp3".to_string(),
            system_audio: true,
            microphone: false,
            system_device_id: None,
            mic_device_id: None,
            show_cursor: true,
            click_effect: false,
            mouse_trail: false,
            camera_enabled: false,
            camera_devices: Vec::new(),
            watermark_enabled: false,
            watermark_type: "text".to_string(),
            watermark_draw: String::new(),
            watermark_image: String::new(),
            watermark_image_width: 0.0,
            watermark_image_height: 0.0,
            watermark_text: "AuroRec".to_string(),
            watermark_color: "#ffffff".to_string(),
            watermark_opacity: 0.65,
            watermark_font: "-apple-system, \"Segoe UI\", \"Microsoft YaHei\", sans-serif".to_string(),
            watermark_font_size: 28.0,
            watermark_x: 0.82,
            watermark_y: 0.86,
            watermark_rotation: 0.0,
        }
    }
}

impl RecordingPrefs {
    /// Sanitize values that may come from an older or manually edited settings file.
    pub fn normalize(&mut self) {
        if !is_supported_fps(self.fps) {
            self.fps = 30;
        }
        self.output_format = match self.output_format.trim().to_ascii_lowercase().as_str() {
            "mov" => "mov".to_string(),
            "gif" => "gif".to_string(),
            _ => "mp4".to_string(),
        };
        self.audio_file_format = match self.audio_file_format.trim().to_ascii_lowercase().as_str() {
            "aac" => "aac".to_string(),
            "wav" => "wav".to_string(),
            "flac" => "flac".to_string(),
            _ => "mp3".to_string(),
        };
        if let Some(region) = self.region {
            if !region.is_valid() {
                self.region = None;
            }
        }
        if !matches!(self.watermark_type.as_str(), "text" | "draw" | "image") {
            self.watermark_type = "text".to_string();
        }
        if self.watermark_image_width.is_nan() || self.watermark_image_width < 0.0 {
            self.watermark_image_width = 0.0;
        }
        if self.watermark_image_height.is_nan() || self.watermark_image_height < 0.0 {
            self.watermark_image_height = 0.0;
        }
        self.watermark_image_width = self.watermark_image_width.clamp(0.0, 900.0);
        self.watermark_image_height = self.watermark_image_height.clamp(0.0, 700.0);
        self.watermark_text = self.watermark_text.chars().take(120).collect();
        if self.watermark_opacity.is_nan() {
            self.watermark_opacity = 0.65;
        }
        self.watermark_opacity = self.watermark_opacity.clamp(0.05, 1.0);
        if self.watermark_font_size.is_nan() || self.watermark_font_size < 8.0 {
            self.watermark_font_size = 28.0;
        }
        self.watermark_font_size = self.watermark_font_size.clamp(8.0, 160.0);
        if self.watermark_x.is_nan() {
            self.watermark_x = 0.82;
        }
        if self.watermark_y.is_nan() {
            self.watermark_y = 0.86;
        }
        self.watermark_x = self.watermark_x.clamp(0.0, 1.0);
        self.watermark_y = self.watermark_y.clamp(0.0, 1.0);
        if self.watermark_rotation.is_nan() {
            self.watermark_rotation = 0.0;
        }
        self.watermark_rotation = self.watermark_rotation.rem_euclid(360.0);
        if self.watermark_rotation > 180.0 {
            self.watermark_rotation -= 360.0;
        }
        if self.watermark_color.trim().is_empty() {
            self.watermark_color = "#ffffff".to_string();
        }
        if self.watermark_font.trim().is_empty() {
            self.watermark_font = "-apple-system, \"Segoe UI\", \"Microsoft YaHei\", sans-serif".to_string();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Default save directory. Filled on first launch by the backend.
    pub output_dir: String,
    pub recording: RecordingPrefs,
    pub shortcuts: ShortcutSettings,
    pub theme: ThemeSetting,
    /// Minimize main window automatically once recording starts.
    pub minimize_on_record: bool,
    /// Closing the main window keeps the app in the system tray.
    pub close_to_tray: bool,
    /// Launch AuroRec silently in background when Windows starts.
    pub auto_start: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_dir: String::new(),
            recording: RecordingPrefs::default(),
            shortcuts: ShortcutSettings::default(),
            theme: ThemeSetting::Light,
            minimize_on_record: true,
            close_to_tray: true,
            auto_start: false,
        }
    }
}

impl Settings {
    pub fn normalize(&mut self) {
        self.recording.normalize();
        if self.shortcuts.toggle_recording.trim().is_empty() {
            self.shortcuts.toggle_recording = ShortcutSettings::default().toggle_recording;
        }
        if self.shortcuts.toggle_pause.trim().is_empty() {
            self.shortcuts.toggle_pause = ShortcutSettings::default().toggle_pause;
        }
        if self.shortcuts.show_window.trim().is_empty() {
            self.shortcuts.show_window = ShortcutSettings::default().show_window;
        }
        if self.shortcuts.screenshot_region.trim().is_empty() {
            self.shortcuts.screenshot_region = ShortcutSettings::default().screenshot_region;
        }
        if self.shortcuts.screenshot_fullscreen.trim().is_empty() {
            self.shortcuts.screenshot_fullscreen = ShortcutSettings::default().screenshot_fullscreen;
        }
        if self.shortcuts.screenshot_long.trim().is_empty() {
            self.shortcuts.screenshot_long = ShortcutSettings::default().screenshot_long;
        }
        // Migrate legacy defaults where "显示主窗口" used Ctrl+Shift+A, which
        // now belongs to region screenshot by default.
        let norm = |v: &str| crate::shortcuts::normalize_shortcut(v);
        if norm(&self.shortcuts.show_window) == "CTRL+SHIFT+A"
            && norm(&self.shortcuts.show_window) == norm(&self.shortcuts.screenshot_region)
        {
            self.shortcuts.show_window = "Ctrl+Shift+Alt+W".to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_design() {
        let s = Settings::default();
        assert_eq!(s.recording.fps, 30);
        assert_eq!(s.recording.quality, QualityPreset::Standard);
        assert_eq!(s.recording.resolution, ResolutionPreset::Auto);
        assert!(s.recording.system_audio);
        assert!(!s.recording.microphone);
        assert!(s.recording.show_cursor);
        assert!(!s.recording.click_effect);
        assert!(!s.recording.mouse_trail);
        assert_eq!(s.shortcuts.toggle_recording, "Ctrl+Shift+R");
        assert_eq!(s.shortcuts.toggle_pause, "Ctrl+Shift+P");
        assert_eq!(s.shortcuts.screenshot_region, "Ctrl+Shift+A");
        assert_eq!(s.shortcuts.screenshot_fullscreen, "Ctrl+Shift+S");
        assert_eq!(s.shortcuts.screenshot_long, "Ctrl+Shift+L");
        assert_eq!(s.theme, ThemeSetting::Light);
        assert!(s.minimize_on_record);
        assert!(s.close_to_tray);
    }

    #[test]
    fn partial_json_uses_defaults_and_normalizes() {
        let json = r#"{"recording":{"fps":144,"mode":"region"},"theme":"dark"}"#;
        let mut s: Settings = serde_json::from_str(json).unwrap();
        s.normalize();
        assert_eq!(s.recording.fps, 30);
        assert_eq!(s.recording.mode, RecordMode::Region);
        assert_eq!(s.theme, ThemeSetting::Dark);
        assert!(s.recording.show_cursor);
    }

    #[test]
    fn legacy_shortcuts_get_new_defaults_and_avoid_conflict() {
        let json = r#"{"shortcuts":{"toggleRecording":"Ctrl+Shift+R","togglePause":"Ctrl+Shift+P","showWindow":"Ctrl+Shift+A"}}"#;
        let mut s: Settings = serde_json::from_str(json).unwrap();
        s.normalize();
        assert_eq!(s.shortcuts.screenshot_region, "Ctrl+Shift+A");
        assert_eq!(s.shortcuts.show_window, "Ctrl+Shift+Alt+W");
        assert_eq!(s.shortcuts.screenshot_fullscreen, "Ctrl+Shift+S");
        assert_eq!(s.shortcuts.screenshot_long, "Ctrl+Shift+L");
    }

    #[test]
    fn enum_serialization_is_stable() {
        assert_eq!(serde_json::to_string(&ResolutionPreset::P1080).unwrap(), "\"1080p\"");
        assert_eq!(serde_json::to_string(&ResolutionPreset::P2160).unwrap(), "\"2160p\"");
        assert_eq!(serde_json::to_string(&RecordMode::Fullscreen).unwrap(), "\"fullscreen\"");
        assert_eq!(serde_json::to_string(&QualityPreset::High).unwrap(), "\"high\"");
    }

    #[test]
    fn high_frame_rates_and_4k_preset_are_supported() {
        let mut prefs = RecordingPrefs::default();
        prefs.fps = 120;
        prefs.resolution = ResolutionPreset::P2160;
        prefs.mouse_trail = true;
        prefs.normalize();
        assert_eq!(prefs.fps, 120);
        assert!(is_supported_fps(120));
        assert!(is_supported_fps(60));
        assert!(is_supported_fps(VARIABLE_FPS));
        assert!(!is_supported_fps(90));
        assert_eq!(ResolutionPreset::P2160.bounding_box(), Some((3840, 2160)));
        assert_eq!(SUPPORTED_FPS, [24, 30, 60, 120]);

        let mut legacy: RecordingPrefs = serde_json::from_str(r#"{"fps":120,"clickEffect":true}"#).unwrap();
        legacy.normalize();
        assert_eq!(legacy.fps, 120);
        assert!(legacy.click_effect);
        assert!(!legacy.mouse_trail);
    }
}
