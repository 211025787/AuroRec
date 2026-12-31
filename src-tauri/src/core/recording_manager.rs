use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::{DateTime, Local};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::audio::capture::ErrorCallback;
use crate::audio::microphone::spawn_microphone_capture;
use crate::audio::mixer::AudioQueue;
use crate::audio::system_audio::spawn_system_capture;
use crate::capture::{compute_output_dimensions, create_backend, resolve_target, CaptureBackend, CaptureConfig, FrameStore};
use crate::config::{
    normalize_audio_file_format, normalize_output_format, QualityPreset, RecordMode, RecordingPrefs, RegionRect,
    ResolutionPreset,
};
use crate::core::event_manager::{
    emit_completed, emit_error, emit_paused, emit_resumed, emit_started, emit_state, emit_stopped, emit_tick,
    emit_warning, AudioLevelEvent, ErrorEvent, RecordingTick, StoppedEvent, WarningEvent,
};
use crate::core::recording_state::{RecordingState, RecordingStateView};
use crate::core::windowing;
use crate::error::{AppError, AppResult};
use crate::media::encoder::{EncoderConfig, MediaEncoder};
use crate::media::synchronizer::{
    compute_bitrate, spawn_audio_mixer, spawn_video_ticker, FatalFlags, FatalInfo, PauseTracker,
};
use crate::state::AppState;
use crate::storage::file_manager::cleanup_stale_temp_files;
use crate::media::audio_export::{
    audio_extension, audio_temp_wav_path, transcode_wav_to_format, AudioRecorder,
};
use crate::storage::{
    check_disk_space, ensure_output_dir, save_thumbnail_rgb, temp_path_for, unique_audio_path, unique_output_path,
    Database, RecordingRecord,
};

fn default_true() -> bool {
    true
}

fn default_output_format() -> String {
    "mp4".to_string()
}

fn default_audio_file_format() -> String {
    "mp3".to_string()
}

/// Request payload sent by the recorder page (or derived from saved prefs).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRecordingRequest {
    pub mode: RecordMode,
    pub monitor_id: Option<String>,
    pub window_id: Option<i64>,
    pub window_title: Option<String>,
    pub region: Option<RegionRect>,
    pub fps: u32,
    pub resolution: ResolutionPreset,
    pub quality: QualityPreset,
    #[serde(default = "default_output_format")]
    pub output_format: String,
    #[serde(default)]
    pub save_audio_file: bool,
    #[serde(default = "default_audio_file_format")]
    pub audio_file_format: String,
    #[serde(default = "default_true")]
    pub system_audio: bool,
    #[serde(default)]
    pub microphone: bool,
    pub system_device_id: Option<String>,
    pub mic_device_id: Option<String>,
    #[serde(default = "default_true")]
    pub show_cursor: bool,
    #[serde(default)]
    pub click_effect: bool,
    #[serde(default)]
    pub mouse_trail: bool,
    #[serde(default)]
    pub watermark_enabled: bool,
    #[serde(default)]
    pub watermark_text: String,
    #[serde(default)]
    pub watermark_color: String,
    #[serde(default)]
    pub watermark_opacity: f32,
    #[serde(default)]
    pub watermark_font: String,
    #[serde(default)]
    pub watermark_font_size: f32,
}

impl StartRecordingRequest {
    pub fn from_prefs(prefs: &RecordingPrefs) -> Self {
        Self {
            mode: prefs.mode,
            monitor_id: prefs.monitor_id.clone(),
            window_id: prefs.window_id,
            window_title: prefs.window_title.clone(),
            region: prefs.region,
            fps: prefs.fps,
            resolution: prefs.resolution,
            quality: prefs.quality,
            output_format: normalize_output_format(&prefs.output_format),
            save_audio_file: prefs.save_audio_file,
            audio_file_format: normalize_audio_file_format(&prefs.audio_file_format),
            system_audio: prefs.system_audio,
            microphone: prefs.microphone,
            system_device_id: prefs.system_device_id.clone(),
            mic_device_id: prefs.mic_device_id.clone(),
            show_cursor: prefs.show_cursor,
            click_effect: prefs.click_effect,
            mouse_trail: prefs.mouse_trail,
            watermark_enabled: prefs.watermark_enabled,
            watermark_text: prefs.watermark_text.clone(),
            watermark_color: prefs.watermark_color.clone(),
            watermark_opacity: prefs.watermark_opacity,
            watermark_font: prefs.watermark_font.clone(),
            watermark_font_size: prefs.watermark_font_size,
        }
    }
}

