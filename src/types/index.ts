export type RecordingMode = "fullscreen" | "window" | "region";
export type ResolutionPreset = "auto" | "720p" | "1080p" | "1440p" | "2160p";
export type QualityPreset = "smooth" | "standard" | "high";
export type OutputFormat = "mp4" | "mov" | "gif";
export type AudioFileFormat = "mp3" | "aac" | "wav" | "flac";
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
  outputFormat: OutputFormat;
  saveAudioFile: boolean;
  audioFileFormat: AudioFileFormat;
  systemAudio: boolean;
  microphone: boolean;
  systemDeviceId: string | null;
  micDeviceId: string | null;
  showCursor: boolean;
  clickEffect: boolean;
  mouseTrail: boolean;
  cameraEnabled: boolean;
  cameraDevices: string[];
  watermarkEnabled: boolean;
  watermarkType: "text" | "draw" | "image";
  watermarkDraw: string;
  watermarkImage: string;
  watermarkImageWidth: number;
  watermarkImageHeight: number;
  watermarkText: string;
  watermarkColor: string;
  watermarkOpacity: number;
  watermarkFont: string;
  watermarkFontSize: number;
  watermarkX: number;
  watermarkY: number;
  watermarkRotation: number;
}

export interface ShortcutSettings {
  toggleRecording: string;
  togglePause: string;
  showWindow: string;
  screenshotRegion: string;
  screenshotFullscreen: string;
  screenshotLong: string;
}

export interface Settings {
  outputDir: string;
  recording: RecordingPrefs;
  shortcuts: ShortcutSettings;
  theme: ThemeSetting;
  minimizeOnRecord: boolean;
  closeToTray: boolean;
  autoStart: boolean;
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
  audioFilePath?: string | null;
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
  purpose: "recording" | "screenshot" | "longregion";
}

export interface RegionSelectionRequest {
  monitorId: string | null;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ScreenshotRecord {
  id: string;
  filename: string;
  filePath: string;
  thumbnailPath: string | null;
  width: number;
  height: number;
  fileSize: number;
  kind: string;
  createdAt: string;
  thumbnail: string | null;
  imageData?: string | null;
}

export interface TakeScreenshotRequest {
  mode: "fullscreen" | "window" | "region";
  monitorId?: string | null;
  windowId?: number | null;
  region?: RegionRect | null;
  delaySecs?: number;
  includeCursor?: boolean;
}

export interface LongRegionSelection {
  monitorId: string;
  region: RegionRect;
}

export interface LongShotRequest {
  target: "window" | "region";
  windowId?: number | null;
  monitorId?: string | null;
  region?: RegionRect | null;
  mode: "auto" | "manual";
}

export interface ScreenshotOverlayEvent {
  kind: "countdown" | "long-progress";
  seconds?: number;
  mode?: "auto" | "manual";
  step?: number;
  height?: number;
  status?: string;
  message?: string;
  autoCapture?: boolean;
}

export interface PickableWindow {
  id: number;
  title: string;
  processName: string;
  appName: string;
  icon: string | null;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ScreenshotPickerContext {
  monitorId: string;
  x: number;
  y: number;
  monitorWidth: number;
  monitorHeight: number;
  scaleFactor: number;
  delaySecs: number;
  includeCursor: boolean;
  cursorX?: number | null;
  cursorY?: number | null;
  windows: PickableWindow[];
}

export interface PickScreenshotRequest {
  windowId?: number | null;
  region?: RegionRect | null;
  monitorId?: string | null;
  delaySecs?: number;
  includeCursor?: boolean;
}

export interface LongMaskContext {
  monitorId: string;
  x: number;
  y: number;
  monitorWidth: number;
  monitorHeight: number;
  scaleFactor: number;
  regionX: number;
  regionY: number;
  regionWidth: number;
  regionHeight: number;
}

export interface LongPreviewEvent {
  dataUrl: string;
  width: number;
  height: number;
  step: number;
}

export interface ImmersiveContext {
  record: ScreenshotRecord;
  imageData: string;
  monitorId: string;
  monitorX: number;
  monitorY: number;
  monitorWidth: number;
  monitorHeight: number;
  scaleFactor: number;
  rect: RegionRect | null;
  targetKind?: "window" | "region" | "monitor" | null;
  windowId?: number | null;
}
