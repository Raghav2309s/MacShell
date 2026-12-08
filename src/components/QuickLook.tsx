import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Check,
  Copy,
  ExternalLink,
  FileCode2,
  FileText,
  Folder,
  Image as ImageIcon,
  Music,
  Video,
  X,
} from "lucide-react";

interface QuickLookPayload {
  kind: "image" | "pdf" | "audio" | "video" | "text" | "folder" | "other" | "error";
  name: string;
  path: string;
  extension: string;
  size_bytes: number;
  modified: string;
  mime: string;
  text_content: string | null;
  data_url: string | null;
  error: string | null;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function QuickLook() {
  const [payload, setPayload] = useState<QuickLookPayload | null>(null);
  const [loading, setLoading] = useState(false);
  const [copied, setCopied] = useState(false);

  const loadPath = useCallback(async (filePath: string) => {
    setLoading(true);
    setCopied(false);
    try {
      const result = await invoke<QuickLookPayload>("inspect_file_for_quicklook", {
        path: filePath,
      });
      setPayload(result);
    } catch (err) {
      setPayload({
        kind: "error",
        name: filePath.split(/[\\/]/).pop() || "Preview",
        path: filePath,
        extension: "",
        size_bytes: 0,
        modified: "",
        mime: "",
        text_content: null,
        data_url: null,
        error: String(err),
      });
    } finally {
      setLoading(false);
    }
  }, []);

  const handleClose = useCallback(() => {
    void invoke("hide_quicklook").catch(() => {});
  }, []);

  useEffect(() => {
    const unlisten = listen<string>("quicklook-open", (event) => {
      if (event.payload) {
        void loadPath(event.payload);
      }
    });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === " ") {
        const tag = (e.target as HTMLElement | null)?.tagName;
        if (tag !== "INPUT" && tag !== "TEXTAREA") {
          e.preventDefault();
          handleClose();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      void unlisten.then((u) => u());
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [loadPath, handleClose]);

  const handleOpenExternal = () => {
    if (payload?.path) {
      void invoke("launch_app", { path: payload.path });
    }
  };

  const handleCopyText = async () => {
    if (!payload?.text_content) return;
    try {
      await navigator.clipboard.writeText(payload.text_content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // Ignore clipboard permission errors
    }
  };

  const renderKindIcon = () => {
    switch (payload?.kind) {
      case "image":
        return <ImageIcon className="h-4 w-4 text-sky-400" />;
      case "audio":
        return <Music className="h-4 w-4 text-pink-400" />;
      case "video":
        return <Video className="h-4 w-4 text-violet-400" />;
      case "folder":
        return <Folder className="h-4 w-4 text-amber-300" />;
      case "text":
        return <FileCode2 className="h-4 w-4 text-emerald-400" />;
      default:
        return <FileText className="h-4 w-4 text-white/75" />;
    }
  };

  const textLines = payload?.text_content ? payload.text_content.split(/\r?\n/) : [];

  return (
    <div className="h-full w-full p-2.5 select-none">
      <div className="liquid-glass liquid-glass-dark flex h-full w-full flex-col overflow-hidden rounded-2xl text-white">
        {/* Title Bar */}
        <header className="flex items-center justify-between gap-3 border-b border-white/10 px-4 py-3">
          <div className="flex min-w-0 items-center gap-2.5">
            <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-white/10">
              {renderKindIcon()}
            </span>
            <div className="min-w-0">
              <div className="truncate text-xs font-semibold">
                {payload?.name || "Quick Look"}
              </div>
              <div className="truncate text-[10px] text-white/50">
                {payload
                  ? payload.kind === "folder"
                    ? `${payload.size_bytes} items • ${payload.path}`
                    : `${formatBytes(payload.size_bytes)}${payload.extension ? ` • .${payload.extension}` : ""} • ${payload.path}`
                  : "Select a file to preview"}
              </div>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-1.5">
            {payload?.kind === "text" && payload.text_content && (
              <button
                type="button"
                onClick={() => void handleCopyText()}
                className="flex cursor-pointer items-center gap-1 rounded-lg bg-white/10 px-2.5 py-1 text-[11px] font-medium text-white/90 transition-colors hover:bg-white/20"
              >
                {copied ? <Check className="h-3 w-3 text-emerald-400" /> : <Copy className="h-3 w-3" />}
                <span>{copied ? "Copied" : "Copy"}</span>
              </button>
            )}

            {payload?.path && (
              <button
                type="button"
                onClick={handleOpenExternal}
                className="flex cursor-pointer items-center gap-1 rounded-lg bg-[#007AFF] px-2.5 py-1 text-[11px] font-medium text-white transition-colors hover:bg-[#0A84FF]"
              >
                <ExternalLink className="h-3 w-3" />
                <span>Open</span>
              </button>
            )}

            <button
              type="button"
              aria-label="Close Quick Look"
              onClick={handleClose}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg bg-white/10 text-white/75 transition-colors hover:bg-white/20 hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </header>

        {/* Preview Stage */}
        <div className="flex min-h-0 flex-1 items-center justify-center overflow-hidden p-3">
          {loading ? (
            <div className="text-xs text-white/60">Loading preview...</div>
          ) : !payload ? (
            <div className="text-xs text-white/50">Press Space or Esc to close</div>
          ) : payload.error ? (
            <div className="max-w-md rounded-2xl border border-white/10 bg-white/5 p-6 text-center">
              <div className="text-xs font-semibold text-white">{payload.name}</div>
              <div className="mt-1.5 text-[11px] text-white/65">{payload.error}</div>
            </div>
          ) : payload.kind === "image" && payload.data_url ? (
            <div className="flex h-full w-full items-center justify-center overflow-hidden rounded-xl bg-black/40 p-2">
              <img
                src={payload.data_url}
                alt={payload.name}
                className="max-h-full max-w-full rounded-lg object-contain shadow-lg"
              />
            </div>
          ) : payload.kind === "pdf" && payload.data_url ? (
            <iframe
              title={payload.name}
              src={payload.data_url}
              className="h-full w-full rounded-xl border border-white/10 bg-white"
            />
          ) : payload.kind === "audio" && payload.data_url ? (
            <div className="flex w-full max-w-md flex-col items-center gap-4 rounded-2xl border border-white/10 bg-white/5 p-8">
              <div className="flex h-20 w-20 items-center justify-center rounded-2xl bg-gradient-to-br from-pink-500/35 to-violet-500/35 text-pink-300 shadow-lg">
                <Music className="h-10 w-10" />
              </div>
              <div className="text-center">
                <div className="text-sm font-semibold">{payload.name}</div>
                <div className="text-[11px] text-white/55">{formatBytes(payload.size_bytes)}</div>
              </div>
              <audio controls src={payload.data_url} className="w-full" />
            </div>
          ) : payload.kind === "video" && payload.data_url ? (
            <video
              controls
              src={payload.data_url}
              className="max-h-full max-w-full rounded-xl bg-black shadow-xl"
            />
          ) : payload.kind === "text" && payload.text_content !== null ? (
            <div className="h-full w-full select-text overflow-auto rounded-xl border border-white/10 bg-black/45 p-3 font-mono text-[11px] leading-relaxed text-white/90">
              {textLines.map((line, i) => (
                <div key={i} className="flex gap-3 hover:bg-white/5">
                  <span className="w-8 shrink-0 select-none text-right text-white/30 tabular-nums">
                    {i + 1}
                  </span>
                  <span className="whitespace-pre-wrap break-all">{line || " "}</span>
                </div>
              ))}
            </div>
          ) : (
            <div className="flex max-w-md flex-col items-center gap-3 rounded-2xl border border-white/10 bg-white/5 p-7 text-center">
              <div className="flex h-16 w-16 items-center justify-center rounded-2xl bg-white/10">
                {renderKindIcon()}
              </div>
              <div className="text-sm font-semibold">{payload.name}</div>
              <div className="text-[11px] text-white/60">
                {payload.text_content ||
                  `Preview not available for .${payload.extension || "file"} (${formatBytes(payload.size_bytes)}).`}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

export default QuickLook;
