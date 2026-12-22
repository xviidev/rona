import { useEffect, useRef } from "react";
import { ronaBridge } from "../../lib/rona-bridge";

const PREVIEW_W = 120;
const PREVIEW_H = 76;
const HOVER_STEPS = 18;
const HOVER_CYCLE_MS = 1350;

// Cache global ImageData per (kind, id, quantizedStep) agar hover ulang 0 beban GPU
const frameCache = new Map<string, ImageData>();
const MAX_CACHE_ENTRIES = 600;

function cacheKey(kind: string, id: string, step: number): string {
  return `${kind}|${id}|${step}`;
}

function putCached(key: string, img: ImageData) {
  if (frameCache.size >= MAX_CACHE_ENTRIES) {
    const first = frameCache.keys().next().value;
    if (first !== undefined) frameCache.delete(first);
  }
  frameCache.set(key, img);
}

export interface GpuPackagePreviewProps {
  kind: "transition" | "effect" | "animation";
  id: string;
  hovered: boolean;
}

/**
 * Real GPU Preview untuk paket transisi, efek visual, dan animasi (`base:*` maupun eksternal user).
 * - Diam: render 1 frame di titik tengah (`t = 0.45`) lalu di-cache.
 * - Hover: memutar `t = 0.0 -> 1.0` langsung memakai shader/animasi asli di `rona-render`.
 */
export function GpuPackagePreview({ kind, id, hovered }: GpuPackagePreviewProps) {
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
      const key = cacheKey(kind, id, step);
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
          PREVIEW_W,
          PREVIEW_H
        );
        if (cancelled || !rgba || rgba.byteLength !== PREVIEW_W * PREVIEW_H * 4) return;
        const img = new ImageData(new Uint8ClampedArray(rgba), PREVIEW_W, PREVIEW_H);
        putCached(key, img);
        ctx.putImageData(img, 0, 0);
      } finally {
        inFlight = false;
      }
    };

    const idleStep = Math.round(HOVER_STEPS * 0.45);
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
  }, [kind, id, hovered]);

  return (
    <canvas
      ref={canvasRef}
      width={PREVIEW_W}
      height={PREVIEW_H}
      className="h-full w-full bg-[#0e0e12] object-cover"
    />
  );
}
