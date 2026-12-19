#![allow(dead_code)]

use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

use base64::Engine;
use parking_lot::Mutex;
use serde::Serialize;
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW,
    GetObjectW, ReleaseDC, SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    HDC, HGDIOBJ, HMONITOR, MONITORINFO, MONITORINFOEXW, ROP_CODE, SRCCOPY,
};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    mouse_event, GetAsyncKeyState, MOUSEEVENTF_WHEEL, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON, VK_RETURN,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, DestroyIcon, DrawIconEx, EnumWindows, FindWindowExW, GetAncestor, GetClassNameW, GetCursorInfo, GetCursorPos,
    GetForegroundWindow, GetIconInfo, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowPlacement, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SetCursorPos, SetForegroundWindow, SetWindowDisplayAffinity, ShowWindow, GWL_EXSTYLE, GWL_STYLE, ICONINFO,
    SetWindowPos, WindowFromPoint, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, GA_ROOT, HICON, HWND_NOTOPMOST, HWND_TOPMOST, MONITORINFOF_PRIMARY, SM_CXCURSOR,
    SM_CYCURSOR, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE,
    SW_SHOW, WDA_EXCLUDEFROMCAPTURE, WINDOWPLACEMENT, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows_capture::monitor::Monitor as CaptureMonitor;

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
    /// Executable file name, e.g. `msedge.exe`.
    pub process_name: String,
    /// User-facing application name from file version info, e.g. `Microsoft Edge`.
    pub app_name: String,
    pub width: u32,
    pub height: u32,
    pub minimized: bool,
    /// PNG data URL of the application icon, when available.
    pub icon: Option<String>,
}

/// Pickable window entry used by the interactive screenshot picker, returned in
/// Z-order (topmost first) with its visible physical screen rect.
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

fn hwnd_from_i64(value: i64) -> HWND {
    HWND(value as isize as *mut c_void)
}

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(std::iter::once(0)).collect()
}

/// Enumerate active displays with their physical bounds and DPI scale factor.
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut result = Vec::new();
    let monitors = match CaptureMonitor::enumerate() {
        Ok(list) => list,
        Err(error) => {
            tracing::warn!("failed to enumerate monitors: {error}");
            return result;
        }
    };

    for (index, monitor) in monitors.iter().enumerate() {
        let handle = HMONITOR(monitor.as_raw_hmonitor());
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let monitor_info = unsafe { GetMonitorInfoW(handle, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) };
        if !monitor_info.as_bool() {
            continue;
        }

        let device_id = monitor.device_name().unwrap_or_else(|_| format!("display-{}", index + 1));
        let friendly = monitor.name().unwrap_or_default();
        let name = if friendly.trim().is_empty() {
            format!("显示器 {}", index + 1)
        } else {
            friendly.trim().to_string()
        };

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let dpi_result = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let scale_factor = if dpi_result.is_ok() && dpi_x > 0 {
            dpi_x as f64 / 96.0
        } else {
            1.0
        };

        let rect = info.monitorInfo.rcMonitor;
        let width = (rect.right - rect.left).max(0) as u32;
        let height = (rect.bottom - rect.top).max(0) as u32;
        if width == 0 || height == 0 {
            continue;
        }

        result.push(MonitorInfo {
            id: device_id,
            name,
            x: rect.left,
            y: rect.top,
            width,
            height,
            scale_factor,
            is_primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
        });
    }

    result
}

/// Find a monitor by its device id; falls back to the primary monitor.
pub fn find_monitor(id: Option<&str>) -> Option<MonitorInfo> {
    let monitors = enumerate_monitors();
    if let Some(id) = id {
        if let Some(found) = monitors.iter().find(|m| m.id == id) {
            return Some(found.clone());
        }
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .cloned()
}

unsafe fn window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let copied = GetWindowTextW(hwnd, &mut buf);
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..copied as usize]).trim().to_string()
}

