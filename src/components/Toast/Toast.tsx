import { AlertTriangle, CheckCircle2, Info, X, XCircle } from "lucide-react";
import { useUiStore } from "../../stores/uiStore";

export function ToastHost() {
  const toasts = useUiStore((state) => state.toasts);
  const dismiss = useUiStore((state) => state.dismissToast);

  return (
    <div className="toast-host" aria-live="polite">
      {toasts.map((toast) => (
        <div key={toast.id} className={`toast ${toast.kind}`}>
          <span className="toast-icon">
            {toast.kind === "success" && <CheckCircle2 size={16} />}
            {toast.kind === "error" && <XCircle size={16} />}
            {toast.kind === "warning" && <AlertTriangle size={16} />}
            {toast.kind === "info" && <Info size={16} />}
          </span>
          <span className="toast-message">{toast.message}</span>
          <button type="button" className="toast-close" onClick={() => dismiss(toast.id)} aria-label="关闭提示">
            <X size={13} />
          </button>
        </div>
      ))}
    </div>
  );
}
