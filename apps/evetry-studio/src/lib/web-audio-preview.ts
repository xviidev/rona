import type { LayerSummary, StudioState } from "./rona-types";

/**
 * Mesin audio preview *real-time* berbasis Web Audio API untuk Evetry Studio Web (WASM & fallback Web),
 * plus helper mixer *offline* (`OfflineAudioContext`) untuk ekspor video/WAV.
 *
 * Arsitektur:
 * - Satu registri berkas sumber (`registerWebAudioAssetFile` / `unregisterWebAudioAssetFile`) dan
 *   satu cache `AudioBuffer` hasil `decodeAudioData` (48 kHz) agar live preview & ekspor berbagi dekode.
 * - `WebAudioPreviewEngine.sync(state, opts)` menjaga satu sesi `AudioContext` aktif, menjadwalkan
 *   `AudioBufferSourceNode` + `GainNode` (volume & fade in/out) + `StereoPannerNode` untuk semua klip
 *   audio/video yang terdengar mulai dari posisi playhead saat ini, serta otomatis melakukan *resync*
 *   saat play/pause, seek, loop wrap-around, drift > 0.35 dtk, atau perubahan parameter klip.
 */

const SAMPLE_RATE = 48000;

const assetFiles = new Map<string, File>();
const decodedBufferCache = new Map<string, AudioBuffer | null>();
const inflightDecodes = new Map<string, Promise<AudioBuffer | null>>();

export function registerWebAudioAssetFile(assetId: string, file: File): void {
  assetFiles.set(assetId, file);
  decodedBufferCache.delete(assetId);
  inflightDecodes.delete(assetId);
  // Pre-decode secara asinkron di latar belakang agar saat tombol Play ditekan tidak ada jeda pertama.
  void ensureDecodedAudioBuffer(assetId);
}

export function unregisterWebAudioAssetFile(assetId: string): void {
  assetFiles.delete(assetId);
  decodedBufferCache.delete(assetId);
  inflightDecodes.delete(assetId);
}

export function getWebAudioAssetFile(assetId: string): File | null {
  return assetFiles.get(assetId) ?? null;
}

function getDecodeContext(): BaseAudioContext | null {
  if (typeof OfflineAudioContext !== "undefined") {
    return new OfflineAudioContext(2, 128, SAMPLE_RATE);
  }
  const Ctor = getAudioContextCtor();
  return Ctor ? new Ctor() : null;
}

function getAudioContextCtor(): (typeof AudioContext) | null {
  if (typeof window === "undefined") return null;
  return (
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext ??
    null
  );
}

export async function ensureDecodedAudioBuffer(assetId: string): Promise<AudioBuffer | null> {
  if (decodedBufferCache.has(assetId)) {
    return decodedBufferCache.get(assetId) ?? null;
  }
  const existing = inflightDecodes.get(assetId);
  if (existing) return existing;

  const file = assetFiles.get(assetId);
  if (!file) return null;

  const job = (async (): Promise<AudioBuffer | null> => {
    const ctx = getDecodeContext();
    if (!ctx) return null;
    try {
      const arrayBuf = await file.arrayBuffer();
      const buf = await ctx.decodeAudioData(arrayBuf.slice(0));
      decodedBufferCache.set(assetId, buf);
      return buf;
    } catch {
      // Klip video tanpa trek audio atau codec audio yang tidak didukung browser.
      decodedBufferCache.set(assetId, null);
      return null;
    } finally {
      inflightDecodes.delete(assetId);
      if ("close" in ctx && typeof (ctx as AudioContext).close === "function") {
        void (ctx as AudioContext).close().catch(() => {});
      }
    }
  })();

  inflightDecodes.set(assetId, job);
  return job;
}

