export interface SubtitleCue {
  start: number;
  end: number;
  text: string;
}

export type SubtitleInputFormat = "srt" | "vtt" | "ass" | "script";

function parseTimestampToSec(raw: string): number | null {
  const cleaned = raw.trim().replace(",", ".");
  const parts = cleaned.split(":");
  if (parts.length === 3) {
    const h = Number(parts[0]);
    const m = Number(parts[1]);
    const s = Number(parts[2]);
    if (Number.isFinite(h) && Number.isFinite(m) && Number.isFinite(s)) {
      return h * 3600 + m * 60 + s;
    }
  } else if (parts.length === 2) {
    const m = Number(parts[0]);
    const s = Number(parts[1]);
    if (Number.isFinite(m) && Number.isFinite(s)) {
      return m * 60 + s;
    }
  }
  return null;
}

export function detectSubtitleFormat(raw: string): SubtitleInputFormat {
  const trimmed = raw.trim();
  if (!trimmed) return "script";
  if (/^\s*WEBVTT/i.test(trimmed)) return "vtt";
  if (trimmed.includes("[Events]") || /^Dialogue:/m.test(trimmed)) return "ass";
  if (trimmed.includes("-->")) return "srt";
  return "script";
}

export function hasExplicitTimestamps(raw: string): boolean {
  const fmt = detectSubtitleFormat(raw);
  return fmt === "srt" || fmt === "vtt" || fmt === "ass";
}

function splitCueByMaxWords(cue: SubtitleCue, maxWords: number): SubtitleCue[] {
  const words = cue.text
    .replace(/\s+/g, " ")
    .trim()
    .split(" ")
    .filter(Boolean);
  if (words.length === 0) return [];
  if (maxWords <= 0 || words.length <= maxWords) {
    return [{ start: cue.start, end: Math.max(cue.start + 0.2, cue.end), text: words.join(" ") }];
  }

  const chunks: string[][] = [];
  for (let i = 0; i < words.length; i += maxWords) {
    chunks.push(words.slice(i, i + maxWords));
  }
  const totalWords = words.length;
  const totalDur = Math.max(0.2 * chunks.length, cue.end - cue.start);
  const out: SubtitleCue[] = [];
  let cursor = cue.start;

  for (let i = 0; i < chunks.length; i++) {
    const chunk = chunks[i];
    const ratio = chunk.length / totalWords;
    const dur = i === chunks.length - 1 ? Math.max(0.2, cue.start + totalDur - cursor) : Math.max(0.2, totalDur * ratio);
    out.push({
      start: Number(cursor.toFixed(3)),
      end: Number((cursor + dur).toFixed(3)),
      text: chunk.join(" "),
    });
    cursor += dur;
  }
  return out;
}

function parseSrtOrVtt(raw: string): SubtitleCue[] {
  const normalized = raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  const blocks = normalized.split(/\n{2,}/);
  const cues: SubtitleCue[] = [];

  for (const block of blocks) {
    const lines = block
      .split("\n")
      .map((l) => l.trim())
      .filter(Boolean);
    if (lines.length === 0) continue;
    if (/^WEBVTT/i.test(lines[0]) || /^NOTE\b/i.test(lines[0])) continue;

    const arrowIdx = lines.findIndex((l) => l.includes("-->"));
    if (arrowIdx < 0) continue;

    const timeLine = lines[arrowIdx];
    const [rawStart, rawEndRest] = timeLine.split("-->");
    if (!rawStart || !rawEndRest) continue;
    const rawEnd = rawEndRest.trim().split(/\s+/)[0] ?? "";
    const start = parseTimestampToSec(rawStart);
    const end = parseTimestampToSec(rawEnd);
    if (start === null || end === null || end <= start) continue;

    const text = lines
      .slice(arrowIdx + 1)
      .join(" ")
      .replace(/<[^>]+>/g, "")
      .replace(/\s+/g, " ")
      .trim();
    if (!text) continue;
    cues.push({ start, end, text });
  }
  return cues;
}

function parseAss(raw: string): SubtitleCue[] {
  const lines = raw.replace(/\r\n/g, "\n").split("\n");
  const cues: SubtitleCue[] = [];

  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed.startsWith("Dialogue:")) continue;
    const body = trimmed.slice("Dialogue:".length).trim();
    // Standard ASS format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
    const parts = body.split(",");
    if (parts.length < 10) continue;
    const start = parseTimestampToSec(parts[1]);
    const end = parseTimestampToSec(parts[2]);
    if (start === null || end === null || end <= start) continue;

    const text = parts
      .slice(9)
      .join(",")
      .replace(/\{[^}]*\}/g, "")
      .replace(/\\[Nn]/g, " ")
      .replace(/\s+/g, " ")
      .trim();
    if (!text) continue;
    cues.push({ start, end, text });
  }
  return cues;
}

/**
 * Mengurai naskah bebas atau isi SRT / WebVTT / ASS menjadi daftar `SubtitleCue`
 * yang sudah dibagi sesuai `maxWords` per baris.
 */
export function parseSubtitleInput(
  raw: string,
  startSec: number,
  durationSec: number,
  maxWords: number
): SubtitleCue[] {
  const trimmed = raw.trim();
  if (!trimmed) return [];

  const fmt = detectSubtitleFormat(trimmed);
  let baseCues: SubtitleCue[] = [];

  if (fmt === "srt" || fmt === "vtt") {
    baseCues = parseSrtOrVtt(trimmed);
  } else if (fmt === "ass") {
    baseCues = parseAss(trimmed);
  } else {
    const cleanText = trimmed.replace(/\s+/g, " ");
    baseCues = [
      {
        start: Math.max(0, startSec),
        end: Math.max(0, startSec) + Math.max(0.5, durationSec),
        text: cleanText,
      },
    ];
  }

  const out: SubtitleCue[] = [];
  for (const cue of baseCues) {
    out.push(...splitCueByMaxWords(cue, Math.max(1, Math.round(maxWords))));
  }
  return out.sort((a, b) => a.start - b.start);
}

function formatSrtTimestamp(sec: number): string {
  const clamped = Math.max(0, sec);
  const totalMs = Math.round(clamped * 1000);
  const ms = totalMs % 1000;
  const totalSec = Math.floor(totalMs / 1000);
  const s = totalSec % 60;
  const totalMin = Math.floor(totalSec / 60);
  const m = totalMin % 60;
  const h = Math.floor(totalMin / 60);
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")},${String(ms).padStart(3, "0")}`;
}

export function exportCuesToSrt(cues: SubtitleCue[]): string {
  return cues
    .map((cue, idx) => {
      const start = formatSrtTimestamp(cue.start);
      const end = formatSrtTimestamp(Math.max(cue.start + 0.1, cue.end));
      return `${idx + 1}\n${start} --> ${end}\n${cue.text.trim()}`;
    })
    .join("\n\n") + "\n";
}

export function formatSubtitleTime(sec: number): string {
  const clamped = Math.max(0, sec);
  const m = Math.floor(clamped / 60);
  const s = clamped % 60;
  return `${m}:${s < 10 ? "0" : ""}${s.toFixed(1)}`;
}

export function downloadTextFile(filename: string, content: string): void {
  const blob = new Blob([content], { type: "text/plain;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}
