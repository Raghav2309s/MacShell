import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Bluetooth,
  Check,
  EyeOff,
  FileEdit,
  Moon,
  Pencil,
  RotateCcw,
  Settings,
  Sun,
  Volume2,
  VolumeX,
  Wifi,
} from "lucide-react";

interface ControlCenterState {
  volume_percent: number;
  is_muted: boolean;
  brightness_percent: number | null;
  brightness_supported: boolean;
  dark_mode: boolean;
}

type ControlId =
  | "connectivity"
  | "appearance"
  | "display"
  | "sound"
  | "quicknote"
  | "settings";

interface ControlDefinition {
  id: ControlId;
  label: string;
}

const ALL_CONTROLS: ControlDefinition[] = [
  { id: "connectivity", label: "Connectivity (Wi-Fi, Bluetooth, Focus)" },
  { id: "appearance", label: "Dark Mode & Night Light" },
  { id: "display", label: "Display Brightness" },
  { id: "sound", label: "Sound Volume" },
  { id: "quicknote", label: "Quick Note" },
  { id: "settings", label: "Windows Settings" },
];

const DEFAULT_ENABLED_CONTROLS: ControlId[] = [
  "connectivity",
  "appearance",
  "display",
  "sound",
  "quicknote",
  "settings",
];

const STORAGE_KEY = "macshell.controlCenter.enabledControls";
const FOCUS_STORAGE_KEY = "macshell.controlCenter.focusEnabled";

function loadSavedControls(): ControlId[] {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_ENABLED_CONTROLS;
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return DEFAULT_ENABLED_CONTROLS;
    const validIds = new Set(ALL_CONTROLS.map((c) => c.id));
    const filtered = parsed.filter(
      (id): id is ControlId => typeof id === "string" && validIds.has(id as ControlId),
    );
    return filtered.length > 0 ? filtered : DEFAULT_ENABLED_CONTROLS;
  } catch {
    return DEFAULT_ENABLED_CONTROLS;
  }
}

