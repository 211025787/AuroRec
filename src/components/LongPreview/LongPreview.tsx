import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { LongPreviewEvent } from "../../types";
import { EVENTS } from "../../services/events";
import { getLongPreviewState } from "../../services/screenshot";

/** Live preview panel on the right side while a region long screenshot is capturing. */
export function LongPreview() {
  const [preview, setPreview] = useState<LongPreviewEvent | null>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let active = true;
    getLongPreviewState()
      .then((value) => {
        if (active && value) setPreview(value);
      })
      .catch(() => {});
    const pending = listen<LongPreviewEvent>(EVENTS.screenshotLongPreview, (event) => {
      setPreview(event.payload);
    });
    return () => {
      active = false;
      void pending.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (!preview) return;
    const id = requestAnimationFrame(() => {
      const el = scrollerRef.current;
      if (el) el.scrollTop = el.scrollHeight;
    });
    return () => cancelAnimationFrame(id);
  }, [preview]);

  return (
    <div className="long-preview-root">
      {preview ? (
        <div className="long-preview-panel">
          <div className="long-preview-header">
            <span className="long-preview-title">实时预览</span>
            <span className="long-preview-meta">
              第 {preview.step} 屏 · 高 {preview.height}px
            </span>
          </div>
          <div className="long-preview-scroll" ref={scrollerRef}>
            <img className="long-preview-image" src={preview.dataUrl} alt="长截图实时预览" draggable={false} />
          </div>
          <div className="long-preview-footer">在选区内向下滚动鼠标滚轮继续拼接</div>
        </div>
      ) : (
        <div className="long-preview-panel empty">
          <span className="long-preview-title">实时预览</span>
          <span className="long-preview-empty-text">准备中…</span>
        </div>
      )}
    </div>
  );
}
