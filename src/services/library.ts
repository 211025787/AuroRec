import { invoke } from "@tauri-apps/api/core";
import type { RecordingRecord } from "../types";

export const getRecordings = () => invoke<RecordingRecord[]>("get_recordings");

export const deleteRecording = (id: string) => invoke<void>("delete_recording", { id });

export const deleteRecordings = (ids: string[]) => invoke<string[]>("delete_recordings", { ids });

export const renameRecording = (id: string, newName: string) =>
  invoke<RecordingRecord>("rename_recording", { id, newName });

export const openRecording = (id: string) => invoke<void>("open_recording", { id });

export const revealRecording = (id: string) => invoke<void>("reveal_recording", { id });

export const openRecordingAudio = (id: string) => invoke<void>("open_recording_audio", { id });

export const revealRecordingAudio = (id: string) => invoke<void>("reveal_recording_audio", { id });

export const getThumbnail = (id: string) => invoke<string | null>("get_thumbnail", { id });