export function ControlCenter() {
  const [state, setState] = useState<ControlCenterState>({
    volume_percent: 50,
    is_muted: false,
    brightness_percent: 80,
    brightness_supported: true,
    dark_mode: true,
  });
  const [focusMode, setFocusMode] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem(FOCUS_STORAGE_KEY) === "true";
    } catch {
      return false;
    }
  });
  const [nightLightHint, setNightLightHint] = useState(false);
  const [enabledControls, setEnabledControls] = useState<ControlId[]>(loadSavedControls);
  const [isEditing, setIsEditing] = useState(false);

  const volumeTimerRef = useRef<number | null>(null);
  const brightnessTimerRef = useRef<number | null>(null);

  const refreshState = useCallback(async () => {
    try {
      const next = await invoke<ControlCenterState>("get_control_center_state");
      setState(next);
    } catch (error) {
      console.error("Failed to fetch Control Center state:", error);
    }
  }, []);

  useEffect(() => {
    void refreshState();

    const unlistenPromise = listen("control-center-opened", () => {
      void refreshState();
    });

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (isEditing) {
          setIsEditing(false);
        } else {
          void invoke("hide_control_center");
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown);

    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
      window.removeEventListener("keydown", handleKeyDown);
      if (volumeTimerRef.current !== null) {
        window.clearTimeout(volumeTimerRef.current);
      }
      if (brightnessTimerRef.current !== null) {
        window.clearTimeout(brightnessTimerRef.current);
      }
    };
  }, [refreshState, isEditing]);

  const saveControls = (next: ControlId[]) => {
    setEnabledControls(next);
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    } catch (error) {
      console.error("Failed to persist Control Center layout:", error);
    }
  };

  const toggleControlVisibility = (id: ControlId) => {
    const exists = enabledControls.includes(id);
    if (exists) {
      if (enabledControls.length <= 1) return;
      saveControls(enabledControls.filter((item) => item !== id));
    } else {
      const ordered = ALL_CONTROLS.map((c) => c.id).filter(
        (cid) => cid === id || enabledControls.includes(cid),
      );
      saveControls(ordered);
    }
  };

  const handleVolumeChange = (nextPercent: number) => {
    setState((prev) => ({
      ...prev,
      volume_percent: nextPercent,
      is_muted: nextPercent === 0 ? prev.is_muted : false,
    }));

    if (volumeTimerRef.current !== null) {
      window.clearTimeout(volumeTimerRef.current);
    }
    volumeTimerRef.current = window.setTimeout(() => {
      void invoke("set_volume", { percent: nextPercent }).catch((err) =>
        console.error("Failed to set volume:", err),
      );
    }, 35);
  };

  const handleToggleMute = async () => {
    const nextMuted = !state.is_muted;
    setState((prev) => ({ ...prev, is_muted: nextMuted }));
    try {
      await invoke("set_muted", { muted: nextMuted });
    } catch (error) {
      console.error("Failed to toggle mute:", error);
    }
  };

  const handleBrightnessChange = (nextPercent: number) => {
    setState((prev) => ({ ...prev, brightness_percent: nextPercent }));

    if (brightnessTimerRef.current !== null) {
      window.clearTimeout(brightnessTimerRef.current);
    }
    brightnessTimerRef.current = window.setTimeout(() => {
      void invoke<number | null>("set_brightness", { percent: nextPercent })
        .then((applied) => {
          if (applied === null) {
            setState((prev) => ({ ...prev, brightness_supported: false }));
          }
        })
        .catch((err) => console.error("Failed to set brightness:", err));
    }, 80);
  };

  const handleToggleDarkMode = async () => {
    const nextDark = !state.dark_mode;
    setState((prev) => ({ ...prev, dark_mode: nextDark }));
    try {
      await invoke("set_dark_mode", { enabled: nextDark });
    } catch (error) {
      console.error("Failed to toggle Dark Mode:", error);
      setState((prev) => ({ ...prev, dark_mode: !nextDark }));
    }
  };

  const handleOpenSettings = async (uri: string) => {
    try {
      await invoke("open_settings_page", { uri });
      await invoke("hide_control_center");
    } catch (error) {
      console.error(`Failed to open ${uri}:`, error);
    }
  };

  const handleQuickNote = async () => {
    try {
      await invoke("focus_or_launch_app", { path: "notepad.exe" });
      await invoke("hide_control_center");
    } catch (error) {
      console.error("Failed to launch Quick Note:", error);
    }
  };

  const handleToggleFocus = () => {
    const next = !focusMode;
    setFocusMode(next);
    try {
      window.localStorage.setItem(FOCUS_STORAGE_KEY, String(next));
    } catch {
      // ignore storage errors
    }
  };

  const isVisible = (id: ControlId) => enabledControls.includes(id);

  return (
    <div className="h-full w-full p-2 select-none">
      <div
        className={`liquid-glass flex h-full w-full flex-col justify-between rounded-2xl p-3 text-xs ${
          state.dark_mode ? "liquid-glass-dark" : "liquid-glass-light"
        }`}
      >
        <div className="flex flex-col gap-2.5 overflow-y-auto pr-0.5">
          {isEditing ? (
            <div className="flex flex-col gap-2">
              <div className="flex items-center justify-between px-1 pb-1">
                <span className="text-[12px] font-semibold text-white">
                  Customize Controls
                </span>
                <button
                  type="button"
                  onClick={() => saveControls(DEFAULT_ENABLED_CONTROLS)}
                  className="flex cursor-pointer items-center gap-1 rounded-lg bg-white/10 px-2 py-1 text-[11px] text-white/80 hover:bg-white/20 hover:text-white"
                >
                  <RotateCcw className="h-3 w-3" />
                  <span>Reset</span>
                </button>
              </div>

              {ALL_CONTROLS.map((ctrl) => {
                const active = isVisible(ctrl.id);
                return (
                  <button
                    key={ctrl.id}
                    type="button"
                    onClick={() => toggleControlVisibility(ctrl.id)}
                    className={`flex cursor-pointer items-center justify-between rounded-xl border px-3 py-2.5 text-left transition-colors ${
                      active
                        ? "border-[#007AFF]/50 bg-[#007AFF]/20 text-white"
                        : "border-white/10 bg-white/5 text-white/55 hover:bg-white/10"
                    }`}
                  >
                    <span className="font-medium">{ctrl.label}</span>
                    <span
                      className={`flex h-5 w-5 items-center justify-center rounded-full ${
                        active ? "bg-[#007AFF] text-white" : "bg-white/10 text-white/40"
                      }`}
                    >
                      {active ? (
                        <Check className="h-3 w-3" strokeWidth={2.5} />
                      ) : (
                        <EyeOff className="h-3 w-3" />
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
          ) : (
            <>
              {/* Top Row: Connectivity + Appearance Tiles */}
              {(isVisible("connectivity") || isVisible("appearance")) && (
                <div className="grid grid-cols-2 gap-2.5">
                  {isVisible("connectivity") && (
                    <div className="flex flex-col justify-between gap-2 rounded-2xl border border-white/15 bg-neutral-900/80 p-2.5 backdrop-blur-2xl">
                      <button
                        type="button"
                        onClick={() => void handleOpenSettings("ms-settings:network-wifi")}
                        className="flex cursor-pointer items-center gap-2.5 rounded-xl p-1 text-left transition-colors hover:bg-white/10"
                      >
                        <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-[#007AFF] text-white shadow-sm">
                          <Wifi className="h-3.5 w-3.5" />
                        </span>
                        <div className="min-w-0">
                          <div className="font-semibold leading-tight text-white">Wi-Fi</div>
                          <div className="truncate text-[10px] text-white/55">Settings</div>
                        </div>
                      </button>

                      <button
                        type="button"
                        onClick={() => void handleOpenSettings("ms-settings:bluetooth")}
                        className="flex cursor-pointer items-center gap-2.5 rounded-xl p-1 text-left transition-colors hover:bg-white/10"
                      >
                        <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-[#007AFF] text-white shadow-sm">
                          <Bluetooth className="h-3.5 w-3.5" />
                        </span>
                        <div className="min-w-0">
                          <div className="font-semibold leading-tight text-white">Bluetooth</div>
                          <div className="truncate text-[10px] text-white/55">Devices</div>
                        </div>
                      </button>

                      <button
                        type="button"
                        onClick={handleToggleFocus}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          void handleOpenSettings("ms-settings:quiethours");
                        }}
                        className="flex cursor-pointer items-center gap-2.5 rounded-xl p-1 text-left transition-colors hover:bg-white/10"
                      >
                        <span
                          className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition-colors ${
                            focusMode
                              ? "bg-[#007AFF] text-white shadow-sm"
                              : "bg-white/15 text-white/75"
                          }`}
                        >
                          <Moon className="h-3.5 w-3.5" />
                        </span>
                        <div className="min-w-0">
                          <div className="font-semibold leading-tight text-white">Focus</div>
                          <div className="truncate text-[10px] text-white/55">
                            {focusMode ? "Do Not Disturb" : "Off"}
                          </div>
                        </div>
                      </button>
                    </div>
                  )}

                  {isVisible("appearance") && (
                    <div className="flex flex-col justify-between gap-2.5">
                      <button
                        type="button"
                        onClick={() => void handleToggleDarkMode()}
                        className={`flex flex-1 cursor-pointer items-center gap-2.5 rounded-2xl border p-2.5 text-left backdrop-blur-2xl transition-colors ${
                          state.dark_mode
                            ? "border-[#007AFF]/40 bg-[#007AFF]/20 hover:bg-[#007AFF]/30"
                            : "border-white/15 bg-neutral-900/80 hover:bg-white/15"
                        }`}
                      >
                        <span
                          className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-full ${
                            state.dark_mode
                              ? "bg-[#007AFF] text-white"
                              : "bg-white text-neutral-900"
                          }`}
                        >
                          {state.dark_mode ? (
                            <Moon className="h-4 w-4" />
                          ) : (
                            <Sun className="h-4 w-4" />
                          )}
                        </span>
                        <div className="min-w-0">
                          <div className="font-semibold text-white">
                            {state.dark_mode ? "Dark Mode" : "Light Mode"}
                          </div>
                          <div className="text-[10px] text-white/60">
                            {state.dark_mode ? "On" : "Off"}
                          </div>
                        </div>
                      </button>

                      <button
                        type="button"
                        onClick={() => {
                          setNightLightHint((prev) => !prev);
                          void handleOpenSettings("ms-settings:nightlight");
                        }}
                        className={`flex flex-1 cursor-pointer items-center gap-2.5 rounded-2xl border p-2.5 text-left backdrop-blur-2xl transition-colors ${
                          nightLightHint
                            ? "border-[#007AFF]/40 bg-[#007AFF]/20 hover:bg-[#007AFF]/30"
                            : "border-white/15 bg-neutral-900/80 hover:bg-white/15"
                        }`}
                      >
                        <span
                          className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-full ${
                            nightLightHint
                              ? "bg-[#007AFF] text-white"
                              : "bg-white/15 text-white/85"
                          }`}
                        >
                          <Sun className="h-4 w-4" />
                        </span>
                        <div className="min-w-0">
                          <div className="font-semibold text-white">Night Light</div>
                          <div className="text-[10px] text-white/60">Display Color</div>
                        </div>
                      </button>
                    </div>
                  )}
                </div>
              )}

              {/* Display Brightness Slider */}
              {isVisible("display") && (
                <div className="rounded-2xl border border-white/15 bg-neutral-900/80 p-3 backdrop-blur-2xl">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="font-semibold text-white">Display</span>
                    <span className="text-[11px] text-white/65 tabular-nums">
                      {state.brightness_supported && state.brightness_percent !== null
                        ? `${state.brightness_percent}%`
                        : "Unsupported"}
                    </span>
                  </div>
                  <div className="flex items-center gap-2.5">
                    <Sun className="h-4 w-4 shrink-0 text-white/85" />
                    <input
                      type="range"
                      min={0}
                      max={100}
                      disabled={!state.brightness_supported}
                      value={state.brightness_percent ?? 50}
                      onChange={(e) => handleBrightnessChange(Number(e.target.value))}
                      aria-label="Display Brightness"
                      className="h-1.5 w-full cursor-pointer accent-white disabled:cursor-not-allowed disabled:opacity-40"
                    />
                  </div>
                </div>
              )}

              {/* Sound Volume Slider */}
              {isVisible("sound") && (
                <div className="rounded-2xl border border-white/15 bg-neutral-900/80 p-3 backdrop-blur-2xl">
                  <div className="mb-2 flex items-center justify-between">
                    <span className="font-semibold text-white">Sound</span>
                    <span className="text-[11px] text-white/65 tabular-nums">
                      {state.is_muted ? "Muted" : `${state.volume_percent}%`}
                    </span>
                  </div>
                  <div className="flex items-center gap-2.5">
                    <button
                      type="button"
                      onClick={() => void handleToggleMute()}
                      aria-label={state.is_muted ? "Unmute Audio" : "Mute Audio"}
                      className="cursor-pointer rounded-md p-0.5 text-white/85 hover:bg-white/15 hover:text-white"
                    >
                      {state.is_muted || state.volume_percent === 0 ? (
                        <VolumeX className="h-4 w-4 text-white/60" />
                      ) : (
                        <Volume2 className="h-4 w-4 text-white/90" />
                      )}
                    </button>
                    <input
                      type="range"
                      min={0}
                      max={100}
                      value={state.is_muted ? 0 : state.volume_percent}
                      onChange={(e) => handleVolumeChange(Number(e.target.value))}
                      aria-label="Master Volume"
                      className="h-1.5 w-full cursor-pointer accent-white"
                    />
                  </div>
                </div>
              )}

              {/* Bottom Action Tiles: Quick Note & Windows Settings */}
              {(isVisible("quicknote") || isVisible("settings")) && (
                <div className="grid grid-cols-2 gap-2.5">
                  {isVisible("quicknote") && (
                    <button
                      type="button"
                      onClick={() => void handleQuickNote()}
                      className="flex cursor-pointer items-center gap-2.5 rounded-2xl border border-white/15 bg-neutral-900/80 p-3 text-left backdrop-blur-2xl transition-colors hover:bg-white/15"
                    >
                      <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-[#007AFF] text-white">
                        <FileEdit className="h-3.5 w-3.5" />
                      </span>
                      <div className="min-w-0">
                        <div className="font-semibold text-white">Quick Note</div>
                        <div className="text-[10px] text-white/55">Notepad</div>
                      </div>
                    </button>
                  )}

                  {isVisible("settings") && (
                    <button
                      type="button"
                      onClick={() => void handleOpenSettings("ms-settings:")}
                      className="flex cursor-pointer items-center gap-2.5 rounded-2xl border border-white/15 bg-neutral-900/80 p-3 text-left backdrop-blur-2xl transition-colors hover:bg-white/15"
                    >
                      <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-white/15 text-white/90">
                        <Settings className="h-3.5 w-3.5" />
                      </span>
                      <div className="min-w-0">
                        <div className="font-semibold text-white">Settings</div>
                        <div className="text-[10px] text-white/55">Windows</div>
                      </div>
                    </button>
                  )}
                </div>
              )}
            </>
          )}
        </div>

        {/* Footer: Edit Controls Toggle */}
        <div className="mt-2.5 flex items-center justify-center border-t border-white/10 pt-2">
          <button
            type="button"
            onClick={() => setIsEditing((prev) => !prev)}
            className="flex cursor-pointer items-center gap-1.5 rounded-full bg-white/10 px-3.5 py-1 text-[11px] font-medium text-white/85 transition-colors hover:bg-white/20 hover:text-white"
          >
            {isEditing ? (
              <>
                <Check className="h-3 w-3 text-emerald-400" />
                <span>Done</span>
              </>
            ) : (
              <>
                <Pencil className="h-3 w-3" />
                <span>Edit Controls</span>
              </>
            )}
          </button>
        </div>
      </div>
    </div>
  );
}

export default ControlCenter;
