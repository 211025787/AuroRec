//! Dependency-free animated GIF encoder with streaming frame output.
//!
//! Frames are quantized to a fixed 6x6x6 web-safe palette. The encoder buffers
//! one pending frame so it can compute each frame's centisecond delay from the
//! real presentation timestamp (fixed or variable frame rate) without drift.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::error::{AppError, AppResult};
use crate::media::encoder::EncoderConfig;

const MIN_FRAME_100NS: i64 = 200_000; // 20 ms minimum spacing (GIF delays are centiseconds)

pub struct GifEncoder {
    config: EncoderConfig,
    writer: Option<BufWriter<File>>,
    pending: Option<(Vec<u8>, i64)>,
    first_ts: Option<i64>,
    remainder_100ns: i64,
    last_delay_cs: u16,
}

impl GifEncoder {
    pub fn create(config: EncoderConfig, path: &Path) -> AppResult<Self> {
        if config.width < 2 || config.height < 2 || config.width > u16::MAX as u32 || config.height > u16::MAX as u32 {
            return Err(AppError::encoder("无效的 GIF 输出尺寸"));
        }
        let file = File::create(path).map_err(|e| AppError::encoder(format!("创建 GIF 文件失败：{e}")))?;
        let mut writer = BufWriter::new(file);
        write_header(&mut writer, config.width as u16, config.height as u16)
            .map_err(|e| AppError::encoder(format!("写入 GIF 文件头失败：{e}")))?;
        let default_delay = (100.0 / config.fps.max(1) as f64).round().max(2.0) as u16;
        Ok(Self {
            config,
            writer: Some(writer),
            pending: None,
            first_ts: None,
            remainder_100ns: 0,
            last_delay_cs: default_delay,
        })
    }

    pub fn config(&self) -> &EncoderConfig {
        &self.config
    }

    pub fn send_video(&mut self, bgra_bottom_up: &[u8], timestamp_100ns: i64) -> AppResult<()> {
        let width = self.config.width as usize;
        let height = self.config.height as usize;
        let expected = width * height * 4;
        if bgra_bottom_up.len() != expected {
            return Err(AppError::encoder(format!(
                "视频帧大小不匹配：期望 {expected} 字节，实际 {} 字节",
                bgra_bottom_up.len()
            )));
        }
        let first = *self.first_ts.get_or_insert(timestamp_100ns);
        let timestamp = (timestamp_100ns - first).max(0);
        if let Some((_, pending_ts)) = &self.pending {
            if timestamp.saturating_sub(*pending_ts) < MIN_FRAME_100NS {
                return Ok(());
            }
        }
        let indices = bgra_bottom_up_to_indices(bgra_bottom_up, width, height);
        let Some((pending_indices, pending_ts)) = self.pending.take() else {
            self.pending = Some((indices, timestamp));
            return Ok(());
        };
        let delta = timestamp.saturating_sub(pending_ts);
        let total = delta + self.remainder_100ns;
        let mut delay_cs = ((total + 50_000) / 100_000).max(2);
        delay_cs = delay_cs.min(u16::MAX as i64);
        self.remainder_100ns = total - delay_cs * 100_000;
        self.last_delay_cs = delay_cs as u16;
        let writer = self.writer.as_mut().ok_or_else(|| AppError::encoder("编码器已关闭"))?;
        write_frame(writer, self.config.width as u16, self.config.height as u16, &pending_indices, self.last_delay_cs)
            .map_err(|e| AppError::encoder(format!("写入 GIF 帧失败：{e}")))?;
        self.pending = Some((indices, timestamp));
        Ok(())
    }

    pub fn send_audio(&mut self, _pcm_s16le_stereo: &[u8]) -> AppResult<()> {
        // Animated GIF has no audio track; standalone audio export is handled separately.
        Ok(())
    }

    pub fn finish(mut self) -> AppResult<()> {
        if let (Some(writer), Some((indices, _))) = (self.writer.as_mut(), self.pending.take()) {
            write_frame(writer, self.config.width as u16, self.config.height as u16, &indices, self.last_delay_cs)
                .map_err(|e| AppError::encoder(format!("写入 GIF 帧失败：{e}")))?;
        }
        if let Some(mut writer) = self.writer.take() {
            writer
                .write_all(&[0x3B])
                .and_then(|_| writer.flush())
                .map_err(|e| AppError::encoder(format!("完成 GIF 文件失败：{e}")))?;
        }
        Ok(())
    }
}

