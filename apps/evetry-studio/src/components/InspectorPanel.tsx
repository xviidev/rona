import { useEffect, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  CodeIcon,
  Delete02Icon,
  EaseInOutIcon,
  KeyframeAddIcon,
  KeyframeRemoveIcon,
  LockIcon,
  SparklesIcon,
  SquareUnlock01Icon,
  ViewIcon,
  ViewOffIcon,
  VolumeHighIcon,
  VolumeMute02Icon,
} from "@hugeicons/core-free-icons";
import { CubicBezierEditor } from "@/components/CubicBezierEditor";
import { CurvePanel } from "@/features/inspector/CurvePanel";
import { EffectParamsEditor } from "@/features/inspector/EffectParamsEditor";
import { TransitionPanel } from "@/features/inspector/TransitionPanel";
import { GpuPackagePreview } from "@/components/ui/gpu-package-preview";
import { PreviewGridCard } from "@/components/ui/preview-card";
import { CodeScriptEditor } from "@/components/CodeScriptEditor";
import { InspectorRail } from "@/features/inspector/InspectorRail";
import { TextInspectorPane } from "@/features/inspector/TextInspectorPane";
import {
  firstEnabledTab,
  getAutoFocusTarget,
  getPanelDef,
  getTabAvailability,
  type InspectorContext,
  type InspectorRailPanelId,
} from "@/features/inspector/inspector-schema";
import {
  ColorPill,
  InspectorRow,
  SectionResetButton,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import { EASING_PRESETS } from "@/components/TimelineDock";
import { Button, PillToggle, SubtleButton } from "@/components/ui/button";
import { RonaCheckbox } from "@/components/ui/checkbox";
import { ColorPickerRow } from "@/components/ui/color-picker";
import {
  CompactNumberRow,
  DragNumberInput,
  Input,
  LabeledRow,
  SegmentedGroup,
} from "@/components/ui/input";
import {
  Panel,
  PanelContent,
  PanelEmptyState,
  PanelSection,
  PanelTab,
  PanelTabs,
} from "@/components/ui/panel";
import { RonaSelect, SelectRow } from "@/components/ui/select";
import { RonaSlider, StackedSliderRow } from "@/components/ui/slider";
import { RonaSwitch, SwitchRow } from "@/components/ui/switch";
import { findLayerWithAbsStart, type LayerSummary, type StudioState } from "@/lib/rona-types";

export type StudioMode = "reel" | "forma";

interface InspectorPanelProps {
  mode: StudioMode;
  state: StudioState | null;
  curveMode?: boolean;
  transitionBoundary?: { clipAId: string; clipBId: string; cutTime: number } | null;
  onApplyBoundaryTransition?: (transitionId: string) => void;
  onCloseTransitionBoundary?: () => void;
  onUpdateNode: (nodeId: string, patch: Record<string, unknown>) => void | Promise<void>;
  onUpdateScene?: (patch: Record<string, unknown>) => void | Promise<void>;
  onAddNode?: (kind: string, name?: string | null) => void;
  onSetTiming: (nodeId: string, start: number, duration: number | null) => void;
  onSeek?: (time: number) => void;
  onToggleKeyframe?: (nodeId: string) => void;
  onTogglePropKeyframe?: (nodeId: string, prop: string, value?: number) => void;
  onSetKeyframeEasing?: (nodeId: string, time: number, easing: string) => void;
  onAttachLayerEffect?: (parentId: string, effectId: string, name?: string | null) => void;
  onRemoveNodeById?: (nodeId: string) => void;
  onApplyAnimationPreset?: (nodeId: string, presetId: string | null, phase?: "in" | "loop" | "out" | "all") => void;
  onExitCurveMode?: () => void;
}

const ANCHOR_PRESETS = [
  [0, 0], [0.5, 0], [1, 0],
  [0, 0.5], [0.5, 0.5], [1, 0.5],
  [0, 1], [0.5, 1], [1, 1],
];

const ANIM_PRESETS = [
  { id: "none", label: "None" },
  { id: "pop_in", label: "Pop In" },
  { id: "fade_in", label: "Fade In" },
  { id: "fade_out", label: "Fade Out" },
  { id: "slide_up", label: "Slide Up" },
  { id: "slide_down", label: "Slide Down" },
  { id: "slide_left", label: "Slide Left" },
  { id: "slide_right", label: "Slide Right" },
];

const BLEND_MODES: { value: string; label: string }[] = [
  { value: "normal", label: "Normal" },
  { value: "multiply", label: "Multiply" },
  { value: "screen", label: "Screen" },
  { value: "overlay", label: "Overlay" },
  { value: "darken", label: "Darken" },
  { value: "lighten", label: "Lighten" },
  { value: "color_dodge", label: "Color Dodge" },
  { value: "color_burn", label: "Color Burn" },
  { value: "hard_light", label: "Hard Light" },
  { value: "soft_light", label: "Soft Light" },
  { value: "difference", label: "Difference" },
  { value: "exclusion", label: "Exclusion" },
  { value: "hue", label: "Hue" },
  { value: "saturation", label: "Saturation" },
  { value: "color", label: "Color" },
  { value: "luminosity", label: "Luminosity" },
  { value: "plus_lighter", label: "Plus Lighter" },
];

const WARP_PRESETS = [
  { id: "none", label: "Normal" },
  { id: "arc", label: "Busur" },
  { id: "arch", label: "Lengkungan" },
  { id: "bulge", label: "Cembung" },
  { id: "flag", label: "Bendera" },
  { id: "wave", label: "Gelombang" },
  { id: "rise", label: "Menanjak" },
  { id: "fish", label: "Ikan" },
  { id: "inflate", label: "Kembung" },
];

const PATH_PRESETS = [
  { id: "none", label: "Normal" },
  { id: "circle", label: "Lingkaran" },
  { id: "arc_up", label: "Busur Atas" },
  { id: "arc_down", label: "Busur Bawah" },
  { id: "wave", label: "Gelombang" },
  { id: "spiral", label: "Spiral" },
];

const DOM_SCRIPT_SNIPPETS = [
  {
    label: "Rotasi t",
    code: "// Animasi rotasi berdasarkan waktu t\nnode.transform.rotation = t * 45;",
  },
  {
    label: "querySelector",
    code: '// Akses node lain di DOM tree scene\nconst target = scene.querySelector("#judul");\nif (target) {\n  target.style.opacity = clamp(t / 1.0, 0, 1);\n}',
  },
  {
    label: "Children",
    code: "// Iterasi anak node seperti DOM\nfor (const child of node.children) {\n  child.style.opacity = 0.85;\n}",
  },
];

function KeyframeNumberRow({
  label,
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
    <div className="flex h-[28px] w-full items-center justify-between gap-2">
      <span className="min-w-0 flex-1 truncate text-[11.5px] text-[#7e7e88]">{label}</span>
      <div className="flex shrink-0 items-center gap-1.5">
        <div className="flex h-[24px] w-[88px] items-center overflow-hidden rounded-[4px] border border-[#23232a] bg-[#141418] transition-colors focus-within:border-white/40 hover:border-[#32323b]">
          <div className="min-w-0 flex-1">
            <DragNumberInput
              value={value}
              min={min}
              max={max}
              step={step}
              speed={speed ?? step}
              decimals={decimals}
              onChange={onChange}
              className="h-[22px] w-full rounded-none border-0 bg-transparent px-1.5 text-center text-[11.5px]"
            />
          </div>
          {unit && (
            <span className="flex h-full w-[24px] shrink-0 items-center justify-center border-l border-[#23232a] text-[10px] text-[#71717a]">
              {unit}
            </span>
          )}
        </div>
        {showKeyframe && (
          <div className="flex items-center gap-0.5">
            <button
              type="button"
              disabled={!hasPrevKf}
              onClick={onPrevKf}
              title="Keyframe sebelumnya"
              className="inline-flex h-5 w-3.5 cursor-pointer items-center justify-center rounded text-[#71717a] transition-colors hover:text-[#f4f4f5] disabled:cursor-default disabled:opacity-25"
            >
              <svg viewBox="0 0 8 10" className="h-2.5 w-2" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
                <path d="M5.5 2L2.5 5L5.5 8" />
              </svg>
            </button>
            <button
              type="button"
              onClick={onToggleKf}
              title={hasKfAtPlayhead ? "Hapus keyframe di playhead" : "Tambah keyframe di playhead"}
              className="inline-flex h-5 w-4 cursor-pointer items-center justify-center rounded transition-colors hover:bg-[#1e1e24]"
            >
              <svg viewBox="0 0 12 12" className="h-3 w-3" aria-hidden="true">
                <path
                  d="M6 1.5L10.5 6L6 10.5L1.5 6Z"
                  className={
                    hasKfAtPlayhead
                      ? "fill-[#f4f4f5] stroke-[#f4f4f5]"
                      : "fill-transparent stroke-[#71717a] hover:stroke-[#e4e4e7]"
                  }
                  strokeWidth="1.2"
                />
              </svg>
            </button>
            <button
              type="button"
              disabled={!hasNextKf}
              onClick={onNextKf}
              title="Keyframe berikutnya"
              className="inline-flex h-5 w-3.5 cursor-pointer items-center justify-center rounded text-[#71717a] transition-colors hover:text-[#f4f4f5] disabled:cursor-default disabled:opacity-25"
            >
              <svg viewBox="0 0 8 10" className="h-2.5 w-2" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
                <path d="M2.5 2L5.5 5L2.5 8" />
              </svg>
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

export function InspectorPanel({
  mode,
  state,
  curveMode = false,
  transitionBoundary = null,
  onApplyBoundaryTransition,
  onCloseTransitionBoundary,
  onUpdateNode,
  onUpdateScene,
  onAddNode,
  onSetTiming,
  onSeek,
  onToggleKeyframe,
  onTogglePropKeyframe,
  onSetKeyframeEasing,
  onAttachLayerEffect,
  onRemoveNodeById,
  onApplyAnimationPreset,
  onExitCurveMode,
}: InspectorPanelProps) {
  const selectedIds = state?.selected ?? [];
  const selectedInfo =
    selectedIds.length === 1 && state
      ? findLayerWithAbsStart(state.layers, selectedIds[0])
      : undefined;
  const rawLayer: LayerSummary | undefined = selectedInfo?.layer;

  const [draft, setDraft] = useState<Record<string, unknown>>({});
  const draftSeqRef = useRef(0);
  const [activePanel, setActivePanel] = useState<InspectorRailPanelId>("transform");
  const [activeTab, setActiveTab] = useState<string>("geometry");
  const [drawerOpen, setDrawerOpen] = useState<boolean>(true);
  const lastLayerIdRef = useRef<string | undefined>(undefined);
  const [pathRadius, setPathRadius] = useState(180);
  const [pathAmp, setPathAmp] = useState(44);
  const [warpPreset, setWarpPreset] = useState<string>("none");
  const [warpBend, setWarpBend] = useState(0.5);
  const [warpH, setWarpH] = useState(0.0);
  const [warpV, setWarpV] = useState(0.0);
  const [activePathPreset, setActivePathPreset] = useState<string>("none");
  const [transitionCurveOpen, setTransitionCurveOpen] = useState<boolean>(false);
  const [animPhase, setAnimPhase] = useState<"in" | "loop" | "out">("in");
  const [newInputKey, setNewInputKey] = useState("");
  const [newInputLabel, setNewInputLabel] = useState("");
  const [newInputKind, setNewInputKind] = useState("text");
  const [hoveredAnimId, setHoveredAnimId] = useState<string | null>(null);

  useEffect(() => {
    setDraft({});
  }, [rawLayer?.id]);

  const layer: LayerSummary | undefined = rawLayer
    ? {
        ...rawLayer,
        ...(draft as Partial<LayerSummary>),
        effect_params:
          draft.effect_params && typeof draft.effect_params === "object"
            ? { ...(rawLayer.effect_params ?? {}), ...(draft.effect_params as Record<string, unknown>) }
            : rawLayer.effect_params,
      }
    : undefined;

  const inspectorCtx: InspectorContext = useMemo(
    () => ({
      mode,
      curveMode: Boolean(curveMode || transitionCurveOpen),
      hasTransitionBoundary: Boolean(transitionBoundary),
    }),
    [mode, curveMode, transitionCurveOpen, transitionBoundary]
  );

  const activePanelDef = useMemo(() => getPanelDef(activePanel), [activePanel]);

  useEffect(() => {
    const nodeChanged = lastLayerIdRef.current !== layer?.id;
    lastLayerIdRef.current = layer?.id;
    const target = getAutoFocusTarget(layer, activePanel, activeTab, inspectorCtx, nodeChanged);
    if (target.panel !== activePanel) {
      setActivePanel(target.panel);
    }
    if (target.tab !== activeTab) {
      setActiveTab(target.tab);
    }
    if (curveMode || transitionBoundary) {
      setDrawerOpen(true);
    }
  }, [layer?.id, layer?.kind, layer?.effect_id, layer?.text != null, mode, curveMode, transitionCurveOpen, Boolean(transitionBoundary)]);

  const patchNode = (nodeId: string, patch: Record<string, unknown>) => {
    const seq = ++draftSeqRef.current;
    setDraft((prev) => {
      const next: Record<string, unknown> = { ...prev, ...patch };
      if (
        prev.effect_params &&
        patch.effect_params &&
        typeof prev.effect_params === "object" &&
        typeof patch.effect_params === "object"
      ) {
        next.effect_params = {
          ...(prev.effect_params as Record<string, unknown>),
          ...(patch.effect_params as Record<string, unknown>),
        };
      }
      return next;
    });
    void Promise.resolve(onUpdateNode(nodeId, patch)).finally(() => {
      if (seq === draftSeqRef.current) {
        setDraft({});
      }
    });
  };

  const effectDesc = layer?.effect_id
    ? state?.catalog.find((c) => c.id === layer.effect_id)
    : undefined;

  const curTime = state?.clock.time ?? 0;
  const absStart = selectedInfo?.absStart ?? 0;
  const localT = Math.max(0, curTime - absStart);
  const kfs = layer?.keyframes ?? [];
  const hasKfHere = kfs.some((kf) => Math.abs(kf.time - localT) <= 0.05);
  const activeKf =
    kfs.find((kf) => Math.abs(kf.time - localT) <= 0.05) ??
    [...kfs].reverse().find((kf) => kf.time <= localT + 0.05) ??
    kfs[0] ??
    null;

  const scaleX = layer?.scale_x ?? 1;
  const scaleY = layer?.scale_y ?? 1;

  // Reusable Warp Mesh section (used in Bentuk for Text & Efek for Shape/Image)
  const renderWarpSection = (targetLayer: LayerSummary) => (
    <PanelSection
      title="Distorsi / Warp"
      defaultOpen={Boolean(targetLayer.has_warp)}
      headerRight={
        targetLayer.has_warp ? (
          <button
            type="button"
            onClick={() => {
              setWarpPreset("none");
              patchNode(targetLayer.id, { warp_preset: "none" });
            }}
            className="cursor-pointer text-[10px] text-[#8a8a93] hover:text-[#fafafa]"
          >
            Reset
          </button>
        ) : undefined
      }
    >
      <div className="grid grid-cols-3 gap-1">
        {WARP_PRESETS.map((wp) => {
          const isCur = wp.id === "none" ? !targetLayer.has_warp : warpPreset === wp.id && Boolean(targetLayer.has_warp);
          return (
            <PillToggle
              key={wp.id}
              active={isCur}
              onClick={() => {
                setWarpPreset(wp.id);
                patchNode(targetLayer.id, {
                  warp_preset: wp.id,
                  warp_bend: warpBend,
                  warp_h_distort: warpH,
                  warp_v_distort: warpV,
                  warp_intensity: targetLayer.warp_intensity ?? 1.0,
                });
              }}
              className="h-6 justify-center text-[10px]"
            >
              {wp.label}
            </PillToggle>
          );
        })}
      </div>

      {targetLayer.has_warp && (
        <div className="space-y-2 pt-1">
          <StackedSliderRow
            label="Lengkungan (Bend)"
            value={Math.round(warpBend * 100)}
            min={-100}
            max={100}
            step={5}
            suffix="%"
            onChange={(pct) => {
              const b = pct / 100;
              setWarpBend(b);
              if (warpPreset !== "none") {
                patchNode(targetLayer.id, {
                  warp_preset: warpPreset,
                  warp_bend: b,
                  warp_h_distort: warpH,
                  warp_v_distort: warpV,
                  warp_intensity: targetLayer.warp_intensity ?? 1.0,
                });
              }
            }}
          />
          <StackedSliderRow
            label="Distorsi Horizontal"
            value={Math.round(warpH * 100)}
            min={-100}
            max={100}
            step={5}
            suffix="%"
            onChange={(pct) => {
              const h = pct / 100;
              setWarpH(h);
              if (warpPreset !== "none") {
                patchNode(targetLayer.id, {
                  warp_preset: warpPreset,
                  warp_bend: warpBend,
                  warp_h_distort: h,
                  warp_v_distort: warpV,
                  warp_intensity: targetLayer.warp_intensity ?? 1.0,
                });
              }
            }}
          />
          <StackedSliderRow
            label="Distorsi Vertikal"
            value={Math.round(warpV * 100)}
            min={-100}
            max={100}
            step={5}
            suffix="%"
            onChange={(pct) => {
              const v = pct / 100;
              setWarpV(v);
              if (warpPreset !== "none") {
                patchNode(targetLayer.id, {
                  warp_preset: warpPreset,
                  warp_bend: warpBend,
                  warp_h_distort: warpH,
                  warp_v_distort: v,
                  warp_intensity: targetLayer.warp_intensity ?? 1.0,
                });
              }
            }}
          />
          <StackedSliderRow
            label="Intensitas Warp"
            value={Math.round((targetLayer.warp_intensity ?? 1) * 100)}
            min={0}
            max={150}
            step={5}
            suffix="%"
            onChange={(pct) => patchNode(targetLayer.id, { warp_intensity: pct / 100 })}
          />
        </div>
      )}
    </PanelSection>
  );

  // Reusable Masking section
  const renderMaskSection = (targetLayer: LayerSummary) => (
    <PanelSection
      title="Masking"
      defaultOpen={Boolean(targetLayer.mask?.mask_node_id)}
      headerRight={
        targetLayer.mask?.mask_node_id ? (
          <button
            type="button"
            onClick={() => patchNode(targetLayer.id, { mask: null })}
            className="cursor-pointer text-[10px] text-[#8a8a93] hover:text-[#fafafa]"
          >
            Hapus
          </button>
        ) : undefined
      }
    >
      <div className="space-y-1">
        <span className="text-[11px] text-[#8a8a93]">Mask Layer</span>
        <RonaSelect
          value={targetLayer.mask?.mask_node_id ?? "__none__"}
          onChange={(mid) => {
            if (!mid || mid === "__none__") {
              patchNode(targetLayer.id, { mask: null });
            } else {
              patchNode(targetLayer.id, {
                mask: {
                  mask_node_id: mid,
                  kind: targetLayer.mask?.kind ?? "alpha",
                  feather: targetLayer.mask?.feather ?? 12,
                  keep_mask_visible: targetLayer.mask?.keep_mask_visible ?? false,
                },
              });
            }
          }}
          options={(() => {
            const out: Array<{ value: string; label: string }> = [
              { value: "__none__", label: "Tanpa Mask" },
            ];
            const walk = (nodes: LayerSummary[], prefix: string) => {
              for (const cand of nodes) {
                const isLegacyTrack =
                  cand.kind.toLowerCase() === "group" &&
                  (cand.role === "reel_track_audio" ||
                    cand.role === "reel_track_video" ||
                    cand.role === "reel_track_overlay");
                if (
                  !isLegacyTrack &&
                  cand.id !== targetLayer.id &&
                  cand.kind.toLowerCase() !== "audio" &&
                  cand.kind.toLowerCase() !== "transition"
                ) {
                  out.push({
                    value: cand.id,
                    label: prefix
                      ? `${prefix} / ${cand.name} (${cand.kind})`
                      : `${cand.name} (${cand.kind})`,
                  });
                }
                if (cand.children?.length) {
                  const nextPrefix = isLegacyTrack
                    ? prefix
                    : prefix
                      ? `${prefix} / ${cand.name}`
                      : cand.name;
                  walk(cand.children, nextPrefix);
                }
              }
            };
            walk(state?.layers ?? [], "");
            return out;
          })()}
        />
      </div>

      {targetLayer.mask?.mask_node_id && (
        <div className="space-y-2 pt-1">
          <SelectRow
            label="Mode Mask"
            value={targetLayer.mask.kind}
            onChange={(v) =>
              patchNode(targetLayer.id, {
                mask: { ...targetLayer.mask, kind: v },
              })
            }
            options={[
              { value: "alpha", label: "Alpha" },
              { value: "inverted_alpha", label: "Inverted Alpha" },
              { value: "luminance", label: "Luminance" },
              { value: "inverted_luminance", label: "Inverted Luminance" },
            ]}
          />
          <StackedSliderRow
            label="Feather / Blur"
            value={Math.round(targetLayer.mask.feather ?? 0)}
            min={0}
            max={80}
            step={1}
            suffix=" px"
            onChange={(v) =>
              patchNode(targetLayer.id, {
                mask: { ...targetLayer.mask, feather: v },
              })
            }
          />
          <SwitchRow
            label="Tampilkan Layer Mask"
            checked={Boolean(targetLayer.mask.keep_mask_visible)}
            onCheckedChange={(v) =>
              patchNode(targetLayer.id, {
                mask: { ...targetLayer.mask, keep_mask_visible: v },
              })
            }
          />
        </div>
      )}
    </PanelSection>
  );

  // Fallback: cari transisi aktif di playhead (persis egui Rule 3 di active_curve_target)
  const playheadTransitionLayer = (() => {
    const curT = state?.clock.time ?? 0;
    const findActiveTr = (nodes: LayerSummary[]): LayerSummary | null => {
      for (const n of nodes) {
        if (n.kind === "transition") {
          const s = n.start ?? 0;
          const d = n.duration ?? 0.6;
          if (curT >= s - 0.02 && curT <= s + d + 0.02) return n;
        }
        if (n.children?.length) {
          const found = findActiveTr(n.children);
          if (found) return found;
        }
      }
      return null;
    };
    return findActiveTr(state?.layers ?? []);
  })();

  const curveLayer =
    layer && (layer.kind === "transition" || (layer.keyframes?.length ?? 0) > 0)
      ? layer
      : playheadTransitionLayer;

  const trLayer = layer && layer.kind === "transition" ? layer : null;
  const activeKfForCurve = (curveLayer ?? layer)
    ? (() => {
        const target = curveLayer ?? layer;
        if (!target) return undefined;
        const localT = Math.max(0, (state?.clock.time ?? 0) - absStart);
        const list = target.keyframes ?? [];
        return (
          list.find((k) => Math.abs(k.time - localT) <= 0.05) ??
          [...list].reverse().find((k) => k.time <= localT) ??
          list[0]
        );
      })()
    : undefined;

  const handleSelectRailPanel = (panelId: InspectorRailPanelId) => {
    if (drawerOpen && activePanel === panelId) {
      setDrawerOpen(false);
      return;
    }
    setDrawerOpen(true);
    setActivePanel(panelId);
    const keepCurrent = getTabAvailability(panelId, activeTab, layer, inspectorCtx).enabled;
    setActiveTab(keepCurrent ? activeTab : firstEnabledTab(panelId, layer, inspectorCtx));
  };

  return (
    <div className="flex h-full shrink-0">
      {drawerOpen && (
        <Panel
          side="right"
          title={activePanelDef.title}
      width={300}
      headerRight={
        <div className="flex items-center gap-1">
          {layer && (
            <>
              <button
                type="button"
                title={layer.visible ? "Sembunyikan layer" : "Tampilkan layer"}
                onClick={() => patchNode(layer.id, { visible: !layer.visible })}
                className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[4px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-white"
              >
                <HugeiconsIcon icon={layer.visible ? ViewIcon : ViewOffIcon} size={13} strokeWidth={1.8} />
              </button>
              <button
                type="button"
                title={layer.locked ? "Buka kunci layer" : "Kunci layer"}
                onClick={() => patchNode(layer.id, { locked: !layer.locked })}
                className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[4px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-white"
              >
                <HugeiconsIcon icon={layer.locked ? LockIcon : SquareUnlock01Icon} size={13} strokeWidth={1.8} />
              </button>
            </>
          )}
          <span className="truncate rounded-[4px] border border-[#202026] bg-[#18181c] px-1.5 py-0.5 text-[10px] font-normal text-[#8a8a93]">
            {layer?.kind ?? (selectedIds.length > 1 ? `${selectedIds.length} terpilih` : "—")}
          </span>
        </div>
      }
    >
      {!layer ? (
        <div className="flex min-h-0 flex-1 flex-col">
          <PanelTabs>
            {activePanelDef.tabs.map((tab) => {
              const avail = getTabAvailability(activePanel, tab.id, undefined, inspectorCtx);
              return (
                <PanelTab
                  key={`canvas-${activePanel}-${tab.id}`}
                  label={tab.label}
                  active={activeTab === tab.id && avail.enabled}
                  disabled={!avail.enabled}
                  onClick={() => setActiveTab(tab.id)}
                />
              );
            })}
          </PanelTabs>
          <PanelContent>
            {activePanel === "color" && activeTab === "fill" && state && onUpdateScene && (
              <PanelSection title="Latar Belakang Kanvas" defaultOpen>
                <div className="space-y-3 py-1">
                  <InspectorRow label="Warna Kanvas">
                    <ColorPill
                      value={state.scene.bg_hex || "#0C0C0F"}
                      onChange={(hex) => onUpdateScene({ bg_hex: hex })}
                    />
                  </InspectorRow>
                </div>
              </PanelSection>
            )}
          <PanelEmptyState
            title={selectedIds.length > 1 ? `${selectedIds.length} layer terpilih` : "Belum ada pilihan"}
            subtitle={
              selectedIds.length > 1
                ? "Geser, resize, atau skala (K) bersama lewat gizmo, atau tekan Ctrl+G untuk Group."
                : "Klik objek di kanvas, daftar layer, atau timeline untuk mengedit properti."
            }
          />
          {selectedIds.length === 0 && state && onUpdateScene && (
            <div className="mt-2 space-y-2 border-t border-[#202026] pt-2">
              {mode === "reel" && (
                <PanelSection title="Playback Proxy" defaultOpen>
                  <SelectRow
                    label="Resolusi Proxy"
                    value={state.scene.proxy_quality ?? "off"}
                    options={[
                      { value: "off", label: "Off (Asli)" },
                      { value: "half", label: "Half (1/2)" },
                      { value: "quarter", label: "Quarter (1/4)" },
                    ]}
                    onChange={(v) => onUpdateScene({ proxy_quality: v })}
                  />
                </PanelSection>
              )}
              <PanelSection title="Input Template" defaultOpen={Boolean(state.scene.inputs?.length)}>
                {(state.scene.inputs ?? []).length === 0 ? (
                  <p className="text-[11px] text-[#71717a]">
                    Belum ada input dinamis. Tambahkan input untuk binding teks `${"{key}"}` atau warna.
                  </p>
                ) : (
                  <div className="space-y-1.5">
                    {(state.scene.inputs ?? []).map((inp) => {
                      const kType = typeof inp.kind === "string" ? inp.kind : inp.kind?.type ?? "text";
                      return (
                        <div
                          key={inp.key}
                          className="flex items-center justify-between gap-2 rounded-[4px] border border-[#22222a] bg-[#141418] px-2 py-1"
                        >
                          <div className="min-w-0">
                            <div className="truncate text-[11px] font-medium text-[#e4e4e7]">
                              {inp.label || inp.key}
                            </div>
                            <div className="truncate text-[10px] text-[#71717a]">
                              {inp.key} · {kType}
                            </div>
                          </div>
                          <button
                            type="button"
                            onClick={() => onUpdateScene({ remove_input_key: inp.key })}
                            className="cursor-pointer rounded px-1.5 py-0.5 text-[10px] text-[#8a8a93] hover:bg-[#23232a] hover:text-rose-400"
                          >
                            Hapus
                          </button>
                        </div>
                      );
                    })}
                  </div>
                )}
                <div className="mt-2 space-y-1.5 border-t border-[#202026] pt-2">
                  <div className="grid grid-cols-2 gap-1.5">
                    <Input
                      value={newInputKey}
                      onChange={(e) => setNewInputKey(e.target.value)}
                      placeholder="key (mis. color)"
                    />
                    <Input
                      value={newInputLabel}
                      onChange={(e) => setNewInputLabel(e.target.value)}
                      placeholder="Label"
                    />
                  </div>
                  <div className="flex items-center gap-1.5">
                    <RonaSelect
                      value={newInputKind}
                      options={[
                        { value: "text", label: "Teks" },
                        { value: "color", label: "Warna" },
                        { value: "number", label: "Angka" },
                        { value: "boolean", label: "Boolean" },
                      ]}
                      onChange={setNewInputKind}
                    />
                    <Button
                      size="sm"
                      onClick={() => {
                        const k = newInputKey.trim().replace(/\s+/g, "_");
                        if (!k) return;
                        onUpdateScene({
                          upsert_input: {
                            key: k,
                            label: newInputLabel.trim() || k,
                            kind: newInputKind,
                          },
                        });
                        setNewInputKey("");
                        setNewInputLabel("");
                      }}
                    >
                      Tambah
                    </Button>
                  </div>
                </div>
              </PanelSection>
            </div>
          )}
          </PanelContent>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col">
          {/* Fixed Tab Strip 1 baris: tab non-aktif tetap di posisinya (disabled) */}
          <PanelTabs>
            {activePanelDef.tabs.map((tab) => {
              const avail = getTabAvailability(activePanel, tab.id, layer, inspectorCtx);
              return (
                <PanelTab
                  key={`${activePanel}-${tab.id}`}
                  label={tab.label}
                  active={activeTab === tab.id && avail.enabled}
                  disabled={!avail.enabled}
                  onClick={() => setActiveTab(tab.id)}
                />
              );
            })}
          </PanelTabs>

          {/* Scrollable Tab Body dengan PanelSection flat collapsible */}
          <PanelContent innerClassName="space-y-0 px-[12px] pt-[2px] pb-4">
            {/* ==================== PANEL: TEKS ==================== */}
            {activePanel === "text" && (
              <TextInspectorPane
                activeTab={activeTab}
                layer={layer}
                subtitlePresets={state?.subtitle_presets}
                onPatch={patchNode}
              />
            )}

            {/* ==================== PANEL: BENTUK — GEOMETRI & SUDUT ==================== */}
            {activePanel === "shape" && activeTab === "geometry" && (
              <PanelSection title="Geometri Bentuk" defaultOpen>
                <div className="space-y-2 py-1 text-[11.5px]">
                  <InspectorRow label="Tipe Bentuk">
                    <span className="rounded-[5px] border border-[#24242c] bg-[#16161b] px-2 py-0.5 font-mono text-[11px] text-[#fafafa]">
                      {layer.kind}
                    </span>
                  </InspectorRow>
                  <InspectorRow label="Lebar">
                    <UnitNumberInput
                      value={Math.round(layer.w)}
                      unit="px"
                      min={1}
                      max={8192}
                      onChange={(v) => patchNode(layer.id, { w: v })}
                    />
                  </InspectorRow>
                  <InspectorRow label="Tinggi">
                    <UnitNumberInput
                      value={Math.round(layer.h)}
                      unit="px"
                      min={1}
                      max={8192}
                      onChange={(v) => patchNode(layer.id, { h: v })}
                    />
                  </InspectorRow>
                </div>
              </PanelSection>
            )}

            {activePanel === "shape" && activeTab === "corners" && (
              <PanelSection
                title="Sudut (Corner Radius)"
                defaultOpen
                headerRight={
                  <SectionResetButton
                    disabled={(layer.corner_radius ?? 0) === 0}
                    onClick={() => patchNode(layer.id, { corner_radius: 0, corner_smoothing: 0 })}
                  />
                }
              >
                <div className="space-y-3 py-1">
                  <SliderWithBadge
                    label="Radius Sudut"
                    value={Math.round(layer.corner_radius ?? 0)}
                    min={0}
                    max={200}
                    step={1}
                    unit="px"
                    onChange={(v) => patchNode(layer.id, { corner_radius: v })}
                  />
                  <SliderWithBadge
                    label="Halus Sudut (Squircle)"
                    value={Math.round((layer.corner_smoothing ?? 0) * 100)}
                    min={0}
                    max={100}
                    step={1}
                    unit="%"
                    disabled={(layer.corner_radius ?? 0) <= 0}
                    onChange={(pct) => patchNode(layer.id, { corner_smoothing: pct / 100 })}
                  />
                </div>
              </PanelSection>
            )}

            {/* ==================== PANEL: BENTUK — TAB PATH (TEXT ON PATH) ==================== */}
            {activePanel === "shape" && activeTab === "path" && (
              <div>
                <PanelSection
                  title="Teks di Path"
                  defaultOpen
                  headerRight={
                    layer.text_path_d ? (
                      <button
                        type="button"
                        onClick={() => {
                          setActivePathPreset("none");
                          patchNode(layer.id, { text_path_preset: "none" });
                        }}
                        className="cursor-pointer text-[10px] text-[#8a8a93] hover:text-[#fafafa]"
                      >
                        Reset
                      </button>
                    ) : undefined
                  }
                >
                  <div className="grid grid-cols-3 gap-1">
                    {PATH_PRESETS.map((pr) => {
                      const isCur =
                        pr.id === "none"
                          ? !layer.text_path_d
                          : activePathPreset === pr.id && Boolean(layer.text_path_d);
                      return (
                        <PillToggle
                          key={pr.id}
                          active={isCur}
                          onClick={() => {
                            setActivePathPreset(pr.id);
                            patchNode(layer.id, {
                              text_path_preset: pr.id,
                              text_path_radius: pathRadius,
                              text_path_amplitude: pathAmp,
                            });
                          }}
                          className="h-6 justify-center text-[10px]"
                        >
                          {pr.label}
                        </PillToggle>
                      );
                    })}
                  </div>

                  {(() => {
                    const shapeLayers = (state?.layers ?? []).filter(
                      (cand) =>
                        cand.id !== layer.id &&
                        ["rect", "ellipse", "shape", "polygon", "line", "path"].includes(cand.kind)
                    );
                    return (
                      <div className="space-y-1 pt-0.5">
                        <span className="text-[11px] text-[#8a8a93]">Ambil Kurva dari Shape</span>
                        <RonaSelect
                          value=""
                          disabled={shapeLayers.length === 0}
                          placeholder={
                            shapeLayers.length > 0
                              ? "Pilih shape di kanvas..."
                              : "Belum ada shape di scene"
                          }
                          onChange={(sid) => {
                            if (!sid) return;
                            setActivePathPreset("custom");
                            patchNode(layer.id, { text_path_from_shape_id: sid });
                          }}
                          options={shapeLayers.map((sh) => ({
                            value: sh.id,
                            label: `${sh.name} (${sh.kind})`,
                          }))}
                        />
                      </div>
                    );
                  })()}

                  {layer.text_path_d && (
                    <div className="space-y-2 pt-1">
                      <StackedSliderRow
                        label="Radius / Ukuran Kurva"
                        value={pathRadius}
                        min={50}
                        max={460}
                        step={5}
                        suffix=" px"
                        onChange={(r) => {
                          setPathRadius(r);
                          if (activePathPreset !== "none") {
                            patchNode(layer.id, {
                              text_path_preset: activePathPreset,
                              text_path_radius: r,
                              text_path_amplitude: pathAmp,
                            });
                          }
                        }}
                      />

                      {activePathPreset === "wave" && (
                        <StackedSliderRow
                          label="Amplitudo Gelombang"
                          value={pathAmp}
                          min={-140}
                          max={140}
                          step={2}
                          suffix=" px"
                          onChange={(a) => {
                            setPathAmp(a);
                            patchNode(layer.id, {
                              text_path_preset: "wave",
                              text_path_radius: pathRadius,
                              text_path_amplitude: a,
                            });
                          }}
                        />
                      )}

                      <StackedSliderRow
                        label="Offset di Kurva"
                        value={Math.round((layer.text_path_offset ?? 0) * 100)}
                        min={-50}
                        max={100}
                        step={1}
                        suffix="%"
                        onChange={(pct) => patchNode(layer.id, { text_path_offset: pct / 100 })}
                      />

                      <StackedSliderRow
                        label="Jarak Baseline"
                        value={Math.round(layer.text_path_baseline ?? 0)}
                        min={-100}
                        max={100}
                        step={1}
                        suffix=" px"
                        onChange={(v) => patchNode(layer.id, { text_path_baseline: v })}
                      />

                      <SelectRow
                        label="Posisi di Kurva"
                        value={layer.text_path_align ?? "baseline"}
                        onChange={(v) => patchNode(layer.id, { text_path_align: v })}
                        options={[
                          { value: "baseline", label: "Baseline" },
                          { value: "center", label: "Tengah (Center)" },
                          { value: "ascender", label: "Dalam (Ascender)" },
                          { value: "descender", label: "Luar (Descender)" },
                        ]}
                      />

                      <SelectRow
                        label="Sisi Kurva"
                        value={layer.text_path_side ?? "outside"}
                        onChange={(v) => patchNode(layer.id, { text_path_side: v })}
                        options={[
                          { value: "outside", label: "Luar (Outside)" },
                          { value: "inside", label: "Dalam (Inside)" },
                        ]}
                      />

                      <SegmentedGroup
                        label="Efek Orientasi Huruf"
                        value={layer.text_path_effect ?? "rainbow"}
                        onChange={(v) => patchNode(layer.id, { text_path_effect: v })}
                        options={[
                          { value: "rainbow", label: "Rainbow" },
                          { value: "stair_step", label: "Stair" },
                          { value: "skew", label: "Skew" },
                        ]}
                      />

                      <SwitchRow
                        label="Rentangkan ke Kurva (Fit)"
                        checked={Boolean(layer.text_path_fit)}
                        onCheckedChange={(v) => patchNode(layer.id, { text_path_fit: v })}
                      />

                      <SwitchRow
                        label="Balik Arah Kurva (Flip)"
                        checked={Boolean(layer.text_path_flip)}
                        onCheckedChange={(v) => patchNode(layer.id, { text_path_flip: v })}
                      />

                      <div className="space-y-1">
                        <span className="text-[11px] text-[#8a8a93]">Custom SVG Path (d)</span>
                        <Input
                          value={layer.text_path_d}
                          onChange={(e) => {
                            setActivePathPreset("custom");
                            patchNode(layer.id, { text_path_d: e.target.value });
                          }}
                          className="mono text-[10.5px]"
                        />
                      </div>
                    </div>
                  )}
                </PanelSection>

              </div>
            )}

            {/* ==================== PANEL: MASK & WARP ==================== */}
            {activePanel === "mask_warp" && activeTab === "crop" && (
              <PanelSection title="Crop Media" defaultOpen>
                <PanelEmptyState
                  title="Crop tepi media"
                  subtitle="Gunakan tab Masking untuk pemotongan bentuk bebas atau tab Warp untuk deformasi mesh."
                />
              </PanelSection>
            )}
            {activePanel === "mask_warp" && activeTab === "mask" && renderMaskSection(layer)}
            {activePanel === "mask_warp" && activeTab === "warp" && renderWarpSection(layer)}

            {/* ==================== PANEL: WARNA & GAYA ==================== */}
            {activePanel === "color" && activeTab === "fill" && (
              <PanelSection
                title="Warna & Isi"
                defaultOpen
                headerRight={
                  layer.fill_hex ? (
                    <SectionResetButton
                      onClick={() => patchNode(layer.id, { fill_kind: "solid", fill_hex: "#FFFFFF" })}
                    />
                  ) : undefined
                }
              >
                <div className="space-y-3 py-1">
                  <SelectRow
                    label="Tipe Isi"
                    value={layer.fill_kind ?? "solid"}
                    options={[
                      { value: "solid", label: "Solid" },
                      { value: "linear", label: "Linear Gradient" },
                      { value: "radial", label: "Radial Gradient" },
                      { value: "conic", label: "Conic Gradient" },
                    ]}
                    onChange={(v) => patchNode(layer.id, { fill_kind: v })}
                  />
                  <InspectorRow label={layer.kind === "text" ? "Warna Teks" : (layer.fill_kind ?? "solid") === "solid" ? "Warna Isi" : "Warna 1"}>
                    <ColorPill
                      value={layer.fill_hex ?? "#FFFFFF"}
                      onChange={(hex) => patchNode(layer.id, { fill_hex: hex })}
                    />
                  </InspectorRow>
                  {(layer.fill_kind ?? "solid") !== "solid" && (
                    <>
                      <InspectorRow label="Warna 2">
                        <ColorPill
                          value={layer.fill_hex_2 ?? "#6366F1"}
                          onChange={(hex) => patchNode(layer.id, { fill_hex_2: hex })}
                        />
                      </InspectorRow>
                      {(layer.fill_kind === "linear" || layer.fill_kind === "conic") && (
                        <SliderWithBadge
                          label="Sudut Gradient"
                          value={Math.round(layer.fill_angle ?? 45)}
                          min={0}
                          max={360}
                          step={1}
                          unit="°"
                          onChange={(v) => patchNode(layer.id, { fill_angle: v })}
                        />
                      )}
                    </>
                  )}
                  {(state?.palettes?.length ?? 0) > 0 && (
                    <div className="space-y-1.5 border-t border-[#1f1f25] pt-2.5">
                      <span className="text-[11px] text-[#8a8a93]">Palet Cepat</span>
                      <div className="flex flex-wrap gap-1.5">
                        {(state?.palettes ?? []).flatMap((pal) =>
                          pal.colors.slice(0, 6).map((hex, i) => (
                            <button
                              key={`${pal.id}-${i}`}
                              type="button"
                              title={`${pal.name} · ${hex}`}
                              onClick={() => patchNode(layer.id, { fill_hex: hex })}
                              className="h-5 w-5 cursor-pointer rounded-[4px] border border-white/15 transition-transform hover:scale-110"
                              style={{ backgroundColor: hex }}
                            />
                          ))
                        )}
                      </div>
                    </div>
                  )}
                </div>
              </PanelSection>
            )}

            {activePanel === "color" && activeTab === "stroke_shadow" && (
              <div>
                <PanelSection
                  title="Garis Tepi (Stroke)"
                  defaultOpen
                  headerRight={
                    <SectionResetButton
                      disabled={(layer.stroke_width ?? 0) === 0}
                      onClick={() => patchNode(layer.id, { stroke_width: 0 })}
                    />
                  }
                >
                  <div className="space-y-3 py-1">
                    <InspectorRow label="Ketebalan">
                      <UnitNumberInput
                        value={Math.round(layer.stroke_width ?? 0)}
                        unit="px"
                        min={0}
                        max={80}
                        onChange={(v) => patchNode(layer.id, { stroke_width: v })}
                      />
                    </InspectorRow>
                    <InspectorRow label="Warna Garis">
                      <ColorPill
                        value={layer.stroke_hex ?? "#FFFFFF"}
                        disabled={(layer.stroke_width ?? 0) <= 0}
                        onChange={(hex) => patchNode(layer.id, { stroke_hex: hex })}
                      />
                    </InspectorRow>
                    <SegmentedControl
                      value={(layer.stroke_align ?? (layer.kind === "text" ? "outside" : "center")) as "outside" | "center" | "inside"}
                      disabled={(layer.stroke_width ?? 0) <= 0}
                      options={[
                        { value: "outside", label: "Luar" },
                        { value: "center", label: "Tengah" },
                        { value: "inside", label: "Dalam" },
                      ]}
                      onChange={(align) => patchNode(layer.id, { stroke_align: align })}
                    />
                  </div>
                </PanelSection>

                <PanelSection
                  title="Bayangan (Shadow)"
                  defaultOpen
                  headerRight={
                    <SectionResetButton
                      disabled={!layer.shadow_enabled}
                      onClick={() =>
                        patchNode(layer.id, {
                          shadow_enabled: false,
                          shadow_blur: 12,
                          shadow_offset_x: 0,
                          shadow_offset_y: 4,
                          shadow_hex: "#00000080",
                        })
                      }
                    />
                  }
                >
                  <div className="space-y-3 py-1">
                    <InspectorRow label="Aktifkan Bayangan">
                      <RonaSwitch
                        checked={Boolean(layer.shadow_enabled)}
                        onCheckedChange={(v) => patchNode(layer.id, { shadow_enabled: v })}
                      />
                    </InspectorRow>
                    <InspectorRow label="Warna Bayangan">
                      <ColorPill
                        value={layer.shadow_hex ?? "#000000"}
                        disabled={!layer.shadow_enabled}
                        onChange={(hex) => patchNode(layer.id, { shadow_hex: hex })}
                      />
                    </InspectorRow>
                    <SliderWithBadge
                      label="Blur"
                      value={Math.round(layer.shadow_blur ?? 16)}
                      min={0}
                      max={80}
                      step={1}
                      unit="px"
                      disabled={!layer.shadow_enabled}
                      onChange={(v) => patchNode(layer.id, { shadow_blur: v })}
                    />
                    <InspectorRow label="Offset X">
                      <UnitNumberInput
                        value={Math.round(layer.shadow_offset_x ?? 0)}
                        unit="px"
                        min={-200}
                        max={200}
                        disabled={!layer.shadow_enabled}
                        onChange={(v) => patchNode(layer.id, { shadow_offset_x: v })}
                      />
                    </InspectorRow>
                    <InspectorRow label="Offset Y">
                      <UnitNumberInput
                        value={Math.round(layer.shadow_offset_y ?? 4)}
                        unit="px"
                        min={-200}
                        max={200}
                        disabled={!layer.shadow_enabled}
                        onChange={(v) => patchNode(layer.id, { shadow_offset_y: v })}
                      />
                    </InspectorRow>
                  </div>
                </PanelSection>
              </div>
            )}

            {activePanel === "color" && activeTab === "blend" && (
              <PanelSection
                title="Campuran & Opasitas"
                defaultOpen
                headerRight={
                  <SectionResetButton
                    disabled={layer.opacity === 1 && (layer.blend_mode ?? "normal") === "normal"}
                    onClick={() => patchNode(layer.id, { opacity: 1, blend_mode: "normal" })}
                  />
                }
              >
                <div className="space-y-3 py-1">
                  <SliderWithBadge
                    label="Opasitas"
                    value={Math.round(layer.opacity * 100)}
                    min={0}
                    max={100}
                    step={1}
                    unit="%"
                    onChange={(pct) => patchNode(layer.id, { opacity: pct / 100 })}
                  />
                  <SelectRow
                    label="Blend Mode"
                    value={layer.blend_mode ?? "normal"}
                    options={BLEND_MODES}
                    onChange={(v) => patchNode(layer.id, { blend_mode: v })}
                  />
                  <InspectorRow label="Clip Content">
                    <RonaSwitch
                      checked={Boolean(layer.clip_content)}
                      onCheckedChange={(v) => patchNode(layer.id, { clip_content: v })}
                    />
                  </InspectorRow>
                </div>
              </PanelSection>
            )}

            {activePanel === "color" && activeTab === "adjust" && (
              <PanelSection title="Koreksi Warna" defaultOpen>
                <PanelEmptyState
                  title="Koreksi Warna & LUT"
                  subtitle="Tambahkan efek koreksi warna (Exposure, Contrast, Saturation, LUT) dari panel Efek → Tumpukan untuk mengatur grading secara non-destruktif."
                />
              </PanelSection>
            )}

            {/* ==================== PANEL: KURVA ==================== */}
            {activePanel === "curve" && activeTab === "easing" && (
              <div className="-mx-[12px]">
                <CurvePanel
                  subtitle={
                    trLayer
                      ? `${trLayer.name} · ${trLayer.transition_id || "base:crossfade"}`
                      : activeKfForCurve
                        ? `${(curveLayer ?? layer).name} · t = ${activeKfForCurve.time.toFixed(2)} dtk`
                        : `${layer.name} · tambahkan keyframe untuk menerapkan kurva`
                  }
                  currentEasing={
                    trLayer
                      ? trLayer.transition_easing || "ease_in_out"
                      : activeKfForCurve?.easing || "ease_in_out"
                  }
                  currentPoints={
                    trLayer
                      ? trLayer.transition_easing_points ?? null
                      : activeKfForCurve?.points ?? null
                  }
                  onSelectEasing={(ease) => {
                    const target = curveLayer ?? layer;
                    if (trLayer) {
                      patchNode(trLayer.id, { transition_easing: ease });
                    } else if (activeKfForCurve && onSetKeyframeEasing) {
                      onSetKeyframeEasing(target.id, activeKfForCurve.time, ease);
                    }
                  }}
                />
              </div>
            )}

            {activePanel === "curve" && activeTab === "speed" && (
              <PanelSection
                title="Kecepatan Klip"
                defaultOpen
                headerRight={
                  <SectionResetButton
                    disabled={(layer.media_speed ?? layer.video_speed ?? 1) === 1}
                    onClick={() => patchNode(layer.id, { speed: 1 })}
                  />
                }
              >
                <div className="space-y-3 py-1">
                  <SliderWithBadge
                    label="Kecepatan"
                    value={Number(((layer.media_speed ?? layer.video_speed ?? 1) * 100).toFixed(0))}
                    min={10}
                    max={400}
                    step={5}
                    unit="%"
                    onChange={(pct) => patchNode(layer.id, { speed: Number((pct / 100).toFixed(2)) })}
                  />
                  {layer.kind === "video" && (
                    <InspectorRow label="Putar Terbalik">
                      <RonaSwitch
                        checked={Boolean(layer.video_reversed)}
                        onCheckedChange={(v) => patchNode(layer.id, { reversed: v })}
                      />
                    </InspectorRow>
                  )}
                </div>
              </PanelSection>
            )}

            {activePanel === "curve" && activeTab === "loop" && (
              <PanelSection title="Pengulangan Animasi" defaultOpen>
                <PanelEmptyState
                  title="Looping Track Keyframe"
                  subtitle="Track keyframe aktif akan mengikuti pengaturan pengulangan dari preset Loop atau keyframe timeline."
                />
              </PanelSection>
            )}

            {/* ==================== PANEL: TRANSFORM ==================== */}
            {activePanel === "transform" && (
              <div>
                {activeTab === "geometry" && (
                  <div>
                {/* 2. Transformasi + Per-Property Keyframe stepper < ◇ > (100% persis egui) */}
                {layer.kind !== "audio" && (() => {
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
                  const uniformScalePct = Math.round(((Math.abs(scaleX) + Math.abs(scaleY)) * 0.5) * 100);
                  const skewX = layer.skew_x ?? 0;
                  const skewY = layer.skew_y ?? 0;
                  const sceneW = state?.scene.width ?? 1080;
                  const sceneH = state?.scene.height ?? 1080;

                  return (
                    <PanelSection
                      title="Transformasi"
                      defaultOpen
                      headerRight={
                        <SubtleButton
                          onClick={() =>
                            patchNode(layer.id, {
                              rotation: 0,
                              scale_x: 1,
                              scale_y: 1,
                              skew_x: 0,
                              skew_y: 0,
                              anchor_x: 0.5,
                              anchor_y: 0.5,
                            })
                          }
                        >
                          Reset
                        </SubtleButton>
                      }
                    >
                      {mode === "forma" && (
                        <div className="space-y-1.5 pb-1">
                          <div className="grid grid-cols-3 gap-1 rounded-[5px] border border-[#23232a] bg-[#141418] p-[2px]">
                            <button
                              type="button"
                              onClick={() => patchNode(layer.id, { x: 0 })}
                              className="h-[24px] cursor-pointer rounded-[3.5px] text-[10.5px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
                            >
                              Kiri
                            </button>
                            <button
                              type="button"
                              onClick={() => patchNode(layer.id, { x: Math.round((sceneW - layer.w) * 0.5) })}
                              className="h-[24px] cursor-pointer rounded-[3.5px] text-[10.5px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
                            >
                              Tengah H
                            </button>
                            <button
                              type="button"
                              onClick={() => patchNode(layer.id, { x: Math.round(sceneW - layer.w) })}
                              className="h-[24px] cursor-pointer rounded-[3.5px] text-[10.5px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
                            >
                              Kanan
                            </button>
                          </div>
                          <div className="grid grid-cols-3 gap-1 rounded-[5px] border border-[#23232a] bg-[#141418] p-[2px]">
                            <button
                              type="button"
                              onClick={() => patchNode(layer.id, { y: 0 })}
                              className="h-[24px] cursor-pointer rounded-[3.5px] text-[10.5px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
                            >
                              Atas
                            </button>
                            <button
                              type="button"
                              onClick={() => patchNode(layer.id, { y: Math.round((sceneH - layer.h) * 0.5) })}
                              className="h-[24px] cursor-pointer rounded-[3.5px] text-[10.5px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
                            >
                              Tengah V
                            </button>
                            <button
                              type="button"
                              onClick={() => patchNode(layer.id, { y: Math.round(sceneH - layer.h) })}
                              className="h-[24px] cursor-pointer rounded-[3.5px] text-[10.5px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
                            >
                              Bawah
                            </button>
                          </div>
                        </div>
                      )}

                      <KeyframeNumberRow
                        label="Skala"
                        value={uniformScalePct}
                        min={1}
                        max={1000}
                        step={1}
                        unit="%"
                        onChange={(pct) => {
                          const s = Math.max(0.01, pct / 100);
                          patchNode(layer.id, {
                            scale_x: scaleX < 0 ? -s : s,
                            scale_y: scaleY < 0 ? -s : s,
                          });
                        }}
                        {...propKfProps("transform.scale.x", scaleX)}
                      />
                      <KeyframeNumberRow
                        label="Posisi X"
                        value={Math.round(layer.x)}
                        step={1}
                        unit="px"
                        onChange={(v) => patchNode(layer.id, { x: v })}
                        {...propKfProps("frame.x", layer.x)}
                      />
                      <KeyframeNumberRow
                        label="Posisi Y"
                        value={Math.round(layer.y)}
                        step={1}
                        unit="px"
                        onChange={(v) => patchNode(layer.id, { y: v })}
                        {...propKfProps("frame.y", layer.y)}
                      />
                      {mode === "forma" && (
                        <>
                          <KeyframeNumberRow
                            label="Lebar"
                            value={Math.round(layer.w)}
                            min={1}
                            step={1}
                            unit="px"
                            onChange={(v) => patchNode(layer.id, { w: v })}
                          />
                          <KeyframeNumberRow
                            label="Tinggi"
                            value={Math.round(layer.h)}
                            min={1}
                            step={1}
                            unit="px"
                            onChange={(v) => patchNode(layer.id, { h: v })}
                          />
                        </>
                      )}
                      <KeyframeNumberRow
                        label="Rotasi"
                        value={Number(layer.rotation.toFixed(1))}
                        step={0.5}
                        decimals={1}
                        unit="°"
                        onChange={(v) => patchNode(layer.id, { rotation: v })}
                        {...propKfProps("transform.rotation", layer.rotation)}
                      />
                      <KeyframeNumberRow
                        label="Skew X"
                        value={Number(skewX.toFixed(1))}
                        min={-60}
                        max={60}
                        step={0.5}
                        decimals={1}
                        unit="°"
                        onChange={(v) => patchNode(layer.id, { skew_x: v })}
                        {...propKfProps("transform.skew.x", skewX)}
                      />
                      <KeyframeNumberRow
                        label="Skew Y"
                        value={Number(skewY.toFixed(1))}
                        min={-60}
                        max={60}
                        step={0.5}
                        decimals={1}
                        unit="°"
                        onChange={(v) => patchNode(layer.id, { skew_y: v })}
                        {...propKfProps("transform.skew.y", skewY)}
                      />
                      <KeyframeNumberRow
                        label="Anchor X"
                        value={Math.round(layer.anchor_x * 100)}
                        min={0}
                        max={100}
                        step={1}
                        unit="%"
                        onChange={(pct) => patchNode(layer.id, { anchor_x: pct / 100 })}
                        {...propKfProps("transform.anchor.x", layer.anchor_x)}
                      />
                      <KeyframeNumberRow
                        label="Anchor Y"
                        value={Math.round(layer.anchor_y * 100)}
                        min={0}
                        max={100}
                        step={1}
                        unit="%"
                        onChange={(pct) => patchNode(layer.id, { anchor_y: pct / 100 })}
                        {...propKfProps("transform.anchor.y", layer.anchor_y)}
                      />
                      <div className="flex items-center justify-end gap-1 pt-1">
                        <SubtleButton onClick={() => patchNode(layer.id, { scale_x: -scaleX })}>
                          Flip H
                        </SubtleButton>
                        <SubtleButton onClick={() => patchNode(layer.id, { scale_y: -scaleY })}>
                          Flip V
                        </SubtleButton>
                      </div>
                    </PanelSection>
                  );
                })()}

                {/* 3. Pivot / Anchor (collapsed by default) */}
                {layer.kind !== "audio" && (
                  <PanelSection title="Pivot / Anchor" defaultOpen={false}>
                    <div className="flex items-center justify-between">
                      <span className="mono text-[11px] text-[#8a8a93]">
                        ({layer.anchor_x.toFixed(2)}, {layer.anchor_y.toFixed(2)})
                      </span>
                      <div className="grid w-fit grid-cols-3 gap-1 rounded-[5px] border border-[#202026] bg-[#16161a] p-1">
                        {ANCHOR_PRESETS.map(([ax, ay], i) => {
                          const active =
                            Math.abs(layer.anchor_x - ax) < 0.05 &&
                            Math.abs(layer.anchor_y - ay) < 0.05;
                          return (
                            <button
                              key={i}
                              type="button"
                              onClick={() => patchNode(layer.id, { anchor_x: ax, anchor_y: ay })}
                              className={`h-3.5 w-3.5 cursor-pointer rounded-[2px] transition-colors ${
                                active ? "bg-[#f4f4f5]" : "bg-[#26262e] hover:bg-[#32323b]"
                              }`}
                            />
                          );
                        })}
                      </div>
                    </div>
                  </PanelSection>
                )}

                  </div>
                )}

                {activeTab === "layout" && (
                  <div>
                {/* 3c. Auto Layout (Flex / Grid) */}
                {(layer.kind === "group" || layer.child_count > 0) && (
                  <PanelSection title="Auto Layout" defaultOpen={Boolean(layer.layout)}>
                    <SelectRow
                      label="Mode"
                      value={layer.layout?.mode ?? "none"}
                      options={[
                        { value: "none", label: "Bebas (None)" },
                        { value: "flex", label: "Flex" },
                        { value: "grid", label: "Grid" },
                      ]}
                      onChange={(v) => patchNode(layer.id, { layout_mode: v })}
                    />
                    {layer.layout && (
                      <>
                        {layer.layout.mode === "flex" ? (
                          <SelectRow
                            label="Arah"
                            value={layer.layout.direction}
                            options={[
                              { value: "row", label: "Horizontal (Row)" },
                              { value: "column", label: "Vertikal (Column)" },
                            ]}
                            onChange={(v) => patchNode(layer.id, { layout_direction: v })}
                          />
                        ) : (
                          <CompactNumberRow
                            label="Kolom Grid"
                            value={layer.layout.grid_columns ?? 2}
                            min={1}
                            max={12}
                            step={1}
                            onChange={(v) => patchNode(layer.id, { layout_grid_columns: Math.round(v) })}
                          />
                        )}
                        <div className="grid grid-cols-2 gap-1.5">
                          <CompactNumberRow
                            label="Jarak"
                            value={Math.round(layer.layout.gap)}
                            min={0}
                            step={1}
                            unit="px"
                            onChange={(v) => patchNode(layer.id, { layout_gap: v })}
                          />
                          <CompactNumberRow
                            label="Padding"
                            value={Math.round(layer.layout.padding)}
                            min={0}
                            step={1}
                            unit="px"
                            onChange={(v) => patchNode(layer.id, { layout_padding: v })}
                          />
                        </div>
                        <SelectRow
                          label="Perataan"
                          value={layer.layout.align}
                          options={[
                            { value: "start", label: "Start" },
                            { value: "center", label: "Center" },
                            { value: "end", label: "End" },
                            { value: "stretch", label: "Stretch" },
                          ]}
                          onChange={(v) => patchNode(layer.id, { layout_align: v })}
                        />
                        <SelectRow
                          label="Distribusi"
                          value={layer.layout.justify}
                          options={[
                            { value: "start", label: "Start" },
                            { value: "center", label: "Center" },
                            { value: "end", label: "End" },
                            { value: "space_between", label: "Space Between" },
                            { value: "space_around", label: "Space Around" },
                            { value: "space_evenly", label: "Space Evenly" },
                          ]}
                          onChange={(v) => patchNode(layer.id, { layout_justify: v })}
                        />
                      </>
                    )}
                  </PanelSection>
                )}

                  </div>
                )}

                {activeTab === "timing" && (
                  <div>
                {/* 7. Media & Pemutaran (Image / Video) */}
                {(layer.kind === "image" || layer.kind === "video") && (
                  <PanelSection title="Media & Pemutaran" defaultOpen>
                    <SelectRow
                      label="Media Fit"
                      value={layer.media_fit ?? "cover"}
                      onChange={(v) => patchNode(layer.id, { media_fit: v })}
                      options={[
                        { value: "cover", label: "Cover (Crop)" },
                        { value: "contain", label: "Contain (Utuh)" },
                        { value: "fill", label: "Fill (Stretch)" },
                        { value: "none", label: "None (Asli)" },
                      ]}
                    />

                    {mode === "reel" && layer.kind === "video" && (
                      <div className="space-y-2 pt-1">
                        <StackedSliderRow
                          label="Kecepatan Video"
                          value={layer.video_speed ?? 1}
                          min={0.25}
                          max={4}
                          step={0.05}
                          suffix="x"
                          decimals={2}
                          onChange={(v) => patchNode(layer.id, { video_speed: v })}
                        />
                        <div className="grid grid-cols-4 gap-1">
                          {[0.5, 1, 1.5, 2].map((spd) => (
                            <PillToggle
                              key={spd}
                              active={Math.abs((layer.video_speed ?? 1) - spd) < 0.02}
                              onClick={() => patchNode(layer.id, { video_speed: spd })}
                              className="h-5 justify-center text-[10px]"
                            >
                              {spd}x
                            </PillToggle>
                          ))}
                        </div>
                        <div className="flex items-center justify-between pt-0.5">
                          <RonaCheckbox
                            label="Reverse"
                            checked={Boolean(layer.video_reversed)}
                            onCheckedChange={(v) => patchNode(layer.id, { video_reversed: v })}
                          />
                          <RonaCheckbox
                            label="Loop"
                            checked={Boolean(layer.video_loop)}
                            onCheckedChange={(v) => patchNode(layer.id, { video_loop: v })}
                          />
                        </div>
                      </div>
                    )}
                  </PanelSection>
                )}

                {/* 8. Timing (Reel only) */}
                {mode === "reel" && (
                  <PanelSection title="Timing" defaultOpen>
                    <CompactNumberRow
                      label="Mulai"
                      value={Number((layer.start || 0).toFixed(2))}
                      min={0}
                      step={0.1}
                      speed={0.1}
                      decimals={2}
                      unit="s"
                      onChange={(v) => onSetTiming(layer.id, v, layer.duration ?? null)}
                    />
                    <CompactNumberRow
                      label="Durasi"
                      value={Number((layer.duration ?? state?.scene.duration ?? 6).toFixed(2))}
                      min={0.1}
                      step={0.1}
                      speed={0.1}
                      decimals={2}
                      unit="s"
                      onChange={(v) => onSetTiming(layer.id, layer.start || 0, v)}
                    />
                  </PanelSection>
                )}
                  </div>
                )}
              </div>
            )}

            {/* ==================== TAB: EFEK (PER-LAYER + GLOBAL + MASK + WARP) ==================== */}
            {activePanel === "effects" && activeTab === "transition" && (
              <div className="-mx-[12px]">
                <TransitionPanel
                  layer={trLayer}
                  transitions={state?.transitions ?? []}
                  onUpdate={(patch) => {
                    if (trLayer) patchNode(trLayer.id, patch);
                  }}
                  onApplyPreset={(presetId) => onApplyBoundaryTransition?.(presetId)}
                  onRemove={() => {
                    if (trLayer) onRemoveNodeById?.(trLayer.id);
                    onCloseTransitionBoundary?.();
                  }}
                  onOpenCurve={() => {
                    setTransitionCurveOpen(true);
                    setActivePanel("curve");
                    setActiveTab("easing");
                  }}
                />
              </div>
            )}
            {activePanel === "effects" && activeTab === "params" && (
              <div>
                {effectDesc ? (
                  <PanelSection title={effectDesc.label} defaultOpen>
                    <EffectParamsEditor
                      effectId={effectDesc.id}
                      descriptor={effectDesc}
                      params={(layer.effect_params ?? {}) as Record<string, unknown>}
                      onChangeParam={(key, val) =>
                        patchNode(layer.id, { effect_params: { [key]: val } })
                      }
                    />
                  </PanelSection>
                ) : (layer.attached_effects ?? []).length > 0 ? (
                  <div className="space-y-1">
                    {(layer.attached_effects ?? []).map((fx) => {
                      const desc = (state?.catalog ?? []).find((e) => e.id === fx.effect_id);
                      if (!desc) return null;
                      return (
                        <PanelSection key={fx.id} title={desc.label} defaultOpen>
                          <EffectParamsEditor
                            effectId={desc.id}
                            descriptor={desc}
                            params={(fx.params ?? {}) as Record<string, unknown>}
                            onChangeParam={(key, val) =>
                              patchNode(fx.id, { effect_params: { [key]: val } })
                            }
                          />
                        </PanelSection>
                      );
                    })}
                  </div>
                ) : (
                  <PanelSection title="Parameter Efek" defaultOpen>
                    <PanelEmptyState
                      title="Belum ada efek terpasang"
                      subtitle="Tambahkan efek di tab Tumpukan terlebih dahulu untuk mengatur parameternya di sini."
                    />
                  </PanelSection>
                )}
              </div>
            )}

            {activePanel === "effects" && activeTab === "stack" && (
              <div>
                {(
                  <>
                    <PanelSection
                      title={`Efek Layer (${layer.attached_effects?.length ?? 0})`}
                      defaultOpen
                    >
                      <div className="space-y-2.5">
                        {(layer.attached_effects ?? []).length === 0 ? (
                          <p className="text-[11px] leading-relaxed text-[#71717a]">
                            Belum ada efek di layer ini. Efek di bawah hanya memengaruhi layer{" "}
                            <span className="text-[#d4d4d8]">{layer.name}</span>.
                          </p>
                        ) : (
                          <div className="space-y-2">
                            {(layer.attached_effects ?? []).map((fx) => {
                              const fxDesc = state?.catalog.find((c) => c.id === fx.effect_id);
                              return (
                                <div
                                  key={fx.id}
                                  className="rounded-[7px] border border-[#23232a] bg-[#141418] p-2.5 space-y-2"
                                >
                                  <div className="flex items-center justify-between gap-1.5 border-b border-[#1f1f25] pb-1.5">
                                    <div className="flex min-w-0 items-center gap-1.5">
                                      <HugeiconsIcon
                                        icon={SparklesIcon}
                                        size={12}
                                        strokeWidth={1.8}
                                        className={fx.visible ? "text-[#fafafa]" : "text-[#52525b]"}
                                      />
                                      <span
                                        className={`truncate text-[11.5px] font-medium ${
                                          fx.visible ? "text-[#fafafa]" : "text-[#71717a] line-through"
                                        }`}
                                      >
                                        {fxDesc?.label ?? fx.name}
                                      </span>
                                    </div>
                                    <div className="flex shrink-0 items-center gap-0.5">
                                      <button
                                        type="button"
                                        title={fx.visible ? "Nonaktifkan efek" : "Aktifkan efek"}
                                        onClick={() => patchNode(fx.id, { visible: !fx.visible })}
                                        className="inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded text-[#8a8a93] hover:bg-[#22222a] hover:text-white"
                                      >
                                        <HugeiconsIcon
                                          icon={fx.visible ? ViewIcon : ViewOffIcon}
                                          size={12}
                                          strokeWidth={1.8}
                                        />
                                      </button>
                                      {onRemoveNodeById && (
                                        <button
                                          type="button"
                                          title="Hapus efek dari layer"
                                          onClick={() => onRemoveNodeById(fx.id)}
                                          className="inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded text-[#8a8a93] hover:bg-rose-500/15 hover:text-rose-400"
                                        >
                                          <HugeiconsIcon
                                            icon={Delete02Icon}
                                            size={12}
                                            strokeWidth={1.8}
                                          />
                                        </button>
                                      )}
                                    </div>
                                  </div>
                                  <EffectParamsEditor
                                    effectId={fx.effect_id}
                                    descriptor={fxDesc}
                                    params={(fx.effect_params ?? {}) as Record<string, unknown>}
                                    onChangeParam={(key, val) =>
                                      patchNode(fx.id, { effect_params: { [key]: val } })
                                    }
                                  />
                                </div>
                              );
                            })}
                          </div>
                        )}

                        {onAttachLayerEffect && (state?.catalog?.length ?? 0) > 0 && (
                          <div className="space-y-1.5 pt-1">
                            <span className="block text-[10.5px] font-medium text-[#71717a]">
                              Tambah ke Layer Ini
                            </span>
                            <div className="grid grid-cols-2 gap-1.5">
                              {(state?.catalog ?? []).map((fx) => (
                                <SubtleButton
                                  key={fx.id}
                                  onClick={() => onAttachLayerEffect(layer.id, fx.id, fx.label)}
                                  className="h-7 w-full justify-start gap-1.5 px-2 text-[11px]"
                                >
                                  <HugeiconsIcon
                                    icon={Add01Icon}
                                    size={11}
                                    strokeWidth={2}
                                    className="shrink-0 text-[#a1a1aa]"
                                  />
                                  <span className="truncate">{fx.label}</span>
                                </SubtleButton>
                              ))}
                            </div>
                          </div>
                        )}
                      </div>
                    </PanelSection>

                    {onAddNode && (
                      <PanelSection title="Adjustment Layer (Global)" defaultOpen={false}>
                        <div className="space-y-2">
                          <p className="text-[11px] leading-relaxed text-[#71717a]">
                            Tambahkan adjustment layer di root untuk memengaruhi seluruh layer di bawahnya.
                          </p>
                          <div className="grid grid-cols-2 gap-1.5">
                            {(state?.catalog?.length
                              ? state.catalog.map((fx) => ({
                                  kind: `effect:${fx.id}`,
                                  name: fx.label,
                                  label: fx.label,
                                }))
                              : []
                            ).map((fx) => (
                              <SubtleButton
                                key={fx.kind}
                                onClick={() => onAddNode(fx.kind, fx.name)}
                                className="h-7 w-full justify-start gap-1.5 px-2 text-[11px]"
                              >
                                <HugeiconsIcon
                                  icon={SparklesIcon}
                                  size={11}
                                  strokeWidth={1.8}
                                  className="shrink-0 text-[#a1a1aa]"
                                />
                                <span className="truncate">{fx.label}</span>
                              </SubtleButton>
                            ))}
                          </div>
                        </div>
                      </PanelSection>
                    )}
                  </>
                )}
              </div>
            )}

            {/* ==================== TAB: SUARA ==================== */}
            {activePanel === "audio" && (
              <div>
                {activeTab === "mixer" && (
                  <div>
                <PanelSection
                  title="Mixer Audio"
                  defaultOpen
                  headerRight={
                    <HugeiconsIcon
                      icon={layer.audio_muted ? VolumeMute02Icon : VolumeHighIcon}
                      size={13}
                      strokeWidth={1.8}
                      className={layer.audio_muted ? "text-rose-400" : "text-[#d4d4d8]"}
                    />
                  }
                >
                  <SwitchRow
                    label="Mute"
                    checked={Boolean(layer.audio_muted)}
                    onCheckedChange={(v) => patchNode(layer.id, { audio_muted: v })}
                  />

                  <StackedSliderRow
                    label="Volume"
                    value={Math.round((layer.audio_volume ?? 1) * 100)}
                    min={0}
                    max={200}
                    step={5}
                    suffix="%"
                    onChange={(pct) => patchNode(layer.id, { audio_volume: pct / 100 })}
                  />

                  <div className="space-y-1">
                    <div className="flex items-center justify-between text-[11px] text-[#8a8a93]">
                      <span>Stereo Pan</span>
                      <div className="flex items-center gap-1.5">
                        <span className="mono text-[#fafafa]">
                          {Math.abs(layer.audio_pan ?? 0) < 0.02
                            ? "Center"
                            : (layer.audio_pan ?? 0) < 0
                              ? `L ${Math.round(Math.abs(layer.audio_pan ?? 0) * 100)}%`
                              : `R ${Math.round((layer.audio_pan ?? 0) * 100)}%`}
                        </span>
                        {Math.abs(layer.audio_pan ?? 0) >= 0.02 && (
                          <button
                            type="button"
                            onClick={() => patchNode(layer.id, { audio_pan: 0 })}
                            className="cursor-pointer text-[10px] text-[#a1a1aa] hover:text-[#f4f4f5]"
                          >
                            0
                          </button>
                        )}
                      </div>
                    </div>
                    <RonaSlider
                      value={layer.audio_pan ?? 0}
                      min={-1}
                      max={1}
                      step={0.05}
                      onChange={(v) => patchNode(layer.id, { audio_pan: v })}
                    />
                  </div>
                </PanelSection>

                  </div>
                )}
                {activeTab === "fade" && (
                  <div>
                <PanelSection title="Amplop / Fade" defaultOpen>
                  <CompactNumberRow
                    label="Fade In"
                    value={Number((layer.audio_fade_in ?? 0).toFixed(2))}
                    min={0}
                    max={30}
                    step={0.1}
                    speed={0.1}
                    decimals={2}
                    unit="s"
                    onChange={(v) => patchNode(layer.id, { audio_fade_in: v })}
                  />
                  <CompactNumberRow
                    label="Fade Out"
                    value={Number((layer.audio_fade_out ?? 0).toFixed(2))}
                    min={0}
                    max={30}
                    step={0.1}
                    speed={0.1}
                    decimals={2}
                    unit="s"
                    onChange={(v) => patchNode(layer.id, { audio_fade_out: v })}
                  />
                </PanelSection>

                  </div>
                )}
                {activeTab === "fx" && (
                  <div>
                <PanelSection title="Efek Audio" defaultOpen>
                  <div className="space-y-2">
                    <div className="flex flex-wrap gap-1">
                      {(state?.audio_effects ?? []).map((fx) => (
                        <button
                          key={fx.id}
                          type="button"
                          onClick={() => onAttachLayerEffect?.(layer.id, fx.id, fx.label)}
                          className="cursor-pointer rounded-[4px] border border-[#23232a] bg-[#141418] px-2 py-1 text-[10.5px] text-[#d4d4d8] transition-colors hover:border-[#3f3f46] hover:bg-[#1e1e24] hover:text-white"
                        >
                          + {fx.label}
                        </button>
                      ))}
                    </div>

                    {(() => {
                      const audioCatalog = state?.audio_effects ?? [];
                      const audioIds = new Set(audioCatalog.map((d) => d.id));
                      const attachedAudio = (layer.attached_effects ?? []).filter(
                        (fx) => audioIds.has(fx.effect_id) || fx.effect_id.includes("audio/")
                      );
                      if (attachedAudio.length === 0) {
                        return (
                          <p className="text-[10.5px] text-[#71717a]">
                            Belum ada efek audio terpasang pada klip ini.
                          </p>
                        );
                      }
                      return (
                        <div className="space-y-2 pt-1">
                          {attachedAudio.map((fx) => {
                            const desc = audioCatalog.find((d) => d.id === fx.effect_id);
                            return (
                              <div
                                key={fx.id}
                                className="rounded-[6px] border border-[#202026] bg-[#121216] p-2"
                              >
                                <div className="mb-1.5 flex items-center justify-between">
                                  <span className="text-[11px] font-medium text-[#fafafa]">
                                    {desc?.label || fx.name}
                                  </span>
                                  <button
                                    type="button"
                                    onClick={() => onRemoveNodeById?.(fx.id)}
                                    className="cursor-pointer text-[10px] text-[#8a8a93] hover:text-rose-400"
                                  >
                                    Hapus
                                  </button>
                                </div>
                                <EffectParamsEditor
                                  effectId={fx.effect_id}
                                  descriptor={desc}
                                  params={fx.effect_params ?? {}}
                                  onPatch={(patch) => patchNode(fx.id, { effect_params: patch })}
                                />
                              </div>
                            );
                          })}
                        </div>
                      );
                    })()}
                  </div>
                </PanelSection>
                  </div>
                )}
              </div>
            )}

            {/* ==================== TAB: ANIMASI ==================== */}
            {activePanel === "animation" && (
              <div>
                {activeTab === "presets" && (
                  <div>
                {layer.kind !== "audio" && (
                  <div className="space-y-2.5 border-b border-[#1d1d23] py-2.5">
                    <div className="grid grid-cols-3 rounded-[6px] border border-[#23232a] bg-[#111115] p-0.5">
                      {(["in", "loop", "out"] as const).map((ph) => {
                        const active = animPhase === ph;
                        const label = ph === "in" ? "In" : ph === "loop" ? "Loop" : "Out";
                        return (
                          <button
                            key={ph}
                            type="button"
                            onClick={() => setAnimPhase(ph)}
                            className={`h-6 cursor-pointer rounded-[4px] text-[11px] font-medium transition-colors ${
                              active
                                ? "bg-[#24242d] text-[#fafafa]"
                                : "text-[#8a8a93] hover:text-[#e4e4e7]"
                            }`}
                          >
                            {label}
                          </button>
                        );
                      })}
                    </div>

                    <div className="flex items-center justify-between">
                      <span className="text-[11px] font-medium text-[#d4d4d8]">
                        {animPhase === "in"
                          ? "Preset Masuk (In)"
                          : animPhase === "loop"
                            ? "Preset Berulang (Loop)"
                            : "Preset Keluar (Out)"}
                      </span>
                      <button
                        type="button"
                        onClick={() => onApplyAnimationPreset?.(layer.id, null, "all")}
                        className="cursor-pointer rounded-[4px] border border-[#23232a] bg-[#16161b] px-2 py-0.5 text-[10px] text-[#a1a1aa] transition-colors hover:border-[#3f3f46] hover:text-white"
                      >
                        Reset Semua
                      </button>
                    </div>

                    {(() => {
                      const phasePresets = (state?.animations ?? []).filter(
                        (a) => a.phase === animPhase
                      );
                      const activePresetId =
                        animPhase === "in"
                          ? layer.anim_in ?? null
                          : animPhase === "loop"
                            ? layer.anim_loop ?? null
                            : layer.anim_out ?? null;
                      return (
                        <div className="grid grid-cols-2 gap-2">
                          <PreviewGridCard
                            label="Tidak Ada"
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
                      );
                    })()}
                  </div>
                )}

                <PanelSection title="Preset Gerak" defaultOpen>
                  <div className="grid grid-cols-2 gap-1.5">
                    {ANIM_PRESETS.map((p) => (
                      <SubtleButton
                        key={p.id}
                        onClick={() => patchNode(layer.id, { anim_preset: p.id })}
                        className="h-7 justify-center text-[11px]"
                      >
                        {p.label}
                      </SubtleButton>
                    ))}
                  </div>
                </PanelSection>
                  </div>
                )}
                {activeTab === "keyframes" && (
                  <div>
                {layer.kind !== "audio" && (
                  <PanelSection
                    title={`Keyframes (${kfs.length})`}
                    defaultOpen
                    headerRight={
                      onToggleKeyframe ? (
                        <button
                          type="button"
                          onClick={() => onToggleKeyframe(layer.id)}
                          className={`inline-flex cursor-pointer items-center gap-1 rounded-[4px] border px-1.5 py-0.5 text-[10px] font-medium transition-colors ${
                            hasKfHere
                              ? "border-[#fbbf24]/70 bg-[#fbbf24]/15 text-[#fbbf24]"
                              : "border-[#202026] bg-[#18181c] text-[#d4d4d8] hover:border-[#383845]"
                          }`}
                        >
                          <HugeiconsIcon
                            icon={hasKfHere ? KeyframeRemoveIcon : KeyframeAddIcon}
                            size={11}
                            strokeWidth={1.8}
                          />
                          {hasKfHere ? "Hapus" : "Tambah"}
                        </button>
                      ) : undefined
                    }
                  >
                    {activeKf && onSetKeyframeEasing ? (
                      <div className="space-y-2">
                        <div className="flex items-center justify-between text-[11px] text-[#8a8a93]">
                          <span className="flex items-center gap-1">
                            <HugeiconsIcon icon={EaseInOutIcon} size={12} strokeWidth={1.8} className="text-[#d4d4d8]" />
                            Kurva Easing
                          </span>
                          <span className="mono text-[#fbbf24]">@{activeKf.time.toFixed(2)}s</span>
                        </div>
                        <div className="grid grid-cols-3 gap-1">
                          {EASING_PRESETS.map((preset) => {
                            const isCur = activeKf.easing === preset.id;
                            return (
                              <button
                                key={preset.id}
                                type="button"
                                onClick={() => onSetKeyframeEasing(layer.id, activeKf.time, preset.id)}
                                className={`flex cursor-pointer flex-col items-center gap-0.5 rounded-[5px] border p-1.5 text-[9.5px] transition-colors ${
                                  isCur
                                    ? "border-white/30 bg-[#25252d] text-[#fafafa]"
                                    : "border-[#202026] bg-[#16161a] text-[#8a8a93] hover:border-[#383845] hover:text-[#fafafa]"
                                }`}
                              >
                                <svg width="16" height="16" viewBox="0 0 16 16">
                                  <path
                                    d={preset.path}
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth="1.6"
                                    strokeLinecap="round"
                                    strokeLinejoin="round"
                                  />
                                </svg>
                                <span className="truncate">{preset.label}</span>
                              </button>
                            );
                          })}
                        </div>
                        <CubicBezierEditor
                          points={activeKf.points ?? [0.42, 0, 0.58, 1]}
                          onCommit={([x1, y1, x2, y2]) =>
                            onSetKeyframeEasing(
                              layer.id,
                              activeKf.time,
                              `cubic_bezier(${x1},${y1},${x2},${y2})`
                            )
                          }
                        />
                      </div>
                    ) : (
                      <p className="text-[11px] text-[#8a8a93]">
                        Tambah keyframe di playhead untuk mengatur animasi &amp; kurva easing.
                      </p>
                    )}
                  </PanelSection>
                )}

                  </div>
                )}
              </div>
            )}

            {/* ==================== TAB: PROPERTI (METADATA + SCENE DOM SCRIPT) ==================== */}
            {activePanel === "properties" && (
              <div>
                {activeTab === "general" && (
                  <div>
                {/* 1. Identitas */}
                <PanelSection title="Identitas" defaultOpen>
                  <LabeledRow label="Nama Layer">
                    <div className="w-[156px]">
                      <Input
                        value={layer.name}
                        onChange={(e) => patchNode(layer.id, { name: e.target.value })}
                      />
                    </div>
                  </LabeledRow>
                </PanelSection>

                  </div>
                )}
                {activeTab === "inputs" && (
                  <div>
                {/* 3b. Kontrol Komposisi (Pre-Comp) */}
                {layer.kind === "composition" && (
                  <PanelSection title="Komposisi (Pre-Comp)" defaultOpen>
                    {(layer.composition_input_defs ?? []).map((def) => {
                      const kType = typeof def.kind === "string" ? def.kind : def.kind?.type ?? "text";
                      const curVal =
                        layer.composition_inputs && def.key in layer.composition_inputs
                          ? layer.composition_inputs[def.key]
                          : def.default_value;
                      if (kType === "color") {
                        return (
                          <ColorPickerRow
                            key={def.key}
                            label={def.label || def.key}
                            value={typeof curVal === "string" ? curVal : "#FFFFFF"}
                            onChange={(hex) =>
                              patchNode(layer.id, {
                                composition_inputs: { [def.key]: hex },
                              })
                            }
                          />
                        );
                      }
                      if (kType === "boolean") {
                        return (
                          <SwitchRow
                            key={def.key}
                            label={def.label || def.key}
                            checked={Boolean(curVal)}
                            onCheckedChange={(v) =>
                              patchNode(layer.id, {
                                composition_inputs: { [def.key]: v },
                              })
                            }
                          />
                        );
                      }
                      if (kType === "number") {
                        return (
                          <CompactNumberRow
                            key={def.key}
                            label={def.label || def.key}
                            value={typeof curVal === "number" ? curVal : 0}
                            step={0.1}
                            onChange={(v) =>
                              patchNode(layer.id, {
                                composition_inputs: { [def.key]: v },
                              })
                            }
                          />
                        );
                      }
                      return (
                        <LabeledRow key={def.key} label={def.label || def.key}>
                          <Input
                            value={typeof curVal === "string" ? curVal : String(curVal ?? "")}
                            onChange={(e) =>
                              patchNode(layer.id, {
                                composition_inputs: { [def.key]: e.target.value },
                              })
                            }
                          />
                        </LabeledRow>
                      );
                    })}

                    <StackedSliderRow
                      label="Kecepatan"
                      value={Number((layer.composition_speed ?? 1).toFixed(2))}
                      min={0.25}
                      max={4}
                      step={0.05}
                      suffix="x"
                      onChange={(v) => patchNode(layer.id, { composition_speed: v })}
                    />

                    <CompactNumberRow
                      label="Titik Masuk"
                      value={Number((layer.composition_in_point ?? 0).toFixed(2))}
                      min={0}
                      step={0.1}
                      unit="dtk"
                      onChange={(v) => patchNode(layer.id, { composition_in_point: v })}
                    />

                    <SwitchRow
                      label="Loop Animasi"
                      checked={Boolean(layer.composition_loop)}
                      onCheckedChange={(v) => patchNode(layer.id, { composition_loop: v })}
                    />
                  </PanelSection>
                )}

                  </div>
                )}
                {activeTab === "script" && (
                  <div>
                <PanelSection
                  title="Scene Script (DOM Tree)"
                  defaultOpen
                  headerRight={
                    <HugeiconsIcon icon={CodeIcon} size={12} strokeWidth={1.8} className="text-[#d4d4d8]" />
                  }
                >
                  <div className="flex flex-wrap gap-1">
                    {DOM_SCRIPT_SNIPPETS.map((sn) => (
                      <SubtleButton
                        key={sn.label}
                        onClick={() => {
                          const current = layer.script ?? "";
                          const nextVal = current.trim()
                            ? `${current.trimEnd()}\n\n${sn.code}`
                            : sn.code;
                          patchNode(layer.id, { script: nextVal });
                        }}
                        className="h-5 px-1.5 text-[10px]"
                      >
                        + {sn.label}
                      </SubtleButton>
                    ))}
                  </div>
                  <CodeScriptEditor
                    key={`script-${layer.id}`}
                    value={layer.script ?? ""}
                    layers={state?.layers ?? []}
                    onCommit={(nextVal: string) => patchNode(layer.id, { script: nextVal })}
                  />
                </PanelSection>
                  </div>
                )}
                {activeTab === "meta" && (
                  <div>
                <PanelSection title="Metadata Node" defaultOpen>
                  <div className="space-y-1 text-[11px]">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[#8a8a93]">ID</span>
                      <span className="mono truncate text-[#fafafa]">{layer.id}</span>
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[#8a8a93]">Tipe</span>
                      <span className="mono text-[#fafafa]">{layer.kind}</span>
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[#8a8a93]">Anak (Children)</span>
                      <span className="mono text-[#fafafa]">{layer.child_count}</span>
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[#8a8a93]">Status</span>
                      <span className="text-[#d4d4d8]">
                        {layer.visible ? "Terlihat" : "Tersembunyi"} · {layer.locked ? "Terkunci" : "Bebas"}
                      </span>
                    </div>
                  </div>
                </PanelSection>

                  </div>
                )}
              </div>
            )}
          </PanelContent>
        </div>
      )}
        </Panel>
      )}
      <InspectorRail
        activePanel={drawerOpen ? activePanel : null}
        layer={layer}
        context={inspectorCtx}
        onSelectPanel={handleSelectRailPanel}
      />
    </div>
  );
}
