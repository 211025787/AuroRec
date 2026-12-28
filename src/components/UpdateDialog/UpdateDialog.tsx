import { Download, ExternalLink, RefreshCw } from "lucide-react";
import { Modal } from "../Modal/Modal";
import { Button } from "../Button/Button";
import { useUpdateStore } from "../../stores/updateStore";
import { formatBytes } from "../../utils/format";

function percentOf(downloaded: number, total: number): number {
  if (total <= 0) return 0;
  return Math.min(100, Math.max(0, Math.round((downloaded / total) * 100)));
}

export function UpdateDialog() {
  const status = useUpdateStore((state) => state.status);
  const info = useUpdateStore((state) => state.info);
  const error = useUpdateStore((state) => state.error);
  const progress = useUpdateStore((state) => state.progress);
  const dialogOpen = useUpdateStore((state) => state.dialogOpen);
  const downloadedPath = useUpdateStore((state) => state.downloadedPath);
  const download = useUpdateStore((state) => state.download);
  const install = useUpdateStore((state) => state.install);
  const openRelease = useUpdateStore((state) => state.openRelease);
  const setDialogOpen = useUpdateStore((state) => state.setDialogOpen);

  const hasInstaller = !!info?.assetUrl;
  const open =
    dialogOpen &&
    !!info &&
    (status === "available" || status === "downloading" || status === "downloaded" || status === "installing" || status === "error");
  const locked = status === "downloading" || status === "installing";
  const percent = percentOf(progress.downloaded, progress.total);
  const total = progress.total || info?.assetSize || 0;

  if (!open || !info) return null;

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!locked) setDialogOpen(false);
      }}
      title={status === "downloading" || status === "downloaded" || status === "installing" ? "更新 AuroRec" : "发现新版本"}
    >
      <div className="update-dialog">
        <div className="update-version-line">
          <span className="update-version-badge">v{info.latestVersion}</span>
          <span className="update-version-current">当前版本 v{info.currentVersion || "1.0.0"}</span>
        </div>

        {info.notes.trim() ? (
          <div className="update-notes">
            <div className="update-notes-label">更新内容</div>
            <div className="update-notes-body">{info.notes.trim()}</div>
          </div>
        ) : (
          <p className="update-empty-notes">该版本暂无更新说明。</p>
        )}

        {hasInstaller ? (
          <div className="update-asset-row">
            <span className="update-asset-name" title={info.assetName ?? ""}>
              {info.assetName}
            </span>
            <span className="update-asset-size">
              {info.assetSize > 0 ? formatBytes(info.assetSize) : "大小未知"}
            </span>
          </div>
        ) : null}

        {status === "downloading" ? (
          <div className="update-progress-block">
            <div className="update-progress-head">
              <span>正在下载更新包…</span>
              <span className="tabular">
                {percent}% · {formatBytes(progress.downloaded)}
                {total > 0 ? ` / ${formatBytes(total)}` : ""}
              </span>
            </div>
            <div className="update-progress-bar">
              <span style={{ width: `${percent}%` }} />
            </div>
          </div>
        ) : null}

        {status === "downloaded" ? (
          <div className="update-downloaded-note">
            更新包已下载{downloadedPath ? "" : "完成"}，点击「安装更新」启动安装程序，应用将自动退出。
          </div>
        ) : null}

        {status === "installing" ? (
          <div className="update-downloaded-note">正在启动安装程序，请稍候…</div>
        ) : null}

        {status === "error" && error ? (
          <div className="update-error-box">{error}</div>
        ) : null}

        {status === "available" && !hasInstaller ? (
          <div className="update-warning-box">{info.message ?? "该版本未提供 Windows 自动安装包，请前往 GitHub 发布页面下载。"}</div>
        ) : null}

        <div className="modal-actions update-actions">
          {locked ? null : (
            <Button variant="secondary" onClick={() => setDialogOpen(false)}>
              {status === "downloaded" ? "稍后安装" : "稍后"}
            </Button>
          )}
          {!hasInstaller && status !== "downloading" && status !== "installing" ? (
            <Button variant="secondary" onClick={() => void openRelease()}>
              <ExternalLink size={14} />
              打开发布页面
            </Button>
          ) : null}
          {status === "available" && hasInstaller ? (
            <Button variant="primary" onClick={() => void download()}>
              <Download size={14} />
              立即下载
            </Button>
          ) : null}
          {status === "error" && hasInstaller ? (
            <Button variant="primary" onClick={() => void download()}>
              <RefreshCw size={14} />
              重试下载
            </Button>
          ) : null}
          {status === "downloaded" ? (
            <Button variant="primary" onClick={() => void install()}>
              <Download size={14} />
              安装更新
            </Button>
          ) : null}
        </div>
      </div>
    </Modal>
  );
}
