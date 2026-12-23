import { invoke } from "@tauri-apps/api/core";
import type { CaptureSources, PermissionStatus, RegionContext, RegionRect, RegionSelectionRequest } from "../types";

export const getCaptureSources = () => invoke<CaptureSources>("get_capture_sources");

export const checkPermissions = () => invoke<PermissionStatus>("check_permissions");

export const openRegionSelector = (monitorId?: string | null) =>
  invoke<void>("open_region_selector", { monitorId: monitorId ?? null });

export const getRegionContext = () => invoke<RegionContext>("get_region_context");

export const setPendingRegion = (region: RegionSelectionRequest) =>
  invoke<RegionRect>("set_pending_region", { region });

export const startRegionRecording = (region: RegionSelectionRequest) =>
  invoke<void>("start_region_recording", { region });

export const cancelRegionSelector = () => invoke<void>("cancel_region_selector");

/** Show or hide the breathing border around the chosen target window.
 *  `restore` restores the window first when it is minimized (user just picked it). */
export const setWindowHighlight = (windowId: number | null, restore = false) =>
  invoke<void>("set_window_highlight", { hwnd: windowId, restore });
