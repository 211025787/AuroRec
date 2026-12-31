use crate::error::{AppError, AppResult};

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: u32 = 2;
pub const AUDIO_BIT_PER_SAMPLE: u32 = 16;
pub const AUDIO_BITRATE: u32 = 192_000;

/// Parameters for the H.264 / AAC / MP4 encoder.
#[derive(Clone, Debug)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Video bitrate in bit/s.
    pub bitrate: u32,
    pub audio_enabled: bool,
    pub audio_bitrate: u32,
    pub audio_sample_rate: u32,
    pub audio_channels: u32,
}

impl EncoderConfig {
    pub fn new(width: u32, height: u32, fps: u32, bitrate: u32, audio_enabled: bool) -> Self {
        Self {
            width,
            height,
            fps,
            bitrate,
            audio_enabled,
            audio_bitrate: AUDIO_BITRATE,
            audio_sample_rate: AUDIO_SAMPLE_RATE,
            audio_channels: AUDIO_CHANNELS,
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::path::Path;

    use windows_capture::encoder::{
        AudioSettingsBuilder, AudioSettingsSubType, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder,
        VideoSettingsSubType,
    };

    use super::*;

    /// Thin wrapper around the hardware-accelerated Media Foundation encoder.
    /// Video frames are raw bottom-up BGRA buffers; audio is interleaved S16LE
    /// PCM at 48 kHz stereo (monotonic timestamps are derived from sample counts).
    pub struct MediaEncoder {
        inner: Option<VideoEncoder>,
        config: EncoderConfig,
    }

    impl MediaEncoder {
        pub fn create(config: EncoderConfig, path: &Path) -> AppResult<Self> {
            if config.width < 2 || config.height < 2 || config.width % 2 != 0 || config.height % 2 != 0 {
                return Err(AppError::encoder(format!(
                    "无效的视频尺寸 {}x{}（宽高必须为不小于 2 的偶数）",
                    config.width, config.height
                )));
            }
            // Media Foundation / WinRT needs COM initialized on this thread.
            unsafe {
                use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }

            let video = VideoSettingsBuilder::new(config.width, config.height)
                .sub_type(VideoSettingsSubType::H264)
                .bitrate(config.bitrate)
                .frame_rate(config.fps.max(1))
                .pixel_aspect_ratio((1, 1));
            let audio = AudioSettingsBuilder::new()
                .bitrate(config.audio_bitrate)
                .sample_rate(config.audio_sample_rate)
                .channel_count(config.audio_channels)
                .bit_per_sample(AUDIO_BIT_PER_SAMPLE)
                .sub_type(AudioSettingsSubType::AAC)
                .disabled(!config.audio_enabled);
            let container = ContainerSettingsBuilder::new();
            let inner = VideoEncoder::new(video, audio, container, path)
                .map_err(|error| AppError::encoder(format!("初始化编码器失败：{error}")))?;
            Ok(Self { inner: Some(inner), config })
        }

        pub fn config(&self) -> &EncoderConfig {
            &self.config
        }

        /// Send one frame (width * height * 4 bytes, bottom-up BGRA).
        /// `timestamp_100ns` is the presentation timestamp in 100 ns units.
        pub fn send_video(&mut self, bgra_bottom_up: &[u8], timestamp_100ns: i64) -> AppResult<()> {
            let expected = self.config.width as usize * self.config.height as usize * 4;
            if bgra_bottom_up.len() != expected {
                return Err(AppError::encoder(format!(
                    "视频帧大小不匹配：期望 {expected} 字节，实际 {} 字节",
                    bgra_bottom_up.len()
                )));
            }
            let encoder = self.inner.as_mut().ok_or_else(|| AppError::encoder("编码器已关闭"))?;
            encoder
                .send_frame_buffer(bgra_bottom_up, timestamp_100ns)
                .map_err(|error| AppError::encoder(error.to_string()))
        }

        /// Send one block of interleaved S16LE stereo PCM (timestamps are
        /// derived monotonically from the sample count inside the encoder).
        pub fn send_audio(&mut self, pcm_s16le_stereo: &[u8]) -> AppResult<()> {
            if !self.config.audio_enabled {
                return Err(AppError::encoder("音频编码未启用"));
            }
            let encoder = self.inner.as_mut().ok_or_else(|| AppError::encoder("编码器已关闭"))?;
            encoder
                .send_audio_buffer(pcm_s16le_stereo, 0)
                .map_err(|error| AppError::encoder(error.to_string()))
        }

        /// Flush the pipeline and finalize the MP4 container.
        pub fn finish(mut self) -> AppResult<()> {
            let encoder = self.inner.take().ok_or_else(|| AppError::encoder("编码器已关闭"))?;
            encoder.finish().map_err(|error| AppError::encoder(format!("完成录制封装失败：{error}")))
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use std::path::Path;

    use super::*;

    /// Stub for non-Windows targets.
    pub struct MediaEncoder {
        config: EncoderConfig,
    }

    impl MediaEncoder {
        pub fn create(_config: EncoderConfig, _path: &Path) -> AppResult<Self> {
            Err(AppError::Unsupported("当前平台暂不支持视频编码".into()))
        }

        pub fn config(&self) -> &EncoderConfig {
            &self.config
        }

        pub fn send_video(&mut self, _bgra_bottom_up: &[u8], _timestamp_100ns: i64) -> AppResult<()> {
            Err(AppError::Unsupported("当前平台暂不支持视频编码".into()))
        }

        pub fn send_audio(&mut self, _pcm_s16le_stereo: &[u8]) -> AppResult<()> {
            Err(AppError::Unsupported("当前平台暂不支持音频编码".into()))
        }

        pub fn finish(self) -> AppResult<()> {
            Err(AppError::Unsupported("当前平台暂不支持视频编码".into()))
        }
    }
}

use std::path::Path;

use crate::media::gif_encoder::GifEncoder;
use crate::media::vfr_encoder::VfrEncoder;

/// Encoder wrapper supporting constant frame rate (MediaTranscoder), variable
/// frame rate (Media Foundation Sink Writer) and animated GIF output.
pub enum MediaEncoder {
    Cfr(imp::MediaEncoder),
    Vfr(VfrEncoder),
    Gif(GifEncoder),
}

impl MediaEncoder {
    pub fn create(config: EncoderConfig, path: &Path) -> AppResult<Self> {
        Ok(Self::Cfr(imp::MediaEncoder::create(config, path)?))
    }

    pub fn create_variable(config: EncoderConfig, path: &Path) -> AppResult<Self> {
        Ok(Self::Vfr(VfrEncoder::create(config, path)?))
    }

    /// Bounded-memory Media Foundation Sink Writer encoder used for MP4/MOV
    /// output (both fixed and variable frame rate).
    pub fn create_sink(config: EncoderConfig, path: &Path) -> AppResult<Self> {
        Ok(Self::Vfr(VfrEncoder::create(config, path)?))
    }

    pub fn create_gif(config: EncoderConfig, path: &Path) -> AppResult<Self> {
        Ok(Self::Gif(GifEncoder::create(config, path)?))
    }

    pub fn config(&self) -> &EncoderConfig {
        match self {
            Self::Cfr(encoder) => encoder.config(),
            Self::Vfr(encoder) => encoder.config(),
            Self::Gif(encoder) => encoder.config(),
        }
    }

    pub fn send_video(&mut self, bgra_bottom_up: &[u8], timestamp_100ns: i64) -> AppResult<()> {
        match self {
            Self::Cfr(encoder) => encoder.send_video(bgra_bottom_up, timestamp_100ns),
            Self::Vfr(encoder) => encoder.send_video(bgra_bottom_up, timestamp_100ns),
            Self::Gif(encoder) => encoder.send_video(bgra_bottom_up, timestamp_100ns),
        }
    }

    pub fn send_audio(&mut self, pcm_s16le_stereo: &[u8]) -> AppResult<()> {
        match self {
            Self::Cfr(encoder) => encoder.send_audio(pcm_s16le_stereo),
            Self::Vfr(encoder) => encoder.send_audio(pcm_s16le_stereo),
            Self::Gif(encoder) => encoder.send_audio(pcm_s16le_stereo),
        }
    }

    pub fn finish(self) -> AppResult<()> {
        match self {
            Self::Cfr(encoder) => encoder.finish(),
            Self::Vfr(encoder) => encoder.finish(),
            Self::Gif(encoder) => encoder.finish(),
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Windows Media Foundation runtime; run with --ignored"]
    fn encodes_short_mp4_with_audio() {
        let dir = std::env::temp_dir().join(format!("aurorec-encoder-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.part.mp4");
        let config = EncoderConfig::new(320, 180, 30, 2_000_000, true);
        let mut encoder = MediaEncoder::create(config, &path).expect("encoder init");

        // Alternate colors every 5 frames so the encoded stream has real motion.
        let frame_size = 320 * 180 * 4;
        let mut frame = vec![0u8; frame_size];
        for frame_index in 0..30i64 {
            let shade = ((frame_index / 5) * 40) as u8;
            for pixel in frame.chunks_exact_mut(4) {
                pixel[0] = shade;
                pixel[1] = 120;
                pixel[2] = 255 - shade;
                pixel[3] = 255;
            }
            encoder.send_video(&frame, frame_index * 333_333).expect("send video");
        }
        // 50 blocks of 20 ms = 1 second of 440 Hz tone.
        let mut pcm = Vec::with_capacity(960 * 2 * 2);
        for block in 0..50u32 {
            pcm.clear();
            for i in 0..960u32 {
                let t = (block * 960 + i) as f32 / 48_000.0;
                let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 0.2 * 32767.0) as i16;
                pcm.extend_from_slice(&sample.to_le_bytes());
                pcm.extend_from_slice(&sample.to_le_bytes());
            }
            encoder.send_audio(&pcm).expect("send audio");
        }
        encoder.finish().expect("finish encoder");

        let metadata = std::fs::metadata(&path).expect("output exists");
        assert!(metadata.len() > 2_000, "output too small: {}", metadata.len());
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.windows(4).any(|w| w == b"ftyp"), "MP4 ftyp box missing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
