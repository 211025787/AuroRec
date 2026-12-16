import { useEffect, useMemo, useRef, useState } from "react";
import { AppWindow, Check, ChevronDown, Search } from "lucide-react";
import type { WindowInfo } from "../../types";

interface WindowPickerProps {
  windows: WindowInfo[];
  value: number | null;
  fallbackTitle?: string | null;
  onPick: (window: WindowInfo) => void;
  placeholder?: string;
  emptyText?: string;
}

interface WindowGroup {
  key: string;
  appName: string;
  processName: string;
  icon: string | null;
  windows: WindowInfo[];
}

function AppIcon({ icon, size = 18 }: { icon: string | null; size?: number }) {
  if (icon) {
    return <img className="app-icon" src={icon} width={size} height={size} alt="" draggable={false} />;
  }
  return (
    <span className="app-icon-fallback" style={{ width: size, height: size }}>
      <AppWindow size={Math.max(10, size - 7)} strokeWidth={1.8} />
    </span>
  );
}

/** Searchable, icon-rich window picker that groups multiple windows per app. */
export function WindowPicker({
  windows,
  value,
  fallbackTitle,
  onPick,
  placeholder = "选择要录制的窗口",
  emptyText = "没有找到可录制的窗口，点击右侧按钮刷新",
}: WindowPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const rootRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const selected = windows.find((window) => window.id === value) ?? null;

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown, true);
    const frame = requestAnimationFrame(() => searchRef.current?.focus());
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown, true);
      cancelAnimationFrame(frame);
    };
  }, [open]);

  const groups = useMemo<WindowGroup[]>(() => {
    const q = query.trim().toLowerCase();
    const map = new Map<string, WindowGroup>();
    for (const window of windows) {
      if (q) {
        const haystack = `${window.appName} ${window.title} ${window.processName}`.toLowerCase();
        if (!haystack.includes(q)) continue;
      }
      const key = `${window.appName}\u0000${window.processName}`;
      let group = map.get(key);
      if (!group) {
        group = {
          key,
          appName: window.appName || window.processName || "未知应用",
          processName: window.processName,
          icon: window.icon,
          windows: [],
        };
        map.set(key, group);
      }
      group.windows.push(window);
      if (!group.icon && window.icon) group.icon = window.icon;
    }
    return Array.from(map.values());
  }, [windows, query]);

  const matchCount = groups.reduce((total, group) => total + group.windows.length, 0);

  const pick = (window: WindowInfo) => {
    onPick(window);
    setOpen(false);
    setQuery("");
  };

  let triggerContent;
  if (selected) {
    triggerContent = (
      <>
        <AppIcon icon={selected.icon} size={18} />
        <span className="window-picker-value">
          {selected.appName}
          <span className="window-picker-sub">
            {" · "}
            {selected.minimized ? "已最小化" : selected.title}
          </span>
        </span>
      </>
    );
  } else if (value != null && fallbackTitle) {
    triggerContent = <span className="window-picker-value placeholder">{fallbackTitle}（可能已关闭）</span>;
  } else {
    triggerContent = <span className="window-picker-value placeholder">{placeholder}</span>;
  }

  return (
    <div ref={rootRef} className={`window-picker ${open ? "open" : ""}`}>
      <button
        type="button"
        className="window-picker-trigger"
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={(event) => {
          event.stopPropagation();
          setOpen((previous) => !previous);
        }}
      >
        {triggerContent}
        <ChevronDown size={14} className="select-chevron" />
      </button>
      {open ? (
        <div className="window-picker-menu" role="listbox" onClick={(event) => event.stopPropagation()}>
          <div className="window-picker-search">
            <Search size={14} />
            <input
              ref={searchRef}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="搜索应用或窗口标题…"
              aria-label="搜索窗口"
            />
          </div>
          <div className="window-picker-list">
            {groups.length === 0 ? (
              <div className="select-empty">
                {windows.length === 0 ? emptyText : "没有匹配的应用或窗口"}
              </div>
            ) : null}
            {groups.map((group) => {
              if (group.windows.length === 1) {
                const window = group.windows[0];
                const active = window.id === value;
                const secondary = window.title && window.title !== group.appName ? window.title : group.processName;
                return (
                  <button
                    key={group.key}
                    type="button"
                    role="option"
                    aria-selected={active}
                    className={`window-option ${active ? "active" : ""}`}
                    onClick={() => pick(window)}
                  >
                    <AppIcon icon={group.icon} size={20} />
                    <span className="window-option-main">
                      <span className="window-option-title">{group.appName}</span>
                      <span className="window-option-meta">
                        {secondary} · {window.width} × {window.height}
                        {window.minimized ? " · 已最小化" : ""}
                      </span>
                    </span>
                    {active ? <Check size={14} /> : null}
                  </button>
                );
              }
              return (
                <div key={group.key} className="window-group">
                  <div className="window-group-header">
                    <AppIcon icon={group.icon} size={20} />
                    <span className="window-group-name">{group.appName}</span>
                    {group.processName ? <span className="window-group-process">{group.processName}</span> : null}
                    <span className="window-group-count">{group.windows.length} 个窗口</span>
                  </div>
                  {group.windows.map((window, index) => {
                    const active = window.id === value;
                    return (
                      <button
                        key={window.id}
                        type="button"
                        role="option"
                        aria-selected={active}
                        className={`window-option child ${active ? "active" : ""}`}
                        onClick={() => pick(window)}
                      >
                        <span className="window-option-main">
                          <span className="window-option-title">
                            {window.title || `${group.appName} 窗口 ${index + 1}`}
                          </span>
                          <span className="window-option-meta">
                            {window.width} × {window.height}
                            {window.minimized ? " · 已最小化" : ""}
                          </span>
                        </span>
                        {active ? <Check size={14} /> : null}
                      </button>
                    );
                  })}
                </div>
              );
            })}
          </div>
          {windows.length > 0 ? (
            <div className="window-picker-footer">
              共 {windows.length} 个窗口 · {groups.length} 个应用
              {query.trim() ? ` · 匹配 ${matchCount} 个` : ""}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
