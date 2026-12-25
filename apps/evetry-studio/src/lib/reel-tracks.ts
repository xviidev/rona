import type { LayerSummary } from "./rona-types";

export const REEL_TRACK_AUDIO = "reel_track_audio";
export const REEL_TRACK_VIDEO = "reel_track_video";
export const REEL_TRACK_OVERLAY = "reel_track_overlay";

export type ReelTrackRole =
  | typeof REEL_TRACK_AUDIO
  | typeof REEL_TRACK_VIDEO
  | typeof REEL_TRACK_OVERLAY;

export interface ReelTrackBuckets {
  overlay: LayerSummary[];
  video: LayerSummary[];
  audio: LayerSummary[];
}

export interface IndexedLayer {
  layer: LayerSummary;
  parentId: string | null;
  trackRole: ReelTrackRole;
}

export function isReelTrackRole(role?: string | null): role is ReelTrackRole {
  return (
    role === REEL_TRACK_AUDIO ||
    role === REEL_TRACK_VIDEO ||
    role === REEL_TRACK_OVERLAY
  );
}

/**
 * Deteksi apakah sebuah node adalah grup pembungkus track legacy
 * (dari proyek lama sebelum migrasi ke sistem `role` langsung di node).
 */
export function isLegacyTrackGroup(layer: LayerSummary): boolean {
  return layer.kind.toLowerCase() === "group" && isReelTrackRole(layer.role);
}

/**
 * Menentukan role track default untuk node baru berdasarkan `kind` dan flag `preferOverlay`.
 */
export function resolveDefaultTrackRole(
  kind: string,
  preferOverlay = false
): ReelTrackRole {
  const k = kind.toLowerCase();
  if (k === "audio") return REEL_TRACK_AUDIO;
  if (k === "transition") return REEL_TRACK_VIDEO;
  if (k === "video" || k === "image") {
    return preferOverlay ? REEL_TRACK_OVERLAY : REEL_TRACK_VIDEO;
  }
  return REEL_TRACK_OVERLAY;
}

/**
 * Menentukan role track aktif sebuah node (prioritas `node.role`, fallback dari `node.kind`).
 */
export function resolveNodeTrackRole(layer: LayerSummary): ReelTrackRole {
  if (isReelTrackRole(layer.role)) {
    return layer.role;
  }
  return resolveDefaultTrackRole(layer.kind, false);
}

/**
 * Mempartisi daftar layer root menjadi 3 sekat visual Reel (Overlay Z2, Video Utama Z1, Audio Z0)
 * berdasarkan `role` / `kind` tanpa memerlukan 3 Group pembungkus palsu.
 * Tetap kompatibel jika membuka proyek lama yang masih memiliki grup pembungkus `reel_track_*`.
 */
export function partitionReelLayers(layers: LayerSummary[]): ReelTrackBuckets {
  const buckets: ReelTrackBuckets = {
    overlay: [],
    video: [],
    audio: [],
  };

  for (const layer of layers) {
    if (isLegacyTrackGroup(layer)) {
      const legacyRole = layer.role as ReelTrackRole;
      for (const ch of layer.children ?? []) {
        if (ch.kind === "transition") continue;
        if (legacyRole === REEL_TRACK_AUDIO) buckets.audio.push(ch);
        else if (legacyRole === REEL_TRACK_VIDEO) buckets.video.push(ch);
        else buckets.overlay.push(ch);
      }
      continue;
    }
    if (layer.kind === "transition") continue;
    const role = resolveNodeTrackRole(layer);
    if (role === REEL_TRACK_AUDIO) buckets.audio.push(layer);
    else if (role === REEL_TRACK_VIDEO) buckets.video.push(layer);
    else buckets.overlay.push(layer);
  }

  return buckets;
}

export function indexLayerTree(
  nodes: LayerSummary[],
  parentId: string | null = null,
  inheritedRole: ReelTrackRole | null = null,
  out: Map<string, IndexedLayer> = new Map()
): Map<string, IndexedLayer> {
  for (const n of nodes) {
    const nextRole = inheritedRole ?? resolveNodeTrackRole(n);
    out.set(n.id, { layer: n, parentId, trackRole: nextRole });
    if (n.children?.length) {
      indexLayerTree(n.children, n.id, nextRole, out);
    }
  }
  return out;
}

export function isDescendant(root: LayerSummary, candidateId: string): boolean {
  if (!root.children?.length) return false;
  for (const ch of root.children) {
    if (ch.id === candidateId || isDescendant(ch, candidateId)) return true;
  }
  return false;
}

/**
 * Validasi apakah sebuah node boleh diberi `targetRole` pada sekat Reel.
 */
export function canAssignTrackRole(
  dragged: LayerSummary,
  targetRole: ReelTrackRole
): boolean {
  if (isLegacyTrackGroup(dragged)) return false;
  const k = dragged.kind.toLowerCase();
  if (targetRole === REEL_TRACK_AUDIO) {
    return k === "audio";
  }
  if (targetRole === REEL_TRACK_VIDEO) {
    return k === "video" || k === "image" || k === "transition";
  }
  // Overlay bebas menampung semua elemen visual (teks, shape, group, efek, gambar/video PiP)
  return k !== "audio" && k !== "transition";
}

