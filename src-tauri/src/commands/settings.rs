use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::config::Settings;
use crate::core::event_manager::emit_settings_changed;
use crate::error::{AppError, AppResult};
use crate::shortcuts::{self, ShortcutStatus};
use crate::state::AppState;
use crate::storage::ensure_output_dir;

pub const SETTINGS_KEY: &str = "app_settings";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSettingsResult {
    pub settings: Settings,
    pub shortcuts: Vec<ShortcutStatus>,
}

/// Persist settings JSON into SQLite. Caller must have updated `state.settings`.
pub fn persist_settings(state: &AppState, settings: &Settings) -> AppResult<()> {
    let raw = serde_json::to_string(settings)?;
    state.db.set_setting(SETTINGS_KEY, &raw)?;
    Ok(())
}

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings.read().clone()
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> AppResult<SaveSettingsResult> {
    let state = app.state::<AppState>();
    let mut settings = settings;
    settings.normalize();
    settings.output_dir = settings.output_dir.trim().to_string();

    let previous = state.settings.read().clone();
    let dir_changed = previous.output_dir != settings.output_dir;
    if settings.output_dir.is_empty() {
        return Err(AppError::msg("保存目录不能为空"));
    }
    if dir_changed {
        ensure_output_dir(Path::new(&settings.output_dir))?;
    }
    if previous.auto_start != settings.auto_start {
        crate::platform::set_auto_start(settings.auto_start)
            .map_err(|error| AppError::msg(format!("设置开机启动失败：{error}")))?;
    }
    persist_settings(&state, &settings)?;
    *state.settings.write() = settings.clone();
    emit_settings_changed(&app, &settings);

    let shortcuts = if previous.shortcuts != settings.shortcuts {
        shortcuts::apply_shortcuts(&app, &settings.shortcuts)
    } else {
        shortcuts::current_status(&app)
    };
    Ok(SaveSettingsResult { settings, shortcuts })
}

/// Open a native folder picker. Must not block the UI thread.
#[tauri::command]
pub async fn pick_folder(initial: Option<String>) -> AppResult<Option<String>> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title("选择录制保存目录");
        if let Some(initial) = initial {
            let path = PathBuf::from(initial);
            if path.is_dir() {
                dialog = dialog.set_directory(path);
            }
        }
        dialog.pick_folder()
    })
    .await
    .map_err(|error| AppError::msg(format!("打开目录选择器失败：{error}")))?;
    Ok(picked.map(|path| path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub fn get_shortcut_status(app: AppHandle) -> Vec<ShortcutStatus> {
    shortcuts::current_status(&app)
}

/// Enter (`true`) or leave (`false`) shortcut capture mode. Entering releases
/// our global hotkeys temporarily; leaving re-registers saved shortcuts.
#[tauri::command]
pub fn set_shortcut_capture(app: AppHandle, active: bool) -> AppResult<()> {
    shortcuts::set_capture_mode(&app, active);
    Ok(())
}
