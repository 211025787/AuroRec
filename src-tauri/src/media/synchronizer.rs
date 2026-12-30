//! Audio/video synchronization helpers: a single monotonic clock shared by
//! the video ticker and the audio mixer, with pause/resume support.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::audio::mixer::{mix_block, AudioQueue, STEREO_SAMPLES_PER_BLOCK};
use crate::capture::FrameStore;
use crate::media::audio_export::AudioRecorder;
use crate::config::QualityPreset;
use crate::media::encoder::MediaEncoder;

pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: u32 = 2;
pub const AUDIO_BITRATE: u32 = 192_000;

/// Compute the target video bitrate from output geometry, frame rate and quality.
pub fn compute_bitrate(width: u32, height: u32, fps: u32, quality: QualityPreset) -> u32 {
    let base = quality.base_bitrate_1080p30() as f64;
    let pixel_factor = (width as f64 * height as f64) / (1920.0 * 1080.0);
    let fps_factor = fps.max(1) as f64 / 30.0;
    let raw = base * pixel_factor.powf(0.85) * fps_factor;
    (raw.round() as u32).clamp(1_000_000, 80_000_000)
}

/// Shared monotonic recording clock. Both video and audio pipelines derive
/// their timeline from it so media stay aligned across pause/resume cycles.
pub struct PauseTracker {
    epoch: Instant,
    paused: AtomicBool,
    pause_started_nanos: AtomicU64,
    paused_total_nanos: AtomicU64,
    transition: Mutex<()>,
}

impl PauseTracker {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
            paused: AtomicBool::new(false),
            pause_started_nanos: AtomicU64::new(0),
            paused_total_nanos: AtomicU64::new(0),
            transition: Mutex::new(()),
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn pause(&self) {
        let _guard = self.transition.lock();
        if !self.paused.load(Ordering::Acquire) {
            let now = self.epoch.elapsed().as_nanos() as u64;
            self.pause_started_nanos.store(now, Ordering::Release);
            self.paused.store(true, Ordering::Release);
        }
    }

    pub fn resume(&self) {
        let _guard = self.transition.lock();
        if self.paused.load(Ordering::Acquire) {
            let now = self.epoch.elapsed().as_nanos() as u64;
            let started = self.pause_started_nanos.load(Ordering::Acquire);
            let total = self.paused_total_nanos.load(Ordering::Acquire).saturating_add(now.saturating_sub(started));
            self.paused_total_nanos.store(total, Ordering::Release);
            self.paused.store(false, Ordering::Release);
        }
    }

    /// Recording time elapsed since start, excluding paused intervals.
    pub fn effective_elapsed(&self) -> Duration {
        let now = self.epoch.elapsed().as_nanos() as u64;
        let total_paused = self.paused_total_nanos.load(Ordering::Acquire);
        let current_pause = if self.paused.load(Ordering::Acquire) {
            now.saturating_sub(self.pause_started_nanos.load(Ordering::Acquire))
        } else {
            0
        };
        let effective = now.saturating_sub(total_paused).saturating_sub(current_pause);
        Duration::from_nanos(effective)
    }

    /// Recording time in 100 ns units (the media timestamp unit).
    pub fn effective_100ns(&self) -> i64 {
        (self.effective_elapsed().as_nanos() / 100) as i64
    }

    pub fn effective_secs(&self) -> u64 {
        self.effective_elapsed().as_secs()
    }
}

impl Default for PauseTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Fatal condition raised by a pipeline thread (window closed, encoder error…).
#[derive(Clone, Debug)]
pub struct FatalInfo {
    pub code: String,
    pub message: String,
}

pub struct FatalFlags {
    inner: Mutex<Option<FatalInfo>>,
}

impl FatalFlags {
    pub fn new() -> Self {
        Self { inner: Mutex::new(None) }
    }

    pub fn report(&self, info: FatalInfo) {
        let mut guard = self.inner.lock();
        if guard.is_none() {
            *guard = Some(info);
        }
    }

    pub fn take(&self) -> Option<FatalInfo> {
        self.inner.lock().take()
    }
}

impl Default for FatalFlags {
    fn default() -> Self {
        Self::new()
    }
}

