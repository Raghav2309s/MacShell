import { useMemo } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import ControlCenter from "./components/ControlCenter";
import Dock from "./components/Dock";
import GenieOverlay from "./components/GenieOverlay";
import MenuBar from "./components/MenuBar";
import ScreenshotOverlay from "./components/ScreenshotOverlay";
import ScreenshotPreview from "./components/ScreenshotPreview";
import Widgets from "./components/Widgets";
import "./App.css";

function getWindowLabel(): string {
  try {
    return getCurrentWebviewWindow().label;
  } catch {
    return "main";
  }
}

function App() {
  const windowLabel = useMemo(() => getWindowLabel(), []);

  return (
    <main className="h-screen w-screen bg-transparent">
      {windowLabel === "menubar" ? (
        <MenuBar />
      ) : windowLabel === "control-center" ? (
        <ControlCenter />
      ) : windowLabel === "widgets" ? (
        <Widgets />
      ) : windowLabel === "screenshot-overlay" ? (
        <ScreenshotOverlay />
      ) : windowLabel === "screenshot-preview" ? (
        <ScreenshotPreview />
      ) : windowLabel === "genie-overlay" ? (
        <GenieOverlay />
      ) : (
        <Dock />
      )}
    </main>
  );
}

export default App;
