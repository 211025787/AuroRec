use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::platform;

pub const RIPPLE_DURATION_MS: u64 = 380;
/// Mouse trail points stay visible for this long.
pub const TRAIL_LIFETIME_MS: u64 = 520;
/// Hard cap on stored trail samples.
const TRAIL_MAX_POINTS: usize = 96;

#[derive(Clone, Copy, Debug)]
pub struct ClickRipple {
    pub x: i32,
    pub y: i32,
    pub started: Instant,
}

impl ClickRipple {
    pub fn age_secs(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TrailPoint {
    pub x: i32,
    pub y: i32,
    pub captured: Instant,
}

/// Tracks mouse path and clicks globally while recording so the frame
/// processor can render the trail and ripple feedback. Only polled while at
/// least one of the two effects is enabled.
pub struct EffectsState {
    ripples: Mutex<Vec<ClickRipple>>,
    trail: Mutex<VecDeque<TrailPoint>>,
}

impl EffectsState {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { ripples: Mutex::new(Vec::new()), trail: Mutex::new(VecDeque::new()) })
    }

    pub fn spawn_tracker(
        self: &Arc<Self>,
        stop: Arc<AtomicBool>,
        paused: Arc<AtomicBool>,
        track_clicks: bool,
        track_trail: bool,
    ) -> JoinHandle<()> {
        let state = Arc::clone(self);
        thread::Builder::new()
            .name("aurorec-effects".into())
            .spawn(move || {
                let mut prev_left = false;
                let mut prev_right = false;
                while !stop.load(Ordering::Relaxed) {
                    if paused.load(Ordering::Relaxed) {
                        // Drop samples captured while paused so the trail does
                        // not jump across the pause boundary on resume.
                        state.trail.lock().clear();
                        prev_left = track_clicks && platform::mouse_left_down();
                        prev_right = track_clicks && platform::mouse_right_down();
                        thread::sleep(Duration::from_millis(8));
                        continue;
                    }
                    if track_clicks {
                        let left = platform::mouse_left_down();
                        let right = platform::mouse_right_down();
                        let left_click = left && !prev_left;
                        let right_click = right && !prev_right;
                        prev_left = left;
                        prev_right = right;
                        if left_click || right_click {
                            if let Some((x, y)) = platform::cursor_position() {
                                let mut list = state.ripples.lock();
                                let now = Instant::now();
                                list.retain(|r| {
                                    now.duration_since(r.started) < Duration::from_millis(RIPPLE_DURATION_MS + 20)
                                });
                                if list.len() >= 8 {
                                    list.remove(0);
                                }
                                list.push(ClickRipple { x, y, started: now });
                            }
                        }
                    }
                    if track_trail {
                        if let Some((x, y)) = platform::cursor_position() {
                            let now = Instant::now();
                            let mut trail = state.trail.lock();
                            while let Some(front) = trail.front() {
                                if now.duration_since(front.captured) > Duration::from_millis(TRAIL_LIFETIME_MS + 30) {
                                    trail.pop_front();
                                } else {
                                    break;
                                }
                            }
                            let should_push = match trail.back() {
                                None => true,
                                Some(last) => {
                                    let dx = x - last.x;
                                    let dy = y - last.y;
                                    dx * dx + dy * dy >= 2
                                }
                            };
                            if should_push {
                                if trail.len() >= TRAIL_MAX_POINTS {
                                    trail.pop_front();
                                }
                                trail.push_back(TrailPoint { x, y, captured: now });
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(8));
                }
            })
            .unwrap_or_else(|_| thread::spawn(|| {}))
    }

    pub fn active(&self) -> Vec<ClickRipple> {
        let now = Instant::now();
        let mut list = self.ripples.lock();
        list.retain(|r| now.duration_since(r.started) < Duration::from_millis(RIPPLE_DURATION_MS));
        list.clone()
    }

    /// Returns the live trail samples from oldest to newest.
    pub fn active_trail(&self) -> Vec<TrailPoint> {
        let now = Instant::now();
        let mut trail = self.trail.lock();
        while let Some(front) = trail.front() {
            if now.duration_since(front.captured) > Duration::from_millis(TRAIL_LIFETIME_MS) {
                trail.pop_front();
            } else {
                break;
            }
        }
        trail.iter().copied().collect()
    }
}
