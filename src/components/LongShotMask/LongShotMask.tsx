import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { LongMaskContext } from "../../types";
import { getLongMaskContext, markLongMaskReady } from "../../services/screenshot";
import { LongPreview } from "../LongPreview/LongPreview";
import { ShotOverlay } from "../ShotOverlay/ShotOverlay";
import { EVENTS } from "../../services/events";

/** Click-through fullscreen overlay shown during a region long screenshot:
 *  everything outside the framed region is dimmed while the region itself
 *  stays clear so the user can scroll and watch the live content. */
export function LongShotMask({ initialCtx = null, hosted = false }: { initialCtx?: LongMaskContext | null; hosted?: boolean }) {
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

  const previewWidth = 236;
  const previewHeight = Math.min(500, Math.max(160, viewport.height - 16));
  const previewGap = 12;
  const previewEdge = 8;
  // Pick the side with more free space so the live preview never blocks the
  // selected content (e.g. near the right edge it flips to the left side).
  const previewRightSpace = viewport.width - right - previewGap - previewEdge;
  const previewLeftSpace = left - previewGap - previewEdge;
  const previewRightFits = previewRightSpace >= previewWidth;
  const previewLeftFits = previewLeftSpace >= previewWidth;
  const previewPreferLeft = previewLeftSpace > previewRightSpace;
  let previewOnLeft: boolean;
  if (previewPreferLeft) {
    previewOnLeft = previewLeftFits || !previewRightFits;
  } else {
    previewOnLeft = !previewRightFits && previewLeftFits;
  }
  let previewLeft = previewOnLeft ? left - previewGap - previewWidth : right + previewGap;
  if (previewOnLeft && !previewLeftFits) previewLeft = previewEdge;
  if (!previewOnLeft && !previewRightFits) previewLeft = viewport.width - previewWidth - previewEdge;
  previewLeft = Math.min(Math.max(previewLeft, previewEdge), Math.max(previewEdge, viewport.width - previewWidth - previewEdge));
  let previewTop = top + height / 2 - previewHeight / 2;
  previewTop = Math.min(Math.max(previewTop, 8), Math.max(8, viewport.height - previewHeight - 8));

  return (
    <div className={`long-mask-root ${hosted ? "hosted" : ""}`}>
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
      {hosted ? (
        <>
          <div className="long-mask-status">
            <ShotOverlay />
          </div>
          <div
            className={`long-mask-preview ${previewOnLeft ? "on-left" : "on-right"}`}
            style={{ left: previewLeft, top: previewTop, width: previewWidth, height: previewHeight }}
          >
            <LongPreview />
          </div>
        </>
      ) : null}
    </div>
  );
}
