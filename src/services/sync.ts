import { listen } from "@tauri-apps/api/event";
import { EVENTS } from "./events";
import type {
  AudioLevelEvent,
  ErrorEvent,
  RecordingRecord,
  RecordingStateView,
  RecordingTick,
  LongRegionSelection,
  RegionRect,
  ScreenshotRecord,
  Settings,
  ShortcutStatus,
  WarningEvent,
} from "../types";
import { useRecordingStore } from "../stores/recordingStore";
import { useSettingsStore } from "../stores/settingsStore";
import { useLibraryStore } from "../stores/libraryStore";
import { useAppResources } from "../stores/appResourcesStore";
import { useScreenshotStore } from "../stores/screenshotStore";
import { toast, useUiStore } from "../stores/uiStore";

let recordingSync: Promise<void> | null = null;

/** Shared recording/tick/completion sync used by both the main and toolbar windows. */
export function startRecordingSync(): Promise<void> {
  if (!recordingSync) {
    recordingSync = (async () => {
      await useRecordingStore.getState().refreshState();
      await Promise.all([
        listen<RecordingStateView>(EVENTS.stateChanged, (event) => {
          useRecordingStore.getState().applyState(event.payload);
        }),
        listen<RecordingTick>(EVENTS.tick, (event) => {
          useRecordingStore.getState().applyTick(event.payload);
        }),
        listen<RecordingRecord>(EVENTS.completed, (event) => {
          useRecordingStore.getState().applyCompleted(event.payload);
          useLibraryStore.getState().upsert(event.payload);
        }),
      ]);
    })();
  }
  return recordingSync;
}

let mainBridge: Promise<void> | null = null;

/** Event bridge + initial data loading for the main window. */
export function startMainBridge(): Promise<void> {
  if (!mainBridge) {
    mainBridge = (async () => {
      await startRecordingSync();
      await Promise.all([
        listen<Settings>(EVENTS.settingsChanged, (event) => {
          useSettingsStore.getState().applyServerSettings(event.payload);
        }),
        listen<RegionRect | null>(EVENTS.regionChanged, (event) => {
          if (!event.payload) return;
          const store = useSettingsStore.getState();
          if (store.settings) {
            store.applyServerSettings({
              ...store.settings,
              recording: { ...store.settings.recording, region: event.payload, mode: "region" },
            });
          }
        }),
        listen<ShortcutStatus[]>(EVENTS.shortcutStatus, (event) => {
          useSettingsStore.getState().setShortcuts(event.payload);
        }),
        listen<AudioLevelEvent>(EVENTS.audioLevel, (event) => {
          useAppResources.getState().setLevel(event.payload.source, event.payload.level);
        }),
        listen<WarningEvent>(EVENTS.warning, (event) => {
          toast(event.payload.message, "warning");
        }),
        listen<ErrorEvent>(EVENTS.error, (event) => {
          toast(event.payload.message, "error");
        }),
        listen(EVENTS.exitRequested, () => {
          useUiStore.getState().setExitConfirmOpen(true);
        }),
        listen<ScreenshotRecord>(EVENTS.screenshotCaptured, (event) => {
          useScreenshotStore.getState().handleCaptured(event.payload);
        }),
        listen<ScreenshotRecord>(EVENTS.screenshotRecordUpdated, (event) => {
          const { imageData: _drop, ...record } = event.payload;
          useScreenshotStore.getState().upsert(record as ScreenshotRecord);
        }),
        listen(EVENTS.screenshotLongRequest, () => {
          useScreenshotStore.getState().handleLongRequest();
        }),
        listen<LongRegionSelection>(EVENTS.screenshotLongRegion, (event) => {
          useScreenshotStore.getState().setLongRegion(event.payload);
        }),
      ]);

      const settingsStore = useSettingsStore.getState();
      const resources = useAppResources.getState();
      const library = useLibraryStore.getState();
      await Promise.all([
        settingsStore.load(),
        resources.refreshSources(),
        resources.refreshDevices(),
        resources.checkPermissions(),
        library.refresh(),
      ]);
    })();
  }
  return mainBridge;
}
