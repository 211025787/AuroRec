use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crate::audio::mixer::AudioQueue;

pub type LevelCallback = Arc<dyn Fn(f32) + Send + Sync>;
pub type ErrorCallback = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Clone)]
pub struct CaptureOptions {
    /// Endpoint id; `None` selects the system default device.
    pub device_id: Option<String>,
    /// `true` captures system playback (WASAPI loopback on a render endpoint).
    pub loopback: bool,
    /// Destination queue; `None` when only metering is required.
    pub queue: Option<Arc<AudioQueue>>,
    pub stop: Arc<AtomicBool>,
    pub on_level: Option<LevelCallback>,
    pub on_error: Option<ErrorCallback>,
}

/// Spawn a capture thread that converts incoming audio to 48 kHz stereo f32
/// and pushes it into `options.queue`. The thread exits when `stop` is set or
/// the device fails (reporting through `on_error`).
pub fn spawn_capture(options: CaptureOptions) -> JoinHandle<()> {
    let name = if options.loopback { "aurorec-sysaudio" } else { "aurorec-mic" };
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if let Err(error) = run_capture(&options) {
                tracing::warn!("audio capture ended with error: {error}");
                if !options.stop.load(Ordering::Relaxed) {
                    if let Some(callback) = &options.on_error {
                        callback(error);
                    }
                }
            }
        })
        .unwrap_or_else(|_| thread::spawn(|| {}))
}

#[cfg(not(target_os = "windows"))]
fn run_capture(_options: &CaptureOptions) -> Result<(), String> {
    Err("当前平台暂不支持音频采集".to_string())
}

#[cfg(target_os = "windows")]
fn run_capture(options: &CaptureOptions) -> Result<(), String> {
    wasapi_impl::run(options)
}

#[cfg(target_os = "windows")]
mod wasapi_impl {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use wasapi::{
        initialize_mta, AudioClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat,
    };

    use super::*;
    use crate::audio::format::{PcmConverter, PcmFormat};

    fn select_device(enumerator: &DeviceEnumerator, device_id: Option<&str>, loopback: bool) -> Result<Device, String> {
        if let Some(id) = device_id {
            if let Ok(device) = enumerator.get_device(id) {
                return Ok(device);
            }
        }
        enumerator
            .get_default_device(if loopback { Direction::Render } else { Direction::Capture })
            .map_err(|error| format!("无法打开默认音频设备：{error}"))
    }

    pub fn run(options: &CaptureOptions) -> Result<(), String> {
        let _ = initialize_mta();
        let enumerator = DeviceEnumerator::new().map_err(|error| format!("音频设备枚举失败：{error}"))?;
        let device = select_device(&enumerator, options.device_id.as_deref(), options.loopback)?;
        let mut client: AudioClient = device.get_iaudioclient().map_err(|error| format!("无法获取音频客户端：{error}"))?;
        let (default_period, _min_period) =
            client.get_device_period().map_err(|error| format!("无法获取音频设备周期：{error}"))?;

        // Loopback capture opens a render endpoint and initializes it as a capture stream.
        let stream_direction = Direction::Capture;
        let period = default_period.max(0);
        let target = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
        let preferred = StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: period };
        let active_format = if client.initialize_client(&target, stream_direction, preferred, None).is_ok() {
            target
        } else {
            let mix = client.get_mixformat().map_err(|error| format!("无法获取音频设备格式：{error}"))?;
            let fallback = StreamMode::PollingShared { autoconvert: false, buffer_duration_hns: period };
            client
                .initialize_client(&mix, stream_direction, fallback, None)
                .map_err(|error| format!("初始化音频采集失败：{error}"))?;
            mix
        };

        let format = PcmFormat::from_waveformat(&active_format)?;
        let mut converter = PcmConverter::new(format);
        let capture = client.get_audiocaptureclient().map_err(|error| format!("无法获取采集客户端：{error}"))?;
        let block_align = active_format.get_blockalign().max(1) as usize;
        let buffer_frames = client.get_buffer_size().map_err(|error| format!("无法读取音频缓冲区：{error}"))? as usize;
        let mut packet = vec![0u8; buffer_frames.max(1024) * block_align];
        let mut converted: Vec<f32> = Vec::new();
        client.start_stream().map_err(|error| format!("启动音频采集失败：{error}"))?;

        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut peak_window = 0.0f32;
        let mut result: Result<(), String> = Ok(());

        while !options.stop.load(Ordering::Relaxed) {
            let mut failed = false;
            loop {
                match capture.get_next_packet_size() {
                    Ok(Some(0)) | Ok(None) => break,
                    Ok(Some(_)) => match capture.read_from_device(&mut packet) {
                        Ok((frames_read, _info)) => {
                            if frames_read > 0 {
                                let bytes = frames_read as usize * block_align;
                                converter.convert(&packet[..bytes.min(packet.len())], &mut converted);
                                if !converted.is_empty() {
                                    if let Some(queue) = &options.queue {
                                        queue.push(&converted);
                                    }
                                    if options.on_level.is_some() {
                                        for &sample in &converted {
                                            let magnitude = sample.abs();
                                            if magnitude > peak_window {
                                                peak_window = magnitude;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(wasapi::WasapiError::DataLengthTooShort { .. }) => {
                            // Should not happen with a device-sized buffer; retry next pass.
                            break;
                        }
                        Err(error) => {
                            result = Err(format!("读取音频数据失败：{error}"));
                            failed = true;
                            break;
                        }
                    },
                    Err(error) => {
                        result = Err(format!("音频采集异常：{error}"));
                        failed = true;
                        break;
                    }
                }
            }
            if failed {
                break;
            }
            if let Some(callback) = &options.on_level {
                if last_emit.elapsed() >= Duration::from_millis(40) {
                    let level = peak_window.clamp(0.0, 1.0);
                    peak_window = 0.0;
                    last_emit = Instant::now();
                    callback(level);
                }
            }
            thread::sleep(Duration::from_millis(4));
        }

        let _ = client.stop_stream();
        result
    }
}
