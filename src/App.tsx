import { useMemo } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import AppLibrary from "./components/AppLibrary";
import ControlCenter from "./components/ControlCenter";
import Dock from "./components/Dock";
import GenieOverlay from "./components/GenieOverlay";
import MenuBar from "./components/MenuBar";
import MissionControl from "./components/MissionControl";
import NotificationDrawer from "./components/NotificationDrawer";
import QuickLook from "./components/QuickLook";
import ScreenshotOverlay from "./components/ScreenshotOverlay";
import ScreenshotPreview from "./components/ScreenshotPreview";
import Settings from "./components/Settings";
import Spotlight from "./components/Spotlight";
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
      ) : windowLabel === "app-library" ? (
        <AppLibrary />
      ) : windowLabel === "settings" ? (
        <Settings />
      ) : windowLabel === "spotlight" ? (
        <Spotlight />
      ) : windowLabel === "notification-drawer" ? (
        <NotificationDrawer />
      ) : windowLabel === "mission-control" ? (
        <MissionControl />
      ) : windowLabel === "quicklook" ? (
        <QuickLook />
      ) : (
        <Dock />
      )}
    </main>
  );
}

export default App;
