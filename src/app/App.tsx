import { useEffect, useState } from "react";
import { useUiStore } from "../stores/uiStore";
import { startMainBridge } from "../services/sync";
import { useUpdateStore } from "../stores/updateStore";
import { confirmExit } from "../services/window";
import { errorText } from "../utils/errors";
import { Sidebar } from "../components/Sidebar/Sidebar";
import { TitleBar } from "../components/TitleBar/TitleBar";
import { ToastHost } from "../components/Toast/Toast";
import { TooltipLayer } from "../components/TooltipLayer/TooltipLayer";
import { Modal } from "../components/Modal/Modal";
import { UpdateDialog } from "../components/UpdateDialog/UpdateDialog";
import { Button } from "../components/Button/Button";
import { RecorderPage } from "../pages/Recorder/RecorderPage";
import { RecordingsPage } from "../pages/Recordings/RecordingsPage";
import { ScreenshotPage } from "../pages/Screenshot/ScreenshotPage";
import { SettingsPage } from "../pages/Settings/SettingsPage";

export default function App() {
  const page = useUiStore((state) => state.page);

  useEffect(() => {
    void startMainBridge().catch(() => {});
    void useUpdateStore.getState().init().catch(() => {});
  }, []);

  return (
    <>
      <div className="app-shell">
        <Sidebar />
        <TitleBar />
        <main className={`content page-${page}`} key={page}>
          {page === "recorder" ? (
            <RecorderPage />
          ) : page === "screenshot" ? (
            <ScreenshotPage />
          ) : page === "recordings" ? (
            <RecordingsPage />
          ) : (
            <SettingsPage />
          )}
        </main>
        <ToastHost />
        <TooltipLayer />
        <ExitConfirmModal />
      </div>
      <UpdateDialog />
    </>
  );
}

/** Prompt shown when the user tries to quit while a recording is active. */
function ExitConfirmModal() {
  const open = useUiStore((state) => state.exitConfirmOpen);
  const setOpen = useUiStore((state) => state.setExitConfirmOpen);
  const [busy, setBusy] = useState(false);

  const handleConfirm = async () => {
    setBusy(true);
    try {
      await confirmExit();
    } catch (error) {
      setBusy(false);
      useUiStore.getState().pushToast(errorText(error), "error");
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!busy) setOpen(false);
      }}
      title="仍在录制中"
    >
      <p className="modal-desc">
        当前正在录制屏幕。退出软件前需要先停止录制并保存文件，确定要停止录制并退出吗？
      </p>
      <div className="modal-actions">
        <Button variant="secondary" disabled={busy} onClick={() => setOpen(false)}>
          继续录制
        </Button>
        <Button variant="danger" loading={busy} onClick={() => void handleConfirm()}>
          停止并退出
        </Button>
      </div>
    </Modal>
  );
}
