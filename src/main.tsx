import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./app/App";
import { RecordingToolbar } from "./components/RecordingToolbar/RecordingToolbar";
import { RegionSelector } from "./pages/RegionSelector/RegionSelector";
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

if (label === "toolbar") {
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
} else {
  root.render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}
