import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { motion } from "framer-motion";
import { AppWindow, Layers, Monitor, RefreshCw, X } from "lucide-react";

interface WindowOverviewItem {
  hwnd_id: number;
  exe_name: string;
  app_name: string;
  title: string;
  is_minimized: boolean;
  is_focused: boolean;
  thumbnail_data_url: string;
  icon_data_url: string | null;
}

type MissionMode = "expose" | "switcher";

export function MissionControl() {
  const [mode, setMode] = useState<MissionMode>("expose");
  const [windows, setWindows] = useState<WindowOverviewItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [selectedSwitcherIndex, setSelectedSwitcherIndex] = useState(0);

  const loadWindows = useCallback(async () => {
    setLoading(true);
    try {
      const list = await invoke<WindowOverviewItem[]>("get_all_window_previews");
      setWindows(list);
      setSelectedSwitcherIndex((prev) =>
        list.length === 0 ? 0 : Math.min(prev, list.length - 1),
      );
    } catch (err) {
      console.error("Failed to load Mission Control windows:", err);
    } finally {
      setLoading(false);
    }
  }, []);

  const appSwitcherItems = useMemo(() => {
    const seen = new Set<string>();
    const grouped: WindowOverviewItem[] = [];
    for (const w of windows) {
      const key = w.exe_name.toLowerCase();
      if (!seen.has(key)) {
        seen.add(key);
        grouped.push(w);
      }
    }
    return grouped;
  }, [windows]);

  const hideOverlay = useCallback(() => {
    void invoke("hide_mission_control").catch(() => {});
  }, []);

  const focusWindow = useCallback(
    async (hwndId: number) => {
      hideOverlay();
      try {
        await invoke("focus_window_by_hwnd", { hwndId });
      } catch (err) {
        console.error("Failed to focus window:", err);
      }
    },
    [hideOverlay],
  );

  const closeWindow = useCallback(async (hwndId: number) => {
    try {
      await invoke("close_window_by_hwnd", { hwndId });
      setWindows((prev) => prev.filter((item) => item.hwnd_id !== hwndId));
    } catch {
      // Ignore close error
    }
  }, []);

  useEffect(() => {
    void loadWindows();
    const unlistenOpen = listen<string>("mission-control-opened", (event) => {
      const nextMode: MissionMode = event.payload === "switcher" ? "switcher" : "expose";
      setMode(nextMode);
      setSelectedSwitcherIndex(nextMode === "switcher" ? 1 : 0);
      void loadWindows();
    });

    const unlistenCycle = listen("mission-control-cycle", () => {
      setMode("switcher");
      setSelectedSwitcherIndex((prev) =>
        appSwitcherItems.length > 0 ? (prev + 1) % appSwitcherItems.length : 0,
      );
    });

    return () => {
      void unlistenOpen.then((u) => u());
      void unlistenCycle.then((u) => u());
    };
  }, [loadWindows, appSwitcherItems.length]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        hideOverlay();
        return;
      }

      if (mode === "switcher" && appSwitcherItems.length > 0) {
        if (e.key === "ArrowRight" || (e.key === "Tab" && !e.shiftKey)) {
          e.preventDefault();
          setSelectedSwitcherIndex((prev) => (prev + 1) % appSwitcherItems.length);
        } else if (e.key === "ArrowLeft" || (e.key === "Tab" && e.shiftKey)) {
          e.preventDefault();
          setSelectedSwitcherIndex(
            (prev) => (prev - 1 + appSwitcherItems.length) % appSwitcherItems.length,
          );
        } else if (e.key === "Enter") {
          e.preventDefault();
          const target = appSwitcherItems[selectedSwitcherIndex % appSwitcherItems.length];
          if (target) {
            void focusWindow(target.hwnd_id);
          }
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [mode, appSwitcherItems, selectedSwitcherIndex, hideOverlay, focusWindow]);

  return (
    <div
      onClick={hideOverlay}
      className="flex h-full w-full flex-col bg-black/55 p-8 text-white backdrop-blur-2xl select-none"
    >
      {/* Top Mode Bar */}
      <div
        onClick={(e) => e.stopPropagation()}
        className="mx-auto mb-6 flex w-full max-w-5xl items-center justify-between"
      >
        <div className="flex items-center gap-2">
          <div className="liquid-glass liquid-glass-dark flex items-center gap-1 rounded-full p-1">
            <button
              type="button"
              onClick={() => setMode("expose")}
              className={`flex cursor-pointer items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium transition-colors ${
                mode === "expose" ? "bg-[#007AFF] text-white" : "text-white/75 hover:text-white"
              }`}
            >
              <Monitor className="h-3.5 w-3.5" />
              <span>Mission Control</span>
              <span className="opacity-65">({windows.length})</span>
            </button>
            <button
              type="button"
              onClick={() => setMode("switcher")}
              className={`flex cursor-pointer items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium transition-colors ${
                mode === "switcher" ? "bg-[#007AFF] text-white" : "text-white/75 hover:text-white"
              }`}
            >
              <Layers className="h-3.5 w-3.5" />
              <span>App Switcher</span>
            </button>
          </div>
          <span className="hidden text-[11px] text-white/50 sm:inline">
            Ctrl+Up Mission Control • Alt+~ App Switcher • Esc Close
          </span>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => void loadWindows()}
            className="flex cursor-pointer items-center gap-1 rounded-full border border-white/15 bg-white/10 px-3 py-1 text-xs hover:bg-white/20"
          >
            <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
            <span>Refresh</span>
          </button>
          <button
            type="button"
            onClick={hideOverlay}
            aria-label="Close Mission Control"
            className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full border border-white/15 bg-white/10 hover:bg-white/20"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Main Content */}
      {mode === "switcher" ? (
        <div className="flex flex-1 items-center justify-center">
          <motion.div
            initial={{ scale: 0.94, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            transition={{ type: "spring", stiffness: 420, damping: 30 }}
            onClick={(e) => e.stopPropagation()}
            className="liquid-glass liquid-glass-dark flex max-w-[90vw] items-center gap-3 overflow-x-auto rounded-[28px] px-5 py-4"
          >
            {appSwitcherItems.length === 0 ? (
              <div className="px-6 py-4 text-xs text-white/60">No open app windows</div>
            ) : (
              appSwitcherItems.map((item, idx) => {
                const selected = idx === selectedSwitcherIndex % appSwitcherItems.length;
                return (
                  <button
                    key={item.hwnd_id}
                    type="button"
                    onMouseEnter={() => setSelectedSwitcherIndex(idx)}
                    onClick={() => void focusWindow(item.hwnd_id)}
                    className={`flex w-[92px] shrink-0 cursor-pointer flex-col items-center gap-2 rounded-2xl p-2.5 transition-all ${
                      selected
                        ? "scale-105 bg-white/20 ring-2 ring-[#007AFF]"
                        : "hover:bg-white/10"
                    }`}
                  >
                    <div className="flex h-14 w-14 items-center justify-center rounded-2xl bg-white/10 shadow-md">
                      {item.icon_data_url ? (
                        <img
                          src={item.icon_data_url}
                          alt={item.app_name}
                          draggable={false}
                          className="h-10 w-10 object-contain"
                        />
                      ) : (
                        <AppWindow className="h-8 w-8 text-white/80" />
                      )}
                    </div>
                    <span className="w-full truncate text-center text-[11px] font-medium">
                      {item.app_name}
                    </span>
                  </button>
                );
              })
            )}
          </motion.div>
        </div>
      ) : (
        <div
          onClick={(e) => e.stopPropagation()}
          className="mx-auto grid w-full max-w-6xl flex-1 auto-rows-max grid-cols-1 gap-4 overflow-y-auto pb-8 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4"
        >
          {windows.length === 0 ? (
            <div className="col-span-full py-20 text-center text-sm text-white/60">
              {loading ? "Capturing open windows..." : "No open application windows to display."}
            </div>
          ) : (
            windows.map((win) => (
              <motion.div
                key={win.hwnd_id}
                whileHover={{ y: -3, scale: 1.015 }}
                transition={{ type: "spring", stiffness: 360, damping: 26 }}
                className={`group relative flex cursor-pointer flex-col overflow-hidden rounded-2xl border bg-white/8 p-2.5 backdrop-blur-xl transition-colors ${
                  win.is_focused
                    ? "border-[#007AFF] bg-white/12 shadow-[0_0_0_1px_rgba(0,122,255,0.6)]"
                    : "border-white/15 hover:border-white/35 hover:bg-white/12"
                }`}
                onClick={() => void focusWindow(win.hwnd_id)}
              >
                <div className="mb-2 flex items-center justify-between gap-2 px-1">
                  <div className="flex min-w-0 items-center gap-2">
                    {win.icon_data_url ? (
                      <img
                        src={win.icon_data_url}
                        alt={win.app_name}
                        draggable={false}
                        className="h-4 w-4 shrink-0 object-contain"
                      />
                    ) : (
                      <AppWindow className="h-4 w-4 shrink-0 text-white/75" />
                    )}
                    <span className="truncate text-xs font-semibold">{win.title}</span>
                  </div>

                  <div className="flex shrink-0 items-center gap-1">
                    {win.is_minimized && (
                      <span className="rounded bg-white/15 px-1.5 py-0.5 text-[9px] text-white/75">
                        Min
                      </span>
                    )}
                    <button
                      type="button"
                      aria-label={`Close ${win.title}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        void closeWindow(win.hwnd_id);
                      }}
                      className="flex h-5 w-5 cursor-pointer items-center justify-center rounded-full bg-white/10 opacity-0 transition-opacity hover:bg-rose-500 group-hover:opacity-100"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  </div>
                </div>

                <div className="relative flex aspect-video w-full items-center justify-center overflow-hidden rounded-xl bg-black/45">
                  {win.thumbnail_data_url ? (
                    <img
                      src={win.thumbnail_data_url}
                      alt={win.title}
                      draggable={false}
                      className="h-full w-full object-contain"
                    />
                  ) : (
                    <div className="flex flex-col items-center gap-1.5 text-white/40">
                      {win.icon_data_url ? (
                        <img
                          src={win.icon_data_url}
                          alt={win.app_name}
                          className="h-10 w-10 object-contain opacity-80"
                        />
                      ) : (
                        <AppWindow className="h-9 w-9" />
                      )}
                      <span className="text-[10px]">{win.app_name}</span>
                    </div>
                  )}
                </div>
              </motion.div>
            ))
          )}
        </div>
      )}
    </div>
  );
}

export default MissionControl;
