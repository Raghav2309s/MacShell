import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface Point {
  x: number;
  y: number;
}

export function ScreenshotOverlay() {
  const [start, setStart] = useState<Point | null>(null);
  const [current, setCurrent] = useState<Point | null>(null);
  const [capturing, setCapturing] = useState(false);

  useEffect(() => {
    const unlistenPromise = listen("screenshot-overlay-reset", () => {
      setStart(null);
      setCurrent(null);
      setCapturing(false);
    });

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setStart(null);
        setCurrent(null);
        void invoke("cancel_screenshot_overlay");
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, []);

  const rect =
    start && current
      ? {
          left: Math.min(start.x, current.x),
          top: Math.min(start.y, current.y),
          width: Math.abs(current.x - start.x),
          height: Math.abs(current.y - start.y),
        }
      : null;

  const dpr = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
  const physicalW = rect ? Math.round(rect.width * dpr) : 0;
  const physicalH = rect ? Math.round(rect.height * dpr) : 0;

  const handleMouseUp = async () => {
    if (!rect || capturing) {
      setStart(null);
      setCurrent(null);
      return;
    }

    if (rect.width < 8 || rect.height < 8) {
      setStart(null);
      setCurrent(null);
      return;
    }

    setCapturing(true);
    const selection = { ...rect };
    setStart(null);
    setCurrent(null);

    try {
      await invoke("capture_screen_region", {
        x: selection.left,
        y: selection.top,
        width: selection.width,
        height: selection.height,
      });
    } catch (error) {
      console.error("Failed to capture region:", error);
      void invoke("cancel_screenshot_overlay");
    } finally {
      setCapturing(false);
    }
  };

  return (
    <div
      onMouseDown={(e) => {
        if (e.button === 2) {
          setStart(null);
          setCurrent(null);
          void invoke("cancel_screenshot_overlay");
          return;
        }
        if (e.button !== 0 || capturing) return;
        const pt = { x: e.clientX, y: e.clientY };
        setStart(pt);
        setCurrent(pt);
      }}
      onMouseMove={(e) => {
        if (!start || capturing) return;
        setCurrent({ x: e.clientX, y: e.clientY });
      }}
      onMouseUp={() => void handleMouseUp()}
      onContextMenu={(e) => {
        e.preventDefault();
        setStart(null);
        setCurrent(null);
        void invoke("cancel_screenshot_overlay");
      }}
      className="relative h-screen w-screen cursor-crosshair overflow-hidden select-none"
      style={{
        backgroundColor: rect ? "transparent" : "rgba(0, 0, 0, 0.35)",
      }}
    >
      {/* Top instruction pill */}
      {!rect && (
        <div className="pointer-events-none absolute left-1/2 top-12 -translate-x-1/2 rounded-full border border-white/20 bg-neutral-900/85 px-4 py-1.5 text-xs font-medium text-white shadow-xl backdrop-blur-xl">
          Drag to select screenshot region • Esc or Right-Click to cancel
        </div>
      )}

      {/* Selection cutout and live dimensions badge */}
      {rect && (
        <div
          className="pointer-events-none absolute border border-white/90"
          style={{
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
            boxShadow: "0 0 0 9999px rgba(0, 0, 0, 0.42)",
          }}
        >
          <div
            className="absolute -bottom-7 right-0 whitespace-nowrap rounded-md border border-white/20 bg-neutral-950/90 px-2 py-0.5 text-[11px] font-semibold text-white shadow-lg tabular-nums"
            style={
              rect.top + rect.height + 32 > window.innerHeight
                ? { bottom: "auto", top: 6, right: 6 }
                : undefined
            }
          >
            {physicalW} × {physicalH}
          </div>
        </div>
      )}
    </div>
  );
}

export default ScreenshotOverlay;
