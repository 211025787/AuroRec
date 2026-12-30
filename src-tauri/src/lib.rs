mod actions;
mod audio;
mod capture;
mod commands;
mod config;
mod core;
mod error;
mod media;
mod platform;
mod screenshot;
mod shortcuts;
mod state;
mod storage;
mod tray;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::{Mutex, RwLock};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

use crate::audio::AudioMonitor;
use crate::commands::settings::{persist_settings, SETTINGS_KEY};
use crate::config::Settings;
use crate::core::recording_manager::RecordingManager;
use crate::error::{AppError, AppResult};
use crate::shortcuts::ShortcutRuntime;
use crate::state::AppState;
use crate::storage::{ensure_output_dir, Database};
use crate::tray::TrayHandles;

pub fn run() {
    tauri::Builder::default()
        .on_permission_request(|_webview, kind| match kind {
            tauri::webview::PermissionKind::Camera | tauri::webview::PermissionKind::Microphone => {
                tauri::webview::PermissionResponse::Allow
            }
            _ => tauri::webview::PermissionResponse::Default,
        })
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            crate::core::windowing::show_main_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::recording::start_recording,
            commands::recording::pause_recording,
            commands::recording::resume_recording,
            commands::recording::stop_recording,
            commands::recording::get_recording_state,
            commands::recording::get_last_completion,
            commands::recording::clear_last_completion,
            commands::capture::get_capture_sources,
            commands::capture::check_permissions,
            commands::capture::open_region_selector,
            commands::capture::get_region_context,
            commands::capture::set_pending_region,
            commands::capture::start_region_recording,
            commands::capture::cancel_region_selector,
            commands::capture::set_window_highlight,
            commands::audio::get_audio_devices,
            commands::audio::set_mic_monitor,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::pick_folder,
            commands::settings::get_shortcut_status,
            commands::settings::set_shortcut_capture,
            commands::library::get_recordings,
            commands::library::delete_recording,
            commands::library::delete_recordings,
            commands::library::rename_recording,
            commands::library::open_recording,
            commands::library::reveal_recording,
            commands::library::open_recording_audio,
            commands::library::reveal_recording_audio,
            commands::library::get_thumbnail,
            commands::window::window_minimize,
            commands::window::window_toggle_maximize,
            commands::window::window_is_maximized,
            commands::window::window_set_fullscreen,
            commands::window::window_is_fullscreen,
            commands::window::window_close,
            commands::window::confirm_exit,
            commands::update::get_app_version,
            commands::update::check_update,
            commands::update::download_update,
            commands::update::install_update,
            commands::update::open_update_page,
            commands::screenshot::take_screenshot,
            commands::screenshot::open_screenshot_region_selector,
            commands::screenshot::confirm_screenshot_region,
            commands::screenshot::open_long_region_selector,
            commands::screenshot::confirm_long_region,
            commands::screenshot::copy_screenshot_image,
            commands::screenshot::get_screenshot_picker_context,
            commands::screenshot::pick_screenshot,
            commands::screenshot::raise_picker_window,
            commands::screenshot::cancel_screenshot_picker,
            commands::screenshot::get_long_mask_context,
            commands::screenshot::get_long_preview_state,
            commands::screenshot::get_overlay_state,
            commands::screenshot::reveal_editor_window,
            commands::screenshot::close_editor_window_layout,
            commands::screenshot::get_immersive_state,
            commands::screenshot::mark_immersive_ready,
            commands::screenshot::mark_long_mask_ready,
            commands::screenshot::close_immersive_editor,
            commands::screenshot::open_screenshot_immersive,
            commands::screenshot::start_long_screenshot,
            commands::screenshot::start_long_from_editor,
            commands::screenshot::set_screenshot_viewer_screen,
            commands::camera::sync_camera_windows,
            commands::camera::close_camera_window,
            commands::camera::close_camera_windows,
            commands::camera::get_camera_preview_context,
            commands::watermark::get_watermark_context,
            commands::watermark::sync_watermark_overlay,
            commands::watermark::set_watermark_interactive,
            commands::watermark::update_watermark_rotation,
            commands::watermark::save_watermark_geometry,
            commands::annotation::get_annotation_context,
            commands::annotation::set_annotation_state,
            commands::annotation::annotation_command,
            commands::annotation::set_toolbar_expanded,
            commands::annotation::set_toolbar_content_width,
            commands::screenshot::long_screenshot_action,
            commands::screenshot::get_screenshots,
            commands::screenshot::get_screenshot_image,
            commands::screenshot::delete_screenshot,
            commands::screenshot::delete_screenshots,
            commands::screenshot::open_screenshot,
            commands::screenshot::reveal_screenshot,
            commands::screenshot::save_screenshot_edit,
            commands::screenshot::save_screenshot_copy,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            setup_app(&handle)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let label = window.label().to_string();
                if label == crate::core::windowing::MAIN_LABEL {
                    let app = window.app_handle().clone();
                    let state = app.state::<AppState>();
                    let close_to_tray = state.settings.read().close_to_tray;
                    let busy = state.manager.is_busy();
                    if close_to_tray || busy {
                        api.prevent_close();
                        crate::core::windowing::close_main_to_tray(&app);
                    } else {
                        state.allow_exit.store(true, std::sync::atomic::Ordering::SeqCst);
                        app.exit(0);
                    }
                } else {
                    // Auxiliary windows (toolbar / region overlay) are managed by
                    // the backend only; user attempts to close them are ignored.
                    api.prevent_close();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build AuroRec application")
        .run(|app, event| {
            if let RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    if let Some(state) = app.try_state::<AppState>() {
                        if !state.allow_exit.load(std::sync::atomic::Ordering::SeqCst) {
                            api.prevent_exit();
                        }
                    }
                }
            }
        });
}

