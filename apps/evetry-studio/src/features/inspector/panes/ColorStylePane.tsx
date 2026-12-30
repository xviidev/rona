import { ColorIcon, KeyframeIcon, TrashIcon } from "@/components/icons";
import { Button, IconButton } from "@/components/ui/button";
import {
  ColorPill,
  InspectorRow,
  SectionResetButton,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import { PanelGroup, PanelSection } from "@/components/ui/panel";
import { SelectRow } from "@/components/ui/select";
import { RonaSwitch, SwitchRow } from "@/components/ui/switch";
import type { LayerSummary, StudioState } from "@/lib/rona-types";

const BLEND_MODES: Array<{ value: string; label: string }> = [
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
];

interface AdjustParamDef {
  key: string;
  label: string;
  min: number;
  max: number;
  step: number;
  scale?: number;
  unit?: string;
  precision?: number;
}

const LIGHT_PARAMS: AdjustParamDef[] = [
  { key: "exposure", label: "Exposure", min: -3, max: 3, step: 0.05, scale: 1, unit: "EV", precision: 2 },
  { key: "brightness", label: "Brightness", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "contrast", label: "Contrast", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "highlights", label: "Highlights", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "shadows", label: "Shadows", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "whites", label: "Whites", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "blacks", label: "Blacks", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
];

const COLOR_PARAMS: AdjustParamDef[] = [
  { key: "temperature", label: "Temperature", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "tint", label: "Tint", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "saturation", label: "Saturation", min: -1, max: 2, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "vibrance", label: "Vibrance", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
];

const DETAIL_PARAMS: AdjustParamDef[] = [
  { key: "clarity", label: "Clarity", min: -1, max: 1, step: 0.02, scale: 100, unit: "", precision: 0 },
  { key: "fade", label: "Fade", min: 0, max: 1, step: 0.02, scale: 100, unit: "%", precision: 0 },
];

const ALL_ADJUST_KEYS = [
  ...LIGHT_PARAMS,
  ...COLOR_PARAMS,
  ...DETAIL_PARAMS,
].map((p) => p.key);

const COLOR_ADJUST_EFFECT_ID = "base:color_adjust";

export interface ColorStylePaneProps {
  mode?: "forma" | "reel";
  activeTab: string;
  layer?: LayerSummary;
  state: StudioState | null;
  absStart?: number;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onUpdateNodeDirect: (nodeId: string, patch: Record<string, unknown>) => void | Promise<void>;
  onUpdateScene?: (patch: Record<string, unknown>) => void | Promise<void>;
  onAttachLayerEffect?: (parentId: string, effectId: string, name?: string | null) => void;
  onRemoveNodeById?: (nodeId: string) => void;
  onTogglePropKeyframe?: (nodeId: string, prop: string, value?: number) => void;
}

function KfToggleButton({
  active,
  hasTrack,
  title,
  disabled,
  onClick,
}: {
  active: boolean;
  hasTrack: boolean;
  title: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <IconButton
      size="sm"
      disabled={disabled}
      onClick={onClick}
      title={title}
      className="h-5 w-5 shrink-0 rounded-[4px]"
    >
      <KeyframeIcon
        size={11}
        strokeWidth={1.8}
        filled={active}
        className={
          active
            ? "text-[#fafafa]"
            : hasTrack
              ? "text-[#a1a1aa]"
              : "text-[#71717a]"
        }
      />
    </IconButton>
  );
}

function SwatchGrid({
  state,
  onPick,
}: {
  state: StudioState | null;
  onPick: (hex: string) => void;
}) {
  const palettes = state?.palettes ?? [];
  if (palettes.length === 0) return null;

  return (
    <div className="space-y-1.5 border-t border-[#1f1f25] pt-2.5">
      <span className="block text-[11px] text-[#8a8a93]">Swatches</span>
      <div className="flex flex-wrap gap-1.5">
        {palettes.flatMap((pal) =>
          pal.colors.slice(0, 6).map((hex, i) => (
            <Button
              key={`${pal.id}-${i}`}
              variant="ghost"
              size="sm"
              title={`${pal.label} · ${hex}`}
              onClick={() => onPick(hex)}
              className="h-5 w-5 min-w-0 rounded-[4px] border border-white/15 p-0 transition-transform hover:scale-110"
              style={{ backgroundColor: hex }}
            />
          ))
        )}
      </div>
    </div>
  );
}

export function ColorStylePane({
  mode = "forma",
  activeTab,
  layer,
  state,
  absStart = 0,
  onPatchNode,
  onUpdateNodeDirect,
  onUpdateScene,
  onAttachLayerEffect,
  onRemoveNodeById,
  onTogglePropKeyframe,
}: ColorStylePaneProps) {
  const localT = Math.max(0, (state?.clock.time ?? 0) - absStart);
  const showKf = mode === "reel" && Boolean(onTogglePropKeyframe);
  const renderKf = (prop: string, label: string, disabled?: boolean, value?: number) => {
    if (!showKf || !layer) return null;
    const times = layer.prop_keyframes?.[prop] ?? [];
    const active = times.some((t) => Math.abs(t - localT) <= 0.05);
    return (
      <KfToggleButton
        active={active}
        hasTrack={times.length > 0}
        disabled={disabled}
        title={active ? `Remove ${label} keyframe` : `Add ${label} keyframe`}
        onClick={() => onTogglePropKeyframe?.(layer.id, prop, value)}
      />
    );
  };
  // ==================== CANVAS MODE ====================
  if (!layer) {
    if (activeTab !== "fill" || !state || !onUpdateScene) {
      return null;
    }

    const bgHex = state.scene.bg_hex || "#0C0C0F";

    return (
      <PanelGroup
        title="Canvas"
        headerRight={
          <SectionResetButton
            disabled={bgHex.toUpperCase() === "#0C0C0F"}
            onClick={() => onUpdateScene({ bg_hex: "#0C0C0F" })}
          />
        }
      >
        <InspectorRow label="Background">
          <ColorPill
            value={bgHex}
            onChange={(hex) => onUpdateScene({ bg_hex: hex })}
          />
        </InspectorRow>
        <SwatchGrid state={state} onPick={(hex) => onUpdateScene({ bg_hex: hex })} />
      </PanelGroup>
    );
  }

  // ==================== TAB 1: FILL ====================
  if (activeTab === "fill") {
    const fillKind = layer.fill_kind ?? "solid";
    const isSolid = fillKind === "solid";
    const fillHex = layer.fill_hex ?? "#FFFFFF";
    const fillHex2 = layer.fill_hex_2 ?? "#6366F1";
    const fillAngle = Math.round(layer.fill_angle ?? 45);
    const isDefaultFill = isSolid && fillHex.toUpperCase() === "#FFFFFF";

    return (
      <PanelGroup
        title="Fill"
        headerRight={
          <SectionResetButton
            disabled={isDefaultFill}
            onClick={() =>
              onPatchNode(layer.id, {
                fill_kind: "solid",
                fill_hex: "#FFFFFF",
                fill_angle: 45,
              })
            }
          />
        }
      >
        <SegmentedControl
          value={fillKind}
          options={[
            { value: "solid", label: "Solid" },
            { value: "linear", label: "Linear" },
            { value: "radial", label: "Radial" },
            { value: "conic", label: "Conic" },
          ]}
          onChange={(v) => onPatchNode(layer.id, { fill_kind: v })}
        />

        <InspectorRow label={isSolid ? "Color" : "Color 1"}>
          <div className="flex items-center gap-1">
            <ColorPill
              value={fillHex}
              onChange={(hex) => onPatchNode(layer.id, { fill_hex: hex })}
            />
            {renderKf("style.fill", "Fill Color")}
          </div>
        </InspectorRow>

        {!isSolid && (
          <>
            <InspectorRow label="Color 2">
              <ColorPill
                value={fillHex2}
                onChange={(hex) => onPatchNode(layer.id, { fill_hex_2: hex })}
              />
            </InspectorRow>
            {(fillKind === "linear" || fillKind === "conic") && (
              <SliderWithBadge
                label="Angle"
                value={fillAngle}
                min={0}
                max={360}
                step={1}
                unit="°"
                onChange={(v) => onPatchNode(layer.id, { fill_angle: v })}
              />
            )}
          </>
        )}

        <SwatchGrid
          state={state}
          onPick={(hex) => onPatchNode(layer.id, { fill_hex: hex })}
        />
      </PanelGroup>
    );
  }

  // ==================== TAB 2: STROKE & SHADOW ====================
  if (activeTab === "stroke_shadow") {
    const strokeW = Math.round(layer.stroke_width ?? 0);
    const strokeAlign = (layer.stroke_align ??
      (layer.kind === "text" ? "outside" : "center")) as "outside" | "center" | "inside";
    const shadowOn = Boolean(layer.shadow_enabled);
    const innerShadowOn = Boolean(layer.inner_shadow_enabled);
    const supportsInnerShadow = layer.kind !== "text";

    return (
      <div className="space-y-1">
        <PanelSection
          title="Stroke"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={strokeW === 0}
              onClick={() => onPatchNode(layer.id, { stroke_width: 0 })}
            />
          }
        >
          <InspectorRow label="Width">
            <div className="flex items-center gap-1">
              <UnitNumberInput
                value={strokeW}
                unit="px"
                min={0}
                max={80}
                onChange={(v) => onPatchNode(layer.id, { stroke_width: v })}
              />
              {renderKf("style.stroke_width", "Stroke Width", false, strokeW)}
            </div>
          </InspectorRow>
          <InspectorRow label="Color">
            <div className="flex items-center gap-1">
              <ColorPill
                value={layer.stroke_hex ?? "#FFFFFF"}
                disabled={strokeW <= 0}
                onChange={(hex) => onPatchNode(layer.id, { stroke_hex: hex })}
              />
              {renderKf("style.stroke", "Stroke Color", strokeW <= 0)}
            </div>
          </InspectorRow>
          <SegmentedControl
            value={strokeAlign}
            disabled={strokeW <= 0}
            options={[
              { value: "outside", label: "Outside" },
              { value: "center", label: "Center" },
              { value: "inside", label: "Inside" },
            ]}
            onChange={(align) => onPatchNode(layer.id, { stroke_align: align })}
          />
          <InspectorRow label="Style">
            <SegmentedControl
              value={layer.stroke_dash ?? "solid"}
              disabled={strokeW <= 0}
              options={[
                { value: "solid", label: "Solid" },
                { value: "dashed", label: "Dashed" },
                { value: "dotted", label: "Dotted" },
              ]}
              onChange={(dash) => onPatchNode(layer.id, { stroke_dash: dash })}
            />
          </InspectorRow>
          <InspectorRow label="Cap">
            <SegmentedControl
              value={layer.stroke_cap ?? "round"}
              disabled={strokeW <= 0}
              options={[
                { value: "butt", label: "Butt" },
                { value: "round", label: "Round" },
                { value: "square", label: "Square" },
              ]}
              onChange={(cap) => onPatchNode(layer.id, { stroke_cap: cap })}
            />
          </InspectorRow>
          <InspectorRow label="Join">
            <SegmentedControl
              value={layer.stroke_join ?? "round"}
              disabled={strokeW <= 0}
              options={[
                { value: "miter", label: "Miter" },
                { value: "round", label: "Round" },
                { value: "bevel", label: "Bevel" },
              ]}
              onChange={(join) => onPatchNode(layer.id, { stroke_join: join })}
            />
          </InspectorRow>
        </PanelSection>

        <PanelSection
          title="Drop Shadow"
          defaultOpen
          headerRight={
            <SectionResetButton
              label="Reset drop shadow"
              disabled={!shadowOn}
              onClick={() =>
                onPatchNode(layer.id, {
                  shadow_enabled: false,
                  shadow_blur: 16,
                  shadow_offset_x: 0,
                  shadow_offset_y: 4,
                  shadow_hex: "#00000080",
                })
              }
            />
          }
        >
          <SwitchRow
            label="Enable"
            checked={shadowOn}
            onCheckedChange={(v) => onPatchNode(layer.id, { shadow_enabled: v })}
          />
          <InspectorRow label="Color">
            <div className="flex items-center gap-1">
              <ColorPill
                value={layer.shadow_hex ?? "#00000080"}
                disabled={!shadowOn}
                onChange={(hex) => onPatchNode(layer.id, { shadow_hex: hex })}
              />
              {renderKf("style.shadow.color", "Shadow Color", !shadowOn)}
            </div>
          </InspectorRow>
          <div className="flex items-center gap-1">
            <div className="min-w-0 flex-1">
              <SliderWithBadge
                label="Blur"
                value={Math.round(layer.shadow_blur ?? 16)}
                min={0}
                max={80}
                step={1}
                unit="px"
                disabled={!shadowOn}
                onChange={(v) => onPatchNode(layer.id, { shadow_blur: v })}
              />
            </div>
            {renderKf("style.shadow.blur", "Shadow Blur", !shadowOn, Math.round(layer.shadow_blur ?? 16))}
          </div>
          <InspectorRow label="Offset X">
            <div className="flex items-center gap-1">
              <UnitNumberInput
                value={Math.round(layer.shadow_offset_x ?? 0)}
                unit="px"
                min={-200}
                max={200}
                disabled={!shadowOn}
                onChange={(v) => onPatchNode(layer.id, { shadow_offset_x: v })}
              />
              {renderKf(
                "style.shadow.offset_x",
                "Shadow Offset X",
                !shadowOn,
                Math.round(layer.shadow_offset_x ?? 0)
              )}
            </div>
          </InspectorRow>
          <InspectorRow label="Offset Y">
            <div className="flex items-center gap-1">
              <UnitNumberInput
                value={Math.round(layer.shadow_offset_y ?? 4)}
                unit="px"
                min={-200}
                max={200}
                disabled={!shadowOn}
                onChange={(v) => onPatchNode(layer.id, { shadow_offset_y: v })}
              />
              {renderKf(
                "style.shadow.offset_y",
                "Shadow Offset Y",
                !shadowOn,
                Math.round(layer.shadow_offset_y ?? 4)
              )}
            </div>
          </InspectorRow>
        </PanelSection>

        {supportsInnerShadow && (
          <PanelSection
            title="Inner Shadow"
            defaultOpen={innerShadowOn}
            headerRight={
              <SectionResetButton
                label="Reset inner shadow"
                disabled={!innerShadowOn}
                onClick={() =>
                  onPatchNode(layer.id, {
                    inner_shadow_enabled: false,
                    inner_shadow_blur: 10,
                    inner_shadow_spread: 0,
                    inner_shadow_offset_x: 0,
                    inner_shadow_offset_y: 2,
                    inner_shadow_hex: "#00000099",
                  })
                }
              />
            }
          >
            <SwitchRow
              label="Enable"
              checked={innerShadowOn}
              onCheckedChange={(v) => onPatchNode(layer.id, { inner_shadow_enabled: v })}
            />
            <InspectorRow label="Color">
              <ColorPill
                value={layer.inner_shadow_hex ?? "#00000099"}
                disabled={!innerShadowOn}
                onChange={(hex) => onPatchNode(layer.id, { inner_shadow_hex: hex })}
              />
            </InspectorRow>
            <SliderWithBadge
              label="Blur"
              value={Math.round(layer.inner_shadow_blur ?? 10)}
              min={0}
              max={80}
              step={1}
              unit="px"
              disabled={!innerShadowOn}
              onChange={(v) => onPatchNode(layer.id, { inner_shadow_blur: v })}
            />
            <SliderWithBadge
              label="Choke"
              value={Math.round((layer.inner_shadow_spread ?? 0) * 100)}
              min={0}
              max={100}
              step={1}
              unit="%"
              disabled={!innerShadowOn}
              onChange={(pct) =>
                onPatchNode(layer.id, { inner_shadow_spread: pct / 100 })
              }
            />
            <InspectorRow label="Offset X">
              <UnitNumberInput
                value={Math.round(layer.inner_shadow_offset_x ?? 0)}
                unit="px"
                min={-200}
                max={200}
                disabled={!innerShadowOn}
                onChange={(v) => onPatchNode(layer.id, { inner_shadow_offset_x: v })}
              />
            </InspectorRow>
            <InspectorRow label="Offset Y">
              <UnitNumberInput
                value={Math.round(layer.inner_shadow_offset_y ?? 2)}
                unit="px"
                min={-200}
                max={200}
                disabled={!innerShadowOn}
                onChange={(v) => onPatchNode(layer.id, { inner_shadow_offset_y: v })}
              />
            </InspectorRow>
          </PanelSection>
        )}
      </div>
    );
  }

  // ==================== TAB 3: BLEND ====================
  if (activeTab === "blend") {
    const isBlendDefault =
      Math.abs(layer.opacity - 1) < 0.005 && (layer.blend_mode ?? "normal") === "normal";

    return (
      <PanelGroup
        title="Blend"
        headerRight={
          <SectionResetButton
            disabled={isBlendDefault}
            onClick={() => onPatchNode(layer.id, { opacity: 1, blend_mode: "normal" })}
          />
        }
      >
        <div className="flex items-center gap-1">
          <div className="min-w-0 flex-1">
            <SliderWithBadge
              label="Opacity"
              value={Math.round(layer.opacity * 100)}
              min={0}
              max={100}
              step={1}
              unit="%"
              onChange={(pct) => onPatchNode(layer.id, { opacity: pct / 100 })}
            />
          </div>
          {renderKf("style.opacity", "Opacity", false, layer.opacity)}
        </div>
        <SelectRow
          label="Blend Mode"
          value={layer.blend_mode ?? "normal"}
          options={BLEND_MODES}
          onChange={(v) => onPatchNode(layer.id, { blend_mode: v })}
        />
      </PanelGroup>
    );
  }

  // ==================== TAB 4: ADJUST (REAL GPU base:color_adjust) ====================
  if (activeTab === "adjust") {
    const adjustFx = (layer.attached_effects ?? []).find(
      (fx) => fx.effect_id === COLOR_ADJUST_EFFECT_ID
    );

    if (!adjustFx) {
      return (
        <PanelGroup title="Color Adjust">
          <Button
            variant="secondary"
            size="sm"
            disabled={!onAttachLayerEffect}
            onClick={() =>
              onAttachLayerEffect?.(layer.id, COLOR_ADJUST_EFFECT_ID, "Color Adjust")
            }
            className="h-[30px] w-full justify-center gap-1.5"
          >
            <ColorIcon size={13} strokeWidth={1.8} />
            <span>Enable Color Adjust</span>
          </Button>
        </PanelGroup>
      );
    }

    const params = (adjustFx.effect_params ?? {}) as Record<string, unknown>;
    const getVal = (key: string): number => {
      const raw = params[key];
      return typeof raw === "number" && Number.isFinite(raw) ? raw : 0;
    };

    const hasNonZero = ALL_ADJUST_KEYS.some((k) => Math.abs(getVal(k)) > 0.001);

    const setParam = (key: string, val: number) => {
      void onUpdateNodeDirect(adjustFx.id, {
        effect_params: { [key]: val },
      });
    };

    const resetParams = (keys: string[]) => {
      const resetMap: Record<string, number> = {};
      for (const k of keys) resetMap[k] = 0;
      void onUpdateNodeDirect(adjustFx.id, { effect_params: resetMap });
    };

    const renderSlider = (p: AdjustParamDef) => {
      const scale = p.scale ?? 100;
      const raw = getVal(p.key);
      const displayVal = scale === 1 ? Number(raw.toFixed(p.precision ?? 2)) : Math.round(raw * scale);
      return (
        <SliderWithBadge
          key={p.key}
          label={p.label}
          value={displayVal}
          min={Math.round(p.min * scale * 100) / 100}
          max={Math.round(p.max * scale * 100) / 100}
          step={Math.round(p.step * scale * 100) / 100}
          unit={p.unit ?? ""}
          precision={p.precision ?? 0}
          disabled={!adjustFx.visible}
          onChange={(v) => setParam(p.key, scale === 1 ? v : v / scale)}
        />
      );
    };

    return (
      <div className="space-y-1">
        <PanelGroup
          title="Color Adjust"
          headerRight={
            <div className="flex items-center gap-1">
              <RonaSwitch
                checked={adjustFx.visible}
                onCheckedChange={(visible) => void onUpdateNodeDirect(adjustFx.id, { visible })}
              />
              <SectionResetButton
                disabled={!hasNonZero}
                onClick={() => resetParams(ALL_ADJUST_KEYS)}
              />
              {onRemoveNodeById && (
                <IconButton
                  size="sm"
                  title="Remove Color Adjust"
                  onClick={() => onRemoveNodeById(adjustFx.id)}
                  className="h-[22px] w-[22px] rounded-[4px] hover:text-rose-400"
                >
                  <TrashIcon size={12} strokeWidth={1.8} />
                </IconButton>
              )}
            </div>
          }
        >
          <div className="space-y-0">
            <PanelSection
              title="Light"
              defaultOpen
              headerRight={
                <SectionResetButton
                  disabled={LIGHT_PARAMS.every((p) => Math.abs(getVal(p.key)) <= 0.001)}
                  onClick={() => resetParams(LIGHT_PARAMS.map((p) => p.key))}
                />
              }
            >
              {LIGHT_PARAMS.map(renderSlider)}
            </PanelSection>

            <PanelSection
              title="Color"
              defaultOpen
              headerRight={
                <SectionResetButton
                  disabled={COLOR_PARAMS.every((p) => Math.abs(getVal(p.key)) <= 0.001)}
                  onClick={() => resetParams(COLOR_PARAMS.map((p) => p.key))}
                />
              }
            >
              {COLOR_PARAMS.map(renderSlider)}
            </PanelSection>

            <PanelSection
              title="Detail"
              defaultOpen={false}
              headerRight={
                <SectionResetButton
                  disabled={DETAIL_PARAMS.every((p) => Math.abs(getVal(p.key)) <= 0.001)}
                  onClick={() => resetParams(DETAIL_PARAMS.map((p) => p.key))}
                />
              }
            >
              {DETAIL_PARAMS.map(renderSlider)}
            </PanelSection>
          </div>
        </PanelGroup>
      </div>
    );
  }

  return null;
}
