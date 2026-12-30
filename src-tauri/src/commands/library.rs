use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::core::recording_manager::remove_recording_files;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::storage::{sanitize_filename, thumbnail_data_url, RecordingRecord};

fn find_record(app: &AppHandle, id: &str) -> AppResult<RecordingRecord> {
    let state = app.state::<AppState>();
    state.db.get_recording(id)?.ok_or_else(|| AppError::msg("录制记录不存在，可能已被删除"))
}

#[tauri::command]
pub async fn get_recordings(app: AppHandle) -> AppResult<Vec<RecordingRecord>> {
    let db = app.state::<AppState>().db.clone();
    let records = db.list_recordings()?;
    let mut alive = Vec::with_capacity(records.len());
    for record in records {
        if Path::new(&record.file_path).exists() {
            alive.push(record);
        } else {
            // The video was removed outside the app: drop the stale DB row and
            // any leftover thumbnail so the list stays in sync with disk.
            let _ = db.delete_recording_row(&record.id);
            remove_recording_files(&record);
        }
    }
    Ok(alive)
}

#[tauri::command]
pub async fn delete_recording(app: AppHandle, id: String) -> AppResult<()> {
    let state = app.state::<AppState>();
    let record = state.db.delete_recording_row(&id)?.ok_or_else(|| AppError::msg("录制记录不存在，可能已被删除"))?;
    remove_recording_files(&record);
    Ok(())
}

#[tauri::command]
pub async fn delete_recordings(app: AppHandle, ids: Vec<String>) -> AppResult<Vec<String>> {
    let state = app.state::<AppState>();
    let mut deleted = Vec::new();
    for id in ids {
        if let Ok(Some(record)) = state.db.delete_recording_row(&id) {
            remove_recording_files(&record);
            deleted.push(id);
        }
    }
    Ok(deleted)
}

#[tauri::command]
pub async fn rename_recording(app: AppHandle, id: String, new_name: String) -> AppResult<RecordingRecord> {
    let state = app.state::<AppState>();
    let record = state.db.get_recording(&id)?.ok_or_else(|| AppError::msg("录制记录不存在，可能已被删除"))?;

    let cleaned = sanitize_filename(&new_name);
    let base = {
        let lower = cleaned.to_ascii_lowercase();
        let mut stripped = None;
        for ext in [".mp4", ".mov", ".gif"] {
            if lower.ends_with(ext) {
                stripped = Some(cleaned[..cleaned.len() - ext.len()].to_string());
                break;
            }
        }
        stripped
            .unwrap_or(cleaned)
            .trim()
            .trim_end_matches(['.', ' '])
            .to_string()
    };
    if base.is_empty() {
        return Err(AppError::msg("文件名不能为空"));
    }
    let ext = std::path::Path::new(&record.filename)
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .filter(|value| matches!(value.as_str(), "mp4" | "mov" | "gif"))
        .unwrap_or_else(|| match record.format.to_ascii_lowercase().as_str() {
            "mov" => "mov".to_string(),
            "gif" => "gif".to_string(),
            _ => "mp4".to_string(),
        });
    let new_filename = format!("{base}.{ext}");
    if new_filename == record.filename {
        return Ok(record);
    }

    let old_path = PathBuf::from(&record.file_path);
    if !old_path.exists() {
        return Err(AppError::msg("原始视频文件不存在，无法重命名"));
    }
    let parent = old_path.parent().ok_or_else(|| AppError::msg("无法解析录制文件所在目录"))?;
    let new_path = parent.join(&new_filename);
    if new_path.exists() {
        return Err(AppError::msg(format!("同名文件已存在：{new_filename}")));
    }
    std::fs::rename(&old_path, &new_path).map_err(|e| AppError::msg(format!("重命名文件失败：{e}")))?;

    let new_path_string = new_path.to_string_lossy().into_owned();
    if let Err(error) = state.db.update_recording_file(&id, &new_filename, &new_path_string) {
        // Roll back the filesystem rename to keep DB and disk consistent.
        let _ = std::fs::rename(&new_path, &old_path);
        return Err(error.into());
    }
    // Keep the optional standalone audio sidecar in sync with the new name.
    let mut new_audio_path: Option<String> = None;
    let mut renamed_audio: Option<(PathBuf, PathBuf)> = None;
    if let Some(audio) = &record.audio_file_path {
        let audio_path = PathBuf::from(audio);
        if audio_path.exists() {
            let audio_ext = audio_path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("mp3")
                .to_ascii_lowercase();
            if let Some(parent) = audio_path.parent() {
                let candidate = parent.join(format!("{base}.{audio_ext}"));
                if !candidate.exists() {
                    if std::fs::rename(&audio_path, &candidate).is_ok() {
                        new_audio_path = Some(candidate.to_string_lossy().into_owned());
                        renamed_audio = Some((audio_path.clone(), candidate));
                    }
                }
            }
        }
    }
    if let Err(error) = state.db.update_recording_audio_path(&id, new_audio_path.as_deref()) {
        tracing::warn!("failed to update audio path after rename: {error}");
        if let Some((old_audio, new_audio)) = renamed_audio {
            let _ = std::fs::rename(&new_audio, &old_audio);
        }
        let _ = std::fs::rename(&new_path, &old_path);
        let _ = state.db.update_recording_file(&id, &record.filename, &record.file_path);
        return Err(error.into());
    }
    let mut updated = record;
    updated.filename = new_filename;
    updated.file_path = new_path_string;
    if renamed_audio.is_some() {
        updated.audio_file_path = new_audio_path;
    }
    Ok(updated)
}