export function collectAudibleLayers(layers: LayerSummary[], out: LayerSummary[]): void {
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

function buildAudibleSignature(layers: LayerSummary[], sceneDuration: number): string {
  const parts: string[] = [`dur:${sceneDuration.toFixed(3)}`];
  for (const l of layers) {
    parts.push(
      [
        l.id,
        l.asset_id ?? "",
        (l.start ?? 0).toFixed(3),
        (l.duration ?? -1).toFixed(3),
        (l.in_point ?? 0).toFixed(3),
        (l.media_speed ?? l.video_speed ?? 1).toFixed(3),
        l.video_loop ? "1" : "0",
        (l.audio_volume ?? 1).toFixed(3),
        (l.audio_pan ?? 0).toFixed(3),
        (l.audio_fade_in ?? 0).toFixed(3),
        (l.audio_fade_out ?? 0).toFixed(3),
      ].join(":")
    );
  }
  return parts.join("|");
}

function scheduleClipOnContext(
  ctx: BaseAudioContext,
  destination: AudioNode,
  layer: LayerSummary,
  audioBuf: AudioBuffer,
  sceneDuration: number,
  playheadSec: number,
  baseCtxTime: number
): AudioBufferSourceNode | null {
  if (audioBuf.duration <= 0.001) return null;

  const clipStart = Math.max(0, layer.start ?? 0);
  if (clipStart >= sceneDuration) return null;
  const speed = Math.max(0.1, Math.min(8, layer.media_speed ?? layer.video_speed ?? 1));
  const rawDur = layer.duration ?? audioBuf.duration / speed;
  const clipDur = Math.max(0.01, Math.min(sceneDuration - clipStart, rawDur));
  const clipEnd = clipStart + clipDur;

  if (playheadSec >= clipEnd - 0.002) return null;

  const inPoint = Math.max(0, Math.min(audioBuf.duration - 0.005, layer.in_point ?? 0));
  const loop = Boolean(layer.video_loop);
  const vol = Math.max(0, Math.min(2, layer.audio_volume ?? 1));
  const pan = Math.max(-1, Math.min(1, layer.audio_pan ?? 0));
  const fadeIn = Math.max(0, Math.min(clipDur * 0.5, layer.audio_fade_in ?? 0));
  const fadeOut = Math.max(0, Math.min(clipDur * 0.5, layer.audio_fade_out ?? 0));
  const fadeInEnd = clipStart + fadeIn;
  const fadeOutStart = Math.max(fadeInEnd, clipEnd - fadeOut);

  const effectiveTimelineStart = Math.max(clipStart, playheadSec);
  const elapsedInClip = effectiveTimelineStart - clipStart;
  let mediaOffset = inPoint + elapsedInClip * speed;
  if (loop) {
    mediaOffset = mediaOffset % audioBuf.duration;
  } else if (mediaOffset >= audioBuf.duration - 0.002) {
    return null;
  }

  const whenStart = baseCtxTime + Math.max(0, clipStart - playheadSec);
  const remainingTimelineDur = clipEnd - effectiveTimelineStart;
  const whenEnd = whenStart + remainingTimelineDur;

  const src = ctx.createBufferSource();
  src.buffer = audioBuf;
  src.playbackRate.value = speed;
  src.loop = loop;

  const gain = ctx.createGain();
  // Jadwalkan kurva amplop gain akurat termasuk ketika playback dimulai di tengah fade-in / fade-out.
  const gainAt = (timelineT: number): number => {
    let g = vol;
    if (fadeIn > 0.005 && timelineT < fadeInEnd) {
      g = Math.min(g, vol * Math.max(0, (timelineT - clipStart) / fadeIn));
    }
    if (fadeOut > 0.005 && timelineT > fadeOutStart) {
      g = Math.min(g, vol * Math.max(0, (clipEnd - timelineT) / fadeOut));
    }
    return Math.max(0, g);
  };

  gain.gain.setValueAtTime(gainAt(effectiveTimelineStart), whenStart);
  if (fadeIn > 0.005 && effectiveTimelineStart < fadeInEnd) {
    const tFadeInDone = baseCtxTime + (fadeInEnd - playheadSec);
    gain.gain.linearRampToValueAtTime(gainAt(fadeInEnd), tFadeInDone);
  }
  if (fadeOut > 0.005 && clipEnd > effectiveTimelineStart) {
    if (effectiveTimelineStart < fadeOutStart) {
      const tFadeOutBegin = baseCtxTime + (fadeOutStart - playheadSec);
      gain.gain.setValueAtTime(vol, tFadeOutBegin);
    }
    gain.gain.linearRampToValueAtTime(0, whenEnd);
  }

  if (Math.abs(pan) > 0.005 && typeof ctx.createStereoPanner === "function") {
    const panner = ctx.createStereoPanner();
    panner.pan.setValueAtTime(pan, whenStart);
    src.connect(gain);
    gain.connect(panner);
    panner.connect(destination);
  } else {
    src.connect(gain);
    gain.connect(destination);
  }

  src.start(whenStart, mediaOffset);
  try {
    src.stop(whenEnd);
  } catch {
    // Abaikan jika buffer berhenti alami sebelum whenEnd
  }
  return src;
}

/**
 * Mixer audio *offline* untuk ekspor video (MP4/MOV/WebM) dan ekspor WAV mixdown di browser.
 */
export async function renderMixedWebExportAudio(
  state: StudioState,
  duration: number
): Promise<AudioBuffer> {
  const totalFrames = Math.max(1, Math.ceil(duration * SAMPLE_RATE));
  const offline = new OfflineAudioContext(2, totalFrames, SAMPLE_RATE);

  const audibleLayers: LayerSummary[] = [];
  collectAudibleLayers(state.layers, audibleLayers);
  if (audibleLayers.length === 0) {
    return offline.startRendering();
  }

  const uniqueAssets = new Set<string>();
  for (const l of audibleLayers) {
    if (l.asset_id) uniqueAssets.add(l.asset_id);
  }
  await Promise.all(Array.from(uniqueAssets, (aid) => ensureDecodedAudioBuffer(aid)));

  for (const layer of audibleLayers) {
    if (!layer.asset_id) continue;
    const buf = decodedBufferCache.get(layer.asset_id);
    if (!buf) continue;
    scheduleClipOnContext(offline, offline.destination, layer, buf, duration, 0, 0);
  }

  return offline.startRendering();
}

interface ActiveSourceHandle {
  source: AudioBufferSourceNode;
}

class WebAudioPreviewEngine {
  private ctx: AudioContext | null = null;
  private masterGain: GainNode | null = null;
  private activeSources: ActiveSourceHandle[] = [];
  private wasPlaying = false;
  private anchorPlayheadSec = 0;
  private anchorCtxTime = 0;
  private lastPlayheadSec = 0;
  private lastSignature = "";
  private scheduleSeq = 0;

  private ensureContext(): AudioContext | null {
    if (this.ctx && this.ctx.state !== "closed") {
      return this.ctx;
    }
    const Ctor = getAudioContextCtor();
    if (!Ctor) return null;
    try {
      const ctx = new Ctor({ latencyHint: "interactive" });
      const master = ctx.createGain();
      master.gain.value = 1;
      master.connect(ctx.destination);
      this.ctx = ctx;
      this.masterGain = master;
      return ctx;
    } catch {
      return null;
    }
  }

  /**
   * Dipanggil sinkron di dalam handler input pengguna (`set_playing: true`) supaya
   * kebijakan *autoplay* browser membuka `AudioContext` sebelum await WASM apa pun.
   */
  unlockFromUserGesture(): void {
    const ctx = this.ensureContext();
    if (ctx && ctx.state === "suspended") {
      void ctx.resume().catch(() => {});
    }
  }

  stop(): void {
    this.scheduleSeq += 1;
    this.wasPlaying = false;
    this.stopActiveSources();
  }

  private stopActiveSources(): void {
    if (this.activeSources.length === 0) return;
    const list = this.activeSources.splice(0);
    for (const item of list) {
      try {
        item.source.stop();
      } catch {
        // Node mungkin sudah selesai diputar
      }
      try {
        item.source.disconnect();
      } catch {
        // Ignore disconnect error
      }
    }
  }

  /**
   * Menyelaraskan pemutaran Web Audio dengan snapshot `StudioState` terbaru.
   */
  sync(state: StudioState, opts?: { explicitSeek?: boolean; isTick?: boolean }): void {
    const isPlaying = Boolean(state.clock.is_playing);
    const playhead = Math.max(0, state.clock.time || 0);

    if (!isPlaying) {
      if (this.wasPlaying || this.activeSources.length > 0) {
        this.stop();
      }
      this.lastPlayheadSec = playhead;
      return;
    }

    const sceneDur = Math.max(0.1, state.clock.duration || state.scene.duration || 5);
    const audible: LayerSummary[] = [];
    collectAudibleLayers(state.layers, audible);

    if (audible.length === 0) {
      if (this.activeSources.length > 0) {
        this.stopActiveSources();
      }
      this.wasPlaying = true;
      this.lastPlayheadSec = playhead;
      this.lastSignature = "";
      return;
    }

    const ctx = this.ensureContext();
    if (!ctx || !this.masterGain) return;
    if (ctx.state === "suspended") {
      void ctx.resume().catch(() => {});
    }

    const expectedAudioTime = this.wasPlaying
      ? this.anchorPlayheadSec + Math.max(0, ctx.currentTime - this.anchorCtxTime)
      : playhead;

    const wrappedBackward = playhead < this.lastPlayheadSec - 0.04;
    const drifted = this.wasPlaying && Math.abs(playhead - expectedAudioTime) > 0.35;
    const sig = opts?.isTick && this.wasPlaying
      ? this.lastSignature
      : buildAudibleSignature(audible, sceneDur);
    const sigChanged = sig !== this.lastSignature;

    const needsReschedule =
      !this.wasPlaying ||
      Boolean(opts?.explicitSeek) ||
      wrappedBackward ||
      drifted ||
      sigChanged;

    this.lastPlayheadSec = playhead;

    if (!needsReschedule) {
      return;
    }

    this.wasPlaying = true;
    this.lastSignature = sig;
    this.reschedule(ctx, this.masterGain, audible, sceneDur, playhead);
  }

  private reschedule(
    ctx: AudioContext,
    destination: AudioNode,
    audible: LayerSummary[],
    sceneDur: number,
    playheadAtCall: number
  ): void {
    this.stopActiveSources();
    const seq = ++this.scheduleSeq;
    const wallAtCall = performance.now();

    const missingAssets: string[] = [];
    for (const l of audible) {
      if (l.asset_id && !decodedBufferCache.has(l.asset_id)) {
        missingAssets.push(l.asset_id);
      }
    }

    const runSchedule = (advanceSec: number) => {
      if (seq !== this.scheduleSeq || !this.wasPlaying) return;
      const effectivePlayhead = Math.min(sceneDur, playheadAtCall + advanceSec);
      const baseCtxTime = ctx.currentTime;
      this.anchorPlayheadSec = effectivePlayhead;
      this.anchorCtxTime = baseCtxTime;

      for (const layer of audible) {
        if (!layer.asset_id) continue;
        const buf = decodedBufferCache.get(layer.asset_id);
        if (!buf) continue;
        const src = scheduleClipOnContext(
          ctx,
          destination,
          layer,
          buf,
          sceneDur,
          effectivePlayhead,
          baseCtxTime
        );
        if (src) {
          this.activeSources.push({ source: src });
        }
      }
    };

    if (missingAssets.length === 0) {
      runSchedule(0);
      return;
    }

    const unique = Array.from(new Set(missingAssets));
    void Promise.all(unique.map((id) => ensureDecodedAudioBuffer(id))).then(() => {
      const elapsedSec = Math.max(0, (performance.now() - wallAtCall) / 1000);
      runSchedule(elapsedSec);
    });
  }
}

export const webAudioPreview = new WebAudioPreviewEngine();
