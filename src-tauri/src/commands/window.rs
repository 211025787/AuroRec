use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager};

use crate::error::AppResult;
use crate::state::AppState;

#[tauri::command]
pub fn window_minimize(app: AppHandle, label: Option<String>) -> AppResult<()> {
    let label = label.unwrap_or_else(|| crate::core::windowing::MAIN_LABEL.to_string());
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.minimize();
    }
    Ok(())
}

#[tauri::command]
pub fn window_toggle_maximize(app: AppHandle) -> AppResult<()> {
    if let Some(window) = app.get_webview_window(crate::core::windowing::MAIN_LABEL) {
        if window.is_maximized().unwrap_or(false) {
            let _ = window.unmaximize();
        } else {
            let _ = window.maximize();
        }
    }
    Ok(())
}

#[tauri::command]
pub fn window_is_maximized(app: AppHandle) -> bool {
    app.get_webview_window(crate::core::windowing::MAIN_LABEL)
        .and_then(|window| window.is_maximized().ok())
        .unwrap_or(false)
}

#[tauri::command]
pub fn window_set_fullscreen(app: AppHandle, fullscreen: bool) -> AppResult<()> {
    if let Some(window) = app.get_webview_window(crate::core::windowing::MAIN_LABEL) {
        if fullscreen && window.is_maximized().unwrap_or(false) {
            let _ = window.unmaximize();
        }
        let _ = window.set_fullscreen(fullscreen);
    }
    Ok(())
}

#[tauri::command]
pub fn window_is_fullscreen(app: AppHandle) -> bool {
    app.get_webview_window(crate::core::windowing::MAIN_LABEL)
        .and_then(|window| window.is_fullscreen().ok())
        .unwrap_or(false)
}

/// Custom title-bar close button: hides to tray (or quits when tray behavior
/// is disabled and no recording is active).
#[tauri::command]
pub async fn window_close(app: AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    let close_to_tray = state.settings.read().close_to_tray;
    let busy = state.manager.is_busy();
    if close_to_tray || busy {
        if let Some(window) = app.get_webview_window(crate::core::windowing::MAIN_LABEL) {
            let _ = window.hide();
        }
    } else {
        state.allow_exit.store(true, Ordering::SeqCst);
        app.exit(0);
    }
    Ok(())
}

/// Called by the frontend after the user confirms "still recording" exit.
#[tauri::command]
pub async fn confirm_exit(app: AppHandle) -> AppResult<()> {
    crate::actions::confirm_exit(&app);
    Ok(())
}
