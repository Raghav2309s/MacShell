import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { AnimatePresence, motion } from "framer-motion";
import {
  Calendar as CalendarIcon,
  Camera,
  Check,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  Copy,
  Disc3,
  Eye,
  FileText,
  FolderOpen,
  Headphones,
  Pause,
  Play,
  Plus,
  RotateCcw,
  SkipBack,
  SkipForward,
  Sparkles,
  StickyNote,
  Timer as TimerIcon,
  Trash2,
  UploadCloud,
  Video,
  VideoOff,
  Volume2,
  X,
} from "lucide-react";

type NotchTab = "media" | "camera" | "calendar" | "notes" | "timer" | "tray";

interface MediaInfo {
  title: string;
  artist: string;
  is_playing: boolean;
  has_session: boolean;
  album_art_data_url: string | null;
  position_secs: number;
  duration_secs: number;
  source_app: string;
}

interface AudioOutputDevice {
  id: string;
  name: string;
  is_default: boolean;
}

interface TodoItem {
  id: string;
  text: string;
  done: boolean;
}

interface TrayFileItem {
  path: string;
  name: string;
  ext: string;
}

export interface DynamicIslandProps {
  expanded: boolean;
  onExpandedChange: (next: boolean) => void;
  notice: string | null;
  noticeIcon: "sparkle" | "camera";
  onClearNotice: () => void;
  activeAppName: string;
  onWillExpand?: () => void;
}

const NOTES_STORAGE_KEY = "macshell.notch.notes";
const TODOS_STORAGE_KEY = "macshell.notch.todos";
const TRAY_STORAGE_KEY = "macshell.notch.tray";

function formatDuration(secs: number): string {
  const safe = Math.max(0, Math.floor(secs));
  const hrs = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const rem = safe % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return hrs > 0 ? `${hrs}:${pad(mins)}:${pad(rem)}` : `${pad(mins)}:${pad(rem)}`;
}

function loadJsonStorage<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function saveJsonStorage(key: string, value: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Ignore quota errors
  }
}

function chimeTimerFinished() {
  try {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const now = ctx.currentTime;
    [880, 1174.66].forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(freq, now + idx * 0.14);
      gain.gain.setValueAtTime(0.08, now + idx * 0.14);
      gain.gain.exponentialRampToValueAtTime(0.001, now + idx * 0.14 + 0.35);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + idx * 0.14);
      osc.stop(now + idx * 0.14 + 0.36);
    });
  } catch {
    // Ignore audio context errors
  }
}

