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
    const effVol = muted ? 0.24 : Math.max(0, Math.min(2, volume));
    const isCompact = cssH <= 14;
    const cy = cssH * 0.5;
    const maxBarH = isCompact ? Math.max(2, cssH - 2) : Math.max(4, cssH * 0.72);
    const barStep = isCompact ? 2.5 : 3;
    const barW = isCompact ? 1.2 : 1.5;
    const nPeaks = peaks.length;

    // Garis baseline tipis di tengah agar waveform terlihat terstruktur
    if (!isCompact) {
      ctx.fillStyle = "rgba(255, 255, 255, 0.08)";
      ctx.fillRect(0, Math.round(cy) - 0.5, cssW, 1);
    }

    ctx.fillStyle = muted
      ? "rgba(255, 255, 255, 0.14)"
      : isCompact
        ? "rgba(244, 244, 245, 0.55)"
        : "rgba(228, 228, 231, 0.36)";

    const r = barW * 0.5;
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
      const amp = Math.min(1, Math.max(0.06, Math.pow(pk * effVol, 0.72)));
      const barH = Math.max(2, amp * maxBarH);
      const topY = cy - barH * 0.5;
      if (typeof ctx.roundRect === "function") {
        ctx.beginPath();
        ctx.roundRect(x, topY, barW, barH, r);
        ctx.fill();
      } else {
        ctx.fillRect(x, topY, barW, barH);
      }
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
