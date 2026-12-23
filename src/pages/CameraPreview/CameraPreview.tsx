import { useEffect, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { VideoOff, X } from "lucide-react";
import { closeCameraWindow, getCameraPreviewContext, type CameraPreviewInfo } from "../../services/camera";
import { errorText } from "../../utils/errors";

type ResizeDir = "North" | "South" | "East" | "West" | "NorthWest" | "NorthEast" | "SouthWest" | "SouthEast";

const RESIZE_HANDLES: { className: string; direction: ResizeDir }[] = [
  { className: "n", direction: "North" },
  { className: "s", direction: "South" },
  { className: "e", direction: "East" },
  { className: "w", direction: "West" },
  { className: "nw", direction: "NorthWest" },
  { className: "ne", direction: "NorthEast" },
  { className: "sw", direction: "SouthWest" },
  { className: "se", direction: "SouthEast" },
];

/** Frameless floating camera preview window: live webcam feed, draggable by
 *  grabbing anywhere on the view, resizable from all edges/corners. */
export function CameraPreview() {
  const winRef = useRef(getCurrentWindow());
  const videoRef = useRef<HTMLVideoElement>(null);
  const [info, setInfo] = useState<CameraPreviewInfo | null>(null);
  const [stream, setStream] = useState<MediaStream | null>(null);
  const [status, setStatus] = useState<"loading" | "ready" | "error">("loading");
  const [error, setError] = useState("");

  useEffect(() => {
    let disposed = false;
    let activeStream: MediaStream | null = null;
    const win = winRef.current;
    (async () => {
      try {
        const ctx = await getCameraPreviewContext(win.label);
        if (disposed) return;
        setInfo(ctx);
        const constraints: MediaStreamConstraints = {
          audio: false,
          video:
            ctx.deviceId && !ctx.deviceId.startsWith("videoinput-")
              ? { deviceId: { exact: ctx.deviceId }, width: { ideal: 1280 }, height: { ideal: 720 } }
              : { width: { ideal: 1280 }, height: { ideal: 720 } },
        };
        const nextStream = await navigator.mediaDevices.getUserMedia(constraints);
        if (disposed) {
          nextStream.getTracks().forEach((track) => track.stop());
          return;
        }
        activeStream = nextStream;
        setStream(nextStream);
        setStatus("ready");
      } catch (err) {
        if (!disposed) {
          setError(errorText(err));
          setStatus("error");
        }
      }
    })();
    return () => {
      disposed = true;
      activeStream?.getTracks().forEach((track) => track.stop());
    };
  }, []);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    if (stream) {
      video.srcObject = stream;
      void video.play().catch(() => {});
    }
    return () => {
      if (video) video.srcObject = null;
    };
  }, [stream]);

  const onRootPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const target = event.target as HTMLElement;
    if (target.closest(".camera-close-btn") || target.closest(".camera-resize-handle")) return;
    event.preventDefault();
    void winRef.current.startDragging().catch(() => {});
  };

  const startResize = (direction: ResizeDir, event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    void winRef.current.startResizeDragging(direction).catch(() => {});
  };

  return (
    <div className={`camera-preview-root status-${status}`} onPointerDown={onRootPointerDown}>
      <video ref={videoRef} className="camera-preview-video" autoPlay playsInline muted />
      {status === "loading" ? (
        <div className="camera-preview-status">
          <span>正在打开摄像头…</span>
        </div>
      ) : null}
      {status === "error" ? (
        <div className="camera-preview-status error">
          <VideoOff size={24} strokeWidth={1.6} />
          <span>无法打开摄像头</span>
          <small title={error}>{error}</small>
        </div>
      ) : null}
      <div className="camera-preview-topbar">
        <span className="camera-preview-name">{info?.name ?? "摄像头"}</span>
        <button
          type="button"
          className="camera-close-btn"
          title="关闭摄像头窗口"
          aria-label="关闭摄像头窗口"
          onPointerDown={(event) => {
            event.preventDefault();
            event.stopPropagation();
          }}
          onMouseDown={(event) => event.stopPropagation()}
          onClick={(event) => {
            event.preventDefault();
            event.stopPropagation();
            void closeCameraWindow(winRef.current.label).catch(() => {});
          }}
        >
          <X size={14} />
        </button>
      </div>
      {RESIZE_HANDLES.map((handle) => (
        <div
          key={handle.className}
          className={`camera-resize-handle ${handle.className}`}
          onPointerDown={(event) => startResize(handle.direction, event)}
        />
      ))}
    </div>
  );
}
