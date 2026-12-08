import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { motion } from "framer-motion";
import {
  Bell,
  Bluetooth,
  Calendar as CalendarIcon,
  Check,
  CheckCircle2,
  Circle,
  Cloud,
  CloudRain,
  CloudSun,
  Laptop,
  Plus,
  Snowflake,
  Sparkles,
  Sun,
  Trash2,
  X,
} from "lucide-react";

interface NotificationItem {
  id: string;
  app: string;
  title: string;
  body: string;
  timestamp_ms: number;
  kind: string;
}

interface BluetoothBatteryDevice {
  name: string;
  percent: number;
  kind: string;
}

interface TodoItem {
  id: string;
  text: string;
  done: boolean;
}

interface SystemMetricsLite {
  battery_percent: number | null;
  is_charging: boolean;
}

interface WeatherSummary {
  city: string;
  tempC: number;
  condition: string;
  code: number;
  high: number;
  low: number;
}

const TODOS_STORAGE_KEY = "macshell.notch.todos";
const WEATHER_STORAGE_KEY = "macshell.drawer.weather";

function loadTodos(): TodoItem[] {
  try {
    const raw = localStorage.getItem(TODOS_STORAGE_KEY);
    if (!raw) {
      return [
        { id: "todo-1", text: "Review desktop layout", done: false },
        { id: "todo-2", text: "Pin daily workflow apps", done: true },
      ];
    }
    const parsed = JSON.parse(raw) as TodoItem[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveTodos(todos: TodoItem[]) {
  try {
    localStorage.setItem(TODOS_STORAGE_KEY, JSON.stringify(todos));
    window.dispatchEvent(new CustomEvent("macshell-todos-updated", { detail: todos }));
  } catch {
    // Ignore storage errors
  }
}

function weatherDescription(code: number): string {
  if (code === 0) return "Clear";
  if (code <= 3) return "Partly Cloudy";
  if (code <= 48) return "Foggy";
  if (code <= 67 || (code >= 80 && code <= 82)) return "Rain";
  if (code <= 77) return "Snow";
  return "Storm";
}

function renderWeatherIcon(code: number) {
  if (code === 0) return <Sun className="h-6 w-6 text-amber-300" />;
  if (code <= 3) return <CloudSun className="h-6 w-6 text-sky-300" />;
  if (code <= 67 || (code >= 80 && code <= 82)) return <CloudRain className="h-6 w-6 text-sky-400" />;
  if (code <= 77) return <Snowflake className="h-6 w-6 text-cyan-200" />;
  return <Cloud className="h-6 w-6 text-slate-300" />;
}

function formatNotifTime(timestampMs: number): string {
  if (!timestampMs) return "Now";
  try {
    return new Date(timestampMs).toLocaleTimeString([], {
      hour: "numeric",
      minute: "2-digit",
    });
  } catch {
    return "Now";
  }
}

export function NotificationDrawer() {
  const [darkMode, setDarkMode] = useState(true);
  const [notifications, setNotifications] = useState<NotificationItem[]>([]);
  const [battery, setBattery] = useState<SystemMetricsLite>({
    battery_percent: null,
    is_charging: false,
  });
  const [btDevices, setBtDevices] = useState<BluetoothBatteryDevice[]>([]);
  const [todos, setTodos] = useState<TodoItem[]>(() => loadTodos());
  const [newTodoText, setNewTodoText] = useState("");
  const [weather, setWeather] = useState<WeatherSummary>(() => {
    try {
      const saved = localStorage.getItem(WEATHER_STORAGE_KEY);
      if (saved) return JSON.parse(saved) as WeatherSummary;
    } catch {
      // Fallback
    }
    return { city: "Local", tempC: 22, condition: "Clear", code: 1, high: 26, low: 17 };
  });

  const refreshAll = useCallback(async () => {
    const [notifsRes, metricsRes, ccRes, btRes] = await Promise.allSettled([
      invoke<NotificationItem[]>("get_notifications"),
      invoke<SystemMetricsLite>("get_system_metrics"),
      invoke<{ dark_mode: boolean }>("get_control_center_state"),
      invoke<BluetoothBatteryDevice[]>("get_bluetooth_battery_devices"),
    ]);

    if (notifsRes.status === "fulfilled") setNotifications(notifsRes.value);
    if (metricsRes.status === "fulfilled") setBattery(metricsRes.value);
    if (ccRes.status === "fulfilled") setDarkMode(ccRes.value.dark_mode);
    if (btRes.status === "fulfilled") setBtDevices(btRes.value);
    setTodos(loadTodos());
  }, []);

  useEffect(() => {
    void refreshAll();
    const unlistenOpen = listen("notification-drawer-opened", () => {
      void refreshAll();
    });
    const unlistenNotifs = listen("notifications-updated", () => {
      void invoke<NotificationItem[]>("get_notifications").then(setNotifications).catch(() => {});
    });
    const unlistenTheme = listen<boolean>("theme-changed", (e) => setDarkMode(e.payload));

    const onStorage = (e: StorageEvent) => {
      if (e.key === TODOS_STORAGE_KEY) {
        setTodos(loadTodos());
      }
    };
    window.addEventListener("storage", onStorage);

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void invoke("hide_notification_drawer");
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      void unlistenOpen.then((u) => u());
      void unlistenNotifs.then((u) => u());
      void unlistenTheme.then((u) => u());
      window.removeEventListener("storage", onStorage);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [refreshAll]);

  useEffect(() => {
    let cancelled = false;
    void fetch(
      "https://api.open-meteo.com/v1/forecast?latitude=28.61&longitude=77.21&current=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&timezone=auto",
    )
      .then((res) => (res.ok ? res.json() : null))
      .then((data) => {
        if (!data || cancelled || !data.current) return;
        const code = Number(data.current.weather_code ?? 0);
        const next: WeatherSummary = {
          city: String(data.timezone || "Today").split("/").pop()?.replace(/_/g, " ") || "Today",
          tempC: Math.round(Number(data.current.temperature_2m ?? 22)),
          condition: weatherDescription(code),
          code,
          high: Math.round(Number(data.daily?.temperature_2m_max?.[0] ?? 26)),
          low: Math.round(Number(data.daily?.temperature_2m_min?.[0] ?? 17)),
        };
        setWeather(next);
        try {
          localStorage.setItem(WEATHER_STORAGE_KEY, JSON.stringify(next));
        } catch {
          // Ignore storage error
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  const handleClearOne = async (id: string) => {
    try {
      const updated = await invoke<NotificationItem[]>("clear_notification", { id });
      setNotifications(updated);
    } catch {
      // Ignore
    }
  };

  const handleClearAll = async () => {
    try {
      const updated = await invoke<NotificationItem[]>("clear_all_notifications");
      setNotifications(updated);
    } catch {
      // Ignore
    }
  };

  const toggleTodo = (id: string) => {
    const next = todos.map((t) => (t.id === id ? { ...t, done: !t.done } : t));
    setTodos(next);
    saveTodos(next);
  };

  const handleAddTodo = () => {
    const trimmed = newTodoText.trim();
    if (!trimmed) return;
    const next = [{ id: `todo-${Date.now()}`, text: trimmed, done: false }, ...todos];
    setTodos(next);
    saveTodos(next);
    setNewTodoText("");
  };

  const today = new Date();
  const weekdayLong = today.toLocaleDateString("en-US", { weekday: "long" });
  const monthDay = today.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const pendingCount = todos.filter((t) => !t.done).length;

  return (
    <div className="h-full w-full p-1.5 select-none">
      <motion.div
        initial={{ opacity: 0, x: 28 }}
        animate={{ opacity: 1, x: 0 }}
        transition={{ type: "spring", stiffness: 380, damping: 32 }}
        className={`liquid-glass flex h-full w-full flex-col overflow-hidden rounded-[22px] p-3.5 ${
          darkMode ? "liquid-glass-dark text-white" : "liquid-glass-light text-neutral-900"
        }`}
      >
        {/* Notifications Header */}
        <div className="mb-2 flex items-center justify-between">
          <div className="flex items-center gap-1.5 text-xs font-semibold">
            <Bell className="h-3.5 w-3.5 text-[#007AFF]" />
            <span>Notification Center</span>
            {notifications.length > 0 && (
              <span className="rounded-full bg-[#007AFF] px-1.5 py-0.5 text-[10px] font-bold text-white">
                {notifications.length}
              </span>
            )}
          </div>
          <div className="flex items-center gap-1.5">
            {notifications.length > 0 && (
              <button
                type="button"
                onClick={() => void handleClearAll()}
                className="flex cursor-pointer items-center gap-1 rounded-full bg-white/10 px-2 py-0.5 text-[10px] font-medium hover:bg-white/20"
              >
                <Trash2 className="h-2.5 w-2.5" />
                <span>Clear</span>
              </button>
            )}
            <button
              type="button"
              aria-label="Close Notification Center"
              onClick={() => void invoke("hide_notification_drawer")}
              className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full bg-white/10 hover:bg-white/20"
            >
              <X className="h-3 w-3" />
            </button>
          </div>
        </div>

        {/* Stacked Alerts */}
        <div className="max-h-[190px] space-y-1.5 overflow-y-auto pr-0.5">
          {notifications.length === 0 ? (
            <div className="rounded-2xl border border-white/10 bg-white/5 px-3 py-4 text-center text-[11px] opacity-60">
              No recent notifications
            </div>
          ) : (
            notifications.slice(0, 6).map((item) => (
              <div
                key={item.id}
                className="group relative rounded-2xl border border-white/10 bg-white/8 px-3 py-2 backdrop-blur-md transition-colors hover:bg-white/12"
              >
                <div className="flex items-center justify-between gap-2 text-[10px] opacity-65">
                  <span className="flex items-center gap-1 font-semibold">
                    <Sparkles className="h-2.5 w-2.5 text-[#007AFF]" />
                    {item.app}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <span>{formatNotifTime(item.timestamp_ms)}</span>
                    <button
                      type="button"
                      aria-label={`Clear ${item.title}`}
                      onClick={() => void handleClearOne(item.id)}
                      className="cursor-pointer rounded-full p-0.5 opacity-60 hover:bg-white/15 hover:opacity-100"
                    >
                      <X className="h-2.5 w-2.5" />
                    </button>
                  </div>
                </div>
                <div className="mt-0.5 truncate text-xs font-semibold">{item.title}</div>
                {item.body && (
                  <div className="mt-0.5 line-clamp-2 text-[11px] leading-snug opacity-75">
                    {item.body}
                  </div>
                )}
              </div>
            ))
          )}
        </div>

        {/* Today Widgets Section */}
        <div className="mt-3 mb-2 flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider opacity-60">
          <span>Today Widgets</span>
          <span>{monthDay}</span>
        </div>

        <div className="grid min-h-0 flex-1 grid-cols-2 auto-rows-min gap-2.5 overflow-y-auto pr-0.5">
          {/* Weather Widget (2x1 Medium) */}
          <div className="col-span-2 flex items-center justify-between rounded-2xl border border-white/12 bg-gradient-to-br from-sky-500/25 via-blue-600/20 to-indigo-700/25 p-3">
            <div>
              <div className="text-[11px] font-semibold opacity-80">{weather.city}</div>
              <div className="text-2xl font-bold leading-tight tabular-nums">
                {weather.tempC}°C
              </div>
              <div className="text-[10px] opacity-75">
                {weather.condition} • H:{weather.high}° L:{weather.low}°
              </div>
            </div>
            <div className="flex h-11 w-11 items-center justify-center rounded-2xl bg-white/10">
              {renderWeatherIcon(weather.code)}
            </div>
          </div>

          {/* Calendar Widget (1x1 Small) */}
          <div className="col-span-1 flex flex-col justify-between rounded-2xl border border-white/12 bg-white/8 p-3">
            <div className="flex items-center justify-between">
              <span className="text-[10px] font-bold uppercase text-rose-400">
                {today.toLocaleDateString("en-US", { month: "short" })}
              </span>
              <CalendarIcon className="h-3.5 w-3.5 opacity-60" />
            </div>
            <div className="my-1 text-3xl font-bold leading-none tabular-nums">
              {today.getDate()}
            </div>
            <div className="truncate text-[10px] opacity-70">{weekdayLong}</div>
          </div>

          {/* Battery + Bluetooth Devices Widget (1x1 Small) */}
          <div className="col-span-1 flex flex-col justify-between rounded-2xl border border-white/12 bg-white/8 p-3">
            <div className="flex items-center justify-between text-[10px] font-semibold opacity-70">
              <span>Batteries</span>
              <Bluetooth className="h-3 w-3 text-[#007AFF]" />
            </div>
            <div className="mt-1.5 space-y-1.5">
              <div className="flex items-center justify-between text-[11px]">
                <span className="flex items-center gap-1 truncate opacity-85">
                  <Laptop className="h-3 w-3 shrink-0" />
                  PC
                </span>
                <span className="font-semibold text-emerald-400 tabular-nums">
                  {battery.battery_percent !== null ? `${battery.battery_percent}%` : "AC"}
                </span>
              </div>
              {btDevices.length === 0 ? (
                <div className="text-[10px] opacity-50">No BT battery telemetry</div>
              ) : (
                btDevices.slice(0, 2).map((dev) => (
                  <div key={dev.name} className="flex items-center justify-between gap-1 text-[10px]">
                    <span className="truncate opacity-80">{dev.name}</span>
                    <span className="shrink-0 font-semibold text-sky-300 tabular-nums">
                      {dev.percent}%
                    </span>
                  </div>
                ))
              )}
            </div>
          </div>

          {/* Reminders Widget (2x2 Large, synced with Notch To-Dos) */}
          <div className="col-span-2 flex flex-col gap-2 rounded-2xl border border-white/12 bg-white/8 p-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-1.5 text-xs font-semibold">
                <CheckCircle2 className="h-3.5 w-3.5 text-[#007AFF]" />
                <span>Reminders</span>
              </div>
              <span className="text-[10px] opacity-60">{pendingCount} open</span>
            </div>

            <div className="flex items-center gap-1.5">
              <input
                type="text"
                value={newTodoText}
                onChange={(e) => setNewTodoText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") handleAddTodo();
                }}
                placeholder="Add reminder (synced with Notch)..."
                className="min-w-0 flex-1 rounded-lg border border-white/12 bg-white/8 px-2.5 py-1 text-[11px] placeholder:text-white/40 focus:border-[#007AFF] focus:outline-none"
              />
              <button
                type="button"
                aria-label="Add reminder"
                onClick={handleAddTodo}
                className="flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-lg bg-[#007AFF] text-white hover:bg-[#0A84FF]"
              >
                <Plus className="h-3.5 w-3.5" />
              </button>
            </div>

            <div className="max-h-[120px] space-y-1 overflow-y-auto pr-0.5">
              {todos.slice(0, 6).map((todo) => (
                <button
                  key={todo.id}
                  type="button"
                  onClick={() => toggleTodo(todo.id)}
                  className="flex w-full cursor-pointer items-center gap-2 rounded-lg px-1.5 py-1 text-left text-[11px] transition-colors hover:bg-white/8"
                >
                  {todo.done ? (
                    <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded-full bg-[#007AFF] text-white">
                      <Check className="h-2.5 w-2.5" />
                    </span>
                  ) : (
                    <Circle className="h-3.5 w-3.5 shrink-0 opacity-50" />
                  )}
                  <span className={`truncate ${todo.done ? "line-through opacity-45" : ""}`}>
                    {todo.text}
                  </span>
                </button>
              ))}
            </div>
          </div>
        </div>
      </motion.div>
    </div>
  );
}

export default NotificationDrawer;
