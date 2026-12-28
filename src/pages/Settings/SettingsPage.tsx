import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  AppWindow,
  Download,
  FolderOpen,
  Info,
  Keyboard,
  Minimize2,
  Monitor,
  Moon,
  Pencil,
  Power,
  RefreshCw,
  Sun,
} from "lucide-react";
import type { ShortcutSettings, ShortcutStatus, ThemeSetting } from "../../types";
import { useSettingsStore } from "../../stores/settingsStore";
import { useUpdateStore } from "../../stores/updateStore";
import { toast } from "../../stores/uiStore";
import { pickFolder, setShortcutCapture } from "../../services/settings";
import { acceleratorFromEvent, splitAccelerator } from "../../utils/format";
import { errorText } from "../../utils/errors";
import { Card } from "../../components/Card/Card";
import { Button } from "../../components/Button/Button";
import { Toggle } from "../../components/Toggle/Toggle";
import { SegmentedControl, type SegmentedOption } from "../../components/SegmentedControl/SegmentedControl";

const THEME_OPTIONS: SegmentedOption<ThemeSetting>[] = [
  {
    value: "light",
    label: (
      <>
        <Sun size={13} />
        浅色
      </>
    ),
  },
  {
    value: "dark",
    label: (
      <>
        <Moon size={13} />
        深色
      </>
    ),
  },
  {
    value: "system",
    label: (
      <>
        <Monitor size={13} />
        跟随系统
      </>
    ),
  },
];

const SHORTCUT_ROWS: { action: keyof ShortcutSettings; label: string; description: string }[] = [
  { action: "toggleRecording", label: "开始 / 停止录制", description: "在任意界面快速开始或停止录制" },
  { action: "togglePause", label: "暂停 / 恢复录制", description: "暂停并继续当前录制，时间轴保持连续" },
  { action: "showWindow", label: "显示主窗口", description: "快速唤出 AuroRec 主窗口" },
  { action: "screenshotRegion", label: "智能截图（窗口 / 区域 / 全屏）", description: "悬停窗口点击截窗口；桌面点击截全屏；拖动框选区域" },
  { action: "screenshotFullscreen", label: "快捷截图（同智能截图）", description: "同样进入悬停选窗口 / 拖动框选区域的截图选择器" },
  { action: "screenshotLong", label: "滚动长截图", description: "直接框选区域，松开后滚动鼠标滚轮即可截取长图" },
];