struct ActiveSession {
    record_id: String,
    mode: RecordMode,
    final_path: PathBuf,
    temp_path: PathBuf,
    format: String,
    width: u32,
    height: u32,
    fps: u32,
    audio_enabled: bool,
    audio_recorder: Option<Arc<Mutex<Option<AudioRecorder>>>>,
    audio_final_path: Option<PathBuf>,
    audio_format: String,
    started_at: DateTime<Local>,
    backend: Box<dyn CaptureBackend>,
    store: Arc<FrameStore>,
    encoder: Arc<Mutex<Option<MediaEncoder>>>,
    pause: Arc<PauseTracker>,
    stop: Arc<AtomicBool>,
    worker_threads: Vec<JoinHandle<()>>,
    audio_threads: Vec<JoinHandle<()>>,
    supervisor: Option<JoinHandle<()>>,
    /// Target window promoted to topmost for window recording; restored on stop.
    topmost_hwnd: Option<i64>,
    /// Keeps the target window above other windows while recording.
    topmost_watcher: Option<JoinHandle<()>>,
}

struct ManagerInner {
    state: RecordingState,
    duration: u64,
    output_path: Option<String>,
    error: Option<String>,
    recording_id: Option<String>,
    active: Option<ActiveSession>,
}

impl ManagerInner {
    fn view(&self) -> RecordingStateView {
        RecordingStateView {
            state: self.state,
            duration: self.duration,
            output_path: self.output_path.clone(),
            error: self.error.clone(),
            recording_id: self.recording_id.clone(),
        }
    }
}

/// Owns the recording state machine and the single active recording session.
/// Every start/pause/resume/stop request goes through this manager.
pub struct RecordingManager {
    inner: Mutex<ManagerInner>,
}

