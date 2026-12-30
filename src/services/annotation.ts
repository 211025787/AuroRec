import { invoke } from "@tauri-apps/api/core";

export type AnnotationTool = "rect" | "pen" | "arrow" | "text" | "eraser";

export interface AnnotationState {
  active: boolean;
  tool: AnnotationTool;
  color: string;
}

export const getAnnotationContext = () => invoke<AnnotationState>("get_annotation_context");

export const setAnnotationState = (active: boolean, tool?: AnnotationTool | null, color?: string | null) =>
  invoke<AnnotationState>("set_annotation_state", { active, tool: tool ?? null, color: color ?? null });

export const annotationCommand = (command: "undo" | "clear") =>
  invoke<void>("annotation_command", { command });

export const setToolbarExpanded = (expanded: boolean) =>
  invoke<void>("set_toolbar_expanded", { expanded });

export const setToolbarContentWidth = (width: number) =>
  invoke<void>("set_toolbar_content_width", { width });
