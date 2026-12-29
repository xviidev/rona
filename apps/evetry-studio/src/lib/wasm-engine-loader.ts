/// <reference types="vite/client" />
import {
  ALL_FORMATS,
  AudioBufferSource,
  BlobSource,
  BufferTarget,
  CanvasSource,
  Input,
  MovOutputFormat,
  Mp4OutputFormat,
  Output,
  QUALITY_HIGH,
  QUALITY_LOW,
  QUALITY_MEDIUM,
  QUALITY_VERY_HIGH,
  VideoSampleSink,
  WebMOutputFormat,
  getFirstEncodableAudioCodec,
} from "mediabunny";
import { downloadBrowserBlob } from "./platform";
import type {
  ExportProgress,
  ImageExportOptions,
  LayerSummary,
  MediaItem,
  PlaybackTickResult,
  StudioState,
  VideoExportOptions,
  VideoQualityPreset,
  ViewportBackendInfo,
  ViewportInput,
  WasmBootProgress,
} from "./rona-types";
import {
  exportWebImage,
  probeWebMediaWithMediabunny,
  resolveEncodableWebVideoCodec,
} from "./web-media-backend";
import {
  registerWebAudioAssetFile,
  renderMixedWebExportAudio,
  unregisterWebAudioAssetFile,
  webAudioPreview,
} from "./web-audio-preview";
import { getPreferredWebEditorMode, registerWasmStudioEngine, type WasmStudioEngineAdapter } from "./web-studio-runtime";
import { playbackClockStore } from "./playback-clock";
import { mergeCacheTimeRanges, webHybridFrameCache } from "./web-frame-cache";
import { collectOfflineBuiltinPackages } from "../packages/loader";

/** Raw wasm-bindgen handle exported by `crates/rona-wasm`. */
interface RawRonaWasmModule {
  default: (module_or_path?: unknown) => Promise<unknown>;
  RonaWasmEngine: {
    create(canvas: HTMLCanvasElement, width: number, height: number): Promise<RawRonaWasmEngine>;
  };
}

interface RawRonaWasmEngine {
  adapter_name(): string;
  backend_name(): string;
  resize_surface(width: number, height: number): void;
  push_video_frame(asset_id: string, frame: VideoFrame, pts_secs: number): void;
  push_image_bitmap(asset_id: string, bitmap: ImageBitmap): void;
  present_frame(
    scale: number,
    dpr: number,
    vx: number,
    vy: number,
    vw: number,
    vh: number,
    show_canvas: boolean,
    force: boolean,
    defer_rerender?: boolean
  ): boolean;
  attach_export_canvas?(canvas: HTMLCanvasElement, width: number, height: number): void;
  detach_export_canvas?(): void;
  render_export_frame(time_secs: number, out_w: number, out_h: number): void;
  attach_preview_canvas?(canvas: HTMLCanvasElement, width: number, height: number): void;
  render_package_preview_to_canvas?(
    kind: string,
    id: string,
    progress: number,
    width: number,
    height: number
  ): void;
  ram_cache_ranges_json?(): string;
  is_frame_cached?(): boolean;
  playback_cache_meta_json?(): string;
  upload_cached_frame_rgba?(frame_idx: number, revision: number, width: number, height: number, rgba: Uint8Array): boolean;
  invoke_json(cmd: string, args_json: string): string;
  free?(): void;
}

type MediabunnyVideoSample = NonNullable<Awaited<ReturnType<VideoSampleSink["getSample"]>>>;
type MediabunnyVideoStream = ReturnType<VideoSampleSink["samples"]>;

interface WebVideoSinkEntry {
  file: File;
  input: Input;
  sink: VideoSampleSink;
  lastPts: number;
  currentSampleEnd: number;
  streamCursorPts: number;
  streamIter: MediabunnyVideoStream | null;
  peekedSample: MediabunnyVideoSample | null;
  streamEpoch: number;
  duration: number;
}

// Optional Vite globs: resolve automatically once `bun run build:wasm` emits `src/wasm-pkg/`
// without breaking TypeScript or Vite builds when the wasm-pkg folder hasn't been built yet.
const wasmModules = import.meta.glob<RawRonaWasmModule>("../wasm-pkg/rona_wasm.js");
const wasmBgUrls = import.meta.glob<string>("../wasm-pkg/rona_wasm_bg.wasm", {
  query: "?url",
  import: "default",
});

let currentWasmBootProgress: WasmBootProgress = {
  stage: "Loading engine...",
  percent: 4,
  done: false,
};
const wasmBootListeners = new Set<(p: WasmBootProgress) => void>();

function emitWasmBootProgress(next: WasmBootProgress): void {
  currentWasmBootProgress = next;
  for (const cb of wasmBootListeners) {
    try {
      cb(next);
    } catch {
      // Ignore listener errors
    }
  }
}

export function hasBundledWasmEngine(): boolean {
  return Boolean(wasmModules["../wasm-pkg/rona_wasm.js"]);
}

export function getWasmBootProgress(): WasmBootProgress {
  return currentWasmBootProgress;
}

export function onWasmBootProgress(cb: (p: WasmBootProgress) => void): () => void {
  wasmBootListeners.add(cb);
  return () => {
    wasmBootListeners.delete(cb);
  };
}

