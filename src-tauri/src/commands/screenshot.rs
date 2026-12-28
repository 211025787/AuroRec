use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::config::RegionRect;
use crate::core::windowing;
use crate::error::{AppError, AppResult};
use crate::core::event_manager::emit;
use crate::screenshot::{
    self, LongPreviewEvent, LongRegionPayload, LongShotRequest, ScreenshotView, TakeScreenshotRequest,
    EVENT_SCREENSHOT_LONG_REGION,
};
use crate::platform;
use crate::state::{AppState, ImmersiveContext, RegionPurpose};

#[tauri::command]
pub async fn take_screenshot(app: AppHandle, req: TakeScreenshotRequest) -> AppResult<ScreenshotView> {
    tauri::async_runtime::spawn_blocking(move || screenshot::take_screenshot_blocking(&app, &req))
        .await
        .map_err(|error| AppError::msg(format!("截图任务失败：{error}")))?
}

#[tauri::command]
pub async fn open_screenshot_region_selector(
    app: AppHandle,
    monitor_id: Option<String>,
    delay_secs: Option<u32>,
    include_cursor: Option<bool>,
) -> AppResult<()> {
    windowing::open_screenshot_region_selector(
        &app,
        monitor_id.as_deref(),
        delay_secs.unwrap_or(0),
        include_cursor.unwrap_or(true),
    )?;
    Ok(())
}

/// Validate a region selection coming from the region-selector overlay and
/// turn it into a global physical rectangle (monitor offset applied).
fn global_region_from_context(
    context: &crate::state::RegionSelectorContext,
    region: &RegionRect,
) -> AppResult<RegionRect> {
    let max_w = context.monitor_width as i32;
    let max_h = context.monitor_height as i32;
    let rel_x = region.x.clamp(0, (max_w - 2).max(0));
    let rel_y = region.y.clamp(0, (max_h - 2).max(0));
    let width = region.width.min((max_w - rel_x).max(0) as u32);
    let height = region.height.min((max_h - rel_y).max(0) as u32);
    if width < 16 || height < 16 {
        return Err(AppError::msg("截图区域过小，请重新框选"));
    }
    Ok(RegionRect { x: context.monitor_x + rel_x, y: context.monitor_y + rel_y, width, height })
}

#[tauri::command]
pub async fn confirm_screenshot_region(
    app: AppHandle,
    monitor_id: Option<String>,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> AppResult<ScreenshotView> {
    let context = {
        let state = app.state::<AppState>();
        let ctx = state
            .region_selector
            .lock()
            .clone()
            .ok_or_else(|| AppError::msg("截图区域选择已失效，请重新框选"))?;
        if ctx.purpose != RegionPurpose::Screenshot {
            return Err(AppError::msg("当前区域选择并非截图模式"));
        }
        if let Some(id) = &monitor_id {
            if id != &ctx.monitor_id {
                return Err(AppError::msg("所选区域与显示器不匹配，请重新框选"));
            }
        }
        ctx
    };
    let global = global_region_from_context(&context, &RegionRect { x, y, width, height })?;
    let req = TakeScreenshotRequest {
        mode: "region".into(),
        monitor_id: Some(context.monitor_id),
        window_id: None,
        region: Some(global),
        delay_secs: context.screenshot_delay_secs,
        include_cursor: context.include_cursor,
    };
    let app_for_cleanup = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let app_for_capture = app.clone();
        screenshot::take_screenshot_region_blocking(&app_for_capture, &req)
    })
    .await
    .map_err(|error| AppError::msg(format!("截图任务失败：{error}")))?;
    if result.is_err() {
        windowing::dismiss_region_selector(&app_for_cleanup);
        windowing::restore_main_after_screenshot(&app_for_cleanup);
    }
    result
}


#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotPickerDto {
    pub monitor_id: String,
    pub x: i32,
    pub y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale_factor: f64,
    pub delay_secs: u32,
    pub include_cursor: bool,
    pub cursor_x: Option<i32>,
    pub cursor_y: Option<i32>,
    pub windows: Vec<platform::PickableWindow>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PickScreenshotRequest {
    pub window_id: Option<i64>,
    pub region: Option<RegionRect>,
    pub monitor_id: Option<String>,
    pub delay_secs: Option<u32>,
    pub include_cursor: Option<bool>,
}

