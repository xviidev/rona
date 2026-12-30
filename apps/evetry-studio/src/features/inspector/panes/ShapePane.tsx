import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  BendToolIcon,
  Delete02Icon,
  LinkIcon,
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
import type {
  HandleMirroring,
  LayerSummary,
  MorphAlgorithm,
  MorphSubpathPolicy,
  MorphTarget,
  MorphWaveDirection,
  ShapeMorph,
  StudioState,
} from "@/lib/rona-types";

const PATH_PRESETS = [
  { id: "none", label: "None" },
  { id: "circle", label: "Circle" },
  { id: "arc_up", label: "Arc Up" },
  { id: "arc_down", label: "Arc Down" },
  { id: "wave", label: "Wave" },
  { id: "spiral", label: "Spiral" },
];

const MORPH_PRESET_SHAPES: Array<{ id: string; label: string; d: string; view_box: [number, number, number, number] }> = [
  {
    id: "circle",
    label: "Circle",
    d: "M 50 4 A 46 46 0 1 1 50 96 A 46 46 0 1 1 50 4 Z",
    view_box: [0, 0, 100, 100],
  },
  {
    id: "squircle",
    label: "Squircle",
    d: "M 22 4 L 78 4 C 90 4 96 10 96 22 L 96 78 C 96 90 90 96 78 96 L 22 96 C 10 96 4 90 4 78 L 4 22 C 4 10 10 4 22 4 Z",
    view_box: [0, 0, 100, 100],
  },
  {
    id: "star",
    label: "Star",
    d: "M 50 4 L 63 34 L 96 37 L 71 59 L 79 92 L 50 75 L 21 92 L 29 59 L 4 37 L 37 34 Z",
    view_box: [0, 0, 100, 100],
  },
  {
    id: "sparkle",
    label: "Sparkle",
    d: "M 50 2 C 53 33 67 47 98 50 C 67 53 53 67 50 98 C 47 67 33 53 2 50 C 33 47 47 33 50 2 Z",
    view_box: [0, 0, 100, 100],
  },
  {
    id: "hexagon",
    label: "Hexagon",
    d: "M 50 4 L 90 27 L 90 73 L 50 96 L 10 73 L 10 27 Z",
    view_box: [0, 0, 100, 100],
  },
  {
    id: "heart",
    label: "Heart",
    d: "M 50 88 C 22 68 6 52 6 33 C 6 17 18 6 33 6 C 42 6 48 11 50 18 C 52 11 58 6 67 6 C 82 6 94 17 94 33 C 94 52 78 68 50 88 Z",
    view_box: [0, 0, 100, 100],
  },
  {
    id: "bolt",
    label: "Bolt",
    d: "M 56 4 L 14 54 L 46 54 L 38 96 L 86 42 L 54 42 Z",
    view_box: [0, 0, 100, 100],
  },
  {
    id: "play",
    label: "Play",
    d: "M 22 10 L 88 50 L 22 90 Z",
    view_box: [0, 0, 100, 100],
  },
];

const DEFAULT_SHAPE_MORPH: ShapeMorph = {
  enabled: true,
  targets: [],
  progress: 0,
  algorithm: "organic",
  wave_direction: "none",
  stagger: 0,
  overshoot: 0,
  phase_offset: 0,
  reverse_winding: false,
  subpath_policy: "centroid",
};

const SHAPE_KINDS = new Set(["rect", "ellipse", "polygon", "star", "line", "path"]);

function collectShapeLayers(nodes: LayerSummary[], excludeId: string): LayerSummary[] {
  const out: LayerSummary[] = [];
  const walk = (list: LayerSummary[]) => {
    for (const n of list) {
      if (n.id !== excludeId && SHAPE_KINDS.has((n.kind || "").toLowerCase())) {
        out.push(n);
      }
      if (n.children?.length) walk(n.children);
    }
  };
  walk(nodes);
  return out;
}

export interface ShapePaneProps {
  activeTab: string;
  layer: LayerSummary;
  state: StudioState | null;
  mode?: "forma" | "reel";
  absStart?: number;
  onSeek?: (t: number) => void;
  onTogglePropKeyframe?: (nodeId: string, propPath: string, value: number) => void;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onEnterVectorEdit?: (nodeId: string) => void;
  onSetSelectedVertexRadius?: (radius: number) => void;
  onSetSelectedVertexMirroring?: (mirroring: HandleMirroring) => void;
}

