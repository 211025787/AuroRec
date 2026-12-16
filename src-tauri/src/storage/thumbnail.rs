use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;

use crate::error::{AppError, AppResult};

/// Encode a top-down BGRA frame to JPEG and store it as a thumbnail.
pub fn save_thumbnail(
    thumbnail_dir: &Path,
    recording_id: &str,
    width: u32,
    height: u32,
    bgra_top_down: &[u8],
) -> AppResult<std::path::PathBuf> {
    std::fs::create_dir_all(thumbnail_dir)?;
    let rgb = bgra_to_rgb(bgra_top_down);
    if width == 0 || height == 0 || rgb.len() != (width as usize) * (height as usize) * 3 {
        return Err(AppError::msg("缩略图尺寸与数据不匹配"));
    }
    let path = thumbnail_dir.join(format!("{recording_id}.jpg"));
    let file = File::create(&path)?;
    let mut writer = BufWriter::new(file);
    let mut encoder = JpegEncoder::new_with_quality(&mut writer, 82);
    encoder
        .encode(&rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|e| AppError::msg(format!("生成缩略图失败：{e}")))?;
    writer.flush()?;
    Ok(path)
}

/// Encode a top-down RGB frame to JPEG and store it as a thumbnail.
pub fn save_thumbnail_rgb(
    thumbnail_dir: &Path,
    recording_id: &str,
    width: u32,
    height: u32,
    rgb: &[u8],
) -> AppResult<std::path::PathBuf> {
    std::fs::create_dir_all(thumbnail_dir)?;
    if width == 0 || height == 0 || rgb.len() != (width as usize) * (height as usize) * 3 {
        return Err(AppError::msg("缩略图尺寸与数据不匹配"));
    }
    let path = thumbnail_dir.join(format!("{recording_id}.jpg"));
    let file = File::create(&path)?;
    let mut writer = BufWriter::new(file);
    let mut encoder = JpegEncoder::new_with_quality(&mut writer, 82);
    encoder
        .encode(rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|e| AppError::msg(format!("生成缩略图失败：{e}")))?;
    writer.flush()?;
    Ok(path)
}

/// Read a thumbnail from disk and turn it into a data URL for the frontend.
pub fn thumbnail_data_url(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(format!("data:image/jpeg;base64,{}", base64_encode(&bytes)))
}

pub fn bgra_to_rgb(bgra: &[u8]) -> Vec<u8> {
    let pixels = bgra.len() / 4;
    let mut rgb = vec![0u8; pixels * 3];
    for i in 0..pixels {
        rgb[i * 3] = bgra[i * 4 + 2];
        rgb[i * 3 + 1] = bgra[i * 4 + 1];
        rgb[i * 3 + 2] = bgra[i * 4];
    }
    rgb
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    let mut chunks = input.chunks_exact(3);
    for chunk in &mut chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | chunk[2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
    }
    let rem = chunks.remainder();
    match rem.len() {
        1 => {
            let n = (rem[0] as u32) << 16;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn thumbnail_can_be_saved_and_read_back() {
        let dir = std::env::temp_dir().join(format!("aurorec-thumb-{}", uuid::Uuid::new_v4()));
        let (w, h) = (64u32, 36u32);
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            bgra.extend_from_slice(&[200, 120, 40, 255]);
        }
        let path = save_thumbnail(&dir, "rec-1", w, h, &bgra).unwrap();
        let url = thumbnail_data_url(&path).unwrap();
        assert!(url.starts_with("data:image/jpeg;base64,"));
        assert!(url.len() > 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bgra_to_rgb_swaps_channels() {
        let rgb = bgra_to_rgb(&[1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!(rgb, vec![3, 2, 1, 6, 5, 4]);
    }
}
