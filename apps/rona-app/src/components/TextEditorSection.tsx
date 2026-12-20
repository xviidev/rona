import { useRef } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  TextAlignCenterIcon,
  TextAlignJustifyCenterIcon,
  TextAlignLeftIcon,
  TextAlignRightIcon,
  TextBoldIcon,
  TextItalicIcon,
} from "@hugeicons/core-free-icons";
import { FontPicker } from "@/components/FontPicker";
import { ColorPickerRow, ColorSwatchPicker } from "@/components/ui/color-picker";
import { CompactNumberRow, LabeledRow, SegmentedGroup } from "@/components/ui/input";
import { PanelSection } from "@/components/ui/panel";
import { SelectRow } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
import type { LayerSummary } from "@/lib/rona-types";

const FONT_WEIGHTS: { value: string; label: string }[] = [
  { value: "300", label: "300 Light" },
  { value: "400", label: "400 Regular" },
  { value: "500", label: "500 Medium" },
  { value: "600", label: "600 SemiBold" },
  { value: "700", label: "700 Bold" },
  { value: "800", label: "800 ExtraBold" },
  { value: "900", label: "900 Black" },
];

const TEXT_TRANSFORMS: { value: string; label: string }[] = [
  { value: "none", label: "Normal" },
  { value: "uppercase", label: "UPPERCASE" },
  { value: "lowercase", label: "lowercase" },
  { value: "title_case", label: "Title Case" },
  { value: "capitalize", label: "Capitalize" },
];

interface TextEditorSectionProps {
  layer: LayerSummary;
  onPatch: (nodeId: string, patch: Record<string, unknown>) => void;
}