export function SettingsPage() {
  const settings = useSettingsStore((state) => state.settings);
  const shortcuts = useSettingsStore((state) => state.shortcuts);
  const updateGeneral = useSettingsStore((state) => state.updateGeneral);
  const updateShortcut = useSettingsStore((state) => state.updateShortcut);
  const [picking, setPicking] = useState(false);
  const appVersion = useUpdateStore((state) => state.version);
  const updateStatus = useUpdateStore((state) => state.status);
  const updateInfo = useUpdateStore((state) => state.info);
  const updateError = useUpdateStore((state) => state.error);
  const updateNotice = useUpdateStore((state) => state.notice);
  const updateProgress = useUpdateStore((state) => state.progress);
  const checkForUpdate = useUpdateStore((state) => state.check);
  const downloadUpdate = useUpdateStore((state) => state.download);
  const installUpdate = useUpdateStore((state) => state.install);
  const setUpdateDialogOpen = useUpdateStore((state) => state.setDialogOpen);
  const updatePercent =
    updateProgress.total > 0
      ? Math.min(100, Math.max(0, Math.round((updateProgress.downloaded / updateProgress.total) * 100)))
      : 0;

  // Safety net: if the page is left while a shortcut is being captured, make
  // sure the global hotkeys are registered again.
  useEffect(
    () => () => {
      void setShortcutCapture(false).catch(() => {});
    },
    [],
  );

  if (!settings) {
    return (
      <div className="page">
        <header className="page-header">
          <div>
            <h1 className="page-title">设置</h1>
            <p className="page-subtitle">正在加载设置…</p>
          </div>
        </header>
      </div>
    );
  }

  const pickDirectory = async () => {
    setPicking(true);
    try {
      const picked = await pickFolder(settings.outputDir);
      if (picked && picked !== settings.outputDir) {
        updateGeneral({ outputDir: picked }, { flush: true });
        toast("保存目录已更新", "success");
      }
    } catch (error) {
      toast(errorText(error), "error");
    } finally {
      setPicking(false);
    }
  };

  const captureShortcut = async (action: keyof ShortcutSettings, label: string, accelerator: string) => {
    const status = await updateShortcut(action, accelerator);
    if (!status) {
      // Saving failed (e.g. backend error): restore the previous hotkey bindings.
      void setShortcutCapture(false).catch(() => {});
      return;
    }
    if (!status.registered) {
      toast(status.message ?? "快捷键未能生效，请更换组合键", "warning");
    } else {
      toast(`“${label}”已更新为 ${accelerator}`, "success");
    }
  };

  const statusFor = (action: keyof ShortcutSettings) => shortcuts.find((item) => item.action === action);

  return (
    <div className="page anim-page page-fixed">
      <div className="page-fixed-head">
      <header className="page-header">
        <div>
          <h1 className="page-title">设置</h1>
          <p className="page-subtitle">修改会自动保存</p>
        </div>
      </header>
      </div>
      <div className="page-fixed-body">

      <div className="settings-stack">
        <section>
          <div className="settings-group-title">保存</div>
          <Card>
            <div className="setting-rows">
              <div className="setting-row">
                <div className="row-icon">
                  <FolderOpen size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">保存位置</span>
                  <span className="path-text" title={settings.outputDir}>
                    {settings.outputDir}
                  </span>
                </div>
                <div className="row-control">
                  <Button variant="secondary" size="sm" loading={picking} onClick={() => void pickDirectory()}>
                    选择…
                  </Button>
                </div>
              </div>
              <div className="setting-row">
                <div className="row-icon">
                  <Minimize2 size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">录制时最小化主窗口</span>
                  <span className="row-desc">开始录制后自动最小化，通过悬浮控制栏操作</span>
                </div>
                <div className="row-control">
                  <Toggle
                    checked={settings.minimizeOnRecord}
                    onChange={(checked) => updateGeneral({ minimizeOnRecord: checked })}
                    ariaLabel="录制时最小化主窗口"
                  />
                </div>
              </div>
              <div className="setting-row">
                <div className="row-icon">
                  <AppWindow size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">关闭主窗口时保留在系统托盘</span>
                  <span className="row-desc">关闭窗口后继续在后台待命，可从托盘菜单快速操作</span>
                </div>
                <div className="row-control">
                  <Toggle
                    checked={settings.closeToTray}
                    onChange={(checked) => updateGeneral({ closeToTray: checked })}
                    ariaLabel="关闭主窗口时保留在系统托盘"
                  />
                </div>
              </div>
              <div className="setting-row">
                <div className="row-icon">
                  <Power size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">开机自动启动</span>
                  <span className="row-desc">登录 Windows 后自动在后台启动并驻留系统托盘，不弹出主窗口</span>
                </div>
                <div className="row-control">
                  <Toggle
                    checked={settings.autoStart}
                    onChange={(checked) => updateGeneral({ autoStart: checked }, { flush: true })}
                    ariaLabel="开机自动启动"
                  />
                </div>
              </div>
            </div>
          </Card>
        </section>

        <section>
          <div className="settings-group-title">外观</div>
          <Card>
            <div className="setting-row" style={{ padding: 0 }}>
              <div className="row-icon enabled">
                <Sun size={17} strokeWidth={1.8} />
              </div>
              <div className="row-main">
                <span className="row-title">主题</span>
                <span className="row-desc">浅色为默认方案，深色模式经过独立设计</span>
              </div>
              <div className="row-control">
                <SegmentedControl
                  options={THEME_OPTIONS}
                  value={settings.theme}
                  onChange={(value) => updateGeneral({ theme: value }, { flush: true })}
                />
              </div>
            </div>
          </Card>
        </section>

        <section>
          <div className="settings-group-title">全局快捷键</div>
          <Card>
            <div className="setting-rows">
              {SHORTCUT_ROWS.map((row) => (
                <ShortcutRow
                  key={row.action}
                  label={row.label}
                  description={row.description}
                  accelerator={settings.shortcuts[row.action]}
                  status={statusFor(row.action)}
                  onCapture={(accelerator) => captureShortcut(row.action, row.label, accelerator)}
                />
              ))}
            </div>
          </Card>
          <p
            style={{
              margin: "8px 4px 0",
              fontSize: 11.5,
              color: "var(--text-secondary)",
              display: "flex",
              alignItems: "center",
              gap: 6,
            }}
          >
            <Keyboard size={13} />
            快捷键在全局生效；若组合键已被其他软件占用，会在此处明确提示而不会静默覆盖。
          </p>
        </section>

        <section>
          <div className="settings-group-title">关于</div>
          <Card className="about-card">
            <div className="about-logo">
              <div className="about-logo-inner">
                <span className="about-logo-dot" />
              </div>
            </div>
            <span className="about-name">AuroRec 曜录</span>
            <span className="about-version">版本 {appVersion || "1.0.0"}</span>
            <p className="about-desc">
              轻量、优雅、纯本地运行的桌面屏幕录制工具。所有录制文件仅保存在你的电脑上，不会上传任何屏幕或声音内容。
            </p>
            <div className="about-tags">
              <span className="about-tag">Windows Graphics Capture</span>
              <span className="about-tag">H.264 / AAC · MP4</span>
              <span className="about-tag">硬件编码优先</span>
              <span className="about-tag">本地优先</span>
            </div>
            <div className="about-update">
              <div className="about-update-status">
                {updateStatus === "checking" ? (
                  <span>正在检查更新…</span>
                ) : updateStatus === "downloading" ? (
                  <div className="about-update-progress">
                    <div className="update-progress-head">
                      <span>正在下载 v{updateInfo?.latestVersion}…</span>
                      <span className="tabular">{updatePercent}%</span>
                    </div>
                    <div className="update-progress-bar">
                      <span style={{ width: `${updatePercent}%` }} />
                    </div>
                  </div>
                ) : updateStatus === "downloaded" ? (
                  <span>更新包已下载完成，安装后应用会自动退出</span>
                ) : updateStatus === "installing" ? (
                  <span>正在启动安装程序…</span>
                ) : updateStatus === "available" ? (
                  <span>发现新版本 v{updateInfo?.latestVersion}</span>
                ) : updateStatus === "uptodate" ? (
                  <span>{updateNotice ?? "当前已是最新版本"}</span>
                ) : updateStatus === "error" ? (
                  <span className="about-update-error">{updateError ?? "检查更新失败"}</span>
                ) : (
                  <span>自动检查更新已开启，也可手动检查</span>
                )}
              </div>
              <div className="about-update-actions">
                {updateStatus === "downloading" ? null : updateStatus === "downloaded" ? (
                  <Button variant="primary" size="sm" onClick={() => void installUpdate()}>
                    <Download size={13} />
                    安装更新
                  </Button>
                ) : updateStatus === "available" ? (
                  <Button variant="primary" size="sm" onClick={() => setUpdateDialogOpen(true)}>
                    <Download size={13} />
                    查看更新
                  </Button>
                ) : updateStatus === "error" && updateInfo?.assetUrl ? (
                  <>
                    <Button variant="secondary" size="sm" onClick={() => void downloadUpdate()}>
                      <RefreshCw size={13} />
                      重试下载
                    </Button>
                    <Button variant="secondary" size="sm" onClick={() => void checkForUpdate()}>
                      重新检查
                    </Button>
                  </>
                ) : (
                  <Button
                    variant="secondary"
                    size="sm"
                    loading={updateStatus === "checking"}
                    disabled={updateStatus === "installing"}
                    onClick={() => void checkForUpdate()}
                  >
                    <RefreshCw size={13} />
                    检查更新
                  </Button>
                )}
              </div>
            </div>
            <div
              style={{
                marginTop: 12,
                display: "flex",
                alignItems: "center",
                gap: 5,
                fontSize: 11.5,
                color: "var(--text-tertiary)",
              }}
            >
              <Info size={12} />
              录制过程不会上传任何数据，也不会在后台静默开始录制
            </div>
          </Card>
        </section>
      </div>
      </div>
    </div>
  );
}