export function DynamicIsland({
  expanded,
  onExpandedChange,
  notice,
  noticeIcon,
  onClearNotice,
  activeAppName,
  onWillExpand,
}: DynamicIslandProps) {
  const [activeTab, setActiveTab] = useState<NotchTab>("media");
  const [pinnedOpen, setPinnedOpen] = useState(false);

  // Media state
  const [media, setMedia] = useState<MediaInfo>({
    title: "Nothing Playing",
    artist: "Play audio in any app",
    is_playing: false,
    has_session: false,
    album_art_data_url: null,
    position_secs: 0,
    duration_secs: 0,
    source_app: "",
  });
  const [audioOutputs, setAudioOutputs] = useState<AudioOutputDevice[]>([]);
  const [showOutputList, setShowOutputList] = useState(false);
  const [scrubValue, setScrubValue] = useState<number | null>(null);

  // Camera state
  const [cameraOn, setCameraOn] = useState(false);
  const [cameraError, setCameraError] = useState<string | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const streamRef = useRef<MediaStream | null>(null);

  // Calendar state
  const [selectedDayOffset, setSelectedDayOffset] = useState(0);

  // Notes & To-Do state
  const [noteText, setNoteText] = useState<string>(() => {
    try {
      return localStorage.getItem(NOTES_STORAGE_KEY) ?? "";
    } catch {
      return "";
    }
  });
  const [todos, setTodos] = useState<TodoItem[]>(() =>
    loadJsonStorage<TodoItem[]>(TODOS_STORAGE_KEY, [
      { id: "todo-1", text: "Review desktop layout", done: false },
      { id: "todo-2", text: "Pin daily workflow apps", done: true },
    ]),
  );
  const [todoDraft, setTodoDraft] = useState("");

  // Timer state
  const [timerHours, setTimerHours] = useState(0);
  const [timerMins, setTimerMins] = useState(5);
  const [timerSecs, setTimerSecs] = useState(0);
  const [remainingSecs, setRemainingSecs] = useState(0);
  const [timerRunning, setTimerRunning] = useState(false);

  // File Shelf ("Tray") state
  const [trayFiles, setTrayFiles] = useState<TrayFileItem[]>(() =>
    loadJsonStorage<TrayFileItem[]>(TRAY_STORAGE_KEY, []),
  );
  const [isDragHover, setIsDragHover] = useState(false);
  const [copiedPath, setCopiedPath] = useState<string | null>(null);

  const hoverOpenTimerRef = useRef<number | null>(null);
  const hoverCloseTimerRef = useRef<number | null>(null);

  const clearHoverTimers = useCallback(() => {
    if (hoverOpenTimerRef.current !== null) {
      window.clearTimeout(hoverOpenTimerRef.current);
      hoverOpenTimerRef.current = null;
    }
    if (hoverCloseTimerRef.current !== null) {
      window.clearTimeout(hoverCloseTimerRef.current);
      hoverCloseTimerRef.current = null;
    }
  }, []);

  // Poll media metadata & position
  const fetchMedia = useCallback(async () => {
    try {
      const info = await invoke<MediaInfo>("get_media_info");
      setMedia(info);
    } catch {
      // Ignore transient poll errors
    }
  }, []);

  const fetchOutputs = useCallback(async () => {
    try {
      const list = await invoke<AudioOutputDevice[]>("get_audio_outputs");
      setAudioOutputs(list);
    } catch {
      // Ignore
    }
  }, []);

  useEffect(() => {
    void fetchMedia();
    const interval = window.setInterval(() => {
      void fetchMedia();
    }, expanded && activeTab === "media" ? 1000 : 2200);
    return () => window.clearInterval(interval);
  }, [expanded, activeTab, fetchMedia]);

  useEffect(() => {
    if (expanded && activeTab === "media") {
      void fetchOutputs();
    }
  }, [expanded, activeTab, fetchOutputs]);

  // Smooth local position progress while playing
  useEffect(() => {
    if (!media.is_playing || media.duration_secs <= 0) return;
    const id = window.setInterval(() => {
      setMedia((prev) =>
        prev.is_playing && prev.duration_secs > 0
          ? {
              ...prev,
              position_secs: Math.min(prev.duration_secs, prev.position_secs + 1),
            }
          : prev,
      );
    }, 1000);
    return () => window.clearInterval(id);
  }, [media.is_playing, media.duration_secs]);

  // Timer countdown tick
  useEffect(() => {
    if (!timerRunning) return;
    const id = window.setInterval(() => {
      setRemainingSecs((prev) => {
        if (prev <= 1) {
          setTimerRunning(false);
          chimeTimerFinished();
          void invoke("push_notification", {
            app: "Dynamic Island",
            title: "Timer Completed",
            body: "Your countdown timer has finished.",
            kind: "timer",
          }).catch(() => {});
          return 0;
        }
        return prev - 1;
      });
    }, 1000);
    return () => window.clearInterval(id);
  }, [timerRunning]);

  // Sync To-Do items with Notification Center Reminders
  useEffect(() => {
    const syncTodos = () => {
      setTodos(loadJsonStorage<TodoItem[]>(TODOS_STORAGE_KEY, []));
    };
    const onStorage = (e: StorageEvent) => {
      if (e.key === TODOS_STORAGE_KEY) syncTodos();
    };
    window.addEventListener("storage", onStorage);
    window.addEventListener("macshell-todos-updated", syncTodos);
    return () => {
      window.removeEventListener("storage", onStorage);
      window.removeEventListener("macshell-todos-updated", syncTodos);
    };
  }, []);

  // Camera stream lifecycle
  const stopCameraStream = useCallback(() => {
    if (streamRef.current) {
      streamRef.current.getTracks().forEach((track) => track.stop());
      streamRef.current = null;
    }
    if (videoRef.current) {
      videoRef.current.srcObject = null;
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    if (!expanded || activeTab !== "camera" || !cameraOn) {
      stopCameraStream();
      return;
    }

    setCameraError(null);
    void navigator.mediaDevices
      ?.getUserMedia({ video: { width: 320, height: 320, facingMode: "user" }, audio: false })
      .then((stream) => {
        if (cancelled) {
          stream.getTracks().forEach((t) => t.stop());
          return;
        }
        streamRef.current = stream;
        if (videoRef.current) {
          videoRef.current.srcObject = stream;
        }
      })
      .catch(() => {
        if (!cancelled) {
          setCameraError("Camera unavailable or blocked");
          setCameraOn(false);
        }
      });

    return () => {
      cancelled = true;
      stopCameraStream();
    };
  }, [expanded, activeTab, cameraOn, stopCameraStream]);

  // Explorer Drag & Drop -> Notch File Shelf ("Tray")
  useEffect(() => {
    const webview = getCurrentWebviewWindow();
    const unlistenPromise = webview.onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type === "enter" || payload.type === "over") {
        setIsDragHover(true);
        onWillExpand?.();
        setActiveTab("tray");
        setPinnedOpen(true);
        onExpandedChange(true);
      } else if (payload.type === "leave") {
        setIsDragHover(false);
      } else if (payload.type === "drop") {
        setIsDragHover(false);
        const paths = payload.paths ?? [];
        if (paths.length > 0) {
          setTrayFiles((prev) => {
            const existing = new Set(prev.map((f) => f.path.toLowerCase()));
            const added: TrayFileItem[] = [];
            for (const p of paths) {
              if (!existing.has(p.toLowerCase())) {
                const name = p.split(/[\\/]/).pop() || p;
                const dotIdx = name.lastIndexOf(".");
                const ext = dotIdx > 0 ? name.slice(dotIdx + 1).toLowerCase() : "";
                added.push({ path: p, name, ext });
              }
            }
            const next = [...added, ...prev].slice(0, 16);
            saveJsonStorage(TRAY_STORAGE_KEY, next);
            return next;
          });
          setActiveTab("tray");
          setPinnedOpen(true);
          onExpandedChange(true);
        }
      }
    });

    return () => {
      void unlistenPromise.then((u) => u());
    };
  }, [onExpandedChange, onWillExpand]);

  useEffect(() => {
    if (!expanded) {
      setPinnedOpen(false);
      setShowOutputList(false);
    }
  }, [expanded]);

  useEffect(() => () => clearHoverTimers(), [clearHoverTimers]);

  const handleMouseEnter = () => {
    clearHoverTimers();
    if (!expanded) {
      hoverOpenTimerRef.current = window.setTimeout(() => {
        onWillExpand?.();
        onExpandedChange(true);
      }, 150);
    }
  };

  const handleMouseLeave = () => {
    clearHoverTimers();
    if (expanded && !pinnedOpen && !cameraOn && activeTab !== "notes") {
      hoverCloseTimerRef.current = window.setTimeout(() => {
        onExpandedChange(false);
      }, 420);
    }
  };

  const handleMediaAction = (action: "prev" | "play_pause" | "next") => {
    void invoke("media_control", { action }).then(() => {
      window.setTimeout(() => void fetchMedia(), 180);
    });
  };

  const handleSeek = (secs: number) => {
    setScrubValue(null);
    setMedia((prev) => ({ ...prev, position_secs: secs }));
    void invoke("seek_media", { positionSecs: secs }).catch(() => {});
  };

  const handleStartCustomTimer = (overrideTotalSecs?: number) => {
    const total =
      overrideTotalSecs ?? timerHours * 3600 + timerMins * 60 + timerSecs;
    if (total <= 0) return;
    setRemainingSecs(total);
    setTimerRunning(true);
  };

  const weekDays = useMemo(() => {
    const base = new Date();
    base.setHours(0, 0, 0, 0);
    return Array.from({ length: 7 }, (_, idx) => {
      const offset = idx - 2;
      const d = new Date(base);
      d.setDate(base.getDate() + offset);
      return {
        offset,
        shortDay: d.toLocaleDateString("en-US", { weekday: "short" }),
        dateNum: d.getDate(),
        fullLabel: d.toLocaleDateString("en-US", {
          weekday: "long",
          month: "short",
          day: "numeric",
        }),
        isToday: offset === 0,
      };
    });
  }, []);

  const handleNoteChange = (nextText: string) => {
    setNoteText(nextText);
    try {
      localStorage.setItem(NOTES_STORAGE_KEY, nextText);
    } catch {
      // Ignore
    }
  };

  const persistTodos = (next: TodoItem[]) => {
    setTodos(next);
    saveJsonStorage(TODOS_STORAGE_KEY, next);
  };

  const addTodo = () => {
    const trimmed = todoDraft.trim();
    if (!trimmed) return;
    persistTodos([{ id: `todo-${Date.now()}`, text: trimmed, done: false }, ...todos]);
    setTodoDraft("");
  };

  const toggleTodo = (id: string) => {
    persistTodos(todos.map((t) => (t.id === id ? { ...t, done: !t.done } : t)));
  };

  const removeTrayFile = (path: string) => {
    const next = trayFiles.filter((f) => f.path !== path);
    setTrayFiles(next);
    saveJsonStorage(TRAY_STORAGE_KEY, next);
  };

  const copyTrayPath = async (path: string) => {
    try {
      await navigator.clipboard.writeText(path);
      setCopiedPath(path);
      window.setTimeout(() => setCopiedPath(null), 1500);
    } catch {
      // Ignore
    }
  };

  const tabs: Array<{ id: NotchTab; label: string; icon: typeof Disc3 }> = [
    { id: "media", label: "Media", icon: Disc3 },
    { id: "camera", label: "Camera", icon: Video },
    { id: "calendar", label: "Calendar", icon: CalendarIcon },
    { id: "notes", label: "Notes", icon: StickyNote },
    { id: "timer", label: "Timer", icon: TimerIcon },
    { id: "tray", label: "Tray", icon: FolderOpen },
  ];

  const displayedPos = scrubValue ?? media.position_secs;
  const defaultOutput = audioOutputs.find((o) => o.is_default)?.name ?? "System Default";
  const selectedDayInfo =
    weekDays.find((d) => d.offset === selectedDayOffset) ?? weekDays[2];
  const pendingTodos = todos.filter((t) => !t.done);

  return (
    <div
      onMouseDown={(e) => e.stopPropagation()}
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      className="pointer-events-none absolute left-1/2 top-[3px] z-30 -translate-x-1/2"
    >
      <motion.div
        layout
        onClick={() => {
          onWillExpand?.();
          if (!expanded) {
            setPinnedOpen(true);
            onExpandedChange(true);
          }
        }}
        transition={{ type: "spring", stiffness: 420, damping: 28 }}
        className={`pointer-events-auto overflow-hidden border text-white shadow-[0_12px_36px_rgba(0,0,0,0.6)] ${
          isDragHover
            ? "border-[#007AFF] bg-black/95 ring-2 ring-[#007AFF]/60"
            : "border-white/15 bg-black"
        } ${
          expanded
            ? "flex h-[155px] w-[420px] flex-col rounded-[22px] px-3.5 py-2.5"
            : "flex h-[27px] min-w-[172px] max-w-[280px] cursor-pointer items-center justify-center gap-2 rounded-full px-3"
        }`}
      >
        {!expanded ? (
          <div className="flex w-full items-center justify-center gap-2 truncate text-[11px] font-medium">
            {timerRunning || remainingSecs > 0 ? (
              <>
                <span className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-amber-400" />
                <span className="font-semibold text-amber-300 tabular-nums">
                  {formatDuration(remainingSecs)}
                </span>
                <span className="truncate text-white/65">• {activeAppName}</span>
              </>
            ) : media.is_playing ? (
              <>
                <span className="flex items-end gap-0.5">
                  <span className="h-2.5 w-0.5 animate-pulse rounded-full bg-emerald-400" />
                  <span className="h-1.5 w-0.5 animate-pulse rounded-full bg-emerald-300" />
                  <span className="h-3 w-0.5 animate-pulse rounded-full bg-emerald-400" />
                </span>
                <span className="truncate text-white/95">{media.title}</span>
              </>
            ) : (
              <>
                <span className="h-2 w-2 shrink-0 rounded-full bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.9)]" />
                <span className="truncate text-white/90">
                  {notice ?? activeAppName}
                </span>
              </>
            )}
          </div>
        ) : (
          <div
            onClick={(e) => e.stopPropagation()}
            className="flex h-full w-full flex-col justify-between"
          >
            {/* Tab Bar + Close */}
            <div className="flex items-center justify-between gap-1.5">
              <div className="flex items-center gap-0.5 rounded-full bg-white/8 p-0.5">
                {tabs.map((tab) => {
                  const Icon = tab.icon;
                  const active = activeTab === tab.id;
                  return (
                    <button
                      key={tab.id}
                      type="button"
                      onClick={() => {
                        setPinnedOpen(true);
                        setActiveTab(tab.id);
                      }}
                      className={`flex cursor-pointer items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium transition-colors ${
                        active
                          ? "bg-[#007AFF] text-white"
                          : "text-white/65 hover:bg-white/10 hover:text-white"
                      }`}
                    >
                      <Icon className="h-2.5 w-2.5" />
                      <span>{tab.label}</span>
                      {tab.id === "tray" && trayFiles.length > 0 && (
                        <span className="rounded-full bg-white/20 px-1 text-[9px]">
                          {trayFiles.length}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>

              <button
                type="button"
                aria-label="Collapse Notch"
                onClick={() => {
                  setPinnedOpen(false);
                  onClearNotice();
                  onExpandedChange(false);
                }}
                className="flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/70 hover:bg-white/20 hover:text-white"
              >
                <X className="h-3 w-3" />
              </button>
            </div>

            {/* Active Tab Workspace */}
            <AnimatePresence mode="wait">
              {activeTab === "media" && (
                <motion.div
                  key="media"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.14 }}
                  className="relative flex flex-1 flex-col justify-between pt-2"
                >
                  {notice && (
                    <div className="mb-1 flex items-center gap-1.5 truncate rounded-full bg-white/10 px-2.5 py-0.5 text-[10px] text-sky-300">
                      {noticeIcon === "camera" ? (
                        <Camera className="h-3 w-3 shrink-0" />
                      ) : (
                        <Sparkles className="h-3 w-3 shrink-0" />
                      )}
                      <span className="truncate">{notice}</span>
                    </div>
                  )}

                  <div className="flex items-center gap-3">
                    <div className="flex h-12 w-12 shrink-0 items-center justify-center overflow-hidden rounded-xl border border-white/15 bg-gradient-to-br from-rose-500/35 to-indigo-600/35">
                      {media.album_art_data_url ? (
                        <img
                          src={media.album_art_data_url}
                          alt={media.title}
                          className="h-full w-full object-cover"
                        />
                      ) : (
                        <Disc3 className={`h-6 w-6 text-white/80 ${media.is_playing ? "animate-spin" : ""}`} />
                      )}
                    </div>

                    <div className="min-w-0 flex-1">
                      <div className="truncate text-xs font-semibold text-white">
                        {media.title}
                      </div>
                      <div className="truncate text-[10px] text-white/60">
                        {media.artist}
                      </div>
                      {/* Interactive Scrubber */}
                      <div className="mt-1.5 flex items-center gap-2 text-[9px] text-white/55 tabular-nums">
                        <span>{formatDuration(displayedPos)}</span>
                        <input
                          type="range"
                          min={0}
                          max={Math.max(1, Math.round(media.duration_secs))}
                          value={Math.min(
                            Math.max(1, Math.round(media.duration_secs)),
                            Math.round(displayedPos),
                          )}
                          disabled={!media.has_session || media.duration_secs <= 0}
                          onChange={(e) => setScrubValue(Number(e.target.value))}
                          onMouseUp={(e) =>
                            handleSeek(Number((e.target as HTMLInputElement).value))
                          }
                          onTouchEnd={(e) =>
                            handleSeek(Number((e.target as HTMLInputElement).value))
                          }
                          className="h-1 flex-1 cursor-pointer accent-[#007AFF] disabled:opacity-40"
                        />
                        <span>{formatDuration(media.duration_secs)}</span>
                      </div>
                    </div>
                  </div>

                  {/* Playback Controls + Audio Output Switcher */}
                  <div className="flex items-center justify-between pt-1">
                    <div className="relative">
                      <button
                        type="button"
                        onClick={() => setShowOutputList((prev) => !prev)}
                        className="flex max-w-[185px] cursor-pointer items-center gap-1 rounded-full border border-white/10 bg-white/8 px-2 py-0.5 text-[10px] text-white/80 hover:bg-white/15"
                      >
                        <Headphones className="h-2.5 w-2.5 shrink-0 text-sky-300" />
                        <span className="truncate">{defaultOutput}</span>
                      </button>
                      {showOutputList && (
                        <div className="absolute bottom-7 left-0 z-40 w-[230px] rounded-xl border border-white/15 bg-neutral-900/95 p-1.5 shadow-2xl">
                          <div className="px-1.5 pb-1 text-[9px] font-semibold uppercase tracking-wider text-white/45">
                            Audio Outputs
                          </div>
                          <div className="max-h-20 space-y-0.5 overflow-y-auto">
                            {audioOutputs.map((out) => (
                              <button
                                key={out.id}
                                type="button"
                                onClick={() => {
                                  setShowOutputList(false);
                                  void invoke("open_settings_page", { uri: "ms-settings:sound" });
                                }}
                                className={`flex w-full cursor-pointer items-center justify-between rounded-lg px-2 py-1 text-left text-[10px] hover:bg-white/10 ${
                                  out.is_default ? "text-sky-300 font-semibold" : "text-white/80"
                                }`}
                              >
                                <span className="truncate">{out.name}</span>
                                {out.is_default && <Check className="h-2.5 w-2.5 shrink-0" />}
                              </button>
                            ))}
                          </div>
                          <button
                            type="button"
                            onClick={() => {
                              setShowOutputList(false);
                              void invoke("open_settings_page", { uri: "ms-settings:sound" });
                            }}
                            className="mt-1 flex w-full cursor-pointer items-center justify-center gap-1 rounded-lg bg-[#007AFF]/20 py-1 text-[10px] text-sky-300 hover:bg-[#007AFF]/35"
                          >
                            <Volume2 className="h-2.5 w-2.5" />
                            <span>Switch Output in Sound Settings</span>
                          </button>
                        </div>
                      )}
                    </div>

                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        aria-label="Previous Track"
                        onClick={() => handleMediaAction("prev")}
                        className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/8 hover:bg-white/15"
                      >
                        <SkipBack className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        aria-label={media.is_playing ? "Pause" : "Play"}
                        onClick={() => handleMediaAction("play_pause")}
                        className="flex h-7 w-8 cursor-pointer items-center justify-center rounded-full bg-white text-black hover:bg-white/90"
                      >
                        {media.is_playing ? (
                          <Pause className="h-3.5 w-3.5" />
                        ) : (
                          <Play className="h-3.5 w-3.5 translate-x-[0.5px]" />
                        )}
                      </button>
                      <button
                        type="button"
                        aria-label="Next Track"
                        onClick={() => handleMediaAction("next")}
                        className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/8 hover:bg-white/15"
                      >
                        <SkipForward className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                </motion.div>
              )}

              {activeTab === "camera" && (
                <motion.div
                  key="camera"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.14 }}
                  className="flex flex-1 items-center justify-between gap-4 px-2 pt-2"
                >
                  <div className="flex h-[96px] w-[96px] shrink-0 items-center justify-center overflow-hidden rounded-full border-2 border-white/20 bg-white/5 shadow-inner">
                    {cameraOn ? (
                      <video
                        ref={videoRef}
                        autoPlay
                        muted
                        playsInline
                        className="h-full w-full scale-x-[-1] object-cover"
                      />
                    ) : (
                      <VideoOff className="h-7 w-7 text-white/40" />
                    )}
                  </div>
                  <div className="flex flex-1 flex-col items-start gap-2">
                    <div>
                      <div className="text-xs font-semibold">Camera Mirror</div>
                      <div className="text-[10px] text-white/60">
                        {cameraError ??
                          (cameraOn
                            ? "Live mirrored webcam feed active"
                            : "Quick framing check before joining a call")}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => setCameraOn((prev) => !prev)}
                      className={`flex cursor-pointer items-center gap-1.5 rounded-full px-3.5 py-1.5 text-[11px] font-semibold transition-colors ${
                        cameraOn
                          ? "bg-rose-500 text-white hover:bg-rose-600"
                          : "bg-[#007AFF] text-white hover:bg-[#0A84FF]"
                      }`}
                    >
                      {cameraOn ? <VideoOff className="h-3 w-3" /> : <Video className="h-3 w-3" />}
                      <span>{cameraOn ? "Turn Camera Off" : "Start Mirror"}</span>
                    </button>
                  </div>
                </motion.div>
              )}

              {activeTab === "calendar" && (
                <motion.div
                  key="calendar"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.14 }}
                  className="flex flex-1 flex-col justify-between pt-2"
                >
                  <div className="grid grid-cols-7 gap-1.5">
                    {weekDays.map((day) => {
                      const isSelected = day.offset === selectedDayOffset;
                      return (
                        <button
                          key={day.offset}
                          type="button"
                          onClick={() => setSelectedDayOffset(day.offset)}
                          className={`flex cursor-pointer flex-col items-center rounded-xl py-1.5 transition-colors ${
                            isSelected
                              ? "bg-[#007AFF] text-white"
                              : day.isToday
                                ? "border border-[#007AFF]/50 bg-white/10 text-white"
                                : "bg-white/6 text-white/75 hover:bg-white/12"
                          }`}
                        >
                          <span className="text-[9px] uppercase opacity-75">{day.shortDay}</span>
                          <span className="text-xs font-bold tabular-nums">{day.dateNum}</span>
                        </button>
                      );
                    })}
                  </div>

                  <div className="flex items-center justify-between rounded-xl border border-white/10 bg-white/6 px-3 py-2 text-[11px]">
                    <div className="min-w-0">
                      <div className="truncate font-semibold">{selectedDayInfo.fullLabel}</div>
                      <div className="truncate text-[10px] text-white/60">
                        {pendingTodos.length > 0
                          ? `Next: ${pendingTodos[0].text}`
                          : "Clear schedule • No open reminders"}
                      </div>
                    </div>
                    {timerRunning && (
                      <span className="shrink-0 rounded-full bg-amber-500/20 px-2 py-0.5 text-[10px] font-semibold text-amber-300 tabular-nums">
                        {formatDuration(remainingSecs)}
                      </span>
                    )}
                  </div>
                </motion.div>
              )}

              {activeTab === "notes" && (
                <motion.div
                  key="notes"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.14 }}
                  className="grid flex-1 grid-cols-2 gap-2.5 overflow-hidden pt-2"
                >
                  <textarea
                    value={noteText}
                    onChange={(e) => handleNoteChange(e.target.value)}
                    placeholder="Quick scratchpad note..."
                    className="h-full w-full resize-none rounded-xl border border-white/12 bg-white/6 p-2 text-[11px] leading-snug text-white placeholder:text-white/40 focus:border-[#007AFF] focus:outline-none"
                  />
                  <div className="flex h-full flex-col overflow-hidden rounded-xl border border-white/12 bg-white/6 p-1.5">
                    <div className="mb-1 flex items-center gap-1">
                      <input
                        type="text"
                        value={todoDraft}
                        onChange={(e) => setTodoDraft(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") addTodo();
                        }}
                        placeholder="Add to-do..."
                        className="min-w-0 flex-1 rounded-md bg-white/10 px-2 py-0.5 text-[10px] text-white placeholder:text-white/40 focus:outline-none"
                      />
                      <button
                        type="button"
                        aria-label="Add task"
                        onClick={addTodo}
                        className="flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded-md bg-[#007AFF] text-white hover:bg-[#0A84FF]"
                      >
                        <Plus className="h-3 w-3" />
                      </button>
                    </div>
                    <div className="flex-1 space-y-0.5 overflow-y-auto pr-0.5">
                      {todos.slice(0, 5).map((t) => (
                        <button
                          key={t.id}
                          type="button"
                          onClick={() => toggleTodo(t.id)}
                          className="flex w-full cursor-pointer items-center gap-1.5 rounded px-1 py-0.5 text-left text-[10px] hover:bg-white/10"
                        >
                          <CheckSquare
                            className={`h-3 w-3 shrink-0 ${
                              t.done ? "text-[#007AFF]" : "text-white/40"
                            }`}
                          />
                          <span className={`truncate ${t.done ? "line-through opacity-45" : ""}`}>
                            {t.text}
                          </span>
                        </button>
                      ))}
                    </div>
                  </div>
                </motion.div>
              )}

              {activeTab === "timer" && (
                <motion.div
                  key="timer"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.14 }}
                  className="flex flex-1 items-center justify-between gap-3 pt-2"
                >
                  {timerRunning || remainingSecs > 0 ? (
                    <div className="flex flex-1 flex-col items-center justify-center">
                      <div className="text-3xl font-bold tracking-tight text-amber-300 tabular-nums">
                        {formatDuration(remainingSecs)}
                      </div>
                      <div className="mt-1.5 flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() => setTimerRunning((prev) => !prev)}
                          className="flex cursor-pointer items-center gap-1 rounded-full bg-[#007AFF] px-3 py-1 text-[11px] font-semibold hover:bg-[#0A84FF]"
                        >
                          {timerRunning ? <Pause className="h-3 w-3" /> : <Play className="h-3 w-3" />}
                          <span>{timerRunning ? "Pause" : "Resume"}</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            setTimerRunning(false);
                            setRemainingSecs(0);
                          }}
                          className="flex cursor-pointer items-center gap-1 rounded-full bg-white/12 px-2.5 py-1 text-[11px] hover:bg-white/20"
                        >
                          <RotateCcw className="h-3 w-3" />
                          <span>Reset</span>
                        </button>
                      </div>
                    </div>
                  ) : (
                    <>
                      {/* H / M / S Wheels */}
                      <div className="flex items-center gap-1.5">
                        {[
                          { label: "H", val: timerHours, max: 23, set: setTimerHours },
                          { label: "M", val: timerMins, max: 59, set: setTimerMins },
                          { label: "S", val: timerSecs, max: 59, set: setTimerSecs },
                        ].map((wheel) => (
                          <div
                            key={wheel.label}
                            onWheel={(e) => {
                              e.preventDefault();
                              const delta = e.deltaY < 0 ? 1 : -1;
                              wheel.set((prev) => (prev + delta + (wheel.max + 1)) % (wheel.max + 1));
                            }}
                            className="flex flex-col items-center rounded-xl border border-white/12 bg-white/6 px-2.5 py-1"
                          >
                            <button
                              type="button"
                              onClick={() => wheel.set((p) => (p + 1) % (wheel.max + 1))}
                              className="cursor-pointer text-white/55 hover:text-white"
                            >
                              <ChevronUp className="h-3 w-3" />
                            </button>
                            <span className="text-sm font-bold tabular-nums">
                              {String(wheel.val).padStart(2, "0")}
                              <span className="ml-0.5 text-[9px] text-white/45">{wheel.label}</span>
                            </span>
                            <button
                              type="button"
                              onClick={() =>
                                wheel.set((p) => (p - 1 + (wheel.max + 1)) % (wheel.max + 1))
                              }
                              className="cursor-pointer text-white/55 hover:text-white"
                            >
                              <ChevronDown className="h-3 w-3" />
                            </button>
                          </div>
                        ))}
                      </div>

                      <div className="flex flex-col items-end gap-1.5">
                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() => handleStartCustomTimer(60)}
                            className="cursor-pointer rounded-full bg-white/12 px-2.5 py-1 text-[10px] font-semibold hover:bg-white/20"
                          >
                            1m Preset
                          </button>
                          <button
                            type="button"
                            onClick={() => handleStartCustomTimer(300)}
                            className="cursor-pointer rounded-full bg-white/12 px-2.5 py-1 text-[10px] font-semibold hover:bg-white/20"
                          >
                            5m Preset
                          </button>
                        </div>
                        <button
                          type="button"
                          onClick={() => handleStartCustomTimer()}
                          className="flex cursor-pointer items-center gap-1.5 rounded-full bg-amber-500 px-4 py-1.5 text-[11px] font-semibold text-black hover:bg-amber-400"
                        >
                          <Play className="h-3 w-3" />
                          <span>Start Timer</span>
                        </button>
                      </div>
                    </>
                  )}
                </motion.div>
              )}

              {activeTab === "tray" && (
                <motion.div
                  key="tray"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.14 }}
                  className="flex flex-1 flex-col justify-between overflow-hidden pt-2"
                >
                  {trayFiles.length === 0 ? (
                    <div
                      className={`flex flex-1 flex-col items-center justify-center rounded-xl border border-dashed px-3 text-center transition-colors ${
                        isDragHover
                          ? "border-[#007AFF] bg-[#007AFF]/15"
                          : "border-white/20 bg-white/5"
                      }`}
                    >
                      <UploadCloud className="mb-1 h-5 w-5 text-[#007AFF]" />
                      <div className="text-[11px] font-medium">
                        Drop files from Windows Explorer onto the Notch
                      </div>
                      <div className="text-[9px] text-white/50">
                        Quick Look, open, or copy paths anytime
                      </div>
                    </div>
                  ) : (
                    <div className="flex flex-1 flex-col gap-1 overflow-y-auto pr-0.5">
                      {trayFiles.map((file) => (
                        <div
                          key={file.path}
                          className="flex items-center justify-between gap-2 rounded-xl border border-white/10 bg-white/8 px-2.5 py-1 text-[11px]"
                        >
                          <div className="flex min-w-0 items-center gap-2">
                            <FileText className="h-3.5 w-3.5 shrink-0 text-sky-300" />
                            <span className="truncate font-medium">{file.name}</span>
                          </div>
                          <div className="flex shrink-0 items-center gap-1">
                            <button
                              type="button"
                              title="Quick Look Preview"
                              onClick={() =>
                                void invoke("open_quicklook", { path: file.path })
                              }
                              className="cursor-pointer rounded p-1 text-white/75 hover:bg-white/15 hover:text-white"
                            >
                              <Eye className="h-3 w-3" />
                            </button>
                            <button
                              type="button"
                              title="Open File"
                              onClick={() => void invoke("launch_app", { path: file.path })}
                              className="cursor-pointer rounded p-1 text-white/75 hover:bg-white/15 hover:text-white"
                            >
                              <FolderOpen className="h-3 w-3" />
                            </button>
                            <button
                              type="button"
                              title="Copy Path"
                              onClick={() => void copyTrayPath(file.path)}
                              className="cursor-pointer rounded p-1 text-white/75 hover:bg-white/15 hover:text-white"
                            >
                              {copiedPath === file.path ? (
                                <Check className="h-3 w-3 text-emerald-400" />
                              ) : (
                                <Copy className="h-3 w-3" />
                              )}
                            </button>
                            <button
                              type="button"
                              title="Remove from Tray"
                              onClick={() => removeTrayFile(file.path)}
                              className="cursor-pointer rounded p-1 text-white/60 hover:bg-rose-500/25 hover:text-rose-300"
                            >
                              <Trash2 className="h-3 w-3" />
                            </button>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        )}
      </motion.div>
    </div>
  );
}

export default DynamicIsland;
