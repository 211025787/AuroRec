import { create } from "zustand";
import type { AudioDevices, CaptureSources, PermissionStatus } from "../types";
import * as captureApi from "../services/capture";
import * as audioApi from "../services/audio";
import { toast } from "./uiStore";

interface AppResourcesState {
  sources: CaptureSources;
  sourcesLoading: boolean;
  devices: AudioDevices;
  devicesLoading: boolean;
  permissions: PermissionStatus | null;
  micLevel: number;
  systemLevel: number;
  refreshSources: () => Promise<void>;
  refreshDevices: () => Promise<void>;
  checkPermissions: () => Promise<void>;
  setLevel: (source: string, level: number) => void;
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) return String((error as { message: unknown }).message);
  return String(error);
}

export const useAppResources = create<AppResourcesState>((set) => ({
  sources: { monitors: [], windows: [] },
  sourcesLoading: false,
  devices: { outputDevices: [], inputDevices: [] },
  devicesLoading: false,
  permissions: null,
  micLevel: 0,
  systemLevel: 0,

  refreshSources: async () => {
    set({ sourcesLoading: true });
    try {
      const sources = await captureApi.getCaptureSources();
      set({ sources, sourcesLoading: false });
    } catch (error) {
      set({ sourcesLoading: false });
      toast(errorText(error), "error");
    }
  },

  refreshDevices: async () => {
    set({ devicesLoading: true });
    try {
      const devices = await audioApi.getAudioDevices();
      set({ devices, devicesLoading: false });
    } catch (error) {
      set({ devicesLoading: false });
      toast(errorText(error), "error");
    }
  },

  checkPermissions: async () => {
    try {
      const permissions = await captureApi.checkPermissions();
      set({ permissions });
    } catch {
      // permission probe is advisory only
    }
  },

  setLevel: (source, level) => {
    const clamped = Math.max(0, Math.min(1, Number.isFinite(level) ? level : 0));
    if (source === "microphone") set({ micLevel: clamped });
    else if (source === "system") set({ systemLevel: clamped });
  },
}));
