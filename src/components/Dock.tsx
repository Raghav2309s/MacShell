import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  motion,
  useMotionValue,
  useSpring,
  useTransform,
  type MotionValue,
} from "framer-motion";
import {
  Activity,
  AppWindow,
  Calculator,
  Camera,
  Download,
  FileText,
  Folder,
  FolderOpen,
  Globe,
  Layers,
  LayoutGrid,
  Palette,
  Plus,
  Settings,
  Terminal,
  Trash2,
  X,
  type LucideIcon,
} from "lucide-react";
import {
  DEFAULT_PREFERENCES,
  type MacShellPreferences,
  type PinnedAppRecord,
  type RunningAppInfo,
  type UserFolders,
  type WindowPreviewData,
} from "../types/preferences";

interface FallbackVisual {
  icon: LucideIcon;
  gradient: string;
}

const FALLBACK_VISUALS: Record<string, FallbackVisual> = {
  "explorer.exe": { icon: FolderOpen, gradient: "from-sky-400 to-blue-600" },
  "msedge.exe": { icon: Globe, gradient: "from-cyan-400 to-indigo-600" },
  "wt.exe": { icon: Terminal, gradient: "from-zinc-700 to-zinc-900" },
  "notepad.exe": { icon: FileText, gradient: "from-amber-300 to-orange-500" },
  "calc.exe": { icon: Calculator, gradient: "from-emerald-400 to-teal-600" },
  "mspaint.exe": { icon: Palette, gradient: "from-pink-400 to-rose-600" },
  "taskmgr.exe": { icon: Activity, gradient: "from-violet-400 to-purple-600" },
  "ms-settings:": { icon: Settings, gradient: "from-slate-400 to-slate-600" },
};

const DEFAULT_FALLBACK: FallbackVisual = {
  icon: AppWindow,
  gradient: "from-indigo-400 to-blue-600",
};

const MAGNIFY_RADIUS = 140;
const MAX_SCALE = 1.55;
const SYNC_INTERVAL_MS = 1500;
const RECENTS_STORAGE_KEY = "macshell.dock.recentApps";

function loadRecentApps(): PinnedAppRecord[] {
  try {
    const raw = window.localStorage.getItem(RECENTS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (item): item is PinnedAppRecord =>
          typeof item?.name === "string" && typeof item?.path === "string",
      )
      .slice(0, 3);
  } catch {
    return [];
  }
}

function saveRecentApps(apps: PinnedAppRecord[]) {
  try {
    window.localStorage.setItem(RECENTS_STORAGE_KEY, JSON.stringify(apps.slice(0, 3)));
  } catch {
    // ignore storage quota errors
  }
}

function getExeFilename(appPath: string): string {
  const normalized = appPath.trim().toLowerCase();
  const parts = normalized.split(/[/\\]/);
  return parts[parts.length - 1] || normalized;
}

function getFallbackProcessCandidates(appPath: string): string[] {
  const normalized = appPath.trim().toLowerCase();
  if (normalized === "ms-settings:") {
    return ["systemsettings.exe"];
  }
  const exe = getExeFilename(normalized);
  if (exe === "wt.exe" || exe === "wt") {
    return ["wt.exe", "windowsterminal.exe"];
  }
  if (exe === "calc.exe" || exe === "calc") {
    return ["calc.exe", "calculatorapp.exe", "calculator.exe"];
  }
  return exe.endsWith(".exe") ? [exe] : [exe, `${exe}.exe`];
}

function getFallbackVisual(appPath: string): FallbackVisual {
  const key = appPath.trim().toLowerCase();
  const exe = getExeFilename(key);
  return FALLBACK_VISUALS[key] ?? FALLBACK_VISUALS[exe] ?? DEFAULT_FALLBACK;
}

/**
 * Parabolic cosine magnification:
 * s(d) = 1 + (s_max - 1) * (1 + cos(pi * d / R)) / 2
 */
function useParabolicDockMagnification(
  mouseX: MotionValue<number>,
  baseSize: number,
  magnificationEnabled: boolean,
) {
  const buttonRef = useRef<HTMLButtonElement>(null);

  const sizeTarget = useTransform(mouseX, (cursorX) => {
    const bounds = buttonRef.current?.getBoundingClientRect();
    if (!bounds || !magnificationEnabled || !Number.isFinite(cursorX)) {
      return baseSize;
    }
    const d = cursorX - bounds.x - bounds.width / 2;
    if (Math.abs(d) >= MAGNIFY_RADIUS) {
      return baseSize;
    }
    const scale =
      1 +
      ((MAX_SCALE - 1) * (1 + Math.cos((Math.PI * d) / MAGNIFY_RADIUS))) / 2;
    return baseSize * scale;
  });

  const size = useSpring(sizeTarget, {
    mass: 0.12,
    stiffness: 220,
    damping: 16,
  });

  const innerIconSize = useTransform(size, (s) => Math.round(s * 0.52));

  return { buttonRef, size, innerIconSize };
}

