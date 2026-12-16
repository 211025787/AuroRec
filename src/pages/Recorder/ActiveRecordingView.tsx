import { Pause, Play, Square } from "lucide-react";
import type { RecordingStateView } from "../../types";
import { formatDuration } from "../../utils/format";
import { Button } from "../../components/Button/Button";

interface ActiveRecordingViewProps {
  view: RecordingStateView;
  onPause: () => void;
  onResume: () => void;
  onStop: () => void;
}

/** Shown when the main window is opened while a recording is in progress. */
export function ActiveRecordingView({ view, onPause, onResume, onStop }: ActiveRecordingViewProps) {
  const paused = view.state === "paused";
  const preparing = view.state === "preparing" || view.state === "stopping";
  const label =
    view.state === "preparing"
      ? "正在准备录制"
      : view.state === "stopping"
        ? "正在保存录制内容"
        : paused
          ? "录制已暂停"
          : "正在录制";
  const dotClass = paused ? "paused" : preparing ? "preparing" : "";

  return (
    <div className="page active-recording">
      <div className="active-card">
        <div className={`pulse-dot ${dotClass}`} />
        <div className={`active-state-label ${paused ? "paused" : ""}`}>{label}</div>
        <div className="recording-timer tabular">{formatDuration(view.duration)}</div>
        {!preparing ? (
          <div className="active-actions">
            <Button variant="secondary" size="lg" onClick={() => void (paused ? onResume() : onPause())}>
              {paused ? <Play size={15} fill="currentColor" /> : <Pause size={15} fill="currentColor" />}
              {paused ? "恢复录制" : "暂停录制"}
            </Button>
            <Button variant="danger" size="lg" onClick={onStop}>
              <Square size={13} fill="currentColor" />
              停止录制
            </Button>
          </div>
        ) : null}
        <p className="active-hint">
          {preparing
            ? "正在初始化屏幕采集与编码器，请稍候…"
            : "也可以使用屏幕底部的悬浮控制栏或全局快捷键进行操作"}
        </p>
      </div>
    </div>
  );
}
