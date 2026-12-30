import { useEffect, useRef, useState } from "react";
import {
  ArrowUpRight,
  ChevronDown,
  Eraser,
  Pause,
  Pencil,
  Play,
  Square,
  Trash2,
  Type,
  Undo2,
} from "lucide-react";
import { useRecordingStore } from "../../stores/recordingStore";
import { startRecordingSync } from "../../services/sync";
import { formatDuration } from "../../utils/format";
import {
  annotationCommand,
  setAnnotationState,
  setToolbarContentWidth,
  setToolbarExpanded,
  type AnnotationTool,
} from "../../services/annotation";

const TOOLS: { id: AnnotationTool; label: string; icon: typeof Square }[] = [
  { id: "rect", label: "框选", icon: Square },
  { id: "pen", label: "画笔", icon: Pencil },
  { id: "arrow", label: "箭头", icon: ArrowUpRight },
  { id: "text", label: "文字", icon: Type },
  { id: "eraser", label: "橡皮擦", icon: Eraser },
];

const COLORS = ["#ff453a", "#ffd60a", "#0a84ff", "#ffffff"];

/** Floating capsule control bar shown while recording (separate always-on-top window). */
export function RecordingToolbar() {
  const view = useRecordingStore((state) => state.view);
  const pause = useRecordingStore((state) => state.pause);
  const resume = useRecordingStore((state) => state.resume);
  const stop = useRecordingStore((state) => state.stop);

  const [expanded, setExpanded] = useState(false);
  const [tool, setTool] = useState<AnnotationTool>("pen");
  const [color, setColor] = useState("#ff453a");
  const capsuleRef = useRef<HTMLDivElement>(null);

  const paused = view.state === "paused";
  const starting = view.state === "preparing";

  useEffect(() => {
    void startRecordingSync();
    return () => {
      void setAnnotationState(false, null, null).catch(() => {});
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    const report = () => {
      if (cancelled) return;
      const width = capsuleRef.current?.getBoundingClientRect().width ?? 0;
      if (width > 0) void setToolbarContentWidth(width).catch(() => {});
    };
    const raf = requestAnimationFrame(report);
    const timers = [window.setTimeout(report, 130), window.setTimeout(report, 280)];
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
      timers.forEach((timer) => window.clearTimeout(timer));
    };
  }, [expanded, paused, starting]);

  const toggleExpanded = () => {
    const next = !expanded;
    setExpanded(next);
    void setToolbarExpanded(next).catch(() => {});
    if (next) {
      void setAnnotationState(true, tool, color).catch(() => {});
    } else {
      void setAnnotationState(false, null, null).catch(() => {});
    }
  };

  const chooseTool = (next: AnnotationTool) => {
    setTool(next);
    void setAnnotationState(true, next, color).catch(() => {});
  };

  const chooseColor = (next: string) => {
    setColor(next);
    void setAnnotationState(true, tool, next).catch(() => {});
  };

  return (
    <div className="toolbar-root">
      <div
        ref={capsuleRef}
        className={`toolbar-capsule ${expanded ? "expanded" : ""}`}
        data-tauri-drag-region
      >
        <div className="toolbar-dot-wrap" data-tauri-drag-region>
          <span className={`toolbar-dot ${paused || starting ? "paused" : "live"}`} />
        </div>
        <div className="toolbar-time tabular" data-tauri-drag-region>
          {formatDuration(view.duration)}
        </div>
        {paused ? <span className="toolbar-badge">已暂停</span> : starting ? <span className="toolbar-badge">准备中</span> : null}
        <div className="toolbar-spacer" data-tauri-drag-region />
        <div
          className="toolbar-tools"
          aria-hidden={!expanded}
          onMouseDown={(event) => event.stopPropagation()}
        >
          {TOOLS.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                type="button"
                className={`toolbar-tool-btn ${tool === item.id ? "active" : ""}`}
                title={item.label}
                aria-label={item.label}
                aria-pressed={tool === item.id}
                tabIndex={expanded ? 0 : -1}
                onClick={() => chooseTool(item.id)}
              >
                <Icon size={13} strokeWidth={2} />
              </button>
            );
          })}
          <span className="toolbar-divider" />
          <div className="toolbar-colors">
            {COLORS.map((swatch) => (
              <button
                key={swatch}
                type="button"
                className={`toolbar-color ${color.toLowerCase() === swatch ? "active" : ""}`}
                style={{ background: swatch }}
                title={`标注颜色 ${swatch}`}
                aria-label={`标注颜色 ${swatch}`}
                tabIndex={expanded ? 0 : -1}
                onClick={() => chooseColor(swatch)}
              />
            ))}
          </div>
          <span className="toolbar-divider" />
          <button
            type="button"
            className="toolbar-tool-btn"
            title="撤销"
            aria-label="撤销标注"
            tabIndex={expanded ? 0 : -1}
            onClick={() => void annotationCommand("undo").catch(() => {})}
          >
            <Undo2 size={13} strokeWidth={2} />
          </button>
          <button
            type="button"
            className="toolbar-tool-btn"
            title="清空标注"
            aria-label="清空标注"
            tabIndex={expanded ? 0 : -1}
            onClick={() => void annotationCommand("clear").catch(() => {})}
          >
            <Trash2 size={13} strokeWidth={2} />
          </button>
        </div>
        <button
          type="button"
          className={`toolbar-btn annotation-toggle ${expanded ? "active" : ""}`}
          title={expanded ? "收起标注工具栏" : "展开标注工具栏"}
          aria-label="屏幕标注"
          aria-expanded={expanded}
          disabled={starting}
          onClick={toggleExpanded}
        >
          {expanded ? <ChevronDown size={13} /> : <Pencil size={12} />}
        </button>
        <button
          type="button"
          className="toolbar-btn"
          title={paused ? "恢复录制" : "暂停录制"}
          disabled={starting}
          onClick={() => void (paused ? resume() : pause())}
        >
          {paused ? <Play size={11} fill="currentColor" /> : <Pause size={11} fill="currentColor" />}
        </button>
        <button type="button" className="toolbar-btn stop" title="停止录制" onClick={() => void stop()}>
          <Square size={9} fill="currentColor" />
        </button>
      </div>
    </div>
  );
}
