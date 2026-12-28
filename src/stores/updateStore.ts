import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import * as api from "../services/update";
import type { UpdateDownloadProgress, UpdateInfo } from "../services/update";
import { toast } from "./uiStore";

export type UpdateStatus =
  | "idle"
  | "checking"
  | "uptodate"
  | "available"
  | "downloading"
  | "downloaded"
  | "installing"
  | "error";

interface UpdateStoreState {
  version: string;
  status: UpdateStatus;
  info: UpdateInfo | null;
  error: string | null;
  notice: string | null;
  progress: UpdateDownloadProgress;
  downloadedPath: string | null;
  dialogOpen: boolean;
  init: () => Promise<void>;
  check: (opts?: { silent?: boolean }) => Promise<void>;
  download: () => Promise<void>;
  install: () => Promise<void>;
  openRelease: () => Promise<void>;
  setDialogOpen: (open: boolean) => void;
}

let initPromise: Promise<void> | null = null;
let checking = false;

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) {
    return String((error as { message: unknown }).message);
  }
  return String(error);
}

export const useUpdateStore = create<UpdateStoreState>((set, get) => ({
  version: "",
  status: "idle",
  info: null,
  error: null,
  notice: null,
  progress: { downloaded: 0, total: 0 },
  downloadedPath: null,
  dialogOpen: false,

  init: () => {
    if (!initPromise) {
      initPromise = (async () => {
        await listen<UpdateDownloadProgress>("update-download-progress", (event) => {
          set({ progress: event.payload });
        });
        try {
          set({ version: await api.getAppVersion() });
        } catch {
          // ignore version lookup failure
        }
        window.setTimeout(() => {
          void get().check({ silent: true });
        }, 1600);
      })();
    }
    return initPromise;
  },

  check: async (opts) => {
    const status = get().status;
    if (
      checking ||
      status === "downloading" ||
      status === "downloaded" ||
      status === "installing"
    ) {
      return;
    }
    checking = true;
    set({ status: "checking", error: null, notice: null });
    try {
      const info = await api.checkUpdate();
      if (info.hasUpdate) {
        set({ status: "available", info, error: null, notice: info.message, dialogOpen: true });
      } else {
        const notice = info.message ?? "当前已是最新版本";
        set({ status: "uptodate", info, notice });
        if (!opts?.silent) {
          toast(notice, info.message && notice !== "当前已是最新版本" ? "info" : "success");
        }
      }
    } catch (error) {
      const message = errorText(error);
      set({ status: "error", error: message, notice: null, info: null });
      toast(
        opts?.silent ? `自动检查更新失败：${message}` : `检查更新失败：${message}`,
        opts?.silent ? "warning" : "error",
      );
    } finally {
      checking = false;
    }
  },

  download: async () => {
    const { info, status } = get();
    if (status === "downloading" || status === "downloaded" || status === "installing") return;
    if (!info?.assetUrl) {
      await get().openRelease();
      return;
    }
    set({
      status: "downloading",
      error: null,
      progress: { downloaded: 0, total: info.assetSize },
      downloadedPath: null,
      dialogOpen: true,
    });
    try {
      const path = await api.downloadUpdate(info.assetUrl, info.assetName ?? "");
      set({ status: "downloaded", downloadedPath: path, dialogOpen: true });
      toast("更新包下载完成", "success");
    } catch (error) {
      const message = errorText(error);
      set({ status: "error", error: message });
      toast(`下载更新失败：${message}`, "error");
    }
  },

  install: async () => {
    const path = get().downloadedPath;
    if (!path) return;
    set({ status: "installing", error: null });
    try {
      await api.installUpdate(path);
    } catch (error) {
      const message = errorText(error);
      set({ status: "error", error: message });
      toast(`安装更新失败：${message}`, "error");
    }
  },

  openRelease: async () => {
    const url = get().info?.htmlUrl;
    if (!url) return;
    try {
      await api.openUpdatePage(url);
    } catch (error) {
      toast(errorText(error), "error");
    }
  },

  setDialogOpen: (open) => set({ dialogOpen: open }),
}));