#[tauri::command]
pub fn get_screenshot_picker_context(app: AppHandle) -> AppResult<ScreenshotPickerDto> {
    let state = app.state::<AppState>();
    let ctx = state
        .screenshot_picker
        .lock()
        .clone()
        .ok_or_else(|| AppError::msg("截图选择器已失效，请重新触发"))?;
    Ok(ScreenshotPickerDto {
        monitor_id: ctx.monitor_id,
        x: ctx.monitor_x,
        y: ctx.monitor_y,
        monitor_width: ctx.monitor_width,
        monitor_height: ctx.monitor_height,
        scale_factor: ctx.scale_factor,
        delay_secs: ctx.delay_secs,
        include_cursor: ctx.include_cursor,
        cursor_x: platform::cursor_position().map(|(x, _)| x),
        cursor_y: platform::cursor_position().map(|(_, y)| y),
        windows: platform::pickable_windows(),
    })
}

#[tauri::command]
pub async fn pick_screenshot(app: AppHandle, req: PickScreenshotRequest) -> AppResult<ScreenshotView> {
    let (fallback_monitor, fallback_delay, fallback_cursor) = {
        let state = app.state::<AppState>();
        let ctx = state.screenshot_picker.lock().clone();
        (
            ctx.as_ref().map(|c| c.monitor_id.clone()),
            ctx.as_ref().map(|c| c.delay_secs).unwrap_or(0),
            ctx.as_ref().map(|c| c.include_cursor).unwrap_or(true),
        )
    };
    let delay_secs = req.delay_secs.unwrap_or(fallback_delay);
    let include_cursor = req.include_cursor.unwrap_or(fallback_cursor);
    let take = if let Some(window_id) = req.window_id {
        TakeScreenshotRequest {
            mode: "window".into(),
            monitor_id: None,
            window_id: Some(window_id),
            region: None,
            delay_secs,
            include_cursor,
        }
    } else if let Some(region) = req.region {
        TakeScreenshotRequest {
            mode: "region".into(),
            monitor_id: req.monitor_id.clone().or(fallback_monitor),
            window_id: None,
            region: Some(region),
            delay_secs,
            include_cursor,
        }
    } else {
        TakeScreenshotRequest {
            mode: "fullscreen".into(),
            monitor_id: req.monitor_id.clone().or(fallback_monitor),
            window_id: None,
            region: None,
            delay_secs,
            include_cursor,
        }
    };
    let app_for_emit = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || screenshot::take_screenshot_blocking(&app, &take))
        .await
        .map_err(|error| AppError::msg(format!("截图任务失败：{error}")))?;
    if let Err(error) = &result {
        windowing::close_screenshot_picker(&app_for_emit);
        windowing::restore_main_after_screenshot(&app_for_emit);
        emit(
            &app_for_emit,
            crate::core::event_manager::EVENT_ERROR,
            crate::core::event_manager::ErrorEvent { code: "screenshot-error".into(), message: error.to_string() },
        );
    }
    result
}

#[tauri::command]
pub fn raise_picker_window(app: AppHandle, window_id: i64) -> AppResult<()> {
    let active = app.state::<AppState>().screenshot_picker.lock().is_some();
    if active {
        platform::raise_window_no_activate(window_id);
        // Keep the picker overlay above the raised window.
        if let Some(picker) = app.get_webview_window(windowing::SCREENSHOT_PICKER_LABEL) {
            if let Ok(handle) = picker.hwnd() {
                platform::raise_window_topmost(handle.0 as isize as i64);
            }
        }
    }
    Ok(())
}


#[tauri::command]
pub fn get_immersive_state(app: AppHandle) -> Option<ImmersiveContext> {
    app.state::<AppState>().immersive.lock().clone()
}

