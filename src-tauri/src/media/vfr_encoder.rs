//! Variable frame rate encoder backed by Media Foundation's Sink Writer.
//!
//! The bundled `windows-capture` encoder wraps `MediaTranscoder`, which resamples
//! samples to the configured constant frame rate. Variable frame rate recording
//! needs each sample's real presentation timestamp preserved, so this module
//! writes H.264 + AAC samples directly through `IMFSinkWriter` instead.

use crate::error::AppResult;

#[cfg(target_os = "windows")]
mod imp {
    use std::path::Path;

    use windows::core::HSTRING;
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFByteStream, IMFMediaType, IMFSinkWriter, MFAudioFormat_AAC, MFAudioFormat_PCM,
        MFMediaType_Audio, MFMediaType_Video, MFSTARTUP_FULL, MFVideoFormat_H264, MFVideoFormat_NV12,
        MFVideoInterlace_Progressive, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
        MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
        MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
        MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
        MF_VERSION, MFCreateAttributes, MFCreateMemoryBuffer, MFCreateMediaType, MFCreateSample,
        MFCreateSinkWriterFromURL, MFStartup,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    use crate::error::{AppError, AppResult};
    use crate::media::encoder::EncoderConfig;

    fn pack_u64(high: u32, low: u32) -> u64 {
        ((high as u64) << 32) | low as u64
    }