export function canDropNode(
  dragged: LayerSummary,
  targetParentId: string | null,
  isReel: boolean,
  indexMap: Map<string, IndexedLayer>
): boolean {
  if (isLegacyTrackGroup(dragged)) return false;
  if (targetParentId === dragged.id) return false;
  if (targetParentId && isDescendant(dragged, targetParentId)) return false;

  if (!targetParentId) {
    return true;
  }

  const targetEntry = indexMap.get(targetParentId);
  if (!targetEntry) return false;

  const k = dragged.kind.toLowerCase();
  const parentKind = targetEntry.layer.kind.toLowerCase();
  // Node leaf seperti effect atau transition tidak menerima child
  if (parentKind === "effect" || parentKind === "transition") {
    return false;
  }

  if (!isReel) {
    return true;
  }

  if (targetEntry.trackRole === REEL_TRACK_AUDIO) {
    return parentKind === "audio" && k === "effect";
  }
  if (targetEntry.trackRole === REEL_TRACK_VIDEO) {
    return (parentKind === "video" || parentKind === "image") && k === "effect";
  }
  // Di Overlay, semua node visual/container (group, shape, rect, ellipse, image, video, text)
  // boleh menerima child non-audio/non-transition (efek, shape, teks, gambar, dll.)
  return parentKind !== "audio" && k !== "audio" && k !== "transition";
}

export function computeVideoTrackTail(
  videoClips: LayerSummary[],
  fallbackDur = 5.0
): number {
  let end = 0;
  for (const ch of videoClips) {
    const k = ch.kind.toLowerCase();
    if (k === "video" || k === "image") {
      const s = Math.max(0, ch.start ?? 0);
      const d = Math.max(0.1, ch.duration ?? fallbackDur);
      end = Math.max(end, s + d);
    }
  }
  return end;
}

/**
 * Mengembalikan indeks root target agar urutan Z tetap konsisten:
 * Audio (bawah) < Video Utama (tengah) < Overlay (atas).
 */
export function computeRootInsertIndexForRole(
  layers: LayerSummary[],
  targetRole: ReelTrackRole,
  excludeId?: string
): number {
  const rank = (role: ReelTrackRole) =>
    role === REEL_TRACK_AUDIO ? 0 : role === REEL_TRACK_VIDEO ? 1 : 2;
  const targetRank = rank(targetRole);
  const filtered = excludeId ? layers.filter((l) => l.id !== excludeId) : layers;
  let insertAt = filtered.length;
  for (let i = 0; i < filtered.length; i++) {
    if (rank(resolveNodeTrackRole(filtered[i])) > targetRank) {
      insertAt = i;
      break;
    }
  }
  return insertAt;
}

export const REEL_Z_AUDIO = 0;
export const REEL_Z_VIDEO = 1000;
export const REEL_Z_OVERLAY_BASE = 2000;

export function defaultZForTrackRole(role: ReelTrackRole, lane = 0): number {
  if (role === REEL_TRACK_AUDIO) return REEL_Z_AUDIO;
  if (role === REEL_TRACK_VIDEO) return REEL_Z_VIDEO;
  return REEL_Z_OVERLAY_BASE + Math.max(0, Math.floor(lane));
}

export function laneFromNodeZ(z?: number): number | undefined {
  if (typeof z !== "number" || !Number.isFinite(z)) return undefined;
  if (z >= REEL_Z_OVERLAY_BASE) return Math.max(0, Math.floor(z - REEL_Z_OVERLAY_BASE));
  return undefined;
}

/**
 * Menghitung kotak `(x, y, w, h)` proporsional penuh terhadap ukuran kanvas (Contain tanpa batas `.min(1.0)`)
 * sehingga media resolusi lebih kecil maupun lebih besar selalu pas menempel sisi kanvas pada Track Video Utama.
 */
export function computeCanvasContainRect(
  sceneW: number,
  sceneH: number,
  mediaW?: number | null,
  mediaH?: number | null
): { x: number; y: number; w: number; h: number } {
  const sw = Math.max(1, sceneW);
  const sh = Math.max(1, sceneH);
  const mw = mediaW && mediaW > 0 ? mediaW : sw;
  const mh = mediaH && mediaH > 0 ? mediaH : sh;
  const scale = Math.min(sw / mw, sh / mh);
  const w = Math.max(1, Math.round(mw * scale));
  const h = Math.max(1, Math.round(mh * scale));
  const x = Math.round((sw - w) * 0.5);
  const y = Math.round((sh - h) * 0.5);
  return { x, y, w, h };
}

/**
 * Menghitung nilai `frame.z` untuk node baru (atau yang dipindah) ke sebuah track Reel.
 * Untuk Overlay, selalu ditempatkan di PALING ATAS di atas semua overlay yang sudah ada
 * agar urutan Kanvas, Layers Panel, dan TimelineDock selalu 100% konsisten.
 */
export function nextTopZForTrackRole(
  layers: LayerSummary[],
  role: ReelTrackRole,
  excludeId?: string
): number {
  if (role === REEL_TRACK_AUDIO) return REEL_Z_AUDIO;
  if (role === REEL_TRACK_VIDEO) return REEL_Z_VIDEO;
  const overlays = partitionReelLayers(layers).overlay.filter((l) => l.id !== excludeId);
  let maxZ = REEL_Z_OVERLAY_BASE - 1;
  for (const l of overlays) {
    if (typeof l.z === "number" && Number.isFinite(l.z) && l.z > maxZ) {
      maxZ = Math.floor(l.z);
    }
  }
  return Math.max(REEL_Z_OVERLAY_BASE + overlays.length, maxZ + 1);
}