export function TextEditorSection({ layer, onPatch }: TextEditorSectionProps) {
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  const textValue = layer.text ?? "";
  const charCount = textValue.length;
  const lineCount = textValue.length === 0 ? 1 : textValue.split("\n").length;
  const isBold = (layer.font_weight ?? 700) >= 600;
  const isItalic = Boolean(layer.italic);
  const currentTransform = layer.text_transform ?? "none";
  const currentAlign = layer.text_align ?? "left";
  const currentVAlign = layer.vertical_align ?? "top";
  const currentSizing = layer.text_sizing ?? "auto_width";

  const cssTextTransform: React.CSSProperties["textTransform"] =
    currentTransform === "uppercase"
      ? "uppercase"
      : currentTransform === "lowercase"
        ? "lowercase"
        : currentTransform === "capitalize" || currentTransform === "title_case"
          ? "capitalize"
          : "none";

  const toggleBold = () => {
    onPatch(layer.id, { font_weight: isBold ? 400 : 700 });
  };

  const toggleItalic = () => {
    onPatch(layer.id, { italic: !isItalic });
  };

  const cycleTransform = () => {
    const order = ["none", "uppercase", "lowercase", "title_case"] as const;
    const idx = order.indexOf(currentTransform as (typeof order)[number]);
    const next = order[(idx + 1) % order.length];
    onPatch(layer.id, { text_transform: next });
  };

  const resetFormatting = () => {
    onPatch(layer.id, {
      font_weight: 400,
      italic: false,
      text_transform: "none",
      letter_spacing: 0,
      line_height: 1.2,
      text_align: "left",
      vertical_align: "top",
    });
  };

  const insertExpression = (snippet = "${inputs.judul}") => {
    const el = textareaRef.current;
    if (!el) {
      onPatch(layer.id, { text: textValue + snippet });
      return;
    }
    const start = el.selectionStart ?? textValue.length;
    const end = el.selectionEnd ?? textValue.length;
    const next = textValue.slice(0, start) + snippet + textValue.slice(end);
    onPatch(layer.id, { text: next });
    requestAnimationFrame(() => {
      el.focus();
      const cursor = start + snippet.length;
      el.setSelectionRange(cursor, cursor);
    });
  };

  return (
    <div>
      {/* 1. Editor Teks + Toolbar Format Cepat */}
      <PanelSection
        title="Editor Teks"
        defaultOpen
        headerRight={
          <span className="mono text-[10px] text-[#52525b]">
            {charCount} kar · {lineCount} brs
          </span>
        }
      >
        {/* Formatting Toolbar terpadu */}
        <div className="flex flex-wrap items-center justify-between gap-1 rounded-t-[6px] border border-b-0 border-[#202026] bg-[#18181c] px-1.5 py-1">
          <div className="flex items-center gap-0.5">
            <button
              type="button"
              title="Tebal / Bold (Ctrl+B)"
              onClick={toggleBold}
              className={`inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[4px] border transition-colors ${
                isBold
                  ? "border-[#4f46e5] bg-[#4f46e5]/20 text-[#fafafa]"
                  : "border-transparent text-[#8a8a93] hover:bg-[#22222a] hover:text-[#fafafa]"
              }`}
            >
              <HugeiconsIcon icon={TextBoldIcon} size={12} strokeWidth={2.2} />
            </button>
            <button
              type="button"
              title="Miring / Italic (Ctrl+I)"
              onClick={toggleItalic}
              className={`inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[4px] border transition-colors ${
                isItalic
                  ? "border-[#4f46e5] bg-[#4f46e5]/20 text-[#fafafa]"
                  : "border-transparent text-[#8a8a93] hover:bg-[#22222a] hover:text-[#fafafa]"
              }`}
            >
              <HugeiconsIcon icon={TextItalicIcon} size={12} strokeWidth={2.0} />
            </button>
            <button
              type="button"
              title={`Transformasi huruf (${currentTransform}) — klik untuk ganti`}
              onClick={cycleTransform}
              className={`inline-flex h-6 cursor-pointer items-center justify-center rounded-[4px] border px-1.5 text-[10.5px] font-medium transition-colors ${
                currentTransform !== "none"
                  ? "border-[#4f46e5] bg-[#4f46e5]/20 text-[#fafafa]"
                  : "border-transparent text-[#8a8a93] hover:bg-[#22222a] hover:text-[#fafafa]"
              }`}
            >
              {currentTransform === "uppercase"
                ? "AA"
                : currentTransform === "lowercase"
                  ? "aa"
                  : currentTransform === "title_case" || currentTransform === "capitalize"
                    ? "Ti"
                    : "Aa"}
            </button>
          </div>

          <div className="h-3.5 w-[1px] bg-[#202026]" />

          {/* Quick Alignment */}
          <div className="flex items-center gap-0.5">
            {(
              [
                ["left", TextAlignLeftIcon, "Rata Kiri"],
                ["center", TextAlignCenterIcon, "Rata Tengah"],
                ["right", TextAlignRightIcon, "Rata Kanan"],
                ["justify", TextAlignJustifyCenterIcon, "Rata Kiri-Kanan"],
              ] as const
            ).map(([al, icon, title]) => (
              <button
                key={al}
                type="button"
                title={title}
                onClick={() => onPatch(layer.id, { text_align: al })}
                className={`inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[4px] border transition-colors ${
                  currentAlign === al
                    ? "border-[#383845] bg-[#2a2a34] text-[#fafafa]"
                    : "border-transparent text-[#8a8a93] hover:bg-[#22222a] hover:text-[#fafafa]"
                }`}
              >
                <HugeiconsIcon icon={icon} size={12} strokeWidth={1.9} />
              </button>
            ))}
          </div>

          <div className="flex items-center gap-0.5">
            <button
              type="button"
              title="Sisipkan ekspresi dinamis ${inputs.judul}"
              onClick={() => insertExpression("${inputs.judul}")}
              className="mono inline-flex h-6 cursor-pointer items-center justify-center rounded-[4px] border border-transparent px-1.5 text-[10px] font-medium text-[#a5b4fc] transition-colors hover:border-[#4f46e5]/40 hover:bg-[#4f46e5]/15 hover:text-[#fafafa]"
            >
              {"${}"}
            </button>
            <button
              type="button"
              title="Reset format tipografi"
              onClick={resetFormatting}
              className="cursor-pointer rounded-[4px] px-1.5 py-0.5 text-[10px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
            >
              Reset
            </button>
          </div>
        </div>

        {/* Live-styled Text Editor Surface */}
        <textarea
          ref={textareaRef}
          rows={4}
          value={textValue}
          placeholder="Ketik teks di sini..."
          onChange={(e) => onPatch(layer.id, { text: e.target.value })}
          onKeyDown={(e) => {
            if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "b") {
              e.preventDefault();
              toggleBold();
            } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "i") {
              e.preventDefault();
              toggleItalic();
            }
          }}
          style={{
            fontFamily: layer.font_family ? `"${layer.font_family}", Inter, sans-serif` : undefined,
            fontWeight: layer.font_weight ?? 700,
            fontStyle: isItalic ? "italic" : "normal",
            textTransform: cssTextTransform,
            textAlign: currentAlign,
            letterSpacing: `${Math.max(-2, Math.min(8, (layer.letter_spacing ?? 0) * 0.25))}px`,
            lineHeight: Math.max(1.1, Math.min(2.2, layer.line_height ?? 1.3)),
          }}
          className="w-full resize-y rounded-b-[6px] border border-[#202026] bg-[#16161a] px-2.5 py-2 text-[13px] text-[#fafafa] placeholder:font-normal placeholder:not-italic placeholder:text-[#52525b] focus:border-[#4f46e5] focus:outline-none"
        />
      </PanelSection>

      {/* 2. Tipografi */}
      <PanelSection title="Tipografi" defaultOpen>
        <div className="space-y-1">
          <span className="block text-[11px] text-[#8a8a93]">Font Family</span>
          <FontPicker
            value={layer.font_family ?? "Inter"}
            weight={layer.font_weight ?? 400}
            italic={isItalic}
            onChange={(fam) => onPatch(layer.id, { font_family: fam })}
          />
        </div>

        <CompactNumberRow
          label="Ukuran Font"
          value={Math.round(layer.font_size ?? 48)}
          min={6}
          max={400}
          step={1}
          unit="px"
          onChange={(v) => onPatch(layer.id, { font_size: v })}
        />

        <SelectRow
          label="Ketebalan"
          value={String(layer.font_weight ?? 700)}
          options={FONT_WEIGHTS}
          onChange={(v) => onPatch(layer.id, { font_weight: Number(v) })}
        />

        <CompactNumberRow
          label="Line Height"
          value={Number((layer.line_height ?? 1.2).toFixed(2))}
          min={0.6}
          max={4}
          step={0.05}
          speed={0.05}
          decimals={2}
          onChange={(v) => onPatch(layer.id, { line_height: v })}
        />

        <CompactNumberRow
          label="Letter Spacing"
          value={Number((layer.letter_spacing ?? 0).toFixed(1))}
          min={-20}
          max={60}
          step={0.5}
          speed={0.5}
          decimals={1}
          unit="px"
          onChange={(v) => onPatch(layer.id, { letter_spacing: v })}
        />

        <SelectRow
          label="Transformasi"
          value={currentTransform}
          options={TEXT_TRANSFORMS}
          onChange={(v) => onPatch(layer.id, { text_transform: v })}
        />

        <SegmentedGroup
          label="Perataan Vertikal"
          value={currentVAlign}
          onChange={(v) => onPatch(layer.id, { vertical_align: v })}
          options={[
            { value: "top", label: "Atas" },
            { value: "middle", label: "Tengah" },
            { value: "bottom", label: "Bawah" },
          ]}
        />

        <SegmentedGroup
          label="Mode Ukuran Box"
          value={currentSizing}
          onChange={(v) => onPatch(layer.id, { text_sizing: v })}
          options={[
            { value: "auto_width", label: "Auto W", title: "Point Type: kotak mengikuti lebar teks" },
            { value: "auto_height", label: "Auto H", title: "Lebar tetap (word-wrap), tinggi otomatis" },
            { value: "fixed", label: "Fixed", title: "Area Type: lebar & tinggi terkunci" },
          ]}
        />
      </PanelSection>

      {/* 3. Warna & Gaya Teks */}
      <PanelSection title="Warna & Gaya Teks" defaultOpen>
        {layer.fill_hex && (
          <ColorPickerRow
            label="Warna Teks"
            value={layer.fill_hex}
            onChange={(hex) => onPatch(layer.id, { fill_hex: hex })}
          />
        )}

        <CompactNumberRow
          label="Garis Tepi (Stroke)"
          value={Math.round(layer.stroke_width ?? 0)}
          min={0}
          max={80}
          step={1}
          unit="px"
          onChange={(v) => onPatch(layer.id, { stroke_width: v })}
        />

        {(layer.stroke_width ?? 0) > 0 && (
          <LabeledRow label="Warna Stroke">
            <ColorSwatchPicker
              value={layer.stroke_hex ?? "#ffffff"}
              onChange={(hex) => onPatch(layer.id, { stroke_hex: hex })}
            />
          </LabeledRow>
        )}

        <SwitchRow
          label="Bayangan (Shadow)"
          checked={Boolean(layer.shadow_enabled)}
          onCheckedChange={(v) => onPatch(layer.id, { shadow_enabled: v })}
        />

        {layer.shadow_enabled && (
          <div className="space-y-1.5 pt-0.5">
            <ColorPickerRow
              label="Warna Bayangan"
              value={layer.shadow_hex ?? "#000000"}
              onChange={(hex) => onPatch(layer.id, { shadow_hex: hex })}
            />
            <StackedSliderRow
              label="Blur Bayangan"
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
              value={Math.round(layer.shadow_offset_y ?? 0)}
              min={-200}
              max={200}
              step={1}
              unit="px"
              onChange={(v) => onPatch(layer.id, { shadow_offset_y: v })}
            />
          </div>
        )}
      </PanelSection>
    </div>
  );
}
