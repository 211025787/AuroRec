import { create } from "zustand";
import type { RecordingPrefs, Settings, ShortcutSettings, ShortcutStatus, ThemeSetting } from "../types";
import * as settingsApi from "../services/settings";
import { toast } from "./uiStore";

interface SettingsStoreState {
  settings: Settings | null;
  shortcuts: ShortcutStatus[];
  loaded: boolean;
  saving: boolean;
  load: () => Promise<void>;
  updateRecording: (patch: Partial<RecordingPrefs>, opts?: { flush?: boolean }) => void;
  updateGeneral: (
    patch: Partial<Pick<Settings, "outputDir" | "theme" | "minimizeOnRecord" | "closeToTray" | "autoStart">>,
    opts?: { flush?: boolean },
  ) => void;
  updateShortcut: (action: keyof ShortcutSettings, accelerator: string) => Promise<ShortcutStatus | undefined>;
  applyServerSettings: (settings: Settings) => void;
  setShortcuts: (statuses: ShortcutStatus[]) => void;
  flush: () => Promise<void>;
}

// ---------------------------------------------------------------------------
// Theme handling (light / dark / follow system). Dark mode has its own token
// set in tokens.css; we only toggle the data-theme attribute here.
// ---------------------------------------------------------------------------
let currentTheme: ThemeSetting = "light";
const darkMedia = typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)") : null;

function applyResolvedTheme() {
  if (typeof document === "undefined") return;
  const resolved = currentTheme === "system" ? (darkMedia?.matches ? "dark" : "light") : currentTheme;
  document.documentElement.dataset.theme = resolved;
}

function applyTheme(theme: ThemeSetting) {
  currentTheme = theme;
  if (darkMedia) {
    darkMedia.onchange = () => {
      if (currentTheme === "system") applyResolvedTheme();
    };
  }
  applyResolvedTheme();
}

// ---------------------------------------------------------------------------
// Serialized save queue with debounce so rapid control changes coalesce into a
// single backend write and never arrive out of order.
// ---------------------------------------------------------------------------
let saveTimer: number | null = null;
let saveChain: Promise<void> = Promise.resolve();

export const useSettingsStore = create<SettingsStoreState>((set, get) => {
  const enqueueSave = (snapshot: Settings) => {
    saveChain = saveChain.then(async () => {
      set({ saving: true });
      try {
        const result = await settingsApi.saveSettings(snapshot);
        set({ shortcuts: result.shortcuts, saving: false });
      } catch (error) {
        set({ saving: false });
        toast(typeof error === "string" ? error : String(error), "error");
      }
    });
  };

  const scheduleSave = (immediate: boolean) => {
    if (saveTimer !== null) {
      window.clearTimeout(saveTimer);
      saveTimer = null;
    }
    if (immediate) {
      const snapshot = get().settings;
      if (snapshot) enqueueSave(snapshot);
      return;
    }
    saveTimer = window.setTimeout(() => {
      saveTimer = null;
      const snapshot = get().settings;
      if (snapshot) enqueueSave(snapshot);
    }, 380);
  };

  return {
    settings: null,
    shortcuts: [],
    loaded: false,
    saving: false,

    load: async () => {
      try {
        const [settings, shortcuts] = await Promise.all([settingsApi.getSettings(), settingsApi.getShortcutStatus()]);
        set({ settings, shortcuts, loaded: true });
        applyTheme(settings.theme);
      } catch (error) {
        toast(typeof error === "string" ? error : String(error), "error");
      }
    },

    updateRecording: (patch, opts) => {
      const current = get().settings;
      if (!current) return;
      const next: Settings = { ...current, recording: { ...current.recording, ...patch } };
      set({ settings: next });
      scheduleSave(opts?.flush ?? false);
    },

    updateGeneral: (patch, opts) => {
      const current = get().settings;
      if (!current) return;
      const next: Settings = { ...current, ...patch };
      set({ settings: next });
      if (patch.theme) applyTheme(patch.theme);
      scheduleSave(opts?.flush ?? false);
    },

    updateShortcut: async (action, accelerator) => {
      const current = get().settings;
      if (!current) return undefined;
      if (saveTimer !== null) {
        window.clearTimeout(saveTimer);
        saveTimer = null;
      }
      const next: Settings = { ...current, shortcuts: { ...current.shortcuts, [action]: accelerator } };
      set({ settings: next });
      let matched: ShortcutStatus | undefined;
      saveChain = saveChain.then(async () => {
        set({ saving: true });
        try {
          const result = await settingsApi.saveSettings(next);
          set({ shortcuts: result.shortcuts, saving: false });
          matched = result.shortcuts.find((status) => status.action === action);
        } catch (error) {
          set({ saving: false });
          toast(typeof error === "string" ? error : String(error), "error");
        }
      });
      await saveChain;
      return matched;
    },

    applyServerSettings: (settings) => {
      set({ settings, loaded: true });
      applyTheme(settings.theme);
    },

    setShortcuts: (statuses) => set({ shortcuts: statuses }),

    flush: async () => {
      if (saveTimer !== null) {
        window.clearTimeout(saveTimer);
        saveTimer = null;
        const snapshot = get().settings;
        if (snapshot) enqueueSave(snapshot);
      }
      await saveChain;
    },
  };
});
