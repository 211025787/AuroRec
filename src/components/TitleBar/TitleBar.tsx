import { Minus, X } from "lucide-react";
import { windowClose, windowMinimize } from "../../services/window";

export function TitleBar() {
  return (
    <div className="titlebar" data-tauri-drag-region>
      <div className="titlebar-controls">
        <button type="button" className="titlebar-btn" title="最小化" onClick={() => void windowMinimize()}>
          <Minus size={15} strokeWidth={1.7} />
        </button>
        <button type="button" className="titlebar-btn close" title="关闭" onClick={() => void windowClose()}>
          <X size={15} strokeWidth={1.7} />
        </button>
      </div>
    </div>
  );
}
