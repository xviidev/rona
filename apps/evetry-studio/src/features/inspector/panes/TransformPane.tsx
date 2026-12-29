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
  UndoIcon,
} from "@hugeicons/core-free-icons";
import { Button, IconButton, PillToggle } from "@/components/ui/button";
import { DragNumberInput } from "@/components/ui/input";
import {
  InspectorRow,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import { PanelGroup, PanelSection } from "@/components/ui/panel";
import { PreviewGridCard } from "@/components/ui/preview-card";
import { SelectRow } from "@/components/ui/select";
import { SwitchRow } from "@/components/ui/switch";
import { Tooltip } from "@/components/ui/tooltip";
import { SCRIPT_MASK, type LayerSummary, type ScriptControlMask, type StudioState } from "@/lib/rona-types";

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

type WarpPresetId = (typeof WARP_PRESETS)[number]["id"];

function evalWarpPreviewPoint(preset: WarpPresetId, u: number, v: number): [number, number] {
  const s = u - 0.5;
  const t = v - 0.5;
  let x = u;
  let y = v;
  switch (preset) {
    case "arc": {
      const ang = s * 1.15;
      const r = 0.85 - t * 0.42;
      x = 0.5 + Math.sin(ang) * r * 0.85;
      y = 0.88 - Math.cos(ang) * r * 0.82;
      break;
    }
    case "arch":
      y = v - Math.cos(s * Math.PI) * 0.24 + 0.1;
      break;
    case "bulge": {
      const env = Math.cos(s * Math.PI);
      y = 0.5 + t * (0.72 + 0.48 * env);
      break;
    }
    case "flag":
      y = v + Math.sin(u * Math.PI * 2) * 0.16;
      break;
    case "wave":
      x = u + Math.sin(v * Math.PI) * 0.08;
      y = v + Math.sin(u * Math.PI * 2) * 0.14;
      break;
    case "rise":
      y = v - s * 0.32 + Math.sin(u * Math.PI) * 0.06;
      break;
    case "fish": {
      const env = Math.sin(u * Math.PI * 1.5);
      y = 0.5 + t * (0.85 + 0.42 * env);
      break;
    }
    case "inflate": {
      const envX = Math.cos(s * Math.PI);
      const envY = Math.cos(t * Math.PI);
      x = 0.5 + s * (0.82 + 0.3 * envY);
      y = 0.5 + t * (0.74 + 0.42 * envX);
      break;
    }
    default:
      break;
  }
  return [14 + x * 52, 10 + y * 30];
}

function WarpWireframePreview({ preset }: { preset: WarpPresetId }) {
  const cols = 4;
  const rows = 3;
  const hLines: string[] = [];
  const vLines: string[] = [];

  for (let r = 0; r <= rows; r++) {
    const v = r / rows;
    const pts: string[] = [];
    for (let i = 0; i <= 12; i++) {
      const [px, py] = evalWarpPreviewPoint(preset, i / 12, v);
      pts.push(`${i === 0 ? "M" : "L"}${px.toFixed(1)} ${py.toFixed(1)}`);
    }
    hLines.push(pts.join(" "));
  }

  for (let c = 0; c <= cols; c++) {
    const u = c / cols;
    const pts: string[] = [];
    for (let j = 0; j <= 10; j++) {
      const [px, py] = evalWarpPreviewPoint(preset, u, j / 10);
      pts.push(`${j === 0 ? "M" : "L"}${px.toFixed(1)} ${py.toFixed(1)}`);
    }
    vLines.push(pts.join(" "));
  }

  const topPts: string[] = [];
  const botPts: string[] = [];
  for (let i = 0; i <= 12; i++) {
    const [tx, ty] = evalWarpPreviewPoint(preset, i / 12, 0);
    topPts.push(`${i === 0 ? "M" : "L"}${tx.toFixed(1)} ${ty.toFixed(1)}`);
  }
  for (let i = 12; i >= 0; i--) {
    const [bx, by] = evalWarpPreviewPoint(preset, i / 12, 1);
    botPts.push(`L${bx.toFixed(1)} ${by.toFixed(1)}`);
  }
  const fillPath = `${topPts.join(" ")} ${botPts.join(" ")} Z`;

  return (
    <div className="pointer-events-none flex h-full w-full items-center justify-center bg-[#0c0c10]">
      <svg viewBox="0 0 80 50" className="pointer-events-none h-full w-full" fill="none" aria-hidden="true">
        <path d={fillPath} fill="#fafafa" fillOpacity={preset === "none" ? "0.03" : "0.08"} />
        {hLines.map((d, idx) => (
          <path
            key={`h-${idx}`}
            d={d}
            stroke={idx === 0 || idx === rows ? "#e4e4e7" : "#52525b"}
            strokeWidth={idx === 0 || idx === rows ? 1.35 : 0.85}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        ))}
        {vLines.map((d, idx) => (
          <path
            key={`v-${idx}`}
            d={d}
            stroke={idx === 0 || idx === cols ? "#e4e4e7" : "#52525b"}
            strokeWidth={idx === 0 || idx === cols ? 1.35 : 0.85}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        ))}
      </svg>
    </div>
  );
}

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
  scriptState = null,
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
  scriptState?: "locked" | "relative" | null;
}) {
  const scriptTooltip =
    scriptState === "locked"
      ? "Overwritten by live script"
      : scriptState === "relative"
        ? "Animated by live script (relative)"
        : null;
  return (
    <div
      className={
        hideLabel
          ? "flex min-h-[28px] items-center justify-end gap-1"
          : "flex min-h-[28px] w-full items-center justify-between gap-2"
      }
    >
      {!hideLabel && (
        <span
          className={
            scriptState
              ? "flex min-w-0 flex-1 items-center gap-1.5 truncate text-[12px] font-normal text-[#f59e0b]"
              : "min-w-0 flex-1 truncate text-[12px] font-normal text-[#a1a1aa]"
          }
          title={scriptTooltip ?? undefined}
        >
          {scriptState && (
            <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#f59e0b]" />
          )}
          <span className="truncate">{label}</span>
        </span>
      )}
      <div className="flex shrink-0 items-center gap-1">
        <div
          className={
            scriptState === "locked"
              ? "flex h-[26px] w-[96px] items-center overflow-hidden rounded-[6px] border border-[#f59e0b]/45 bg-[#141418] transition-colors focus-within:border-[#f59e0b] hover:border-[#f59e0b]/70"
              : scriptState === "relative"
                ? "flex h-[26px] w-[96px] items-center overflow-hidden rounded-[6px] border border-[#f59e0b]/30 bg-[#141418] transition-colors focus-within:border-[#f59e0b]/70 hover:border-[#f59e0b]/50"
                : "flex h-[26px] w-[96px] items-center overflow-hidden rounded-[6px] border border-[#26262e] bg-[#141418] transition-colors focus-within:border-[#3f3f4a] hover:border-[#32323b]"
          }
          title={scriptTooltip ?? undefined}
        >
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
          {mode === "reel" && (
            <>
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
            </>
          )}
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
        {(() => {
          const sm: ScriptControlMask | undefined = state?.script_controlled_nodes?.[layer.id];
          const bitState = (bit: number): "locked" | "relative" | null => {
            if (!sm) return null;
            if ((sm.overwrite & bit) !== 0) return "locked";
            if ((sm.relative & bit) !== 0) return "relative";
            return null;
          };
          const wState = bitState(SCRIPT_MASK.WIDTH);
          const hState = bitState(SCRIPT_MASK.HEIGHT);
          return (
        <PanelSection title="Position & Size" defaultOpen>
          <TransformNumberRow
            label="X"
            value={Math.round(layer.x)}
            step={1}
            unit="px"
            onChange={(v) => onPatchNode(layer.id, { x: v })}
            scriptState={bitState(SCRIPT_MASK.POS_X)}
            {...propKfProps("frame.x", layer.x)}
          />
          <TransformNumberRow
            label="Y"
            value={Math.round(layer.y)}
            step={1}
            unit="px"
            onChange={(v) => onPatchNode(layer.id, { y: v })}
            scriptState={bitState(SCRIPT_MASK.POS_Y)}
            {...propKfProps("frame.y", layer.y)}
          />
          <div className="flex items-stretch justify-between gap-1.5">
            <div className="flex min-w-0 flex-1 items-center justify-between gap-1">
              <div className="flex flex-col justify-between self-stretch py-1.5">
                <span className={wState ? "flex items-center gap-1.5 text-[12px] font-normal leading-none text-[#f59e0b]" : "text-[12px] font-normal leading-none text-[#a1a1aa]"}>
                  {wState && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#f59e0b]" />}W
                </span>
                <span className={hState ? "flex items-center gap-1.5 text-[12px] font-normal leading-none text-[#f59e0b]" : "text-[12px] font-normal leading-none text-[#a1a1aa]"}>
                  {hState && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#f59e0b]" />}H
                </span>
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
                scriptState={wState}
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
                scriptState={hState}
                {...propKfProps("frame.height", layer.h)}
              />
            </div>
          </div>
        </PanelSection>
          );
        })()}

        {/* Transform */}
        {(() => {
          const sm: ScriptControlMask | undefined = state?.script_controlled_nodes?.[layer.id];
          const bitState = (bit: number): "locked" | "relative" | null => {
            if (!sm) return null;
            if ((sm.overwrite & bit) !== 0) return "locked";
            if ((sm.relative & bit) !== 0) return "relative";
            return null;
          };
          const sxState = bitState(SCRIPT_MASK.SCALE_X);
          const syState = bitState(SCRIPT_MASK.SCALE_Y);
          const rotState = bitState(SCRIPT_MASK.ROTATION);
          const skewState = bitState(SCRIPT_MASK.SKEW);
          return (
        <PanelSection
          title="Transform"
          defaultOpen
          headerRight={
            <Tooltip label="Reset transform">
              <IconButton
                size="sm"
                className="h-5 w-5"
                aria-label="Reset transform"
                isDisabled={isTransformDefault}
                onPress={() =>
                  onPatchNode(layer.id, {
                    rotation: 0,
                    scale_x: 1,
                    scale_y: 1,
                    skew_x: 0,
                    skew_y: 0,
                  })
                }
              >
                <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          }
        >
          <div className="flex items-stretch justify-between gap-1.5">
            <div className="flex min-w-0 flex-1 items-center justify-between gap-1">
              <div className="flex flex-col justify-between self-stretch py-1.5">
                <span className={sxState ? "flex items-center gap-1.5 text-[12px] font-normal leading-none text-[#f59e0b]" : "text-[12px] font-normal leading-none text-[#a1a1aa]"}>
                  {sxState && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#f59e0b]" />}Scale X
                </span>
                <span className={syState ? "flex items-center gap-1.5 text-[12px] font-normal leading-none text-[#f59e0b]" : "text-[12px] font-normal leading-none text-[#a1a1aa]"}>
                  {syState && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#f59e0b]" />}Scale Y
                </span>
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
                scriptState={sxState}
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
                scriptState={syState}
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
            scriptState={rotState}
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
            scriptState={skewState}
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
            scriptState={skewState}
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
          );
        })()}

        {/* Anchor (compact 9-point grid) */}
        <PanelSection
          title="Anchor"
          defaultOpen
          headerRight={
            <Tooltip label="Reset anchor">
              <IconButton
                size="sm"
                className="h-5 w-5"
                aria-label="Reset anchor"
                isDisabled={isAnchorDefault}
                onPress={() => onPatchNode(layer.id, { anchor_x: 0.5, anchor_y: 0.5 })}
              >
                <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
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

        {hasMediaFit && (() => {
          const focalX = layer.focal_x ?? 0.5;
          const focalY = layer.focal_y ?? 0.5;
          const isFocalDefault = Math.abs(focalX - 0.5) < 0.01 && Math.abs(focalY - 0.5) < 0.01;
          return (
            <PanelSection
              title="Framing"
              defaultOpen
              headerRight={
                isImage ? (
                  <Tooltip label="Reset framing">
                    <IconButton
                      size="sm"
                      className="h-5 w-5"
                      aria-label="Reset framing"
                      isDisabled={isFocalDefault && (layer.media_fit ?? "cover") === "cover"}
                      onPress={() =>
                        onPatchNode(layer.id, { media_fit: "cover", focal_x: 0.5, focal_y: 0.5 })
                      }
                    >
                      <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
                    </IconButton>
                  </Tooltip>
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
            </PanelSection>
          );
        })()}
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
      </div>
    );
  }

  // ==================== TAB 4: WARP ====================
  if (activeTab === "warp") {
    const hasWarp = Boolean(layer.has_warp);
    const warpPreset = hasWarp ? (layer.warp_preset ?? "arc") : "none";
    const warpBend = layer.warp_bend ?? 0.5;
    const warpH = layer.warp_h_distort ?? 0.0;
    const warpV = layer.warp_v_distort ?? 0.0;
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
            <Tooltip label="Reset warp">
              <IconButton
                size="sm"
                className="h-5 w-5"
                aria-label="Reset warp"
                isDisabled={!hasWarp}
                onPress={() => onPatchNode(layer.id, { warp_preset: "none" })}
              >
                <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          }
        >
          <div className="grid grid-cols-3 gap-1.5">
            {WARP_PRESETS.map((wp) => {
              const isCur = wp.id === "none" ? !hasWarp : hasWarp && warpPreset === wp.id;
              return (
                <PreviewGridCard
                  key={wp.id}
                  label={wp.label}
                  selected={isCur}
                  onPress={() => patchWarp({ preset: wp.id })}
                  preview={<WarpWireframePreview preset={wp.id} />}
                />
              );
            })}
          </div>

          {hasWarp && (
            <div className="space-y-2 pt-1.5">
              <SliderWithBadge
                label="Bend"
                value={Math.round(warpBend * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => patchWarp({ bend: pct / 100 })}
              />
              <SliderWithBadge
                label="Horizontal"
                value={Math.round(warpH * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => patchWarp({ h: pct / 100 })}
              />
              <SliderWithBadge
                label="Vertical"
                value={Math.round(warpV * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => patchWarp({ v: pct / 100 })}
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
