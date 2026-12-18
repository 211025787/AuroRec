import { create } from "zustand";

export type Page = "recorder" | "screenshot" | "recordings" | "settings";
export type ToastKind = "success" | "error" | "info" | "warning";

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
}

interface UiState {
  page: Page;
  setPage: (page: Page) => void;
  toasts: Toast[];
  pushToast: (message: string, kind?: ToastKind) => void;
  dismissToast: (id: number) => void;
  exitConfirmOpen: boolean;
  setExitConfirmOpen: (open: boolean) => void;
}

let toastSeq = 0;

export const useUiStore = create<UiState>((set, get) => ({
  page: "recorder",
  setPage: (page) => set({ page }),
  toasts: [],
  pushToast: (message, kind = "info") => {
    const id = ++toastSeq;
    const next = [...get().toasts.slice(-2), { id, kind, message }];
    set({ toasts: next });
    window.setTimeout(
      () => {
        set({ toasts: get().toasts.filter((toast) => toast.id !== id) });
      },
      kind === "error" ? 5600 : 3400,
    );
  },
  dismissToast: (id) => set({ toasts: get().toasts.filter((toast) => toast.id !== id) }),
  exitConfirmOpen: false,
  setExitConfirmOpen: (open) => set({ exitConfirmOpen: open }),
}));

export function toast(message: string, kind: ToastKind = "info") {
  useUiStore.getState().pushToast(message, kind);
}
