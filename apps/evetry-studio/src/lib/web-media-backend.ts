import {
  ALL_FORMATS,
  AudioBufferSink,
  AudioBufferSource,
  BlobSource,
  BufferTarget,
  CanvasSink,
  CanvasSource,
  Input,
  MovOutputFormat,
  Mp4OutputFormat,
  Output,
  QUALITY_HIGH,
  QUALITY_LOW,
  QUALITY_MEDIUM,
  QUALITY_VERY_HIGH,
  WavOutputFormat,
  WebMOutputFormat,
  type VideoCodec,
  getFirstEncodableAudioCodec,
  getFirstEncodableVideoCodec,
} from "mediabunny";
import { downloadBrowserBlob } from "./platform";
import { renderMixedWebExportAudio } from "./web-audio-preview";
import type {
  ExportProgress,
  ImageExportOptions,
  StudioState,
  VideoExportOptions,
  VideoQualityPreset,
} from "./rona-types";

export interface ProbedWebMedia {
  width: number | null;
  height: number | null;
  duration_secs: number | null;
  thumbnail_data_url: string | null;
  waveform_peaks: number[];
}

const imageElementCache = new Map<string, HTMLImageElement>();

export function registerWebImageElement(url: string): Promise<HTMLImageElement | null> {
  const existing = imageElementCache.get(url);
  if (existing) return Promise.resolve(existing);
  if (typeof Image === "undefined") return Promise.resolve(null);
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      imageElementCache.set(url, img);
      resolve(img);
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

function qualityToMediabunny(preset: VideoQualityPreset) {
  switch (preset) {
    case "draft":
      return QUALITY_LOW;
    case "medium":
      return QUALITY_MEDIUM;
    case "ultra":
      return QUALITY_VERY_HIGH;
    case "high":
    default:
      return QUALITY_HIGH;
  }
}

/**
 * Menggambar satu frame scene Evetry Studio ke HTMLCanvasElement.
 * Digunakan bersama oleh preview Web Canvas, ekspor gambar, dan pipeline video Mediabunny.
 */
export function drawSceneToCanvas(
  canvas: HTMLCanvasElement,
  state: StudioState,
  timeSecs: number,
  outW: number,
  outH: number
): void {
  canvas.width = Math.max(2, Math.round(outW));
  canvas.height = Math.max(2, Math.round(outH));
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const scaleX = canvas.width / Math.max(1, state.scene.width);
  const scaleY = canvas.height / Math.max(1, state.scene.height);

  ctx.fillStyle = state.scene.bg_hex || "#0E0E12";
  ctx.fillRect(0, 0, canvas.width, canvas.height);

  ctx.save();
  ctx.scale(scaleX, scaleY);

  for (const layer of state.layers) {
    if (!layer.visible || layer.opacity <= 0.004) continue;
    const start = Math.max(0, layer.start || 0);
    const dur = layer.duration ?? state.scene.duration;
    if (timeSecs < start || timeSecs > start + dur) continue;

    ctx.save();
    ctx.globalAlpha = Math.max(0, Math.min(1, layer.opacity));
    const ax = layer.anchor_x ?? 0.5;
    const ay = layer.anchor_y ?? 0.5;
    const cx = layer.x + layer.w * ax;
    const cy = layer.y + layer.h * ay;
    ctx.translate(cx, cy);
    if (layer.rotation) ctx.rotate((layer.rotation * Math.PI) / 180);
    ctx.scale(layer.scale_x ?? 1, layer.scale_y ?? 1);
    ctx.translate(-layer.w * ax, -layer.h * ay);

    if (layer.kind === "rect") {
      ctx.fillStyle = layer.fill_hex || "#3B82F6";
      const r = Math.max(0, layer.corner_radius || 0);
      if (r > 0 && typeof ctx.roundRect === "function") {
        ctx.beginPath();
        ctx.roundRect(0, 0, layer.w, layer.h, r);
        ctx.fill();
      } else {
        ctx.fillRect(0, 0, layer.w, layer.h);
      }
    } else if (layer.kind === "ellipse") {
      ctx.fillStyle = layer.fill_hex || "#EC4899";
      ctx.beginPath();
      ctx.ellipse(
        layer.w / 2,
        layer.h / 2,
        Math.abs(layer.w / 2),
        Math.abs(layer.h / 2),
        0,
        0,
        Math.PI * 2
      );
      ctx.fill();
    } else if (layer.kind === "image" && layer.asset_id) {
      const media = state.media.find((m) => m.id === layer.asset_id);
      const img = media ? imageElementCache.get(media.path) : undefined;
      if (img && img.complete && img.naturalWidth > 0) {
        ctx.drawImage(img, 0, 0, layer.w, layer.h);
      } else {
        ctx.fillStyle = "#1f1f26";
        ctx.fillRect(0, 0, layer.w, layer.h);
      }
    } else if (layer.kind === "text") {
      const fSize = layer.font_size ?? 48;
      const fWeight = layer.font_weight ?? 700;
      const fFam = layer.font_family || "Inter, sans-serif";
      ctx.fillStyle = layer.fill_hex || "#FAFAFA";
      ctx.font = `${layer.italic ? "italic " : ""}${fWeight} ${fSize}px ${fFam}`;
      ctx.textAlign =
        (layer.text_align === "justify" ? "left" : layer.text_align) || "center";
      ctx.textBaseline = "middle";
      const tx =
        ctx.textAlign === "left"
          ? 0
          : ctx.textAlign === "right"
            ? layer.w
            : layer.w / 2;
      ctx.fillText(layer.text ?? "", tx, layer.h / 2);
    }

    ctx.restore();
  }

  ctx.restore();
}

/**
 * Demux & inspeksi metadata media lokal di browser menggunakan Mediabunny (WebCodecs).
 */
export async function probeWebMediaWithMediabunny(
  file: File,
  objectUrl: string
): Promise<ProbedWebMedia> {
  if (file.type.startsWith("image/")) {
    await registerWebImageElement(objectUrl);
    try {
      const bmp = await createImageBitmap(file);
      const result: ProbedWebMedia = {
        width: bmp.width,
        height: bmp.height,
        duration_secs: null,
        thumbnail_data_url: objectUrl,
        waveform_peaks: [],
      };
      bmp.close();
      return result;
    } catch {
      return {
        width: null,
        height: null,
        duration_secs: null,
        thumbnail_data_url: objectUrl,
        waveform_peaks: [],
      };
    }
  }

  const input = new Input({
    source: new BlobSource(file),
    formats: ALL_FORMATS,
  });

  try {
    const duration = await input.computeDuration().catch(() => null);
    const videoTrack = await input.getPrimaryVideoTrack().catch(() => null);
    const audioTrack = await input.getPrimaryAudioTrack().catch(() => null);

    let thumbnailDataUrl: string | null = null;
    if (videoTrack) {
      try {
        const sink = new CanvasSink(videoTrack, { width: 240, fit: "contain" });
        const wrapped = await sink.getCanvas(Math.min(0.25, (duration ?? 1) * 0.1));
        if (wrapped?.canvas) {
          if (wrapped.canvas instanceof HTMLCanvasElement) {
            thumbnailDataUrl = wrapped.canvas.toDataURL("image/jpeg", 0.72);
          } else if ("convertToBlob" in wrapped.canvas) {
            const blob = await wrapped.canvas.convertToBlob({
              type: "image/jpeg",
              quality: 0.72,
            });
            thumbnailDataUrl = URL.createObjectURL(blob);
          }
        }
      } catch {
        // Fallback tanpa thumbnail jika codec tidak bisa didekode browser
      }
    }

    const waveformPeaks: number[] = [];
    if (audioTrack) {
      try {
        const sink = new AudioBufferSink(audioTrack);
        const samples: number[] = [];
        for await (const wrapped of sink.buffers(0, Math.min(duration ?? 15, 30))) {
          const ch = wrapped.buffer.getChannelData(0);
          const stride = Math.max(1, Math.floor(ch.length / 8));
          for (let i = 0; i < ch.length; i += stride) {
            samples.push(Math.abs(ch[i]));
          }
          if (samples.length >= 160) break;
        }
        const buckets = 64;
        if (samples.length > 0) {
          const step = Math.max(1, Math.floor(samples.length / buckets));
          for (let b = 0; b < buckets; b++) {
            let peak = 0;
            for (let j = b * step; j < Math.min(samples.length, (b + 1) * step); j++) {
              if (samples[j] > peak) peak = samples[j];
            }
            waveformPeaks.push(Number(peak.toFixed(3)));
          }
        }
      } catch {
        // Abaikan jika ekstraksi waveform audio tidak tersedia
      }
    }

    return {
      width: videoTrack?.displayWidth ?? null,
      height: videoTrack?.displayHeight ?? null,
      duration_secs: duration && Number.isFinite(duration) ? duration : null,
      thumbnail_data_url: thumbnailDataUrl,
      waveform_peaks: waveformPeaks,
    };
  } finally {
    input.dispose();
  }
}

export type WebHardwareAcceleration = "no-preference" | "prefer-hardware" | "prefer-software";

export interface ResolvedWebVideoEncoding {
  codec: VideoCodec;
  hardwareAcceleration: WebHardwareAcceleration;
}

/**
 * Memilih kombinasi codec + `hardwareAcceleration` yang dijamin lolos `VideoEncoder.isConfigSupported`
 * pada browser aktif (mengutamakan GPU bila `encoder === "auto"`, lalu fallback otomatis ke
 * `"no-preference"` / `"prefer-software"` bila GPU tidak mendukung codec seperti VP9).
 */
export async function resolveEncodableWebVideoCodec(
  supportedCodecs: VideoCodec[],
  params: {
    width: number;
    height: number;
    fps: number;
    quality: VideoQualityPreset;
    encoder: "auto" | "cpu";
  }
): Promise<ResolvedWebVideoEncoding | null> {
  if (typeof VideoEncoder === "undefined") return null;
  const w = Math.max(2, params.width & ~1);
  const h = Math.max(2, params.height & ~1);
  const q = qualityToMediabunny(params.quality);
  const accelCandidates: WebHardwareAcceleration[] =
    params.encoder === "cpu"
      ? ["prefer-software", "no-preference"]
      : ["prefer-hardware", "no-preference", "prefer-software"];

  for (const hw of accelCandidates) {
    try {
      const codec = await (
        getFirstEncodableVideoCodec as unknown as (
          codecs: VideoCodec[],
          opts: Record<string, unknown>
        ) => Promise<VideoCodec | null>
      )(supportedCodecs, {
        width: w,
        height: h,
        quality: q,
        frameRate: params.fps,
        hardwareAcceleration: hw,
      });
      if (codec) {
        return { codec, hardwareAcceleration: hw };
      }
    } catch {
      // Lanjut ke kandidat akselerasi berikutnya
    }
  }
  return null;
}

/**
 * Ekspor video (MP4 / MOV / WebM) langsung di browser.
 */
export async function exportWebVideoWithMediabunny(
  state: StudioState,
  targetFilename: string,
  options: VideoExportOptions,
  onProgress?: (progress: ExportProgress) => void
): Promise<string> {
  if (typeof VideoEncoder === "undefined") {
    throw new Error("Browser ini tidak mendukung ekspor video.");
  }
  if (options.format === "gif") {
    throw new Error("Format GIF belum tersedia di browser; gunakan MP4, MOV, atau WebM.");
  }

  const outW = Math.max(2, (options.width ?? state.scene.width) & ~1);
  const outH = Math.max(2, (options.height ?? state.scene.height) & ~1);
  const fps = Math.max(1, Math.round(options.fps ?? state.scene.fps ?? 30));
  const duration = Math.max(0.1, state.scene.duration || 5);
  const totalFrames = Math.max(1, Math.ceil(duration * fps));

  const format =
    options.format === "mov"
      ? new MovOutputFormat({ fastStart: "in-memory" })
      : options.format === "webm"
        ? new WebMOutputFormat()
        : new Mp4OutputFormat({ fastStart: "in-memory" });

  const target = new BufferTarget();
  const output = new Output({ format, target });

  const quality = qualityToMediabunny(options.quality);
  const resolved = await resolveEncodableWebVideoCodec(format.getSupportedVideoCodecs(), {
    width: outW,
    height: outH,
    fps,
    quality: options.quality,
    encoder: options.encoder,
  });
  if (!resolved) {
    throw new Error(
      `Format ${options.format.toUpperCase()} (${outW}×${outH} @ ${fps} FPS) tidak didukung di browser ini.`
    );
  }

  const canvas = document.createElement("canvas");
  canvas.width = outW;
  canvas.height = outH;

  const videoSource = new CanvasSource(canvas, {
    codec: resolved.codec,
    quality,
    hardwareAcceleration: resolved.hardwareAcceleration,
  });
  output.addVideoTrack(videoSource, { frameRate: fps });

  let audioSource: AudioBufferSource | null = null;
  if (options.include_audio && typeof AudioEncoder !== "undefined") {
    const audioCodec = await getFirstEncodableAudioCodec(format.getSupportedAudioCodecs(), {
      numberOfChannels: 2,
      sampleRate: 48000,
      bitrate: options.audio_bitrate_kbps * 1000,
    });
    if (audioCodec) {
      audioSource = new AudioBufferSource({
        codec: audioCodec,
        bitrate: options.audio_bitrate_kbps * 1000,
      });
      output.addAudioTrack(audioSource);
    }
  }

  onProgress?.({
    current: 0,
    total: totalFrames,
    percent: 1,
    fps: 0,
    stage: `Menyiapkan ${options.format.toUpperCase()}...`,
  });

  await output.start();
  const startedAt = performance.now();
  const frameDur = 1 / fps;

  for (let frame = 0; frame < totalFrames; frame++) {
    const t = frame * frameDur;
    drawSceneToCanvas(canvas, state, t, outW, outH);
    await videoSource.add(t, frameDur, { keyFrame: frame % (fps * 2) === 0 });

    if (frame === 0 || frame === totalFrames - 1 || frame % 3 === 0) {
      const elapsedSec = Math.max(0.001, (performance.now() - startedAt) / 1000);
      const currentFps = (frame + 1) / elapsedSec;
      const pct = Math.min(96, Math.max(1, Math.round(((frame + 1) / totalFrames) * 96)));
      onProgress?.({
        current: frame + 1,
        total: totalFrames,
        percent: pct,
        fps: currentFps,
        stage: "Merender frame...",
      });
    }
  }
  videoSource.close();

  if (audioSource && typeof OfflineAudioContext !== "undefined") {
    const rendered = await renderMixedWebExportAudio(state, duration);
    await audioSource.add(rendered);
    audioSource.close();
  }

  onProgress?.({
    current: totalFrames,
    total: totalFrames,
    percent: 98,
    stage: "Menyimpan berkas...",
  });

  await output.finalize();

  const buffer = target.buffer;
  if (!buffer) {
    throw new Error("Gagal menghasilkan berkas video.");
  }

  const finalName = targetFilename.endsWith(format.fileExtension)
    ? targetFilename
    : `${targetFilename.replace(/\.[^.]+$/, "")}${format.fileExtension}`;
  const blob = new Blob([buffer], { type: format.mimeType });
  downloadBrowserBlob(blob, finalName);

  onProgress?.({
    current: totalFrames,
    total: totalFrames,
    percent: 100,
    stage: "Selesai",
  });

  return finalName;
}

/**
 * Ekspor audio WAV mixdown langsung di browser menggunakan Mediabunny WavOutputFormat.
 */
export async function exportWebWavWithMediabunny(
  state: StudioState,
  filename = "mixdown.wav"
): Promise<string> {
  const duration = Math.max(0.1, state.scene.duration || 5);
  const rendered = await renderMixedWebExportAudio(state, duration);

  const format = new WavOutputFormat();
  const target = new BufferTarget();
  const output = new Output({ format, target });
  const audioSource = new AudioBufferSource({ codec: "pcm-s16" });
  output.addAudioTrack(audioSource);
  await output.start();
  await audioSource.add(rendered);
  audioSource.close();
  await output.finalize();

  if (target.buffer) {
    downloadBrowserBlob(new Blob([target.buffer], { type: format.mimeType }), filename);
  }
  return filename;
}

function escapeXml(str: string): string {
  return str
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/**
 * Ekspor gambar Forma (PNG / JPEG / WebP / SVG) langsung di browser.
 */
export async function exportWebImage(
  state: StudioState,
  targetFilename: string,
  options: ImageExportOptions
): Promise<string> {
  if (options.format === "svg") {
    const w = state.scene.width;
    const h = state.scene.height;
    const nodes: string[] = [
      `<rect x="0" y="0" width="${w}" height="${h}" fill="${escapeXml(state.scene.bg_hex || "#0E0E12")}" />`,
    ];
    for (const layer of state.layers) {
      if (!layer.visible || layer.opacity <= 0.004) continue;
      const opacityAttr = layer.opacity < 0.999 ? ` opacity="${layer.opacity.toFixed(3)}"` : "";
      if (layer.kind === "rect") {
        const rx = layer.corner_radius ? ` rx="${layer.corner_radius}"` : "";
        nodes.push(
          `<rect x="${layer.x}" y="${layer.y}" width="${layer.w}" height="${layer.h}"${rx} fill="${escapeXml(layer.fill_hex || "#3B82F6")}"${opacityAttr} />`
        );
      } else if (layer.kind === "ellipse") {
        nodes.push(
          `<ellipse cx="${layer.x + layer.w / 2}" cy="${layer.y + layer.h / 2}" rx="${Math.abs(layer.w / 2)}" ry="${Math.abs(layer.h / 2)}" fill="${escapeXml(layer.fill_hex || "#EC4899")}"${opacityAttr} />`
        );
      } else if (layer.kind === "text") {
        const fSize = layer.font_size ?? 48;
        const fWeight = layer.font_weight ?? 700;
        const fFam = escapeXml(layer.font_family || "Inter, sans-serif");
        const tx = layer.x + layer.w / 2;
        const ty = layer.y + layer.h / 2;
        nodes.push(
          `<text x="${tx}" y="${ty}" fill="${escapeXml(layer.fill_hex || "#FAFAFA")}" font-family="${fFam}" font-size="${fSize}" font-weight="${fWeight}" text-anchor="middle" dominant-baseline="central"${opacityAttr}>${escapeXml(layer.text ?? "")}</text>`
        );
      }
    }
    const svg = `<?xml version="1.0" encoding="UTF-8"?>\n<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">\n  ${nodes.join("\n  ")}\n</svg>\n`;
    const finalName = targetFilename.endsWith(".svg") ? targetFilename : `${targetFilename}.svg`;
    downloadBrowserBlob(new Blob([svg], { type: "image/svg+xml" }), finalName);
    return finalName;
  }

  const outW = Math.max(1, Math.round(state.scene.width * (options.scale || 1)));
  const outH = Math.max(1, Math.round(state.scene.height * (options.scale || 1)));
  const canvas = document.createElement("canvas");
  drawSceneToCanvas(canvas, state, state.clock.time, outW, outH);

  const mime =
    options.format === "jpeg"
      ? "image/jpeg"
      : options.format === "webp"
        ? "image/webp"
        : "image/png";
  const quality = options.format === "png" ? undefined : Math.max(0.1, Math.min(1, options.quality / 100));
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, mime, quality));
  if (!blob) throw new Error(`Gagal membuat output ${options.format.toUpperCase()}.`);
  downloadBrowserBlob(blob, targetFilename);
  return targetFilename;
}

