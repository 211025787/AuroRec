//! Breathing highlight border drawn around the selected target application
//! window. Implemented as a click-through topmost layered Win32 window so it
//! follows the target window in real time without adding another webview.

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::{Duration, Instant};

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BLENDFUNCTION, AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
        HGDIOBJ,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, IsIconic, IsWindow, IsWindowVisible, PeekMessageW,
        RegisterClassW, SetWindowDisplayAffinity, ShowWindow, TranslateMessage, UpdateLayeredWindow, MSG,
        PM_REMOVE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    use crate::config::RegionRect;
    use crate::platform;

    /// Distance in physical pixels reserved around the target window for glow.
    const MARGIN: i32 = 18;
    /// Extra band inside the target edge (for the inner side of the ring).
    const INNER: i32 = 4;
    /// Corner radius of the rounded highlight border.
    const RADIUS: f32 = 14.0;
    /// Half thickness of the crisp border line.
    const CORE_HALF: f32 = 1.6;
    /// Width of the soft outer glow.
    const GLOW_WIDTH: f32 = 12.0;
    /// Hide the overlay from screen capture APIs (it must never appear in videos).
    const EXCLUDE_FROM_CAPTURE: bool = true;

    #[derive(Clone, Copy)]
    enum HighlightTarget {
        Window(i64),
        /// Fixed screen rectangle in physical pixels (used while recording a
        /// custom region so the user can see where recording is happening).
        Region { x: i32, y: i32, w: u32, h: u32 },
    }

    #[derive(Clone, Copy, Default)]
    struct HighlightCommand {
        target: Option<HighlightTarget>,
        restore_if_minimized: bool,
    }

    static HIGHLIGHT_TX: OnceLock<Mutex<Sender<HighlightCommand>>> = OnceLock::new();

    fn send_command(command: HighlightCommand, has_target: bool) {
        // Do not spawn the overlay worker / window when there is nothing to
        // highlight yet (avoids an idle helper window at app startup).
        if HIGHLIGHT_TX.get().is_none() && !has_target {
            return;
        }
        let tx = HIGHLIGHT_TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            let _ = thread::Builder::new()
                .name("aurorec-highlight".into())
                .spawn(move || {
                    if let Err(error) = run_worker(rx) {
                        tracing::warn!("window highlight overlay unavailable: {error}");
                    }
                });
            Mutex::new(tx)
        });
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(command);
        }
    }

    /// Show (or move) the breathing border around `hwnd`, or hide it with `None`.
    /// When `restore_if_minimized` is set the target window is restored first so
    /// the border is visible right after the user picks it.
    pub fn set_highlight_window(hwnd: Option<i64>, restore_if_minimized: bool) {
        send_command(
            HighlightCommand {
                target: hwnd.map(HighlightTarget::Window),
                restore_if_minimized,
            },
            hwnd.is_some(),
        );
    }

    /// Show (or hide with `None`) the breathing border around a fixed region rect.
    pub fn set_highlight_region(rect: Option<RegionRect>) {
        send_command(
            HighlightCommand {
                target: rect.map(|r| HighlightTarget::Region { x: r.x, y: r.y, w: r.width, h: r.height }),
                restore_if_minimized: false,
            },
            rect.is_some(),
        );
    }

    pub fn clear_highlight() {
        send_command(HighlightCommand { target: None, restore_if_minimized: false }, false);
    }

    struct LayerSurface {
        mem_dc: HDC,
        bitmap: HBITMAP,
        old_bitmap: HGDIOBJ,
        bits: *mut u8,
        width: i32,
        height: i32,
    }

    impl LayerSurface {
        unsafe fn new(screen_dc: HDC, width: i32, height: i32) -> Option<Self> {
            if width <= 0 || height <= 0 {
                return None;
            }
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            if mem_dc.0.is_null() {
                return None;
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down bitmap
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
            let bitmap = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) if !bitmap.0.is_null() && !bits.is_null() => bitmap,
                _ => {
                    let _ = DeleteDC(mem_dc);
                    return None;
                }
            };
            let old_bitmap = SelectObject(mem_dc, HGDIOBJ(bitmap.0));
            Some(Self {
                mem_dc,
                bitmap,
                old_bitmap,
                bits: bits as *mut u8,
                width,
                height,
            })
        }
    }

    impl Drop for LayerSurface {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.mem_dc, self.old_bitmap);
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }

    unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    fn create_overlay_window() -> Result<HWND, String> {
        unsafe {
            let hmodule = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let hinstance: HINSTANCE = hmodule.into();
            let class_name = w!("AuroRecWindowHighlight");
            let wc = WNDCLASSW {
                style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: Default::default(),
                hCursor: Default::default(),
                hbrBackground: Default::default(),
                lpszMenuName: PCWSTR::null(),
                lpszClassName: class_name,
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                class_name,
                w!("AuroRec Highlight"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance),
                None,
            )
            .map_err(|e| e.to_string())?;
            if EXCLUDE_FROM_CAPTURE
                && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_err()
            {
                tracing::warn!("failed to exclude highlight overlay from screen capture");
            }
            Ok(hwnd)
        }
    }

    fn run_worker(rx: Receiver<HighlightCommand>) -> Result<(), String> {
        let hwnd = create_overlay_window()?;
        let screen_dc = unsafe { windows::Win32::Graphics::Gdi::GetDC(None) };
        if screen_dc.0.is_null() {
            return Err("GetDC failed".into());
        }
        let mut surface: Option<LayerSurface> = None;
        let mut target: Option<HighlightTarget> = None;
        let mut visible = false;
        let started = Instant::now();

        let apply_command = |command: HighlightCommand, target: &mut Option<HighlightTarget>| {
            if let (Some(HighlightTarget::Window(hwnd_value)), true) = (command.target, command.restore_if_minimized) {
                platform::restore_window_if_minimized(hwnd_value);
            }
            *target = command.target;
        };

        loop {
            // Drain queued commands without blocking first.
            loop {
                match rx.try_recv() {
                    Ok(command) => apply_command(command, &mut target),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            if target.is_none() {
                if visible {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    visible = false;
                }
                // Idle: block until the next command arrives.
                match rx.recv() {
                    Ok(command) => apply_command(command, &mut target),
                    Err(_) => return Ok(()),
                }
                if target.is_none() {
                    continue;
                }
            } else {
                match rx.recv_timeout(Duration::from_millis(15)) {
                    Ok(command) => apply_command(command, &mut target),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                }
            }

            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            let (x, y, w, h) = match target {
                None => {
                    if visible {
                        unsafe {
                            let _ = ShowWindow(hwnd, SW_HIDE);
                        }
                        visible = false;
                    }
                    continue;
                }
                Some(HighlightTarget::Window(hwnd_value)) => {
                    let handle = HWND(hwnd_value as isize as *mut c_void);
                    let exists = unsafe { IsWindow(Some(handle)).as_bool() && IsWindowVisible(handle).as_bool() };
                    if !exists {
                        target = None;
                        if visible {
                            unsafe {
                                let _ = ShowWindow(hwnd, SW_HIDE);
                            }
                            visible = false;
                        }
                        continue;
                    }
                    // Keep tracking a minimized target: hide the border while it is
                    // minimized and bring it back automatically once restored.
                    if unsafe { IsIconic(handle).as_bool() } {
                        if visible {
                            unsafe {
                                let _ = ShowWindow(hwnd, SW_HIDE);
                            }
                            visible = false;
                        }
                        continue;
                    }
                    match platform::window_frame(hwnd_value) {
                        Some(frame) => frame,
                        None => {
                            if visible {
                                unsafe {
                                    let _ = ShowWindow(hwnd, SW_HIDE);
                                }
                                visible = false;
                            }
                            continue;
                        }
                    }
                }
                Some(HighlightTarget::Region { x, y, w, h }) => (x, y, w, h),
            };
            if w < 8 || h < 8 {
                if visible {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    visible = false;
                }
                continue;
            }
            let overlay_w = w as i32 + MARGIN * 2;
            let overlay_h = h as i32 + MARGIN * 2;
            let need_new_surface = match &surface {
                Some(existing) => existing.width != overlay_w || existing.height != overlay_h,
                None => true,
            };
            if need_new_surface {
                surface = unsafe { LayerSurface::new(screen_dc, overlay_w, overlay_h) };
                if surface.is_none() {
                    continue;
                }
            }
            let Some(layer) = surface.as_mut() else { continue };
            let elapsed = started.elapsed().as_secs_f32();
            let breathing = 0.72 + 0.28 * (elapsed * std::f32::consts::TAU / 1.8).sin();
            let band = (MARGIN + INNER) as usize;
            paint_border(
                unsafe { std::slice::from_raw_parts_mut(layer.bits, (layer.width as usize) * (layer.height as usize) * 4) },
                layer.width as usize,
                layer.height as usize,
                w as usize,
                h as usize,
                band,
                breathing,
            );

            let dst = POINT { x: x - MARGIN, y: y - MARGIN };
            let size = SIZE { cx: overlay_w, cy: overlay_h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let updated = unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    Some(screen_dc),
                    Some(&dst),
                    Some(&size),
                    Some(layer.mem_dc),
                    Some(&src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )
            };
            if updated.is_ok() {
                if !visible {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                    visible = true;
                }
            } else if visible {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                visible = false;
            }
        }
    }

    fn rounded_box_sdf(px: f32, py: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
        let qx = px.abs() - half_w + radius;
        let qy = py.abs() - half_h + radius;
        let outside = qx.max(0.0).hypot(qy.max(0.0));
        let inside = qx.max(qy).min(0.0);
        outside + inside - radius
    }

    /// Paints the premultiplied ARGB bitmap for the border band. Pixels inside
    /// `band` that no longer contribute are explicitly cleared so old frames do
    /// not ghost when the window moves or resizes.
    fn paint_border(
        buffer: &mut [u8],
        overlay_w: usize,
        overlay_h: usize,
        target_w: usize,
        target_h: usize,
        band: usize,
        breathing: f32,
    ) {
        let half_w = target_w as f32 * 0.5;
        let half_h = target_h as f32 * 0.5;
        let center_x = MARGIN as f32 + half_w;
        let center_y = MARGIN as f32 + half_h;
        let radius = RADIUS.min(half_w).min(half_h);
        let inner_depth = INNER as f32;

        let mut paint = |x: usize, y: usize| {
            let px = x as f32 + 0.5 - center_x;
            let py = y as f32 + 0.5 - center_y;
            let d = rounded_box_sdf(px, py, half_w, half_h, radius);
            let idx = (y * overlay_w + x) * 4;
            if d >= GLOW_WIDTH || d <= -(inner_depth + 1.5) {
                buffer[idx] = 0;
                buffer[idx + 1] = 0;
                buffer[idx + 2] = 0;
                buffer[idx + 3] = 0;
                return;
            }
            let core = ((CORE_HALF + 0.6 - d.abs()) / 1.2).clamp(0.0, 1.0);
            let glow = if d > 0.0 {
                let t = (1.0 - d / GLOW_WIDTH).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            } else {
                let t = (1.0 - (-d) / inner_depth).clamp(0.0, 1.0);
                t * t * 0.22
            };
            let alpha = ((core * 0.95 + glow * 0.52) * breathing).clamp(0.0, 0.95);
            if alpha <= 0.003 {
                buffer[idx] = 0;
                buffer[idx + 1] = 0;
                buffer[idx + 2] = 0;
                buffer[idx + 3] = 0;
                return;
            }
            let a = (alpha * 255.0 + 0.5) as u32;
            // Accent blue RGB(20, 140, 255), premultiplied BGRA for UpdateLayeredWindow.
            buffer[idx] = a as u8; // B = 255 * a / 255
            buffer[idx + 1] = ((140 * a + 127) / 255) as u8;
            buffer[idx + 2] = ((20 * a + 127) / 255) as u8;
            buffer[idx + 3] = a as u8;
        };

        if band * 2 >= overlay_w || band * 2 >= overlay_h {
            for y in 0..overlay_h {
                for x in 0..overlay_w {
                    paint(x, y);
                }
            }
            return;
        }
        for y in 0..overlay_h {
            if y < band || y >= overlay_h - band {
                for x in 0..overlay_w {
                    paint(x, y);
                }
            } else {
                for x in 0..band {
                    paint(x, y);
                }
                for x in (overlay_w - band)..overlay_w {
                    paint(x, y);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn border_ring_has_alpha_around_edges_and_clear_center() {
            let mut buf = vec![0u8; 120 * 100 * 4];
            let target_w = 120 - 36;
            let target_h = 100 - 36;
            paint_border(&mut buf, 120, 100, target_w, target_h, 22, 1.0);
            // Top edge of the target area sits at y = MARGIN (18).
            let edge = (18 * 120 + 60) * 4;
            assert!(buf[edge + 3] > 120, "top edge should be lit, alpha={}", buf[edge + 3]);
            // Center of the overlay is inside the target, far from the border.
            let center = (50 * 120 + 60) * 4;
            assert_eq!(buf[center + 3], 0);
            // Outer corners outside the rounded ring are cleared.
            assert_eq!(buf[3], 0);
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    /// Highlighting is currently Windows-only.
    pub fn set_highlight_window(_hwnd: Option<i64>, _restore_if_minimized: bool) {}

    pub fn set_highlight_region(_rect: Option<crate::config::RegionRect>) {}

    pub fn clear_highlight() {}
}

pub use imp::{clear_highlight, set_highlight_region, set_highlight_window};
