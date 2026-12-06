import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  motion,
  useMotionValue,
  useSpring,
  useTransform,
  type MotionValue,
} from "framer-motion";
import {
  Activity,
  Calculator,
  FileText,
  FolderOpen,
  Globe,
  Palette,
  Settings,
  Terminal,
  type LucideIcon,
} from "lucide-react";

export interface DockAppItem {
  id: string;
  name: string;
  path: string;
  icon: LucideIcon;
  gradient: string;
  defaultActive?: boolean;
}

const DEFAULT_PINNED_APPS: DockAppItem[] = [
  {
    id: "explorer",
    name: "File Explorer",
    path: "explorer.exe",
    icon: FolderOpen,
    gradient: "from-sky-400 to-blue-600",
    defaultActive: true,
  },
  {
    id: "edge",
    name: "Microsoft Edge",
    path: "msedge.exe",
    icon: Globe,
    gradient: "from-cyan-400 to-indigo-600",
  },
  {
    id: "terminal",
    name: "Terminal",
    path: "wt.exe",
    icon: Terminal,
    gradient: "from-zinc-700 to-zinc-900",
  },
  {
    id: "notepad",
    name: "Notepad",
    path: "notepad.exe",
    icon: FileText,
    gradient: "from-amber-300 to-orange-500",
  },
  {
    id: "calculator",
    name: "Calculator",
    path: "calc.exe",
    icon: Calculator,
    gradient: "from-emerald-400 to-teal-600",
  },
  {
    id: "paint",
    name: "Paint",
    path: "mspaint.exe",
    icon: Palette,
    gradient: "from-pink-400 to-rose-600",
  },
  {
    id: "taskmgr",
    name: "Task Manager",
    path: "taskmgr.exe",
    icon: Activity,
    gradient: "from-violet-400 to-purple-600",
  },
  {
    id: "settings",
    name: "Settings",
    path: "ms-settings:",
    icon: Settings,
    gradient: "from-slate-400 to-slate-600",
  },
];

const BASE_ICON_SIZE = 42;
const MAX_ICON_SIZE = 60;
const MAGNIFY_RANGE = 135;

interface DockIconProps {
  app: DockAppItem;
  mouseX: MotionValue<number>;
  isActive: boolean;
  onLaunch: (app: DockAppItem) => void;
}

function DockIcon({ app, mouseX, isActive, onLaunch }: DockIconProps) {
  const buttonRef = useRef<HTMLButtonElement>(null);
  const [hovered, setHovered] = useState(false);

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

  const iconSize = useTransform(size, (s) => Math.round(s * 0.52));
  const Icon = app.icon;

  return (
    <div className="relative flex flex-col items-center">
      {hovered && (
        <motion.span
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.12 }}
          className="pointer-events-none absolute -top-6 whitespace-nowrap rounded-md bg-neutral-900/85 px-2 py-0.5 text-[11px] font-medium leading-4 text-white/95 shadow-md backdrop-blur-md border border-white/15"
        >
          {app.name}
        </motion.span>
      )}

      <motion.button
        ref={buttonRef}
        type="button"
        aria-label={`Launch ${app.name}`}
        style={{ width: size, height: size }}
        whileTap={{ scale: 0.9 }}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onClick={() => onLaunch(app)}
        className={`group relative flex items-center justify-center rounded-xl bg-gradient-to-br ${app.gradient} shadow-[0_4px_12px_rgba(0,0,0,0.35)] ring-1 ring-white/25 transition-shadow hover:ring-white/45 focus:outline-none cursor-pointer`}
      >
        <motion.span
          style={{ width: iconSize, height: iconSize }}
          className="flex items-center justify-center text-white drop-shadow-sm"
        >
          <Icon className="h-full w-full" strokeWidth={2} />
        </motion.span>
      </motion.button>

      <div className="mt-1 flex h-1.5 items-center justify-center">
        <span
          className={`h-1 w-1 rounded-full transition-all duration-200 ${
            isActive
              ? "bg-white/95 shadow-[0_0_6px_rgba(255,255,255,0.9)] opacity-100 scale-100"
              : "opacity-0 scale-50"
          }`}
        />
      </div>
    </div>
  );
}

export function Dock() {
  const mouseX = useMotionValue(Infinity);
  const [activeApps, setActiveApps] = useState<Set<string>>(
    () =>
      new Set(
        DEFAULT_PINNED_APPS.filter((app) => app.defaultActive).map(
          (app) => app.id,
        ),
      ),
  );

  async function handleLaunch(app: DockAppItem) {
    setActiveApps((prev) => {
      const next = new Set(prev);
      next.add(app.id);
      return next;
    });

    try {
      await invoke("launch_app", { path: app.path });
    } catch (error) {
      console.error(`Failed to launch ${app.name}:`, error);
    }
  }

  return (
    <div className="flex h-full w-full items-end justify-center pb-1">
      <nav
        aria-label="Application Dock"
        onMouseMove={(e) => mouseX.set(e.clientX)}
        onMouseLeave={() => mouseX.set(Infinity)}
        className="backdrop-blur-xl bg-white/15 border border-white/20 rounded-2xl flex h-[58px] items-end gap-2.5 px-3 pt-1.5 pb-1 shadow-[0_8px_32px_rgba(0,0,0,0.3)]"
      >
        {DEFAULT_PINNED_APPS.map((app) => (
          <DockIcon
            key={app.id}
            app={app}
            mouseX={mouseX}
            isActive={activeApps.has(app.id)}
            onLaunch={handleLaunch}
          />
        ))}
      </nav>
    </div>
  );
}

export default Dock;
