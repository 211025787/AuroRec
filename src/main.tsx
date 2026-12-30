import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./app/App";
import { RecordingToolbar } from "./components/RecordingToolbar/RecordingToolbar";
import { RegionSelector } from "./pages/RegionSelector/RegionSelector";
import { ShotOverlay } from "./components/ShotOverlay/ShotOverlay";
import { ScreenshotPicker } from "./pages/ScreenshotPicker/ScreenshotPicker";
import { LongShotMask } from "./components/LongShotMask/LongShotMask";
import { LongPreview } from "./components/LongPreview/LongPreview";
import { ImmersiveEditor } from "./pages/ImmersiveEditor/ImmersiveEditor";
import { CameraPreview } from "./pages/CameraPreview/CameraPreview";
import { WatermarkOverlay } from "./pages/WatermarkOverlay/WatermarkOverlay";
import { AnnotationOverlay } from "./pages/AnnotationOverlay/AnnotationOverlay";
import "./styles/tokens.css";
import "./styles/global.css";
import "./styles/animations.css";

/** Determine which window this document belongs to ("main", "toolbar", "region-select"). */
function currentWindowLabel(): string {
  try {
    return getCurrentWindow().label;
  } catch {
    return "main";
  }
}

const label = currentWindowLabel();
document.documentElement.dataset.surface = label;

const container = document.getElementById("root")!;
const root = ReactDOM.createRoot(container);

if (label === "annotate") {
  root.render(
    <React.StrictMode>
      <AnnotationOverlay />
    </React.StrictMode>,
  );
} else if (label === "watermark-overlay") {
  root.render(
    <React.StrictMode>
      <WatermarkOverlay />
    </React.StrictMode>,
  );
} else if (label.startsWith("camera-")) {
  root.render(
    <React.StrictMode>
      <CameraPreview />
    </React.StrictMode>,
  );
} else if (label === "toolbar") {
  root.render(
    <React.StrictMode>
      <RecordingToolbar />
    </React.StrictMode>,
  );
} else if (label === "region-select") {
  root.render(
    <React.StrictMode>
      <RegionSelector />
    </React.StrictMode>,
  );
} else if (label === "shot-overlay") {
  root.render(
    <React.StrictMode>
      <ShotOverlay />
    </React.StrictMode>,
  );
} else if (label === "shot-picker") {
  root.render(
    <React.StrictMode>
      <ScreenshotPicker />
    </React.StrictMode>,
  );
} else if (label === "long-mask") {
  root.render(
    <React.StrictMode>
      <LongShotMask />
    </React.StrictMode>,
  );
} else if (label === "long-preview") {
  root.render(
    <React.StrictMode>
      <LongPreview />
    </React.StrictMode>,
  );
} else if (label === "shot-immersive") {
  root.render(
    <React.StrictMode>
      <ImmersiveEditor />
    </React.StrictMode>,
  );
} else {
  root.render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}
