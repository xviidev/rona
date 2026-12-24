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
  UndoIcon,
} from "@hugeicons/core-free-icons";
import { FontPicker } from "@/components/FontPicker";
import { IconButton, PillToggle } from "@/components/ui/button";
import { ColorSwatchPicker } from "@/components/ui/color-picker";
import { CompactNumberRow, SegmentedGroup } from "@/components/ui/input";
import { SegmentedControl } from "@/components/ui/inspector-controls";
import { PanelSection } from "@/components/ui/panel";
import { SelectRow } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { Tooltip } from "@/components/ui/tooltip";
import { ronaBridge } from "@/lib/rona-bridge";
import type { LayerSummary, TextSpanSummary } from "@/lib/rona-types";
import {
  applyStyleToRange,
  applyTextDiffToSpans,
  inspectRangeStyle,
  normalizeSpans,
  spansToPlainText,
  type SpanStylePatch,
} from "@/lib/text-spans";

const EDITOR_DEFAULT_COLOR = "#fafafa";

const WEIGHT_NAMES: Record<number, string> = {
  100: "Thin (100)",
  200: "ExtraLight (200)",
  300: "Light (300)",
  400: "Regular (400)",
  500: "Medium (500)",
  600: "SemiBold (600)",
  700: "Bold (700)",
  800: "ExtraBold (800)",
  900: "Black (900)",
};

export function formatWeightOptions(weights: number[], currentWeight?: number): { value: string; label: string }[] {
  const unique = new Set<number>(
    weights.length > 0 ? weights : [400, 700]
  );
  if (typeof currentWeight === "number" && currentWeight >= 100 && currentWeight <= 900) {
    unique.add(currentWeight);
  }
  return Array.from(unique)
    .sort((a, b) => a - b)
    .map((w) => ({
      value: String(w),
      label: WEIGHT_NAMES[w] ?? `Weight (${w})`,
    }));
}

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

/** Lightweight signature to detect external span or base-weight/italic changes. */
function computeSpansSignature(
  spans: TextSpanSummary[],
  baseWeight: number,
  baseItalic: boolean
): string {
  let out = `${baseWeight}|${baseItalic ? 1 : 0}`;
  for (let i = 0; i < spans.length; i++) {
    const s = spans[i];
    out += `\u001f${s.text}\u001e${s.font_weight ?? ""}:${s.italic ? 1 : 0}:${s.underline ? 1 : 0}:${s.strikethrough ? 1 : 0}:${s.fill_hex ?? ""}:${s.font_size ?? ""}:${s.font_family ?? ""}`;
  }
  return out;
}

/** Read character offsets (start, end) from the DOM Selection inside contentEditable. */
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

/** Restore DOM Selection by character offsets inside contentEditable. */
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

/**
 * Render formatted rich-text spans into the editor box.
 * Default text color is always white (#fafafa); only explicit per-span rich-text
 * colors (`sp.fill_hex`) override it.
 */
