import { create } from "zustand";
import type { LongRegionSelection, ScreenshotRecord } from "../types";
import * as api from "../services/screenshot";
import { toast, useUiStore } from "./uiStore";

export type ScreenshotTab = "capture" | "long" | "records";

interface EditorState {
  record: ScreenshotRecord;
  imageData: string;
  loading: boolean;
}

interface ScreenshotStoreState {
  records: ScreenshotRecord[];
  loading: boolean;
  tab: ScreenshotTab;
  editor: EditorState | null;
  editorSaving: boolean;
  loaded: boolean;
  longRegion: LongRegionSelection | null;
  load: () => Promise<void>;
  upsert: (record: ScreenshotRecord) => void;
  deleteRecord: (id: string) => Promise<void>;
  deleteRecords: (ids: string[]) => Promise<string[]>;
  setTab: (tab: ScreenshotTab) => void;
  setLongRegion: (selection: LongRegionSelection | null) => void;
  openEditor: (record: ScreenshotRecord) => Promise<void>;
  closeEditor: () => void;
  handleCaptured: (record: ScreenshotRecord) => void;
  handleLongRequest: () => void;
  saveEditor: (pngBase64: string, mode: "overwrite" | "copy") => Promise<void>;
  openFile: (id: string) => Promise<void>;
  revealFile: (id: string) => Promise<void>;
}

export const useScreenshotStore = create<ScreenshotStoreState>((set, get) => ({
  records: [],
  loading: false,
  tab: "capture",
  editor: null,
  editorSaving: false,
  loaded: false,
  longRegion: null,

  load: async () => {
    set({ loading: true });
    try {
      const records = await api.getScreenshots();
      set({ records, loading: false, loaded: true });
    } catch (error) {
      set({ loading: false });
      toast(errorMessage(error), "error");
    }
  },

  upsert: (record) => {
    set((state) => {
      const existingIndex = state.records.findIndex((item) => item.id === record.id);
      if (existingIndex >= 0) {
        const next = state.records.slice();
        next[existingIndex] = record;
        return { records: next };
      }
      return { records: [record, ...state.records] };
    });
  },

  deleteRecord: async (id) => {
    try {
      await api.deleteScreenshot(id);
      set((state) => ({
        records: state.records.filter((item) => item.id !== id),
        editor: state.editor?.record.id === id ? null : state.editor,
      }));
      toast("截图已删除", "success");
    } catch (error) {
      toast(errorMessage(error), "error");
    }
  },

  deleteRecords: async (ids) => {
    const deleted = await api.deleteScreenshots(ids);
    const removed = new Set(deleted);
    set((state) => ({
      records: state.records.filter((item) => !removed.has(item.id)),
      editor: state.editor && removed.has(state.editor.record.id) ? null : state.editor,
    }));
    return deleted;
  },

  setTab: (tab) => set({ tab }),

  setLongRegion: (selection) => set({ longRegion: selection }),

  openEditor: async (record) => {
    try {
      await api.openScreenshotImmersive(record.id);
    } catch (error) {
      toast(errorMessage(error), "error");
    }
  },

  closeEditor: () => {
    set({ editor: null });
    void api.closeEditorWindowLayout().catch(() => {});
  },

  handleCaptured: (payload) => {
    const { imageData: _drop, ...recordData } = payload;
    const record = recordData as ScreenshotRecord;
    get().upsert(record);
    useUiStore.getState().setPage("screenshot");
    set({ tab: "capture" });
  },

  handleLongRequest: () => {
    useUiStore.getState().setPage("screenshot");
    set({ tab: "long" });
  },

  saveEditor: async (pngBase64, mode) => {
    const editor = get().editor;
    if (!editor || get().editorSaving) return;
    set({ editorSaving: true });
    try {
      if (mode === "overwrite") {
        const updated = await api.saveScreenshotEdit(editor.record.id, pngBase64);
        get().upsert(updated);
        set({ editor: { record: updated, imageData: editor.imageData, loading: false }, editorSaving: false });
        toast("截图已保存", "success");
      } else {
        const created = await api.saveScreenshotCopy(pngBase64);
        get().upsert(created);
        set({ editorSaving: false });
        toast("已另存为新截图", "success");
      }
    } catch (error) {
      set({ editorSaving: false });
      toast(errorMessage(error), "error");
    }
  },

  openFile: async (id) => {
    try {
      await api.openScreenshotFile(id);
    } catch (error) {
      toast(errorMessage(error), "error");
    }
  },

  revealFile: async (id) => {
    try {
      await api.revealScreenshot(id);
    } catch (error) {
      toast(errorMessage(error), "error");
    }
  },
}));

function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) return String((error as { message: unknown }).message);
  return String(error);
}
