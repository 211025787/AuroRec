import { invoke } from "@tauri-apps/api/core";

export interface WatermarkContext {
  watermarkType: "text" | "draw" | "image";
  text: string;
  color: string;
  opacity: number;
  font: string;
  fontSize: number;
  image: string;
  imageWidth: number;
  imageHeight: number;
  rotation: number;
}

export interface WatermarkSyncPayload {
  enabled: boolean;
  watermarkType: "text" | "draw" | "image";
  draw: string;
  image: string;
  imageWidth: number;
  imageHeight: number;
  text: string;
  color: string;
  opacity: number;
  font: string;
  fontSize: number;
}

export const getWatermarkContext = () => invoke<WatermarkContext>("get_watermark_context");

export const syncWatermarkOverlay = (payload: WatermarkSyncPayload) =>
  invoke<void>("sync_watermark_overlay", { payload });

export const updateWatermarkRotation = (rotation: number) =>
  invoke<void>("update_watermark_rotation", { rotation });

export const setWatermarkInteractive = (active: boolean) =>
  invoke<void>("set_watermark_interactive", { active });

export const saveWatermarkGeometry = (rotation?: number | null) =>
  invoke<void>("save_watermark_geometry", { rotation: rotation ?? null });
