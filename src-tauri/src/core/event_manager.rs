//! Event names and emitters shared between backend modules and the frontend.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::config::{RegionRect, Settings};
use crate::core::recording_state::RecordingStateView;
use crate::shortcuts::ShortcutStatus;
use crate::storage::RecordingRecord;

pub const EVENT_STATE_CHANGED: &str = "recording://state-changed";
pub const EVENT_STARTED: &str = "recording://started";
pub const EVENT_PAUSED: &str = "recording://paused";
pub const EVENT_RESUMED: &str = "recording://resumed";
pub const EVENT_STOPPED: &str = "recording://stopped";
pub const EVENT_COMPLETED: &str = "recording://completed";
pub const EVENT_ERROR: &str = "recording://error";
pub const EVENT_TICK: &str = "recording://tick";
pub const EVENT_WARNING: &str = "recording://warning";

pub const EVENT_AUDIO_LEVEL: &str = "audio://level-changed";
pub const EVENT_SOURCES_CHANGED: &str = "capture://sources-changed";
pub const EVENT_REGION_CHANGED: &str = "region://changed";

pub const EVENT_EXIT_REQUESTED: &str = "app://exit-requested";
pub const EVENT_SETTINGS_CHANGED: &str = "settings://changed";
pub const EVENT_SHORTCUT_STATUS: &str = "shortcut://status";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevelEvent {
    /// "microphone" or "system"
    pub source: String,
    pub level: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordingTick {
    pub state: String,
    pub duration: u64,
    pub paused: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WarningEvent {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorEvent {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoppedEvent {
    pub reason: String,
    pub message: Option<String>,
}

pub fn emit<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    if let Err(error) = app.emit(event, payload) {
        tracing::debug!("failed to emit {event}: {error}");
    }
}

pub fn emit_state(app: &AppHandle, view: &RecordingStateView) {
    emit(app, EVENT_STATE_CHANGED, view.clone());
    crate::tray::sync_tray(app, view.state);
}

pub fn emit_started(app: &AppHandle, view: &RecordingStateView) {
    emit(app, EVENT_STARTED, view.clone());
}

pub fn emit_paused(app: &AppHandle, view: &RecordingStateView) {
    emit(app, EVENT_PAUSED, view.clone());
}

pub fn emit_resumed(app: &AppHandle, view: &RecordingStateView) {
    emit(app, EVENT_RESUMED, view.clone());
}

pub fn emit_stopped(app: &AppHandle, stopped: &StoppedEvent) {
    emit(app, EVENT_STOPPED, stopped.clone());
}

pub fn emit_completed(app: &AppHandle, record: &RecordingRecord) {
    emit(app, EVENT_COMPLETED, record.clone());
}

pub fn emit_error(app: &AppHandle, error: &ErrorEvent) {
    emit(app, EVENT_ERROR, error.clone());
}

pub fn emit_tick(app: &AppHandle, tick: &RecordingTick) {
    emit(app, EVENT_TICK, tick.clone());
}

pub fn emit_warning(app: &AppHandle, warning: &WarningEvent) {
    emit(app, EVENT_WARNING, warning.clone());
}

pub fn emit_audio_level(app: &AppHandle, event: &AudioLevelEvent) {
    emit(app, EVENT_AUDIO_LEVEL, event.clone());
}

pub fn emit_sources_changed(app: &AppHandle) {
    emit(app, EVENT_SOURCES_CHANGED, ());
}

pub fn emit_region_changed(app: &AppHandle, region: Option<RegionRect>) {
    emit(app, EVENT_REGION_CHANGED, region);
}

pub fn emit_exit_requested(app: &AppHandle) {
    emit(app, EVENT_EXIT_REQUESTED, ());
}

pub fn emit_settings_changed(app: &AppHandle, settings: &Settings) {
    emit(app, EVENT_SETTINGS_CHANGED, settings.clone());
}

pub fn emit_shortcut_status(app: &AppHandle, statuses: &[ShortcutStatus]) {
    emit(app, EVENT_SHORTCUT_STATUS, statuses.to_vec());
}