impl RecordingManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(ManagerInner {
                state: RecordingState::Idle,
                duration: 0,
                output_path: None,
                error: None,
                recording_id: None,
                active: None,
            }),
        }
    }

    pub fn view(&self) -> RecordingStateView {
        self.inner.lock().view()
    }

    pub fn state(&self) -> RecordingState {
        self.inner.lock().state
    }

    pub fn is_busy(&self) -> bool {
        self.inner.lock().state.is_busy()
    }

    pub fn is_active_recording(&self) -> bool {
        self.inner.lock().state.is_active_recording()
    }

    /// Start a new recording. Only allowed from Idle / Completed / Failed.
    pub fn start(self: &Arc<Self>, app: &AppHandle, req: StartRecordingRequest) -> AppResult<RecordingStateView> {
        {
            let mut inner = self.inner.lock();
            if !inner.state.can_start() {
                return Err(AppError::msg(match inner.state {
                    RecordingState::Preparing => "正在准备录制，请稍候",
                    RecordingState::Recording | RecordingState::Paused => "当前已有录制正在进行",
                    RecordingState::Stopping => "正在保存录制内容，请稍候",
                    _ => "当前无法开始录制",
                }));
            }
            inner.state = RecordingState::Preparing;
            inner.error = None;
            inner.duration = 0;
            inner.output_path = None;
            inner.recording_id = None;
        }
        if let Some(state) = app.try_state::<AppState>() {
            *state.last_completion.lock() = None;
        }
        emit_state(app, &self.view());
        // Show the floating toolbar right away so the user gets immediate
        // feedback instead of waiting for encoder/audio/capture initialization.
        windowing::on_recording_started(app);

        // Release the preview microphone monitor so the recording owns the device.
        let minimize_on_record = {
            let state = app.state::<AppState>();
            state.audio_monitor.stop();
            let minimize = state.settings.read().minimize_on_record;
            minimize
        };
        // Minimize the main window before capture starts so it never appears in
        // the recorded frames or the video thumbnail.
        if minimize_on_record {
            // Destroy the main window WebView instead of merely hiding it to
            // keep recording memory low; it is recreated when recording ends.
            windowing::minimize_main_window(app);
            thread::sleep(Duration::from_millis(220));
        }

        // For a specific application window, bring it to the top so it cannot
        // be hidden behind other windows while recording. It is restored when
        // recording stops (only if it was not already topmost before).
        let mut promoted_topmost: Option<i64> = None;
        let mut target_window: Option<i64> = None;
        if req.mode == RecordMode::Window {
            if let Some(hwnd) = req.window_id {
                target_window = Some(hwnd);
                crate::platform::restore_window_if_minimized(hwnd);
                let was_topmost = crate::platform::set_window_topmost(hwnd, true);
                crate::platform::bring_window_to_front(hwnd);
                if !was_topmost {
                    promoted_topmost = Some(hwnd);
                }
            }
        }
        let region_highlight = if req.mode == RecordMode::Region { req.region } else { None };
        match self.start_pipeline(app, req) {
            Ok(mut session) => {
                if let Some(region) = region_highlight {
                    crate::core::highlight::set_highlight_region(Some(region));
                }
                windowing::ensure_watermark_window(app);
                session.topmost_hwnd = promoted_topmost;
                if let Some(hwnd) = target_window {
                    // Re-assert after pipeline setup and keep enforcing topmost while
                    // recording, so the selected window (including multi-window apps)
                    // can never be covered by other windows.
                    crate::platform::set_window_topmost(hwnd, true);
                    let watcher_stop = session.stop.clone();
                    let watcher = std::thread::Builder::new()
                        .name("aurorec-topmost".into())
                        .spawn(move || {
                            while !watcher_stop.load(Ordering::Relaxed) {
                                crate::platform::set_window_topmost(hwnd, true);
                                std::thread::sleep(std::time::Duration::from_millis(350));
                            }
                        })
                        .ok();
                    session.topmost_watcher = watcher;
                }
                let view = {
                    let mut inner = self.inner.lock();
                    inner.active = Some(session);
                    inner.state = RecordingState::Recording;
                    inner.error = None;
                    inner.duration = 0;
                    inner.view()
                };
                emit_started(app, &view);
                emit_state(app, &view);
                windowing::on_recording_started(app);
                Ok(view)
            }
            Err(error) => {
                crate::core::highlight::clear_highlight();
                if let Some(hwnd) = promoted_topmost {
                    crate::platform::set_window_topmost(hwnd, false);
                }
                let message = error.to_string();
                let view = {
                    let mut inner = self.inner.lock();
                    inner.state = RecordingState::Failed;
                    inner.error = Some(message.clone());
                    inner.active = None;
                    inner.view()
                };
                emit_state(app, &view);
                emit_error(app, &ErrorEvent { code: "start-failed".into(), message: message.clone() });
                windowing::on_recording_ended(app);
                Err(AppError::msg(message))
            }
        }
    }

    fn start_pipeline(self: &Arc<Self>, app: &AppHandle, req: StartRecordingRequest) -> AppResult<ActiveSession> {
        let state = app.state::<AppState>();
        let settings = state.settings.read().clone();

        // --- Validate output location ------------------------------------------------
        let output_dir = PathBuf::from(settings.output_dir.trim());
        if settings.output_dir.trim().is_empty() {
            return Err(AppError::msg("尚未设置保存目录，请先在设置中选择保存位置"));
        }
        ensure_output_dir(&output_dir)?;
        check_disk_space(&output_dir)?;
        cleanup_stale_temp_files(&output_dir);

        // --- Resolve geometry -------------------------------------------------------
        crate::core::highlight::clear_highlight();
        let requested_fps = if crate::config::is_supported_fps(req.fps) { req.fps } else { 30 };
        let variable_fps = requested_fps == crate::config::VARIABLE_FPS;
        let nominal_fps = if variable_fps { 60 } else { requested_fps };
        let mut fps = nominal_fps;
        let output_format = normalize_output_format(&req.output_format);
        let audio_file_format = normalize_audio_file_format(&req.audio_file_format);
        let resolved = resolve_target(req.mode, req.monitor_id.as_deref(), req.window_id, req.region)?;
        if let Some(state) = app.try_state::<AppState>() {
            // Screen-space bounds of the recording target for the annotation overlay.
            *state.annotation_bounds.lock() = Some(RegionRect {
                x: resolved.click_map.origin_x.round() as i32,
                y: resolved.click_map.origin_y.round() as i32,
                width: resolved.source_width,
                height: resolved.source_height,
            });
        }
        let (mut out_w, mut out_h) =
            compute_output_dimensions(resolved.source_width, resolved.source_height, req.resolution);
        if output_format == "gif" {
            let (cw, ch) = cap_gif_dimensions(out_w, out_h);
            out_w = cw;
            out_h = ch;
        }
        let started_at = Local::now();
        let final_path = unique_output_path(&output_dir, req.mode, &started_at, &output_format);
        let temp_path = temp_path_for(&final_path);
        let record_id = uuid::Uuid::new_v4().to_string();
        let audio_enabled = req.system_audio || req.microphone;

        // --- Encoder ----------------------------------------------------------------
        // Some hardware H.264 encoders cannot initialize certain resolution/frame
        // rate combinations (e.g. 4K@120 on this GPU). Try the requested frame
        // rate first and gracefully fall back to lower supported rates with a
        // clear warning instead of failing the whole recording.
        let candidates: Vec<u32> = if variable_fps {
            vec![60, 30]
        } else {
            match requested_fps {
                120 => vec![120, 60, 30],
                60 => vec![60, 30],
                other => vec![other],
            }
        };
        let mut encoder_instance = None;
        let mut last_error: Option<AppError> = None;
        if output_format == "gif" {
            let gif_fps = if variable_fps { 60 } else { fps };
            let encoder_config = EncoderConfig::new(out_w, out_h, gif_fps, 1_000_000, false);
            match MediaEncoder::create_gif(encoder_config, &temp_path) {
                Ok(encoder) => encoder_instance = Some(encoder),
                Err(error) => {
                    let _ = std::fs::remove_file(&temp_path);
                    last_error = Some(error);
                }
            }
        } else {
            for candidate in candidates {
                let target_bitrate = compute_bitrate(out_w, out_h, candidate, req.quality);
                // Media Foundation's Sink Writer H.264 encoder applies the
                // bitrate budget per frame based on a 30 fps baseline, so scale
                // the requested rate to keep the actual output bitrate on target
                // at 24/60/120 fps.
                let bitrate = ((target_bitrate as f64) * 30.0 / candidate.max(1) as f64).round() as u32;
                let encoder_config = EncoderConfig::new(out_w, out_h, candidate, bitrate.max(100_000), audio_enabled);
                // Use the back-pressured Sink Writer path for all MP4/MOV
                // recordings: the old transcoder path queued full frames without
                // bound, causing steep memory growth at high frame rates.
                let created = MediaEncoder::create_sink(encoder_config, &temp_path);
                match created {
                    Ok(encoder) => {
                        if candidate != nominal_fps {
                            fps = candidate;
                            let message = if variable_fps {
                                format!("当前显卡编码器不支持 60 帧基准，已切换为 {candidate} 帧基准的可变帧率录制")
                            } else {
                                format!("当前显卡编码器不支持 {requested_fps} 帧，已自动切换为 {candidate} 帧录制")
                            };
                            tracing::warn!("{message}");
                            emit_warning(app, &WarningEvent { code: "fps-fallback".into(), message });
                        }
                        encoder_instance = Some(encoder);
                        break;
                    }
                    Err(error) => {
                        let _ = std::fs::remove_file(&temp_path);
                        last_error = Some(error);
                    }
                }
            }
        }
        let Some(encoder) = encoder_instance else {
            return Err(last_error.unwrap_or_else(|| AppError::encoder("初始化编码器失败")));
        };
        let encoder = Arc::new(Mutex::new(Some(encoder)));

        // --- Capture backend --------------------------------------------------------
        let stop = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(PauseTracker::new());
        let fatal = Arc::new(FatalFlags::new());

        let mut backend = create_backend();
        let capture_config = CaptureConfig {
            resolved: resolved.clone(),
            fps: if variable_fps { crate::config::VARIABLE_FPS } else { fps },
            output_width: out_w,
            output_height: out_h,
            show_cursor: req.show_cursor,
            click_effect: req.click_effect,
            mouse_trail: req.mouse_trail,
        };
        if let Err(error) = backend.start(capture_config) {
            drop_encoder(encoder);
            let _ = std::fs::remove_file(&temp_path);
            return Err(error);
        }
        if let Err(error) = backend.wait_until_ready(Duration::from_secs(5)) {
            let _ = backend.stop();
            drop_encoder(encoder);
            let _ = std::fs::remove_file(&temp_path);
            return Err(error);
        }
        let Some(store) = backend.store() else {
            let _ = backend.stop();
            drop_encoder(encoder);
            let _ = std::fs::remove_file(&temp_path);
            return Err(AppError::capture("采集存储初始化失败"));
        };

        // --- Audio capture ----------------------------------------------------------
        let mut audio_threads: Vec<JoinHandle<()>> = Vec::new();
        let mut sources: Vec<Arc<AudioQueue>> = Vec::new();
        if audio_enabled {
            let system_queue = if req.system_audio {
                let queue = AudioQueue::new();
                let warn_app = app.clone();
                let on_error: ErrorCallback = Arc::new(move |message| {
                    tracing::warn!("system audio capture error: {message}");
                    emit_warning(
                        &warn_app,
                        &WarningEvent {
                            code: "system-audio-lost".into(),
                            message: "系统声音设备不可用或已断开，录制将继续，但不会包含系统声音".into(),
                        },
                    );
                });
                let handle = spawn_system_capture(
                    req.system_device_id.clone(),
                    queue.clone(),
                    stop.clone(),
                    None,
                    Some(on_error),
                );
                audio_threads.push(handle);
                queue
            } else {
                AudioQueue::new()
            };
            sources.push(system_queue);

            if req.microphone {
                let queue = AudioQueue::new();
                let warn_app = app.clone();
                let on_error: ErrorCallback = Arc::new(move |message| {
                    tracing::warn!("microphone capture error: {message}");
                    emit_warning(
                        &warn_app,
                        &WarningEvent {
                            code: "mic-lost".into(),
                            message: "麦克风不可用或已断开，录制将继续，但不会包含麦克风声音".into(),
                        },
                    );
                });
                let handle = spawn_microphone_capture(
                    req.mic_device_id.clone(),
                    queue.clone(),
                    stop.clone(),
                    None,
                    Some(on_error),
                );
                audio_threads.push(handle);
                sources.push(queue);
            }
        }

        // --- Optional standalone audio export (streams PCM into a temp WAV) --------
        let mut audio_recorder: Option<Arc<Mutex<Option<AudioRecorder>>>> = None;
        let mut audio_final_path: Option<PathBuf> = None;
        if req.save_audio_file && audio_enabled {
            let wav_temp = audio_temp_wav_path(&final_path);
            match AudioRecorder::create(&wav_temp) {
                Ok(recorder) => {
                    audio_recorder = Some(Arc::new(Mutex::new(Some(recorder))));
                    audio_final_path = Some(unique_audio_path(&final_path, audio_extension(&audio_file_format)));
                }
                Err(error) => {
                    let message = format!("无法创建额外音频文件：{error}");
                    tracing::warn!("{message}");
                    emit_warning(app, &WarningEvent { code: "audio-export-failed".into(), message });
                }
            }
        } else if req.save_audio_file && !audio_enabled {
            let message = "未开启系统声音或麦克风，已跳过额外音频文件导出".to_string();
            tracing::warn!("{message}");
            emit_warning(app, &WarningEvent { code: "audio-export-skipped".into(), message });
        }

        // --- Frame ticker + audio mixer (shared pause-aware clock) ------------------
        let mut worker_threads: Vec<JoinHandle<()>> = Vec::new();
        worker_threads.push(spawn_video_ticker(
            store.clone(),
            encoder.clone(),
            pause.clone(),
            stop.clone(),
            fatal.clone(),
            if variable_fps { crate::config::VARIABLE_FPS } else { fps },
        ));
        if audio_enabled {
            let level_app = app.clone();
            let on_levels: Arc<dyn Fn(f32, f32) + Send + Sync> = Arc::new(move |system: f32, microphone: f32| {
                crate::core::event_manager::emit_audio_level(
                    &level_app,
                    &AudioLevelEvent { source: "system".into(), level: system },
                );
                crate::core::event_manager::emit_audio_level(
                    &level_app,
                    &AudioLevelEvent { source: "microphone".into(), level: microphone },
                );
            });
            worker_threads.push(spawn_audio_mixer(
                sources,
                encoder.clone(),
                audio_recorder.clone(),
                pause.clone(),
                stop.clone(),
                fatal.clone(),
                Some(on_levels),
            ));
        }

        // --- Supervisor (duration ticks + fatal pipeline conditions) ----------------
        let supervisor = spawn_supervisor(
            Arc::clone(self),
            app.clone(),
            stop.clone(),
            pause.clone(),
            fatal.clone(),
        );

        Ok(ActiveSession {
            record_id,
            mode: req.mode,
            final_path,
            temp_path,
            format: output_format,
            width: out_w,
            height: out_h,
            fps: if variable_fps { crate::config::VARIABLE_FPS } else { fps },
            audio_enabled,
            audio_recorder,
            audio_final_path,
            audio_format: audio_file_format,
            started_at,
            backend,
            store,
            encoder,
            pause,
            stop,
            worker_threads,
            audio_threads,
            supervisor: Some(supervisor),
            topmost_hwnd: None,
            topmost_watcher: None,
        })
    }

    /// Pause the active recording. Only allowed while Recording.
    pub fn pause(self: &Arc<Self>, app: &AppHandle) -> AppResult<RecordingStateView> {
        let view = {
            let mut inner = self.inner.lock();
            if !inner.state.can_pause() {
                return Err(AppError::msg("当前没有正在进行的录制"));
            }
            let Some(active) = inner.active.as_ref() else {
                return Err(AppError::msg("当前没有正在进行的录制"));
            };
            active.pause.pause();
            active.store.set_paused(true);
            inner.state = RecordingState::Paused;
            inner.view()
        };
        emit_state(app, &view);
        emit_paused(app, &view);
        Ok(view)
    }

    /// Resume a paused recording. Only allowed while Paused.
    pub fn resume(self: &Arc<Self>, app: &AppHandle) -> AppResult<RecordingStateView> {
        let view = {
            let mut inner = self.inner.lock();
            if !inner.state.can_resume() {
                return Err(AppError::msg("当前录制未处于暂停状态"));
            }
            let Some(active) = inner.active.as_ref() else {
                return Err(AppError::msg("当前录制未处于暂停状态"));
            };
            active.pause.resume();
            active.store.set_paused(false);
            inner.state = RecordingState::Recording;
            inner.view()
        };
        emit_state(app, &view);
        emit_resumed(app, &view);
        Ok(view)
    }

    /// Stop the active recording, finalize the file and return the completed view.
    pub fn stop(self: &Arc<Self>, app: &AppHandle) -> AppResult<RecordingStateView> {
        let (active, view) = {
            let mut inner = self.inner.lock();
            if !inner.state.can_stop() {
                return Err(AppError::msg("当前没有可以停止的录制"));
            }
            inner.state = RecordingState::Stopping;
            let active = inner.active.take();
            (active, inner.view())
        };
        emit_state(app, &view);
        let Some(active) = active else {
            return Err(AppError::msg("当前没有可以停止的录制"));
        };
        Ok(self.finish_active(app, active, None))
    }

    /// Called on a background thread when a pipeline thread reported a fatal
    /// condition (window closed / encoder failure). Finalizes and saves what
    /// has been recorded so far.
    pub fn handle_fatal(self: &Arc<Self>, app: &AppHandle, info: FatalInfo) {
        let (active, view) = {
            let mut inner = self.inner.lock();
            if !inner.state.is_active_recording() {
                return;
            }
            inner.state = RecordingState::Stopping;
            let active = inner.active.take();
            (active, inner.view())
        };
        emit_state(app, &view);
        emit_warning(app, &WarningEvent { code: info.code.clone(), message: info.message.clone() });
        if let Some(active) = active {
            self.finish_active(app, active, Some(info));
        }
    }

    fn finish_active(
        self: &Arc<Self>,
        app: &AppHandle,
        mut active: ActiveSession,
        fatal: Option<FatalInfo>,
    ) -> RecordingStateView {
        active.stop.store(true, Ordering::Release);
        active.store.set_paused(false);
        crate::core::highlight::clear_highlight();
        if let Some(handle) = active.supervisor.take() {
            let _ = handle.join();
        }
        for handle in active.worker_threads.drain(..) {
            let _ = handle.join();
        }
        for handle in active.audio_threads.drain(..) {
            let _ = handle.join();
        }
        let _ = active.backend.stop();
        if let Some(handle) = active.topmost_watcher.take() {
            let _ = handle.join();
        }
        if let Some(hwnd) = active.topmost_hwnd.take() {
            crate::platform::set_window_topmost(hwnd, false);
        }

        let result = finalize_active(app, &mut active);
        let view = match result {
            Ok(record) => {
                let view = {
                    let mut inner = self.inner.lock();
                    inner.state = RecordingState::Completed;
                    inner.duration = record.duration as u64;
                    inner.output_path = Some(record.file_path.clone());
                    inner.recording_id = Some(record.id.clone());
                    inner.error = None;
                    inner.view()
                };
                if let Some(state) = app.try_state::<AppState>() {
                    *state.last_completion.lock() = Some(record.clone());
                }
                emit_stopped(
                    app,
                    &StoppedEvent {
                        reason: fatal.as_ref().map(|info| info.code.clone()).unwrap_or_else(|| "user".into()),
                        message: fatal.as_ref().map(|info| info.message.clone()),
                    },
                );
                emit_completed(app, &record);
                emit_state(app, &view);
                view
            }
            Err(error) => {
                let message = error.to_string();
                tracing::error!("failed to finalize recording: {message}");
                let view = {
                    let mut inner = self.inner.lock();
                    inner.state = RecordingState::Failed;
                    inner.error = Some(message.clone());
                    inner.view()
                };
                emit_error(app, &ErrorEvent { code: "finalize-failed".into(), message: message.clone() });
                emit_state(app, &view);
                view
            }
        };
        windowing::on_recording_ended(app);
        view
    }
}

