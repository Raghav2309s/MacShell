import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "framer-motion";
import {
  Activity,
  ArrowDown,
  Battery,
  BatteryCharging,
  Command,
  Cpu,
  MemoryStick,
  PlugZap,
  SlidersHorizontal,
  Sparkles,
  X,
} from "lucide-react";

export interface SystemMetrics {
  cpu_percent: number;
  ram_percent: number;
  net_rx_kbps: number;
  battery_percent: number | null;
  is_charging: boolean;
  active_app_name: string;
  active_window_title: string;
}

type MenuKey = "File" | "Edit" | "View" | "Window" | "Help";

interface MenuItemAction {
  label: string;
  shortcut?: string;
  action: () => void;
}

const MENUBAR_BASE_HEIGHT = 34;
const METRICS_POLL_MS = 1500;

const INITIAL_METRICS: SystemMetrics = {
  cpu_percent: 0,
  ram_percent: 0,
  net_rx_kbps: 0,
  battery_percent: null,
  is_charging: false,
  active_app_name: "MacShell",
  active_window_title: "",
};

function formatMenuClock(date: Date): string {
  const weekday = date.toLocaleDateString("en-US", { weekday: "short" });
  const month = date.toLocaleDateString("en-US", { month: "short" });
  const day = date.getDate();
  const time = date.toLocaleTimeString("en-US", {
    hour: "numeric",
    minute: "2-digit",
    hour12: true,
  });
  return `${weekday} ${month} ${day} ${time}`;
}

