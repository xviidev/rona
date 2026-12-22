import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Download01Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { SegmentedGroup } from "@/components/ui/input";
import { Panel, PanelContent, PanelFooter, PanelSection } from "@/components/ui/panel";
import { SelectRow } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
import { ronaBridge } from "@/lib/rona-bridge";
import { probeSupportedWebVideoFormats, type ProbedVideoFormat } from "@/lib/web-media-backend";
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
  const capabilities = ronaBridge.getCapabilities();
  const isWebMediabunny = capabilities.videoBackend === "mediabunny";
  const [webVideoFormats, setWebVideoFormats] = useState<ProbedVideoFormat[] | null>(null);

  useEffect(() => {
    if (!isWebMediabunny || mode !== "reel") return;
    let active = true;
    void probeSupportedWebVideoFormats(outW, outH).then((list) => {
      if (!active) return;
      setWebVideoFormats(list);
      if (list.length > 0 && !list.some((item) => item.format === videoFormat)) {
        setVideoFormat(list[0].format);
      }
    });
    return () => {
      active = false;
    };
  }, [isWebMediabunny, mode, outW, outH, videoFormat]);

  const videoFormatOptions: Array<{ value: VideoExportFormat; label: string }> = isWebMediabunny
    ? (webVideoFormats ?? [
        { format: "mp4", label: "MP4", codec: "AVC" },
        { format: "mov", label: "MOV", codec: "AVC" },
        { format: "webm", label: "WebM", codec: "VP9" },
      ]).map((f) => ({ value: f.format, label: f.label }))
    : [
        { value: "mp4", label: "MP4" },
        { value: "mov", label: "MOV" },
        { value: "webm", label: "WebM" },
        { value: "gif", label: "GIF" },
      ];
  const activeWebCodec = webVideoFormats?.find((f) => f.format === videoFormat)?.codec ?? null;
  const videoExportUnavailable =
    mode === "reel" &&
    (!capabilities.videoExport || (isWebMediabunny && webVideoFormats !== null && webVideoFormats.length === 0));

  return (
    <Panel
      side="right"
      title="Ekspor"
      width={300}
      onClose={onClose}
      closeTitle="Tutup panel ekspor"
      headerRight={
        <span className="rounded-[4px] border border-[#202026] bg-[#18181c] px-1.5 py-0.5 text-[10px] font-medium uppercase tracking-wide text-[#8a8a93]">
          {mode === "reel" ? "Reel" : "Forma"}
        </span>
      }
    >
      {/* Scrollable Body ala egui panel_content() */}
      <PanelContent>
        {mode === "reel" ? (
          <>
            {/* Section: Format & Encoder */}
            <PanelSection title="Format & Encoder">
              {videoFormatOptions.length > 0 ? (
                <SegmentedGroup
                  value={videoFormat}
                  disabled={exporting}
                  options={videoFormatOptions}
                  onChange={setVideoFormat}
                />
              ) : (
                <p className="text-[11px] text-rose-400">
                  Browser ini tidak mendukung encoder WebCodecs untuk resolusi {outW}×{outH}.
                </p>
              )}
              {isWebMediabunny && activeWebCodec && (
                <p className="text-[11px] text-zinc-500">
                  Encoder WebCodecs terdeteksi: {activeWebCodec}
                </p>
              )}

              {videoFormat === "mp4" || videoFormat === "mov" ? (
                <SegmentedGroup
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
            </PanelSection>

            {/* Section: Resolusi & Frame Rate */}
            <PanelSection title="Resolusi & Frame Rate">
              <SelectRow
                label="Resolusi"
                disabled={exporting}
                value={resPreset}
                controlWidth={154}
                onChange={setResPreset}
                options={(["canvas", "720p", "1080p", "1440p", "4k"] as ResolutionPreset[]).map(
                  (p) => {
                    const [rw, rh] = resolveResolution(p, canvasW, canvasH);
                    const lbl = p === "canvas" ? "Asli" : p === "4k" ? "4K" : p.toUpperCase();
                    return { value: p, label: `${lbl} (${rw}×${rh})` };
                  }
                )}
              />

              <SegmentedGroup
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
            </PanelSection>

            {/* Section: Kualitas & Audio */}
            <PanelSection title="Kualitas & Audio">
              <SegmentedGroup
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
                  <SwitchRow
                    label="Sertakan Audio"
                    disabled={exporting}
                    checked={includeAudio}
                    onCheckedChange={setIncludeAudio}
                  />
                  {includeAudio && (
                    <SegmentedGroup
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
            </PanelSection>
          </>
        ) : (
          <>
            {/* Mode Forma: Format Berkas */}
            <PanelSection title="Format Berkas">
              <SegmentedGroup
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
            </PanelSection>

            {/* Mode Forma: Resolusi & Kualitas */}
            <PanelSection title="Resolusi & Kualitas">
              <SegmentedGroup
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
                <StackedSliderRow
                  label="Kualitas JPEG"
                  value={imageQuality}
                  min={60}
                  max={100}
                  step={1}
                  suffix="%"
                  disabled={exporting}
                  onChange={setImageQuality}
                />
              )}
            </PanelSection>
          </>
        )}
      </PanelContent>

      {/* Sticky Footer ala egui panel_footer() */}
      <PanelFooter className="space-y-2">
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
                className="h-full bg-[#f4f4f5] transition-all duration-150"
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

        {mode === "reel" && isWebMediabunny && (
          <div className="flex items-center justify-between text-[10px] text-[#71717a]">
            <span>Backend Web</span>
            <span className="mono text-[#a1a1aa]">Mediabunny · WebCodecs</span>
          </div>
        )}

        {videoExportUnavailable && (
          <div className="rounded-md border border-[#23232a] bg-[#141418] px-2.5 py-2 text-[10.5px] leading-relaxed text-[#a1a1aa]">
            Browser ini belum mendukung WebCodecs API untuk encoding video Mediabunny.
          </div>
        )}

        <Button
          type="button"
          variant="primary"
          disabled={exporting || videoExportUnavailable}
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
          className="h-[34px] w-full"
        >
          <HugeiconsIcon icon={Download01Icon} size={14} strokeWidth={2} />
          <span>
            {exporting
              ? "Mengekspor..."
              : mode === "reel"
                ? `Ekspor ${videoFormat.toUpperCase()}`
                : `Ekspor ${imageFormat.toUpperCase()}`}
          </span>
        </Button>
      </PanelFooter>
    </Panel>
  );
}
