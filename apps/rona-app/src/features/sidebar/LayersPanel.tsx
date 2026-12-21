import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  ArrowUp01Icon,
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

export interface LayersPanelProps {
  layers: LayerSummary[];
  selectedIds: string[];
  onSelect: (ids: string[]) => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLock: (id: string, locked: boolean) => void;
  onReorder: (id: string, targetIndex: number) => void;
}

export function LayersPanel({
  layers,
  selectedIds,
  onSelect,
  onToggleVisible,
  onToggleLock,
  onReorder,
}: LayersPanelProps) {
  const reversed = [...layers].map((l, idx) => ({ layer: l, idx })).reverse();
  const selectedSet = new Set(selectedIds);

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

  return (
    <PanelContent innerClassName="space-y-1">
      {reversed.length === 0 ? (
        <PanelEmptyState>
          <div className="flex flex-col items-center gap-1.5 py-2">
            <HugeiconsIcon icon={Layers01Icon} size={16} strokeWidth={1.5} className="text-[#52525b]" />
            <span>Belum ada layer di scene.</span>
          </div>
        </PanelEmptyState>
      ) : (
        reversed.map(({ layer, idx }) => {
          const active = selectedSet.has(layer.id);
          const kindIcon = layerKindIcon(layer.kind);
          return (
            <div key={layer.id} className="space-y-0.5">
              <div
                onClick={(ev) => handleRowSelect(ev, layer)}
                className={`group flex cursor-pointer items-center gap-2 rounded-[5px] border px-2 py-1.5 text-xs transition-colors ${
                  active
                    ? "border-white/25 bg-[#23232a] text-[#f4f4f5]"
                    : "border-transparent text-[#a1a1aa] hover:bg-[#1a1a20] hover:text-[#e4e4e7]"
                }`}
              >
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
                    {layer.child_count > 0 ? ` (${layer.child_count})` : ""}
                  </div>
                </div>
                <div
                  className="flex items-center gap-0.5 opacity-60 transition-opacity group-hover:opacity-100"
                  onClick={(ev) => ev.stopPropagation()}
                >
                  <button
                    type="button"
                    title="Naikkan layer"
                    onClick={() => onReorder(layer.id, Math.min(layers.length - 1, idx + 1))}
                    className="cursor-pointer rounded p-0.5 text-[#8a8a93] hover:bg-[#2a2a33] hover:text-[#f4f4f5]"
                  >
                    <HugeiconsIcon icon={ArrowUp01Icon} size={11} strokeWidth={1.8} />
                  </button>
                  <button
                    type="button"
                    title="Turunkan layer"
                    onClick={() => onReorder(layer.id, Math.max(0, idx - 1))}
                    className="cursor-pointer rounded p-0.5 text-[#8a8a93] hover:bg-[#2a2a33] hover:text-[#f4f4f5]"
                  >
                    <HugeiconsIcon icon={ArrowDown01Icon} size={11} strokeWidth={1.8} />
                  </button>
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
                <div className="ml-4 space-y-0.5 border-l border-[#23232a] pl-2">
                  {layer.children.map((ch) => {
                    const chActive = selectedSet.has(ch.id);
                    return (
                      <div
                        key={ch.id}
                        onClick={(ev) => handleRowSelect(ev, ch)}
                        className={`flex cursor-pointer items-center gap-1.5 rounded-[4px] px-2 py-1 text-[11px] transition-colors ${
                          chActive
                            ? "bg-[#23232a] text-[#f4f4f5] ring-1 ring-white/20"
                            : "text-[#8a8a93] hover:bg-[#1a1a20] hover:text-[#e4e4e7]"
                        }`}
                      >
                        <HugeiconsIcon
                          icon={layerKindIcon(ch.kind)}
                          size={11}
                          strokeWidth={1.6}
                          className="shrink-0 opacity-75"
                        />
                        <span className="truncate">{ch.name}</span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          );
        })
      )}
    </PanelContent>
  );
}