unsafe fn window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut buf);
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    pid
}

fn process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Best-effort localized application name from the executable's version info.
fn file_description(path: &str) -> Option<String> {
    let wide_path = wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(wide_path.as_ptr()), None, size, data.as_mut_ptr() as *mut c_void).ok()?;
        let mut trans_ptr: *mut c_void = std::ptr::null_mut();
        let mut trans_len: u32 = 0;
        let _ = VerQueryValueW(
            data.as_ptr() as *const c_void,
            w!("\\VarFileInfo\\Translation"),
            &mut trans_ptr,
            &mut trans_len,
        );
        if trans_len < 4 || trans_ptr.is_null() {
            return None;
        }
        let pairs = std::slice::from_raw_parts(trans_ptr as *const u16, (trans_len as usize / 2));
        for pair in pairs.chunks_exact(2) {
            let sub = format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", pair[0], pair[1]);
            let sub_wide = wide(&sub);
            let mut value_ptr: *mut c_void = std::ptr::null_mut();
            let mut value_len: u32 = 0;
            let ok = VerQueryValueW(
                data.as_ptr() as *const c_void,
                PCWSTR(sub_wide.as_ptr()),
                &mut value_ptr,
                &mut value_len,
            );
            if ok.as_bool() && !value_ptr.is_null() && value_len > 0 {
                let slice = std::slice::from_raw_parts(value_ptr as *const u16, value_len as usize);
                let desc = String::from_utf16_lossy(slice);
                let desc = desc.trim_matches('\0').trim();
                if !desc.is_empty() {
                    return Some(desc.to_string());
                }
            }
        }
    }
    None
}

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn app_icon_data_url(exe_path: &str) -> Option<String> {
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache.lock().get(exe_path).cloned() {
        return cached;
    }
    let result = extract_icon_png(exe_path)
        .map(|png| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)));
    cache.lock().insert(exe_path.to_string(), result.clone());
    result
}

fn extract_icon_png(exe_path: &str) -> Option<Vec<u8>> {
    let wide_path = wide(exe_path);
    unsafe {
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(wide_path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok == 0 || info.hIcon.0.is_null() {
            return None;
        }
        let png = hicon_to_png(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        png
    }
}

fn hicon_to_png(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Vec<u8>> {
    unsafe {
        let mut info = ICONINFO::default();
        if GetIconInfo(icon, &mut info).is_err() || info.hbmColor.0.is_null() {
            return None;
        }
        let result = paint_icon_bitmap(info.hbmColor, info.hbmMask);
        let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        if !info.hbmMask.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        }
        result
    }
}

unsafe fn paint_icon_bitmap(
    color_bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    mask_bitmap: windows::Win32::Graphics::Gdi::HBITMAP,
) -> Option<Vec<u8>> {
    let mut bm = BITMAP::default();
    if GetObjectW(
        HGDIOBJ(color_bitmap.0),
        size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut c_void),
    ) == 0
    {
        return None;
    }
    let width = bm.bmWidth.max(1);
    let height = bm.bmHeight.max(1);
    if width > 256 || height > 256 {
        return None;
    }
    let mem_dc: HDC = CreateCompatibleDC(None);
    if mem_dc.0.is_null() {
        return None;
    }
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let dib = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
        Ok(bitmap) if !bitmap.0.is_null() && !bits.is_null() => bitmap,
        _ => {
            let _ = DeleteDC(mem_dc);
            return None;
        }
    };
    let count = (width * height) as usize;
    let lines = GetDIBits(mem_dc, color_bitmap, 0, height as u32, Some(bits), &mut bmi, DIB_RGB_COLORS);
    if lines == 0 {
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem_dc);
        return None;
    }
    let pixels = std::slice::from_raw_parts(bits as *const u8, count * 4);
    let mut has_alpha = false;
    for i in 0..count {
        if pixels[i * 4 + 3] != 0 {
            has_alpha = true;
            break;
        }
    }
    let mut mask_pixels: Vec<u8> = Vec::new();
    if !has_alpha && !mask_bitmap.0.is_null() {
        let mut mask_bmi = bmi;
        mask_bmi.bmiHeader.biWidth = width;
        mask_bmi.bmiHeader.biHeight = -height;
        mask_bmi.bmiHeader.biBitCount = 32;
        mask_bmi.bmiHeader.biCompression = BI_RGB.0;
        mask_pixels.resize(count * 4, 0);
        let mask_lines = GetDIBits(
            mem_dc,
            mask_bitmap,
            0,
            height as u32,
            Some(mask_pixels.as_mut_ptr() as *mut c_void),
            &mut mask_bmi,
            DIB_RGB_COLORS,
        );
        if mask_lines == 0 {
            mask_pixels.clear();
        }
    }
    let mut rgba = vec![0u8; count * 4];
    for i in 0..count {
        let alpha = if has_alpha {
            pixels[i * 4 + 3]
        } else if !mask_pixels.is_empty() {
            if mask_pixels[i * 4] != 0 {
                0
            } else {
                255
            }
        } else {
            255
        };
        rgba[i * 4] = pixels[i * 4 + 2];
        rgba[i * 4 + 1] = pixels[i * 4 + 1];
        rgba[i * 4 + 2] = pixels[i * 4];
        rgba[i * 4 + 3] = alpha;
    }
    let _ = DeleteObject(HGDIOBJ(dib.0));
    let _ = DeleteDC(mem_dc);
    let img = image::RgbaImage::from_raw(width as u32, height as u32, rgba)?;
    let mut out = Vec::new();
    let mut cursor = std::io::Cursor::new(&mut out);
    image::DynamicImage::ImageRgba8(img).write_to(&mut cursor, image::ImageFormat::Png).ok()?;
    Some(out)
}

