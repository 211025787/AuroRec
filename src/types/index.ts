export type RecordingMode = "fullscreen" | "window" | "region";
export type ResolutionPreset = "auto" | "720p" | "1080p" | "1440p" | "2160p";
export type QualityPreset = "smooth" | "standard" | "high";
export type ThemeSetting = "light" | "dark" | "system";
export type RecordingState =
  | "idle"
  | "preparing"
  | "recording"
  | "paused"
  | "stopping"
  | "completed"
  | "failed";

export interface RegionRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface RecordingPrefs {
  mode: RecordingMode;
  monitorId: string | null;
  windowId: number | null;
  windowTitle: string | null;
  region: RegionRect | null;
  fps: number;
  resolution: ResolutionPreset;
  quality: QualityPreset;
  systemAudio: boolean;
  microphone: boolean;
  systemDeviceId: string | null;
  micDeviceId: string | null;
  showCursor: boolean;
  clickEffect: boolean;
  mouseTrail: boolean;
}

export interface ShortcutSettings {
  toggleRecording: string;
  togglePause: string;
  showWindow: string;
}

export interface Settings {
  outputDir: string;
  recording: RecordingPrefs;
  shortcuts: ShortcutSettings;
  theme: ThemeSetting;
  minimizeOnRecord: boolean;
  closeToTray: boolean;
}

export interface ShortcutStatus {
  action: string;
  label: string;
  accelerator: string;
  registered: boolean;
  message: string | null;
}

export interface SaveSettingsResult {
  settings: Settings;
  shortcuts: ShortcutStatus[];
}

export interface StartRecordingRequest extends RecordingPrefs {}

export interface RecordingStateView {
  state: RecordingState;
  duration: number;
  outputPath: string | null;
  error: string | null;
  recordingId: string | null;
}

export interface RecordingTick {
  state: string;
  duration: number;
  paused: boolean;
}

export interface MonitorInfo {
  id: string;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
  isPrimary: boolean;
}

export interface WindowInfo {
  id: number;
  title: string;
  processName: string;
  appName: string;
  width: number;
  height: number;
  minimized: boolean;
  icon: string | null;
}

export interface CaptureSources {
  monitors: MonitorInfo[];
  windows: WindowInfo[];
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface AudioDevices {
  outputDevices: AudioDeviceInfo[];
  inputDevices: AudioDeviceInfo[];
}

export interface RecordingRecord {
  id: string;
  filename: string;
  filePath: string;
  thumbnailPath: string | null;
  duration: number;
  fileSize: number;
  width: number;
  height: number;
  frameRate: number;
  format: string;
  audioEnabled: boolean;
  createdAt: string;
}

export interface AudioLevelEvent {
  source: "microphone" | "system";
  level: number;
}

export interface WarningEvent {
  code: string;
  message: string;
}

export interface ErrorEvent {
  code: string;
  message: string;
}

export interface PermissionStatus {
  screenCapture: boolean;
  microphone: boolean;
  notes: string[];
}

export interface RegionContext {
  monitorId: string;
  x: number;
  y: number;
  monitorWidth: number;
  monitorHeight: number;
  scaleFactor: number;
}

export interface RegionSelectionRequest {
  monitorId: string | null;
  x: number;
  y: number;
  width: number;
  height: number;
}
