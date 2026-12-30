use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};

use crate::config::RecordMode;
use crate::error::{AppError, AppResult};
use crate::platform;

/// Minimal free space required before a recording may start (200 MB).
pub const MIN_FREE_DISK_BYTES: u64 = 200 * 1024 * 1024;

const INVALID_FILENAME_CHARS: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// `YYYY-MM-DD_HH-mm-ss`
pub fn format_timestamp(dt: &DateTime<Local>) -> String {
    dt.format("%Y-%m-%d_%H-%M-%S").to_string()
}

pub fn mode_label(mode: RecordMode) -> &'static str {
    mode.label()
}

/// `YYYY-MM-DD_HH-mm-ss_录制类型.mp4`
pub fn build_output_filename(mode: RecordMode, dt: &DateTime<Local>) -> String {
    format!("{}_{}.mp4", format_timestamp(dt), mode_label(mode))
}

/// Resolve a unique output path inside `dir` for the given format extension.
pub fn unique_output_path(dir: &Path, mode: RecordMode, dt: &DateTime<Local>, format: &str) -> PathBuf {
    let ext = format.trim().to_ascii_lowercase();
    let ext = if ext.is_empty() { "mp4".to_string() } else { ext };
    let base = format!("{}_{}", format_timestamp(dt), mode_label(mode));
    let first = dir.join(format!("{base}.{ext}"));
    if !first.exists() {
        return first;
    }
    for index in 1..10_000u32 {
        let candidate = dir.join(format!("{base}_{index}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{base}_{}.{ext}", uuid::Uuid::new_v4().simple()))
}

/// Temporary working file placed next to the final output so the final rename
/// is atomic. MP4/MOV both use the ISO BMFF container, so the temp suffix is
/// `.part.mp4`; GIF and standalone audio keep their own extension.
pub fn temp_path_for(final_path: &Path) -> PathBuf {
    let stem = final_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "recording".into());
    let ext = final_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let temp_ext = match ext.as_str() {
        "gif" => "gif",
        "mp3" | "aac" | "wav" | "flac" => ext.as_str(),
        _ => "mp4",
    };
    final_path.with_file_name(format!("{stem}.part.{temp_ext}"))
}

/// Sidecar path for the standalone audio export next to `video_path`.
pub fn unique_audio_path(video_path: &Path, audio_ext: &str) -> PathBuf {
    let ext = audio_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let dir = video_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = video_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "recording".into());
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for index in 1..10_000u32 {
        let candidate = dir.join(format!("{stem}_{index}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}_{}.{ext}", uuid::Uuid::new_v4().simple()))
}

/// Ensure the output directory exists and is writable.
pub fn ensure_output_dir(dir: &Path) -> AppResult<()> {
    if dir.as_os_str().is_empty() {
        return Err(AppError::msg("保存目录无效，请在设置中选择一个有效的目录"));
    }
    std::fs::create_dir_all(dir).map_err(|e| AppError::msg(format!("无法创建保存目录 {}：{e}", dir.display())))?;
    let probe = dir.join(format!(".aurorec-write-test-{}", uuid::Uuid::new_v4().simple()));
    std::fs::write(&probe, b"ok").map_err(|e| AppError::msg(format!("保存目录不可写 {}：{e}", dir.display())))?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// Verify the target volume has enough free space.
pub fn check_disk_space(dir: &Path) -> AppResult<u64> {
    match platform::free_disk_space(dir) {
        Some(free) if free < MIN_FREE_DISK_BYTES => Err(AppError::msg(format!(
            "磁盘空间不足，至少需要 {} MB 可用空间（当前可用 {} MB）",
            MIN_FREE_DISK_BYTES / 1024 / 1024,
            free / 1024 / 1024
        ))),
        Some(free) => Ok(free),
        None => Err(AppError::msg(format!("无法读取磁盘可用空间：{}", dir.display()))),
    }
}

/// Remove stale temporary files left behind by an interrupted recording.
/// Only files older than 7 days are removed so recently crashed recordings can
/// still be recovered manually.
pub fn cleanup_stale_temp_files(dir: &Path) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.contains(".part.") {
            continue;
        }
        let is_stale = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|modified| now.duration_since(modified).ok())
            .map(|age| age.as_secs() > 7 * 24 * 3600)
            .unwrap_or(false);
        if is_stale {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Sanitize a user supplied filename (without path separators or control chars).
pub fn sanitize_filename(name: &str) -> String {
    let mut cleaned: String = name
        .chars()
        .filter(|c| !INVALID_FILENAME_CHARS.contains(c) && !c.is_control())
        .collect();
    // Windows forbids trailing dots and spaces.
    cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.len() > 120 {
        cleaned.truncate(120);
        cleaned = cleaned.trim_end().to_string();
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn filename_rule() {
        let dt = Local.with_ymd_and_hms(2026, 12, 15, 21, 30, 5).unwrap();
        assert_eq!(build_output_filename(RecordMode::Fullscreen, &dt), "2026-12-15_21-30-05_全屏.mp4");
        assert_eq!(build_output_filename(RecordMode::Region, &dt), "2026-12-15_21-30-05_区域.mp4");
        assert_eq!(build_output_filename(RecordMode::Window, &dt), "2026-12-15_21-30-05_窗口.mp4");
    }

    #[test]
    fn unique_path_appends_suffix() {
        let dir = std::env::temp_dir().join(format!("aurorec-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let dt = Local.with_ymd_and_hms(2026, 12, 15, 9, 8, 7).unwrap();
        let first = unique_output_path(&dir, RecordMode::Fullscreen, &dt, "mp4");
        assert!(first.ends_with("2026-12-15_09-08-07_全屏.mp4"));
        std::fs::write(&first, b"x").unwrap();
        let second = unique_output_path(&dir, RecordMode::Fullscreen, &dt, "mp4");
        assert!(second.ends_with("2026-12-15_09-08-07_全屏_1.mp4"));
        let temp = temp_path_for(&second);
        assert!(temp.ends_with("2026-12-15_09-08-07_全屏_1.part.mp4"));
        let gif = unique_output_path(&dir, RecordMode::Fullscreen, &dt, "gif");
        assert!(gif.ends_with("2026-12-15_09-08-07_全屏.gif"));
        let gif_temp = temp_path_for(&gif);
        assert!(gif_temp.ends_with("2026-12-15_09-08-07_全屏.part.gif"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_rejects_invalid_chars() {
        assert_eq!(sanitize_filename("a/b:c*d?.mp4"), "abcd.mp4");
        assert_eq!(sanitize_filename("  我的录屏..  "), "我的录屏");
    }
}
