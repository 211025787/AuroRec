import { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  Check,
  Mic,
  MousePointer2,
  MousePointerClick,
  RefreshCw,
  Settings,
  Spline,
  Video,
  Volume2,
} from "lucide-react";
import type { QualityPreset, ResolutionPreset } from "../../types";
import { useSettingsStore } from "../../stores/settingsStore";
import { useRecordingStore } from "../../stores/recordingStore";
import { useAppResources } from "../../stores/appResourcesStore";
import { useUiStore, toast } from "../../stores/uiStore";
import { openRegionSelector, setWindowHighlight } from "../../services/capture";
import { setMicMonitor } from "../../services/audio";
import { cameraWindowLabel, listCameraDevices, syncCameraWindows, type CameraDeviceInfo, type CameraWindowRequest } from "../../services/camera";
import { errorText } from "../../utils/errors";
import { splitAccelerator } from "../../utils/format";
import { Card, CardTitle } from "../../components/Card/Card";
import { Button } from "../../components/Button/Button";
import { Toggle } from "../../components/Toggle/Toggle";
import { Select, type SelectOption } from "../../components/Select/Select";
import { SegmentedControl, type SegmentedOption } from "../../components/SegmentedControl/SegmentedControl";
import { AudioLevel } from "../../components/AudioLevel/AudioLevel";
import { SourceSelector } from "../../components/SourceSelector/SourceSelector";
import { CompletionView } from "./CompletionView";
import { ActiveRecordingView } from "./ActiveRecordingView";

const DEFAULT_DEVICE = "__default__";

const RESOLUTION_OPTIONS: SegmentedOption<ResolutionPreset>[] = [
  { value: "auto", label: "自动" },
  { value: "720p", label: "720P" },
  { value: "1080p", label: "1080P" },
  { value: "1440p", label: "2K" },
  { value: "2160p", label: "4K" },
];

const FPS_OPTIONS: SegmentedOption<number>[] = [
  { value: 24, label: "24" },
  { value: 30, label: "30" },
  { value: 60, label: "60" },
  { value: 120, label: "120" },
];

const QUALITY_OPTIONS: SegmentedOption<QualityPreset>[] = [
  { value: "smooth", label: "流畅" },
  { value: "standard", label: "标准" },
  { value: "high", label: "高质量" },
];

