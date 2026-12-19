import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { LongMaskContext } from "../../types";
import { getLongMaskContext, markLongMaskReady } from "../../services/screenshot";
import { EVENTS } from "../../services/events";

/** Click-through fullscreen overlay shown during a region long screenshot:
 *  everything outside the framed region is dimmed while the region itself
 *  stays clear so the user can scroll and watch the live content. */
export function LongShotMask({ initialCtx = null }: { initialCtx?: LongMaskContext | null }) {
  const [ctx, setCtx] = useState<LongMaskContext | null>(initialCtx ?? null);
  const [viewport, setViewport] = useState({ width: window.innerWidth, height: window.innerHeight });

  useEffect(() => {
    let cancelled = false;
    if (!initialCtx) {
      getLongMaskContext()
        .then((value) => {
          if (!cancelled) setCtx(value);
        })
        .catch(() => {});
    }
    const pending = listen<LongMaskContext>(EVENTS.screenshotLongMask, (event) => {
      if (!cancelled) setCtx(event.payload);
    });
    const onResize = () => setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => {
      cancelled = true;
      window.removeEventListener("resize", onResize);
      void pending.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (!ctx) return;
    let cancelled = false;
    let raf1 = 0;
    let raf2 = 0;
    let timer = 0;
    const notify = () => {
      if (!cancelled) void markLongMaskReady().catch(() => {});
    };
    raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(notify);
    });
    timer = window.setTimeout(notify, 120);
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
      window.clearTimeout(timer);
    };
  }, [ctx]);

  if (!ctx) {
    return <div className="long-mask-root" />;
  }

  const sx = viewport.width / Math.max(1, ctx.monitorWidth);
  const sy = viewport.height / Math.max(1, ctx.monitorHeight);
  const left = Math.min(viewport.width, Math.max(0, (ctx.regionX - ctx.x) * sx));
  const top = Math.min(viewport.height, Math.max(0, (ctx.regionY - ctx.y) * sy));
  const right = Math.min(viewport.width, Math.max(left, (ctx.regionX - ctx.x + ctx.regionWidth) * sx));
  const bottom = Math.min(viewport.height, Math.max(top, (ctx.regionY - ctx.y + ctx.regionHeight) * sy));
  const width = right - left;
  const height = bottom - top;

  return (
    <div className="long-mask-root">
      <div className="long-mask-dim" style={{ left: 0, top: 0, width: viewport.width, height: top }} />
      <div
        className="long-mask-dim"
        style={{ left: 0, top: bottom, width: viewport.width, height: Math.max(0, viewport.height - bottom) }}
      />
      <div
        className="long-mask-dim"
        style={{ left: 0, top, width: left, height }}
      />
      <div
        className="long-mask-dim"
        style={{ left: right, top, width: Math.max(0, viewport.width - right), height }}
      />
      <div className="long-mask-selection" style={{ left, top, width, height }}>
        <span className={`long-mask-badge ${top < 48 ? "below" : ""}`}>
          滚动截取区域 · {ctx.regionWidth} × {ctx.regionHeight}
        </span>
      </div>
    </div>
  );
}