async function fetchWasmBytesWithProgress(url: string): Promise<Uint8Array | null> {
  try {
    const res = await fetch(url);
    if (!res.ok) return null;
    const total = Number(res.headers.get("content-length") || 0);
    if (!res.body || !Number.isFinite(total) || total <= 0) {
      const buf = await res.arrayBuffer();
      emitWasmBootProgress({ stage: "Downloading engine...", percent: 66, done: false });
      return new Uint8Array(buf);
    }
    const reader = res.body.getReader();
    const chunks: Uint8Array[] = [];
    let received = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (value) {
        chunks.push(value);
        received += value.byteLength;
        const ratio = Math.min(1, received / total);
        const mbDone = (received / (1024 * 1024)).toFixed(1);
        const mbTotal = (total / (1024 * 1024)).toFixed(1);
        emitWasmBootProgress({
          stage: `Downloading engine (${mbDone} / ${mbTotal} MB)...`,
          percent: Math.round(16 + ratio * 52),
          done: false,
        });
      }
    }
    const out = new Uint8Array(received);
    let offset = 0;
    for (const c of chunks) {
      out.set(c, offset);
      offset += c.byteLength;
    }
    return out;
  } catch {
    return null;
  }
}

let activeEngine: RawRonaWasmEngine | null = null;
let activeCanvas: HTMLCanvasElement | null = null;
let lastKnownState: StudioState | null = null;
let lastWebTickMs = 0;
let layoutRect = { x: 0, y: 0, width: 960, height: 600, dpr: 1, visible: true };
const webVideoSinks = new Map<string, WebVideoSinkEntry>();

