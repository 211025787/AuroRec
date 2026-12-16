import { invoke } from "@tauri-apps/api/core";

export const windowMinimize = (label?: string) => invoke<void>("window_minimize", { label: label ?? null });

export const windowToggleMaximize = () => invoke<void>("window_toggle_maximize");

export const windowIsMaximized = () => invoke<boolean>("window_is_maximized");

export const windowClose = () => invoke<void>("window_close");

export const confirmExit = () => invoke<void>("confirm_exit");
