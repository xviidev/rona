import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  CircleIcon,
  CodeIcon,
  SparklesIcon,
  SquareIcon,
} from "@hugeicons/core-free-icons";
import { Button, PillToggle } from "@/components/ui/button";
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
import type { LayerSummary, StudioState } from "@/lib/rona-types";

const SHAPE_KINDS: Array<{
  id: "rect" | "ellipse" | "polygon" | "star" | "line" | "path";
  label: string;
}> = [
  { id: "rect", label: "Persegi" },
  { id: "ellipse", label: "Elips" },
  { id: "polygon", label: "Poligon" },
  { id: "star", label: "Bintang" },
  { id: "line", label: "Garis" },
  { id: "path", label: "Path" },
];

const PATH_PRESETS = [
  { id: "none", label: "Normal" },
  { id: "circle", label: "Lingkaran" },
  { id: "arc_up", label: "Busur Atas" },
  { id: "arc_down", label: "Busur Bawah" },
  { id: "wave", label: "Gelombang" },
  { id: "spiral", label: "Spiral" },
];

export interface ShapePaneProps {
  activeTab: string;
  layer: LayerSummary;
  state: StudioState | null;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
}

export function ShapePane({ activeTab, layer, state, onPatchNode }: ShapePaneProps) {
  const [cornerMode, setCornerMode] = useState<"uniform" | "per_corner">(() => {
    const r = layer.corner_radii;
    if (r && r.length === 4) {
      const allSame = r.every((v) => Math.abs(v - r[0]) < 0.01);
      return allSame ? "uniform" : "per_corner";
    }
    return "uniform";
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

  // ==================== TAB 1: GEOMETRI BENTUK ====================
  if (activeTab === "geometry") {
    const activeShapeKind =
      kind === "ellipse" ||
      kind === "polygon" ||
      kind === "star" ||
      kind === "line" ||
      kind === "path"
        ? kind
        : "rect";

    const sides = layer.shape_sides ?? (isStar ? 5 : 6);
    const innerRatio = layer.shape_inner_radius ?? 0.45;
    const cornerRounding = layer.shape_corner_rounding ?? 0;
    const lineFrom = layer.line_from ?? { x: 0, y: Math.round(layer.h * 0.5) };
    const lineTo = layer.line_to ?? { x: Math.round(layer.w), y: Math.round(layer.h * 0.5) };

    return (
      <div className="space-y-3">
        <PanelGroup title="Bentuk">
          <div className="grid grid-cols-3 gap-1">
            {SHAPE_KINDS.map((sk) => (
              <PillToggle
                key={sk.id}
                active={activeShapeKind === sk.id}
                onClick={() => onPatchNode(layer.id, { shape_kind: sk.id })}
                className="h-7 justify-center gap-1 text-[11px]"
              >
                {sk.id === "rect" && <HugeiconsIcon icon={SquareIcon} size={11} strokeWidth={1.8} />}
                {sk.id === "ellipse" && <HugeiconsIcon icon={CircleIcon} size={11} strokeWidth={1.8} />}
                {sk.id === "star" && <HugeiconsIcon icon={SparklesIcon} size={11} strokeWidth={1.8} />}
                {sk.id === "path" && <HugeiconsIcon icon={CodeIcon} size={11} strokeWidth={1.8} />}
                <span>{sk.label}</span>
              </PillToggle>
            ))}
          </div>
        </PanelGroup>

        <PanelGroup title="Ukuran">
          <InspectorRow label="W">
            <UnitNumberInput
              value={Math.round(layer.w)}
              unit="px"
              min={1}
              max={8192}
              onChange={(v) => onPatchNode(layer.id, { w: v })}
            />
          </InspectorRow>
          <InspectorRow label="H">
            <UnitNumberInput
              value={Math.round(layer.h)}
              unit="px"
              min={1}
              max={8192}
              onChange={(v) => onPatchNode(layer.id, { h: v })}
            />
          </InspectorRow>
        </PanelGroup>

        {(isPolygon || isStar) && (
          <PanelGroup
            title={isStar ? "Bintang" : "Poligon"}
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
              label="Sisi"
              value={sides}
              min={3}
              max={32}
              step={1}
              unit=""
              onChange={(v) => onPatchNode(layer.id, { shape_sides: Math.round(v) })}
            />
            {isStar && (
              <SliderWithBadge
                label="Rasio Dalam"
                value={Math.round(innerRatio * 100)}
                min={5}
                max={95}
                step={1}
                unit="%"
                onChange={(pct) => onPatchNode(layer.id, { shape_inner_radius: pct / 100 })}
              />
            )}
            <SliderWithBadge
              label="Lengkung"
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
            title="Garis"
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
            <InspectorRow label="Mulai X">
              <UnitNumberInput
                value={Math.round(lineFrom.x)}
                unit="px"
                step={1}
                onChange={(v) => onPatchNode(layer.id, { line_from_x: v })}
              />
            </InspectorRow>
            <InspectorRow label="Mulai Y">
              <UnitNumberInput
                value={Math.round(lineFrom.y)}
                unit="px"
                step={1}
                onChange={(v) => onPatchNode(layer.id, { line_from_y: v })}
              />
            </InspectorRow>
            <InspectorRow label="Akhir X">
              <UnitNumberInput
                value={Math.round(lineTo.x)}
                unit="px"
                step={1}
                onChange={(v) => onPatchNode(layer.id, { line_to_x: v })}
              />
            </InspectorRow>
            <InspectorRow label="Akhir Y">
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

  // ==================== TAB 2: SUDUT (CORNER SPEC) ====================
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
        title="Sudut"
        headerRight={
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
        }
      >
        <SegmentedControl
          value={cornerMode}
          options={[
            { value: "uniform", label: "Seragam" },
            { value: "per_corner", label: "Per Sudut" },
          ]}
          onChange={setCornerMode}
        />

        {cornerMode === "uniform" ? (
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
          <div className="space-y-2 pt-0.5">
            <InspectorRow label="Kiri Atas">
              <UnitNumberInput
                value={Math.round(radii[0])}
                unit="px"
                min={0}
                max={400}
                onChange={(v) => onPatchNode(layer.id, { corner_tl: v })}
              />
            </InspectorRow>
            <InspectorRow label="Kanan Atas">
              <UnitNumberInput
                value={Math.round(radii[1])}
                unit="px"
                min={0}
                max={400}
                onChange={(v) => onPatchNode(layer.id, { corner_tr: v })}
              />
            </InspectorRow>
            <InspectorRow label="Kanan Bawah">
              <UnitNumberInput
                value={Math.round(radii[2])}
                unit="px"
                min={0}
                max={400}
                onChange={(v) => onPatchNode(layer.id, { corner_br: v })}
              />
            </InspectorRow>
            <InspectorRow label="Kiri Bawah">
              <UnitNumberInput
                value={Math.round(radii[3])}
                unit="px"
                min={0}
                max={400}
                onChange={(v) => onPatchNode(layer.id, { corner_bl: v })}
              />
            </InspectorRow>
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

  // ==================== TAB 3: PATH (VEKTOR SHAPE & TEKS DI PATH) ====================
  if (activeTab === "path") {
    // Mode A: Teks di Path (untuk node Teks)
    if (isText) {
      const shapeLayers = (state?.layers ?? []).filter(
        (cand) =>
          cand.id !== layer.id &&
          ["rect", "ellipse", "shape", "polygon", "star", "line", "path"].includes(cand.kind)
      );

      return (
        <PanelGroup
          title="Teks di Path"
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
            <span className="text-[11px] text-[#8a8a93]">Ambil Kurva dari Shape</span>
            <RonaSelect
              value=""
              disabled={shapeLayers.length === 0}
              placeholder={
                shapeLayers.length > 0 ? "Pilih shape di kanvas..." : "Belum ada shape di scene"
              }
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
                label="Radius / Ukuran Kurva"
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
                  label="Amplitudo Gelombang"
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
                label="Offset di Kurva"
                value={Math.round((layer.text_path_offset ?? 0) * 100)}
                min={-50}
                max={100}
                step={1}
                suffix="%"
                onChange={(pct) => onPatchNode(layer.id, { text_path_offset: pct / 100 })}
              />

              <StackedSliderRow
                label="Jarak Baseline"
                value={Math.round(layer.text_path_baseline ?? 0)}
                min={-100}
                max={100}
                step={1}
                suffix=" px"
                onChange={(v) => onPatchNode(layer.id, { text_path_baseline: v })}
              />

              <SelectRow
                label="Posisi di Kurva"
                value={layer.text_path_align ?? "baseline"}
                onChange={(v) => onPatchNode(layer.id, { text_path_align: v })}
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
                onChange={(v) => onPatchNode(layer.id, { text_path_side: v })}
                options={[
                  { value: "outside", label: "Luar (Outside)" },
                  { value: "inside", label: "Dalam (Inside)" },
                ]}
              />

              <SegmentedGroup
                label="Efek Orientasi Huruf"
                value={layer.text_path_effect ?? "rainbow"}
                onChange={(v) => onPatchNode(layer.id, { text_path_effect: v })}
                options={[
                  { value: "rainbow", label: "Rainbow" },
                  { value: "stair_step", label: "Stair" },
                  { value: "skew", label: "Skew" },
                ]}
              />

              <SwitchRow
                label="Rentangkan ke Kurva (Fit)"
                checked={Boolean(layer.text_path_fit)}
                onCheckedChange={(v) => onPatchNode(layer.id, { text_path_fit: v })}
              />

              <SwitchRow
                label="Balik Arah Kurva (Flip)"
                checked={Boolean(layer.text_path_flip)}
                onCheckedChange={(v) => onPatchNode(layer.id, { text_path_flip: v })}
              />

              <div className="space-y-1">
                <span className="text-[11px] text-[#8a8a93]">Custom SVG Path (d)</span>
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

    // Mode B: Vektor & Path untuk node Bentuk
    if (!isPath) {
      return (
        <PanelGroup title="Vektor & Path">
          <p className="text-[11.5px] leading-relaxed text-[#8a8a93]">
            Konversi bentuk <span className="font-mono text-[#e4e4e7]">{kind}</span> menjadi kurva
            SVG Path untuk mengedit data path, Fill Rule, dan Trim Path.
          </p>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => onPatchNode(layer.id, { shape_kind: "path" })}
            className="h-[30px] w-full justify-center gap-1.5"
          >
            <HugeiconsIcon icon={CodeIcon} size={12} strokeWidth={1.8} />
            <span>Konversi ke SVG Path</span>
          </Button>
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
          <div className="space-y-1">
            <span className="text-[11px] text-[#8a8a93]">Data Path (SVG d)</span>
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