interface DockIconProps {
  app: PinnedAppRecord;
  iconDataUrl?: string;
  mouseX: MotionValue<number>;
  baseSize: number;
  magnificationEnabled: boolean;
  isActive: boolean;
  isPinned: boolean;
  isMenuOpen: boolean;
  preview: WindowPreviewData | null;
  isPreviewOpen: boolean;
  onActivate: (app: PinnedAppRecord, iconCenterX: number) => void;
  onOpenMenu: (app: PinnedAppRecord) => void;
  onPinOrUnpin: (app: PinnedAppRecord, isPinned: boolean) => void;
  onHoverStart: (app: PinnedAppRecord) => void;
  onHoverEnd: () => void;
  onPreviewFocus: (app: PinnedAppRecord) => void;
  onPreviewCloseWindow: (hwndId: number) => void;
  previewCardRef: (el: HTMLDivElement | null) => void;
}

function DockIcon({
  app,
  iconDataUrl,
  mouseX,
  baseSize,
  magnificationEnabled,
  isActive,
  isPinned,
  isMenuOpen,
  preview,
  isPreviewOpen,
  onActivate,
  onOpenMenu,
  onPinOrUnpin,
  onHoverStart,
  onHoverEnd,
  onPreviewFocus,
  onPreviewCloseWindow,
  previewCardRef,
}: DockIconProps) {
  const { buttonRef, size, innerIconSize } = useParabolicDockMagnification(
    mouseX,
    baseSize,
    magnificationEnabled,
  );
  const [hovered, setHovered] = useState(false);

  const fallback = getFallbackVisual(app.path);
  const FallbackIcon = fallback.icon;

  return (
    <div
      className="relative flex flex-col items-center"
      onMouseEnter={() => {
        setHovered(true);
        onHoverStart(app);
      }}
      onMouseLeave={() => {
        setHovered(false);
        onHoverEnd();
      }}
    >
      {/* Mini Live / Cached Window Preview Popover */}
      {isPreviewOpen && preview && !isMenuOpen && (
        <div
          ref={previewCardRef}
          onMouseEnter={() => onHoverStart(app)}
          onMouseLeave={onHoverEnd}
          className="liquid-glass liquid-glass-dark absolute bottom-full mb-3 z-40 w-[232px] rounded-2xl p-2 text-white"
        >
          <div className="mb-1.5 flex items-center justify-between gap-2 px-1">
            <span className="truncate text-[11px] font-semibold text-white/95">
              {preview.title}
            </span>
            <button
              type="button"
              aria-label={`Close ${preview.title}`}
              onClick={(e) => {
                e.stopPropagation();
                onPreviewCloseWindow(preview.hwnd_id);
              }}
              className="flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/75 transition-colors hover:bg-red-500/80 hover:text-white"
            >
              <X className="h-2.5 w-2.5" />
            </button>
          </div>

          <button
            type="button"
            onClick={() => onPreviewFocus(app)}
            className="flex h-[126px] w-full cursor-pointer items-center justify-center overflow-hidden rounded-xl bg-black/50 ring-1 ring-white/10 transition-opacity hover:opacity-95 focus:outline-none"
          >
            {preview.thumbnail_data_url ? (
              <img
                src={preview.thumbnail_data_url}
                alt={preview.title}
                draggable={false}
                className="h-full w-full object-contain"
              />
            ) : (
              <span className="text-[11px] text-white/60">
                Click to focus window
              </span>
            )}
          </button>
        </div>
      )}

      {/* Right-Click Context Menu */}
      {isMenuOpen && (
        <div
          ref={previewCardRef}
          onMouseDown={(e) => e.stopPropagation()}
          className="liquid-glass liquid-glass-dark absolute bottom-full mb-2 z-40 flex items-center rounded-lg p-0.5"
        >
          <button
            type="button"
            onClick={() => onPinOrUnpin(app, isPinned)}
            className={`flex cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors focus:outline-none ${
              isPinned
                ? "text-red-300 hover:bg-red-500/20 hover:text-red-200"
                : "text-sky-300 hover:bg-[#007AFF]/30 hover:text-white"
            }`}
          >
            {isPinned ? <Trash2 className="h-3 w-3" /> : <Plus className="h-3 w-3" />}
            <span>{isPinned ? "Unpin from Dock" : "Pin to Dock"}</span>
          </button>
        </div>
      )}

      {/* Hover Tooltip */}
      {hovered && !isMenuOpen && !isPreviewOpen && (
        <motion.span
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.12 }}
          className="pointer-events-none absolute bottom-full mb-2 whitespace-nowrap rounded-md border border-white/15 bg-neutral-900/85 px-2 py-0.5 text-[11px] font-medium leading-4 text-white/95 shadow-md backdrop-blur-md"
        >
          {app.name}
        </motion.span>
      )}

      <motion.button
        ref={buttonRef}
        type="button"
        aria-label={isActive ? `Focus or minimize ${app.name}` : `Launch ${app.name}`}
        style={{ width: size, height: size }}
        whileTap={{ scale: 0.9 }}
        onClick={() => {
          const bounds = buttonRef.current?.getBoundingClientRect();
          const centerX = bounds ? bounds.x + bounds.width / 2 : 580;
          onActivate(app, centerX);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onOpenMenu(app);
        }}
        className={
          iconDataUrl
            ? "group relative flex cursor-pointer items-center justify-center rounded-xl bg-white/10 shadow-[0_4px_12px_rgba(0,0,0,0.3)] ring-1 ring-white/20 transition-shadow hover:bg-white/20 hover:ring-white/40 focus:outline-none"
            : `group relative flex cursor-pointer items-center justify-center rounded-xl bg-gradient-to-br ${fallback.gradient} shadow-[0_4px_12px_rgba(0,0,0,0.35)] ring-1 ring-white/25 transition-shadow hover:ring-white/45 focus:outline-none`
        }
      >
        {iconDataUrl ? (
          <img
            src={iconDataUrl}
            alt={app.name}
            draggable={false}
            className="h-[78%] w-[78%] object-contain drop-shadow-[0_2px_6px_rgba(0,0,0,0.35)]"
          />
        ) : (
          <motion.span
            style={{ width: innerIconSize, height: innerIconSize }}
            className="flex items-center justify-center text-white drop-shadow-sm"
          >
            <FallbackIcon className="h-full w-full" strokeWidth={2} />
          </motion.span>
        )}
      </motion.button>

      {/* 4px Active Dot Indicator */}
      <div className="mt-1 flex h-1.5 items-center justify-center">
        <span
          className={`h-1 w-1 rounded-full transition-all duration-200 ${
            isActive
              ? "scale-100 bg-white/95 opacity-100 shadow-[0_0_6px_rgba(255,255,255,0.9)]"
              : "scale-50 opacity-0"
          }`}
        />
      </div>
    </div>
  );
}

