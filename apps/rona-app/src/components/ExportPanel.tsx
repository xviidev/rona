import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Cancel01Icon, Download01Icon } from "@hugeicons/core-free-icons";
import type {
  ExportProgress,
  ImageExportFormat,
  ImageExportOptions,
  StudioState,
  VideoEncoderPref,
  VideoExportFormat,
  VideoExportOptions,
  VideoQualityPreset,
} from "@/lib/rona-types";

type ResolutionPreset = "canvas" | "720p" | "1080p" | "1440p" | "4k";
type FpsPreset = "canvas" | "24" | "30" | "60";

interface ExportPanelProps {
  mode: "forma" | "reel";
  state: StudioState | null;
  exporting: boolean;
  progress: ExportProgress | null;
  lastMessage: string;
  onClose: () => void;
  onExportVideo: (options: VideoExportOptions) => void;
  onExportImage: (options: ImageExportOptions) => void;
}

function resolveResolution(preset: ResolutionPreset, cw: number, ch: number): [number, number] {
  const safeW = Math.max(2, cw || 1280);
  const safeH = Math.max(2, ch || 720);
  if (preset === "canvas") return [safeW & ~1, safeH & ~1];
  const targetShort =
    preset === "720p" ? 720 : preset === "1080p" ? 1080 : preset === "1440p" ? 1440 : 2160;
  const aspect = safeW / safeH;
  if (safeW >= safeH) {
    const h = targetShort & ~1;
    const w = Math.max(2, Math.round(h * aspect) & ~1);
    return [w, h];
  } else {
    const w = targetShort & ~1;
    const h = Math.max(2, Math.round(w / aspect) & ~1);
    return [w, h];
  }
}

function estimateSizeMb(
  format: VideoExportFormat,
  quality: VideoQualityPreset,
  outW: number,
  outH: number,
  outFps: number,
  durationSecs: number,
  includeAudio: boolean,
  audioKbps: number
): number {
  const pixels = outW * outH;
  const baseMbps =
    (pixels / (1920 * 1080)) *
    (outFps / 30) *
    (quality === "draft" ? 4.0 : quality === "medium" ? 8.0 : quality === "high" ? 14.0 : 24.0);
  const fmtFactor = format === "webm" ? 0.75 : format === "gif" ? 0.85 : 1.0;
  const audioMbps = includeAudio && format !== "gif" ? audioKbps / 1000 : 0;
  return Math.max(0.1, ((baseMbps * fmtFactor + audioMbps) * Math.max(0.1, durationSecs)) / 8);
}

