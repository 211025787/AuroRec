use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::core::windowing;
use crate::error::{AppError, AppResult};
use crate::state::{AppState, CameraPreviewContext};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraWindowRequest {
    pub label: String,
    pub device_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraPreviewDto {
    pub label: String,
    pub device_id: String,
    pub name: String,
}

/// Serializes camera window reconciliation so concurrent sync calls (e.g. the
/// master toggle effect and device-selection effect firing together) cannot
/// create duplicate windows for the same camera.
static CAMERA_SYNC_BUSY: AtomicBool = AtomicBool::new(false);

struct CameraSyncGuard;

impl Drop for CameraSyncGuard {
    fn drop(&mut self) {
        CAMERA_SYNC_BUSY.store(false, Ordering::SeqCst);
    }
}

fn lock_camera_sync() -> CameraSyncGuard {
    while CAMERA_SYNC_BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        std::thread::sleep(Duration::from_millis(8));
    }
    CameraSyncGuard
}

fn valid_label(label: &str) -> bool {
    label.starts_with("camera-")
        && label.len() <= 64
        && label.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

/// Reconcile floating camera preview windows with the selected device list:
/// existing windows keep their position/size, removed devices close their
/// windows, and new devices get a new frameless preview window.
#[tauri::command]
pub async fn sync_camera_windows(app: AppHandle, devices: Vec<CameraWindowRequest>) -> AppResult<()> {
    let _guard = lock_camera_sync();
    let mut desired = HashSet::new();
    for device in &devices {
        if !valid_label(&device.label) {
            return Err(AppError::msg("无效的摄像头窗口标识"));
        }
        desired.insert(device.label.clone());
    }

    // Destroy windows whose device is no longer selected.
    let existing: Vec<String> = app
        .webview_windows()
        .keys()
        .filter(|label| label.starts_with("camera-"))
        .cloned()
        .collect();
    for label in existing {
        if !desired.contains(&label) {
            if let Some(window) = app.get_webview_window(&label) {
                let _ = window.destroy();
            }
        }
    }
    {
        let state = app.state::<AppState>();
        let mut previews = state.camera_previews.lock();
        previews.retain(|label, _| desired.contains(label));
    }

    for (index, device) in devices.iter().enumerate() {
        let name = if device.name.trim().is_empty() {
            format!("摄像头 {}", index + 1)
        } else {
            device.name.trim().to_string()
        };
        {
            let state = app.state::<AppState>();
            state.camera_previews.lock().insert(
                device.label.clone(),
                CameraPreviewContext {
                    label: device.label.clone(),
                    device_id: device.device_id.clone(),
                    name: name.clone(),
                },
            );
        }
        windowing::create_camera_window(&app, &device.label, &name, index)?;
    }
    Ok(())
}

#[tauri::command]
pub fn close_camera_window(app: AppHandle, label: String) -> AppResult<()> {
    if !valid_label(&label) {
        return Err(AppError::msg("无效的摄像头窗口标识"));
    }
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.destroy();
    }
    let removed = app.state::<AppState>().camera_previews.lock().remove(&label);
    if let Some(ctx) = removed {
        let _ = app.emit(
            "camera://window-closed",
            serde_json::json!({ "label": ctx.label, "deviceId": ctx.device_id, "name": ctx.name }),
        );
    }
    Ok(())
}

#[tauri::command]
pub fn close_camera_windows(app: AppHandle) -> AppResult<()> {
    windowing::close_all_camera_windows(&app);
    Ok(())
}

#[tauri::command]
pub fn get_camera_preview_context(app: AppHandle, label: String) -> AppResult<CameraPreviewDto> {
    let state = app.state::<AppState>();
    let ctx = state
        .camera_previews
        .lock()
        .get(&label)
        .cloned()
        .ok_or_else(|| AppError::msg("摄像头窗口信息已失效"))?;
    Ok(CameraPreviewDto {
        label: ctx.label,
        device_id: ctx.device_id,
        name: ctx.name,
    })
}
