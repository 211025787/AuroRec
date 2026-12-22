import { useCallback, useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { AppWindow, Check, Crop, Monitor, RotateCcw, X } from "lucide-react";
import type { ImmersiveContext, PickableWindow, RegionRect, ScreenshotPickerContext } from "../../types";
import {
  cancelScreenshotPicker,
  getImmersiveState,
  getScreenshotPickerContext,
  pickScreenshot,
  raisePickerWindow,
} from "../../services/screenshot";
import { ImmersiveEditor } from "../ImmersiveEditor/ImmersiveEditor";
import { TooltipLayer } from "../../components/TooltipLayer/TooltipLayer";
import { errorText } from "../../utils/errors";
import { EVENTS } from "../../services/events";

interface CssRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
const HANDLES: Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];
const MIN_REGION = 10;
const DRAG_THRESHOLD = 5;

type DragState =
  | { kind: "click"; startX: number; startY: number; pointerId: number }
  | { kind: "draw"; startX: number; startY: number; pointerId: number }
  | { kind: "move"; startX: number; startY: number; origin: CssRect; pointerId: number }
  | { kind: "resize"; startX: number; startY: number; origin: CssRect; handle: Handle; pointerId: number }
  | null;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), Math.max(min, max));
}

function rectFromPoints(x1: number, y1: number, x2: number, y2: number, vw: number, vh: number): CssRect {
  const left = clamp(Math.min(x1, x2), 0, vw);
  const right = clamp(Math.max(x1, x2), 0, vw);
  const top = clamp(Math.min(y1, y2), 0, vh);
  const bottom = clamp(Math.max(y1, y2), 0, vh);
  return { x: left, y: top, w: Math.max(0, right - left), h: Math.max(0, bottom - top) };
}

function moveRect(origin: CssRect, dx: number, dy: number, vw: number, vh: number): CssRect {
  return {
    x: clamp(origin.x + dx, 0, vw - origin.w),
    y: clamp(origin.y + dy, 0, vh - origin.h),
    w: origin.w,
    h: origin.h,
  };
}

function resizeRect(origin: CssRect, handle: Handle, dx: number, dy: number, vw: number, vh: number): CssRect {
  let left = origin.x;
  let top = origin.y;
  let right = origin.x + origin.w;
  let bottom = origin.y + origin.h;
  if (handle.includes("w")) left = clamp(origin.x + dx, 0, right - MIN_REGION);
  if (handle.includes("e")) right = clamp(origin.x + origin.w + dx, left + MIN_REGION, vw);
  if (handle.includes("n")) top = clamp(origin.y + dy, 0, bottom - MIN_REGION);
  if (handle.includes("s")) bottom = clamp(origin.y + origin.h + dy, top + MIN_REGION, vh);
  return { x: left, y: top, w: right - left, h: bottom - top };
}

function containsPoint(rect: CssRect, x: number, y: number): boolean {
  return x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h;
}

/** Interactive screenshot picker: hover a window and click to capture it,
 *  click desktop for fullscreen, or drag to capture a custom region. */
