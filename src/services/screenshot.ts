import { invoke } from "@tauri-apps/api/core";
import type {
  ImmersiveContext,
  LongMaskContext,
  LongPreviewEvent,
  LongShotRequest,
  PickScreenshotRequest,
  RegionSelectionRequest,
  ScreenshotPickerContext,
  ScreenshotRecord,
  TakeScreenshotRequest,
} from "../types";

export type ScreenshotView = ScreenshotRecord;

export const takeScreenshot = (req: TakeScreenshotRequest) => invoke<ScreenshotView>("take_screenshot", { req });

export const openScreenshotRegionSelector = (monitorId: string | null, delaySecs: number, includeCursor: boolean) =>
  invoke<void>("open_screenshot_region_selector", { monitorId, delaySecs, includeCursor });

export const confirmScreenshotRegion = (region: RegionSelectionRequest) =>
  invoke<ScreenshotView>("confirm_screenshot_region", {
    monitorId: region.monitorId ?? null,
    x: region.x,
    y: region.y,
    width: region.width,
    height: region.height,
  });

export const openLongRegionSelector = (monitorId: string | null) =>
  invoke<void>("open_long_region_selector", { monitorId });

export const confirmLongRegion = (region: RegionSelectionRequest) =>
  invoke<void>("confirm_long_region", {
    monitorId: region.monitorId ?? null,
    x: region.x,
    y: region.y,
    width: region.width,
    height: region.height,
  });

export const copyScreenshotImage = (pngBase64: string) =>
  invoke<void>("copy_screenshot_image", { pngBase64 });

export const startLongScreenshot = (req: LongShotRequest) =>
  invoke<void>("start_long_screenshot", { req });

export const startLongFromEditor = (mode: "auto" | "manual") =>
  invoke<void>("start_long_from_editor", { mode });

export const longScreenshotAction = (action: "next" | "finish" | "cancel") =>
  invoke<void>("long_screenshot_action", { action });

export const getScreenshots = () => invoke<ScreenshotView[]>("get_screenshots");

export const getScreenshotImage = (id: string) => invoke<string>("get_screenshot_image", { id });

export const setScreenshotViewerScreen = (active: boolean) =>
  invoke<void>("set_screenshot_viewer_screen", { active });

export const deleteScreenshot = (id: string) => invoke<void>("delete_screenshot", { id });

export const deleteScreenshots = (ids: string[]) => invoke<string[]>("delete_screenshots", { ids });

export const openScreenshotFile = (id: string) => invoke<void>("open_screenshot", { id });

export const revealScreenshot = (id: string) => invoke<void>("reveal_screenshot", { id });

export const saveScreenshotEdit = (id: string, pngBase64: string) =>
  invoke<ScreenshotView>("save_screenshot_edit", { id, pngBase64 });

export const saveScreenshotCopy = (pngBase64: string) =>
  invoke<ScreenshotView>("save_screenshot_copy", { pngBase64 });

export const getScreenshotPickerContext = () => invoke<ScreenshotPickerContext>("get_screenshot_picker_context");

export const pickScreenshot = (req: PickScreenshotRequest) => invoke<ScreenshotRecord>("pick_screenshot", { req });

export const cancelScreenshotPicker = () => invoke<void>("cancel_screenshot_picker");

export const getLongMaskContext = () => invoke<LongMaskContext>("get_long_mask_context");

export const getLongPreviewState = () => invoke<LongPreviewEvent | null>("get_long_preview_state");

export const raisePickerWindow = (windowId: number) => invoke<void>("raise_picker_window", { windowId });

export const revealEditorWindow = () => invoke<void>("reveal_editor_window");

export const closeEditorWindowLayout = () => invoke<void>("close_editor_window_layout");

export const getImmersiveState = () => invoke<ImmersiveContext | null>("get_immersive_state");

export const closeImmersiveEditor = () => invoke<void>("close_immersive_editor");

export const openScreenshotImmersive = (id: string) => invoke<void>("open_screenshot_immersive", { id });

export const markImmersiveReady = () => invoke<void>("mark_immersive_ready");

export const markLongMaskReady = () => invoke<void>("mark_long_mask_ready");

export const getOverlayState = () => invoke<import("../types").ScreenshotOverlayEvent | null>("get_overlay_state");
