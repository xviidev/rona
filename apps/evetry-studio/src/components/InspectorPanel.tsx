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
import { TransformPane } from "@/features/inspector/panes/TransformPane";
import { ShapePane } from "@/features/inspector/panes/ShapePane";
import {
  firstEnabledTab,
  getAutoFocusTarget,
  getPanelAvailability,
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
import { Button, IconButton, PillToggle, SubtleButton } from "@/components/ui/button";
import { RonaCheckbox } from "@/components/ui/checkbox";
import { ColorPickerRow } from "@/components/ui/color-picker";
import {
  CompactNumberRow,
  Input,
  LabeledRow,
  SegmentedGroup,
} from "@/components/ui/input";
import {
  Panel,
  PanelContent,
  PanelEmptyState,
  PanelGroup,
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
  const [warpPreset, setWarpPreset] = useState<string>("none");
  const [warpBend, setWarpBend] = useState(0.5);
  const [warpH, setWarpH] = useState(0.0);
  const [warpV, setWarpV] = useState(0.0);
  const [transitionCurveOpen, setTransitionCurveOpen] = useState<boolean>(false);
  const [animPhase, setAnimPhase] = useState<"in" | "loop" | "out">("in");
  const [newInputKey, setNewInputKey] = useState("");
  const [newInputLabel, setNewInputLabel] = useState("");
  const [newInputKind, setNewInputKind] = useState("text");
  const [hoveredAnimId, setHoveredAnimId] = useState<string | null>(null);
  const [hoveredEffectId, setHoveredEffectId] = useState<string | null>(null);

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

  const resolvedPanel: InspectorRailPanelId = useMemo(() => {
    if (getPanelAvailability(activePanel, layer, inspectorCtx).enabled) {
      return activePanel;
    }
    return getAutoFocusTarget(layer, activePanel, activeTab, inspectorCtx, true).panel;
  }, [activePanel, activeTab, layer, inspectorCtx]);

  const activePanelDef = useMemo(() => getPanelDef(resolvedPanel), [resolvedPanel]);

  const visibleTabs = useMemo(
    () =>
      activePanelDef.tabs.filter(
        (t) => getTabAvailability(resolvedPanel, t.id, layer, inspectorCtx).enabled
      ),
    [activePanelDef, resolvedPanel, layer, inspectorCtx]
  );

  const resolvedTab: string = useMemo(() => {
    if (visibleTabs.some((t) => t.id === activeTab)) {
      return activeTab;
    }
    return visibleTabs[0]?.id ?? firstEnabledTab(resolvedPanel, layer, inspectorCtx);
  }, [visibleTabs, activeTab, resolvedPanel, layer, inspectorCtx]);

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
    if (drawerOpen && resolvedPanel === panelId) {
      setDrawerOpen(false);
      return;
    }
    setDrawerOpen(true);
    setActivePanel(panelId);
    const keepCurrent = getTabAvailability(panelId, resolvedTab, layer, inspectorCtx).enabled;
    setActiveTab(keepCurrent ? resolvedTab : firstEnabledTab(panelId, layer, inspectorCtx));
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
              <IconButton
                title={layer.visible ? "Sembunyikan layer" : "Tampilkan layer"}
                onClick={() => patchNode(layer.id, { visible: !layer.visible })}
              >
                <HugeiconsIcon icon={layer.visible ? ViewIcon : ViewOffIcon} size={13} strokeWidth={1.8} />
              </IconButton>
              <IconButton
                title={layer.locked ? "Buka kunci layer" : "Kunci layer"}
                onClick={() => patchNode(layer.id, { locked: !layer.locked })}
              >
                <HugeiconsIcon icon={layer.locked ? LockIcon : SquareUnlock01Icon} size={13} strokeWidth={1.8} />
              </IconButton>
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
          {visibleTabs.length > 0 && (
            <PanelTabs>
              {visibleTabs.map((tab) => (
                <PanelTab
                  key={`canvas-${resolvedPanel}-${tab.id}`}
                  label={tab.label}
                  active={resolvedTab === tab.id}
                  onClick={() => setActiveTab(tab.id)}
                />
              ))}
            </PanelTabs>
          )}
          <PanelContent>
            {selectedIds.length > 1 && (
              <PanelEmptyState
                title={`${selectedIds.length} layer terpilih`}
                subtitle="Geser, resize, atau skala (K) bersama lewat gizmo, atau tekan Ctrl+G untuk Group."
              />
            )}
            {selectedIds.length === 0 && resolvedPanel === "transform" && (
              <TransformPane
                mode={mode}
                activeTab={resolvedTab}
                state={state}
                absStart={0}
                onPatchNode={patchNode}
                onUpdateScene={onUpdateScene}
                onSetTiming={onSetTiming}
              />
            )}
            {selectedIds.length === 0 && resolvedPanel === "color" && resolvedTab === "fill" && state && onUpdateScene && (
              <PanelGroup title="Latar Belakang Kanvas">
                <div className="space-y-3 py-1">
                  <InspectorRow label="Warna Kanvas">
                    <ColorPill
                      value={state.scene.bg_hex || "#0C0C0F"}
                      onChange={(hex) => onUpdateScene({ bg_hex: hex })}
                    />
                  </InspectorRow>
                </div>
              </PanelGroup>
            )}
          {selectedIds.length === 0 && resolvedPanel === "properties" && state && onUpdateScene && (
            <div className="space-y-2">
              <PanelSection title="Input Template" defaultOpen>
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
          {/* Tab Strip kontekstual: hanya tampilkan tab aktif & otomatis pilih tab pertama */}
          {visibleTabs.length > 0 && (
            <PanelTabs>
              {visibleTabs.map((tab) => (
                <PanelTab
                  key={`${resolvedPanel}-${tab.id}`}
                  label={tab.label}
                  active={resolvedTab === tab.id}
                  onClick={() => setActiveTab(tab.id)}
                />
              ))}
            </PanelTabs>
          )}

          {/* Scrollable Tab Body dengan PanelSection flat collapsible */}
          <PanelContent innerClassName="space-y-0 px-[12px] pt-[2px] pb-4">
            {/* ==================== PANEL: TEKS ==================== */}
            {resolvedPanel === "text" && (
              <TextInspectorPane
                activeTab={resolvedTab}
                layer={layer}
                subtitlePresets={state?.subtitle_presets}
                onPatch={patchNode}
              />
            )}

            {/* ==================== PANEL: BENTUK ==================== */}
            {resolvedPanel === "shape" && (
              <ShapePane
                activeTab={resolvedTab}
                layer={layer}
                state={state}
                onPatchNode={patchNode}
              />
            )}

            {/* ==================== PANEL: MASK & WARP ==================== */}
            {resolvedPanel === "mask_warp" && resolvedTab === "crop" && (
              <PanelGroup title="Crop Media">
                <PanelEmptyState
                  title="Crop tepi media"
                  subtitle="Gunakan tab Masking untuk pemotongan bentuk bebas atau tab Warp untuk deformasi mesh."
                />
              </PanelGroup>
            )}
            {resolvedPanel === "mask_warp" && resolvedTab === "mask" && renderMaskSection(layer)}
            {resolvedPanel === "mask_warp" && resolvedTab === "warp" && renderWarpSection(layer)}

            {/* ==================== PANEL: WARNA & GAYA ==================== */}
            {resolvedPanel === "color" && resolvedTab === "fill" && (
              <PanelGroup
                title="Warna & Isi"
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
              </PanelGroup>
            )}

            {resolvedPanel === "color" && resolvedTab === "stroke_shadow" && (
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

            {resolvedPanel === "color" && resolvedTab === "blend" && (
              <PanelGroup
                title="Campuran & Opasitas"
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
              </PanelGroup>
            )}

            {resolvedPanel === "color" && resolvedTab === "adjust" && (
              <PanelGroup title="Koreksi Warna">
                <PanelEmptyState
                  title="Koreksi Warna & LUT"
                  subtitle="Tambahkan efek koreksi warna (Exposure, Contrast, Saturation, LUT) dari panel Efek → Tumpukan untuk mengatur grading secara non-destruktif."
                />
              </PanelGroup>
            )}

            {/* ==================== PANEL: KURVA ==================== */}
            {resolvedPanel === "curve" && resolvedTab === "easing" && (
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

            {resolvedPanel === "curve" && resolvedTab === "speed" && (
              <PanelGroup
                title="Kecepatan Klip"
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
              </PanelGroup>
            )}

            {resolvedPanel === "curve" && resolvedTab === "loop" && (
              <PanelGroup title="Pengulangan Animasi">
                <PanelEmptyState
                  title="Looping Track Keyframe"
                  subtitle="Track keyframe aktif akan mengikuti pengaturan pengulangan dari preset Loop atau keyframe timeline."
                />
              </PanelGroup>
            )}

            {/* ==================== PANEL: TRANSFORM ==================== */}
            {/* ==================== PANEL: TRANSFORM ==================== */}
            {resolvedPanel === "transform" && (
              <TransformPane
                mode={mode}
                activeTab={resolvedTab}
                layer={layer}
                state={state}
                absStart={absStart}
                onPatchNode={patchNode}
                onUpdateScene={onUpdateScene}
                onSetTiming={onSetTiming}
                onSeek={onSeek}
                onTogglePropKeyframe={onTogglePropKeyframe}
              />
            )}

            {/* ==================== TAB: EFEK (PER-LAYER + GLOBAL + MASK + WARP) ==================== */}
            {resolvedPanel === "effects" && resolvedTab === "transition" && (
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
            {resolvedPanel === "effects" && resolvedTab === "params" && (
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

            {resolvedPanel === "effects" && resolvedTab === "stack" && (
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
                            <div className="grid grid-cols-2 gap-2">
                              {(state?.catalog ?? []).map((fx) => (
                                <PreviewGridCard
                                  key={fx.id}
                                  label={fx.label}
                                  onHoverChange={(h) => setHoveredEffectId(h ? fx.id : null)}
                                  onPress={() => onAttachLayerEffect(layer.id, fx.id, fx.label)}
                                  preview={
                                    <GpuPackagePreview
                                      kind="effect"
                                      id={fx.id}
                                      hovered={hoveredEffectId === fx.id}
                                    />
                                  }
                                />
                              ))}
                            </div>
                          </div>
                        )}
                      </div>
                    </PanelSection>

                    {onAddNode && (
                      <PanelSection title="Adjustment Layer (Global)" defaultOpen>
                        <div className="space-y-2">
                          <p className="text-[11px] leading-relaxed text-[#71717a]">
                            Tambahkan adjustment layer di root untuk memengaruhi seluruh layer di bawahnya.
                          </p>
                          <div className="grid grid-cols-2 gap-2">
                            {(state?.catalog ?? []).map((fx) => (
                              <PreviewGridCard
                                key={`adj-${fx.id}`}
                                label={fx.label}
                                onHoverChange={(h) => setHoveredEffectId(h ? `adj-${fx.id}` : null)}
                                onPress={() => onAddNode(`effect:${fx.id}`, fx.label)}
                                preview={
                                  <GpuPackagePreview
                                    kind="effect"
                                    id={fx.id}
                                    hovered={hoveredEffectId === `adj-${fx.id}`}
                                  />
                                }
                              />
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
            {resolvedPanel === "audio" && (
              <div>
                {resolvedTab === "mixer" && (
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
                {resolvedTab === "fade" && (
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
                {resolvedTab === "fx" && (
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
            {resolvedPanel === "animation" && (
              <div>
                {resolvedTab === "presets" && (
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
                {resolvedTab === "keyframes" && (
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
            {resolvedPanel === "properties" && (
              <div>
                {resolvedTab === "general" && (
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
                {resolvedTab === "inputs" && (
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
                {resolvedTab === "script" && (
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
                {resolvedTab === "meta" && (
                  <div>
                <PanelGroup title="Metadata Node">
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
                </PanelGroup>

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
        activePanel={drawerOpen ? resolvedPanel : null}
        layer={layer}
        context={inspectorCtx}
        onSelectPanel={handleSelectRailPanel}
      />
    </div>
  );
}