impl Default for RecordingManager {
    fn default() -> Self {
        Self::new()
    }
}

fn drop_encoder(encoder: Arc<Mutex<Option<MediaEncoder>>>) {
    let taken = encoder.lock().take();
    if let Some(encoder) = taken {
        // Dropping without finish signals EOS; the temp file is removed by the caller.
        let _ = encoder.finish();
    }
}

/// Spawn the supervisor thread: emits duration ticks every ~150 ms and watches
/// for fatal pipeline flags, handing them off to a background finalize thread.
fn spawn_supervisor(
    manager: Arc<RecordingManager>,
    app: AppHandle,
    stop: Arc<AtomicBool>,
    pause: Arc<PauseTracker>,
    fatal: Arc<FatalFlags>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("aurorec-supervisor".into())
        .spawn(move || loop {
            thread::sleep(Duration::from_millis(150));
            if stop.load(Ordering::Acquire) {
                break;
            }
            if let Some(info) = fatal.take() {
                let app_for_thread = app.clone();
                let manager_for_thread = Arc::clone(&manager);
                let _ = thread::Builder::new()
                    .name("aurorec-finalize".into())
                    .spawn(move || manager_for_thread.handle_fatal(&app_for_thread, info));
                break;
            }
            let duration = pause.effective_secs();
            let paused = pause.is_paused();
            let state = {
                let mut inner = manager.inner.lock();
                if inner.state.is_active_recording() {
                    inner.duration = duration;
                }
                inner.state
            };
            if !state.is_active_recording() {
                break;
            }
            emit_tick(
                &app,
                &RecordingTick { state: state.as_str().to_string(), duration, paused },
            );
        })
        .unwrap_or_else(|_| thread::spawn(|| {}))
}

