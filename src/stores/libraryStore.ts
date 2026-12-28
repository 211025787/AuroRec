import { create } from "zustand";
import type { RecordingRecord } from "../types";
import * as libraryApi from "../services/library";
import { toast } from "./uiStore";

interface LibraryStoreState {
  recordings: RecordingRecord[];
  loading: boolean;
  loaded: boolean;
  thumbnails: Record<string, string | null>;
  refresh: () => Promise<void>;
  loadThumbnail: (id: string) => Promise<void>;
  upsert: (record: RecordingRecord) => void;
  remove: (id: string) => void;
  removeMany: (ids: string[]) => void;
}

const inFlight = new Set<string>();

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) return String((error as { message: unknown }).message);
  return String(error);
}

export const useLibraryStore = create<LibraryStoreState>((set, get) => ({
  recordings: [],
  loading: false,
  loaded: false,
  thumbnails: {},

  refresh: async () => {
    set({ loading: true });
    try {
      const recordings = await libraryApi.getRecordings();
      set({ recordings, loading: false, loaded: true });
    } catch (error) {
      set({ loading: false, loaded: true });
      toast(errorText(error), "error");
    }
  },

  loadThumbnail: async (id) => {
    if (id in get().thumbnails || inFlight.has(id)) return;
    inFlight.add(id);
    try {
      const dataUrl = await libraryApi.getThumbnail(id);
      set((state) => ({ thumbnails: { ...state.thumbnails, [id]: dataUrl } }));
    } catch {
      set((state) => ({ thumbnails: { ...state.thumbnails, [id]: null } }));
    } finally {
      inFlight.delete(id);
    }
  },

  upsert: (record) =>
    set((state) => {
      const exists = state.recordings.some((item) => item.id === record.id);
      const recordings = exists
        ? state.recordings.map((item) => (item.id === record.id ? record : item))
        : [record, ...state.recordings];
      return { recordings };
    }),

  remove: (id) =>
    set((state) => {
      const thumbnails = { ...state.thumbnails };
      delete thumbnails[id];
      return { recordings: state.recordings.filter((item) => item.id !== id), thumbnails };
    }),

  removeMany: (ids) =>
    set((state) => {
      const removed = new Set(ids);
      const thumbnails = { ...state.thumbnails };
      for (const id of ids) delete thumbnails[id];
      return { recordings: state.recordings.filter((item) => !removed.has(item.id)), thumbnails };
    }),
}));
