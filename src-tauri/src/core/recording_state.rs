use serde::{Deserialize, Serialize};

/// Unified recording state machine:
/// Idle -> Preparing -> Recording <-> Paused -> Stopping -> Completed / Failed
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum RecordingState {
    #[default]
    Idle,
    Preparing,
    Recording,
    Paused,
    Stopping,
    Completed,
    Failed,
}

impl RecordingState {
    pub fn as_str(&self) -> &'static str {
        match self {
            RecordingState::Idle => "idle",
            RecordingState::Preparing => "preparing",
            RecordingState::Recording => "recording",
            RecordingState::Paused => "paused",
            RecordingState::Stopping => "stopping",
            RecordingState::Completed => "completed",
            RecordingState::Failed => "failed",
        }
    }

    pub fn can_start(&self) -> bool {
        matches!(self, RecordingState::Idle | RecordingState::Completed | RecordingState::Failed)
    }

    pub fn can_pause(&self) -> bool {
        matches!(self, RecordingState::Recording)
    }

    pub fn can_resume(&self) -> bool {
        matches!(self, RecordingState::Paused)
    }

    pub fn can_stop(&self) -> bool {
        matches!(self, RecordingState::Recording | RecordingState::Paused)
    }

    /// A pipeline is alive (capture/encode resources held) while preparing too.
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            RecordingState::Preparing | RecordingState::Recording | RecordingState::Paused | RecordingState::Stopping
        )
    }

    pub fn is_active_recording(&self) -> bool {
        matches!(self, RecordingState::Recording | RecordingState::Paused)
    }
}

impl std::fmt::Display for RecordingState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Lightweight state snapshot sent to the frontend.
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStateView {
    pub state: RecordingState,
    /// Elapsed recording time in seconds (paused intervals excluded).
    pub duration: u64,
    pub output_path: Option<String>,
    pub error: Option<String>,
    pub recording_id: Option<String>,
}

impl RecordingStateView {
    pub fn idle() -> Self {
        Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_transition_guards() {
        assert!(RecordingState::Idle.can_start());
        assert!(RecordingState::Completed.can_start());
        assert!(RecordingState::Failed.can_start());
        assert!(!RecordingState::Preparing.can_start());
        assert!(!RecordingState::Recording.can_start());
        assert!(!RecordingState::Stopping.can_start());

        assert!(RecordingState::Recording.can_pause());
        assert!(!RecordingState::Paused.can_pause());
        assert!(RecordingState::Paused.can_resume());
        assert!(!RecordingState::Recording.can_resume());

        assert!(RecordingState::Recording.can_stop());
        assert!(RecordingState::Paused.can_stop());
        assert!(!RecordingState::Idle.can_stop());
        assert!(!RecordingState::Completed.can_stop());

        assert!(RecordingState::Stopping.is_busy());
        assert!(!RecordingState::Idle.is_busy());
        assert!(!RecordingState::Completed.is_busy());
    }

    #[test]
    fn state_serializes_lowercase() {
        let view = RecordingStateView { state: RecordingState::Paused, duration: 12, ..Default::default() };
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["state"], "paused");
        assert_eq!(json["duration"], 12);
    }
}