fn window_list_size(hwnd: HWND, minimized: bool) -> Option<(u32, u32)> {
    unsafe {
        if minimized {
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut placement).is_ok() {
                let r = placement.rcNormalPosition;
                let width = (r.right - r.left).max(0) as u32;
                let height = (r.bottom - r.top).max(0) as u32;
                if width >= 64 && height >= 64 {
                    return Some((width, height));
                }
            }
        }
        let mut rect = RECT::default();
        if !minimized {
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rect as *mut RECT as *mut c_void,
                size_of::<RECT>() as u32,
            );
        }
        if rect.right <= rect.left || rect.bottom <= rect.top {
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return None;
            }
        }
        let width = (rect.right - rect.left).max(0) as u32;
        let height = (rect.bottom - rect.top).max(0) as u32;
        if width < 64 || height < 64 {
            None
        } else {
            Some((width, height))
        }
    }
}

/// Enumerate top-level capturable windows, including minimized windows and UWP
/// frame-hosted apps such as Windows Settings (excludes AuroRec itself).
pub fn enumerate_windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<HWND>);
        list.push(hwnd);
        BOOL(1)
    }

    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut handles as *mut Vec<HWND> as isize));
    }

    let own_pid = std::process::id();
    let mut result = Vec::new();
    for hwnd in handles {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                continue;
            }
            let styles = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (styles & WS_CHILD.0 as isize) != 0 {
                continue;
            }
            let ex_styles = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if (ex_styles & WS_EX_TOOLWINDOW.0 as isize) != 0 {
                continue;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut c_void,
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                continue;
            }
            let title = window_title(hwnd);
            if title.is_empty() {
                continue;
            }
            let class = window_class(hwnd);
            let pid = window_pid(hwnd);
            if pid == 0 || pid == own_pid {
                continue;
            }

            // UWP apps (Settings, Calculator, Photos…) are hosted inside an
            // ApplicationFrameHost frame window. Resolve the real app process
            // from the inner CoreWindow for the friendly name and icon.
            let mut app_pid = pid;
            if class == "ApplicationFrameWindow" {
                if let Ok(child) = FindWindowExW(
                    Some(hwnd),
                    None,
                    w!("Windows.UI.Core.CoreWindow"),
                    PCWSTR::null(),
                ) {
                    if !child.0.is_null() {
                        let child_pid = window_pid(child);
                        if child_pid != 0 {
                            app_pid = child_pid;
                        }
                    }
                }
            }
            let image_path = process_image_path(app_pid).or_else(|| process_image_path(pid));
            let process_name = image_path
                .as_deref()
                .and_then(|p| Path::new(p).file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let lower = process_name.to_ascii_lowercase();
            let stem = lower.strip_suffix(".exe").unwrap_or(lower.as_str());
            if matches!(
                stem,
                "progman"
                    | "shellhost"
                    | "shellexperiencehost"
                    | "searchhost"
                    | "startmenuexperiencehost"
                    | "textinputhost"
                    | "lockapp"
                    | "applicationframehost"
            ) {
                continue;
            }

            let minimized = IsIconic(hwnd).as_bool();
            let Some((width, height)) = window_list_size(hwnd, minimized) else {
                continue;
            };
            let app_name = image_path
                .as_deref()
                .and_then(file_description)
                .unwrap_or_else(|| {
                    if process_name.is_empty() {
                        "未知应用".to_string()
                    } else {
                        Path::new(&process_name)
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| process_name.clone())
                    }
                });
            let icon = image_path.as_deref().and_then(app_icon_data_url);

            result.push(WindowInfo {
                id: hwnd.0 as isize as i64,
                title,
                process_name,
                app_name,
                width,
                height,
                minimized,
                icon,
            });
        }
    }

    result.sort_by(|a, b| {
        a.app_name
            .to_lowercase()
            .cmp(&b.app_name.to_lowercase())
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    result.dedup_by_key(|window| window.id);
    result
}


/// Enumerate capturable application windows in Z-order (topmost first) for the
/// interactive screenshot picker. Minimized, cloaked, tool, shell and AuroRec's
/// own windows are excluded.
pub fn pickable_windows() -> Vec<PickableWindow> {
    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<HWND>);
        list.push(hwnd);
        BOOL(1)
    }
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut handles as *mut Vec<HWND> as isize));
    }
    let own_pid = std::process::id();
    let mut result = Vec::new();
    for hwnd in handles {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                continue;
            }
            let styles = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if (styles & WS_CHILD.0 as isize) != 0 {
                continue;
            }
            let ex_styles = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if (ex_styles & WS_EX_TOOLWINDOW.0 as isize) != 0 {
                continue;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut c_void,
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                continue;
            }
            let title = window_title(hwnd);
            if title.is_empty() {
                continue;
            }
            let class = window_class(hwnd);
            let pid = window_pid(hwnd);
            if pid == 0 || pid == own_pid {
                continue;
            }
            let mut app_pid = pid;
            if class == "ApplicationFrameWindow" {
                if let Ok(child) = FindWindowExW(Some(hwnd), None, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) {
                    if !child.0.is_null() {
                        let child_pid = window_pid(child);
                        if child_pid != 0 {
                            app_pid = child_pid;
                        }
                    }
                }
            }
            let image_path = process_image_path(app_pid).or_else(|| process_image_path(pid));
            let process_name = image_path
                .as_deref()
                .and_then(|p| Path::new(p).file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let lower = process_name.to_ascii_lowercase();
            let stem = lower.strip_suffix(".exe").unwrap_or(lower.as_str());
            if matches!(
                stem,
                "progman"
                    | "shellhost"
                    | "shellexperiencehost"
                    | "searchhost"
                    | "startmenuexperiencehost"
                    | "textinputhost"
                    | "lockapp"
                    | "applicationframehost"
            ) {
                continue;
            }
            let id = hwnd.0 as isize as i64;
            let Some((x, y, width, height)) = window_frame(id) else {
                continue;
            };
            if width < 48 || height < 48 {
                continue;
            }
            let app_name = image_path
                .as_deref()
                .and_then(file_description)
                .unwrap_or_else(|| {
                    if process_name.is_empty() {
                        "未知应用".to_string()
                    } else {
                        Path::new(&process_name)
                            .file_stem()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| process_name.clone())
                    }
                });
            let icon = image_path.as_deref().and_then(app_icon_data_url);
            result.push(PickableWindow {
                id,
                title,
                process_name,
                app_name,
                icon,
                x,
                y,
                width,
                height,
            });
        }
    }
    result
}

