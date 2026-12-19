#![allow(dead_code)]

use std::path::Path;

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickableWindow {
    pub id: i64,
    pub title: String,
    pub process_name: String,
    pub app_name: String,
    pub icon: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub is_primary: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub id: i64,
    pub title: String,
    pub process_name: String,
    pub app_name: String,
    pub width: u32,
    pub height: u32,
    pub minimized: bool,
    pub icon: Option<String>,
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    Vec::new()
}

pub fn find_monitor(_id: Option<&str>) -> Option<MonitorInfo> {
    None
}

pub fn enumerate_windows() -> Vec<WindowInfo> {
    Vec::new()
}

pub fn window_frame(_hwnd: i64) -> Option<(i32, i32, u32, u32)> {
    None
}

pub fn restore_window_if_minimized(_hwnd: i64) {}

pub fn exclude_from_capture(_hwnd: isize) -> bool {
    false
}

pub fn free_disk_space(_path: &Path) -> Option<u64> {
    None
}

pub fn current_process_id() -> u32 {
    std::process::id()
}

pub fn foreground_window_id() -> Option<i64> {
    None
}

pub fn cursor_position() -> Option<(i32, i32)> {
    None
}

pub fn mouse_left_down() -> bool {
    false
}

pub fn mouse_right_down() -> bool {
    false
}

pub fn capture_supported() -> bool {
    false
}

pub fn bring_window_to_front(_hwnd: i64) -> bool {
    false
}

pub fn scroll_wheel_at(_x: i32, _y: i32, _delta: i32) {}

pub fn bring_window_at_point(_x: i32, _y: i32) -> bool {
    false
}

pub fn enter_key_down() -> bool {
    false
}

pub fn pickable_windows() -> Vec<PickableWindow> {
    Vec::new()
}

pub fn pickable_window_at_point(_x: i32, _y: i32) -> Option<i64> {
    None
}

pub fn capture_screen_gdi(_x: i32, _y: i32, _width: u32, _height: u32, _include_cursor: bool) -> Option<Vec<u8>> {
    None
}

pub fn window_outer_rect(_hwnd: i64) -> Option<(i32, i32, u32, u32)> {
    None
}

pub fn set_window_outer_rect(_hwnd: i64, _x: i32, _y: i32, _width: u32, _height: u32) {}

pub fn raise_window_no_activate(_hwnd: i64) {}

pub fn escape_key_down() -> bool {
    false
}

pub fn raise_window_topmost(_hwnd: i64) {}

pub fn set_auto_start(_enabled: bool) -> Result<(), String> {
    Ok(())
}

pub fn set_window_topmost(_hwnd: i64, _topmost: bool) -> bool {
    false
}