/// Spawn the video ticker. It sends the latest processed frame at a steady
/// cadence in recording time, duplicating the last frame when the screen is
/// static and stamping frames with the shared pause-aware clock.
pub fn spawn_video_ticker(
    store: Arc<FrameStore>,
    encoder: Arc<Mutex<Option<MediaEncoder>>>,
    pause: Arc<PauseTracker>,
    stop: Arc<AtomicBool>,
    fatal: Arc<FatalFlags>,
    fps: u32,
) -> JoinHandle<()> {
    if fps == 0 {
        return spawn_variable_video_ticker(store, encoder, pause, stop, fatal);
    }
    let interval = Duration::from_nanos(1_000_000_000 / u64::from(fps.max(1)));
    thread::Builder::new()
        .name("aurorec-video".into())
        .spawn(move || {
            let mut next_send = Duration::ZERO;
            while !stop.load(Ordering::Acquire) {
                if store.is_closed() {
                    fatal.report(FatalInfo {
                        code: "window-closed".into(),
                        message: "录制的窗口已关闭，已自动停止并保存录制内容".into(),
                    });
                    break;
                }
                if pause.is_paused() {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let effective = pause.effective_elapsed();
                if effective + Duration::from_millis(1) < next_send {
                    let remaining = next_send - effective;
                    thread::sleep(remaining.min(Duration::from_millis(10)));
                    continue;
                }
                if store.version() == 0 {
                    // Capture has not delivered a frame yet; keep waiting without
                    // advancing the cadence.
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let timestamp = (effective.as_nanos() / 100) as i64;
                let mut failure: Option<String> = None;
                store.read_latest(|frame| {
                    let Some(frame) = frame else { return };
                    if let Some(encoder) = encoder.lock().as_mut() {
                        if let Err(error) = encoder.send_video(&frame.data, timestamp) {
                            failure = Some(error.to_string());
                        }
                    }
                });
                if let Some(message) = failure {
                    fatal.report(FatalInfo { code: "encoder-error".into(), message: format!("视频编码异常：{message}") });
                    break;
                }
                next_send += interval;
                if next_send < effective {
                    // The thread stalled (sleep/hibernate); resync instead of bursting.
                    next_send = effective + interval;
                }
            }
        })
        .unwrap_or_else(|_| thread::spawn(|| {}))
}

/// Spawn the variable-frame-rate video ticker. Frames are sent only when the
/// capture pipeline publishes new screen content, and each sample is stamped
/// with the shared pause-aware clock, so the resulting video frame rate follows
/// the real screen update rate (and drops to near-zero on a static screen).
pub fn spawn_variable_video_ticker(
    store: Arc<FrameStore>,
    encoder: Arc<Mutex<Option<MediaEncoder>>>,
    pause: Arc<PauseTracker>,
    stop: Arc<AtomicBool>,
    fatal: Arc<FatalFlags>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("aurorec-video-vfr".into())
        .spawn(move || {
            let mut last_version = 0u64;
            let mut last_timestamp: i64 = -1;
            let mut healthy = true;
            let mut sent_frames: u64 = 0;
            while !stop.load(Ordering::Acquire) {
                if store.is_closed() {
                    fatal.report(FatalInfo {
                        code: "window-closed".into(),
                        message: "录制的窗口已关闭，已自动停止并保存录制内容".into(),
                    });
                    healthy = false;
                    break;
                }
                if pause.is_paused() {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let version = store.version();
                if version == 0 || version == last_version {
                    thread::sleep(Duration::from_millis(2));
                    continue;
                }
                last_version = version;
                let effective = pause.effective_elapsed();
                let mut timestamp = (effective.as_nanos() / 100) as i64;
                if last_timestamp >= 0 && timestamp <= last_timestamp {
                    timestamp = last_timestamp + 1;
                }
                let mut failure: Option<String> = None;
                store.read_latest(|frame| {
                    let Some(frame) = frame else { return };
                    if let Some(encoder) = encoder.lock().as_mut() {
                        if let Err(error) = encoder.send_video(&frame.data, timestamp) {
                            failure = Some(error.to_string());
                        }
                    }
                });
                if let Some(message) = failure {
                    fatal.report(FatalInfo {
                        code: "encoder-error".into(),
                        message: format!("视频编码异常：{message}"),
                    });
                    healthy = false;
                    break;
                }
                last_timestamp = timestamp;
                sent_frames += 1;
            }
            // Emit one final sample at the stop time so a static tail still has
            // the correct video duration (no frames are produced while idle).
            if healthy && last_timestamp >= 0 && !store.is_closed() {
                let effective = pause.effective_elapsed();
                let timestamp = (effective.as_nanos() / 100) as i64;
                if timestamp > last_timestamp {
                    let mut failure: Option<String> = None;
                    store.read_latest(|frame| {
                        let Some(frame) = frame else { return };
                        if let Some(encoder) = encoder.lock().as_mut() {
                            if let Err(error) = encoder.send_video(&frame.data, timestamp) {
                                failure = Some(error.to_string());
                            }
                        }
                    });
                    if let Some(message) = failure {
                        fatal.report(FatalInfo {
                            code: "encoder-error".into(),
                            message: format!("视频编码异常：{message}"),
                        });
                    } else {
                        sent_frames += 1;
                    }
                }
            }
            tracing::debug!(
                "VFR ticker finished: sent {} frames, video span {} ms",
                sent_frames,
                last_timestamp.max(0) / 10_000
            );
        })
        .unwrap_or_else(|_| thread::spawn(|| {}))
}

/// Spawn the audio mixer. `sources[0]` is the system loopback queue and
/// `sources[1]` (optional) is the microphone queue. Blocks of 20 ms are
/// produced on the same pause-aware timeline as the video ticker.
#[allow(clippy::too_many_arguments)]
pub fn spawn_audio_mixer(
    sources: Vec<Arc<AudioQueue>>,
    encoder: Arc<Mutex<Option<MediaEncoder>>>,
    audio_recorder: Option<Arc<Mutex<Option<AudioRecorder>>>>,
    pause: Arc<PauseTracker>,
    stop: Arc<AtomicBool>,
    fatal: Arc<FatalFlags>,
    on_levels: Option<Arc<dyn Fn(f32, f32) + Send + Sync>>,
) -> JoinHandle<()> {
    let block_duration = Duration::from_millis(20);
    thread::Builder::new()
        .name("aurorec-mixer".into())
        .spawn(move || {
            let mut next_send = Duration::ZERO;
            let mut system_block = [0.0f32; STEREO_SAMPLES_PER_BLOCK];
            let mut mic_block = [0.0f32; STEREO_SAMPLES_PER_BLOCK];
            let mut pcm: Vec<u8> = Vec::with_capacity(STEREO_SAMPLES_PER_BLOCK * 2);
            let mut last_level_emit = Instant::now() - Duration::from_secs(1);

            while !stop.load(Ordering::Acquire) {
                if pause.is_paused() {
                    // Drop audio captured while paused so the resumed timeline
                    // starts fresh and stays aligned with video.
                    for source in &sources {
                        source.clear();
                    }
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let effective = pause.effective_elapsed();
                if effective + Duration::from_millis(1) < next_send {
                    let remaining = next_send - effective;
                    thread::sleep(remaining.min(Duration::from_millis(10)));
                    continue;
                }

                // Drain one block from each source, zero-filling missing data.
                match sources.first() {
                    Some(queue) => {
                        queue.pop_block(&mut system_block);
                    }
                    None => system_block.fill(0.0),
                }
                match sources.get(1) {
                    Some(queue) => {
                        queue.pop_block(&mut mic_block);
                    }
                    None => mic_block.fill(0.0),
                }
                let (system_peak, mic_peak) = mix_block(&system_block, &mic_block, &mut pcm);

                let mut failure: Option<String> = None;
                if let Some(encoder) = encoder.lock().as_mut() {
                    if let Err(error) = encoder.send_audio(&pcm) {
                        failure = Some(error.to_string());
                    }
                }
                if let Some(message) = failure {
                    fatal.report(FatalInfo { code: "encoder-error".into(), message: format!("音频编码异常：{message}") });
                    break;
                }
                if let Some(recorder_arc) = &audio_recorder {
                    let mut guard = recorder_arc.lock();
                    if let Some(recorder) = guard.as_mut() {
                        if let Err(error) = recorder.write(&pcm) {
                            tracing::warn!("failed to write standalone audio file: {error}");
                            *guard = None;
                        }
                    }
                }
                if let Some(callback) = &on_levels {
                    if last_level_emit.elapsed() >= Duration::from_millis(70) {
                        last_level_emit = Instant::now();
                        callback(system_peak, mic_peak);
                    }
                }
                next_send += block_duration;
                if next_send < effective {
                    next_send = effective + block_duration;
                }
            }
        })
        .unwrap_or_else(|_| thread::spawn(|| {}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitrate_scales_with_resolution_fps_and_quality() {
        let standard_1080_30 = compute_bitrate(1920, 1080, 30, QualityPreset::Standard);
        assert_eq!(standard_1080_30, 8_000_000);
        assert_eq!(compute_bitrate(1920, 1080, 30, QualityPreset::Smooth), 4_000_000);
        assert_eq!(compute_bitrate(1920, 1080, 30, QualityPreset::High), 14_000_000);
        assert_eq!(compute_bitrate(1920, 1080, 60, QualityPreset::Standard), 16_000_000);
        let uhd = compute_bitrate(3840, 2160, 30, QualityPreset::Standard);
        assert!(uhd > 24_000_000 && uhd < 28_000_000, "4k bitrate {uhd}");
        assert_eq!(compute_bitrate(1920, 1080, 30, QualityPreset::Standard), 8_000_000);
    }

    #[test]
    fn pause_tracker_excludes_paused_time() {
        let tracker = PauseTracker::new();
        assert!(!tracker.is_paused());
        thread::sleep(Duration::from_millis(30));
        let before = tracker.effective_elapsed();
        assert!(before >= Duration::from_millis(25));
        tracker.pause();
        assert!(tracker.is_paused());
        // pausing twice is a no-op
        tracker.pause();
        let frozen = tracker.effective_elapsed();
        thread::sleep(Duration::from_millis(60));
        let still = tracker.effective_elapsed();
        assert!((still.as_millis() as i64 - frozen.as_millis() as i64).abs() <= 2);
        tracker.resume();
        assert!(!tracker.is_paused());
        thread::sleep(Duration::from_millis(30));
        let after = tracker.effective_elapsed();
        // ~60ms paused must not be counted: total wall ~120ms, effective ~60ms
        assert!(after < Duration::from_millis(105), "effective {after:?}");
        assert!(after >= frozen + Duration::from_millis(20));
    }

    #[test]
    fn fatal_flags_keep_first_report() {
        let flags = FatalFlags::new();
        assert!(flags.take().is_none());
        flags.report(FatalInfo { code: "a".into(), message: "first".into() });
        flags.report(FatalInfo { code: "b".into(), message: "second".into() });
        let info = flags.take().unwrap();
        assert_eq!(info.code, "a");
        assert!(flags.take().is_none());
    }
}
