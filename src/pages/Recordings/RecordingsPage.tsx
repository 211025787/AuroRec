import { useEffect, useState, type ReactNode } from "react";
import { Check, FileAudio, Film, FolderOpen, Pencil, Play, RefreshCw, Trash2, Volume2 } from "lucide-react";
import type { RecordingRecord } from "../../types";
import { useLibraryStore } from "../../stores/libraryStore";
import { useUiStore, toast } from "../../stores/uiStore";
import {
  deleteRecordings,
  openRecording,
  openRecordingAudio,
  renameRecording,
  revealRecording,
  revealRecordingAudio,
} from "../../services/library";
import { formatBytes, formatDateTime, formatDuration } from "../../utils/format";
import { errorText } from "../../utils/errors";
import { Button } from "../../components/Button/Button";
import { Modal } from "../../components/Modal/Modal";

export function RecordingsPage() {
  const recordings = useLibraryStore((state) => state.recordings);
  const loading = useLibraryStore((state) => state.loading);
  const loaded = useLibraryStore((state) => state.loaded);
  const refresh = useLibraryStore((state) => state.refresh);
  const setPage = useUiStore((state) => state.setPage);

  const [preview, setPreview] = useState<RecordingRecord | null>(null);
  const [renameTarget, setRenameTarget] = useState<RecordingRecord | null>(null);
  const [deleteTargets, setDeleteTargets] = useState<RecordingRecord[]>([]);
  const [deleting, setDeleting] = useState(false);
  const [selectionMode, setSelectionMode] = useState(false);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());

  const previewThumbnail = useLibraryStore((state) => (preview ? state.thumbnails[preview.id] : undefined));
  const loadThumbnail = useLibraryStore((state) => state.loadThumbnail);

  useEffect(() => {
    void refresh();
  }, []);

  useEffect(() => {
    if (preview) void loadThumbnail(preview.id);
  }, [preview?.id]);

  const handleOpen = (record: RecordingRecord) => {
    void openRecording(record.id).catch((error) => toast(errorText(error), "error"));
  };

  const handleReveal = (record: RecordingRecord) => {
    void revealRecording(record.id).catch((error) => toast(errorText(error), "error"));
  };

  const handleOpenAudio = (record: RecordingRecord) => {
    void openRecordingAudio(record.id).catch((error) => toast(errorText(error), "error"));
  };

  const handleRevealAudio = (record: RecordingRecord) => {
    void revealRecordingAudio(record.id).catch((error) => toast(errorText(error), "error"));
  };

  const allSelected = recordings.length > 0 && selectedIds.size === recordings.length;

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleSelectAll = () => {
    setSelectedIds(allSelected ? new Set() : new Set(recordings.map((item) => item.id)));
  };

  const exitSelection = () => {
    setSelectionMode(false);
    setSelectedIds(new Set());
  };

  const confirmDelete = async () => {
    if (deleteTargets.length === 0) return;
    setDeleting(true);
    const ids = deleteTargets.map((item) => item.id);
    try {
      const deleted = await deleteRecordings(ids);
      const removed = new Set(deleted);
      useLibraryStore.getState().removeMany(deleted);
      if (preview && removed.has(preview.id)) setPreview(null);
      setSelectedIds((prev) => {
        const next = new Set(prev);
        for (const id of deleted) next.delete(id);
        return next;
      });
      if (deleted.length > 0) {
        toast(`已删除 ${deleted.length} 个录制文件`, "success");
      }
      if (deleted.length < ids.length) {
        toast("部分录制文件删除失败，请刷新列表后重试", "error");
      }
      setDeleteTargets([]);
      if (useLibraryStore.getState().recordings.length === 0) setSelectionMode(false);
    } catch (error) {
      toast(errorText(error), "error");
    } finally {
      setDeleting(false);
    }
  };

  return (
    <div className="page anim-page page-fixed">
      <div className="page-fixed-head">
      <header className="page-header">
        <div>
          <h1 className="page-title">录制记录</h1>
          <p className="page-subtitle">
            {recordings.length > 0
              ? `共 ${recordings.length} 个录制文件，全部保存在本地`
              : "录制完成的视频会自动保存在这里"}
          </p>
        </div>
        <div className="page-header-actions">
          {recordings.length > 0 ? (
            <Button
              variant={selectionMode ? "primary" : "secondary"}
              size="sm"
              onClick={() => {
                if (selectionMode) exitSelection();
                else setSelectionMode(true);
              }}
            >
              <Check size={13} />
              {selectionMode ? "完成" : "批量管理"}
            </Button>
          ) : null}
          <button
            type="button"
            className="icon-button bordered"
            title="刷新列表"
            onClick={() => void refresh()}
          >
            <RefreshCw size={15} className={loading ? "refresh-spinning" : ""} />
          </button>
        </div>
      </header>
      </div>
      <div className="page-fixed-body">
      {selectionMode && recordings.length > 0 ? (
        <div className="batch-toolbar">
          <span className="batch-toolbar-count">已选 {selectedIds.size} 项</span>
          <Button variant="secondary" size="sm" onClick={toggleSelectAll}>
            {allSelected ? "取消全选" : "全选"}
          </Button>
          <span className="batch-toolbar-spacer" />
          <Button
            variant="danger-soft"
            size="sm"
            disabled={selectedIds.size === 0}
            onClick={() => setDeleteTargets(recordings.filter((item) => selectedIds.has(item.id)))}
          >
            <Trash2 size={13} />
            删除所选
          </Button>
        </div>
      ) : null}

      {!loaded ? (
        <div className="empty-state">
          <p className="empty-desc">正在读取录制记录…</p>
        </div>
      ) : recordings.length === 0 ? (
        <div className="empty-state">
          <div className="empty-icon">
            <Film size={26} strokeWidth={1.6} />
          </div>
          <h2 className="empty-title">还没有录制内容</h2>
          <p className="empty-desc">完成第一次录制后，视频会自动出现在这里</p>
          <Button variant="primary" size="md" onClick={() => setPage("recorder")}>
            <span className="record-dot" style={{ width: 9, height: 9 }} />
            开始第一次录制
          </Button>
        </div>
      ) : (
        <div className="recordings-grid">
          {recordings.map((record) => (
            <RecordingCard
              key={record.id}
              record={record}
              selectionMode={selectionMode}
              selected={selectedIds.has(record.id)}
              onToggleSelect={() => toggleSelect(record.id)}
              onPreview={() => setPreview(record)}
              onOpen={() => handleOpen(record)}
              onReveal={() => handleReveal(record)}
              onOpenAudio={() => handleOpenAudio(record)}
              onRevealAudio={() => handleRevealAudio(record)}
              onRename={() => setRenameTarget(record)}
              onDelete={() => setDeleteTargets([record])}
            />
          ))}
        </div>
      )}
      </div>

      {/* Quick preview modal */}
      <Modal open={!!preview} onClose={() => setPreview(null)} title={preview?.filename} wide>
        {preview ? (
          <>
            <div className="modal-body">
              <div className="modal-preview-thumb">
                {previewThumbnail ? <img src={previewThumbnail} alt="" /> : <Film size={38} strokeWidth={1.4} />}
              </div>
              <div className="preview-meta-grid">
                <MetaItem label="录制时间" value={formatDateTime(preview.createdAt)} />
                <MetaItem label="时长" value={formatDuration(preview.duration)} />
                <MetaItem label="文件大小" value={formatBytes(preview.fileSize)} />
                <MetaItem
                  label="分辨率 · 帧率"
                  value={`${preview.width}×${preview.height} · ${
                    preview.format === "gif" ? "GIF 动图" : preview.frameRate > 0 ? `${preview.frameRate} FPS` : "可变帧率"
                  }`}
                />
                <MetaItem label="音频" value={preview.audioEnabled ? "已包含音频" : "无音频"} />
                <MetaItem label="格式" value={preview.format.toUpperCase()} />
                {preview.audioFilePath ? (
                  <div style={{ gridColumn: "1 / -1" }}>
                    <MetaItem
                      label="额外音频文件"
                      value={preview.audioFilePath.split(/[\\/]/).pop() ?? preview.audioFilePath}
                      title={preview.audioFilePath}
                    />
                  </div>
                ) : null}
                <div style={{ gridColumn: "1 / -1" }}>
                  <MetaItem label="保存位置" value={preview.filePath} title={preview.filePath} />
                </div>
              </div>
            </div>
            <div className="modal-actions" style={{ justifyContent: "space-between" }}>
              <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                {preview.audioFilePath ? (
                  <>
                    <Button variant="secondary" size="sm" onClick={() => handleOpenAudio(preview)}>
                      <Volume2 size={13} />
                      播放音频
                    </Button>
                    <Button variant="secondary" size="sm" onClick={() => handleRevealAudio(preview)}>
                      <FileAudio size={13} />
                      显示音频
                    </Button>
                  </>
                ) : null}
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    setRenameTarget(preview);
                    setPreview(null);
                  }}
                >
                  <Pencil size={13} />
                  重命名
                </Button>
                <Button
                  variant="danger-soft"
                  size="sm"
                  onClick={() => {
                    setDeleteTargets([preview]);
                    setPreview(null);
                  }}
                >
                  <Trash2 size={13} />
                  删除
                </Button>
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <Button variant="secondary" size="sm" onClick={() => handleReveal(preview)}>
                  <FolderOpen size={13} />
                  打开文件夹
                </Button>
                <Button variant="primary" size="sm" onClick={() => handleOpen(preview)}>
                  <Play size={13} fill="currentColor" />
                  播放
                </Button>
              </div>
            </div>
          </>
        ) : null}
      </Modal>

      {renameTarget ? (
        <RenameModal
          target={renameTarget}
          onClose={() => setRenameTarget(null)}
          onRenamed={(updated) => {
            if (preview?.id === updated.id) setPreview(updated);
            setRenameTarget(null);
          }}
        />
      ) : null}

      <Modal
        open={deleteTargets.length > 0}
        onClose={() => {
          if (!deleting) setDeleteTargets([]);
        }}
        title={deleteTargets.length > 1 ? "批量删除录制文件" : "删除录制文件"}
      >
        <p className="modal-desc">
          {deleteTargets.length > 1
            ? `将永久删除选中的 ${deleteTargets.length} 个录制文件及其缩略图，此操作无法撤销。`
            : `将永久删除「${deleteTargets[0]?.filename ?? ""}」及其缩略图，此操作无法撤销。`}
        </p>
        <div className="modal-actions">
          <Button variant="secondary" disabled={deleting} onClick={() => setDeleteTargets([])}>
            取消
          </Button>
          <Button variant="danger" loading={deleting} onClick={() => void confirmDelete()}>
            <Trash2 size={14} />
            {deleteTargets.length > 1 ? `删除 ${deleteTargets.length} 个文件` : "删除文件"}
          </Button>
        </div>
      </Modal>
    </div>
  );
}