fn write_header(writer: &mut BufWriter<File>, width: u16, height: u16) -> std::io::Result<()> {
    writer.write_all(b"GIF89a")?;
    writer.write_all(&width.to_le_bytes())?;
    writer.write_all(&height.to_le_bytes())?;
    // Global color table present, 8-bit color resolution, 256 entries.
    writer.write_all(&[0xF7, 0, 0])?;
    let mut palette = [0u8; 768];
    for r in 0..6u16 {
        for g in 0..6u16 {
            for b in 0..6u16 {
                let idx = (r * 36 + g * 6 + b) as usize * 3;
                palette[idx] = (r * 51) as u8;
                palette[idx + 1] = (g * 51) as u8;
                palette[idx + 2] = (b * 51) as u8;
            }
        }
    }
    writer.write_all(&palette)?;
    // Netscape looping extension (loop forever).
    writer.write_all(&[0x21, 0xFF, 0x0B])?;
    writer.write_all(b"NETSCAPE2.0")?;
    writer.write_all(&[0x03, 0x01, 0x00, 0x00, 0x00])?;
    Ok(())
}

fn write_frame(
    writer: &mut BufWriter<File>,
    width: u16,
    height: u16,
    indices: &[u8],
    delay_cs: u16,
) -> std::io::Result<()> {
    // Graphic Control Extension: disposal method 1, delay, no transparency.
    writer.write_all(&[0x21, 0xF9, 0x04, 0x04])?;
    writer.write_all(&delay_cs.to_le_bytes())?;
    writer.write_all(&[0x00, 0x00])?;
    // Image descriptor: full frame, no local palette, not interlaced.
    writer.write_all(&[0x2C, 0, 0, 0, 0])?;
    writer.write_all(&width.to_le_bytes())?;
    writer.write_all(&height.to_le_bytes())?;
    writer.write_all(&[0x00])?;
    let data = lzw_encode(indices);
    writer.write_all(&[8])?;
    for chunk in data.chunks(255) {
        writer.write_all(&[chunk.len() as u8])?;
        writer.write_all(chunk)?;
    }
    writer.write_all(&[0x00])
}

fn lzw_encode(indices: &[u8]) -> Vec<u8> {
    const CLEAR: u16 = 256;
    const END: u16 = 257;
    let mut out: Vec<u8> = Vec::with_capacity(indices.len() / 2 + 16);
    let mut bitbuf: u32 = 0;
    let mut bitcount: u8 = 0;
    let emit = |code: u16, size: u8, bitbuf: &mut u32, bitcount: &mut u8, out: &mut Vec<u8>| {
        *bitbuf |= (code as u32) << *bitcount;
        *bitcount += size;
        while *bitcount >= 8 {
            out.push((*bitbuf & 0xFF) as u8);
            *bitbuf >>= 8;
            *bitcount -= 8;
        }
    };
    if indices.is_empty() {
        return out;
    }
    let mut code_size: u8 = 9;
    let mut next_code: u16 = 258;
    let mut dict: HashMap<u32, u16> = HashMap::with_capacity(4096);
    emit(CLEAR, code_size, &mut bitbuf, &mut bitcount, &mut out);
    let mut prefix = indices[0] as u16;
    for &byte in &indices[1..] {
        let key = ((prefix as u32) << 8) | byte as u32;
        if let Some(&code) = dict.get(&key) {
            prefix = code;
            continue;
        }
        emit(prefix, code_size, &mut bitbuf, &mut bitcount, &mut out);
        if next_code < 4096 {
            dict.insert(key, next_code);
            next_code += 1;
            if next_code == (1 << code_size) + 1 && code_size < 12 {
                code_size += 1;
            }
        } else {
            emit(CLEAR, code_size, &mut bitbuf, &mut bitcount, &mut out);
            dict.clear();
            next_code = 258;
            code_size = 9;
        }
        prefix = byte as u16;
    }
    emit(prefix, code_size, &mut bitbuf, &mut bitcount, &mut out);
    emit(END, code_size, &mut bitbuf, &mut bitcount, &mut out);
    if bitcount > 0 {
        out.push((bitbuf & 0xFF) as u8);
    }
    out
}

fn bgra_bottom_up_to_indices(src: &[u8], width: usize, height: usize) -> Vec<u8> {
    use rayon::prelude::*;
    let mut out = vec![0u8; width * height];
    let row_bytes = width * 4;
    out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        let src_row = (height - 1 - y) * row_bytes;
        for x in 0..width {
            let p = &src[src_row + x * 4..src_row + x * 4 + 4];
            let b = p[0] as u16;
            let g = p[1] as u16;
            let r = p[2] as u16;
            let ri = (r * 5 + 127) / 255;
            let gi = (g * 5 + 127) / 255;
            let bi = (b * 5 + 127) / 255;
            row[x] = (ri * 36 + gi * 6 + bi) as u8;
        }
    });
    out
}
