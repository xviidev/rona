import { REEL_Z_OVERLAY_BASE, laneFromNodeZ, partitionReelLayers } from "../lib/reel-tracks";
import { playbackClockStore } from "../lib/playback-clock";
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
const MAX_ZOOM = 1400;
const DEFAULT_ZOOM = 96;
const TRACK_HEADER_W = 152;
const RULER_H = 32;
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
  isMobile?: boolean;
  activeCompoundId: string | null;
  curveMode: boolean;
  onActiveCompoundChange: (groupId: string | null) => void;
  onCurveModeChange: (active: boolean) => void;
  onPlayToggle: () => void;
  toolbarSlot?: React.ReactNode;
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
  onSetNodesZ?: (updates: Array<{ id: string; z: number }>) => void | Promise<void>;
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

function rulerStepSpec(zoom: number, fps: number): [number, number] {
  const f = Math.max(1, Math.round(fps || 30));
  if (zoom >= 900) return [5 / f, 5];   // 1-frame minor ticks, 5-frame major labels
  if (zoom >= 520) return [10 / f, 5];  // 2-frame minor ticks, 10-frame major labels
  if (zoom >= 280) return [0.5, 5];     // 0.1s minor ticks
  if (zoom >= 130) return [1, 5];       // 0.2s minor ticks
  if (zoom >= 60) return [2, 4];        // 0.5s minor ticks
  if (zoom >= 28) return [5, 5];        // 1s minor ticks
  return [10, 5];                       // 2s minor ticks
}

function fmtRulerTick(t: number, majorStep: number, fps: number): string {
  const f = Math.max(1, Math.round(fps || 30));
  if (majorStep < 0.45) {
    const totalFrames = Math.round(t * f);
    const secs = Math.floor(totalFrames / f);
    const remFrames = totalFrames % f;
    const mins = Math.floor(secs / 60);
    const remSecs = secs % 60;
    const base = mins > 0 ? `${mins}:${String(remSecs).padStart(2, "0")}` : `${remSecs}s`;
    return remFrames === 0 ? base : `${base}+${remFrames}f`;
  }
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
    z: clip.z ?? 0,
    prev:
      clipLanesState.get(clip.id) ??
      (trackKey === "overlay" ? laneFromNodeZ(clip.z) : undefined),
  }));
  ordered.sort((a, b) => {
    const aNotPrio = prioId === a.clip.id ? 0 : 1;
    const bNotPrio = prioId === b.clip.id ? 0 : 1;
    if (aNotPrio !== bNotPrio) return aNotPrio - bNotPrio;
    if (trackKey === "overlay") {
      // Samakan 100% dengan LayersPanel & rona-core: node dengan frame.z lebih kecil
      // selalu menempati lane lebih bawah daripada node dengan frame.z lebih besar
      // (termasuk saat node lama masih z=0 dan node baru z>=2000).
      if (a.z !== b.z) return a.z - b.z;
    }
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

// 3 Track Utama proporsional enterprise (Video Utama 48px, Audio 28px, Overlay 24px)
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
        label: "Audio",
        laneH: 28,
        icon: MusicNote01Icon,
        iconClass: "text-zinc-400",
      };
    default:
      return {
        label: "Overlay",
        laneH: 24,
        icon: TextIcon,
        iconClass: "text-zinc-400",
      };
  }
}

// Palet klip monokrom enterprise dengan depth & top highlight halus
function clipTone(kind: string, selected = false) {
  if (selected) {
    return "bg-gradient-to-b from-[#23232a] to-[#18181e] border-white/80 text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.14),0_0_0_1px_rgba(255,255,255,0.22),0_4px_12px_rgba(0,0,0,0.45)]";
  }
  switch (kind) {
    case "video":
      return "bg-zinc-900/95 hover:bg-zinc-800/95 border-zinc-700/80 hover:border-zinc-500/90 text-zinc-100 shadow-[inset_0_1px_0_rgba(255,255,255,0.06)]";
    case "audio":
      return "bg-[#121216] hover:bg-zinc-900 border-zinc-800/90 hover:border-zinc-600/80 text-zinc-300 shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]";
    case "effect":
      return "bg-gradient-to-b from-[#1a1a20] to-[#131317] hover:from-[#202028] hover:to-[#18181e] border-zinc-700/85 hover:border-zinc-500 text-zinc-100 shadow-[inset_0_1px_0_rgba(255,255,255,0.07)]";
    default:
      return "bg-gradient-to-b from-[#18181d] to-[#121216] hover:from-[#1f1f26] hover:to-[#17171c] border-zinc-700/75 hover:border-zinc-500/85 text-zinc-200 shadow-[inset_0_1px_0_rgba(255,255,255,0.05)]";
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
    <motion.button
      type="button"
      whileTap={disabled ? undefined : { scale: 0.92 }}
      transition={{ type: "spring", stiffness: 550, damping: 32 }}
      onClick={onClick}
      disabled={disabled}
      title={title}
      className={`inline-flex h-6.5 items-center justify-center gap-1.5 rounded-md px-2 text-xs font-medium transition-colors disabled:pointer-events-none disabled:opacity-30 ${
        active
          ? "bg-zinc-100 text-zinc-950 shadow-[0_1px_4px_rgba(255,255,255,0.16)]"
          : danger
            ? "cursor-pointer text-zinc-400 hover:bg-red-500/12 hover:text-red-400"
            : "cursor-pointer text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-100"
      }`}
    >
      {children}
    </motion.button>
  );
}

