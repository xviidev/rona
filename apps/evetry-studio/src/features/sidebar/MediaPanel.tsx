import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Copy01Icon,
  Delete02Icon,
  Image01Icon,
  MusicNote01Icon,
  Video01Icon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import {
  PanelContent,
  PanelEmptyState,
  PanelHeaderTabs,
  PanelSearchInput,
  PanelTab,
  PanelTabs,
} from "@/components/ui/panel";
import { SwitchRow } from "@/components/ui/switch";
import type { MediaImportProgress, StudioMedia } from "@/lib/rona-types";

export interface MediaPanelProps {
  mode: "forma" | "reel";
  media: StudioMedia[];
  pendingImports?: MediaImportProgress[];
  onImportMedia?: (options?: { addToTimeline?: boolean; asOverlay?: boolean }) => void;
  onPasteMedia?: (options?: { asOverlay?: boolean }) => void;
  onAddMediaToTimeline?: (assetId: string, asOverlay: boolean) => void;
  onRemoveMediaAsset?: (assetId: string) => void;
}

const FILTER_TABS = [
  { id: "all", label: "All" },
  { id: "video", label: "Video" },
  { id: "image", label: "Images" },
  { id: "audio", label: "Audio" },
] as const;

type MediaFilter = (typeof FILTER_TABS)[number]["id"];

