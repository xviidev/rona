import type { LayerSummary } from "./rona-types";

export const REEL_TRACK_AUDIO = "reel_track_audio";
export const REEL_TRACK_VIDEO = "reel_track_video";
export const REEL_TRACK_OVERLAY = "reel_track_overlay";

export type ReelTrackRole =
  | typeof REEL_TRACK_AUDIO
  | typeof REEL_TRACK_VIDEO
  | typeof REEL_TRACK_OVERLAY;

export interface ReelTracks {
  audio: LayerSummary;
  video: LayerSummary;
  overlay: LayerSummary;
}

export interface IndexedLayer {
  layer: LayerSummary;
  parentId: string | null;
  trackRole: string | null;
}

export function isReelTrackRole(role?: string | null): role is ReelTrackRole {
  return (
    role === REEL_TRACK_AUDIO ||
    role === REEL_TRACK_VIDEO ||
    role === REEL_TRACK_OVERLAY
  );
}

export function getReelTracks(layers: LayerSummary[]): ReelTracks | null {
  const audio = layers.find((l) => l.role === REEL_TRACK_AUDIO) ?? null;
  const video = layers.find((l) => l.role === REEL_TRACK_VIDEO) ?? null;
  const overlay = layers.find((l) => l.role === REEL_TRACK_OVERLAY) ?? null;
  if (audio && video && overlay) {
    return { audio, video, overlay };
  }
  return null;
}

export function indexLayerTree(
  nodes: LayerSummary[],
  parentId: string | null = null,
  trackRole: string | null = null,
  out: Map<string, IndexedLayer> = new Map()
): Map<string, IndexedLayer> {
  for (const n of nodes) {
    const nextRole = isReelTrackRole(n.role) ? (n.role ?? null) : trackRole;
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

export function canDropNode(
  dragged: LayerSummary,
  targetParentId: string | null,
  isReel: boolean,
  indexMap: Map<string, IndexedLayer>
): boolean {
  if (isReelTrackRole(dragged.role)) return false;
  if (targetParentId === dragged.id) return false;
  if (targetParentId && isDescendant(dragged, targetParentId)) return false;

  if (!isReel) {
    return true;
  }

  if (!targetParentId) return false;
  const targetEntry = indexMap.get(targetParentId);
  if (!targetEntry) return false;

  const trackRole = targetEntry.trackRole;
  const targetIsTrackRoot = isReelTrackRole(targetEntry.layer.role);
  const k = dragged.kind.toLowerCase();

  if (trackRole === REEL_TRACK_AUDIO) {
    return targetIsTrackRoot && k === "audio";
  }
  if (trackRole === REEL_TRACK_VIDEO) {
    if (targetIsTrackRoot) {
      return k === "video" || k === "image" || k === "transition";
    }
    const parentKind = targetEntry.layer.kind.toLowerCase();
    return (parentKind === "video" || parentKind === "image") && k === "effect";
  }
  if (trackRole === REEL_TRACK_OVERLAY) {
    return true;
  }
  return false;
}

/**
 * Menentukan `parentId` tujuan untuk node baru di mode Reel atau Forma.
 * - Forma: `null` (langsung di root scene)
 * - Reel:
 *   - `audio` -> track Audio (Z0)
 *   - `video` / `image` -> Video Utama (Z1), atau Overlay (Z2) bila `preferOverlay` aktif
 *   - `transition` -> Video Utama (Z1)
 *   - `text`, `rect`, `ellipse`, `group`, `effect:*`, dll. -> Overlay (Z2)
 */
export function resolveTargetParentForKind(
  mode: "forma" | "reel",
  layers: LayerSummary[],
  kind: string,
  preferOverlay = false
): string | null {
  if (mode !== "reel") return null;
  const tracks = getReelTracks(layers);
  if (!tracks) return null;
  const k = kind.toLowerCase();
  if (k === "audio") return tracks.audio.id;
  if (k === "transition") return tracks.video.id;
  if (k === "video" || k === "image") {
    return preferOverlay ? tracks.overlay.id : tracks.video.id;
  }
  return tracks.overlay.id;
}

export function computeVideoTrackTail(videoTrack: LayerSummary | null, fallbackDur = 5.0): number {
  if (!videoTrack?.children?.length) return 0;
  let end = 0;
  for (const ch of videoTrack.children) {
    const k = ch.kind.toLowerCase();
    if (k === "video" || k === "image") {
      const s = Math.max(0, ch.start ?? 0);
      const d = Math.max(0.1, ch.duration ?? fallbackDur);
      end = Math.max(end, s + d);
    }
  }
  return end;
}

export function isAnyReelTrackSelected(
  layers: LayerSummary[],
  selectedIds: string[]
): boolean {
  if (selectedIds.length === 0) return false;
  const set = new Set(selectedIds);
  return layers.some((l) => set.has(l.id) && isReelTrackRole(l.role));
}
