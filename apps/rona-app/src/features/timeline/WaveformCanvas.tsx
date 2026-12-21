import { useEffect, useRef } from "react";

export interface WaveformCanvasProps {
  peaks: number[];
  sourceDuration: number;
  inPoint: number;
  clipDuration: number;
  speed: number;
  reversed?: boolean;
  volume?: number;
  muted?: boolean;
  widthPx: number;
  heightPx: number;
}

/**
 * HiDPI Canvas 2D centered symmetric waveform (monokrom putih bersih):
 * - Bar simetris di tengah (`cy ± barH/2`), pitch 2px, kurva `sqrt(peak * volume)`
 * - Memotong akurat mengikuti `inPoint`, `speed`, `reversed`, `clipDuration`, dan `sourceDuration`
 */
export function WaveformCanvas({
  peaks,
  sourceDuration,
  inPoint,
  clipDuration,
  speed,
  reversed = false,
  volume = 1,
  muted = false,
  widthPx,
  heightPx,
}: WaveformCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || peaks.length === 0) return;
    const cssW = Math.max(4, Math.min(3600, Math.round(widthPx)));
    const cssH = Math.max(8, Math.round(heightPx));
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const pxW = Math.round(cssW * dpr);
    const pxH = Math.round(cssH * dpr);
    if (canvas.width !== pxW || canvas.height !== pxH) {
      canvas.width = pxW;
      canvas.height = pxH;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, cssW, cssH);

    const srcDur = Math.max(0.05, sourceDuration);
    const spd = Math.max(0.1, speed);
    const effVol = muted ? 0.28 : Math.max(0, Math.min(2, volume));
    const cy = cssH * 0.5;
    const maxBarH = Math.max(2, cssH - 3);
    const barStep = 2;
    const barW = 1.2;
    const nPeaks = peaks.length;

    ctx.fillStyle = muted ? "rgba(255, 255, 255, 0.22)" : "rgba(255, 255, 255, 0.78)";

    for (let x = 0; x < cssW; x += barStep) {
      const t0 = (x / cssW) * clipDuration;
      const t1 = ((x + barStep) / cssW) * clipDuration;
      const rawA = reversed ? srcDur - (inPoint + t1 * spd) : inPoint + t0 * spd;
      const rawB = reversed ? srcDur - (inPoint + t0 * spd) : inPoint + t1 * spd;
      const sA = Math.min(rawA, rawB);
      const sB = Math.max(rawA, rawB);
      if (sB <= 0 || sA >= srcDur) continue;

      const i0 = Math.max(0, Math.min(nPeaks - 1, Math.floor((Math.max(0, sA) / srcDur) * nPeaks)));
      const i1 = Math.max(i0, Math.min(nPeaks - 1, Math.floor((Math.min(srcDur, sB) / srcDur) * nPeaks)));
      let pk = 0;
      for (let i = i0; i <= i1; i++) {
        const v = peaks[i] ?? 0;
        if (v > pk) pk = v;
      }
      const amp = Math.min(1, Math.max(0.08, Math.sqrt(pk * effVol)));
      const barH = Math.max(1.5, amp * maxBarH);
      ctx.fillRect(x, cy - barH * 0.5, barW, barH);
    }
  }, [peaks, sourceDuration, inPoint, clipDuration, speed, reversed, volume, muted, widthPx, heightPx]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: Math.max(4, Math.min(3600, Math.round(widthPx))), height: heightPx }}
      className="pointer-events-none block h-full w-full"
    />
  );
}