export function ScreenshotPicker() {
  const [ctx, setCtx] = useState<ScreenshotPickerContext | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [viewport, setViewport] = useState({ width: window.innerWidth, height: window.innerHeight });
  const [hovered, setHovered] = useState<PickableWindow | null>(null);
  const [region, setRegion] = useState<{ css: CssRect; phys: RegionRect } | null>(null);
  const [draft, setDraft] = useState<CssRect | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [editorState, setEditorState] = useState<{ state: ImmersiveContext; image: HTMLImageElement | null } | null>(null);

  const rootRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<DragState>(null);
  const lastClientRef = useRef<{ x: number; y: number } | null>(null);
  const raiseTimerRef = useRef<number | null>(null);
  const pendingRaiseIdRef = useRef<number | null>(null);
  const raisedWindowRef = useRef<number | null>(null);
  const hoveredRef = useRef<PickableWindow | null>(hovered);
  const lastMoveAtRef = useRef<number>(performance.now());
  const busyRef = useRef(false);
  busyRef.current = busy;
  hoveredRef.current = hovered;

  useEffect(() => {
    const onResize = () => setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const scaleX = ctx ? viewport.width / Math.max(1, ctx.monitorWidth) : 1;
  const scaleY = ctx ? viewport.height / Math.max(1, ctx.monitorHeight) : 1;

  const toPhysRect = useCallback(
    (css: CssRect): RegionRect | null => {
      if (!ctx) return null;
      return {
        x: ctx.x + Math.round(css.x / scaleX),
        y: ctx.y + Math.round(css.y / scaleY),
        width: Math.max(1, Math.round(css.w / scaleX)),
        height: Math.max(1, Math.round(css.h / scaleY)),
      };
    },
    [ctx, scaleX, scaleY],
  );

  const toCssRect = useCallback(
    (x: number, y: number, w: number, h: number): CssRect => {
      if (!ctx) return { x: 0, y: 0, w: 0, h: 0 };
      const left = clamp((x - ctx.x) * scaleX, 0, viewport.width);
      const right = clamp((x - ctx.x + w) * scaleX, 0, viewport.width);
      const top = clamp((y - ctx.y) * scaleY, 0, viewport.height);
      const bottom = clamp((y - ctx.y + h) * scaleY, 0, viewport.height);
      return { x: left, y: top, w: Math.max(0, right - left), h: Math.max(0, bottom - top) };
    },
    [ctx, scaleX, scaleY, viewport.width, viewport.height],
  );

  const pickWindowAt = useCallback(
    (clientX: number, clientY: number): PickableWindow | null => {
      if (!ctx) return null;
      const px = ctx.x + clientX / scaleX;
      const py = ctx.y + clientY / scaleY;
      return (
        ctx.windows.find(
          (item) => px >= item.x && px <= item.x + item.width && py >= item.y && py <= item.y + item.height,
        ) ?? null
      );
    },
    [ctx, scaleX, scaleY],
  );

  const cancelPicker = useCallback(() => {
    void cancelScreenshotPicker().catch(() => {});
  }, []);

  const clearRaiseTimer = useCallback(() => {
    if (raiseTimerRef.current !== null) {
      window.clearTimeout(raiseTimerRef.current);
      raiseTimerRef.current = null;
    }
    pendingRaiseIdRef.current = null;
  }, []);

  const scheduleRaise = useCallback(
    (win: PickableWindow | null) => {
      if (!win) {
        clearRaiseTimer();
        pendingRaiseIdRef.current = null;
        raisedWindowRef.current = null;
        return;
      }
      if (busyRef.current || raisedWindowRef.current === win.id) {
        clearRaiseTimer();
        pendingRaiseIdRef.current = null;
        return;
      }
      // Micro-movements inside the same window shouldn't keep resetting the
      // 0.5s hover timer.
      if (pendingRaiseIdRef.current === win.id && raiseTimerRef.current !== null) return;
      clearRaiseTimer();
      pendingRaiseIdRef.current = win.id;
      raiseTimerRef.current = window.setTimeout(() => {
        raiseTimerRef.current = null;
        pendingRaiseIdRef.current = null;
        if (busyRef.current) return;
        raisePickerWindow(win.id)
          .then(() => {
            raisedWindowRef.current = win.id;
          })
          .catch(() => {});
      }, 500);
    },
    [clearRaiseTimer],
  );

  const loadPickerContext = useCallback(async () => {
    try {
      const value = await getScreenshotPickerContext();
      dragRef.current = null;
      setLoadError(null);
      setError(null);
      setBusy(false);
      setEditorState(null);
      setRegion(null);
      setDraft(null);
      raisedWindowRef.current = null;
      lastMoveAtRef.current = performance.now();
      clearRaiseTimer();
      setCtx(value);
      if (value.cursorX != null && value.cursorY != null) {
        const sx = window.innerWidth / Math.max(1, value.monitorWidth);
        const sy = window.innerHeight / Math.max(1, value.monitorHeight);
        const clientX = (value.cursorX - value.x) * sx;
        const clientY = (value.cursorY - value.y) * sy;
        lastClientRef.current = { x: clientX, y: clientY };
        const win =
          value.windows.find(
            (item) =>
              value.cursorX! >= item.x &&
              value.cursorX! <= item.x + item.width &&
              value.cursorY! >= item.y &&
              value.cursorY! <= item.y + item.height,
          ) ?? null;
        setHovered(win);
      } else {
        setHovered(null);
      }
    } catch (err) {
      setLoadError(errorText(err));
    }
  }, [clearRaiseTimer]);

  useEffect(() => {
    void loadPickerContext();
    const openPending = listen(EVENTS.screenshotPickerOpen, () => {
      void loadPickerContext();
    });
    const resetPending = listen(EVENTS.screenshotPickerReset, () => {
      clearRaiseTimer();
      dragRef.current = null;
      raisedWindowRef.current = null;
      setCtx(null);
      setHovered(null);
      setRegion(null);
      setDraft(null);
      setError(null);
      setLoadError(null);
      setBusy(false);
      setEditorState(null);
    });
    const editorPending = listen(EVENTS.screenshotImmersiveOpen, () => {
      // The backend reuses this already-visible window as the immersive editor.
      // Decode the captured image first so the frame stays identical and the
      // editor (with its toolbar) can animate in smoothly once ready.
      getImmersiveState()
        .then((state) => {
          if (!state) return;
          const img = new Image();
          img.onload = () => setEditorState({ state, image: img });
          img.onerror = () => setEditorState({ state, image: null });
          img.src = state.imageData;
        })
        .catch(() => {});
    });
    const immersiveResetPending = listen(EVENTS.screenshotImmersiveReset, () => {
      setEditorState(null);
    });
    return () => {
      clearRaiseTimer();
      void openPending.then((unlisten) => unlisten());
      void resetPending.then((unlisten) => unlisten());
      void editorPending.then((unlisten) => unlisten());
      void immersiveResetPending.then((unlisten) => unlisten());
    };
  }, [clearRaiseTimer, loadPickerContext]);

  useEffect(() => {
    if (!ctx) return;
    scheduleRaise(hovered);
    return () => clearRaiseTimer();
  }, [ctx, hovered, scheduleRaise, clearRaiseTimer]);

  // Reliable hover-raise loop: 0.5s after the pointer stops moving on a
  // window, raise that window above all other windows.
  useEffect(() => {
    if (!ctx) return;
    const timer = window.setInterval(() => {
      if (busyRef.current) return;
      const win = hoveredRef.current;
      if (!win) {
        raisedWindowRef.current = null;
        return;
      }
      if (raisedWindowRef.current === win.id) return;
      if (performance.now() - lastMoveAtRef.current >= 500) {
        raisedWindowRef.current = win.id;
        void raisePickerWindow(win.id).catch(() => {});
      }
    }, 80);
    return () => window.clearInterval(timer);
  }, [ctx]);

  const captureHover = useCallback(
    async (win: PickableWindow | null) => {
      if (!ctx || busy) return;
      setBusy(true);
      setError(null);
      try {
        if (win) {
          await pickScreenshot({
            windowId: win.id,
            monitorId: ctx.monitorId,
            delaySecs: ctx.delaySecs,
            includeCursor: ctx.includeCursor,
          });
        } else {
          await pickScreenshot({
            monitorId: ctx.monitorId,
            delaySecs: ctx.delaySecs,
            includeCursor: ctx.includeCursor,
          });
        }
      } catch (err) {
        setError(errorText(err));
        setBusy(false);
      }
    },
    [ctx, busy],
  );

  const captureRegion = useCallback(async () => {
    if (!ctx || !region || busy) return;
    setBusy(true);
    setError(null);
    try {
      await pickScreenshot({
        region: region.phys,
        monitorId: ctx.monitorId,
        delaySecs: ctx.delaySecs,
        includeCursor: ctx.includeCursor,
      });
    } catch (err) {
      setError(errorText(err));
      setBusy(false);
    }
  }, [ctx, region, busy]);

  const captureRegionPhys = useCallback(
    async (phys: RegionRect) => {
      if (!ctx || busy) return;
      setBusy(true);
      setError(null);
      try {
        await pickScreenshot({
          region: phys,
          monitorId: ctx.monitorId,
          delaySecs: ctx.delaySecs,
          includeCursor: ctx.includeCursor,
        });
      } catch (err) {
        setError(errorText(err));
        setBusy(false);
      }
    },
    [ctx, busy],
  );

  const updateHover = (clientX: number, clientY: number): PickableWindow | null => {
    const win = pickWindowAt(clientX, clientY);
    setHovered((previous) => (previous?.id === win?.id ? previous : win));
    return win;
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || !ctx || busy) return;
    const target = event.target as HTMLElement;
    if (target.closest(".shot-pick-actions") || target.closest(".shot-pick-hint")) return;
    event.preventDefault();
    clearRaiseTimer();
    const px = event.clientX;
    const py = event.clientY;
    rootRef.current?.setPointerCapture(event.pointerId);
    setError(null);
    if (region) {
      const handleEl = target.closest("[data-handle]") as HTMLElement | null;
      const handle = handleEl?.dataset.handle as Handle | undefined;
      if (handle) {
        dragRef.current = { kind: "resize", startX: px, startY: py, origin: region.css, handle, pointerId: event.pointerId };
        return;
      }
      if (containsPoint(region.css, px, py)) {
        dragRef.current = { kind: "move", startX: px, startY: py, origin: region.css, pointerId: event.pointerId };
        return;
      }
      // Click outside the existing region returns to hover mode and may start a new selection.
      setRegion(null);
      setDraft(null);
    }
    dragRef.current = { kind: "click", startX: px, startY: py, pointerId: event.pointerId };
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    const px = event.clientX;
    const py = event.clientY;
    lastClientRef.current = { x: px, y: py };
    lastMoveAtRef.current = performance.now();
    if (!drag) {
      if (!region) {
        const win = updateHover(px, py);
        scheduleRaise(win);
      }
      return;
    }
    clearRaiseTimer();
    if (drag.kind === "click" || drag.kind === "draw") {
      if (drag.kind === "click" && Math.hypot(px - drag.startX, py - drag.startY) <= DRAG_THRESHOLD) return;
      if (drag.kind === "click") {
        dragRef.current = { kind: "draw", startX: drag.startX, startY: drag.startY, pointerId: drag.pointerId };
      }
      setDraft(rectFromPoints(drag.startX, drag.startY, px, py, viewport.width, viewport.height));
      return;
    }
    const dx = px - drag.startX;
    const dy = py - drag.startY;
    let next: CssRect;
    if (drag.kind === "move") {
      next = moveRect(drag.origin, dx, dy, viewport.width, viewport.height);
    } else {
      next = resizeRect(drag.origin, drag.handle, dx, dy, viewport.width, viewport.height);
    }
    const phys = toPhysRect(next);
    if (phys) setRegion({ css: next, phys });
  };

  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    clearRaiseTimer();
    const drag = dragRef.current;
    if (!drag) return;
    dragRef.current = null;
    try {
      rootRef.current?.releasePointerCapture(event.pointerId);
    } catch {
      // ignore
    }
    if (drag.kind === "click") {
      const win = pickWindowAt(event.clientX, event.clientY);
      void captureHover(win);
      return;
    }
    if (drag.kind === "draw") {
      const finalCss = rectFromPoints(
        drag.startX,
        drag.startY,
        event.clientX,
        event.clientY,
        viewport.width,
        viewport.height,
      );
      const phys = toPhysRect(finalCss);
      setDraft(null);
      if (finalCss.w >= MIN_REGION && finalCss.h >= MIN_REGION && phys) {
        // Keep the selection frame on screen while capturing — the editor will
        // take over the exact same frame and animate its UI in from below.
        setRegion({ css: finalCss, phys });
        // Release-to-capture: no confirmation step.
        void captureRegionPhys(phys);
      }
    }
  };

  const onPointerCancel = (event: ReactPointerEvent<HTMLDivElement>) => {
    clearRaiseTimer();
    if (!dragRef.current) return;
    dragRef.current = null;
    setDraft(null);
    try {
      rootRef.current?.releasePointerCapture(event.pointerId);
    } catch {
      // ignore
    }
  };

  const onDoubleClick = (event: React.MouseEvent<HTMLDivElement>) => {
    if (region && containsPoint(region.css, event.clientX, event.clientY)) {
      void captureRegion();
    }
  };

  if (editorState) {
    return <ImmersiveEditor initialState={editorState.state} initialImage={editorState.image} />;
  }
  if (loadError) {
    return (
      <div className="shot-picker-root" style={{ cursor: "default" }}>
        <div className="shot-pick-error">{loadError}</div>
      </div>
    );
  }
  if (!ctx) {
    return <div className="shot-picker-root loading" />;
  }

  const fullscreenCss: CssRect = { x: 0, y: 0, w: viewport.width, h: viewport.height };
  const hoverCss = hovered
    ? toCssRect(hovered.x, hovered.y, hovered.width, hovered.height)
    : fullscreenCss;
  const selectionCss = region ? region.css : draft ? draft : hoverCss;
  const isWindowHover = !region && !draft && hovered != null;
  const isFullscreenHover = !region && !draft && hovered == null;
  const showHandles = region != null;
  const badgePhysical = region
    ? { w: region.phys.width, h: region.phys.height }
    : hovered
      ? { w: hovered.width, h: hovered.height }
      : { w: ctx.monitorWidth, h: ctx.monitorHeight };

  return (
    <div
      ref={rootRef}
      className={`shot-picker-root ${busy ? "busy" : ""}`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerCancel}
      onDoubleClick={onDoubleClick}
      onContextMenu={(event) => {
        event.preventDefault();
        if (!busy) cancelPicker();
      }}
    >
      <TooltipLayer />
      {selectionCss.w > 0 && selectionCss.h > 0 ? (
        <>
          <div
            className="shot-pick-dim"
            style={{ left: 0, top: 0, width: viewport.width, height: Math.max(0, selectionCss.y) }}
          />
          <div
            className="shot-pick-dim"
            style={{
              left: 0,
              top: selectionCss.y + selectionCss.h,
              width: viewport.width,
              height: Math.max(0, viewport.height - selectionCss.y - selectionCss.h),
            }}
          />
          <div
            className="shot-pick-dim"
            style={{ left: 0, top: selectionCss.y, width: Math.max(0, selectionCss.x), height: selectionCss.h }}
          />
          <div
            className="shot-pick-dim"
            style={{
              left: selectionCss.x + selectionCss.w,
              top: selectionCss.y,
              width: Math.max(0, viewport.width - selectionCss.x - selectionCss.w),
              height: selectionCss.h,
            }}
          />
          <div
            className={`shot-pick-selection ${isFullscreenHover ? "fullscreen" : ""}`}
            style={{ left: selectionCss.x, top: selectionCss.y, width: selectionCss.w, height: selectionCss.h }}
          >
            {showHandles
              ? HANDLES.map((handle) => (
                  <span key={handle} data-handle={handle} className={`shot-pick-handle ${handle}`} />
                ))
              : null}
            <span className={`shot-pick-badge ${selectionCss.y < 44 ? "below" : ""}`}>
              {draft || region ? (
                <Crop size={14} />
              ) : isFullscreenHover ? (
                <Monitor size={14} />
              ) : hovered ? (
                hovered.icon ? (
                  <img className="shot-pick-app-icon" src={hovered.icon} alt="" draggable={false} />
                ) : (
                  <AppWindow size={14} />
                )
              ) : null}
              <span className="shot-pick-badge-name">
                {draft || region ? "框选区域" : isFullscreenHover ? "整个屏幕" : hovered?.appName ?? ""}
              </span>
              <span className="shot-pick-badge-size">
                {badgePhysical.w} × {badgePhysical.h}
              </span>
            </span>
            {region && !busy ? (
              <div
                className={`shot-pick-actions ${selectionCss.y < 56 ? "below" : ""}`}
                onPointerDown={(event) => event.stopPropagation()}
                onClick={(event) => event.stopPropagation()}
              >
                <button
                  type="button"
                  className="shot-pick-action"
                  title="重新选择"
                  onPointerDown={(event) => event.stopPropagation()}
                  onClick={() => setRegion(null)}
                >
                  <RotateCcw size={13} />
                  重选
                </button>
                <button
                  type="button"
                  className="shot-pick-action primary"
                  onPointerDown={(event) => event.stopPropagation()}
                  onClick={() => void captureRegion()}
                >
                  <Check size={13} />
                  确定截图
                </button>
              </div>
            ) : null}
          </div>
        </>
      ) : null}

      <div className="shot-pick-hint">
        <span>{isFullscreenHover ? "当前：全屏截图（移动到窗口上方可选中窗口）" : "左键点击截图当前窗口"}</span>
        <span className="shot-pick-hint-dot">·</span>
        <span>按住拖动框选区域，松开即截图</span>
        <span className="shot-pick-hint-dot">·</span>
        <span>悬停 0.5 秒置顶窗口</span>
        <span className="shot-pick-hint-dot">·</span>
        <span>鼠标右键取消</span>
      </div>

      {isWindowHover && hovered ? <div className="shot-pick-hint window-title">{hovered.title}</div> : null}
      {error ? (
        <div className="shot-pick-error">
          <X size={14} />
          {error}
        </div>
      ) : null}
    </div>
  );
}