    fn init_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }

    pub struct VfrEncoder {
        writer: Option<IMFSinkWriter>,
        config: EncoderConfig,
        video_stream: u32,
        audio_stream: Option<u32>,
        first_video_ts: Option<i64>,
        audio_timestamp: i64,
    }

    unsafe impl Send for VfrEncoder {}

    impl VfrEncoder {
        pub fn create(config: EncoderConfig, path: &Path) -> AppResult<Self> {
            if config.width < 2 || config.height < 2 || config.width % 2 != 0 || config.height % 2 != 0 {
                return Err(AppError::encoder(format!(
                    "无效的视频尺寸 {}x{}（宽高必须为不小于 2 的偶数）",
                    config.width, config.height
                )));
            }
            init_com();
            unsafe {
                MFStartup(MF_VERSION, MFSTARTUP_FULL)
                    .map_err(|error| AppError::encoder(format!("初始化 Media Foundation 失败：{error}")))?;

                let mut attrs_raw: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attrs_raw, 1)
                    .map_err(|error| AppError::encoder(format!("创建编码属性失败：{error}")))?;
                let attrs = attrs_raw.ok_or_else(|| AppError::encoder("创建编码属性失败"))?;
                attrs
                    .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                    .map_err(|error| AppError::encoder(format!("设置硬件编码失败：{error}")))?;

                let url = HSTRING::from(path.as_os_str().to_string_lossy().as_ref());
                let writer = MFCreateSinkWriterFromURL(&url, None::<&IMFByteStream>, &attrs)
                    .map_err(|error| AppError::encoder(format!("初始化可变帧率编码器失败：{error}")))?;

                let fps = config.fps.max(1);
                let video_out = MFCreateMediaType()
                    .map_err(|error| AppError::encoder(format!("创建视频输出类型失败：{error}")))?;
                video_out
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(encoder_error)?;
                video_out
                    .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                    .map_err(encoder_error)?;
                video_out
                    .SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate)
                    .map_err(encoder_error)?;
                video_out
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(encoder_error)?;
                video_out
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(config.width, config.height))
                    .map_err(encoder_error)?;
                video_out
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))
                    .map_err(encoder_error)?;
                video_out
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                    .map_err(encoder_error)?;
                let video_stream = writer.AddStream(&video_out).map_err(encoder_error)?;

                let video_in = MFCreateMediaType()
                    .map_err(|error| AppError::encoder(format!("创建视频输入类型失败：{error}")))?;
                video_in
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                    .map_err(encoder_error)?;
                video_in
                    .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                    .map_err(encoder_error)?;
                video_in
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .map_err(encoder_error)?;
                video_in
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(config.width, config.height))
                    .map_err(encoder_error)?;
                video_in
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps, 1))
                    .map_err(encoder_error)?;
                video_in
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                    .map_err(encoder_error)?;
                video_in
                    .SetUINT32(&MF_MT_DEFAULT_STRIDE, config.width)
                    .map_err(encoder_error)?;
                writer
                    .SetInputMediaType(video_stream, &video_in, None::<&IMFAttributes>)
                    .map_err(|error| AppError::encoder(format!("设置视频输入类型失败：{error}")))?;

                let audio_stream = if config.audio_enabled {
                    let audio_out = MFCreateMediaType()
                        .map_err(|error| AppError::encoder(format!("创建音频输出类型失败：{error}")))?;
                    audio_out
                        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                        .map_err(encoder_error)?;
                    audio_out
                        .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)
                        .map_err(encoder_error)?;
                    audio_out
                        .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                        .map_err(encoder_error)?;
                    audio_out
                        .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, config.audio_sample_rate)
                        .map_err(encoder_error)?;
                    audio_out
                        .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, config.audio_channels)
                        .map_err(encoder_error)?;
                    audio_out
                        .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, config.audio_bitrate / 8)
                        .map_err(encoder_error)?;
                    let stream = writer.AddStream(&audio_out).map_err(encoder_error)?;

                    let audio_in = MFCreateMediaType()
                        .map_err(|error| AppError::encoder(format!("创建音频输入类型失败：{error}")))?;
                    audio_in
                        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                        .map_err(encoder_error)?;
                    audio_in
                        .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                        .map_err(encoder_error)?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, config.audio_channels)
                        .map_err(encoder_error)?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, config.audio_sample_rate)
                        .map_err(encoder_error)?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                        .map_err(encoder_error)?;
                    audio_in
                        .SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, config.audio_channels * 2)
                        .map_err(encoder_error)?;
                    audio_in
                        .SetUINT32(
                            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
                            config.audio_sample_rate * config.audio_channels * 2,
                        )
                        .map_err(encoder_error)?;
                    writer
                        .SetInputMediaType(stream, &audio_in, None::<&IMFAttributes>)
                        .map_err(|error| AppError::encoder(format!("设置音频输入类型失败：{error}")))?;
                    Some(stream)
                } else {
                    None
                };

                writer
                    .BeginWriting()
                    .map_err(|error| AppError::encoder(format!("启动编码器失败：{error}")))?;

                Ok(Self {
                    writer: Some(writer),
                    config,
                    video_stream,
                    audio_stream,
                    first_video_ts: None,
                    audio_timestamp: 0,
                })
            }
        }

        pub fn config(&self) -> &EncoderConfig {
            &self.config
        }

        pub fn send_video(&mut self, bgra_bottom_up: &[u8], timestamp_100ns: i64) -> AppResult<()> {
            init_com();
            let width = self.config.width as usize;
            let height = self.config.height as usize;
            let expected = width * height * 4;
            if bgra_bottom_up.len() != expected {
                return Err(AppError::encoder(format!(
                    "视频帧大小不匹配：期望 {expected} 字节，实际 {} 字节",
                    bgra_bottom_up.len()
                )));
            }
            let writer = self.writer.as_ref().ok_or_else(|| AppError::encoder("编码器已关闭"))?;
            let first = *self.first_video_ts.get_or_insert(timestamp_100ns);
            let sample_time = (timestamp_100ns - first).max(0);
            unsafe {
                write_video_sample(
                    writer,
                    self.video_stream,
                    width,
                    height,
                    bgra_bottom_up,
                    sample_time,
                )?;
            }
            Ok(())
        }

        pub fn send_audio(&mut self, pcm_s16le_stereo: &[u8]) -> AppResult<()> {
            init_com();
            let stream = self
                .audio_stream
                .ok_or_else(|| AppError::encoder("音频编码未启用"))?;
            let writer = self.writer.as_ref().ok_or_else(|| AppError::encoder("编码器已关闭"))?;
            let block_align = self.config.audio_channels as usize * 2;
            if block_align == 0 || pcm_s16le_stereo.is_empty() {
                return Ok(());
            }
            let frames = (pcm_s16le_stereo.len() / block_align) as i64;
            if frames == 0 {
                return Ok(());
            }
            let duration = frames * 10_000_000 / self.config.audio_sample_rate.max(1) as i64;
            let timestamp = self.audio_timestamp;
            self.audio_timestamp += duration;
            unsafe {
                let bytes = &pcm_s16le_stereo[..(frames as usize * block_align)];
                write_sample(writer, stream, bytes, timestamp, Some(duration))?;
            }
            Ok(())
        }

        pub fn finish(mut self) -> AppResult<()> {
            let writer = self.writer.take().ok_or_else(|| AppError::encoder("编码器已关闭"))?;
            unsafe {
                writer
                    .Finalize()
                    .map_err(|error| AppError::encoder(format!("完成录制封装失败：{error}")))?;
            }
            Ok(())
        }
    }

    fn encoder_error(error: windows::core::Error) -> AppError {
        AppError::encoder(format!("可变帧率编码配置失败：{error}"))
    }

    /// Convert BGRA directly into the Media Foundation sample buffer, avoiding
    /// an extra multi-megabyte intermediate allocation on every frame.
    unsafe fn write_video_sample(
        writer: &IMFSinkWriter,
        stream: u32,
        width: usize,
        height: usize,
        bgra_bottom_up: &[u8],
        timestamp: i64,
    ) -> AppResult<()> {
        let nv12_len = width * height * 3 / 2;
        let buffer = MFCreateMemoryBuffer(nv12_len as u32)
            .map_err(|error| AppError::encoder(format!("创建编码缓冲失败：{error}")))?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        buffer
            .Lock(&mut ptr, None, None)
            .map_err(|error| AppError::encoder(format!("锁定编码缓冲失败：{error}")))?;
        {
            let dst = std::slice::from_raw_parts_mut(ptr, nv12_len);
            bgra_bottom_up_to_nv12_into(bgra_bottom_up, width, height, dst);
        }
        buffer
            .Unlock()
            .map_err(|error| AppError::encoder(format!("解锁编码缓冲失败：{error}")))?;
        buffer
            .SetCurrentLength(nv12_len as u32)
            .map_err(|error| AppError::encoder(format!("设置编码缓冲长度失败：{error}")))?;
        let sample =
            MFCreateSample().map_err(|error| AppError::encoder(format!("创建编码采样失败：{error}")))?;
        sample
            .AddBuffer(&buffer)
            .map_err(|error| AppError::encoder(format!("添加编码缓冲失败：{error}")))?;
        sample
            .SetSampleTime(timestamp)
            .map_err(|error| AppError::encoder(format!("设置采样时间失败：{error}")))?;
        writer
            .WriteSample(stream, &sample)
            .map_err(|error| AppError::encoder(format!("写入编码采样失败：{error}")))?;
        Ok(())
    }

    unsafe fn write_sample(
        writer: &IMFSinkWriter,
        stream: u32,
        data: &[u8],
        timestamp: i64,
        duration: Option<i64>,
    ) -> AppResult<()> {
        let buffer = MFCreateMemoryBuffer(data.len() as u32)
            .map_err(|error| AppError::encoder(format!("创建编码缓冲失败：{error}")))?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        buffer
            .Lock(&mut ptr, None, None)
            .map_err(|error| AppError::encoder(format!("锁定编码缓冲失败：{error}")))?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
        buffer
            .Unlock()
            .map_err(|error| AppError::encoder(format!("解锁编码缓冲失败：{error}")))?;
        buffer
            .SetCurrentLength(data.len() as u32)
            .map_err(|error| AppError::encoder(format!("设置编码缓冲长度失败：{error}")))?;
        let sample = MFCreateSample().map_err(|error| AppError::encoder(format!("创建编码采样失败：{error}")))?;
        sample
            .AddBuffer(&buffer)
            .map_err(|error| AppError::encoder(format!("添加编码缓冲失败：{error}")))?;
        sample
            .SetSampleTime(timestamp)
            .map_err(|error| AppError::encoder(format!("设置采样时间失败：{error}")))?;
        if let Some(duration) = duration {
            sample
                .SetSampleDuration(duration)
                .map_err(|error| AppError::encoder(format!("设置采样时长失败：{error}")))?;
        }
        writer
            .WriteSample(stream, &sample)
            .map_err(|error| AppError::encoder(format!("写入编码采样失败：{error}")))?;
        Ok(())
    }

    /// Convert a packed bottom-up BGRA frame into tightly packed top-down NV12
    /// (BT.601 limited range) with 2x2 chroma averaging.
    fn bgra_bottom_up_to_nv12_into(src: &[u8], width: usize, height: usize, dst: &mut [u8]) {
        use rayon::prelude::*;

        let y_size = width * height;
        let (y_plane, uv_plane) = dst.split_at_mut(y_size);
        let src_row_bytes = width * 4;

        y_plane.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
            let src_row = (height - 1 - y) * src_row_bytes;
            for x in 0..width {
                let p = &src[src_row + x * 4..src_row + x * 4 + 4];
                let b = p[0] as i32;
                let g = p[1] as i32;
                let r = p[2] as i32;
                let luma = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
                row[x] = luma.clamp(0, 255) as u8;
            }
        });

        uv_plane.par_chunks_mut(width).enumerate().for_each(|(uv_y, row)| {
            let out_y0 = uv_y * 2;
            let out_y1 = out_y0 + 1;
            let src_y0 = (height - 1 - out_y0) * src_row_bytes;
            let src_y1 = (height - 1 - out_y1) * src_row_bytes;
            for uv_x in 0..width / 2 {
                let x0 = uv_x * 2;
                let x1 = x0 + 1;
                let mut b_sum = 0i32;
                let mut g_sum = 0i32;
                let mut r_sum = 0i32;
                for (base, x) in [
                    (src_y0, x0),
                    (src_y0, x1),
                    (src_y1, x0),
                    (src_y1, x1),
                ] {
                    let p = &src[base + x * 4..base + x * 4 + 4];
                    b_sum += p[0] as i32;
                    g_sum += p[1] as i32;
                    r_sum += p[2] as i32;
                }
                let b = b_sum / 4;
                let g = g_sum / 4;
                let r = r_sum / 4;
                let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                row[uv_x * 2] = u.clamp(0, 255) as u8;
                row[uv_x * 2 + 1] = v.clamp(0, 255) as u8;
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use std::path::Path;

    use crate::error::{AppError, AppResult};
    use crate::media::encoder::EncoderConfig;

    pub struct VfrEncoder {
        config: EncoderConfig,
    }

    impl VfrEncoder {
        pub fn create(_config: EncoderConfig, _path: &Path) -> AppResult<Self> {
            Err(AppError::Unsupported("当前平台暂不支持可变帧率编码".into()))
        }

        pub fn config(&self) -> &EncoderConfig {
            &self.config
        }

        pub fn send_video(&mut self, _bgra_bottom_up: &[u8], _timestamp_100ns: i64) -> AppResult<()> {
            Err(AppError::Unsupported("当前平台暂不支持可变帧率编码".into()))
        }

        pub fn send_audio(&mut self, _pcm_s16le_stereo: &[u8]) -> AppResult<()> {
            Err(AppError::Unsupported("当前平台暂不支持可变帧率编码".into()))
        }

        pub fn finish(self) -> AppResult<()> {
            Err(AppError::Unsupported("当前平台暂不支持可变帧率编码".into()))
        }
    }
}

pub use imp::VfrEncoder;
