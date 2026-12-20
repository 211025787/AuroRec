use tauri::{AppHandle, Manager};

use crate::core::recording_manager::StartRecordingRequest;
use crate::core::recording_state::RecordingStateView;
use crate::error::AppResult;
use crate::state::AppState;

#[tauri::command]
pub async fn start_recording(app: AppHandle, request: StartRecordingRequest) -> AppResult<RecordingStateView> {
    let manager = app.state::<AppState>().manager.clone();
    manager.start(&app, request)
}

#[tauri::command]
pub async fn pause_recording(app: AppHandle) -> AppResult<RecordingStateView> {
    let manager = app.state::<AppState>().manager.clone();
    manager.pause(&app)
}

#[tauri::command]
pub async fn resume_recording(app: AppHandle) -> AppResult<RecordingStateView> {
    let manager = app.state::<AppState>().manager.clone();
    manager.resume(&app)
}

#[tauri::command]
pub async fn stop_recording(app: AppHandle) -> AppResult<RecordingStateView> {
    let manager = app.state::<AppState>().manager.clone();
    manager.stop(&app)
}

#[tauri::command]
pub fn get_recording_state(app: AppHandle) -> RecordingStateView {
    app.state::<AppState>().manager.view()
}

#[tauri::command]
pub fn get_last_completion(app: AppHandle) -> Option<crate::storage::RecordingRecord> {
    app.state::<AppState>().last_completion.lock().clone()
}

#[tauri::command]
pub fn clear_last_completion(app: AppHandle) {
    *app.state::<AppState>().last_completion.lock() = None;
}
