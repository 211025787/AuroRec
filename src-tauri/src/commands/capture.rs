use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::capture::CaptureSources;
use crate::core::event_manager::{emit_region_changed, emit_settings_changed};
use crate::core::windowing;
use crate::error::{AppError, AppResult};
use crate::platform;
use crate::core::recording_manager::StartRecordingRequest;
use crate::state::{AppState, RegionContext, RegionPurpose};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionStatus {
    pub screen_capture: bool,
    pub microphone: bool,
    pub notes: Vec<String>,
}

#[tauri::command]
pub async fn get_capture_sources() -> AppResult<CaptureSources> {
    Ok(CaptureSources { monitors: platform::enumerate_monitors(), windows: platform::enumerate_windows() })
}

#[tauri::command]
pub async fn check_permissions() -> PermissionStatus {
    let mut notes = Vec::new();
    let screen_capture = platform::capture_supported();
    if !screen_capture {
        notes.push("当前系统不支持屏幕采集，需要 Windows 10 1903 及以上版本。".to_string());
    }
    let devices = tauri::async_runtime::spawn_blocking(crate::audio::enumerate_audio_devices)
        .await
        .unwrap_or_default();
    let microphone = !devices.input_devices.is_empty();
    if !microphone {
        notes.push("未检测到可用的麦克风设备。".to_string());
    }
    notes.push("如果无法录制系统声音或麦克风，请在 Windows 设置 → 隐私和安全性 → 麦克风中允许桌面应用访问。".to_string());
    PermissionStatus { screen_capture, microphone, notes }
}

/// Open the transparent region selection overlay on the chosen monitor.
#[tauri::command]
pub async fn open_region_selector(app: AppHandle, monitor_id: Option<String>) -> AppResult<()> {
    windowing::open_region_selector(&app, monitor_id.as_deref())?;
    Ok(())
}

/// Context (monitor bounds) for the region selector overlay window.
#[tauri::command]
pub async fn get_region_context(app: AppHandle) -> AppResult<RegionContext> {
    let state = app.state::<AppState>();
    let context = state
        .region_selector
        .lock()
        .clone()
        .ok_or_else(|| AppError::msg("区域选择窗口已失效，请重新打开"))?;
    Ok(context.into())
}

/// Selection rectangle in monitor-relative physical pixels.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionSelectionRequest {
    pub monitor_id: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Confirm a region selection, persist it as the last used region and close the overlay.
#[tauri::command]
pub async fn set_pending_region(app: AppHandle, region: RegionSelectionRequest) -> AppResult<crate::config::RegionRect> {
    let state = app.state::<AppState>();
    let context = state
        .region_selector
        .lock()
        .clone()
        .ok_or_else(|| AppError::msg("区域选择已失效，请重新框选"))?;
    if let Some(monitor_id) = &region.monitor_id {
        if monitor_id != &context.monitor_id {
            return Err(AppError::msg("所选区域与显示器不匹配，请重新框选"));
        }
    }
    let max_w = context.monitor_width as i32;
    let max_h = context.monitor_height as i32;
    let rel_x = region.x.clamp(0, (max_w - 2).max(0));
    let rel_y = region.y.clamp(0, (max_h - 2).max(0));
    let width = region.width.min((max_w - rel_x).max(0) as u32);
    let height = region.height.min((max_h - rel_y).max(0) as u32);
    if width < 16 || height < 16 {
        return Err(AppError::msg("录制区域过小，请重新框选"));
    }
    let global = crate::config::RegionRect {
        x: context.monitor_x + rel_x,
        y: context.monitor_y + rel_y,
        width,
        height,
    };

    let updated = {
        let mut settings = state.settings.write();
        settings.recording.region = Some(global);
        settings.recording.mode = crate::config::RecordMode::Region;
        settings.recording.monitor_id = Some(context.monitor_id.clone());
        settings.normalize();
        settings.clone()
    };
    crate::commands::settings::persist_settings(&state, &updated)?;
    emit_settings_changed(&app, &updated);
    emit_region_changed(&app, Some(global));
    windowing::close_region_selector(&app);
    Ok(global)
}

/// Confirm a recording region selection and immediately start recording, just
/// like the global recording shortcut (floating toolbar appears right away).
#[tauri::command]
pub async fn start_region_recording(app: AppHandle, region: RegionSelectionRequest) -> AppResult<()> {
    let state = app.state::<AppState>();
    let context = state
        .region_selector
        .lock()
        .clone()
        .ok_or_else(|| AppError::msg("区域选择已失效，请重新框选"))?;
    if context.purpose != RegionPurpose::Recording {
        return Err(AppError::msg("当前区域选择并非录制模式"));
    }
    if let Some(monitor_id) = &region.monitor_id {
        if monitor_id != &context.monitor_id {
            return Err(AppError::msg("所选区域与显示器不匹配，请重新框选"));
        }
    }
    let max_w = context.monitor_width as i32;
    let max_h = context.monitor_height as i32;
    let rel_x = region.x.clamp(0, (max_w - 2).max(0));
    let rel_y = region.y.clamp(0, (max_h - 2).max(0));
    let width = region.width.min((max_w - rel_x).max(0) as u32);
    let height = region.height.min((max_h - rel_y).max(0) as u32);
    if width < 16 || height < 16 {
        return Err(AppError::msg("录制区域过小，请重新框选"));
    }
    let global = crate::config::RegionRect {
        x: context.monitor_x + rel_x,
        y: context.monitor_y + rel_y,
        width,
        height,
    };
    let updated = {
        let mut settings = state.settings.write();
        settings.recording.region = Some(global);
        settings.recording.mode = crate::config::RecordMode::Region;
        settings.recording.monitor_id = Some(context.monitor_id.clone());
        settings.normalize();
        settings.clone()
    };
    crate::commands::settings::persist_settings(&state, &updated)?;
    emit_settings_changed(&app, &updated);
    emit_region_changed(&app, Some(global));
    windowing::dismiss_region_selector(&app);
    let request = StartRecordingRequest::from_prefs(&updated.recording);
    let manager = state.manager.clone();
    if let Err(error) = manager.start(&app, request) {
        windowing::show_main_window(&app);
        return Err(error);
    }
    Ok(())
}

/// Cancel the region selection (Esc / cancel button).
#[tauri::command]
pub async fn cancel_region_selector(app: AppHandle) -> AppResult<()> {
    windowing::cancel_region_selector(&app);
    Ok(())
}

/// Show (or hide) the breathing highlight border around a target window.
/// `restore` restores the window first when it is minimized (user picked it).
#[tauri::command]
pub fn set_window_highlight(hwnd: Option<i64>, restore: Option<bool>) -> AppResult<()> {
    crate::core::highlight::set_highlight_window(hwnd, restore.unwrap_or(false));
    Ok(())
}