fn setup_app(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| AppError::msg(format!("无法获取应用数据目录：{error}")))?;
    let thumbnail_dir = data_dir.join("thumbnails");
    let screenshots_dir = app
        .path()
        .picture_dir()
        .map(|dir| dir.join("AuroRec"))
        .unwrap_or_else(|_| data_dir.join("Screenshots"));
    std::fs::create_dir_all(&data_dir)?;
    std::fs::create_dir_all(&thumbnail_dir)?;
    std::fs::create_dir_all(screenshots_dir.join("Screenshots"))?;
    std::fs::create_dir_all(screenshots_dir.join("LongScreenshots"))?;
    init_logging(&data_dir.join("logs"))?;
    tracing::info!("AuroRec starting, data dir: {}", data_dir.display());

    let db = Arc::new(Database::open(&data_dir.join("aurorec.db"))?);
    let default_output_dir = app
        .path()
        .video_dir()
        .map(|dir| dir.join("AuroRec"))
        .unwrap_or_else(|_| data_dir.join("Recordings"));

    let stored_settings = db.get_setting(SETTINGS_KEY).ok().flatten();
    let loaded = stored_settings.is_some();
    let mut settings = match stored_settings.as_deref() {
        Some(raw) => serde_json::from_str::<Settings>(raw).unwrap_or_else(|error| {
            tracing::warn!("settings JSON invalid, falling back to defaults: {error}");
            Settings::default()
        }),
        None => Settings::default(),
    };
    settings.normalize();
    if settings.output_dir.trim().is_empty() {
        settings.output_dir = default_output_dir.to_string_lossy().into_owned();
    }
    if !loaded {
        let _ = ensure_output_dir(Path::new(&settings.output_dir));
    }

    app.manage(AppState {
        db: Arc::clone(&db),
        data_dir: data_dir.clone(),
        thumbnail_dir,
        screenshots_dir,
        settings: RwLock::new(settings.clone()),
        audio_monitor: AudioMonitor::new(),
        shortcuts: Mutex::new(ShortcutRuntime::new()),
        tray: Mutex::new(None::<TrayHandles>),
        allow_exit: AtomicBool::new(false),
        manager: Arc::new(RecordingManager::new()),
        region_selector: Mutex::new(None),
        screenshot_picker: Mutex::new(None),
        long_mask: Mutex::new(None),
        long_preview: Mutex::new(None),
        long_shot: Mutex::new(None),
        editor_window_restore: Mutex::new(None),
        immersive: Mutex::new(None),
        long_mask_ready: AtomicBool::new(false),
        restore_main_after_screenshot: AtomicBool::new(false),
        overlay_state: Mutex::new(None),
        last_completion: Mutex::new(None),
        camera_previews: Mutex::new(std::collections::HashMap::new()),
        watermark: Mutex::new(None),
        annotation_bounds: Mutex::new(None),
        annotation: Mutex::new(None),
    });

    if !loaded {
        let state = app.state::<AppState>();
        persist_settings(&state, &settings)?;
    }

    // Keep Windows startup registration in sync with the saved setting (also
    // fixes the path if the app was moved).
    if let Err(error) = crate::platform::set_auto_start(settings.auto_start) {
        tracing::warn!("failed to sync auto start setting: {error}");
    }
    // Create the main window ourselves so `--autostart` launches stay hidden
    // in the tray without ever flashing a window; normal launches show it.
    let launched_autostart = std::env::args().any(|arg| arg == "--autostart");
    if !launched_autostart {
        crate::core::windowing::create_main_window(app, true)?;
    }

    // Prepare auxiliary windows, tray and global shortcuts.
    startup_auxiliary(app, &settings);
    Ok(())
}

/// Non-critical startup steps: failures are logged instead of aborting launch.
fn startup_auxiliary(app: &AppHandle, settings: &Settings) {
    // Auxiliary WebView windows (toolbar, pickers, overlays, editor) are
    // created lazily on demand and destroyed after use so background idle
    // memory stays low.
    if let Err(error) = crate::tray::setup_tray(app) {
        tracing::error!("failed to setup system tray: {error}");
    }
    let statuses = crate::shortcuts::apply_shortcuts(app, &settings.shortcuts);
    for status in &statuses {
        if let Some(message) = &status.message {
            tracing::warn!("shortcut {} ({}): {}", status.label, status.accelerator, message);
        }
    }
    crate::storage::file_manager::cleanup_stale_temp_files(Path::new(settings.output_dir.trim()));
}

#[derive(Clone)]
struct LogWriter {
    file: Arc<Mutex<std::fs::File>>,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogWriter {
    type Writer = LogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl std::io::Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        let mut file = self.file.lock();
        let _ = file.write_all(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        let mut file = self.file.lock();
        let _ = file.flush();
        Ok(())
    }
}

fn init_logging(log_dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(log_dir)?;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(log_dir.join("aurorec.log"))?;
    let writer = LogWriter { file: Arc::new(Mutex::new(file)) };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .with_target(false)
        .try_init();
    Ok(())
}

/// Keep `PathBuf` import used on all platforms for future helpers.
#[allow(dead_code)]
fn default_recording_dir(home: &Path) -> PathBuf {
    home.join("AuroRec")
}
