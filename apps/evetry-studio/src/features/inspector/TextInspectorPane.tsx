import { HugeiconsIcon } from "@hugeicons/react";
import { SparklesIcon } from "@hugeicons/core-free-icons";
import { TextEditorSection } from "@/components/TextEditorSection";
import { Button, PanelEmptyState, PanelGroup, PanelSection, RonaSwitch } from "@/components/ui";
import {
  ColorPill,
  InspectorRow,
  SectionResetButton,
  SegmentedControl,
  SliderWithBadge,
  UnitNumberInput,
} from "@/components/ui/inspector-controls";
import type { LayerSummary, SubtitlePresetDescriptor, TextSpanSummary } from "@/lib/rona-types";

export interface TextInspectorPaneProps {
  activeTab: string;
  layer: LayerSummary;
  subtitlePresets?: SubtitlePresetDescriptor[];
  onPatch: (nodeId: string, patch: Record<string, unknown>) => void;
}

/**
 * Panel domain Teks (3 tab):
 * 1. `typography` — Isi teks WYSIWYG, font, ukuran, spasi, perataan, sizing mode.
 * 2. `background` — Datar tanpa lipatan (1 tab = 1 section): Aktifkan Latar, Warna Latar, Kotak / Per Baris, Radius Sudut, Padding X, Padding Y, Reset.
 * 3. `karaoke`    — Gaya kata aktif, preset subtitle cepat, dan daftar timing per kata (semua terbuka default).
 */
export function TextInspectorPane({
  activeTab,
  layer,
  subtitlePresets = [],
  onPatch,
}: TextInspectorPaneProps) {
  if (activeTab === "typography") {
    return <TextEditorSection layer={layer} onPatch={onPatch} />;
  }

  if (activeTab === "background") {
    const bgEnabled = Boolean(layer.text_bg_enabled);
    const bgHex = layer.text_bg_hex || "#FBBF24";
    const bgMode: "box" | "per_line" = layer.text_bg_mode === "per_line" ? "per_line" : "box";
    const bgRadius = typeof layer.text_bg_radius === "number" ? layer.text_bg_radius : 12;
    const bgPadX = typeof layer.text_bg_padding_x === "number" ? layer.text_bg_padding_x : 16;
    const bgPadY = typeof layer.text_bg_padding_y === "number" ? layer.text_bg_padding_y : 8;

    return (
      <PanelGroup
        title="Latar Belakang"
        headerRight={
          <SectionResetButton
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
        <InspectorRow label="Aktifkan Latar">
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

        <InspectorRow label="Warna Latar">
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
            { value: "box", label: "Kotak" },
            { value: "per_line", label: "Per Baris" },
          ]}
          onChange={(mode) =>
            onPatch(layer.id, {
              text_bg_enabled: true,
              text_bg_mode: mode,
            })
          }
        />

        <SliderWithBadge
          label="Radius Sudut"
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
    );
  }

  // Tab: Karaoke & Span Timing
  const spans: TextSpanSummary[] = Array.isArray(layer.text_spans) ? layer.text_spans : [];
  const timedSpans = spans.filter(
    (sp) => typeof sp.start_sec === "number" && typeof sp.end_sec === "number"
  );
  const firstActiveHex =
    timedSpans.find((sp) => sp.active_fill_hex)?.active_fill_hex ||
    spans.find((sp) => sp.active_fill_hex)?.active_fill_hex ||
    "#FACC15";
  const firstActiveScale =
    timedSpans.find((sp) => typeof sp.active_scale === "number")?.active_scale ?? 1.08;

  const updateAllActiveStyle = (patchStyle: { active_fill_hex?: string; active_scale?: number }) => {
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
      active_fill_hex: patchStyle.active_fill_hex ?? sp.active_fill_hex ?? firstActiveHex,
      active_scale: patchStyle.active_scale ?? sp.active_scale ?? firstActiveScale,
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
      active_fill_hex: firstActiveHex,
      active_scale: firstActiveScale,
    }));
    onPatch(layer.id, { text_spans: nextSpans });
  };

  const clearKaraoke = () => {
    const plain = (layer.text ?? "").trim();
    onPatch(layer.id, {
      text_spans: [{ text: plain }],
    });
  };

  return (
    <div className="space-y-1">
      <PanelSection
        title="Gaya Kata Aktif"
        defaultOpen
        headerRight={
          <SectionResetButton
            disabled={timedSpans.length === 0}
            onClick={clearKaraoke}
            label="Hapus"
          />
        }
      >
        <div className="space-y-3 py-1">
          <InspectorRow label="Warna Aktif">
            <ColorPill
              value={firstActiveHex}
              onChange={(hex) => updateAllActiveStyle({ active_fill_hex: hex })}
            />
          </InspectorRow>

          <SliderWithBadge
            label="Skala Kata Aktif"
            value={Math.round(firstActiveScale * 100)}
            min={100}
            max={145}
            step={1}
            unit="%"
            onChange={(pct) =>
              updateAllActiveStyle({ active_scale: Number((pct / 100).toFixed(2)) })
            }
          />

          <Button
            variant="secondary"
            size="sm"
            onClick={distributeEvenly}
            className="h-[30px] w-full justify-center gap-1.5"
          >
            <HugeiconsIcon icon={SparklesIcon} size={12} strokeWidth={1.8} />
            <span>Bagi Waktu Karaoke Rata Per Kata</span>
          </Button>
        </div>
      </PanelSection>

      {subtitlePresets.length > 0 && (
        <PanelSection title="Preset Gaya Subtitle" defaultOpen>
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
                  const nextSpans = rawWords.map((w, idx) => ({
                    text: idx < rawWords.length - 1 ? `${w} ` : w,
                    start_sec: Number((idx * slice).toFixed(3)),
                    end_sec: Number(((idx + 1) * slice).toFixed(3)),
                    active_fill_hex: preset.active_hex || "#FACC15",
                    active_scale: 1.08,
                  }));
                  onPatch(layer.id, {
                    font_family: preset.font_family,
                    font_size: preset.font_size,
                    font_weight: preset.font_weight,
                    fill_hex: preset.fill_hex,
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
                    ...(nextSpans.length > 0 ? { text_spans: nextSpans } : {}),
                  });
                }}
                className="h-auto flex-col items-start gap-1 px-2.5 py-2 text-left"
              >
                <span className="w-full truncate text-[11.5px] font-medium text-[#fafafa]">
                  {preset.name}
                </span>
                <div className="flex items-center gap-1">
                  <span
                    className="h-2.5 w-2.5 rounded-full border border-white/20"
                    style={{ backgroundColor: preset.fill_hex }}
                  />
                  {preset.active_hex && (
                    <span
                      className="h-2.5 w-2.5 rounded-full border border-white/20"
                      style={{ backgroundColor: preset.active_hex }}
                    />
                  )}
                  {preset.bg_hex && (
                    <span
                      className="h-2.5 w-2.5 rounded-full border border-white/20"
                      style={{ backgroundColor: preset.bg_hex }}
                    />
                  )}
                </div>
              </Button>
            ))}
          </div>
        </PanelSection>
      )}

      <PanelSection title={`Timing Per Kata (${timedSpans.length})`} defaultOpen>
        {timedSpans.length === 0 ? (
          <PanelEmptyState
            title="Belum ada timing per kata"
            subtitle="Klik 'Bagi Waktu Karaoke Rata Per Kata' di atas untuk mengaktifkan sorotan kata per kata."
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
                    {sp.text.trim() || "(spasi)"}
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
