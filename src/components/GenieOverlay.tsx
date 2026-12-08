import { useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface GeniePayload {
  hwnd_id: number;
  image_data_url: string;
  x: number;
  y: number;
  width: number;
  height: number;
  target_x: number;
  target_y: number;
}

const ANIMATION_MS = 380;

function easeInOutCubic(t: number): number {
  return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
}

function smoothstep(edge0: number, edge1: number, x: number): number {
  const clamped = Math.max(0, Math.min(1, (x - edge0) / (edge1 - edge0)));
  return clamped * clamped * (3 - 2 * clamped);
}

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

export function GenieOverlay() {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const rafRef = useRef<number | null>(null);

  useEffect(() => {
    const unlistenPromise = listen<GeniePayload>("genie-start", (event) => {
      const payload = event.payload;
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }

      const canvas = canvasRef.current;
      if (!canvas) {
        void invoke("finish_genie_minimize", { hwndId: payload.hwnd_id });
        return;
      }

      const dpr = window.devicePixelRatio || 1;
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      canvas.width = Math.round(vw * dpr);
      canvas.height = Math.round(vh * dpr);

      const ctx = canvas.getContext("2d");
      if (!ctx) {
        void invoke("finish_genie_minimize", { hwndId: payload.hwnd_id });
        return;
      }

      const finish = () => {
        ctx.clearRect(0, 0, canvas.width, canvas.height);
        void invoke("finish_genie_minimize", { hwndId: payload.hwnd_id });
      };

      const img = new Image();
      img.onload = () => {
        const startTime = performance.now();
        const sliceStep = 3;

        const renderFrame = (now: number) => {
          const rawT = Math.min(1, (now - startTime) / ANIMATION_MS);
          const funnelPhase = easeInOutCubic(Math.min(1, rawT / 0.58));
          const dropPhase = easeInOutCubic(Math.max(0, (rawT - 0.14) / 0.86));

          ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
          ctx.clearRect(0, 0, vw, vh);
          ctx.globalAlpha = rawT > 0.82 ? Math.max(0, 1 - (rawT - 0.82) / 0.18) : 1;

          const totalSlices = Math.max(24, Math.ceil(payload.height / sliceStep));
          const srcSliceH = img.height / totalSlices;

          for (let i = 0; i < totalSlices; i++) {
            const v0 = i / totalSlices;
            const v1 = (i + 1) / totalSlices;

            // Curved Genie S-curve horizontal pinch toward the dock icon X coordinate
            const curveWeight = smoothstep(0, 1, v0);
            const pinch = lerp(
              dropPhase * dropPhase,
              funnelPhase,
              curveWeight,
            );

            const halfTipWidth = 10 * (1 - dropPhase * 0.7);
            const leftX = lerp(payload.x, payload.target_x - halfTipWidth, pinch);
            const rightX = lerp(
              payload.x + payload.width,
              payload.target_x + halfTipWidth,
              pinch,
            );

            const y0 = lerp(
              payload.y + v0 * payload.height,
              payload.target_y,
              dropPhase * (0.45 + 0.55 * v0),
            );
            const y1 = lerp(
              payload.y + v1 * payload.height,
              payload.target_y,
              dropPhase * (0.45 + 0.55 * v1),
            );

            const drawW = Math.max(1, rightX - leftX);
            const drawH = Math.max(0.8, y1 - y0 + 0.5);

            ctx.drawImage(
              img,
              0,
              v0 * img.height,
              img.width,
              Math.max(1, srcSliceH),
              leftX,
              y0,
              drawW,
              drawH,
            );
          }

          if (rawT < 1) {
            rafRef.current = requestAnimationFrame(renderFrame);
          } else {
            rafRef.current = null;
            finish();
          }
        };

        rafRef.current = requestAnimationFrame(renderFrame);
      };

      img.onerror = finish;
      img.src = payload.image_data_url;
    });

    return () => {
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
      }
      void unlistenPromise.then((unlisten) => unlisten());
    };
  }, []);

  return (
    <canvas
      ref={canvasRef}
      className="pointer-events-none h-screen w-screen bg-transparent"
    />
  );
}

export default GenieOverlay;
