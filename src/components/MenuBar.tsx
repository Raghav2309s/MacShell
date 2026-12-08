import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "framer-motion";
import {
  AppWindow,
  ArrowDown,
  Battery,
  BatteryCharging,
  Camera,
  Command,
  Cpu,
  MemoryStick,
  PlugZap,
  Search,
  SlidersHorizontal,
  Sparkles,
  X,
} from "lucide-react";
import {
  DEFAULT_PREFERENCES,
  type MacShellPreferences,
  type MenuBarToolItem,
} from "../types/preferences";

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
  const [prefs, setPrefs] = useState<MacShellPreferences>(DEFAULT_PREFERENCES);
  const [darkMode, setDarkMode] = useState(true);
  const [customIcons, setCustomIcons] = useState<Record<string, string>>({});
  const [metrics, setMetrics] = useState<SystemMetrics>(INITIAL_METRICS);
  const [clock, setClock] = useState<string>(() => formatMenuClock(new Date()));
  const [openMenu, setOpenMenu] = useState<MenuKey | null>(null);
  const [islandExpanded, setIslandExpanded] = useState(false);
  const [islandNotice, setIslandNotice] = useState<string | null>(null);
  const [islandIcon, setIslandIcon] = useState<"sparkle" | "camera">("sparkle");
  const [isAutoHidden, setIsAutoHidden] = useState(false);
  const noticeTimerRef = useRef<number | null>(null);
  const fetchedIconPathsRef = useRef<Set<string>>(new Set());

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
    let cancelled = false;
    void Promise.all([
      invoke<MacShellPreferences>("get_preferences"),
      invoke<{ dark_mode: boolean }>("get_control_center_state"),
    ])
      .then(([loaded, cc]) => {
        if (!cancelled) {
          setPrefs(loaded);
          setDarkMode(cc.dark_mode);
        }
      })
      .catch(() => {});

    const unlistenPrefs = listen<MacShellPreferences>(
      "preferences-updated",
      (event) => {
        if (!cancelled) setPrefs(event.payload);
      },
    );

    const unlistenTheme = listen<boolean>("theme-changed", (event) => {
      if (!cancelled) setDarkMode(event.payload);
    });

    const unlistenAutoHide = listen<boolean>(
      "menubar-autohide-changed",
      (event) => {
        if (!cancelled) {
          setIsAutoHidden(event.payload);
          if (event.payload) {
            setOpenMenu(null);
            setIslandExpanded(false);
          }
        }
      },
    );

    return () => {
      cancelled = true;
      void unlistenPrefs.then((u) => u());
      void unlistenTheme.then((u) => u());
      void unlistenAutoHide.then((u) => u());
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    const customAppItems = prefs.menubarItems.filter(
      (item) =>
        item.kind === "app" &&
        item.path &&
        !fetchedIconPathsRef.current.has(item.path),
    );
    if (customAppItems.length === 0) return;

    for (const item of customAppItems) {
      if (item.path) fetchedIconPathsRef.current.add(item.path);
    }

    void Promise.all(
      customAppItems.map(async (item) => {
        if (!item.path) return null;
        try {
          const dataUrl = await invoke<string>("get_exe_icon", {
            path: item.path,
          });
          return [item.path, dataUrl] as const;
        } catch {
          return null;
        }
      }),
    ).then((results) => {
      if (cancelled) return;
      const next: Record<string, string> = {};
      for (const res of results) {
        if (res) next[res[0]] = res[1];
      }
      if (Object.keys(next).length > 0) {
        setCustomIcons((prev) => ({ ...prev, ...next }));
      }
    });

    return () => {
      cancelled = true;
    };
  }, [prefs.menubarItems]);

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

    void invoke("set_menubar_overlay_open", {
      open: openMenu !== null || islandExpanded,
    }).catch(() => {});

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

  const handleOpenSpotlight = (tab = "apps") => {
    setOpenMenu(null);
    setIslandExpanded(false);
    void invoke("toggle_spotlight", { tab }).catch((err) => {
      console.error("Failed to toggle Spotlight:", err);
    });
  };

  const menus: Record<MenuKey, MenuItemAction[]> = {
    MacShell: [
      {
        label: "About MacShell",
        action: () => {
          setOpenMenu(null);
          showIslandActivity("MacShell v2.0 • Liquid Glass Shell", 3500);
        },
      },
      {
        label: "Settings...",
        shortcut: "Prefs",
        action: () => {
          setOpenMenu(null);
          void invoke("open_settings_window");
        },
      },
      {
        label: "App Library...",
        action: () => {
          setOpenMenu(null);
          void invoke("open_app_library");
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
        label: "Quit MacShell",
        action: () => {
          setOpenMenu(null);
          void invoke("quit_app");
        },
      },
    ],
    File: [
      {
        label: "New Explorer Window",
        shortcut: "Win+E",
        action: () => launchTarget("explorer.exe"),
      },
      {
        label: "New Terminal Window",
        shortcut: "Win+T",
        action: () => launchTarget("wt.exe"),
      },
      {
        label: "New Note",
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
        label: "Clipboard History...",
        shortcut: "Alt+Space",
        action: () => handleOpenSpotlight("clipboard"),
      },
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
        label: "Spotlight Search...",
        shortcut: "Alt+Space",
        action: () => handleOpenSpotlight("apps"),
      },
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
        label: "Maximize / Restore",
        action: () => {
          setOpenMenu(null);
          void invoke("maximize_active_window");
        },
      },
      {
        label: "Close",
        shortcut: "Alt+F4",
        action: () => {
          setOpenMenu(null);
          void invoke("close_active_window");
        },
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
        label: "About MacShell v2.0",
        action: () => {
          setOpenMenu(null);
          showIslandActivity("MacShell v2.0 • Alt+Space for Spotlight", 3500);
        },
      },
    ],
  };

  const menuKeys: MenuKey[] = ["File", "Edit", "View", "Window", "Help"];
  const hasOverlays = openMenu !== null || islandExpanded;
  const islandEnabled =
    prefs.menubarItems.find((item) => item.id === "island")?.enabled ?? true;
  const rightBarItems = prefs.menubarItems.filter(
    (item) => item.enabled && item.id !== "island",
  );

  const renderDropdown = (menuKey: MenuKey) => (
    <AnimatePresence>
      {openMenu === menuKey && (
        <motion.div
          initial={{ opacity: 0, y: -4, scale: 0.98 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: -4, scale: 0.98 }}
          transition={{ duration: 0.12 }}
          onMouseDown={(e) => e.stopPropagation()}
          className={`liquid-glass absolute left-0 top-8 z-40 min-w-[218px] rounded-xl p-1.5 ${
            darkMode ? "liquid-glass-dark" : "liquid-glass-light"
          }`}
        >
          {menus[menuKey].map((item) => (
            <button
              key={item.label}
              type="button"
              onClick={item.action}
              className={`flex w-full cursor-pointer items-center justify-between gap-4 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors hover:bg-[#007AFF] hover:text-white focus:outline-none ${
                darkMode ? "text-white/90" : "text-neutral-900"
              }`}
            >
              <span>{item.label}</span>
              {item.shortcut && (
                <span className="text-[10px] opacity-60">{item.shortcut}</span>
              )}
            </button>
          ))}
        </motion.div>
      )}
    </AnimatePresence>
  );

  const renderRightToolItem = (item: MenuBarToolItem) => {
    if (item.kind === "app" && item.path) {
      const iconUrl = customIcons[item.path];
      return (
        <button
          key={item.id}
          type="button"
          title={`Launch ${item.label}`}
          onClick={() => launchTarget(item.path!)}
          className="flex cursor-pointer items-center gap-1 rounded-full border border-white/15 bg-white/10 px-2 py-0.5 text-[11px] font-medium transition-colors hover:bg-white/20"
        >
          {iconUrl ? (
            <img
              src={iconUrl}
              alt={item.label}
              draggable={false}
              className="h-3 w-3 object-contain"
            />
          ) : (
            <AppWindow className="h-3 w-3 text-[#007AFF]" />
          )}
          <span className="max-w-[90px] truncate">{item.label}</span>
        </button>
      );
    }

    switch (item.id) {
      case "network":
        return (
          <div
            key={item.id}
            title="Network Download Speed"
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 opacity-90"
          >
            <ArrowDown className="h-3 w-3 text-sky-400" />
            <span className="tabular-nums">
              {metrics.net_rx_kbps.toFixed(1)} KB/s
            </span>
          </div>
        );
      case "cpu":
        return (
          <div
            key={item.id}
            title="CPU Usage"
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 opacity-90"
          >
            <Cpu className="h-3 w-3 text-emerald-400" />
            <span className="tabular-nums">
              CPU {Math.round(metrics.cpu_percent)}%
            </span>
          </div>
        );
      case "ram":
        return (
          <div
            key={item.id}
            title="Memory Usage"
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 opacity-90"
          >
            <MemoryStick className="h-3 w-3 text-violet-400" />
            <span className="tabular-nums">
              RAM {Math.round(metrics.ram_percent)}%
            </span>
          </div>
        );
      case "battery":
        return (
          <div
            key={item.id}
            title={
              metrics.battery_percent !== null
                ? metrics.is_charging
                  ? "Battery Charging"
                  : "On Battery"
                : "AC Power"
            }
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 opacity-95"
          >
            {metrics.battery_percent !== null ? (
              <>
                {metrics.is_charging ? (
                  <BatteryCharging className="h-3.5 w-3.5 text-emerald-400" />
                ) : (
                  <Battery className="h-3.5 w-3.5" />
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
        );
      default:
        return null;
    }
  };

  return (
    <motion.div
      initial={false}
      animate={{
        y: isAutoHidden ? -40 : 0,
        opacity: isAutoHidden ? 0 : 1,
      }}
      transition={{ type: "spring", stiffness: 420, damping: 34 }}
      className="relative h-full w-full select-none"
      onMouseDown={() => {
        if (hasOverlays) {
          setOpenMenu(null);
          setIslandExpanded(false);
        }
      }}
    >
      {/* Top 34px Liquid Glass Menu Bar */}
      <header
        onMouseDown={(e) => e.stopPropagation()}
        style={{
          backdropFilter: "blur(28px) saturate(180%)",
          WebkitBackdropFilter: "blur(28px) saturate(180%)",
        }}
        className={`relative z-20 flex h-[34px] w-full items-center justify-between border-b px-3 text-xs ${
          darkMode
            ? "border-white/15 bg-black/50 text-white"
            : "border-white/50 bg-white/65 text-neutral-900"
        }`}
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
                  ? "bg-white/25"
                  : "hover:bg-white/15"
              }`}
            >
              <Command className="h-3.5 w-3.5" strokeWidth={2.2} />
            </button>
            {renderDropdown("MacShell")}
          </div>

          <span className="max-w-[160px] truncate px-1.5 font-semibold tracking-tight">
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
                      isSelected ? "bg-white/25" : "opacity-85 hover:bg-white/15 hover:opacity-100"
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

        {/* Right: Customizable Telemetry + Quick-Launch Pills + Spotlight + Control Center + Clock */}
        <div className="flex items-center gap-2 text-[11px] font-medium">
          {rightBarItems.map(renderRightToolItem)}

          <button
            type="button"
            aria-label="Spotlight Search"
            title="Spotlight Search (Alt+Space)"
            onClick={() => handleOpenSpotlight("apps")}
            className="flex cursor-pointer items-center justify-center rounded-md p-1 opacity-85 transition-colors hover:bg-white/15 hover:opacity-100 focus:outline-none"
          >
            <Search className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            aria-label="Toggle Control Center"
            onClick={handleToggleControlCenter}
            className="flex cursor-pointer items-center justify-center rounded-md p-1 opacity-85 transition-colors hover:bg-white/15 hover:opacity-100 focus:outline-none"
          >
            <SlidersHorizontal className="h-3.5 w-3.5" />
          </button>

          <span className="whitespace-nowrap pl-0.5 font-medium tabular-nums">
            {clock}
          </span>
        </div>
      </header>

      {/* Centered Black Dynamic Island Pill */}
      {islandEnabled && (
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
      )}
    </motion.div>
  );
}

export default MenuBar;
