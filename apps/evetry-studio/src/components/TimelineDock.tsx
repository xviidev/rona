import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { motion, AnimatePresence } from "motion/react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Cancel01Icon,
  Copy01Icon,
  Delete02Icon,
  EaseInOutIcon,
  Folder01Icon,
  KeyframeAddIcon,
  KeyframeRemoveIcon,
  LockIcon,
  MusicNote01Icon,
  Scissor01Icon,
  SparklesIcon,
  SquareUnlock01Icon,
  TextIcon,
  UngroupItemsIcon,
  Video01Icon,
  ViewIcon,
  ViewOffIcon,
  VolumeHighIcon,
  VolumeMute02Icon,
} from "@hugeicons/core-free-icons";
import { VideoFilmstrip } from "@/features/timeline/VideoFilmstrip";
import { WaveformCanvas } from "@/features/timeline/WaveformCanvas";
import {
  findLayerWithAbsStart,
  type KeyframeSummary,
  type StudioLayer,
  type StudioMedia,
  type StudioState,
} from "@/lib/rona-types";

const MIN_ZOOM = 24; // px per second
const MAX_ZOOM = 420;
const DEFAULT_ZOOM = 96;
const TRACK_HEADER_W = 148;
const RULER_H = 24;
const SNAP_PX = 8;
const MIN_DOCK_H = 132;
const MAX_DOCK_H = 420;
const DEFAULT_DOCK_H = 180;

type DragKind = "move" | "trim_l" | "trim_r";

interface DragPreview {
  id: string;
  kind: DragKind;
  trackKey: TrackGroupKey;
  origLane: number;
  targetLane: number;
  start: number; // relatif terhadap parent (root = 0, atau group.start)
  duration: number;
  inPoint?: number | null;
  hitLimit?: "left" | "right" | null;
  snapLineTime: number | null;
}

interface KeyframeDragPreview {
  nodeId: string;
  origTime: number;
  currentTime: number;
}

interface VideoReorderState {
  clipId: string;
  orderedIds: string[];
  anchorX: number;
  pointerX: number;
  targetIdx: number;
}

type TrackGroupKey = "overlay" | "video" | "audio";

interface TrackGroup {
  key: TrackGroupKey;
  label: string;
  laneH: number;
  clips: StudioLayer[];
  clipLanes: Map<string, number>;
  laneCount: number;
}

export const EASING_PRESETS: Array<{ id: string; label: string; path: string }> = [
  { id: "linear", label: "Linear", path: "M2 14 L14 2" },
  { id: "ease_in", label: "Ease In", path: "M2 14 C8 14 14 8 14 2" },
  { id: "ease_out", label: "Ease Out", path: "M2 14 C2 8 8 2 14 2" },
  { id: "ease_in_out", label: "Ease In-Out", path: "M2 14 C8 14 8 2 14 2" },
  { id: "ease_out_cubic", label: "Cubic Out", path: "M2 14 C2 4 6 2 14 2" },
  { id: "ease_out_back", label: "Overshoot", path: "M2 14 C3 1 9 0.5 14 2" },
  { id: "ease_out_bounce", label: "Bounce", path: "M2 14 Q6 2 8 8 Q10 3 12 6 Q13 3 14 2" },
  { id: "spring", label: "Spring", path: "M2 14 C5 0 8 5 11 1.5 C12.5 2.5 13.5 2 14 2" },
  { id: "hold", label: "Hold", path: "M2 14 L14 14 L14 2" },
];

interface TimelineDockProps {
  state: StudioState | null;
  activeCompoundId: string | null;
  curveMode: boolean;
  onActiveCompoundChange: (groupId: string | null) => void;
  onCurveModeChange: (active: boolean) => void;
  onPlayToggle: () => void;
  onSeek: (time: number) => void | Promise<void>;
  onSelectNode: (id: string, additive?: boolean) => void;
  onSplitSelected: () => void;
  onDuplicateSelected: () => void;
  onDeleteSelected: () => void;
  onGroupSelected: () => void;
  onUngroupSelected: () => void;
  onAddAdjustment: () => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLock: (id: string, locked: boolean) => void;
  onSetTiming: (
    nodeId: string,
    start: number,
    duration: number | null,
    preview?: boolean,
    inPoint?: number | null
  ) => void | Promise<void>;
  onToggleKeyframe: (nodeId: string) => void;
  onMoveKeyframe: (nodeId: string, fromTime: number, toTime: number) => void | Promise<void>;
  onSetKeyframeEasing: (nodeId: string, time: number, easing: string) => void;
  onReorderVideoClip: (nodeId: string, targetIndex: number) => void | Promise<void>;
  onOpenTransitionBoundary?: (boundary: {
    clipAId: string;
    clipBId: string;
    cutTime: number;
    existingTransitionId: string | null;
  }) => void;
}

function fmtTime(t: number): string {
  const s = Math.max(0, t);
  const mins = Math.floor(s / 60);
  const secs = s % 60;
  return `${String(mins).padStart(2, "0")}:${secs.toFixed(2).padStart(5, "0")}`;
}

function rulerStepSpec(zoom: number): [number, number] {
  if (zoom >= 240) return [0.5, 5];
  if (zoom >= 110) return [1, 5];
  if (zoom >= 45) return [2, 4];
  if (zoom >= 24) return [5, 5];
  return [10, 5];
}

function fmtRulerTick(t: number, majorStep: number): string {
  if (majorStep < 1) return `${t.toFixed(1)}s`;
  const total = Math.round(t);
  const mins = Math.floor(total / 60);
  const secs = total % 60;
  return mins > 0 ? `${mins}:${String(secs).padStart(2, "0")}` : `${secs}s`;
}

function trackKeyForKind(kind: string): TrackGroupKey {
  if (kind === "audio") return "audio";
  if (kind === "video") return "video";
  return "overlay";
}

function isCompoundLayer(layer: StudioLayer): boolean {
  return layer.kind === "group" && (layer.child_count > 0 || (layer.children?.length ?? 0) > 0);
}

function intervalsOverlap(intervals: Array<[number, number]>, s: number, e: number): boolean {
  return intervals.some(([a, b]) => s < b - 1e-4 && e > a + 1e-4);
}

/**
 * Port 1:1 dari `assign_stackable_lanes` versi egui:
 * - Saat drag berlangsung: klip yang sedang di-drag bebas naik/turun mengikuti `drag.targetLane`,
 *   sementara semua klip lain dikunci di lane persistennya agar tidak lompat naik-turun.
 * - Setelah dilepas: klip yang baru dijatuhkan mendapat prioritas lane, klip lain mempertahankan
 *   lane sebelumnya bila tidak bertabrakan, lalu lane yang benar-benar kosong dirapatkan.
 */
function assignStackableLanes(
  trackKey: TrackGroupKey,
  clips: StudioLayer[],
  sceneDur: number,
  clipLanesState: Map<string, number>,
  drag: DragPreview | null,
  priorityClip: { trackKey: TrackGroupKey; id: string } | null,
  stackable: boolean
): { clipLanes: Map<string, number>; laneCount: number } {
  const clipLanes = new Map<string, number>();
  if (!stackable) {
    for (const c of clips) clipLanes.set(c.id, 0);
    return { clipLanes, laneCount: 1 };
  }

  const activeForTrack =
    drag && drag.trackKey === trackKey && clips.some((c) => c.id === drag.id) ? drag : null;

  if (activeForTrack) {
    const laneIntervals: Array<Array<[number, number]>> = [];
    for (const c of clips) {
      const s = c.id === activeForTrack.id ? activeForTrack.start : Math.max(0, c.start || 0);
      const d =
        c.id === activeForTrack.id
          ? activeForTrack.duration
          : c.duration ?? Math.max(0.2, sceneDur - s);
      const e = s + Math.max(0.1, d);

      let lane: number;
      if (c.id === activeForTrack.id) {
        lane = activeForTrack.kind === "move" ? activeForTrack.targetLane : activeForTrack.origLane;
      } else {
        const saved = clipLanesState.get(c.id);
        if (saved !== undefined) {
          lane = saved;
        } else {
          const freeIdx = laneIntervals.findIndex((iv) => !intervalsOverlap(iv, s, e));
          lane = freeIdx === -1 ? laneIntervals.length : freeIdx;
        }
      }

      while (laneIntervals.length <= lane) laneIntervals.push([]);
      laneIntervals[lane].push([s, e]);
      clipLanes.set(c.id, lane);
      if (c.id !== activeForTrack.id) {
        clipLanesState.set(c.id, lane);
      }
    }
    let maxLane = 0;
    for (const l of clipLanes.values()) {
      if (l > maxLane) maxLane = l;
    }
    return { clipLanes, laneCount: maxLane + 1 };
  }

  const prioId = priorityClip?.trackKey === trackKey ? priorityClip.id : null;
  const ordered = clips.map((clip, idx) => ({
    idx,
    clip,
    prev: clipLanesState.get(clip.id),
  }));
  ordered.sort((a, b) => {
    const aNotPrio = prioId === a.clip.id ? 0 : 1;
    const bNotPrio = prioId === b.clip.id ? 0 : 1;
    if (aNotPrio !== bNotPrio) return aNotPrio - bNotPrio;
    const aPrev = a.prev ?? Number.MAX_SAFE_INTEGER;
    const bPrev = b.prev ?? Number.MAX_SAFE_INTEGER;
    if (aPrev !== bPrev) return aPrev - bPrev;
    return a.idx - b.idx;
  });

  const laneIntervals: Array<Array<[number, number]>> = [];
  for (const { clip, prev } of ordered) {
    const s = Math.max(0, clip.start || 0);
    const d = clip.duration ?? Math.max(0.2, sceneDur - s);
    const e = s + Math.max(0.1, d);

    let lane: number;
    if (prev !== undefined) {
      if (prev < laneIntervals.length && intervalsOverlap(laneIntervals[prev], s, e)) {
        const freeIdx = laneIntervals.findIndex((iv) => !intervalsOverlap(iv, s, e));
        lane = freeIdx === -1 ? laneIntervals.length : freeIdx;
      } else {
        lane = prev;
      }
    } else {
      const freeIdx = laneIntervals.findIndex((iv) => !intervalsOverlap(iv, s, e));
      lane = freeIdx === -1 ? laneIntervals.length : freeIdx;
    }

    while (laneIntervals.length <= lane) laneIntervals.push([]);
    laneIntervals[lane].push([s, e]);
    clipLanes.set(clip.id, lane);
  }

  // Rapatkan lane yang benar-benar kosong (mis. setelah klip di lane atas dihapus/dipindah)
  const usedLanes = Array.from(new Set(clipLanes.values())).sort((a, b) => a - b);
  const remap = new Map<number, number>();
  usedLanes.forEach((oldIdx, newIdx) => remap.set(oldIdx, newIdx));

  for (const [id, oldLane] of clipLanes.entries()) {
    const nextLane = remap.get(oldLane) ?? 0;
    clipLanes.set(id, nextLane);
    clipLanesState.set(id, nextLane);
  }

  return { clipLanes, laneCount: Math.max(1, usedLanes.length) };
}