function syncSpansToDom(
  root: HTMLElement,
  spans: TextSpanSummary[],
  baseWeight: number,
  baseItalic: boolean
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
    const col = sp.fill_hex || EDITOR_DEFAULT_COLOR;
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
  const [availableWeights, setAvailableWeights] = useState<number[]>([400, 700]);

  const fontFamily = layer.font_family ?? "Outfit";
  const baseWeight = layer.font_weight ?? 700;
  const baseItalic = Boolean(layer.italic);

  // Dynamically query real available font weights from FontRegistry whenever fontFamily changes
  useEffect(() => {
    let cancelled = false;
    ronaBridge
      .listFontWeights(fontFamily)
      .then((weights) => {
        if (!cancelled && Array.isArray(weights) && weights.length > 0) {
          setAvailableWeights(weights);
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [fontFamily]);

  const weightOptions = useMemo(
    () => formatWeightOptions(availableWeights, baseWeight),
    [availableWeights, baseWeight]
  );

  const propSpans = useMemo(
    () => normalizeSpans(layer.text_spans, layer.text ?? ""),
    [layer.text_spans, layer.text]
  );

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

  useEffect(() => {
    return () => {
      flushPendingTextPatch();
    };
  }, [flushPendingTextPatch]);

  useLayoutEffect(() => {
    if (activeLayerIdRef.current !== layer.id) {
      flushPendingTextPatch();
      activeLayerIdRef.current = layer.id;
      domSigRef.current = "";
      localSpansRef.current = propSpans;
      setLocalSpans(propSpans);
      setSelection({ start: 0, end: 0 });
      setColorPopoverOpen(false);
    }
  }, [layer.id, propSpans, flushPendingTextPatch]);

  const textValue = useMemo(() => spansToPlainText(localSpans), [localSpans]);
  const hasSelection = selection.end > selection.start && selection.end <= textValue.length;

  useEffect(() => {
    if (!hasSelection && colorPopoverOpen) {
      setColorPopoverOpen(false);
    }
  }, [hasSelection, colorPopoverOpen]);

  const rangeStyle = useMemo(
    () =>
      inspectRangeStyle(localSpans, selection.start, selection.end, {
        font_weight: baseWeight,
        italic: baseItalic,
        fill_hex: EDITOR_DEFAULT_COLOR,
      }),
    [localSpans, selection.start, selection.end, baseWeight, baseItalic]
  );

  const currentTransform = layer.text_transform ?? "none";
  const currentAlign = layer.text_align ?? "left";
  const currentVAlign = layer.vertical_align ?? "top";
  const currentSizing = layer.text_sizing ?? "auto_width";
  const currentOverflow = layer.text_overflow ?? "wrap";

  const isTypographyDefault =
    fontFamily === "Outfit" &&
    Math.round(layer.font_size ?? 48) === 48 &&
    baseWeight === 700 &&
    !baseItalic &&
    currentTransform === "none" &&
    currentAlign === "left" &&
    currentVAlign === "top" &&
    Math.abs(layer.letter_spacing ?? 0) < 0.01 &&
    Math.abs((layer.line_height ?? 1.2) - 1.2) < 0.01 &&
    currentSizing === "auto_width" &&
    currentOverflow === "wrap";

  useLayoutEffect(() => {
    const el = editorRef.current;
    if (!el) return;
    if (pendingPatchRef.current || isComposingRef.current) return;

    const incomingSig = computeSpansSignature(propSpans, baseWeight, baseItalic);
    if (incomingSig === domSigRef.current) return;

    const isFocused = document.activeElement === el;
    const savedSel = isFocused ? readEditorSelection(el) : null;

    localSpansRef.current = propSpans;
    setLocalSpans(propSpans);
    syncSpansToDom(el, propSpans, baseWeight, baseItalic);
    domSigRef.current = incomingSig;

    if (isFocused && savedSel) {
      const maxLen = spansToPlainText(propSpans).length;
      restoreEditorSelection(
        el,
        Math.min(savedSel.start, maxLen),
        Math.min(savedSel.end, maxLen)
      );
    }
  }, [propSpans, baseWeight, baseItalic]);

  const syncSelectionFromDom = useCallback(() => {
    const el = editorRef.current;
    if (!el) return;
    const sel = readEditorSelection(el);
    if (!sel) return;
    setSelection((prev) =>
      prev.start === sel.start && prev.end === sel.end ? prev : sel
    );
  }, []);

  const commitSpansImmediate = useCallback(
    (
      nextSpans: TextSpanSummary[],
      opts?: {
        preserveSel?: { start: number; end: number };
        extraPatch?: Record<string, unknown>;
        nextBaseWeight?: number;
        nextBaseItalic?: boolean;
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

      if (el) {
        syncSpansToDom(el, nextSpans, effWeight, effItalic);
        domSigRef.current = computeSpansSignature(nextSpans, effWeight, effItalic);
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
    [layer.id, onPatch, baseWeight, baseItalic]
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
        });
      } else if (curLen > 0) {
        const next = applyStyleToRange(currentSpans, 0, curLen, patch);
        commitSpansImmediate(next);
      }
    },
    [selection, commitSpansImmediate, baseWeight, baseItalic]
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
      if (!hasSelection) return;
      applyFormat({ fill_hex: hex });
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
    domSigRef.current = computeSpansSignature(nextSpans, baseWeight, baseItalic);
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

  return (
    <div className="space-y-3">
      {/* 1. Content — lightweight rich-text editor (always left-aligned, white default) */}
      <div className="space-y-1.5">
        <span className="block text-[11.5px] text-[#7e7e88]">Content</span>
        <div className="overflow-hidden rounded-[6px] border border-[#23232a] bg-[#141418] focus-within:border-white/35">
          <div
            onMouseDown={(e) => e.preventDefault()}
            className="flex items-center gap-0.5 border-b border-[#23232a] bg-[#1a1a20] px-1.5 py-1"
          >
            <Tooltip label="Bold (Ctrl+B)">
              <IconButton
                size="sm"
                active={rangeStyle.isBold}
                onClick={toggleBold}
                aria-label="Bold"
                className="h-6 w-6"
              >
                <HugeiconsIcon icon={TextBoldIcon} size={13} strokeWidth={2} />
              </IconButton>
            </Tooltip>
            <Tooltip label="Italic (Ctrl+I)">
              <IconButton
                size="sm"
                active={rangeStyle.isItalic}
                onClick={toggleItalic}
                aria-label="Italic"
                className="h-6 w-6"
              >
                <HugeiconsIcon icon={TextItalicIcon} size={13} strokeWidth={1.9} />
              </IconButton>
            </Tooltip>
            <Tooltip label="Underline (Ctrl+U)">
              <IconButton
                size="sm"
                active={rangeStyle.isUnderline}
                onClick={toggleUnderline}
                aria-label="Underline"
                className="h-6 w-6"
              >
                <HugeiconsIcon icon={TextUnderlineIcon} size={13} strokeWidth={1.9} />
              </IconButton>
            </Tooltip>
            <Tooltip label="Strikethrough">
              <IconButton
                size="sm"
                active={rangeStyle.isStrikethrough}
                onClick={toggleStrikethrough}
                aria-label="Strikethrough"
                className="h-6 w-6"
              >
                <HugeiconsIcon icon={TextStrikethroughIcon} size={13} strokeWidth={1.9} />
              </IconButton>
            </Tooltip>
            <Tooltip label={hasSelection ? "Clear selected formatting" : "Clear all formatting"}>
              <IconButton
                size="sm"
                onClick={resetFormatting}
                aria-label="Clear formatting"
                className="h-6 w-6"
              >
                <HugeiconsIcon icon={EraserIcon} size={13} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>

            <div className="mx-1 h-3.5 w-px bg-[#26262e]" />

            <Tooltip
              label={
                hasSelection
                  ? "Selected text color"
                  : "Select text to override span color"
              }
            >
              <IconButton
                size="sm"
                active={colorPopoverOpen}
                disabled={!hasSelection}
                onClick={() => setColorPopoverOpen((v) => !v)}
                aria-label="Selected text color"
                className="h-6 w-6"
              >
                <span
                  className="h-3 w-3 rounded-[2.5px] border border-white/30"
                  style={{ backgroundColor: rangeStyle.fillHex }}
                />
              </IconButton>
            </Tooltip>
          </div>

          {colorPopoverOpen && hasSelection && (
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

          <div
            ref={editorRef}
            contentEditable
            suppressContentEditableWarning
            role="textbox"
            aria-multiline="true"
            aria-label="Text content"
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
            className="min-h-[76px] max-h-[160px] w-full overflow-y-auto px-2.5 py-2 text-left text-[12.5px] leading-relaxed text-[#fafafa] whitespace-pre-wrap break-words outline-none select-text"
          />
        </div>
      </div>

      {/* 2. Typography Section */}
      <PanelSection
        title="Typography"
        defaultOpen
        headerRight={
          <Tooltip label="Reset typography">
            <IconButton
              size="sm"
              disabled={isTypographyDefault}
              aria-label="Reset typography"
              className="h-6 w-6"
              onClick={() =>
                onPatch(layer.id, {
                  font_family: "Outfit",
                  font_size: 48,
                  font_weight: 700,
                  italic: false,
                  text_transform: "none",
                  text_align: "left",
                  vertical_align: "top",
                  letter_spacing: 0,
                  line_height: 1.2,
                  text_sizing: "auto_width",
                  text_overflow: "wrap",
                })
              }
            >
              <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
            </IconButton>
          </Tooltip>
        }
      >
        <div className="space-y-1">
          <span className="block text-[11px] text-[#8a8a93]">Font</span>
          <FontPicker
            value={fontFamily}
            weight={baseWeight}
            italic={baseItalic}
            onChange={(nextFamily, onlineWeights) => {
              if (onlineWeights && onlineWeights.length > 0) {
                setAvailableWeights(onlineWeights);
                const closest = onlineWeights.reduce((prev, curr) =>
                  Math.abs(curr - baseWeight) < Math.abs(prev - baseWeight) ? curr : prev
                );
                onPatch(layer.id, { font_family: nextFamily, font_weight: closest });
              } else {
                onPatch(layer.id, { font_family: nextFamily });
              }
            }}
          />
        </div>

        <StackedSliderRow
          label="Font Size"
          value={Math.round(layer.font_size ?? 48)}
          min={8}
          max={240}
          step={1}
          suffix=" px"
          onChange={(v) => onPatch(layer.id, { font_size: v })}
        />

        <SelectRow
          label="Weight"
          value={String(baseWeight)}
          options={weightOptions}
          onChange={(v) => onPatch(layer.id, { font_weight: Number(v) })}
        />

        <SelectRow
          label="Case"
          value={currentTransform}
          options={TEXT_TRANSFORMS}
          onChange={(v) => onPatch(layer.id, { text_transform: v })}
        />

        <div className="grid grid-cols-3 gap-1">
          <PillToggle
            active={rangeStyle.isItalic}
            onClick={toggleItalic}
            className="h-[26px] gap-1 text-[10.5px]"
          >
            <HugeiconsIcon icon={TextItalicIcon} size={11} strokeWidth={1.8} />
            <span>Italic</span>
          </PillToggle>
          <PillToggle
            active={rangeStyle.isUnderline}
            onClick={toggleUnderline}
            className="h-[26px] gap-1 text-[10.5px]"
          >
            <HugeiconsIcon icon={TextUnderlineIcon} size={11} strokeWidth={1.8} />
            <span>Underline</span>
          </PillToggle>
          <PillToggle
            active={rangeStyle.isStrikethrough}
            onClick={toggleStrikethrough}
            className="h-[26px] gap-1 text-[10.5px]"
          >
            <HugeiconsIcon icon={TextStrikethroughIcon} size={11} strokeWidth={1.8} />
            <span>Strike</span>
          </PillToggle>
        </div>

        <div className="grid grid-cols-3 gap-1">
          {(
            [
              ["left", TextAlignLeftIcon, "Left"],
              ["center", TextAlignCenterIcon, "Center"],
              ["right", TextAlignRightIcon, "Right"],
            ] as const
          ).map(([al, icon, lbl]) => (
            <PillToggle
              key={al}
              active={currentAlign === al}
              title={`Align ${lbl}`}
              onClick={() => onPatch(layer.id, { text_align: al })}
              className="h-[26px] gap-1 text-[10.5px]"
            >
              <HugeiconsIcon icon={icon} size={11} strokeWidth={1.7} />
              <span>{lbl}</span>
            </PillToggle>
          ))}
        </div>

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

        <CompactNumberRow
          label="Line Height"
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
            { value: "top", label: "Top" },
            { value: "middle", label: "Middle" },
            { value: "bottom", label: "Bottom" },
          ]}
        />

        <SegmentedGroup
          label="Box Sizing"
          value={currentSizing}
          onChange={(v) => onPatch(layer.id, { text_sizing: v })}
          options={[
            { value: "auto_width", label: "Auto W", title: "Point Type: width grows with text" },
            { value: "auto_height", label: "Auto H", title: "Fixed width (word-wrap), auto height" },
            { value: "fixed", label: "Fixed", title: "Area Type: locked width & height" },
          ]}
        />

        <div className="space-y-1">
          <span className="text-[11px] text-[#8a8a93]">Overflow</span>
          <SegmentedControl
            value={currentOverflow}
            options={[
              { value: "wrap", label: "Wrap" },
              { value: "ellipsis", label: "Ellipsis" },
              { value: "shrink_to_fit", label: "Shrink" },
            ]}
            onChange={(v) => onPatch(layer.id, { text_overflow: v })}
          />
        </div>
      </PanelSection>
    </div>
  );
}
