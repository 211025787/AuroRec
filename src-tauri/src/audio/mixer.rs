use std::collections::VecDeque;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::audio::format::TARGET_SAMPLE_RATE;

/// 20 ms audio block at 48 kHz stereo.
pub const BLOCK_FRAMES: usize = 960;
pub const STEREO_SAMPLES_PER_BLOCK: usize = BLOCK_FRAMES * 2;
/// Maximum backlog kept per source; older samples are dropped to bound latency.
const MAX_QUEUED_FRAMES: usize = TARGET_SAMPLE_RATE as usize;

/// Bounded FIFO of stereo interleaved f32 frames shared between a capture
/// thread (producer) and the mixer (consumer).
pub struct AudioQueue {
    inner: Mutex<VecDeque<f32>>,
}

impl AudioQueue {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { inner: Mutex::new(VecDeque::new()) })
    }

    pub fn push(&self, samples: &[f32]) {
        let max_samples = MAX_QUEUED_FRAMES * 2;
        let mut queue = self.inner.lock();
        let incoming = samples.len().min(max_samples);
        for &sample in &samples[samples.len() - incoming..] {
            queue.push_back(sample);
        }
        let overflow = queue.len().saturating_sub(max_samples);
        if overflow > 0 {
            queue.drain(0..overflow);
        }
    }

    /// Fill `out` with a full block; missing frames are zero-filled (silence).
    /// Returns the number of frames that came from real queued data.
    pub fn pop_block(&self, out: &mut [f32; STEREO_SAMPLES_PER_BLOCK]) -> usize {
        let mut queue = self.inner.lock();
        let available = queue.len().min(STEREO_SAMPLES_PER_BLOCK);
        for slot in out.iter_mut().take(available) {
            *slot = queue.pop_front().unwrap_or(0.0);
        }
        for slot in out.iter_mut().skip(available) {
            *slot = 0.0;
        }
        available / 2
    }

    pub fn clear(&self) {
        self.inner.lock().clear();
    }

    pub fn queued_frames(&self) -> usize {
        self.inner.lock().len() / 2
    }
}

/// Soft limiter: transparent below 0.85, smooth compression above.
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    let magnitude = x.abs();
    if magnitude <= 0.85 {
        x
    } else {
        let limited = 0.85 + 0.15 * ((magnitude - 0.85) / 0.15).tanh();
        limited.min(1.0).copysign(x)
    }
}

/// Mix system + microphone blocks (48 kHz stereo f32) into S16LE PCM bytes.
/// Returns the peak absolute levels of each source for UI metering.
pub fn mix_block(system: &[f32], microphone: &[f32], out_pcm: &mut Vec<u8>) -> (f32, f32) {
    out_pcm.clear();
    out_pcm.reserve(STEREO_SAMPLES_PER_BLOCK * 2);
    let mut system_peak = 0.0f32;
    let mut microphone_peak = 0.0f32;
    for i in 0..STEREO_SAMPLES_PER_BLOCK {
        let s = system.get(i).copied().unwrap_or(0.0);
        let m = microphone.get(i).copied().unwrap_or(0.0);
        if s.abs() > system_peak {
            system_peak = s.abs();
        }
        if m.abs() > microphone_peak {
            microphone_peak = m.abs();
        }
        let mixed = soft_limit(s + m);
        let value = (mixed.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out_pcm.extend_from_slice(&value.to_le_bytes());
    }
    (system_peak.min(1.0), microphone_peak.min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_zero_pads_and_bounds_backlog() {
        let queue = AudioQueue::new();
        let mut block = [1.0f32; STEREO_SAMPLES_PER_BLOCK];
        let frames = queue.pop_block(&mut block);
        assert_eq!(frames, 0);
        assert!(block.iter().all(|&v| v == 0.0));

        // Push 1.5 seconds of constant 0.5 samples; backlog is capped at 1 second.
        queue.push(&vec![0.5f32; TARGET_SAMPLE_RATE as usize * 2 + 100]);
        assert!(queue.queued_frames() <= MAX_QUEUED_FRAMES);
        let frames = queue.pop_block(&mut block);
        assert_eq!(frames, BLOCK_FRAMES);
        assert!(block.iter().all(|&v| (v - 0.5).abs() < 1e-6));
    }

    #[test]
    fn soft_limiter_bounds_output() {
        assert!((soft_limit(0.5) - 0.5).abs() < 1e-6);
        assert!(soft_limit(1.8) <= 1.0);
        assert!(soft_limit(1.8) >= 0.99);
        assert!(soft_limit(-1.8) <= -0.99);
        assert!(soft_limit(-1.8) >= -1.0);
    }

    #[test]
    fn mixing_sums_and_encodes_s16() {
        let mut system = [0.0f32; STEREO_SAMPLES_PER_BLOCK];
        let mut mic = [0.0f32; STEREO_SAMPLES_PER_BLOCK];
        system[0] = 0.25;
        system[1] = -0.25;
        mic[0] = 0.5;
        let mut pcm = Vec::new();
        let (sys_peak, mic_peak) = mix_block(&system, &mic, &mut pcm);
        assert!((sys_peak - 0.25).abs() < 1e-6);
        assert!((mic_peak - 0.5).abs() < 1e-6);
        assert_eq!(pcm.len(), STEREO_SAMPLES_PER_BLOCK * 2);
        let first = i16::from_le_bytes([pcm[0], pcm[1]]);
        let second = i16::from_le_bytes([pcm[2], pcm[3]]);
        assert!((first as f32 - 0.75 * 32767.0).abs() < 2.0);
        assert!((second as f32 + 0.25 * 32767.0).abs() < 2.0);
    }

    #[test]
    fn mixing_clips_loud_dual_sources_gracefully() {
        let system = [0.9f32; STEREO_SAMPLES_PER_BLOCK];
        let mic = [0.95f32; STEREO_SAMPLES_PER_BLOCK];
        let mut pcm = Vec::new();
        mix_block(&system, &mic, &mut pcm);
        let peak = pcm
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).abs())
            .max()
            .unwrap();
        assert!(peak <= 32767 && peak > 32000);
    }
}
