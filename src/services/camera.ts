import { invoke } from "@tauri-apps/api/core";

export interface CameraDeviceInfo {
  deviceId: string;
  label: string;
}

export interface CameraWindowRequest {
  label: string;
  deviceId: string;
  name: string;
}

export interface CameraPreviewInfo {
  label: string;
  deviceId: string;
  name: string;
}

export const syncCameraWindows = (devices: CameraWindowRequest[]) =>
  invoke<void>("sync_camera_windows", { devices });

export const closeCameraWindows = () => invoke<void>("close_camera_windows");

export const closeCameraWindow = (label: string) => invoke<void>("close_camera_window", { label });

export const getCameraPreviewContext = (label: string) =>
  invoke<CameraPreviewInfo>("get_camera_preview_context", { label });

/** Deterministic Tauri window label for a browser camera deviceId. */
export function cameraWindowLabel(deviceId: string): string {
  let hash = 2166136261;
  for (let i = 0; i < deviceId.length; i++) {
    hash ^= deviceId.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return `camera-${(hash >>> 0).toString(16).padStart(8, "0")}`;
}

/** List available video input devices. When requestPermission is true, a
 *  temporary stream is opened (and immediately closed) so labels/deviceIds are
 *  populated by the browser. */
export async function listCameraDevices(requestPermission = false): Promise<CameraDeviceInfo[]> {
  const media = navigator.mediaDevices;
  if (!media?.enumerateDevices) return [];
  const readVideoInputs = async () => {
    const all = await media.enumerateDevices();
    return all.filter((device) => device.kind === "videoinput");
  };
  let inputs = await readVideoInputs();
  const needsPermission = requestPermission && (inputs.length === 0 || inputs.some((d) => !d.label || !d.deviceId));
  if (needsPermission) {
    const stream = await media.getUserMedia({ video: true, audio: false });
    stream.getTracks().forEach((track) => track.stop());
    await new Promise((resolve) => window.setTimeout(resolve, 120));
    inputs = await readVideoInputs();
  }
  return inputs.map((device, index) => ({
    deviceId: device.deviceId || `videoinput-${index}`,
    label: device.label || `摄像头 ${index + 1}`,
  }));
}
