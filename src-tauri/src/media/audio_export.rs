//! Standalone audio export: the audio mixer streams mixed PCM into a temporary
//! WAV file while recording. On stop, WAV is finalized in place or converted
//! to MP3 / AAC (ADTS) / FLAC with Windows Media Foundation's transcoder.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
const BITS_PER_SAMPLE: u16 = 16;

pub fn normalize_audio_format(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "aac" => "aac".to_string(),
        "wav" => "wav".to_string(),
        "flac" => "flac".to_string(),
        _ => "mp3".to_string(),
    }
}

fn wav_header(data_bytes: u32) -> [u8; 44] {
    let byte_rate = SAMPLE_RATE * CHANNELS as u32 * (BITS_PER_SAMPLE as u32 / 8);
    let block_align = CHANNELS * (BITS_PER_SAMPLE / 8);
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36u32.saturating_add(data_bytes)).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&CHANNELS.to_le_bytes());
    h[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&block_align.to_le_bytes());
    h[34..36].copy_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

pub struct AudioRecorder {
    wav_path: PathBuf,
    file: Option<File>,
    data_bytes: u64,
}

impl AudioRecorder {
    pub fn create(wav_path: &Path) -> AppResult<Self> {
        if let Some(parent) = wav_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = File::create(wav_path)?;
        file.write_all(&wav_header(0))?;
        Ok(Self {
            wav_path: wav_path.to_path_buf(),
            file: Some(file),
            data_bytes: 0,
        })
    }

    pub fn write(&mut self, pcm_s16le_stereo: &[u8]) -> AppResult<()> {
        if pcm_s16le_stereo.is_empty() {
            return Ok(());
        }
        let Some(file) = self.file.as_mut() else {
            return Ok(());
        };
        file.write_all(pcm_s16le_stereo)?;
        self.data_bytes += pcm_s16le_stereo.len() as u64;
        Ok(())
    }

    /// Patch the RIFF/data sizes and close the temporary WAV file.
    pub fn finish(mut self) -> AppResult<PathBuf> {
        if let Some(mut file) = self.file.take() {
            file.flush()?;
            file.seek(SeekFrom::Start(0))?;
            let data_len = self.data_bytes.min(u32::MAX as u64) as u32;
            file.write_all(&wav_header(data_len))?;
            file.flush()?;
        }
        Ok(self.wav_path)
    }
}

/// Convert a finished WAV file into `mp3` / `aac` / `flac`.
pub fn transcode_wav_to_format(wav_path: &Path, output_path: &Path, format: &str) -> AppResult<()> {
    let format = normalize_audio_format(format);
    if format == "wav" {
        let _ = std::fs::remove_file(output_path);
        std::fs::rename(wav_path, output_path)?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        imp::transcode(wav_path, output_path, &format)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (wav_path, output_path);
        Err(AppError::Unsupported("当前平台暂不支持音频转码".into()))
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::path::{Path, PathBuf};

    use windows::core::HSTRING;
    use windows::Media::MediaProperties::{
        AudioEncodingProperties, AudioEncodingQuality, ContainerEncodingProperties, MediaEncodingProfile,
        MediaEncodingSubtypes,
    };
    use windows::Media::Transcoding::MediaTranscoder;
    use windows::Storage::StorageFile;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    use crate::error::{AppError, AppResult};

    fn build_profile(format: &str) -> AppResult<MediaEncodingProfile> {
        match format {
            "mp3" => MediaEncodingProfile::CreateMp3(AudioEncodingQuality::High)
                .map_err(|e| AppError::msg(format!("无法创建 MP3 编码配置：{e}"))),
            "flac" => MediaEncodingProfile::CreateFlac(AudioEncodingQuality::High)
                .map_err(|e| AppError::msg(format!("无法创建 FLAC 编码配置：{e}"))),
            "aac" => {
                let profile = MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High)
                    .map_err(|e| AppError::msg(format!("无法创建 AAC 编码配置：{e}")))?;
                let audio = AudioEncodingProperties::CreateAacAdts(48_000, 2, 192_000)
                    .map_err(|e| AppError::msg(format!("无法创建 AAC 音频属性：{e}")))?;
                profile
                    .SetAudio(&audio)
                    .map_err(|e| AppError::msg(format!("无法设置 AAC 音频属性：{e}")))?;
                let container = ContainerEncodingProperties::new()
                    .map_err(|e| AppError::msg(format!("无法创建 ADTS 容器属性：{e}")))?;
                container
                    .SetSubtype(&MediaEncodingSubtypes::AacAdts().map_err(|e| AppError::msg(e.to_string()))?)
                    .map_err(|e| AppError::msg(format!("无法设置 ADTS 容器类型：{e}")))?;
                profile
                    .SetContainer(&container)
                    .map_err(|e| AppError::msg(format!("无法设置 ADTS 容器：{e}")))?;
                Ok(profile)
            }
            _ => Err(AppError::msg(format!("不支持的音频格式：{format}"))),
        }
    }

    fn to_hstring(path: &Path) -> HSTRING {
        HSTRING::from(path.to_string_lossy().as_ref())
    }

    pub fn transcode(wav_path: &Path, output_path: &Path, format: &str) -> AppResult<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_file(output_path);
        std::fs::File::create(output_path)?;
        let src = StorageFile::GetFileFromPathAsync(&to_hstring(wav_path))
            .and_then(|op| op.join())
            .map_err(|e| AppError::msg(format!("读取临时音频文件失败：{e}")))?;
        let dst = StorageFile::GetFileFromPathAsync(&to_hstring(output_path))
            .and_then(|op| op.join())
            .map_err(|e| AppError::msg(format!("创建音频文件失败：{e}")))?;
        let profile = build_profile(format)?;
        let transcoder = MediaTranscoder::new().map_err(|e| AppError::msg(format!("初始化音频转码器失败：{e}")))?;
        let _ = transcoder.SetHardwareAccelerationEnabled(true);
        let prepared = transcoder
            .PrepareFileTranscodeAsync(&src, &dst, &profile)
            .and_then(|op| op.join())
            .map_err(|e| AppError::msg(format!("准备音频转码失败：{e}")))?;
        if !prepared.CanTranscode().map_err(|e| AppError::msg(format!("检查音频转码能力失败：{e}")))? {
            return Err(AppError::msg(format!("当前系统不支持导出 {format} 音频")));
        }
        prepared
            .TranscodeAsync()
            .and_then(|op| op.join())
            .map_err(|e| AppError::msg(format!("音频转码失败：{e}")))?;
        let size = std::fs::metadata(output_path).map(|meta| meta.len()).unwrap_or(0);
        if size == 0 {
            return Err(AppError::msg("音频文件未生成"));
        }
        Ok(())
    }
}

pub fn audio_extension(format: &str) -> &'static str {
    match normalize_audio_format(format).as_str() {
        "aac" => "aac",
        "wav" => "wav",
        "flac" => "flac",
        _ => "mp3",
    }
}

pub fn audio_temp_wav_path(final_video_path: &Path) -> PathBuf {
    final_video_path.with_extension("part.wav")
}
