use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::config::ShortcutSettings;
use crate::core::event_manager::{emit_shortcut_status, EVENT_SHORTCUT_STATUS};
use crate::state::AppState;

pub const ACTION_TOGGLE_RECORDING: &str = "toggleRecording";
pub const ACTION_TOGGLE_PAUSE: &str = "togglePause";
pub const ACTION_SHOW_WINDOW: &str = "showWindow";
pub const ACTION_SCREENSHOT_REGION: &str = "screenshotRegion";
pub const ACTION_SCREENSHOT_FULL: &str = "screenshotFullscreen";
pub const ACTION_SCREENSHOT_LONG: &str = "screenshotLong";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    pub action: String,
    pub label: String,
    pub accelerator: String,
    pub registered: bool,
    pub message: Option<String>,
}

#[derive(Default)]
pub struct ShortcutRuntime {
    pub registered: Vec<ShortcutStatus>,
}

impl ShortcutRuntime {
    pub fn new() -> Self {
        Self::default()
    }
}

fn push_modifier(modifiers: &mut Vec<&'static str>, modifier: &'static str) {
    if !modifiers.contains(&modifier) {
        modifiers.push(modifier);
    }
}

fn normalize_key_token(token: &str) -> String {
    let upper = token.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix("KEY") {
        if rest.len() == 1 {
            return rest.to_string();
        }
    }
    if let Some(rest) = upper.strip_prefix("DIGIT") {
        if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()) {
            return rest.to_string();
        }
    }
    match upper.as_str() {
        "ARROWUP" => "UP".into(),
        "ARROWDOWN" => "DOWN".into(),
        "ARROWLEFT" => "LEFT".into(),
        "ARROWRIGHT" => "RIGHT".into(),
        "ESCAPE" => "ESC".into(),
        "RETURN" => "ENTER".into(),
        other => other.to_string(),
    }
}

/// Normalize an accelerator string ("control + shift + keyr" -> "CTRL+SHIFT+R")
/// so duplicates can be detected reliably.
pub fn normalize_shortcut(accelerator: &str) -> String {
    let mut modifiers: Vec<&'static str> = Vec::new();
    let mut key: Option<String> = None;
    for token in accelerator.split('+') {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed.to_ascii_uppercase().as_str() {
            "CTRL" | "CONTROL" => push_modifier(&mut modifiers, "CTRL"),
            "ALT" | "OPTION" => push_modifier(&mut modifiers, "ALT"),
            "SHIFT" => push_modifier(&mut modifiers, "SHIFT"),
            "SUPER" | "WIN" | "CMD" | "COMMAND" => push_modifier(&mut modifiers, "SUPER"),
            "CMDORCTRL" | "COMMANDORCONTROL" | "COMMANDORCTRL" | "CONTROLORCOMMAND" => {
                push_modifier(&mut modifiers, "CTRL")
            }
            other => key = Some(normalize_key_token(other)),
        }
    }
    let mut out = Vec::new();
    for canonical in ["CTRL", "ALT", "SHIFT", "SUPER"] {
        if modifiers.contains(&canonical) {
            out.push(canonical);
        }
    }
    let mut out = out.join("+");
    if let Some(key) = key {
        if !out.is_empty() {
            out.push('+');
        }
        out.push_str(&key);
    }
    out
}

