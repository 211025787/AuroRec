import { invoke } from "@tauri-apps/api/core";
import type { AudioDevices } from "../types";

export const getAudioDevices = () => invoke<AudioDevices>("get_audio_devices");

/** `Some(deviceId)` starts the mic level monitor ("" = default device), `null` stops it. */
export const setMicMonitor = (deviceId: string | null) =>
  invoke<void>("set_mic_monitor", { deviceId });
