import { useEffect, useMemo, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  ArrowLeft01Icon,
  ArrowRight01Icon,
  Delete02Icon,
  LinkIcon,
  UndoIcon,
} from "@hugeicons/core-free-icons";
import { Button, IconButton } from "@/components/ui/button";
import { RonaCheckbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { PanelEmptyState, PanelSection } from "@/components/ui/panel";
import { SelectRow } from "@/components/ui/select";
import type { LayerSummary, StudioState } from "@/lib/rona-types";

export type MotionTrackMode = "planar_quad" | "point2_d" | "point_2d";
export type TrackDirection = "forward" | "backward";
export type TrackApplyMode = "transform" | "corner_pin";

export interface MotionTrackQuad {
  tl: [number, number];
  tr: [number, number];
  br: [number, number];
  bl: [number, number];
}

export interface MotionTrackSummary {
  id: string;
  name: string;
  source_node_id: string;
  mode: MotionTrackMode;
  reference_time: number;
  reference_quad: MotionTrackQuad;
  sample_count: number;
  avg_confidence: number;
  attached_target_ids: string[];
}

export interface TrackApplyOptions {
  mode: TrackApplyMode;
  applyScale: boolean;
  applyRotation: boolean;
}

export interface TrackPaneProps {
  layer: LayerSummary;
  state: StudioState | null;
  tracks?: MotionTrackSummary[];
  activeTrackId?: string | null;
  isTracking?: boolean;
  onSelectTrack?: (trackId: string | null) => void;
  onCreateTrack?: (sourceNodeId: string, mode: MotionTrackMode) => void;
  onRenameTrack?: (trackId: string, name: string) => void;
  onDeleteTrack?: (trackId: string) => void;
  onRunTrack?: (trackId: string, direction: TrackDirection) => void;
  onResetTrackQuad?: (trackId: string) => void;
  onApplyTrack?: (
    trackId: string,
    targetNodeId: string,
    options: TrackApplyOptions
  ) => void;
}

function collectTargetLayerOptions(
  layers: LayerSummary[],
  excludeId: string
): Array<{ value: string; label: string }> {
  const options: Array<{ value: string; label: string }> = [];
  const walk = (nodes: LayerSummary[], prefix: string) => {
    for (const node of nodes) {
      const kind = (node.kind || "").toLowerCase();
      const isLegacyTrack =
        kind === "group" &&
        (node.role === "reel_track_audio" ||
          node.role === "reel_track_video" ||
          node.role === "reel_track_overlay");
      if (
        !isLegacyTrack &&
        node.id !== excludeId &&
        node.role !== "track_point" &&
        kind !== "track_point" &&
        kind !== "audio" &&
        kind !== "transition" &&
        kind !== "effect"
      ) {
        options.push({
          value: node.id,
          label: prefix
            ? `${prefix} / ${node.name} (${node.kind})`
            : `${node.name} (${node.kind})`,
        });
      }
      if (node.children?.length) {
        const nextPrefix = isLegacyTrack
          ? prefix
          : prefix
            ? `${prefix} / ${node.name}`
            : node.name;
        walk(node.children, nextPrefix);
      }
    }
  };
  walk(layers, "");
  return options;
}

function formatConfidencePct(confidence: number): string {
  const pct = confidence <= 1 ? confidence * 100 : confidence;
  return `${Math.round(Math.max(0, Math.min(100, pct)))}%`;
}

export function TrackPane({
  layer,
  state,
  tracks = [],
  activeTrackId = null,
  isTracking = false,
  onSelectTrack,
  onCreateTrack,
  onRenameTrack,
  onDeleteTrack,
  onRunTrack,
  onResetTrackQuad,
  onApplyTrack,
}: TrackPaneProps) {
  const layerKind = (layer.kind || "").toLowerCase();
  const canCreateSourceTrack = layerKind === "video" || layerKind === "image";

  const [editingTrackId, setEditingTrackId] = useState<string | null>(null);
  const [draftName, setDraftName] = useState("");
  const [targetNodeId, setTargetNodeId] = useState<string>("");
  const [applyScale, setApplyScale] = useState<boolean>(false);
  const [applyRotation, setApplyRotation] = useState<boolean>(false);

  const activeTrack = useMemo(
    () =>
      (layer.role === "track_point" ? tracks.find((t) => t.id === layer.id) : undefined) ??
      tracks.find((t) => t.id === activeTrackId) ??
      tracks[0] ??
      null,
    [tracks, activeTrackId, layer.id, layer.role]
  );

  const targetOptions = useMemo(
    () => collectTargetLayerOptions(state?.layers ?? [], activeTrack?.source_node_id ?? layer.id),
    [state?.layers, activeTrack?.source_node_id, layer.id]
  );

  useEffect(() => {
    if (targetOptions.length === 0) {
      setTargetNodeId("");
      return;
    }
    if (!targetOptions.some((opt) => opt.value === targetNodeId)) {
      const preferred =
        targetOptions.find((opt) => opt.value === layer.id)?.value ?? targetOptions[0].value;
      setTargetNodeId(preferred);
    }
  }, [targetOptions, targetNodeId, layer.id]);

  const startRename = (track: MotionTrackSummary) => {
    setEditingTrackId(track.id);
    setDraftName(track.name);
  };

  const commitRename = (track: MotionTrackSummary) => {
    const trimmed = draftName.trim();
    if (trimmed && trimmed !== track.name) {
      onRenameTrack?.(track.id, trimmed);
    }
    setEditingTrackId(null);
  };

  return (
    <div className="space-y-3">
      <PanelSection title="1. Track Point">
        {canCreateSourceTrack ? (
          <Button
            variant="default"
            size="sm"
            disabled={isTracking || !onCreateTrack}
            onClick={() => onCreateTrack?.(layer.id, "point_2d")}
            className="h-7 w-full justify-center text-[11px]"
          >
            <HugeiconsIcon icon={Add01Icon} size={12} strokeWidth={2} />
            <span>New Track Point on {layer.name || "Clip"}</span>
          </Button>
        ) : (
          <div className="rounded-[5px] border border-[#23232a] bg-[#141418] px-2.5 py-2 text-[11px] leading-relaxed text-[#8a8a93]">
            {tracks.length > 0
              ? "Select a Track Point below to track motion, attach a layer, or query its .x / .y in Rona Script."
              : "Select a Video or Image layer first to create a Track Point."}
          </div>
        )}
      </PanelSection>

      <PanelSection
        title="Track Points"
        headerRight={
          tracks.length > 0 ? (
            <span className="font-mono text-[10px] text-[#7e7e88]">{tracks.length}</span>
          ) : undefined
        }
      >
        {tracks.length === 0 ? (
          <PanelEmptyState
            title="No track points yet"
            subtitle="Create a Track Point on a video or image layer to follow an object."
          />
        ) : (
          <div className="space-y-1.5">
            {tracks.map((track) => {
              const isSelected = activeTrack?.id === track.id;
              const isEditing = editingTrackId === track.id;
              return (
                <div
                  key={track.id}
                  onClick={() => onSelectTrack?.(track.id)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(ev) => {
                    if (ev.key === "Enter" || ev.key === " ") {
                      ev.preventDefault();
                      onSelectTrack?.(track.id);
                    }
                  }}
                  className={`cursor-pointer rounded-[6px] border px-2 py-1.5 transition-colors ${
                    isSelected
                      ? "border-[#52525b] bg-[#1d1d24]"
                      : "border-[#23232a] bg-[#141418] hover:border-[#32323b] hover:bg-[#19191f]"
                  }`}
                >
                  <div className="flex items-center justify-between gap-1.5">
                    {isEditing ? (
                      <Input
                        autoFocus
                        value={draftName}
                        onClick={(ev) => ev.stopPropagation()}
                        onChange={(ev) => setDraftName(ev.target.value)}
                        onBlur={() => commitRename(track)}
                        onKeyDown={(ev) => {
                          ev.stopPropagation();
                          if (ev.key === "Enter") commitRename(track);
                          if (ev.key === "Escape") setEditingTrackId(null);
                        }}
                        className="h-5 px-1.5 text-[11px]"
                      />
                    ) : (
                      <button
                        type="button"
                        onDoubleClick={(ev) => {
                          ev.stopPropagation();
                          if (onRenameTrack) startRename(track);
                        }}
                        className="min-w-0 flex-1 truncate text-left text-[11.5px] font-medium text-[#f4f4f5]"
                        title={onRenameTrack ? "Double-click to rename" : track.name}
                      >
                        {track.name}
                      </button>
                    )}
                    <div className="flex shrink-0 items-center gap-1">
                      <span className="rounded-[3px] border border-[#2a2a33] bg-[#111115] px-1 py-0.5 text-[9.5px] text-[#a1a1aa]">
                        Point
                      </span>
                      {onDeleteTrack && (
                        <IconButton
                          title="Delete track point"
                          disabled={isTracking}
                          onClick={(ev) => {
                            ev.stopPropagation();
                            onDeleteTrack(track.id);
                          }}
                          className="h-5 w-5 text-[#7e7e88] hover:text-red-300"
                        >
                          <HugeiconsIcon icon={Delete02Icon} size={11} strokeWidth={1.8} />
                        </IconButton>
                      )}
                    </div>
                  </div>
                  <div className="mt-1 flex items-center justify-between text-[10px] text-[#7e7e88]">
                    <span className="font-mono">
                      {track.sample_count} {track.sample_count === 1 ? "sample" : "samples"}
                    </span>
                    <span className="font-mono">
                      Conf {formatConfidencePct(track.avg_confidence)}
                    </span>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </PanelSection>

      {activeTrack && (
        <>
          <PanelSection title="2. Position & Track">
            <div className="space-y-2">
              <div className="rounded-[5px] border border-[#23232a] bg-[#141418] px-2.5 py-1.5 text-[10.5px] leading-relaxed text-[#a1a1aa]">
                {activeTrack.sample_count > 0 ? (
                  <span>
                    Tracked <strong className="font-mono text-[#f4f4f5]">{activeTrack.sample_count}</strong> frames
                    {" · "}
                    <span className="font-mono text-[#d4d4d8]">
                      {formatConfidencePct(activeTrack.avg_confidence)}
                    </span>{" "}
                    ready to apply.
                  </span>
                ) : (
                  <span>
                    Drag the box or corners on the video over the object, then click Track Forward/Backward.
                  </span>
                )}
              </div>
              {(() => {
                const isWebRuntime =
                  typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window);
                return (
                  <>
                    {isWebRuntime && (
                      <div className="rounded-[5px] border border-[#2a2a33] bg-[#141418] px-2.5 py-1.5 text-[10.5px] text-[#a1a1aa]">
                        Desktop app required for frame tracking.
                      </div>
                    )}
                    <div className="grid grid-cols-2 gap-1.5">
                      <Button
                        size="sm"
                        variant="default"
                        disabled={isTracking || !onRunTrack || isWebRuntime}
                        onClick={() => onRunTrack?.(activeTrack.id, "backward")}
                        className="h-7 justify-center text-[11px]"
                      >
                        <HugeiconsIcon icon={ArrowLeft01Icon} size={12} strokeWidth={2} />
                        <span>Track Backward</span>
                      </Button>
                      <Button
                        size="sm"
                        variant="default"
                        disabled={isTracking || !onRunTrack || isWebRuntime}
                        onClick={() => onRunTrack?.(activeTrack.id, "forward")}
                        className="h-7 justify-center text-[11px]"
                      >
                        <span>Track Forward</span>
                        <HugeiconsIcon icon={ArrowRight01Icon} size={12} strokeWidth={2} />
                      </Button>
                    </div>
                  </>
                );
              })()}
              <Button
                size="sm"
                variant="subtle"
                disabled={isTracking || !onResetTrackQuad}
                onClick={() => onResetTrackQuad?.(activeTrack.id)}
                className="h-6 w-full justify-center text-[11px]"
              >
                <HugeiconsIcon icon={UndoIcon} size={11} strokeWidth={1.9} />
                <span>Reset Box</span>
              </Button>
              {isTracking && (
                <div className="space-y-1 rounded-[5px] border border-[#2a2a33] bg-[#141418] px-2.5 py-2">
                  <div className="flex items-center justify-between text-[10.5px] text-[#e4e4e7]">
                    <span>Tracking motion...</span>
                    <span className="font-mono text-[#a1a1aa]">
                      {activeTrack.sample_count}f
                    </span>
                  </div>
                  <div className="h-1 w-full overflow-hidden rounded-full bg-[#23232a]">
                    <div className="h-full w-2/3 animate-pulse rounded-full bg-[#f4f4f5]" />
                  </div>
                </div>
              )}
            </div>
          </PanelSection>

          <PanelSection title="3. Attach to Layer">
            <div className="space-y-2">
              <SelectRow
                label="Target"
                value={targetNodeId}
                options={
                  targetOptions.length > 0
                    ? targetOptions
                    : [{ value: "", label: "No eligible layers" }]
                }
                disabled={isTracking || targetOptions.length === 0}
                onChange={setTargetNodeId}
              />

              <div className="flex items-center gap-4 pt-0.5">
                <RonaCheckbox
                  label="Scale"
                  checked={applyScale}
                  onCheckedChange={setApplyScale}
                  disabled={isTracking}
                />
                <RonaCheckbox
                  label="Rotation"
                  checked={applyRotation}
                  onCheckedChange={setApplyRotation}
                  disabled={isTracking}
                />
              </div>

              <Button
                variant="primary"
                size="sm"
                disabled={isTracking || !targetNodeId || !onApplyTrack || activeTrack.sample_count === 0}
                onClick={() =>
                  onApplyTrack?.(activeTrack.id, targetNodeId, {
                    mode: "transform",
                    applyScale,
                    applyRotation,
                  })
                }
                className="h-7 w-full justify-center text-[11px]"
              >
                <HugeiconsIcon icon={LinkIcon} size={12} strokeWidth={2} />
                <span>{activeTrack.sample_count > 0 ? "Apply Track Point" : "Track Motion First"}</span>
              </Button>
              <div className="rounded-[5px] border border-[#23232a] bg-[#111115] px-2 py-1.5 font-mono text-[10px] text-[#8a8a93]">
                <span className="text-[#71717a]">Script: </span>
                <span className="text-[#d4d4d8]">
                  scene.querySelector(&quot;#{activeTrack.name}&quot;)
                </span>
              </div>
            </div>
          </PanelSection>
        </>
      )}
    </div>
  );
}
