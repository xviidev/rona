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

const TEXT_SYNC_DEBOUNCE_MS = 100;

interface TextEditorSectionProps {
  layer: LayerSummary;
  onPatch: (nodeId: string, patch: Record<string, unknown>) => void;
}

/** Signature ringan untuk mendeteksi apakah spans + gaya dasar benar-benar berubah. */
function computeSpansSignature(
  spans: TextSpanSummary[],
  baseWeight: number,
  baseItalic: boolean,
  baseFillHex: string
): string {
  let out = `${baseWeight}|${baseItalic ? 1 : 0}|${baseFillHex}`;
  for (let i = 0; i < spans.length; i++) {
    const s = spans[i];
    out += `\u001f${s.text}\u001e${s.font_weight ?? ""}:${s.italic ? 1 : 0}:${s.underline ? 1 : 0}:${s.strikethrough ? 1 : 0}:${s.fill_hex ?? ""}:${s.font_size ?? ""}:${s.font_family ?? ""}`;
  }
  return out;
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

/** Render DOM anak untuk rich-text spans langsung di dalam satu kotak WYSIWYG. */
function syncSpansToDom(
  root: HTMLElement,
  spans: TextSpanSummary[],
  baseWeight: number,
  baseItalic: boolean,
  baseFillHex: string
): void {
  const frag = document.createDocumentFragment();
  const plain = spansToPlainText(spans);
  if (plain.length === 0) {
    frag.appendChild(document.createTextNode(""));
    root.replaceChildren(frag);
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
    frag.appendChild(el);
  }
  // Browser tidak merender baris kosong di akhir pre-wrap tanpa sentinel <br>
  if (plain.endsWith("\n")) {
    const br = document.createElement("br");
    br.setAttribute("data-rona-sentinel", "1");
    frag.appendChild(br);
  }
  root.replaceChildren(frag);
}

export function TextEditorSection({ layer, onPatch }: TextEditorSectionProps) {
  const editorRef = useRef<HTMLDivElement>(null);
  const [selection, setSelection] = useState<{ start: number; end: number }>({ start: 0, end: 0 });
  const [colorPopoverOpen, setColorPopoverOpen] = useState(false);

  const baseWeight = layer.font_weight ?? 700;
  const baseItalic = Boolean(layer.italic);
  const baseFillHex = layer.fill_hex ?? "#fafafa";

  const propSpans = useMemo(
    () => normalizeSpans(layer.text_spans, layer.text ?? ""),
    [layer.text_spans, layer.text]
  );

  // State lokal otoritatif agar ketikan selalu instan (0ms), tidak ter-overwrite oleh
  // respons async updateNode yang terlambat, dan tidak membangun ulang DOM di tiap ketukan.
  const [localSpans, setLocalSpans] = useState<TextSpanSummary[]>(propSpans);
  const localSpansRef = useRef<TextSpanSummary[]>(propSpans);
  const domSigRef = useRef<string>("");
  const activeLayerIdRef = useRef<string>(layer.id);
  const pendingPatchRef = useRef<{ layerId: string; spans: TextSpanSummary[] } | null>(null);
  const debounceTimerRef = useRef<number | null>(null);
  const isComposingRef = useRef<boolean>(false);
  const onPatchRef = useRef(onPatch);
  onPatchRef.current = onPatch;

  const flushPendingTextPatch = useCallback(() => {
    if (debounceTimerRef.current !== null) {
      window.clearTimeout(debounceTimerRef.current);
      debounceTimerRef.current = null;
    }
    const pending = pendingPatchRef.current;
    if (pending) {
      pendingPatchRef.current = null;
      onPatchRef.current(pending.layerId, { text_spans: pending.spans });
    }
  }, []);

  // Flush ketikan tertunda saat unmount agar tidak ada karakter yang hilang
  useEffect(() => {
    return () => {
      flushPendingTextPatch();
    };
  }, [flushPendingTextPatch]);

  // Saat berpindah layer, flush perubahan layer lama lalu reset editor ke layer baru
  useLayoutEffect(() => {
    if (activeLayerIdRef.current !== layer.id) {
      flushPendingTextPatch();
      activeLayerIdRef.current = layer.id;
      domSigRef.current = "";
      localSpansRef.current = propSpans;
      setLocalSpans(propSpans);
      setSelection({ start: 0, end: 0 });
    }
  }, [layer.id, propSpans, flushPendingTextPatch]);

  const textValue = useMemo(() => spansToPlainText(localSpans), [localSpans]);
  const hasSelection = selection.end > selection.start && selection.end <= textValue.length;

  const rangeStyle = useMemo(
    () =>
      inspectRangeStyle(localSpans, selection.start, selection.end, {
        font_weight: baseWeight,
        italic: baseItalic,
        fill_hex: baseFillHex,
      }),
    [localSpans, selection.start, selection.end, baseWeight, baseItalic, baseFillHex]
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

  // Sinkronkan DOM hanya saat perubahan benar-benar datang dari luar (Undo/Redo, pindah layer,
  // perubahan base style) — JANGAN pernah merusak DOM saat pengguna sedang mengetik.
  useLayoutEffect(() => {
    const el = editorRef.current;
    if (!el) return;
    if (pendingPatchRef.current || isComposingRef.current) return;

    const incomingSig = computeSpansSignature(propSpans, baseWeight, baseItalic, baseFillHex);
    if (incomingSig === domSigRef.current) return;

    const isFocused = document.activeElement === el;
    const savedSel = isFocused ? readEditorSelection(el) : null;

    localSpansRef.current = propSpans;
    setLocalSpans(propSpans);
    syncSpansToDom(el, propSpans, baseWeight, baseItalic, baseFillHex);
    domSigRef.current = incomingSig;

    if (isFocused && savedSel) {
      const maxLen = spansToPlainText(propSpans).length;
      restoreEditorSelection(
        el,
        Math.min(savedSel.start, maxLen),
        Math.min(savedSel.end, maxLen)
      );
    }
  }, [propSpans, baseWeight, baseItalic, baseFillHex]);

  const syncSelectionFromDom = useCallback(() => {
    const el = editorRef.current;
    if (!el) return;
    const sel = readEditorSelection(el);
    if (!sel) return;
    setSelection((prev) =>
      prev.start === sel.start && prev.end === sel.end ? prev : sel
    );
  }, []);

  /** Terapkan perubahan spans yang membutuhkan pembaruan DOM segera (format, Enter, paste). */
  const commitSpansImmediate = useCallback(
    (
      nextSpans: TextSpanSummary[],
      opts?: {
        preserveSel?: { start: number; end: number };
        extraPatch?: Record<string, unknown>;
        nextBaseWeight?: number;
        nextBaseItalic?: boolean;
        nextBaseFillHex?: string;
        refocus?: boolean;
      }
    ) => {
      if (debounceTimerRef.current !== null) {
        window.clearTimeout(debounceTimerRef.current);
        debounceTimerRef.current = null;
      }
      pendingPatchRef.current = null;

      localSpansRef.current = nextSpans;
      setLocalSpans(nextSpans);

      const el = editorRef.current;
      const effWeight = opts?.nextBaseWeight ?? baseWeight;
      const effItalic = opts?.nextBaseItalic ?? baseItalic;
      const effFill = opts?.nextBaseFillHex ?? baseFillHex;

      if (el) {
        syncSpansToDom(el, nextSpans, effWeight, effItalic, effFill);
        domSigRef.current = computeSpansSignature(nextSpans, effWeight, effItalic, effFill);
        if (opts?.preserveSel) {
          const maxLen = spansToPlainText(nextSpans).length;
          const s = Math.min(opts.preserveSel.start, maxLen);
          const e = Math.min(opts.preserveSel.end, maxLen);
          setSelection({ start: s, end: e });
          if (opts.refocus || document.activeElement === el) {
            el.focus();
            restoreEditorSelection(el, s, e);
          }
        }
      }

      onPatch(layer.id, { ...(opts?.extraPatch ?? {}), text_spans: nextSpans });
    },
    [layer.id, onPatch, baseWeight, baseItalic, baseFillHex]
  );

  const applyFormat = useCallback(
    (patch: SpanStylePatch, docFallback?: Record<string, unknown>) => {
      const el = editorRef.current;
      const currentSpans = localSpansRef.current;
      const curLen = spansToPlainText(currentSpans).length;
      const liveSel = (el ? readEditorSelection(el) : null) ?? selection;
      const activeHasSel = liveSel.end > liveSel.start && liveSel.end <= curLen;

      if (activeHasSel) {
        const next = applyStyleToRange(currentSpans, liveSel.start, liveSel.end, patch);
        commitSpansImmediate(next, { preserveSel: liveSel, refocus: true });
      } else if (docFallback) {
        const clearPatch: SpanStylePatch = {};
        if ("font_weight" in patch) clearPatch.font_weight = null;
        if ("italic" in patch) clearPatch.italic = false;
        if ("fill_hex" in patch) clearPatch.fill_hex = null;
        if ("underline" in patch) clearPatch.underline = patch.underline;
        if ("strikethrough" in patch) clearPatch.strikethrough = patch.strikethrough;
        const cleaned =
          curLen > 0 ? applyStyleToRange(currentSpans, 0, curLen, clearPatch) : currentSpans;
        commitSpansImmediate(cleaned, {
          extraPatch: docFallback,
          nextBaseWeight:
            typeof docFallback.font_weight === "number" ? docFallback.font_weight : baseWeight,
          nextBaseItalic:
            typeof docFallback.italic === "boolean" ? docFallback.italic : baseItalic,
          nextBaseFillHex:
            typeof docFallback.fill_hex === "string" ? docFallback.fill_hex : baseFillHex,
        });
      } else if (curLen > 0) {
        const next = applyStyleToRange(currentSpans, 0, curLen, patch);
        commitSpansImmediate(next);
      }
    },
    [selection, commitSpansImmediate, baseWeight, baseItalic, baseFillHex]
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
    const currentSpans = localSpansRef.current;
    const curText = spansToPlainText(currentSpans);
    if (hasSelection) {
      const next = applyStyleToRange(currentSpans, selection.start, selection.end, {
        font_weight: null,
        italic: false,
        underline: false,
        strikethrough: false,
        fill_hex: null,
      });
      commitSpansImmediate(next, { preserveSel: selection, refocus: true });
    } else {
      const plain: TextSpanSummary[] = [
        { text: curText, italic: false, underline: false, strikethrough: false },
      ];
      commitSpansImmediate(plain, {
        extraPatch: {
          font_weight: 400,
          italic: false,
          text_transform: "none",
        },
        nextBaseWeight: 400,
        nextBaseItalic: false,
      });
    }
  }, [hasSelection, selection, commitSpansImmediate]);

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

  const scheduleDebouncedTextPatch = useCallback(
    (nextSpans: TextSpanSummary[]) => {
      pendingPatchRef.current = { layerId: layer.id, spans: nextSpans };
      if (debounceTimerRef.current !== null) {
        window.clearTimeout(debounceTimerRef.current);
      }
      debounceTimerRef.current = window.setTimeout(() => {
        debounceTimerRef.current = null;
        flushPendingTextPatch();
      }, TEXT_SYNC_DEBOUNCE_MS);
    },
    [layer.id, flushPendingTextPatch]
  );

  const handleEditorInput = () => {
    if (isComposingRef.current) return;
    const el = editorRef.current;
    if (!el) return;
    const nextText = (el.textContent ?? "").replace(/\r\n/g, "\n").replace(/\u00a0/g, " ");
    const nextSpans = applyTextDiffToSpans(localSpansRef.current, nextText);
    localSpansRef.current = nextSpans;
    setLocalSpans(nextSpans);
    // Tandai signature DOM saat ini agar echo async dari backend tidak memicu rebuild DOM
    domSigRef.current = computeSpansSignature(nextSpans, baseWeight, baseItalic, baseFillHex);
    scheduleDebouncedTextPatch(nextSpans);
    syncSelectionFromDom();
  };

  const handleCompositionStart = () => {
    isComposingRef.current = true;
  };

  const handleCompositionEnd = () => {
    isComposingRef.current = false;
    handleEditorInput();
  };

  const handleEditorKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    // Blokir semua shortcut global studio (Space, Backspace, Delete, Arrow, Ctrl+A/Z/B, dll.)
    e.stopPropagation();

    if (e.key === "Escape") {
      e.preventDefault();
      flushPendingTextPatch();
      e.currentTarget.blur();
      return;
    }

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
      const curSpans = localSpansRef.current;
      const curText = spansToPlainText(curSpans);
      const sel = readEditorSelection(el) ?? { start: curText.length, end: curText.length };
      const nextText = curText.slice(0, sel.start) + "\n" + curText.slice(sel.end);
      const nextSpans = applyTextDiffToSpans(curSpans, nextText);
      const nextCaret = sel.start + 1;
      commitSpansImmediate(nextSpans, {
        preserveSel: { start: nextCaret, end: nextCaret },
        refocus: true,
      });
    }
  };

  const handleEditorKeyUp = (e: React.KeyboardEvent<HTMLDivElement>) => {
    e.stopPropagation();
    syncSelectionFromDom();
  };

  const handleEditorPaste = (e: React.ClipboardEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.stopPropagation();
    const el = editorRef.current;
    if (!el) return;
    const paste = e.clipboardData.getData("text/plain").replace(/\r\n/g, "\n");
    const curSpans = localSpansRef.current;
    const curText = spansToPlainText(curSpans);
    const sel = readEditorSelection(el) ?? { start: curText.length, end: curText.length };
    const nextText = curText.slice(0, sel.start) + paste + curText.slice(sel.end);
    const nextSpans = applyTextDiffToSpans(curSpans, nextText);
    const nextCaret = sel.start + paste.length;
    commitSpansImmediate(nextSpans, {
      preserveSel: { start: nextCaret, end: nextCaret },
      refocus: true,
    });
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
            onCompositionStart={handleCompositionStart}
            onCompositionEnd={handleCompositionEnd}
            onKeyDown={handleEditorKeyDown}
            onKeyUp={handleEditorKeyUp}
            onPaste={handleEditorPaste}
            onBlur={flushPendingTextPatch}
            onMouseUp={syncSelectionFromDom}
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
