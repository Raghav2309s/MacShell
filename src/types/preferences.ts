export interface WidgetPosition {
  x: number;
  y: number;
}

export interface WidgetEnabledMap {
  calendar: boolean;
  clock: boolean;
  timer: boolean;
  media: boolean;
}

export interface MenuBarToolItem {
  id: string;
  label: string;
  kind: "metric" | "app" | string;
  path: string | null;
  enabled: boolean;
}

export interface MacShellPreferences {
  reserveMenubarSpace: boolean;
  autoHideMenubar: boolean;
  smartAutoHideDock: boolean;
  dockIconSize: number;
  dockMagnification: boolean;
  dockGlassOpacity: number;
  dockShowRecents: boolean;
  menubarItems: MenuBarToolItem[];
  widgetsEnabled: WidgetEnabledMap;
  widgetsEditMode: boolean;
  widgetPositions: Record<string, WidgetPosition>;
}

export interface InstalledApp {
  name: string;
  path: string;
  iconDataUrl: string | null;
}

export interface PinnedAppRecord {
  name: string;
  path: string;
}

export interface RunningAppInfo {
  exeName: string;
  displayName: string;
  hwndId: number;
  isMinimized: boolean;
}

export interface WindowPreviewData {
  hwnd_id: number;
  title: string;
  thumbnail_data_url: string;
}

export interface UserFolders {
  downloads: string;
  documents: string;
  pictures: string;
}

export const DEFAULT_PREFERENCES: MacShellPreferences = {
  reserveMenubarSpace: true,
  autoHideMenubar: true,
  smartAutoHideDock: true,
  dockIconSize: 42,
  dockMagnification: true,
  dockGlassOpacity: 15,
  dockShowRecents: true,
  menubarItems: [
    { id: "island", label: "Dynamic Island", kind: "metric", path: null, enabled: true },
    { id: "network", label: "Network Speed", kind: "metric", path: null, enabled: true },
    { id: "cpu", label: "CPU %", kind: "metric", path: null, enabled: true },
    { id: "ram", label: "RAM %", kind: "metric", path: null, enabled: true },
    { id: "battery", label: "Battery", kind: "metric", path: null, enabled: true },
  ],
  widgetsEnabled: {
    calendar: true,
    clock: true,
    timer: true,
    media: true,
  },
  widgetsEditMode: false,
  widgetPositions: {},
};
