import { useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import type { LayerSummary, TextSpanSummary } from "@/lib/rona-types";
import {
  applyStyleToRange,
  applyTextDiffToSpans,
  hasRichSpanFormatting,
  inspectRangeStyle,
  normalizeSpans,
  spansToPlainText,
  type SpanStylePatch,
} from "@/lib/text-spans";

const FONT_WEIGHTS: { value: string; label: string }[] = [
  { value: "300", label: "Light" },
  { value: "400", label: "Regular" },
  { value: "500", label: "Medium" },
  { value: "600", label: "SemiBold" },
  { value: "700", label: "Bold" },
  { value: "800", label: "ExtraBold" },
  { value: "900", label: "Black" },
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
  const [selection, setSelection] = useState<{ start: number; end: number }>({ start: 0, end: 0 });

  // Reset seleksi saat berpindah layer teks lain
  useEffect(() => {
    setSelection({ start: 0, end: 0 });
  }, [layer.id]);

  const baseWeight = layer.font_weight ?? 700;
  const baseItalic = Boolean(layer.italic);
  const baseFillHex = layer.fill_hex ?? "#fafafa";

  const spans = useMemo(
    () => normalizeSpans(layer.text_spans, layer.text ?? ""),
    [layer.text_spans, layer.text]
  );
  const textValue = useMemo(() => spansToPlainText(spans), [spans]);
  const charCount = textValue.length;
  const lineCount = textValue.length === 0 ? 1 : textValue.split("\n").length;

  const hasSelection = selection.end > selection.start && selection.end <= textValue.length;
  const selectedLen = hasSelection ? selection.end - selection.start : 0;

  const rangeStyle = useMemo(
    () =>
      inspectRangeStyle(spans, selection.start, selection.end, {
        font_weight: baseWeight,
        italic: baseItalic,
        fill_hex: baseFillHex,
      }),
    [spans, selection.start, selection.end, baseWeight, baseItalic, baseFillHex]
  );

  const showRichPreview = useMemo(() => hasRichSpanFormatting(spans), [spans]);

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

  const syncSelectionFromDom = useCallback(() => {
    const el = textareaRef.current;
    if (!el) return;
    const start = el.selectionStart ?? 0;
    const end = el.selectionEnd ?? start;
    setSelection((prev) => (prev.start === start && prev.end === end ? prev : { start, end }));
  }, []);

  const restoreSelection = useCallback((start: number, end: number) => {
    requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(start, end);
      setSelection({ start, end });
    });
  }, []);

  const commitSpans = useCallback(
    (nextSpans: TextSpanSummary[]) => {
      onPatch(layer.id, { text_spans: nextSpans });
    },
    [layer.id, onPatch]
  );

  /** Menerapkan format ke rentang yang diseleksi, atau ke seluruh teks jika tidak ada seleksi. */
  const applyFormat = useCallback(
    (patch: SpanStylePatch, docFallback?: Record<string, unknown>) => {
      if (hasSelection) {
        const next = applyStyleToRange(spans, selection.start, selection.end, patch);
        commitSpans(next);
        restoreSelection(selection.start, selection.end);
      } else if (docFallback) {
        // Jika seluruh teks diformat (tanpa seleksi), bersihkan override span yang sama agar konsisten
        const clearPatch: SpanStylePatch = {};
        if ("font_weight" in patch) clearPatch.font_weight = null;
        if ("italic" in patch) clearPatch.italic = false;
        if ("fill_hex" in patch) clearPatch.fill_hex = null;
        if ("underline" in patch) clearPatch.underline = patch.underline;
        if ("strikethrough" in patch) clearPatch.strikethrough = patch.strikethrough;
        const cleaned =
          textValue.length > 0
            ? applyStyleToRange(spans, 0, textValue.length, clearPatch)
            : spans;
        onPatch(layer.id, { ...docFallback, text_spans: cleaned });
      } else if (textValue.length > 0) {
        const next = applyStyleToRange(spans, 0, textValue.length, patch);
        commitSpans(next);
      }
    },
    [hasSelection, spans, selection, commitSpans, restoreSelection, onPatch, layer.id, textValue.length]
  );

  const toggleBold = useCallback(() => {
    const nextWeight = rangeStyle.isBold ? 400 : 700;
    applyFormat({ font_weight: nextWeight }, { font_weight: nextWeight });
  }, [rangeStyle.isBold, applyFormat]);

  const toggleItalic = useCallback(() => {
    const nextItalic = !rangeStyle.isItalic;
    applyFormat({ italic: nextItalic }, { italic: nextItalic });
  }, [rangeStyle.isItalic, applyFormat]);

  const toggleUnderline = useCallback(() => {
    applyFormat({ underline: !rangeStyle.isUnderline });
  }, [rangeStyle.isUnderline, applyFormat]);

  const toggleStrikethrough = useCallback(() => {
    applyFormat({ strikethrough: !rangeStyle.isStrikethrough });
  }, [rangeStyle.isStrikethrough, applyFormat]);

  const handleRangeColor = useCallback(
    (hex: string) => {
      if (hasSelection) {
        applyFormat({ fill_hex: hex });
      } else {
        applyFormat({ fill_hex: null }, { fill_hex: hex });
      }
    },
    [hasSelection, applyFormat]
  );

  const cycleTransform = () => {
    const order = ["none", "uppercase", "lowercase", "title_case"] as const;
    const idx = order.indexOf(currentTransform as (typeof order)[number]);
    const next = order[(idx + 1) % order.length];
    onPatch(layer.id, { text_transform: next });
  };

  const resetFormatting = () => {
    if (hasSelection) {
      const next = applyStyleToRange(spans, selection.start, selection.end, {
        font_weight: null,
        italic: false,
        underline: false,
        strikethrough: false,
        fill_hex: null,
      });
      commitSpans(next);
      restoreSelection(selection.start, selection.end);
    } else {
      const plain: TextSpanSummary[] = [
        { text: textValue, italic: false, underline: false, strikethrough: false },
      ];
      onPatch(layer.id, {
        text_spans: plain,
        font_weight: 400,
        italic: false,
        text_transform: "none",
        letter_spacing: 0,
        line_height: 1.2,
      });
    }
  };

  const insertExpression = (snippet = "${inputs.judul}") => {
    const el = textareaRef.current;
    const start = el?.selectionStart ?? textValue.length;
    const end = el?.selectionEnd ?? textValue.length;
    const nextText = textValue.slice(0, start) + snippet + textValue.slice(end);
    const nextSpans = applyTextDiffToSpans(spans, nextText);
    commitSpans(nextSpans);
    restoreSelection(start + snippet.length, start + snippet.length);
  };

  const handleTextChange = (nextText: string) => {
    const nextSpans = applyTextDiffToSpans(spans, nextText);
    commitSpans(nextSpans);
  };

  // Hitung offset karakter tiap span agar klik pada preview langsung menyeleksi span tersebut
  const spanOffsets = useMemo(() => {
    let acc = 0;
    return spans.map((sp) => {
      const start = acc;
      acc += sp.text.length;
      return { sp, start, end: acc };
    });
  }, [spans]);

  const toolBtnCls = (active: boolean) =>
    `inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[4px] border text-[11px] font-semibold transition-colors ${
      active
        ? "border-[#4f46e5] bg-[#4f46e5]/25 text-[#fafafa]"
        : "border-transparent text-[#9ca3af] hover:bg-[#22222a] hover:text-[#fafafa]"
    }`;

  return (
    <div>
      {/* 1. Editor Teks + Rich Selection Toolbar */}
      <PanelSection
        title="Editor Teks"
        defaultOpen
        headerRight={
          hasSelection ? (
            <span className="rounded bg-[#4f46e5]/20 px-1.5 py-0.5 text-[10px] font-medium text-[#a5b4fc]">
              {selectedLen} dipilih
            </span>
          ) : (
            <span className="mono text-[10px] text-[#52525b]">
              {charCount} kar · {lineCount} brs
            </span>
          )
        }
      >
        <div className="overflow-hidden rounded-[6px] border border-[#202026] bg-[#16161a] focus-within:border-[#4f46e5]">
          {/* Toolbar terstruktur 1 baris rapi (nol wrap berantakan) */}
          <div className="flex items-center justify-between gap-1 border-b border-[#202026] bg-[#18181c] px-1.5 py-1">
            <div className="flex items-center gap-0.5">
              <button
                type="button"
                title={hasSelection ? "Tebal pada teks terpilih (Ctrl+B)" : "Tebal / Bold (Ctrl+B)"}
                onMouseDown={(e) => e.preventDefault()}
                onClick={toggleBold}
                className={toolBtnCls(rangeStyle.isBold)}
              >
                <HugeiconsIcon icon={TextBoldIcon} size={12} strokeWidth={2.2} />
              </button>
              <button
                type="button"
                title={hasSelection ? "Miring pada teks terpilih (Ctrl+I)" : "Miring / Italic (Ctrl+I)"}
                onMouseDown={(e) => e.preventDefault()}
                onClick={toggleItalic}
                className={toolBtnCls(rangeStyle.isItalic)}
              >
                <HugeiconsIcon icon={TextItalicIcon} size={12} strokeWidth={2.0} />
              </button>
              <button
                type="button"
                title={hasSelection ? "Garis bawah pada teks terpilih (Ctrl+U)" : "Garis Bawah / Underline (Ctrl+U)"}
                onMouseDown={(e) => e.preventDefault()}
                onClick={toggleUnderline}
                className={toolBtnCls(rangeStyle.isUnderline)}
              >
                <span className="underline decoration-[1.5px] underline-offset-2">U</span>
              </button>
              <button
                type="button"
                title={hasSelection ? "Coret pada teks terpilih (Ctrl+Shift+X)" : "Coret / Strikethrough (Ctrl+Shift+X)"}
                onMouseDown={(e) => e.preventDefault()}
                onClick={toggleStrikethrough}
                className={toolBtnCls(rangeStyle.isStrikethrough)}
              >
                <span className="line-through decoration-[1.5px]">S</span>
              </button>

              <div className="mx-0.5 h-3.5 w-[1px] bg-[#26262f]" />

              {/* Warna untuk teks terpilih (atau seluruh teks jika tidak ada seleksi) */}
              <div
                title={hasSelection ? "Warna teks terpilih" : "Warna seluruh teks"}
                onMouseDown={(e) => e.preventDefault()}
                className="flex items-center"
              >
                <ColorSwatchPicker
                  value={rangeStyle.fillHex}
                  onChange={handleRangeColor}
                  compact
                />
              </div>
            </div>

            <div className="flex items-center gap-0.5">
              <button
                type="button"
                title={`Transformasi huruf (${currentTransform})`}
                onMouseDown={(e) => e.preventDefault()}
                onClick={cycleTransform}
                className={`inline-flex h-6 cursor-pointer items-center justify-center rounded-[4px] border px-1.5 text-[10px] font-medium transition-colors ${
                  currentTransform !== "none"
                    ? "border-[#4f46e5] bg-[#4f46e5]/25 text-[#fafafa]"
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
              <button
                type="button"
                title="Sisipkan variabel dinamis ${inputs.judul}"
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => insertExpression("${inputs.judul}")}
                className="mono inline-flex h-6 cursor-pointer items-center justify-center rounded-[4px] px-1.5 text-[10px] font-medium text-[#a5b4fc] transition-colors hover:bg-[#4f46e5]/20 hover:text-[#fafafa]"
              >
                {"${}"}
              </button>
              <button
                type="button"
                title={hasSelection ? "Hapus format pada teks terpilih" : "Reset seluruh format teks"}
                onMouseDown={(e) => e.preventDefault()}
                onClick={resetFormatting}
                className="cursor-pointer rounded-[4px] px-1.5 py-0.5 text-[10px] text-[#8a8a93] transition-colors hover:bg-[#22222a] hover:text-[#fafafa]"
              >
                Reset
              </button>
            </div>
          </div>

          {/* Permukaan editor teks utama */}
          <textarea
            ref={textareaRef}
            rows={3}
            value={textValue}
            placeholder="Ketik teks di sini... Blok sebagian teks untuk memformat kata tertentu."
            onChange={(e) => handleTextChange(e.target.value)}
            onSelect={syncSelectionFromDom}
            onKeyUp={syncSelectionFromDom}
            onMouseUp={syncSelectionFromDom}
            onKeyDown={(e) => {
              const mod = e.ctrlKey || e.metaKey;
              if (!mod) return;
              const k = e.key.toLowerCase();
              if (k === "b") {
                e.preventDefault();
                toggleBold();
              } else if (k === "i") {
                e.preventDefault();
                toggleItalic();
              } else if (k === "u") {
                e.preventDefault();
                toggleUnderline();
              } else if (k === "x" && e.shiftKey) {
                e.preventDefault();
                toggleStrikethrough();
              }
            }}
            style={{
              fontFamily: layer.font_family ? `"${layer.font_family}", Inter, sans-serif` : undefined,
              textTransform: cssTextTransform,
              textAlign: currentAlign,
              lineHeight: 1.45,
            }}
            className="block w-full resize-y bg-transparent px-2.5 py-2 text-[12.5px] text-[#fafafa] selection:bg-[#4f46e5]/40 placeholder:text-[#52525b] focus:outline-none"
          />

          {/* Pratinjau format multi-span langsung di bawah editor (klik span untuk menyeleksinya) */}
          {showRichPreview && textValue.length > 0 && (
            <div className="border-t border-[#202026] bg-[#131317] px-2.5 py-1.5">
              <div className="mb-1 flex items-center justify-between text-[9.5px] text-[#6b7280]">
                <span>Pratinjau Format</span>
                <span>Klik potongan untuk pilih</span>
              </div>
              <div
                style={{
                  fontFamily: layer.font_family ? `"${layer.font_family}", Inter, sans-serif` : undefined,
                  textTransform: cssTextTransform,
                  textAlign: currentAlign,
                  lineHeight: 1.4,
                }}
                className="max-h-20 overflow-y-auto whitespace-pre-wrap break-words text-[12px]"
              >
                {spanOffsets.map(({ sp, start, end }, idx) => {
                  const deco = [
                    sp.underline ? "underline" : "",
                    sp.strikethrough ? "line-through" : "",
                  ]
                    .filter(Boolean)
                    .join(" ");
                  const isSelectedSpan = hasSelection && selection.start === start && selection.end === end;
                  return (
                    <span
                      key={idx}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => restoreSelection(start, end)}
                      style={{
                        fontWeight: sp.font_weight ?? baseWeight,
                        fontStyle: sp.italic || baseItalic ? "italic" : "normal",
                        textDecoration: deco || "none",
                        color: sp.fill_hex ?? baseFillHex,
                      }}
                      className={`cursor-pointer rounded-[2px] transition-colors hover:bg-white/10 ${
                        isSelectedSpan ? "bg-[#4f46e5]/30" : ""
                      }`}
                    >
                      {sp.text}
                    </span>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      </PanelSection>

      {/* 2. Tipografi — tata letak ringkas 2 kolom gaya Figma/Illustrator */}
      <PanelSection title="Tipografi" defaultOpen>
        <div className="space-y-1">
          <span className="block text-[11px] text-[#8a8a93]">Font Family</span>
          <FontPicker
            value={layer.font_family ?? "Inter"}
            weight={baseWeight}
            italic={baseItalic}
            onChange={(fam) => onPatch(layer.id, { font_family: fam })}
          />
        </div>

        <div className="grid grid-cols-2 gap-1.5">
          <CompactNumberRow
            label="Ukuran"
            value={Math.round(layer.font_size ?? 48)}
            min={6}
            max={400}
            step={1}
            unit="px"
            onChange={(v) => onPatch(layer.id, { font_size: v })}
          />
          <SelectRow
            label="Tebal"
            value={String(baseWeight)}
            options={FONT_WEIGHTS}
            onChange={(v) => onPatch(layer.id, { font_weight: Number(v) })}
          />
        </div>

        <div className="grid grid-cols-2 gap-1.5">
          <CompactNumberRow
            label="Baris"
            value={Number((layer.line_height ?? 1.2).toFixed(2))}
            min={0.6}
            max={4}
            step={0.05}
            speed={0.05}
            decimals={2}
            onChange={(v) => onPatch(layer.id, { line_height: v })}
          />
          <CompactNumberRow
            label="Spasi"
            value={Number((layer.letter_spacing ?? 0).toFixed(1))}
            min={-20}
            max={60}
            step={0.5}
            speed={0.5}
            decimals={1}
            unit="px"
            onChange={(v) => onPatch(layer.id, { letter_spacing: v })}
          />
        </div>

        <LabeledRow label="Perataan">
          <div className="flex items-center gap-0.5 rounded-[4px] border border-[#202026] bg-[#16161a] p-0.5">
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
                className={`flex h-5 flex-1 cursor-pointer items-center justify-center rounded-[3px] transition-colors ${
                  currentAlign === al
                    ? "bg-[#2a2a34] text-[#fafafa]"
                    : "text-[#8a8a93] hover:bg-[#22222a] hover:text-[#fafafa]"
                }`}
              >
                <HugeiconsIcon icon={icon} size={11} strokeWidth={1.9} />
              </button>
            ))}
          </div>
        </LabeledRow>

        <SegmentedGroup
          label="Vertikal"
          value={currentVAlign}
          onChange={(v) => onPatch(layer.id, { vertical_align: v })}
          options={[
            { value: "top", label: "Atas" },
            { value: "middle", label: "Tengah" },
            { value: "bottom", label: "Bawah" },
          ]}
        />

        <SelectRow
          label="Transformasi"
          value={currentTransform}
          options={TEXT_TRANSFORMS}
          onChange={(v) => onPatch(layer.id, { text_transform: v })}
        />

        <SegmentedGroup
          label="Ukuran Box"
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
            <div className="grid grid-cols-2 gap-1.5">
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
          </div>
        )}
      </PanelSection>
    </div>
  );
}