function snapEdge(val: number, points: number[], thresholdSec: number): [number, number | null] {
  let best = val;
  let bestDist = thresholdSec;
  let hit: number | null = null;
  for (const p of points) {
    const dist = Math.abs(val - p);
    if (dist <= bestDist) {
      bestDist = dist;
      best = p;
      hit = p;
    }
  }
  return [best, hit];
}

// 3 Track Utama proporsional persis egui (Video Utama 48px, Audio 34px, Overlay 32px)
function trackMeta(key: TrackGroupKey) {
  switch (key) {
    case "video":
      return {
        label: "Video Utama",
        laneH: 48,
        icon: Video01Icon,
        iconClass: "text-zinc-400",
      };
    case "audio":
      return {
        label: "Audio / Musik",
        laneH: 34,
        icon: MusicNote01Icon,
        iconClass: "text-zinc-400",
      };
    default:
      return {
        label: "Overlay",
        laneH: 32,
        icon: TextIcon,
        iconClass: "text-zinc-400",
      };
  }
}

// Palet klip monokrom modern & elegan ala shadcn/ui (tanpa warna-warni mencolok)
function clipTone(kind: string, selected = false) {
  if (selected) {
    return "bg-[#1d1d23] border-white/75 text-white shadow-[0_0_0_1px_rgba(255,255,255,0.2)]";
  }
  switch (kind) {
    case "video":
      return "bg-zinc-900 hover:bg-zinc-800/90 border-zinc-700/80 hover:border-zinc-600 text-zinc-200";
    case "audio":
      return "bg-zinc-900/90 hover:bg-zinc-800/80 border-zinc-800 hover:border-zinc-600 text-zinc-300";
    case "effect":
      return "bg-zinc-900/95 hover:bg-zinc-800/90 border-zinc-700/75 hover:border-zinc-500 text-zinc-200";
    default:
      return "bg-zinc-900 hover:bg-zinc-800/90 border-zinc-700/75 hover:border-zinc-600 text-zinc-200";
  }
}

function ToolButton({
  onClick,
  disabled,
  active,
  danger,
  title,
  children,
}: {
  onClick: () => void;
  disabled?: boolean;
  active?: boolean;
  danger?: boolean;
  title: string;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={title}
      className={`inline-flex h-7 items-center justify-center gap-1.5 rounded-md px-2 text-xs font-medium transition-colors disabled:pointer-events-none disabled:opacity-35 ${
        active
          ? "bg-zinc-100 text-zinc-950 shadow-xs"
          : danger
            ? "cursor-pointer text-zinc-400 hover:bg-red-500/10 hover:text-red-400"
            : "cursor-pointer text-zinc-400 hover:bg-zinc-800/90 hover:text-zinc-100"
      }`}
    >
      {children}
    </button>
  );
}

