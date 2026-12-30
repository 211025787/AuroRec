import { useEffect } from "react";
import { Check, Film, FolderOpen, Play } from "lucide-react";
import type { RecordingRecord } from "../../types";
import { useLibraryStore } from "../../stores/libraryStore";
import { openRecording, revealRecording } from "../../services/library";
import { formatBytes, formatDuration } from "../../utils/format";
import { errorText } from "../../utils/errors";
import { toast } from "../../stores/uiStore";
import { Button } from "../../components/Button/Button";

interface CompletionViewProps {
  record: RecordingRecord;
  onAgain: () => void;
}

/** Shown in the main window right after a recording finished. */
export function CompletionView({ record, onAgain }: CompletionViewProps) {
  const thumbnails = useLibraryStore((state) => state.thumbnails);
  const loadThumbnail = useLibraryStore((state) => state.loadThumbnail);

  useEffect(() => {
    void loadThumbnail(record.id);
  }, [record.id]);

  const thumbnail = thumbnails[record.id];
  const play = () => {
    void openRecording(record.id).catch((error) => toast(errorText(error), "error"));
  };
  const reveal = () => {
    void revealRecording(record.id).catch((error) => toast(errorText(error), "error"));
  };

  return (
    <div className="page completion">
      <div className="completion-card">
        <div className="completion-badge">
          <Check size={22} strokeWidth={2.6} />
        </div>
        <h1 className="completion-title">录制完成</h1>
        <p className="completion-sub">视频已自动保存到本地</p>

        <button type="button" className="completion-thumb" onClick={play} title="播放视频">
          {thumbnail ? <img src={thumbnail} alt="视频缩略图" /> : <Film size={34} strokeWidth={1.5} />}
          <span className="completion-thumb-play">
            <span className="play-circle">
              <Play size={18} fill="currentColor" style={{ marginLeft: 2 }} />
            </span>
          </span>
        </button>

        <div className="completion-file" title={record.filename}>
          {record.filename}
        </div>
        <div className="completion-meta">
          <span className="tabular">{formatDuration(record.duration)}</span>
          <span className="dot-sep" />
          <span className="tabular">{formatBytes(record.fileSize)}</span>
          <span className="dot-sep" />
          <span>
            {record.width}×{record.height} ·{" "}
            {record.format === "gif"
              ? "GIF 动图"
              : record.frameRate > 0
                ? `${record.frameRate} FPS`
                : "可变帧率"}
          </span>
        </div>

        {record.audioFilePath ? (
          <div className="completion-audio" title={record.audioFilePath}>
            额外音频：{record.audioFilePath.split(/[\\/]/).pop()}
          </div>
        ) : null}

        <div className="completion-actions">
          <Button variant="primary" size="lg" onClick={play}>
            <Play size={15} fill="currentColor" />
            播放视频
          </Button>
          <Button variant="secondary" size="lg" onClick={reveal}>
            <FolderOpen size={15} />
            打开文件夹
          </Button>
          <Button variant="ghost" size="lg" onClick={onAgain}>
            再次录制
          </Button>
        </div>
      </div>
    </div>
  );
}