/// GIF files are large; cap their dimensions so animation encoding stays fast.
fn cap_gif_dimensions(width: u32, height: u32) -> (u32, u32) {
    const MAX_W: u32 = 960;
    const MAX_H: u32 = 720;
    if width <= MAX_W && height <= MAX_H {
        return (width.max(2), height.max(2));
    }
    let scale = (MAX_W as f64 / width.max(1) as f64).min(MAX_H as f64 / height.max(1) as f64);
    let w = ((width as f64 * scale).round() as u32).max(2);
    let h = ((height as f64 * scale).round() as u32).max(2);
    (w & !1, h & !1)
}

fn finalize_audio_export(app: &AppHandle, active: &mut ActiveSession) -> Option<String> {
    let recorder = active.audio_recorder.take()?.lock().take()?;
    let final_audio = active.audio_final_path.clone()?;
    let wav_path = match recorder.finish() {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!("failed to finalize standalone audio: {error}");
            return None;
        }
    };
    let result: AppResult<PathBuf> = if active.audio_format == "wav" {
        let _ = std::fs::remove_file(&final_audio);
        std::fs::rename(&wav_path, &final_audio)
            .map(|_| final_audio.clone())
            .map_err(AppError::from)
    } else {
        let ext = audio_extension(&active.audio_format);
        let temp_audio = final_audio.with_extension(format!("part.{ext}"));
        let converted = transcode_wav_to_format(&wav_path, &temp_audio, &active.audio_format);
        let _ = std::fs::remove_file(&wav_path);
        match converted {
            Ok(()) => {
                let _ = std::fs::remove_file(&final_audio);
                std::fs::rename(&temp_audio, &final_audio)
                    .map(|_| final_audio.clone())
                    .map_err(|error| {
                        let _ = std::fs::remove_file(&temp_audio);
                        AppError::msg(format!("保存音频文件失败：{error}"))
                    })
            }
            Err(error) => {
                let _ = std::fs::remove_file(&temp_audio);
                Err(error)
            }
        }
    };
    match result {
        Ok(path) => Some(path.to_string_lossy().into_owned()),
        Err(error) => {
            let message = format!("额外音频文件保存失败：{error}");
            tracing::warn!("{message}");
            emit_warning(app, &WarningEvent { code: "audio-export-failed".into(), message });
            None
        }
    }
}

