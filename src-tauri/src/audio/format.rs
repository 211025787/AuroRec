//! Audio format conversion: decodes WASAPI packets of arbitrary mix formats
//! into the internal 48 kHz stereo f32 representation.

pub const TARGET_SAMPLE_RATE: u32 = 48_000;
pub const TARGET_CHANNELS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcmFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub valid_bits: u16,
    pub is_float: bool,
}

impl PcmFormat {
    pub fn float32_stereo_48k() -> Self {
        Self { sample_rate: 48_000, channels: 2, bits_per_sample: 32, valid_bits: 32, is_float: true }
    }

    pub fn int16_stereo_48k() -> Self {
        Self { sample_rate: 48_000, channels: 2, bits_per_sample: 16, valid_bits: 16, is_float: false }
    }

    fn bytes_per_sample(&self) -> usize {
        (self.bits_per_sample as usize + 7) / 8
    }

    fn frame_bytes(&self) -> usize {
        self.bytes_per_sample() * self.channels as usize
    }
}

#[cfg(target_os = "windows")]
impl PcmFormat {
    pub fn from_waveformat(wf: &wasapi::WaveFormat) -> Result<Self, String> {
        let sample_type = wf.get_subformat().map_err(|e| format!("无法识别音频样本类型：{e}"))?;
        let is_float = matches!(sample_type, wasapi::SampleType::Float);
        let bits = wf.get_bitspersample();
        let valid = wf.get_validbitspersample();
        let channels = wf.get_nchannels();
        let sample_rate = wf.get_samplespersec();
        if channels == 0 || sample_rate == 0 || bits == 0 {
            return Err("设备返回了无效的音频格式".to_string());
        }
        Ok(Self {
            sample_rate,
            channels,
            bits_per_sample: bits,
            valid_bits: if valid == 0 { bits } else { valid },
            is_float,
        })
    }
}

pub struct PcmConverter {
    format: PcmFormat,
    pending: Vec<(f32, f32)>,
    pos: f64,
}

impl PcmConverter {
    pub fn new(format: PcmFormat) -> Self {
        Self { format, pending: Vec::new(), pos: 0.0 }
    }

    pub fn format(&self) -> PcmFormat {
        self.format
    }