function SegmentedRow<T extends string | number>({
  label,
  value,
  options,
  disabled,
  onChange,
}: {
  label?: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  disabled?: boolean;
  onChange: (next: T) => void;
}) {
  return (
    <div className="space-y-1.5">
      {label && <div className="text-[11px] text-zinc-400">{label}</div>}
      <div
        className="grid gap-1 rounded-md border border-zinc-800 bg-zinc-900 p-0.5"
        style={{ gridTemplateColumns: `repeat(${options.length}, minmax(0, 1fr))` }}
      >
        {options.map((opt) => {
          const active = opt.value === value;
          return (
            <button
              key={String(opt.value)}
              type="button"
              disabled={disabled}
              onClick={() => onChange(opt.value)}
              className={`cursor-pointer rounded px-2 py-1 text-[11px] font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${
                active
                  ? "bg-zinc-800 text-zinc-100 shadow-xs"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              {opt.label}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function ExportPanel({
  mode,
  state,
  exporting,
  progress,
  lastMessage,
  onClose,
  onExportVideo,
  onExportImage,
}: ExportPanelProps) {
  // Reel (Video) settings
  const [videoFormat, setVideoFormat] = useState<VideoExportFormat>("mp4");
  const [encoder, setEncoder] = useState<VideoEncoderPref>("auto");
  const [resPreset, setResPreset] = useState<ResolutionPreset>("canvas");
  const [fpsPreset, setFpsPreset] = useState<FpsPreset>("canvas");
  const [quality, setQuality] = useState<VideoQualityPreset>("high");
  const [includeAudio, setIncludeAudio] = useState(true);
  const [audioBitrate, setAudioBitrate] = useState<128 | 192 | 320>(192);

  // Forma (Image) settings
  const [imageFormat, setImageFormat] = useState<ImageExportFormat>("png");
  const [imageScale, setImageScale] = useState<1 | 2 | 3>(1);
  const [imageQuality, setImageQuality] = useState(92);

  const canvasW = state?.scene.width ?? (mode === "forma" ? 1080 : 1280);
  const canvasH = state?.scene.height ?? (mode === "forma" ? 1080 : 720);
  const canvasFps = state?.scene.fps ?? 30;
  const duration = Math.max(0.1, state?.scene.duration ?? 6);

  const [outW, outH] = resolveResolution(resPreset, canvasW, canvasH);
  const outFps = fpsPreset === "canvas" ? canvasFps : Number(fpsPreset);
  const estMb = estimateSizeMb(
    videoFormat,
    quality,
    outW,
    outH,
    outFps,
    duration,
    includeAudio,
    audioBitrate
  );

  const imgOutW = Math.max(1, Math.round(canvasW * imageScale));
  const imgOutH = Math.max(1, Math.round(canvasH * imageScale));
  const isSvg = imageFormat === "svg";

  return (
    <aside className="flex h-full w-[300px] shrink-0 flex-col border-l border-zinc-800 bg-zinc-950 select-none">
      {/* Header Panel Kanan ala egui */}
      <div className="flex h-10 shrink-0 items-center justify-between border-b border-zinc-800/90 px-3">
        <div className="flex items-center gap-2">
          <span className="text-xs font-semibold text-zinc-100">Ekspor</span>
          <span className="rounded bg-zinc-900 px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wide text-zinc-400">
            {mode === "reel" ? "Reel" : "Forma"}
          </span>
        </div>
        <button
          type="button"
          onClick={onClose}
          title="Tutup panel ekspor"
          className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-zinc-400 transition-colors hover:bg-zinc-800 hover:text-zinc-100"
        >
          <HugeiconsIcon icon={Cancel01Icon} size={13} strokeWidth={1.8} />
        </button>
      </div>

      {/* Scrollable Body */}
      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-3">
        {mode === "reel" ? (
          <>
            {/* Section: Format & Encoder */}
            <section className="space-y-2.5 border-b border-zinc-800/70 pb-3.5">
              <div className="text-[11px] font-medium text-zinc-300">Format &amp; Encoder</div>
              <SegmentedRow
                value={videoFormat}
                disabled={exporting}
                options={[
                  { value: "mp4", label: "MP4" },
                  { value: "mov", label: "MOV" },
                  { value: "webm", label: "WebM" },
                  { value: "gif", label: "GIF" },
                ]}
                onChange={setVideoFormat}
              />

              {videoFormat === "mp4" || videoFormat === "mov" ? (
                <SegmentedRow
                  label="Encoder"
                  value={encoder}
                  disabled={exporting}
                  options={[
                    { value: "auto", label: "Auto GPU" },
                    { value: "cpu", label: "CPU" },
                  ]}
                  onChange={setEncoder}
                />
              ) : videoFormat === "webm" ? (
                <p className="text-[11px] text-zinc-500">Codec: VP9 (video) + Opus (audio)</p>
              ) : (
                <p className="text-[11px] text-zinc-500">
                  Animasi GIF palet adaptif (tanpa audio)
                </p>
              )}
            </section>

            {/* Section: Resolusi & Frame Rate */}
            <section className="space-y-2.5 border-b border-zinc-800/70 pb-3.5">
              <div className="text-[11px] font-medium text-zinc-300">Resolusi &amp; Frame Rate</div>
              <div className="flex items-center justify-between gap-2">
                <span className="text-[11px] text-zinc-400">Resolusi</span>
                <select
                  disabled={exporting}
                  value={resPreset}
                  onChange={(e) => setResPreset(e.target.value as ResolutionPreset)}
                  className="h-7 rounded-md border border-zinc-800 bg-zinc-900 px-2 text-[11px] text-zinc-100 outline-none focus:border-zinc-700 disabled:opacity-50"
                >
                  {(["canvas", "720p", "1080p", "1440p", "4k"] as ResolutionPreset[]).map((p) => {
                    const [rw, rh] = resolveResolution(p, canvasW, canvasH);
                    const lbl =
                      p === "canvas" ? "Asli" : p === "4k" ? "4K" : p.toUpperCase();
                    return (
                      <option key={p} value={p} className="bg-zinc-900 text-zinc-100">
                        {lbl} ({rw}×{rh})
                      </option>
                    );
                  })}
                </select>
              </div>

              <SegmentedRow
                label="FPS"
                value={fpsPreset}
                disabled={exporting}
                options={[
                  { value: "canvas", label: "Asli" },
                  { value: "24", label: "24" },
                  { value: "30", label: "30" },
                  { value: "60", label: "60" },
                ]}
                onChange={setFpsPreset}
              />
            </section>

            {/* Section: Kualitas & Audio */}
            <section className="space-y-2.5">
              <div className="text-[11px] font-medium text-zinc-300">Kualitas &amp; Audio</div>
              <SegmentedRow
                label="Kualitas"
                value={quality}
                disabled={exporting}
                options={[
                  { value: "draft", label: "Draf" },
                  { value: "medium", label: "Sedang" },
                  { value: "high", label: "Tinggi" },
                  { value: "ultra", label: "Ultra" },
                ]}
                onChange={setQuality}
              />

              {videoFormat !== "gif" && (
                <>
                  <label className="flex cursor-pointer items-center justify-between pt-1">
                    <span className="text-[11px] text-zinc-400">Sertakan Audio</span>
                    <input
                      type="checkbox"
                      disabled={exporting}
                      checked={includeAudio}
                      onChange={(e) => setIncludeAudio(e.target.checked)}
                      className="h-3.5 w-3.5 accent-indigo-500"
                    />
                  </label>
                  {includeAudio && (
                    <SegmentedRow
                      label="Bitrate Audio"
                      value={audioBitrate}
                      disabled={exporting}
                      options={[
                        { value: 128, label: "128k" },
                        { value: 192, label: "192k" },
                        { value: 320, label: "320k" },
                      ]}
                      onChange={(v) => setAudioBitrate(v as 128 | 192 | 320)}
                    />
                  )}
                </>
              )}
            </section>
          </>
        ) : (
          <>
            {/* Mode Forma: Format Berkas */}
            <section className="space-y-2.5 border-b border-zinc-800/70 pb-3.5">
              <div className="text-[11px] font-medium text-zinc-300">Format Berkas</div>
              <SegmentedRow
                value={imageFormat}
                disabled={exporting}
                options={[
                  { value: "png", label: "PNG" },
                  { value: "jpeg", label: "JPEG" },
                  { value: "webp", label: "WebP" },
                  { value: "svg", label: "SVG" },
                ]}
                onChange={setImageFormat}
              />
            </section>

            {/* Mode Forma: Resolusi & Kualitas */}
            <section className="space-y-3">
              <div className="text-[11px] font-medium text-zinc-300">Resolusi &amp; Kualitas</div>
              <SegmentedRow
                label="Skala"
                value={imageScale}
                disabled={exporting || isSvg}
                options={[
                  { value: 1, label: "1×" },
                  { value: 2, label: "2×" },
                  { value: 3, label: "3×" },
                ]}
                onChange={(v) => setImageScale(v as 1 | 2 | 3)}
              />

              <div className="flex items-center justify-between text-[11px]">
                <span className="text-zinc-400">Dimensi Output</span>
                <span className="mono text-zinc-200">
                  {isSvg ? `${canvasW} × ${canvasH} (Vektor)` : `${imgOutW} × ${imgOutH} px`}
                </span>
              </div>

              {imageFormat === "jpeg" && (
                <div className="space-y-1">
                  <div className="flex items-center justify-between text-[11px]">
                    <span className="text-zinc-400">Kualitas JPEG</span>
                    <span className="mono text-zinc-200">{imageQuality}%</span>
                  </div>
                  <input
                    type="range"
                    min={60}
                    max={100}
                    step={1}
                    disabled={exporting}
                    value={imageQuality}
                    onChange={(e) => setImageQuality(Number(e.target.value))}
                    className="h-1.5 w-full cursor-pointer accent-indigo-500"
                  />
                </div>
              )}
            </section>
          </>
        )}
      </div>

      {/* Sticky Footer ala egui */}
      <div className="shrink-0 space-y-2 border-t border-zinc-800 bg-zinc-950 p-3">
        <div className="mono text-[10.5px] text-zinc-400">
          {mode === "reel"
            ? `${outW}×${outH} · ${outFps} FPS · ${duration.toFixed(1)} dtk · ~${estMb.toFixed(1)} MB`
            : isSvg
              ? `${canvasW}×${canvasH} · SVG Vektor`
              : `${imgOutW}×${imgOutH} px · ${imageFormat.toUpperCase()}`}
        </div>

        {exporting && (
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-[11px]">
              <span className="truncate text-zinc-200">
                {progress?.stage || "Mengekspor..."}
              </span>
              <span className="mono font-semibold text-indigo-400">
                {progress?.percent ?? 0}%
              </span>
            </div>
            <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
              <div
                className="h-full bg-indigo-500 transition-all duration-150"
                style={{ width: `${Math.max(3, progress?.percent ?? 3)}%` }}
              />
            </div>
            {progress && progress.total > 0 && (
              <div className="mono flex items-center justify-between text-[10px] text-zinc-400">
                <span>
                  {progress.current}/{progress.total} frame
                  {progress.fps && progress.fps > 0 ? ` · ${progress.fps.toFixed(1)} fps` : ""}
                </span>
                {progress.encoder && <span className="text-zinc-500">{progress.encoder}</span>}
              </div>
            )}
          </div>
        )}

        {!exporting && lastMessage && (
          <div className="truncate text-[10.5px] text-zinc-400" title={lastMessage}>
            {lastMessage}
          </div>
        )}

        <button
          type="button"
          disabled={exporting}
          onClick={() => {
            if (mode === "reel") {
              onExportVideo({
                format: videoFormat,
                width: resPreset === "canvas" ? null : outW,
                height: resPreset === "canvas" ? null : outH,
                fps: fpsPreset === "canvas" ? null : outFps,
                quality,
                encoder,
                include_audio: videoFormat !== "gif" && includeAudio,
                audio_bitrate_kbps: audioBitrate,
              });
            } else {
              onExportImage({
                format: imageFormat,
                scale: imageScale,
                quality: imageQuality,
              });
            }
          }}
          className="flex h-8.5 w-full cursor-pointer items-center justify-center gap-1.5 rounded-md bg-indigo-500 px-3 text-xs font-medium text-white transition-colors hover:bg-indigo-400 disabled:cursor-not-allowed disabled:opacity-60"
        >
          <HugeiconsIcon icon={Download01Icon} size={14} strokeWidth={2} />
          <span>
            {exporting
              ? "Mengekspor..."
              : mode === "reel"
                ? `Ekspor ${videoFormat.toUpperCase()}`
                : `Ekspor ${imageFormat.toUpperCase()}`}
          </span>
        </button>
      </div>
    </aside>
  );
}
