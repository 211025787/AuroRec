import { create } from "zustand";
import type {
  RecordingRecord,
  RecordingState,
  RecordingStateView,
  RecordingTick,
  StartRecordingRequest,
} from "../types";
import * as recordingApi from "../services/recording";
import { toast } from "./uiStore";

const INITIAL_VIEW: RecordingStateView = {
  state: "idle",
  duration: 0,
  outputPath: null,
  error: null,
  recordingId: null,
};

interface RecordingStoreState {
  view: RecordingStateView;
  completion: RecordingRecord | null;
  applyState: (view: RecordingStateView) => void;
  applyTick: (tick: RecordingTick) => void;
  applyCompleted: (record: RecordingRecord) => void;
  refreshState: () => Promise<void>;
  start: (request: StartRecordingRequest) => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  stop: () => Promise<void>;
  dismissCompletion: () => void;
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) return String((error as { message: unknown }).message);
  return String(error);
}

export const useRecordingStore = create<RecordingStoreState>((set, get) => ({
  view: INITIAL_VIEW,
  completion: null,

  applyState: (view) =>
    set((state) => {
      const next: RecordingStateView = { ...view };
      // Duration ticks are more recent while recording; keep the larger value.
      if ((view.state === "recording" || view.state === "paused") && state.view.state === view.state) {
        next.duration = Math.max(view.duration, state.view.duration);
      }
      // A new recording session begins: clear any previous completion page.
      const completion = view.state === "preparing" || view.state === "recording" || view.state === "paused" ? null : state.completion;
      return { view: next, completion };
    }),

  applyTick: (tick) =>
    set((state) => {
      const active = state.view.state === "recording" || state.view.state === "paused";
      const tickActive = tick.state === "recording" || tick.state === "paused";
      if (!active || !tickActive) return {};
      return { view: { ...state.view, state: tick.state as RecordingState, duration: tick.duration } };
    }),

  applyCompleted: (record) => set({ completion: record }),

  refreshState: async () => {
    try {
      const [view, lastCompletion] = await Promise.all([
        recordingApi.getRecordingState(),
        recordingApi.getLastCompletion().catch(() => null),
      ]);
      set({ view: { ...view, duration: 0 }, completion: lastCompletion ?? null });
    } catch {
      // ignore on startup
    }
  },

  start: async (request) => {
    try {
      const view = await recordingApi.startRecording(request);
      set({ view, completion: null });
    } catch (error) {
      const message = errorText(error);
      set({ view: { ...get().view, state: "failed", error: message } });
      // The backend also emits `recording://error`, which is surfaced as a toast
      // by the main window bridge; avoid duplicating it here.
      throw error;
    }
  },

  pause: async () => {
    try {
      const view = await recordingApi.pauseRecording();
      set({ view });
    } catch (error) {
      toast(errorText(error), "error");
    }
  },

  resume: async () => {
    try {
      const view = await recordingApi.resumeRecording();
      set({ view });
    } catch (error) {
      toast(errorText(error), "error");
    }
  },

  stop: async () => {
    try {
      const view = await recordingApi.stopRecording();
      set({ view });
    } catch (error) {
      toast(errorText(error), "error");
    }
  },

  dismissCompletion: () => {
    void recordingApi.clearLastCompletion().catch(() => {});
    set({ completion: null });
  },
}));