/// Physical bounds of the visible window frame (for mapping cursor coordinates).
pub fn window_frame(hwnd: i64) -> Option<(i32, i32, u32, u32)> {
    let handle = hwnd_from_i64(hwnd);
    unsafe {
        if IsIconic(handle).as_bool() {
            return None;
        }
    }
    let mut rect = RECT::default();
    let dwm = unsafe {
        DwmGetWindowAttribute(
            handle,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
    };
    if dwm.is_err() {
        if unsafe { GetWindowRect(handle, &mut rect) }.is_err() {
            return None;
        }
    }
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    if width == 0 || height == 0 {
        return None;
    }
    Some((rect.left, rect.top, width, height))
}


/// Fast GDI screen capture for a physical screen rectangle (top-down RGBA).
/// Used for instant region/fullscreen screenshots and live region long captures.
/// Returns `None` when BitBlt fails so callers can fall back to WGC.
pub fn capture_screen_gdi(x: i32, y: i32, width: u32, height: u32, include_cursor: bool) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > 16000 || height > 16000 {
        return None;
    }
    unsafe {
        let screen_dc = GetDC(None);
        if screen_dc.0.is_null() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.0.is_null() {
            ReleaseDC(None, screen_dc);
            return None;
        }
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bitmap) if !bitmap.0.is_null() && !bits.is_null() => bitmap,
            _ => {
                let _ = DeleteDC(mem_dc);
                ReleaseDC(None, screen_dc);
                return None;
            }
        };
        let old = SelectObject(mem_dc, HGDIOBJ(dib.0));
        let blt = BitBlt(
            mem_dc,
            0,
            0,
            width as i32,
            height as i32,
            Some(screen_dc),
            x,
            y,
            ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0),
        );
        if blt.is_err() {
            SelectObject(mem_dc, old);
            let _ = DeleteObject(HGDIOBJ(dib.0));
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        }
        if include_cursor {
            let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
            if GetCursorInfo(&mut ci).is_ok()
                && (ci.flags.0 & CURSOR_SHOWING.0) != 0
                && !ci.hCursor.0.is_null()
            {
                let mut info = ICONINFO::default();
                if GetIconInfo(HICON(ci.hCursor.0), &mut info).is_ok() {
                    let cursor_w = GetSystemMetrics(SM_CXCURSOR).max(16);
                    let cursor_h = GetSystemMetrics(SM_CYCURSOR).max(16);
                    let dx = ci.ptScreenPos.x - info.xHotspot as i32 - x;
                    let dy = ci.ptScreenPos.y - info.yHotspot as i32 - y;
                    let _ = DrawIconEx(mem_dc, dx, dy, HICON(ci.hCursor.0), cursor_w, cursor_h, 0, None, DI_NORMAL);
                    if !info.hbmColor.0.is_null() {
                        let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
                    }
                    if !info.hbmMask.0.is_null() {
                        let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
                    }
                }
            }
        }
        let count = (width as usize).checked_mul(height as usize)?;
        let source = std::slice::from_raw_parts(bits as *const u8, count * 4);
        let mut rgba = vec![0u8; count * 4];
        for i in 0..count {
            let s = i * 4;
            rgba[s] = source[s + 2];
            rgba[s + 1] = source[s + 1];
            rgba[s + 2] = source[s];
            rgba[s + 3] = 255;
        }
        SelectObject(mem_dc, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        Some(rgba)
    }
}


