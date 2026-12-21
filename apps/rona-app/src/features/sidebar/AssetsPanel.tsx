import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { CircleIcon, SparklesIcon, SquareIcon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { PanelContent, PanelTab, PanelTabs } from "@/components/ui/panel";
import type { MediaImportProgress, StudioState } from "@/lib/rona-types";
import { MediaPanel } from "./MediaPanel";

export interface AssetsPanelProps {
  mode: "forma" | "reel";
  state: StudioState | null;
  pendingImports?: MediaImportProgress[];
  onAddNode: (kind: string, name?: string | null) => void;
  onImportMedia?: (options?: { addToTimeline?: boolean; asOverlay?: boolean }) => void;
  onPasteMedia?: (options?: { asOverlay?: boolean }) => void;
  onAddMediaToTimeline?: (assetId: string, asOverlay: boolean) => void;
  onRemoveMediaAsset?: (assetId: string) => void;
}

const ASSET_TABS = [
  { id: "media", label: "Media" },
  { id: "shapes", label: "Bentuk" },
  { id: "effects", label: "Efek" },
] as const;

type AssetSubTab = (typeof ASSET_TABS)[number]["id"];

export function AssetsPanel({
  mode,
  state,
  pendingImports = [],
  onAddNode,
  onImportMedia,
  onPasteMedia,
  onAddMediaToTimeline,
  onRemoveMediaAsset,
}: AssetsPanelProps) {
  const [subTab, setSubTab] = useState<AssetSubTab>("media");

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* Tab atas menyatu dengan garis pemisah Panel */}
      <PanelTabs>
        {ASSET_TABS.map((t) => (
          <PanelTab key={t.id} label={t.label} active={subTab === t.id} onClick={() => setSubTab(t.id)} />
        ))}
      </PanelTabs>

      {subTab === "media" && (
        <MediaPanel
          mode={mode}
          media={state?.media ?? []}
          pendingImports={pendingImports}
          onImportMedia={onImportMedia}
          onPasteMedia={onPasteMedia}
          onAddMediaToTimeline={onAddMediaToTimeline}
          onRemoveMediaAsset={onRemoveMediaAsset}
        />
      )}

      {subTab === "shapes" && (
        <PanelContent>
          <div className="grid grid-cols-2 gap-1.5">
            <Button onClick={() => onAddNode("rect", "Card")}>
              <HugeiconsIcon icon={SquareIcon} size={13} strokeWidth={1.6} /> Persegi
            </Button>
            <Button onClick={() => onAddNode("ellipse", "Circle")}>
              <HugeiconsIcon icon={CircleIcon} size={13} strokeWidth={1.6} /> Lingkaran
            </Button>
          </div>
        </PanelContent>
      )}

      {subTab === "effects" && (
        <PanelContent innerClassName="space-y-1">
          {(state?.catalog ?? []).map((fx) => (
            <button
              key={fx.id}
              type="button"
              onClick={() => onAddNode(`effect:${fx.id}`)}
              className="flex w-full cursor-pointer items-center justify-between rounded-[6px] border border-[#1f1f25] bg-[#151519] px-2.5 py-2 text-left text-[11.5px] text-[#e4e4e7] transition-colors hover:border-[#32323b] hover:bg-[#1a1a20]"
            >
              <span className="flex items-center gap-1.5">
                <HugeiconsIcon icon={SparklesIcon} size={12} strokeWidth={1.6} className="text-[#7e7e88]" />
                {fx.label}
              </span>
              <span className="text-[9.5px] text-[#71717a]">{fx.category}</span>
            </button>
          ))}
        </PanelContent>
      )}
    </div>
  );
}
