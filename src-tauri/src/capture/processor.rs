use std::sync::Arc;

use rayon::prelude::*;

use crate::capture::effects::{EffectsState, TRAIL_LIFETIME_MS};
use crate::capture::traits::{ClickMap, ResolvedTarget};
use crate::capture::{FrameSlot, ThumbFrame};
use crate::config::ResolutionPreset;
use crate::platform;

/// Ripple lifetime in seconds; must match `effects::RIPPLE_DURATION_MS`.
const RIPPLE_LIFETIME_SECS: f32 = 0.38;
/// Trail lifetime in seconds; must match `effects::TRAIL_LIFETIME_MS`.
const TRAIL_LIFETIME_SECS: f32 = TRAIL_LIFETIME_MS as f32 / 1000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CropRect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl CropRect {
    pub fn clamp_to(self, frame_w: usize, frame_h: usize) -> Option<Self> {
        if frame_w < 2 || frame_h < 2 {
            return None;
        }
        let x = self.x.min(frame_w - 2);
        let y = self.y.min(frame_h - 2);
        let width = self.width.min(frame_w - x);
        let height = self.height.min(frame_h - y);
        if width < 2 || height < 2 {
            None
        } else {
            Some(CropRect { x, y, width, height })
        }
    }
}

/// Compute the encoded resolution for a source size and a resolution preset.
/// The aspect ratio is preserved and both dimensions are rounded down to even
/// numbers (required by H.264 4:2:0).
pub fn compute_output_dimensions(src_w: u32, src_h: u32, preset: ResolutionPreset) -> (u32, u32) {
    match preset.bounding_box() {
        None => (make_even(src_w), make_even(src_h)),
        Some((box_w, box_h)) => {
            if src_w == 0 || src_h == 0 {
                return (make_even(box_w), make_even(box_h));
            }
            let scale = (box_w as f64 / src_w as f64).min(box_h as f64 / src_h as f64);
            let w = (src_w as f64 * scale).round().max(2.0) as u32;
            let h = (src_h as f64 * scale).round().max(2.0) as u32;
            (make_even(w), make_even(h))
        }
    }
}