interface MinimizedTileProps {
  win: WindowPreviewData;
  mouseX: MotionValue<number>;
  baseSize: number;
  magnificationEnabled: boolean;
  onRestore: (hwndId: number) => void;
}

function MinimizedTile({
  win,
  mouseX,
  baseSize,
  magnificationEnabled,
  onRestore,
}: MinimizedTileProps) {
  const { buttonRef, size } = useParabolicDockMagnification(
    mouseX,
    baseSize,
    magnificationEnabled,
  );
  const [hovered, setHovered] = useState(false);

  return (
    <div className="relative flex flex-col items-center">
      {hovered && (
        <motion.span
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.12 }}
          className="pointer-events-none absolute bottom-full mb-2 max-w-[180px] truncate whitespace-nowrap rounded-md border border-white/15 bg-neutral-900/85 px-2 py-0.5 text-[11px] font-medium leading-4 text-white/95 shadow-md backdrop-blur-md"
        >
          {win.title}
        </motion.span>
      )}
      <motion.button
        ref={buttonRef}
        type="button"
        aria-label={`Restore ${win.title}`}
        style={{ width: size, height: size }}
        whileTap={{ scale: 0.9 }}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onClick={() => onRestore(win.hwnd_id)}
        className="relative flex cursor-pointer items-center justify-center overflow-hidden rounded-xl border border-white/25 bg-neutral-900/70 p-0.5 shadow-[0_4px_12px_rgba(0,0,0,0.3)] transition-colors hover:border-white/50 focus:outline-none"
      >
        {win.thumbnail_data_url ? (
          <img
            src={win.thumbnail_data_url}
            alt={win.title}
            draggable={false}
            className="h-full w-full rounded-lg object-cover"
          />
        ) : (
          <AppWindow className="h-5 w-5 text-white/80" />
        )}
      </motion.button>
      <div className="mt-1 h-1.5" />
    </div>
  );
}

interface DockActionButtonProps {
  label: string;
  ariaLabel: string;
  icon: LucideIcon;
  mouseX: MotionValue<number>;
  baseSize: number;
  magnificationEnabled: boolean;
  onClick: () => void;
  buttonClassName?: string;
}

