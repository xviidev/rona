import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  EaseInOutIcon,
  KeyframeAddIcon,
  KeyframeRemoveIcon,
} from "@hugeicons/core-free-icons";
import { CubicBezierEditor } from "@/components/CubicBezierEditor";
import { EASING_PRESETS } from "@/features/inspector/CurvePanel";
import {
  PanelEmptyState,
  PanelSection,
  PillToggle,
  SubtleButton,
} from "@/components/ui";
import { GpuPackagePreview } from "@/components/ui/gpu-package-preview";
import { PreviewGridCard } from "@/components/ui/preview-card";
import type { LayerSummary, StudioState } from "@/lib/rona-types";

export type AnimationPhase = "in" | "loop" | "out";

export interface AnimationPaneProps {
  activeTab: string;
  layer: LayerSummary;
  state: StudioState | null;
  absStart: number;
  localTime: number;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onApplyAnimationPreset?: (
    nodeId: string,
    presetId: string | null,
    phase?: AnimationPhase | "all"
  ) => void;
  onToggleKeyframe?: (nodeId: string) => void;
  onSetKeyframeEasing?: (nodeId: string, time: number, easing: string) => void;
  onSeek?: (time: number) => void;
}

const ANIM_PHASES: { id: AnimationPhase; label: string; title: string }[] = [
  { id: "in", label: "In", title: "Enter Preset (In)" },
  { id: "loop", label: "Loop", title: "Loop Preset" },
  { id: "out", label: "Out", title: "Exit Preset (Out)" },
];

const MOTION_PRESETS = [
  { id: "none", label: "None" },
  { id: "pop_in", label: "Pop In" },
  { id: "fade_in", label: "Fade In" },
  { id: "fade_out", label: "Fade Out" },
  { id: "slide_up", label: "Slide Up" },
  { id: "slide_down", label: "Slide Down" },
  { id: "slide_left", label: "Slide Left" },
  { id: "slide_right", label: "Slide Right" },
];