async function syncCameraPreviews(list: CameraDeviceInfo[], selectedIds: string[]) {
  const requests: CameraWindowRequest[] = [];
  for (const id of selectedIds) {
    const device = list.find((item) => item.deviceId === id);
    if (device) {
      requests.push({ label: cameraWindowLabel(id), deviceId: id, name: device.label });
    }
  }
  try {
    await syncCameraWindows(requests);
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export function RecorderPage() {
  const settings = useSettingsStore((state) => state.settings);
  const updateRecording = useSettingsStore((state) => state.updateRecording);
  const flushSettings = useSettingsStore((state) => state.flush);

  const view = useRecordingStore((state) => state.view);
  const completion = useRecordingStore((state) => state.completion);
  const start = useRecordingStore((state) => state.start);
  const pause = useRecordingStore((state) => state.pause);
  const resume = useRecordingStore((state) => state.resume);
  const stop = useRecordingStore((state) => state.stop);
  const dismissCompletion = useRecordingStore((state) => state.dismissCompletion);

  const setPage = useUiStore((state) => state.setPage);

  const devices = useAppResources((state) => state.devices);
  const micLevel = useAppResources((state) => state.micLevel);
  const refreshSources = useAppResources((state) => state.refreshSources);
  const refreshDevices = useAppResources((state) => state.refreshDevices);

  const [cameraDevices, setCameraDevices] = useState<CameraDeviceInfo[]>([]);
  const [cameraLoading, setCameraLoading] = useState(false);

  const busy =
    view.state === "preparing" || view.state === "recording" || view.state === "paused" || view.state === "stopping";
  const prefs = settings?.recording ?? null;
  const monitorActive = !!settings && !!prefs?.microphone && !busy && !completion;

  // Refresh hardware lists whenever the recorder page becomes visible.
  useEffect(() => {
    void refreshSources();
    void refreshDevices();
  }, []);

  // Live microphone level preview (released while recording or when mic is off).
  useEffect(() => {
    if (!settings) return;
    if (monitorActive) {
      void setMicMonitor(settings.recording.micDeviceId ?? "");
    } else {
      void setMicMonitor(null);
    }
  }, [monitorActive, settings?.recording.micDeviceId, !!settings]);

  const highlightWindowId = !busy && !completion && prefs?.mode === "window" ? prefs.windowId ?? null : null;
  const [highlightNonce, setHighlightNonce] = useState(0);
  const pickedWindowRef = useRef<number | null>(null);

  // Show the breathing highlight around the selected target window as soon as
  // the window is picked; hide it while recording or when another mode is used.
  useEffect(() => {
    const restore = highlightWindowId != null && pickedWindowRef.current === highlightWindowId;
    if (restore) pickedWindowRef.current = null;
    void setWindowHighlight(highlightWindowId, restore).catch(() => {});
  }, [highlightWindowId, highlightNonce]);

  useEffect(
    () => () => {
      void setWindowHighlight(null).catch(() => {});
      void setMicMonitor(null);
    },
    [],
  );

  const handleWindowPicked = (windowId: number) => {
    pickedWindowRef.current = windowId;
    setHighlightNonce((value) => value + 1);
  };

  const outputOptions: SelectOption[] = useMemo(() => {
    const defaultDevice = devices.outputDevices.find((device) => device.isDefault);
    return [
      {
        value: DEFAULT_DEVICE,
        label: "默认输出设备",
        description: defaultDevice ? `跟随系统 · ${defaultDevice.name}` : "跟随系统设置",
      },
      ...devices.outputDevices.map((device) => ({
        value: device.id,
        label: device.name,
        description: device.isDefault ? "系统默认" : undefined,
      })),
    ];
  }, [devices.outputDevices]);

  const inputOptions: SelectOption[] = useMemo(() => {
    const defaultDevice = devices.inputDevices.find((device) => device.isDefault);
    return [
      {
        value: DEFAULT_DEVICE,
        label: "默认麦克风",
        description: defaultDevice ? `跟随系统 · ${defaultDevice.name}` : "跟随系统设置",
      },
      ...devices.inputDevices.map((device) => ({
        value: device.id,
        label: device.name,
        description: device.isDefault ? "系统默认" : undefined,
      })),
    ];
  }, [devices.inputDevices]);

  // React to the master camera toggle: request permission, list devices,
  // pick a default device when none is selected, and open preview windows.
  useEffect(() => {
    if (!settings) return;
    let cancelled = false;
    if (!prefs?.cameraEnabled) {
      setCameraDevices([]);
      setCameraLoading(false);
      void syncCameraWindows([]).catch(() => {});
      return;
    }
    setCameraLoading(true);
    (async () => {
      try {
        const list = await listCameraDevices(true);
        if (cancelled) return;
        setCameraDevices(list);
        if (list.length === 0) {
          toast("未检测到可用的摄像头设备", "warning");
          return;
        }
        const current = useSettingsStore.getState().settings?.recording.cameraDevices ?? [];
        let selected = current.filter((id) => list.some((device) => device.deviceId === id));
        if (selected.length === 0) {
          selected = [list[0].deviceId];
        }
        if (selected.length !== current.length || selected.some((id, index) => id !== current[index])) {
          updateRecording({ cameraDevices: selected });
        }
        // The device-list effect below opens/updates the preview windows once
        // the selection state settles (avoids duplicate sync races).
      } catch (error) {
        if (!cancelled) {
          toast(`无法访问摄像头：${errorText(error)}`, "error");
          updateRecording({ cameraEnabled: false });
        }
      } finally {
        if (!cancelled) setCameraLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings?.recording.cameraEnabled]);

  // Keep floating camera windows in sync with the checked device list.
  useEffect(() => {
    if (!settings || !prefs?.cameraEnabled || cameraDevices.length === 0) return;
    const selected = (prefs.cameraDevices ?? []).filter((id) => cameraDevices.some((device) => device.deviceId === id));
    void syncCameraPreviews(cameraDevices, selected);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [prefs?.cameraEnabled, prefs?.cameraDevices, cameraDevices]);

  // Refresh the device list when cameras are plugged in / removed.
  useEffect(() => {
    if (!settings) return;
    const media = navigator.mediaDevices;
    if (!media?.addEventListener) return;
    const onDeviceChange = () => {
      const state = useSettingsStore.getState().settings;
      if (!state?.recording.cameraEnabled) return;
      void listCameraDevices(false)
        .then((list) => {
          if (list.length === 0) return;
          setCameraDevices(list);
          const current = useSettingsStore.getState().settings?.recording.cameraDevices ?? [];
          const selected = current.filter((id) => list.some((device) => device.deviceId === id));
          if (selected.length !== current.length) updateRecording({ cameraDevices: selected });
        })
        .catch(() => {});
    };
    media.addEventListener("devicechange", onDeviceChange);
    return () => media.removeEventListener("devicechange", onDeviceChange);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings !== null]);

  // When a floating camera window is closed by the user, uncheck that camera
  // (and turn off camera mode if no cameras remain selected).
  useEffect(() => {
    const pending = listen<{ label: string; deviceId: string; name: string }>("camera://window-closed", (event) => {
      const state = useSettingsStore.getState().settings;
      if (!state || !state.recording.cameraEnabled) return;
      const current = state.recording.cameraDevices ?? [];
      const next = current.filter((id) => id !== event.payload.deviceId);
      if (next.length === current.length) return;
      if (next.length === 0) {
        updateRecording({ cameraDevices: next, cameraEnabled: false }, { flush: true });
      } else {
        updateRecording({ cameraDevices: next }, { flush: true });
      }
    });
    return () => {
      void pending.then((unlisten) => unlisten());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  if (completion) {
    return <CompletionView record={completion} onAgain={dismissCompletion} />;
  }

  if (busy) {
    return (
      <ActiveRecordingView
        view={view}
        onPause={() => void pause()}
        onResume={() => void resume()}
        onStop={() => void stop()}
      />
    );
  }

  if (!settings || !prefs) {
    return (
      <div className="page">
        <header className="page-header">
          <div>
            <h1 className="page-title">开始录制</h1>
            <p className="page-subtitle">正在加载设置…</p>
          </div>
        </header>
      </div>
    );
  }

  const currentOutputDevice =
    prefs.systemDeviceId && devices.outputDevices.some((device) => device.id === prefs.systemDeviceId)
      ? prefs.systemDeviceId
      : DEFAULT_DEVICE;
  const currentInputDevice =
    prefs.micDeviceId && devices.inputDevices.some((device) => device.id === prefs.micDeviceId)
      ? prefs.micDeviceId
      : DEFAULT_DEVICE;

  const handleStart = async () => {
    if (prefs.mode === "window" && prefs.windowId == null) {
      toast("请选择要录制的窗口", "warning");
      return;
    }
    if (prefs.mode === "region" && !prefs.region) {
      toast("请先框选要录制的区域", "warning");
      return;
    }
    await flushSettings();
    try {
      await start({ ...prefs });
    } catch {
      // The backend emits `recording://error`, which is shown as a toast.
    }
  };

  const handleOpenRegion = async () => {
    const monitors = useAppResources.getState().sources.monitors;
    const targetMonitor = prefs.monitorId ?? monitors.find((m) => m.isPrimary)?.id ?? null;
    try {
      await openRegionSelector(targetMonitor);
    } catch (error) {
      toast(errorText(error), "error");
    }
  };

  const handleCameraToggle = (enabled: boolean) => {
    updateRecording({ cameraEnabled: enabled }, { flush: true });
    if (!enabled) void syncCameraWindows([]).catch(() => {});
  };

  const toggleCameraDevice = (deviceId: string) => {
    if (!prefs) return;
    const current = prefs.cameraDevices ?? [];
    const next = current.includes(deviceId) ? current.filter((id) => id !== deviceId) : [...current, deviceId];
    updateRecording({ cameraDevices: next }, { flush: true });
  };

  const refreshCameras = async () => {
    setCameraLoading(true);
    try {
      const list = await listCameraDevices(true);
      setCameraDevices(list);
      if (list.length === 0) {
        toast("未检测到可用的摄像头设备", "warning");
        await syncCameraWindows([]).catch(() => {});
        return;
      }
      const current = useSettingsStore.getState().settings?.recording.cameraDevices ?? [];
      let selected = current.filter((id) => list.some((device) => device.deviceId === id));
      if (selected.length === 0) selected = [list[0].deviceId];
      if (selected.length !== current.length || selected.some((id, index) => id !== current[index])) {
        updateRecording({ cameraDevices: selected });
      }
      await syncCameraPreviews(list, selected);
    } catch (error) {
      toast(`无法访问摄像头：${errorText(error)}`, "error");
    } finally {
      setCameraLoading(false);
    }
  };

  const shortcutKeys = splitAccelerator(settings.shortcuts.toggleRecording);

  return (
    <div className="page anim-page recorder-page">
      <header className="page-header">
        <div>
          <h1 className="page-title">开始录制</h1>
          <p className="page-subtitle">选择录制范围与音频选项，轻点即可开始</p>
        </div>
        <div className="page-header-actions">
          <button
            type="button"
            className="icon-button bordered"
            title="打开设置"
            onClick={() => setPage("settings")}
          >
            <Settings size={17} strokeWidth={1.8} />
          </button>
        </div>
      </header>

      <div className="recorder-scroll">
        <div className="recorder-stack">
        <Card>
          <CardTitle hint="自动记住上次选择">录制范围</CardTitle>
          <SourceSelector
            prefs={prefs}
            onChange={(patch) => updateRecording(patch)}
            onOpenRegion={() => void handleOpenRegion()}
            onWindowPicked={handleWindowPicked}
          />
        </Card>

        <div className="recorder-main-grid">
          <div className="recorder-col">
          <Card>
            <CardTitle>音频</CardTitle>
            <div className="setting-rows">
              <div className="setting-row">
                <div className={`row-icon ${prefs.systemAudio ? "enabled" : ""}`}>
                  <Volume2 size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">系统声音</span>
                  {prefs.systemAudio ? (
                    devices.outputDevices.length > 0 ? (
                      <div className="row-device">
                        <Select
                          small
                          value={currentOutputDevice}
                          options={outputOptions}
                          onChange={(value) =>
                            updateRecording({ systemDeviceId: value === DEFAULT_DEVICE ? null : value })
                          }
                          placeholder="默认输出设备"
                        />
                      </div>
                    ) : (
                      <span className="row-desc">未检测到输出设备</span>
                    )
                  ) : (
                    <span className="row-desc">录制电脑播放的声音</span>
                  )}
                </div>
                <div className="row-control">
                  <Toggle
                    checked={prefs.systemAudio}
                    onChange={(checked) => updateRecording({ systemAudio: checked })}
                    ariaLabel="系统声音"
                  />
                </div>
              </div>

              <div className="setting-row">
                <div className={`row-icon ${prefs.microphone ? "enabled" : ""}`}>
                  <Mic size={17} strokeWidth={1.8} />
                </div>
                <div className="row-main">
                  <span className="row-title">麦克风</span>
                  {prefs.microphone ? (
                    devices.inputDevices.length > 0 ? (
                      <div className="row-device">
                        <Select
                          small
                          value={currentInputDevice}
                          options={inputOptions}
                          onChange={(value) =>
                            updateRecording({ micDeviceId: value === DEFAULT_DEVICE ? null : value })
                          }
                          placeholder="默认麦克风"
                        />
                      </div>
                    ) : (
                      <span className="row-desc">未检测到麦克风设备</span>
                    )
                  ) : (
                    <span className="row-desc">录制麦克风输入</span>
                  )}
                </div>
                <div className="row-control">
                  <Toggle
                    checked={prefs.microphone}
                    onChange={(checked) => updateRecording({ microphone: checked })}
                    ariaLabel="麦克风"
                  />
                </div>
              </div>
            </div>

            {prefs.microphone ? (
              <div className="level-row">
                <span className="level-label">输入电平</span>
                <AudioLevel level={micLevel} active={monitorActive} />
              </div>
            ) : null}
          </Card>

          <Card>
            <CardTitle>视频质量</CardTitle>
            <div className="field-stack">
              <div className="field">
                <div className="section-label">分辨率</div>
                <SegmentedControl
                  full
                  options={RESOLUTION_OPTIONS}
                  value={prefs.resolution}
                  onChange={(value) => updateRecording({ resolution: value })}
                />
              </div>
              <div className="field-row">
                <div className="field">
                  <div className="section-label">帧率 FPS</div>
                  <SegmentedControl
                    full
                    options={FPS_OPTIONS}
                    value={prefs.fps}
                    onChange={(value) => updateRecording({ fps: value })}
                  />
                </div>
                <div className="field">
                  <div className="section-label">画质</div>
                  <SegmentedControl
                    full
                    options={QUALITY_OPTIONS}
                    value={prefs.quality}
                    onChange={(value) => updateRecording({ quality: value })}
                  />
                </div>
              </div>
            </div>
          </Card>
          </div>

          <div className="recorder-col">
        <Card>
          <CardTitle hint="可多选，每个摄像头独立悬浮窗，可拖动与缩放">摄像头</CardTitle>
          <div className="setting-rows">
            <div className="setting-row">
              <div className={`row-icon ${prefs.cameraEnabled ? "enabled" : ""}`}>
                <Video size={17} strokeWidth={1.8} />
              </div>
              <div className="row-main">
                <span className="row-title">摄像头录制</span>
                <span className="row-desc">
                  {prefs.cameraEnabled
                    ? cameraDevices.length === 0
                      ? "正在检测摄像头设备…"
                      : `已开启 · 已选 ${(prefs.cameraDevices ?? []).filter((id) => cameraDevices.some((d) => d.deviceId === id)).length} 个摄像头，画面显示在悬浮小窗中`
                    : "开启后显示摄像头悬浮小窗，可选择电脑自带或外接摄像头"}
                </span>
              </div>
              <div className="row-control">
                <Toggle
                  checked={prefs.cameraEnabled}
                  onChange={handleCameraToggle}
                  ariaLabel="摄像头录制"
                />
              </div>
            </div>
          </div>
          {prefs.cameraEnabled ? (
            <div className="camera-panel">
              <div className="camera-panel-head">
                <span className="camera-panel-label">选择摄像头（可多选）</span>
                <button
                  type="button"
                  className="icon-button bordered camera-refresh-btn"
                  title="刷新摄像头列表"
                  aria-label="刷新摄像头列表"
                  disabled={cameraLoading}
                  onClick={() => void refreshCameras()}
                >
                  <RefreshCw size={14} className={cameraLoading ? "refresh-spinning" : ""} />
                </button>
              </div>
              {cameraDevices.length === 0 ? (
                <div className="camera-empty">
                  {cameraLoading ? "正在检测摄像头设备…" : "未检测到摄像头设备，请连接摄像头后点击刷新"}
                </div>
              ) : (
                <div className="camera-options">
                  {cameraDevices.map((device) => {
                    const active = (prefs.cameraDevices ?? []).includes(device.deviceId);
                    return (
                      <button
                        key={device.deviceId}
                        type="button"
                        className={`camera-option ${active ? "active" : ""}`}
                        aria-pressed={active}
                        onClick={() => toggleCameraDevice(device.deviceId)}
                      >
                        <span className={`camera-option-check ${active ? "checked" : ""}`}>
                          {active ? <Check size={12} strokeWidth={2.6} /> : null}
                        </span>
                        <Video size={14} strokeWidth={1.8} className="camera-option-icon" />
                        <span className="camera-option-name">{device.label}</span>
                      </button>
                    );
                  })}
                </div>
              )}
              <p className="camera-panel-hint">
                悬浮窗可直接按住拖动位置，拖拽四边或四角调整大小；悬浮窗画面会随屏幕录制一并录入。
              </p>
            </div>
          ) : null}
        </Card>

        <Card className="mouse-card">
          <div className="toggle-grid">
            <div className={`toggle-cell ${prefs.showCursor ? "enabled" : ""}`}>
              <div className="toggle-cell-icon">
                <MousePointer2 size={16} strokeWidth={1.8} />
              </div>
              <div className="toggle-cell-text">
                <span className="toggle-cell-title">显示鼠标指针</span>
                <span className="toggle-cell-desc">保留录制画面光标</span>
              </div>
              <Toggle
                checked={prefs.showCursor}
                onChange={(checked) => updateRecording({ showCursor: checked })}
                ariaLabel="显示鼠标指针"
              />
            </div>
            <div className={`toggle-cell ${prefs.mouseTrail ? "enabled" : ""}`}>
              <div className="toggle-cell-icon">
                <Spline size={16} strokeWidth={1.8} />
              </div>
              <div className="toggle-cell-text">
                <span className="toggle-cell-title">鼠标轨迹</span>
                <span className="toggle-cell-desc">显示路径拖尾特效</span>
              </div>
              <Toggle
                checked={prefs.mouseTrail}
                onChange={(checked) => updateRecording({ mouseTrail: checked })}
                ariaLabel="鼠标轨迹"
              />
            </div>
            <div className={`toggle-cell ${prefs.clickEffect ? "enabled" : ""}`}>
              <div className="toggle-cell-icon">
                <MousePointerClick size={16} strokeWidth={1.8} />
              </div>
              <div className="toggle-cell-text">
                <span className="toggle-cell-title">点击效果</span>
                <span className="toggle-cell-desc">点击时显示波纹反馈</span>
              </div>
              <Toggle
                checked={prefs.clickEffect}
                onChange={(checked) => updateRecording({ clickEffect: checked })}
                ariaLabel="鼠标点击效果"
              />
            </div>
          </div>
        </Card>
          </div>
        </div>
        </div>
      </div>

      <div className="record-action">
          <Button variant="primary" size="xl" className="record-button" onClick={() => void handleStart()}>
            <span className="record-dot" aria-hidden="true" />
            开始录制
          </Button>
          <p className="record-hint">
            按下
            {shortcutKeys.map((key, index) => (
              <span key={`${key}-${index}`} style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
                {index > 0 ? <span>+</span> : null}
                <kbd>{key}</kbd>
              </span>
            ))}
            可随时开始或停止录制
          </p>
      </div>
    </div>
  );
}
