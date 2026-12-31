import {
  Icon,
  HiddenIcon,
  LockIcon,
  UnlockIcon,
  VisibleIcon,
} from "@/components/icons";
import { useEffect, useMemo, useRef, useState } from "react";
import { InspectorRail } from "@/features/inspector/InspectorRail";
import { TextInspectorPane } from "@/features/inspector/TextInspectorPane";
import { TransformPane } from "@/features/inspector/panes/TransformPane";
import { MaskWarpPane } from "@/features/inspector/panes/MaskWarpPane";
import {
  TrackPane,
  type MotionTrackMode,
  type MotionTrackSummary,
  type TrackApplyOptions,
  type TrackDirection,
} from "@/features/inspector/panes/TrackPane";
import { AudioPane } from "@/features/inspector/panes/AudioPane";
import { AnimationPane } from "@/features/inspector/panes/AnimationPane";
import { CurvePane } from "@/features/inspector/panes/CurvePane";
import { EffectsPane } from "@/features/inspector/panes/EffectsPane";
import { PropertiesPane } from "@/features/inspector/panes/PropertiesPane";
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
import { Button, IconButton } from "@/components/ui/button";
import { Tooltip } from "@/components/ui/tooltip";
import {
  Panel,
  PanelContent,
  PanelEmptyState,
  PanelGroup,
  PanelTab,
  PanelTabs,
} from "@/components/ui/panel";
import {
  findLayerWithAbsStart,
  type BooleanOp,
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
  onApplyBoundaryTransition?: (
    transitionId: string,
    overridePair?: { clipAId: string; clipBId: string }
  ) => void;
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
  aiOpen?: boolean;
  onToggleAi?: () => void;
  isMobile?: boolean;
  showMobileRail?: boolean;
  onBackToLeftDock?: () => void;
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
  onEnterVectorEdit,
  onEnterCropEdit,
  onApplyCropEdit,
  onSetSelectedVertexRadius,
  onSetSelectedVertexMirroring,
  onBooleanOp,
  onStartShapeBuilder,
  tracks,
  activeTrackId,
  isTracking,
  onSelectTrack,
  onCreateTrack,
  onRenameTrack,
  onDeleteTrack,
  onRunTrack,
  onResetTrackQuad,
  onApplyTrack,
  aiOpen = false,
  onToggleAi,
  isMobile = false,
  showMobileRail = false,
  onBackToLeftDock,
}: InspectorPanelProps) {
  const selectedIds = state?.selected ?? [];
  const selectedInfo =
    selectedIds.length === 1 && state
      ? findLayerWithAbsStart(state.layers, selectedIds[0])
      : undefined;
  const rawLayer: LayerSummary | undefined = selectedInfo?.layer;

  const [draftsByNode, setDraftsByNode] = useState<Record<string, Record<string, unknown>>>({});
  const draftSeqByNodeRef = useRef<Record<string, number>>({});
  const [activePanel, setActivePanel] =
    useState<InspectorRailPanelId>("transform");
  const [activeTab, setActiveTab] = useState<string>("geometry");
  const [drawerOpen, setDrawerOpen] = useState<boolean>(!isMobile);

  useEffect(() => {
    setDrawerOpen(!isMobile);
  }, [isMobile]);

  useEffect(() => {
    if (isMobile && !showMobileRail) {
      setDrawerOpen(false);
    }
  }, [isMobile, showMobileRail]);
  const lastLayerIdRef = useRef<string | undefined>(undefined);
  const [transitionCurveOpen, setTransitionCurveOpen] =
    useState<boolean>(false);

  useEffect(() => {
    setDraftsByNode({});
    draftSeqByNodeRef.current = {};
  }, [rawLayer?.id]);

  const selfDraft = rawLayer ? draftsByNode[rawLayer.id] : undefined;
  const layer: LayerSummary | undefined = rawLayer
    ? {
        ...rawLayer,
        ...(selfDraft as Partial<LayerSummary> | undefined),
        effect_params:
          selfDraft?.effect_params && typeof selfDraft.effect_params === "object"
            ? {
                ...(rawLayer.effect_params ?? {}),
                ...(selfDraft.effect_params as Record<string, unknown>),
              }
            : rawLayer.effect_params,
        attached_effects: rawLayer.attached_effects?.map((fx) => {
          const fxDraft = draftsByNode[fx.id];
          if (!fxDraft) return fx;
          return {
            ...fx,
            ...(fxDraft as Partial<typeof fx>),
            effect_params:
              fxDraft.effect_params && typeof fxDraft.effect_params === "object"
                ? {
                    ...(fx.effect_params ?? {}),
                    ...(fxDraft.effect_params as Record<string, unknown>),
                  }
                : fx.effect_params,
          };
        }),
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
    const seq = (draftSeqByNodeRef.current[nodeId] ?? 0) + 1;
    draftSeqByNodeRef.current[nodeId] = seq;
    setDraftsByNode((prevAll) => {
      const prev = prevAll[nodeId] ?? {};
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
      return { ...prevAll, [nodeId]: next };
    });
    void Promise.resolve(onUpdateNode(nodeId, patch)).finally(() => {
      if (seq === draftSeqByNodeRef.current[nodeId]) {
        setDraftsByNode((prevAll) => {
          if (!(nodeId in prevAll)) return prevAll;
          const copy = { ...prevAll };
          delete copy[nodeId];
          return copy;
        });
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

  const boundaryTransitionLayer = (() => {
    if (!transitionBoundary) return null;
    const findByPair = (nodes: LayerSummary[]): LayerSummary | null => {
      for (const n of nodes) {
        if (
          n.kind === "transition" &&
          n.transition_target_a === transitionBoundary.clipAId &&
          n.transition_target_b === transitionBoundary.clipBId
        ) {
          return n;
        }
        if (n.children?.length) {
          const hit = findByPair(n.children);
          if (hit) return hit;
        }
      }
      return null;
    };
    return findByPair(state?.layers ?? []);
  })();

  // Jika pengguna sedang memilih klip video biasa pada track, cari sambungan klip bersebelahan
  // terdekat agar tab Effects -> Transition tetap bisa langsung memasang/mengubah transisi.
  const adjacentClipBoundary = (() => {
    if (!layer || layer.kind === "transition" || transitionBoundary) return null;
    const siblings = (state?.layers ?? [])
      .filter((n) => n.visible && (n.kind === "video" || n.kind === "image" || n.kind === "composition"))
      .sort((a, b) => (a.start ?? 0) - (b.start ?? 0));
    const idx = siblings.findIndex((n) => n.id === layer.id);
    if (idx < 0) return null;
    const curStart = layer.start ?? 0;
    const curEnd = curStart + (layer.duration ?? 0);
    // Utamakan batas akhir klip ini ke klip berikutnya, lalu batas awal dari klip sebelumnya
    if (idx + 1 < siblings.length) {
      const next = siblings[idx + 1];
      if (Math.abs((next.start ?? 0) - curEnd) <= 0.15) {
        return { clipAId: layer.id, clipBId: next.id };
      }
    }
    if (idx > 0) {
      const prev = siblings[idx - 1];
      const prevEnd = (prev.start ?? 0) + (prev.duration ?? 0);
      if (Math.abs(curStart - prevEnd) <= 0.15) {
        return { clipAId: prev.id, clipBId: layer.id };
      }
    }
    return null;
  })();

  const adjacentTransitionLayer = (() => {
    if (!adjacentClipBoundary) return null;
    for (const n of state?.layers ?? []) {
      if (
        n.kind === "transition" &&
        n.transition_target_a === adjacentClipBoundary.clipAId &&
        n.transition_target_b === adjacentClipBoundary.clipBId
      ) {
        return n;
      }
    }
    return null;
  })();

  const trLayer =
    layer && layer.kind === "transition"
      ? layer
      : (boundaryTransitionLayer ?? adjacentTransitionLayer);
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

  const showSheetOrPanel = drawerOpen && (!isMobile || showMobileRail);
  const showRail = !isMobile || showMobileRail;

  return (
    <div className={isMobile ? "w-full shrink-0" : "flex h-full shrink-0"}>
      {showSheetOrPanel ? (
        <Panel
          side="right"
          presentation={isMobile ? "sheet" : "side"}
          defaultDetent="half"
          onClose={isMobile ? () => setDrawerOpen(false) : undefined}
          closeTitle="Close inspector"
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
                    <Icon
                      icon={layer.visible ? VisibleIcon : HiddenIcon}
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
                    <Icon
                      icon={layer.locked ? LockIcon : UnlockIcon}
                      size={13}
                      strokeWidth={1.8}
                    />
                  </IconButton>
                </>
              )}
              <span className="truncate rounded-[4px] border border-[#202026] bg-[#18181c] px-1.5 py-0.5 text-[10px] font-normal text-[#8a8a93]">
                {layer?.kind ??
                  (transitionBoundary
                    ? "transition"
                    : selectedIds.length > 1
                      ? `${selectedIds.length} selected`
                      : "—")}
              </span>
            </div>
          }
        >
          {!layer ? (
            <div className="flex min-h-0 flex-1 flex-col">
              {visibleTabs.length > 1 && (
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
              <PanelContent innerClassName="space-y-0 px-[12px] pt-[2px] pb-4">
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
                {selectedIds.length === 0 && resolvedPanel === "properties" && (
                  <PropertiesPane
                    activeTab={resolvedTab}
                    state={state}
                    onPatchNode={patchNode}
                    onUpdateScene={onUpdateScene}
                  />
                )}
                {selectedIds.length === 0 && resolvedPanel === "effects" && (
                  <EffectsPane
          mode={mode}
                    activeTab={resolvedTab}
                    layer={layer}
                    trLayer={trLayer}
                    state={state}
                    onPatchNode={patchNode}
                    onAddNode={onAddNode}
                    onAttachLayerEffect={onAttachLayerEffect}
                    onRemoveNodeById={onRemoveNodeById}
                    onApplyBoundaryTransition={(presetId) =>
                      onApplyBoundaryTransition?.(presetId, adjacentClipBoundary ?? undefined)
                    }
                    onCloseTransitionBoundary={onCloseTransitionBoundary}
                    onOpenTransitionCurve={() => {
                      setTransitionCurveOpen(true);
                      setActivePanel("curve");
                      setActiveTab("easing");
                    }}
                  />
                )}
              </PanelContent>
            </div>
          ) : (
            <div className="flex min-h-0 flex-1 flex-col">
              {/* Tab Strip kontekstual: hanya tampilkan tab aktif & otomatis pilih tab pertama */}
              {visibleTabs.length > 1 && (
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
                    mode={mode}
                    absStart={absStart}
                    onSeek={onSeek}
                    onTogglePropKeyframe={onTogglePropKeyframe}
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

                {/* ==================== PANEL: MOTION TRACKER ==================== */}
                {resolvedPanel === "track" && (
                  <TrackPane
                    layer={layer}
                    state={state}
                    tracks={tracks}
                    activeTrackId={activeTrackId}
                    isTracking={isTracking}
                    onSelectTrack={onSelectTrack}
                    onCreateTrack={onCreateTrack}
                    onRenameTrack={onRenameTrack}
                    onDeleteTrack={onDeleteTrack}
                    onRunTrack={onRunTrack}
                    onResetTrackQuad={onResetTrackQuad}
                    onApplyTrack={onApplyTrack}
                  />
                )}

                {/* ==================== PANEL: COLOR ==================== */}
                {resolvedPanel === "color" && (
                  <ColorStylePane
                    mode={mode}
                    activeTab={resolvedTab}
                    layer={layer}
                    state={state}
                    absStart={absStart}
                    onSeek={onSeek}
                    onPatchNode={patchNode}
                    onUpdateNodeDirect={onUpdateNode}
                    onUpdateScene={onUpdateScene}
                    onAttachLayerEffect={onAttachLayerEffect}
                    onRemoveNodeById={onRemoveNodeById}
                    onTogglePropKeyframe={onTogglePropKeyframe}
                  />
                )}

                {/* ==================== PANEL: CURVE ==================== */}
                {resolvedPanel === "curve" && (
                  <CurvePane
                    activeTab={resolvedTab}
                    layer={layer}
                    trLayer={trLayer}
                    curveLayer={curveLayer}
                    activeKfForCurve={activeKfForCurve}
                    onPatchNode={patchNode}
                    onSetKeyframeEasing={onSetKeyframeEasing}
                  />
                )}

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
                    mode={mode}
                    layer={layer}
                    trLayer={trLayer}
                    state={state}
                    onPatchNode={patchNode}
                    onAddNode={onAddNode}
                    onAttachLayerEffect={onAttachLayerEffect}
                    onRemoveNodeById={onRemoveNodeById}
                    onApplyBoundaryTransition={(presetId) =>
                      onApplyBoundaryTransition?.(presetId, adjacentClipBoundary ?? undefined)
                    }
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

                {/* ==================== PANEL: PROPERTIES ==================== */}
                {resolvedPanel === "properties" && (
                  <PropertiesPane
                    activeTab={resolvedTab}
                    layer={layer}
                    state={state}
                    onPatchNode={patchNode}
                    onUpdateScene={onUpdateScene}
                  />
                )}
              </PanelContent>
            </div>
          )}
        </Panel>
      ) : null}
      {showRail && (
        <InspectorRail
          activePanel={showSheetOrPanel ? resolvedPanel : null}
          layer={layer}
          context={inspectorCtx}
          onSelectPanel={handleSelectRailPanel}
          aiOpen={aiOpen}
          onToggleAi={onToggleAi}
          orientation={isMobile ? "horizontal" : "vertical"}
          onBackToLeftDock={isMobile ? onBackToLeftDock : undefined}
        />
      )}
    </div>
  );
}