/// Outer Win32 window rectangle (including invisible resize borders).
pub fn window_outer_rect(hwnd: i64) -> Option<(i32, i32, u32, u32)> {
    let mut rect = RECT::default();
    unsafe {
        if GetWindowRect(hwnd_from_i64(hwnd), &mut rect).is_err() {
            return None;
        }
    }
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    if width == 0 || height == 0 {
        None
    } else {
        Some((rect.left, rect.top, width, height))
    }
}

/// Set the outer Win32 window rectangle directly (exact physical pixels,
/// bypassing Tauri/DPI inner-vs-outer conversions).
pub fn set_window_outer_rect(hwnd: i64, x: i32, y: i32, width: u32, height: u32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd_from_i64(hwnd),
            None,
            x,
            y,
            width as i32,
            height as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}



/// Set or clear a window's topmost state without activating it. Returns whether
/// the window was already topmost before this call.
pub fn set_window_topmost(hwnd: i64, topmost: bool) -> bool {
    let handle = hwnd_from_i64(hwnd);
    unsafe {
        let ex_style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        let was_topmost = (ex_style as u32 & WS_EX_TOPMOST.0) != 0;
        let insert_after = if topmost { Some(HWND_TOPMOST) } else { Some(HWND_NOTOPMOST) };
        let _ = SetWindowPos(
            handle,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        was_topmost
    }
}

/// Raise a window to the top of the normal (non-topmost) Z-order without
/// activating it, so our picker overlay keeps keyboard/mouse focus while the
/// underlying window becomes visible through the selection hole.
pub fn raise_window_no_activate(hwnd: i64) {
    let handle = hwnd_from_i64(hwnd);
    unsafe {
        let ex_style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        let is_topmost = (ex_style as u32 & WS_EX_TOPMOST.0) != 0;
        if is_topmost {
            let _ = SetWindowPos(
                handle,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        } else {
            // Briefly promote to topmost and back to non-topmost: the window
            // ends up at the very top of the normal Z-order (above every other
            // normal window) without being activated.
            let _ = SetWindowPos(
                handle,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = SetWindowPos(
                handle,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

/// Restore a minimized window so it can be highlighted or captured.
pub fn restore_window_if_minimized(hwnd: i64) {
    let handle = hwnd_from_i64(hwnd);
    unsafe {
        if IsWindowVisible(handle).as_bool() && IsIconic(handle).as_bool() {
            let _ = ShowWindow(handle, SW_RESTORE);
        }
    }
}


/// Restore (if needed) and bring a target window to the foreground.
pub fn bring_window_to_front(hwnd: i64) -> bool {
    let handle = hwnd_from_i64(hwnd);
    unsafe {
        if !IsWindowVisible(handle).as_bool() {
            let _ = ShowWindow(handle, SW_SHOW);
        }
        if IsIconic(handle).as_bool() {
            let _ = ShowWindow(handle, SW_RESTORE);
        }
        if GetForegroundWindow() == handle {
            return true;
        }
        let foreground = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(foreground, None);
        let current = GetCurrentThreadId();
        let attached = fg_thread != 0 && AttachThreadInput(current, fg_thread, true).as_bool();
        let _ = BringWindowToTop(handle);
        let result = SetForegroundWindow(handle).as_bool();
        if attached {
            let _ = AttachThreadInput(current, fg_thread, false);
        }
        GetForegroundWindow() == handle || result
    }
}

/// Find the topmost capturable application window containing a screen point,
/// ignoring AuroRec's own overlay windows and shell surfaces.
pub fn pickable_window_at_point(x: i32, y: i32) -> Option<i64> {
    pickable_windows()
        .into_iter()
        .find(|w| x >= w.x && x <= w.x + w.width as i32 && y >= w.y && y <= w.y + w.height as i32)
        .map(|w| w.id)
}

/// Bring the top-level window under a screen point to the foreground.
pub fn bring_window_at_point(x: i32, y: i32) -> bool {
    unsafe {
        let mut target = WindowFromPoint(POINT { x, y });
        if target.0.is_null() {
            return false;
        }
        let root = GetAncestor(target, GA_ROOT);
        if !root.0.is_null() {
            target = root;
        }
        bring_window_to_front(target.0 as isize as i64)
    }
}

/// Move the cursor and send a vertical mouse wheel event at that point.
/// Negative delta scrolls the content down.
pub fn scroll_wheel_at(x: i32, y: i32, delta: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
        mouse_event(MOUSEEVENTF_WHEEL, 0, 0, delta, 0);
    }
}

/// Exclude an app window from screen capture (Windows 10 2004+).
pub fn exclude_from_capture(hwnd: isize) -> bool {
    let result = unsafe { SetWindowDisplayAffinity(HWND(hwnd as *mut c_void), WDA_EXCLUDEFROMCAPTURE) };
    match result {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!("SetWindowDisplayAffinity failed: {error}");
            false
        }
    }
}

/// Free bytes available on the volume that hosts `path`.
pub fn free_disk_space(path: &Path) -> Option<u64> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut available = 0u64;
    let result = unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut available), None, None) };
    result.ok().map(|_| available)
}

pub fn current_process_id() -> u32 {
    std::process::id()
}

/// Foreground window title (used to highlight the active window in selectors).
pub fn foreground_window_id() -> Option<i64> {
    let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    if hwnd.0.is_null() {
        None
    } else {
        Some(hwnd.0 as isize as i64)
    }
}

pub fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point).ok()? };
    Some((point.x, point.y))
}

