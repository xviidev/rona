import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowRight01Icon,
  CircleIcon,
  Delete02Icon,
  Folder01Icon,
  Image01Icon,
  Layers01Icon,
  LockIcon,
  MagnetIcon,
  MusicNote01Icon,
  SparklesIcon,
  SquareIcon,
  SquareUnlock01Icon,
  TextIcon,
  UngroupItemsIcon,
  Video01Icon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { PanelContent, PanelEmptyState, PanelSearchInput } from "@/components/ui/panel";
import type { LayerSummary } from "@/lib/rona-types";
import {
  REEL_TRACK_AUDIO,
  REEL_TRACK_OVERLAY,
  REEL_TRACK_VIDEO,
  REEL_Z_AUDIO,
  REEL_Z_OVERLAY_BASE,
  REEL_Z_VIDEO,
  type ReelTrackRole,
  canAssignTrackRole,
  canDropNode,
  indexLayerTree,
  isReelTrackRole,
  partitionReelLayers,
  resolveDefaultTrackRole,
} from "@/lib/reel-tracks";

export {
  REEL_TRACK_AUDIO,
  REEL_TRACK_OVERLAY,
  REEL_TRACK_VIDEO,
  isReelTrackRole,
};

function layerKindIcon(kind: string, role?: string | null) {
  if (role === "page") return Layers01Icon;
  const k = kind.toLowerCase();
  if (k === "group") return Folder01Icon;
  if (k === "text") return TextIcon;
  if (k === "video") return Video01Icon;
  if (k === "audio") return MusicNote01Icon;
  if (k === "image") return Image01Icon;
  if (k === "ellipse") return CircleIcon;
  if (k === "effect") return SparklesIcon;
  if (k === "track_point") return MagnetIcon;
  return SquareIcon;
}

type DropPosition = "before" | "inside" | "after";

type ActiveDropTarget =
  | {
      kind: "row";
      targetId: string;
      targetName: string;
      parentId: string | null;
      trackRole: ReelTrackRole;
      position: DropPosition;
      valid: boolean;
      magnetY?: number;
      lineTop?: number;
      lineLeft?: number;
      lineRight?: number;
    }
  | {
      kind: "section";
      role: ReelTrackRole;
      valid: boolean;
    }
  | {
      kind: "root";
      valid: boolean;
    };

interface PointerDragState {
  id: string;
  name: string;
  kind: string;
  layer: LayerSummary;
  originParentId: string | null;
  originRole: ReelTrackRole;
  originLeft: number;
  width: number;
  height: number;
  offsetX: number;
  offsetY: number;
  x: number;
  y: number;
  target: ActiveDropTarget | null;
}

export interface LayersPanelProps {
  mode?: "forma" | "reel";
  layers: LayerSummary[];
  selectedIds: string[];
  onSelect: (ids: string[]) => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLock: (id: string, locked: boolean) => void;
  onMoveNode: (
    id: string,
    targetParentId: string | null,
    targetIndex: number | null,
    targetZ?: number,
    zUpdates?: Array<{ id: string; z: number }>,
    targetRole?: ReelTrackRole,
  ) => void;
  onChangeTrackRole?: (id: string, targetRole: ReelTrackRole) => void;
  onRenameNode?: (id: string, name: string) => void;
  onDeleteNode?: (id: string) => void;
}

const LANE_META: Record<
  ReelTrackRole,
  { label: string; zBadge: string; hint: string; icon: typeof Layers01Icon }
> = {
  [REEL_TRACK_OVERLAY]: {
    label: "Overlay",
    zBadge: "Z2",
    hint: "Bebas (teks, shape, efek, media)",
    icon: Layers01Icon,
  },
  [REEL_TRACK_VIDEO]: {
    label: "Video Utama",
    zBadge: "Z1",
    hint: "Video & gambar (efek sebagai child)",
    icon: Video01Icon,
  },
  [REEL_TRACK_AUDIO]: {
    label: "Audio",
    zBadge: "Z0",
    hint: "Khusus audio",
    icon: MusicNote01Icon,
  },
};

function sortBottomToTop(siblings: LayerSummary[]): LayerSummary[] {
  return siblings
    .map((item, idx) => ({ item, idx }))
    .sort((a, b) => {
      const za = a.item.z ?? 0;
      const zb = b.item.z ?? 0;
      if (za !== zb) return za - zb;
      return a.idx - b.idx;
    })
    .map((e) => e.item);
}

/**
 * Card preview real di dalam aliran DOM saat pointer diam >=350ms di target valid.
 * Mengambil ruang nyata dan menggeser baris lain dengan spring halus.
 */
