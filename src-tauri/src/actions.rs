//! Shared user actions triggered from the tray, global shortcuts and tray menu.

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::core::event_manager::emit_exit_requested;
use crate::core::recording_manager::StartRecordingRequest;
use crate::core::recording_state::RecordingState;
use crate::core::windowing;
use crate::state::AppState;

/// Start or stop recording (global "开始 / 停止录制" shortcut).
pub fn toggle_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    match state.manager.state() {
        RecordingState::Recording | RecordingState::Paused => stop_recording(app),
        RecordingState::Idle | RecordingState::Completed | RecordingState::Failed => {
            let prefs = state.settings.read().recording.clone();
            let request = StartRecordingRequest::from_prefs(&prefs);
            let manager = state.manager.clone();
            let app_clone = app.clone();
            let _ = std::thread::Builder::new().name("aurorec-start".into()).spawn(move || {
                if let Err(error) = manager.start(&app_clone, request) {
                    tracing::warn!("start recording failed: {error}");
                }
            });
        }
        RecordingState::Preparing | RecordingState::Stopping => {}
    }
}

/// Pause or resume the active recording ("暂停 / 恢复录制" shortcut).
pub fn toggle_pause(app: &AppHandle) {
    let state = app.state::<AppState>();
    let manager = state.manager.clone();
    let app_clone = app.clone();
    let _ = std::thread::Builder::new().name("aurorec-pause".into()).spawn(move || {
        let result = match manager.state() {
            RecordingState::Recording => manager.pause(&app_clone).map(|_| ()),
            RecordingState::Paused => manager.resume(&app_clone).map(|_| ()),
            _ => Ok(()),
        };
        if let Err(error) = result {
            tracing::warn!("pause/resume failed: {error}");
        }
    });
}

/// Stop the active recording in the background.
pub fn stop_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    let manager = state.manager.clone();
    let app_clone = app.clone();
    let _ = std::thread::Builder::new().name("aurorec-stop".into()).spawn(move || {
        if let Err(error) = manager.stop(&app_clone) {
            tracing::warn!("stop recording failed: {error}");
        }
    });
}

/// Open the configured output directory in Explorer.
pub fn open_output_dir(app: &AppHandle) {
    let state = app.state::<AppState>();
    let dir = state.settings.read().output_dir.clone();
    if dir.trim().is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    if let Err(error) = app.opener().open_path(dir.clone(), None::<&str>) {
        tracing::warn!("failed to open output directory {dir}: {error}");
    }
}

/// Tray "退出软件": when recording, show the main window and ask the user to
/// confirm stopping the recording before quitting.
pub fn request_exit(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.manager.is_busy() || state.manager.is_active_recording() {
        windowing::show_main_window(app);
        emit_exit_requested(app);
    } else {
        state.allow_exit.store(true, Ordering::SeqCst);
        app.exit(0);
    }
}

/// User confirmed quitting while recording: stop & finalize, then exit.
pub fn confirm_exit(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.allow_exit.store(true, Ordering::SeqCst);
    let manager = state.manager.clone();
    if manager.is_active_recording() {
        let _ = manager.stop(app);
    }
    app.exit(0);
}