export function MenuBar() {
  const [metrics, setMetrics] = useState<SystemMetrics>(INITIAL_METRICS);
  const [clock, setClock] = useState<string>(() => formatMenuClock(new Date()));
  const [openMenu, setOpenMenu] = useState<MenuKey | null>(null);
  const [controlCenterOpen, setControlCenterOpen] = useState(false);
  const [islandExpanded, setIslandExpanded] = useState(false);
  const [islandNotice, setIslandNotice] = useState<string | null>(null);
  const noticeTimerRef = useRef<number | null>(null);

  const showIslandActivity = useCallback((message: string, autoCollapseMs = 3500) => {
    setIslandNotice(message);
    setIslandExpanded(true);
    if (noticeTimerRef.current !== null) {
      window.clearTimeout(noticeTimerRef.current);
    }
    noticeTimerRef.current = window.setTimeout(() => {
      setIslandExpanded(false);
      setIslandNotice(null);
      noticeTimerRef.current = null;
    }, autoCollapseMs);
  }, []);

  const refreshMetrics = useCallback(async () => {
    try {
      const next = await invoke<SystemMetrics>("get_system_metrics");
      setMetrics(next);
    } catch (error) {
      console.error("Failed to fetch system metrics:", error);
    }
  }, []);

  useEffect(() => {
    void refreshMetrics();
    const metricsTimer = window.setInterval(() => {
      void refreshMetrics();
    }, METRICS_POLL_MS);

    const clockTimer = window.setInterval(() => {
      setClock(formatMenuClock(new Date()));
    }, 15000);

    return () => {
      window.clearInterval(metricsTimer);
      window.clearInterval(clockTimer);
    };
  }, [refreshMetrics]);

  useEffect(() => {
    const unlistenPromise = listen<Array<{ name: string }>>(
      "pinned-apps-updated",
      (event) => {
        showIslandActivity(
          `Dock updated (${event.payload.length} pinned apps)`,
          3000,
        );
      },
    );

    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
      if (noticeTimerRef.current !== null) {
        window.clearTimeout(noticeTimerRef.current);
      }
    };
  }, [showIslandActivity]);

  // Expand the transparent menubar window only while overlays are open so clicks pass through below 34px at rest.
  useEffect(() => {
    let targetHeight = MENUBAR_BASE_HEIGHT;
    if (controlCenterOpen) {
      targetHeight = 270;
    } else if (openMenu !== null) {
      targetHeight = 220;
    } else if (islandExpanded) {
      targetHeight = 148;
    }

    void invoke("set_menubar_height", { height: targetHeight }).catch((err) => {
      console.error("Failed to resize menubar height:", err);
    });
  }, [openMenu, controlCenterOpen, islandExpanded]);

  useEffect(() => {
    const closeAll = () => {
      setOpenMenu(null);
      setControlCenterOpen(false);
      setIslandExpanded(false);
    };

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        closeAll();
      }
    };

    window.addEventListener("blur", closeAll);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("blur", closeAll);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, []);

  const launchTarget = (path: string) => {
    setOpenMenu(null);
    setControlCenterOpen(false);
    void invoke("focus_or_launch_app", { path });
  };

  const menus: Record<MenuKey, MenuItemAction[]> = {
    File: [
      {
        label: "Open File Explorer",
        shortcut: "Win+E",
        action: () => launchTarget("explorer.exe"),
      },
      {
        label: "Open Terminal",
        shortcut: "Win+T",
        action: () => launchTarget("wt.exe"),
      },
      {
        label: "Open Notepad",
        action: () => launchTarget("notepad.exe"),
      },
    ],
    Edit: [
      {
        label: "Windows Settings",
        shortcut: "Win+I",
        action: () => launchTarget("ms-settings:"),
      },
      {
        label: "Calculator",
        action: () => launchTarget("calc.exe"),
      },
    ],
    View: [
      {
        label: islandExpanded ? "Collapse Dynamic Island" : "Expand Dynamic Island",
        action: () => {
          setOpenMenu(null);
          setControlCenterOpen(false);
          setIslandExpanded((prev) => !prev);
        },
      },
      {
        label: "Refresh System Metrics",
        action: () => {
          setOpenMenu(null);
          void refreshMetrics();
          showIslandActivity("System metrics refreshed", 2200);
        },
      },
    ],
    Window: [
      {
        label: "Open Task Manager",
        shortcut: "Ctrl+Shift+Esc",
        action: () => launchTarget("taskmgr.exe"),
      },
      {
        label: "Control Center",
        action: () => {
          setOpenMenu(null);
          setControlCenterOpen((prev) => !prev);
        },
      },
    ],
    Help: [
      {
        label: "About MacShell",
        action: () => {
          setOpenMenu(null);
          showIslandActivity("MacShell • Windows Desktop Shell", 3500);
        },
      },
    ],
  };

  const menuKeys: MenuKey[] = ["File", "Edit", "View", "Window", "Help"];

  const hasOverlays = openMenu !== null || controlCenterOpen || islandExpanded;

  return (
    <div
      className="relative h-full w-full select-none"
      onMouseDown={() => {
        if (hasOverlays) {
          setOpenMenu(null);
          setControlCenterOpen(false);
          setIslandExpanded(false);
        }
      }}
    >
      {/* Top 34px Frosted-Glass Menu Bar */}
      <header
        onMouseDown={(e) => e.stopPropagation()}
        className="relative z-20 flex h-[34px] w-full items-center justify-between border-b border-white/10 bg-black/45 px-3 text-xs text-white backdrop-blur-xl"
      >
        {/* Left: MacShell Icon + Active Foreground App + Menus */}
        <div className="flex items-center gap-1">
          <button
            type="button"
            aria-label="MacShell"
            onClick={() => {
              setControlCenterOpen(false);
              setOpenMenu(null);
              showIslandActivity(`Active: ${metrics.active_app_name}`, 2500);
            }}
            className="flex cursor-pointer items-center justify-center rounded-md px-1.5 py-1 text-white/95 transition-colors hover:bg-white/15 focus:outline-none"
          >
            <Command className="h-3.5 w-3.5" strokeWidth={2.2} />
          </button>

          <span className="max-w-[160px] truncate px-1.5 font-semibold tracking-tight text-white">
            {metrics.active_app_name}
          </span>

          <nav aria-label="Menu Bar Menus" className="ml-0.5 flex items-center">
            {menuKeys.map((key) => {
              const isSelected = openMenu === key;
              return (
                <div key={key} className="relative">
                  <button
                    type="button"
                    onClick={() => {
                      setControlCenterOpen(false);
                      setIslandExpanded(false);
                      setOpenMenu((prev) => (prev === key ? null : key));
                    }}
                    onMouseEnter={() => {
                      if (openMenu !== null && openMenu !== key) {
                        setOpenMenu(key);
                      }
                    }}
                    className={`cursor-pointer rounded-md px-2 py-1 font-medium transition-colors focus:outline-none ${
                      isSelected
                        ? "bg-white/20 text-white"
                        : "text-white/85 hover:bg-white/10 hover:text-white"
                    }`}
                  >
                    {key}
                  </button>

                  <AnimatePresence>
                    {isSelected && (
                      <motion.div
                        initial={{ opacity: 0, y: -4, scale: 0.98 }}
                        animate={{ opacity: 1, y: 0, scale: 1 }}
                        exit={{ opacity: 0, y: -4, scale: 0.98 }}
                        transition={{ duration: 0.12 }}
                        onMouseDown={(e) => e.stopPropagation()}
                        className="absolute left-0 top-8 z-40 min-w-[205px] rounded-xl border border-white/15 bg-neutral-900/90 p-1.5 shadow-2xl backdrop-blur-2xl"
                      >
                        {menus[key].map((item) => (
                          <button
                            key={item.label}
                            type="button"
                            onClick={item.action}
                            className="flex w-full cursor-pointer items-center justify-between gap-4 rounded-lg px-2.5 py-1.5 text-left text-xs text-white/90 transition-colors hover:bg-white/15 hover:text-white focus:outline-none"
                          >
                            <span>{item.label}</span>
                            {item.shortcut && (
                              <span className="text-[10px] text-white/45">
                                {item.shortcut}
                              </span>
                            )}
                          </button>
                        ))}
                      </motion.div>
                    )}
                  </AnimatePresence>
                </div>
              );
            })}
          </nav>
        </div>

        {/* Right: Live Telemetry + Control Center + Clock */}
        <div className="flex items-center gap-2.5 text-[11px] font-medium text-white/90">
          <div
            title="Network Download Speed"
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 text-white/85"
          >
            <ArrowDown className="h-3 w-3 text-sky-400" />
            <span className="tabular-nums">
              {metrics.net_rx_kbps.toFixed(1)} KB/s
            </span>
          </div>

          <div
            title="CPU Usage"
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 text-white/85"
          >
            <Cpu className="h-3 w-3 text-emerald-400" />
            <span className="tabular-nums">
              CPU {Math.round(metrics.cpu_percent)}%
            </span>
          </div>

          <div
            title="Memory Usage"
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 text-white/85"
          >
            <MemoryStick className="h-3 w-3 text-violet-400" />
            <span className="tabular-nums">
              RAM {Math.round(metrics.ram_percent)}%
            </span>
          </div>

          <div
            title={
              metrics.battery_percent !== null
                ? metrics.is_charging
                  ? "Battery Charging"
                  : "On Battery"
                : "AC Power"
            }
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 text-white/90"
          >
            {metrics.battery_percent !== null ? (
              <>
                {metrics.is_charging ? (
                  <BatteryCharging className="h-3.5 w-3.5 text-emerald-400" />
                ) : (
                  <Battery className="h-3.5 w-3.5 text-white/85" />
                )}
                <span className="tabular-nums">{metrics.battery_percent}%</span>
              </>
            ) : (
              <>
                <PlugZap className="h-3.5 w-3.5 text-emerald-400" />
                <span>AC</span>
              </>
            )}
          </div>

          <button
            type="button"
            aria-label="Toggle Control Center"
            onClick={() => {
              setOpenMenu(null);
              setIslandExpanded(false);
              setControlCenterOpen((prev) => !prev);
            }}
            className={`flex cursor-pointer items-center justify-center rounded-md p-1 transition-colors focus:outline-none ${
              controlCenterOpen
                ? "bg-white/25 text-white"
                : "text-white/85 hover:bg-white/15 hover:text-white"
            }`}
          >
            <SlidersHorizontal className="h-3.5 w-3.5" />
          </button>

          <span className="whitespace-nowrap pl-0.5 font-medium text-white/95 tabular-nums">
            {clock}
          </span>
        </div>
      </header>

      {/* Centered Black Dynamic Island Pill */}
      <div
        onMouseDown={(e) => e.stopPropagation()}
        className="pointer-events-none absolute left-1/2 top-[3px] z-30 -translate-x-1/2"
      >
        <motion.div
          layout
          onClick={() => {
            setOpenMenu(null);
            setControlCenterOpen(false);
            setIslandExpanded((prev) => !prev);
          }}
          transition={{ type: "spring", stiffness: 360, damping: 28 }}
          className={`pointer-events-auto cursor-pointer overflow-hidden border border-white/15 bg-black text-white shadow-[0_6px_24px_rgba(0,0,0,0.55)] ${
            islandExpanded
              ? "w-[340px] rounded-3xl px-4 py-3"
              : "flex h-[27px] min-w-[164px] max-w-[240px] items-center justify-center gap-2 rounded-full px-3.5"
          }`}
        >
          {!islandExpanded ? (
            <div className="flex items-center gap-2 truncate text-[11px] font-medium">
              <span className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.9)]" />
              <span className="truncate text-white/90">
                {islandNotice ?? metrics.active_app_name}
              </span>
            </div>
          ) : (
            <motion.div
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              transition={{ duration: 0.15 }}
              className="flex flex-col gap-2.5"
            >
              <div className="flex items-start justify-between gap-2">
                <div className="flex items-center gap-2 min-w-0">
                  <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-white/10 text-emerald-400">
                    <Sparkles className="h-3.5 w-3.5" />
                  </div>
                  <div className="min-w-0">
                    <div className="truncate text-xs font-semibold text-white">
                      {islandNotice ?? metrics.active_app_name}
                    </div>
                    <div className="truncate text-[11px] text-white/60">
                      {metrics.active_window_title || "Live Activity & Telemetry"}
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  aria-label="Close Dynamic Island"
                  onClick={(e) => {
                    e.stopPropagation();
                    setIslandExpanded(false);
                    setIslandNotice(null);
                  }}
                  className="cursor-pointer rounded-full p-1 text-white/60 hover:bg-white/10 hover:text-white"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>

              <div className="grid grid-cols-3 gap-2 rounded-2xl bg-white/5 p-2 text-[11px]">
                <div className="flex flex-col items-center">
                  <span className="text-white/50">CPU</span>
                  <span className="font-semibold text-emerald-300 tabular-nums">
                    {Math.round(metrics.cpu_percent)}%
                  </span>
                </div>
                <div className="flex flex-col items-center">
                  <span className="text-white/50">RAM</span>
                  <span className="font-semibold text-violet-300 tabular-nums">
                    {Math.round(metrics.ram_percent)}%
                  </span>
                </div>
                <div className="flex flex-col items-center">
                  <span className="text-white/50">Network</span>
                  <span className="font-semibold text-sky-300 tabular-nums">
                    {metrics.net_rx_kbps.toFixed(1)} KB/s
                  </span>
                </div>
              </div>
            </motion.div>
          )}
        </motion.div>
      </div>

      {/* Control Center Popover */}
      <AnimatePresence>
        {controlCenterOpen && (
          <motion.div
            initial={{ opacity: 0, y: -6, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -6, scale: 0.97 }}
            transition={{ duration: 0.14 }}
            onMouseDown={(e) => e.stopPropagation()}
            className="absolute right-3 top-[40px] z-40 w-[272px] rounded-2xl border border-white/15 bg-neutral-900/90 p-3 text-xs text-white shadow-2xl backdrop-blur-2xl"
          >
            <div className="mb-2.5 flex items-center justify-between">
              <span className="font-semibold text-white">Control Center</span>
              <span className="text-[11px] text-white/50">Windows Live</span>
            </div>

            <div className="space-y-2.5">
              <div className="rounded-xl bg-white/10 p-2.5">
                <div className="mb-1 flex justify-between text-[11px]">
                  <span className="text-white/75">CPU Utilization</span>
                  <span className="font-semibold tabular-nums">
                    {Math.round(metrics.cpu_percent)}%
                  </span>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/15">
                  <div
                    className="h-full rounded-full bg-emerald-400 transition-all duration-300"
                    style={{ width: `${Math.min(100, metrics.cpu_percent)}%` }}
                  />
                </div>
              </div>

              <div className="rounded-xl bg-white/10 p-2.5">
                <div className="mb-1 flex justify-between text-[11px]">
                  <span className="text-white/75">Memory Usage</span>
                  <span className="font-semibold tabular-nums">
                    {Math.round(metrics.ram_percent)}%
                  </span>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/15">
                  <div
                    className="h-full rounded-full bg-violet-400 transition-all duration-300"
                    style={{ width: `${Math.min(100, metrics.ram_percent)}%` }}
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  onClick={() => launchTarget("ms-settings:")}
                  className="flex cursor-pointer items-center justify-center gap-1.5 rounded-xl bg-white/10 px-2.5 py-2 font-medium text-white/90 transition-colors hover:bg-white/20"
                >
                  <SlidersHorizontal className="h-3.5 w-3.5" />
                  <span>Settings</span>
                </button>
                <button
                  type="button"
                  onClick={() => launchTarget("taskmgr.exe")}
                  className="flex cursor-pointer items-center justify-center gap-1.5 rounded-xl bg-white/10 px-2.5 py-2 font-medium text-white/90 transition-colors hover:bg-white/20"
                >
                  <Activity className="h-3.5 w-3.5" />
                  <span>Task Mgr</span>
                </button>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

export default MenuBar;
