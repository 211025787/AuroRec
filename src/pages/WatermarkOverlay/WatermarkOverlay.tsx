import { useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { RotateCw } from "lucide-react";
import {
  getWatermarkContext,
  saveWatermarkGeometry,
  setWatermarkInteractive,
  updateWatermarkRotation,
  type WatermarkContext,
} from "../../services/watermark";

/** Frameless floating watermark (text / drawing / image) shown live on the
 *  desktop whenever watermark is enabled. Drag to move; hover and drag the blue
 *  handle to rotate. */
export function WatermarkOverlay() {
  const winRef = useRef(getCurrentWindow());
  const [ctx, setCtx] = useState<WatermarkContext | null>(null);
  const [rotation, setRotation] = useState(0);
  const rotationRef = useRef(0);
  const rotateDragRef = useRef<{ pointerId: number; lastSent: number } | null>(null);
  const saveTimerRef = useRef<number | null>(null);

  useEffect(() => {
    let cancelled = false;
    const apply = (value: WatermarkContext) => {
      if (cancelled) return;
      setCtx(value);
      setRotation(value.rotation);
      rotationRef.current = value.rotation;
    };
    getWatermarkContext()
      .then(apply)
      .catch(() => {});
    const pending = listen<WatermarkContext>("watermark://update", (event) => {
      apply(event.payload);
    });
    return () => {
      cancelled = true;
      void pending.then((unlisten) => unlisten());
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    const win = winRef.current;
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const scheduleSave = () => {
      if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = window.setTimeout(() => {
        saveTimerRef.current = null;
        if (!disposed) void saveWatermarkGeometry(rotationRef.current).catch(() => {});
      }, 180);
    };
    win.onMoved(() => {
      if (!disposed) scheduleSave();
    })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      if (unlisten) unlisten();
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
    };
  }, []);

  const onBodyPointerDown = async (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest(".watermark-rotate-handle")) return;
    event.preventDefault();
    event.stopPropagation();
    void setWatermarkInteractive(true).catch(() => {});
    try {
      await winRef.current.startDragging();
    } catch {
      // ignore
    }
    void setWatermarkInteractive(false).catch(() => {});
    void saveWatermarkGeometry(rotationRef.current).catch(() => {});
  };

  const onRotatePointerDown = (event: ReactPointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    void setWatermarkInteractive(true).catch(() => {});
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // ignore
    }
    rotateDragRef.current = { pointerId: event.pointerId, lastSent: 0 };
  };

  const onRotatePointerMove = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const drag = rotateDragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    const cx = window.innerWidth / 2;
    const cy = window.innerHeight / 2;
    let angle = (Math.atan2(event.clientY - cy, event.clientX - cx) * 180) / Math.PI + 90;
    if (angle > 180) angle -= 360;
    if (angle <= -180) angle += 360;
    rotationRef.current = angle;
    setRotation(angle);
    const now = performance.now();
    if (now - drag.lastSent > 32) {
      drag.lastSent = now;
      void updateWatermarkRotation(angle).catch(() => {});
    }
  };

  const finishRotate = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const drag = rotateDragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    rotateDragRef.current = null;
    try {
      event.currentTarget.releasePointerCapture(event.pointerId);
    } catch {
      // ignore
    }
    void updateWatermarkRotation(rotationRef.current).catch(() => {});
    void saveWatermarkGeometry(rotationRef.current).catch(() => {});
    void setWatermarkInteractive(false).catch(() => {});
  };

  if (!ctx) return <div className="watermark-overlay-root" />;
  const isText = ctx.watermarkType === "text";
  const hasImage = ctx.watermarkType !== "text" && !!ctx.image;
  return (
    <div className="watermark-overlay-root">
      <div
        className={`watermark-stage type-${ctx.watermarkType}`}
        style={{ transform: `rotate(${rotation}deg)` }}
        onPointerDown={(event) => void onBodyPointerDown(event)}
      >
        {isText ? (
          <span
            className="watermark-text"
            style={{
              color: ctx.color,
              opacity: ctx.opacity,
              fontFamily: ctx.font,
              fontSize: `${Math.max(8, ctx.fontSize)}px`,
            }}
          >
            {ctx.text.trim() || "AuroRec"}
          </span>
        ) : hasImage ? (
          <img
            className="watermark-image"
            src={ctx.image}
            alt="水印"
            draggable={false}
            style={{
              width: `${Math.max(32, ctx.imageWidth || 200)}px`,
              height: `${Math.max(24, ctx.imageHeight || 80)}px`,
              opacity: ctx.opacity,
            }}
          />
        ) : (
          <span className="watermark-placeholder" style={{ opacity: Math.max(0.45, ctx.opacity) }}>
            {ctx.watermarkType === "draw" ? "手绘水印" : "图片水印"}
          </span>
        )}
        <button
          type="button"
          className="watermark-rotate-handle"
          title="拖动旋转水印"
          aria-label="拖动旋转水印"
          onPointerDown={onRotatePointerDown}
          onPointerMove={onRotatePointerMove}
          onPointerUp={finishRotate}
          onPointerCancel={finishRotate}
        >
          <RotateCw size={13} strokeWidth={2.2} />
        </button>
      </div>
    </div>
  );
}