    fn read_sample(&self, bytes: &[u8]) -> f32 {
        let bits = self.format.bits_per_sample;
        if self.format.is_float {
            return match bits {
                32 if bytes.len() >= 4 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                64 if bytes.len() >= 8 => {
                    f64::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]])
                        as f32
                }
                _ => 0.0,
            };
        }
        match bits {
            16 if bytes.len() >= 2 => i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32_768.0,
            24 if bytes.len() >= 3 => {
                let value = (bytes[0] as i32) | ((bytes[1] as i32) << 8) | ((bytes[2] as i8 as i32) << 16);
                value as f32 / 8_388_608.0
            }
            32 if bytes.len() >= 4 => {
                let value = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                if self.format.valid_bits <= 24 {
                    (value >> 8) as f32 / 8_388_608.0
                } else {
                    value as f32 / 2_147_483_648.0
                }
            }
            8 if !bytes.is_empty() => (bytes[0] as i8) as f32 / 128.0,
            _ => 0.0,
        }
    }

    fn decode_frame(&self, frame: &[u8]) -> (f32, f32) {
        let bytes_per_sample = self.format.bytes_per_sample().max(1);
        let channels = self.format.channels as usize;
        let sample = |index: usize| -> f32 {
            let start = index * bytes_per_sample;
            if start + bytes_per_sample <= frame.len() {
                self.read_sample(&frame[start..start + bytes_per_sample])
            } else {
                0.0
            }
        };
        match channels {
            1 => {
                let s = sample(0);
                (s, s)
            }
            2 => (sample(0), sample(1)),
            4 => {
                let (fl, fr, bl, br) = (sample(0), sample(1), sample(2), sample(3));
                (fl + bl * 0.7071, fr + br * 0.7071)
            }
            6 => {
                // 5.1: FL FR FC LFE BL BR
                let (fl, fr, fc) = (sample(0), sample(1), sample(2));
                let (bl, br) = (sample(4), sample(5));
                (fl + fc * 0.7071 + bl * 0.7071, fr + fc * 0.7071 + br * 0.7071)
            }
            8 => {
                // 7.1: FL FR FC LFE BL BR SL SR
                let (fl, fr, fc) = (sample(0), sample(1), sample(2));
                let (bl, br, sl, sr) = (sample(4), sample(5), sample(6), sample(7));
                (fl + (fc + bl + sl) * 0.7071, fr + (fc + br + sr) * 0.7071)
            }
            _ => {
                let l = sample(0);
                let r = if channels >= 2 { sample(1) } else { l };
                (l, r)
            }
        }
    }

    /// Convert raw interleaved PCM bytes into 48 kHz stereo interleaved f32,
    /// replacing `out`. Resampling state is kept across calls.
    pub fn convert(&mut self, input: &[u8], out: &mut Vec<f32>) {
        out.clear();
        let frame_bytes = self.format.frame_bytes();
        if frame_bytes == 0 || input.len() < frame_bytes {
            return;
        }
        let frames = input.len() / frame_bytes;

        if self.format.sample_rate == TARGET_SAMPLE_RATE {
            out.reserve(frames * 2);
            for i in 0..frames {
                let (l, r) = self.decode_frame(&input[i * frame_bytes..(i + 1) * frame_bytes]);
                out.push(l);
                out.push(r);
            }
            return;
        }

        self.pending.reserve(frames);
        for i in 0..frames {
            self.pending.push(self.decode_frame(&input[i * frame_bytes..(i + 1) * frame_bytes]));
        }
        let step = self.format.sample_rate as f64 / TARGET_SAMPLE_RATE as f64;
        out.reserve((frames as f64 / step) as usize * 2 + 4);
        let last_index = self.pending.len() as f64 - 1.0;
        while self.pos <= last_index {
            let index = self.pos.floor() as usize;
            let next = (index + 1).min(self.pending.len() - 1);
            let frac = (self.pos - index as f64) as f32;
            let a = self.pending[index];
            let b = self.pending[next];
            out.push(a.0 + (b.0 - a.0) * frac);
            out.push(a.1 + (b.1 - a.1) * frac);
            self.pos += step;
        }
        let drop_count = (self.pos.floor() as usize).min(self.pending.len());
        if drop_count > 0 {
            self.pending.drain(0..drop_count);
            self.pos -= drop_count as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32_bytes(samples: &[f32]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    #[test]
    fn float32_stereo_48k_passthrough() {
        let mut converter = PcmConverter::new(PcmFormat::float32_stereo_48k());
        let mut out = Vec::new();
        converter.convert(&f32_bytes(&[0.25, -0.5, 1.0, 0.0]), &mut out);
        assert_eq!(out, vec![0.25, -0.5, 1.0, 0.0]);
    }

    #[test]
    fn mono_int16_is_duplicated() {
        let mut format = PcmFormat::int16_stereo_48k();
        format.channels = 1;
        let mut converter = PcmConverter::new(format);
        let mut bytes = Vec::new();
        for s in [16384i16, -16384i16] {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let mut out = Vec::new();
        converter.convert(&bytes, &mut out);
        assert_eq!(out.len(), 4);
        assert!((out[0] - 0.5).abs() < 1e-4);
        assert!((out[1] - 0.5).abs() < 1e-4);
        assert!((out[2] + 0.5).abs() < 1e-4);
        assert!((out[3] + 0.5).abs() < 1e-4);
    }

    #[test]
    fn int24_in_32bit_container_decodes() {
        let mut format = PcmFormat::int16_stereo_48k();
        format.bits_per_sample = 32;
        format.valid_bits = 24;
        let mut converter = PcmConverter::new(format);
        // 0.5 in 24-bit left aligned inside i32
        let value: i32 = 0x40_0000 << 8;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&value.to_le_bytes());
        bytes.extend_from_slice(&(-value).to_le_bytes());
        let mut out = Vec::new();
        converter.convert(&bytes, &mut out);
        assert!((out[0] - 0.5).abs() < 1e-3, "{}", out[0]);
        assert!((out[1] + 0.5).abs() < 1e-3, "{}", out[1]);
    }

    #[test]
    fn six_channel_downmix_uses_center_channel() {
        let mut format = PcmFormat::float32_stereo_48k();
        format.channels = 6;
        let mut converter = PcmConverter::new(format);
        // FL=0, FR=0, FC=1.0, rest 0
        let mut frame = [0f32; 6];
        frame[2] = 1.0;
        let mut out = Vec::new();
        converter.convert(&f32_bytes(&frame), &mut out);
        assert_eq!(out.len(), 2);
        assert!((out[0] - 0.7071).abs() < 1e-3);
        assert!((out[1] - 0.7071).abs() < 1e-3);
    }

    #[test]
    fn resampling_44k1_to_48k_keeps_duration() {
        let format = PcmFormat { sample_rate: 44_100, channels: 1, bits_per_sample: 32, valid_bits: 32, is_float: true };
        let mut converter = PcmConverter::new(format);
        let total_in = 44_100usize;
        let mut produced = 0usize;
        let mut out = Vec::new();
        let chunk = 441; // 10 ms packets
        let mut index = 0usize;
        while index < total_in {
            let n = chunk.min(total_in - index);
            let frames: Vec<f32> = (0..n).map(|i| ((index + i) as f32 * 0.01).sin()).collect();
            converter.convert(&f32_bytes(&frames), &mut out);
            produced += out.len() / 2;
            index += n;
        }
        assert!(produced >= 47_995 && produced <= 48_003, "produced {produced}");
    }

    #[test]
    fn resampling_96k_to_48k_halves_rate() {
        let format = PcmFormat { sample_rate: 96_000, channels: 2, bits_per_sample: 32, valid_bits: 32, is_float: true };
        let mut converter = PcmConverter::new(format);
        let mut produced = 0usize;
        let mut out = Vec::new();
        let chunk = 960; // 10 ms at 96k
        for _ in 0..100 {
            let frames: Vec<f32> = (0..chunk * 2).map(|i| (i % 7) as f32 * 0.1).collect();
            converter.convert(&f32_bytes(&frames), &mut out);
            produced += out.len() / 2;
        }
        // 1 second at 96k -> ~48000 output frames
        assert!(produced >= 47_990 && produced <= 48_002, "produced {produced}");
    }
}
