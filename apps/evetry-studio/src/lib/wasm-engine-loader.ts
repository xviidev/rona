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
  getFirstEncodableVideoCodec,
} from "mediabunny";
import { downloadBrowserBlob } from "./platform";
import type {
  ExportProgress,
  ImageExportOptions,
  LayerSummary,
  MediaItem,
  StudioState,
  VideoExportOptions,
  VideoQualityPreset,
  ViewportBackendInfo,
  ViewportInput,
} from "./rona-types";
import { exportWebImage, probeWebMediaWithMediabunny } from "./web-media-backend";
import { getPreferredWebEditorMode, registerWasmStudioEngine, type WasmStudioEngineAdapter } from "./web-studio-runtime";
import { collectOfflineBuiltinPackages } from "../packages/loader";

/** Raw wasm-bindgen handle exported by `crates/rona-wasm`. */
interface RawRonaWasmModule {
  default: () => Promise<unknown>;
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
    force: boolean
  ): boolean;
  attach_export_canvas?(canvas: HTMLCanvasElement, width: number, height: number): void;
  detach_export_canvas?(): void;
  render_export_frame(time_secs: number, out_w: number, out_h: number): void;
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

// Optional Vite glob: resolves automatically once `bun run build:wasm` emits `src/wasm-pkg/rona_wasm.js`
// without breaking TypeScript or Vite builds when the wasm-pkg folder hasn't been built yet.
const wasmModules = import.meta.glob<RawRonaWasmModule>("../wasm-pkg/rona_wasm.js");

let activeEngine: RawRonaWasmEngine | null = null;
let activeCanvas: HTMLCanvasElement | null = null;
let layoutRect = { x: 0, y: 0, width: 960, height: 600, dpr: 1, visible: true };
const webVideoSinks = new Map<string, WebVideoSinkEntry>();
const webAudioFiles = new Map<string, File>();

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