#[tauri::command]
pub fn mark_long_mask_ready(app: AppHandle) -> AppResult<()> {
    app.state::<AppState>().long_mask_ready.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub fn mark_immersive_ready(app: AppHandle) -> AppResult<()> {
    let host_picker = {
        let state = app.state::<AppState>();
        let ctx = state.immersive.lock();
        ctx.as_ref().map(|c| c.host_picker).unwrap_or(false)
    };
    if host_picker {
        // The picker window itself hosts the editor; only clear long-capture
        // transient state (never dismiss the picker window itself).
        windowing::cleanup_long_capture_windows(&app);
        return Ok(());
    }
    std::thread::sleep(std::time::Duration::from_millis(60));
    windowing::dismiss_capture_selectors(&app);
    windowing::cleanup_long_capture_windows(&app);
    Ok(())
}

#[tauri::command]
pub fn close_immersive_editor(app: AppHandle) -> AppResult<()> {
    let host_picker = {
        let state = app.state::<AppState>();
        let ctx = state.immersive.lock();
        ctx.as_ref().map(|c| c.host_picker).unwrap_or(false)
    };
    if host_picker {
        // Hide the picker-hosted editor window first, then reset hidden state.
        windowing::hide_screenshot_picker_window(&app);
        emit(&app, screenshot::EVENT_IMMERSIVE_RESET, ());
        emit(&app, "screenshot://picker-reset", ());
        if let Some(state) = app.try_state::<AppState>() {
            *state.screenshot_picker.lock() = None;
            *state.immersive.lock() = None;
        }
    } else {
        emit(&app, screenshot::EVENT_IMMERSIVE_RESET, ());
        std::thread::sleep(std::time::Duration::from_millis(25));
        windowing::hide_immersive_window(&app);
        if let Some(state) = app.try_state::<AppState>() {
            *state.immersive.lock() = None;
        }
    }
    windowing::restore_main_after_screenshot(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_screenshot_immersive(app: AppHandle, id: String) -> AppResult<()> {
    screenshot::open_immersive_for_record(&app, &id)
}

#[tauri::command]
pub fn reveal_editor_window(app: AppHandle) -> AppResult<()> {
    windowing::show_main_window_if_hidden(&app);
    Ok(())
}

#[tauri::command]
pub fn close_editor_window_layout(app: AppHandle) -> AppResult<()> {
    windowing::restore_main_window_layout(&app);
    Ok(())
}

#[tauri::command]
pub fn cancel_screenshot_picker(app: AppHandle) -> AppResult<()> {
    windowing::close_screenshot_picker(&app);
    windowing::restore_main_after_screenshot(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_long_region_selector(app: AppHandle, monitor_id: Option<String>) -> AppResult<()> {
    windowing::open_long_region_selector(&app, monitor_id.as_deref())?;
    Ok(())
}

#[tauri::command]
pub fn confirm_long_region(
    app: AppHandle,
    monitor_id: Option<String>,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> AppResult<()> {
    let context = {
        let state = app.state::<AppState>();
        let ctx = state
            .region_selector
            .lock()
            .clone()
            .ok_or_else(|| AppError::msg("区域选择已失效，请重新框选"))?;
        if ctx.purpose != RegionPurpose::LongRegion {
            return Err(AppError::msg("当前区域选择并非长截图模式"));
        }
        if let Some(id) = &monitor_id {
            if id != &ctx.monitor_id {
                return Err(AppError::msg("所选区域与显示器不匹配，请重新框选"));
            }
        }
        ctx
    };
    let global = global_region_from_context(&context, &RegionRect { x, y, width, height })?;
    emit(
        &app,
        EVENT_SCREENSHOT_LONG_REGION,
        LongRegionPayload { monitor_id: context.monitor_id.clone(), region: global },
    );
    // Keep the selector frame visible until the long-capture mask is painted
    // above it (the worker dismisses it seamlessly, avoiding any flash).
    // Start capturing immediately; user scrolls inside the framed area and can
    // finish with Enter or cancel with right-click / Esc.
    let req = LongShotRequest {
        target: Some("region".into()),
        window_id: None,
        monitor_id: Some(context.monitor_id),
        region: Some(global),
        mode: Some("manual".into()),
    };
    if let Err(error) = screenshot::start_long_shot(&app, req) {
        windowing::dismiss_region_selector(&app);
        windowing::restore_main_after_screenshot(&app);
        return Err(error);
    }
    Ok(())
}

#[tauri::command]
pub async fn copy_screenshot_image(png_base64: String) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || screenshot::copy_png_base64_to_clipboard(&png_base64))
        .await
        .map_err(|error| AppError::msg(format!("复制图片失败：{error}")))?
}

#[tauri::command]
pub fn start_long_screenshot(app: AppHandle, req: LongShotRequest) -> AppResult<()> {
    screenshot::start_long_shot(&app, req)
}

#[tauri::command]
pub fn set_screenshot_viewer_screen(app: AppHandle, active: bool) -> AppResult<()> {
    if active {
        windowing::enter_viewer_fullscreen(&app);
    } else {
        windowing::leave_viewer_fullscreen(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn start_long_from_editor(app: AppHandle, mode: String) -> AppResult<()> {
    screenshot::start_long_from_editor(&app, mode.trim())
}

#[tauri::command]
pub fn long_screenshot_action(app: AppHandle, action: String) -> AppResult<()> {
    screenshot::long_shot_action(&app, &action)
}


#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LongMaskDto {
    pub monitor_id: String,
    pub x: i32,
    pub y: i32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub scale_factor: f64,
    pub region_x: i32,
    pub region_y: i32,
    pub region_width: u32,
    pub region_height: u32,
}

#[tauri::command]
pub fn get_long_mask_context(app: AppHandle) -> AppResult<LongMaskDto> {
    let state = app.state::<AppState>();
    let ctx = state
        .long_mask
        .lock()
        .clone()
        .ok_or_else(|| AppError::msg("长截图选区遮罩已失效"))?;
    Ok(LongMaskDto {
        monitor_id: ctx.monitor_id,
        x: ctx.monitor_x,
        y: ctx.monitor_y,
        monitor_width: ctx.monitor_width,
        monitor_height: ctx.monitor_height,
        scale_factor: ctx.scale_factor,
        region_x: ctx.region_x,
        region_y: ctx.region_y,
        region_width: ctx.region_width,
        region_height: ctx.region_height,
    })
}

#[tauri::command]
pub fn get_long_preview_state(app: AppHandle) -> Option<LongPreviewEvent> {
    app.state::<AppState>().long_preview.lock().clone()
}

#[tauri::command]
pub fn get_overlay_state(app: AppHandle) -> Option<screenshot::OverlayEvent> {
    app.state::<AppState>().overlay_state.lock().clone()
}

#[tauri::command]
pub async fn get_screenshots(app: AppHandle) -> AppResult<Vec<ScreenshotView>> {
    screenshot::list_views(&app)
}

#[tauri::command]
pub async fn get_screenshot_image(app: AppHandle, id: String) -> AppResult<String> {
    screenshot::get_image_data_url(&app, &id)
}

#[tauri::command]
pub async fn delete_screenshot(app: AppHandle, id: String) -> AppResult<()> {
    screenshot::delete_record(&app, &id)
}

#[tauri::command]
pub async fn delete_screenshots(app: AppHandle, ids: Vec<String>) -> AppResult<Vec<String>> {
    let mut deleted = Vec::new();
    for id in ids {
        if screenshot::delete_record(&app, &id).is_ok() {
            deleted.push(id);
        }
    }
    Ok(deleted)
}

#[tauri::command]
pub async fn open_screenshot(app: AppHandle, id: String) -> AppResult<()> {
    let record = screenshot::get_record(&app, &id)?;
    if !std::path::Path::new(&record.file_path).exists() {
        return Err(AppError::msg("截图文件不存在，可能已被移动或删除"));
    }
    app.opener()
        .open_path(record.file_path.clone(), None::<&str>)
        .map_err(|e| AppError::msg(format!("无法打开截图文件：{e}")))
}

#[tauri::command]
pub async fn reveal_screenshot(app: AppHandle, id: String) -> AppResult<()> {
    let record = screenshot::get_record(&app, &id)?;
    if !std::path::Path::new(&record.file_path).exists() {
        return Err(AppError::msg("截图文件不存在，可能已被移动或删除"));
    }
    app.opener()
        .reveal_item_in_dir(&record.file_path)
        .map_err(|e| AppError::msg(format!("无法在文件夹中定位文件：{e}")))
}

#[tauri::command]
pub async fn save_screenshot_edit(app: AppHandle, id: String, png_base64: String) -> AppResult<ScreenshotView> {
    let app_for_emit = app.clone();
    let view = tauri::async_runtime::spawn_blocking(move || screenshot::update_existing_image(&app, &id, &png_base64))
        .await
        .map_err(|error| AppError::msg(format!("保存截图失败：{error}")))??;
    emit(&app_for_emit, screenshot::EVENT_RECORD_UPDATED, view.clone());
    Ok(view)
}

#[tauri::command]
pub async fn save_screenshot_copy(app: AppHandle, png_base64: String) -> AppResult<ScreenshotView> {
    let app_for_emit = app.clone();
    let view = tauri::async_runtime::spawn_blocking(move || screenshot::save_png_base64_as_new(&app, &png_base64))
        .await
        .map_err(|error| AppError::msg(format!("保存截图失败：{error}")))??;
    emit(&app_for_emit, screenshot::EVENT_RECORD_UPDATED, view.clone());
    Ok(view)
}