export function MediaPanel({
  mode,
  media,
  pendingImports = [],
  onImportMedia,
  onPasteMedia,
  onAddMediaToTimeline,
  onRemoveMediaAsset,
}: MediaPanelProps) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<MediaFilter>("all");
  const [addAsOverlay, setAddAsOverlay] = useState(false);

  const visibleTabs =
    mode === "forma"
      ? FILTER_TABS.filter((t) => t.id !== "video" && t.id !== "audio")
      : FILTER_TABS;

  useEffect(() => {
    if (mode === "forma" && (filter === "video" || filter === "audio")) {
      setFilter("all");
    }
  }, [mode, filter]);

  const handleOverlaySwitch = (checked: boolean) => {
    setAddAsOverlay(checked);
    if (checked && filter === "audio") {
      setFilter("all");
    }
  };

  const q = query.trim().toLowerCase();
  const filteredMedia = media.filter((m) => {
    const k = m.kind.toLowerCase();
    if (mode === "forma" && (k.includes("video") || k.includes("audio"))) return false;
    if (filter === "video" && !k.includes("video")) return false;
    if (filter === "image" && !k.includes("image")) return false;
    if (filter === "audio" && !k.includes("audio")) return false;
    if (q && !m.name.toLowerCase().includes(q)) return false;
    return true;
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <PanelHeaderTabs
        header={
          <div className="space-y-2">
            {/* Primary Actions: Import Media + Paste */}
            <div className="flex items-center gap-1.5">
              {onImportMedia && (
                <Button
                  variant="primary"
                  className="flex-1 justify-center"
                  onClick={() => onImportMedia({ addToTimeline: false, asOverlay: addAsOverlay })}
                >
                  <HugeiconsIcon icon={mode === "forma" ? Image01Icon : Video01Icon} size={13} strokeWidth={1.7} />
                  Import Media
                </Button>
              )}
              {onPasteMedia && (
                <Button
                  variant="default"
                  size="icon"
                  title="Paste image from clipboard (Ctrl+V)"
                  onClick={() => onPasteMedia({ asOverlay: addAsOverlay })}
                >
                  <HugeiconsIcon icon={Copy01Icon} size={13} strokeWidth={1.7} />
                </Button>
              )}
            </div>

            {/* Search Media Assets */}
            <PanelSearchInput
              value={query}
              onChange={setQuery}
              placeholder="Search media assets..."
            />

            {/* Switch: Add as Overlay */}
            {mode === "reel" && (
              <SwitchRow
                label="Add as Overlay"
                checked={addAsOverlay}
                onCheckedChange={handleOverlaySwitch}
              />
            )}
          </div>
        }
        tabs={
          <PanelTabs>
            {visibleTabs.map((tab) => {
              const disabled = addAsOverlay && tab.id === "audio";
              return (
                <PanelTab
                  key={tab.id}
                  label={tab.label}
                  active={filter === tab.id}
                  disabled={disabled}
                  onClick={() => {
                    if (!disabled) setFilter(tab.id);
                  }}
                />
              );
            })}
          </PanelTabs>
        }
      />

      <PanelContent innerClassName="space-y-1.5">
        {/* Async Background Import Progress */}
        {pendingImports.length > 0 && (
          <div className="space-y-1.5 pb-1">
            {pendingImports.map((job) => (
              <div
                key={job.job_id}
                className={`rounded-[6px] border p-2 text-[11px] ${
                  job.error
                    ? "border-red-500/30 bg-red-950/25"
                    : "border-[#2a2a33] bg-[#17171c]"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate font-medium text-[#f4f4f5]">{job.name}</span>
                  <span className="mono shrink-0 text-[10px] text-[#8a8a93]">
                    {job.error ? "Failed" : `${Math.min(100, Math.max(0, job.percent))}%`}
                  </span>
                </div>
                <div className="mt-0.5 truncate text-[10px] text-[#7e7e88]">
                  {job.error ?? job.stage}
                </div>
                {!job.error && (
                  <div className="mt-1.5 h-[3px] w-full overflow-hidden rounded-full bg-[#23232a]">
                    <div
                      style={{ width: `${Math.min(100, Math.max(4, job.percent))}%` }}
                      className="h-full rounded-full bg-[#f4f4f5] transition-[width] duration-150"
                    />
                  </div>
                )}
              </div>
            ))}
          </div>
        )}

        {/* Media Asset Cards */}
        {filteredMedia.length === 0 ? (
          <PanelEmptyState>
            {media.length === 0
              ? mode === "forma"
                ? "Click Import Media or drag & drop images into your library, then click + to add to the canvas."
                : "Click Import Media or drag & drop files into your library, then click + to add to the timeline."
              : "No media matches the current filter."}
          </PanelEmptyState>
        ) : (
          filteredMedia.map((m) => {
            const k = m.kind.toLowerCase();
            const isAudio = k.includes("audio");
            const isVideo = k.includes("video");
            const kindLabel = isVideo ? "Video" : isAudio ? "Audio" : "Image";
            const canAdd = !(addAsOverlay && isAudio);

            return (
              <div
                key={m.id}
                className={`group flex items-center gap-2.5 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-1.5 text-xs transition-colors hover:border-[#2e2e36] hover:bg-[#19191f] ${
                  !canAdd ? "opacity-45" : ""
                }`}
              >
                <div className="relative h-10 w-14 shrink-0 overflow-hidden rounded-[4px] border border-[#23232a] bg-[#0e0e11]">
                  {m.thumbnail_data_url ? (
                    <img
                      src={m.thumbnail_data_url}
                      alt={m.name}
                      className="h-full w-full object-cover"
                    />
                  ) : (
                    <div className="flex h-full w-full items-center justify-center text-[#71717a]">
                      <HugeiconsIcon
                        icon={
                          isVideo ? Video01Icon : isAudio ? MusicNote01Icon : Image01Icon
                        }
                        size={15}
                        strokeWidth={1.6}
                      />
                    </div>
                  )}
                  {mode === "reel" && m.duration_secs != null && (
                    <span className="mono absolute right-0.5 bottom-0.5 rounded-[3px] bg-black/80 px-1 py-[0.5px] text-[8.5px] leading-tight text-[#e4e4e7]">
                      {m.duration_secs.toFixed(1)}s
                    </span>
                  )}
                </div>

                <div className="min-w-0 flex-1">
                  <div className="truncate text-[11.5px] font-medium text-[#e4e4e7]">
                    {m.name}
                  </div>
                  <div className="mono mt-0.5 truncate text-[9.5px] text-[#7e7e88]">
                    {kindLabel}
                    {m.width && m.height ? ` · ${m.width}×${m.height}` : ""}
                    {mode === "reel" && m.duration_secs != null
                      ? ` · ${m.duration_secs.toFixed(1)}s`
                      : ""}
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-0.5">
                  {onAddMediaToTimeline && (
                    <button
                      type="button"
                      disabled={!canAdd}
                      onClick={() => onAddMediaToTimeline(m.id, addAsOverlay)}
                      title={
                        !canAdd
                          ? "Audio cannot be added as an overlay"
                          : mode === "forma"
                            ? "Add to Canvas"
                            : addAsOverlay
                              ? "Add as Overlay"
                              : "Add to Timeline"
                      }
                      className={`inline-flex h-6 w-6 items-center justify-center rounded-[4px] border transition-colors ${
                        !canAdd
                          ? "cursor-not-allowed border-[#1f1f25] text-[#52525b]"
                          : "cursor-pointer border-[#26262e] bg-[#1a1a20] text-[#d4d4d8] hover:border-white/25 hover:bg-[#f4f4f5] hover:text-[#09090b]"
                      }`}
                    >
                      <svg
                        viewBox="0 0 12 12"
                        aria-hidden="true"
                        className="h-3 w-3"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.7"
                        strokeLinecap="round"
                      >
                        <path d="M6 2.25V9.75M2.25 6H9.75" />
                      </svg>
                    </button>
                  )}
                  {onRemoveMediaAsset && (
                    <button
                      type="button"
                      onClick={() => onRemoveMediaAsset(m.id)}
                      title="Remove media from project"
                      className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[4px] text-[#71717a] transition-colors hover:bg-red-500/10 hover:text-red-400"
                    >
                      <HugeiconsIcon icon={Delete02Icon} size={12} strokeWidth={1.7} />
                    </button>
                  )}
                </div>
              </div>
            );
          })
        )}
      </PanelContent>
    </div>
  );
}
