import { useEffect, useState } from "react";
import { ronaBridge } from "../lib/rona-bridge";
import {
  getWasmBootProgress,
  hasBundledWasmEngine,
  onWasmBootProgress,
  preloadWasmEngine,
} from "../lib/wasm-engine-loader";
import type { WasmBootProgress } from "../lib/rona-types";

interface WasmBootOverlayProps {
  /** Only cover the viewport once the user enters an editor mode (never block LauncherView). */
  active: boolean;
}

/**
 * Figma-style minimal loading screen for the Web/WASM build.
 * Preloads & compiles `.wasm` in the background while on LauncherView, and shows the
 * progress overlay only when entering the editor before WebGPU boot finishes.
 * Never renders on Desktop Tauri.
 */
export function WasmBootOverlay({ active }: WasmBootOverlayProps) {
  const isWebWithWasm = !ronaBridge.isNativeDesktop() && hasBundledWasmEngine();
  const [progress, setProgress] = useState<WasmBootProgress>(() => getWasmBootProgress());
  const [visible, setVisible] = useState<boolean>(
    () => isWebWithWasm && active && !getWasmBootProgress().done
  );
  const [fading, setFading] = useState(false);

  // Warm-start `.wasm` download & compilation immediately on Web without blocking LauncherView.
  useEffect(() => {
    if (!isWebWithWasm) return;
    void preloadWasmEngine().catch(() => {
      // Handled when ViewportStage mounts or falls back
    });
  }, [isWebWithWasm]);

  useEffect(() => {
    if (!isWebWithWasm) return;
    let fadeTimer: number | null = null;
    const handleUpdate = (next: WasmBootProgress) => {
      setProgress(next);
      if (next.done) {
        setFading(true);
        fadeTimer = window.setTimeout(() => {
          setVisible(false);
        }, 320);
      } else if (active) {
        setVisible(true);
        setFading(false);
      }
    };
    const current = getWasmBootProgress();
    setProgress(current);
    if (!active || current.done) {
      setVisible(false);
      setFading(false);
    } else {
      setVisible(true);
      setFading(false);
    }
    const unsub = onWasmBootProgress(handleUpdate);
    return () => {
      unsub();
      if (fadeTimer !== null) window.clearTimeout(fadeTimer);
    };
  }, [isWebWithWasm, active]);

  if (!isWebWithWasm || !active || !visible) return null;

  const pct = Math.max(0, Math.min(100, Math.round(progress.percent)));

  return (
    <div
      className={`fixed inset-0 z-[120] flex flex-col items-center justify-center bg-[#09090b] transition-opacity duration-300 ${
        fading ? "pointer-events-none opacity-0" : "opacity-100"
      }`}
      role="status"
      aria-live="polite"
      aria-label="Loading Evetry Studio"
    >
      {/* Minimal geometric Evetry mark */}
      <div className="mb-7 flex flex-col items-center gap-3">
        <div className="flex h-12 w-12 items-center justify-center rounded-2xl border border-zinc-800/90 bg-zinc-900/90 shadow-[0_8px_32px_rgba(0,0,0,0.45)]">
          <svg
            width="24"
            height="24"
            viewBox="0 0 24 24"
            fill="none"
            xmlns="http://www.w3.org/2000/svg"
            aria-hidden="true"
          >
            <rect x="3" y="3" width="8" height="8" rx="2.2" fill="#fafafa" />
            <rect x="13" y="3" width="8" height="8" rx="4" fill="#3b82f6" />
            <rect x="3" y="13" width="8" height="8" rx="4" fill="#27272a" stroke="#52525b" strokeWidth="1.2" />
            <rect x="13" y="13" width="8" height="8" rx="2.2" fill="#e4e4e7" />
          </svg>
        </div>
        <div className="text-[13px] font-medium tracking-[0.06em] text-zinc-200 uppercase">
          Evetry Studio
        </div>
      </div>

      {/* Ultra-thin Figma-style progress bar */}
      <div className="w-60 overflow-hidden rounded-full bg-zinc-800/80 h-[3px]">
        <div
          className="h-full rounded-full bg-zinc-100 transition-[width] duration-200 ease-out"
          style={{ width: `${Math.max(4, pct)}%` }}
        />
      </div>

      {/* Stage label + numeric progress */}
      <div className="mt-3 flex w-60 items-center justify-between text-[11px] text-zinc-400">
        <span className="truncate pr-2">{progress.stage || "Loading engine..."}</span>
        <span className="font-mono tabular-nums text-zinc-500">{pct}%</span>
      </div>
    </div>
  );
}