#[tauri::command]
pub async fn open_recording(app: AppHandle, id: String) -> AppResult<()> {
    let record = find_record(&app, &id)?;
    if !Path::new(&record.file_path).exists() {
        return Err(AppError::msg("视频文件不存在，可能已被移动或删除"));
    }
    app.opener()
        .open_path(record.file_path.clone(), None::<&str>)
        .map_err(|e| AppError::msg(format!("无法打开视频文件：{e}")))
}

#[tauri::command]
pub async fn reveal_recording(app: AppHandle, id: String) -> AppResult<()> {
    let record = find_record(&app, &id)?;
    if !Path::new(&record.file_path).exists() {
        return Err(AppError::msg("视频文件不存在，可能已被移动或删除"));
    }
    app.opener()
        .reveal_item_in_dir(&record.file_path)
        .map_err(|e| AppError::msg(format!("无法在文件夹中定位文件：{e}")))
}

#[tauri::command]
pub async fn open_recording_audio(app: AppHandle, id: String) -> AppResult<()> {
    let record = find_record(&app, &id)?;
    let audio = record
        .audio_file_path
        .ok_or_else(|| AppError::msg("该录制没有额外保存的音频文件"))?;
    if !Path::new(&audio).exists() {
        return Err(AppError::msg("音频文件不存在，可能已被移动或删除"));
    }
    app.opener()
        .open_path(audio, None::<&str>)
        .map_err(|e| AppError::msg(format!("无法打开音频文件：{e}")))
}

#[tauri::command]
pub async fn reveal_recording_audio(app: AppHandle, id: String) -> AppResult<()> {
    let record = find_record(&app, &id)?;
    let audio = record
        .audio_file_path
        .ok_or_else(|| AppError::msg("该录制没有额外保存的音频文件"))?;
    if !Path::new(&audio).exists() {
        return Err(AppError::msg("音频文件不存在，可能已被移动或删除"));
    }
    app.opener()
        .reveal_item_in_dir(&audio)
        .map_err(|e| AppError::msg(format!("无法在文件夹中定位音频文件：{e}")))
}

#[tauri::command]
pub async fn get_thumbnail(app: AppHandle, id: String) -> Option<String> {
    let state = app.state::<AppState>();
    let record = state.db.get_recording(&id).ok().flatten()?;
    let thumbnail_path = record.thumbnail_path?;
    thumbnail_data_url(Path::new(&thumbnail_path))
}

/// Delete a recording and its files by id (used internally on failures).
#[allow(dead_code)]
pub fn delete_record_files(app: &AppHandle, id: &str) -> AppResult<()> {
    let state = app.state::<AppState>();
    if let Some(record) = state.db.get_recording(id)? {
        remove_recording_files(&record);
        state.db.delete_recording_row(id)?;
    }
    Ok(())
}