pub fn make_even(value: u32) -> u32 {
    let v = value.max(2);
    if v % 2 == 1 {
        v - 1
    } else {
        v
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DrawRipple {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub thickness: f32,
    pub fill_alpha: f32,
    pub ring_alpha: f32,
    /// BGR color.
    pub color: [u8; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct DrawTrailPoint {
    pub x: f32,
    pub y: f32,
    /// Half thickness of the trail at this sample, in output pixels.
    pub radius: f32,
    pub alpha: f32,
}

#[derive(Clone, Copy, Debug)]
enum CropSpec {
    Full,
    Normalized { fx: f64, fy: f64, fw: f64, fh: f64 },
}

/// Converts captured BGRA frames (top-down, possibly padded) into the encoded
/// layout: cropped, scaled, click effects applied and vertically flipped to
/// bottom-up BGRA as expected by the Media Foundation pipeline.
pub struct FrameProcessor {
    crop: CropSpec,
    out_w: u32,
    out_h: u32,
    effects: Option<Arc<EffectsState>>,
    click_map: ClickMap,
    effect_scale: f32,
}

impl FrameProcessor {
    pub fn new(resolved: &ResolvedTarget, out_w: u32, out_h: u32, effects: Option<Arc<EffectsState>>) -> Self {
        let crop = match &resolved.target {
            crate::capture::CaptureTarget::Region { monitor_id, region } => platform::find_monitor(Some(monitor_id))
                .map(|monitor| CropSpec::Normalized {
                    fx: (region.x - monitor.x) as f64 / monitor.width.max(1) as f64,
                    fy: (region.y - monitor.y) as f64 / monitor.height.max(1) as f64,
                    fw: region.width as f64 / monitor.width.max(1) as f64,
                    fh: region.height as f64 / monitor.height.max(1) as f64,
                })
                .unwrap_or(CropSpec::Full),
            _ => CropSpec::Full,
        };
        let effect_scale = (resolved.monitor_scale * out_w as f64 / resolved.click_map.screen_w.max(1.0)) as f32;
        Self {
            crop,
            out_w,
            out_h,
            effects,
            click_map: resolved.click_map,
            effect_scale: effect_scale.max(0.4),
        }
    }

    pub fn output_size(&self) -> (u32, u32) {
        (self.out_w, self.out_h)
    }

    fn crop_in_frame(&self, frame_w: usize, frame_h: usize) -> CropRect {
        match self.crop {
            CropSpec::Full => CropRect { x: 0, y: 0, width: frame_w, height: frame_h },
            CropSpec::Normalized { fx, fy, fw, fh } => CropRect {
                x: (fx * frame_w as f64).round().max(0.0) as usize,
                y: (fy * frame_h as f64).round().max(0.0) as usize,
                width: (fw * frame_w as f64).round().max(2.0) as usize,
                height: (fh * frame_h as f64).round().max(2.0) as usize,
            },
        }
    }

    pub fn process(&self, frame: &mut windows_capture::frame::FrameBuffer<'_>, slot: &mut FrameSlot, scratch: &mut Vec<u8>) {
        let fw = frame.width() as usize;
        let fh = frame.height() as usize;
        let pitch = frame.row_pitch() as usize;
        if fw < 2 || fh < 2 || pitch < fw * 4 {
            return;
        }
        let Some(crop) = self.crop_in_frame(fw, fh).clamp_to(fw, fh) else { return };
        let raw = frame.as_raw_buffer();
        let need = pitch * fh;
        if raw.len() < need {
            return;
        }
        let src: &[u8] = &raw[..need];
        let out_w = self.out_w;
        let out_h = self.out_h;
        let out_bytes = (out_w as usize) * (out_h as usize) * 4;
        if slot.data.len() != out_bytes {
            slot.data.resize(out_bytes, 0);
        }
        slot.width = out_w;
        slot.height = out_h;
        let ripples = self.collect_ripples();
        let trail = self.collect_trail();
        process_frame_data(src, pitch, crop, out_w, out_h, &mut slot.data, scratch, &ripples, &trail);
    }

    fn collect_trail(&self) -> Vec<DrawTrailPoint> {
        let Some(effects) = &self.effects else { return Vec::new() };
        let samples = effects.active_trail();
        if samples.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(samples.len());
        for point in samples {
            let age = point.captured.elapsed().as_secs_f32();
            let fresh = (1.0 - age / TRAIL_LIFETIME_SECS).clamp(0.0, 1.0);
            if fresh <= 0.01 {
                continue;
            }
            let cx = (point.x as f64 - self.click_map.origin_x) * self.out_w as f64 / self.click_map.screen_w;
            let cy = (point.y as f64 - self.click_map.origin_y) * self.out_h as f64 / self.click_map.screen_h;
            if cx < -80.0 || cy < -80.0 || cx > self.out_w as f64 + 80.0 || cy > self.out_h as f64 + 80.0 {
                continue;
            }
            let radius = (1.15 + 2.35 * fresh.powf(0.8)) * self.effect_scale;
            let alpha = 0.66 * fresh.powf(1.25);
            out.push(DrawTrailPoint { x: cx as f32, y: cy as f32, radius, alpha });
        }
        out
    }

    fn collect_ripples(&self) -> Vec<DrawRipple> {
        let Some(effects) = &self.effects else { return Vec::new() };
        let active = effects.active();
        if active.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(active.len());
        for ripple in active {
            let progress = (ripple.age_secs() / RIPPLE_LIFETIME_SECS).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - progress) * (1.0 - progress);
            let radius = (11.0 + (34.0 - 11.0) * eased) * self.effect_scale;
            let cx = (ripple.x as f64 - self.click_map.origin_x) * self.out_w as f64 / self.click_map.screen_w;
            let cy = (ripple.y as f64 - self.click_map.origin_y) * self.out_h as f64 / self.click_map.screen_h;
            if cx < -60.0 || cy < -60.0 || cx > self.out_w as f64 + 60.0 || cy > self.out_h as f64 + 60.0 {
                continue;
            }
            out.push(DrawRipple {
                cx: cx as f32,
                cy: cy as f32,
                radius,
                thickness: (3.0 * self.effect_scale).max(1.6),
                fill_alpha: 0.20 * (1.0 - progress),
                ring_alpha: 0.85 * (1.0 - progress),
                color: [255, 122, 0],
            });
        }
        out
    }
}

/// Core frame conversion. `dst` receives `out_w * out_h * 4` bytes of BGRA in
/// bottom-up row order.
#[allow(clippy::too_many_arguments)]
pub fn process_frame_data(
    src: &[u8],
    src_pitch: usize,
    crop: CropRect,
    out_w: u32,
    out_h: u32,
    dst: &mut [u8],
    scratch: &mut Vec<u8>,
    ripples: &[DrawRipple],
    trail: &[DrawTrailPoint],
) {
    let out_w_us = out_w as usize;
    let out_h_us = out_h as usize;
    let row_bytes = out_w_us * 4;
    let sw = crop.width;
    let sh = crop.height;

    if sw == out_w_us && sh == out_h_us {
        dst.par_chunks_mut(row_bytes).enumerate().for_each(|(row_index, row)| {
            let logical_y = out_h_us - 1 - row_index;
            let start = (crop.y + logical_y) * src_pitch + crop.x * 4;
            row.copy_from_slice(&src[start..start + row_bytes]);
        });
    } else {
        let src_row_bytes = sw * 4;
        let need = sh * src_row_bytes;
        if scratch.len() < need {
            scratch.resize(need, 0);
        }
        let scratch = &mut scratch[..need];
        for y in 0..sh {
            let start = (crop.y + y) * src_pitch + crop.x * 4;
            scratch[y * src_row_bytes..(y + 1) * src_row_bytes].copy_from_slice(&src[start..start + src_row_bytes]);
        }

        let sx_step = sw as f32 / out_w as f32;
        let sy_step = sh as f32 / out_h as f32;
        let mut x0s = vec![0usize; out_w_us];
        let mut x1s = vec![0usize; out_w_us];
        let mut wxs = vec![0f32; out_w_us];
        for x in 0..out_w_us {
            let sx = ((x as f32 + 0.5) * sx_step - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as usize;
            x0s[x] = x0;
            x1s[x] = (x0 + 1).min(sw - 1);
            wxs[x] = sx - x0 as f32;
        }
        let scratch_ref: &[u8] = scratch;
        dst.par_chunks_mut(row_bytes).enumerate().for_each(|(row_index, row)| {
            let logical_y = out_h_us - 1 - row_index;
            let sy = ((logical_y as f32 + 0.5) * sy_step - 0.5).clamp(0.0, (sh - 1) as f32);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(sh - 1);
            let wy = sy - y0 as f32;
            let row0 = &scratch_ref[y0 * src_row_bytes..(y0 + 1) * src_row_bytes];
            let row1 = &scratch_ref[y1 * src_row_bytes..(y1 + 1) * src_row_bytes];
            for x in 0..out_w_us {
                let p0 = x0s[x] * 4;
                let p1 = x1s[x] * 4;
                let wx = wxs[x];
                let o = x * 4;
                for c in 0..4 {
                    let a = row0[p0 + c] as f32;
                    let b = row0[p1 + c] as f32;
                    let c0 = row1[p0 + c] as f32;
                    let d = row1[p1 + c] as f32;
                    let top = a + (b - a) * wx;
                    let bottom = c0 + (d - c0) * wx;
                    let value = top + (bottom - top) * wy;
                    row[o + c] = (value.clamp(0.0, 255.0) + 0.5) as u8;
                }
            }
        });
    }

    if !trail.is_empty() {
        draw_mouse_trail(dst, out_w, out_h, trail);
    }
    if !ripples.is_empty() {
        for ripple in ripples {
            draw_ripple(dst, out_w, out_h, ripple);
        }
    }
}

/// Draw a soft, fading polyline following the mouse path. Coordinates are in
/// top-down output pixels while `dst` is bottom-up BGRA.
pub fn draw_mouse_trail(dst: &mut [u8], width: u32, height: u32, points: &[DrawTrailPoint]) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        draw_trail_segment(dst, width, height, &points[0], &points[0]);
        return;
    }
    for pair in points.windows(2) {
        draw_trail_segment(dst, width, height, &pair[0], &pair[1]);
    }
}

/// Capsule shaped segment from `a` to `b`; uses `b`'s radius and opacity so the
/// trail visibly tapers and fades toward the oldest samples.
fn draw_trail_segment(dst: &mut [u8], width: u32, height: u32, a: &DrawTrailPoint, b: &DrawTrailPoint) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || dst.len() < w * h * 4 {
        return;
    }
    let radius = b.radius.max(0.6);
    let core_alpha = b.alpha.clamp(0.0, 0.85);
    if core_alpha <= 0.004 {
        return;
    }
    let glow_radius = radius * 2.7;
    let max_r = glow_radius + 1.0;
    let min_x = ((a.x.min(b.x) - max_r).floor().max(0.0)) as usize;
    let max_x_f = (a.x.max(b.x) + max_r).ceil().min(width as f32 - 1.0);
    let min_y = ((a.y.min(b.y) - max_r).floor().max(0.0)) as usize;
    let max_y_f = (a.y.max(b.y) + max_r).ceil().min(height as f32 - 1.0);
    if max_x_f < 0.0 || max_y_f < 0.0 {
        return;
    }
    let max_x = max_x_f as usize;
    let max_y = max_y_f as usize;
    if min_x > max_x || min_y > max_y {
        return;
    }
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    // BGR for a soft accent blue (RGB 86, 180, 255).
    let color = [255u8, 180u8, 86u8];
    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        let buffer_row = h - 1 - y;
        let row_offset = buffer_row * w * 4;
        for x in min_x..=max_x {
            let px = x as f32 + 0.5;
            let t = if len2 > 1e-6 {
                (((px - a.x) * dx + (py - a.y) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let proj_x = a.x + dx * t;
            let proj_y = a.y + dy * t;
            let ox = px - proj_x;
            let oy = py - proj_y;
            let dist = (ox * ox + oy * oy).sqrt();
            if dist >= glow_radius {
                continue;
            }
            let core = ((radius - dist + 0.75).clamp(0.0, 1.5) / 1.5) * core_alpha;
            let glow_falloff = (1.0 - dist / glow_radius).max(0.0);
            let glow = glow_falloff * glow_falloff * core_alpha * 0.36;
            let alpha = (core + glow).clamp(0.0, 0.92);
            if alpha <= 0.003 {
                continue;
            }
            let idx = row_offset + x * 4;
            let inv = 1.0 - alpha;
            dst[idx] = (dst[idx] as f32 * inv + color[0] as f32 * alpha) as u8;
            dst[idx + 1] = (dst[idx + 1] as f32 * inv + color[1] as f32 * alpha) as u8;
            dst[idx + 2] = (dst[idx + 2] as f32 * inv + color[2] as f32 * alpha) as u8;
            dst[idx + 3] = 255;
        }
    }
}

/// Alpha-blended ripple ring; coordinates are top-down logical pixels while
/// `dst` is stored bottom-up.
pub fn draw_ripple(dst: &mut [u8], width: u32, height: u32, ripple: &DrawRipple) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || dst.len() < w * h * 4 {
        return;
    }
    let outer = ripple.radius + ripple.thickness + 1.0;
    let x_start = (ripple.cx - outer).floor().max(0.0) as usize;
    let x_end = (ripple.cx + outer).ceil().min(width as f32 - 1.0).max(0.0) as usize;
    let y_start = (ripple.cy - outer).floor().max(0.0) as usize;
    let y_end = (ripple.cy + outer).ceil().min(height as f32 - 1.0).max(0.0) as usize;
    if x_start > x_end || y_start > y_end || ripple.cx + outer < 0.0 || ripple.cy + outer < 0.0 {
        return;
    }
    for y in y_start..=y_end {
        let dy = y as f32 + 0.5 - ripple.cy;
        let buffer_row = h - 1 - y;
        let row_offset = buffer_row * w * 4;
        for x in x_start..=x_end {
            let dx = x as f32 + 0.5 - ripple.cx;
            let distance = (dx * dx + dy * dy).sqrt();
            let fill = (ripple.radius - distance + 0.75).clamp(0.0, 1.5) / 1.5;
            let ring_distance = (distance - ripple.radius).abs();
            let ring = (ripple.thickness * 0.5 + 0.75 - ring_distance).clamp(0.0, 1.5) / 1.5;
            let alpha = (fill * ripple.fill_alpha + ring * ripple.ring_alpha).clamp(0.0, 0.92);
            if alpha <= 0.003 {
                continue;
            }
            let idx = row_offset + x * 4;
            let inv = 1.0 - alpha;
            dst[idx] = (dst[idx] as f32 * inv + ripple.color[0] as f32 * alpha) as u8;
            dst[idx + 1] = (dst[idx + 1] as f32 * inv + ripple.color[1] as f32 * alpha) as u8;
            dst[idx + 2] = (dst[idx + 2] as f32 * inv + ripple.color[2] as f32 * alpha) as u8;
            dst[idx + 3] = 255;
        }
    }
}

/// Build a small top-down RGB thumbnail from a processed (bottom-up) frame.
pub fn build_thumbnail(slot: &FrameSlot) -> ThumbFrame {
    let w = slot.width.max(1) as usize;
    let h = slot.height.max(1) as usize;
    let tw = slot.width.min(480).max(1) as usize;
    let th = ((tw as f32 * h as f32 / w as f32).round() as u32).max(1) as usize;
    let mut rgb = vec![0u8; tw * th * 3];
    for ty in 0..th {
        let logical_y = (((ty as f32 + 0.5) * h as f32 / th as f32).floor() as usize).min(h - 1);
        let buffer_row = h - 1 - logical_y;
        for tx in 0..tw {
            let x = (((tx as f32 + 0.5) * w as f32 / tw as f32).floor() as usize).min(w - 1);
            let i = (buffer_row * w + x) * 4;
            let o = (ty * tw + tx) * 3;
            if i + 3 < slot.data.len() {
                rgb[o] = slot.data[i + 2];
                rgb[o + 1] = slot.data[i + 1];
                rgb[o + 2] = slot.data[i];
            }
        }
    }
    ThumbFrame { width: tw as u32, height: th as u32, rgb }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_dimensions_follow_preset_and_parity() {
        assert_eq!(compute_output_dimensions(1920, 1080, ResolutionPreset::Auto), (1920, 1080));
        assert_eq!(compute_output_dimensions(1921, 1081, ResolutionPreset::Auto), (1920, 1080));
        assert_eq!(compute_output_dimensions(3840, 2160, ResolutionPreset::P1080), (1920, 1080));
        assert_eq!(compute_output_dimensions(3840, 2160, ResolutionPreset::P1440), (2560, 1440));
        assert_eq!(compute_output_dimensions(3840, 2160, ResolutionPreset::P720), (1280, 720));
        assert_eq!(compute_output_dimensions(3840, 2160, ResolutionPreset::P2160), (3840, 2160));
        // 21:9 source keeps aspect ratio inside the bounding box
        assert_eq!(compute_output_dimensions(3440, 1440, ResolutionPreset::P1080), (1920, 804));
        // Portrait source
        let (w, h) = compute_output_dimensions(1080, 1920, ResolutionPreset::P1080);
        assert_eq!((w, h), (608, 1080));
        // Small source upscales to the preset box
        let (w, h) = compute_output_dimensions(2560, 1440, ResolutionPreset::P2160);
        assert_eq!((w, h), (3840, 2160));
    }

    #[test]
    fn direct_path_flips_rows_and_crops() {
        // 2x2 source: top row red, bottom row blue (BGRA)
        let mut src = Vec::new();
        src.extend_from_slice(&[0, 0, 255, 255]); // top-left red
        src.extend_from_slice(&[0, 0, 255, 255]); // top-right red
        src.extend_from_slice(&[255, 0, 0, 255]); // bottom-left blue
        src.extend_from_slice(&[255, 0, 0, 255]); // bottom-right blue
        let mut dst = vec![0u8; 2 * 2 * 4];
        let mut scratch = Vec::new();
        let crop = CropRect { x: 0, y: 0, width: 2, height: 2 };
        process_frame_data(&src, 8, crop, 2, 2, &mut dst, &mut scratch, &[], &[]);
        // bottom-up buffer: first row = bottom source row (blue)
        assert_eq!(&dst[0..4], &[255, 0, 0, 255]);
        assert_eq!(&dst[8..12], &[0, 0, 255, 255]);

        // Crop top-right 1x1 region scaled to 2x2 -> all red
        let dst2 = &mut vec![0u8; 2 * 2 * 4];
        let crop2 = CropRect { x: 1, y: 0, width: 1, height: 1 };
        process_frame_data(&src, 8, crop2, 2, 2, dst2, &mut scratch, &[], &[]);
        assert_eq!(&dst2[0..4], &[0, 0, 255, 255]);
        assert_eq!(&dst2[12..16], &[0, 0, 255, 255]);
    }

    #[test]
    fn scaled_path_downsamples_average_color() {
        // 2x2 source with 2 red and 2 blue pixels downscaled to 1x1 should be purple-ish
        let mut src = Vec::new();
        src.extend_from_slice(&[0, 0, 255, 255]);
        src.extend_from_slice(&[255, 0, 0, 255]);
        src.extend_from_slice(&[255, 0, 0, 255]);
        src.extend_from_slice(&[0, 0, 255, 255]);
        let mut dst = vec![0u8; 4];
        let mut scratch = Vec::new();
        let crop = CropRect { x: 0, y: 0, width: 2, height: 2 };
        process_frame_data(&src, 8, crop, 1, 1, &mut dst, &mut scratch, &[], &[]);
        assert!(dst[0] > 100 && dst[0] < 155, "blue channel {}", dst[0]);
        assert!(dst[2] > 100 && dst[2] < 155, "red channel {}", dst[2]);
    }

    #[test]
    fn ripple_blends_pixels_inside_bounds() {
        let mut dst = vec![0u8; 20 * 20 * 4];
        let ripple = DrawRipple { cx: 10.0, cy: 10.0, radius: 4.0, thickness: 2.0, fill_alpha: 0.3, ring_alpha: 0.9, color: [255, 122, 0] };
        draw_ripple(&mut dst, 20, 20, &ripple);
        let center_row = 19 - 10; // bottom-up row for logical y=10
        let idx = (center_row * 20 + 10) * 4;
        assert!(dst[idx] > 0, "pixel should be blended");
        // Corners untouched
        assert_eq!(&dst[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn mouse_trail_blends_along_segment_and_leaves_far_pixels_untouched() {
        let mut dst = vec![0u8; 40 * 20 * 4];
        let points = [
            DrawTrailPoint { x: 6.0, y: 10.0, radius: 1.8, alpha: 0.6 },
            DrawTrailPoint { x: 30.0, y: 10.0, radius: 2.4, alpha: 0.7 },
        ];
        draw_mouse_trail(&mut dst, 40, 20, &points);
        // Midpoint of the segment (logical y=10 -> bottom-up row 19-10=9).
        let mid = ((19 - 10) * 40 + 18) * 4;
        assert!(dst[mid] > 0 && dst[mid + 3] == 255, "trail should paint the segment: {:?}", &dst[mid..mid + 4]);
        // Thickest newest end is brighter than the older start.
        let head = ((19 - 10) * 40 + 28) * 4;
        let tail = ((19 - 10) * 40 + 7) * 4;
        assert!(dst[head + 2] >= dst[tail + 2]);
        // Far corner stays transparent.
        assert_eq!(&dst[0..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn thumbnail_is_top_down_rgb() {
        // 2x2 bottom-up buffer: row0 = bottom (blue), row1 = top (red)
        let slot = FrameSlot {
            width: 2,
            height: 2,
            data: vec![255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255],
        };
        let thumb = build_thumbnail(&slot);
        assert_eq!((thumb.width, thumb.height), (2, 2));
        // top row of thumbnail should be red (RGB = 255,0,0)
        assert_eq!(&thumb.rgb[0..3], &[255, 0, 0]);
        // bottom row should be blue (RGB = 0,0,255)
        assert_eq!(&thumb.rgb[9..12], &[0, 0, 255]);
    }
}
