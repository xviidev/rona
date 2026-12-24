import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  AlignEndHorizontalIcon,
  AlignHorizontalCenterIcon,
  AlignLeftIcon,
  AlignRightIcon,
  AlignStartHorizontalIcon,
  AlignVerticalCenterIcon,
  ArrowLeft01Icon,
  ArrowRight01Icon,
  DiamondIcon,
  FlipHorizontal01Icon,
  FlipVertical01Icon,
  LinkIcon,
  LinkOffIcon,
} from "@hugeicons/core-free-icons";
import { Button, IconButton, PillToggle } from "@/components/ui/button";
import { DragNumberInput } from "@/components/ui/input";
import {
  InspectorRow,
  SectionResetButton,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import { PanelGroup, PanelSection } from "@/components/ui/panel";
import { SelectRow } from "@/components/ui/select";
import { SwitchRow } from "@/components/ui/switch";
import type { LayerSummary, StudioState } from "@/lib/rona-types";

const ANCHOR_GRID: Array<[number, number, string]> = [
  [0, 0, "Top Left"],
  [0.5, 0, "Top Center"],
  [1, 0, "Top Right"],
  [0, 0.5, "Middle Left"],
  [0.5, 0.5, "Center"],
  [1, 0.5, "Middle Right"],
  [0, 1, "Bottom Left"],
  [0.5, 1, "Bottom Center"],
  [1, 1, "Bottom Right"],
];

const CANVAS_RATIO_PRESETS = [
  { label: "16:9", w: 1920, h: 1080 },
  { label: "9:16", w: 1080, h: 1920 },
  { label: "1:1", w: 1080, h: 1080 },
  { label: "4:5", w: 1080, h: 1350 },
];

const FPS_PRESETS = [24, 30, 60];
const SPEED_PRESETS = [0.5, 1, 1.5, 2];

const WARP_PRESETS = [
  { id: "none", label: "None" },
  { id: "arc", label: "Arc" },
  { id: "arch", label: "Arch" },
  { id: "bulge", label: "Bulge" },
  { id: "flag", label: "Flag" },
  { id: "wave", label: "Wave" },
  { id: "rise", label: "Rise" },
  { id: "fish", label: "Fish" },
  { id: "inflate", label: "Inflate" },
] as const;

function TransformNumberRow({
  label,
  hideLabel = false,
  value,
  min,
  max,
  step = 1,
  speed,
  decimals = 0,
  unit = "",
  onChange,
  showKeyframe = false,
  hasKfAtPlayhead = false,
  hasPrevKf = false,
  hasNextKf = false,
  onPrevKf,
  onToggleKf,
  onNextKf,
}: {
  label: string;
  hideLabel?: boolean;
  value: number;
  min?: number;
  max?: number;
  step?: number;
  speed?: number;
  decimals?: number;
  unit?: string;
  onChange: (v: number) => void;
  showKeyframe?: boolean;
  hasKfAtPlayhead?: boolean;
  hasPrevKf?: boolean;
  hasNextKf?: boolean;
  onPrevKf?: () => void;
  onToggleKf?: () => void;
  onNextKf?: () => void;
}) {
  return (
    <div
      className={
        hideLabel
          ? "flex min-h-[28px] items-center justify-end gap-1"
          : "flex min-h-[28px] w-full items-center justify-between gap-2"
      }
    >
      {!hideLabel && (
        <span className="min-w-0 flex-1 truncate text-[12px] font-normal text-[#a1a1aa]">
          {label}
        </span>
      )}
      <div className="flex shrink-0 items-center gap-1">
        <div className="flex h-[26px] w-[96px] items-center overflow-hidden rounded-[6px] border border-[#26262e] bg-[#141418] transition-colors focus-within:border-[#3f3f4a] hover:border-[#32323b]">
          <div className="min-w-0 flex-1">
            <DragNumberInput
              value={value}
              min={min}
              max={max}
              step={step}
              speed={speed ?? step}
              decimals={decimals}
              onChange={onChange}
              className="h-[24px] w-full rounded-none border-0 bg-transparent px-1.5 text-center font-mono text-[11.5px]"
            />
          </div>
          {unit && (
            <span className="flex h-full w-[24px] shrink-0 items-center justify-center border-l border-[#23232b] bg-[#18181d] text-[10.5px] text-[#8a8a93]">
              {unit}
            </span>
          )}
        </div>
        {showKeyframe && (
          <div className="flex items-center gap-0.5">
            <IconButton
              size="sm"
              disabled={!hasPrevKf}
              onClick={onPrevKf}
              title="Previous keyframe"
              className="h-5 w-4 rounded-[4px]"
            >
              <HugeiconsIcon icon={ArrowLeft01Icon} size={11} strokeWidth={1.8} />
            </IconButton>
            <IconButton
              size="sm"
              onClick={onToggleKf}
              title={hasKfAtPlayhead ? "Remove keyframe" : "Add keyframe"}
              className="h-5 w-5 rounded-[4px]"
            >
              <HugeiconsIcon
                icon={DiamondIcon}
                size={11}
                strokeWidth={1.8}
                className={
                  hasKfAtPlayhead
                    ? "text-[#fafafa] [&_path]:fill-current"
                    : "text-[#71717a]"
                }
              />
            </IconButton>
            <IconButton
              size="sm"
              disabled={!hasNextKf}
              onClick={onNextKf}
              title="Next keyframe"
              className="h-5 w-4 rounded-[4px]"
            >
              <HugeiconsIcon icon={ArrowRight01Icon} size={11} strokeWidth={1.8} />
            </IconButton>
          </div>
        )}
      </div>
    </div>
  );
}

export interface TransformPaneProps {
  mode: "forma" | "reel";
  activeTab: string;
  layer?: LayerSummary;
  state: StudioState | null;
  absStart: number;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onUpdateScene?: (patch: Record<string, unknown>) => void | Promise<void>;
  onSetTiming: (nodeId: string, start: number, duration: number | null) => void;
  onSeek?: (time: number) => void;
  onTogglePropKeyframe?: (nodeId: string, prop: string, value?: number) => void;
}

export function TransformPane({
  mode,
  activeTab,
  layer,
  state,
  absStart,
  onPatchNode,
  onUpdateScene,
  onSetTiming,
  onSeek,
  onTogglePropKeyframe,
}: TransformPaneProps) {
  const [lockAspect, setLockAspect] = useState(false);
  const [lockScale, setLockScale] = useState(true);
  const [warpPreset, setWarpPreset] = useState<string>("none");
  const [warpBend, setWarpBend] = useState(0.5);
  const [warpH, setWarpH] = useState(0.0);
  const [warpV, setWarpV] = useState(0.0);

  // ==================== CANVAS MODE ====================
  if (!layer) {
    if (activeTab !== "geometry" || !state || !onUpdateScene) {
      return null;
    }

    const sceneW = state.scene.width || 1080;
    const sceneH = state.scene.height || 1080;
    const sceneFps = state.scene.fps || 30;
    const sceneDur = state.scene.duration || 6;

    return (
      <div className="space-y-3">
        <PanelGroup title="Canvas">
          <div className="grid grid-cols-4 gap-1">
            {CANVAS_RATIO_PRESETS.map((preset) => {
              const isActive = sceneW === preset.w && sceneH === preset.h;
              return (
                <PillToggle
                  key={preset.label}
                  active={isActive}
                  onClick={() => onUpdateScene({ width: preset.w, height: preset.h })}
                  className="h-6 justify-center text-[10.5px]"
                >
                  {preset.label}
                </PillToggle>
              );
            })}
          </div>
          <InspectorRow label="Width">
            <UnitNumberInput
              value={sceneW}
              unit="px"
              min={64}
              max={7680}
              step={10}
              onChange={(w) => onUpdateScene({ width: Math.round(w) })}
            />
          </InspectorRow>
          <InspectorRow label="Height">
            <UnitNumberInput
              value={sceneH}
              unit="px"
              min={64}
              max={4320}
              step={10}
              onChange={(h) => onUpdateScene({ height: Math.round(h) })}
            />
          </InspectorRow>
          <InspectorRow label="FPS">
            <UnitNumberInput
              value={sceneFps}
              unit="fps"
              min={1}
              max={120}
              step={1}
              onChange={(fps) => onUpdateScene({ fps: Math.round(fps) })}
            />
          </InspectorRow>
          <div className="grid grid-cols-3 gap-1">
            {FPS_PRESETS.map((fps) => (
              <PillToggle
                key={fps}
                active={sceneFps === fps}
                onClick={() => onUpdateScene({ fps })}
                className="h-6 justify-center text-[10.5px]"
              >
                {fps} fps
              </PillToggle>
            ))}
          </div>
          {mode === "reel" && (
            <InspectorRow label="Duration">
              <UnitNumberInput
                value={sceneDur}
                unit="s"
                min={0.5}
                max={3600}
                step={0.5}
                precision={2}
                onChange={(duration) => onUpdateScene({ duration })}
              />
            </InspectorRow>
          )}
        </PanelGroup>

        {mode === "reel" && (
          <PanelGroup title="Proxy">
            <SelectRow
              label="Resolution"
              value={state.scene.proxy_quality ?? "off"}
              options={[
                { value: "off", label: "Off (Original)" },
                { value: "half", label: "Half (1/2)" },
                { value: "quarter", label: "Quarter (1/4)" },
              ]}
              onChange={(v) => onUpdateScene({ proxy_quality: v })}
            />
          </PanelGroup>
        )}
      </div>
    );
  }

  // ==================== LAYER MODE ====================
  const kind = (layer.kind || "").toLowerCase();
  const isVideo = kind === "video";
  const isImage = kind === "image";
  const isAudio = kind === "audio";
  const isComposition = kind === "composition";
  const hasPlayback = isVideo || isAudio || isComposition;
  const hasMediaFit = isVideo || isImage;

  const scaleX = layer.scale_x ?? 1;
  const scaleY = layer.scale_y ?? 1;
  const skewX = layer.skew_x ?? 0;
  const skewY = layer.skew_y ?? 0;
  const sceneW = state?.scene.width ?? 1080;
  const sceneH = state?.scene.height ?? 1080;

  const localT = Math.max(0, (state?.clock.time ?? 0) - absStart);
  const propMap = layer.prop_keyframes ?? {};
  const showKf = mode === "reel" && Boolean(onTogglePropKeyframe);

  const propKfProps = (propPath: string, currentVal: number) => {
    const times = propMap[propPath] ?? [];
    const hasKfAtPlayhead = times.some((t) => Math.abs(t - localT) <= 0.05);
    let prevT: number | undefined;
    let nextT: number | undefined;
    for (const t of times) {
      if (t < localT - 0.05) prevT = t;
      else if (t > localT + 0.05 && nextT === undefined) nextT = t;
    }
    return {
      showKeyframe: showKf,
      hasKfAtPlayhead,
      hasPrevKf: prevT !== undefined && Boolean(onSeek),
      hasNextKf: nextT !== undefined && Boolean(onSeek),
      onPrevKf: () => prevT !== undefined && onSeek?.(Math.max(0, absStart + prevT)),
      onToggleKf: () => onTogglePropKeyframe?.(layer.id, propPath, currentVal),
      onNextKf: () => nextT !== undefined && onSeek?.(Math.max(0, absStart + nextT)),
    };
  };

  // ==================== TAB 1: GEOMETRY ====================
  if (activeTab === "geometry") {
    const handleScaleXChange = (pct: number) => {
      const nextX = pct / 100;
      if (lockScale) {
        const mag = Math.abs(nextX);
        onPatchNode(layer.id, {
          scale_x: nextX,
          scale_y: scaleY < 0 ? -mag : mag,
        });
      } else {
        onPatchNode(layer.id, { scale_x: nextX });
      }
    };

    const handleScaleYChange = (pct: number) => {
      const nextY = pct / 100;
      if (lockScale) {
        const mag = Math.abs(nextY);
        onPatchNode(layer.id, {
          scale_x: scaleX < 0 ? -mag : mag,
          scale_y: nextY,
        });
      } else {
        onPatchNode(layer.id, { scale_y: nextY });
      }
    };
    const ratio = layer.h > 0 ? layer.w / layer.h : 1;

    const handleWidthChange = (nextW: number) => {
      const clampedW = Math.max(1, nextW);
      if (lockAspect && ratio > 0) {
        onPatchNode(layer.id, {
          w: clampedW,
          h: Math.max(1, Math.round(clampedW / ratio)),
        });
      } else {
        onPatchNode(layer.id, { w: clampedW });
      }
    };

    const handleHeightChange = (nextH: number) => {
      const clampedH = Math.max(1, nextH);
      if (lockAspect && ratio > 0) {
        onPatchNode(layer.id, {
          w: Math.max(1, Math.round(clampedH * ratio)),
          h: clampedH,
        });
      } else {
        onPatchNode(layer.id, { h: clampedH });
      }
    };

    const isTransformDefault =
      Math.abs(scaleX - 1) < 0.001 &&
      Math.abs(scaleY - 1) < 0.001 &&
      Math.abs(layer.rotation) < 0.01 &&
      Math.abs(skewX) < 0.01 &&
      Math.abs(skewY) < 0.01;

    const isAnchorDefault =
      Math.abs(layer.anchor_x - 0.5) < 0.01 && Math.abs(layer.anchor_y - 0.5) < 0.01;

    return (
      <div className="space-y-1">
        {/* Alignment (6 icon-only buttons) */}
        <PanelGroup title="Alignment">
          <div className="grid grid-cols-6 gap-1 rounded-[6px] border border-[#23232b] bg-[#141418] p-1">
            <IconButton
              size="sm"
              title="Align left"
              onClick={() => onPatchNode(layer.id, { x: 0 })}
              className="h-6 w-full rounded-[4px]"
            >
              <HugeiconsIcon icon={AlignLeftIcon} size={13} strokeWidth={1.8} />
            </IconButton>
            <IconButton
              size="sm"
              title="Align horizontal center"
              onClick={() => onPatchNode(layer.id, { x: Math.round((sceneW - layer.w) * 0.5) })}
              className="h-6 w-full rounded-[4px]"
            >
              <HugeiconsIcon icon={AlignHorizontalCenterIcon} size={13} strokeWidth={1.8} />
            </IconButton>
            <IconButton
              size="sm"
              title="Align right"
              onClick={() => onPatchNode(layer.id, { x: Math.round(sceneW - layer.w) })}
              className="h-6 w-full rounded-[4px]"
            >
              <HugeiconsIcon icon={AlignRightIcon} size={13} strokeWidth={1.8} />
            </IconButton>
            <IconButton
              size="sm"
              title="Align top"
              onClick={() => onPatchNode(layer.id, { y: 0 })}
              className="h-6 w-full rounded-[4px]"
            >
              <HugeiconsIcon icon={AlignStartHorizontalIcon} size={13} strokeWidth={1.8} />
            </IconButton>
            <IconButton
              size="sm"
              title="Align vertical center"
              onClick={() => onPatchNode(layer.id, { y: Math.round((sceneH - layer.h) * 0.5) })}
              className="h-6 w-full rounded-[4px]"
            >
              <HugeiconsIcon icon={AlignVerticalCenterIcon} size={13} strokeWidth={1.8} />
            </IconButton>
            <IconButton
              size="sm"
              title="Align bottom"
              onClick={() => onPatchNode(layer.id, { y: Math.round(sceneH - layer.h) })}
              className="h-6 w-full rounded-[4px]"
            >
              <HugeiconsIcon icon={AlignEndHorizontalIcon} size={13} strokeWidth={1.8} />
            </IconButton>
          </div>
        </PanelGroup>

        {/* Position & Size */}
        <PanelSection title="Position & Size" defaultOpen>
          <TransformNumberRow
            label="X"
            value={Math.round(layer.x)}
            step={1}
            unit="px"
            onChange={(v) => onPatchNode(layer.id, { x: v })}
            {...propKfProps("frame.x", layer.x)}
          />
          <TransformNumberRow
            label="Y"
            value={Math.round(layer.y)}
            step={1}
            unit="px"
            onChange={(v) => onPatchNode(layer.id, { y: v })}
            {...propKfProps("frame.y", layer.y)}
          />
          <div className="flex items-stretch justify-between gap-1.5">
            <div className="flex min-w-0 flex-1 items-center justify-between gap-1">
              <div className="flex flex-col justify-between self-stretch py-1.5">
                <span className="text-[12px] font-normal leading-none text-[#a1a1aa]">W</span>
                <span className="text-[12px] font-normal leading-none text-[#a1a1aa]">H</span>
              </div>
              <div className="flex flex-col items-center justify-center">
                <div
                  className={
                    lockAspect
                      ? "ml-2.5 h-2.5 w-2.5 rounded-tl-[3px] border-t border-l border-[#52525b]"
                      : "ml-2.5 h-2.5 w-2.5 rounded-tl-[3px] border-t border-l border-[#26262e]"
                  }
                />
                <IconButton
                  size="sm"
                  active={lockAspect}
                  title={lockAspect ? "Unlock W:H aspect ratio" : "Lock W:H aspect ratio"}
                  onClick={() => setLockAspect((v) => !v)}
                  className="h-5 w-5 rounded-[4px]"
                >
                  <HugeiconsIcon
                    icon={lockAspect ? LinkIcon : LinkOffIcon}
                    size={11}
                    strokeWidth={1.8}
                  />
                </IconButton>
                <div
                  className={
                    lockAspect
                      ? "ml-2.5 h-2.5 w-2.5 rounded-bl-[3px] border-b border-l border-[#52525b]"
                      : "ml-2.5 h-2.5 w-2.5 rounded-bl-[3px] border-b border-l border-[#26262e]"
                  }
                />
              </div>
            </div>
            <div className="flex shrink-0 flex-col gap-2">
              <TransformNumberRow
                label="W"
                hideLabel
                value={Math.round(layer.w)}
                min={1}
                max={8192}
                step={1}
                unit="px"
                onChange={handleWidthChange}
                {...propKfProps("frame.width", layer.w)}
              />
              <TransformNumberRow
                label="H"
                hideLabel
                value={Math.round(layer.h)}
                min={1}
                max={8192}
                step={1}
                unit="px"
                onChange={handleHeightChange}
                {...propKfProps("frame.height", layer.h)}
              />
            </div>
          </div>
        </PanelSection>

        {/* Transform */}
        <PanelSection
          title="Transform"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={isTransformDefault}
              onClick={() =>
                onPatchNode(layer.id, {
                  rotation: 0,
                  scale_x: 1,
                  scale_y: 1,
                  skew_x: 0,
                  skew_y: 0,
                })
              }
            />
          }
        >
          <div className="flex items-stretch justify-between gap-1.5">
            <div className="flex min-w-0 flex-1 items-center justify-between gap-1">
              <div className="flex flex-col justify-between self-stretch py-1.5">
                <span className="text-[12px] font-normal leading-none text-[#a1a1aa]">Scale X</span>
                <span className="text-[12px] font-normal leading-none text-[#a1a1aa]">Scale Y</span>
              </div>
              <div className="flex flex-col items-center justify-center">
                <div
                  className={
                    lockScale
                      ? "ml-2.5 h-2.5 w-2.5 rounded-tl-[3px] border-t border-l border-[#52525b]"
                      : "ml-2.5 h-2.5 w-2.5 rounded-tl-[3px] border-t border-l border-[#26262e]"
                  }
                />
                <IconButton
                  size="sm"
                  active={lockScale}
                  title={lockScale ? "Unlock Scale X:Y" : "Lock Scale X:Y"}
                  onClick={() => setLockScale((v) => !v)}
                  className="h-5 w-5 rounded-[4px]"
                >
                  <HugeiconsIcon
                    icon={lockScale ? LinkIcon : LinkOffIcon}
                    size={11}
                    strokeWidth={1.8}
                  />
                </IconButton>
                <div
                  className={
                    lockScale
                      ? "ml-2.5 h-2.5 w-2.5 rounded-bl-[3px] border-b border-l border-[#52525b]"
                      : "ml-2.5 h-2.5 w-2.5 rounded-bl-[3px] border-b border-l border-[#26262e]"
                  }
                />
              </div>
            </div>
            <div className="flex shrink-0 flex-col gap-2">
              <TransformNumberRow
                label="Scale X"
                hideLabel
                value={Math.round(scaleX * 100)}
                min={-1000}
                max={1000}
                step={1}
                unit="%"
                onChange={handleScaleXChange}
                {...propKfProps("transform.scale.x", scaleX)}
              />
              <TransformNumberRow
                label="Scale Y"
                hideLabel
                value={Math.round(scaleY * 100)}
                min={-1000}
                max={1000}
                step={1}
                unit="%"
                onChange={handleScaleYChange}
                {...propKfProps("transform.scale.y", scaleY)}
              />
            </div>
          </div>
          <TransformNumberRow
            label="Rotation"
            value={Number(layer.rotation.toFixed(1))}
            step={0.5}
            decimals={1}
            unit="°"
            onChange={(v) => onPatchNode(layer.id, { rotation: v })}
            {...propKfProps("transform.rotation", layer.rotation)}
          />
          <TransformNumberRow
            label="Skew X"
            value={Number(skewX.toFixed(1))}
            min={-60}
            max={60}
            step={0.5}
            decimals={1}
            unit="°"
            onChange={(v) => onPatchNode(layer.id, { skew_x: v })}
            {...propKfProps("transform.skew.x", skewX)}
          />
          <TransformNumberRow
            label="Skew Y"
            value={Number(skewY.toFixed(1))}
            min={-60}
            max={60}
            step={0.5}
            decimals={1}
            unit="°"
            onChange={(v) => onPatchNode(layer.id, { skew_y: v })}
            {...propKfProps("transform.skew.y", skewY)}
          />
          <div className="space-y-1.5 pt-0.5">
            <span className="block text-[12px] font-normal text-[#a1a1aa]">Flip</span>
            <div className="grid w-full grid-cols-2 gap-1 rounded-[8px] border border-[#23232b] bg-[#141418] p-[3px]">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onPatchNode(layer.id, { scale_x: -scaleX })}
                className={
                  scaleX < 0
                    ? "h-[26px] w-full justify-center gap-1.5 rounded-[5px] border border-[#3a3a46] bg-[#25252e] px-2 text-[11px] font-medium text-[#fafafa]"
                    : "h-[26px] w-full justify-center gap-1.5 rounded-[5px] border border-transparent bg-transparent px-2 text-[11px] font-medium text-[#8a8a93] data-[hovered]:bg-transparent data-[hovered]:text-[#e4e4e7]"
                }
              >
                <HugeiconsIcon icon={FlipHorizontal01Icon} size={13} strokeWidth={1.8} />
                <span>Horizontal</span>
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onPatchNode(layer.id, { scale_y: -scaleY })}
                className={
                  scaleY < 0
                    ? "h-[26px] w-full justify-center gap-1.5 rounded-[5px] border border-[#3a3a46] bg-[#25252e] px-2 text-[11px] font-medium text-[#fafafa]"
                    : "h-[26px] w-full justify-center gap-1.5 rounded-[5px] border border-transparent bg-transparent px-2 text-[11px] font-medium text-[#8a8a93] data-[hovered]:bg-transparent data-[hovered]:text-[#e4e4e7]"
                }
              >
                <HugeiconsIcon icon={FlipVertical01Icon} size={13} strokeWidth={1.8} />
                <span>Vertical</span>
              </Button>
            </div>
          </div>
        </PanelSection>

        {/* Anchor (compact 9-point grid) */}
        <PanelSection
          title="Anchor"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={isAnchorDefault}
              onClick={() => onPatchNode(layer.id, { anchor_x: 0.5, anchor_y: 0.5 })}
            />
          }
        >
          <div className="flex items-center justify-between gap-2">
            <span className="font-mono text-[11px] text-[#71717a]">
              {Math.round(layer.anchor_x * 100)}%, {Math.round(layer.anchor_y * 100)}%
            </span>
            <div className="grid grid-cols-3 gap-[3px] rounded-[5px] border border-[#23232b] bg-[#141418] p-1">
              {ANCHOR_GRID.map(([ax, ay, label]) => {
                const isCur =
                  Math.abs(layer.anchor_x - ax) < 0.05 && Math.abs(layer.anchor_y - ay) < 0.05;
                return (
                  <PillToggle
                    key={label}
                    active={isCur}
                    title={label}
                    onClick={() => onPatchNode(layer.id, { anchor_x: ax, anchor_y: ay })}
                    className="h-[9px] w-[9px] min-w-0 rounded-[2px] border-0 p-0"
                  />
                );
              })}
            </div>
          </div>
          <TransformNumberRow
            label="Anchor X"
            value={Math.round(layer.anchor_x * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            onChange={(pct) => onPatchNode(layer.id, { anchor_x: pct / 100 })}
            {...propKfProps("transform.anchor.x", layer.anchor_x)}
          />
          <TransformNumberRow
            label="Anchor Y"
            value={Math.round(layer.anchor_y * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            onChange={(pct) => onPatchNode(layer.id, { anchor_y: pct / 100 })}
            {...propKfProps("transform.anchor.y", layer.anchor_y)}
          />
        </PanelSection>
      </div>
    );
  }

  // ==================== TAB 2: LAYOUT ====================
  if (activeTab === "layout") {
    const layoutMode = layer.layout?.mode ?? "none";

    return (
      <div className="space-y-3">
        <PanelGroup title="Auto Layout">
          <SegmentedControl
            value={layoutMode}
            options={[
              { value: "none", label: "Free" },
              { value: "flex", label: "Flex" },
              { value: "grid", label: "Grid" },
            ]}
            onChange={(v) => onPatchNode(layer.id, { layout_mode: v })}
          />
          {layer.layout && (
            <div className="space-y-2.5 pt-1">
              {layer.layout.mode === "flex" ? (
                <SegmentedControl
                  value={layer.layout.direction}
                  options={[
                    { value: "row", label: "Row" },
                    { value: "column", label: "Column" },
                  ]}
                  onChange={(v) => onPatchNode(layer.id, { layout_direction: v })}
                />
              ) : (
                <InspectorRow label="Columns">
                  <UnitNumberInput
                    value={layer.layout.grid_columns ?? 2}
                    unit="col"
                    min={1}
                    max={12}
                    step={1}
                    onChange={(v) => onPatchNode(layer.id, { layout_grid_columns: Math.round(v) })}
                  />
                </InspectorRow>
              )}
              <InspectorRow label="Gap">
                <UnitNumberInput
                  value={Math.round(layer.layout.gap)}
                  unit="px"
                  min={0}
                  max={500}
                  step={1}
                  onChange={(v) => onPatchNode(layer.id, { layout_gap: v })}
                />
              </InspectorRow>
              <InspectorRow label="Padding">
                <UnitNumberInput
                  value={Math.round(layer.layout.padding)}
                  unit="px"
                  min={0}
                  max={500}
                  step={1}
                  onChange={(v) => onPatchNode(layer.id, { layout_padding: v })}
                />
              </InspectorRow>
              <SelectRow
                label="Align"
                value={layer.layout.align}
                options={[
                  { value: "start", label: "Start" },
                  { value: "center", label: "Center" },
                  { value: "end", label: "End" },
                  { value: "stretch", label: "Stretch" },
                ]}
                onChange={(v) => onPatchNode(layer.id, { layout_align: v })}
              />
              <SelectRow
                label="Justify"
                value={layer.layout.justify}
                options={[
                  { value: "start", label: "Start" },
                  { value: "center", label: "Center" },
                  { value: "end", label: "End" },
                  { value: "space_between", label: "Space Between" },
                  { value: "space_around", label: "Space Around" },
                  { value: "space_evenly", label: "Space Evenly" },
                ]}
                onChange={(v) => onPatchNode(layer.id, { layout_justify: v })}
              />
            </div>
          )}
        </PanelGroup>

        <PanelGroup title="Overflow">
          <SwitchRow
            label="Clip Content"
            checked={Boolean(layer.clip_content)}
            onCheckedChange={(v) => onPatchNode(layer.id, { clip_content: v })}
          />
        </PanelGroup>
      </div>
    );
  }

  // ==================== TAB 3: TIMING ====================
  if (activeTab === "timing") {
    const currentSpeed =
      layer.media_speed ?? layer.video_speed ?? layer.composition_speed ?? 1;
    const currentLoop = Boolean(
      layer.media_loop ?? layer.video_loop ?? layer.composition_loop ?? false
    );
    const currentInPoint = layer.in_point ?? layer.composition_in_point ?? 0;
    const freezeEnabled = layer.freeze_frame !== null && layer.freeze_frame !== undefined;
    const focalX = layer.focal_x ?? 0.5;
    const focalY = layer.focal_y ?? 0.5;
    const isFocalDefault = Math.abs(focalX - 0.5) < 0.01 && Math.abs(focalY - 0.5) < 0.01;

    return (
      <div className="space-y-3">
        {(mode === "reel" || hasPlayback) && (
          <PanelGroup title="Timing">
            {mode === "reel" && (
              <>
                <InspectorRow label="Start">
                  <UnitNumberInput
                    value={layer.start || 0}
                    unit="s"
                    min={0}
                    max={3600}
                    step={0.1}
                    precision={2}
                    onChange={(v) => onSetTiming(layer.id, v, layer.duration ?? null)}
                  />
                </InspectorRow>
                <InspectorRow label="Duration">
                  <UnitNumberInput
                    value={layer.duration ?? state?.scene.duration ?? 6}
                    unit="s"
                    min={0.1}
                    max={3600}
                    step={0.1}
                    precision={2}
                    onChange={(v) => onSetTiming(layer.id, layer.start || 0, v)}
                  />
                </InspectorRow>
              </>
            )}
            {hasPlayback && (
              <InspectorRow label="In-Point">
                <UnitNumberInput
                  value={currentInPoint}
                  unit="s"
                  min={0}
                  max={3600}
                  step={0.1}
                  precision={2}
                  onChange={(v) => onPatchNode(layer.id, { in_point: v })}
                />
              </InspectorRow>
            )}
          </PanelGroup>
        )}

        {hasPlayback && (
          <PanelGroup title="Playback">
            <SliderWithBadge
              label="Speed"
              value={currentSpeed}
              min={0.25}
              max={4}
              step={0.05}
              unit="x"
              precision={2}
              onChange={(v) => onPatchNode(layer.id, { media_speed: v })}
            />
            <div className="grid grid-cols-4 gap-1">
              {SPEED_PRESETS.map((spd) => (
                <PillToggle
                  key={spd}
                  active={Math.abs(currentSpeed - spd) < 0.02}
                  onClick={() => onPatchNode(layer.id, { media_speed: spd })}
                  className="h-6 justify-center text-[10.5px]"
                >
                  {spd}x
                </PillToggle>
              ))}
            </div>
            {isVideo && (
              <SwitchRow
                label="Reverse"
                checked={Boolean(layer.video_reversed)}
                onCheckedChange={(v) => onPatchNode(layer.id, { video_reversed: v })}
              />
            )}
            <SwitchRow
              label="Loop"
              checked={currentLoop}
              onCheckedChange={(v) => onPatchNode(layer.id, { media_loop: v })}
            />
            {isVideo && (
              <>
                <SwitchRow
                  label="Freeze Frame"
                  checked={freezeEnabled}
                  onCheckedChange={(checked) =>
                    onPatchNode(layer.id, {
                      freeze_frame: checked ? Math.max(0, Number(localT.toFixed(2))) : null,
                    })
                  }
                />
                {freezeEnabled && (
                  <InspectorRow label="Time">
                    <UnitNumberInput
                      value={layer.freeze_frame ?? 0}
                      unit="s"
                      min={0}
                      max={3600}
                      step={0.05}
                      precision={2}
                      onChange={(v) => onPatchNode(layer.id, { freeze_frame: v })}
                    />
                  </InspectorRow>
                )}
              </>
            )}
          </PanelGroup>
        )}

        {hasMediaFit && (
          <PanelGroup
            title="Framing"
            headerRight={
              isImage ? (
                <SectionResetButton
                  disabled={isFocalDefault && (layer.media_fit ?? "cover") === "cover"}
                  onClick={() =>
                    onPatchNode(layer.id, { media_fit: "cover", focal_x: 0.5, focal_y: 0.5 })
                  }
                />
              ) : undefined
            }
          >
            <SegmentedControl
              value={layer.media_fit ?? "cover"}
              options={[
                { value: "cover", label: "Cover" },
                { value: "contain", label: "Contain" },
                { value: "fill", label: "Fill" },
                { value: "none", label: "None" },
              ]}
              onChange={(v) => onPatchNode(layer.id, { media_fit: v })}
            />
            {isImage && (
              <>
                <InspectorRow label="Focal X">
                  <UnitNumberInput
                    value={Math.round(focalX * 100)}
                    unit="%"
                    min={0}
                    max={100}
                    step={1}
                    onChange={(pct) => onPatchNode(layer.id, { focal_x: pct / 100 })}
                  />
                </InspectorRow>
                <InspectorRow label="Focal Y">
                  <UnitNumberInput
                    value={Math.round(focalY * 100)}
                    unit="%"
                    min={0}
                    max={100}
                    step={1}
                    onChange={(pct) => onPatchNode(layer.id, { focal_y: pct / 100 })}
                  />
                </InspectorRow>
              </>
            )}
          </PanelGroup>
        )}
      </div>
    );
  }

  // ==================== TAB 4: WARP ====================
  if (activeTab === "warp") {
    const hasWarp = Boolean(layer.has_warp);
    const warpIntensity = layer.warp_intensity ?? 1.0;

    const patchWarp = (next: {
      preset?: string;
      bend?: number;
      h?: number;
      v?: number;
      intensity?: number;
    }) => {
      const p = next.preset ?? warpPreset;
      const b = next.bend ?? warpBend;
      const h = next.h ?? warpH;
      const v = next.v ?? warpV;
      const intensity = next.intensity ?? warpIntensity;
      if (p === "none") {
        onPatchNode(layer.id, { warp_preset: "none" });
      } else {
        onPatchNode(layer.id, {
          warp_preset: p,
          warp_bend: b,
          warp_h_distort: h,
          warp_v_distort: v,
          warp_intensity: intensity,
        });
      }
    };

    return (
      <div className="space-y-3">
        <PanelSection
          title="Mesh Warp"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={!hasWarp}
              onClick={() => {
                setWarpPreset("none");
                onPatchNode(layer.id, { warp_preset: "none" });
              }}
            />
          }
        >
          <div className="grid grid-cols-3 gap-1">
            {WARP_PRESETS.map((wp) => {
              const isCur =
                wp.id === "none" ? !hasWarp : warpPreset === wp.id && hasWarp;
              return (
                <PillToggle
                  key={wp.id}
                  active={isCur}
                  onClick={() => {
                    setWarpPreset(wp.id);
                    patchWarp({ preset: wp.id });
                  }}
                  className="h-6 justify-center text-[10px]"
                >
                  {wp.label}
                </PillToggle>
              );
            })}
          </div>

          {hasWarp && (
            <div className="space-y-2 pt-1">
              <SliderWithBadge
                label="Bend"
                value={Math.round(warpBend * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => {
                  const b = pct / 100;
                  setWarpBend(b);
                  if (warpPreset !== "none") {
                    patchWarp({ bend: b });
                  }
                }}
              />
              <SliderWithBadge
                label="Horizontal"
                value={Math.round(warpH * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => {
                  const h = pct / 100;
                  setWarpH(h);
                  if (warpPreset !== "none") {
                    patchWarp({ h });
                  }
                }}
              />
              <SliderWithBadge
                label="Vertical"
                value={Math.round(warpV * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => {
                  const v = pct / 100;
                  setWarpV(v);
                  if (warpPreset !== "none") {
                    patchWarp({ v });
                  }
                }}
              />
              <TransformNumberRow
                label="Intensity"
                value={Math.round(warpIntensity * 100)}
                min={0}
                max={150}
                step={5}
                unit="%"
                onChange={(pct) =>
                  onPatchNode(layer.id, { warp_intensity: pct / 100 })
                }
                {...propKfProps("style.warp.intensity", warpIntensity)}
              />
            </div>
          )}
        </PanelSection>
      </div>
    );
  }

  return null;
}
