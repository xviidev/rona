import { useEffect, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  CodeIcon,
  Delete02Icon,
  LockIcon,
  SquareUnlock01Icon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { CurvePanel } from "@/features/inspector/CurvePanel";
import { CodeScriptEditor } from "@/components/CodeScriptEditor";
import { InspectorRail } from "@/features/inspector/InspectorRail";
import { TextInspectorPane } from "@/features/inspector/TextInspectorPane";
import { TransformPane } from "@/features/inspector/panes/TransformPane";
import { MaskWarpPane } from "@/features/inspector/panes/MaskWarpPane";
import { AudioPane } from "@/features/inspector/panes/AudioPane";
import { AnimationPane } from "@/features/inspector/panes/AnimationPane";
import { EffectsPane } from "@/features/inspector/panes/EffectsPane";
import { ShapePane } from "@/features/inspector/panes/ShapePane";
import { ColorStylePane } from "@/features/inspector/panes/ColorStylePane";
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
  InspectorRow,
  SectionResetButton,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import {
  Button,
  IconButton,
  PillToggle,
  SubtleButton,
} from "@/components/ui/button";
import { Tooltip } from "@/components/ui/tooltip";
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
import { StackedSliderRow } from "@/components/ui/slider";
import { RonaSwitch, SwitchRow } from "@/components/ui/switch";
import {
  findLayerWithAbsStart,
  type HandleMirroring,
  type LayerSummary,
  type StudioState,
} from "@/lib/rona-types";

export type StudioMode = "reel" | "forma";

interface InspectorPanelProps {
  mode: StudioMode;
  state: StudioState | null;
  curveMode?: boolean;
  transitionBoundary?: {
    clipAId: string;
    clipBId: string;
    cutTime: number;
  } | null;
  onApplyBoundaryTransition?: (transitionId: string) => void;
  onCloseTransitionBoundary?: () => void;
  onUpdateNode: (
    nodeId: string,
    patch: Record<string, unknown>,
  ) => void | Promise<void>;
  onUpdateScene?: (patch: Record<string, unknown>) => void | Promise<void>;
  onAddNode?: (kind: string, name?: string | null) => void;
  onSetTiming: (nodeId: string, start: number, duration: number | null) => void;
  onSeek?: (time: number) => void;
  onToggleKeyframe?: (nodeId: string) => void;
  onTogglePropKeyframe?: (nodeId: string, prop: string, value?: number) => void;
  onSetKeyframeEasing?: (nodeId: string, time: number, easing: string) => void;
  onAttachLayerEffect?: (
    parentId: string,
    effectId: string,
    name?: string | null,
  ) => void;
  onRemoveNodeById?: (nodeId: string) => void;
  onApplyAnimationPreset?: (
    nodeId: string,
    presetId: string | null,
    phase?: "in" | "loop" | "out" | "all",
  ) => void;
  onExitCurveMode?: () => void;
  onEnterVectorEdit?: (nodeId: string) => void;
  onEnterCropEdit?: (nodeId: string) => void;
  onApplyCropEdit?: () => void;
  onSetSelectedVertexRadius?: (radius: number) => void;
  onSetSelectedVertexMirroring?: (mirroring: HandleMirroring) => void;
  onBooleanOp?: (op: BooleanOp) => void;
  onStartShapeBuilder?: () => void;
}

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
  onEnterVectorEdit,
  onEnterCropEdit,
  onApplyCropEdit,
  onSetSelectedVertexRadius,
  onSetSelectedVertexMirroring,
  onBooleanOp,
  onStartShapeBuilder,
}: InspectorPanelProps) {
  const selectedIds = state?.selected ?? [];
  const selectedInfo =
    selectedIds.length === 1 && state
      ? findLayerWithAbsStart(state.layers, selectedIds[0])
      : undefined;
  const rawLayer: LayerSummary | undefined = selectedInfo?.layer;

  const [draft, setDraft] = useState<Record<string, unknown>>({});
  const draftSeqRef = useRef(0);
  const [activePanel, setActivePanel] =
    useState<InspectorRailPanelId>("transform");
  const [activeTab, setActiveTab] = useState<string>("geometry");
  const [drawerOpen, setDrawerOpen] = useState<boolean>(true);
  const lastLayerIdRef = useRef<string | undefined>(undefined);
  const [transitionCurveOpen, setTransitionCurveOpen] =
    useState<boolean>(false);
  const [newInputKey, setNewInputKey] = useState("");
  const [newInputLabel, setNewInputLabel] = useState("");
  const [newInputKind, setNewInputKind] = useState("text");

  useEffect(() => {
    setDraft({});
  }, [rawLayer?.id]);

  const layer: LayerSummary | undefined = rawLayer
    ? {
        ...rawLayer,
        ...(draft as Partial<LayerSummary>),
        effect_params:
          draft.effect_params && typeof draft.effect_params === "object"
            ? {
                ...(rawLayer.effect_params ?? {}),
                ...(draft.effect_params as Record<string, unknown>),
              }
            : rawLayer.effect_params,
      }
    : undefined;

  const inspectorCtx: InspectorContext = useMemo(
    () => ({
      mode,
      curveMode: Boolean(curveMode || transitionCurveOpen),
      hasTransitionBoundary: Boolean(transitionBoundary),
    }),
    [mode, curveMode, transitionCurveOpen, transitionBoundary],
  );

  const resolvedPanel: InspectorRailPanelId = useMemo(() => {
    if (getPanelAvailability(activePanel, layer, inspectorCtx).enabled) {
      return activePanel;
    }
    return getAutoFocusTarget(layer, activePanel, activeTab, inspectorCtx, true)
      .panel;
  }, [activePanel, activeTab, layer, inspectorCtx]);

  const activePanelDef = useMemo(
    () => getPanelDef(resolvedPanel),
    [resolvedPanel],
  );

  const visibleTabs = useMemo(
    () =>
      activePanelDef.tabs.filter(
        (t) =>
          getTabAvailability(resolvedPanel, t.id, layer, inspectorCtx).enabled,
      ),
    [activePanelDef, resolvedPanel, layer, inspectorCtx],
  );

  const resolvedTab: string = useMemo(() => {
    if (visibleTabs.some((t) => t.id === activeTab)) {
      return activeTab;
    }
    return (
      visibleTabs[0]?.id ?? firstEnabledTab(resolvedPanel, layer, inspectorCtx)
    );
  }, [visibleTabs, activeTab, resolvedPanel, layer, inspectorCtx]);

  useEffect(() => {
    const nodeChanged = lastLayerIdRef.current !== layer?.id;
    lastLayerIdRef.current = layer?.id;
    const target = getAutoFocusTarget(
      layer,
      activePanel,
      activeTab,
      inspectorCtx,
      nodeChanged,
    );
    if (target.panel !== activePanel) {
      setActivePanel(target.panel);
    }
    if (target.tab !== activeTab) {
      setActiveTab(target.tab);
    }
    if (curveMode || transitionBoundary) {
      setDrawerOpen(true);
    }
  }, [
    layer?.id,
    layer?.kind,
    layer?.effect_id,
    layer?.text != null,
    mode,
    curveMode,
    transitionCurveOpen,
    Boolean(transitionBoundary),
  ]);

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

  const curTime = state?.clock.time ?? 0;
  const absStart = selectedInfo?.absStart ?? 0;
  const localT = Math.max(0, curTime - absStart);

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
  const activeKfForCurve =
    (curveLayer ?? layer)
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
    const keepCurrent = getTabAvailability(
      panelId,
      resolvedTab,
      layer,
      inspectorCtx,
    ).enabled;
    setActiveTab(
      keepCurrent ? resolvedTab : firstEnabledTab(panelId, layer, inspectorCtx),
    );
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
                    title={layer.visible ? "Hide layer" : "Show layer"}
                    onClick={() =>
                      patchNode(layer.id, { visible: !layer.visible })
                    }
                  >
                    <HugeiconsIcon
                      icon={layer.visible ? ViewIcon : ViewOffIcon}
                      size={13}
                      strokeWidth={1.8}
                    />
                  </IconButton>
                  <IconButton
                    title={layer.locked ? "Unlock layer" : "Lock layer"}
                    onClick={() =>
                      patchNode(layer.id, { locked: !layer.locked })
                    }
                  >
                    <HugeiconsIcon
                      icon={layer.locked ? LockIcon : SquareUnlock01Icon}
                      size={13}
                      strokeWidth={1.8}
                    />
                  </IconButton>
                </>
              )}
              <span className="truncate rounded-[4px] border border-[#202026] bg-[#18181c] px-1.5 py-0.5 text-[10px] font-normal text-[#8a8a93]">
                {layer?.kind ??
                  (selectedIds.length > 1
                    ? `${selectedIds.length} selected`
                    : "—")}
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
                {selectedIds.length > 1 &&
                  (() => {
                    const SHAPE_KINDS = new Set([
                      "rect",
                      "ellipse",
                      "polygon",
                      "star",
                      "line",
                      "path",
                    ]);
                    const selectedShapeCount = state
                      ? selectedIds.filter((id) => {
                          const hit = findLayerWithAbsStart(state.layers, id);
                          return hit
                            ? SHAPE_KINDS.has(
                                (hit.layer.kind || "").toLowerCase(),
                              )
                            : false;
                        }).length
                      : 0;
                    return (
                      <div className="space-y-3">
                        {selectedShapeCount >= 2 && onBooleanOp && (
                          <PanelGroup title="Boolean">
                            <div className="grid grid-cols-2 gap-1.5">
                              {(
                                [
                                  [
                                    "unite",
                                    "Unite",
                                    "Merge all selected shapes into one",
                                  ],
                                  [
                                    "subtract",
                                    "Subtract",
                                    "Subtract front shapes from the back shape",
                                  ],
                                  [
                                    "intersect",
                                    "Intersect",
                                    "Keep only the overlapping area",
                                  ],
                                  [
                                    "exclude",
                                    "Exclude",
                                    "Punch out overlapping regions (XOR)",
                                  ],
                                  [
                                    "divide",
                                    "Divide",
                                    "Split all overlapping regions into separate paths",
                                  ],
                                ] as const
                              ).map(([opId, label, tip]) => (
                                <Tooltip key={opId} label={tip}>
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    onClick={() => onBooleanOp(opId)}
                                    className={`h-7 justify-center border border-[#24242c] bg-[#141418] px-2 text-[11px] text-zinc-200 hover:border-zinc-500 hover:bg-[#1c1c22] hover:text-white ${opId === "divide" ? "col-span-2" : ""}`}
                                  >
                                    {label}
                                  </Button>
                                </Tooltip>
                              ))}
                            </div>
                            {onStartShapeBuilder && (
                              <Tooltip
                                label="Drag across regions to merge, Alt+Click to remove"
                                shortcut="Shift+M"
                              >
                                <Button
                                  size="sm"
                                  variant={
                                    state?.overlay?.shape_builder
                                      ? "primary"
                                      : "ghost"
                                  }
                                  onClick={onStartShapeBuilder}
                                  className="mt-1.5 h-7 w-full justify-center border border-[#24242c] bg-[#141418] px-2 text-[11px] text-zinc-100 hover:border-zinc-500 hover:bg-[#1c1c22] hover:text-white"
                                >
                                  Shape Builder
                                </Button>
                              </Tooltip>
                            )}
                          </PanelGroup>
                        )}
                        <PanelEmptyState
                          title={`${selectedIds.length} layers selected`}
                          subtitle="Move, resize, or scale (K) together with the gizmo, or press Ctrl+G to Group."
                        />
                      </div>
                    );
                  })()}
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
                {selectedIds.length === 0 && resolvedPanel === "color" && (
                  <ColorStylePane
                    activeTab={resolvedTab}
                    state={state}
                    onPatchNode={patchNode}
                    onUpdateNodeDirect={onUpdateNode}
                    onUpdateScene={onUpdateScene}
                    onAttachLayerEffect={onAttachLayerEffect}
                    onRemoveNodeById={onRemoveNodeById}
                  />
                )}
                {selectedIds.length === 0 &&
                  resolvedPanel === "properties" &&
                  state &&
                  onUpdateScene && (
                    <div className="space-y-2">
                      <PanelSection title="Input Template" defaultOpen>
                        {(state.scene.inputs ?? []).length === 0 ? (
                          <p className="text-[11px] text-[#71717a]">
                            Belum ada input dinamis. Tambahkan input untuk
                            binding teks `${"{key}"}` atau warna.
                          </p>
                        ) : (
                          <div className="space-y-1.5">
                            {(state.scene.inputs ?? []).map((inp) => {
                              const kType =
                                typeof inp.kind === "string"
                                  ? inp.kind
                                  : (inp.kind?.type ?? "text");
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
                                    onClick={() =>
                                      onUpdateScene({
                                        remove_input_key: inp.key,
                                      })
                                    }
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
                                const k = newInputKey
                                  .trim()
                                  .replace(/\s+/g, "_");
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
                    onEnterVectorEdit={onEnterVectorEdit}
                    onSetSelectedVertexRadius={onSetSelectedVertexRadius}
                    onSetSelectedVertexMirroring={onSetSelectedVertexMirroring}
                  />
                )}

                {/* ==================== PANEL: MASK & CROP ==================== */}
                {resolvedPanel === "mask_warp" && (
                  <MaskWarpPane
                    activeTab={resolvedTab}
                    layer={layer}
                    state={state}
                    onPatchNode={patchNode}
                    onEnterCropEdit={onEnterCropEdit}
                    onApplyCropEdit={onApplyCropEdit}
                  />
                )}

                {/* ==================== PANEL: COLOR ==================== */}
                {resolvedPanel === "color" && (
                  <ColorStylePane
                    activeTab={resolvedTab}
                    layer={layer}
                    state={state}
                    onPatchNode={patchNode}
                    onUpdateNodeDirect={onUpdateNode}
                    onUpdateScene={onUpdateScene}
                    onAttachLayerEffect={onAttachLayerEffect}
                    onRemoveNodeById={onRemoveNodeById}
                  />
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
                          ? (trLayer.transition_easing_points ?? null)
                          : (activeKfForCurve?.points ?? null)
                      }
                      onSelectEasing={(ease) => {
                        const target = curveLayer ?? layer;
                        if (trLayer) {
                          patchNode(trLayer.id, { transition_easing: ease });
                        } else if (activeKfForCurve && onSetKeyframeEasing) {
                          onSetKeyframeEasing(
                            target.id,
                            activeKfForCurve.time,
                            ease,
                          );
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
                        disabled={
                          (layer.media_speed ?? layer.video_speed ?? 1) === 1
                        }
                        onClick={() => patchNode(layer.id, { speed: 1 })}
                      />
                    }
                  >
                    <div className="space-y-3 py-1">
                      <SliderWithBadge
                        label="Kecepatan"
                        value={Number(
                          (
                            (layer.media_speed ?? layer.video_speed ?? 1) * 100
                          ).toFixed(0),
                        )}
                        min={10}
                        max={400}
                        step={5}
                        unit="%"
                        onChange={(pct) =>
                          patchNode(layer.id, {
                            speed: Number((pct / 100).toFixed(2)),
                          })
                        }
                      />
                      {layer.kind === "video" && (
                        <InspectorRow label="Putar Terbalik">
                          <RonaSwitch
                            checked={Boolean(layer.video_reversed)}
                            onCheckedChange={(v) =>
                              patchNode(layer.id, { reversed: v })
                            }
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

                {/* ==================== PANEL 6: EFFECTS ==================== */}
                {resolvedPanel === "effects" && (
                  <EffectsPane
                    activeTab={resolvedTab}
                    layer={layer}
                    trLayer={trLayer}
                    state={state}
                    onPatchNode={patchNode}
                    onAddNode={onAddNode}
                    onAttachLayerEffect={onAttachLayerEffect}
                    onRemoveNodeById={onRemoveNodeById}
                    onApplyBoundaryTransition={onApplyBoundaryTransition}
                    onCloseTransitionBoundary={onCloseTransitionBoundary}
                    onOpenTransitionCurve={() => {
                      setTransitionCurveOpen(true);
                      setActivePanel("curve");
                      setActiveTab("easing");
                    }}
                  />
                )}

                {/* ==================== PANEL: AUDIO ==================== */}
                {resolvedPanel === "audio" && (
                  <AudioPane
                    activeTab={resolvedTab}
                    layer={layer}
                    state={state}
                    onPatchNode={patchNode}
                    onAttachLayerEffect={onAttachLayerEffect}
                    onRemoveNodeById={onRemoveNodeById}
                  />
                )}

                {/* ==================== PANEL: ANIMATION ==================== */}
                {resolvedPanel === "animation" && (
                  <AnimationPane
                    activeTab={resolvedTab}
                    layer={layer}
                    state={state}
                    absStart={absStart}
                    localTime={localT}
                    onPatchNode={patchNode}
                    onApplyAnimationPreset={onApplyAnimationPreset}
                    onToggleKeyframe={onToggleKeyframe}
                    onSetKeyframeEasing={onSetKeyframeEasing}
                    onSeek={onSeek}
                  />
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
                                onChange={(e) =>
                                  patchNode(layer.id, { name: e.target.value })
                                }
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
                          <PanelSection
                            title="Komposisi (Pre-Comp)"
                            defaultOpen
                          >
                            {(layer.composition_input_defs ?? []).map((def) => {
                              const kType =
                                typeof def.kind === "string"
                                  ? def.kind
                                  : (def.kind?.type ?? "text");
                              const curVal =
                                layer.composition_inputs &&
                                def.key in layer.composition_inputs
                                  ? layer.composition_inputs[def.key]
                                  : def.default_value;
                              if (kType === "color") {
                                return (
                                  <ColorPickerRow
                                    key={def.key}
                                    label={def.label || def.key}
                                    value={
                                      typeof curVal === "string"
                                        ? curVal
                                        : "#FFFFFF"
                                    }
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
                                    value={
                                      typeof curVal === "number" ? curVal : 0
                                    }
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
                                <LabeledRow
                                  key={def.key}
                                  label={def.label || def.key}
                                >
                                  <Input
                                    value={
                                      typeof curVal === "string"
                                        ? curVal
                                        : String(curVal ?? "")
                                    }
                                    onChange={(e) =>
                                      patchNode(layer.id, {
                                        composition_inputs: {
                                          [def.key]: e.target.value,
                                        },
                                      })
                                    }
                                  />
                                </LabeledRow>
                              );
                            })}

                            <StackedSliderRow
                              label="Kecepatan"
                              value={Number(
                                (layer.composition_speed ?? 1).toFixed(2),
                              )}
                              min={0.25}
                              max={4}
                              step={0.05}
                              suffix="x"
                              onChange={(v) =>
                                patchNode(layer.id, { composition_speed: v })
                              }
                            />

                            <CompactNumberRow
                              label="Titik Masuk"
                              value={Number(
                                (layer.composition_in_point ?? 0).toFixed(2),
                              )}
                              min={0}
                              step={0.1}
                              unit="dtk"
                              onChange={(v) =>
                                patchNode(layer.id, { composition_in_point: v })
                              }
                            />

                            <SwitchRow
                              label="Loop Animasi"
                              checked={Boolean(layer.composition_loop)}
                              onCheckedChange={(v) =>
                                patchNode(layer.id, { composition_loop: v })
                              }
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
                            <HugeiconsIcon
                              icon={CodeIcon}
                              size={12}
                              strokeWidth={1.8}
                              className="text-[#d4d4d8]"
                            />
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
                            onCommit={(nextVal: string) =>
                              patchNode(layer.id, { script: nextVal })
                            }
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
                              <span className="mono truncate text-[#fafafa]">
                                {layer.id}
                              </span>
                            </div>
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-[#8a8a93]">Tipe</span>
                              <span className="mono text-[#fafafa]">
                                {layer.kind}
                              </span>
                            </div>
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-[#8a8a93]">
                                Anak (Children)
                              </span>
                              <span className="mono text-[#fafafa]">
                                {layer.child_count}
                              </span>
                            </div>
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-[#8a8a93]">Status</span>
                              <span className="text-[#d4d4d8]">
                                {layer.visible ? "Terlihat" : "Tersembunyi"} ·{" "}
                                {layer.locked ? "Terkunci" : "Bebas"}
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
