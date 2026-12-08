import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "framer-motion";
import {
  Calendar as CalendarIcon,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Clock,
  Disc3,
  GripHorizontal,
  Pause,
  Play,
  RotateCcw,
  SkipBack,
  SkipForward,
  Timer,
} from "lucide-react";
import {
  DEFAULT_PREFERENCES,
  type MacShellPreferences,
  type WidgetEnabledMap,
} from "../types/preferences";

interface MediaInfo {
  title: string;
  artist: string;
  is_playing: boolean;
  has_session: boolean;
}

type WidgetId = keyof WidgetEnabledMap;

const WEEKDAYS = ["S", "M", "T", "W", "T", "F", "S"];
const PRESET_MINUTES = [1, 5, 10, 25];

function formatCountdown(totalSeconds: number): string {
  const mins = Math.floor(totalSeconds / 60);
  const secs = totalSeconds % 60;
  return `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

interface DraggableWidgetCardProps {
  id: WidgetId;
  editMode: boolean;
  offset: { x: number; y: number };
  onDragEnd: (id: WidgetId, next: { x: number; y: number }) => void;
  onCardRef: (id: string, el: HTMLElement | null) => void;
  onBoundsChange: () => void;
  children: ReactNode;
}

function DraggableWidgetCard({
  id,
  editMode,
  offset,
  onDragEnd,
  onCardRef,
  onBoundsChange,
  children,
}: DraggableWidgetCardProps) {
  const [liveOffset, setLiveOffset] = useState(offset);
  const dragStartRef = useRef<{
    pointerX: number;
    pointerY: number;
    baseX: number;
    baseY: number;
  } | null>(null);

  useEffect(() => {
    setLiveOffset(offset);
  }, [offset]);

  const handlePointerDown = (e: ReactPointerEvent<HTMLElement>) => {
    if (!editMode) return;
    if ((e.target as HTMLElement).closest("button")) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragStartRef.current = {
      pointerX: e.clientX,
      pointerY: e.clientY,
      baseX: liveOffset.x,
      baseY: liveOffset.y,
    };
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLElement>) => {
    const start = dragStartRef.current;
    if (!start) return;
    const dx = e.clientX - start.pointerX;
    const dy = e.clientY - start.pointerY;
    const nextX = Math.max(-12, Math.min(82, start.baseX + dx));
    const nextY = Math.max(-24, Math.min(480, start.baseY + dy));
    setLiveOffset({ x: nextX, y: nextY });
    onBoundsChange();
  };

  const handlePointerUp = (e: ReactPointerEvent<HTMLElement>) => {
    if (!dragStartRef.current) return;
    dragStartRef.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
    onDragEnd(id, liveOffset);
    onBoundsChange();
  };

  return (
    <section
      ref={(el) => onCardRef(id, el)}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      style={{
        transform: `translate3d(${liveOffset.x}px, ${liveOffset.y}px, 0)`,
      }}
      className={`relative w-[312px] rounded-2xl border bg-neutral-900/65 p-3 shadow-xl backdrop-blur-2xl transition-shadow ${
        editMode
          ? "cursor-grab border-[#007AFF]/70 ring-1 ring-[#007AFF]/40 active:cursor-grabbing"
          : "border-white/15"
      }`}
    >
      {editMode && (
        <div className="mb-1.5 flex items-center justify-center text-[#007AFF]">
          <GripHorizontal className="h-3.5 w-3.5" />
        </div>
      )}
      {children}
    </section>
  );
}

export function Widgets() {
  const [prefs, setPrefs] = useState<MacShellPreferences>(DEFAULT_PREFERENCES);
  const [now, setNow] = useState<Date>(() => new Date());
  const [calendarExpanded, setCalendarExpanded] = useState(false);
  const [viewMonthOffset, setViewMonthOffset] = useState(0);
  const [clockMode, setClockMode] = useState<"both" | "analog" | "digital">("both");

  // Countdown timer state
  const [durationSeconds, setDurationSeconds] = useState(5 * 60);
  const [remainingSeconds, setRemainingSeconds] = useState(5 * 60);
  const [timerRunning, setTimerRunning] = useState(false);
  const [timerFinished, setTimerFinished] = useState(false);

  // Media state
  const [media, setMedia] = useState<MediaInfo>({
    title: "Nothing Playing",
    artist: "Play audio in any app",
    is_playing: false,
    has_session: false,
  });

  const timerIntervalRef = useRef<number | null>(null);
  const cardRefs = useRef<Record<string, HTMLElement | null>>({});

  const reportInteractiveRects = useCallback(() => {
    const rects: Array<[number, number, number, number]> = [];
    for (const el of Object.values(cardRefs.current)) {
      if (!el) continue;
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        rects.push([r.left, r.top, r.right, r.bottom]);
      }
    }
    void invoke("report_widget_interactive_rects", { rects }).catch(() => {});
  }, []);

  const setCardRef = useCallback((id: string, el: HTMLElement | null) => {
    cardRefs.current[id] = el;
  }, []);

  useEffect(() => {
    let cancelled = false;
    void invoke<MacShellPreferences>("get_preferences")
      .then((loaded) => {
        if (!cancelled) setPrefs(loaded);
      })
      .catch(() => {});

    const unlistenPrefs = listen<MacShellPreferences>(
      "preferences-updated",
      (event) => {
        if (!cancelled) setPrefs(event.payload);
      },
    );

    return () => {
      cancelled = true;
      void unlistenPrefs.then((u) => u());
    };
  }, []);

  useEffect(() => {
    reportInteractiveRects();
    const timer = window.setTimeout(reportInteractiveRects, 220);
    return () => window.clearTimeout(timer);
  }, [reportInteractiveRects, prefs, calendarExpanded, clockMode]);

  useEffect(() => {
    const id = window.setInterval(() => {
      setNow(new Date());
    }, 1000);
    return () => window.clearInterval(id);
  }, []);

  const refreshMedia = useCallback(async () => {
    try {
      const info = await invoke<MediaInfo>("get_media_info");
      setMedia(info);
    } catch (error) {
      console.error("Failed to fetch media info:", error);
    }
  }, []);

  useEffect(() => {
    void refreshMedia();
    const id = window.setInterval(() => {
      void refreshMedia();
    }, 2000);
    return () => window.clearInterval(id);
  }, [refreshMedia]);

  useEffect(() => {
    if (!timerRunning) {
      if (timerIntervalRef.current !== null) {
        window.clearInterval(timerIntervalRef.current);
        timerIntervalRef.current = null;
      }
      return;
    }

    timerIntervalRef.current = window.setInterval(() => {
      setRemainingSeconds((prev) => {
        if (prev <= 1) {
          setTimerRunning(false);
          setTimerFinished(true);
          return 0;
        }
        return prev - 1;
      });
    }, 1000);

    return () => {
      if (timerIntervalRef.current !== null) {
        window.clearInterval(timerIntervalRef.current);
        timerIntervalRef.current = null;
      }
    };
  }, [timerRunning]);

  const updateWidgetPreferences = useCallback(
    (next: MacShellPreferences) => {
      setPrefs(next);
      void invoke("update_preferences", { prefs: next }).catch((err) =>
        console.error("Failed to update widget layout:", err),
      );
    },
    [],
  );

  const handleWidgetDragEnd = useCallback(
    (id: WidgetId, pos: { x: number; y: number }) => {
      const next: MacShellPreferences = {
        ...prefs,
        widgetPositions: {
          ...prefs.widgetPositions,
          [id]: pos,
        },
      };
      updateWidgetPreferences(next);
    },
    [prefs, updateWidgetPreferences],
  );

  const selectPreset = (mins: number) => {
    const secs = mins * 60;
    setTimerRunning(false);
    setTimerFinished(false);
    setDurationSeconds(secs);
    setRemainingSeconds(secs);
  };

  const handleMediaAction = async (action: "prev" | "play_pause" | "next") => {
    try {
      await invoke("media_control", { action });
      if (action === "play_pause") {
        setMedia((prev) => ({ ...prev, is_playing: !prev.is_playing }));
      }
      window.setTimeout(() => {
        void refreshMedia();
      }, 250);
    } catch (error) {
      console.error(`Media action ${action} failed:`, error);
    }
  };

  const calendarData = useMemo(() => {
    const viewDate = new Date(now.getFullYear(), now.getMonth() + viewMonthOffset, 1);
    const year = viewDate.getFullYear();
    const month = viewDate.getMonth();
    const firstWeekday = new Date(year, month, 1).getDay();
    const daysInMonth = new Date(year, month + 1, 0).getDate();

    const cells: Array<number | null> = [];
    for (let i = 0; i < firstWeekday; i++) {
      cells.push(null);
    }
    for (let d = 1; d <= daysInMonth; d++) {
      cells.push(d);
    }

    const isCurrentMonth =
      year === now.getFullYear() && month === now.getMonth();

    return {
      monthLabel: viewDate.toLocaleDateString("en-US", {
        month: "long",
        year: "numeric",
      }),
      cells,
      isCurrentMonth,
    };
  }, [now, viewMonthOffset]);

  const seconds = now.getSeconds();
  const minutes = now.getMinutes();
  const hours = now.getHours() % 12;
  const secondAngle = seconds * 6;
  const minuteAngle = minutes * 6 + seconds * 0.1;
  const hourAngle = hours * 30 + minutes * 0.5;

  const digitalTime = now.toLocaleTimeString("en-US", {
    hour: "numeric",
    minute: "2-digit",
    second: "2-digit",
    hour12: true,
  });

  const timerProgress =
    durationSeconds > 0 ? (remainingSeconds / durationSeconds) * 100 : 0;

  return (
    <div className="flex h-full w-full flex-col gap-2.5 overflow-visible p-1 text-white select-none">
      {/* Edit Widgets Header Banner */}
      {prefs.widgetsEditMode && (
        <div
          ref={(el) => setCardRef("edit-banner", el)}
          className="flex w-[312px] items-center justify-between rounded-2xl border border-[#007AFF]/60 bg-neutral-900/90 px-3 py-2 text-xs shadow-xl backdrop-blur-2xl"
        >
          <span className="font-semibold text-white">Drag Widgets to Arrange</span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() =>
                updateWidgetPreferences({
                  ...prefs,
                  widgetPositions: {},
                })
              }
              className="cursor-pointer rounded-full bg-white/10 px-2.5 py-0.5 text-[11px] font-medium text-white/80 hover:bg-white/20 hover:text-white"
            >
              Reset
            </button>
            <button
              type="button"
              onClick={() =>
                updateWidgetPreferences({
                  ...prefs,
                  widgetsEditMode: false,
                })
              }
              className="flex cursor-pointer items-center gap-1 rounded-full bg-[#007AFF] px-2.5 py-0.5 text-[11px] font-semibold text-white hover:bg-blue-500"
            >
              <Check className="h-3 w-3" />
              <span>Done</span>
            </button>
          </div>
        </div>
      )}

      {/* 1. Date + Expandable Monthly Calendar Widget */}
      {prefs.widgetsEnabled.calendar && (
        <DraggableWidgetCard
          id="calendar"
          editMode={prefs.widgetsEditMode}
          offset={prefs.widgetPositions.calendar ?? { x: 0, y: 0 }}
          onDragEnd={handleWidgetDragEnd}
          onCardRef={setCardRef}
          onBoundsChange={reportInteractiveRects}
        >
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-3">
              <div className="flex h-11 w-11 flex-col items-center justify-center rounded-xl bg-[#007AFF] text-white shadow-sm">
                <span className="text-[9px] font-bold uppercase tracking-wider leading-none opacity-90">
                  {now.toLocaleDateString("en-US", { weekday: "short" })}
                </span>
                <span className="text-lg font-bold leading-tight tabular-nums">
                  {now.getDate()}
                </span>
              </div>
              <div>
                <div className="text-xs font-semibold text-white">
                  {now.toLocaleDateString("en-US", { month: "long", year: "numeric" })}
                </div>
                <div className="text-[11px] text-white/60">
                  {now.toLocaleDateString("en-US", { weekday: "long" })}
                </div>
              </div>
            </div>

            <button
              type="button"
              aria-label={calendarExpanded ? "Collapse Calendar" : "Expand Calendar"}
              onClick={() => setCalendarExpanded((prev) => !prev)}
              className="flex cursor-pointer items-center gap-1 rounded-full bg-white/10 px-2.5 py-1 text-[11px] font-medium text-white/85 transition-colors hover:bg-white/20 hover:text-white"
            >
              <CalendarIcon className="h-3 w-3" />
              {calendarExpanded ? (
                <ChevronUp className="h-3.5 w-3.5" />
              ) : (
                <ChevronDown className="h-3.5 w-3.5" />
              )}
            </button>
          </div>

          <AnimatePresence initial={false}>
            {calendarExpanded && (
              <motion.div
                initial={{ opacity: 0, height: 0 }}
                animate={{ opacity: 1, height: "auto" }}
                exit={{ opacity: 0, height: 0 }}
                transition={{ duration: 0.18 }}
                onAnimationComplete={reportInteractiveRects}
                className="overflow-hidden"
              >
                <div className="mt-3 border-t border-white/10 pt-2.5">
                  <div className="mb-2 flex items-center justify-between px-1">
                    <span className="text-[11px] font-semibold text-white/90">
                      {calendarData.monthLabel}
                    </span>
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        aria-label="Previous month"
                        onClick={() => setViewMonthOffset((o) => o - 1)}
                        className="cursor-pointer rounded-md p-1 text-white/70 hover:bg-white/10 hover:text-white"
                      >
                        <ChevronLeft className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        aria-label="Next month"
                        onClick={() => setViewMonthOffset((o) => o + 1)}
                        className="cursor-pointer rounded-md p-1 text-white/70 hover:bg-white/10 hover:text-white"
                      >
                        <ChevronRight className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>

                  <div className="grid grid-cols-7 gap-1 text-center text-[10px]">
                    {WEEKDAYS.map((day, idx) => (
                      <span key={`${day}-${idx}`} className="font-semibold text-white/45">
                        {day}
                      </span>
                    ))}
                    {calendarData.cells.map((day, idx) => {
                      const isToday =
                        calendarData.isCurrentMonth && day === now.getDate();
                      return (
                        <span
                          key={idx}
                          className={`flex h-6 items-center justify-center rounded-full text-[11px] tabular-nums ${
                            day === null
                              ? ""
                              : isToday
                                ? "bg-[#007AFF] font-bold text-white shadow-sm"
                                : "text-white/80 hover:bg-white/10"
                          }`}
                        >
                          {day ?? ""}
                        </span>
                      );
                    })}
                  </div>
                </div>
              </motion.div>
            )}
          </AnimatePresence>
        </DraggableWidgetCard>
      )}

      {/* 2. Analog / Digital Clock Widget */}
      {prefs.widgetsEnabled.clock && (
        <DraggableWidgetCard
          id="clock"
          editMode={prefs.widgetsEditMode}
          offset={prefs.widgetPositions.clock ?? { x: 0, y: 0 }}
          onDragEnd={handleWidgetDragEnd}
          onCardRef={setCardRef}
          onBoundsChange={reportInteractiveRects}
        >
          <div className="mb-2 flex items-center justify-between">
            <div className="flex items-center gap-1.5 text-[11px] font-semibold text-white/75">
              <Clock className="h-3.5 w-3.5 text-[#007AFF]" />
              <span>Clock</span>
            </div>
            <button
              type="button"
              onClick={() =>
                setClockMode((m) =>
                  m === "both" ? "analog" : m === "analog" ? "digital" : "both",
                )
              }
              className="cursor-pointer rounded-full bg-white/10 px-2 py-0.5 text-[10px] font-medium text-white/75 hover:bg-white/20 hover:text-white"
            >
              {clockMode === "both"
                ? "Analog + Digital"
                : clockMode === "analog"
                  ? "Analog"
                  : "Digital"}
            </button>
          </div>

          <div className="flex items-center justify-between gap-3">
            {clockMode !== "digital" && (
              <svg
                viewBox="0 0 100 100"
                className="h-16 w-16 shrink-0 rounded-full border border-white/20 bg-black/50 shadow-inner"
              >
                {[0, 30, 60, 90, 120, 150, 180, 210, 240, 270, 300, 330].map((deg) => (
                  <line
                    key={deg}
                    x1="50"
                    y1="7"
                    x2="50"
                    y2={deg % 90 === 0 ? "13" : "10"}
                    stroke="rgba(255,255,255,0.55)"
                    strokeWidth={deg % 90 === 0 ? "2" : "1"}
                    transform={`rotate(${deg} 50 50)`}
                  />
                ))}
                <line
                  x1="50"
                  y1="50"
                  x2="50"
                  y2="27"
                  stroke="#ffffff"
                  strokeWidth="3"
                  strokeLinecap="round"
                  transform={`rotate(${hourAngle} 50 50)`}
                />
                <line
                  x1="50"
                  y1="50"
                  x2="50"
                  y2="17"
                  stroke="rgba(255,255,255,0.9)"
                  strokeWidth="2"
                  strokeLinecap="round"
                  transform={`rotate(${minuteAngle} 50 50)`}
                />
                <line
                  x1="50"
                  y1="56"
                  x2="50"
                  y2="13"
                  stroke="#007AFF"
                  strokeWidth="1.2"
                  strokeLinecap="round"
                  transform={`rotate(${secondAngle} 50 50)`}
                />
                <circle cx="50" cy="50" r="2.5" fill="#ffffff" />
              </svg>
            )}

            {clockMode !== "analog" && (
              <div className="flex flex-1 flex-col items-end justify-center">
                <div className="text-xl font-bold tracking-tight text-white tabular-nums">
                  {digitalTime}
                </div>
                <div className="text-[11px] text-white/55">
                  {Intl.DateTimeFormat().resolvedOptions().timeZone}
                </div>
              </div>
            )}
          </div>
        </DraggableWidgetCard>
      )}

      {/* 3. Countdown Timer Widget */}
      {prefs.widgetsEnabled.timer && (
        <DraggableWidgetCard
          id="timer"
          editMode={prefs.widgetsEditMode}
          offset={prefs.widgetPositions.timer ?? { x: 0, y: 0 }}
          onDragEnd={handleWidgetDragEnd}
          onCardRef={setCardRef}
          onBoundsChange={reportInteractiveRects}
        >
          <div className="mb-2 flex items-center justify-between">
            <div className="flex items-center gap-1.5 text-[11px] font-semibold text-white/75">
              <Timer className="h-3.5 w-3.5 text-[#007AFF]" />
              <span>Timer</span>
            </div>
            <div className="flex items-center gap-1">
              {PRESET_MINUTES.map((mins) => (
                <button
                  key={mins}
                  type="button"
                  onClick={() => selectPreset(mins)}
                  className={`cursor-pointer rounded-full px-2 py-0.5 text-[10px] font-medium transition-colors ${
                    durationSeconds === mins * 60
                      ? "bg-[#007AFF] text-white"
                      : "bg-white/10 text-white/75 hover:bg-white/20"
                  }`}
                >
                  {mins}m
                </button>
              ))}
            </div>
          </div>

          <div className="flex items-center justify-between">
            <div>
              <div
                className={`text-2xl font-bold tracking-tight tabular-nums ${
                  timerFinished ? "text-[#007AFF] animate-pulse" : "text-white"
                }`}
              >
                {formatCountdown(remainingSeconds)}
              </div>
              <div className="text-[10px] text-white/55">
                {timerFinished ? "Time's up!" : timerRunning ? "Counting down" : "Ready"}
              </div>
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                aria-label={timerRunning ? "Pause timer" : "Start timer"}
                onClick={() => {
                  if (remainingSeconds === 0) {
                    setRemainingSeconds(durationSeconds);
                  }
                  setTimerFinished(false);
                  setTimerRunning((prev) => !prev);
                }}
                className="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full bg-[#007AFF] text-white shadow-sm transition-transform active:scale-95 hover:bg-blue-500"
              >
                {timerRunning ? (
                  <Pause className="h-3.5 w-3.5" />
                ) : (
                  <Play className="h-3.5 w-3.5 translate-x-0.5" />
                )}
              </button>
              <button
                type="button"
                aria-label="Reset timer"
                onClick={() => {
                  setTimerRunning(false);
                  setTimerFinished(false);
                  setRemainingSeconds(durationSeconds);
                }}
                className="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/80 hover:bg-white/20 hover:text-white"
              >
                <RotateCcw className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <div className="mt-2.5 h-1.5 w-full overflow-hidden rounded-full bg-white/10">
            <div
              className="h-full rounded-full bg-[#007AFF] transition-all duration-300"
              style={{ width: `${Math.min(100, Math.max(0, timerProgress))}%` }}
            />
          </div>
        </DraggableWidgetCard>
      )}

      {/* 4. Now Playing Media Controls Widget */}
      {prefs.widgetsEnabled.media && (
        <DraggableWidgetCard
          id="media"
          editMode={prefs.widgetsEditMode}
          offset={prefs.widgetPositions.media ?? { x: 0, y: 0 }}
          onDragEnd={handleWidgetDragEnd}
          onCardRef={setCardRef}
          onBoundsChange={reportInteractiveRects}
        >
          <div className="mb-2 flex items-center justify-between">
            <div className="flex items-center gap-1.5 text-[11px] font-semibold text-white/75">
              <Disc3
                className={`h-3.5 w-3.5 text-[#007AFF] ${
                  media.is_playing ? "animate-spin" : ""
                }`}
              />
              <span>Now Playing</span>
            </div>
            <span className="text-[10px] text-white/50">
              {media.is_playing ? "Playing" : media.has_session ? "Paused" : "Media Keys"}
            </span>
          </div>

          <div className="flex items-center justify-between gap-2.5">
            <div className="min-w-0 flex-1">
              <div className="truncate text-xs font-semibold text-white">
                {media.title}
              </div>
              <div className="truncate text-[11px] text-white/60">{media.artist}</div>
            </div>

            <div className="flex shrink-0 items-center gap-1">
              <button
                type="button"
                aria-label="Previous track"
                onClick={() => void handleMediaAction("prev")}
                className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/85 hover:bg-white/20 hover:text-white"
              >
                <SkipBack className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                aria-label={media.is_playing ? "Pause media" : "Play media"}
                onClick={() => void handleMediaAction("play_pause")}
                className="flex h-8 w-8 cursor-pointer items-center justify-center rounded-full bg-[#007AFF] text-white shadow-sm hover:bg-blue-500"
              >
                {media.is_playing ? (
                  <Pause className="h-3.5 w-3.5" />
                ) : (
                  <Play className="h-3.5 w-3.5 translate-x-0.5" />
                )}
              </button>
              <button
                type="button"
                aria-label="Next track"
                onClick={() => void handleMediaAction("next")}
                className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-white/10 text-white/85 hover:bg-white/20 hover:text-white"
              >
                <SkipForward className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        </DraggableWidgetCard>
      )}
    </div>
  );
}

export default Widgets;
