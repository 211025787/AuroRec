use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::core::windowing;
use crate::error::AppResult;
use crate::state::AppState;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkContextDto {
    pub watermark_type: String,
    pub text: String,
    pub color: String,
    pub opacity: f32,
    pub font: String,
    pub font_size: f32,
    pub image: String,
    pub image_width: f64,
    pub image_height: f64,
    pub rotation: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkSyncPayload {
    pub enabled: bool,
    pub watermark_type: String,
    #[serde(default)]
    pub draw: String,
    pub image: String,
    pub image_width: f64,
    pub image_height: f64,
    pub text: String,
    pub color: String,
    pub opacity: f32,
    pub font: String,
    pub font_size: f32,
}

fn context_dto(state: &AppState) -> WatermarkContextDto {
    let prefs = state.settings.read().recording.clone();
    let rotation = state
        .watermark
        .lock()
        .as_ref()
        .map(|ctx| ctx.rotation)
        .unwrap_or(prefs.watermark_rotation);
    let (image, image_width, image_height) = match prefs.watermark_type.as_str() {
        "draw" => (prefs.watermark_draw.clone(), 240.0, 96.0),
        "image" => (
            prefs.watermark_image.clone(),
            prefs.watermark_image_width,
            prefs.watermark_image_height,
        ),
        _ => (String::new(), 0.0, 0.0),
    };
    WatermarkContextDto {
        watermark_type: prefs.watermark_type,
        text: prefs.watermark_text,
        color: prefs.watermark_color,
        opacity: prefs.watermark_opacity,
        font: prefs.watermark_font,
        font_size: prefs.watermark_font_size,
        image,
        image_width,
        image_height,
        rotation,
    }
}

#[tauri::command]
pub fn get_watermark_context(app: AppHandle) -> WatermarkContextDto {
    context_dto(&app.state::<AppState>())
}

/// Create/update (or close) the live desktop watermark preview overlay.
/// `async` keeps WebView window creation off the main-thread IPC handler.
#[tauri::command]
pub async fn sync_watermark_overlay(app: AppHandle, payload: WatermarkSyncPayload) -> AppResult<()> {
    {
        let state = app.state::<AppState>();
        let mut settings = state.settings.write();
        let record = &mut settings.recording;
        record.watermark_enabled = payload.enabled;
        record.watermark_type = payload.watermark_type;
        record.watermark_draw = payload.draw;
        record.watermark_image = payload.image;
        record.watermark_image_width = payload.image_width;
        record.watermark_image_height = payload.image_height;
        record.watermark_text = payload.text;
        record.watermark_color = payload.color;
        record.watermark_opacity = payload.opacity;
        record.watermark_font = payload.font;
        record.watermark_font_size = payload.font_size;
        settings.normalize();
    }
    if !payload.enabled {
        windowing::hide_watermark_window(&app);
        return Ok(());
    }
    if windowing::ensure_watermark_window(&app) {
        let dto = context_dto(&app.state::<AppState>());
        let _ = app.emit("watermark://update", dto);
    }
    Ok(())
}

#[tauri::command]
pub fn set_watermark_interactive(active: bool) {
    windowing::set_watermark_interactive(active);
}

#[tauri::command]
pub fn update_watermark_rotation(app: AppHandle, rotation: f64) -> AppResult<()> {
    windowing::update_watermark_rotation(&app, rotation);
    Ok(())
}

#[tauri::command]
pub fn save_watermark_geometry(app: AppHandle, rotation: Option<f64>) -> AppResult<()> {
    windowing::save_watermark_geometry(&app, rotation)
}
