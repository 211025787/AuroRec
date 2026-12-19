import { useEffect } from "react";
import { Pause, Play, Square } from "lucide-react";
import { useRecordingStore } from "../../stores/recordingStore";
import { startRecordingSync } from "../../services/sync";
import { formatDuration } from "../../utils/format";

/** Floating capsule control bar shown while recording (separate always-on-top window). */
export function RecordingToolbar() {
  const view = useRecordingStore((state) => state.view);
  const pause = useRecordingStore((state) => state.pause);
  const resume = useRecordingStore((state) => state.resume);
  const stop = useRecordingStore((state) => state.stop);

  useEffect(() => {
    void startRecordingSync();
  }, []);

  const paused = view.state === "paused";
  const starting = view.state === "preparing";

  return (
    <div className="toolbar-root">
      <div className="toolbar-capsule" data-tauri-drag-region>
        <div className="toolbar-dot-wrap" data-tauri-drag-region>
          <span className={`toolbar-dot ${paused || starting ? "paused" : "live"}`} />
        </div>
        <div className="toolbar-time tabular" data-tauri-drag-region>
          {formatDuration(view.duration)}
        </div>
        {paused ? <span className="toolbar-badge">已暂停</span> : starting ? <span className="toolbar-badge">准备中</span> : null}
        <div className="toolbar-spacer" data-tauri-drag-region />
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