function MetaItem({ label, value, title }: { label: string; value: ReactNode; title?: string }) {
  return (
    <div className="preview-meta-item">
      <span className="preview-meta-label">{label}</span>
      <span className="preview-meta-value" title={title}>
        {value}
      </span>
    </div>
  );
}

function RecordingCard({
  record,
  selectionMode,
  selected,
  onToggleSelect,
  onPreview,
  onOpen,
  onReveal,
  onOpenAudio,
  onRevealAudio,
  onRename,
  onDelete,
}: {
  record: RecordingRecord;
  selectionMode: boolean;
  selected: boolean;
  onToggleSelect: () => void;
  onPreview: () => void;
  onOpen: () => void;
  onReveal: () => void;
  onOpenAudio: () => void;
  onRevealAudio: () => void;
  onRename: () => void;
  onDelete: () => void;
}) {
  const thumbnail = useLibraryStore((state) => state.thumbnails[record.id]);
  const loadThumbnail = useLibraryStore((state) => state.loadThumbnail);

  useEffect(() => {
    void loadThumbnail(record.id);
  }, [record.id]);

  return (
    <div
      className={`recording-card ${selectionMode ? "selectable" : ""} ${selected ? "selected" : ""}`}
      role="button"
      tabIndex={0}
      onClick={selectionMode ? onToggleSelect : onPreview}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          if (selectionMode) onToggleSelect();
          else onPreview();
        }
      }}
    >
      <div className="recording-thumb">
        {thumbnail ? <img src={thumbnail} alt="" /> : <Film size={28} strokeWidth={1.5} />}
        {selectionMode ? (
          <span className={`batch-check ${selected ? "checked" : ""}`} aria-hidden="true">
            {selected ? <Check size={13} strokeWidth={3} /> : null}
          </span>
        ) : null}
        <span className="recording-duration tabular">{formatDuration(record.duration)}</span>
        <span className="recording-play">
          <span className="play-circle">
            <Play size={15} fill="currentColor" style={{ marginLeft: 2 }} />
          </span>
        </span>
      </div>
      <div className="recording-body">
        <span className="recording-name" title={record.filename}>
          {record.filename}
        </span>
        <span className="recording-meta">
          {formatDateTime(record.createdAt)} · {formatBytes(record.fileSize)} · {record.width}×{record.height}
        </span>
        <div className={`recording-actions ${selectionMode ? "disabled" : ""}`} onClick={(event) => event.stopPropagation()}>
          <button type="button" className="recording-action" title="播放" onClick={onOpen}>
            <Play size={14} />
          </button>
          <button type="button" className="recording-action" title="在文件夹中显示" onClick={onReveal}>
            <FolderOpen size={14} />
          </button>
          {record.audioFilePath ? (
            <>
              <button type="button" className="recording-action" title="播放音频" onClick={onOpenAudio}>
                <Volume2 size={14} />
              </button>
              <button type="button" className="recording-action" title="在文件夹中显示音频" onClick={onRevealAudio}>
                <FileAudio size={14} />
              </button>
            </>
          ) : null}
          <span className="recording-action-spacer" />
          <button type="button" className="recording-action" title="重命名" onClick={onRename}>
            <Pencil size={14} />
          </button>
          <button type="button" className="recording-action danger" title="删除" onClick={onDelete}>
            <Trash2 size={14} />
          </button>
        </div>
      </div>
    </div>
  );
}

