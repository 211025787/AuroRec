import { Camera, CircleDot, Film, Settings } from "lucide-react";
import { useUiStore, type Page } from "../../stores/uiStore";
import { useUpdateStore } from "../../stores/updateStore";

const NAV_ITEMS: { id: Page; label: string; icon: typeof CircleDot }[] = [
  { id: "recorder", label: "录制", icon: CircleDot },
  { id: "screenshot", label: "截图", icon: Camera },
  { id: "recordings", label: "录制记录", icon: Film },
  { id: "settings", label: "设置", icon: Settings },
];

export function Sidebar() {
  const page = useUiStore((state) => state.page);
  const setPage = useUiStore((state) => state.setPage);
  const version = useUpdateStore((state) => state.version);

  return (
    <aside className="sidebar">
      <div className="sidebar-brand" data-tauri-drag-region>
        <div className="brand-logo">
          <div className="brand-logo-inner">
            <span className="brand-logo-dot" />
          </div>
        </div>
        <div className="brand-text" data-tauri-drag-region>
          <span className="brand-name">AuroRec</span>
          <span className="brand-sub">曜录</span>
        </div>
      </div>

      <nav className="sidebar-nav">
        {NAV_ITEMS.map((item) => {
          const Icon = item.icon;
          return (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${page === item.id ? "active" : ""}`}
              onClick={() => setPage(item.id)}
            >
              <Icon size={18} strokeWidth={1.8} className="nav-icon" />
              <span>{item.label}</span>
            </button>
          );
        })}
      </nav>

      <div className="sidebar-footer">
        <span className="sidebar-version">版本 {version || "1.0.0"}</span>
        <span className="sidebar-tagline">本地录制 · 无需账号</span>
      </div>
    </aside>
  );
}
