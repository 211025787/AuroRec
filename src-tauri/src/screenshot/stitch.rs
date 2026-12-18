//! Vertical overlap detection used to stitch scrolling screenshots.

/// Minimum vertical shift (in pixels) that counts as real scrolling.
pub const MIN_SHIFT: usize = 12;
/// Minimum accepted overlap between two consecutive frames.
pub const MIN_OVERLAP: usize = 32;
/// Maximum mean absolute pixel difference for two rows to be considered equal.
pub const MATCH_THRESHOLD: f32 = 6.0;

fn build_gray_samples(rgba: &[u8], width: usize, height: usize, step_x: usize) -> (Vec<u8>, usize) {
    let cols = (width + step_x - 1) / step_x;
    let mut out = vec![0u8; cols * height];
    for y in 0..height {
        let row = y * width * 4;
        for ci in 0..cols {
            let x = (ci * step_x).min(width - 1);
            let i = row + x * 4;
            let value = (54u32 * rgba[i] as u32 + 183u32 * rgba[i + 1] as u32 + 19u32 * rgba[i + 2] as u32) >> 8;
            out[y * cols + ci] = value as u8;
        }
    }
    (out, cols)
}

/// Estimate how many pixels the content scrolled down between `prev` and `next`.
///
/// Both frames are top-down RGBA buffers of the same size. A template strip is
/// taken from the next frame below any fixed header area and located inside the
/// previous frame; the vertical distance is the scroll shift. Returns `None`
/// when the frames don't overlap enough (reached the end, no scrolling happened,
/// or the scroll step was too large).
pub fn estimate_scroll_shift(prev: &[u8], next: &[u8], width: usize, height: usize) -> Option<usize> {
    if width < 16 || height < 48 {
        return None;
    }
    let expected = width.checked_mul(height)?.checked_mul(4)?;
    if prev.len() < expected || next.len() < expected {
        return None;
    }
    if height <= MIN_SHIFT + MIN_OVERLAP + 24 {
        return None;
    }
    let step_x = (width / 160).max(1);
    let (gp, cols) = build_gray_samples(prev, width, height, step_x);
    let (gn, next_cols) = build_gray_samples(next, width, height, step_x);
    if cols != next_cols || cols == 0 {
        return None;
    }

    // Reject unchanged frames (no scroll happened or content not scrollable).
    let mut same_sum: u64 = 0;
    let mut same_count: u64 = 0;
    let mut sy = 0usize;
    while sy < height {
        let row = sy * cols;
        for ci in 0..cols {
            same_sum += (gp[row + ci] as i32 - gn[row + ci] as i32).unsigned_abs() as u64;
        }
        same_count += cols as u64;
        sy += 6;
    }
    if same_count > 0 && (same_sum as f32 / same_count as f32) < 0.8 {
        return None;
    }

    // Rows which are identical in place (fixed browser chrome, sticky headers,
    // fixed sidebars) must not participate in scroll-shift validation.
    let mut fixed_rows = vec![false; height];
    for y in 0..height {
        let row = y * cols;
        let mut sum: u64 = 0;
        for ci in 0..cols {
            sum += (gp[row + ci] as i32 - gn[row + ci] as i32).unsigned_abs() as u64;
        }
        if (sum as f32 / cols as f32) < 1.5 {
            fixed_rows[y] = true;
        }
    }

    // 1) Coarse candidate via template matching below any fixed header area.
    let strip_h = (height / 5).clamp(24, 64);
    let row_step = (strip_h / 16).max(1);
    let max_shift = height - MIN_OVERLAP;
    let mut coarse_shift = None;
    let mut coarse_score = f32::INFINITY;
    for fraction in [0.28f32, 0.45, 0.62] {
        let y0 = ((height as f32 * fraction) as usize).clamp(24, height.saturating_sub(strip_h + MIN_SHIFT + 8));
        if y0 + strip_h + MIN_SHIFT > height {
            continue;
        }
        let d_max = max_shift.min(height - y0 - strip_h);
        if d_max < MIN_SHIFT {
            continue;
        }
        let score = |shift: usize, stride: usize| -> f32 {
            if shift < MIN_SHIFT || shift > d_max {
                return f32::INFINITY;
            }
            let mut sum: u64 = 0;
            let mut count: u64 = 0;
            let mut y = 0usize;
            while y < strip_h {
                let p_row = (y0 + shift + y) * cols;
                let n_row = (y0 + y) * cols;
                for ci in 0..cols {
                    sum += (gp[p_row + ci] as i32 - gn[n_row + ci] as i32).unsigned_abs() as u64;
                }
                count += cols as u64;
                y += stride;
            }
            if count == 0 {
                f32::INFINITY
            } else {
                sum as f32 / count as f32
            }
        };
        let coarse_step = if d_max > 700 { 2 } else { 1 };
        let mut template_best_d = 0usize;
        let mut template_best = f32::INFINITY;
        let mut d = MIN_SHIFT;
        while d <= d_max {
            let value = score(d, row_step * 2);
            if value < template_best {
                template_best = value;
                template_best_d = d;
            }
            d += coarse_step;
        }
        if !template_best.is_finite() {
            continue;
        }
        let refine_start = template_best_d.saturating_sub(coarse_step).max(MIN_SHIFT);
        let refine_end = (template_best_d + coarse_step).min(d_max);
        for candidate in refine_start..=refine_end {
            let value = score(candidate, row_step);
            if value < template_best {
                template_best = value;
                template_best_d = candidate;
            }
        }
        if template_best < coarse_score {
            coarse_score = template_best;
            coarse_shift = Some(template_best_d);
        }
        if coarse_score <= MATCH_THRESHOLD * 0.5 {
            break;
        }
    }
    let coarse = coarse_shift?;

    // 2) Exact validation over the full overlap (excluding fixed rows) around
    //    the coarse candidate. This removes off-by-N shifts that would cause
    //    duplicated or missing rows at stitching seams.
    let evaluate = |shift: usize| -> Option<f32> {
        if shift < MIN_SHIFT || shift > max_shift {
            return None;
        }
        let overlap = height - shift;
        let mut sum: u64 = 0;
        let mut count: u64 = 0;
        let mut used_rows = 0usize;
        let mut y = 0usize;
        while y < overlap {
            if !fixed_rows[y] {
                let p_row = (y + shift) * cols;
                let n_row = y * cols;
                for ci in 0..cols {
                    sum += (gp[p_row + ci] as i32 - gn[n_row + ci] as i32).unsigned_abs() as u64;
                }
                count += cols as u64;
                used_rows += 1;
            }
            y += 2;
        }
        if used_rows < 16 || count == 0 {
            return None;
        }
        Some(sum as f32 / count as f32)
    };

    let start = coarse.saturating_sub(5).max(MIN_SHIFT);
    let end = (coarse + 5).min(max_shift);
    let mut best_shift = coarse;
    let mut best_err = f32::INFINITY;
    for candidate in start..=end {
        if let Some(err) = evaluate(candidate) {
            if err < best_err {
                best_err = err;
                best_shift = candidate;
            }
        }
    }
    if best_err <= 4.0 {
        Some(best_shift)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(row: usize, x: usize) -> [u8; 4] {
        // Deterministic pseudo-random colors per (row, x) so shifted rows differ.
        let mut h = (row as u64 + 1).wrapping_mul(0x9E3779B1)
            ^ (x as u64 + 1).wrapping_mul(0x85EBCA6B);
        h ^= h >> 15;
        h = h.wrapping_mul(0xC2B2AE35);
        h ^= h >> 13;
        [h as u8, (h >> 8) as u8, (h >> 16) as u8, 255]
    }

    fn frame_from_rows(start_row: usize, width: usize, height: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                out.extend_from_slice(&pixel(start_row + y, x));
            }
        }
        out
    }

    #[test]
    fn detects_scroll_shift_between_consecutive_frames() {
        let (w, h) = (120usize, 240usize);
        let prev = frame_from_rows(0, w, h);
        let next = frame_from_rows(64, w, h);
        assert_eq!(estimate_scroll_shift(&prev, &next, w, h), Some(64));
    }

    #[test]
    fn detects_shift_below_fixed_header() {
        let (w, h) = (120usize, 300usize);
        let make = |scroll: usize| -> Vec<u8> {
            let mut out = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                for x in 0..w {
                    // Top 48 rows simulate fixed browser chrome identical in both frames.
                    let color = if y < 48 { [40u8, 44, 52, 255] } else { pixel(scroll + y - 48, x) };
                    out.extend_from_slice(&color);
                }
            }
            out
        };
        let prev = make(0);
        let next = make(72);
        assert_eq!(estimate_scroll_shift(&prev, &next, w, h), Some(72));
    }

    #[test]
    fn rejects_unchanged_frame_and_tiny_overlap() {
        let (w, h) = (80usize, 160usize);
        let prev = frame_from_rows(0, w, h);
        assert_eq!(estimate_scroll_shift(&prev, &prev, w, h), None);
        let barely = frame_from_rows(h - 16, w, h);
        assert_eq!(estimate_scroll_shift(&prev, &barely, w, h), None);
    }
}
