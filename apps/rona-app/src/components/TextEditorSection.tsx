import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  EraserIcon,
  TextAlignCenterIcon,
  TextAlignLeftIcon,
  TextAlignRightIcon,
  TextBoldIcon,
  TextItalicIcon,
  TextStrikethroughIcon,
  TextUnderlineIcon,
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
  inspectRangeStyle,
  normalizeSpans,
  spansToPlainText,
  type SpanStylePatch,
} from "@/lib/text-spans";

const FONT_WEIGHTS: { value: string; label: string }[] = [
  { value: "300", label: "Light (300)" },
  { value: "400", label: "Regular (400)" },
  { value: "500", label: "Medium (500)" },
  { value: "600", label: "SemiBold (600)" },
  { value: "700", label: "Bold (700)" },
  { value: "800", label: "ExtraBold (800)" },
  { value: "900", label: "Black (900)" },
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

/** Hitung offset karakter (start, end) dari DOM Selection di dalam elemen contentEditable. */
function readEditorSelection(root: HTMLElement): { start: number; end: number } | null {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0) return null;
  const range = sel.getRangeAt(0);
  if (!root.contains(range.startContainer) || !root.contains(range.endContainer)) {
    return null;
  }
  const measure = (targetNode: Node, targetOffset: number): number => {
    const r = document.createRange();
    r.setStart(root, 0);
    r.setEnd(targetNode, targetOffset);
    return r.toString().length;
  };
  const a = measure(range.startContainer, range.startOffset);
  const b = measure(range.endContainer, range.endOffset);
  return a <= b ? { start: a, end: b } : { start: b, end: a };
}

/** Pulihkan DOM Selection berdasarkan offset karakter (start, end) di dalam elemen contentEditable. */
function restoreEditorSelection(root: HTMLElement, start: number, end: number): void {
  const sel = window.getSelection();
  if (!sel) return;
  const locate = (target: number): { node: Node; offset: number } => {
    let remaining = Math.max(0, target);
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let lastText: Text | null = null;
    while (walker.nextNode()) {
      const textNode = walker.currentNode as Text;
      lastText = textNode;
      const len = textNode.data.length;
      if (remaining <= len) {
        return { node: textNode, offset: remaining };
      }
      remaining -= len;
    }
    if (lastText) {
      return { node: lastText, offset: lastText.data.length };
    }
    return { node: root, offset: root.childNodes.length };
  };
  const sPos = locate(start);
  const ePos = locate(end);
  const range = document.createRange();
  range.setStart(sPos.node, sPos.offset);
  range.setEnd(ePos.node, ePos.offset);
  sel.removeAllRanges();
  sel.addRange(range);
}

/** Render DOM anak untuk rich-text spans langsung di dalam satu kotak WYSIWYG (0 preview terpisah). */
function syncSpansToDom(
  root: HTMLElement,
  spans: TextSpanSummary[],
  baseWeight: number,
  baseItalic: boolean,
  baseFillHex: string
): void {
  root.innerHTML = "";
  const plain = spansToPlainText(spans);
  if (plain.length === 0) {
    root.appendChild(document.createTextNode(""));
    return;
  }
  for (const sp of spans) {
    if (!sp.text) continue;
    const el = document.createElement("span");
    el.textContent = sp.text;
    const w = sp.font_weight ?? baseWeight;
    const it = sp.italic ?? baseItalic;
    const col = sp.fill_hex ?? baseFillHex;
    el.style.fontWeight = String(w);
    el.style.fontStyle = it ? "italic" : "normal";
    el.style.color = col;
    const decs: string[] = [];
    if (sp.underline) decs.push("underline");
    if (sp.strikethrough) decs.push("line-through");
    if (decs.length > 0) {
      el.style.textDecoration = decs.join(" ");
    }
    root.appendChild(el);
  }
}