function DockedSlotCard({
  layer,
  height,
  depth = 0,
  gapTop = false,
}: {
  layer: LayerSummary;
  height: number;
  depth?: number;
  gapTop?: boolean;
}) {
  const hasKids = (layer.children?.length ?? 0) > 0;
  const totalHeight = gapTop ? height + 2 : height;
  return (
    <motion.div
      data-drop-slot="true"
      initial={{ opacity: 0, height: 0 }}
      animate={{ opacity: 1, height: totalHeight }}
      exit={{ opacity: 0, height: 0 }}
      transition={{ type: "spring", stiffness: 520, damping: 36, mass: 0.55 }}
      className={`relative overflow-hidden ${gapTop ? "pt-0.5" : ""}`}
    >
      <div
        style={
          depth > 0 ? { paddingLeft: 8 + Math.min(depth, 4) * 14 } : undefined
        }
        className="relative flex h-full items-center gap-1.5 rounded-[5px] border border-white/40 bg-[#22222a] px-1.5 text-xs text-zinc-100 shadow-[inset_0_1px_0_rgba(255,255,255,0.12)]"
      >
        {depth > 0 && (
          <span
            aria-hidden="true"
            style={{ left: Math.min(depth, 4) * 14 - 2 }}
            className={`pointer-events-none absolute top-0 bottom-0 w-px ${
              gapTop ? "bg-white/20" : "bg-white/[0.08]"
            }`}
          />
        )}
        {hasKids ? (
          <span className="inline-flex h-4 w-4 shrink-0 items-center justify-center text-zinc-500">
            <HugeiconsIcon icon={ArrowRight01Icon} size={10} strokeWidth={2} />
          </span>
        ) : (
          <span className="w-3 shrink-0" />
        )}
        <HugeiconsIcon
          icon={layerKindIcon(layer.kind, layer.role)}
          size={12}
          strokeWidth={1.65}
          className="shrink-0 text-zinc-200"
        />
        <span className="min-w-0 flex-1 truncate text-[11.5px] font-medium leading-none">
          {layer.name}
        </span>
        {hasKids && (
          <span className="shrink-0 rounded bg-white/[0.06] px-1 py-px text-[9px] tabular-nums text-zinc-400">
            {layer.children!.length}
          </span>
        )}
      </div>
    </motion.div>
  );
}

