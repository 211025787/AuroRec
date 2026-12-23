import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { Check, X } from "lucide-react";
import type { RegionContext, LongMaskContext } from "../../types";
import { cancelRegionSelector, getRegionContext, setPendingRegion, startRegionRecording } from "../../services/capture";
import { confirmLongRegion, confirmScreenshotRegion } from "../../services/screenshot";
import { errorText } from "../../utils/errors";
import { EVENTS } from "../../services/events";
import { LongShotMask } from "../../components/LongShotMask/LongShotMask";
import { TooltipLayer } from "../../components/TooltipLayer/TooltipLayer";

interface CssRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
const HANDLES: Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

type DragState =
  | { kind: "draw"; startX: number; startY: number }
  | { kind: "move"; startX: number; startY: number; origin: CssRect }
  | { kind: "resize"; handle: Handle; startX: number; startY: number; origin: CssRect }
  | null;

const MIN_CSS = 24;

const RATIOS: { label: string; value: number | null }[] = [
  { label: "自由", value: null },
  { label: "16:9", value: 16 / 9 },
  { label: "16:10", value: 16 / 10 },
  { label: "4:3", value: 4 / 3 },
  { label: "1:1", value: 1 },
  { label: "3:2", value: 3 / 2 },
];

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), Math.max(min, max));
}

function buildDrawRect(
  startX: number,
  startY: number,
  curX: number,
  curY: number,
  ratio: number | null,
  vw: number,
  vh: number,
): CssRect {
  const dirX = curX >= startX ? 1 : -1;
  const dirY = curY >= startY ? 1 : -1;
  let w = Math.max(MIN_CSS, Math.abs(curX - startX));
  let h = Math.max(MIN_CSS, Math.abs(curY - startY));
  if (ratio) {
    if (w / h > ratio) h = w / ratio;
    else w = h * ratio;
  }
  const maxW = Math.max(1, dirX > 0 ? vw - startX : startX);
  const maxH = Math.max(1, dirY > 0 ? vh - startY : startY);
  const scale = Math.min(1, maxW / w, maxH / h);
  w *= scale;
  h *= scale;
  const x = dirX > 0 ? startX : startX - w;
  const y = dirY > 0 ? startY : startY - h;
  return { x, y, w, h };
}

function moveRect(origin: CssRect, dx: number, dy: number, vw: number, vh: number): CssRect {
  return {
    x: clamp(origin.x + dx, 0, vw - origin.w),
    y: clamp(origin.y + dy, 0, vh - origin.h),
    w: origin.w,
    h: origin.h,
  };
}

function resizeRect(
  o: CssRect,
  handle: Handle,
  dx: number,
  dy: number,
  ratio: number | null,
  vw: number,
  vh: number,
): CssRect {
  let left = o.x;
  let top = o.y;
  let right = o.x + o.w;
  let bottom = o.y + o.h;
  if (handle.includes("w")) left = clamp(o.x + dx, 0, right - MIN_CSS);
  if (handle.includes("e")) right = clamp(o.x + o.w + dx, left + MIN_CSS, vw);
  if (handle.includes("n")) top = clamp(o.y + dy, 0, bottom - MIN_CSS);
  if (handle.includes("s")) bottom = clamp(o.y + o.h + dy, top + MIN_CSS, vh);
  if (!ratio) {
    return { x: left, y: top, w: right - left, h: bottom - top };
  }
  const hDir = handle.includes("e") ? 1 : handle.includes("w") ? -1 : 0;
  const vDir = handle.includes("s") ? 1 : handle.includes("n") ? -1 : 0;
  let w = right - left;
  let h = bottom - top;
  if (w / h > ratio) w = h * ratio;
  else h = w / ratio;
  const anchorX = hDir === 0 ? o.x + o.w / 2 : hDir > 0 ? o.x : o.x + o.w;
  const anchorY = vDir === 0 ? o.y + o.h / 2 : vDir > 0 ? o.y : o.y + o.h;
  const availW = hDir === 0 ? vw : hDir > 0 ? vw - anchorX : anchorX;
  const availH = vDir === 0 ? vh : vDir > 0 ? vh - anchorY : anchorY;
  let scale = Math.min(1, availW / w, availH / h);
  w *= scale;
  h *= scale;
  if (w < MIN_CSS) {
    w = MIN_CSS;
    h = w / ratio;
  }
  if (h < MIN_CSS) {
    h = MIN_CSS;
    w = h * ratio;
  }
  if (w > availW || h > availH) {
    scale = Math.min(availW / w, availH / h);
    w *= scale;
    h *= scale;
  }
  const x = hDir === 0 ? anchorX - w / 2 : hDir > 0 ? anchorX : anchorX - w;
  const y = vDir === 0 ? anchorY - h / 2 : vDir > 0 ? anchorY : anchorY - h;
  return { x: clamp(x, 0, vw - w), y: clamp(y, 0, vh - h), w, h };
}

