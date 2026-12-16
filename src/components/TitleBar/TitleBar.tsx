import { Minus, Square, X } from "lucide-react";
import { windowClose, windowMinimize, windowToggleMaximize } from "../../services/window";

export function TitleBar() {
  return (
    <div className="titlebar" data-tauri-drag-region>
      <div className="titlebar-controls">
        <button type="button" className="titlebar-btn" title="最小化" onClick={() => void windowMinimize()}>
          <Minus size={15} strokeWidth={1.7} />
        </button>
        <button
          type="button"
          className="titlebar-btn"
          title="最大化 / 还原"
          onClick={() => void windowToggleMaximize()}
        >
          <Square size={11.5} strokeWidth={1.7} />
        </button>
        <button type="button" className="titlebar-btn close" title="关闭" onClick={() => void windowClose()}>
          <X size={15} strokeWidth={1.7} />
        </button>
      </div>
    </div>
  );
}