/// Unregister all global shortcuts and register the configured set.
/// Conflicts are never silently overwritten: the failing shortcut is reported
/// with `registered = false` and a human readable message.
pub fn apply_shortcuts(app: &AppHandle, shortcuts: &ShortcutSettings) -> Vec<ShortcutStatus> {
    let global = app.global_shortcut();
    let _ = global.unregister_all();

    let entries = [
        (ACTION_TOGGLE_RECORDING, "开始 / 停止录制", shortcuts.toggle_recording.as_str()),
        (ACTION_TOGGLE_PAUSE, "暂停 / 恢复录制", shortcuts.toggle_pause.as_str()),
        (ACTION_SHOW_WINDOW, "显示主窗口", shortcuts.show_window.as_str()),
        (ACTION_SCREENSHOT_REGION, "区域截图", shortcuts.screenshot_region.as_str()),
        (ACTION_SCREENSHOT_FULL, "全屏截图", shortcuts.screenshot_fullscreen.as_str()),
        (ACTION_SCREENSHOT_LONG, "滚动长截图", shortcuts.screenshot_long.as_str()),
    ];

    let mut statuses: Vec<ShortcutStatus> = Vec::new();
    let mut seen: HashMap<String, String> = HashMap::new();

    for (action, label, accelerator) in entries {
        let accel = accelerator.trim().to_string();
        if accel.is_empty() {
            statuses.push(ShortcutStatus {
                action: action.to_string(),
                label: label.to_string(),
                accelerator: accel,
                registered: false,
                message: Some("快捷键不能为空".into()),
            });
            continue;
        }
        let normalized = normalize_shortcut(&accel);
        if let Some(other_label) = seen.get(&normalized) {
            statuses.push(ShortcutStatus {
                action: action.to_string(),
                label: label.to_string(),
                accelerator: accel,
                registered: false,
                message: Some(format!("与“{other_label}”的快捷键重复，请更换组合键")),
            });
            continue;
        }

        let action_name = action.to_string();
        let registration = global.on_shortcut(accel.as_str(), move |app, _shortcut, event| {
            if !matches!(event.state, ShortcutState::Pressed) {
                return;
            }
            let action_name = action_name.clone();
            let app = app.clone();
            let _ = std::thread::Builder::new().name("aurorec-hotkey".into()).spawn(move || match action_name.as_str() {
                ACTION_TOGGLE_RECORDING => crate::actions::toggle_recording(&app),
                ACTION_TOGGLE_PAUSE => crate::actions::toggle_pause(&app),
                ACTION_SHOW_WINDOW => crate::core::windowing::show_main_window(&app),
                ACTION_SCREENSHOT_REGION => crate::screenshot::trigger_smart_screenshot(&app),
                ACTION_SCREENSHOT_FULL => crate::screenshot::trigger_smart_screenshot(&app),
                ACTION_SCREENSHOT_LONG => crate::screenshot::trigger_long_screenshot(&app),
                _ => {}
            });
        });

        match registration {
            Ok(()) => {
                seen.insert(normalized, label.to_string());
                statuses.push(ShortcutStatus {
                    action: action.to_string(),
                    label: label.to_string(),
                    accelerator: accel,
                    registered: true,
                    message: None,
                });
            }
            Err(error) => {
                let message = if error.to_string().to_ascii_lowercase().contains("parse")
                    || error.to_string().to_ascii_lowercase().contains("format")
                {
                    "快捷键格式无效，请重新录入".to_string()
                } else {
                    "注册失败，可能已被其他软件占用，请更换组合键".to_string()
                };
                statuses.push(ShortcutStatus {
                    action: action.to_string(),
                    label: label.to_string(),
                    accelerator: accel,
                    registered: false,
                    message: Some(message),
                });
            }
        }
    }

    if let Some(state) = app.try_state::<AppState>() {
        state.shortcuts.lock().registered = statuses.clone();
    }
    emit_shortcut_status(app, &statuses);
    statuses
}

/// Re-exported for callers that only want the current status list.
pub fn current_status(app: &AppHandle) -> Vec<ShortcutStatus> {
    match app.try_state::<AppState>() {
        Some(state) => state.shortcuts.lock().registered.clone(),
        None => Vec::new(),
    }
}

/// While the settings page records a new shortcut combination, AuroRec's own
/// global hotkeys are temporarily released so they cannot swallow the keys.
/// Leaving capture mode always restores the currently saved shortcuts.
pub fn set_capture_mode(app: &AppHandle, active: bool) {
    if active {
        let _ = app.global_shortcut().unregister_all();
        return;
    }
    let shortcuts = app
        .try_state::<AppState>()
        .map(|state| state.settings.read().shortcuts.clone())
        .unwrap_or_default();
    apply_shortcuts(app, &shortcuts);
}

#[allow(dead_code)]
fn _emit_constant_guard() -> &'static str {
    EVENT_SHORTCUT_STATUS
}

#[allow(dead_code)]
fn _arc_guard(value: Arc<u8>) -> Arc<u8> {
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_detects_equivalent_accelerators() {
        assert_eq!(normalize_shortcut("Ctrl+Shift+R"), "CTRL+SHIFT+R");
        assert_eq!(normalize_shortcut("control + shift + keyr"), "CTRL+SHIFT+R");
        assert_eq!(normalize_shortcut("Shift+Control+R"), "CTRL+SHIFT+R");
        assert_eq!(normalize_shortcut("Alt+F5"), "ALT+F5");
        assert_eq!(normalize_shortcut("Ctrl+Shift+P"), "CTRL+SHIFT+P");
        assert_ne!(normalize_shortcut("Ctrl+Shift+R"), normalize_shortcut("Ctrl+Shift+P"));
    }
}