function DockActionButton({
  label,
  ariaLabel,
  icon: Icon,
  mouseX,
  baseSize,
  magnificationEnabled,
  onClick,
  buttonClassName = "border border-dashed border-white/30 bg-white/10 text-white/85 hover:border-white/55 hover:bg-white/20 hover:text-white",
}: DockActionButtonProps) {
  const { buttonRef, size, innerIconSize } = useParabolicDockMagnification(
    mouseX,
    baseSize,
    magnificationEnabled,
  );
  const [hovered, setHovered] = useState(false);

  return (
    <div className="relative flex flex-col items-center">
      {hovered && (
        <motion.span
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.12 }}
          className="pointer-events-none absolute bottom-full mb-2 whitespace-nowrap rounded-md border border-white/15 bg-neutral-900/85 px-2 py-0.5 text-[11px] font-medium leading-4 text-white/95 shadow-md backdrop-blur-md"
        >
          {label}
        </motion.span>
      )}

      <motion.button
        ref={buttonRef}
        type="button"
        aria-label={ariaLabel}
        style={{ width: size, height: size }}
        whileTap={{ scale: 0.9 }}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onClick={onClick}
        className={`group relative flex cursor-pointer items-center justify-center rounded-xl shadow-[0_4px_12px_rgba(0,0,0,0.22)] transition-colors focus:outline-none ${buttonClassName}`}
      >
        <motion.span
          style={{ width: innerIconSize, height: innerIconSize }}
          className="flex items-center justify-center"
        >
          <Icon className="h-full w-full" strokeWidth={2.2} />
        </motion.span>
      </motion.button>

      <div className="mt-1 h-1.5" />
    </div>
  );
}