function ShortcutRow({
  label,
  description,
  accelerator,
  status,
  onCapture,
}: {
  label: string;
  description: string;
  accelerator: string;
  status?: ShortcutStatus;
  onCapture: (accelerator: string) => Promise<void>;
}) {
  const [capturing, setCapturing] = useState(false);
  const [captureError, setCaptureError] = useState<string | null>(null);
  const onCaptureRef = useRef(onCapture);
  onCaptureRef.current = onCapture;
  const captureRef = useRef<HTMLInputElement>(null);

  const beginCapture = () => {
    setCaptureError(null);
    setCapturing(true);
    // Release AuroRec's own global hotkeys so the pressed combination reaches us.
    void setShortcutCapture(true).catch(() => {});
    void getCurrentWebview().setFocus().catch(() => {});
  };

  // Keep keyboard focus inside the webview while waiting for the combination
  // (the "修改" button disappears in capture mode).
  useEffect(() => {
    if (!capturing) return;
    const frame = requestAnimationFrame(() => captureRef.current?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  }, [capturing]);

  useEffect(() => {
    if (!capturing) return;
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.repeat) return;
      if (event.key === "Escape") {
        setCapturing(false);
        setCaptureError(null);
        void setShortcutCapture(false).catch(() => {});
        return;
      }
      if (["Control", "Shift", "Alt", "Meta"].includes(event.key)) return;
      const result = acceleratorFromEvent(event);
      if (!result.accelerator) {
        setCaptureError(result.error ?? "不支持的组合键");
        return;
      }
      setCapturing(false);
      setCaptureError(null);
      // Saving re-registers the full shortcut set in the backend.
      void onCaptureRef.current(result.accelerator);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [capturing]);

  const conflict = !capturing && !captureError && status && !status.registered;
  const tokens = splitAccelerator(accelerator);

  return (
    <div className="setting-row">
      <div className="row-icon">
        <Keyboard size={17} strokeWidth={1.8} />
      </div>
      <div className="shortcut-row-main">
        <span className="row-title">{label}</span>
        {capturing ? (
          <span className="row-desc">请按下新的组合键，按 Esc 取消</span>
        ) : captureError ? (
          <span className="shortcut-message">{captureError}</span>
        ) : conflict ? (
          <span className="shortcut-message">{status?.message ?? "快捷键冲突，请更换组合键"}</span>
        ) : (
          <span className="row-desc">{description}</span>
        )}
      </div>
      <div className="row-control">
        {capturing ? (
          <input
            ref={captureRef}
            tabIndex={0}
            className="shortcut-capture"
            readOnly
            autoFocus
            value="请按下组合键…"
            aria-label="录入全局快捷键"
          />
        ) : (
          <>
            <div className="shortcut-input">
              {tokens.length > 0 ? (
                tokens.map((token, index) => (
                  <span key={`${token}-${index}`} className="shortcut-chip">
                    {token}
                  </span>
                ))
              ) : (
                <span className="row-desc">未设置</span>
              )}
            </div>
            <button type="button" className="shortcut-edit" onClick={beginCapture}>
              <Pencil size={12} style={{ verticalAlign: "-2px", marginRight: 4 }} />
              修改
            </button>
          </>
        )}
      </div>
    </div>
  );
}