export function LayersPanel({
  mode = "forma",
  layers,
  selectedIds,
  onSelect,
  onToggleVisible,
  onToggleLock,
  onMoveNode,
  onChangeTrackRole,
  onRenameNode,
  onDeleteNode,
}: LayersPanelProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [collapsedIds, setCollapsedIds] = useState<Set<string>>(
    () => new Set(),
  );
  const [dragState, setDragState] = useState<PointerDragState | null>(null);
  const [settledTargetKey, setSettledTargetKey] = useState<string | null>(null);
  const settleTimerRef = useRef<number | null>(null);
  const suppressClickRef = useRef(false);

  const activeRowTargetKey =
    dragState?.target?.kind === "row" && dragState.target.valid
      ? `${dragState.target.targetId}:${dragState.target.position}:${dragState.target.parentId ?? ""}`
      : null;

  useEffect(() => {
    if (settleTimerRef.current !== null) {
      window.clearTimeout(settleTimerRef.current);
      settleTimerRef.current = null;
    }
    setSettledTargetKey(null);
    if (!activeRowTargetKey) return;
    settleTimerRef.current = window.setTimeout(() => {
      setSettledTargetKey(activeRowTargetKey);
      settleTimerRef.current = null;
    }, 350);
    return () => {
      if (settleTimerRef.current !== null) {
        window.clearTimeout(settleTimerRef.current);
        settleTimerRef.current = null;
      }
    };
  }, [activeRowTargetKey]);
  const panelRootRef = useRef<HTMLDivElement | null>(null);

  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const indexMap = useMemo(() => indexLayerTree(layers), [layers]);

  const filteredLayers = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return layers;
    const filterTree = (nodes: LayerSummary[]): LayerSummary[] => {
      const out: LayerSummary[] = [];
      for (const n of nodes) {
        const matchedChildren = n.children ? filterTree(n.children) : [];
        const selfMatch =
          n.name.toLowerCase().includes(q) || n.kind.toLowerCase().includes(q);
        if (selfMatch || matchedChildren.length > 0) {
          out.push(
            matchedChildren.length > 0 ? { ...n, children: matchedChildren } : n,
          );
        }
      }
      return out;
    };
    return filterTree(layers);
  }, [layers, searchQuery]);

  const commitRename = useCallback(
    (id: string, originalName: string) => {
      const next = renameDraft.trim();
      setRenamingId(null);
      if (next && next !== originalName) {
        onRenameNode?.(id, next);
      }
    },
    [renameDraft, onRenameNode],
  );

  const isReel = mode === "reel";
  const reelSections = useMemo(() => {
    if (!isReel) return null;
    const partitioned = partitionReelLayers(filteredLayers);
    return [
      { role: REEL_TRACK_OVERLAY as ReelTrackRole, items: partitioned.overlay },
      { role: REEL_TRACK_VIDEO as ReelTrackRole, items: partitioned.video },
      { role: REEL_TRACK_AUDIO as ReelTrackRole, items: partitioned.audio },
    ];
  }, [isReel, filteredLayers]);

  const toggleCollapse = useCallback((id: string) => {
    setCollapsedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const handleRowSelect = (ev: React.MouseEvent, layer: LayerSummary) => {
    if (suppressClickRef.current) {
      suppressClickRef.current = false;
      return;
    }
    const active = selectedSet.has(layer.id);
    if (ev.shiftKey) {
      const next = active
        ? selectedIds.filter((id) => id !== layer.id)
        : [...selectedIds, layer.id];
      onSelect(next);
    } else {
      onSelect([layer.id]);
    }
  };

  const computeDropIndexForVisualSibling = useCallback(
    (
      parentChildren: LayerSummary[],
      targetSiblingId: string,
      visualPosition: "before" | "after",
      dragId: string,
    ): number => {
      const withoutDragged = parentChildren.filter((c) => c.id !== dragId);
      const idx = withoutDragged.findIndex((c) => c.id === targetSiblingId);
      if (idx < 0) return withoutDragged.length;
      return visualPosition === "before" ? idx + 1 : idx;
    },
    [],
  );

  const commitDrop = useCallback(
    (drag: PointerDragState) => {
      const target = drag.target;
      if (!target || !target.valid) return;

      if (target.kind === "root") {
        if (drag.originParentId !== null) {
          onMoveNode(drag.id, null, null);
        }
        return;
      }

      if (target.kind === "section") {
        if (onChangeTrackRole) {
          onChangeTrackRole(drag.id, target.role);
        } else {
          onMoveNode(drag.id, null, null);
        }
        return;
      }

      if (target.position === "inside") {
        setCollapsedIds((prev) => {
          if (!prev.has(target.targetId)) return prev;
          const next = new Set(prev);
          next.delete(target.targetId);
          return next;
        });
        onMoveNode(drag.id, target.targetId, null);
        return;
      }

      const parentEntry = target.parentId
        ? indexMap.get(target.parentId)
        : null;
      const baseSiblings =
        target.parentId === null
          ? isReel
            ? (reelSections?.find((s) => s.role === target.trackRole)?.items ??
              layers)
            : layers
          : (parentEntry?.layer.children ?? []);

      const bottomToTop = sortBottomToTop(baseSiblings);
      const withoutDragged = bottomToTop.filter((c) => c.id !== drag.id);
      const targetPos = withoutDragged.findIndex(
        (c) => c.id === target.targetId,
      );
      const insertAt =
        targetPos < 0
          ? withoutDragged.length
          : target.position === "before"
            ? targetPos + 1
            : targetPos;

      const rawParentChildren =
        target.parentId === null ? layers : (parentEntry?.layer.children ?? []);
      const treeTargetIdx = computeDropIndexForVisualSibling(
        rawParentChildren,
        target.targetId,
        target.position,
        drag.id,
      );

      let zUpdates: Array<{ id: string; z: number }> | undefined;
      if (
        isReel &&
        target.parentId === null &&
        target.trackRole === REEL_TRACK_OVERLAY
      ) {
        const draggedLayer = indexMap.get(drag.id)?.layer;
        if (draggedLayer) {
          const nextOrdered = [...withoutDragged];
          nextOrdered.splice(insertAt, 0, draggedLayer);
          zUpdates = nextOrdered.map((node, idx) => ({
            id: node.id,
            z: REEL_Z_OVERLAY_BASE + idx,
          }));
        }
      }

      const targetRole =
        isReel && target.parentId === null ? target.trackRole : undefined;
      const targetZ =
        isReel && target.parentId === null
          ? target.trackRole === REEL_TRACK_VIDEO
            ? REEL_Z_VIDEO
            : target.trackRole === REEL_TRACK_AUDIO
              ? REEL_Z_AUDIO
              : undefined
          : undefined;

      onMoveNode(
        drag.id,
        target.parentId,
        treeTargetIdx,
        targetZ,
        zUpdates,
        targetRole,
      );
    },
    [
      computeDropIndexForVisualSibling,
      indexMap,
      isReel,
      layers,
      onChangeTrackRole,
      onMoveNode,
      reelSections,
    ],
  );

  const hitTestPointer = useCallback(
    (
      clientX: number,
      clientY: number,
      startX: number,
      dragId: string,
      originParentId: string | null,
      prevTarget: ActiveDropTarget | null,
    ): ActiveDropTarget | null => {
      const draggedEntry = indexMap.get(dragId);
      if (!draggedEntry) return null;

      const rootEl = panelRootRef.current;
      if (!rootEl) return null;

      // 0. Jika pointer berada di atas DropSlotCard yang sedang terbuka, pertahankan prevTarget (zero flicker!)
      const slotEls = rootEl.querySelectorAll<HTMLElement>(
        "[data-drop-slot='true']",
      );
      for (const slotEl of slotEls) {
        const rect = slotEl.getBoundingClientRect();
        if (
          clientX >= rect.left &&
          clientX <= rect.right &&
          clientY >= rect.top &&
          clientY <= rect.bottom
        ) {
          return prevTarget;
        }
      }

      // 1. Cek baris layer
      const rowEls = rootEl.querySelectorAll<HTMLElement>(
        "[data-layer-row-id]",
      );
      for (const el of rowEls) {
        const rect = el.getBoundingClientRect();
        if (
          clientX >= rect.left &&
          clientX <= rect.right &&
          clientY >= rect.top &&
          clientY <= rect.bottom
        ) {
          const targetId = el.dataset.layerRowId!;
          if (targetId === dragId) return null;
          const targetEntry = indexMap.get(targetId);
          if (!targetEntry) return null;

          const relY = (clientY - rect.top) / Math.max(1, rect.height);
          const parentId = el.dataset.parentId ? el.dataset.parentId : null;
          const trackRole =
            (el.dataset.trackRole as ReelTrackRole) || REEL_TRACK_OVERLAY;

          // Perlakuan khusus: saat men-drag effect di atas klip Video Utama / Audio,
          // seluruh tinggi baris langsung snap ke `inside` (child efek) agar tidak perlu membidik tengah.
          const isEffectOverHostClip =
            isReel &&
            draggedEntry.layer.kind.toLowerCase() === "effect" &&
            parentId === null &&
            !canAssignTrackRole(draggedEntry.layer, trackRole) &&
            canDropNode(draggedEntry.layer, targetId, isReel, indexMap);

          const pos: DropPosition = isEffectOverHostClip
            ? "inside"
            : relY < 0.34
              ? "before"
              : relY > 0.66
                ? "after"
                : "inside";

          // Gesture outdent ala Figma/Notion: saat menggeser child dan menarik mouse ke kiri (>18px),
          // otomatis naik satu level keluar dari parent (menjadi sibling setelah/sebelum parent).
          const isOutdentGesture =
            parentId !== null &&
            originParentId === parentId &&
            startX - clientX > 18;
          if (isOutdentGesture) {
            const parentEntry = indexMap.get(parentId);
            if (parentEntry) {
              const grandParentId = parentEntry.parentId;
              const grandRole = parentEntry.trackRole;
              const canOutdent =
                grandParentId === null && isReel
                  ? canAssignTrackRole(draggedEntry.layer, grandRole) &&
                    canDropNode(draggedEntry.layer, null, isReel, indexMap)
                  : canDropNode(
                      draggedEntry.layer,
                      grandParentId,
                      isReel,
                      indexMap,
                    );
              if (canOutdent) {
                const outPos: DropPosition = relY < 0.5 ? "before" : "after";
                return {
                  kind: "row",
                  targetId: parentEntry.layer.id,
                  targetName: parentEntry.layer.name,
                  parentId: grandParentId,
                  trackRole: grandRole,
                  position: outPos,
                  valid: true,
                  magnetY:
                    outPos === "before"
                      ? rect.top - rect.height * 0.5
                      : rect.bottom - rect.height * 0.5,
                  lineTop: outPos === "before" ? rect.top - 2 : rect.bottom + 2,
                  lineLeft: rect.left + 4,
                  lineRight: window.innerWidth - rect.right + 4,
                };
              }
            }
          }

          let valid = false;
          if (pos === "inside") {
            valid = canDropNode(draggedEntry.layer, targetId, isReel, indexMap);
          } else if (parentId === null && isReel) {
            valid =
              canAssignTrackRole(draggedEntry.layer, trackRole) &&
              canDropNode(draggedEntry.layer, null, isReel, indexMap);
          } else {
            valid = canDropNode(draggedEntry.layer, parentId, isReel, indexMap);
          }

          const magnetY =
            pos === "inside"
              ? rect.top
              : pos === "before"
                ? rect.top - rect.height * 0.5
                : rect.bottom - rect.height * 0.5;
          const depthForLine = Number(el.dataset.depth || "0");
          const indentPx =
            pos === "inside"
              ? Math.min(depthForLine + 1, 4) * 14 + 8
              : depthForLine > 0
                ? Math.min(depthForLine, 4) * 14 + 8
                : 4;
          return {
            kind: "row",
            targetId,
            targetName: targetEntry.layer.name,
            parentId,
            trackRole,
            position: pos,
            valid,
            magnetY: valid ? magnetY : undefined,
            lineTop: pos === "before" ? rect.top - 2 : rect.bottom + 2,
            lineLeft: rect.left + indentPx,
            lineRight: window.innerWidth - rect.right + 4,
          };
        }
      }

      // 2. Cek sekat track Reel (area atas/bawah sekat otomatis snap ke baris awal/akhir)
      if (isReel) {
        const secEls = rootEl.querySelectorAll<HTMLElement>(
          "[data-track-section]",
        );
        for (const el of secEls) {
          const rect = el.getBoundingClientRect();
          if (
            clientX >= rect.left &&
            clientX <= rect.right &&
            clientY >= rect.top &&
            clientY <= rect.bottom
          ) {
            const role = el.dataset.trackSection as ReelTrackRole;
            const valid = canAssignTrackRole(draggedEntry.layer, role);
            if (valid) {
              const rootRows = Array.from(
                el.querySelectorAll<HTMLElement>(
                  "[data-layer-row-id][data-parent-id='']",
                ),
              ).filter((r) => r.dataset.layerRowId !== dragId);
              if (rootRows.length > 0) {
                const firstEl = rootRows[0];
                const lastEl = rootRows[rootRows.length - 1];
                const firstRect = firstEl.getBoundingClientRect();
                const lastRect = lastEl.getBoundingClientRect();
                if (clientY < firstRect.top) {
                  const tId = firstEl.dataset.layerRowId!;
                  const tEntry = indexMap.get(tId);
                  if (tEntry) {
                    return {
                      kind: "row",
                      targetId: tId,
                      targetName: tEntry.layer.name,
                      parentId: null,
                      trackRole: role,
                      position: "before",
                      valid: true,
                    };
                  }
                } else if (clientY > lastRect.bottom) {
                  const tId = lastEl.dataset.layerRowId!;
                  const tEntry = indexMap.get(tId);
                  if (tEntry) {
                    return {
                      kind: "row",
                      targetId: tId,
                      targetName: tEntry.layer.name,
                      parentId: null,
                      trackRole: role,
                      position: "after",
                      valid: true,
                    };
                  }
                }
              }
            }
            return { kind: "section", role, valid };
          }
        }
      } else {
        const rect = rootEl.getBoundingClientRect();
        if (
          clientX >= rect.left &&
          clientX <= rect.right &&
          clientY >= rect.top &&
          clientY <= rect.bottom
        ) {
          const rootRows = Array.from(
            rootEl.querySelectorAll<HTMLElement>(
              "[data-layer-row-id][data-parent-id='']",
            ),
          ).filter((r) => r.dataset.layerRowId !== dragId);
          if (rootRows.length > 0) {
            const firstEl = rootRows[0];
            const lastEl = rootRows[rootRows.length - 1];
            if (clientY < firstEl.getBoundingClientRect().top) {
              const tId = firstEl.dataset.layerRowId!;
              const tEntry = indexMap.get(tId);
              if (tEntry) {
                return {
                  kind: "row",
                  targetId: tId,
                  targetName: tEntry.layer.name,
                  parentId: null,
                  trackRole: REEL_TRACK_OVERLAY,
                  position: "before",
                  valid: true,
                };
              }
            } else if (clientY > lastEl.getBoundingClientRect().bottom) {
              const tId = lastEl.dataset.layerRowId!;
              const tEntry = indexMap.get(tId);
              if (tEntry) {
                return {
                  kind: "row",
                  targetId: tId,
                  targetName: tEntry.layer.name,
                  parentId: null,
                  trackRole: REEL_TRACK_OVERLAY,
                  position: "after",
                  valid: true,
                };
              }
            }
          }
          if (originParentId !== null) {
            return { kind: "root", valid: true };
          }
        }
      }

      return null;
    },
    [indexMap, isReel],
  );

  const startPointerDrag = useCallback(
    (
      ev: React.PointerEvent,
      layer: LayerSummary,
      originParentId: string | null,
      originRole: ReelTrackRole,
    ) => {
      if (ev.button !== 0) return;
      const targetEl = ev.target as HTMLElement | null;
      if (targetEl?.closest("button")) return;

      const startX = ev.clientX;
      const startY = ev.clientY;
      const rowRect = (ev.currentTarget as HTMLElement).getBoundingClientRect();
      const originLeft = rowRect.left;
      const cardWidth = Math.max(140, rowRect.width);
      const cardHeight = Math.max(26, rowRect.height);
      const offsetX = startX - rowRect.left;
      const offsetY = startY - rowRect.top;
      let engaged = false;
      let latestDrag: PointerDragState | null = null;

      const cleanup = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onCancel);
        window.removeEventListener("keydown", onKeyDown);
        document.body.style.userSelect = "";
      };

      const onKeyDown = (ke: KeyboardEvent) => {
        if (ke.key === "Escape") {
          cleanup();
          setDragState(null);
        }
      };

      const onMove = (me: PointerEvent) => {
        if (!engaged) {
          if (Math.hypot(me.clientX - startX, me.clientY - startY) < 4) return;
          engaged = true;
          suppressClickRef.current = true;
          document.body.style.userSelect = "none";
        }
        const hit = hitTestPointer(
          me.clientX,
          me.clientY,
          startX,
          layer.id,
          originParentId,
          latestDrag?.target ?? null,
        );
        latestDrag = {
          id: layer.id,
          name: layer.name,
          kind: layer.kind,
          layer,
          originParentId,
          originRole,
          originLeft,
          width: cardWidth,
          height: cardHeight,
          offsetX,
          offsetY,
          x: me.clientX,
          y: me.clientY,
          target: hit,
        };
        setDragState(latestDrag);
      };

      const onUp = () => {
        cleanup();
        if (engaged && latestDrag) {
          commitDrop(latestDrag);
          window.setTimeout(() => {
            suppressClickRef.current = false;
          }, 0);
        }
        setDragState(null);
      };

      const onCancel = () => {
        cleanup();
        setDragState(null);
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onCancel);
      window.addEventListener("keydown", onKeyDown);
    },
    [commitDrop, hitTestPointer],
  );

  useEffect(() => {
    return () => {
      document.body.style.userSelect = "";
    };
  }, []);

  const renderLayerTree = (
    siblings: LayerSummary[],
    parentId: string | null,
    depth: number,
    trackRole: ReelTrackRole,
  ) => {
    const visualList = sortBottomToTop(siblings).reverse();
    return visualList.map((layer) => {
      const active = selectedSet.has(layer.id);
      const isDragging = dragState?.id === layer.id;
      const rowHint =
        dragState?.target?.kind === "row" &&
        dragState.target.targetId === layer.id
          ? dragState.target
          : null;
      const kindIcon = layerKindIcon(layer.kind, layer.role);
      const hasChildren = Boolean(layer.children && layer.children.length > 0);
      const isCollapsed = collapsedIds.has(layer.id);

      const isRowDockedHere = Boolean(
        dragState &&
        rowHint &&
        rowHint.valid &&
        settledTargetKey &&
        activeRowTargetKey === settledTargetKey,
      );

      return (
        <div key={layer.id} className="relative">
          <AnimatePresence>
            {isRowDockedHere && rowHint?.position === "before" && (
              <DockedSlotCard
                layer={dragState!.layer}
                height={dragState!.height}
                depth={depth}
              />
            )}
          </AnimatePresence>

          <div
            data-layer-row-id={layer.id}
            data-parent-id={parentId ?? ""}
            data-track-role={trackRole}
            data-depth={depth}
            onPointerDown={(ev) =>
              startPointerDrag(ev, layer, parentId, trackRole)
            }
            onClick={(ev) => handleRowSelect(ev, layer)}
            style={
              depth > 0
                ? { paddingLeft: 8 + Math.min(depth, 4) * 14 }
                : undefined
            }
            className={`group relative flex h-7 cursor-grab select-none items-center gap-1.5 rounded-[5px] border px-1.5 text-xs transition-colors active:cursor-grabbing ${
              isDragging
                ? "border-dashed border-white/35 bg-white/[0.02] opacity-50"
                : rowHint?.position === "inside"
                  ? rowHint.valid
                    ? "border-white/55 bg-white/[0.08] text-white"
                    : "border-red-500/65 bg-red-500/10 text-zinc-400"
                  : active
                    ? "border-white/15 bg-[#22222a] text-zinc-100"
                    : "border-transparent text-zinc-300 hover:bg-white/[0.045] hover:text-zinc-100"
            }`}
          >
            {/* Garis konektor hierarki untuk child */}
            {depth > 0 && (
              <span
                aria-hidden="true"
                style={{ left: Math.min(depth, 4) * 14 - 2 }}
                className="pointer-events-none absolute top-0 bottom-0 w-px bg-white/[0.08]"
              />
            )}

            {/* Chevron expand/collapse */}
            {hasChildren ? (
              <button
                type="button"
                title={isCollapsed ? "Buka child" : "Tutup child"}
                onClick={(ev) => {
                  ev.stopPropagation();
                  toggleCollapse(layer.id);
                }}
                className="inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded text-zinc-500 transition-colors hover:bg-white/10 hover:text-zinc-200"
              >
                <motion.span
                  animate={{ rotate: isCollapsed ? 0 : 90 }}
                  transition={{ duration: 0.14 }}
                  className="inline-flex"
                >
                  <HugeiconsIcon
                    icon={ArrowRight01Icon}
                    size={10}
                    strokeWidth={2}
                  />
                </motion.span>
              </button>
            ) : (
              <span className="w-3 shrink-0" />
            )}

            <HugeiconsIcon
              icon={kindIcon}
              size={12}
              strokeWidth={1.65}
              className={`shrink-0 ${active ? "text-zinc-100" : "text-zinc-500"}`}
            />

            {renamingId === layer.id ? (
              <input
                type="text"
                autoFocus
                value={renameDraft}
                onChange={(ev) => setRenameDraft(ev.target.value)}
                onClick={(ev) => ev.stopPropagation()}
                onPointerDown={(ev) => ev.stopPropagation()}
                onBlur={() => commitRename(layer.id, layer.name)}
                onKeyDown={(ev) => {
                  ev.stopPropagation();
                  if (ev.key === "Enter") {
                    commitRename(layer.id, layer.name);
                  } else if (ev.key === "Escape") {
                    setRenamingId(null);
                  }
                }}
                className="min-w-0 flex-1 rounded border border-white/30 bg-[#0e0e12] px-1 py-0.5 text-[11.5px] font-medium leading-none text-zinc-100 outline-none"
              />
            ) : (
              <span
                onDoubleClick={(ev) => {
                  if (!onRenameNode) return;
                  ev.stopPropagation();
                  setRenamingId(layer.id);
                  setRenameDraft(layer.name);
                }}
                title={onRenameNode ? `${layer.name} (double-click to rename)` : layer.name}
                className="min-w-0 flex-1 truncate text-[11.5px] font-medium leading-none"
              >
                {layer.name}
              </span>
            )}

            {hasChildren && (
              <span className="shrink-0 rounded bg-white/[0.06] px-1 py-px text-[9px] tabular-nums text-zinc-400">
                {layer.children!.length}
              </span>
            )}

            <div
              className={`flex items-center gap-0.5 transition-opacity ${
                active || !layer.visible || layer.locked
                  ? "opacity-80"
                  : "opacity-0 group-hover:opacity-100"
              }`}
              onClick={(ev) => ev.stopPropagation()}
            >
              {depth > 0 && (
                <button
                  type="button"
                  title={
                    isReel && !canAssignTrackRole(layer, trackRole)
                      ? "Unparent to Overlay"
                      : "Unparent to root"
                  }
                  onClick={() => {
                    if (isReel && onChangeTrackRole) {
                      const unparentRole: ReelTrackRole = canAssignTrackRole(
                        layer,
                        trackRole,
                      )
                        ? trackRole
                        : resolveDefaultTrackRole(layer.kind, true);
                      onChangeTrackRole(layer.id, unparentRole);
                    } else {
                      onMoveNode(layer.id, null, null);
                    }
                  }}
                  className="cursor-pointer rounded p-0.5 text-zinc-400 hover:bg-white/10 hover:text-white"
                >
                  <HugeiconsIcon
                    icon={UngroupItemsIcon}
                    size={11}
                    strokeWidth={1.7}
                  />
                </button>
              )}
              <button
                type="button"
                title="Toggle visibility"
                onClick={() => onToggleVisible(layer.id, !layer.visible)}
                className="cursor-pointer rounded p-0.5 text-zinc-400 hover:bg-white/10 hover:text-white"
              >
                <HugeiconsIcon
                  icon={layer.visible ? ViewIcon : ViewOffIcon}
                  size={11}
                  strokeWidth={1.7}
                  className={layer.visible ? "" : "text-zinc-600"}
                />
              </button>
              <button
                type="button"
                title="Toggle lock"
                onClick={() => onToggleLock(layer.id, !layer.locked)}
                className="cursor-pointer rounded p-0.5 text-zinc-400 hover:bg-white/10 hover:text-white"
              >
                <HugeiconsIcon
                  icon={layer.locked ? LockIcon : SquareUnlock01Icon}
                  size={11}
                  strokeWidth={1.7}
                  className={layer.locked ? "text-amber-400" : ""}
                />
              </button>
              {onDeleteNode && (
                <button
                  type="button"
                  title="Delete layer"
                  onClick={() => onDeleteNode(layer.id)}
                  className="cursor-pointer rounded p-0.5 text-zinc-500 hover:bg-red-500/15 hover:text-red-300"
                >
                  <HugeiconsIcon
                    icon={Delete02Icon}
                    size={11}
                    strokeWidth={1.7}
                  />
                </button>
              )}
            </div>
          </div>

          <AnimatePresence>
            {isRowDockedHere && rowHint?.position === "inside" && (
              <DockedSlotCard
                layer={dragState!.layer}
                height={dragState!.height}
                depth={depth + 1}
                gapTop
              />
            )}
          </AnimatePresence>

          <AnimatePresence initial={false}>
            {hasChildren && !isCollapsed && (
              <motion.div
                initial={{ opacity: 0, height: 0 }}
                animate={{ opacity: 1, height: "auto" }}
                exit={{ opacity: 0, height: 0 }}
                transition={{ duration: 0.14, ease: "easeOut" }}
                className="space-y-0.5 overflow-hidden pt-0.5"
              >
                {renderLayerTree(
                  layer.children!,
                  layer.id,
                  depth + 1,
                  trackRole,
                )}
              </motion.div>
            )}
          </AnimatePresence>

          <AnimatePresence>
            {isRowDockedHere && rowHint?.position === "after" && (
              <DockedSlotCard
                layer={dragState!.layer}
                height={dragState!.height}
                depth={depth}
              />
            )}
          </AnimatePresence>
        </div>
      );
    });
  };

  const floatingGhost = (
    <AnimatePresence>
      {dragState &&
        (() => {
          const dl = dragState.layer;
          const hasKids = (dl.children?.length ?? 0) > 0;
          const isInvalid = Boolean(
            dragState.target && !dragState.target.valid,
          );
          const isDockedValid = Boolean(
            dragState.target?.kind === "row" &&
            dragState.target.valid &&
            settledTargetKey &&
            activeRowTargetKey === settledTargetKey,
          );
          const rawTop = dragState.y - dragState.offsetY;
          const magnetTarget =
            dragState.target?.kind === "row"
              ? dragState.target.magnetY
              : undefined;
          // Tarikan magnet halus (25%) agar terasa "klik" di setiap baris tanpa mengunci mouse
          const topPos =
            magnetTarget !== undefined
              ? rawTop + (magnetTarget - rawTop) * 0.25
              : rawTop;
          return (
            <motion.div
              initial={{ opacity: 0.92, top: topPos }}
              animate={{ opacity: isDockedValid ? 0 : 1, top: topPos }}
              exit={{ opacity: 0 }}
              transition={{
                opacity: { duration: 0.08 },
                top: {
                  type: "spring",
                  stiffness: 760,
                  damping: 44,
                  mass: 0.35,
                },
              }}
              style={{
                left: dragState.originLeft,
                width: dragState.width,
                height: dragState.height,
              }}
              className={`pointer-events-none fixed z-[9999] flex items-center gap-1.5 rounded-[5px] border px-1.5 text-xs backdrop-blur-md ${
                isInvalid
                  ? "border-red-500/65 bg-[#1b1416]/95 text-red-200 shadow-[0_10px_28px_rgba(0,0,0,0.72)]"
                  : "border-white/30 bg-[#22222a]/95 text-zinc-100 shadow-[0_10px_28px_rgba(0,0,0,0.72),inset_0_1px_0_rgba(255,255,255,0.1)]"
              }`}
            >
              {hasKids ? (
                <span className="inline-flex h-4 w-4 shrink-0 items-center justify-center text-zinc-500">
                  <HugeiconsIcon
                    icon={ArrowRight01Icon}
                    size={10}
                    strokeWidth={2}
                  />
                </span>
              ) : (
                <span className="w-3 shrink-0" />
              )}
              <HugeiconsIcon
                icon={layerKindIcon(dl.kind, dl.role)}
                size={12}
                strokeWidth={1.65}
                className={
                  isInvalid ? "shrink-0 text-red-300" : "shrink-0 text-zinc-200"
                }
              />
              <span className="min-w-0 flex-1 truncate text-[11.5px] font-medium leading-none">
                {dl.name}
              </span>
              {hasKids && (
                <span className="shrink-0 rounded bg-white/[0.06] px-1 py-px text-[9px] tabular-nums text-zinc-400">
                  {dl.children!.length}
                </span>
              )}
            </motion.div>
          );
        })()}
      {dragState?.target?.kind === "row" &&
        dragState.target.lineTop !== undefined &&
        !(
          dragState.target.valid &&
          settledTargetKey &&
          activeRowTargetKey === settledTargetKey
        ) && (
          <motion.div
            key="topmost-drop-line"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.06 }}
            style={{
              top: dragState.target.lineTop,
              left: dragState.target.lineLeft ?? dragState.originLeft + 4,
              right: dragState.target.lineRight ?? 12,
            }}
            className={`pointer-events-none fixed z-[10000] h-px rounded-full ${
              dragState.target.valid
                ? "bg-white shadow-[0_0_6px_rgba(255,255,255,0.65)]"
                : "bg-red-500 shadow-[0_0_6px_rgba(239,68,68,0.65)]"
            }`}
          />
        )}
    </AnimatePresence>
  );

  // Mode Reel: 3 sekat visual berbasis `node.role` (Overlay Z2, Video Utama Z1, Audio Z0)
  if (reelSections) {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="border-b border-[#1c1c22] px-3 py-2">
          <PanelSearchInput
            value={searchQuery}
            onChange={setSearchQuery}
            placeholder="Filter layers..."
          />
        </div>
        <PanelContent innerClassName="space-y-3">
        <div ref={panelRootRef} className="space-y-3">
          {reelSections.map(({ role, items }) => {
            const meta = LANE_META[role] ?? LANE_META[REEL_TRACK_OVERLAY];
            const isSectionHover =
              dragState?.target?.kind === "section" &&
              dragState.target.role === role;
            const sectionValid = isSectionHover && Boolean(dragState?.target?.valid);

            return (
              <section
                key={role}
                data-track-section={role}
                className={`rounded-[7px] border p-1.5 transition-colors ${
                  isSectionHover
                    ? sectionValid
                      ? "border-white/50 bg-white/[0.05]"
                      : "border-red-500/60 bg-red-500/[0.06]"
                    : "border-[#1f1f25] bg-[#111115]/60"
                }`}
              >
                <div className="mb-1.5 flex items-center justify-between px-1">
                  <div className="flex items-center gap-1.5">
                    <HugeiconsIcon
                      icon={meta.icon}
                      size={12}
                      strokeWidth={1.7}
                      className="text-[#8a8a93]"
                    />
                    <span className="text-[10.5px] font-semibold tracking-wide text-[#d4d4d8]">
                      {meta.label}
                    </span>
                    <span className="rounded bg-[#1e1e24] px-1 py-px text-[9px] font-medium text-[#71717a]">
                      {meta.zBadge}
                    </span>
                  </div>
                  <span className="text-[10px] tabular-nums text-[#52525b]">
                    {items.length}
                  </span>
                </div>

                {items.length === 0 ? (
                  <div className="rounded-[5px] border border-dashed border-[#23232a] px-2 py-1.5 text-center text-[10.5px] text-[#52525b]">
                    {meta.hint}
                  </div>
                ) : (
                  <div className="space-y-0.5">
                    {renderLayerTree(items, null, 0, role)}
                  </div>
                )}
              </section>
            );
          })}
        </div>
        {floatingGhost}
      </PanelContent>
      </div>
    );
  }

  // Mode Forma: tree bebas dengan drag-and-drop card-slot reorder & reparent penuh
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="border-b border-[#1c1c22] px-3 py-2">
        <PanelSearchInput
          value={searchQuery}
          onChange={setSearchQuery}
          placeholder="Filter layers..."
        />
      </div>
      <PanelContent innerClassName="space-y-1">
        <div
          ref={panelRootRef}
          className={`min-h-[140px] space-y-0.5 rounded-[7px] border p-1 transition-colors ${
            dragState?.target?.kind === "root"
              ? "border-white/45 bg-white/[0.04]"
              : "border-transparent"
          }`}
        >
          {filteredLayers.length === 0 ? (
            <PanelEmptyState>
              <div className="flex flex-col items-center gap-1.5 py-2">
                <HugeiconsIcon
                  icon={Layers01Icon}
                  size={16}
                  strokeWidth={1.5}
                  className="text-[#52525b]"
                />
                <span>
                  {layers.length === 0
                    ? "No layers in scene."
                    : "No layers match the current filter."}
                </span>
              </div>
            </PanelEmptyState>
          ) : (
            renderLayerTree(filteredLayers, null, 0, REEL_TRACK_OVERLAY)
          )}
        </div>
        {floatingGhost}
      </PanelContent>
    </div>
  );
}