pub fn mouse_left_down() -> bool {
    ((unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16) & 0x8000) != 0
}

pub fn mouse_right_down() -> bool {
    ((unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } as u16) & 0x8000) != 0
}

/// Returns true while the Enter key is held (used to confirm long screenshots).
pub fn enter_key_down() -> bool {
    ((unsafe { GetAsyncKeyState(VK_RETURN.0 as i32) } as u16) & 0x8000) != 0
}

/// Returns true while the Escape key is held (used to cancel long screenshots).
pub fn escape_key_down() -> bool {
    ((unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } as u16) & 0x8000) != 0
}

/// Raise a window above other topmost windows without activating it.
pub fn raise_window_topmost(hwnd: i64) {
    unsafe {
        let _ = SetWindowPos(
            hwnd_from_i64(hwnd),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}


/// Register or remove AuroRec in the current user's Windows Run key. The app
/// is launched with `--autostart` so it starts silently in the tray.
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
    };
    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let subkey: Vec<u16> = RUN_SUBKEY.encode_utf16().chain(std::iter::once(0)).collect();
    let value_name: Vec<u16> = "AuroRec".encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = HKEY::default();
    let open = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), None, KEY_SET_VALUE, &mut hkey) };
    if open != ERROR_SUCCESS {
        if enabled {
            return Err(format!("打开开机启动注册表失败（错误码 {}）", open.0));
        }
        return Ok(());
    }
    let mut result = Ok(());
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let value = format!("\"{}\" --autostart", exe.display());
        let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
        let status = unsafe { RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), None, REG_SZ, Some(bytes)) };
        if status != ERROR_SUCCESS {
            result = Err(format!("写入开机启动项失败（错误码 {}）", status.0));
        }
    } else {
        let status = unsafe { RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr())) };
        // ERROR_FILE_NOT_FOUND (2) simply means the value is already absent.
        if status != ERROR_SUCCESS && status.0 != 2 {
            result = Err(format!("移除开机启动项失败（错误码 {}）", status.0));
        }
    }
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    result
}
/// Returns `true` when the capture backend is available on this system.
pub fn capture_supported() -> bool {
    true
}
