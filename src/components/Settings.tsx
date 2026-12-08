import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowDown,
  ArrowUp,
  FolderSearch,
  LayoutGrid,
  Monitor,
  PanelTop,
  Plus,
  RotateCcw,
  Settings as SettingsIcon,
  Sliders,
  Trash2,
  X,
} from "lucide-react";
import {
  DEFAULT_PREFERENCES,
  type MacShellPreferences,
  type WidgetEnabledMap,
} from "../types/preferences";

type SettingsTab = "general" | "dock" | "menubar" | "widgets";

interface ToggleSwitchProps {
  checked: boolean;
  disabled?: boolean;
  onChange: (next: boolean) => void;
  ariaLabel: string;
}

function ToggleSwitch({
  checked,
  disabled = false,
  onChange,
  ariaLabel,
}: ToggleSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors focus:outline-none disabled:cursor-not-allowed disabled:opacity-45 ${
        checked ? "bg-[#007AFF]" : "bg-white/20"
      }`}
    >
      <span
        className={`inline-block h-4 w-4 transform rounded-full bg-white shadow transition-transform ${
          checked ? "translate-x-4.5" : "translate-x-0.5"
        }`}
      />
    </button>
  );
}

export function Settings() {
  const [activeTab, setActiveTab] = useState<SettingsTab>("general");
  const [prefs, setPrefs] = useState<MacShellPreferences>(DEFAULT_PREFERENCES);
  const [startWithWindows, setStartWithWindows] = useState(false);
  const [customLabel, setCustomLabel] = useState("");
  const [customPath, setCustomPath] = useState("");

  const loadAll = useCallback(async () => {
    try {
      const [loadedPrefs, startup] = await Promise.all([
        invoke<MacShellPreferences>("get_preferences"),
        invoke<boolean>("get_start_with_windows"),
      ]);
      setPrefs(loadedPrefs);
      setStartWithWindows(startup);
    } catch (error) {
      console.error("Failed to load Settings:", error);
    }
  }, []);

  useEffect(() => {
    void loadAll();

    const unlistenOpened = listen("settings-opened", () => {
      void loadAll();
    });

    const unlistenPrefs = listen<MacShellPreferences>(
      "preferences-updated",
      (event) => setPrefs(event.payload),
    );

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void invoke("hide_settings_window");
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      void unlistenOpened.then((u) => u());
      void unlistenPrefs.then((u) => u());
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [loadAll]);

  const commitPreferences = (next: MacShellPreferences) => {
    setPrefs(next);
    void invoke("update_preferences", { prefs: next }).catch((error) => {
      console.error("Failed to save preferences:", error);
    });
  };

  const handleToggleStartup = async (enabled: boolean) => {
    setStartWithWindows(enabled);
    try {
      const applied = await invoke<boolean>("toggle_start_with_windows", {
        enabled,
      });
      setStartWithWindows(applied);
    } catch (error) {
      console.error("Failed to update Start with Windows:", error);
      setStartWithWindows(!enabled);
    }
  };

  const moveMenuBarItem = (index: number, delta: -1 | 1) => {
    const target = index + delta;
    if (target < 0 || target >= prefs.menubarItems.length) return;
    const nextItems = [...prefs.menubarItems];
    const [moved] = nextItems.splice(index, 1);
    nextItems.splice(target, 0, moved);
    commitPreferences({ ...prefs, menubarItems: nextItems });
  };

  const handleAddCustomTool = () => {
    const label = customLabel.trim();
    const path = customPath.trim();
    if (!label || !path) return;
    const nextItems = [
      ...prefs.menubarItems,
      {
        id: `app-${Date.now()}`,
        label,
        kind: "app",
        path,
        enabled: true,
      },
    ];
    commitPreferences({ ...prefs, menubarItems: nextItems });
    setCustomLabel("");
    setCustomPath("");
  };

  const handleBrowseCustomTool = async () => {
    try {
      const selected = await open({
        title: "Select App for Menu Bar",
        multiple: false,
        directory: false,
        filters: [{ name: "Executable Files", extensions: ["exe", "lnk"] }],
      });
      if (typeof selected === "string" && selected.trim()) {
        setCustomPath(selected);
        if (!customLabel.trim()) {
          const stem = (selected.split(/[/\\]/).pop() ?? "")
            .replace(/\.(exe|lnk)$/i, "")
            .trim();
          setCustomLabel(stem || "Custom App");
        }
      }
    } catch (error) {
      console.error("Browse failed:", error);
    }
  };

  const tabs: Array<{ id: SettingsTab; label: string; icon: typeof SettingsIcon }> = [
    { id: "general", label: "General", icon: Sliders },
    { id: "dock", label: "Dock", icon: Monitor },
    { id: "menubar", label: "Menu Bar", icon: PanelTop },
    { id: "widgets", label: "Widgets", icon: LayoutGrid },
  ];

  const widgetLabels: Array<{ id: keyof WidgetEnabledMap; label: string; desc: string }> = [
    { id: "calendar", label: "Date & Monthly Calendar", desc: "Expandable month grid widget" },
    { id: "clock", label: "Analog & Digital Clock", desc: "Live SVG analog face + digital clock" },
    { id: "timer", label: "Countdown Timer", desc: "Quick 1m, 5m, 10m, 25m presets" },
    { id: "media", label: "Now Playing Media", desc: "Windows GSMTC metadata & playback controls" },
  ];

  return (
    <div className="h-full w-full p-2 select-none">
      <div className="liquid-glass liquid-glass-dark flex h-full w-full overflow-hidden rounded-2xl text-xs text-white">
        {/* Sidebar */}
        <aside className="flex w-[190px] shrink-0 flex-col justify-between border-r border-white/10 bg-black/25 p-3">
          <div>
            <div className="mb-4 flex items-center gap-2 px-2">
              <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-[#007AFF] text-white">
                <SettingsIcon className="h-4 w-4" />
              </span>
              <div>
                <div className="text-xs font-semibold text-white">MacShell</div>
                <div className="text-[10px] text-white/50">Settings v2.0</div>
              </div>
            </div>

            <nav className="space-y-1">
              {tabs.map((tab) => {
                const Icon = tab.icon;
                const active = activeTab === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    onClick={() => setActiveTab(tab.id)}
                    className={`flex w-full cursor-pointer items-center gap-2.5 rounded-xl px-2.5 py-2 text-left font-medium transition-colors ${
                      active
                        ? "bg-[#007AFF] text-white shadow-sm"
                        : "text-white/75 hover:bg-white/10 hover:text-white"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    <span>{tab.label}</span>
                  </button>
                );
              })}
            </nav>
          </div>

          <div className="px-2 text-[10px] leading-relaxed text-white/40">
            Saved automatically to %LOCALAPPDATA%\MacShell\preferences.json
          </div>
        </aside>

        {/* Main Content */}
        <div className="flex flex-1 flex-col overflow-hidden">
          <div className="flex items-center justify-between border-b border-white/10 px-5 py-3">
            <h1 className="text-sm font-semibold capitalize text-white">
              {activeTab === "menubar" ? "Menu Bar & Custom Tools" : activeTab}
            </h1>
            <button
              type="button"
              aria-label="Close Settings"
              onClick={() => void invoke("hide_settings_window")}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/75 hover:bg-white/20 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>

          <div className="flex-1 space-y-3 overflow-y-auto p-5">
            {activeTab === "general" && (
              <div className="space-y-2.5">
                <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-4 py-3">
                  <div>
                    <div className="font-semibold text-white">Start with Windows</div>
                    <div className="text-[11px] text-white/55">
                      Launch MacShell automatically when signing into Windows
                    </div>
                  </div>
                  <ToggleSwitch
                    ariaLabel="Start with Windows"
                    checked={startWithWindows}
                    onChange={(v) => void handleToggleStartup(v)}
                  />
                </div>

                <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-4 py-3">
                  <div>
                    <div className="font-semibold text-white">
                      MacBook Auto-Hide Menu Bar
                    </div>
                    <div className="text-[11px] text-white/55">
                      Slide top bar off-screen for full height; reveal on top 3px hover
                    </div>
                  </div>
                  <ToggleSwitch
                    ariaLabel="MacBook Auto-Hide Menu Bar"
                    checked={prefs.autoHideMenubar}
                    onChange={(v) =>
                      commitPreferences({ ...prefs, autoHideMenubar: v })
                    }
                  />
                </div>

                <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-4 py-3">
                  <div>
                    <div className="font-semibold text-white">
                      Reserve Top Menu Bar Space
                    </div>
                    <div className="text-[11px] text-white/55">
                      {prefs.autoHideMenubar
                        ? "Applies automatically when Auto-Hide Menu Bar is off"
                        : "Stop maximized windows below the 34px top bar via AppBar"}
                    </div>
                  </div>
                  <ToggleSwitch
                    ariaLabel="Reserve Top Menu Bar Space"
                    checked={prefs.reserveMenubarSpace}
                    disabled={prefs.autoHideMenubar}
                    onChange={(v) =>
                      commitPreferences({ ...prefs, reserveMenubarSpace: v })
                    }
                  />
                </div>

                <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-4 py-3">
                  <div>
                    <div className="font-semibold text-white">Smart Auto-Hide Dock</div>
                    <div className="text-[11px] text-white/55">
                      Hide dock when overlapped by windows; touch bottom 4px to reveal
                    </div>
                  </div>
                  <ToggleSwitch
                    ariaLabel="Smart Auto-Hide Dock"
                    checked={prefs.smartAutoHideDock}
                    onChange={(v) =>
                      commitPreferences({ ...prefs, smartAutoHideDock: v })
                    }
                  />
                </div>
              </div>
            )}

            {activeTab === "dock" && (
              <div className="space-y-3">
                <div className="rounded-xl border border-white/10 bg-white/5 p-4">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="font-semibold text-white">Icon Size</span>
                    <span className="text-[11px] text-white/65 tabular-nums">
                      {prefs.dockIconSize}px
                    </span>
                  </div>
                  <input
                    type="range"
                    min={32}
                    max={64}
                    value={prefs.dockIconSize}
                    onChange={(e) =>
                      commitPreferences({
                        ...prefs,
                        dockIconSize: Number(e.target.value),
                      })
                    }
                    className="h-1.5 w-full cursor-pointer accent-[#007AFF]"
                  />
                </div>

                <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-4 py-3">
                  <div>
                    <div className="font-semibold text-white">Cursor Magnification</div>
                    <div className="text-[11px] text-white/55">
                      Parabolic cosine zoom on icon hover
                    </div>
                  </div>
                  <ToggleSwitch
                    ariaLabel="Cursor Magnification"
                    checked={prefs.dockMagnification}
                    onChange={(v) =>
                      commitPreferences({ ...prefs, dockMagnification: v })
                    }
                  />
                </div>

                <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-4 py-3">
                  <div>
                    <div className="font-semibold text-white">
                      Show Recent Apps Zone
                    </div>
                    <div className="text-[11px] text-white/55">
                      Display up to 3 recently launched apps in middle Dock zone
                    </div>
                  </div>
                  <ToggleSwitch
                    ariaLabel="Show Recent Apps Zone"
                    checked={prefs.dockShowRecents}
                    onChange={(v) =>
                      commitPreferences({ ...prefs, dockShowRecents: v })
                    }
                  />
                </div>

                <div className="rounded-xl border border-white/10 bg-white/5 p-4">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="font-semibold text-white">Dock Glass Opacity</span>
                    <span className="text-[11px] text-white/65 tabular-nums">
                      {prefs.dockGlassOpacity}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={5}
                    max={60}
                    value={prefs.dockGlassOpacity}
                    onChange={(e) =>
                      commitPreferences({
                        ...prefs,
                        dockGlassOpacity: Number(e.target.value),
                      })
                    }
                    className="h-1.5 w-full cursor-pointer accent-[#007AFF]"
                  />
                </div>
              </div>
            )}

            {activeTab === "menubar" && (
              <div className="space-y-3">
                <div className="space-y-1.5">
                  {prefs.menubarItems.map((item, idx) => (
                    <div
                      key={item.id}
                      className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-3 py-2"
                    >
                      <div className="min-w-0 flex-1 pr-2">
                        <div className="truncate font-medium text-white">
                          {item.label}
                        </div>
                        <div className="truncate text-[10px] text-white/50">
                          {item.kind === "app"
                            ? `Custom Tool • ${item.path}`
                            : "System Telemetry"}
                        </div>
                      </div>

                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          disabled={idx === 0}
                          onClick={() => moveMenuBarItem(idx, -1)}
                          aria-label={`Move ${item.label} up`}
                          className="cursor-pointer rounded-md bg-white/10 p-1 text-white/75 hover:bg-white/20 disabled:opacity-30"
                        >
                          <ArrowUp className="h-3 w-3" />
                        </button>
                        <button
                          type="button"
                          disabled={idx === prefs.menubarItems.length - 1}
                          onClick={() => moveMenuBarItem(idx, 1)}
                          aria-label={`Move ${item.label} down`}
                          className="cursor-pointer rounded-md bg-white/10 p-1 text-white/75 hover:bg-white/20 disabled:opacity-30"
                        >
                          <ArrowDown className="h-3 w-3" />
                        </button>
                        {item.kind === "app" && (
                          <button
                            type="button"
                            onClick={() =>
                              commitPreferences({
                                ...prefs,
                                menubarItems: prefs.menubarItems.filter(
                                  (m) => m.id !== item.id,
                                ),
                              })
                            }
                            aria-label={`Remove ${item.label}`}
                            className="cursor-pointer rounded-md bg-red-500/15 p-1 text-red-300 hover:bg-red-500/30"
                          >
                            <Trash2 className="h-3 w-3" />
                          </button>
                        )}
                        <ToggleSwitch
                          ariaLabel={`Toggle ${item.label}`}
                          checked={item.enabled}
                          onChange={(enabled) =>
                            commitPreferences({
                              ...prefs,
                              menubarItems: prefs.menubarItems.map((m) =>
                                m.id === item.id ? { ...m, enabled } : m,
                              ),
                            })
                          }
                        />
                      </div>
                    </div>
                  ))}
                </div>

                {/* Add Custom Quick-Launch Tool */}
                <div className="rounded-xl border border-white/10 bg-white/5 p-3.5">
                  <div className="mb-2 font-semibold text-white">
                    Add Custom Quick-Launch Pill
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    <input
                      type="text"
                      value={customLabel}
                      onChange={(e) => setCustomLabel(e.target.value)}
                      placeholder="Label (e.g., Wispr Flow)"
                      className="rounded-lg border border-white/15 bg-black/40 px-2.5 py-1.5 text-xs text-white placeholder:text-white/40 focus:border-[#007AFF] focus:outline-none"
                    />
                    <div className="flex gap-1.5">
                      <input
                        type="text"
                        value={customPath}
                        onChange={(e) => setCustomPath(e.target.value)}
                        placeholder="Path (.exe or .lnk)"
                        className="w-full rounded-lg border border-white/15 bg-black/40 px-2.5 py-1.5 text-xs text-white placeholder:text-white/40 focus:border-[#007AFF] focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={() => void handleBrowseCustomTool()}
                        aria-label="Browse executable"
                        className="cursor-pointer rounded-lg bg-white/10 px-2 text-white/85 hover:bg-white/20"
                      >
                        <FolderSearch className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={!customLabel.trim() || !customPath.trim()}
                    onClick={handleAddCustomTool}
                    className="mt-2.5 flex cursor-pointer items-center gap-1.5 rounded-lg bg-[#007AFF] px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-500 disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    <span>Add to Menu Bar</span>
                  </button>
                </div>
              </div>
            )}

            {activeTab === "widgets" && (
              <div className="space-y-2.5">
                {widgetLabels.map((w) => (
                  <div
                    key={w.id}
                    className="flex items-center justify-between rounded-xl border border-white/10 bg-white/5 px-4 py-3"
                  >
                    <div>
                      <div className="font-semibold text-white">{w.label}</div>
                      <div className="text-[11px] text-white/55">{w.desc}</div>
                    </div>
                    <ToggleSwitch
                      ariaLabel={`Toggle ${w.label}`}
                      checked={prefs.widgetsEnabled[w.id]}
                      onChange={(enabled) =>
                        commitPreferences({
                          ...prefs,
                          widgetsEnabled: {
                            ...prefs.widgetsEnabled,
                            [w.id]: enabled,
                          },
                        })
                      }
                    />
                  </div>
                ))}

                <div className="flex items-center justify-between rounded-xl border border-[#007AFF]/35 bg-[#007AFF]/15 px-4 py-3">
                  <div>
                    <div className="font-semibold text-white">
                      Edit Widgets (Drag Layout)
                    </div>
                    <div className="text-[11px] text-white/70">
                      Unlock drag-to-reposition handles on the desktop widgets panel
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() =>
                        commitPreferences({ ...prefs, widgetPositions: {} })
                      }
                      className="flex cursor-pointer items-center gap-1 rounded-lg bg-white/10 px-2.5 py-1 text-[11px] font-medium text-white/85 hover:bg-white/20"
                    >
                      <RotateCcw className="h-3 w-3" />
                      <span>Reset</span>
                    </button>
                    <ToggleSwitch
                      ariaLabel="Edit Widgets Drag Mode"
                      checked={prefs.widgetsEditMode}
                      onChange={(v) =>
                        commitPreferences({ ...prefs, widgetsEditMode: v })
                      }
                    />
                  </div>
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

export default Settings;