function collectAudibleLayers(layers: LayerSummary[], out: LayerSummary[]): void {
  for (const l of layers) {
    if (!l.visible) continue;
    if (
      (l.kind === "audio" || l.kind === "video") &&
      l.asset_id &&
      !l.audio_muted &&
      (l.audio_volume ?? 1) > 0.001
    ) {
      out.push(l);
    }
    if (l.children?.length) {
      collectAudibleLayers(l.children, out);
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
  const sampleRate = 48000;
  const totalFrames = Math.max(1, Math.ceil(duration * sampleRate));
  const offline = new OfflineAudioContext(2, totalFrames, sampleRate);

  const audibleLayers: LayerSummary[] = [];
  collectAudibleLayers(state.layers, audibleLayers);
  if (audibleLayers.length === 0) {
    return offline.startRendering();
  }

  const decodedCache = new Map<string, AudioBuffer | null>();
  for (const layer of audibleLayers) {
    const assetId = layer.asset_id;
    if (!assetId || decodedCache.has(assetId)) continue;
    const file = webAudioFiles.get(assetId) ?? webVideoSinks.get(assetId)?.file ?? null;
    if (!file) {
      decodedCache.set(assetId, null);
      continue;
    }
    try {
      const arrayBuf = await file.arrayBuffer();
      const audioBuf = await offline.decodeAudioData(arrayBuf.slice(0));
      decodedCache.set(assetId, audioBuf);
    } catch {
      // Video clip without an audio stream or unsupported audio codec — skip cleanly.
      decodedCache.set(assetId, null);
    }
  }

  for (const layer of audibleLayers) {
    const assetId = layer.asset_id;
    if (!assetId) continue;
    const audioBuf = decodedCache.get(assetId);
    if (!audioBuf || audioBuf.duration <= 0.001) continue;

    const startSec = Math.max(0, layer.start ?? 0);
    if (startSec >= duration) continue;
    const rawDur = layer.duration ?? audioBuf.duration;
    const clipDur = Math.max(0.01, Math.min(duration - startSec, rawDur));
    const endSec = startSec + clipDur;
    const inPoint = Math.max(0, Math.min(audioBuf.duration - 0.005, layer.in_point ?? 0));
    const speed = Math.max(0.1, Math.min(8, layer.media_speed ?? layer.video_speed ?? 1));
    const vol = Math.max(0, Math.min(2, layer.audio_volume ?? 1));
    const pan = Math.max(-1, Math.min(1, layer.audio_pan ?? 0));
    const fadeIn = Math.max(0, Math.min(clipDur * 0.5, layer.audio_fade_in ?? 0));
    const fadeOut = Math.max(0, Math.min(clipDur * 0.5, layer.audio_fade_out ?? 0));

    const src = offline.createBufferSource();
    src.buffer = audioBuf;
    src.playbackRate.value = speed;
    src.loop = Boolean(layer.video_loop);

    const gain = offline.createGain();
    if (fadeIn > 0.005) {
      gain.gain.setValueAtTime(0, startSec);
      gain.gain.linearRampToValueAtTime(vol, startSec + fadeIn);
    } else {
      gain.gain.setValueAtTime(vol, startSec);
    }
    if (fadeOut > 0.005) {
      const fadeOutStart = Math.max(startSec + fadeIn, endSec - fadeOut);
      gain.gain.setValueAtTime(vol, fadeOutStart);
      gain.gain.linearRampToValueAtTime(0, endSec);
    }

    if (Math.abs(pan) > 0.005 && typeof offline.createStereoPanner === "function") {
      const panner = offline.createStereoPanner();
      panner.pan.setValueAtTime(pan, startSec);
      src.connect(gain);
      gain.connect(panner);
      panner.connect(offline.destination);
    } else {
      src.connect(gain);
      gain.connect(offline.destination);
    }

    src.start(startSec, inPoint);
    try {
      src.stop(endSec);
    } catch {
      // Ignore if clip ends naturally before endSec
    }
  }

  return offline.startRendering();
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
        engine.push_image_bitmap(assetId, bmp);
      } catch (err) {
        console.warn("[Evetry Studio] push_image_bitmap failed:", err);
      }
    } else if (kind === "video") {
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
      webAudioFiles.set(assetId, f);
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
  }

  if (latestState) return latestState;
  return JSON.parse(engine.invoke_json("get_state", "{}")) as StudioState;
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
    throw new Error("Format GIF belum didukung oleh Mediabunny; gunakan MP4, MOV, atau WebM.");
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

    const videoCodec = await getFirstEncodableVideoCodec(format.getSupportedVideoCodecs(), {
      width: outW,
      height: outH,
      bitrate: quality,
    });
    if (!videoCodec) {
      throw new Error(`Codec WebCodecs tidak tersedia untuk ${options.format.toUpperCase()}.`);
    }

    const videoSource = new CanvasSource(exportCanvas, {
      codec: videoCodec,
      bitrate: quality,
      hardwareAcceleration: options.encoder === "cpu" ? "prefer-software" : "prefer-hardware",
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

    const encoderLabel = `WebGPU + Mediabunny · ${videoCodec.toUpperCase()}`;
    resetAllVideoStreams();
    await output.start();
    const startedAt = performance.now();
    const frameDur = 1 / fps;

    for (let frame = 0; frame < totalFrames; frame++) {
      const t = frame * frameDur;
      await syncVideoFramesForState(engine, state, t, frame === 0);
      engine.render_export_frame(t, outW, outH);
      await videoSource.add(t, frameDur, { keyFrame: frame % (fps * 2) === 0 });

      if (frame === 0 || frame === totalFrames - 1 || frame % 3 === 0) {
        const elapsedSec = Math.max(0.001, (performance.now() - startedAt) / 1000);
        onProgress?.({
          current: frame + 1,
          total: totalFrames,
          percent: Math.min(96, Math.max(1, Math.round(((frame + 1) / totalFrames) * 96))),
          fps: (frame + 1) / elapsedSec,
          stage: `Zero-CPU WebGPU encode ${options.format.toUpperCase()}...`,
          encoder: encoderLabel,
        });
      }
    }
    videoSource.close();

    if (audioSource && typeof OfflineAudioContext !== "undefined") {
      onProgress?.({
        current: totalFrames,
        total: totalFrames,
        percent: 97,
        stage: "Mixing audio timeline...",
        encoder: encoderLabel,
      });
      const rendered = await renderMixedExportAudio(state, duration);
      await audioSource.add(rendered);
      audioSource.close();
    }

    await output.finalize();
    if (!target.buffer) {
      throw new Error("Mediabunny tidak menghasilkan buffer output.");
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
      encoder: encoderLabel,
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
export async function mountWebGpuRonaEngine(
  canvas: HTMLCanvasElement
): Promise<ViewportBackendInfo | null> {
  const loader = wasmModules["../wasm-pkg/rona_wasm.js"];
  if (!loader) return null;

  try {
    const mod = await loader();
    await mod.default();

    const dpr = Math.max(1, window.devicePixelRatio || 1);
    const w = Math.max(1, Math.round((canvas.clientWidth || 960) * dpr));
    const h = Math.max(1, Math.round((canvas.clientHeight || 600) * dpr));
    canvas.width = w;
    canvas.height = h;

    const engine = await mod.RonaWasmEngine.create(canvas, w, h);
    const preferredMode = getPreferredWebEditorMode();
    if (preferredMode !== "forma") {
      engine.invoke_json("set_active_editor", JSON.stringify({ mode: preferredMode }));
    }
    activeEngine = engine;
    activeCanvas = canvas;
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
          webAudioFiles.delete(args.assetId);
        }

        const resJson = engine.invoke_json(cmd, JSON.stringify(args ?? {}));
        const parsed = JSON.parse(resJson) as T;

        if (cmd === "send_input" && args?.input) {
          const inp = args.input as ViewportInput;
          if (inp.type === "seek" || inp.type === "tick") {
            const payload = parsed as unknown as { events: unknown[]; state: StudioState };
            if (payload?.state) {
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
        }
        return parsed;
      },
      renderFrame(): Promise<ArrayBuffer> {
        // Zero-CPU WebGPU mode presents directly to <canvas> surface via presentNativeFrame
        return Promise.resolve(new ArrayBuffer(0));
      },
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
      presentNativeFrame(scale = 1, force = false): Promise<boolean> {
        const ok = engine.present_frame(
          scale,
          layoutRect.dpr,
          0,
          0,
          layoutRect.width,
          layoutRect.height,
          layoutRect.visible,
          force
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
    const offlinePackages = collectOfflineBuiltinPackages();
    if (offlinePackages.length > 0) {
      await adapter.invoke("register_package_files", { files: offlinePackages }).catch(() => {});
    }
    return backendInfo;
  } catch (err) {
    console.warn("[Evetry Studio] WebGPU rona-wasm init failed:", err);
    return null;
  }
}

export function getActiveWebGpuCanvas(): HTMLCanvasElement | null {
  return activeCanvas;
}
