import { useMemo, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  ArrowRight01Icon,
  Delete02Icon,
  SparklesIcon,
  UndoIcon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import {
  IconButton,
  PanelEmptyState,
  PanelSearchInput,
  PanelSection,
  PreviewGridCard,
  Tooltip,
} from "@/components/ui";
import { GpuPackagePreview } from "@/components/ui/gpu-package-preview";
import {
  buildEffectDefaultParams,
  EffectParamsEditor,
} from "@/features/inspector/EffectParamsEditor";
import { TransitionPanel } from "@/features/inspector/TransitionPanel";
import type { AttachedEffectSummary, EffectDescriptor, LayerSummary, StudioState } from "@/lib/rona-types";

export interface EffectsPaneProps {
  activeTab: string;
  layer?: LayerSummary;
  trLayer: LayerSummary | null;
  state: StudioState | null;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onAddNode?: (kind: string, name?: string) => void;
  onAttachLayerEffect?: (parentId: string, effectId: string, name?: string | null) => void;
  onRemoveNodeById?: (nodeId: string) => void;
  onApplyBoundaryTransition?: (transitionId: string) => void;
  onCloseTransitionBoundary?: () => void;
  onOpenTransitionCurve: () => void;
}

export function EffectsPane({
  activeTab,
  layer,
  trLayer,
  state,
  onPatchNode,
  onAddNode,
  onAttachLayerEffect,
  onRemoveNodeById,
  onApplyBoundaryTransition,
  onCloseTransitionBoundary,
  onOpenTransitionCurve,
}: EffectsPaneProps) {
  const [hoveredEffectId, setHoveredEffectId] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [collapsedIds, setCollapsedIds] = useState<Record<string, boolean>>({});

  const visualCatalog = useMemo<EffectDescriptor[]>(
    () => state?.catalog ?? [],
    [state?.catalog]
  );

  const audioIds = useMemo(
    () => new Set((state?.audio_effects ?? []).map((a) => a.id)),
    [state?.audio_effects]
  );

  const attachedVisualEffects = useMemo<AttachedEffectSummary[]>(
    () =>
      (layer?.attached_effects ?? []).filter(
        (fx) => !audioIds.has(fx.effect_id) && !fx.effect_id.includes("audio/")
      ),
    [layer?.attached_effects, audioIds]
  );

  const standaloneEffectDesc = useMemo(
    () => (layer?.effect_id ? visualCatalog.find((c) => c.id === layer.effect_id) : undefined),
    [layer?.effect_id, visualCatalog]
  );

  const filteredCatalog = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return visualCatalog;
    return visualCatalog.filter(
      (fx) =>
        fx.label.toLowerCase().includes(q) ||
        fx.id.toLowerCase().includes(q)
    );
  }, [visualCatalog, searchQuery]);

  const toggleCollapsed = (id: string) => {
    setCollapsedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  const resetEffectParams = (nodeId: string, desc?: EffectDescriptor) => {
    const defaults = buildEffectDefaultParams(desc);
    if (Object.keys(defaults).length > 0) {
      onPatchNode(nodeId, { effect_params: defaults });
    }
  };

  if (activeTab === "transition") {
    return (
      <div className="-mx-[12px]">
        <TransitionPanel
          layer={trLayer}
          transitions={state?.transitions ?? []}
          onUpdate={(patch) => {
            if (trLayer) onPatchNode(trLayer.id, patch);
          }}
          onApplyPreset={(presetId) => onApplyBoundaryTransition?.(presetId)}
          onRemove={() => {
            if (trLayer) onRemoveNodeById?.(trLayer.id);
            onCloseTransitionBoundary?.();
          }}
          onOpenCurve={onOpenTransitionCurve}
        />
      </div>
    );
  }

  if (!layer) {
    return (
      <PanelSection title="Effects" defaultOpen>
        <PanelEmptyState
          title="No layer selected"
          subtitle="Select a visual layer or a clip boundary to add effects or transitions."
        />
      </PanelSection>
    );
  }

  if (activeTab === "params") {
    if (standaloneEffectDesc) {
      return (
        <div>
          <PanelSection
            title={standaloneEffectDesc.label}
            defaultOpen
            headerRight={
              (standaloneEffectDesc.params?.length ?? 0) > 0 ? (
                <Tooltip label="Reset effect parameters">
                  <IconButton
                    size="sm"
                    className="h-5 w-5"
                    aria-label="Reset effect parameters"
                    onPress={() => resetEffectParams(layer.id, standaloneEffectDesc)}
                  >
                    <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
                  </IconButton>
                </Tooltip>
              ) : undefined
            }
          >
            <EffectParamsEditor
              effectId={standaloneEffectDesc.id}
              descriptor={standaloneEffectDesc}
              params={(layer.effect_params ?? {}) as Record<string, unknown>}
              onChangeParam={(key, val) =>
                onPatchNode(layer.id, { effect_params: { [key]: val } })
              }
            />
          </PanelSection>
        </div>
      );
    }

    if (attachedVisualEffects.length > 0) {
      return (
        <div className="space-y-1">
          {attachedVisualEffects.map((fx) => {
            const desc = visualCatalog.find((e) => e.id === fx.effect_id);
            if (!desc) return null;
            return (
              <PanelSection
                key={fx.id}
                title={desc.label}
                defaultOpen
                headerRight={
                  (desc.params?.length ?? 0) > 0 ? (
                    <Tooltip label="Reset effect parameters">
                      <IconButton
                        size="sm"
                        className="h-5 w-5"
                        aria-label="Reset effect parameters"
                        onPress={() => resetEffectParams(fx.id, desc)}
                      >
                        <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
                      </IconButton>
                    </Tooltip>
                  ) : undefined
                }
              >
                <EffectParamsEditor
                  effectId={desc.id}
                  descriptor={desc}
                  params={(fx.effect_params ?? {}) as Record<string, unknown>}
                  onChangeParam={(key, val) =>
                    onPatchNode(fx.id, { effect_params: { [key]: val } })
                  }
                />
              </PanelSection>
            );
          })}
        </div>
      );
    }

    return (
      <PanelSection title="Effect Parameters" defaultOpen>
        <PanelEmptyState
          title="No effects attached"
          subtitle="Add an effect in the Stack tab to adjust its parameters here."
        />
      </PanelSection>
    );
  }

  // Default: Stack tab
  return (
    <div>
      <PanelSection title={`Layer Effects (${attachedVisualEffects.length})`} defaultOpen>
        <div className="space-y-2.5">
          {attachedVisualEffects.length === 0 ? (
            <p className="text-[11px] leading-relaxed text-[#71717a]">
              No effects attached yet. Effects added below apply only to{" "}
              <span className="text-[#d4d4d8]">{layer.name}</span>.
            </p>
          ) : (
            <div className="space-y-2">
              {attachedVisualEffects.map((fx) => {
                const fxDesc = visualCatalog.find((c) => c.id === fx.effect_id);
                const isCollapsed = Boolean(collapsedIds[fx.id]);
                const hasParams = (fxDesc?.params?.length ?? 0) > 0;
                return (
                  <div
                    key={fx.id}
                    className="space-y-2 rounded-[7px] border border-[#23232a] bg-[#141418] p-2.5"
                  >
                    <div
                      className={`flex items-center justify-between gap-1.5 ${
                        !isCollapsed ? "border-b border-[#1f1f25] pb-1.5" : ""
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-1">
                        <IconButton
                          size="sm" className="h-5 w-5"
                          aria-label={isCollapsed ? "Expand parameters" : "Collapse parameters"}
                          onPress={() => toggleCollapsed(fx.id)}
                        >
                          <HugeiconsIcon
                            icon={isCollapsed ? ArrowRight01Icon : ArrowDown01Icon}
                            size={11}
                            strokeWidth={2}
                          />
                        </IconButton>
                        <HugeiconsIcon
                          icon={SparklesIcon}
                          size={12}
                          strokeWidth={1.8}
                          className={fx.visible ? "shrink-0 text-[#fafafa]" : "shrink-0 text-[#52525b]"}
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
                        {hasParams && (
                          <Tooltip label="Reset effect parameters">
                            <IconButton
                              size="sm"
                              className="h-5 w-5"
                              aria-label="Reset effect parameters"
                              onPress={() => resetEffectParams(fx.id, fxDesc)}
                            >
                              <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
                            </IconButton>
                          </Tooltip>
                        )}
                        <Tooltip label={fx.visible ? "Disable effect" : "Enable effect"}>
                          <IconButton
                            size="sm" className="h-5 w-5"
                            aria-label={fx.visible ? "Disable effect" : "Enable effect"}
                            onPress={() => onPatchNode(fx.id, { visible: !fx.visible })}
                          >
                            <HugeiconsIcon
                              icon={fx.visible ? ViewIcon : ViewOffIcon}
                              size={12}
                              strokeWidth={1.8}
                            />
                          </IconButton>
                        </Tooltip>
                        {onRemoveNodeById && (
                          <Tooltip label="Remove effect">
                            <IconButton
                              size="sm"
                              aria-label="Remove effect"
                              className="h-5 w-5 hover:bg-rose-500/15 hover:text-rose-400"
                              onPress={() => onRemoveNodeById(fx.id)}
                            >
                              <HugeiconsIcon
                                icon={Delete02Icon}
                                size={12}
                                strokeWidth={1.8}
                              />
                            </IconButton>
                          </Tooltip>
                        )}
                      </div>
                    </div>
                    {!isCollapsed && (
                      <EffectParamsEditor
                        effectId={fx.effect_id}
                        descriptor={fxDesc}
                        params={(fx.effect_params ?? {}) as Record<string, unknown>}
                        onChangeParam={(key, val) =>
                          onPatchNode(fx.id, { effect_params: { [key]: val } })
                        }
                      />
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {onAttachLayerEffect && visualCatalog.length > 0 && (
            <div className="space-y-2 pt-1">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[10.5px] font-medium text-[#71717a]">Add to Layer</span>
                <span className="text-[10px] text-[#52525b]">
                  {filteredCatalog.length} / {visualCatalog.length}
                </span>
              </div>
              {visualCatalog.length > 4 && (
                <PanelSearchInput
                  value={searchQuery}
                  onChange={setSearchQuery}
                  placeholder="Search effects..."
                />
              )}
              {filteredCatalog.length === 0 ? (
                <p className="py-2 text-center text-[11px] text-[#71717a]">
                  No effects matching &ldquo;{searchQuery}&rdquo;.
                </p>
              ) : (
                <div className="grid grid-cols-2 gap-2">
                  {filteredCatalog.map((fx) => (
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
              )}
            </div>
          )}
        </div>
      </PanelSection>

      {onAddNode && visualCatalog.length > 0 && (
        <PanelSection title="Global Adjustment Layer" defaultOpen={false}>
          <div className="space-y-2">
            <p className="text-[11px] leading-relaxed text-[#71717a]">
              Add a root adjustment layer to affect all layers underneath.
            </p>
            <div className="grid grid-cols-2 gap-2">
              {filteredCatalog.map((fx) => (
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
    </div>
  );
}