export function TextEditorSection({ layer, onPatch }: TextEditorSectionProps) {
  const editorRef = useRef<HTMLDivElement>(null);
  const pendingSelRef = useRef<{ start: number; end: number } | null>(null);
  const [selection, setSelection] = useState<{ start: number; end: number }>({ start: 0, end: 0 });
  const [colorPopoverOpen, setColorPopoverOpen] = useState(false);

  useEffect(() => {
    setSelection({ start: 0, end: 0 });
    pendingSelRef.current = null;
  }, [layer.id]);

  const baseWeight = layer.font_weight ?? 700;
  const baseItalic = Boolean(layer.italic);
  const baseFillHex = layer.fill_hex ?? "#fafafa";

  const spans = useMemo(
    () => normalizeSpans(layer.text_spans, layer.text ?? ""),
    [layer.text_spans, layer.text]
  );
  const textValue = useMemo(() => spansToPlainText(spans), [spans]);

  const hasSelection = selection.end > selection.start && selection.end <= textValue.length;

  const rangeStyle = useMemo(
    () =>
      inspectRangeStyle(spans, selection.start, selection.end, {
        font_weight: baseWeight,
        italic: baseItalic,
        fill_hex: baseFillHex,
      }),
    [spans, selection.start, selection.end, baseWeight, baseItalic, baseFillHex]
  );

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

  // Sinkronkan isi rich-text spans langsung ke satu-satunya kotak editor WYSIWYG + jaga caret/seleksi
  useLayoutEffect(() => {
    const el = editorRef.current;
    if (!el) return;
    const isFocused = document.activeElement === el;
    const saved = pendingSelRef.current ?? (isFocused ? readEditorSelection(el) : null);
    syncSpansToDom(el, spans, baseWeight, baseItalic, baseFillHex);
    if (saved) {
      pendingSelRef.current = null;
      const clampedStart = Math.min(saved.start, textValue.length);
      const clampedEnd = Math.min(saved.end, textValue.length);
      if (isFocused) {
        restoreEditorSelection(el, clampedStart, clampedEnd);
      }
    }
  }, [spans, baseWeight, baseItalic, baseFillHex, textValue.length]);

  const syncSelectionFromDom = useCallback(() => {
    const el = editorRef.current;
    if (!el) return;
    const sel = readEditorSelection(el);
    if (!sel) return;
    setSelection((prev) =>
      prev.start === sel.start && prev.end === sel.end ? prev : sel
    );
  }, []);

  const commitSpans = useCallback(
    (nextSpans: TextSpanSummary[], preserveSel?: { start: number; end: number }) => {
      if (preserveSel) {
        pendingSelRef.current = preserveSel;
        setSelection(preserveSel);
      }
      onPatch(layer.id, { text_spans: nextSpans });
    },
    [layer.id, onPatch]
  );

  const applyFormat = useCallback(
    (patch: SpanStylePatch, docFallback?: Record<string, unknown>) => {
      const el = editorRef.current;
      const liveSel = (el ? readEditorSelection(el) : null) ?? selection;
      const activeHasSel = liveSel.end > liveSel.start && liveSel.end <= textValue.length;
      if (activeHasSel) {
        const next = applyStyleToRange(spans, liveSel.start, liveSel.end, patch);
        commitSpans(next, liveSel);
        requestAnimationFrame(() => {
          if (editorRef.current) {
            editorRef.current.focus();
            restoreEditorSelection(editorRef.current, liveSel.start, liveSel.end);
          }
        });
      } else if (docFallback) {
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
    [selection, spans, commitSpans, onPatch, layer.id, textValue.length]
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

  const resetFormatting = useCallback(() => {
    if (hasSelection) {
      const next = applyStyleToRange(spans, selection.start, selection.end, {
        font_weight: null,
        italic: false,
        underline: false,
        strikethrough: false,
        fill_hex: null,
      });
      commitSpans(next, selection);
    } else {
      const plain: TextSpanSummary[] = [
        { text: textValue, italic: false, underline: false, strikethrough: false },
      ];
      onPatch(layer.id, {
        text_spans: plain,
        font_weight: 400,
        italic: false,
        text_transform: "none",
      });
    }
  }, [hasSelection, spans, selection, commitSpans, textValue, onPatch, layer.id]);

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

  const handleEditorInput = () => {
    const el = editorRef.current;
    if (!el) return;
    const curSel = readEditorSelection(el);
    const nextText = (el.textContent ?? "").replace(/\r\n/g, "\n");
    const nextSpans = applyTextDiffToSpans(spans, nextText);
    commitSpans(nextSpans, curSel ?? undefined);
  };

  const handleEditorKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if ((e.ctrlKey || e.metaKey) && !e.altKey) {
      const k = e.key.toLowerCase();
      if (k === "b") {
        e.preventDefault();
        toggleBold();
        return;
      }
      if (k === "i") {
        e.preventDefault();
        toggleItalic();
        return;
      }
      if (k === "u") {
        e.preventDefault();
        toggleUnderline();
        return;
      }
    }
    if (e.key === "Enter") {
      e.preventDefault();
      const el = editorRef.current;
      if (!el) return;
      const sel = readEditorSelection(el) ?? { start: textValue.length, end: textValue.length };
      const nextText = textValue.slice(0, sel.start) + "\n" + textValue.slice(sel.end);
      const nextSpans = applyTextDiffToSpans(spans, nextText);
      const nextCaret = sel.start + 1;
      commitSpans(nextSpans, { start: nextCaret, end: nextCaret });
    }
  };

  const handleEditorPaste = (e: React.ClipboardEvent<HTMLDivElement>) => {
    e.preventDefault();
    const el = editorRef.current;
    if (!el) return;
    const paste = e.clipboardData.getData("text/plain").replace(/\r\n/g, "\n");
    const sel = readEditorSelection(el) ?? { start: textValue.length, end: textValue.length };
    const nextText = textValue.slice(0, sel.start) + paste + textValue.slice(sel.end);
    const nextSpans = applyTextDiffToSpans(spans, nextText);
    const nextCaret = sel.start + paste.length;
    commitSpans(nextSpans, { start: nextCaret, end: nextCaret });
  };

  const toolBtnCls = (active: boolean) =>
    `inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[4px] border transition-colors ${
      active
        ? "border-white/25 bg-[#f4f4f5] text-[#09090b]"
        : "border-transparent text-[#8a8a93] hover:bg-[#22222a] hover:text-[#fafafa]"
    }`;

  return (
    <div className="space-y-3">
      {/* 1. Isi Teks — satu kotak WYSIWYG terpadu persis egui (toolbar di atas + area edit langsung) */}
      <div className="space-y-1.5">
        <span className="block text-[11.5px] text-[#7e7e88]">Isi Teks</span>
        <div className="overflow-hidden rounded-[6px] border border-[#23232a] bg-[#141418] focus-within:border-white/35">
          {/* Toolbar format langsung di bagian atas kotak */}
          <div className="flex items-center gap-0.5 border-b border-[#23232a] bg-[#1a1a20] px-1.5 py-1">
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={toggleBold}
              title="Tebal (Ctrl+B)"
              className={toolBtnCls(rangeStyle.isBold)}
            >
              <HugeiconsIcon icon={TextBoldIcon} size={13} strokeWidth={2} />
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={toggleItalic}
              title="Miring (Ctrl+I)"
              className={toolBtnCls(rangeStyle.isItalic)}
            >
              <HugeiconsIcon icon={TextItalicIcon} size={13} strokeWidth={1.9} />
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={toggleUnderline}
              title="Garis bawah (Ctrl+U)"
              className={toolBtnCls(rangeStyle.isUnderline)}
            >
              <HugeiconsIcon icon={TextUnderlineIcon} size={13} strokeWidth={1.9} />
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={toggleStrikethrough}
              title="Coret"
              className={toolBtnCls(rangeStyle.isStrikethrough)}
            >
              <HugeiconsIcon icon={TextStrikethroughIcon} size={13} strokeWidth={1.9} />
            </button>
            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={resetFormatting}
              title={hasSelection ? "Bersihkan format teks terpilih" : "Bersihkan semua format"}
              className={toolBtnCls(false)}
            >
              <HugeiconsIcon icon={EraserIcon} size={13} strokeWidth={1.8} />
            </button>

            <div className="mx-1 h-3.5 w-px bg-[#26262e]" />

            <button
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setColorPopoverOpen((v) => !v)}
              title={hasSelection ? "Warna teks terpilih" : "Warna teks"}
              className={`inline-flex h-6 cursor-pointer items-center gap-1 rounded-[4px] border px-1.5 transition-colors ${
                colorPopoverOpen
                  ? "border-white/30 bg-[#26262e]"
                  : "border-transparent hover:bg-[#22222a]"
              }`}
            >
              <span
                className="h-3 w-3 rounded-[2.5px] border border-white/30"
                style={{ backgroundColor: rangeStyle.fillHex }}
              />
            </button>
          </div>

          {colorPopoverOpen && (
            <div className="border-b border-[#23232a] bg-[#16161b] px-2 py-1.5">
              <ColorSwatchPicker
                value={rangeStyle.fillHex}
                onChange={(hex) => {
                  handleRangeColor(hex);
                  setColorPopoverOpen(false);
                }}
              />
            </div>
          )}

          {/* Satu-satunya permukaan editor WYSIWYG (langsung ketik & blok teks berformat di sini) */}
          <div
            ref={editorRef}
            contentEditable
            suppressContentEditableWarning
            role="textbox"
            aria-multiline="true"
            aria-label="Isi Teks"
            spellCheck={false}
            onInput={handleEditorInput}
            onKeyDown={handleEditorKeyDown}
            onPaste={handleEditorPaste}
            onMouseUp={syncSelectionFromDom}
            onKeyUp={syncSelectionFromDom}
            onSelect={syncSelectionFromDom}
            style={{
              fontFamily: layer.font_family ? `"${layer.font_family}", sans-serif` : undefined,
              textTransform: cssTextTransform,
              textAlign:
                currentAlign === "center"
                  ? "center"
                  : currentAlign === "right"
                    ? "right"
                    : "left",
            }}
            className="min-h-[76px] max-h-[160px] w-full overflow-y-auto px-2.5 py-2 text-[12.5px] leading-relaxed whitespace-pre-wrap break-words outline-none select-text"
          />
        </div>
      </div>

      {/* 2. Section Tipografi (persis urutan & tata letak egui `forma/inspector/text.rs`) */}
      <PanelSection title="Tipografi" defaultOpen>
        <LabeledRow label="Font">
          <div className="w-[152px]">
            <FontPicker
              value={layer.font_family ?? "Outfit"}
              onChange={(font_family) => onPatch(layer.id, { font_family })}
            />
          </div>
        </LabeledRow>

        <StackedSliderRow
          label="Ukuran Font"
          value={Math.round(layer.font_size ?? 48)}
          min={8}
          max={240}
          step={1}
          suffix=" px"
          onChange={(v) => onPatch(layer.id, { font_size: v })}
        />

        <SelectRow
          label="Ketebalan"
          value={String(baseWeight)}
          options={FONT_WEIGHTS}
          onChange={(v) => onPatch(layer.id, { font_weight: Number(v) })}
        />

        <SelectRow
          label="Kapitalisasi"
          value={currentTransform}
          options={TEXT_TRANSFORMS}
          onChange={(v) => onPatch(layer.id, { text_transform: v })}
        />

        {/* Bar Miring | Garis | Coret persis egui */}
        <div className="grid grid-cols-3 gap-1 rounded-[5px] border border-[#23232a] bg-[#141418] p-[2px]">
          <button
            type="button"
            onClick={toggleItalic}
            className={`inline-flex h-[24px] cursor-pointer items-center justify-center gap-1 rounded-[3.5px] text-[10.5px] transition-colors ${
              rangeStyle.isItalic
                ? "border border-white/15 bg-[#26262e] font-medium text-[#f4f4f5]"
                : "border border-transparent text-[#8a8a93] hover:text-[#e4e4e7]"
            }`}
          >
            <HugeiconsIcon icon={TextItalicIcon} size={11} strokeWidth={1.8} />
            <span>Miring</span>
          </button>
          <button
            type="button"
            onClick={toggleUnderline}
            className={`inline-flex h-[24px] cursor-pointer items-center justify-center gap-1 rounded-[3.5px] text-[10.5px] transition-colors ${
              rangeStyle.isUnderline
                ? "border border-white/15 bg-[#26262e] font-medium text-[#f4f4f5]"
                : "border border-transparent text-[#8a8a93] hover:text-[#e4e4e7]"
            }`}
          >
            <HugeiconsIcon icon={TextUnderlineIcon} size={11} strokeWidth={1.8} />
            <span>Garis</span>
          </button>
          <button
            type="button"
            onClick={toggleStrikethrough}
            className={`inline-flex h-[24px] cursor-pointer items-center justify-center gap-1 rounded-[3.5px] text-[10.5px] transition-colors ${
              rangeStyle.isStrikethrough
                ? "border border-white/15 bg-[#26262e] font-medium text-[#f4f4f5]"
                : "border border-transparent text-[#8a8a93] hover:text-[#e4e4e7]"
            }`}
          >
            <HugeiconsIcon icon={TextStrikethroughIcon} size={11} strokeWidth={1.8} />
            <span>Coret</span>
          </button>
        </div>

        {/* Bar Kiri | Tengah | Kanan persis egui */}
        <div className="grid grid-cols-3 gap-1 rounded-[5px] border border-[#23232a] bg-[#141418] p-[2px]">
          {(
            [
              ["left", TextAlignLeftIcon, "Kiri"],
              ["center", TextAlignCenterIcon, "Tengah"],
              ["right", TextAlignRightIcon, "Kanan"],
            ] as const
          ).map(([al, icon, lbl]) => (
            <button
              key={al}
              type="button"
              title={`Rata ${lbl}`}
              onClick={() => onPatch(layer.id, { text_align: al })}
              className={`inline-flex h-[24px] cursor-pointer items-center justify-center gap-1 rounded-[3.5px] text-[10.5px] transition-colors ${
                currentAlign === al
                  ? "border border-white/15 bg-[#26262e] font-medium text-[#f4f4f5]"
                  : "border border-transparent text-[#8a8a93] hover:text-[#e4e4e7]"
              }`}
            >
              <HugeiconsIcon icon={icon} size={11} strokeWidth={1.7} />
              <span>{lbl}</span>
            </button>
          ))}
        </div>

        <CompactNumberRow
          label="Jarak Huruf"
          value={Number((layer.letter_spacing ?? 0).toFixed(1))}
          min={-20}
          max={60}
          step={0.5}
          speed={0.5}
          decimals={1}
          unit="px"
          onChange={(v) => onPatch(layer.id, { letter_spacing: v })}
        />

        <CompactNumberRow
          label="Tinggi Baris"
          value={Number((layer.line_height ?? 1.2).toFixed(2))}
          min={0.6}
          max={4}
          step={0.05}
          speed={0.05}
          decimals={2}
          unit="x"
          onChange={(v) => onPatch(layer.id, { line_height: v })}
        />

        <SegmentedGroup
          value={currentVAlign}
          onChange={(v) => onPatch(layer.id, { vertical_align: v })}
          options={[
            { value: "top", label: "Atas" },
            { value: "middle", label: "Tengah" },
            { value: "bottom", label: "Bawah" },
          ]}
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
