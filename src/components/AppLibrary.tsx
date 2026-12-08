import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  AppWindow,
  Check,
  FolderSearch,
  LayoutGrid,
  Loader2,
  Plus,
  Search,
  X,
} from "lucide-react";
import {
  DEFAULT_PREFERENCES,
  type InstalledApp,
  type MacShellPreferences,
  type PinnedAppRecord,
} from "../types/preferences";

function deriveAppName(filePath: string): string {
  const fileName = filePath.split(/[/\\]/).pop() ?? filePath;
  const stem = fileName.replace(/\.(exe|lnk)$/i, "").trim();
  return stem || "Pinned App";
}

export function AppLibrary() {
  const [apps, setApps] = useState<InstalledApp[]>([]);
  const [loading, setLoading] = useState(true);
  const [query, setQuery] = useState("");
  const [pinnedDock, setPinnedDock] = useState<PinnedAppRecord[]>([]);
  const [prefs, setPrefs] = useState<MacShellPreferences>(DEFAULT_PREFERENCES);
  const inputRef = useRef<HTMLInputElement>(null);

  const loadLibrary = useCallback(async () => {
    setLoading(true);
    try {
      const [installed, dockApps, loadedPrefs] = await Promise.all([
        invoke<InstalledApp[]>("scan_installed_apps"),
        invoke<PinnedAppRecord[]>("get_pinned_apps"),
        invoke<MacShellPreferences>("get_preferences"),
      ]);
      setApps(installed);
      setPinnedDock(dockApps);
      setPrefs(loadedPrefs);
    } catch (error) {
      console.error("Failed to load App Library:", error);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadLibrary();

    const unlistenOpened = listen("app-library-opened", () => {
      setQuery("");
      window.setTimeout(() => inputRef.current?.focus(), 50);
      void Promise.all([
        invoke<PinnedAppRecord[]>("get_pinned_apps"),
        invoke<MacShellPreferences>("get_preferences"),
      ])
        .then(([dockApps, loadedPrefs]) => {
          setPinnedDock(dockApps);
          setPrefs(loadedPrefs);
        })
        .catch(() => {});
    });

    const unlistenPinned = listen<PinnedAppRecord[]>(
      "pinned-apps-updated",
      (event) => setPinnedDock(event.payload),
    );

    const unlistenPrefs = listen<MacShellPreferences>(
      "preferences-updated",
      (event) => setPrefs(event.payload),
    );

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void invoke("hide_app_library");
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      void unlistenOpened.then((u) => u());
      void unlistenPinned.then((u) => u());
      void unlistenPrefs.then((u) => u());
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [loadLibrary]);

  const filteredApps = useMemo(() => {
    const trimmed = query.trim().toLowerCase();
    if (!trimmed) return apps;
    return apps.filter((app) => app.name.toLowerCase().includes(trimmed));
  }, [apps, query]);

  const isInDock = useCallback(
    (appPath: string) =>
      pinnedDock.some((p) => p.path.toLowerCase() === appPath.toLowerCase()),
    [pinnedDock],
  );

  const isInMenuBar = useCallback(
    (appPath: string) =>
      prefs.menubarItems.some(
        (m) => m.kind === "app" && m.path?.toLowerCase() === appPath.toLowerCase(),
      ),
    [prefs.menubarItems],
  );

  const handleToggleDock = async (name: string, path: string) => {
    try {
      if (isInDock(path)) {
        const updated = await invoke<PinnedAppRecord[]>("remove_pinned_app", { path });
        setPinnedDock(updated);
      } else {
        const updated = await invoke<PinnedAppRecord[]>("add_pinned_app", { name, path });
        setPinnedDock(updated);
      }
    } catch (error) {
      console.error("Failed to toggle Dock pin:", error);
    }
  };

  const handleToggleMenuBar = async (name: string, path: string) => {
    const exists = isInMenuBar(path);
    const nextItems = exists
      ? prefs.menubarItems.filter(
          (m) => !(m.kind === "app" && m.path?.toLowerCase() === path.toLowerCase()),
        )
      : [
          ...prefs.menubarItems,
          {
            id: `app-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
            label: name,
            kind: "app",
            path,
            enabled: true,
          },
        ];

    const nextPrefs: MacShellPreferences = {
      ...prefs,
      menubarItems: nextItems,
    };
    setPrefs(nextPrefs);
    try {
      await invoke("update_preferences", { prefs: nextPrefs });
    } catch (error) {
      console.error("Failed to update Menu Bar quick-launch tool:", error);
    }
  };

  const handleBrowseExe = async () => {
    try {
      const selected = await open({
        title: "Browse Executable to Pin",
        multiple: false,
        directory: false,
        filters: [{ name: "Executable Files", extensions: ["exe", "lnk"] }],
      });
      if (typeof selected === "string" && selected.trim()) {
        const name = deriveAppName(selected);
        const updated = await invoke<PinnedAppRecord[]>("add_pinned_app", {
          name,
          path: selected,
        });
        setPinnedDock(updated);
      }
    } catch (error) {
      console.error("Browse .exe failed:", error);
    }
  };

  const handleLaunchApp = async (path: string) => {
    try {
      await invoke("focus_or_launch_app", { path });
      await invoke("hide_app_library");
    } catch (error) {
      console.error("Failed to launch app:", error);
    }
  };

  return (
    <div className="h-full w-full p-2 select-none">
      <div className="flex h-full w-full flex-col overflow-hidden rounded-2xl border border-white/15 bg-neutral-900/90 text-white shadow-2xl backdrop-blur-2xl">
        {/* Header */}
        <div className="flex items-center justify-between gap-3 border-b border-white/10 px-4 py-3">
          <div className="flex items-center gap-2">
            <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-[#007AFF] text-white">
              <LayoutGrid className="h-4 w-4" />
            </span>
            <div>
              <h1 className="text-sm font-semibold leading-tight text-white">
                App Library
              </h1>
              <p className="text-[11px] text-white/55">
                Launch apps or pin them to your Dock and Menu Bar
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void handleBrowseExe()}
              className="flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/15 bg-white/10 px-2.5 py-1.5 text-xs font-medium text-white/90 transition-colors hover:bg-white/20 hover:text-white"
            >
              <FolderSearch className="h-3.5 w-3.5 text-[#007AFF]" />
              <span>Browse .exe...</span>
            </button>

            <button
              type="button"
              aria-label="Close App Library"
              onClick={() => void invoke("hide_app_library")}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/75 transition-colors hover:bg-white/20 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Search Bar */}
        <div className="px-4 py-2.5">
          <div className="flex items-center gap-2 rounded-xl border border-white/15 bg-black/40 px-3 py-2 focus-within:border-[#007AFF]/70">
            <Search className="h-4 w-4 shrink-0 text-white/50" />
            <input
              ref={inputRef}
              type="text"
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search installed apps (e.g., Wispr Flow, Chrome, VS Code)..."
              className="w-full bg-transparent text-xs text-white placeholder:text-white/40 focus:outline-none"
            />
            {query && (
              <button
                type="button"
                onClick={() => setQuery("")}
                className="cursor-pointer rounded-full p-0.5 text-white/50 hover:text-white"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        </div>

        {/* Installed Apps Grid */}
        <div className="flex-1 overflow-y-auto px-4 pb-4">
          {loading ? (
            <div className="flex h-full flex-col items-center justify-center gap-2 text-xs text-white/60">
              <Loader2 className="h-6 w-6 animate-spin text-[#007AFF]" />
              <span>Scanning Windows Start Menu shortcuts...</span>
            </div>
          ) : filteredApps.length === 0 ? (
            <div className="flex h-full flex-col items-center justify-center gap-2 text-xs text-white/55">
              <span>No installed apps match "{query}"</span>
              <button
                type="button"
                onClick={() => void handleBrowseExe()}
                className="cursor-pointer rounded-lg bg-[#007AFF] px-3 py-1.5 font-medium text-white hover:bg-blue-500"
              >
                Browse .exe manually
              </button>
            </div>
          ) : (
            <div className="grid grid-cols-4 gap-2.5">
              {filteredApps.map((app) => {
                const inDock = isInDock(app.path);
                const inBar = isInMenuBar(app.path);
                return (
                  <div
                    key={app.path}
                    className="group flex flex-col items-center justify-between rounded-2xl border border-white/10 bg-white/5 p-2.5 transition-colors hover:border-white/25 hover:bg-white/10"
                  >
                    <button
                      type="button"
                      onClick={() => void handleLaunchApp(app.path)}
                      className="flex w-full cursor-pointer flex-col items-center gap-2 focus:outline-none"
                    >
                      <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-white/10 shadow-sm ring-1 ring-white/15 transition-transform group-hover:scale-105">
                        {app.iconDataUrl ? (
                          <img
                            src={app.iconDataUrl}
                            alt={app.name}
                            draggable={false}
                            className="h-8 w-8 object-contain"
                          />
                        ) : (
                          <AppWindow className="h-6 w-6 text-[#007AFF]" />
                        )}
                      </div>
                      <span className="line-clamp-2 w-full text-center text-[11px] font-medium leading-tight text-white/90">
                        {app.name}
                      </span>
                    </button>

                    <div className="mt-2 flex w-full items-center justify-center gap-1">
                      <button
                        type="button"
                        onClick={() => void handleToggleDock(app.name, app.path)}
                        className={`flex flex-1 cursor-pointer items-center justify-center gap-0.5 rounded-lg py-1 text-[10px] font-medium transition-colors ${
                          inDock
                            ? "bg-[#007AFF] text-white"
                            : "bg-white/10 text-white/75 hover:bg-white/20 hover:text-white"
                        }`}
                      >
                        {inDock ? (
                          <>
                            <Check className="h-2.5 w-2.5" />
                            <span>Dock</span>
                          </>
                        ) : (
                          <>
                            <Plus className="h-2.5 w-2.5" />
                            <span>Dock</span>
                          </>
                        )}
                      </button>

                      <button
                        type="button"
                        onClick={() => void handleToggleMenuBar(app.name, app.path)}
                        className={`flex flex-1 cursor-pointer items-center justify-center gap-0.5 rounded-lg py-1 text-[10px] font-medium transition-colors ${
                          inBar
                            ? "bg-[#007AFF] text-white"
                            : "bg-white/10 text-white/75 hover:bg-white/20 hover:text-white"
                        }`}
                      >
                        {inBar ? (
                          <>
                            <Check className="h-2.5 w-2.5" />
                            <span>Bar</span>
                          </>
                        ) : (
                          <>
                            <Plus className="h-2.5 w-2.5" />
                            <span>Bar</span>
                          </>
                        )}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

export default AppLibrary;
