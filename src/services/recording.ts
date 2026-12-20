import { invoke } from "@tauri-apps/api/core";
import type { RecordingStateView, StartRecordingRequest } from "../types";

export const startRecording = (request: StartRecordingRequest) =>
  invoke<RecordingStateView>("start_recording", { request });

export const pauseRecording = () => invoke<RecordingStateView>("pause_recording");

export const resumeRecording = () => invoke<RecordingStateView>("resume_recording");

export const stopRecording = () => invoke<RecordingStateView>("stop_recording");

export const getRecordingState = () => invoke<RecordingStateView>("get_recording_state");

export const getLastCompletion = () => invoke<import("../types").RecordingRecord | null>("get_last_completion");

export const clearLastCompletion = () => invoke<void>("clear_last_completion");
