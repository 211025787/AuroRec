use tauri::menu::{MenuBuilder, MenuEvent, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::core::recording_state::RecordingState;
use crate::state::AppState;

pub const TRAY_ID: &str = "aurorec-tray";

pub struct TrayHandles {
    pub toggle_record: MenuItem<Wry>,
    pub toggle_pause: MenuItem<Wry>,
    pub stop: MenuItem<Wry>,
}

/// Create the system tray icon and its menu.
pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开 AuroRec", true, None::<&str>)?;
    let toggle_record = MenuItem::with_id(app, "toggle_record", "开始录制", true, None::<&str>)?;
    let toggle_pause = MenuItem::with_id(app, "toggle_pause", "暂停录制", false, None::<&str>)?;
    let stop = MenuItem::with_id(app, "stop", "停止录制", false, None::<&str>)?;
    let open_folder = MenuItem::with_id(app, "open_folder", "打开录制目录", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出软件", true, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .item(&open)
        .item(&toggle_record)
        .item(&toggle_pause)
        .item(&stop)
        .item(&open_folder)
        .separator()
        .item(&quit)
        .build()?;

    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("AuroRec 曜录")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(on_menu_event)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                crate::core::windowing::show_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    let state = app.state::<AppState>();
    *state.tray.lock() = Some(TrayHandles { toggle_record, toggle_pause, stop });
    Ok(())
}

fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        "open" => crate::core::windowing::show_main_window(app),
        "toggle_record" => crate::actions::toggle_recording(app),
        "toggle_pause" => crate::actions::toggle_pause(app),
        "stop" => crate::actions::stop_recording(app),
        "open_folder" => crate::actions::open_output_dir(app),
        "quit" => crate::actions::request_exit(app),
        _ => {}
    }
}

/// Keep tray menu enabled states and tooltip in sync with the recording state.
pub fn sync_tray(app: &AppHandle, state: RecordingState) {
    let Some(app_state) = app.try_state::<AppState>() else { return };
    let guard = app_state.tray.lock();
    let Some(handles) = guard.as_ref() else { return };

    let active = matches!(state, RecordingState::Recording | RecordingState::Paused);
    let _ = handles.toggle_record.set_enabled(!state.is_busy());
    let _ = handles.stop.set_enabled(active);
    let _ = handles.toggle_pause.set_enabled(active);
    let _ = handles.toggle_pause.set_text(if matches!(state, RecordingState::Paused) { "恢复录制" } else { "暂停录制" });

    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let tooltip = match state {
            RecordingState::Preparing => "AuroRec · 正在准备录制",
            RecordingState::Recording => "AuroRec · 正在录制",
            RecordingState::Paused => "AuroRec · 录制已暂停",
            RecordingState::Stopping => "AuroRec · 正在保存录制",
            _ => "AuroRec 曜录",
        };
        let _ = tray.set_tooltip(Some(tooltip));
    }
}