function inferMediaKind(file: File): "video" | "audio" | "image" {
  if (file.type.startsWith("video/")) return "video";
  if (file.type.startsWith("audio/")) return "audio";
  if (file.type.startsWith("image/")) return "image";
  const ext = file.name.split(".").pop()?.toLowerCase() ?? "";
  if (["mp4", "mov", "webm", "mkv", "avi", "m4v", "ogv"].includes(ext)) return "video";
  if (["mp3", "wav", "ogg", "m4a", "aac", "flac", "opus"].includes(ext)) return "audio";
  return "image";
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

function collectVisibleVideoLayers(layers: LayerSummary[], out: LayerSummary[]): void {
  for (const l of layers) {
    if (!l.visible) continue;
    if (l.kind === "video" && l.asset_id) {
      out.push(l);
    }
    if (l.children?.length) {
      collectVisibleVideoLayers(l.children, out);
    }
  }
}

/**
 * Decodes and mixes all active timeline audio + video audio tracks into a stereo 48kHz
 * `AudioBuffer` honoring clip `start`, `duration`, `in_point`, speed, loop, volume, pan, and fades.
 */
async function renderMixedExportAudio(
  state: StudioState,
  duration: number
): Promise<AudioBuffer> {
  return renderMixedWebExportAudio(state, duration);
}

function resetVideoStream(entry: WebVideoSinkEntry): void {
  entry.streamEpoch += 1;
  if (entry.peekedSample) {
    try {
      entry.peekedSample.close();
    } catch {
      // Ignore already-closed sample
    }
    entry.peekedSample = null;
  }
  const iter = entry.streamIter;
  entry.streamIter = null;
  entry.streamCursorPts = -1;
  if (iter) {
    void iter.return?.(undefined as never).catch(() => {});
  }
}

const createdAssetUrls = new Map<string, string>();

function resetAllVideoStreams(): void {
  for (const entry of webVideoSinks.values()) {
    resetVideoStream(entry);
    entry.lastPts = -1;
    entry.currentSampleEnd = -1;
  }
}

/**
 * Decodes a frame from a persistent sequential Mediabunny `VideoSampleSink.samples()` stream
 * (avoiding random-access GOP re-decodes per frame) and uploads it zero-CPU (GPU-to-GPU)
 * into `RonaWasmEngine`'s `GpuExternalFrameStore`.
 */
async function decodeAndUploadVideoFrame(
  engine: RawRonaWasmEngine,
  assetId: string,
  entry: WebVideoSinkEntry,
  mediaTime: number,
  force = false
): Promise<boolean> {
  const clamped =
    entry.duration > 0.05
      ? Math.max(0, Math.min(entry.duration - 0.005, mediaTime))
      : Math.max(0, mediaTime);
  const eps = 0.002;

  // Fast-path VRAM cache hit: current GPU texture already covers `clamped`
  // (e.g. 24/30fps clip played on a 60Hz/120Hz display or exported at higher FPS).
  if (
    !force &&
    entry.lastPts >= 0 &&
    clamped >= entry.lastPts - eps &&
    clamped < entry.currentSampleEnd - eps
  ) {
    return false;
  }

  // Keep the hardware-accelerated sequential WebCodecs stream alive during forward playback/export;
  // only restart the stream on backward seeks, loop wrap-around, or large forward jumps (> 0.75s).
  const canContinueStream =
    entry.streamIter !== null &&
    entry.streamCursorPts >= 0 &&
    clamped >= entry.streamCursorPts - 0.01 &&
    clamped <= entry.streamCursorPts + 0.75;

  let openedFreshStream = false;
  if (!canContinueStream) {
    resetVideoStream(entry);
    entry.streamIter = entry.sink.samples(clamped);
    entry.streamCursorPts = clamped;
    openedFreshStream = true;
  }

  const epoch = entry.streamEpoch;
  const iter = entry.streamIter;
  if (!iter) return false;

  let bestSample: MediabunnyVideoSample | null = null;
  try {
    if (entry.peekedSample) {
      if (entry.peekedSample.timestamp <= clamped + eps) {
        bestSample = entry.peekedSample;
        entry.peekedSample = null;
      } else {
        entry.streamCursorPts = clamped;
        if (!force) {
          return false;
        }
      }
    }

    const bestCoversClamped = () =>
      bestSample !== null &&
      bestSample.timestamp + Math.max(0.008, bestSample.duration || 0) > clamped + eps;

    while (!bestCoversClamped()) {
      const next = await iter.next();
      if (entry.streamEpoch !== epoch) {
        if (!next.done && next.value) {
          next.value.close();
        }
        return false;
      }
      if (next.done || !next.value) {
        entry.streamIter = null;
        break;
      }
      const sample = next.value;
      if (sample.timestamp <= clamped + eps) {
        if (bestSample) {
          bestSample.close();
        }
        bestSample = sample;
      } else {
        if (entry.peekedSample) {
          entry.peekedSample.close();
        }
        entry.peekedSample = sample;
        break;
      }
    }

    // Handle initial B-frame / edit-list PTS offset where the first yielded sample is slightly > clamped.
    if (
      !bestSample &&
      openedFreshStream &&
      entry.peekedSample &&
      entry.peekedSample.timestamp - clamped <= 0.15
    ) {
      bestSample = entry.peekedSample;
      entry.peekedSample = null;
    }

    // Fallback for rare EOF seek where sequential iterator finishes with zero samples.
    if (!bestSample && (force || entry.lastPts < 0)) {
      const fallback = await entry.sink.getSample(clamped);
      if (entry.streamEpoch !== epoch) {
        fallback?.close();
        return false;
      }
      bestSample = fallback;
    }

    if (!bestSample) {
      entry.streamCursorPts = clamped;
      return false;
    }

    const vf = bestSample.toVideoFrame();
    try {
      engine.push_video_frame(assetId, vf, bestSample.timestamp);
    } catch (err) {
      vf.close();
      throw err;
    }
    const dur = bestSample.duration > 0 ? bestSample.duration : 1 / 30;
    entry.lastPts = bestSample.timestamp;
    entry.currentSampleEnd = bestSample.timestamp + dur;
    entry.streamCursorPts = Math.max(clamped, bestSample.timestamp);
    return true;
  } finally {
    if (bestSample) {
      bestSample.close();
    }
  }
}

/**
 * Synchronizes all active video layers at `timeSecs` into `GpuExternalFrameStore` via Mediabunny.
 */
function collectActiveTransitionTargets(
  layers: LayerSummary[],
  timeSecs: number,
  out: Set<string>
): void {
  for (const l of layers) {
    if (!l.visible) continue;
    if (l.kind === "transition") {
      const s = l.start ?? 0;
      const d = l.duration ?? 0.6;
      if (timeSecs >= s - 0.05 && timeSecs <= s + d + 0.05) {
        if (l.transition_target_a) out.add(l.transition_target_a);
        if (l.transition_target_b) out.add(l.transition_target_b);
      }
    }
    if (l.children?.length) {
      collectActiveTransitionTargets(l.children, timeSecs, out);
    }
  }
}

async function syncVideoFramesForState(
  engine: RawRonaWasmEngine,
  state: StudioState,
  timeSecs: number,
  force = false
): Promise<boolean> {
  const videoLayers: LayerSummary[] = [];
  collectVisibleVideoLayers(state.layers, videoLayers);
  if (videoLayers.length === 0) return false;

  const transitionTargets = new Set<string>();
  collectActiveTransitionTargets(state.layers, timeSecs, transitionTargets);

  const jobs: Array<{ assetId: string; entry: WebVideoSinkEntry; localMediaTime: number }> = [];
  const seenAssets = new Set<string>();
  for (const layer of videoLayers) {
    const assetId = layer.asset_id;
    if (!assetId || seenAssets.has(assetId)) continue;
    const entry = webVideoSinks.get(assetId);
    if (!entry) continue;

    const start = layer.start ?? 0;
    const dur = layer.duration ?? state.scene.duration ?? entry.duration;
    const inActiveTransition = transitionTargets.has(layer.id);
    if (!inActiveTransition && (timeSecs < start - 0.05 || timeSecs > start + dur + 0.05)) {
      continue;
    }

    const speed = layer.media_speed ?? 1;
    const inPoint = layer.in_point ?? 0;
    const clampedTimeline = inActiveTransition
      ? Math.min(Math.max(timeSecs, start), Math.max(start, start + dur - 0.001))
      : timeSecs;
    const localMediaTime = Math.max(0, (clampedTimeline - start) * speed + inPoint);
    seenAssets.add(assetId);
    jobs.push({ assetId, entry, localMediaTime });
  }

  if (jobs.length === 0) return false;
  if (jobs.length === 1) {
    const { assetId, entry, localMediaTime } = jobs[0];
    try {
      return await decodeAndUploadVideoFrame(engine, assetId, entry, localMediaTime, force);
    } catch {
      return false;
    }
  }

  const results = await Promise.all(
    jobs.map(async ({ assetId, entry, localMediaTime }) => {
      try {
        return await decodeAndUploadVideoFrame(engine, assetId, entry, localMediaTime, force);
      } catch {
        return false;
      }
    })
  );
  return results.some(Boolean);
}

/**
 * Zero-CPU GPU-to-GPU decode handoff for ad-hoc callers:
 * Mediabunny `VideoSampleSink` -> `sample.toVideoFrame()` (stays in GPU VRAM)
 * -> `RonaWasmEngine.push_video_frame()` (`wgpu::Queue::copy_external_image_to_texture`).
 */
export async function pushMediabunnyVideoFrameToGpu(
  assetId: string,
  file: File,
  timeSecs: number
): Promise<boolean> {
  if (!activeEngine) return false;
  const existing = webVideoSinks.get(assetId);
  if (existing) {
    return decodeAndUploadVideoFrame(activeEngine, assetId, existing, timeSecs, true);
  }
  const input = new Input({ source: new BlobSource(file), formats: ALL_FORMATS });
  try {
    const videoTrack = await input.getPrimaryVideoTrack();
    if (!videoTrack) return false;
    const sink = new VideoSampleSink(videoTrack);
    const sample = await sink.getSample(Math.max(0, timeSecs));
    if (!sample) return false;
    try {
      const vf = sample.toVideoFrame();
      activeEngine.push_video_frame(assetId, vf, sample.timestamp);
      return true;
    } finally {
      sample.close();
    }
  } finally {
    input.dispose();
  }
}

/**
 * Imports browser `File` objects into `RonaWasmEngine`:
 * - Probes metadata & thumbnail via Mediabunny
 * - Uploads `ImageBitmap` (images) or initial WebCodecs `VideoFrame` (videos) straight to GPU VRAM
 * - Keeps a persistent Mediabunny `VideoSampleSink` per video asset for zero-CPU seek/playback/export
 * - Registers the media asset & optionally adds a layer in the Rust scene graph.
 */
async function importBrowserMediaToWasm(
  engine: RawRonaWasmEngine,
  files: File[],
  addToTimeline: boolean
): Promise<StudioState> {
  let latestState: StudioState | null = null;
  for (const f of files) {
    const url = URL.createObjectURL(f);
    const kind = inferMediaKind(f);
    const assetId = crypto.randomUUID();
    createdAssetUrls.set(assetId, url);
    const probed = await probeWebMediaWithMediabunny(f, url).catch(() => ({
      width: null as number | null,
      height: null as number | null,
      duration_secs: kind === "image" ? null : 5,
      thumbnail_data_url: kind === "image" ? url : null,
      waveform_peaks: [] as number[],
    }));

    if (kind === "image") {
      try {
        const bmp = await createImageBitmap(f);
        try {
          engine.push_image_bitmap(assetId, bmp);
        } finally {
          bmp.close();
        }
      } catch (err) {
        console.warn("[Evetry Studio] push_image_bitmap failed:", err);
      }
    } else if (kind === "video") {
      registerWebAudioAssetFile(assetId, f);
      try {
        const input = new Input({ source: new BlobSource(f), formats: ALL_FORMATS });
        const videoTrack = await input.getPrimaryVideoTrack();
        if (videoTrack) {
          const sink = new VideoSampleSink(videoTrack);
          const dur =
            probed.duration_secs ?? (await input.computeDuration().catch(() => 5)) ?? 5;
          const entry: WebVideoSinkEntry = {
            file: f,
            input,
            sink,
            lastPts: -1,
            currentSampleEnd: -1,
            streamCursorPts: -1,
            streamIter: null,
            peekedSample: null,
            streamEpoch: 0,
            duration: dur,
          };
          webVideoSinks.set(assetId, entry);
          await decodeAndUploadVideoFrame(engine, assetId, entry, 0, true);
        } else {
          input.dispose();
        }
      } catch (err) {
        console.warn("[Evetry Studio] Mediabunny video sink init failed:", err);
      }
    } else if (kind === "audio") {
      registerWebAudioAssetFile(assetId, f);
    }

    const item: MediaItem = {
      id: assetId,
      name: f.name,
      kind,
      path: url,
      width: probed.width,
      height: probed.height,
      duration_secs: probed.duration_secs ?? (kind === "image" ? null : 5),
      waveform_peaks: probed.waveform_peaks,
      thumbnail_data_url: probed.thumbnail_data_url ?? (kind === "image" ? url : null),
    };

    const resJson = engine.invoke_json(
      "register_media",
      JSON.stringify({ item, addToTimeline })
    );
    latestState = JSON.parse(resJson) as StudioState;
    lastKnownState = latestState;
  }

  if (latestState) return latestState;
  const fallback = JSON.parse(engine.invoke_json("get_state", "{}")) as StudioState;
  lastKnownState = fallback;
  return fallback;
}

/**
 * Zero-CPU GPU-to-WebCodecs export:
 * Pumps active Mediabunny video frames into `GpuExternalFrameStore`, renders directly
 * onto the WebGPU `<canvas>` via `RonaWasmEngine.render_export_frame()`, and encodes
 * with Mediabunny `CanvasSource(webgpuCanvas)`.
 */
async function exportZeroCpuWebGpuVideo(
  engine: RawRonaWasmEngine,
  canvas: HTMLCanvasElement,
  state: StudioState,
  targetFilename: string,
  options: VideoExportOptions,
  onProgress?: (p: ExportProgress) => void
): Promise<string> {
  if (options.format === "gif") {
    throw new Error("Format GIF belum tersedia di browser; gunakan MP4, MOV, atau WebM.");
  }

  const outW = Math.max(2, (options.width ?? state.scene.width) & ~1);
  const outH = Math.max(2, (options.height ?? state.scene.height) & ~1);
  const fps = Math.max(1, Math.round(options.fps ?? state.scene.fps ?? 30));
  const duration = Math.max(0.1, state.scene.duration || 5);
  const totalFrames = Math.max(1, Math.ceil(duration * fps));

  let exportCanvas = canvas;
  let usingOffscreenCanvas = false;
  if (typeof engine.attach_export_canvas === "function") {
    const detached = document.createElement("canvas");
    detached.width = outW;
    detached.height = outH;
    try {
      engine.attach_export_canvas(detached, outW, outH);
      exportCanvas = detached;
      usingOffscreenCanvas = true;
    } catch {
      usingOffscreenCanvas = false;
    }
  }

  const prevW = canvas.width;
  const prevH = canvas.height;
  if (!usingOffscreenCanvas) {
    canvas.width = outW;
    canvas.height = outH;
  }

  try {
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

    const videoSource = new CanvasSource(exportCanvas, {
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

    resetAllVideoStreams();
    await output.start();
    const startedAt = performance.now();
    const frameDur = 1 / fps;
    let pendingEncode: Promise<void> | null = null;

    try {
      for (let frame = 0; frame < totalFrames; frame++) {
        const t = frame * frameDur;
        // Aman dioverlap: CanvasSource.add() mengambil snapshot VideoSample dari exportCanvas
        // secara sinkron sebelum menunggu backpressure encoder, sedangkan syncVideoFramesForState
        // hanya mengunggah frame ke GpuExternalFrameStore.
        await syncVideoFramesForState(engine, state, t, frame === 0);
        if (pendingEncode) {
          await pendingEncode;
          pendingEncode = null;
        }
        engine.render_export_frame(t, outW, outH);
        pendingEncode = videoSource.add(t, frameDur, { keyFrame: frame % (fps * 2) === 0 });

        if (frame === 0 || frame === totalFrames - 1 || frame % 3 === 0) {
          const elapsedSec = Math.max(0.001, (performance.now() - startedAt) / 1000);
          onProgress?.({
            current: frame + 1,
            total: totalFrames,
            percent: Math.min(96, Math.max(1, Math.round(((frame + 1) / totalFrames) * 96))),
            fps: (frame + 1) / elapsedSec,
            stage: "Merender frame...",
          });
        }
      }
      if (pendingEncode) {
        await pendingEncode;
        pendingEncode = null;
      }
    } finally {
      if (pendingEncode) {
        await pendingEncode.catch(() => {});
      }
    }
    videoSource.close();

    if (audioSource && typeof OfflineAudioContext !== "undefined") {
      onProgress?.({
        current: totalFrames,
        total: totalFrames,
        percent: 97,
        stage: "Memproses audio...",
      });
      const rendered = await renderMixedExportAudio(state, duration);
      await audioSource.add(rendered);
      audioSource.close();
    }

    await output.finalize();
    if (!target.buffer) {
      throw new Error("Gagal menghasilkan berkas video.");
    }
    const finalName = targetFilename.endsWith(format.fileExtension)
      ? targetFilename
      : `${targetFilename.replace(/\.[^.]+$/, "")}${format.fileExtension}`;
    downloadBrowserBlob(new Blob([target.buffer], { type: format.mimeType }), finalName);

    onProgress?.({
      current: totalFrames,
      total: totalFrames,
      percent: 100,
      stage: "Selesai",
    });
    return finalName;
  } finally {
    resetAllVideoStreams();
    if (usingOffscreenCanvas) {
      engine.detach_export_canvas?.();
      // Re-sync viewport video frame at current playhead so viewport stays accurate on next edit
      void syncVideoFramesForState(engine, state, state.clock.time, true).catch(() => {});
    } else {
      canvas.width = Math.max(1, prevW);
      canvas.height = Math.max(1, prevH);
      engine.resize_surface(canvas.width, canvas.height);
      try {
        await syncVideoFramesForState(engine, state, state.clock.time, true);
        engine.present_frame(
          1,
          layoutRect.dpr,
          0,
          0,
          layoutRect.width,
          layoutRect.height,
          layoutRect.visible,
          true
        );
      } catch {
        // Ignore post-export repaint error
      }
    }
  }
}

/**
 * Zero-CPU WebGPU still image export (PNG / JPEG / WebP); delegates SVG to vector serializer.
 */
async function exportZeroCpuWebGpuImage(
  engine: RawRonaWasmEngine,
  canvas: HTMLCanvasElement,
  state: StudioState,
  targetFilename: string,
  options: ImageExportOptions
): Promise<string> {
  if (options.format === "svg") {
    return exportWebImage(state, targetFilename, options);
  }

  const scale = Math.max(0.25, Math.min(4, options.scale ?? 1));
  const outW = Math.max(2, Math.round(state.scene.width * scale));
  const outH = Math.max(2, Math.round(state.scene.height * scale));
  const mime =
    options.format === "jpeg"
      ? "image/jpeg"
      : options.format === "webp"
        ? "image/webp"
        : "image/png";
  const ext = options.format === "jpeg" ? ".jpg" : `.${options.format}`;
  const quality =
    options.format === "png" ? undefined : Math.max(0.1, Math.min(1, (options.quality ?? 92) / 100));

  let exportCanvas = canvas;
  let usingOffscreenCanvas = false;
  if (typeof engine.attach_export_canvas === "function") {
    const detached = document.createElement("canvas");
    detached.width = outW;
    detached.height = outH;
    try {
      engine.attach_export_canvas(detached, outW, outH);
      exportCanvas = detached;
      usingOffscreenCanvas = true;
    } catch {
      usingOffscreenCanvas = false;
    }
  }

  const prevW = canvas.width;
  const prevH = canvas.height;
  if (!usingOffscreenCanvas) {
    canvas.width = outW;
    canvas.height = outH;
  }

  try {
    await syncVideoFramesForState(engine, state, state.clock.time, true);
    engine.render_export_frame(state.clock.time, outW, outH);
    const blob = await new Promise<Blob | null>((resolve) =>
      exportCanvas.toBlob(resolve, mime, quality)
    );
    if (!blob) {
      throw new Error("Gagal menangkap frame WebGPU ke gambar.");
    }
    const finalName = targetFilename.toLowerCase().endsWith(ext)
      ? targetFilename
      : `${targetFilename.replace(/\.[^.]+$/, "")}${ext}`;
    downloadBrowserBlob(blob, finalName);
    return finalName;
  } finally {
    if (usingOffscreenCanvas) {
      engine.detach_export_canvas?.();
    } else {
      canvas.width = Math.max(1, prevW);
      canvas.height = Math.max(1, prevH);
      engine.resize_surface(canvas.width, canvas.height);
      try {
        engine.present_frame(
          1,
          layoutRect.dpr,
          0,
          0,
          layoutRect.width,
          layoutRect.height,
          layoutRect.visible,
          true
        );
      } catch {
        // Ignore post-export repaint error
      }
    }
  }
}

/**
 * Boots the pure `rona-wasm` WebGPU engine onto the provided HTML `<canvas>` element.
 * Returns `ViewportBackendInfo` if `rona-wasm` is compiled and WebGPU initialized,
 * or `null` if `wasm-pkg` has not been built yet.
 */
let preloadedWasmModulePromise: Promise<RawRonaWasmModule | null> | null = null;

/**
 * Downloads and compiles the bundled `rona-wasm` binary once in the background.
 * Safe to call early (e.g. while on LauncherView) and awaited again when ViewportStage mounts.
 */
export function preloadWasmEngine(): Promise<RawRonaWasmModule | null> {
  if (preloadedWasmModulePromise) return preloadedWasmModulePromise;
  const loader = wasmModules["../wasm-pkg/rona_wasm.js"];
  if (!loader) {
    emitWasmBootProgress({ stage: "Ready", percent: 100, done: true });
    return Promise.resolve(null);
  }

  preloadedWasmModulePromise = (async () => {
    emitWasmBootProgress({ stage: "Loading engine module...", percent: 10, done: false });
    const mod = await loader();

    const wasmUrlLoader = wasmBgUrls["../wasm-pkg/rona_wasm_bg.wasm"];
    let wasmBytes: Uint8Array | null = null;
    if (wasmUrlLoader) {
      const wasmUrl = await wasmUrlLoader();
      emitWasmBootProgress({ stage: "Downloading engine...", percent: 16, done: false });
      wasmBytes = await fetchWasmBytesWithProgress(wasmUrl);
    }

    emitWasmBootProgress({ stage: "Compiling WebAssembly...", percent: 72, done: false });
    if (wasmBytes) {
      await mod.default(wasmBytes);
    } else {
      await mod.default();
    }
    emitWasmBootProgress({ stage: "Initializing WebGPU...", percent: 78, done: false });
    return mod;
  })().catch((err) => {
    preloadedWasmModulePromise = null;
    throw err;
  });

  return preloadedWasmModulePromise;
}

export async function mountWebGpuRonaEngine(
  canvas: HTMLCanvasElement
): Promise<ViewportBackendInfo | null> {
  if (!wasmModules["../wasm-pkg/rona_wasm.js"]) {
    emitWasmBootProgress({ stage: "Ready", percent: 100, done: true });
    return null;
  }

  try {
    const mod = await preloadWasmEngine();
    if (!mod) {
      emitWasmBootProgress({ stage: "Ready", percent: 100, done: true });
      return null;
    }

    const dpr = Math.max(1, window.devicePixelRatio || 1);
    const w = Math.max(1, Math.round((canvas.clientWidth || 960) * dpr));
    const h = Math.max(1, Math.round((canvas.clientHeight || 600) * dpr));
    canvas.width = w;
    canvas.height = h;

    emitWasmBootProgress({ stage: "Initializing WebGPU...", percent: 82, done: false });
    const engine = await mod.RonaWasmEngine.create(canvas, w, h);
    const preferredMode = getPreferredWebEditorMode();
    if (preferredMode !== "forma") {
      engine.invoke_json("set_active_editor", JSON.stringify({ mode: preferredMode }));
    }
    activeEngine = engine;
    activeCanvas = canvas;
    lastKnownState = null;
    layoutRect = {
      x: 0,
      y: 0,
      width: canvas.clientWidth || 960,
      height: canvas.clientHeight || 600,
      dpr,
      visible: true,
    };

    const backendInfo: ViewportBackendInfo = {
      native_gpu: true,
      adapter: engine.adapter_name(),
      backend: `webgpu (${engine.backend_name()})`,
      error: null,
    };

    const adapter: WasmStudioEngineAdapter = {
      async invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
        if (cmd === "remove_media_asset" && typeof args?.assetId === "string") {
          const entry = webVideoSinks.get(args.assetId);
          if (entry) {
            resetVideoStream(entry);
            entry.input.dispose();
            webVideoSinks.delete(args.assetId);
          }
          unregisterWebAudioAssetFile(args.assetId);
        }
        if (cmd === "set_active_editor" || cmd === "reset_demo_scene") {
          webAudioPreview.stop();
        }
        if (cmd === "send_input" && args?.input) {
          const inp = args.input as ViewportInput;
          if (inp.type === "set_playing" && inp.playing) {
            webAudioPreview.unlockFromUserGesture();
            lastWebTickMs = performance.now();
          } else if (inp.type === "set_playing" || inp.type === "seek") {
            lastWebTickMs = 0;
          }
        }

        if (cmd === "tick_and_present") {
          const nowMs = performance.now();
          const dtSecs =
            lastWebTickMs > 0
              ? Math.min(0.05, Math.max(0.001, (nowMs - lastWebTickMs) / 1000))
              : 1 / 60;
          lastWebTickMs = nowMs;

          const tickJson = engine.invoke_json("tick_playback", JSON.stringify({ dtSecs }));
          const tickRes = JSON.parse(tickJson) as PlaybackTickResult;
          if (!lastKnownState) {
            try {
              lastKnownState = JSON.parse(engine.invoke_json("get_state", "{}")) as StudioState;
            } catch {
              lastKnownState = null;
            }
          }
          let meta: {
            frame_idx: number;
            revision: number;
            fps: number;
            width: number;
            height: number;
            ram_ranges: [number, number][];
          } | null = null;
          try {
            if (engine.playback_cache_meta_json) {
              meta = JSON.parse(engine.playback_cache_meta_json()) as typeof meta;
            }
          } catch {
            meta = null;
          }
          if (meta) {
            webHybridFrameCache.syncKey(meta.revision, meta.width, meta.height);
          }

          let cacheHit = Boolean(engine.is_frame_cached?.());
          if (!cacheHit && meta && engine.upload_cached_frame_rgba) {
            if (webHybridFrameCache.hasFrame(meta.frame_idx, meta.revision, meta.width, meta.height)) {
              const rgba = await webHybridFrameCache.tryHydrateRgba(
                meta.frame_idx,
                meta.revision,
                meta.width,
                meta.height
              );
              if (rgba) {
                cacheHit = engine.upload_cached_frame_rgba(
                  meta.frame_idx,
                  meta.revision,
                  meta.width,
                  meta.height,
                  rgba
                );
              }
            }
          }

          let wasBuffering = false;
          if (lastKnownState) {
            lastKnownState.clock.time = tickRes.time;
            lastKnownState.clock.is_playing = tickRes.is_playing;
            if (!cacheHit) {
              let bufferTimer: number | null = window.setTimeout(() => {
                wasBuffering = true;
                playbackClockStore.update({ isBuffering: true });
              }, 110);
              try {
                const uploaded = await syncVideoFramesForState(engine, lastKnownState, tickRes.time);
                if (uploaded) {
                  tickRes.needs_render = true;
                }
              } finally {
                if (bufferTimer !== null) {
                  window.clearTimeout(bufferTimer);
                  bufferTimer = null;
                }
                if (wasBuffering) {
                  playbackClockStore.update({ isBuffering: false });
                }
              }
            }
            webAudioPreview.sync(lastKnownState, { explicitSeek: false, isTick: true });
          }

          const scale = typeof args?.scale === "number" ? args.scale : 1;
          engine.present_frame(
            scale,
            layoutRect.dpr,
            0,
            0,
            layoutRect.width,
            layoutRect.height,
            layoutRect.visible,
            false,
            false
          );

          // Keep WebGPU playback strictly GPU-resident (avoid synchronous drawImage(webgpuCanvas) flush stalls).

          let vramRanges: [number, number][] = [];
          try {
            if (engine.ram_cache_ranges_json) {
              vramRanges = JSON.parse(engine.ram_cache_ranges_json()) as [number, number][];
            }
          } catch {
            vramRanges = [];
          }
          const ramRanges = meta
            ? webHybridFrameCache.getRamRanges(meta.fps, meta.revision)
            : [];
          const diskRanges = meta
            ? webHybridFrameCache.getDiskRanges(meta.fps, meta.revision)
            : [];
          tickRes.is_buffering = false;
          tickRes.cached_ranges = mergeCacheTimeRanges(vramRanges, ramRanges);
          tickRes.disk_cached_ranges = diskRanges;
          return tickRes as unknown as T;
        }

        const resJson = engine.invoke_json(cmd, JSON.stringify(args ?? {}));
        const parsed = JSON.parse(resJson) as T;

        if (cmd === "tick_playback") {
          const tickRes = parsed as unknown as PlaybackTickResult;
          if (!lastKnownState) {
            try {
              lastKnownState = JSON.parse(engine.invoke_json("get_state", "{}")) as StudioState;
            } catch {
              lastKnownState = null;
            }
          }
          if (lastKnownState) {
            lastKnownState.clock.time = tickRes.time;
            lastKnownState.clock.is_playing = tickRes.is_playing;
            webAudioPreview.sync(lastKnownState, { isTick: true });
            const uploaded = await syncVideoFramesForState(engine, lastKnownState, tickRes.time);
            if (uploaded) {
              tickRes.needs_render = true;
            }
          }
        } else if (cmd === "send_input" && args?.input) {
          const inp = args.input as ViewportInput;
          const payload = parsed as unknown as { events: unknown[]; state: StudioState };
          if (payload?.state) {
            lastKnownState = payload.state;
            webAudioPreview.sync(payload.state, {
              explicitSeek: inp.type === "seek",
              isTick: inp.type === "tick",
            });
            if (inp.type === "seek" || inp.type === "tick") {
              const uploaded = await syncVideoFramesForState(
                engine,
                payload.state,
                payload.state.clock.time
              );
              if (uploaded) {
                payload.state.needs_render = true;
              }
            }
          }
        } else if (cmd === "remove_media_asset" && typeof args?.assetId === "string") {
          const prevUrl = createdAssetUrls.get(args.assetId);
          if (prevUrl) {
            URL.revokeObjectURL(prevUrl);
            createdAssetUrls.delete(args.assetId);
          }
        }
        if (
          parsed &&
          typeof parsed === "object" &&
          "clock" in (parsed as Record<string, unknown>) &&
          "layers" in (parsed as Record<string, unknown>)
        ) {
          lastKnownState = parsed as unknown as StudioState;
          // Sinkronkan juga perubahan parameter audio live (volume, mute, pan, split, undo/redo)
          webAudioPreview.sync(lastKnownState);
        }
        return parsed;
      },
      renderFrame(): Promise<ArrayBuffer> {
        // Zero-CPU WebGPU mode presents directly to <canvas> surface via presentNativeFrame
        return Promise.resolve(new ArrayBuffer(0));
      },
      renderPackagePreview: (() => {
        let previewWebGpuCanvas: HTMLCanvasElement | null = null;
        let preview2dCanvas: HTMLCanvasElement | null = null;
        let preview2dCtx: CanvasRenderingContext2D | null = null;
        let previewAttached = false;
        let queue: Promise<Uint8Array | null> = Promise.resolve(null);

        return (
          kind: string,
          id: string,
          progress: number,
          width: number,
          height: number
        ): Promise<Uint8Array | null> => {
          const w = Math.max(32, Math.min(320, Math.round(width || 120)));
          const h = Math.max(24, Math.min(240, Math.round(height || 76)));
          const run = async (): Promise<Uint8Array | null> => {
            if (
              typeof engine.attach_preview_canvas !== "function" ||
              typeof engine.render_package_preview_to_canvas !== "function"
            ) {
              return null;
            }
            if (!previewWebGpuCanvas) {
              previewWebGpuCanvas = document.createElement("canvas");
              previewWebGpuCanvas.width = w;
              previewWebGpuCanvas.height = h;
            }
            if (!previewAttached) {
              engine.attach_preview_canvas(previewWebGpuCanvas, w, h);
              previewAttached = true;
            }
            if (previewWebGpuCanvas.width !== w || previewWebGpuCanvas.height !== h) {
              previewWebGpuCanvas.width = w;
              previewWebGpuCanvas.height = h;
            }
            engine.render_package_preview_to_canvas(kind, id, progress, w, h);
            if (!preview2dCanvas) {
              preview2dCanvas = document.createElement("canvas");
              preview2dCtx = preview2dCanvas.getContext("2d", { willReadFrequently: true });
            }
            if (!preview2dCtx) return null;
            if (preview2dCanvas.width !== w || preview2dCanvas.height !== h) {
              preview2dCanvas.width = w;
              preview2dCanvas.height = h;
            }
            preview2dCtx.clearRect(0, 0, w, h);
            preview2dCtx.drawImage(previewWebGpuCanvas, 0, 0, w, h);
            const img = preview2dCtx.getImageData(0, 0, w, h);
            return new Uint8Array(img.data.buffer);
          };
          const next = queue.then(run, run);
          queue = next.catch(() => null);
          return next;
        };
      })(),

      getViewportBackend(): Promise<ViewportBackendInfo> {
        return Promise.resolve(backendInfo);
      },
      setViewportSurfaceLayout(
        x: number,
        y: number,
        width: number,
        height: number,
        nextDpr: number,
        visible: boolean
      ): Promise<boolean> {
        layoutRect = { x, y, width, height, dpr: Math.max(1, nextDpr), visible };
        const pw = Math.max(1, Math.round(width * layoutRect.dpr));
        const ph = Math.max(1, Math.round(height * layoutRect.dpr));
        if (canvas.width !== pw || canvas.height !== ph) {
          canvas.width = pw;
          canvas.height = ph;
          engine.resize_surface(pw, ph);
        }
        return Promise.resolve(true);
      },
      presentNativeFrame(scale = 1, force = false, deferRerender = false): Promise<boolean> {
        const ok = engine.present_frame(
          scale,
          layoutRect.dpr,
          0,
          0,
          layoutRect.width,
          layoutRect.height,
          layoutRect.visible,
          force,
          deferRerender
        );
        return Promise.resolve(ok);
      },
      importBrowserMedia(files: File[], addToTimeline: boolean): Promise<StudioState> {
        return importBrowserMediaToWasm(engine, files, addToTimeline);
      },
      exportVideo(
        state: StudioState,
        path: string,
        options: VideoExportOptions,
        onProgress?: (p: ExportProgress) => void
      ): Promise<string> {
        return exportZeroCpuWebGpuVideo(engine, canvas, state, path, options, onProgress);
      },
      exportImage(
        state: StudioState,
        path: string,
        options: ImageExportOptions
      ): Promise<string> {
        return exportZeroCpuWebGpuImage(engine, canvas, state, path, options);
      },
    };

    registerWasmStudioEngine(adapter);
    emitWasmBootProgress({ stage: "Loading workspace...", percent: 93, done: false });
    const offlinePackages = collectOfflineBuiltinPackages();
    if (offlinePackages.length > 0) {
      await adapter.invoke("register_package_files", { files: offlinePackages }).catch(() => {});
    }
    emitWasmBootProgress({ stage: "Ready", percent: 100, done: true });
    return backendInfo;
  } catch (err) {
    console.warn("[Evetry Studio] WebGPU rona-wasm init failed:", err);
    emitWasmBootProgress({
      stage: "Fallback mode",
      percent: 100,
      done: true,
      failed: true,
      message: String(err),
    });
    return null;
  }
}

export function getActiveWebGpuCanvas(): HTMLCanvasElement | null {
  return activeCanvas;
}
