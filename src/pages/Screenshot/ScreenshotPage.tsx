import { useEffect, useMemo, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import {
  AppWindow,
  Camera,
  Check,
  Clock,
  Crop,
  Eye,
  FolderOpen,
  ImageDown,
  Monitor,
  MousePointer2,
  Pencil,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import { useAppResources } from "../../stores/appResourcesStore";
import { useScreenshotStore, type ScreenshotTab } from "../../stores/screenshotStore";
import { toast } from "../../stores/uiStore";
import { errorText } from "../../utils/errors";
import { Card, CardTitle } from "../../components/Card/Card";
import { Button } from "../../components/Button/Button";
import { Toggle } from "../../components/Toggle/Toggle";
import { Select, type SelectOption } from "../../components/Select/Select";
import { SegmentedControl, type SegmentedOption } from "../../components/SegmentedControl/SegmentedControl";
import { WindowPicker } from "../../components/WindowPicker/WindowPicker";
import { Modal } from "../../components/Modal/Modal";
import type { ScreenshotRecord } from "../../types";
import {
  getScreenshotImage,
  openLongRegionSelector,
  openScreenshotRegionSelector,
  startLongScreenshot,
  takeScreenshot,
} from "../../services/screenshot";

type CaptureMode = "fullscreen" | "window" | "region";

const MODES: { id: CaptureMode; name: string; icon: typeof Monitor }[] = [
  { id: "fullscreen", name: "整个屏幕", icon: Monitor },
  { id: "window", name: "应用窗口", icon: AppWindow },
  { id: "region", name: "自定义区域", icon: Crop },
];

const DELAY_OPTIONS: SegmentedOption<number>[] = [
  { value: 0, label: "立即" },
  { value: 3, label: "3 秒" },
  { value: 5, label: "5 秒" },
  { value: 10, label: "10 秒" },
];

const LONG_MODE_OPTIONS: SegmentedOption<"auto" | "manual">[] = [
  { value: "auto", label: "自动滚动" },
  { value: "manual", label: "手动辅助" },
];

const LONG_TARGET_OPTIONS: SegmentedOption<"window" | "region">[] = [
  { value: "window", label: "应用窗口" },
  { value: "region", label: "自定义区域" },
];

const TABS: { id: ScreenshotTab; label: string; icon: typeof Camera }[] = [
  { id: "capture", label: "普通截图", icon: Camera },
  { id: "long", label: "滚动长截图", icon: ImageDown },
  { id: "records", label: "截图记录", icon: FolderOpen },
];

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 KB";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function defaultViewerRect(): { x: number; y: number; w: number; h: number } {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const w = Math.min(vw - 32, Math.max(640, Math.round(vw * 0.84)));
  const h = Math.min(vh - 32, Math.max(460, Math.round(vh * 0.82)));
  return { x: Math.round((vw - w) / 2), y: Math.round((vh - h) / 2), w, h };
}

function formatTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function ScreenshotPage() {
  const sources = useAppResources((state) => state.sources);
  const refreshSources = useAppResources((state) => state.refreshSources);
  const records = useScreenshotStore((state) => state.records);
  const recordsLoading = useScreenshotStore((state) => state.loading);
  const tab = useScreenshotStore((state) => state.tab);
  const setTab = useScreenshotStore((state) => state.setTab);
  const longRegion = useScreenshotStore((state) => state.longRegion);
  const loadRecords = useScreenshotStore((state) => state.load);
  const deleteRecord = useScreenshotStore((state) => state.deleteRecord);
  const deleteRecords = useScreenshotStore((state) => state.deleteRecords);
  const openEditor = useScreenshotStore((state) => state.openEditor);
  const revealFile = useScreenshotStore((state) => state.revealFile);

  const [mode, setMode] = useState<CaptureMode>("fullscreen");
  const [monitorId, setMonitorId] = useState<string | null>(null);
  const [windowId, setWindowId] = useState<number | null>(null);
  const [delay, setDelay] = useState(0);
  const [includeCursor, setIncludeCursor] = useState(true);
  const [capturing, setCapturing] = useState(false);

  const [longTarget, setLongTarget] = useState<"window" | "region">("window");
  const [longMode, setLongMode] = useState<"auto" | "manual">("auto");
  const [longWindowId, setLongWindowId] = useState<number | null>(null);
  const [longBusy, setLongBusy] = useState(false);

  const [selectionMode, setSelectionMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [batchDeleteOpen, setBatchDeleteOpen] = useState(false);
  const [batchDeleting, setBatchDeleting] = useState(false);

  const [viewing, setViewing] = useState<ScreenshotRecord | null>(null);
  const [viewImage, setViewImage] = useState<string | null>(null);
  const [viewLoading, setViewLoading] = useState(false);
  const [viewerRect, setViewerRect] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const [viewerResizing, setViewerResizing] = useState(false);
  const viewRequestRef = useRef(0);

  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    void refreshSources();
    void loadRecords();
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (tab !== "records") {
      setSelectionMode(false);
      setSelectedIds(new Set());
    }
  }, [tab]);

  useEffect(() => {
    if (sources.monitors.length === 0) return;
    if (!monitorId || !sources.monitors.some((item) => item.id === monitorId)) {
      setMonitorId((sources.monitors.find((item) => item.isPrimary) ?? sources.monitors[0]).id);
    }
  }, [sources.monitors, monitorId]);

  const monitors = sources.monitors;
  const windows = sources.windows;
  const activeMonitor = monitors.find((item) => item.id === monitorId) ?? monitors.find((item) => item.isPrimary) ?? monitors[0] ?? null;
  const activeWindow = windows.find((item) => item.id === windowId) ?? null;
  const activeLongWindow = windows.find((item) => item.id === longWindowId) ?? null;

  const monitorOptions: SelectOption[] = useMemo(
    () =>
      monitors.map((item) => ({
        value: item.id,
        label: `${item.name}${item.isPrimary ? "（主显示器）" : ""}`,
        description: `${item.width} × ${item.height}${Math.abs(item.scaleFactor - 1) > 0.01 ? ` · 缩放 ${Math.round(item.scaleFactor * 100)}%` : ""}`,
      })),
    [monitors],
  );

  const modeDescriptions: Record<CaptureMode, string> = {
    fullscreen: activeMonitor ? `${activeMonitor.name} · ${activeMonitor.width}×${activeMonitor.height}` : "截取当前显示器",
    window: activeWindow ? activeWindow.title : "截取指定应用窗口",
    region: "在屏幕上框选任意区域",
  };

  const handleViewRecord = async (record: ScreenshotRecord) => {
    const requestId = viewRequestRef.current + 1;
    viewRequestRef.current = requestId;
    setViewing(record);
    setViewerRect(defaultViewerRect());
    setViewImage(null);
    setViewLoading(true);
    try {
      const data = await getScreenshotImage(record.id);
      if (viewRequestRef.current === requestId) setViewImage(data);
    } catch (error) {
      if (viewRequestRef.current === requestId) {
        toast(errorText(error), "error");
        closeViewer();
      }
    } finally {
      if (viewRequestRef.current === requestId) setViewLoading(false);
    }
  };

  const closeViewer = () => {
    viewRequestRef.current += 1;
    setViewing(null);
    setViewImage(null);
    setViewLoading(false);
  };

  const allSelected = records.length > 0 && selectedIds.size === records.length;

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleSelectAll = () => {
    setSelectedIds(allSelected ? new Set() : new Set(records.map((item) => item.id)));
  };

  const exitSelection = () => {
    setSelectionMode(false);
    setSelectedIds(new Set());
  };

  const confirmBatchDelete = async () => {
    if (selectedIds.size === 0) return;
    setBatchDeleting(true);
    const ids = Array.from(selectedIds);
    try {
      const deleted = await deleteRecords(ids);
      const removed = new Set(deleted);
      setSelectedIds((prev) => {
        const next = new Set(prev);
        for (const id of deleted) next.delete(id);
        return next;
      });
      if (viewing && removed.has(viewing.id)) closeViewer();
      if (deleted.length > 0) toast(`已删除 ${deleted.length} 张截图`, "success");
      if (deleted.length < ids.length) toast("部分截图删除失败，请刷新后重试", "error");
      setBatchDeleteOpen(false);
      if (useScreenshotStore.getState().records.length === 0) setSelectionMode(false);
    } catch (error) {
      toast(errorText(error), "error");
    } finally {
      setBatchDeleting(false);
    }
  };

  const startViewerResize = (direction: string, event: ReactPointerEvent<HTMLDivElement>) => {
    if (!viewerRect) return;
    event.preventDefault();
    event.stopPropagation();
    const start = { x: event.clientX, y: event.clientY, rect: { ...viewerRect } };
    const minW = 480;
    const minH = 360;
    setViewerResizing(true);
    const onMove = (moveEvent: PointerEvent) => {
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const dx = moveEvent.clientX - start.x;
      const dy = moveEvent.clientY - start.y;
      let { x, y, w, h } = start.rect;
      if (direction.includes("e")) w = Math.min(vw - x, Math.max(minW, start.rect.w + dx));
      if (direction.includes("s")) h = Math.min(vh - y, Math.max(minH, start.rect.h + dy));
      if (direction.includes("w")) {
        const right = start.rect.x + start.rect.w;
        w = Math.min(right, Math.max(minW, start.rect.w - dx));
        x = right - w;
      }
      if (direction.includes("n")) {
        const bottom = start.rect.y + start.rect.h;
        h = Math.min(bottom, Math.max(minH, start.rect.h - dy));
        y = bottom - h;
      }
      setViewerRect({ x, y, w, h });
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      setViewerResizing(false);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  useEffect(() => {
    if (!viewing) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") closeViewer();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  const handleCapture = async () => {
    if (capturing) return;
    if (mode === "window" && windowId == null) {
      toast("请选择要截图的应用窗口", "warning");
      return;
    }
    if (mode === "region") {
      try {
        await openScreenshotRegionSelector(activeMonitor?.id ?? null, delay, includeCursor);
      } catch (error) {
        toast(errorText(error), "error");
      }
      return;
    }
    setCapturing(true);
    try {
      await takeScreenshot({
        mode,
        monitorId: mode === "fullscreen" ? activeMonitor?.id ?? null : null,
        windowId: mode === "window" ? windowId : null,
        delaySecs: delay,
        includeCursor,
      });
    } catch (error) {
      toast(errorText(error), "error");
    } finally {
      if (mountedRef.current) setCapturing(false);
    }
  };

  const handleStartLong = async () => {
    if (longBusy) return;
    if (longTarget === "window" && longWindowId == null) {
      toast("请选择要滚动截图的目标窗口", "warning");
      return;
    }
    if (longTarget === "region" && !longRegion) {
      toast("请先框选要滚动长截图的区域", "warning");
      return;
    }
    setLongBusy(true);
    try {
      if (longTarget === "region" && longRegion) {
        await startLongScreenshot({
          target: "region",
          monitorId: longRegion.monitorId,
          region: longRegion.region,
          mode: longMode,
        });
      } else {
        await startLongScreenshot({ target: "window", windowId: longWindowId, mode: longMode });
      }
    } catch (error) {
      toast(errorText(error), "error");
    } finally {
      if (mountedRef.current) setLongBusy(false);
    }
  };

  const handleOpenLongRegion = async () => {
    try {
      await openLongRegionSelector(activeMonitor?.id ?? null);
    } catch (error) {
      toast(errorText(error), "error");
    }
  };

  const switchLongTarget = (next: "window" | "region") => {
    setLongTarget(next);
    if (next === "region") {
      // Region long screenshots are primarily used with manual assisted scrolling.
      setLongMode("manual");
    }
  };

  return (
    <div className="page anim-page page-fixed">
      <div className="page-fixed-head">
      <header className="page-header">
        <div>
          <h1 className="page-title">截图中心</h1>
          <p className="page-subtitle">快速截图、滚动长截图与图片标注，全部保存在本地</p>
        </div>
        {tab === "records" ? (
          <div className="page-header-actions">
            {records.length > 0 && selectionMode ? (
              <>
                <span className="batch-toolbar-count">已选 {selectedIds.size} 项</span>
                <Button variant="secondary" size="sm" onClick={toggleSelectAll}>
                  {allSelected ? "取消全选" : "全选"}
                </Button>
                <Button
                  variant="danger-soft"
                  size="sm"
                  disabled={selectedIds.size === 0}
                  onClick={() => setBatchDeleteOpen(true)}
                >
                  <Trash2 size={13} />
                  删除所选
                </Button>
                <Button variant="secondary" size="sm" onClick={exitSelection}>
                  完成
                </Button>
              </>
            ) : (
              <>
                {records.length > 0 ? (
                  <Button variant="secondary" size="sm" onClick={() => setSelectionMode(true)}>
                    <Check size={13} />
                    批量管理
                  </Button>
                ) : null}
                <button
                  type="button"
                  className="icon-button bordered"
                  title="刷新截图记录"
                  onClick={() => {
                    void refreshSources();
                    void loadRecords();
                  }}
                >
                  <RefreshCw size={16} strokeWidth={1.8} />
                </button>
              </>
            )}
          </div>
        ) : null}
      </header>

      <div className="shot-tabs" role="tablist">
        {TABS.map((item) => {
          const Icon = item.icon;
          return (
            <button
              key={item.id}
              type="button"
              role="tab"
              aria-selected={tab === item.id}
              className={`shot-tab ${tab === item.id ? "active" : ""}`}
              onClick={() => setTab(item.id)}
            >
              <Icon size={15} strokeWidth={1.8} />
              {item.label}
              {item.id === "records" && records.length > 0 ? (
                <span className="shot-tab-count">{records.length}</span>
              ) : null}
            </button>
          );
        })}
      </div>
      </div>
      <div className="page-fixed-body">

      {tab === "capture" ? (
        <div className="recorder-stack">
          <Card>
            <CardTitle hint="保持原始分辨率">截图范围</CardTitle>
            <div className="mode-grid">
              {MODES.map((item) => {
                const Icon = item.icon;
                const active = mode === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    className={`mode-card ${active ? "active" : ""}`}
                    aria-pressed={active}
                    onClick={() => setMode(item.id)}
                  >
                    <span className="mode-icon">
                      <Icon size={17} strokeWidth={1.8} />
                    </span>
                    <span className="mode-name">{item.name}</span>
                    <span className="mode-desc">{modeDescriptions[item.id]}</span>
                  </button>
                );
              })}
            </div>
            <div className="mode-detail">
              {mode === "fullscreen" ? (
                <>
                  <span className="mode-detail-label">截图显示器</span>
                  <Select
                    value={activeMonitor?.id ?? null}
                    options={monitorOptions}
                    onChange={(value) => setMonitorId(value)}
                    placeholder="选择显示器"
                    emptyText="未检测到显示器"
                  />
                </>
              ) : null}
              {mode === "window" ? (
                <>
                  <span className="mode-detail-label">截图窗口</span>
                  <WindowPicker
                    windows={windows}
                    value={windowId}
                    onPick={(picked) => setWindowId(picked.id)}
                    placeholder="选择要截图的应用窗口"
                  />
                </>
              ) : null}
              {mode === "region" && (
                <>
                  <span className="mode-detail-label">截图区域</span>
                  <span className="mode-detail-info">
                    <Crop size={14} strokeWidth={1.8} />
                    全屏框选任意区域，支持比例锁定
                  </span>
                </>
              )}
            </div>
          </Card>

          <Card>
            <CardTitle>截图选项</CardTitle>
            <div className="setting-rows">
              <div className="setting-row">
                <div className="row-icon enabled">
                  <Clock size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">延时截图</span>
                  <span className="row-desc">倒计时期间可切换窗口准备画面，倒计时不会出现在截图中</span>
                </div>
                <div className="row-control">
                  <SegmentedControl options={DELAY_OPTIONS} value={delay} onChange={setDelay} />
                </div>
              </div>
              <div className="setting-row">
                <div className={`row-icon ${includeCursor ? "enabled" : ""}`}>
                  <MousePointer2 size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">包含鼠标指针</span>
                  <span className="row-desc">在截图中保留当前鼠标光标</span>
                </div>
                <div className="row-control">
                  <Toggle checked={includeCursor} onChange={setIncludeCursor} ariaLabel="包含鼠标指针" />
                </div>
              </div>
            </div>
          </Card>

          <div className="record-action">
            <Button variant="primary" size="xl" className="record-button" loading={capturing} onClick={() => void handleCapture()}>
              <Camera size={18} />
              开始截图
            </Button>
            <p className="record-hint">
              截图后会自动打开编辑器，并保存到 图片\AuroRec\Screenshots
            </p>
          </div>
        </div>
      ) : null}

      {tab === "long" ? (
        <div className="recorder-stack">
          <Card>
            <CardTitle hint="仅支持垂直方向">长截图目标</CardTitle>
            <div className="shot-long-target-switch">
              <SegmentedControl options={LONG_TARGET_OPTIONS} value={longTarget} onChange={switchLongTarget} />
            </div>
            <div className="mode-detail shot-long-detail">
              {longTarget === "window" ? (
                <>
                  <span className="mode-detail-label">目标窗口</span>
                  <WindowPicker
                    windows={windows}
                    value={longWindowId}
                    onPick={(picked) => setLongWindowId(picked.id)}
                    placeholder="选择可以滚动的应用窗口"
                    emptyText="没有找到可截图的应用窗口，请稍后重试"
                  />
                </>
              ) : (
                <>
                  <span className="mode-detail-label">截图区域</span>
                  {longRegion ? (
                    <span className="mode-detail-info">
                      <Crop size={14} strokeWidth={1.8} />
                      {longRegion.region.width} × {longRegion.region.height}
                    </span>
                  ) : (
                    <span className="mode-detail-info shot-region-empty">尚未框选区域</span>
                  )}
                  <span className="mode-detail-spacer" />
                  <Button variant={longRegion ? "secondary" : "primary"} size="sm" onClick={() => void handleOpenLongRegion()}>
                    <Crop size={13} />
                    {longRegion ? "重新框选" : "框选区域"}
                  </Button>
                </>
              )}
            </div>
          </Card>

          <Card>
            <CardTitle>滚动方式</CardTitle>
            <div className="setting-rows">
              <div className="setting-row">
                <div className="row-icon enabled">
                  <ImageDown size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">{longMode === "auto" ? "自动滚动拼接" : "手动辅助拼接"}</span>
                  <span className="row-desc">
                    {longMode === "auto"
                      ? longTarget === "region"
                        ? "自动滚动框选区域内的内容，识别重叠并去除重复部分"
                        : "自动滚动目标窗口，识别前后画面重叠区域并去除重复内容"
                      : longTarget === "region"
                        ? "框选区域后自动开始：在区域内向下滚动滚轮即自动拼接，完成后按 Enter 或点击“确定”进入编辑"
                        : "在目标窗口手动向下滚动，点击悬浮条上的“下一屏”捕捉并智能拼接"}
                  </span>
                </div>
                <div className="row-control">
                  <SegmentedControl options={LONG_MODE_OPTIONS} value={longMode} onChange={setLongMode} />
                </div>
              </div>
            </div>
          </Card>

          <div className="record-action">
            <Button variant="primary" size="xl" className="record-button" loading={longBusy} onClick={() => void handleStartLong()}>
              <ImageDown size={18} />
              开始滚动长截图
            </Button>
            <p className="record-hint">
              {longTarget === "region"
                ? longRegion
                  ? longMode === "manual"
                    ? `已框选区域 ${longRegion.region.width}×${longRegion.region.height}；重新框选后自动开始，滚动滚轮即拼接，按 Enter 或“确定”进入编辑`
                    : `将在框选区域 ${longRegion.region.width}×${longRegion.region.height} 内自动滚动并拼接长图`
                  : "请先框选需要滚动截图的屏幕区域"
                : activeLongWindow
                  ? `将在「${activeLongWindow.appName}」中${longMode === "manual" ? "手动滚动并" : "自动滚动并"}拼接为长图`
                  : "开始后主窗口会自动隐藏，右上角悬浮条可随时完成或取消"}
            </p>
          </div>
        </div>
      ) : null}

      {tab === "records" ? (
        <div className="shot-records">
          {records.length === 0 ? (
            <div className="shot-empty">
              <div className="shot-empty-icon">
                <Camera size={26} strokeWidth={1.7} />
              </div>
              <h3>还没有截图</h3>
              <p>截图完成后会自动保存在这里，支持查看、编辑、定位与删除。</p>
              <Button variant="primary" onClick={() => setTab("capture")}>
                <Camera size={15} />
                去截图
              </Button>
            </div>
          ) : (
            <div className="shots-grid">
              {records.map((record) => {
                const selected = selectedIds.has(record.id);
                return (
                <div
                  key={record.id}
                  className={`shot-card ${selectionMode ? "selectable" : ""} ${selected ? "selected" : ""}`}
                >
                  <button
                    type="button"
                    className="shot-thumb-wrap"
                    onClick={() => (selectionMode ? toggleSelect(record.id) : void handleViewRecord(record))}
                    title={selectionMode ? "选择截图" : "查看截图"}
                  >
                    {record.thumbnail ? (
                      <img className="shot-thumb" src={record.thumbnail} alt={record.filename} draggable={false} />
                    ) : (
                      <div className="shot-thumb shot-thumb-placeholder">
                        <Camera size={24} />
                      </div>
                    )}
                    <span className={`shot-kind-badge ${record.kind === "long" ? "long-shot-badge" : ""}`}>
                      {record.kind === "long" ? "长图" : "截图"}
                    </span>
                    {selectionMode ? (
                      <span className={`batch-check ${selected ? "checked" : ""}`} aria-hidden="true">
                        {selected ? <Check size={13} strokeWidth={3} /> : null}
                      </span>
                    ) : (
                      <span className="shot-thumb-hover">
                        <Eye size={15} />
                        查看
                      </span>
                    )}
                  </button>
                  <div className="shot-card-body">
                    <div className="shot-card-name" title={record.filename}>
                      {record.filename}
                    </div>
                    <div className="shot-card-meta">
                      {formatTime(record.createdAt)} · {record.width}×{record.height} · {formatBytes(record.fileSize)}
                    </div>
                    <div className={`shot-card-actions ${selectionMode ? "disabled" : ""}`}>
                      <button type="button" title="编辑标注" onClick={() => void openEditor(record)}>
                        <Pencil size={14} />
                      </button>
                      <button type="button" title="在文件夹中定位" onClick={() => void revealFile(record.id)}>
                        <FolderOpen size={14} />
                      </button>
                      <button type="button" className="danger" title="删除" onClick={() => void deleteRecord(record.id)}>
                        <Trash2 size={14} />
                      </button>
                    </div>
                  </div>
                </div>
                );
              })}
            </div>
          )}
          {recordsLoading ? <div className="shot-record-loading">正在刷新截图记录…</div> : null}
        </div>
      ) : null}
      </div>

      {viewing ? (
        <div
          className="shot-viewer-backdrop"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) closeViewer();
          }}
        >
          <div
            className={`shot-viewer-dialog ${viewerResizing ? "resizing" : ""}`}
            role="dialog"
            aria-modal="true"
            style={
              viewerRect ? { left: viewerRect.x, top: viewerRect.y, width: viewerRect.w, height: viewerRect.h } : undefined
            }
          >
            <div className="shot-viewer-header">
              <div className="shot-viewer-title" title={viewing.filename}>
                {viewing.filename}
              </div>
              <div className="shot-viewer-head-actions">
                <button type="button" className="icon-button" title="关闭" aria-label="关闭" onClick={closeViewer}>
                  <X size={16} />
                </button>
              </div>
            </div>
            <div className="shot-viewer-stage">
              {viewLoading ? (
                <span className="shot-view-loading">正在加载截图…</span>
              ) : viewImage ? (
                <img src={viewImage} alt={viewing.filename} draggable={false} />
              ) : (
                <Camera size={30} strokeWidth={1.6} />
              )}
            </div>
            <div className="shot-viewer-footer">
              <div className="shot-view-meta">
                {viewing.kind === "long" ? "长图" : "截图"} · {formatTime(viewing.createdAt)} · {viewing.width}×{viewing.height} ·{" "}
                {formatBytes(viewing.fileSize)}
              </div>
              <div className="shot-view-actions">
                <Button variant="secondary" size="sm" onClick={() => void revealFile(viewing.id)}>
                  <FolderOpen size={14} />
                  定位文件
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    const target = viewing;
                    closeViewer();
                    void openEditor(target);
                  }}
                >
                  <Pencil size={14} />
                  编辑标注
                </Button>
                <Button variant="primary" size="sm" onClick={closeViewer}>
                  关闭
                </Button>
              </div>
            </div>
            {(["n", "s", "e", "w", "nw", "ne", "sw", "se"] as const).map((direction) => (
              <div
                key={direction}
                className={`shot-viewer-resize ${direction}`}
                onPointerDown={(event) => startViewerResize(direction, event)}
              />
            ))}
          </div>
        </div>
      ) : null}

      <Modal
        open={batchDeleteOpen}
        onClose={() => {
          if (!batchDeleting) setBatchDeleteOpen(false);
        }}
        title="批量删除截图"
      >
        <p className="modal-desc">
          将永久删除选中的 {selectedIds.size} 张截图及其缩略图，此操作无法撤销。
        </p>
        <div className="modal-actions">
          <Button variant="secondary" disabled={batchDeleting} onClick={() => setBatchDeleteOpen(false)}>
            取消
          </Button>
          <Button variant="danger" loading={batchDeleting} onClick={() => void confirmBatchDelete()}>
            <Trash2 size={14} />
            {selectedIds.size > 1 ? `删除 ${selectedIds.size} 张截图` : "删除截图"}
          </Button>
        </div>
      </Modal>
    </div>
  );
}
