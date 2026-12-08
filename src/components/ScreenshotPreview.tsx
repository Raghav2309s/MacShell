import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ExternalLink, X } from "lucide-react";

interface ScreenshotPreviewPayload {
  file_path: string;
  file_name: string;
  width: number;
  height: number;
  preview_data_url: string;
}

export function ScreenshotPreview() {
  const [payload, setPayload] = useState<ScreenshotPreviewPayload | null>(null);
  const hideTimerRef = useRef<number | null>(null);

  useEffect(() => {
    const unlistenPromise = listen<ScreenshotPreviewPayload>(
      "screenshot-preview-show",
      (event) => {
        setPayload(event.payload);
        if (hideTimerRef.current !== null) {
          window.clearTimeout(hideTimerRef.current);
        }
        hideTimerRef.current = window.setTimeout(() => {
          void invoke("hide_screenshot_preview");
          hideTimerRef.current = null;
        }, 4000);
      },
    );

    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
      if (hideTimerRef.current !== null) {
        window.clearTimeout(hideTimerRef.current);
      }
    };
  }, []);

  if (!payload) {
    return null;
  }

  return (
    <div className="h-full w-full p-1.5 select-none">
      <div className="group relative flex h-full w-full flex-col overflow-hidden rounded-2xl border border-white/20 bg-neutral-900/90 p-1.5 text-white shadow-2xl backdrop-blur-2xl">
        <button
          type="button"
          aria-label="Open screenshot"
          onClick={() => {
            void invoke("open_screenshot_file", { path: payload.file_path });
            void invoke("hide_screenshot_preview");
          }}
          className="relative flex-1 cursor-pointer overflow-hidden rounded-xl bg-black/50 focus:outline-none"
        >
          <img
            src={payload.preview_data_url}
            alt={payload.file_name}
            draggable={false}
            className="h-full w-full object-contain"
          />
          <span className="absolute bottom-1.5 right-1.5 flex items-center gap-1 rounded-md bg-black/70 px-1.5 py-0.5 text-[10px] font-medium text-white opacity-0 transition-opacity group-hover:opacity-100">
            <ExternalLink className="h-2.5 w-2.5" />
            <span>Open</span>
          </span>
        </button>

        <div className="mt-1 flex items-center justify-between px-1 text-[10px] text-white/75">
          <span className="truncate font-medium">
            Saved • {payload.width}×{payload.height}
          </span>
          <button
            type="button"
            aria-label="Dismiss preview"
            onClick={() => void invoke("hide_screenshot_preview")}
            className="cursor-pointer rounded-full p-0.5 text-white/60 hover:bg-white/15 hover:text-white"
          >
            <X className="h-3 w-3" />
          </button>
        </div>
      </div>
    </div>
  );
}

export default ScreenshotPreview;
