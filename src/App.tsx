import { useMemo } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import ControlCenter from "./components/ControlCenter";
import Dock from "./components/Dock";
import MenuBar from "./components/MenuBar";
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
      ) : (
        <Dock />
      )}
    </main>
  );
}

export default App;
