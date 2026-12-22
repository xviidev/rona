import type { TextSpanSummary } from "@/lib/rona-types";

export interface BaseTextStyle {
  font_weight: number;
  italic: boolean;
  fill_hex: string;
}

export interface SpanStylePatch {
  font_weight?: number | null;
  italic?: boolean;
  underline?: boolean;
  strikethrough?: boolean;
  fill_hex?: string | null;
}

export interface RangeStyleState {
  isBold: boolean;
  isItalic: boolean;
  isUnderline: boolean;
  isStrikethrough: boolean;
  fillHex: string;
  hasMixedStyles: boolean;
}

function sameStyle(a: TextSpanSummary, b: TextSpanSummary): boolean {
  return (
    (a.font_weight ?? null) === (b.font_weight ?? null) &&
    Boolean(a.italic) === Boolean(b.italic) &&
    Boolean(a.underline) === Boolean(b.underline) &&
    Boolean(a.strikethrough) === Boolean(b.strikethrough) &&
    (a.fill_hex ?? null) === (b.fill_hex ?? null) &&
    (a.font_size ?? null) === (b.font_size ?? null) &&
    (a.font_family ?? null) === (b.font_family ?? null)
  );
}

/** Menormalkan daftar span: menggabungkan span bersebelahan bergaya identik & membuang span kosong. */
export function normalizeSpans(
  spans: TextSpanSummary[] | null | undefined,
  fallbackText: string
): TextSpanSummary[] {
  const src =
    spans && spans.length > 0
      ? spans
      : [{ text: fallbackText, italic: false, underline: false, strikethrough: false }];

  const merged: TextSpanSummary[] = [];
  for (const raw of src) {
    const text = raw.text ?? "";
    if (text.length === 0) continue;
    const clean: TextSpanSummary = {
      text,
      font_weight: raw.font_weight ?? null,
      italic: Boolean(raw.italic),
      underline: Boolean(raw.underline),
      strikethrough: Boolean(raw.strikethrough),
      fill_hex: raw.fill_hex ?? null,
      font_size: raw.font_size ?? null,
      font_family: raw.font_family ?? null,
    };
    const prev = merged[merged.length - 1];
    if (prev && sameStyle(prev, clean)) {
      prev.text += clean.text;
    } else {
      merged.push(clean);
    }
  }

  if (merged.length === 0) {
    return [{ text: "", italic: false, underline: false, strikethrough: false }];
  }
  return merged;
}

export function spansToPlainText(spans: TextSpanSummary[]): string {
  return spans.map((s) => s.text).join("");
}

export function hasRichSpanFormatting(spans: TextSpanSummary[]): boolean {
  if (spans.length > 1) return true;
  const first = spans[0];
  if (!first) return false;
  return Boolean(
    first.underline ||
      first.strikethrough ||
      first.italic ||
      first.font_weight != null ||
      first.fill_hex != null ||
      first.font_size != null ||
      first.font_family != null
  );
}

/**
 * Menyisipkan perubahan teks biasa (ketik / hapus / paste) ke dalam `spans`
 * dengan mempertahankan seluruh format span di bagian teks yang tidak tersentuh.
 */
export function applyTextDiffToSpans(
  spans: TextSpanSummary[],
  nextText: string
): TextSpanSummary[] {
  const normalized = normalizeSpans(spans, "");
  const oldText = spansToPlainText(normalized);
  if (oldText === nextText) return normalized;
  if (nextText.length === 0) {
    return [{ text: "", italic: false, underline: false, strikethrough: false }];
  }
  if (oldText.length === 0) {
    return [{ ...normalized[0], text: nextText }];
  }

  // Hitung prefix & suffix yang sama
  let prefix = 0;
  const minLen = Math.min(oldText.length, nextText.length);
  while (prefix < minLen && oldText.charCodeAt(prefix) === nextText.charCodeAt(prefix)) {
    prefix++;
  }
  let suffix = 0;
  while (
    suffix < minLen - prefix &&
    oldText.charCodeAt(oldText.length - 1 - suffix) ===
      nextText.charCodeAt(nextText.length - 1 - suffix)
  ) {
    suffix++;
  }

  const delStart = prefix;
  const delEnd = oldText.length - suffix;
  const inserted = nextText.slice(prefix, nextText.length - suffix);

  const out: TextSpanSummary[] = [];
  let cursor = 0;
  let insertedDone = false;

  for (const sp of normalized) {
    const spStart = cursor;
    const spEnd = cursor + sp.text.length;
    cursor = spEnd;

    // Bagian sebelum delStart
    if (spStart < delStart) {
      const keepEnd = Math.min(spEnd, delStart);
      if (keepEnd > spStart) {
        out.push({ ...sp, text: sp.text.slice(0, keepEnd - spStart) });
      }
    }

    // Sisipkan teks baru tepat pada batas delStart (mewarisi gaya span aktif di posisi kursor)
    if (!insertedDone && delStart >= spStart && delStart <= spEnd) {
      if (inserted.length > 0) {
        out.push({ ...sp, text: inserted });
      }
      insertedDone = true;
    }

    // Bagian sesudah delEnd
    if (spEnd > delEnd) {
      const keepStart = Math.max(spStart, delEnd);
      if (spEnd > keepStart) {
        out.push({ ...sp, text: sp.text.slice(keepStart - spStart) });
      }
    }
  }

  if (!insertedDone && inserted.length > 0) {
    const last = normalized[normalized.length - 1];
    out.push({ ...last, text: inserted });
  }

  return normalizeSpans(out, nextText);
}