/// Flush the encoder, move the temp file to its final name, create a thumbnail
/// and persist the record in SQLite.
fn finalize_active(app: &AppHandle, active: &mut ActiveSession) -> AppResult<RecordingRecord> {
    let duration = active.pause.effective_secs();
    let encoder = active.encoder.lock().take();
    if let Some(encoder) = encoder {
        if let Err(error) = encoder.finish() {
            return Err(AppError::encoder(format!(
                "{error}（临时文件已保留，可尝试恢复：{}）",
                active.temp_path.display()
            )));
        }
    }

    if !active.temp_path.exists() {
        return Err(AppError::encoder("录制文件未生成，可能是编码器初始化失败"));
    }
    if let Err(error) = std::fs::rename(&active.temp_path, &active.final_path) {
        return Err(AppError::msg(format!(
            "保存录制文件失败：{error}（临时文件位于 {}）",
            active.temp_path.display()
        )));
    }
    let file_size = std::fs::metadata(&active.final_path).map(|m| m.len()).unwrap_or(0);

    let state = app.state::<AppState>();
    let mut thumbnail_path: Option<String> = None;
    if let Some(thumb) = active.store.take_thumbnail() {
        match save_thumbnail_rgb(&state.thumbnail_dir, &active.record_id, thumb.width, thumb.height, &thumb.rgb) {
            Ok(path) => thumbnail_path = Some(path.to_string_lossy().into_owned()),
            Err(error) => tracing::warn!("failed to save thumbnail: {error}"),
        }
    }

    let audio_file_path = finalize_audio_export(app, active);
    let filename = active
        .final_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("recording.{}", active.format));
    let record = RecordingRecord {
        id: active.record_id.clone(),
        filename,
        file_path: active.final_path.to_string_lossy().into_owned(),
        thumbnail_path,
        duration: duration.min(u32::MAX as u64) as u32,
        file_size,
        width: active.width,
        height: active.height,
        frame_rate: active.fps,
        format: active.format.clone(),
        audio_enabled: active.audio_enabled && active.format != "gif",
        audio_file_path,
        created_at: active.started_at.to_rfc3339(),
    };

    if let Err(error) = state.db.insert_recording(&record) {
        tracing::warn!("failed to insert recording record: {error}");
    }
    tracing::info!(
        "recording saved: {} ({} bytes, {}s, {}x{}@{}fps, mode {}, format {})",
        active.final_path.display(),
        record.file_size,
        record.duration,
        record.width,
        record.height,
        record.frame_rate,
        active.mode.label(),
        active.format
    );
    let _ = app;
    Ok(record)
}

/// Remove a recording's files from disk (helper used by library commands).
pub fn remove_recording_files(record: &RecordingRecord) {
    let file_path = Path::new(&record.file_path);
    if file_path.exists() {
        if let Err(error) = std::fs::remove_file(file_path) {
            tracing::warn!("failed to remove recording file {}: {error}", file_path.display());
        }
    }
    if let Some(thumb) = &record.thumbnail_path {
        let thumb_path = Path::new(thumb);
        if thumb_path.exists() {
            let _ = std::fs::remove_file(thumb_path);
        }
    }
    if let Some(audio) = &record.audio_file_path {
        let audio_path = Path::new(audio);
        if audio_path.exists() {
            let _ = std::fs::remove_file(audio_path);
        }
    }
}

/// Convenience used by tests and callers that only hold a `Database`.
pub fn load_recordings(db: &Database) -> AppResult<Vec<RecordingRecord>> {
    db.list_recordings()
}
