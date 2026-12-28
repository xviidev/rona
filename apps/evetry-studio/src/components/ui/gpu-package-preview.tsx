import { useEffect, useRef } from "react";
import { ronaBridge } from "../../lib/rona-bridge";

const DEFAULT_PREVIEW_W = 120;
const DEFAULT_PREVIEW_H = 76;
const HOVER_STEPS = 18;
const HOVER_CYCLE_MS = 1350;

// Cache global ImageData per (kind, id, size, quantizedStep) agar hover/scroll ulang 0 beban GPU
const frameCache = new Map<string, ImageData>();
const MAX_CACHE_ENTRIES = 600;

function cacheKey(kind: string, id: string, w: number, h: number, step: number): string {
  return `${kind}|${id}|${w}x${h}|${step}`;
}

function putCached(key: string, img: ImageData) {
  if (frameCache.size >= MAX_CACHE_ENTRIES) {
    const first = frameCache.keys().next().value;
    if (first !== undefined) frameCache.delete(first);
  }
  frameCache.set(key, img);
}

export interface GpuPackagePreviewProps {
  kind: "transition" | "effect" | "animation" | "shape" | "element" | "text" | "subtitle";
  id: string;
  hovered: boolean;
  width?: number;
  height?: number;
}

/**
 * Real GPU Preview terpadu untuk seluruh jenis paket (`transition`, `effect`, `animation`, `shape`)
 * — baik bawaan (`base:*`), frontend, maupun eksternal/online (`user:*`/`vendor:*`).
 * - `shape`: render statis 1 frame di GPU (`t = 0.0`) lalu di-cache.
 * - `transition` / `effect` / `animation`: diam di titik tengah (`t = 0.45`), hover memutar `0 -> 1`.
 */
export function GpuPackagePreview({
  kind,
  id,
  hovered,
  width = DEFAULT_PREVIEW_W,
  height = DEFAULT_PREVIEW_H,
}: GpuPackagePreviewProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let cancelled = false;
    let inFlight = false;
    let raf = 0;

    const drawStep = async (step: number) => {
      const key = cacheKey(kind, id, width, height, step);
      const hit = frameCache.get(key);
      if (hit) {
        ctx.putImageData(hit, 0, 0);
        return;
      }
      if (inFlight) return;
      inFlight = true;
      try {
        const progress = step / HOVER_STEPS;
        const rgba = await ronaBridge.renderPackagePreview(
          kind,
          id,
          progress,
          width,
          height
        );
        if (cancelled || !rgba || rgba.byteLength !== width * height * 4) return;
        const img = new ImageData(new Uint8ClampedArray(rgba), width, height);
        putCached(key, img);
        ctx.putImageData(img, 0, 0);
      } finally {
        inFlight = false;
      }
    };

    if (kind === "shape") {
      void drawStep(0);
      return () => {
        cancelled = true;
      };
    }

    const idleRatio = kind === "text" ? 0.85 : kind === "subtitle" ? 0.65 : 0.45;
    const idleStep = Math.round(HOVER_STEPS * idleRatio);
    if (!hovered) {
      void drawStep(idleStep);
      return () => {
        cancelled = true;
      };
    }

    const start = performance.now();
    let lastStep = -1;
    const loop = (now: number) => {
      if (cancelled) return;
      const cycle = ((now - start) % HOVER_CYCLE_MS) / HOVER_CYCLE_MS;
      const p = cycle < 0.82 ? cycle / 0.82 : 1;
      const step = Math.min(HOVER_STEPS, Math.max(0, Math.round(p * HOVER_STEPS)));
      if (step !== lastStep) {
        lastStep = step;
        void drawStep(step);
      }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);

    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
    };
  }, [kind, id, hovered, width, height]);

  return (
    <canvas
      ref={canvasRef}
      width={width}
      height={height}
      className="h-full w-full bg-[#0e0e11] object-cover"
    />
  );
}