/**
 * Menerapkan gaya (`bold`, `italic`, `underline`, `strikethrough`, `fill_hex`)
 * HANYA pada rentang karakter `[selStart, selEnd)` yang dipilih pengguna.
 */
export function applyStyleToRange(
  spans: TextSpanSummary[],
  selStart: number,
  selEnd: number,
  patch: SpanStylePatch
): TextSpanSummary[] {
  const normalized = normalizeSpans(spans, "");
  const fullLen = spansToPlainText(normalized).length;
  const start = Math.max(0, Math.min(selStart, fullLen));
  const end = Math.max(start, Math.min(selEnd, fullLen));
  if (start >= end) return normalized;

  const out: TextSpanSummary[] = [];
  let cursor = 0;

  for (const sp of normalized) {
    const spStart = cursor;
    const spEnd = cursor + sp.text.length;
    cursor = spEnd;

    if (spEnd <= start || spStart >= end) {
      out.push({ ...sp });
      continue;
    }

    if (spStart < start) {
      out.push({ ...sp, text: sp.text.slice(0, start - spStart) });
    }

    const midFrom = Math.max(0, start - spStart);
    const midTo = Math.min(sp.text.length, end - spStart);
    const styled: TextSpanSummary = {
      ...sp,
      text: sp.text.slice(midFrom, midTo),
    };
    if ("font_weight" in patch) styled.font_weight = patch.font_weight ?? null;
    if ("italic" in patch) styled.italic = Boolean(patch.italic);
    if ("underline" in patch) styled.underline = Boolean(patch.underline);
    if ("strikethrough" in patch) styled.strikethrough = Boolean(patch.strikethrough);
    if ("fill_hex" in patch) styled.fill_hex = patch.fill_hex ?? null;
    out.push(styled);

    if (spEnd > end) {
      out.push({ ...sp, text: sp.text.slice(end - spStart) });
    }
  }

  return normalizeSpans(out, spansToPlainText(normalized));
}

/** Membaca status gaya aktif pada rentang seleksi `[selStart, selEnd)` (atau seluruh teks jika kosong). */
export function inspectRangeStyle(
  spans: TextSpanSummary[],
  selStart: number,
  selEnd: number,
  base: BaseTextStyle
): RangeStyleState {
  const normalized = normalizeSpans(spans, "");
  const fullLen = spansToPlainText(normalized).length;
  const hasRange = selEnd > selStart && fullLen > 0;
  const start = hasRange ? Math.max(0, Math.min(selStart, fullLen)) : 0;
  const end = hasRange ? Math.max(start, Math.min(selEnd, fullLen)) : fullLen;

  const covered: TextSpanSummary[] = [];
  let cursor = 0;
  for (const sp of normalized) {
    const spStart = cursor;
    const spEnd = cursor + sp.text.length;
    cursor = spEnd;
    if (fullLen === 0 || (spEnd > start && spStart < end)) {
      covered.push(sp);
    }
  }

  if (covered.length === 0) {
    return {
      isBold: base.font_weight >= 600,
      isItalic: base.italic,
      isUnderline: false,
      isStrikethrough: false,
      fillHex: base.fill_hex,
      hasMixedStyles: false,
    };
  }

  const effWeight = (s: TextSpanSummary) => s.font_weight ?? base.font_weight;
  const effItalic = (s: TextSpanSummary) => Boolean(s.italic) || base.italic;
  const effFill = (s: TextSpanSummary) => s.fill_hex ?? base.fill_hex;

  const isBold = covered.every((s) => effWeight(s) >= 600);
  const isItalic = covered.every((s) => effItalic(s));
  const isUnderline = covered.every((s) => Boolean(s.underline));
  const isStrikethrough = covered.every((s) => Boolean(s.strikethrough));
  const firstFill = effFill(covered[0]);
  const hasMixedStyles =
    covered.length > 1 &&
    covered.some(
      (s) =>
        (effWeight(s) >= 600) !== isBold ||
        effItalic(s) !== isItalic ||
        Boolean(s.underline) !== isUnderline ||
        Boolean(s.strikethrough) !== isStrikethrough ||
        effFill(s) !== firstFill
    );

  return {
    isBold,
    isItalic,
    isUnderline,
    isStrikethrough,
    fillHex: firstFill,
    hasMixedStyles,
  };
}