export function TimelineDock({
  state,
  isMobile = false,
  activeCompoundId,
  curveMode,
  onActiveCompoundChange,
  onCurveModeChange,
  onPlayToggle: _onPlayToggle,
  toolbarSlot,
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
  onSetNodesZ,
  onSetTiming,
  onToggleKeyframe,
  onMoveKeyframe,
  onSetKeyframeEasing,
  onReorderVideoClip,
  onOpenTransitionBoundary,
}: TimelineDockProps) {
  const [dockHeight, setDockHeight] = useState(isMobile ? 152 : DEFAULT_DOCK_H);

  useEffect(() => {
    setDockHeight((prev) => (isMobile ? Math.min(prev, 168) : Math.max(prev, DEFAULT_DOCK_H)));
  }, [isMobile]);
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
  const lastSeenOverlayZRef = useRef<Map<string, number>>(new Map());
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
  const playheadCapRef = useRef<HTMLDivElement | null>(null);
  const playheadHairlineRef = useRef<HTMLDivElement | null>(null);
  const [cachedRanges, setCachedRanges] = useState<[number, number][]>(() =>
    playbackClockStore.get().cachedRanges
  );
  const [diskCachedRanges, setDiskCachedRanges] = useState<[number, number][]>(() =>
    playbackClockStore.get().diskCachedRanges
  );
  const lastCacheKeyRef = useRef("");

  // 60Hz DOM-direct playhead update + AE-style RAM Preview green bar subscription (0× re-render semua klip)
  useEffect(() => {
    return playbackClockStore.subscribe((live) => {
      if (live.isPlaying) {
        const px = `${live.time * pxPerSec}px`;
        if (playheadCapRef.current) playheadCapRef.current.style.left = px;
        if (playheadHairlineRef.current) playheadHairlineRef.current.style.left = px;
        const sc = scrollRef.current;
        if (sc) {
          const playheadX = live.time * pxPerSec;
          const viewL = sc.scrollLeft;
          const viewR = viewL + sc.clientWidth;
          if (playheadX > viewR - 48 || playheadX < viewL + 12) {
            sc.scrollLeft = Math.max(0, playheadX - sc.clientWidth * 0.18);
          }
        }
      }
      const ranges = live.cachedRanges;
      const diskRanges = live.diskCachedRanges;
      const key =
        ranges.map((r) => `${r[0].toFixed(2)}-${r[1].toFixed(2)}`).join("|") +
        "#" +
        diskRanges.map((r) => `${r[0].toFixed(2)}-${r[1].toFixed(2)}`).join("|");
      if (key !== lastCacheKeyRef.current) {
        lastCacheKeyRef.current = key;
        setCachedRanges(ranges);
        setDiskCachedRanges(diskRanges);
      }
    });
  }, [pxPerSec]);
  const fps = Math.max(1, Math.round(state?.scene.fps ?? 30));
  const playing = state?.clock.is_playing ?? false;
  const selectedIds = state?.selected ?? [];
  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const layers = state?.layers ?? [];
  const zoomPct = Math.round((pxPerSec / DEFAULT_ZOOM) * 100);
  const timelineMaxTime = useMemo(() => {
    let maxEnd = dur;
    const walk = (nodes: StudioLayer[], offset: number) => {
      for (const n of nodes) {
        const s = offset + Math.max(0, n.start || 0);
        const e = s + Math.max(0.2, n.duration ?? Math.max(0.2, dur - s));
        if (e > maxEnd) maxEnd = e;
        if (n.children?.length) walk(n.children, s);
      }
    };
    walk(layers, 0);
    if (drag) {
      const dragEnd = drag.start + drag.duration;
      if (dragEnd > maxEnd) maxEnd = dragEnd;
    }
    if (cur > maxEnd) maxEnd = cur;
    return maxEnd;
  }, [layers, dur, drag, cur]);

  const contentW = Math.max(viewportW, Math.ceil((timelineMaxTime + 6) * pxPerSec));

  // State untuk custom monochrome motion scrollbar (overlay tanpa menggeser tinggi baris)
  const [scrollMetrics, setScrollMetrics] = useState({
    left: 0,
    top: 0,
    scrollW: 0,
    scrollH: 0,
    clientW: 0,
    clientH: 0,
  });
  const [scrollActive, setScrollActive] = useState(false);
  const [scrollHover, setScrollHover] = useState<"h" | "v" | null>(null);
  const scrollHideTimerRef = useRef<number | null>(null);

  const refreshScrollMetrics = useCallback(() => {
    const sc = scrollRef.current;
    if (!sc) return;
    setScrollMetrics({
      left: sc.scrollLeft,
      top: sc.scrollTop,
      scrollW: sc.scrollWidth,
      scrollH: sc.scrollHeight,
      clientW: sc.clientWidth,
      clientH: sc.clientHeight,
    });
  }, []);

  const bumpScrollActive = useCallback(() => {
    setScrollActive(true);
    if (scrollHideTimerRef.current) window.clearTimeout(scrollHideTimerRef.current);
    scrollHideTimerRef.current = window.setTimeout(() => {
      setScrollActive(false);
    }, 900);
  }, []);

  useEffect(() => {
    refreshScrollMetrics();
  }, [contentW, dockHeight, layers.length, pxPerSec, viewportW, refreshScrollMetrics]);

  // Auto-scroll mengikuti playhead saat playback atau tick berjalan keluar viewport
  useEffect(() => {
    const sc = scrollRef.current;
    if (!sc || !playing || scrubbingRef.current) return;
    const playheadX = cur * pxPerSec;
    const viewL = sc.scrollLeft;
    const viewR = viewL + sc.clientWidth;
    if (playheadX > viewR - 48 || playheadX < viewL + 12) {
      const targetLeft = Math.max(0, playheadX - sc.clientWidth * 0.18);
      sc.scrollLeft = targetLeft;
      refreshScrollMetrics();
    }
  }, [cur, playing, pxPerSec, refreshScrollMetrics]);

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
    const partitioned = partitionReelLayers(layers);
    buckets.overlay = partitioned.overlay;
    buckets.video = partitioned.video;
    buckets.audio = partitioned.audio;
    // Bersihkan entri lane untuk klip yang benar-benar sudah dihapus (bukan hanya root layers)
    const liveIds = new Set<string>([
      ...buckets.overlay.map((c) => c.id),
      ...buckets.video.map((c) => c.id),
      ...buckets.audio.map((c) => c.id),
    ]);
    for (const id of Array.from(clipLanesStateRef.current.keys())) {
      if (!liveIds.has(id)) clipLanesStateRef.current.delete(id);
    }
    for (const id of Array.from(lastSeenOverlayZRef.current.keys())) {
      if (!liveIds.has(id)) lastSeenOverlayZRef.current.delete(id);
    }
    // Sinkronisasi dua arah: saat node.frame.z berubah dari luar (LayersPanel / Undo / Redo),
    // perbarui lane overlay agar posisi bar Timeline selalu cocok dengan urutan Z di Rona.
    for (const clip of buckets.overlay) {
      if (clip.z === undefined) continue;
      const prevZ = lastSeenOverlayZRef.current.get(clip.id);
      if (prevZ !== clip.z) {
        lastSeenOverlayZRef.current.set(clip.id, clip.z);
        const zLane = laneFromNodeZ(clip.z);
        if (zLane !== undefined) {
          clipLanesStateRef.current.set(clip.id, zLane);
        }
      }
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

  const [majorStep, subDivs] = useMemo(
    () => rulerStepSpec(pxPerSec, fps),
    [pxPerSec, fps]
  );

  const rulerTicks = useMemo(() => {
    const minorStep = majorStep / subDivs;
    const maxSec = Math.ceil(contentW / pxPerSec);
    const totalSub = Math.min(4000, Math.ceil(maxSec / minorStep));
    const out: Array<{ t: number; major: boolean; mid: boolean }> = [];
    for (let i = 0; i <= totalSub; i++) {
      const rem = i % subDivs;
      out.push({
        t: i * minorStep,
        major: rem === 0,
        mid: subDivs % 2 === 0 && rem === subDivs / 2,
      });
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
    refreshScrollMetrics();
    bumpScrollActive();
  };

  const startScrollbarDrag = (axis: "h" | "v", e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const sc = scrollRef.current;
    if (!sc) return;
    const startPos = axis === "h" ? e.clientX : e.clientY;
    const startScroll = axis === "h" ? sc.scrollLeft : sc.scrollTop;
    const maxScroll =
      axis === "h"
        ? Math.max(1, sc.scrollWidth - sc.clientWidth)
        : Math.max(1, sc.scrollHeight - sc.clientHeight);
    const trackLen = axis === "h" ? Math.max(40, sc.clientWidth - 20) : Math.max(40, sc.clientHeight - RULER_H - 16);
    const thumbLen =
      axis === "h"
        ? Math.max(32, (sc.clientWidth / Math.max(1, sc.scrollWidth)) * trackLen)
        : Math.max(28, (sc.clientHeight / Math.max(1, sc.scrollHeight)) * trackLen);
    const travel = Math.max(1, trackLen - thumbLen);
    setScrollHover(axis);

    const onMove = (me: PointerEvent) => {
      const delta = (axis === "h" ? me.clientX : me.clientY) - startPos;
      const next = Math.max(0, Math.min(maxScroll, startScroll + (delta / travel) * maxScroll));
      if (axis === "h") {
        sc.scrollLeft = next;
      } else {
        sc.scrollTop = next;
        if (headerListRef.current) headerListRef.current.scrollTop = next;
      }
      refreshScrollMetrics();
    };
    const onUp = () => {
      setScrollHover(null);
      bumpScrollActive();
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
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
      return Math.max(0, Math.min(Math.max(dur, timelineMaxTime), x / pxPerSec));
    },
    [dur, timelineMaxTime, pxPerSec]
  );

  const startRulerScrub = (e: React.PointerEvent) => {
    e.preventDefault();
    scrubbingRef.current = true;
    setScrubbing(true);
    const pushTime = (clientX: number) => {
      const sc = scrollRef.current;
      if (sc) {
        const rect = sc.getBoundingClientRect();
        const edge = 32;
        if (clientX > rect.right - edge) {
          sc.scrollLeft += Math.min(28, (clientX - (rect.right - edge)) * 0.45);
          refreshScrollMetrics();
        } else if (clientX < rect.left + edge && sc.scrollLeft > 0) {
          sc.scrollLeft = Math.max(0, sc.scrollLeft - Math.min(28, (rect.left + edge - clientX) * 0.45));
          refreshScrollMetrics();
        }
      }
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
    onSelectNode(layer.id, e.shiftKey);
    if (e.shiftKey) return;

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
    if (e.shiftKey && kind === "move") return;

    const startX = e.clientX;
    const startY = e.clientY;
    const startScrollLeft = scrollRef.current?.scrollLeft ?? 0;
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
    let dragEngaged = kind !== "move";

    if (dragEngaged) {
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
    }

    const onMove = (me: PointerEvent) => {
      if (!dragEngaged) {
        if (Math.hypot(me.clientX - startX, me.clientY - startY) < 4) return;
        dragEngaged = true;
      }
      const scroller = scrollRef.current;
      if (scroller) {
        const sRect = scroller.getBoundingClientRect();
        const edge = 36;
        if (me.clientX > sRect.right - edge) {
          scroller.scrollLeft += Math.min(26, (me.clientX - (sRect.right - edge)) * 0.45);
          refreshScrollMetrics();
        } else if (me.clientX < sRect.left + edge && scroller.scrollLeft > 0) {
          scroller.scrollLeft = Math.max(0, scroller.scrollLeft - Math.min(26, (sRect.left + edge - me.clientX) * 0.45));
          refreshScrollMetrics();
        }
        if (me.clientY > sRect.bottom - 28) {
          scroller.scrollTop += 10;
          if (headerListRef.current) headerListRef.current.scrollTop = scroller.scrollTop;
          refreshScrollMetrics();
        } else if (me.clientY < sRect.top + RULER_H + 24 && scroller.scrollTop > 0) {
          scroller.scrollTop = Math.max(0, scroller.scrollTop - 10);
          if (headerListRef.current) headerListRef.current.scrollTop = scroller.scrollTop;
          refreshScrollMetrics();
        }
      }
      const scrollDeltaX = (scrollRef.current?.scrollLeft ?? startScrollLeft) - startScrollLeft;
      const dt = (me.clientX - startX + scrollDeltaX) / pxPerSec;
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
              if (trackKey === "overlay") {
                const curTopLane = Math.max(otherMaxLane, latestTargetLane, 0);
                const candidate =
                  relY < 0
                    ? Math.min(maxAllowedLane, curTopLane + 1)
                    : Math.min(maxAllowedLane, Math.max(0, curTopLane - Math.floor(relY / laneH)));
                if (candidate !== latestTargetLane) {
                  latestTargetLane = candidate;
                }
              } else {
                const rawLane = Math.floor(relY / laneH);
                const candidate = Math.min(maxAllowedLane, Math.max(0, rawLane));
                const borderY = (latestTargetLane + (candidate > latestTargetLane ? 1 : 0)) * laneH;
                if (candidate !== latestTargetLane && Math.abs(relY - borderY) >= 4) {
                  latestTargetLane = candidate;
                }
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

      if (dragEngaged && canDragVertical && (verticalUnlocked || latestTargetLane !== origLane)) {
        clipLanesStateRef.current.set(layer.id, latestTargetLane);
        priorityClipRef.current = { trackKey, id: layer.id };
        if (trackKey === "overlay" && onSetNodesZ) {
          const overlayTrack = tracks.find((t) => t.key === "overlay");
          if (overlayTrack) {
            const resolved = assignStackableLanes(
              "overlay",
              overlayTrack.clips,
              dur,
              clipLanesStateRef.current,
              null,
              { trackKey: "overlay", id: layer.id },
              true
            );
            const updates: Array<{ id: string; z: number }> = [];
            for (const c of overlayTrack.clips) {
              const lane = resolved.clipLanes.get(c.id) ?? 0;
              const nextZ = REEL_Z_OVERLAY_BASE + Math.max(0, lane);
              if (c.z !== nextZ) {
                updates.push({ id: c.id, z: nextZ });
              }
            }
            if (updates.length > 0) {
              void onSetNodesZ(updates);
            }
          } else {
            void onSetNodesZ([
              { id: layer.id, z: REEL_Z_OVERLAY_BASE + Math.max(0, latestTargetLane) },
            ]);
          }
        }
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
      <div className="no-scrollbar flex h-9 shrink-0 items-center justify-between gap-2 overflow-x-auto border-b border-white/[0.07] bg-[#0b0c10]/95 px-2.5 backdrop-blur-md">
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
                  <span className="text-[11px] font-medium text-zinc-100">Edit Group</span>
                </ToolButton>
              )}
            </>
          )}
          {toolbarSlot && (
            <>
              <div className="mx-1 h-4 w-px bg-zinc-800" />
              {toolbarSlot}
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
          style={{ width: isMobile ? 88 : TRACK_HEADER_W }}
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
                  className="box-border flex items-start justify-between border-b border-zinc-800/70 bg-zinc-950 px-2.5 pt-2"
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

        {/* Area Scrollable Ruler + Track Lanes + Custom Motion Scrollbar */}
        <div
          className="relative flex min-w-0 flex-1 overflow-hidden bg-zinc-950"
          onPointerEnter={() => bumpScrollActive()}
        >
        <div
          ref={scrollRef}
          onScroll={syncHeaderScroll}
          className="no-scrollbar relative flex-1 overflow-auto bg-zinc-950"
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
              {/* Monochrome 2-Tier Playback Cache Track (Muted Graphite = Disk/OPFS, Bright White = VRAM/RAM) */}
              {(cachedRanges.length > 0 || diskCachedRanges.length > 0) && (
                <div className="pointer-events-none absolute inset-x-0 top-0 h-[2.5px] bg-zinc-800/40">
                  {diskCachedRanges.map(([startSec, endSec], idx) => (
                    <div
                      key={`d-${idx}`}
                      style={{
                        left: Math.max(0, startSec * pxPerSec),
                        width: Math.max(2, (endSec - startSec) * pxPerSec),
                      }}
                      className="absolute top-0 h-full bg-zinc-500/75"
                    />
                  ))}
                  {cachedRanges.map(([startSec, endSec], idx) => (
                    <div
                      key={`r-${idx}`}
                      style={{
                        left: Math.max(0, startSec * pxPerSec),
                        width: Math.max(2, (endSec - startSec) * pxPerSec),
                      }}
                      className="absolute top-0 h-full bg-zinc-100/90 shadow-[0_0_6px_rgba(244,244,245,0.35)]"
                    />
                  ))}
                </div>
              )}
              {/* Pro Monochrome 3-Level Hairline Ruler (breathing room between cache bar, labels, and ticks) */}
              {rulerTicks.map((tk, i) => (
                <div
                  key={i}
                  style={{ left: tk.t * pxPerSec }}
                  className="pointer-events-none absolute inset-y-0"
                >
                  {tk.major && (
                    <span className="mono absolute top-[6px] left-1.5 whitespace-nowrap text-[10px] font-medium tracking-tight text-zinc-400/95 tabular-nums">
                      {fmtRulerTick(tk.t, majorStep, fps)}
                    </span>
                  )}
                  <div
                    className={`absolute bottom-0 left-0 w-px ${
                      tk.major
                        ? "h-[8px] bg-zinc-400/70"
                        : tk.mid
                          ? "h-[5px] bg-zinc-600/80"
                          : "h-[3px] bg-zinc-700/80"
                    }`}
                  />
                </div>
              ))}
              {/* Batas akhir durasi scene */}
              <div
                style={{ left: dur * pxPerSec }}
                className="pointer-events-none absolute inset-y-0 w-px bg-white/35"
              />
              {/* Sticky Playhead Cap (tidak pernah hilang saat scroll vertikal) */}
              <div
                ref={playheadCapRef}
                style={{ left: cur * pxPerSec }}
                onPointerDown={startRulerScrub}
                className="pointer-events-auto absolute bottom-0 z-50 -translate-x-1/2 cursor-ew-resize"
              >
                <svg
                  viewBox="0 0 12 14"
                  aria-hidden="true"
                  className="block h-[13px] w-[11px] drop-shadow-[0_1px_4px_rgba(255,255,255,0.4)]"
                >
                  <path
                    d="M1 2.5C1 1.67 1.67 1 2.5 1H9.5C10.33 1 11 1.67 11 2.5V8L6 13.5L1 8V2.5Z"
                    className="fill-white stroke-zinc-300"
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
                    className="box-border relative border-b border-zinc-800/70 bg-zinc-950"
                  >
                    {/* Bayangan bar putus-putus saat klip digeser (posisi asal & slot tujuan) */}
                    {drag &&
                      drag.kind === "move" &&
                      drag.trackKey === tr.key &&
                      tr.key !== "video" && (() => {
                        const laneChanged = drag.targetLane !== drag.origLane;
                        const targetVisualRow =
                          tr.key === "overlay"
                            ? Math.max(0, tr.laneCount - 1 - drag.targetLane)
                            : drag.targetLane;
                        const origVisualRow =
                          tr.key === "overlay"
                            ? Math.max(0, tr.laneCount - 1 - drag.origLane)
                            : drag.origLane;
                        const targetTop = 4 + targetVisualRow * tr.laneH;
                        const origTop = 4 + origVisualRow * tr.laneH;
                        const slotLeft = drag.start * pxPerSec;
                        const slotW = Math.max(24, drag.duration * pxPerSec);
                        const draggedOrigin = tr.clips.find((c) => c.id === drag.id);
                        const origStartVal = Math.max(0, draggedOrigin?.start ?? drag.start);
                        const origDurVal = draggedOrigin?.duration ?? drag.duration;
                        const origLeft = origStartVal * pxPerSec;
                        const origW = Math.max(24, origDurVal * pxPerSec);
                        return (
                          <>
                            {/* Bayangan posisi asal dengan garis putus-putus */}
                            <div
                              style={{
                                left: origLeft,
                                top: origTop,
                                width: origW,
                                height: tr.laneH - 4,
                              }}
                              className="pointer-events-none absolute z-10 rounded-md border border-dashed border-zinc-600/70 bg-white/[0.02]"
                            />
                            {/* Slot tujuan putus-putus saat pindah lane vertikal */}
                            {laneChanged && (
                              <motion.div
                                initial={{ opacity: 0, scale: 0.985 }}
                                animate={{ opacity: 1, scale: 1, top: targetTop }}
                                transition={{ type: "spring", stiffness: 540, damping: 34 }}
                                style={{
                                  left: slotLeft,
                                  width: slotW,
                                  height: tr.laneH - 4,
                                }}
                                className="pointer-events-none absolute z-15 rounded-md border border-dashed border-white/45 bg-white/[0.04]"
                              />
                            )}
                          </>
                        );
                      })()}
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
                        const visualRow = tr.key === "overlay" ? Math.max(0, tr.laneCount - 1 - laneIdx) : laneIdx;
                        const topPx = 4 + visualRow * tr.laneH;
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
                            <motion.div
                              key={layer.id}
                              initial={false}
                              animate={{
                                top: topPx,
                                scale: isDragging ? 1.012 : 1,
                              }}
                              transition={{
                                top: { type: "spring", stiffness: 520, damping: 36 },
                                scale: { type: "spring", stiffness: 500, damping: 32 },
                              }}
                              style={{
                                left: leftPx,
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


                            </motion.div>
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
                        const isImageClip = layer.kind === "image";
                        const hasThumbFilmstrip =
                          (isVideoClip || isImageClip) && Boolean(mediaAsset?.thumbnail_data_url);
                        const isAudioClip = layer.kind === "audio";
                        const clipH = tr.laneH - 4;
                        const hasVideoWaveform =
                          isVideoClip && Boolean(mediaAsset?.waveform_peaks?.length);

                        return (
                          <motion.div
                            key={layer.id}
                            initial={false}
                            animate={{
                              top: topPx,
                              scale: isDragging ? 1.022 : 1,
                            }}
                            transition={{
                              top: { type: "spring", stiffness: 520, damping: 36 },
                              scale: { type: "spring", stiffness: 500, damping: 32 },
                            }}
                            style={{
                              left: leftPx,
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
                              hasThumbFilmstrip && tr.key === "video"
                                ? "items-start px-1.5 pt-1"
                                : "items-center pl-2.5 pr-2"
                            } ${clipTone(layer.kind, isSelected)} ${
                              isDragging
                                ? "z-40 shadow-[0_18px_38px_rgba(0,0,0,0.85),0_4px_12px_rgba(0,0,0,0.55),0_0_0_1px_rgba(255,255,255,0.45)] ring-1 ring-white/25"
                                : isSelected
                                  ? "z-20"
                                  : ""
                            } ${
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
                            {/* Aksen vertikal monokrom di sisi kiri untuk klip non-filmstrip */}
                            {!hasThumbFilmstrip && (
                              <span
                                aria-hidden="true"
                                className={`pointer-events-none absolute inset-y-1 left-[3px] w-[2.5px] rounded-full transition-colors ${
                                  isSelected
                                    ? "bg-white/90"
                                    : layer.kind === "effect"
                                      ? "bg-zinc-300/75"
                                      : isAudioClip
                                        ? "bg-zinc-500/70"
                                        : "bg-zinc-600/80 group-hover/clip:bg-zinc-400/80"
                                }`}
                              />
                            )}
                            {/* Video & Gambar: Filmstrip thumbnail object-cover murni */}
                            {hasThumbFilmstrip && mediaAsset?.thumbnail_data_url && (
                              <VideoFilmstrip
                                thumbnailUrl={mediaAsset.thumbnail_data_url}
                                widthPx={widthPx}
                                heightPx={clipH}
                                mediaWidth={mediaAsset.width}
                                mediaHeight={mediaAsset.height}
                                inPoint={isVideoClip ? activeInPoint : 0}
                                speed={isVideoClip ? clipSpeed : 1}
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

                            {/* Label klip enterprise: nama + duration pill terpisah */}
                            <div
                              className={`relative z-10 flex min-w-0 flex-1 items-center gap-1.5 ${
                                isVideoClip || isAudioClip
                                  ? "max-w-full"
                                  : ""
                              }`}
                            >
                              <span
                                className={`truncate ${
                                  hasThumbFilmstrip
                                    ? "rounded bg-zinc-950/70 px-1.5 py-[1px] text-[10px] font-medium text-zinc-100 backdrop-blur-[2px]"
                                    : isAudioClip
                                      ? "rounded bg-zinc-950/70 px-1.5 py-[0.5px] text-[10px] font-medium text-zinc-100 backdrop-blur-[1px]"
                                      : isSelected
                                        ? "text-[10px] font-medium text-white"
                                        : "text-[10px] font-medium text-zinc-200"
                                }`}
                              >
                                {layer.name}
                              </span>
                              {widthPx >= 92 && (
                                <span
                                  className={`mono shrink-0 rounded px-1 py-[0.5px] text-[8.5px] leading-tight ${
                                    hasThumbFilmstrip || isAudioClip
                                      ? "bg-zinc-950/70 text-zinc-300"
                                      : "border border-white/[0.06] bg-black/35 text-zinc-400"
                                  }`}
                                >
                                  {d.toFixed(1)}s
                                </span>
                              )}
                              {layer.locked && (
                                <HugeiconsIcon
                                  icon={LockIcon}
                                  size={10}
                                  strokeWidth={1.8}
                                  className="shrink-0 text-amber-400"
                                />
                              )}
                            </div>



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
                          </motion.div>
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
              ref={playheadHairlineRef}
              style={{ top: RULER_H, left: cur * pxPerSec }}
              className="pointer-events-none absolute bottom-0 z-30 w-[1.5px] -translate-x-1/2 bg-white/95"
            />
          </div>
        </div>

        {/* Custom Motion Enterprise Horizontal Scrollbar (overlay, zero layout shift) */}
        {scrollMetrics.scrollW > scrollMetrics.clientW + 2 && (() => {
          const trackW = Math.max(40, scrollMetrics.clientW - 20);
          const ratio = scrollMetrics.clientW / Math.max(1, scrollMetrics.scrollW);
          const thumbW = Math.max(32, ratio * trackW);
          const maxScroll = Math.max(1, scrollMetrics.scrollW - scrollMetrics.clientW);
          const thumbX = (scrollMetrics.left / maxScroll) * Math.max(0, trackW - thumbW);
          const visible = scrollActive || scrollHover === "h";
          return (
            <motion.div
              onPointerEnter={() => setScrollHover("h")}
              onPointerLeave={() => setScrollHover((prev) => (prev === "h" ? null : prev))}
              onPointerDown={(e) => {
                if (e.target === e.currentTarget && scrollRef.current) {
                  const rect = e.currentTarget.getBoundingClientRect();
                  const clickFrac = Math.max(0, Math.min(1, (e.clientX - rect.left - thumbW * 0.5) / Math.max(1, trackW - thumbW)));
                  scrollRef.current.scrollLeft = clickFrac * maxScroll;
                  refreshScrollMetrics();
                }
              }}
              animate={{
                opacity: visible ? 1 : 0.35,
                height: scrollHover === "h" ? 8 : 5,
              }}
              transition={{ type: "spring", stiffness: 480, damping: 34 }}
              className="absolute right-3 bottom-1 left-2 z-50 cursor-pointer rounded-full bg-white/[0.06]"
            >
              <motion.div
                onPointerDown={(e) => startScrollbarDrag("h", e)}
                animate={{ x: thumbX, width: thumbW }}
                transition={{ type: "spring", stiffness: 700, damping: 46, mass: 0.3 }}
                className={`h-full rounded-full transition-colors ${
                  scrollHover === "h"
                    ? "bg-zinc-300/85 shadow-[0_0_8px_rgba(255,255,255,0.2)]"
                    : "bg-zinc-500/70"
                }`}
              />
            </motion.div>
          );
        })()}

        {/* Custom Motion Enterprise Vertical Scrollbar (overlay, zero layout shift) */}
        {scrollMetrics.scrollH > scrollMetrics.clientH + 2 && (() => {
          const trackH = Math.max(40, scrollMetrics.clientH - RULER_H - 16);
          const ratio = scrollMetrics.clientH / Math.max(1, scrollMetrics.scrollH);
          const thumbH = Math.max(28, ratio * trackH);
          const maxScroll = Math.max(1, scrollMetrics.scrollH - scrollMetrics.clientH);
          const thumbY = (scrollMetrics.top / maxScroll) * Math.max(0, trackH - thumbH);
          const visible = scrollActive || scrollHover === "v";
          return (
            <motion.div
              onPointerEnter={() => setScrollHover("v")}
              onPointerLeave={() => setScrollHover((prev) => (prev === "v" ? null : prev))}
              style={{ top: RULER_H + 6 }}
              animate={{
                opacity: visible ? 1 : 0.35,
                width: scrollHover === "v" ? 8 : 5,
              }}
              transition={{ type: "spring", stiffness: 480, damping: 34 }}
              className="absolute right-1 bottom-3 z-50 cursor-pointer rounded-full bg-white/[0.06]"
            >
              <motion.div
                onPointerDown={(e) => startScrollbarDrag("v", e)}
                animate={{ y: thumbY, height: thumbH }}
                transition={{ type: "spring", stiffness: 700, damping: 46, mass: 0.3 }}
                className={`w-full rounded-full transition-colors ${
                  scrollHover === "v"
                    ? "bg-zinc-300/85 shadow-[0_0_8px_rgba(255,255,255,0.2)]"
                    : "bg-zinc-500/70"
                }`}
              />
            </motion.div>
          );
        })()}
        </div>
      </div>
    </section>
  );
}