export function AnimationPane({
  activeTab,
  layer,
  state,
  absStart,
  localTime,
  onPatchNode,
  onApplyAnimationPreset,
  onToggleKeyframe,
  onSetKeyframeEasing,
  onSeek,
}: AnimationPaneProps) {
  const [animPhase, setAnimPhase] = useState<AnimationPhase>("in");
  const [hoveredAnimId, setHoveredAnimId] = useState<string | null>(null);

  const kfs = layer.keyframes ?? [];
  const hasKfHere = kfs.some((kf) => Math.abs(kf.time - localTime) <= 0.05);
  const activeKf =
    kfs.find((kf) => Math.abs(kf.time - localTime) <= 0.05) ??
    [...kfs].reverse().find((kf) => kf.time <= localTime + 0.05) ??
    kfs[0] ??
    null;

  if (activeTab === "presets") {
    if (layer.kind === "audio") {
      return (
        <PanelEmptyState subtitle="Animation presets are available on visual layers. Use the Audio panel for fades and mixer automation." />
      );
    }

    const phaseMeta = ANIM_PHASES.find((p) => p.id === animPhase) ?? ANIM_PHASES[0];
    const phasePresets = (state?.animations ?? []).filter((a) => a.phase === animPhase);
    const activePresetId =
      animPhase === "in"
        ? layer.anim_in ?? null
        : animPhase === "loop"
          ? layer.anim_loop ?? null
          : layer.anim_out ?? null;
    const hasAnyPreset = Boolean(layer.anim_in || layer.anim_loop || layer.anim_out);

    return (
      <div>
        <div className="space-y-2.5 border-b border-[#1d1d23] py-2.5">
          <div className="grid grid-cols-3 gap-1 rounded-[6px] border border-[#23232a] bg-[#111115] p-0.5">
            {ANIM_PHASES.map((ph) => (
              <PillToggle
                key={ph.id}
                active={animPhase === ph.id}
                onClick={() => setAnimPhase(ph.id)}
                className="h-6 justify-center rounded-[4px] border-0 px-2 text-[11px]"
              >
                {ph.label}
              </PillToggle>
            ))}
          </div>

          <div className="flex items-center justify-between">
            <span className="text-[11px] font-medium text-[#d4d4d8]">
              {phaseMeta.title}
            </span>
            <SubtleButton
              onClick={() => onApplyAnimationPreset?.(layer.id, null, "all")}
              disabled={!hasAnyPreset}
              className="h-6 px-2 text-[10px]"
            >
              Reset All
            </SubtleButton>
          </div>

          <div className="grid grid-cols-2 gap-2">
            <PreviewGridCard
              label="None"
              selected={!activePresetId}
              onPress={() => onApplyAnimationPreset?.(layer.id, null, animPhase)}
              preview={
                <div className="flex h-full w-full items-center justify-center bg-[#0e0e12]">
                  <div className="h-[1px] w-7 rotate-[-28deg] bg-[#3f3f46]" />
                </div>
              }
            />
            {phasePresets.map((preset) => (
              <PreviewGridCard
                key={preset.id}
                label={preset.label}
                selected={activePresetId === preset.id}
                onHoverChange={(h) => setHoveredAnimId(h ? preset.id : null)}
                onPress={() =>
                  onApplyAnimationPreset?.(layer.id, preset.id, animPhase)
                }
                preview={
                  <GpuPackagePreview
                    kind="animation"
                    id={preset.id}
                    hovered={hoveredAnimId === preset.id}
                  />
                }
              />
            ))}
          </div>
        </div>

        {phasePresets.length === 0 && (
          <PanelSection title="Motion Presets" defaultOpen>
            <div className="grid grid-cols-2 gap-1.5">
              {MOTION_PRESETS.map((p) => (
                <SubtleButton
                  key={p.id}
                  onClick={() => onPatchNode(layer.id, { anim_preset: p.id })}
                  className="h-7 justify-center text-[11px]"
                >
                  {p.label}
                </SubtleButton>
              ))}
            </div>
          </PanelSection>
        )}
      </div>
    );
  }

  if (activeTab === "keyframes") {
    if (layer.kind === "audio") {
      return (
        <PanelEmptyState subtitle="Keyframes are managed on visual layers. Use Audio Envelope for volume fades." />
      );
    }

    return (
      <div>
        <PanelSection
          title={`Keyframes (${kfs.length})`}
          defaultOpen
          headerRight={
            onToggleKeyframe ? (
              <SubtleButton
                onClick={() => onToggleKeyframe(layer.id)}
                className={
                  hasKfHere
                    ? "h-6 gap-1 border-[#fbbf24]/70 bg-[#fbbf24]/15 px-1.5 text-[10px] font-medium text-[#fbbf24] data-[hovered]:bg-[#fbbf24]/25 data-[hovered]:text-[#fbbf24]"
                    : "h-6 gap-1 px-1.5 text-[10px]"
                }
              >
                <HugeiconsIcon
                  icon={hasKfHere ? KeyframeRemoveIcon : KeyframeAddIcon}
                  size={11}
                  strokeWidth={1.8}
                />
                {hasKfHere ? "Remove" : "Add"}
              </SubtleButton>
            ) : undefined
          }
        >
          {kfs.length > 0 && (
            <div className="mb-2.5 flex flex-wrap gap-1">
              {kfs.map((kf) => {
                const isSelected = activeKf ? Math.abs(kf.time - activeKf.time) <= 0.001 : false;
                return (
                  <PillToggle
                    key={`${kf.time.toFixed(4)}`}
                    active={isSelected}
                    onClick={() => onSeek?.(absStart + kf.time)}
                    className={`mono h-6 w-auto px-2 text-[10px] ${
                      isSelected
                        ? "border-[#fbbf24]/70 bg-[#fbbf24]/15 text-[#fbbf24] data-[hovered]:bg-[#fbbf24]/25"
                        : ""
                    }`}
                  >
                    @{kf.time.toFixed(2)}s
                  </PillToggle>
                );
              })}
            </div>
          )}

          {activeKf && onSetKeyframeEasing ? (
            <div className="space-y-2">
              <div className="flex items-center justify-between text-[11px] text-[#8a8a93]">
                <span className="flex items-center gap-1">
                  <HugeiconsIcon
                    icon={EaseInOutIcon}
                    size={12}
                    strokeWidth={1.8}
                    className="text-[#d4d4d8]"
                  />
                  Easing Curve
                </span>
                <span className="mono text-[#fbbf24]">@{activeKf.time.toFixed(2)}s</span>
              </div>

              <div className="grid grid-cols-3 gap-1">
                {EASING_PRESETS.slice(0, 9).map((preset) => {
                  const isCur = activeKf.easing === preset.id;
                  const pts = Array.from({ length: 13 }, (_, i) => {
                    const t = i / 12;
                    const y = Math.max(-0.2, Math.min(1.2, preset.evalFn(t)));
                    const sx = 2 + t * 12;
                    const sy = 14 - y * 12;
                    return `${i === 0 ? "M" : "L"}${sx.toFixed(1)} ${sy.toFixed(1)}`;
                  }).join(" ");
                  return (
                    <PillToggle
                      key={preset.id}
                      active={isCur}
                      onClick={() =>
                        onSetKeyframeEasing(layer.id, activeKf.time, preset.id)
                      }
                      className="h-auto flex-col gap-0.5 rounded-[5px] p-1.5 text-[9.5px]"
                    >
                      <svg width="16" height="16" viewBox="0 0 16 16">
                        <path
                          d={pts}
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                      </svg>
                      <span className="truncate">{preset.label}</span>
                    </PillToggle>
                  );
                })}
              </div>

              <CubicBezierEditor
                points={activeKf.points ?? [0.42, 0, 0.58, 1]}
                onCommit={([x1, y1, x2, y2]) =>
                  onSetKeyframeEasing(
                    layer.id,
                    activeKf.time,
                    `cubic_bezier(${x1.toFixed(3)},${y1.toFixed(3)},${x2.toFixed(3)},${y2.toFixed(3)})`
                  )
                }
              />
            </div>
          ) : (
            <p className="text-[11px] text-[#8a8a93]">
              Add a keyframe at the playhead to configure motion and easing curves.
            </p>
          )}
        </PanelSection>
      </div>
    );
  }

  return null;
}
