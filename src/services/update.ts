import { invoke } from "@tauri-apps/api/core";

export interface UpdateInfo {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  tagName: string;
  releaseName: string;
  notes: string;
  publishedAt: string;
  htmlUrl: string;
  assetName: string | null;
  assetUrl: string | null;
  assetSize: number;
  message: string | null;
}

export interface UpdateDownloadProgress {
  downloaded: number;
  total: number;
}

export const getAppVersion = () => invoke<string>("get_app_version");

export const checkUpdate = () => invoke<UpdateInfo>("check_update");

export const downloadUpdate = (url: string, fileName: string) =>
  invoke<string>("download_update", { url, fileName });

export const installUpdate = (path: string) => invoke<void>("install_update", { path });

export const openUpdatePage = (url: string) => invoke<void>("open_update_page", { url });
