use tauri::{AppHandle, Emitter, Manager};

use crate::core::windowing;
use crate::error::AppResult;
use crate::state::{AnnotationState, AppState};

#[tauri::command]
pub fn get_annotation_context(app: AppHandle) -> AnnotationState {
    app.try_state::<AppState>()
        .and_then(|state| state.annotation.lock().clone())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn set_annotation_state(
    app: AppHandle,
    active: bool,
    tool: Option<String>,
    color: Option<String>,
) -> AppResult<AnnotationState> {
    let next = {
        let state = app.state::<AppState>();
        let mut guard = state.annotation.lock();
        let mut value = guard.clone().unwrap_or_default();
        value.active = active;
        if let Some(tool) = tool {
            if matches!(tool.as_str(), "rect" | "pen" | "arrow" | "text" | "eraser") {
                value.tool = tool;
            }
        }
        if let Some(color) = color {
            if color.starts_with('#') && (color.len() == 7 || color.len() == 9) {
                value.color = color;
            }
        }
        *guard = Some(value.clone());
        value
    };
    if next.active {
        windowing::show_annotation_overlay(&app)?;
    } else {
        windowing::hide_annotation_overlay(&app);
    }
    let _ = app.emit("annotation://state", next.clone());
    Ok(next)
}

#[tauri::command]
pub fn annotation_command(app: AppHandle, command: String) {
    let _ = app.emit("annotation://command", command);
}

#[tauri::command]
pub async fn set_toolbar_content_width(width: f64) {
    windowing::set_toolbar_content_width(width);
}

#[tauri::command]
pub async fn set_toolbar_expanded(app: AppHandle, expanded: bool) {
    windowing::set_toolbar_expanded(&app, expanded);
}
