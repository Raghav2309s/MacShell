import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "framer-motion";
import {
  ArrowDown,
  Battery,
  BatteryCharging,
  Camera,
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

interface ScreenshotCapturedPayload {
  file_path: string;
  file_name: string;
  width: number;
  height: number;
}

type MenuKey = "MacShell" | "File" | "Edit" | "View" | "Window" | "Help";

interface MenuItemAction {
  label: string;
  shortcut?: string;
  action: () => void;
}

const MENUBAR_BASE_HEIGHT = 34;
const MENUBAR_DROPDOWN_HEIGHT = 260;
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
  const [islandExpanded, setIslandExpanded] = useState(false);
  const [islandNotice, setIslandNotice] = useState<string | null>(null);
  const [islandIcon, setIslandIcon] = useState<"sparkle" | "camera">("sparkle");
  const noticeTimerRef = useRef<number | null>(null);

  const showIslandActivity = useCallback(
    (message: string, autoCollapseMs = 3500, icon: "sparkle" | "camera" = "sparkle") => {
      setIslandIcon(icon);
      setIslandNotice(message);
      setIslandExpanded(true);
      if (noticeTimerRef.current !== null) {
        window.clearTimeout(noticeTimerRef.current);
      }
      noticeTimerRef.current = window.setTimeout(() => {
        setIslandExpanded(false);
        setIslandNotice(null);
        setIslandIcon("sparkle");
        noticeTimerRef.current = null;
      }, autoCollapseMs);
    },
    [],
  );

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
    const unlistenPinned = listen<Array<{ name: string }>>(
      "pinned-apps-updated",
      (event) => {
        showIslandActivity(
          `Dock updated (${event.payload.length} pinned apps)`,
          3000,
        );
      },
    );

    const unlistenScreenshot = listen<ScreenshotCapturedPayload>(
      "screenshot-captured",
      (event) => {
        const { file_name, width, height } = event.payload;
        showIslandActivity(
          `Screenshot Saved • ${file_name} (${width}×${height})`,
          4000,
          "camera",
        );
      },
    );

    return () => {
      void unlistenPinned.then((unlisten) => unlisten());
      void unlistenScreenshot.then((unlisten) => unlisten());
      if (noticeTimerRef.current !== null) {
        window.clearTimeout(noticeTimerRef.current);
      }
    };
  }, [showIslandActivity]);

  // Dynamically expand menubar window to 260px when any dropdown menu is open, restoring to 34px on close.
  useEffect(() => {
    let targetHeight = MENUBAR_BASE_HEIGHT;
    if (openMenu !== null) {
      targetHeight = MENUBAR_DROPDOWN_HEIGHT;
    } else if (islandExpanded) {
      targetHeight = 148;
    }

    void invoke("set_menubar_height", { height: targetHeight }).catch((err) => {
      console.error("Failed to resize menubar height:", err);
    });
  }, [openMenu, islandExpanded]);

  useEffect(() => {
    const closeAll = () => {
      setOpenMenu(null);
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
    void invoke("focus_or_launch_app", { path });
  };

  const handleToggleControlCenter = () => {
    setOpenMenu(null);
    setIslandExpanded(false);
    void invoke("toggle_control_center").catch((err) => {
      console.error("Failed to toggle Control Center:", err);
    });
  };

  const menus: Record<MenuKey, MenuItemAction[]> = {
    MacShell: [
      {
        label: "About MacShell",
        action: () => {
          setOpenMenu(null);
          showIslandActivity("MacShell • Windows Desktop Shell", 3500);
        },
      },
      {
        label: "Show/Hide Widgets",
        action: () => {
          setOpenMenu(null);
          void invoke("toggle_widgets");
        },
      },
      {
        label: "Show/Hide Dock",
        action: () => {
          setOpenMenu(null);
          void invoke("toggle_dock");
        },
      },
      {
        label: "Take Screenshot",
        shortcut: "Region",
        action: () => {
          setOpenMenu(null);
          void invoke("start_screenshot_overlay");
        },
      },
      {
        label: "Quit MacShell",
        action: () => {
          setOpenMenu(null);
          void invoke("quit_app");
        },
      },
    ],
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
      {
        label: "Capture Region Screenshot",
        action: () => {
          setOpenMenu(null);
          void invoke("start_screenshot_overlay");
        },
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
          setIslandExpanded((prev) => !prev);
        },
      },
      {
        label: "Toggle Desktop Widgets",
        action: () => {
          setOpenMenu(null);
          void invoke("toggle_widgets");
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
        label: "Minimize",
        shortcut: "Genie",
        action: () => {
          setOpenMenu(null);
          void invoke("minimize_active_window");
        },
      },
      {
        label: "Open Task Manager",
        shortcut: "Ctrl+Shift+Esc",
        action: () => launchTarget("taskmgr.exe"),
      },
      {
        label: "Control Center",
        action: handleToggleControlCenter,
      },
      {
        label: "Show/Hide Dock",
        action: () => {
          setOpenMenu(null);
          void invoke("toggle_dock");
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
  const hasOverlays = openMenu !== null || islandExpanded;

  const renderDropdown = (menuKey: MenuKey) => (
    <AnimatePresence>
      {openMenu === menuKey && (
        <motion.div
          initial={{ opacity: 0, y: -4, scale: 0.98 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: -4, scale: 0.98 }}
          transition={{ duration: 0.12 }}
          onMouseDown={(e) => e.stopPropagation()}
          className="absolute left-0 top-8 z-40 min-w-[215px] rounded-xl border border-white/15 bg-neutral-900/92 p-1.5 shadow-2xl backdrop-blur-2xl"
        >
          {menus[menuKey].map((item) => (
            <button
              key={item.label}
              type="button"
              onClick={item.action}
              className="flex w-full cursor-pointer items-center justify-between gap-4 rounded-lg px-2.5 py-1.5 text-left text-xs text-white/90 transition-colors hover:bg-[#007AFF] hover:text-white focus:outline-none"
            >
              <span>{item.label}</span>
              {item.shortcut && (
                <span className="text-[10px] text-white/55">{item.shortcut}</span>
              )}
            </button>
          ))}
        </motion.div>
      )}
    </AnimatePresence>
  );

  return (
    <div
      className="relative h-full w-full select-none"
      onMouseDown={() => {
        if (hasOverlays) {
          setOpenMenu(null);
          setIslandExpanded(false);
        }
      }}
      onMouseLeave={() => {
        if (openMenu !== null) {
          setOpenMenu(null);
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
          <div className="relative">
            <button
              type="button"
              aria-label="MacShell Menu"
              onClick={() => {
                setIslandExpanded(false);
                setOpenMenu((prev) => (prev === "MacShell" ? null : "MacShell"));
              }}
              onMouseEnter={() => {
                if (openMenu !== null && openMenu !== "MacShell") {
                  setOpenMenu("MacShell");
                }
              }}
              className={`flex cursor-pointer items-center justify-center rounded-md px-1.5 py-1 transition-colors focus:outline-none ${
                openMenu === "MacShell"
                  ? "bg-white/20 text-white"
                  : "text-white/95 hover:bg-white/15"
              }`}
            >
              <Command className="h-3.5 w-3.5" strokeWidth={2.2} />
            </button>
            {renderDropdown("MacShell")}
          </div>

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
                  {renderDropdown(key)}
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
            onClick={handleToggleControlCenter}
            className="flex cursor-pointer items-center justify-center rounded-md p-1 text-white/85 transition-colors hover:bg-white/15 hover:text-white focus:outline-none"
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
                <div className="flex min-w-0 items-center gap-2">
                  <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-white/10 text-emerald-400">
                    {islandIcon === "camera" ? (
                      <Camera className="h-3.5 w-3.5 text-sky-400" />
                    ) : (
                      <Sparkles className="h-3.5 w-3.5" />
                    )}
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
    </div>
  );
}

export default MenuBar;
