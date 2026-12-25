import { useEffect, useMemo, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  SparklesIcon,
  TextItalicIcon,
  TextStrikethroughIcon,
  TextUnderlineIcon,
  UndoIcon,
} from "@hugeicons/core-free-icons";
import { FontPicker } from "@/components/FontPicker";
import { formatWeightOptions, TextEditorSection } from "@/components/TextEditorSection";
import {
  Button,
  IconButton,
  PanelEmptyState,
  PanelGroup,
  PanelSection,
  PillToggle,
  RonaSwitch,
  Tooltip,
} from "@/components/ui";
import { ColorPickerRow, ColorSwatchPicker } from "@/components/ui/color-picker";
import { CompactNumberRow, LabeledRow } from "@/components/ui/input";
import {
  ColorPill,
  InspectorRow,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import { SelectRow } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
import { ronaBridge } from "@/lib/rona-bridge";
import type { LayerSummary, SubtitlePresetDescriptor, TextSpanSummary } from "@/lib/rona-types";

export interface TextInspectorPaneProps {
  activeTab: string;
  layer: LayerSummary;
  subtitlePresets?: SubtitlePresetDescriptor[];
  onPatch: (nodeId: string, patch: Record<string, unknown>) => void;
}

type TextStyleState = "base" | "active";

type ActiveStylePatch = Partial<{
  active_fill_hex: string | null;
  active_font_family: string | null;
  active_font_weight: number | null;
  active_italic: boolean | null;
  active_underline: boolean | null;
  active_strikethrough: boolean | null;
  active_scale: number | null;
  active_offset_x: number | null;
  active_offset_y: number | null;
  active_rotation: number | null;
  active_stroke_hex: string | null;
  active_stroke_width: number | null;
  active_shadow_enabled: boolean | null;
  active_shadow_hex: string | null;
  active_shadow_blur: number | null;
  active_shadow_offset_x: number | null;
  active_shadow_offset_y: number | null;
  active_bg_enabled: boolean | null;
  active_bg_hex: string | null;
  active_bg_radius: number | null;
  active_bg_padding_x: number | null;
  active_bg_padding_y: number | null;
}>;

function ResetIconButton({
  label,
  disabled,
  onClick,
}: {
  label: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <Tooltip label={label}>
      <IconButton
        size="sm"
        disabled={disabled}
        onClick={onClick}
        aria-label={label}
        className="h-6 w-6"
      >
        <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
      </IconButton>
    </Tooltip>
  );
}

/**
 * Text domain panel (4 tabs + Base / Active Word state switcher for Subtitles):
 * 1. `typography` — Base: rich-text editor + typography. Active Word: font/weight/decoration overrides + pop motion.
 * 2. `style`      — Base: text appearance + style presets. Active Word: active color, stroke, shadow/glow + presets.
 * 3. `background` — Base: box / per-line background. Active Word: active word pill background.
 * 4. `subtitle`   — Word Highlight activation, even distribution, and per-word timing ranges.
 */
export function TextInspectorPane({
  activeTab,
  layer,
  subtitlePresets = [],
  onPatch,
}: TextInspectorPaneProps) {
  const [editState, setEditState] = useState<TextStyleState>("base");
  const [activeFontWeights, setActiveFontWeights] = useState<number[]>([400, 700]);

  const spans: TextSpanSummary[] = Array.isArray(layer.text_spans) ? layer.text_spans : [];
  const timedSpans = spans.filter(
    (sp) => typeof sp.start_sec === "number" && typeof sp.end_sec === "number"
  );
  const isSubtitleLayer =
    timedSpans.length > 0 ||
    layer.role === "subtitle" ||
    (layer.name ?? "").toLowerCase().includes("subtitle");

  // Auto-reset to "base" when switching to a non-subtitle layer
  useEffect(() => {
    if (!isSubtitleLayer && editState !== "base") {
      setEditState("base");
    }
  }, [isSubtitleLayer, editState, layer.id]);

  const sampleSpan = timedSpans[0] ?? spans[0];
  const activeFillHex = sampleSpan?.active_fill_hex || "#FACC15";
  const activeFontFamily = sampleSpan?.active_font_family ?? "";
  const activeFontWeight = sampleSpan?.active_font_weight ?? null;
  const activeItalic = Boolean(sampleSpan?.active_italic);
  const activeUnderline = Boolean(sampleSpan?.active_underline);
  const activeStrikethrough = Boolean(sampleSpan?.active_strikethrough);
  const activeScale = typeof sampleSpan?.active_scale === "number" ? sampleSpan.active_scale : 1.08;
  const activeOffsetX = typeof sampleSpan?.active_offset_x === "number" ? sampleSpan.active_offset_x : 0;
  const activeOffsetY = typeof sampleSpan?.active_offset_y === "number" ? sampleSpan.active_offset_y : 0;
  const activeRotation = typeof sampleSpan?.active_rotation === "number" ? sampleSpan.active_rotation : 0;
  const activeStrokeW = Math.round(sampleSpan?.active_stroke_width ?? 0);
  const activeStrokeHex = sampleSpan?.active_stroke_hex || "#000000";
  const activeShadowOn = Boolean(sampleSpan?.active_shadow_enabled);
  const activeShadowHex = sampleSpan?.active_shadow_hex || "#00000099";
  const activeShadowBlur = Math.round(sampleSpan?.active_shadow_blur ?? 12);
  const activeShadowOx = Math.round(sampleSpan?.active_shadow_offset_x ?? 0);
  const activeShadowOy = Math.round(sampleSpan?.active_shadow_offset_y ?? 4);
  const activeBgOn = Boolean(sampleSpan?.active_bg_enabled);
  const activeBgHex = sampleSpan?.active_bg_hex || "#FACC15";
  const activeBgRadius = typeof sampleSpan?.active_bg_radius === "number" ? sampleSpan.active_bg_radius : 8;
  const activeBgPadX = typeof sampleSpan?.active_bg_padding_x === "number" ? sampleSpan.active_bg_padding_x : 10;
  const activeBgPadY = typeof sampleSpan?.active_bg_padding_y === "number" ? sampleSpan.active_bg_padding_y : 4;

  const effectiveActiveFont = activeFontFamily || layer.font_family || "Outfit";
  useEffect(() => {
    if (editState !== "active") return;
    let cancelled = false;
    ronaBridge
      .listFontWeights(effectiveActiveFont)
      .then((weights) => {
        if (!cancelled && Array.isArray(weights) && weights.length > 0) {
          setActiveFontWeights(weights);
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [editState, effectiveActiveFont]);

  const activeWeightOptions = useMemo(() => {
    const baseOpts = formatWeightOptions(
      activeFontWeights,
      activeFontWeight ?? undefined
    );
    return [{ value: "inherit", label: "Inherit Base" }, ...baseOpts];
  }, [activeFontWeights, activeFontWeight]);

  const patchAllActiveStyle = (patchStyle: ActiveStylePatch) => {
    const rawWords = (layer.text ?? "").trim().split(/\s+/).filter(Boolean);
    const clipDur = Math.max(0.2, layer.duration ?? 2.0);
    const baseSpans: TextSpanSummary[] =
      spans.length > 0
        ? spans
        : rawWords.map((w, idx) => ({
            text: idx < rawWords.length - 1 ? `${w} ` : w,
            start_sec: Number(((idx / Math.max(1, rawWords.length)) * clipDur).toFixed(3)),
            end_sec: Number((((idx + 1) / Math.max(1, rawWords.length)) * clipDur).toFixed(3)),
          }));
    const nextSpans = baseSpans.map((sp) => ({
      ...sp,
      ...patchStyle,
    }));
    onPatch(layer.id, { text_spans: nextSpans });
  };

  const distributeEvenly = () => {
    const rawWords = (layer.text ?? "").trim().split(/\s+/).filter(Boolean);
    if (rawWords.length === 0) return;
    const clipDur = Math.max(0.2, layer.duration ?? 2.0);
    const slice = clipDur / rawWords.length;
    const nextSpans: TextSpanSummary[] = rawWords.map((word, idx) => ({
      text: idx < rawWords.length - 1 ? `${word} ` : word,
      start_sec: Number((idx * slice).toFixed(3)),
      end_sec: Number(((idx + 1) * slice).toFixed(3)),
      active_fill_hex: activeFillHex,
      active_scale: activeScale,
    }));
    onPatch(layer.id, { text_spans: nextSpans });
  };

  const clearSubtitleTiming = () => {
    const plain = (layer.text ?? "").trim();
    setEditState("base");
    onPatch(layer.id, {
      text_spans: [{ text: plain }],
    });
  };

  const stateSwitcher =
    isSubtitleLayer && activeTab !== "subtitle" ? (
      <div className="mb-2.5">
        <SegmentedControl
          value={editState}
          options={[
            { value: "base", label: "Base" },
            { value: "active", label: "Active Word" },
          ]}
          onChange={(v) => setEditState(v as TextStyleState)}
        />
      </div>
    ) : null;

  const renderPresetsSection = () =>
    subtitlePresets.length > 0 ? (
      <PanelSection title="Style Presets" defaultOpen>
        <div className="grid grid-cols-2 gap-1.5 py-1">
          {subtitlePresets.map((preset) => (
            <Button
              key={preset.id}
              variant="secondary"
              size="sm"
              onClick={() => {
                const rawWords = (layer.text ?? "").trim().split(/\s+/).filter(Boolean);
                const clipDur = Math.max(0.2, layer.duration ?? 2.0);
                const slice = rawWords.length > 0 ? clipDur / rawWords.length : clipDur;
                const nextSpans =
                  isSubtitleLayer && rawWords.length > 0
                    ? rawWords.map((w, idx) => ({
                        text: idx < rawWords.length - 1 ? `${w} ` : w,
                        start_sec: Number((idx * slice).toFixed(3)),
                        end_sec: Number(((idx + 1) * slice).toFixed(3)),
                        active_fill_hex: preset.active_hex || "#FACC15",
                        active_scale: 1.08,
                      }))
                    : undefined;
                onPatch(layer.id, {
                  font_family: preset.font_family,
                  font_size: preset.font_size,
                  font_weight: preset.font_weight,
                  fill_hex: preset.text_hex,
                  stroke_width: preset.stroke_width,
                  stroke_hex: preset.stroke_hex,
                  stroke_align: "outside",
                  text_transform: preset.uppercase ? "uppercase" : "none",
                  text_bg_enabled: Boolean(preset.bg_hex),
                  ...(preset.bg_hex
                    ? {
                        text_bg_hex: preset.bg_hex,
                        text_bg_radius: preset.bg_radius ?? 12,
                        text_bg_padding_x: 16,
                        text_bg_padding_y: 8,
                      }
                    : {}),
                  ...(nextSpans ? { text_spans: nextSpans } : {}),
                });
              }}
              className="h-auto flex-col items-stretch gap-1.5 px-2 py-2 text-left"
            >
              <div
                className="flex h-8 w-full items-center justify-center rounded-[4px] border border-white/10 bg-[#0d0d11] text-[13px] font-bold tracking-tight"
                style={{
                  backgroundColor: preset.bg_hex || "#0d0d11",
                  color: preset.text_hex || "#fafafa",
                  WebkitTextStroke:
                    preset.stroke_width && preset.stroke_width > 0
                      ? `0.6px ${preset.stroke_hex || "#000000"}`
                      : undefined,
                }}
              >
                <span>Aa</span>
                {preset.active_hex && (
                  <span className="ml-0.5" style={{ color: preset.active_hex }}>
                    Bb
                  </span>
                )}
              </div>
              <span className="w-full truncate text-[11px] font-medium text-[#d4d4d8]">
                {preset.label}
              </span>
            </Button>
          ))}
        </div>
      </PanelSection>
    ) : null;

  // ── Tab 1: Typography ──────────────────────────────────────────────────────
  if (activeTab === "typography") {
    if (editState === "active" && isSubtitleLayer) {
      const isTypoOverrideDefault =
        !activeFontFamily &&
        activeFontWeight === null &&
        !activeItalic &&
        !activeUnderline &&
        !activeStrikethrough;
      const isMotionDefault =
        Math.abs(activeScale - 1.0) < 0.005 &&
        Math.abs(activeOffsetX) < 0.1 &&
        Math.abs(activeOffsetY) < 0.1 &&
        Math.abs(activeRotation) < 0.1;

      return (
        <div className="space-y-1">
          {stateSwitcher}
          <PanelSection
            title="Active Typography"
            defaultOpen
            headerRight={
              <ResetIconButton
                label="Reset active typography overrides"
                disabled={isTypoOverrideDefault}
                onClick={() =>
                  patchAllActiveStyle({
                    active_font_family: null,
                    active_font_weight: null,
                    active_italic: null,
                    active_underline: null,
                    active_strikethrough: null,
                  })
                }
              />
            }
          >
            <div className="space-y-1">
              <div className="flex items-center justify-between">
                <span className="text-[11px] text-[#8a8a93]">Font Override</span>
                {activeFontFamily && (
                  <ResetIconButton
                    label="Inherit base font"
                    onClick={() =>
                      patchAllActiveStyle({ active_font_family: null, active_font_weight: null })
                    }
                  />
                )}
              </div>
              <FontPicker
                value={activeFontFamily}
                placeholder={`Inherit (${layer.font_family ?? "Outfit"})`}
                weight={activeFontWeight ?? layer.font_weight ?? 700}
                italic={activeItalic}
                onChange={(nextFamily, onlineWeights) => {
                  if (onlineWeights && onlineWeights.length > 0) {
                    setActiveFontWeights(onlineWeights);
                  }
                  patchAllActiveStyle({ active_font_family: nextFamily });
                }}
              />
            </div>

            <SelectRow
              label="Weight"
              value={activeFontWeight !== null ? String(activeFontWeight) : "inherit"}
              options={activeWeightOptions}
              onChange={(v) =>
                patchAllActiveStyle({
                  active_font_weight: v === "inherit" ? null : Number(v),
                })
              }
            />

            <div className="grid grid-cols-3 gap-1">
              <PillToggle
                active={activeItalic}
                onClick={() => patchAllActiveStyle({ active_italic: !activeItalic })}
                className="h-[26px] gap-1 text-[10.5px]"
              >
                <HugeiconsIcon icon={TextItalicIcon} size={11} strokeWidth={1.8} />
                <span>Italic</span>
              </PillToggle>
              <PillToggle
                active={activeUnderline}
                onClick={() => patchAllActiveStyle({ active_underline: !activeUnderline })}
                className="h-[26px] gap-1 text-[10.5px]"
              >
                <HugeiconsIcon icon={TextUnderlineIcon} size={11} strokeWidth={1.8} />
                <span>Underline</span>
              </PillToggle>
              <PillToggle
                active={activeStrikethrough}
                onClick={() =>
                  patchAllActiveStyle({ active_strikethrough: !activeStrikethrough })
                }
                className="h-[26px] gap-1 text-[10.5px]"
              >
                <HugeiconsIcon icon={TextStrikethroughIcon} size={11} strokeWidth={1.8} />
                <span>Strike</span>
              </PillToggle>
            </div>
          </PanelSection>

          <PanelSection
            title="Active Pop & Motion"
            defaultOpen
            headerRight={
              <ResetIconButton
                label="Reset active word motion"
                disabled={isMotionDefault}
                onClick={() =>
                  patchAllActiveStyle({
                    active_scale: 1.0,
                    active_offset_x: 0,
                    active_offset_y: 0,
                    active_rotation: 0,
                  })
                }
              />
            }
          >
            <SliderWithBadge
              label="Scale"
              value={Math.round(activeScale * 100)}
              min={80}
              max={160}
              step={1}
              unit="%"
              onChange={(pct) =>
                patchAllActiveStyle({ active_scale: Number((pct / 100).toFixed(2)) })
              }
            />

            <CompactNumberRow
              label="Offset X"
              value={Math.round(activeOffsetX)}
              min={-120}
              max={120}
              step={1}
              unit="px"
              onChange={(v) => patchAllActiveStyle({ active_offset_x: v })}
            />

            <CompactNumberRow
              label="Offset Y"
              value={Math.round(activeOffsetY)}
              min={-120}
              max={120}
              step={1}
              unit="px"
              onChange={(v) => patchAllActiveStyle({ active_offset_y: v })}
            />

            <CompactNumberRow
              label="Rotation"
              value={Number(activeRotation.toFixed(1))}
              min={-45}
              max={45}
              step={0.5}
              decimals={1}
              unit="°"
              onChange={(v) => patchAllActiveStyle({ active_rotation: v })}
            />
          </PanelSection>
        </div>
      );
    }

    return (
      <div>
        {stateSwitcher}
        <TextEditorSection layer={layer} onPatch={onPatch} />
      </div>
    );
  }

  // ── Tab 2: Style ───────────────────────────────────────────────────────────
  if (activeTab === "style") {
    if (editState === "active" && isSubtitleLayer) {
      const isActiveStyleDefault =
        activeFillHex.toUpperCase() === "#FACC15" &&
        activeStrokeW === 0 &&
        !activeShadowOn;

      return (
        <div className="space-y-1">
          {stateSwitcher}
          <PanelSection
            title="Active Word Appearance"
            defaultOpen
            headerRight={
              <ResetIconButton
                label="Reset active word appearance"
                disabled={isActiveStyleDefault}
                onClick={() =>
                  patchAllActiveStyle({
                    active_fill_hex: "#FACC15",
                    active_stroke_width: 0,
                    active_shadow_enabled: false,
                  })
                }
              />
            }
          >
            <ColorPickerRow
              label="Active Color"
              value={activeFillHex}
              onChange={(hex) => patchAllActiveStyle({ active_fill_hex: hex })}
            />

            <CompactNumberRow
              label="Stroke"
              value={activeStrokeW}
              min={0}
              max={80}
              step={1}
              unit="px"
              onChange={(v) =>
                patchAllActiveStyle({
                  active_stroke_width: v,
                  active_stroke_hex: activeStrokeHex,
                })
              }
            />

            {activeStrokeW > 0 && (
              <LabeledRow label="Stroke Color">
                <ColorSwatchPicker
                  value={activeStrokeHex}
                  onChange={(hex) =>
                    patchAllActiveStyle({
                      active_stroke_width: activeStrokeW,
                      active_stroke_hex: hex,
                    })
                  }
                />
              </LabeledRow>
            )}

            <SwitchRow
              label="Shadow / Glow"
              checked={activeShadowOn}
              onCheckedChange={(v) =>
                patchAllActiveStyle({
                  active_shadow_enabled: v,
                  ...(v
                    ? {
                        active_shadow_hex: activeShadowHex,
                        active_shadow_blur: activeShadowBlur,
                        active_shadow_offset_x: activeShadowOx,
                        active_shadow_offset_y: activeShadowOy,
                      }
                    : {}),
                })
              }
            />

            {activeShadowOn && (
              <div className="space-y-1.5 pt-0.5">
                <ColorPickerRow
                  label="Shadow Color"
                  value={activeShadowHex}
                  onChange={(hex) =>
                    patchAllActiveStyle({ active_shadow_enabled: true, active_shadow_hex: hex })
                  }
                />
                <StackedSliderRow
                  label="Blur"
                  value={activeShadowBlur}
                  min={0}
                  max={80}
                  step={1}
                  suffix=" px"
                  onChange={(v) =>
                    patchAllActiveStyle({ active_shadow_enabled: true, active_shadow_blur: v })
                  }
                />
                <CompactNumberRow
                  label="Offset X"
                  value={activeShadowOx}
                  min={-120}
                  max={120}
                  step={1}
                  unit="px"
                  onChange={(v) =>
                    patchAllActiveStyle({ active_shadow_enabled: true, active_shadow_offset_x: v })
                  }
                />
                <CompactNumberRow
                  label="Offset Y"
                  value={activeShadowOy}
                  min={-120}
                  max={120}
                  step={1}
                  unit="px"
                  onChange={(v) =>
                    patchAllActiveStyle({ active_shadow_enabled: true, active_shadow_offset_y: v })
                  }
                />
              </div>
            )}
          </PanelSection>

          {renderPresetsSection()}
        </div>
      );
    }

    const strokeW = Math.round(layer.stroke_width ?? 0);
    const shadowOn = Boolean(layer.shadow_enabled);
    const isAppearanceDefault = strokeW === 0 && !shadowOn;

    return (
      <div className="space-y-1">
        {stateSwitcher}
        <PanelSection
          title="Text Appearance"
          defaultOpen
          headerRight={
            <ResetIconButton
              label="Reset text appearance"
              disabled={isAppearanceDefault}
              onClick={() =>
                onPatch(layer.id, {
                  stroke_width: 0,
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
          {layer.fill_hex && (
            <ColorPickerRow
              label="Text Color"
              value={layer.fill_hex}
              onChange={(hex) => onPatch(layer.id, { fill_hex: hex })}
            />
          )}

          <CompactNumberRow
            label="Stroke"
            value={strokeW}
            min={0}
            max={80}
            step={1}
            unit="px"
            onChange={(v) => onPatch(layer.id, { stroke_width: v })}
          />

          {strokeW > 0 && (
            <LabeledRow label="Stroke Color">
              <ColorSwatchPicker
                value={layer.stroke_hex ?? "#ffffff"}
                onChange={(hex) => onPatch(layer.id, { stroke_hex: hex })}
              />
            </LabeledRow>
          )}

          <SwitchRow
            label="Drop Shadow"
            checked={shadowOn}
            onCheckedChange={(v) => onPatch(layer.id, { shadow_enabled: v })}
          />

          {shadowOn && (
            <div className="space-y-1.5 pt-0.5">
              <ColorPickerRow
                label="Shadow Color"
                value={layer.shadow_hex ?? "#00000080"}
                onChange={(hex) => onPatch(layer.id, { shadow_hex: hex })}
              />
              <StackedSliderRow
                label="Blur"
                value={Math.round(layer.shadow_blur ?? 16)}
                min={0}
                max={80}
                step={1}
                suffix=" px"
                onChange={(v) => onPatch(layer.id, { shadow_blur: v })}
              />
              <CompactNumberRow
                label="Offset X"
                value={Math.round(layer.shadow_offset_x ?? 0)}
                min={-200}
                max={200}
                step={1}
                unit="px"
                onChange={(v) => onPatch(layer.id, { shadow_offset_x: v })}
              />
              <CompactNumberRow
                label="Offset Y"
                value={Math.round(layer.shadow_offset_y ?? 4)}
                min={-200}
                max={200}
                step={1}
                unit="px"
                onChange={(v) => onPatch(layer.id, { shadow_offset_y: v })}
              />
            </div>
          )}
        </PanelSection>

        {renderPresetsSection()}
      </div>
    );
  }

  // ── Tab 3: Background ──────────────────────────────────────────────────────
  if (activeTab === "background") {
    if (editState === "active" && isSubtitleLayer) {
      return (
        <div>
          {stateSwitcher}
          <PanelGroup
            title="Active Word Pill"
            headerRight={
              <ResetIconButton
                label="Reset active word background"
                disabled={!activeBgOn}
                onClick={() =>
                  patchAllActiveStyle({
                    active_bg_enabled: false,
                    active_bg_hex: "#FACC15",
                    active_bg_radius: 8,
                    active_bg_padding_x: 10,
                    active_bg_padding_y: 4,
                  })
                }
              />
            }
          >
            <InspectorRow label="Enable">
              <RonaSwitch
                checked={activeBgOn}
                onCheckedChange={(checked) =>
                  patchAllActiveStyle({
                    active_bg_enabled: checked,
                    ...(checked
                      ? {
                          active_bg_hex: activeBgHex,
                          active_bg_radius: activeBgRadius,
                          active_bg_padding_x: activeBgPadX,
                          active_bg_padding_y: activeBgPadY,
                        }
                      : {}),
                  })
                }
              />
            </InspectorRow>

            <InspectorRow label="Fill Color">
              <ColorPill
                value={activeBgHex}
                disabled={!activeBgOn}
                onChange={(hex) =>
                  patchAllActiveStyle({ active_bg_enabled: true, active_bg_hex: hex })
                }
              />
            </InspectorRow>

            <SliderWithBadge
              label="Corner Radius"
              value={activeBgRadius}
              min={0}
              max={64}
              step={1}
              unit="px"
              disabled={!activeBgOn}
              onChange={(next) =>
                patchAllActiveStyle({ active_bg_enabled: true, active_bg_radius: next })
              }
            />

            <InspectorRow label="Padding X">
              <UnitNumberInput
                value={activeBgPadX}
                unit="px"
                min={0}
                max={120}
                disabled={!activeBgOn}
                onChange={(next) =>
                  patchAllActiveStyle({ active_bg_enabled: true, active_bg_padding_x: next })
                }
              />
            </InspectorRow>

            <InspectorRow label="Padding Y">
              <UnitNumberInput
                value={activeBgPadY}
                unit="px"
                min={0}
                max={120}
                disabled={!activeBgOn}
                onChange={(next) =>
                  patchAllActiveStyle({ active_bg_enabled: true, active_bg_padding_y: next })
                }
              />
            </InspectorRow>
          </PanelGroup>
        </div>
      );
    }

    const bgEnabled = Boolean(layer.text_bg_enabled);
    const bgHex = layer.text_bg_hex || "#FBBF24";
    const bgMode: "box" | "per_line" = layer.text_bg_mode === "per_line" ? "per_line" : "box";
    const bgRadius = typeof layer.text_bg_radius === "number" ? layer.text_bg_radius : 12;
    const bgPadX = typeof layer.text_bg_padding_x === "number" ? layer.text_bg_padding_x : 16;
    const bgPadY = typeof layer.text_bg_padding_y === "number" ? layer.text_bg_padding_y : 8;

    return (
      <div>
        {stateSwitcher}
        <PanelGroup
          title="Background"
          headerRight={
            <ResetIconButton
              label="Reset background"
              disabled={!bgEnabled}
              onClick={() =>
                onPatch(layer.id, {
                  text_bg_enabled: false,
                  text_bg_hex: "#FBBF24",
                  text_bg_mode: "box",
                  text_bg_radius: 12,
                  text_bg_padding_x: 16,
                  text_bg_padding_y: 8,
                })
              }
            />
          }
        >
          <InspectorRow label="Enable">
            <RonaSwitch
              checked={bgEnabled}
              onCheckedChange={(checked) =>
                onPatch(layer.id, {
                  text_bg_enabled: checked,
                  ...(checked
                    ? {
                        text_bg_hex: bgHex,
                        text_bg_mode: bgMode,
                        text_bg_radius: bgRadius,
                        text_bg_padding_x: bgPadX,
                        text_bg_padding_y: bgPadY,
                      }
                    : {}),
                })
              }
            />
          </InspectorRow>

          <InspectorRow label="Fill Color">
            <ColorPill
              value={bgHex}
              disabled={!bgEnabled}
              onChange={(hex) =>
                onPatch(layer.id, {
                  text_bg_enabled: true,
                  text_bg_hex: hex,
                })
              }
            />
          </InspectorRow>

          <SegmentedControl
            value={bgMode}
            disabled={!bgEnabled}
            options={[
              { value: "box", label: "Box" },
              { value: "per_line", label: "Per Line" },
            ]}
            onChange={(mode) =>
              onPatch(layer.id, {
                text_bg_enabled: true,
                text_bg_mode: mode,
              })
            }
          />

          <SliderWithBadge
            label="Corner Radius"
            value={bgRadius}
            min={0}
            max={64}
            step={1}
            unit="px"
            disabled={!bgEnabled}
            onChange={(next) =>
              onPatch(layer.id, {
                text_bg_enabled: true,
                text_bg_radius: next,
              })
            }
          />

          <InspectorRow label="Padding X">
            <UnitNumberInput
              value={bgPadX}
              unit="px"
              min={0}
              max={120}
              disabled={!bgEnabled}
              onChange={(next) =>
                onPatch(layer.id, {
                  text_bg_enabled: true,
                  text_bg_padding_x: next,
                })
              }
            />
          </InspectorRow>

          <InspectorRow label="Padding Y">
            <UnitNumberInput
              value={bgPadY}
              unit="px"
              min={0}
              max={120}
              disabled={!bgEnabled}
              onChange={(next) =>
                onPatch(layer.id, {
                  text_bg_enabled: true,
                  text_bg_padding_y: next,
                })
              }
            />
          </InspectorRow>
        </PanelGroup>
      </div>
    );
  }

  // ── Tab 4: Subtitle ────────────────────────────────────────────────────────
  const subtitleTimingOn = timedSpans.length > 0;

  return (
    <div className="space-y-1">
      <PanelSection
        title="Subtitle Timing"
        defaultOpen
        headerRight={
          <ResetIconButton
            label="Clear word timings"
            disabled={!subtitleTimingOn}
            onClick={clearSubtitleTiming}
          />
        }
      >
        <div className="space-y-3 py-1">
          <InspectorRow label="Word Highlight">
            <RonaSwitch
              checked={subtitleTimingOn}
              onCheckedChange={(checked) => {
                if (checked) {
                  distributeEvenly();
                } else {
                  clearSubtitleTiming();
                }
              }}
            />
          </InspectorRow>

          <Button
            variant="secondary"
            size="sm"
            onClick={distributeEvenly}
            className="h-[30px] w-full justify-center gap-1.5"
          >
            <HugeiconsIcon icon={SparklesIcon} size={12} strokeWidth={1.8} />
            <span>Distribute Timing Evenly</span>
          </Button>

          {isSubtitleLayer && (
            <p className="text-[11px] leading-snug text-[#71717a]">
              Switch between Base and Active Word in Typography, Style, or Background to customize active word styling.
            </p>
          )}
        </div>
      </PanelSection>

      <PanelSection title={`Word Timings (${timedSpans.length})`} defaultOpen>
        {timedSpans.length === 0 ? (
          <PanelEmptyState
            title="No word timings yet"
            subtitle="Enable Word Highlight or click Distribute Timing Evenly above to sync words with audio."
          />
        ) : (
          <div className="space-y-1.5 py-1">
            {spans.map((sp, idx) => {
              if (typeof sp.start_sec !== "number" || typeof sp.end_sec !== "number") return null;
              return (
                <div
                  key={`${idx}-${sp.text}`}
                  className="space-y-1.5 rounded-[6px] border border-[#22222a] bg-[#15151a] px-2 py-1.5"
                >
                  <div className="truncate text-[11.5px] font-medium text-[#fafafa]">
                    {sp.text.trim() || "(space)"}
                  </div>
                  <div className="flex items-center justify-between gap-1.5">
                    <UnitNumberInput
                      value={sp.start_sec}
                      unit="s"
                      min={0}
                      max={3600}
                      step={0.05}
                      precision={2}
                      className="h-[24px] w-[104px]"
                      onChange={(nextStart) => {
                        const updated = spans.map((item, i) =>
                          i === idx
                            ? {
                                ...item,
                                start_sec: nextStart,
                                end_sec: Math.max(nextStart + 0.05, item.end_sec ?? nextStart + 0.1),
                              }
                            : item
                        );
                        onPatch(layer.id, { text_spans: updated });
                      }}
                    />
                    <span className="text-[10.5px] text-[#52525b]">→</span>
                    <UnitNumberInput
                      value={sp.end_sec}
                      unit="s"
                      min={0.05}
                      max={3600}
                      step={0.05}
                      precision={2}
                      className="h-[24px] w-[104px]"
                      onChange={(nextEnd) => {
                        const updated = spans.map((item, i) =>
                          i === idx
                            ? { ...item, end_sec: Math.max((item.start_sec ?? 0) + 0.05, nextEnd) }
                            : item
                        );
                        onPatch(layer.id, { text_spans: updated });
                      }}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </PanelSection>
    </div>
  );
}
