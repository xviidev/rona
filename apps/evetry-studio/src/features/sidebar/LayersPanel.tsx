import { useMemo, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  CircleIcon,
  Folder01Icon,
  Image01Icon,
  Layers01Icon,
  LockIcon,
  MusicNote01Icon,
  SparklesIcon,
  SquareIcon,
  SquareUnlock01Icon,
  TextIcon,
  Video01Icon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { PanelContent, PanelEmptyState } from "@/components/ui/panel";
import type { LayerSummary } from "@/lib/rona-types";
import {
  REEL_TRACK_AUDIO,
  REEL_TRACK_OVERLAY,
  REEL_TRACK_VIDEO,
  canDropNode,
  indexLayerTree,
  isReelTrackRole,
} from "@/lib/reel-tracks";

export { REEL_TRACK_AUDIO, REEL_TRACK_OVERLAY, REEL_TRACK_VIDEO, isReelTrackRole };

function layerKindIcon(kind: string) {
  const k = kind.toLowerCase();
  if (k === "group") return Folder01Icon;
  if (k === "text") return TextIcon;
  if (k === "video") return Video01Icon;
  if (k === "audio") return MusicNote01Icon;
  if (k === "image") return Image01Icon;
  if (k === "ellipse") return CircleIcon;
  if (k === "effect") return SparklesIcon;
  return SquareIcon;
}

type DropPosition = "before" | "inside" | "after";

interface DropHint {
  targetId: string;
  position: DropPosition;
  valid: boolean;
}



export interface LayersPanelProps {
  layers: LayerSummary[];
  selectedIds: string[];
  onSelect: (ids: string[]) => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLock: (id: string, locked: boolean) => void;
  onMoveNode: (
    id: string,
    targetParentId: string | null,
    targetIndex: number | null
  ) => void;
}

const LANE_META: Record<
  string,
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

export function LayersPanel({
  layers,
  selectedIds,
  onSelect,
  onToggleVisible,
  onToggleLock,
  onMoveNode,
}: LayersPanelProps) {
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [dropHint, setDropHint] = useState<DropHint | null>(null);
  const [laneHoverId, setLaneHoverId] = useState<{ id: string; valid: boolean } | null>(null);

  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const indexMap = useMemo(() => {
    return indexLayerTree(layers);
  }, [layers]);

  const reelTracks = useMemo(() => {
    const overlay = layers.find((l) => l.role === REEL_TRACK_OVERLAY) ?? null;
    const video = layers.find((l) => l.role === REEL_TRACK_VIDEO) ?? null;
    const audio = layers.find((l) => l.role === REEL_TRACK_AUDIO) ?? null;
    if (overlay && video && audio) {
      return [overlay, video, audio];
    }
    return null;
  }, [layers]);

  const isReel = reelTracks !== null;

  const handleRowSelect = (ev: React.MouseEvent, layer: LayerSummary) => {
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

  const clearDrag = () => {
    setDraggingId(null);
    setDropHint(null);
    setLaneHoverId(null);
  };

  const computeDropIndexForVisualSibling = (
    parentChildren: LayerSummary[],
    targetSiblingId: string,
    visualPosition: "before" | "after",
    dragId: string
  ): number => {
    // Visual panel menampilkan urutan Z-order terbalik (index terbesar di atas).
    // "before" (garis di atas baris) = Z lebih tinggi = index + 1;
    // "after" (garis di bawah baris) = Z lebih rendah = index.
    const withoutDragged = parentChildren.filter((c) => c.id !== dragId);
    const idx = withoutDragged.findIndex((c) => c.id === targetSiblingId);
    if (idx < 0) return withoutDragged.length;
    return visualPosition === "before" ? idx + 1 : idx;
  };

  const renderLayerTree = (
    siblings: LayerSummary[],
    parentId: string | null,
    depth: number
  ) => {
    // Tampilkan dari Z tertinggi (index terbesar) di atas ke Z terendah di bawah
    const visualList = [...siblings].reverse();
    return visualList.map((layer) => {
      const active = selectedSet.has(layer.id);
      const isDragging = draggingId === layer.id;
      const hint = dropHint?.targetId === layer.id ? dropHint : null;
      const kindIcon = layerKindIcon(layer.kind);

      return (
        <div key={layer.id} className="space-y-0.5">
          <div
            draggable
            onDragStart={(ev) => {
              ev.stopPropagation();
              ev.dataTransfer.effectAllowed = "move";
              ev.dataTransfer.setData("text/plain", layer.id);
              setDraggingId(layer.id);
            }}
            onDragEnd={clearDrag}
            onDragOver={(ev) => {
              if (!draggingId || draggingId === layer.id) return;
              ev.preventDefault();
              ev.stopPropagation();
              const draggedEntry = indexMap.get(draggingId);
              if (!draggedEntry) return;

              const rect = ev.currentTarget.getBoundingClientRect();
              const relY = (ev.clientY - rect.top) / Math.max(1, rect.height);
              const pos: DropPosition =
                relY < 0.25 ? "before" : relY > 0.75 ? "after" : "inside";

              const targetParent = pos === "inside" ? layer.id : parentId;
              const valid = canDropNode(draggedEntry.layer, targetParent, isReel, indexMap);
              ev.dataTransfer.dropEffect = valid ? "move" : "none";
              setLaneHoverId(null);
              setDropHint({ targetId: layer.id, position: pos, valid });
            }}
            onDragLeave={(ev) => {
              if (ev.currentTarget.contains(ev.relatedTarget as Node | null)) return;
              if (dropHint?.targetId === layer.id) {
                setDropHint(null);
              }
            }}
            onDrop={(ev) => {
              ev.preventDefault();
              ev.stopPropagation();
              const dragId = draggingId || ev.dataTransfer.getData("text/plain");
              if (!dragId || dragId === layer.id || !dropHint || !dropHint.valid) {
                clearDrag();
                return;
              }
              if (dropHint.position === "inside") {
                onMoveNode(dragId, layer.id, null);
              } else {
                const targetIdx = computeDropIndexForVisualSibling(
                  siblings,
                  layer.id,
                  dropHint.position,
                  dragId
                );
                onMoveNode(dragId, parentId, targetIdx);
              }
              clearDrag();
            }}
            onClick={(ev) => handleRowSelect(ev, layer)}
            style={depth > 0 ? { marginLeft: Math.min(depth, 4) * 14 } : undefined}
            className={`group relative flex cursor-grab items-center gap-2 rounded-[5px] border px-2 py-1.5 text-xs transition-colors active:cursor-grabbing ${
              isDragging ? "opacity-40" : ""
            } ${
              hint?.position === "inside"
                ? hint.valid
                  ? "border-white/70 bg-white/12 text-[#fafafa]"
                  : "border-red-500/70 bg-red-500/10 text-[#a1a1aa]"
                : active
                  ? "border-white/25 bg-[#23232a] text-[#f4f4f5]"
                  : "border-transparent text-[#a1a1aa] hover:bg-[#1a1a20] hover:text-[#e4e4e7]"
            }`}
          >
            {hint?.position === "before" && (
              <div
                className={`pointer-events-none absolute -top-[2px] right-1 left-1 h-[2px] rounded-full ${
                  hint.valid ? "bg-white" : "bg-red-500"
                }`}
              />
            )}
            {hint?.position === "after" && (
              <div
                className={`pointer-events-none absolute right-1 -bottom-[2px] left-1 h-[2px] rounded-full ${
                  hint.valid ? "bg-white" : "bg-red-500"
                }`}
              />
            )}

            <HugeiconsIcon
              icon={kindIcon}
              size={13}
              strokeWidth={1.6}
              className={`shrink-0 ${active ? "text-[#f4f4f5]" : "text-[#71717a]"}`}
            />
            <div className="min-w-0 flex-1">
              <div className="truncate text-[11.5px] font-medium">{layer.name}</div>
              <div className="text-[10px] text-[#71717a]">
                {layer.kind}
                {layer.children && layer.children.length > 0
                  ? ` · ${layer.children.length}`
                  : ""}
              </div>
            </div>
            <div
              className="flex items-center gap-0.5 opacity-60 transition-opacity group-hover:opacity-100"
              onClick={(ev) => ev.stopPropagation()}
            >
              <button
                type="button"
                title="Toggle visibilitas"
                onClick={() => onToggleVisible(layer.id, !layer.visible)}
                className="cursor-pointer rounded p-0.5 text-[#8a8a93] hover:bg-[#2a2a33] hover:text-[#f4f4f5]"
              >
                <HugeiconsIcon
                  icon={layer.visible ? ViewIcon : ViewOffIcon}
                  size={11}
                  strokeWidth={1.7}
                  className={layer.visible ? "" : "text-[#52525b]"}
                />
              </button>
              <button
                type="button"
                title="Toggle kunci"
                onClick={() => onToggleLock(layer.id, !layer.locked)}
                className="cursor-pointer rounded p-0.5 text-[#8a8a93] hover:bg-[#2a2a33] hover:text-[#f4f4f5]"
              >
                <HugeiconsIcon
                  icon={layer.locked ? LockIcon : SquareUnlock01Icon}
                  size={11}
                  strokeWidth={1.7}
                  className={layer.locked ? "text-amber-400" : ""}
                />
              </button>
            </div>
          </div>

          {layer.children && layer.children.length > 0 && (
            <div className="space-y-0.5">
              {renderLayerTree(layer.children, layer.id, depth + 1)}
            </div>
          )}
        </div>
      );
    });
  };

  // Mode Reel: 3 track section terkunci (Overlay Z2, Video Utama Z1, Audio Z0), bukan folder group biasa
  if (reelTracks) {
    return (
      <PanelContent innerClassName="space-y-3">
        {reelTracks.map((track) => {
          const role = track.role ?? REEL_TRACK_OVERLAY;
          const meta = LANE_META[role] ?? LANE_META[REEL_TRACK_OVERLAY];
          const items = (track.children ?? []).filter((c) => c.kind !== "transition");
          const isLaneHover = laneHoverId?.id === track.id;
          const laneHoverValid = laneHoverId?.valid ?? false;

          return (
            <section
              key={track.id}
              onDragOver={(ev) => {
                if (!draggingId) return;
                const draggedEntry = indexMap.get(draggingId);
                if (!draggedEntry) return;
                ev.preventDefault();
                const valid = canDropNode(draggedEntry.layer, track.id, true, indexMap);
                ev.dataTransfer.dropEffect = valid ? "move" : "none";
                setDropHint(null);
                setLaneHoverId({ id: track.id, valid });
              }}
              onDragLeave={(ev) => {
                if (ev.currentTarget.contains(ev.relatedTarget as Node | null)) return;
                if (laneHoverId?.id === track.id) setLaneHoverId(null);
              }}
              onDrop={(ev) => {
                ev.preventDefault();
                const dragId = draggingId || ev.dataTransfer.getData("text/plain");
                if (!dragId) {
                  clearDrag();
                  return;
                }
                const draggedEntry = indexMap.get(dragId);
                if (
                  draggedEntry &&
                  canDropNode(draggedEntry.layer, track.id, true, indexMap)
                ) {
                  onMoveNode(dragId, track.id, null);
                }
                clearDrag();
              }}
              className={`rounded-[6px] border p-1.5 transition-colors ${
                isLaneHover
                  ? laneHoverValid
                    ? "border-white/50 bg-white/[0.05]"
                    : "border-red-500/60 bg-red-500/[0.05]"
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
                <span className="text-[10px] text-[#52525b]">{items.length}</span>
              </div>

              {items.length === 0 ? (
                <div className="rounded-[4px] border border-dashed border-[#23232a] px-2 py-2 text-center text-[10.5px] text-[#52525b]">
                  {meta.hint}
                </div>
              ) : (
                <div className="space-y-0.5">{renderLayerTree(items, track.id, 0)}</div>
              )}
            </section>
          );
        })}
      </PanelContent>
    );
  }

  // Mode Forma: tree bebas dengan drag-and-drop reorder & reparent penuh
  return (
    <PanelContent innerClassName="space-y-1">
      <div
        className="min-h-[120px] space-y-1"
        onDragOver={(ev) => {
          if (!draggingId) return;
          ev.preventDefault();
          ev.dataTransfer.dropEffect = "move";
        }}
        onDrop={(ev) => {
          ev.preventDefault();
          const dragId = draggingId || ev.dataTransfer.getData("text/plain");
          if (dragId) {
            onMoveNode(dragId, null, null);
          }
          clearDrag();
        }}
      >
        {layers.length === 0 ? (
          <PanelEmptyState>
            <div className="flex flex-col items-center gap-1.5 py-2">
              <HugeiconsIcon
                icon={Layers01Icon}
                size={16}
                strokeWidth={1.5}
                className="text-[#52525b]"
              />
              <span>Belum ada layer di scene.</span>
            </div>
          </PanelEmptyState>
        ) : (
          renderLayerTree(layers, null, 0)
        )}
      </div>
    </PanelContent>
  );
}