export function Dock() {
  const mouseX = useMotionValue(Infinity);
  const pillRef = useRef<HTMLElement>(null);
  const activeOverlayRef = useRef<HTMLDivElement | null>(null);

  const [prefs, setPrefs] = useState<MacShellPreferences>(DEFAULT_PREFERENCES);
  const [darkMode, setDarkMode] = useState(true);
  const [pinnedApps, setPinnedApps] = useState<PinnedAppRecord[]>([]);
  const [recentApps, setRecentApps] = useState<PinnedAppRecord[]>(loadRecentApps);
  const [iconsByPath, setIconsByPath] = useState<Record<string, string>>({});
  const [processMap, setProcessMap] = useState<Record<string, string[]>>({});
  const [runningApps, setRunningApps] = useState<Set<string>>(() => new Set());
  const [runningDetailed, setRunningDetailed] = useState<RunningAppInfo[]>([]);
  const [minimizedWindows, setMinimizedWindows] = useState<WindowPreviewData[]>([]);
  const [userFolders, setUserFolders] = useState<UserFolders | null>(null);
  const [contextMenuPath, setContextMenuPath] = useState<string | null>(null);
  const [isAutoHidden, setIsAutoHidden] = useState(false);

  const [previewPath, setPreviewPath] = useState<string | null>(null);
  const [previewData, setPreviewData] = useState<WindowPreviewData | null>(null);
  const hoverDelayRef = useRef<number | null>(null);
  const hoverCloseRef = useRef<number | null>(null);

  const attemptedIconsRef = useRef<Set<string>>(new Set());

  const reportInteractiveBounds = useCallback(() => {
    const pill = pillRef.current;
    if (!pill) return;
    const pillRect = pill.getBoundingClientRect();
    let left = pillRect.left;
    let top = pillRect.top;
    let right = pillRect.right;
    let bottom = pillRect.bottom;

    if (activeOverlayRef.current) {
      const overlayRect = activeOverlayRef.current.getBoundingClientRect();
      if (overlayRect.width > 0 && overlayRect.height > 0) {
        left = Math.min(left, overlayRect.left);
        top = Math.min(top, overlayRect.top);
        right = Math.max(right, overlayRect.right);
        bottom = Math.max(bottom, overlayRect.bottom);
      }
    }

    void invoke("report_dock_interactive_rect", {
      left,
      top,
      right,
      bottom,
    }).catch(() => {});
  }, []);

  const syncRunningState = useCallback(async () => {
    try {
      const [activeList, detailed, minimized] = await Promise.all([
        invoke<string[]>("get_running_apps"),
        invoke<RunningAppInfo[]>("get_running_apps_detailed"),
        invoke<WindowPreviewData[]>("get_minimized_windows"),
      ]);
      setRunningApps(new Set(activeList.map((name) => name.toLowerCase())));
      setRunningDetailed(detailed);
      setMinimizedWindows(minimized.slice(0, 3));
    } catch (error) {
      console.error("Failed to sync running dock state:", error);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;

    async function initData() {
      try {
        const [apps, loadedPrefs, folders, ccState] = await Promise.all([
          invoke<PinnedAppRecord[]>("get_pinned_apps"),
          invoke<MacShellPreferences>("get_preferences"),
          invoke<UserFolders>("get_user_folders"),
          invoke<{ dark_mode: boolean }>("get_control_center_state"),
        ]);
        if (!cancelled) {
          setPinnedApps(apps);
          setPrefs(loadedPrefs);
          setUserFolders(folders);
          setDarkMode(ccState.dark_mode);
        }
      } catch (error) {
        console.error("Failed to initialize dock data:", error);
      }
    }

    void initData();

    const unlistenPinned = listen<PinnedAppRecord[]>(
      "pinned-apps-updated",
      (event) => {
        if (!cancelled) setPinnedApps(event.payload);
      },
    );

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
      "dock-autohide-changed",
      (event) => {
        if (!cancelled) {
          setIsAutoHidden(event.payload);
          if (event.payload) {
            setContextMenuPath(null);
            setPreviewPath(null);
            setPreviewData(null);
            mouseX.set(Infinity);
          }
        }
      },
    );

    return () => {
      cancelled = true;
      void unlistenPinned.then((u) => u());
      void unlistenPrefs.then((u) => u());
      void unlistenTheme.then((u) => u());
      void unlistenAutoHide.then((u) => u());
    };
  }, [mouseX]);

  const isAppActive = useCallback(
    (appPath: string) => {
      const candidates = processMap[appPath] ?? getFallbackProcessCandidates(appPath);
      return candidates.some((proc) => runningApps.has(proc));
    },
    [processMap, runningApps],
  );

  // Zone 1: Pinned apps + unpinned running Windows apps
  const leftZoneApps = useMemo(() => {
    const pinnedExes = new Set<string>();
    for (const app of pinnedApps) {
      const candidates = processMap[app.path] ?? getFallbackProcessCandidates(app.path);
      for (const c of candidates) pinnedExes.add(c.toLowerCase());
    }

    const unpinnedRunning: PinnedAppRecord[] = [];
    const seenExe = new Set<string>();
    for (const r of runningDetailed) {
      const exeLower = r.exeName.toLowerCase();
      if (
        pinnedExes.has(exeLower) ||
        seenExe.has(exeLower) ||
        exeLower === "applicationframehost.exe"
      ) {
        continue;
      }
      seenExe.add(exeLower);
      const shortName =
        exeLower.replace(/\.exe$/i, "").replace(/^\w/, (c) => c.toUpperCase()) ||
        r.displayName;
      unpinnedRunning.push({ name: shortName, path: exeLower });
    }

    return [
      ...pinnedApps.map((app) => ({ app, isPinned: true })),
      ...unpinnedRunning.slice(0, 4).map((app) => ({ app, isPinned: false })),
    ];
  }, [pinnedApps, processMap, runningDetailed]);

  // Zone 2: Up to 3 recent apps not in Left Zone
  const middleRecentApps = useMemo(() => {
    if (!prefs.dockShowRecents) return [];
    const leftPaths = new Set(leftZoneApps.map((item) => item.app.path.toLowerCase()));
    return recentApps
      .filter((r) => !leftPaths.has(r.path.toLowerCase()))
      .slice(0, 3);
  }, [prefs.dockShowRecents, leftZoneApps, recentApps]);

  const allDisplayedApps = useMemo(
    () => [...leftZoneApps.map((i) => i.app), ...middleRecentApps],
    [leftZoneApps, middleRecentApps],
  );

  useEffect(() => {
    let cancelled = false;
    const missing = allDisplayedApps.filter(
      (app) => !attemptedIconsRef.current.has(app.path),
    );
    if (missing.length > 0) {
      for (const app of missing) {
        attemptedIconsRef.current.add(app.path);
      }

      void Promise.all(
        missing.map(async (app) => {
          try {
            const dataUrl = await invoke<string>("get_exe_icon", {
              path: app.path,
            });
            return [app.path, dataUrl] as const;
          } catch {
            return null;
          }
        }),
      ).then((entries) => {
        if (cancelled) return;
        const resolved: Record<string, string> = {};
        for (const entry of entries) {
          if (entry) resolved[entry[0]] = entry[1];
        }
        if (Object.keys(resolved).length > 0) {
          setIconsByPath((prev) => ({ ...prev, ...resolved }));
        }
      });
    }

    if (allDisplayedApps.length > 0) {
      void invoke<Record<string, string[]>>("resolve_process_candidates", {
        paths: allDisplayedApps.map((a) => a.path),
      })
        .then((map) => {
          if (!cancelled) setProcessMap((prev) => ({ ...prev, ...map }));
        })
        .catch(() => {});
    }

    return () => {
      cancelled = true;
    };
  }, [allDisplayedApps]);

  useEffect(() => {
    void syncRunningState();
    const timer = window.setInterval(() => {
      void syncRunningState();
    }, SYNC_INTERVAL_MS);

    return () => {
      window.clearInterval(timer);
    };
  }, [syncRunningState]);

  useEffect(() => {
    if (!contextMenuPath) return;

    const closeMenu = () => setContextMenuPath(null);
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeMenu();
    };

    window.addEventListener("mousedown", closeMenu);
    window.addEventListener("blur", closeMenu);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", closeMenu);
      window.removeEventListener("blur", closeMenu);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [contextMenuPath]);

  useEffect(() => {
    void invoke("set_dock_menu_open", {
      open: contextMenuPath !== null || previewPath !== null,
    }).catch(() => {});
  }, [contextMenuPath, previewPath]);

  useEffect(() => {
    reportInteractiveBounds();
    const pill = pillRef.current;
    if (!pill || typeof ResizeObserver === "undefined") return;

    const observer = new ResizeObserver(() => {
      reportInteractiveBounds();
    });
    observer.observe(pill);
    return () => observer.disconnect();
  }, [
    reportInteractiveBounds,
    leftZoneApps,
    middleRecentApps,
    minimizedWindows,
    prefs.dockIconSize,
    previewPath,
    previewData,
    contextMenuPath,
  ]);

  const recordRecentApp = useCallback((app: PinnedAppRecord) => {
    setRecentApps((prev) => {
      const next = [
        app,
        ...prev.filter((r) => r.path.toLowerCase() !== app.path.toLowerCase()),
      ].slice(0, 3);
      saveRecentApps(next);
      return next;
    });
  }, []);

  const handleHoverStart = useCallback(
    (app: PinnedAppRecord) => {
      if (hoverCloseRef.current !== null) {
        window.clearTimeout(hoverCloseRef.current);
        hoverCloseRef.current = null;
      }

      if (!isAppActive(app.path)) {
        if (hoverDelayRef.current !== null) {
          window.clearTimeout(hoverDelayRef.current);
          hoverDelayRef.current = null;
        }
        setPreviewPath(null);
        setPreviewData(null);
        return;
      }

      if (previewPath === app.path && previewData) {
        return;
      }

      if (hoverDelayRef.current !== null) {
        window.clearTimeout(hoverDelayRef.current);
      }

      hoverDelayRef.current = window.setTimeout(() => {
        void invoke<WindowPreviewData | null>("get_window_preview", {
          path: app.path,
        })
          .then((data) => {
            if (data) {
              setPreviewPath(app.path);
              setPreviewData(data);
            }
          })
          .catch(() => {});
      }, 220);
    },
    [isAppActive, previewPath, previewData],
  );

  const handleHoverEnd = useCallback(() => {
    if (hoverDelayRef.current !== null) {
      window.clearTimeout(hoverDelayRef.current);
      hoverDelayRef.current = null;
    }
    if (hoverCloseRef.current !== null) {
      window.clearTimeout(hoverCloseRef.current);
    }
    hoverCloseRef.current = window.setTimeout(() => {
      setPreviewPath(null);
      setPreviewData(null);
      hoverCloseRef.current = null;
    }, 180);
  }, []);

  async function handleActivate(app: PinnedAppRecord, iconCenterX: number) {
    setContextMenuPath(null);
    setPreviewPath(null);
    setPreviewData(null);
    recordRecentApp(app);
    try {
      await invoke("dock_or_minimize_app", {
        path: app.path,
        iconCenterX,
      });
      window.setTimeout(() => {
        void syncRunningState();
      }, 300);
    } catch (error) {
      console.error(`Failed to focus, launch, or minimize ${app.name}:`, error);
    }
  }

  async function handlePreviewFocus(app: PinnedAppRecord) {
    setPreviewPath(null);
    setPreviewData(null);
    try {
      await invoke("focus_or_launch_app", { path: app.path });
      window.setTimeout(() => {
        void syncRunningState();
      }, 250);
    } catch (error) {
      console.error(`Failed to restore ${app.name}:`, error);
    }
  }

  async function handleClosePreviewWindow(hwndId: number) {
    setPreviewPath(null);
    setPreviewData(null);
    try {
      await invoke("close_app_window", { hwndId });
      window.setTimeout(() => {
        void syncRunningState();
      }, 300);
    } catch (error) {
      console.error("Failed to close app window:", error);
    }
  }

  async function handlePinOrUnpin(app: PinnedAppRecord, isPinned: boolean) {
    setContextMenuPath(null);
    try {
      const updated = isPinned
        ? await invoke<PinnedAppRecord[]>("remove_pinned_app", { path: app.path })
        : await invoke<PinnedAppRecord[]>("add_pinned_app", {
            name: app.name,
            path: app.path,
          });
      setPinnedApps(updated);
    } catch (error) {
      console.error(`Failed to update pin for ${app.name}:`, error);
    }
  }

  const pillHeight = prefs.dockIconSize + 16;
  const glassAlpha = Math.max(0.05, Math.min(0.8, prefs.dockGlassOpacity / 100));
  const pillBackground = darkMode
    ? `rgba(22, 22, 28, ${Math.max(0.28, glassAlpha)})`
    : `rgba(248, 250, 255, ${Math.max(0.42, glassAlpha + 0.2)})`;

  return (
    <div className="flex h-full w-full items-end justify-center overflow-hidden pb-2">
      <motion.nav
        ref={pillRef}
        aria-label="Application Dock"
        initial={false}
        animate={{
          y: isAutoHidden ? 130 : 0,
          opacity: isAutoHidden ? 0 : 1,
        }}
        transition={{ type: "spring", stiffness: 360, damping: 32 }}
        onAnimationComplete={() => reportInteractiveBounds()}
        onMouseMove={(e) => {
          if (!isAutoHidden) {
            mouseX.set(e.clientX);
          }
        }}
        onMouseLeave={() => mouseX.set(Infinity)}
        style={{
          height: `${pillHeight}px`,
          backgroundColor: pillBackground,
        }}
        className={`liquid-glass rounded-2xl flex items-end gap-2 px-3 pt-1.5 pb-1 ${
          darkMode ? "liquid-glass-dark" : "liquid-glass-light"
        }`}
      >
        {/* ZONE 1 (Left): Launchpad + Mission Control + Pinned + Running Apps */}
        <DockActionButton
          label="Launchpad"
          ariaLabel="Open App Library Launchpad"
          icon={LayoutGrid}
          mouseX={mouseX}
          baseSize={prefs.dockIconSize}
          magnificationEnabled={prefs.dockMagnification}
          onClick={() => void invoke("open_app_library")}
          buttonClassName="bg-gradient-to-br from-sky-400 via-[#007AFF] to-indigo-600 text-white ring-1 ring-white/25 hover:ring-white/45"
        />

        <DockActionButton
          label="Mission Control"
          ariaLabel="Open Mission Control"
          icon={Layers}
          mouseX={mouseX}
          baseSize={prefs.dockIconSize}
          magnificationEnabled={prefs.dockMagnification}
          onClick={() => void invoke("open_mission_control", { mode: "expose" })}
          buttonClassName="bg-gradient-to-br from-slate-600 via-slate-700 to-slate-900 text-white ring-1 ring-white/20 hover:ring-white/45"
        />

        {leftZoneApps.map(({ app, isPinned }) => {
          const active = isAppActive(app.path);
          const isOverlayTarget =
            contextMenuPath === app.path ||
            (previewPath === app.path && previewData !== null);
          return (
            <DockIcon
              key={`${isPinned ? "pinned" : "run"}-${app.path}`}
              app={app}
              iconDataUrl={iconsByPath[app.path]}
              mouseX={mouseX}
              baseSize={prefs.dockIconSize}
              magnificationEnabled={prefs.dockMagnification}
              isActive={active}
              isPinned={isPinned}
              isMenuOpen={contextMenuPath === app.path}
              preview={previewPath === app.path ? previewData : null}
              isPreviewOpen={previewPath === app.path && previewData !== null}
              onActivate={handleActivate}
              onOpenMenu={(target) => {
                setPreviewPath(null);
                setPreviewData(null);
                setContextMenuPath((prev) =>
                  prev === target.path ? null : target.path,
                );
              }}
              onPinOrUnpin={handlePinOrUnpin}
              onHoverStart={handleHoverStart}
              onHoverEnd={handleHoverEnd}
              onPreviewFocus={handlePreviewFocus}
              onPreviewCloseWindow={handleClosePreviewWindow}
              previewCardRef={(el) => {
                if (isOverlayTarget) {
                  activeOverlayRef.current = el;
                } else if (!contextMenuPath && !previewPath) {
                  activeOverlayRef.current = null;
                }
              }}
            />
          );
        })}

        {/* ZONE 2 (Middle): Up to 3 Recent Apps */}
        {middleRecentApps.length > 0 && (
          <>
            <div
              aria-hidden="true"
              className="mx-0.5 mb-2.5 h-7 w-px shrink-0 bg-white/20"
            />
            {middleRecentApps.map((app) => {
              const active = isAppActive(app.path);
              const isOverlayTarget =
                contextMenuPath === app.path ||
                (previewPath === app.path && previewData !== null);
              return (
                <DockIcon
                  key={`recent-${app.path}`}
                  app={app}
                  iconDataUrl={iconsByPath[app.path]}
                  mouseX={mouseX}
                  baseSize={prefs.dockIconSize}
                  magnificationEnabled={prefs.dockMagnification}
                  isActive={active}
                  isPinned={false}
                  isMenuOpen={contextMenuPath === app.path}
                  preview={previewPath === app.path ? previewData : null}
                  isPreviewOpen={previewPath === app.path && previewData !== null}
                  onActivate={handleActivate}
                  onOpenMenu={(target) => {
                    setPreviewPath(null);
                    setPreviewData(null);
                    setContextMenuPath((prev) =>
                      prev === target.path ? null : target.path,
                    );
                  }}
                  onPinOrUnpin={handlePinOrUnpin}
                  onHoverStart={handleHoverStart}
                  onHoverEnd={handleHoverEnd}
                  onPreviewFocus={handlePreviewFocus}
                  onPreviewCloseWindow={handleClosePreviewWindow}
                  previewCardRef={(el) => {
                    if (isOverlayTarget) {
                      activeOverlayRef.current = el;
                    } else if (!contextMenuPath && !previewPath) {
                      activeOverlayRef.current = null;
                    }
                  }}
                />
              );
            })}
          </>
        )}

        {/* ZONE 3 (Right): Minimized Thumbnails + Downloads/Documents + Recycle Bin + Actions */}
        <div
          aria-hidden="true"
          className="mx-0.5 mb-2.5 h-7 w-px shrink-0 bg-white/20"
        />

        {minimizedWindows.map((win) => (
          <MinimizedTile
            key={`min-${win.hwnd_id}`}
            win={win}
            mouseX={mouseX}
            baseSize={prefs.dockIconSize}
            magnificationEnabled={prefs.dockMagnification}
            onRestore={(hwndId) => {
              void invoke("focus_window_by_hwnd", { hwndId }).then(() => {
                window.setTimeout(() => void syncRunningState(), 250);
              });
            }}
          />
        ))}

        {userFolders && (
          <>
            <DockActionButton
              label="Downloads"
              ariaLabel="Open Downloads folder"
              icon={Download}
              mouseX={mouseX}
              baseSize={prefs.dockIconSize}
              magnificationEnabled={prefs.dockMagnification}
              onClick={() => void invoke("launch_app", { path: userFolders.downloads })}
              buttonClassName="bg-gradient-to-br from-sky-400 to-blue-600 text-white ring-1 ring-white/25 hover:ring-white/45"
            />
            <DockActionButton
              label="Documents"
              ariaLabel="Open Documents folder"
              icon={Folder}
              mouseX={mouseX}
              baseSize={prefs.dockIconSize}
              magnificationEnabled={prefs.dockMagnification}
              onClick={() => void invoke("launch_app", { path: userFolders.documents })}
              buttonClassName="bg-gradient-to-br from-indigo-400 to-blue-700 text-white ring-1 ring-white/25 hover:ring-white/45"
            />
          </>
        )}

        <DockActionButton
          label="Recycle Bin"
          ariaLabel="Open Recycle Bin"
          icon={Trash2}
          mouseX={mouseX}
          baseSize={prefs.dockIconSize}
          magnificationEnabled={prefs.dockMagnification}
          onClick={() => void invoke("open_recycle_bin")}
          buttonClassName="bg-gradient-to-br from-zinc-500 to-zinc-700 text-white ring-1 ring-white/25 hover:ring-white/45"
        />

        <DockActionButton
          label="Screenshot"
          ariaLabel="Take region screenshot"
          icon={Camera}
          mouseX={mouseX}
          baseSize={prefs.dockIconSize}
          magnificationEnabled={prefs.dockMagnification}
          onClick={() => {
            setContextMenuPath(null);
            setPreviewPath(null);
            void invoke("start_screenshot_overlay");
          }}
          buttonClassName="bg-gradient-to-br from-[#007AFF] to-blue-600 text-white ring-1 ring-white/25 hover:ring-white/45"
        />

        <DockActionButton
          label="App Library (+)"
          ariaLabel="Open App Library to pin applications"
          icon={Plus}
          mouseX={mouseX}
          baseSize={prefs.dockIconSize}
          magnificationEnabled={prefs.dockMagnification}
          onClick={() => {
            setContextMenuPath(null);
            void invoke("open_app_library");
          }}
        />
      </motion.nav>
    </div>
  );
}

export default Dock;