function RenameModal({
  target,
  onClose,
  onRenamed,
}: {
  target: RecordingRecord;
  onClose: () => void;
  onRenamed: (updated: RecordingRecord) => void;
}) {
  const baseName = target.filename.replace(/\.(mp4|mov|gif)$/i, "");
  const [value, setValue] = useState(baseName);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setValue(target.filename.replace(/\.(mp4|mov|gif)$/i, ""));
    setError(null);
  }, [target.id]);

  const submit = async () => {
    const trimmed = value.trim();
    if (!trimmed) {
      setError("文件名不能为空");
      return;
    }
    setBusy(true);
    try {
      const updated = await renameRecording(target.id, trimmed);
      useLibraryStore.getState().upsert(updated);
      toast("已重命名", "success");
      onRenamed(updated);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      title="重命名录制"
    >
      <div className="modal-body">
        <input
          className={`modal-input ${error ? "invalid" : ""}`}
          autoFocus
          value={value}
          spellCheck={false}
          onChange={(event) => {
            setValue(event.target.value);
            setError(null);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter") void submit();
          }}
        />
      </div>
      {error ? <div className="modal-error">{error}</div> : null}
      <div className="modal-actions">
        <Button variant="secondary" disabled={busy} onClick={onClose}>
          取消
        </Button>
        <Button variant="primary" loading={busy} onClick={() => void submit()}>
          保存
        </Button>
      </div>
    </Modal>
  );
}
