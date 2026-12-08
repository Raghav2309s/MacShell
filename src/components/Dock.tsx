import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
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
  FileText,
  FolderOpen,
  Globe,
  Palette,
  Plus,
  Settings,
  Terminal,
  Trash2,
  type LucideIcon,
} from "lucide-react";

export interface PinnedAppRecord {
  name: string;
  path: string;
}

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

const BASE_ICON_SIZE = 42;
const MAX_ICON_SIZE = 60;
const MAGNIFY_RANGE = 135;
const SYNC_INTERVAL_MS = 1500;

function getExeFilename(appPath: string): string {
  const normalized = appPath.trim().toLowerCase();
  const parts = normalized.split(/[/\\]/);
  return parts[parts.length - 1] || normalized;
}

function getProcessCandidates(appPath: string): string[] {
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

function deriveAppName(filePath: string): string {
  const fileName = filePath.split(/[/\\]/).pop() ?? filePath;
  const stem = fileName.replace(/\.exe$/i, "").trim();
  return stem || "Pinned App";
}

function useDockMagnification(mouseX: MotionValue<number>) {
  const buttonRef = useRef<HTMLButtonElement>(null);

  const distance = useTransform(mouseX, (cursorX) => {
    const bounds = buttonRef.current?.getBoundingClientRect();
    if (!bounds) return Infinity;
    return cursorX - bounds.x - bounds.width / 2;
  });

  const sizeSync = useTransform(
    distance,
    [-MAGNIFY_RANGE, 0, MAGNIFY_RANGE],
    [BASE_ICON_SIZE, MAX_ICON_SIZE, BASE_ICON_SIZE],
  );

  const size = useSpring(sizeSync, {
    mass: 0.1,
    stiffness: 180,
    damping: 14,
  });

  const innerIconSize = useTransform(size, (s) => Math.round(s * 0.52));

  return { buttonRef, size, innerIconSize };
}

interface DockIconProps {
  app: PinnedAppRecord;
  iconDataUrl?: string;
  mouseX: MotionValue<number>;
  isActive: boolean;
  isMenuOpen: boolean;
  onActivate: (app: PinnedAppRecord, iconCenterX: number) => void;
  onOpenMenu: (app: PinnedAppRecord) => void;
  onUnpin: (app: PinnedAppRecord) => void;
}

function DockIcon({
  app,
  iconDataUrl,
  mouseX,
  isActive,
  isMenuOpen,
  onActivate,
  onOpenMenu,
  onUnpin,
}: DockIconProps) {
  const { buttonRef, size, innerIconSize } = useDockMagnification(mouseX);
  const [hovered, setHovered] = useState(false);

  const fallback = getFallbackVisual(app.path);
  const FallbackIcon = fallback.icon;

  return (
    <div className="relative flex flex-col items-center">
      {isMenuOpen && (
        <div
          onMouseDown={(e) => e.stopPropagation()}
          className="absolute -top-9 z-30 flex items-center rounded-lg border border-white/20 bg-neutral-900/90 p-0.5 shadow-xl backdrop-blur-xl"
        >
          <button
            type="button"
            onClick={() => onUnpin(app)}
            className="flex cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-md px-2.5 py-1 text-[11px] font-medium text-red-300 transition-colors hover:bg-red-500/20 hover:text-red-200 focus:outline-none"
          >
            <Trash2 className="h-3 w-3" />
            <span>Unpin</span>
          </button>
        </div>
      )}

      {hovered && !isMenuOpen && (
        <motion.span
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.12 }}
          className="pointer-events-none absolute -top-6 whitespace-nowrap rounded-md border border-white/15 bg-neutral-900/85 px-2 py-0.5 text-[11px] font-medium leading-4 text-white/95 shadow-md backdrop-blur-md"
        >
          {app.name}
        </motion.span>
      )}

      <motion.button
        ref={buttonRef}
        type="button"
        aria-label={isActive ? `Focus ${app.name}` : `Launch ${app.name}`}
        style={{ width: size, height: size }}
        whileTap={{ scale: 0.9 }}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onClick={() => {
          const bounds = buttonRef.current?.getBoundingClientRect();
          const centerX = bounds ? bounds.x + bounds.width / 2 : 410;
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

interface DockActionButtonProps {
  label: string;
  ariaLabel: string;
  icon: LucideIcon;
  mouseX: MotionValue<number>;
  onClick: () => void;
  buttonClassName?: string;
}

function DockActionButton({
  label,
  ariaLabel,
  icon: Icon,
  mouseX,
  onClick,
  buttonClassName = "border border-dashed border-white/30 bg-white/10 text-white/85 hover:border-white/55 hover:bg-white/20 hover:text-white",
}: DockActionButtonProps) {
  const { buttonRef, size, innerIconSize } = useDockMagnification(mouseX);
  const [hovered, setHovered] = useState(false);

  return (
    <div className="relative flex flex-col items-center">
      {hovered && (
        <motion.span
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.12 }}
          className="pointer-events-none absolute -top-6 whitespace-nowrap rounded-md border border-white/15 bg-neutral-900/85 px-2 py-0.5 text-[11px] font-medium leading-4 text-white/95 shadow-md backdrop-blur-md"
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
  const [pinnedApps, setPinnedApps] = useState<PinnedAppRecord[]>([]);
  const [iconsByPath, setIconsByPath] = useState<Record<string, string>>({});
  const [runningApps, setRunningApps] = useState<Set<string>>(() => new Set());
  const [contextMenuPath, setContextMenuPath] = useState<string | null>(null);
  const [isAutoHidden, setIsAutoHidden] = useState(false);
  const attemptedIconsRef = useRef<Set<string>>(new Set());

  const syncRunningApps = useCallback(async () => {
    try {
      const activeList = await invoke<string[]>("get_running_apps");
      setRunningApps(new Set(activeList.map((name) => name.toLowerCase())));
    } catch (error) {
      console.error("Failed to sync running apps:", error);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;

    async function loadPinnedApps() {
      try {
        const apps = await invoke<PinnedAppRecord[]>("get_pinned_apps");
        if (!cancelled) {
          setPinnedApps(apps);
        }
      } catch (error) {
        console.error("Failed to load pinned apps:", error);
      }
    }

    void loadPinnedApps();

    const unlistenPinnedPromise = listen<PinnedAppRecord[]>(
      "pinned-apps-updated",
      (event) => {
        if (!cancelled) {
          setPinnedApps(event.payload);
        }
      },
    );

    const unlistenAutoHidePromise = listen<boolean>(
      "dock-autohide-changed",
      (event) => {
        if (!cancelled) {
          setIsAutoHidden(event.payload);
          if (event.payload) {
            setContextMenuPath(null);
            mouseX.set(Infinity);
          }
        }
      },
    );

    return () => {
      cancelled = true;
      void unlistenPinnedPromise.then((unlisten) => unlisten());
      void unlistenAutoHidePromise.then((unlisten) => unlisten());
    };
  }, [mouseX]);

  useEffect(() => {
    let cancelled = false;
    const missing = pinnedApps.filter(
      (app) => !attemptedIconsRef.current.has(app.path),
    );
    if (missing.length === 0) return;

    for (const app of missing) {
      attemptedIconsRef.current.add(app.path);
    }

    async function fetchMissingIcons() {
      const entries = await Promise.all(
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
      );

      if (cancelled) return;

      const resolved: Record<string, string> = {};
      for (const entry of entries) {
        if (entry) {
          resolved[entry[0]] = entry[1];
        }
      }

      if (Object.keys(resolved).length > 0) {
        setIconsByPath((prev) => ({ ...prev, ...resolved }));
      }
    }

    void fetchMissingIcons();

    return () => {
      cancelled = true;
    };
  }, [pinnedApps]);

  useEffect(() => {
    void syncRunningApps();
    const timer = window.setInterval(() => {
      void syncRunningApps();
    }, SYNC_INTERVAL_MS);

    return () => {
      window.clearInterval(timer);
    };
  }, [syncRunningApps]);

  useEffect(() => {
    if (!contextMenuPath) return;

    const closeMenu = () => setContextMenuPath(null);
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        closeMenu();
      }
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

  async function handleActivate(app: PinnedAppRecord, iconCenterX: number) {
    setContextMenuPath(null);
    try {
      await invoke("dock_or_minimize_app", {
        path: app.path,
        iconCenterX,
      });
      window.setTimeout(() => {
        void syncRunningApps();
      }, 300);
    } catch (error) {
      console.error(`Failed to focus, launch, or minimize ${app.name}:`, error);
    }
  }

  async function handlePinApp() {
    setContextMenuPath(null);
    try {
      const selected = await open({
        title: "Pin Application to MacShell",
        multiple: false,
        directory: false,
        filters: [{ name: "Executable Files", extensions: ["exe"] }],
      });
      if (typeof selected === "string" && selected.trim()) {
        const name = deriveAppName(selected);
        const updated = await invoke<PinnedAppRecord[]>("add_pinned_app", {
          name,
          path: selected,
        });
        setPinnedApps(updated);
      }
    } catch (error) {
      console.error("Failed to pin application:", error);
    }
  }

  async function handleUnpinApp(app: PinnedAppRecord) {
    setContextMenuPath(null);
    try {
      const updated = await invoke<PinnedAppRecord[]>("remove_pinned_app", {
        path: app.path,
      });
      setPinnedApps(updated);
    } catch (error) {
      console.error(`Failed to unpin ${app.name}:`, error);
    }
  }

  async function handleStartScreenshot() {
    setContextMenuPath(null);
    try {
      await invoke("start_screenshot_overlay");
    } catch (error) {
      console.error("Failed to start screenshot overlay:", error);
    }
  }

  useEffect(() => {
    void invoke("set_dock_menu_open", { open: contextMenuPath !== null }).catch(
      () => {},
    );
  }, [contextMenuPath]);

  return (
    <div className="flex h-full w-full items-end justify-center overflow-hidden pb-2">
      <motion.nav
        aria-label="Application Dock"
        initial={false}
        animate={{
          y: isAutoHidden ? 112 : 0,
          opacity: isAutoHidden ? 0 : 1,
        }}
        transition={{ type: "spring", stiffness: 360, damping: 32 }}
        onMouseMove={(e) => {
          if (!isAutoHidden) {
            mouseX.set(e.clientX);
          }
        }}
        onMouseLeave={() => mouseX.set(Infinity)}
        className="backdrop-blur-xl bg-white/15 border border-white/20 rounded-2xl flex h-[58px] items-end gap-2.5 px-3 pt-1.5 pb-1 shadow-[0_8px_32px_rgba(0,0,0,0.3)]"
      >
        {pinnedApps.map((app) => {
          const isActive = getProcessCandidates(app.path).some((proc) =>
            runningApps.has(proc),
          );
          return (
            <DockIcon
              key={app.path}
              app={app}
              iconDataUrl={iconsByPath[app.path]}
              mouseX={mouseX}
              isActive={isActive}
              isMenuOpen={contextMenuPath === app.path}
              onActivate={handleActivate}
              onOpenMenu={(target) =>
                setContextMenuPath((prev) =>
                  prev === target.path ? null : target.path,
                )
              }
              onUnpin={handleUnpinApp}
            />
          );
        })}

        <div
          aria-hidden="true"
          className="mx-0.5 mb-2.5 h-7 w-px shrink-0 bg-white/20"
        />

        <DockActionButton
          label="Screenshot"
          ariaLabel="Take region screenshot"
          icon={Camera}
          mouseX={mouseX}
          onClick={handleStartScreenshot}
          buttonClassName="bg-gradient-to-br from-[#007AFF] to-blue-600 text-white ring-1 ring-white/25 hover:ring-white/45"
        />

        <DockActionButton
          label="Pin App"
          ariaLabel="Pin application"
          icon={Plus}
          mouseX={mouseX}
          onClick={handlePinApp}
        />
      </motion.nav>
    </div>
  );
}

export default Dock;