/** Fullscreen transparent overlay for selecting a recording region. */
export function RegionSelector() {
  const [ctx, setCtx] = useState<RegionContext | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [viewport, setViewport] = useState({ width: window.innerWidth, height: window.innerHeight });
  const [sel, setSel] = useState<CssRect | null>(null);
  const [ratio, setRatio] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [longMask, setLongMask] = useState<LongMaskContext | null>(null);

  const rootRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<DragState>(null);
  const ratioRef = useRef<number | null>(null);
  ratioRef.current = ratio;
  const selRef = useRef<CssRect | null>(null);
  selRef.current = sel;

  useEffect(() => {
    let cancelled = false;
    getRegionContext()
      .then((value) => {
        if (!cancelled) setCtx(value);
      })
      .catch((err) => {
        if (!cancelled) setLoadError(errorText(err));
      });
    const onResize = () => setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => {
      cancelled = true;
      window.removeEventListener("resize", onResize);
    };
  }, []);

  const sx = ctx ? ctx.monitorWidth / Math.max(1, viewport.width) : 1;
  const sy = ctx ? ctx.monitorHeight / Math.max(1, viewport.height) : 1;

  const cancel = useCallback(() => {
    void cancelRegionSelector().catch(() => {});
  }, []);

  const confirmSelection = useCallback(
    async (target?: CssRect) => {
      const current = target ?? selRef.current;
      if (!current || !ctx || confirming) return;
      const w = Math.max(1, ctx.monitorWidth);
      const h = Math.max(1, ctx.monitorHeight);
      const kx = w / Math.max(1, viewport.width);
      const ky = h / Math.max(1, viewport.height);
      const physX = clamp(Math.round(current.x * kx), 0, w - 16);
      const physY = clamp(Math.round(current.y * ky), 0, h - 16);
      const physW = clamp(Math.round(current.w * kx), 16, w - physX);
      const physH = clamp(Math.round(current.h * ky), 16, h - physY);
      setConfirming(true);
      setError(null);
      try {
        if (ctx.purpose === "screenshot") {
          // Overlay is dismissed by the backend; the editor opens via event.
          await confirmScreenshotRegion({ monitorId: ctx.monitorId, x: physX, y: physY, width: physW, height: physH });
        } else if (ctx.purpose === "longregion") {
          await confirmLongRegion({ monitorId: ctx.monitorId, x: physX, y: physY, width: physW, height: physH });
        } else if (ctx.purpose === "recording") {
          // Release-to-start: selecting the region immediately starts recording
          // and shows the same floating recording toolbar as the shortcut.
          await startRegionRecording({ monitorId: ctx.monitorId, x: physX, y: physY, width: physW, height: physH });
        } else {
          await setPendingRegion({ monitorId: ctx.monitorId, x: physX, y: physY, width: physW, height: physH });
        }
      } catch (err) {
        setError(errorText(err));
        setConfirming(false);
      }
    },
    [ctx, confirming, viewport.width, viewport.height],
  );

  const confirm = useCallback(() => confirmSelection(), [confirmSelection]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const recording = !ctx || ctx.purpose === "recording";
      if (event.key === "Escape") {
        event.preventDefault();
        // Screenshot / long-region selectors are cancelled with right click.
        if (recording) cancel();
      } else if (event.key === "Enter") {
        if (recording) {
          event.preventDefault();
          void confirm();
        } else {
          event.preventDefault();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [cancel, confirm, ctx]);

  const chooseRatio = (value: number | null) => {
    setRatio(value);
    setError(null);
    if (!value) return;
    setSel((current) => {
      if (!current) return current;
      const availW = Math.max(MIN_CSS, viewport.width - current.x);
      const availH = Math.max(MIN_CSS, viewport.height - current.y);
      let w = current.w;
      let h = w / value;
      let scale = Math.min(1, availW / w, availH / h);
      w *= scale;
      h *= scale;
      if (w < MIN_CSS) {
        w = MIN_CSS;
        h = w / value;
      }
      if (h < MIN_CSS) {
        h = MIN_CSS;
        w = h * value;
      }
      if (w > availW || h > availH) {
        scale = Math.min(availW / w, availH / h);
        w *= scale;
        h *= scale;
      }
      return { x: current.x, y: current.y, w, h };
    });
  };

  const setPhysicalSize = (widthPhys?: number, heightPhys?: number) => {
    const current = selRef.current;
    if (!current || !ctx) return;
    const availW = viewport.width - current.x;
    const availH = viewport.height - current.y;
    let w = widthPhys !== undefined ? widthPhys / sx : current.w;
    let h = heightPhys !== undefined ? heightPhys / sy : current.h;
    w = clamp(w, 16 / sx, availW);
    h = clamp(h, 16 / sy, availH);
    if (ratio) {
      if (widthPhys !== undefined) {
        h = w / ratio;
        if (h > availH) {
          h = availH;
          w = h * ratio;
        }
      } else {
        w = h * ratio;
        if (w > availW) {
          w = availW;
          h = w / ratio;
        }
      }
    }
    setSel({ x: current.x, y: current.y, w, h });
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || !ctx) return;
    const target = event.target as HTMLElement;
    if (target.closest(".region-bar") || target.closest(".region-error")) return;
    event.preventDefault();
    rootRef.current?.setPointerCapture(event.pointerId);
    const px = event.clientX;
    const py = event.clientY;
    const handleEl = target.closest("[data-handle]") as HTMLElement | null;
    const handle = handleEl?.dataset.handle as Handle | undefined;
    const current = selRef.current;
    if (handle && current) {
      dragRef.current = { kind: "resize", handle, startX: px, startY: py, origin: current };
      setError(null);
      return;
    }
    if (current && px >= current.x && px <= current.x + current.w && py >= current.y && py <= current.y + current.h) {
      dragRef.current = { kind: "move", startX: px, startY: py, origin: current };
      setError(null);
      return;
    }
    dragRef.current = { kind: "draw", startX: px, startY: py };
    setSel(null);
    setError(null);
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    const px = event.clientX;
    const py = event.clientY;
    const { width: vw, height: vh } = viewport;
    if (drag.kind === "draw") {
      setSel(buildDrawRect(drag.startX, drag.startY, px, py, ratioRef.current, vw, vh));
    } else if (drag.kind === "move") {
      setSel(moveRect(drag.origin, px - drag.startX, py - drag.startY, vw, vh));
    } else {
      setSel(resizeRect(drag.origin, drag.handle, px - drag.startX, py - drag.startY, ratioRef.current, vw, vh));
    }
  };

  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragRef.current) return;
    dragRef.current = null;
    try {
      rootRef.current?.releasePointerCapture(event.pointerId);
    } catch {
      // pointer capture may already be released
    }
    setSel((current) => {
      if (!current) return null;
      if (current.w < MIN_CSS * 0.75 || current.h < MIN_CSS * 0.75) return null;
      // Return a new object so the auto-confirm effect re-runs after pointerup.
      return { ...current };
    });
  };

  const autoConfirmStartedRef = useRef(false);
  useEffect(() => {
    autoConfirmStartedRef.current = false;
  }, [ctx?.monitorId, ctx?.purpose]);

  // Screenshot and long-region selectors proceed immediately when the drag
  // finishes: normal screenshots capture right away, long screenshots start
  // scrolling capture immediately — no confirmation step needed.
  useEffect(() => {
    const pending = listen<LongMaskContext>(EVENTS.screenshotLongMask, (event) => {
      setLongMask(event.payload);
    });
    return () => {
      void pending.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    const autoConfirm = ctx?.purpose === "screenshot" || ctx?.purpose === "longregion" || ctx?.purpose === "recording";
    if (!autoConfirm || !sel || dragRef.current || confirming || autoConfirmStartedRef.current) return;
    autoConfirmStartedRef.current = true;
    void confirmSelection(sel);
  }, [ctx?.purpose, sel, confirming, confirmSelection]);

  if (longMask) {
    return <LongShotMask initialCtx={longMask} hosted />;
  }

  if (loadError) {
    return (
      <div className="region-root" style={{ cursor: "default" }}>
        <div className="region-dim" />
        <div className="region-error">{loadError}</div>
      </div>
    );
  }

  const showRecordBar: boolean = Boolean((window as unknown as { __auroShowRecordBar?: boolean }).__auroShowRecordBar);
  const activeRatioLabel = ratio ? RATIOS.find((item) => item.value === ratio)?.label ?? "" : "";

  return (
    <div
      ref={rootRef}
      className="region-root"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onContextMenu={(event) => {
        event.preventDefault();
        cancel();
      }}
    >
      <TooltipLayer />
      {!sel ? <div className="region-dim" /> : null}

      {!sel ? (
        <div className="region-hint">
          <span>
            {ctx?.purpose === "screenshot"
              ? "拖动鼠标框选截图区域，松开即截图"
              : ctx?.purpose === "longregion"
                ? "拖动鼠标框选长截图区域，松开后直接开始滚动截取"
                : "拖动鼠标框选录制区域，松开后立即开始录制"}
          </span>
          <span style={{ opacity: 0.45 }}>·</span>
          <span>
            {ctx?.purpose === "recording" || !ctx ? (
              <>
                按 <kbd>Esc</kbd> 或右键取消
              </>
            ) : (
              "右键取消"
            )}
          </span>
        </div>
      ) : (
        <>
          {ctx?.purpose === "recording" && showRecordBar ? (
          <div className="region-bar" onPointerDown={(event) => event.stopPropagation()}>
            <div className="region-bar-group">
              {RATIOS.map((item) => (
                <button
                  key={item.label}
                  type="button"
                  className={`ratio-btn ${ratio === item.value ? "active" : ""}`}
                  onClick={() => chooseRatio(item.value)}
                >
                  {item.label}
                </button>
              ))}
            </div>
            <span className="region-bar-divider" />
            <div className="region-size-inputs">
              <SizeInput
                value={Math.round(sel.w * sx)}
                onCommit={(value) => setPhysicalSize(value, undefined)}
                ariaLabel="区域宽度（像素）"
              />
              <span>×</span>
              <SizeInput
                value={Math.round(sel.h * sy)}
                onCommit={(value) => setPhysicalSize(undefined, value)}
                ariaLabel="区域高度（像素）"
              />
              <span>px</span>
            </div>
            <span className="region-bar-divider" />
            <button type="button" className="region-btn cancel" onClick={cancel}>
              <X size={13} />
              取消
            </button>
            <button type="button" className="region-btn confirm" disabled={confirming} onClick={() => void confirm()}>
              <Check size={13} />
              确定
            </button>
          </div>
          ) : null}

          <div
            className="region-selection"
            style={{ left: sel.x, top: sel.y, width: sel.w, height: sel.h }}
          >
            <span className={`region-badge ${sel.y < 48 ? "below" : ""}`}>
              {Math.round(sel.w * sx)} × {Math.round(sel.h * sy)}
              {activeRatioLabel ? ` · ${activeRatioLabel}` : ""}
            </span>
            {HANDLES.map((handle) => (
              <span key={handle} data-handle={handle} className={`region-handle ${handle}`} />
            ))}
          </div>
        </>
      )}

      {error ? <div className="region-error">{error}</div> : null}
    </div>
  );
}

function SizeInput({
  value,
  onCommit,
  ariaLabel,
}: {
  value: number;
  onCommit: (value: number) => void;
  ariaLabel: string;
}) {
  const [text, setText] = useState(String(value));
  const [focused, setFocused] = useState(false);

  useEffect(() => {
    if (!focused) setText(String(value));
  }, [value, focused]);

  const commit = () => {
    const parsed = parseInt(text, 10);
    if (Number.isFinite(parsed) && parsed > 0) onCommit(parsed);
    else setText(String(value));
  };

  return (
    <input
      className="size-input"
      inputMode="numeric"
      aria-label={ariaLabel}
      value={text}
      onPointerDown={(event) => event.stopPropagation()}
      onFocus={(event) => {
        setFocused(true);
        event.currentTarget.select();
      }}
      onChange={(event) => setText(event.target.value.replace(/[^\d]/g, ""))}
      onBlur={() => {
        setFocused(false);
        commit();
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.stopPropagation();
          event.currentTarget.blur();
        } else if (event.key === "Escape") {
          event.stopPropagation();
          setText(String(value));
          event.currentTarget.blur();
        }
      }}
    />
  );
}
