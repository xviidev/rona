import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  BendToolIcon,
  RadiusIcon,
} from "@hugeicons/core-free-icons";
import { Button, IconButton, PillToggle } from "@/components/ui/button";
import { Input, SegmentedGroup } from "@/components/ui/input";
import {
  InspectorRow,
  SectionResetButton,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import { PanelGroup, PanelSection } from "@/components/ui/panel";
import { RonaSelect, SelectRow } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
import type { HandleMirroring, LayerSummary, StudioState } from "@/lib/rona-types";

const PATH_PRESETS = [
  { id: "none", label: "None" },
  { id: "circle", label: "Circle" },
  { id: "arc_up", label: "Arc Up" },
  { id: "arc_down", label: "Arc Down" },
  { id: "wave", label: "Wave" },
  { id: "spiral", label: "Spiral" },
];

export interface ShapePaneProps {
  activeTab: string;
  layer: LayerSummary;
  state: StudioState | null;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onEnterVectorEdit?: (nodeId: string) => void;
  onSetSelectedVertexRadius?: (radius: number) => void;
  onSetSelectedVertexMirroring?: (mirroring: HandleMirroring) => void;
}

export function ShapePane({ activeTab, layer, state, onPatchNode, onEnterVectorEdit, onSetSelectedVertexRadius, onSetSelectedVertexMirroring }: ShapePaneProps) {
  const [perCorner, setPerCorner] = useState<boolean>(() => {
    const r = layer.corner_radii;
    if (r && r.length === 4) {
      return !r.every((v) => Math.abs(v - r[0]) < 0.01);
    }
    return false;
  });
  const [pathRadius, setPathRadius] = useState(180);
  const [pathAmp, setPathAmp] = useState(44);
  const [activePathPreset, setActivePathPreset] = useState<string>("none");

  const kind = (layer.kind || "").toLowerCase();
  const isText = kind === "text" || layer.text != null;
  const isPolygon = kind === "polygon";
  const isStar = kind === "star";
  const isLine = kind === "line";
  const isPath = kind === "path";

  // ==================== TAB 1: GEOMETRY (POLYGON / STAR / LINE) ====================
  if (activeTab === "geometry") {
    const sides = layer.shape_sides ?? (isStar ? 5 : 6);
    const innerRatio = layer.shape_inner_radius ?? 0.45;
    const cornerRounding = layer.shape_corner_rounding ?? 0;
    const lineFrom = layer.line_from ?? { x: 0, y: Math.round(layer.h * 0.5) };
    const lineTo = layer.line_to ?? { x: Math.round(layer.w), y: Math.round(layer.h * 0.5) };

    return (
      <div className="space-y-3">
        {(isPolygon || isStar) && (
          <PanelGroup
            title={isStar ? "Star" : "Polygon"}
            headerRight={
              <SectionResetButton
                onClick={() =>
                  onPatchNode(layer.id, {
                    shape_sides: isStar ? 5 : 6,
                    ...(isStar ? { shape_inner_radius: 0.45 } : {}),
                    shape_corner_rounding: 0,
                  })
                }
              />
            }
          >
            <SliderWithBadge
              label="Sides"
              value={sides}
              min={3}
              max={32}
              step={1}
              unit=""
              onChange={(v) => onPatchNode(layer.id, { shape_sides: Math.round(v) })}
            />
            {isStar && (
              <SliderWithBadge
                label="Inner Ratio"
                value={Math.round(innerRatio * 100)}
                min={5}
                max={95}
                step={1}
                unit="%"
                onChange={(pct) => onPatchNode(layer.id, { shape_inner_radius: pct / 100 })}
              />
            )}
            <SliderWithBadge
              label="Rounding"
              value={Math.round(cornerRounding * 100)}
              min={0}
              max={100}
              step={1}
              unit="%"
              onChange={(pct) => onPatchNode(layer.id, { shape_corner_rounding: pct / 100 })}
            />
          </PanelGroup>
        )}

        {isLine && (
          <PanelGroup
            title="Line"
            headerRight={
              <SectionResetButton
                onClick={() =>
                  onPatchNode(layer.id, {
                    line_from_x: 0,
                    line_from_y: Math.round(layer.h * 0.5),
                    line_to_x: Math.round(layer.w),
                    line_to_y: Math.round(layer.h * 0.5),
                  })
                }
              />
            }
          >
            <InspectorRow label="Start X">
              <UnitNumberInput
                value={Math.round(lineFrom.x)}
                unit="px"
                step={1}
                onChange={(v) => onPatchNode(layer.id, { line_from_x: v })}
              />
            </InspectorRow>
            <InspectorRow label="Start Y">
              <UnitNumberInput
                value={Math.round(lineFrom.y)}
                unit="px"
                step={1}
                onChange={(v) => onPatchNode(layer.id, { line_from_y: v })}
              />
            </InspectorRow>
            <InspectorRow label="End X">
              <UnitNumberInput
                value={Math.round(lineTo.x)}
                unit="px"
                step={1}
                onChange={(v) => onPatchNode(layer.id, { line_to_x: v })}
              />
            </InspectorRow>
            <InspectorRow label="End Y">
              <UnitNumberInput
                value={Math.round(lineTo.y)}
                unit="px"
                step={1}
                onChange={(v) => onPatchNode(layer.id, { line_to_y: v })}
              />
            </InspectorRow>
          </PanelGroup>
        )}
      </div>
    );
  }

  // ==================== TAB 2: CORNERS ====================
  if (activeTab === "corners") {
    const radii: [number, number, number, number] =
      layer.corner_radii && layer.corner_radii.length === 4
        ? layer.corner_radii
        : [
            layer.corner_radius ?? 0,
            layer.corner_radius ?? 0,
            layer.corner_radius ?? 0,
            layer.corner_radius ?? 0,
          ];
    const maxRadius = Math.max(...radii);
    const smoothing = layer.corner_smoothing ?? 0;
    const isZero = maxRadius <= 0 && smoothing <= 0;

    return (
      <PanelGroup
        title="Corners"
        headerRight={
          <div className="flex items-center gap-1">
            {!isPath && (
              <IconButton
                size="sm"
                active={perCorner}
                title={perCorner ? "Uniform radius" : "Per-corner radius"}
                onClick={() => setPerCorner((v) => !v)}
                className="h-[22px] w-[22px] rounded-[4px]"
              >
                <HugeiconsIcon icon={RadiusIcon} size={12} strokeWidth={1.8} />
              </IconButton>
            )}
            <SectionResetButton
              disabled={isZero}
              onClick={() =>
                onPatchNode(layer.id, {
                  corner_radius: 0,
                  corner_radii: [0, 0, 0, 0],
                  corner_smoothing: 0,
                })
              }
            />
          </div>
        }
      >
        {!perCorner || isPath ? (
          <SliderWithBadge
            label="Radius"
            value={Math.round(radii[0])}
            min={0}
            max={200}
            step={1}
            unit="px"
            onChange={(v) => onPatchNode(layer.id, { corner_radius: v })}
          />
        ) : (
          <div className="grid grid-cols-2 gap-1.5">
            <div className="space-y-1">
              <span className="text-[10.5px] text-[#71717a]">TL</span>
              <UnitNumberInput
                value={Math.round(radii[0])}
                unit="px"
                min={0}
                max={400}
                className="w-full"
                onChange={(v) => onPatchNode(layer.id, { corner_tl: v })}
              />
            </div>
            <div className="space-y-1">
              <span className="text-[10.5px] text-[#71717a]">TR</span>
              <UnitNumberInput
                value={Math.round(radii[1])}
                unit="px"
                min={0}
                max={400}
                className="w-full"
                onChange={(v) => onPatchNode(layer.id, { corner_tr: v })}
              />
            </div>
            <div className="space-y-1">
              <span className="text-[10.5px] text-[#71717a]">BL</span>
              <UnitNumberInput
                value={Math.round(radii[3])}
                unit="px"
                min={0}
                max={400}
                className="w-full"
                onChange={(v) => onPatchNode(layer.id, { corner_bl: v })}
              />
            </div>
            <div className="space-y-1">
              <span className="text-[10.5px] text-[#71717a]">BR</span>
              <UnitNumberInput
                value={Math.round(radii[2])}
                unit="px"
                min={0}
                max={400}
                className="w-full"
                onChange={(v) => onPatchNode(layer.id, { corner_br: v })}
              />
            </div>
          </div>
        )}

        <SliderWithBadge
          label="Squircle"
          value={Math.round(smoothing * 100)}
          min={0}
          max={100}
          step={1}
          unit="%"
          disabled={maxRadius <= 0}
          onChange={(pct) => onPatchNode(layer.id, { corner_smoothing: pct / 100 })}
        />
      </PanelGroup>
    );
  }

  // ==================== TAB 3: PATH ====================
  if (activeTab === "path") {
    // Mode A: Text on Path
    if (isText) {
      const shapeLayers = (state?.layers ?? []).filter(
        (cand) =>
          cand.id !== layer.id &&
          ["rect", "ellipse", "shape", "polygon", "star", "line", "path"].includes(cand.kind)
      );

      return (
        <PanelGroup
          title="Text on Path"
          headerRight={
            layer.text_path_d ? (
              <SectionResetButton
                onClick={() => {
                  setActivePathPreset("none");
                  onPatchNode(layer.id, { text_path_preset: "none" });
                }}
              />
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
                    onPatchNode(layer.id, {
                      text_path_preset: pr.id,
                      text_path_radius: pathRadius,
                      text_path_amplitude: pathAmp,
                    });
                  }}
                  className="h-6 justify-center text-[10.5px]"
                >
                  {pr.label}
                </PillToggle>
              );
            })}
          </div>

          <div className="space-y-1 pt-0.5">
            <span className="text-[11px] text-[#8a8a93]">From Shape</span>
            <RonaSelect
              value=""
              disabled={shapeLayers.length === 0}
              placeholder={shapeLayers.length > 0 ? "Select shape..." : "No shapes"}
              onChange={(sid) => {
                if (!sid) return;
                setActivePathPreset("custom");
                onPatchNode(layer.id, { text_path_from_shape_id: sid });
              }}
              options={shapeLayers.map((sh) => ({
                value: sh.id,
                label: `${sh.name} (${sh.kind})`,
              }))}
            />
          </div>

          {layer.text_path_d && (
            <div className="space-y-2.5 pt-1">
              <StackedSliderRow
                label="Radius"
                value={pathRadius}
                min={50}
                max={460}
                step={5}
                suffix=" px"
                onChange={(r) => {
                  setPathRadius(r);
                  if (activePathPreset !== "none") {
                    onPatchNode(layer.id, {
                      text_path_preset: activePathPreset,
                      text_path_radius: r,
                      text_path_amplitude: pathAmp,
                    });
                  }
                }}
              />

              {activePathPreset === "wave" && (
                <StackedSliderRow
                  label="Amplitude"
                  value={pathAmp}
                  min={-140}
                  max={140}
                  step={2}
                  suffix=" px"
                  onChange={(a) => {
                    setPathAmp(a);
                    onPatchNode(layer.id, {
                      text_path_preset: "wave",
                      text_path_radius: pathRadius,
                      text_path_amplitude: a,
                    });
                  }}
                />
              )}

              <StackedSliderRow
                label="Offset"
                value={Math.round((layer.text_path_offset ?? 0) * 100)}
                min={-50}
                max={100}
                step={1}
                suffix="%"
                onChange={(pct) => onPatchNode(layer.id, { text_path_offset: pct / 100 })}
              />

              <StackedSliderRow
                label="Baseline"
                value={Math.round(layer.text_path_baseline ?? 0)}
                min={-100}
                max={100}
                step={1}
                suffix=" px"
                onChange={(v) => onPatchNode(layer.id, { text_path_baseline: v })}
              />

              <SelectRow
                label="Position"
                value={layer.text_path_align ?? "baseline"}
                onChange={(v) => onPatchNode(layer.id, { text_path_align: v })}
                options={[
                  { value: "baseline", label: "Baseline" },
                  { value: "center", label: "Center" },
                  { value: "ascender", label: "Inside" },
                  { value: "descender", label: "Outside" },
                ]}
              />

              <SelectRow
                label="Side"
                value={layer.text_path_side ?? "outside"}
                onChange={(v) => onPatchNode(layer.id, { text_path_side: v })}
                options={[
                  { value: "outside", label: "Outside" },
                  { value: "inside", label: "Inside" },
                ]}
              />

              <SegmentedGroup
                label="Effect"
                value={layer.text_path_effect ?? "rainbow"}
                onChange={(v) => onPatchNode(layer.id, { text_path_effect: v })}
                options={[
                  { value: "rainbow", label: "Rainbow" },
                  { value: "stair_step", label: "Stair" },
                  { value: "skew", label: "Skew" },
                ]}
              />

              <SwitchRow
                label="Fit"
                checked={Boolean(layer.text_path_fit)}
                onCheckedChange={(v) => onPatchNode(layer.id, { text_path_fit: v })}
              />

              <SwitchRow
                label="Flip"
                checked={Boolean(layer.text_path_flip)}
                onCheckedChange={(v) => onPatchNode(layer.id, { text_path_flip: v })}
              />

              <div className="space-y-1">
                <span className="text-[11px] text-[#8a8a93]">SVG Path</span>
                <Input
                  value={layer.text_path_d}
                  onChange={(e) => {
                    setActivePathPreset("custom");
                    onPatchNode(layer.id, { text_path_d: e.target.value });
                  }}
                  className="font-mono text-[10.5px]"
                />
              </div>
            </div>
          )}
        </PanelGroup>
      );
    }

    // Mode B: Vector & Path for Shape
    if (!isPath) {
      return (
        <PanelGroup title="Path">
          <div className="space-y-1.5">
            {onEnterVectorEdit && (
              <Button
                variant="primary"
                size="sm"
                onClick={() => onEnterVectorEdit(layer.id)}
                className="h-[30px] w-full justify-center gap-1.5"
              >
                <HugeiconsIcon icon={BendToolIcon} size={13} strokeWidth={1.8} />
                <span>Edit Path</span>
              </Button>
            )}
            <Button
              variant="secondary"
              size="sm"
              onClick={() => onPatchNode(layer.id, { shape_kind: "path" })}
              className="h-[30px] w-full justify-center gap-1.5"
            >
              <HugeiconsIcon icon={BendToolIcon} size={13} strokeWidth={1.8} />
              <span>Convert to Path</span>
            </Button>
          </div>
        </PanelGroup>
      );
    }

    const trimStart = layer.path_trim_start ?? 0;
    const trimEnd = layer.path_trim_end ?? 1;
    const trimOffset = layer.path_trim_offset ?? 0;
    const isTrimDefault =
      Math.abs(trimStart) < 0.005 && Math.abs(trimEnd - 1) < 0.005 && Math.abs(trimOffset) < 0.005;

    return (
      <div className="space-y-3">
        <PanelGroup title="Path">
          {onEnterVectorEdit && (
            <Button
              variant={state?.overlay?.vector_edit?.node_id === layer.id ? "primary" : "secondary"}
              size="sm"
              onClick={() => onEnterVectorEdit(layer.id)}
              className="h-[30px] w-full justify-center gap-1.5"
            >
              <HugeiconsIcon icon={BendToolIcon} size={13} strokeWidth={1.8} />
              <span>
                {state?.overlay?.vector_edit?.node_id === layer.id ? "Editing Path" : "Edit Path"}
              </span>
            </Button>
          )}
          {state?.overlay?.vector_edit?.node_id === layer.id &&
            state.overlay.vector_edit.selected_vertices.length > 0 &&
            onSetSelectedVertexRadius && (
              <SliderWithBadge
                label="Vertex Radius"
                value={Math.round(
                  state.overlay.vector_edit.vertices.find(
                    (v) => v.index === state.overlay.vector_edit?.selected_vertices[0]
                  )?.corner_radius ?? 0
                )}
                min={0}
                max={200}
                step={1}
                unit="px"
                onChange={(r) => onSetSelectedVertexRadius(r)}
              />
            )}
          {state?.overlay?.vector_edit?.node_id === layer.id &&
            state.overlay.vector_edit.selected_vertices.length > 0 &&
            onSetSelectedVertexMirroring && (
              <div className="space-y-1">
                <span className="text-[11px] text-[#8a8a93]">Mirroring</span>
                <SegmentedControl
                  value={
                    state.overlay.vector_edit.vertices.find(
                      (v) => v.index === state.overlay.vector_edit?.selected_vertices[0]
                    )?.mirroring ?? "none"
                  }
                  options={[
                    { value: "none", label: "None" },
                    { value: "angle", label: "Angle" },
                    { value: "angle_and_length", label: "Symmetry" },
                  ]}
                  onChange={(m) => onSetSelectedVertexMirroring(m as HandleMirroring)}
                />
              </div>
            )}
          <div className="space-y-1">
            <span className="text-[11px] text-[#8a8a93]">SVG d</span>
            <Input
              value={layer.path_d ?? ""}
              onChange={(e) => onPatchNode(layer.id, { path_d: e.target.value })}
              placeholder="M 0 0 L 100 0 L 100 100 Z"
              className="font-mono text-[10.5px]"
            />
          </div>
          <SegmentedControl
            value={layer.path_fill_rule ?? "non_zero"}
            options={[
              { value: "non_zero", label: "Non-Zero" },
              { value: "even_odd", label: "Even-Odd" },
            ]}
            onChange={(v) => onPatchNode(layer.id, { path_fill_rule: v })}
          />
        </PanelGroup>

        <PanelSection
          title="Trim Path"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={isTrimDefault}
              onClick={() =>
                onPatchNode(layer.id, {
                  path_trim_start: 0,
                  path_trim_end: 1,
                  path_trim_offset: 0,
                })
              }
            />
          }
        >
          <SliderWithBadge
            label="Start"
            value={Math.round(trimStart * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            onChange={(pct) => onPatchNode(layer.id, { path_trim_start: pct / 100 })}
          />
          <SliderWithBadge
            label="End"
            value={Math.round(trimEnd * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            onChange={(pct) => onPatchNode(layer.id, { path_trim_end: pct / 100 })}
          />
          <SliderWithBadge
            label="Offset"
            value={Math.round(trimOffset * 100)}
            min={-100}
            max={100}
            step={1}
            unit="%"
            onChange={(pct) => onPatchNode(layer.id, { path_trim_offset: pct / 100 })}
          />
        </PanelSection>
      </div>
    );
  }

  return null;
}
