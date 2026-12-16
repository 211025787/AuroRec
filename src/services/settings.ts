import { invoke } from "@tauri-apps/api/core";
import type { SaveSettingsResult, Settings, ShortcutStatus } from "../types";

export const getSettings = () => invoke<Settings>("get_settings");

export const saveSettings = (settings: Settings) => invoke<SaveSettingsResult>("save_settings", { settings });

export const pickFolder = (initial?: string | null) => invoke<string | null>("pick_folder", { initial: initial ?? null });

export const getShortcutStatus = () => invoke<ShortcutStatus[]>("get_shortcut_status");

/** While true, AuroRec's own global hotkeys are released so the recorder input can receive them. */
export const setShortcutCapture = (active: boolean) => invoke<void>("set_shortcut_capture", { active });
