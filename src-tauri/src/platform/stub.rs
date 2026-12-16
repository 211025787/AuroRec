#![allow(dead_code)]

use std::path::Path;

use serde::Serialize;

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
