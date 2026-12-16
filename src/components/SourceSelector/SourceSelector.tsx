import { useEffect, useMemo } from "react";
import { AppWindow, Check, Crop, Monitor, RefreshCw } from "lucide-react";
import type { RecordingMode, RecordingPrefs } from "../../types";
import { useAppResources } from "../../stores/appResourcesStore";
import { Select, type SelectOption } from "../Select/Select";
import { Button } from "../Button/Button";
import { WindowPicker } from "../WindowPicker/WindowPicker";

interface SourceSelectorProps {
  prefs: RecordingPrefs;
  onChange: (patch: Partial<RecordingPrefs>) => void;
  onOpenRegion: () => void;
  onWindowPicked?: (windowId: number) => void;
}

const MODES: { id: RecordingMode; name: string; icon: typeof Monitor }[] = [
  { id: "fullscreen", name: "整个屏幕", icon: Monitor },
  { id: "window", name: "应用窗口", icon: AppWindow },
  { id: "region", name: "自定义区域", icon: Crop },
];

export function SourceSelector({ prefs, onChange, onOpenRegion, onWindowPicked }: SourceSelectorProps) {
  const sources = useAppResources((state) => state.sources);
  const loading = useAppResources((state) => state.sourcesLoading);
  const refreshSources = useAppResources((state) => state.refreshSources);
  const refreshDevices = useAppResources((state) => state.refreshDevices);

  const monitors = sources.monitors;
  const windows = sources.windows;
  const activeMonitor = monitors.find((m) => m.id === prefs.monitorId) ?? monitors.find((m) => m.isPrimary) ?? monitors[0] ?? null;
  const activeWindow = windows.find((w) => w.id === prefs.windowId) ?? null;

  // Pick the primary monitor by default once sources are available.
  useEffect(() => {
    if (monitors.length === 0) return;
    if (!prefs.monitorId || !monitors.some((m) => m.id === prefs.monitorId)) {
      const primary = monitors.find((m) => m.isPrimary) ?? monitors[0];
      onChange({ monitorId: primary.id });
    }
  }, [monitors, prefs.monitorId]);

  const monitorOptions: SelectOption[] = useMemo(
    () =>
      monitors.map((m) => ({
        value: m.id,
        label: `${m.name}${m.isPrimary ? "（主显示器）" : ""}`,
        description: `${m.width} × ${m.height}${Math.abs(m.scaleFactor - 1) > 0.01 ? ` · 缩放 ${Math.round(m.scaleFactor * 100)}%` : ""}`,
      })),
    [monitors],
  );

  const descriptions: Record<RecordingMode, string> = {
    fullscreen: activeMonitor ? `${activeMonitor.name} · ${activeMonitor.width}×${activeMonitor.height}` : "录制所选显示器",
    window: activeWindow
      ? activeWindow.title
      : prefs.windowId != null && prefs.windowTitle
        ? `${prefs.windowTitle}（可能已关闭）`
        : "录制单个应用窗口",
    region: prefs.region ? `${prefs.region.width} × ${prefs.region.height}` : "框选屏幕任意区域",
  };

  const refreshAll = () => {
    void refreshSources();
    void refreshDevices();
  };

  return (
    <>
      <div className="mode-grid">
        {MODES.map((mode) => {
          const Icon = mode.icon;
          const active = prefs.mode === mode.id;
          return (
            <button
              key={mode.id}
              type="button"
              className={`mode-card ${active ? "active" : ""}`}
              aria-pressed={active}
              onClick={() => onChange({ mode: mode.id })}
            >
              <span className="mode-icon">
                <Icon size={17} strokeWidth={1.8} />
              </span>
              <span className="mode-name">{mode.name}</span>
              <span className="mode-desc">{descriptions[mode.id]}</span>
              {active ? (
                <span className="mode-check">
                  <Check size={11} strokeWidth={3} />
                </span>
              ) : null}
            </button>
          );
        })}
      </div>

      <div className="mode-detail">
        {prefs.mode === "fullscreen" && (
          <>
            <span className="mode-detail-label">录制显示器</span>
            <Select
              value={prefs.monitorId ?? activeMonitor?.id ?? null}
              options={monitorOptions}
              onChange={(value) => onChange({ monitorId: value })}
              placeholder="选择显示器"
              emptyText="未检测到显示器"
            />
          </>
        )}

        {prefs.mode === "window" && (
          <>
            <span className="mode-detail-label">录制窗口</span>
            <WindowPicker
              windows={windows}
              value={prefs.windowId}
              fallbackTitle={prefs.windowTitle}
              onPick={(picked) => {
                onWindowPicked?.(picked.id);
                onChange({ windowId: picked.id, windowTitle: picked.title });
                // Refresh so a restored (previously minimized) window's state is up to date.
                void refreshSources();
              }}
            />
          </>
        )}

        {prefs.mode === "region" && (
          <>
            <span className="mode-detail-label">录制区域</span>
            <span className="mode-detail-info">
              <Crop size={14} strokeWidth={1.8} />
              {prefs.region ? `${prefs.region.width} × ${prefs.region.height}` : "尚未选择区域"}
            </span>
            <span className="mode-detail-spacer" />
            <Button variant={prefs.region ? "secondary" : "primary"} size="sm" onClick={onOpenRegion}>
              <Crop size={13} />
              {prefs.region ? "重新框选" : "框选区域"}
            </Button>
          </>
        )}

        {(prefs.mode === "window" || prefs.mode === "fullscreen") && (
          <button
            type="button"
            className="icon-button"
            style={{ width: 30, height: 30, marginLeft: "auto" }}
            title="刷新窗口与显示器列表"
            onClick={refreshAll}
          >
            <RefreshCw size={14} className={loading ? "refresh-spinning" : ""} />
          </button>
        )}
      </div>
    </>
  );
}
