import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AppWindow,
  Calculator,
  Camera,
  Check,
  Clipboard,
  Eye,
  File,
  Folder,
  Layers,
  LayoutGrid,
  Lock,
  Maximize2,
  Minimize2,
  Monitor,
  Moon,
  Search,
  Settings,
  SlidersHorizontal,
  Sparkles,
  Terminal,
  Trash2,
  Zap,
  type LucideIcon,
} from "lucide-react";
import type { InstalledApp } from "../types/preferences";
import { evaluateSpotlightQuery } from "../utils/spotlightEval";

type SpotlightTab = "apps" | "files" | "actions" | "clipboard";

interface FileSearchEntry {
  name: string;
  path: string;
  isDir: boolean;
  parentName: string;
}

interface ClipboardEntry {
  id: string;
  text: string;
  preview: string;
  timestampSecs: number;
}

interface QuickActionItem {
  id: string;
  title: string;
  subtitle: string;
  icon: LucideIcon;
  run: () => Promise<void>;
}

const TABS: Array<{ id: SpotlightTab; label: string }> = [
  { id: "apps", label: "Applications" },
  { id: "files", label: "Files & Folders" },
  { id: "actions", label: "Quick Actions" },
  { id: "clipboard", label: "Clipboard History" },
];

export function Spotlight() {
  const [query, setQuery] = useState("");
  const [activeTab, setActiveTab] = useState<SpotlightTab>("apps");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [apps, setApps] = useState<InstalledApp[]>([]);
  const [files, setFiles] = useState<FileSearchEntry[]>([]);
  const [clipboardItems, setClipboardItems] = useState<ClipboardEntry[]>([]);
  const [copiedBanner, setCopiedBanner] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const loadData = useCallback(async () => {
    try {
      const [installed, clips] = await Promise.all([
        invoke<InstalledApp[]>("scan_installed_apps"),
        invoke<ClipboardEntry[]>("get_clipboard_history"),
      ]);
      setApps(installed);
      setClipboardItems(clips);
    } catch (error) {
      console.error("Spotlight initial load failed:", error);
    }
  }, []);

  useEffect(() => {
    void loadData();

    const unlistenOpened = listen<string>("spotlight-opened", (event) => {
      const targetTab = event.payload;
      if (
        targetTab === "apps" ||
        targetTab === "files" ||
        targetTab === "actions" ||
        targetTab === "clipboard"
      ) {
        setActiveTab(targetTab);
      } else {
        setActiveTab("apps");
      }
      setQuery("");
      setSelectedIndex(0);
      setCopiedBanner(null);
      window.setTimeout(() => inputRef.current?.focus(), 40);
      void invoke<ClipboardEntry[]>("get_clipboard_history")
        .then(setClipboardItems)
        .catch(() => {});
    });

    return () => {
      void unlistenOpened.then((u) => u());
    };
  }, [loadData]);

  useEffect(() => {
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void invoke<FileSearchEntry[]>("search_files", { query })
        .then((res) => {
          if (!cancelled) setFiles(res);
        })
        .catch(() => {});
    }, 90);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query]);

  const evalResult = useMemo(() => evaluateSpotlightQuery(query), [query]);

  const quickActions: QuickActionItem[] = useMemo(
    () => [
      {
        id: "screenshot",
        title: "Take Region Screenshot",
        subtitle: "Capture screen area & save to Pictures",
        icon: Camera,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("start_screenshot_overlay");
        },
      },
      {
        id: "dark-mode",
        title: "Toggle Dark / Light Mode",
        subtitle: "Switch Windows & MacShell appearance",
        icon: Moon,
        run: async () => {
          const state = await invoke<{ dark_mode: boolean }>("get_control_center_state");
          await invoke("set_dark_mode", { enabled: !state.dark_mode });
          await invoke("hide_spotlight");
        },
      },
      {
        id: "control-center",
        title: "Open Control Center",
        subtitle: "Wi-Fi, Bluetooth, Brightness & Volume",
        icon: SlidersHorizontal,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("toggle_control_center");
        },
      },
      {
        id: "settings",
        title: "MacShell Settings",
        subtitle: "Customize Dock, Menu Bar, and Widgets",
        icon: Settings,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("open_settings_window");
        },
      },
      {
        id: "app-library",
        title: "Open App Library",
        subtitle: "Browse and pin installed Windows apps",
        icon: LayoutGrid,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("open_app_library");
        },
      },
      {
        id: "mission-control",
        title: "Mission Control",
        subtitle: "Exposé overview of all open windows (Ctrl+Up)",
        icon: Monitor,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("open_mission_control", { mode: "expose" });
        },
      },
      {
        id: "app-switcher",
        title: "App Switcher",
        subtitle: "Cycle open applications (Alt+~)",
        icon: Layers,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("open_mission_control", { mode: "switcher" });
        },
      },
      {
        id: "widgets-toggle",
        title: "Toggle Desktop Widgets",
        subtitle: "Show or hide desktop widget canvas",
        icon: Sparkles,
        run: async () => {
          await invoke("toggle_widgets");
          await invoke("hide_spotlight");
        },
      },
      {
        id: "minimize-win",
        title: "Minimize Active Window (Genie)",
        subtitle: "Genie-warp active window into Dock",
        icon: Minimize2,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("minimize_active_window");
        },
      },
      {
        id: "maximize-win",
        title: "Maximize / Restore Active Window",
        subtitle: "Toggle zoom on topmost app window",
        icon: Maximize2,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("maximize_active_window");
        },
      },
      {
        id: "empty-trash",
        title: "Empty Recycle Bin",
        subtitle: "Clear deleted files via Windows confirmation",
        icon: Trash2,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("empty_recycle_bin");
        },
      },
      {
        id: "terminal",
        title: "Open Windows Terminal",
        subtitle: "Launch wt.exe",
        icon: Terminal,
        run: async () => {
          await invoke("focus_or_launch_app", { path: "wt.exe" });
          await invoke("hide_spotlight");
        },
      },
      {
        id: "lock",
        title: "Lock Screen",
        subtitle: "Lock Windows session immediately",
        icon: Lock,
        run: async () => {
          await invoke("hide_spotlight");
          await invoke("lock_workstation");
        },
      },
    ],
    [],
  );

  const filteredApps = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return apps.slice(0, 24);
    const matches = apps.filter((a) => a.name.toLowerCase().includes(q));
    matches.sort((a, b) => {
      const ap = a.name.toLowerCase().startsWith(q) ? 0 : 1;
      const bp = b.name.toLowerCase().startsWith(q) ? 0 : 1;
      return ap - bp || a.name.localeCompare(b.name);
    });
    return matches.slice(0, 24);
  }, [apps, query]);

  const filteredActions = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return quickActions;
    return quickActions.filter(
      (a) =>
        a.title.toLowerCase().includes(q) || a.subtitle.toLowerCase().includes(q),
    );
  }, [quickActions, query]);

  const filteredClipboard = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return clipboardItems;
    return clipboardItems.filter((c) => c.text.toLowerCase().includes(q));
  }, [clipboardItems, query]);

  const currentCount = useMemo(() => {
    if (activeTab === "apps") return filteredApps.length;
    if (activeTab === "files") return files.length;
    if (activeTab === "actions") return filteredActions.length;
    return filteredClipboard.length;
  }, [
    activeTab,
    filteredApps.length,
    files.length,
    filteredActions.length,
    filteredClipboard.length,
  ]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query, activeTab]);

  const handleCopyValue = async (text: string, label: string) => {
    try {
      await invoke("copy_clipboard_item", { text });
      setCopiedBanner(`Copied ${label}`);
      window.setTimeout(() => setCopiedBanner(null), 1600);
    } catch (error) {
      console.error("Clipboard copy failed:", error);
    }
  };

  const executeSelected = async (index = selectedIndex) => {
    if (evalResult && index === 0 && activeTab === "apps" && filteredApps.length === 0) {
      await handleCopyValue(evalResult.copyValue, evalResult.copyValue);
      return;
    }

    if (activeTab === "apps") {
      const app = filteredApps[index];
      if (app) {
        await invoke("focus_or_launch_app", { path: app.path });
        await invoke("hide_spotlight");
      } else if (evalResult) {
        await handleCopyValue(evalResult.copyValue, evalResult.copyValue);
      }
      return;
    }

    if (activeTab === "files") {
      const file = files[index];
      if (file) {
        await invoke("launch_app", { path: file.path });
        await invoke("hide_spotlight");
      }
      return;
    }

    if (activeTab === "actions") {
      const act = filteredActions[index];
      if (act) {
        await act.run();
      }
      return;
    }

    if (activeTab === "clipboard") {
      const clip = filteredClipboard[index];
      if (clip) {
        await invoke("copy_clipboard_item", { text: clip.text });
        await invoke("hide_spotlight");
      }
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      void invoke("hide_spotlight");
      return;
    }
    if (e.key === "Tab") {
      e.preventDefault();
      const idx = TABS.findIndex((t) => t.id === activeTab);
      const nextIdx = e.shiftKey
        ? (idx - 1 + TABS.length) % TABS.length
        : (idx + 1) % TABS.length;
      setActiveTab(TABS[nextIdx].id);
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (currentCount > 0) {
        setSelectedIndex((prev) => (prev + 1) % currentCount);
      }
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      if (currentCount > 0) {
        setSelectedIndex((prev) => (prev - 1 + currentCount) % currentCount);
      }
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      if (evalResult && (e.ctrlKey || currentCount === 0)) {
        void handleCopyValue(evalResult.copyValue, evalResult.copyValue);
      } else {
        void executeSelected();
      }
    }
  };

  return (
    <div className="h-full w-full p-2 select-none" onKeyDown={handleKeyDown}>
      <div className="liquid-glass liquid-glass-dark flex h-full w-full flex-col overflow-hidden rounded-2xl text-white">
        {/* Search Input Row */}
        <div className="flex items-center gap-3 border-b border-white/10 px-4 py-3.5">
          <Search className="h-5 w-5 shrink-0 text-[#007AFF]" />
          <input
            ref={inputRef}
            type="text"
            autoFocus
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Spotlight Search • Apps, Files, Math (20+30), 1000 USD to INR..."
            className="w-full bg-transparent text-sm text-white placeholder:text-white/40 focus:outline-none"
          />
          {copiedBanner ? (
            <span className="flex shrink-0 items-center gap-1 rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300">
              <Check className="h-3 w-3" />
              {copiedBanner}
            </span>
          ) : (
            <span className="shrink-0 rounded-md border border-white/15 bg-white/5 px-2 py-0.5 text-[10px] font-medium text-white/45">
              ESC
            </span>
          )}
        </div>

        {/* Inline Math / Unit / Currency Evaluation Card */}
        {evalResult && (
          <button
            type="button"
            onClick={() => void handleCopyValue(evalResult.copyValue, evalResult.copyValue)}
            className="mx-3 mt-2.5 flex cursor-pointer items-center justify-between rounded-xl border border-[#007AFF]/45 bg-[#007AFF]/15 px-3.5 py-2.5 text-left transition-colors hover:bg-[#007AFF]/25"
          >
            <div className="flex items-center gap-3">
              <span className="flex h-8 w-8 items-center justify-center rounded-lg bg-[#007AFF] text-white">
                <Calculator className="h-4 w-4" />
              </span>
              <div>
                <div className="text-base font-bold leading-tight text-white">
                  {evalResult.title}
                </div>
                <div className="text-[11px] text-white/70">{evalResult.subtitle}</div>
              </div>
            </div>
            <span className="rounded-md bg-white/10 px-2 py-0.5 text-[10px] font-medium text-white/80">
              Click to copy
            </span>
          </button>
        )}

        {/* Tabs */}
        <div className="flex items-center gap-1.5 border-b border-white/10 px-4 py-2 text-[11px]">
          {TABS.map((tab) => {
            const active = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => setActiveTab(tab.id)}
                className={`cursor-pointer rounded-lg px-2.5 py-1 font-medium transition-colors ${
                  active
                    ? "bg-[#007AFF] text-white shadow-sm"
                    : "text-white/65 hover:bg-white/10 hover:text-white"
                }`}
              >
                {tab.label}
              </button>
            );
          })}
          <span className="ml-auto text-[10px] text-white/40">Tab to switch</span>
        </div>

        {/* Results List */}
        <div className="flex-1 space-y-1 overflow-y-auto p-2.5">
          {activeTab === "apps" &&
            (filteredApps.length === 0 ? (
              <div className="py-10 text-center text-xs text-white/45">
                {evalResult
                  ? "Press Enter or click the card above to copy result"
                  : "No matching applications found"}
              </div>
            ) : (
              filteredApps.map((app, idx) => (
                <button
                  key={app.path}
                  type="button"
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => void executeSelected(idx)}
                  className={`flex w-full cursor-pointer items-center justify-between rounded-xl px-3 py-2 text-left text-xs transition-colors ${
                    idx === selectedIndex
                      ? "bg-[#007AFF] text-white"
                      : "text-white/90 hover:bg-white/10"
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-white/10">
                      {app.iconDataUrl ? (
                        <img
                          src={app.iconDataUrl}
                          alt={app.name}
                          draggable={false}
                          className="h-5 w-5 object-contain"
                        />
                      ) : (
                        <AppWindow className="h-4 w-4" />
                      )}
                    </div>
                    <div className="min-w-0">
                      <div className="truncate font-semibold">{app.name}</div>
                      <div className="truncate text-[10px] opacity-60">{app.path}</div>
                    </div>
                  </div>
                  <span className="text-[10px] opacity-70">Launch</span>
                </button>
              ))
            ))}

          {activeTab === "files" &&
            (files.length === 0 ? (
              <div className="py-10 text-center text-xs text-white/45">
                No matching files or folders in Desktop, Documents, Downloads, or Pictures
              </div>
            ) : (
              files.map((file, idx) => (
                <div
                  key={file.path}
                  role="button"
                  tabIndex={0}
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => void executeSelected(idx)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      void executeSelected(idx);
                    }
                  }}
                  className={`flex w-full cursor-pointer items-center justify-between gap-2 rounded-xl px-3 py-2 text-left text-xs transition-colors ${
                    idx === selectedIndex
                      ? "bg-[#007AFF] text-white"
                      : "text-white/90 hover:bg-white/10"
                  }`}
                >
                  <div className="flex min-w-0 flex-1 items-center gap-3">
                    <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-white/10">
                      {file.isDir ? (
                        <Folder className="h-4 w-4 text-sky-300" />
                      ) : (
                        <File className="h-4 w-4 text-white/80" />
                      )}
                    </span>
                    <div className="min-w-0">
                      <div className="truncate font-semibold">{file.name}</div>
                      <div className="truncate text-[10px] opacity-60">
                        {file.parentName} • {file.path}
                      </div>
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    {!file.isDir && (
                      <button
                        type="button"
                        title="Quick Look Preview"
                        onClick={(e) => {
                          e.stopPropagation();
                          void invoke("open_quicklook", { path: file.path });
                        }}
                        className="flex cursor-pointer items-center gap-1 rounded-lg bg-white/15 px-2 py-1 text-[10px] font-medium hover:bg-white/25"
                      >
                        <Eye className="h-3 w-3" />
                        <span>Quick Look</span>
                      </button>
                    )}
                    <span className="text-[10px] opacity-70">Open</span>
                  </div>
                </div>
              ))
            ))}

          {activeTab === "actions" &&
            filteredActions.map((act, idx) => {
              const Icon = act.icon;
              return (
                <button
                  key={act.id}
                  type="button"
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => void executeSelected(idx)}
                  className={`flex w-full cursor-pointer items-center justify-between rounded-xl px-3 py-2 text-left text-xs transition-colors ${
                    idx === selectedIndex
                      ? "bg-[#007AFF] text-white"
                      : "text-white/90 hover:bg-white/10"
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-white/10">
                      <Icon className="h-4 w-4" />
                    </span>
                    <div className="min-w-0">
                      <div className="truncate font-semibold">{act.title}</div>
                      <div className="truncate text-[10px] opacity-60">
                        {act.subtitle}
                      </div>
                    </div>
                  </div>
                  <Zap className="h-3.5 w-3.5 opacity-70" />
                </button>
              );
            })}

          {activeTab === "clipboard" &&
            (filteredClipboard.length === 0 ? (
              <div className="py-10 text-center text-xs text-white/45">
                Clipboard history is empty — copy any text on Windows to capture it
              </div>
            ) : (
              filteredClipboard.map((clip, idx) => (
                <button
                  key={clip.id}
                  type="button"
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={() => void executeSelected(idx)}
                  className={`flex w-full cursor-pointer items-center justify-between gap-3 rounded-xl px-3 py-2 text-left text-xs transition-colors ${
                    idx === selectedIndex
                      ? "bg-[#007AFF] text-white"
                      : "text-white/90 hover:bg-white/10"
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-white/10">
                      <Clipboard className="h-3.5 w-3.5" />
                    </span>
                    <span className="truncate font-medium">{clip.preview}</span>
                  </div>
                  <span className="shrink-0 text-[10px] opacity-70">Copy</span>
                </button>
              ))
            ))}
        </div>
      </div>
    </div>
  );
}

export default Spotlight;