export function ShapePane({
  activeTab,
  layer,
  state,
  mode = "forma",
  absStart = 0,
  onSeek,
  onTogglePropKeyframe,
  onPatchNode,
  onEnterVectorEdit,
  onSetSelectedVertexRadius,
  onSetSelectedVertexMirroring,
}: ShapePaneProps) {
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

  // ==================== TAB 4: ORGANIC SHAPE MORPH ====================
  if (activeTab === "morph") {
    const morph: ShapeMorph = {
      ...DEFAULT_SHAPE_MORPH,
      ...(layer.shape_morph ?? {}),
      targets: layer.shape_morph?.targets ?? [],
    };
    const commitMorph = (next: ShapeMorph) => {
      onPatchNode(layer.id, { shape_morph: next });
    };
    const updateMorph = (partial: Partial<ShapeMorph>) => {
      commitMorph({ ...morph, ...partial });
    };

    const otherShapeLayers = collectShapeLayers(state?.layers ?? [], layer.id);
    const localT = Math.max(0, (state?.clock.time ?? 0) - absStart);
    const morphKfTimes = layer.prop_keyframes?.["content.morph_progress"] ?? [];
    const hasKfAtPlayhead = morphKfTimes.some((t) => Math.abs(t - localT) <= 0.05);
    let prevKfT: number | undefined;
    let nextKfT: number | undefined;
    for (const t of morphKfTimes) {
      if (t < localT - 0.05) prevKfT = t;
      else if (t > localT + 0.05 && nextKfT === undefined) nextKfT = t;
    }
    const showKf = mode === "reel" && Boolean(onTogglePropKeyframe);

    const addPresetTarget = (presetId: string) => {
      const preset = MORPH_PRESET_SHAPES.find((p) => p.id === presetId);
      if (!preset) return;
      const nextTarget: MorphTarget = {
        id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
        label: preset.label,
        d: preset.d,
        view_box: preset.view_box,
        source_node_id: null,
      };
      const initialProgress = morph.targets.length === 0 && morph.progress < 0.01 ? 0.5 : morph.progress;
      updateMorph({
        enabled: true,
        progress: initialProgress,
        targets: [...morph.targets, nextTarget],
      });
    };

    const addLayerTarget = (nodeId: string) => {
      const refLayer = otherShapeLayers.find((l) => l.id === nodeId);
      if (!refLayer) return;
      const nextTarget: MorphTarget = {
        id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
        label: refLayer.name || "Shape Layer",
        d: refLayer.path_d ?? "M 0 0 L 100 0 L 100 100 L 0 100 Z",
        view_box: refLayer.path_d ? null : [0, 0, 100, 100],
        source_node_id: refLayer.id,
      };
      const initialProgress = morph.targets.length === 0 && morph.progress < 0.01 ? 0.5 : morph.progress;
      updateMorph({
        enabled: true,
        progress: initialProgress,
        targets: [...morph.targets, nextTarget],
      });
    };

    const removeTarget = (targetId: string) => {
      updateMorph({
        targets: morph.targets.filter((t) => t.id !== targetId),
      });
    };

    const patchTarget = (targetId: string, patch: Partial<MorphTarget>) => {
      updateMorph({
        targets: morph.targets.map((t) => (t.id === targetId ? { ...t, ...patch } : t)),
      });
    };

    const moveTarget = (idx: number, delta: -1 | 1) => {
      const nextIdx = idx + delta;
      if (nextIdx < 0 || nextIdx >= morph.targets.length) return;
      const next = [...morph.targets];
      const [moved] = next.splice(idx, 1);
      next.splice(nextIdx, 0, moved);
      updateMorph({ targets: next });
    };

    const clipDur = Math.max(0.1, layer.duration ?? state?.scene.duration ?? 5);
    const playheadPct = Math.min(100, Math.max(0, (localT / clipDur) * 100));
    const comboProps: Array<{ prop: string; label: string }> = [
      { prop: "style.fill", label: "Fill" },
      { prop: "style.stroke", label: "Stroke" },
      { prop: "style.stroke_width", label: "Width" },
      { prop: "style.stroke_dash_offset", label: "Dash" },
      { prop: "style.shadow.blur", label: "Glow" },
      { prop: "style.shadow.color", label: "Shadow" },
    ];
    const keyframeMorphWithStyle = () => {
      if (!onTogglePropKeyframe) return;
      if (!hasKfAtPlayhead) {
        onTogglePropKeyframe(layer.id, "content.morph_progress", morph.progress);
      }
      for (const cp of comboProps) {
        const times = layer.prop_keyframes?.[cp.prop] ?? [];
        const exists = times.some((t) => Math.abs(t - localT) <= 0.05);
        if (!exists) {
          onTogglePropKeyframe(layer.id, cp.prop);
        }
      }
    };

    return (
      <div className="space-y-3">
        <PanelGroup
          title="Shape Morph"
          headerRight={
            <SectionResetButton
              disabled={!layer.shape_morph || morph.targets.length === 0}
              onClick={() => onPatchNode(layer.id, { shape_morph: null })}
            />
          }
        >
          <SwitchRow
            label="Enable Morph"
            checked={morph.enabled}
            onCheckedChange={(enabled) => updateMorph({ enabled })}
          />
          <SliderWithBadge
            label="Progress"
            value={Math.round(morph.progress * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            onChange={(pct) => updateMorph({ progress: pct / 100 })}
          />
          {showKf && (
            <div className="flex items-center justify-between gap-1.5 pt-0.5">
              <span className="text-[11px] text-[#8a8a93]">Morph Keyframe</span>
              <div className="flex items-center gap-1">
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={prevKfT === undefined || !onSeek}
                  onClick={() => prevKfT !== undefined && onSeek?.(Math.max(0, absStart + prevKfT))}
                  className="h-[22px] px-1.5 text-[10.5px]"
                  title="Previous Keyframe"
                >
                  ‹
                </Button>
                <Button
                  size="sm"
                  variant={hasKfAtPlayhead ? "primary" : "secondary"}
                  onClick={() => onTogglePropKeyframe?.(layer.id, "content.morph_progress", morph.progress)}
                  className="h-[22px] px-2 text-[10.5px]"
                  title={hasKfAtPlayhead ? "Remove Morph Keyframe" : "Add Morph Keyframe"}
                >
                  {hasKfAtPlayhead ? "◆ Keyed" : "◇ Keyframe"}
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={nextKfT === undefined || !onSeek}
                  onClick={() => nextKfT !== undefined && onSeek?.(Math.max(0, absStart + nextKfT))}
                  className="h-[22px] px-1.5 text-[10.5px]"
                  title="Next Keyframe"
                >
                  ›
                </Button>
              </div>
            </div>
          )}
          {showKf && (
            <div className="space-y-1.5 pt-1">
              <div
                className="relative h-4 w-full cursor-pointer overflow-hidden rounded-[4px] border border-[#23232a] bg-[#141418]"
                onClick={(e) => {
                  if (!onSeek) return;
                  const rect = e.currentTarget.getBoundingClientRect();
                  const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / Math.max(1, rect.width)));
                  onSeek(Math.max(0, absStart + ratio * clipDur));
                }}
                title="Click to scrub Morph clip timeline"
              >
                <div className="absolute inset-x-0 top-1/2 h-[1px] -translate-y-1/2 bg-[#2c2c34]" />
                {morphKfTimes.map((t, i) => {
                  const pct = Math.min(100, Math.max(0, (t / clipDur) * 100));
                  const active = Math.abs(t - localT) <= 0.05;
                  return (
                    <button
                      key={`${t}_${i}`}
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onSeek?.(Math.max(0, absStart + t));
                      }}
                      style={{ left: `${pct}%` }}
                      className={`absolute top-1/2 h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rotate-45 rounded-[1px] border transition-transform hover:scale-125 ${
                        active
                          ? "border-white bg-[#3b82f6]"
                          : "border-[#3b82f6]/80 bg-[#1e3a5f]"
                      }`}
                      title={`Jump to ${t.toFixed(2)}s`}
                    />
                  );
                })}
                <div
                  style={{ left: `${playheadPct}%` }}
                  className="pointer-events-none absolute inset-y-0 w-[1.5px] -translate-x-1/2 bg-[#f4f4f5]/80"
                />
              </div>
              <div className="flex items-center justify-between text-[10px] text-[#71717a]">
                <span>0.0s</span>
                <span className="mono">{localT.toFixed(2)}s / {clipDur.toFixed(2)}s</span>
              </div>
            </div>
          )}
        </PanelGroup>

        {showKf && (
          <PanelSection title="Style Keyframe Combo" defaultOpen>
            <div className="space-y-2">
              <Button
                variant="secondary"
                size="sm"
                className="h-[26px] w-full justify-center text-[11px]"
                onClick={keyframeMorphWithStyle}
                title="Keyframe morph progress together with fill, stroke, width, dash offset, and shadow"
              >
                ◆ Keyframe Morph + Style
              </Button>
              <div className="grid grid-cols-3 gap-1">
                {comboProps.map((cp) => {
                  const times = layer.prop_keyframes?.[cp.prop] ?? [];
                  const active = times.some((t) => Math.abs(t - localT) <= 0.05);
                  return (
                    <button
                      key={cp.prop}
                      type="button"
                      onClick={() => onTogglePropKeyframe?.(layer.id, cp.prop)}
                      className={`flex h-[22px] items-center justify-center gap-1 rounded-[5px] border px-1.5 text-[10.5px] transition-colors ${
                        active
                          ? "border-[#3b82f6]/60 bg-[#3b82f6]/15 text-[#dbeafe]"
                          : "border-[#23232a] bg-[#141418] text-[#a1a1aa] hover:border-[#32323b] hover:text-[#f4f4f5]"
                      }`}
                      title={`Toggle keyframe for ${cp.prop}`}
                    >
                      <span>{active ? "◆" : "◇"}</span>
                      <span>{cp.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          </PanelSection>
        )}

        <PanelSection title={`Targets (${morph.targets.length})`} defaultOpen>
          <div className="space-y-2">
            <div className="grid grid-cols-2 gap-1.5">
              <RonaSelect
                value=""
                placeholder="+ Preset"
                options={MORPH_PRESET_SHAPES.map((p) => ({ value: p.id, label: p.label }))}
                onChange={(id) => {
                  if (id) addPresetTarget(id);
                }}
              />
              <RonaSelect
                value=""
                placeholder={otherShapeLayers.length > 0 ? "+ Pick Layer" : "No Shapes"}
                disabled={otherShapeLayers.length === 0}
                options={otherShapeLayers.map((l) => ({
                  value: l.id,
                  label: l.name || l.kind,
                }))}
                onChange={(id) => {
                  if (id) addLayerTarget(id);
                }}
              />
            </div>

            {morph.targets.length === 0 ? (
              <div className="rounded-[6px] border border-dashed border-[#2c2c34] bg-[#141418] px-2.5 py-2.5 text-[11px] leading-relaxed text-[#8a8a93]">
                Add one or more target shapes (preset, scene layer, or custom SVG path) to morph from this shape.
              </div>
            ) : (
              <div className="space-y-1.5">
                {morph.targets.map((tgt, idx) => (
                  <div
                    key={tgt.id}
                    className="space-y-1.5 rounded-[6px] border border-[#23232a] bg-[#141418] p-2"
                  >
                    <div className="flex items-center justify-between gap-1.5">
                      <div className="flex min-w-0 items-center gap-1.5">
                        <span className="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-[4px] bg-[#23232a] text-[10px] font-medium text-[#b4b4bd]">
                          {idx + 1}
                        </span>
                        <span className="truncate text-[11.5px] font-medium text-[#e4e4ea]">
                          {tgt.label || `Target ${idx + 1}`}
                        </span>
                        {tgt.source_node_id && (
                          <span
                            className="inline-flex items-center gap-0.5 rounded-[4px] bg-[#23232a] px-1 py-0.5 text-[9.5px] text-[#9c9ca6]"
                            title="Live-linked to scene shape layer"
                          >
                            <HugeiconsIcon icon={LinkIcon} size={10} strokeWidth={1.9} />
                            Live
                          </span>
                        )}
                      </div>
                      <div className="flex shrink-0 items-center gap-0.5">
                        {morph.targets.length > 1 && (
                          <>
                            <IconButton
                              size="sm"
                              variant="ghost"
                              disabled={idx === 0}
                              title="Move Target Up"
                              onClick={() => moveTarget(idx, -1)}
                              className="h-5 w-5 text-[10px]"
                            >
                              ↑
                            </IconButton>
                            <IconButton
                              size="sm"
                              variant="ghost"
                              disabled={idx === morph.targets.length - 1}
                              title="Move Target Down"
                              onClick={() => moveTarget(idx, 1)}
                              className="h-5 w-5 text-[10px]"
                            >
                              ↓
                            </IconButton>
                          </>
                        )}
                        <IconButton
                          size="sm"
                          variant="ghost"
                          title="Remove Target"
                          onClick={() => removeTarget(tgt.id)}
                        >
                          <HugeiconsIcon icon={Delete02Icon} size={11} strokeWidth={1.8} />
                        </IconButton>
                      </div>
                    </div>
                    {!tgt.source_node_id && (
                      <Input
                        value={tgt.d}
                        onChange={(e) => patchTarget(tgt.id, { d: e.target.value })}
                        placeholder="M 0 0 L 100 0 L 100 100 Z"
                        className="h-[26px] font-mono text-[10px]"
                      />
                    )}
                  </div>
                ))}
              </div>
            )}

            <Button
              variant="secondary"
              size="sm"
              className="h-[28px] w-full justify-center gap-1.5"
              onClick={() =>
                updateMorph({
                  enabled: true,
                  targets: [
                    ...morph.targets,
                    {
                      id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
                      label: `Custom SVG ${morph.targets.length + 1}`,
                      d: "M 50 4 L 96 50 L 50 96 L 4 50 Z",
                      view_box: [0, 0, 100, 100],
                      source_node_id: null,
                    },
                  ],
                })
              }
            >
              <HugeiconsIcon icon={Add01Icon} size={12} strokeWidth={2} />
              <span>Add Custom SVG Target</span>
            </Button>
          </div>
        </PanelSection>

        <PanelSection title="Organic Engine" defaultOpen>
          <div className="space-y-1">
            <span className="text-[11px] text-[#8a8a93]">Interpolation</span>
            <SegmentedControl
              value={morph.algorithm}
              options={[
                { value: "organic", label: "Organic" },
                { value: "linear", label: "Linear" },
                { value: "elastic", label: "Elastic" },
              ]}
              onChange={(v) => updateMorph({ algorithm: v as MorphAlgorithm })}
            />
          </div>

          <SelectRow
            label="Liquid Wave"
            value={morph.wave_direction}
            options={[
              { value: "none", label: "None" },
              { value: "left_to_right", label: "Left → Right" },
              { value: "right_to_left", label: "Right → Left" },
              { value: "top_to_bottom", label: "Top → Bottom" },
              { value: "radial_out", label: "Radial Out" },
              { value: "clockwise", label: "Clockwise" },
            ]}
            onChange={(v) =>
              updateMorph({
                wave_direction: v as MorphWaveDirection,
                stagger: v !== "none" && morph.stagger < 0.05 ? 0.35 : morph.stagger,
              })
            }
          />

          {morph.wave_direction !== "none" && (
            <SliderWithBadge
              label="Wave Stagger"
              value={Math.round(morph.stagger * 100)}
              min={0}
              max={85}
              step={1}
              unit="%"
              onChange={(pct) => updateMorph({ stagger: pct / 100 })}
            />
          )}

          <SliderWithBadge
            label="Overshoot"
            value={Math.round(morph.overshoot * 100)}
            min={0}
            max={50}
            step={1}
            unit="%"
            onChange={(pct) => updateMorph({ overshoot: pct / 100 })}
          />

          <SliderWithBadge
            label="Phase Offset"
            value={Math.round(morph.phase_offset * 100)}
            min={0}
            max={100}
            step={1}
            unit="%"
            onChange={(pct) => updateMorph({ phase_offset: pct / 100 })}
          />

          <div className="space-y-1">
            <span className="text-[11px] text-[#8a8a93]">Multi-Part Policy</span>
            <SegmentedControl
              value={morph.subpath_policy}
              options={[
                { value: "centroid", label: "Centroid" },
                { value: "nearest_edge", label: "Edge" },
                { value: "split", label: "Split" },
              ]}
              onChange={(v) => updateMorph({ subpath_policy: v as MorphSubpathPolicy })}
            />
          </div>

          <SwitchRow
            label="Reverse Winding"
            checked={morph.reverse_winding}
            onCheckedChange={(reverse_winding) => updateMorph({ reverse_winding })}
          />
        </PanelSection>
      </div>
    );
  }

  return null;
}