export interface ProbedVideoFormat {
  format: "mp4" | "mov" | "webm";
  label: string;
}

/**
 * Menguji format video yang benar-benar didukung oleh browser saat ini sesuai resolusi, FPS,
 * kualitas, dan preferensi encoder yang sama persis dengan parameter saat ekspor dijalankan.
 */
export async function probeSupportedWebVideoFormats(
  width: number,
  height: number,
  fps = 30,
  quality: VideoQualityPreset = "high",
  encoder: "auto" | "cpu" = "auto"
): Promise<ProbedVideoFormat[]> {
  if (typeof VideoEncoder === "undefined") return [];
  const candidates: Array<{
    format: "mp4" | "mov" | "webm";
    label: string;
    instance: Mp4OutputFormat | MovOutputFormat | WebMOutputFormat;
  }> = [
    { format: "mp4", label: "MP4", instance: new Mp4OutputFormat({ fastStart: "in-memory" }) },
    { format: "mov", label: "MOV", instance: new MovOutputFormat({ fastStart: "in-memory" }) },
    { format: "webm", label: "WebM", instance: new WebMOutputFormat() },
  ];
  const supported: ProbedVideoFormat[] = [];
  for (const c of candidates) {
    const resolved = await resolveEncodableWebVideoCodec(c.instance.getSupportedVideoCodecs(), {
      width,
      height,
      fps,
      quality,
      encoder,
    });
    if (resolved) {
      supported.push({ format: c.format, label: c.label });
    }
  }
  return supported;
}