export function TimelineDock({
  state,
  activeCompoundId,
  curveMode,
  onActiveCompoundChange,
  onCurveModeChange,
  onPlayToggle: _onPlayToggle,
  onSeek,
  onSelectNode,
  onSplitSelected,
  onDuplicateSelected,
  onDeleteSelected,
  onGroupSelected,
  onUngroupSelected,
  onAddAdjustment,
  onToggleVisible,
  onToggleLock,
  onSetTiming,
  onToggleKeyframe,
  onMoveKeyframe,
  onSetKeyframeEasing,
  onReorderVideoClip,
  onOpenTransitionBoundary,
}: TimelineDockProps) {
  const [dockHeight, setDockHeight] = useState(DEFAULT_DOCK_H);
  const [pxPerSec, setPxPerSec] = useState(DEFAULT_ZOOM);
  const [drag, setDrag] = useState<DragPreview | null>(null);
  const [kfDrag, setKfDrag] = useState<KeyframeDragPreview | null>(null);
  const [videoReorder, setVideoReorder] = useState<VideoReorderState | null>(null);
  const [scrubbing, setScrubbing] = useState(false);
  const [scrubTime, setScrubTime] = useState<number | null>(null);
  const [viewportW, setViewportW] = useState(1200);

  const scrubbingRef = useRef(false);
  const seekInFlightRef = useRef(false);
  const seekPendingRef = useRef<number | null>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const rulerRef = useRef<HTMLDivElement>(null);
  const pxPerSecRef = useRef(pxPerSec);
  pxPerSecRef.current = pxPerSec;
  const zoomScrollRafRef = useRef(0);
  const scrollRef = useRef<HTMLDivElement>(null);
  const headerListRef = useRef<HTMLDivElement>(null);
  const clipLanesStateRef = useRef<Map<string, number>>(new Map());
  const priorityClipRef = useRef<{ trackKey: TrackGroupKey; id: string } | null>(null);
  const laneElRefs = useRef<Record<TrackGroupKey, HTMLDivElement | null>>({
    overlay: null,
    video: null,
    audio: null,
  });
  const timingInFlightRef = useRef(false);
  const timingPendingRef = useRef<{
    id: string;
    start: number;
    duration: number;
    inPoint: number | null;
    preview: boolean;
  } | null>(null);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const syncW = () => setViewportW(Math.max(320, el.clientWidth));
    syncW();
    const ro = new ResizeObserver(syncW);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const dur = Math.max(0.1, state?.scene.duration ?? 6);
  const cur = scrubTime ?? (state?.clock.time ?? 0);
  const playing = state?.clock.is_playing ?? false;
  const selectedIds = state?.selected ?? [];
  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const layers = state?.layers ?? [];
  const zoomPct = Math.round((pxPerSec / DEFAULT_ZOOM) * 100);
  const contentW = Math.max(viewportW, Math.ceil((dur + 4) * pxPerSec));

  // Pastikan scrubTime tidak pernah mengunci playhead saat playback aktif
  useEffect(() => {
    if (playing && !scrubbingRef.current) {
      setScrubTime(null);
    }
  }, [playing]);

  const mediaById = useMemo(() => {
    const m = new Map<string, StudioMedia>();
    for (const item of state?.media ?? []) m.set(item.id, item);
    return m;
  }, [state?.media]);

  const mediaByName = useMemo(() => {
    const m = new Map<string, StudioMedia>();
    for (const item of state?.media ?? []) m.set(item.name, item);
    return m;
  }, [state?.media]);

  const resolveMedia = useCallback(
    (layer: StudioLayer): StudioMedia | undefined => {
      if (layer.asset_id) {
        const hit = mediaById.get(layer.asset_id);
        if (hit) return hit;
      }
      if (layer.asset_name) {
        const hit = mediaByName.get(layer.asset_name);
        if (hit) return hit;
      }
      return mediaByName.get(layer.name);
    },
    [mediaById, mediaByName]
  );

  const selectedInfo = useMemo(
    () => (selectedIds.length === 1 ? findLayerWithAbsStart(layers, selectedIds[0]) ?? null : null),
    [layers, selectedIds]
  );
  const selectedLayer = selectedInfo?.layer ?? null;
  const selectedAbsStart = selectedInfo?.absStart ?? 0;

  const activeCompoundLayer = useMemo(
    () => (activeCompoundId ? layers.find((l) => l.id === activeCompoundId && isCompoundLayer(l)) ?? null : null),
    [layers, activeCompoundId]
  );

  const isSelectedGroup = Boolean(selectedLayer && isCompoundLayer(selectedLayer));
  const isVisualSelected = Boolean(
    selectedLayer && selectedLayer.kind !== "audio" && selectedLayer.kind !== "transition"
  );

  const selectedDur = selectedLayer
    ? selectedLayer.duration ?? Math.max(0.2, dur - selectedAbsStart)
    : 0;
  const localTimeOnSelected = cur - selectedAbsStart;
  const playheadInsideSelected = Boolean(
    selectedLayer && localTimeOnSelected >= -0.02 && localTimeOnSelected <= selectedDur + 0.02
  );
  const selectedKeyframes = selectedLayer?.keyframes ?? [];
  const hasKeyframeAtPlayhead = useMemo(
    () =>
      Boolean(
        selectedLayer &&
          selectedKeyframes.some((kf) => Math.abs(kf.time - localTimeOnSelected) <= 0.05)
      ),
    [selectedLayer, selectedKeyframes, localTimeOnSelected]
  );

  // Kumpulkan seluruh klip transisi pada scene (untuk tombol [|] & active_curve_target)
  const transitionLayers = useMemo(() => {
    const out: StudioLayer[] = [];
    const walk = (nodes: StudioLayer[]) => {
      for (const n of nodes) {
        if (n.kind === "transition") out.push(n);
        if (n.children?.length) walk(n.children);
      }
    };
    walk(layers);
    return out;
  }, [layers]);

  // Target kurva aktif persis aturan `active_curve_target` di versi egui:
  // 1. Klip terpilih adalah `transition`
  // 2. Klip visual terpilih punya keyframe di playhead (±0.05 dtk) ATAU playhead berada di antara 2 keyframe
  // 3. Fallback: playhead berada di dalam rentang klip `transition` aktif
  const curveTarget = useMemo<
    | { kind: "transition"; layer: StudioLayer }
    | { kind: "keyframe"; layer: StudioLayer; kf: NonNullable<StudioLayer["keyframes"]>[number] }
    | null
  >(() => {
    if (selectedLayer) {
      if (selectedLayer.kind === "transition") {
        return { kind: "transition", layer: selectedLayer };
      }
      if (isVisualSelected && selectedKeyframes.length > 0) {
        const exact = selectedKeyframes.find(
          (kf) => Math.abs(kf.time - localTimeOnSelected) <= 0.05
        );
        if (exact) {
          return { kind: "keyframe", layer: selectedLayer, kf: exact };
        }
        const prev = [...selectedKeyframes]
          .filter((kf) => kf.time < localTimeOnSelected)
          .sort((a, b) => b.time - a.time)[0];
        const hasNext = selectedKeyframes.some((kf) => kf.time > localTimeOnSelected);
        if (prev && hasNext) {
          return { kind: "keyframe", layer: selectedLayer, kf: prev };
        }
      }
    }
    const activeTr = transitionLayers.find((tr) => {
      const s = tr.start ?? 0;
      const d = tr.duration ?? 0.6;
      return cur >= s - 0.02 && cur <= s + d + 0.02;
    });
    if (activeTr) {
      return { kind: "transition", layer: activeTr };
    }
    return null;
  }, [selectedLayer, isVisualSelected, selectedKeyframes, localTimeOnSelected, transitionLayers, cur]);

  const canEase = curveTarget !== null;

  useEffect(() => {
    if (!canEase && curveMode) {
      onCurveModeChange(false);
    }
  }, [canEase, curveMode, onCurveModeChange]);

  const activeEasingTarget = useMemo(() => {
    if (curveTarget?.kind === "keyframe") return curveTarget.kf;
    return null;
  }, [curveTarget]);

  // Selalu tampilkan 3 track utama yang konsisten & rapi: Overlay (z=2), Video Utama (z=1), Audio (z=0)
  const tracks = useMemo<TrackGroup[]>(() => {
    const order: TrackGroupKey[] = ["overlay", "video", "audio"];
    const buckets: Record<TrackGroupKey, StudioLayer[]> = {
      overlay: [],
      video: [],
      audio: [],
    };
    const overlayGroup = layers.find((l) => l.role === "reel_track_overlay");
    const videoGroup = layers.find((l) => l.role === "reel_track_video");
    const audioGroup = layers.find((l) => l.role === "reel_track_audio");
    if (overlayGroup && videoGroup && audioGroup) {
      buckets.overlay = (overlayGroup.children ?? []).filter((c) => c.kind !== "transition");
      buckets.video = (videoGroup.children ?? []).filter((c) => c.kind !== "transition");
      buckets.audio = (audioGroup.children ?? []).filter((c) => c.kind !== "transition");
    } else {
      for (const l of layers) {
        if (l.kind === "transition") continue;
        buckets[trackKeyForKind(l.kind)].push(l);
      }
    }
    // Bersihkan entri lane untuk klip yang sudah dihapus
    const liveIds = new Set(layers.map((l) => l.id));
    for (const id of Array.from(clipLanesStateRef.current.keys())) {
      if (!liveIds.has(id)) clipLanesStateRef.current.delete(id);
    }

    return order.map((key) => {
      const clips = buckets[key];
      const meta = trackMeta(key);
      const stackable = key !== "video";
      const { clipLanes, laneCount } = assignStackableLanes(
        key,
        clips,
        dur,
        clipLanesStateRef.current,
        drag,
        priorityClipRef.current,
        stackable
      );
      return {
        key,
        label: meta.label,
        laneH: meta.laneH,
        clips,
        clipLanes,
        laneCount,
      };
    });
  }, [layers, dur, drag]);

  const [majorStep, subDivs] = useMemo(() => rulerStepSpec(pxPerSec), [pxPerSec]);

  const rulerTicks = useMemo(() => {
    const minorStep = majorStep / subDivs;
    const maxSec = Math.ceil(contentW / pxPerSec);
    const totalSub = Math.ceil(maxSec / minorStep);
    const out: Array<{ t: number; major: boolean }> = [];
    for (let i = 0; i <= totalSub; i++) {
      out.push({ t: i * minorStep, major: i % subDivs === 0 });
    }
    return out;
  }, [majorStep, subDivs, contentW, pxPerSec]);

  const collectSnapPoints = useCallback(
    (excludeId: string): number[] => {
      const pts: number[] = [0, cur, dur];
      const pushNode = (node: StudioLayer, parentStart: number) => {
        if (node.id === excludeId) return;
        const s = parentStart + Math.max(0, node.start || 0);
        const d = node.duration ?? Math.max(0.2, dur - s);
        pts.push(s, s + d);
        if (node.children) {
          for (const ch of node.children) pushNode(ch, s);
        }
      };
      for (const l of layers) pushNode(l, 0);
      return pts;
    },
    [layers, cur, dur]
  );

  // Resize dock height secara vertikal dari border atas
  const startDockResize = (e: React.PointerEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = dockHeight;
    const onMove = (me: PointerEvent) => {
      const next = Math.max(MIN_DOCK_H, Math.min(MAX_DOCK_H, startH + (startY - me.clientY)));
      setDockHeight(next);
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  // Fit seluruh durasi scene agar pas di lebar viewport timeline
  const fitTimelineToView = useCallback(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    const availW = Math.max(320, scroller.clientWidth - 48);
    const targetZoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, availW / Math.max(2, dur)));
    pxPerSecRef.current = targetZoom;
    setPxPerSec(targetZoom);
    scroller.scrollLeft = 0;
  }, [dur]);

  // Native non-passive wheel listener: Scroll di ruler atau Ctrl+Wheel = zoom anchored di kursor, Shift+Wheel = scroll horizontal
  useEffect(() => {
    const body = bodyRef.current;
    if (!body) return;
    const onWheel = (e: WheelEvent) => {
      const scroller = scrollRef.current;
      if (!scroller) return;
      const scale = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1;
      const dy = e.deltaY * scale;
      const isOverRuler = Boolean(
        rulerRef.current && e.target instanceof Node && rulerRef.current.contains(e.target)
      );

      if (isOverRuler || e.ctrlKey || e.metaKey) {
        e.preventDefault();
        if (dy === 0) return;
        const rect = scroller.getBoundingClientRect();
        const relX = e.clientX - rect.left;
        const oldZoom = pxPerSecRef.current;
        const nextZoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, oldZoom * Math.exp(-dy * 0.002)));
        if (Math.abs(nextZoom - oldZoom) < 1e-4) return;
        const timeAtCursor = Math.max(0, (relX + scroller.scrollLeft) / oldZoom);
        pxPerSecRef.current = nextZoom;
        setPxPerSec(nextZoom);
        if (zoomScrollRafRef.current) cancelAnimationFrame(zoomScrollRafRef.current);
        zoomScrollRafRef.current = requestAnimationFrame(() => {
          zoomScrollRafRef.current = 0;
          scroller.scrollLeft = Math.max(0, timeAtCursor * nextZoom - relX);
        });
      } else if (e.shiftKey && Math.abs(dy) > 0) {
        e.preventDefault();
        scroller.scrollLeft += dy;
      }
    };
    body.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      body.removeEventListener("wheel", onWheel);
      if (zoomScrollRafRef.current) cancelAnimationFrame(zoomScrollRafRef.current);
    };
  }, []);

  const syncHeaderScroll = () => {
    if (headerListRef.current && scrollRef.current) {
      headerListRef.current.scrollTop = scrollRef.current.scrollTop;
    }
  };

  // Coalesced single-flight seek agar scrub cepat di ruler mulus tanpa pernah mengunci scrubTime
  const flushSeek = useCallback(async () => {
    if (seekInFlightRef.current || seekPendingRef.current === null) return;
    seekInFlightRef.current = true;
    try {
      while (seekPendingRef.current !== null) {
        const target = seekPendingRef.current;
        seekPendingRef.current = null;
        await Promise.resolve(onSeek(target));
      }
    } finally {
      seekInFlightRef.current = false;
      if (!scrubbingRef.current && seekPendingRef.current === null) {
        setScrubTime(null);
      }
    }
  }, [onSeek]);

  const calcTimeFromClientX = useCallback(
    (clientX: number): number | null => {
      const scroller = scrollRef.current;
      if (!scroller) return null;
      const rect = scroller.getBoundingClientRect();
      const x = clientX - rect.left + scroller.scrollLeft;
      return Math.max(0, Math.min(dur, x / pxPerSec));
    },
    [dur, pxPerSec]
  );

  const startRulerScrub = (e: React.PointerEvent) => {
    e.preventDefault();
    scrubbingRef.current = true;
    setScrubbing(true);
    const pushTime = (clientX: number) => {
      const t = calcTimeFromClientX(clientX);
      if (t === null) return;
      setScrubTime(t);
      seekPendingRef.current = t;
      void flushSeek();
    };
    pushTime(e.clientX);
    const onMove = (me: PointerEvent) => pushTime(me.clientX);
    const onUp = () => {
      scrubbingRef.current = false;
      setScrubbing(false);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      if (!seekInFlightRef.current && seekPendingRef.current === null) {
        setScrubTime(null);
      } else {
        void flushSeek();
      }
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  // Mode Susun Ulang ala CapCut untuk Track Video Utama
  const startVideoReorder = (
    e: React.PointerEvent,
    layer: StudioLayer,
    videoClips: StudioLayer[],
    laneH: number
  ) => {
    if (layer.locked) return;
    e.stopPropagation();
    e.preventDefault();
    onSelectNode(layer.id, false);

    const scroller = scrollRef.current;
    if (!scroller) return;
    const rect = scroller.getBoundingClientRect();
    const sorted = [...videoClips].sort((a, b) => (a.start || 0) - (b.start || 0));
    const orderedIds = sorted.map((c) => c.id);
    const cardSize = Math.max(38, laneH - 6);
    const gap = 6;
    const stepPx = cardSize + gap;
    const anchorX = scroller.scrollLeft + 10;
    const origIdx = Math.max(0, orderedIds.indexOf(layer.id));

    let latestTarget = origIdx;
    let engaged = false;
    const startClientX = e.clientX;
    const calcX = (clientX: number) => clientX - rect.left + scroller.scrollLeft;

    const onMove = (me: PointerEvent) => {
      if (!engaged) {
        if (Math.abs(me.clientX - startClientX) < 5) return;
        engaged = true;
      }
      const px = calcX(me.clientX);
      const rawIdx = Math.round((px - (anchorX + cardSize * 0.5)) / stepPx);
      latestTarget = Math.max(0, Math.min(orderedIds.length - 1, rawIdx));
      setVideoReorder({
        clipId: layer.id,
        orderedIds,
        anchorX,
        pointerX: px,
        targetIdx: latestTarget,
      });
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      if (engaged && latestTarget !== origIdx) {
        void Promise.resolve(onReorderVideoClip(layer.id, latestTarget)).finally(() => {
          setVideoReorder((curReorder) => (curReorder && curReorder.clipId === layer.id ? null : curReorder));
        });
      } else {
        setVideoReorder(null);
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const flushTimingQueue = useCallback(async () => {
    if (timingInFlightRef.current) return;
    timingInFlightRef.current = true;
    try {
      while (timingPendingRef.current !== null) {
        const next = timingPendingRef.current;
        timingPendingRef.current = null;
        await Promise.resolve(
          onSetTiming(
            next.id,
            Number(next.start.toFixed(3)),
            Number(next.duration.toFixed(3)),
            next.preview,
            next.inPoint != null ? Number(next.inPoint.toFixed(3)) : null
          )
        );
      }
    } finally {
      timingInFlightRef.current = false;
    }
  }, [onSetTiming]);

  // Real-time 60fps drag move (horizontal + vertikal antar-lane) & trim + live preview kanvas
  const startClipDrag = (
    e: React.PointerEvent,
    layer: StudioLayer,
    kind: DragKind,
    origStart: number,
    origDur: number,
    parentOffset = 0,
    trackKey: TrackGroupKey = trackKeyForKind(layer.kind),
    origLane = 0,
    laneH = 26,
    otherMaxLane = -1
  ) => {
    if (layer.locked) return;
    e.stopPropagation();
    e.preventDefault();
    onSelectNode(layer.id, e.shiftKey);

    const startX = e.clientX;
    const startY = e.clientY;
    const snapPts = collectSnapPoints(layer.id);
    const snapThresholdSec = SNAP_PX / pxPerSec;
    const canDragVertical = kind === "move" && parentOffset === 0 && trackKey !== "video";
    const maxAllowedLane = otherMaxLane >= 0 ? otherMaxLane + 1 : 0;
    const verticalThresholdPx = Math.max(16, laneH * 0.65);

    const media = resolveMedia(layer);
    const sourceDur = media?.duration_secs ?? null;
    const origInPoint = Math.max(0, layer.in_point ?? 0);
    const speed = Math.max(0.1, layer.media_speed ?? layer.video_speed ?? 1);
    const isMediaBounded =
      (layer.kind === "video" || layer.kind === "audio") && sourceDur != null && sourceDur > 0;

    let latestStart = origStart;
    let latestDur = origDur;
    let latestInPoint: number | null = isMediaBounded ? origInPoint : null;
    let latestHitLimit: "left" | "right" | null = null;
    let latestTargetLane = origLane;
    let verticalUnlocked = false;
    let sentPreview = false;

    setDrag({
      id: layer.id,
      kind,
      trackKey,
      origLane,
      targetLane: origLane,
      start: origStart,
      duration: origDur,
      inPoint: latestInPoint,
      hitLimit: null,
      snapLineTime: null,
    });

    const onMove = (me: PointerEvent) => {
      const dt = (me.clientX - startX) / pxPerSec;
      let snapLine: number | null = null;
      const bypassSnap = me.altKey || me.ctrlKey;

      if (kind === "move") {
        let rawAbsStart = Math.max(parentOffset, parentOffset + origStart + dt);
        if (!bypassSnap) {
          const [sLeft, lHit] = snapEdge(rawAbsStart, snapPts, snapThresholdSec);
          const [sRight, rHit] = snapEdge(rawAbsStart + origDur, snapPts, snapThresholdSec);
          if (
            lHit !== null &&
            (rHit === null || Math.abs(sLeft - rawAbsStart) <= Math.abs(sRight - (rawAbsStart + origDur)))
          ) {
            rawAbsStart = Math.max(parentOffset, sLeft);
            snapLine = lHit;
          } else if (rHit !== null) {
            rawAbsStart = Math.max(parentOffset, sRight - origDur);
            snapLine = rHit;
          }
        }
        latestStart = Math.max(0, rawAbsStart - parentOffset);
        latestDur = origDur;

        if (canDragVertical) {
          if (!verticalUnlocked && Math.abs(me.clientY - startY) >= verticalThresholdPx) {
            verticalUnlocked = true;
          }
          if (verticalUnlocked) {
            const laneEl = laneElRefs.current[trackKey];
            if (laneEl) {
              const relY = me.clientY - laneEl.getBoundingClientRect().top - 4;
              const rawLane = Math.floor(relY / laneH);
              const candidate = Math.min(maxAllowedLane, Math.max(0, rawLane));
              // Hysteresis kecil di batas antar-baris agar tidak bergetar/lompat saat pointer di garis tepi
              const borderY = (latestTargetLane + (candidate > latestTargetLane ? 1 : 0)) * laneH;
              if (candidate !== latestTargetLane && Math.abs(relY - borderY) >= 4) {
                latestTargetLane = candidate;
              }
            }
          } else {
            latestTargetLane = origLane;
          }
        }
      } else if (kind === "trim_l") {
        latestHitLimit = null;
        const maxStart = origStart + origDur - 0.1;
        const minRelStart = isMediaBounded ? Math.max(0, origStart - origInPoint / speed) : 0;
        let rawAbsStart = Math.max(
          parentOffset + minRelStart,
          Math.min(parentOffset + maxStart, parentOffset + origStart + dt)
        );
        if (isMediaBounded && parentOffset + origStart + dt < parentOffset + minRelStart - 1e-4) {
          latestHitLimit = "left";
        }
        if (!bypassSnap) {
          const [snapped, hit] = snapEdge(rawAbsStart, snapPts, snapThresholdSec);
          if (hit !== null) {
            rawAbsStart = Math.max(
              parentOffset + minRelStart,
              Math.min(parentOffset + maxStart, snapped)
            );
            snapLine = hit;
          }
        }
        const nextRelStart = Math.max(minRelStart, rawAbsStart - parentOffset);
        const delta = nextRelStart - origStart;
        latestDur = Math.max(0.1, origDur - delta);
        latestStart = nextRelStart;
        if (isMediaBounded) {
          latestInPoint = Math.max(0, origInPoint + delta * speed);
        }
      } else {
        latestHitLimit = null;
        const maxDurBySource =
          isMediaBounded && sourceDur != null
            ? Math.max(0.1, (sourceDur - origInPoint) / speed)
            : Number.POSITIVE_INFINITY;
        let rawAbsEnd = Math.max(parentOffset + origStart + 0.1, parentOffset + origStart + origDur + dt);
        if (!bypassSnap) {
          const [snapped, hit] = snapEdge(rawAbsEnd, snapPts, snapThresholdSec);
          if (hit !== null) {
            rawAbsEnd = Math.max(parentOffset + origStart + 0.1, snapped);
            snapLine = hit;
          }
        }
        let nextDur = Math.max(0.1, rawAbsEnd - (parentOffset + origStart));
        if (nextDur > maxDurBySource + 1e-4) {
          nextDur = maxDurBySource;
          latestHitLimit = "right";
        }
        latestStart = origStart;
        latestDur = nextDur;
        if (isMediaBounded) {
          latestInPoint = origInPoint;
        }
      }

      setDrag({
        id: layer.id,
        kind,
        trackKey,
        origLane,
        targetLane: latestTargetLane,
        start: latestStart,
        duration: latestDur,
        inPoint: latestInPoint,
        hitLimit: latestHitLimit,
        snapLineTime: snapLine,
      });

      // Live preview ke Rona saat timing berubah (coalesced single-flight, tanpa menumpuk Undo)
      if (
        Math.abs(latestStart - origStart) > 0.005 ||
        Math.abs(latestDur - origDur) > 0.005 ||
        (latestInPoint != null && Math.abs(latestInPoint - origInPoint) > 0.005)
      ) {
        sentPreview = true;
        timingPendingRef.current = {
          id: layer.id,
          start: latestStart,
          duration: latestDur,
          inPoint: latestInPoint,
          preview: true,
        };
        void flushTimingQueue();
      }
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);

      if (canDragVertical) {
        clipLanesStateRef.current.set(layer.id, latestTargetLane);
        priorityClipRef.current = { trackKey, id: layer.id };
      }

      const timingChanged =
        Math.abs(latestStart - origStart) > 0.005 ||
        Math.abs(latestDur - origDur) > 0.005 ||
        (latestInPoint != null && Math.abs(latestInPoint - origInPoint) > 0.005);

      if (timingChanged || sentPreview) {
        setDrag({
          id: layer.id,
          kind,
          trackKey,
          origLane,
          targetLane: latestTargetLane,
          start: latestStart,
          duration: latestDur,
          inPoint: latestInPoint,
          hitLimit: null,
          snapLineTime: null,
        });
        timingPendingRef.current = {
          id: layer.id,
          start: latestStart,
          duration: latestDur,
          inPoint: latestInPoint,
          preview: false,
        };
        void flushTimingQueue().finally(() => {
          setDrag((curDrag) => (curDrag && curDrag.id === layer.id ? null : curDrag));
        });
      } else {
        setDrag(null);
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  // Drag keyframe diamond langsung di atas klip
  const startKeyframeDrag = (
    e: React.PointerEvent,
    layer: StudioLayer,
    kf: KeyframeSummary,
    clipAbsStart: number,
    clipDur: number
  ) => {
    e.stopPropagation();
    e.preventDefault();
    onSelectNode(layer.id, false);
    const startX = e.clientX;
    let moved = false;
    let latestT = kf.time;

    setKfDrag({ nodeId: layer.id, origTime: kf.time, currentTime: kf.time });

    const onMove = (me: PointerEvent) => {
      if (Math.abs(me.clientX - startX) > 3) moved = true;
      const dt = (me.clientX - startX) / pxPerSec;
      latestT = Math.max(0, Math.min(clipDur, kf.time + dt));
      setKfDrag({ nodeId: layer.id, origTime: kf.time, currentTime: latestT });
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      if (!moved) {
        setKfDrag(null);
        void Promise.resolve(onSeek(Math.max(0, Math.min(dur, clipAbsStart + kf.time))));
      } else if (Math.abs(latestT - kf.time) > 0.01) {
        setKfDrag({ nodeId: layer.id, origTime: kf.time, currentTime: latestT });
        void Promise.resolve(
          onMoveKeyframe(layer.id, kf.time, Number(latestT.toFixed(3)))
        ).finally(() => {
          setKfDrag((curKf) => (curKf && curKf.nodeId === layer.id ? null : curKf));
        });
      } else {
        setKfDrag(null);
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const enterCompoundEdit = (group: StudioLayer) => {
    onActiveCompoundChange(group.id);
    if (group.children?.length) {
      onSelectNode(group.children[0].id, false);
    }
  };

  const exitCompoundEdit = () => {
    const prevId = activeCompoundId;
    onActiveCompoundChange(null);
    if (prevId) onSelectNode(prevId, false);
  };

  const renderKeyframeDiamonds = (
    layer: StudioLayer,
    clipAbsStart: number,
    clipDur: number
  ) => {
    const kfs = layer.keyframes;
    if (!kfs || kfs.length === 0) return null;
    return kfs.map((kf, idx) => {
      const isDraggingThis =
        kfDrag?.nodeId === layer.id && Math.abs(kfDrag.origTime - kf.time) < 0.01;
      const displayT = isDraggingThis ? kfDrag.currentTime : kf.time;
      const xPx = Math.max(5, Math.min(clipDur * pxPerSec - 5, displayT * pxPerSec));
      const isNearPlayhead = Math.abs(clipAbsStart + displayT - cur) <= 0.05;
      return (
        <button
          key={`${layer.id}-kf-${idx}`}
          type="button"
          style={{ left: xPx }}
          title={`Keyframe ${displayT.toFixed(2)}s (${kf.easing}) — klik untuk seek, geser untuk pindah`}
          onPointerDown={(e) => startKeyframeDrag(e, layer, kf, clipAbsStart, clipDur)}
          className="group/kf absolute top-1/2 z-30 flex h-4 w-4 -translate-x-1/2 -translate-y-1/2 cursor-ew-resize items-center justify-center focus:outline-none"
        >
          <svg
            viewBox="0 0 12 12"
            aria-hidden="true"
            className={`h-3 w-3 transition-transform group-hover/kf:scale-125 ${
              isDraggingThis ? "scale-125" : ""
            }`}
          >
            <path
              d="M6 1L11 6L6 11L1 6Z"
              className={
                isDraggingThis
                  ? "fill-white stroke-zinc-950"
                  : isNearPlayhead
                    ? "fill-white stroke-zinc-950"
                    : "fill-zinc-200 stroke-zinc-950 group-hover/kf:fill-white"
              }
              strokeWidth="1.2"
              strokeLinejoin="miter"
            />
          </svg>
        </button>
      );
    });
  };

  // Trim handle pill putih persis gaya egui (muncul saat dipilih atau di-hover)
  const renderTrimHandles = (
    layer: StudioLayer,
    origStart: number,
    origDur: number,
    parentOffset: number,
    isSelected: boolean,
    trackKey: TrackGroupKey,
    origLane: number,
    laneH: number
  ) => {
    if (layer.locked) return null;
    const visClass = isSelected
      ? "opacity-100"
      : "opacity-0 group-hover/clip:opacity-100";
    return (
      <>
        <div
          onPointerDown={(e) =>
            startClipDrag(e, layer, "trim_l", origStart, origDur, parentOffset, trackKey, origLane, laneH, -1)
          }
          className={`absolute inset-y-0 left-0 z-20 flex w-2.5 cursor-ew-resize items-center justify-center transition-opacity ${visClass}`}
        >
          <span className="h-3 w-[2.5px] rounded-full bg-white shadow-xs" />
        </div>
        <div
          onPointerDown={(e) =>
            startClipDrag(e, layer, "trim_r", origStart, origDur, parentOffset, trackKey, origLane, laneH, -1)
          }
          className={`absolute inset-y-0 right-0 z-20 flex w-2.5 cursor-ew-resize items-center justify-center transition-opacity ${visClass}`}
        >
          <span className="h-3 w-[2.5px] rounded-full bg-white shadow-xs" />
        </div>
      </>
    );
  };

  const renderWaveform = (
    layer: StudioLayer,
    widthPx: number,
    clipDur: number,
    activeInPoint: number,
    heightPx: number
  ) => {
    const media = resolveMedia(layer);
    const peaks = media?.waveform_peaks;
    if (!peaks || peaks.length === 0) return null;
    const srcDur = media?.duration_secs ?? Math.max(clipDur, 0.1);
    const spd = Math.max(0.1, layer.media_speed ?? layer.video_speed ?? 1);
    return (
      <WaveformCanvas
        peaks={peaks}
        sourceDuration={srcDur}
        inPoint={activeInPoint}
        clipDuration={clipDur}
        speed={spd}
        reversed={Boolean(layer.video_reversed)}
        volume={layer.audio_volume ?? 1}
        muted={Boolean(layer.audio_muted)}
        widthPx={widthPx}
        heightPx={heightPx}
      />
    );
  };

  return (
    <section
      style={{ height: dockHeight }}
      className="relative flex shrink-0 flex-col border-t border-zinc-800 bg-[#0d0e12] select-none"
    >
      {/* Top Vertical Resize Handle */}
      <div
        onPointerDown={startDockResize}
        title="Geser untuk mengubah tinggi Timeline"
        className="group absolute inset-x-0 -top-1 z-40 flex h-2 cursor-ns-resize items-center justify-center"
      >
        <div className="h-[2px] w-10 rounded-full bg-transparent transition-colors group-hover:bg-zinc-500" />
      </div>

      {/* Header Toolbar — Minimal 2-Cluster ala egui + shadcn/ui (Transport ada di Floating Pill Viewport) */}
      <div className="no-scrollbar flex h-9 shrink-0 items-center justify-between gap-2 overflow-x-auto border-b border-zinc-800/80 bg-zinc-950 px-2.5">
        {/* Kiri: Aksi Klip, Keyframe, Easing, Grup & Breadcrumb */}
        <div className="flex shrink-0 items-center gap-0.5">
          {activeCompoundLayer ? (
            <div className="flex items-center gap-1.5 rounded-md border border-white/25 bg-white/[0.06] px-2 py-0.5 text-xs">
              <button
                type="button"
                onClick={exitCompoundEdit}
                className="cursor-pointer text-zinc-400 transition-colors hover:text-zinc-100"
              >
                Timeline
              </button>
              <span className="text-zinc-600">/</span>
              <span className="flex items-center gap-1 font-medium text-zinc-100">
                <HugeiconsIcon
                  icon={Folder01Icon}
                  size={12}
                  strokeWidth={1.8}
                  className="text-zinc-200"
                />
                <span className="max-w-[120px] truncate">{activeCompoundLayer.name}</span>
              </span>
              <button
                type="button"
                onClick={exitCompoundEdit}
                title="Keluar mode edit grup (Esc)"
                className="ml-1 inline-flex cursor-pointer items-center rounded bg-zinc-800 px-1.5 py-0.5 text-[10px] font-medium text-zinc-200 hover:bg-zinc-700 hover:text-white"
              >
                Esc
              </button>
            </div>
          ) : (
            <>
              <ToolButton
                onClick={onSplitSelected}
                disabled={selectedIds.length !== 1}
                title="Potong klip di playhead (S)"
              >
                <HugeiconsIcon icon={Scissor01Icon} size={14} strokeWidth={1.75} />
              </ToolButton>
              <ToolButton
                onClick={onDuplicateSelected}
                disabled={selectedIds.length === 0}
                title="Duplikat klip terpilih (Ctrl+D)"
              >
                <HugeiconsIcon icon={Copy01Icon} size={14} strokeWidth={1.75} />
              </ToolButton>
              <ToolButton
                onClick={onDeleteSelected}
                disabled={selectedIds.length === 0}
                danger
                title="Hapus klip terpilih (Del)"
              >
                <HugeiconsIcon icon={Delete02Icon} size={14} strokeWidth={1.75} />
              </ToolButton>

              <div className="mx-1 h-4 w-px bg-zinc-800" />

              <button
                type="button"
                disabled={!isVisualSelected || !playheadInsideSelected}
                onClick={() => {
                  if (selectedLayer) onToggleKeyframe(selectedLayer.id);
                }}
                title={
                  !isVisualSelected
                    ? "Pilih layer visual untuk keyframe"
                    : hasKeyframeAtPlayhead
                      ? "Hapus keyframe di playhead"
                      : "Tambah keyframe di playhead"
                }
                className={`inline-flex h-7 w-7 items-center justify-center rounded-md transition-colors disabled:pointer-events-none disabled:opacity-35 ${
                  hasKeyframeAtPlayhead
                    ? "cursor-pointer bg-white/15 text-white hover:bg-white/20"
                    : "cursor-pointer text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
                }`}
              >
                <HugeiconsIcon
                  icon={hasKeyframeAtPlayhead ? KeyframeRemoveIcon : KeyframeAddIcon}
                  size={14}
                  strokeWidth={1.8}
                />
              </button>
              <ToolButton
                disabled={!canEase}
                onClick={() => {
                  if (canEase) onCurveModeChange(!curveMode);
                }}
                active={canEase && curveMode}
                title={
                  curveTarget?.kind === "transition"
                    ? "Pilih kurva easing transisi di panel kanan"
                    : curveTarget?.kind === "keyframe"
                      ? "Pilih kurva easing keyframe di panel kanan"
                      : "Arahkan playhead ke keyframe, segmen animasi, atau transisi untuk mengatur kurva"
                }
              >
                <HugeiconsIcon icon={EaseInOutIcon} size={14} strokeWidth={1.8} />
              </ToolButton>
              <ToolButton onClick={onAddAdjustment} title="Tambah Adjustment / Effect Layer">
                <HugeiconsIcon icon={SparklesIcon} size={14} strokeWidth={1.75} />
              </ToolButton>

              <div className="mx-1 h-4 w-px bg-zinc-800" />

              <ToolButton
                onClick={onGroupSelected}
                disabled={selectedIds.length < 2}
                title="Buat Compound Clip / Grup (Ctrl+G)"
              >
                <HugeiconsIcon icon={Folder01Icon} size={14} strokeWidth={1.75} />
              </ToolButton>
              <ToolButton
                onClick={onUngroupSelected}
                disabled={selectedIds.length !== 1 || !isSelectedGroup}
                title="Pisahkan Grup (Ctrl+Shift+G)"
              >
                <HugeiconsIcon icon={UngroupItemsIcon} size={14} strokeWidth={1.75} />
              </ToolButton>
              {isSelectedGroup && selectedLayer && (
                <ToolButton
                  onClick={() => enterCompoundEdit(selectedLayer)}
                  title="Masuk mode edit isi grup (Double-click)"
                >
                  <span className="text-[11px] text-indigo-300">Edit Group</span>
                </ToolButton>
              )}
            </>
          )}
        </div>

        {/* Kanan: Jumlah Klip & Zoom Timeline */}
        <div className="flex shrink-0 items-center gap-1.5 text-[11px] text-zinc-400">
          <span className="mr-1 text-zinc-500">{layers.length} klip</span>
          <button
            type="button"
            onClick={() => setPxPerSec((z) => Math.max(MIN_ZOOM, z / 1.25))}
            title="Perkecil timeline"
            className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            −
          </button>
          <button
            type="button"
            onClick={fitTimelineToView}
            title="Pas-kan durasi ke lebar layar"
            className="mono min-w-[40px] cursor-pointer rounded-md px-1 py-0.5 text-center text-zinc-200 transition-colors hover:bg-zinc-800 hover:text-white"
          >
            {zoomPct}%
          </button>
          <button
            type="button"
            onClick={() => setPxPerSec((z) => Math.min(MAX_ZOOM, z * 1.25))}
            title="Perbesar timeline"
            className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
          >
            +
          </button>
        </div>
      </div>

      {/* Inline Easing Curve Bar (muncul rapi hanya saat Curve Mode aktif) */}
      <AnimatePresence initial={false}>
        {curveMode && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.14 }}
            className="shrink-0 overflow-hidden border-b border-zinc-800/80 bg-zinc-900/50"
          >
            <div className="no-scrollbar flex items-center gap-2 overflow-x-auto px-3 py-1.5">
              <span className="flex shrink-0 items-center gap-1.5 text-[11px] font-medium text-zinc-300">
                <HugeiconsIcon icon={EaseInOutIcon} size={12} strokeWidth={1.8} className="text-zinc-400" />
                Easing
                {activeEasingTarget && (
                  <span className="mono rounded bg-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-400">
                    {activeEasingTarget.time.toFixed(2)}s
                  </span>
                )}
              </span>
              <div className="flex items-center gap-1">
                {EASING_PRESETS.map((preset) => {
                  const isActive = activeEasingTarget?.easing === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      disabled={!selectedLayer || !activeEasingTarget}
                      onClick={() => {
                        if (selectedLayer && activeEasingTarget) {
                          onSetKeyframeEasing(selectedLayer.id, activeEasingTarget.time, preset.id);
                        }
                      }}
                      className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md border px-2 py-0.5 text-[10px] font-medium transition-colors disabled:pointer-events-none disabled:opacity-35 ${
                        isActive
                          ? "border-zinc-200 bg-zinc-100 text-zinc-950"
                          : "border-zinc-800 bg-zinc-950/70 text-zinc-400 hover:border-zinc-700 hover:text-zinc-100"
                      }`}
                    >
                      <svg width="13" height="13" viewBox="0 0 16 16" className="shrink-0">
                        <path
                          d={preset.path}
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                      </svg>
                      <span>{preset.label}</span>
                    </button>
                  );
                })}
              </div>
              <button
                type="button"
                onClick={() => onCurveModeChange(false)}
                title="Tutup panel kurva"
                className="ml-auto shrink-0 cursor-pointer rounded p-1 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
              >
                <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.8} />
              </button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Body: Kolom Track Header (kiri) + Ruler & Lanes (kanan) */}
      <div ref={bodyRef} className="flex min-h-0 flex-1 overflow-hidden">
        {/* Kolom Header Track (3 track bersih ala shadcn/ui) */}
        <div
          style={{ width: TRACK_HEADER_W }}
          className="flex shrink-0 flex-col border-r border-zinc-800 bg-zinc-950"
        >
          {/* Sudut kiri atas sejajar ruler */}
          <div
            style={{ height: RULER_H }}
            className="flex shrink-0 items-center justify-between border-b border-zinc-800 bg-zinc-900/70 px-3 text-[10px] font-medium text-zinc-400"
          >
            <span>Tracks</span>
            <span className="mono text-[9.5px] text-zinc-500">{layers.length}</span>
          </div>

          {/* List header per track */}
          <div ref={headerListRef} className="flex-1 overflow-y-hidden">
            {tracks.map((tr) => {
              const meta = trackMeta(tr.key);
              const hasClips = tr.clips.length > 0;
              const allVisible = !hasClips || tr.clips.every((c) => c.visible);
              const allLocked = hasClips && tr.clips.every((c) => c.locked);
              const isAudio = tr.key === "audio";
              return (
                <div
                  key={tr.key}
                  style={{ height: tr.laneH * tr.laneCount + 8 }}
                  className="flex items-center justify-between border-b border-zinc-800/70 bg-zinc-950 px-2.5"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <HugeiconsIcon
                      icon={meta.icon}
                      size={13}
                      strokeWidth={1.8}
                      className={`shrink-0 ${meta.iconClass}`}
                    />
                    <span className="truncate text-[11px] font-medium text-zinc-200">
                      {meta.label}
                    </span>
                  </div>
                  <div className="flex items-center gap-0.5">
                    <button
                      type="button"
                      disabled={!hasClips}
                      onClick={() => {
                        for (const c of tr.clips) onToggleVisible(c.id, !allVisible);
                      }}
                      title={
                        isAudio
                          ? allVisible
                            ? "Bisukan track audio"
                            : "Aktifkan track audio"
                          : allVisible
                            ? "Sembunyikan track"
                            : "Tampilkan track"
                      }
                      className={`cursor-pointer rounded p-1 transition-colors hover:bg-zinc-800 disabled:pointer-events-none disabled:opacity-30 ${
                        allVisible
                          ? "text-zinc-500 hover:text-zinc-200"
                          : "text-zinc-300"
                      }`}
                    >
                      <HugeiconsIcon
                        icon={
                          isAudio
                            ? allVisible
                              ? VolumeHighIcon
                              : VolumeMute02Icon
                            : allVisible
                              ? ViewIcon
                              : ViewOffIcon
                        }
                        size={12}
                        strokeWidth={1.75}
                      />
                    </button>
                    <button
                      type="button"
                      disabled={!hasClips}
                      onClick={() => {
                        for (const c of tr.clips) onToggleLock(c.id, !allLocked);
                      }}
                      title={allLocked ? "Buka kunci track" : "Kunci track"}
                      className={`cursor-pointer rounded p-1 transition-colors hover:bg-zinc-800 disabled:pointer-events-none disabled:opacity-30 ${
                        allLocked
                          ? "text-amber-400"
                          : "text-zinc-500 hover:text-zinc-200"
                      }`}
                    >
                      <HugeiconsIcon
                        icon={allLocked ? LockIcon : SquareUnlock01Icon}
                        size={12}
                        strokeWidth={1.75}
                      />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        {/* Area Scrollable Ruler + Track Lanes */}
        <div
          ref={scrollRef}
          onScroll={syncHeaderScroll}
          className="relative flex-1 overflow-auto bg-zinc-950"
        >
          <div style={{ width: contentW }} className="relative min-h-full">
            {/* Time Ruler (sticky di atas, full-width, scroll = zoom, playhead cap sticky di sini) */}
            <div
              ref={rulerRef}
              style={{ height: RULER_H }}
              onPointerDown={startRulerScrub}
              onDoubleClick={fitTimelineToView}
              title="Klik/geser untuk scrub • Scroll untuk zoom • Double-click untuk Fit"
              className={`sticky top-0 z-40 border-b border-zinc-800 bg-zinc-900/95 backdrop-blur-xs ${
                scrubbing ? "cursor-grabbing" : "cursor-ew-resize"
              }`}
            >
              {rulerTicks.map((tk, i) => (
                <div
                  key={i}
                  style={{ left: tk.t * pxPerSec }}
                  className="pointer-events-none absolute bottom-0"
                >
                  <div
                    className={`w-px ${
                      tk.major ? "h-2.5 bg-zinc-500/80" : "h-1.5 bg-zinc-700/70"
                    }`}
                  />
                  {tk.major && (
                    <span className="mono absolute -top-3.5 left-1.5 whitespace-nowrap text-[10px] text-zinc-400">
                      {fmtRulerTick(tk.t, majorStep)}
                    </span>
                  )}
                </div>
              ))}
              {/* Batas akhir durasi scene */}
              <div
                style={{ left: dur * pxPerSec }}
                className="pointer-events-none absolute inset-y-0 w-px bg-white/35"
              />
              {/* Sticky Playhead Cap (tidak pernah hilang saat scroll vertikal) */}
              <div
                style={{ left: cur * pxPerSec }}
                onPointerDown={startRulerScrub}
                className="pointer-events-auto absolute bottom-0 z-50 -translate-x-1/2 cursor-ew-resize"
              >
                <svg
                  viewBox="0 0 12 14"
                  aria-hidden="true"
                  className="block h-[13px] w-[11px] drop-shadow-[0_1px_4px_rgba(99,102,241,0.75)]"
                >
                  <path
                    d="M1 2.5C1 1.67 1.67 1 2.5 1H9.5C10.33 1 11 1.67 11 2.5V8L6 13.5L1 8V2.5Z"
                    className="fill-indigo-400 stroke-indigo-200"
                    strokeWidth="0.9"
                  />
                </svg>
                {scrubbing && (
                  <div className="mono pointer-events-none absolute top-4 left-2.5 rounded border border-zinc-700 bg-zinc-900/95 px-1.5 py-0.5 text-[9.5px] text-zinc-100 shadow-md">
                    {fmtTime(cur)}
                  </div>
                )}
              </div>
            </div>

            {/* Track Lanes */}
            <div className="relative">
              {tracks.map((tr) => {
                const rowH = tr.laneH * tr.laneCount + 8;
                const isVideoReorderTrack = tr.key === "video" && videoReorder !== null;
                const videoClipsSorted =
                  tr.key === "video"
                    ? [...tr.clips].sort((a, b) => (a.start || 0) - (b.start || 0))
                    : [];

                return (
                  <div
                    key={tr.key}
                    ref={(el) => {
                      laneElRefs.current[tr.key] = el;
                    }}
                    style={{ height: rowH }}
                    className="relative border-b border-zinc-800/70 bg-zinc-950"
                  >
                    {/* Highlight lane target hanya saat klip benar-benar diseret pindah baris */}
                    {drag &&
                      drag.kind === "move" &&
                      drag.trackKey === tr.key &&
                      drag.targetLane !== drag.origLane &&
                      tr.key !== "video" && (
                        <div
                          style={{
                            top: 4 + drag.targetLane * tr.laneH,
                            height: tr.laneH - 4,
                          }}
                          className="pointer-events-none absolute inset-x-0 z-10 border-y border-zinc-500/50 bg-zinc-800/35"
                        />
                      )}
                    {/* Garis grid vertikal halus per major tick */}
                    {rulerTicks
                      .filter((tk) => tk.major && tk.t > 0)
                      .map((tk, i) => (
                        <div
                          key={i}
                          style={{ left: tk.t * pxPerSec }}
                          className="pointer-events-none absolute inset-y-0 w-px bg-zinc-800/40"
                        />
                      ))}

                    {/* Area di luar durasi scene sedikit diredupkan */}
                    <div
                      style={{ left: dur * pxPerSec }}
                      className="pointer-events-none absolute inset-y-0 right-0 bg-zinc-950/45"
                    />

                    {/* Mode Susun Ulang CapCut pada Track Video Utama (persis egui) */}
                    {isVideoReorderTrack && videoReorder ? (
                      <div className="absolute inset-0 z-20 flex items-center bg-zinc-950/92">
                        {(() => {
                          const cardSize = Math.max(38, tr.laneH - 6);
                          const gap = 6;
                          const stepPx = cardSize + gap;
                          const others = videoReorder.orderedIds.filter(
                            (id) => id !== videoReorder.clipId
                          );
                          const clipMap = new Map(tr.clips.map((c) => [c.id, c]));
                          const targetSlotX = videoReorder.anchorX + videoReorder.targetIdx * stepPx;
                          const draggedLayer = clipMap.get(videoReorder.clipId);
                          const draggedThumb = draggedLayer
                            ? resolveMedia(draggedLayer)?.thumbnail_data_url
                            : null;

                          return (
                            <>
                              {/* Slot target putus-putus */}
                              <div
                                style={{
                                  left: targetSlotX,
                                  width: cardSize,
                                  height: cardSize,
                                }}
                                className="pointer-events-none absolute rounded-md border border-dashed border-white/45 bg-white/[0.06] transition-[left] duration-150 ease-out"
                              />
                              {others.map((oid, idx) => {
                                const slot = idx >= videoReorder.targetIdx ? idx + 1 : idx;
                                const x = videoReorder.anchorX + slot * stepPx;
                                const cl = clipMap.get(oid);
                                const thumb = cl ? resolveMedia(cl)?.thumbnail_data_url : null;
                                const cDur = cl?.duration ?? 0;
                                return (
                                  <div
                                    key={oid}
                                    style={{
                                      left: x,
                                      width: cardSize,
                                      height: cardSize,
                                    }}
                                    className="absolute overflow-hidden rounded-md border border-zinc-700 bg-zinc-900 transition-[left] duration-150 ease-out"
                                  >
                                    {thumb ? (
                                      <img
                                        src={thumb}
                                        alt={cl?.name ?? ""}
                                        className="h-full w-full object-cover"
                                      />
                                    ) : (
                                      <div className="flex h-full w-full items-center justify-center text-zinc-300">
                                        <HugeiconsIcon icon={Video01Icon} size={14} strokeWidth={1.75} />
                                      </div>
                                    )}
                                    <span className="mono absolute inset-x-0 bottom-0 bg-zinc-950/80 py-[1px] text-center text-[8.5px] leading-tight text-zinc-200">
                                      {cDur.toFixed(1)}s
                                    </span>
                                  </div>
                                );
                              })}
                              {draggedLayer && (
                                <div
                                  style={{
                                    left: videoReorder.pointerX - cardSize * 0.5,
                                    width: cardSize,
                                    height: cardSize,
                                  }}
                                  className="pointer-events-none absolute z-30 scale-110 overflow-hidden rounded-md border border-white/75 bg-[#1c1c22] shadow-2xl ring-1 ring-white/40"
                                >
                                  {draggedThumb ? (
                                    <img
                                      src={draggedThumb}
                                      alt={draggedLayer.name}
                                      className="h-full w-full object-cover"
                                    />
                                  ) : (
                                    <div className="flex h-full w-full items-center justify-center text-zinc-100">
                                      <HugeiconsIcon icon={Video01Icon} size={14} strokeWidth={1.8} />
                                    </div>
                                  )}
                                  <span className="mono absolute inset-x-0 bottom-0 bg-black/85 py-[1px] text-center text-[8.5px] font-medium leading-tight text-white">
                                    {(draggedLayer.duration ?? 0).toFixed(1)}s
                                  </span>
                                </div>
                              )}
                            </>
                          );
                        })()}
                      </div>
                    ) : (
                      tr.clips.map((layer) => {
                        const isDragging = drag?.id === layer.id;
                        const origStart = Math.max(0, layer.start || 0);
                        const origDur = layer.duration ?? Math.max(0.2, dur - origStart);
                        const s = isDragging ? drag.start : origStart;
                        const d = isDragging ? drag.duration : origDur;
                        const leftPx = s * pxPerSec;
                        const widthPx = Math.max(24, d * pxPerSec);
                        const laneIdx = tr.clipLanes.get(layer.id) ?? 0;
                        let otherMaxLane = -1;
                        for (const [cid, clane] of tr.clipLanes.entries()) {
                          if (cid !== layer.id && clane > otherMaxLane) otherMaxLane = clane;
                        }
                        const topPx = 4 + laneIdx * tr.laneH;
                        const isSelected = selectedSet.has(layer.id);
                        const isCompound = isCompoundLayer(layer);
                        const isActiveCompound = activeCompoundId === layer.id;
                        const isDimmedByIsolation =
                          activeCompoundId !== null && !isActiveCompound;

                        // ==============================================================
                        // COMPOUND CLIP / GROUP (persis konsep egui):
                        // - Selalu menampakkan child-child di dalam bingkai grup!
                        // - Mode normal: geser/trim seluruh grup; double-click masuk Edit Group.
                        // - Mode Edit Group: setiap child bisa diklik, digeser, di-trim, & keyframe!
                        // ==============================================================
                        if (isCompound && layer.children && layer.children.length > 0) {
                          const groupChildren = layer.children;
                          return (
                            <div
                              key={layer.id}
                              style={{
                                left: leftPx,
                                top: topPx,
                                width: widthPx,
                                height: tr.laneH - 4,
                              }}
                              onDoubleClick={(e) => {
                                e.stopPropagation();
                                if (!isActiveCompound) enterCompoundEdit(layer);
                              }}
                              onPointerDown={(e) => {
                                if (!isActiveCompound) {
                                  startClipDrag(
                                    e,
                                    layer,
                                    "move",
                                    origStart,
                                    origDur,
                                    0,
                                    tr.key,
                                    laneIdx,
                                    tr.laneH,
                                    otherMaxLane
                                  );
                                }
                              }}
                              title={
                                isActiveCompound
                                  ? `Mode Edit Grup: ${layer.name} (Esc untuk keluar)`
                                  : `Grup ${layer.name} (${groupChildren.length} klip) — double-click untuk edit isi`
                              }
                              className={`group/clip absolute overflow-hidden rounded-md border-[1.5px] transition-colors ${
                                isActiveCompound
                                  ? "z-30 border-white/70 bg-[#121216] shadow-[0_0_0_1px_rgba(255,255,255,0.2)]"
                                  : isSelected
                                    ? "z-20 border-white/70 bg-[#1a1a20] shadow-[0_0_0_1px_rgba(255,255,255,0.2)]"
                                    : "border-zinc-700 bg-zinc-900/90 hover:border-zinc-500"
                              } ${
                                isDimmedByIsolation
                                  ? "opacity-25"
                                  : !layer.visible
                                    ? "opacity-40"
                                    : ""
                              } ${
                                !isActiveCompound
                                  ? layer.locked
                                    ? "cursor-not-allowed"
                                    : isDragging
                                      ? "cursor-grabbing"
                                      : "cursor-grab"
                                  : ""
                              }`}
                            >
                              {/* Render seluruh child di dalam bingkai grup */}
                              {groupChildren.map((ch) => {
                                const chDragging = drag?.id === ch.id;
                                const chOrigStart = Math.max(0, ch.start || 0);
                                const chOrigDur =
                                  ch.duration ?? Math.max(0.2, d - chOrigStart);
                                const cs = chDragging ? drag.start : chOrigStart;
                                const cd = chDragging ? drag.duration : chOrigDur;
                                const chLeft = cs * pxPerSec;
                                const chWidth = Math.max(20, cd * pxPerSec);
                                const chSelected = selectedSet.has(ch.id);

                                return (
                                  <div
                                    key={ch.id}
                                    style={{
                                      left: chLeft,
                                      width: chWidth,
                                      top: 1,
                                      bottom: 1,
                                    }}
                                    onPointerDown={(e) => {
                                      if (isActiveCompound) {
                                        startClipDrag(
                                          e,
                                          ch,
                                          "move",
                                          chOrigStart,
                                          chOrigDur,
                                          s,
                                          tr.key,
                                          laneIdx,
                                          tr.laneH,
                                          -1
                                        );
                                      }
                                    }}
                                    className={`group/clip absolute flex items-center overflow-hidden rounded-[4px] border px-2 text-[10.5px] transition-colors ${clipTone(
                                      ch.kind,
                                      isActiveCompound && chSelected
                                    )} ${
                                      isActiveCompound
                                        ? chSelected
                                          ? "z-20"
                                          : ""
                                        : "pointer-events-none"
                                    } ${
                                      isActiveCompound
                                        ? ch.locked
                                          ? "cursor-not-allowed opacity-50"
                                          : "cursor-grab active:cursor-grabbing"
                                        : ""
                                    }`}
                                  >
                                    <span className="truncate font-normal text-zinc-200">
                                      {ch.name} ({cd.toFixed(1)}s)
                                    </span>
                                    {isActiveCompound && renderKeyframeDiamonds(ch, s + cs, cd)}
                                    {isActiveCompound &&
                                      renderTrimHandles(
                                        ch,
                                        chOrigStart,
                                        chOrigDur,
                                        s,
                                        chSelected,
                                        tr.key,
                                        laneIdx,
                                        tr.laneH
                                      )}
                                  </div>
                                );
                              })}

                              {/* Trim handles luar milik grup (saat mode normal) */}
                              {!isActiveCompound &&
                                renderTrimHandles(
                                  layer,
                                  origStart,
                                  origDur,
                                  0,
                                  isSelected,
                                  tr.key,
                                  laneIdx,
                                  tr.laneH
                                )}

                              {/* Live timing badge saat grup digeser/di-trim */}
                              {isDragging && !isActiveCompound && (
                                <span className="mono pointer-events-none absolute right-2 top-1/2 z-30 -translate-y-1/2 rounded bg-zinc-950/90 px-1.5 py-0.5 text-[9.5px] text-zinc-200">
                                  {s.toFixed(2)}s • {d.toFixed(2)}s
                                </span>
                              )}
                            </div>
                          );
                        }

                        // Klip tunggal standar
                        const mediaAsset = resolveMedia(layer);
                        const activeInPoint =
                          isDragging && drag.inPoint != null
                            ? drag.inPoint
                            : Math.max(0, layer.in_point ?? 0);
                        const clipSpeed = Math.max(0.1, layer.media_speed ?? layer.video_speed ?? 1);
                        const isVideoClip = layer.kind === "video";
                        const isAudioClip = layer.kind === "audio";
                        const clipH = tr.laneH - 4;
                        const hasVideoWaveform =
                          isVideoClip && Boolean(mediaAsset?.waveform_peaks?.length);

                        return (
                          <div
                            key={layer.id}
                            style={{
                              left: leftPx,
                              top: topPx,
                              width: widthPx,
                              height: clipH,
                            }}
                            onPointerDown={(e) => {
                              if (
                                tr.key === "video" &&
                                videoClipsSorted.length >= 2 &&
                                !e.altKey &&
                                !e.shiftKey
                              ) {
                                startVideoReorder(e, layer, videoClipsSorted, tr.laneH);
                              } else {
                                startClipDrag(
                                  e,
                                  layer,
                                  "move",
                                  origStart,
                                  origDur,
                                  0,
                                  tr.key,
                                  laneIdx,
                                  tr.laneH,
                                  otherMaxLane
                                );
                              }
                            }}
                            className={`group/clip absolute flex overflow-hidden rounded-md border text-[10.5px] transition-colors ${
                              isVideoClip ? "items-start px-1.5 pt-1" : "items-center px-2"
                            } ${clipTone(layer.kind, isSelected)} ${isSelected ? "z-20" : ""} ${
                              isDimmedByIsolation
                                ? "opacity-25"
                                : !layer.visible
                                  ? "opacity-40"
                                  : ""
                            } ${
                              layer.locked
                                ? "cursor-not-allowed"
                                : isDragging
                                  ? "cursor-grabbing"
                                  : "cursor-grab"
                            }`}
                          >
                            {/* Video Utama: Filmstrip thumbnail object-cover murni */}
                            {isVideoClip && mediaAsset?.thumbnail_data_url && (
                              <VideoFilmstrip
                                thumbnailUrl={mediaAsset.thumbnail_data_url}
                                widthPx={widthPx}
                                heightPx={clipH}
                                mediaWidth={mediaAsset.width}
                                mediaHeight={mediaAsset.height}
                                inPoint={activeInPoint}
                                speed={clipSpeed}
                                pxPerSec={pxPerSec}
                              />
                            )}

                            {/* Video Utama: Strip waveform audio 12px putih bersih di bawah klip */}
                            {hasVideoWaveform && (
                              <div className="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-3 border-t border-black/50 bg-black/65">
                                {renderWaveform(layer, widthPx, d, activeInPoint, 12)}
                              </div>
                            )}

                            {/* Track Audio: Waveform simetris terpusat HiDPI Canvas (putih bersih) */}
                            {isAudioClip && (
                              <div className="pointer-events-none absolute inset-0 z-0 opacity-90">
                                {renderWaveform(layer, widthPx, d, activeInPoint, clipH)}
                              </div>
                            )}

                            {/* Label klip bersih: Nama (3.0s) */}
                            <div
                              className={`relative z-10 flex min-w-0 flex-1 items-center gap-1.5 ${
                                isVideoClip || isAudioClip
                                  ? "max-w-full"
                                  : ""
                              }`}
                            >
                              <span
                                className={`truncate font-normal ${
                                  isVideoClip
                                    ? "rounded bg-zinc-950/65 px-1.5 py-[1px] text-[10px] font-medium text-zinc-100 backdrop-blur-[2px]"
                                    : isAudioClip
                                      ? "rounded bg-zinc-950/60 px-1.5 py-[0.5px] text-[10px] text-zinc-100"
                                      : "text-zinc-200"
                                }`}
                              >
                                {layer.name} ({d.toFixed(1)}s)
                              </span>
                              {layer.locked && (
                                <HugeiconsIcon
                                  icon={LockIcon}
                                  size={10}
                                  strokeWidth={1.8}
                                  className="shrink-0 text-amber-400"
                                />
                              )}
                            </div>

                            {/* Live timing badge saat drag/trim */}
                            {isDragging && (
                              <span className="mono relative z-20 ml-1 shrink-0 rounded bg-zinc-950/90 px-1.5 py-0.5 text-[9.5px] text-zinc-200">
                                {s.toFixed(2)}s • {d.toFixed(2)}s
                              </span>
                            )}

                            {/* Indikator batas amber saat trim menyentuh batas awal/akhir media */}
                            {isDragging && drag.hitLimit === "left" && (
                              <div className="pointer-events-none absolute inset-y-0 left-0 z-30 w-[3px] bg-amber-400 shadow-[0_0_8px_rgba(251,191,36,0.85)]" />
                            )}
                            {isDragging && drag.hitLimit === "right" && (
                              <div className="pointer-events-none absolute inset-y-0 right-0 z-30 w-[3px] bg-amber-400 shadow-[0_0_8px_rgba(251,191,36,0.85)]" />
                            )}

                            {/* Keyframe diamonds */}
                            {renderKeyframeDiamonds(layer, s, d)}

                            {/* Trim handle pill putih kiri & kanan */}
                            {renderTrimHandles(
                              layer,
                              origStart,
                              origDur,
                              0,
                              isSelected,
                              tr.key,
                              laneIdx,
                              tr.laneH
                            )}
                          </div>
                        );
                      })
                    )}

                    {/* Tombol Transisi [|] 20×20 di antara klip Video Utama yang bersebelahan (persis egui) */}
                    {tr.key === "video" &&
                      !isVideoReorderTrack &&
                      videoClipsSorted.length >= 2 &&
                      videoClipsSorted.slice(0, -1).map((clipA, i) => {
                        const clipB = videoClipsSorted[i + 1];
                        const aEnd = (clipA.start || 0) + (clipA.duration ?? 0);
                        const bStart = clipB.start || 0;
                        if (Math.abs(bStart - aEnd) > 0.12) return null;
                        const seamX = bStart * pxPerSec;
                        const existingTr =
                          transitionLayers.find(
                            (t) =>
                              t.transition_target_a === clipA.id &&
                              t.transition_target_b === clipB.id
                          ) ??
                          transitionLayers.find((t) => {
                            const mid = (t.start ?? 0) + (t.duration ?? 0.6) * 0.5;
                            return Math.abs(mid - bStart) <= 0.25;
                          }) ??
                          null;
                        const seamSelected = Boolean(existingTr && selectedSet.has(existingTr.id));
                        return (
                          <button
                            key={`seam-${clipA.id}-${clipB.id}`}
                            type="button"
                            style={{
                              left: seamX,
                              top: 4 + (tr.laneH - 4) * 0.5,
                            }}
                            onPointerDown={(e) => e.stopPropagation()}
                            onClick={(e) => {
                              e.stopPropagation();
                              if (onOpenTransitionBoundary) {
                                onOpenTransitionBoundary({
                                  clipAId: clipA.id,
                                  clipBId: clipB.id,
                                  cutTime: bStart,
                                  existingTransitionId: existingTr?.id ?? null,
                                });
                              } else {
                                onSelectNode(existingTr?.id ?? clipB.id, false);
                              }
                            }}
                            title={
                              existingTr
                                ? `Ubah transisi antar klip (${clipA.name} → ${clipB.name})`
                                : `Tambah transisi antar klip (${clipA.name} → ${clipB.name})`
                            }
                            className={`absolute z-30 flex h-5 w-5 -translate-x-1/2 -translate-y-1/2 cursor-pointer items-center justify-center rounded-[5px] border shadow-sm transition-transform hover:scale-110 ${
                              seamSelected
                                ? "border-white bg-white text-zinc-950 ring-2 ring-white/40"
                                : existingTr
                                  ? "border-amber-300 bg-amber-300 text-zinc-950 hover:bg-amber-200"
                                  : "border-zinc-300 bg-white text-zinc-900 hover:border-white hover:bg-white"
                            }`}
                          >
                            <svg
                              viewBox="0 0 12 12"
                              aria-hidden="true"
                              className="h-3 w-3"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="1.5"
                              strokeLinecap="round"
                            >
                              <path d="M6 2V10" />
                              <path d="M3.2 4.2L1.6 6L3.2 7.8" />
                              <path d="M8.8 4.2L10.4 6L8.8 7.8" />
                            </svg>
                          </button>
                        );
                      })}
                  </div>
                );
              })}

              {/* Snap Guide Line (garis tipis elegan saat magnet aktif) */}
              {drag?.snapLineTime != null && (
                <div
                  style={{ left: drag.snapLineTime * pxPerSec }}
                  className="pointer-events-none absolute inset-y-0 z-30 w-px bg-zinc-300/80"
                />
              )}
            </div>

            {/* Playhead Hairline — selalu sejajar dengan sticky playhead cap di ruler */}
            <div
              style={{ left: cur * pxPerSec }}
              className="pointer-events-none absolute top-[24px] bottom-0 z-30 w-[1.5px] -translate-x-1/2 bg-white/95"
            />
          </div>
        </div>
      </div>
    </section>
  );
}
