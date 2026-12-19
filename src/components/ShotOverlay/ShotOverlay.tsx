import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Check, X, ChevronDown } from "lucide-react";
import type { ScreenshotOverlayEvent } from "../../types";
import { EVENTS } from "../../services/events";
import { getOverlayState } from "../../services/screenshot";
import { longScreenshotAction } from "../../services/screenshot";

/** Floating status pill for delay countdowns and scrolling long-screenshot progress. */
export function ShotOverlay() {
  const [state, setState] = useState<ScreenshotOverlayEvent | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    getOverlayState()
      .then((value) => {
        if (active && value) setState(value);
      })
      .catch(() => {});
    const pending = listen<ScreenshotOverlayEvent>(EVENTS.screenshotOverlay, (event) => {
      setBusy(false);
      setState(event.payload);
    });
    const resetPending = listen(EVENTS.screenshotOverlayReset, () => {
      setBusy(false);
      setState(null);
    });
    return () => {
      active = false;
      void pending.then((unlisten) => unlisten());
      void resetPending.then((unlisten) => unlisten());
    };
  }, []);

  const trigger = async (action: "next" | "finish" | "cancel") => {
    if (busy) return;
    setBusy(true);
    try {
      await longScreenshotAction(action);
    } catch {
      setBusy(false);
    }
  };

  if (!state) {
    return <div className="shot-overlay-root" />;
  }

  if (state.kind === "countdown") {
    return (
      <div className="shot-overlay-root">
        <div className="shot-overlay-pill countdown">
          <span className="shot-countdown-number">{state.seconds ?? 0}</span>
          <span className="shot-countdown-label">秒后截图</span>
        </div>
      </div>
    );
  }

  const manual = state.mode === "manual";
  const autoCapture = state.autoCapture === true;
  return (
    <div className="shot-overlay-root">
      <div className="shot-overlay-pill">
        <span className="shot-overlay-spinner" aria-hidden="true" />
        <div className="shot-overlay-text">
          <span className="shot-overlay-title">
            滚动长截图 {state.step ? `· 第 ${state.step} 屏` : ""}
            {state.height ? ` · 高 ${state.height}px` : ""}
          </span>
          <span className="shot-overlay-sub">
            {state.message ??
              (autoCapture
                ? "在框选区域内向下滚动鼠标滚轮，自动拼接；按 Enter 或点击确定"
                : manual
                  ? "请向下滚动目标内容后拼接"
                  : "正在自动滚动并拼接…")}
          </span>
        </div>
        <div className="shot-overlay-actions">
          {manual && !autoCapture ? (
            <button
              type="button"
              className="shot-overlay-btn primary"
              disabled={busy}
              onClick={() => void trigger("next")}
            >
              <ChevronDown size={13} />
              下一屏
            </button>
          ) : null}
          <button
            type="button"
            className={`shot-overlay-btn ${manual && autoCapture ? "primary" : manual ? "" : "primary"}`}
            disabled={busy}
            onClick={() => void trigger("finish")}
          >
            <Check size={13} />
            {manual ? "确定" : "完成"}
          </button>
          {manual ? (
            <button type="button" className="shot-overlay-btn icon" disabled={busy} onClick={() => void trigger("cancel")}>
              <X size={13} />
            </button>
          ) : null}
        </div>
      </div>
    </div>
  );
}
