import { useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  Cancel01Icon,
  Download01Icon,
  SparklesIcon,
  TextIcon,
  FolderOpenIcon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { LabeledRow } from "@/components/ui/input";
import {
  PanelContent,
  PanelEmptyState,
  PanelFooter,
  PanelTab,
  PanelTabs,
  PanelTitle,
} from "@/components/ui/panel";
import { PreviewGridCard } from "@/components/ui/preview-card";
import { RonaSelect } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
import { ronaBridge } from "@/lib/rona-bridge";
import type {
  AppSettings,
  LayerSummary,
  StudioState,
  SubtitlePresetDescriptor,
  TextPresetDescriptor,
} from "@/lib/rona-types";
import {
  detectSubtitleFormat,
  downloadTextFile,
  exportCuesToSrt,
  formatSubtitleTime,
  hasExplicitTimestamps,
  parseSubtitleInput,
} from "@/lib/subtitle-utils";

export interface TextPanelProps {
  mode: "forma" | "reel";
  state: StudioState | null;
  settings?: AppSettings;
  onAddNode: (kind: string, name?: string | null) => void;
  onSelect: (ids: string[]) => void;
  onSeek?: (time: number) => void;
  onDeleteNode?: (id: string) => void;
  onStateSync?: (next: StudioState, statusMessage?: string) => void;
  onOpenAiSettings?: () => void;
}

type LeftTextTab = "text" | "subtitle";

const AI_LANG_OPTIONS = [
  { value: "auto", label: "auto (Deteksi)" },
  { value: "id", label: "id (Indonesia)" },
  { value: "en", label: "en (English)" },
  { value: "ms", label: "ms (Melayu)" },
  { value: "ja", label: "ja (Jepang)" },
  { value: "ko", label: "ko (Korea)" },
  { value: "zh", label: "zh (Mandarin)" },
];

const FALLBACK_TEXT_PRESETS: TextPresetDescriptor[] = [
  {
    id: "base:text/headline_bold",
    label: "Judul Tebal",
    category: "Judul",
    sample_text: "JUDUL UTAMA",
    font_family: "Inter",
    font_size: 76,
    font_weight: 900,
    uppercase: true,
    fill_hex: "#FFFFFF",
    shadow_hex: "#00000099",
    shadow_blur: 14,
  },
  {
    id: "base:text/subheading_clean",
    label: "Subjudul Rapi",
    category: "Judul",
    sample_text: "Subjudul",
    font_family: "Inter",
    font_size: 42,
    font_weight: 600,
    fill_hex: "#F4F4F5",
  },
];

const FALLBACK_SUBTITLE_PRESET: SubtitlePresetDescriptor = {
  id: "base:subtitle/hormozi_pop",
  label: "Hormozi Pop",
  category: "Reel",
  font_family: "Montserrat",
  font_size: 60,
  font_weight: 900,
  uppercase: true,
  text_hex: "#FFFFFF",
  active_hex: "#FACC15",
  stroke_hex: "#09090B",
  stroke_width: 6,
  shadow_hex: "#000000B3",
  shadow_blur: 12,
  y_ratio: 0.78,
  max_words_per_line: 3,
  active_scale: 1.12,
  anim_in: "base:anim/pop_in",
};

function findSubtitleGroup(layers: LayerSummary[]): LayerSummary | undefined {
  return layers.find(
    (l) =>
      l.kind === "group" &&
      (l.name.trim().toLowerCase() === "subtitle" || l.role === "subtitle")
  );
}

function collectSubtitleClips(layers: LayerSummary[]): LayerSummary[] {
  const group = findSubtitleGroup(layers);
  const list: LayerSummary[] = [];
  if (group?.children?.length) {
    for (const child of group.children) {
      if (child.kind === "text" || child.text != null) {
        list.push(child);
      }
    }
  }
  for (const layer of layers) {
    if (
      (layer.kind === "text" || layer.text != null) &&
      (layer.role === "subtitle" || layer.role === "caption")
    ) {
      if (!list.some((existing) => existing.id === layer.id)) {
        list.push(layer);
      }
    }
  }
  return list.sort((a, b) => (a.start ?? 0) - (b.start ?? 0));
}

interface KaraokeWordTiming {
  word: string;
  start_sec: number;
  end_sec: number;
}

function buildKaraokeSpans(
  text: string,
  durationSec: number,
  preset: SubtitlePresetDescriptor,
  explicitWords?: KaraokeWordTiming[]
): Array<Record<string, unknown>> {
  const activeHex = preset.active_hex || preset.text_hex || "#FACC15";
  const activeScale = preset.active_scale ?? 1.08;
  const spans: Array<Record<string, unknown>> = [];

  if (explicitWords && explicitWords.length > 0) {
    explicitWords.forEach((w, idx) => {
      if (idx > 0) spans.push({ text: " " });
      spans.push({
        text: w.word,
        start_sec: Number(Math.max(0, w.start_sec).toFixed(3)),
        end_sec: Number(Math.max(w.start_sec + 0.05, w.end_sec).toFixed(3)),
        active_fill_hex: activeHex,
        active_scale: activeScale,
      });
    });
    return spans;
  }

  const words = text.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [{ text }];
  const dur = Math.max(0.2, durationSec);
  const step = dur / words.length;
  words.forEach((word, idx) => {
    if (idx > 0) spans.push({ text: " " });
    const start = idx * step;
    const end = idx === words.length - 1 ? dur : (idx + 1) * step;
    spans.push({
      text: word,
      start_sec: Number(start.toFixed(3)),
      end_sec: Number(end.toFixed(3)),
      active_fill_hex: activeHex,
      active_scale: activeScale,
    });
  });
  return spans;
}

function buildSubtitlePatch(
  text: string,
  durationSec: number,
  preset: SubtitlePresetDescriptor,
  sceneW: number,
  sceneH: number,
  explicitWords?: KaraokeWordTiming[]
): Record<string, unknown> {
  const yRatio = preset.y_ratio ?? 0.8;
  const fontSize = preset.font_size || 52;
  const boxW = Math.round(sceneW * 0.84);
  const boxH = Math.round(fontSize * 2.5);
  const boxX = Math.round((sceneW - boxW) * 0.5);
  const boxY = Math.round(sceneH * yRatio - boxH * 0.5);

  const patch: Record<string, unknown> = {
    text_spans: buildKaraokeSpans(text, durationSec, preset, explicitWords),
    role: "subtitle",
    font_family: preset.font_family || "Inter",
    font_size: fontSize,
    font_weight: preset.font_weight || 800,
    text_sizing: "fixed",
    text_align: "center",
    vertical_align: "middle",
    text_transform: preset.uppercase ? "uppercase" : "none",
    fill_hex: preset.text_hex || "#FFFFFF",
    x: boxX,
    y: boxY,
    w: boxW,
    h: boxH,
    anchor_x: 0.5,
    anchor_y: 0.5,
    text_bg_hex: preset.bg_hex ?? "",
    text_bg_radius: preset.bg_radius ?? 12,
    text_bg_padding_x: 20,
    text_bg_padding_y: 10,
  };
  if (preset.stroke_hex && (preset.stroke_width ?? 0) > 0) {
    patch.stroke_hex = preset.stroke_hex;
    patch.stroke_width = preset.stroke_width;
    patch.stroke_align = "outside";
  } else {
    patch.stroke_width = 0;
  }
  if (preset.shadow_hex && (preset.shadow_blur ?? 0) > 0) {
    patch.shadow_enabled = true;
    patch.shadow_hex = preset.shadow_hex;
    patch.shadow_blur = preset.shadow_blur;
    patch.shadow_offset_x = 0;
    patch.shadow_offset_y = 3;
  } else {
    patch.shadow_enabled = false;
  }
  return patch;
}

function TextPresetPreview({ preset }: { preset: TextPresetDescriptor }) {
  const hasStroke = Boolean(preset.stroke_hex && (preset.stroke_width ?? 0) > 0);
  const hasShadow = Boolean(preset.shadow_hex && (preset.shadow_blur ?? 0) > 0);
  const textShadowParts: string[] = [];
  if (hasStroke && preset.stroke_hex) {
    textShadowParts.push(
      `-1px 0 ${preset.stroke_hex}`,
      `1px 0 ${preset.stroke_hex}`,
      `0 -1px ${preset.stroke_hex}`,
      `0 1px ${preset.stroke_hex}`
    );
  }
  if (hasShadow && preset.shadow_hex) {
    textShadowParts.push(`0 2px 5px ${preset.shadow_hex}`);
  }

  return (
    <div className="flex h-full w-full items-center justify-center bg-[#121218] px-2">
      <span
        style={{
          fontFamily: preset.font_family || "Inter, sans-serif",
          fontWeight: preset.font_weight || 700,
          fontStyle: preset.italic ? "italic" : "normal",
          color: preset.fill_hex || "#FFFFFF",
          backgroundColor: preset.bg_hex || "transparent",
          borderRadius: preset.bg_hex ? `${Math.min(preset.bg_radius ?? 8, 999)}px` : undefined,
          padding: preset.bg_hex ? "2px 9px" : undefined,
          textTransform: preset.uppercase ? "uppercase" : "none",
          textShadow: textShadowParts.length > 0 ? textShadowParts.join(", ") : undefined,
        }}
        className="text-[16px] leading-none tracking-tight select-none"
      >
        Aa
      </span>
    </div>
  );
}

/**
 * Panel kiri Teks & Subtitle — port 1:1 dari `crates/rona-app/src/views/reel/panels/text.rs`:
 * - Tab `Teks`: grid 2 kolom preset teks berbasis `state.text_presets` (data-driven package).
 * - Tab `Subtitle`: preset gaya subtitle, Impor/Ekspor .SRT/.VTT/.ASS, Bahasa AI, area naskah,
 *   slider waktu & maks kata/baris, daftar subtitle, dan footer "Tambah Subtitle" yang
 *   secara default mengelompokkan seluruh klip ke grup `"Subtitle"`.
 */
export function TextPanel({
  mode,
  state,
  settings,
  onAddNode,
  onSelect,
  onSeek,
  onDeleteNode,
  onStateSync,
  onOpenAiSettings,
}: TextPanelProps) {
  const [activeTab, setActiveTab] = useState<LeftTextTab>("text");
  const [textCategory, setTextCategory] = useState<string>("all");

  // Subtitle draft state
  const [inputText, setInputText] = useState("");
  const [language, setLanguage] = useState("id");
  const [startSec, setStartSec] = useState(0);
  const [durationSec, setDurationSec] = useState(5);
  const [maxWords, setMaxWords] = useState(3);
  const [replaceExisting, setReplaceExisting] = useState(true);
  const [selectedSubPresetId, setSelectedSubPresetId] = useState<string>(
    "base:subtitle/hormozi_pop"
  );
  const [busy, setBusy] = useState(false);
  const [aiBusy, setAiBusy] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const transcriberProvider = useMemo(() => {
    const binding = settings?.ai?.transcriber;
    if (!binding?.provider_id) return null;
    return settings?.ai?.providers?.find((p) => p.id === binding.provider_id) ?? null;
  }, [settings?.ai]);
  const transcriberModel = settings?.ai?.transcriber?.model?.trim() || "whisper-1";
  const aiSubReady = Boolean(transcriberProvider && (transcriberProvider.api_key.trim() || transcriberProvider.base_url.includes("localhost")));

  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const textPresets = useMemo(
    () => (state?.text_presets?.length ? state.text_presets : FALLBACK_TEXT_PRESETS),
    [state?.text_presets]
  );

  const textCategories = useMemo(() => {
    const cats = new Set<string>();
    for (const preset of textPresets) {
      if (preset.category) cats.add(preset.category);
    }
    return ["all", ...Array.from(cats)];
  }, [textPresets]);

  const filteredTextPresets = useMemo(() => {
    if (textCategory === "all") return textPresets;
    return textPresets.filter((p) => p.category === textCategory);
  }, [textPresets, textCategory]);

  const subtitlePresets = useMemo(
    () =>
      state?.subtitle_presets?.length
        ? state.subtitle_presets
        : [FALLBACK_SUBTITLE_PRESET],
    [state?.subtitle_presets]
  );

  const activeSubPreset = useMemo(
    () =>
      subtitlePresets.find((p) => p.id === selectedSubPresetId) ??
      subtitlePresets[0] ??
      FALLBACK_SUBTITLE_PRESET,
    [subtitlePresets, selectedSubPresetId]
  );

  const subtitleClips = useMemo(
    () => collectSubtitleClips(state?.layers ?? []),
    [state?.layers]
  );

  const detectedFormat = useMemo(() => detectSubtitleFormat(inputText), [inputText]);
  const hasTimestamps = useMemo(() => hasExplicitTimestamps(inputText), [inputText]);
  const parsedPreviewCues = useMemo(
    () => parseSubtitleInput(inputText, startSec, durationSec, maxWords),
    [inputText, startSec, durationSec, maxWords]
  );

  const selectedIds = state?.selected ?? [];

  const handleSelectSubtitlePreset = (preset: SubtitlePresetDescriptor) => {
    setSelectedSubPresetId(preset.id);
    if (preset.max_words_per_line && preset.max_words_per_line >= 1 && preset.max_words_per_line <= 8) {
      setMaxWords(preset.max_words_per_line);
    }
  };

  const handleImportFile = async (file: File | null) => {
    if (!file) return;
    try {
      const content = await file.text();
      setInputText(content);
      setErrorMsg(null);
    } catch (err) {
      setErrorMsg(`Gagal membaca file subtitle: ${String(err)}`);
    }
  };

  const handleExportSrt = () => {
    if (subtitleClips.length === 0) return;
    const cues = subtitleClips.map((clip) => ({
      start: clip.start ?? 0,
      end: (clip.start ?? 0) + Math.max(0.2, clip.duration ?? 2.0),
      text: clip.text || clip.name || "",
    }));
    const srt = exportCuesToSrt(cues);
    const baseName = (state?.scene.name || "subtitles")
      .toLowerCase()
      .replace(/[^a-z0-9-_]+/g, "-");
    downloadTextFile(`${baseName || "subtitles"}.srt`, srt);
  };

  const handleApplyStyleToExisting = async () => {
    if (subtitleClips.length === 0 || busy) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const sw = state?.scene.width ?? 1080;
      const sh = state?.scene.height ?? 1920;
      let latest: StudioState | null = null;
      for (const clip of subtitleClips) {
        const patch = buildSubtitlePatch(clip.text || clip.name || "", Math.max(0.2, clip.duration ?? 2.0), activeSubPreset, sw, sh);
        latest = await ronaBridge.updateNode(clip.id, patch);
        if (activeSubPreset.anim_in) {
          latest = await ronaBridge.applyAnimationPreset(clip.id, activeSubPreset.anim_in, "in");
        }
      }
      if (latest && onStateSync) {
        onStateSync(latest, `Gaya "${activeSubPreset.label}" diterapkan ke ${subtitleClips.length} subtitle`);
      }
    } catch (err) {
      setErrorMsg(`Gagal memperbarui gaya subtitle: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const insertCuesIntoSubtitleGroup = async (
    cues: Array<{ start: number; end: number; text: string; words?: KaraokeWordTiming[] }>
  ) => {
    let curState = state ?? (await ronaBridge.getState());
    const sw = curState.scene.width || 1080;
    const sh = curState.scene.height || 1920;

    let subGroup = findSubtitleGroup(curState.layers);
    if (replaceExisting && subGroup) {
      curState = await ronaBridge.removeNodeById(subGroup.id);
      subGroup = undefined;
    }

    if (!subGroup) {
      const beforeIds = new Set(curState.layers.map((l) => l.id));
      curState = await ronaBridge.addNode("group", "Subtitle", null, "overlay", false);
      subGroup =
        curState.layers.find((l) => !beforeIds.has(l.id) && l.kind === "group") ??
        findSubtitleGroup(curState.layers);
    }

    const groupId = subGroup?.id ?? null;

    for (let i = 0; i < cues.length; i++) {
      const cue = cues[i];
      const prevChildIds = new Set(
        (findSubtitleGroup(curState.layers)?.children ?? []).map((c) => c.id)
      );
      const clipName = `Sub ${i + 1}`;
      curState = await ronaBridge.addNode("text", clipName, groupId, "subtitle", false);
      const refreshedGroup = groupId
        ? curState.layers.find((l) => l.id === groupId)
        : undefined;
      const created =
        refreshedGroup?.children?.find((c) => !prevChildIds.has(c.id)) ??
        curState.layers.find((l) => l.name === clipName && l.kind === "text");

      if (created) {
        const dur = Math.max(0.2, Number((cue.end - cue.start).toFixed(3)));
        const patch = buildSubtitlePatch(cue.text, dur, activeSubPreset, sw, sh, cue.words);
        curState = await ronaBridge.updateNode(created.id, patch);
        curState = await ronaBridge.setNodeTiming(created.id, cue.start, dur, false);
        if (activeSubPreset.anim_in) {
          curState = await ronaBridge.applyAnimationPreset(
            created.id,
            activeSubPreset.anim_in,
            "in"
          );
        }
      }
    }

    if (groupId) {
      onSelect([groupId]);
    }
    if (onStateSync) {
      onStateSync(curState, `${cues.length} subtitle ditambahkan ke grup "Subtitle"`);
    }
  };

  const handleAddSubtitles = async () => {
    if (busy || parsedPreviewCues.length === 0) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await insertCuesIntoSubtitleGroup(parsedPreviewCues);
    } catch (err) {
      setErrorMsg(`Gagal menambah subtitle: ${String(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const handleGenerateAiSubtitles = async () => {
    if (!transcriberProvider || aiBusy || busy) return;
    setAiBusy(true);
    setErrorMsg(null);
    try {
      const res = await ronaBridge.aiTranscribeTimeline(
        transcriberProvider.name,
        transcriberProvider.base_url,
        transcriberProvider.api_key,
        transcriberModel,
        language,
        transcriberProvider.custom_headers ?? null
      );
      const offset = res.offset_sec || 0;
      const cues: Array<{ start: number; end: number; text: string; words?: KaraokeWordTiming[] }> = [];
      if (res.words?.length) {
        const chunkSize = Math.max(1, Math.round(maxWords));
        for (let i = 0; i < res.words.length; i += chunkSize) {
          const slice = res.words.slice(i, i + chunkSize);
          const text = slice.map((w) => w.word.trim()).filter(Boolean).join(" ");
          if (!text) continue;
          const start = Math.max(0, offset + slice[0].start_sec);
          const end = Math.max(start + 0.25, offset + slice[slice.length - 1].end_sec);
          const words: KaraokeWordTiming[] = slice
            .filter((w) => w.word.trim().length > 0)
            .map((w) => ({
              word: w.word.trim(),
              start_sec: Math.max(0, offset + w.start_sec - start),
              end_sec: Math.max(0.05, offset + w.end_sec - start),
            }));
          cues.push({ start, end, text, words });
        }
      } else if (res.full_text?.trim()) {
        cues.push(...parseSubtitleInput(res.full_text, offset, Math.max(3, durationSec), maxWords));
      }
      if (cues.length === 0) {
        setErrorMsg("Transkripsi AI selesai tetapi tidak ada teks yang terdeteksi.");
        return;
      }
      setInputText(exportCuesToSrt(cues));
      await insertCuesIntoSubtitleGroup(cues);
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setAiBusy(false);
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* 2 Tab Utama: Teks & Subtitle (persis egui text.rs) */}
      <PanelTabs>
        <PanelTab
          active={activeTab === "text"}
          onClick={() => setActiveTab("text")}
          icon={<HugeiconsIcon icon={TextIcon} size={13} strokeWidth={1.7} />}
        >
          Teks
        </PanelTab>
        <PanelTab
          active={activeTab === "subtitle"}
          onClick={() => setActiveTab("subtitle")}
        >
          Subtitle{subtitleClips.length > 0 ? ` (${subtitleClips.length})` : ""}
        </PanelTab>
      </PanelTabs>

      {activeTab === "text" ? (
        <>
          <PanelContent innerClassName="space-y-3">
            {textCategories.length > 2 && (
              <div className="flex flex-wrap gap-1">
                {textCategories.map((cat) => (
                  <button
                    key={cat}
                    type="button"
                    onClick={() => setTextCategory(cat)}
                    className={`cursor-pointer rounded-[4px] border px-2 py-0.5 text-[10px] transition-colors ${
                      textCategory === cat
                        ? "border-[#f4f4f5] bg-[#f4f4f5] font-medium text-[#09090b]"
                        : "border-[#23232a] bg-[#151519] text-[#a1a1aa] hover:border-[#34343e] hover:text-[#e4e4e7]"
                    }`}
                  >
                    {cat === "all" ? "Semua" : cat}
                  </button>
                ))}
              </div>
            )}

            <div className="grid grid-cols-2 gap-2">
              {filteredTextPresets.map((preset) => (
                <PreviewGridCard
                  key={preset.id}
                  label={preset.label}
                  badge={preset.anim_in ? "Anim" : undefined}
                  onPress={() => onAddNode(preset.id, preset.label)}
                  preview={<TextPresetPreview preset={preset} />}
                />
              ))}
            </div>
          </PanelContent>

          <PanelFooter>
            <Button
              variant="secondary"
              size="sm"
              className="w-full justify-center gap-1.5"
              onClick={() => onAddNode("text", "Teks Baru")}
            >
              <HugeiconsIcon icon={Add01Icon} size={13} strokeWidth={1.8} />
              <span>Tambah Teks Polos</span>
            </Button>
          </PanelFooter>
        </>
      ) : (
        <>
          <input
            ref={fileInputRef}
            type="file"
            accept=".srt,.vtt,.ass,.ssa,.txt"
            className="hidden"
            onChange={(e) => {
              const f = e.target.files?.[0] ?? null;
              void handleImportFile(f);
              e.target.value = "";
            }}
          />

          <PanelContent innerClassName="space-y-2.5">
            {mode === "forma" && (
              <div className="rounded-[6px] border border-[#23232a] bg-[#151519] px-2.5 py-2 text-[10.5px] leading-relaxed text-[#a1a1aa]">
                Mode Subtitle dioptimalkan untuk timeline <strong className="text-[#f4f4f5]">Reel</strong>, namun tetap bisa ditambahkan sebagai grup teks di kanvas.
              </div>
            )}

            {/* Impor & Ekspor .SRT */}
            <div className="grid grid-cols-2 gap-1.5">
              <Button
                variant="secondary"
                size="sm"
                className="justify-center gap-1.5"
                onClick={() => fileInputRef.current?.click()}
              >
                <HugeiconsIcon icon={FolderOpenIcon} size={12} strokeWidth={1.8} />
                <span>Impor Subtitle</span>
              </Button>
              <Button
                variant="secondary"
                size="sm"
                className="justify-center gap-1.5"
                disabled={subtitleClips.length === 0}
                onClick={handleExportSrt}
              >
                <HugeiconsIcon icon={Download01Icon} size={12} strokeWidth={1.8} />
                <span>Ekspor .SRT</span>
              </Button>
            </div>

            {/* Gaya Subtitle (data-driven dari subtitle_presets) */}
            <div className="space-y-1.5">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-medium text-[#a1a1aa]">Gaya Subtitle</span>
                {subtitleClips.length > 0 && (
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void handleApplyStyleToExisting()}
                    className="cursor-pointer text-[10px] text-[#d4d4d8] underline-offset-2 hover:text-white hover:underline disabled:opacity-40"
                  >
                    Terapkan ke semua
                  </button>
                )}
              </div>
              <div className="grid grid-cols-2 gap-1.5">
                {subtitlePresets.map((preset) => {
                  const isSel = preset.id === activeSubPreset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => handleSelectSubtitlePreset(preset)}
                      className={`flex cursor-pointer flex-col gap-1 rounded-[6px] border px-2 py-1.5 text-left transition-colors ${
                        isSel
                          ? "border-[#f4f4f5] bg-[#1c1c22]"
                          : "border-[#23232a] bg-[#141418] hover:border-[#34343e] hover:bg-[#18181f]"
                      }`}
                    >
                      <div className="flex items-center gap-1 text-[11px] font-bold leading-none">
                        <span style={{ color: preset.text_hex }}>TEKS</span>
                        <span style={{ color: preset.active_hex }}>AKTIF</span>
                      </div>
                      <span className="truncate text-[10px] text-[#a1a1aa]">{preset.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Bahasa AI & Buat Subtitle AI (disiapkan untuk Patch 169 rona-ai) */}
            <LabeledRow label="Bahasa AI">
              <RonaSelect
                value={language}
                onChange={setLanguage}
                options={AI_LANG_OPTIONS}
              />
            </LabeledRow>

            <div className="space-y-1">
              <Button
                variant="secondary"
                size="sm"
                disabled={!aiSubReady || aiBusy || busy}
                onClick={() => void handleGenerateAiSubtitles()}
                title={
                  aiSubReady
                    ? `Transkripsi otomatis via ${transcriberProvider?.name} (${transcriberModel})`
                    : "Nonaktif — atur provider Transcriber di Pengaturan AI"
                }
                className="w-full justify-center gap-1.5"
              >
                <HugeiconsIcon icon={SparklesIcon} size={13} strokeWidth={1.7} />
                <span>{aiBusy ? "Membuat Subtitle AI..." : "Buat Subtitle AI"}</span>
              </Button>
              {!aiSubReady && onOpenAiSettings && (
                <button
                  type="button"
                  onClick={onOpenAiSettings}
                  className="w-full cursor-pointer text-center text-[10px] text-[#8a8a93] hover:text-[#e4e4e7] hover:underline"
                >
                  Atur Transcriber di Pengaturan AI →
                </button>
              )}
            </div>

            {/* Input Naskah / SRT / VTT / ASS */}
            <div className="space-y-1">
              <div className="flex items-center justify-between">
                <span className="text-[10.5px] text-[#8a8a93]">
                  Tempel naskah atau isi SRT / VTT / ASS:
                </span>
                {inputText.trim().length > 0 && (
                  <span className="rounded border border-[#27272f] bg-[#18181d] px-1.5 py-[1px] text-[9.5px] uppercase text-[#a1a1aa]">
                    {detectedFormat} · {parsedPreviewCues.length} klip
                  </span>
                )}
              </div>
              <textarea
                value={inputText}
                onChange={(e) => setInputText(e.target.value)}
                rows={5}
                placeholder="Ketik naskah atau tempel .srt / .vtt / .ass di sini..."
                className="w-full resize-y rounded-[6px] border border-[#23232a] bg-[#0e0e11] px-2.5 py-2 text-[11.5px] leading-relaxed text-[#f4f4f5] placeholder-[#52525b] outline-none focus:border-[#52525b]"
              />
            </div>

            {/* Timing & Chunking */}
            <StackedSliderRow
              label="Mulai"
              value={startSec}
              min={0}
              max={120}
              step={0.5}
              suffix=" dtk"
              decimals={1}
              disabled={hasTimestamps}
              onChange={setStartSec}
            />
            <StackedSliderRow
              label="Durasi Naskah"
              value={durationSec}
              min={1}
              max={120}
              step={0.5}
              suffix=" dtk"
              decimals={1}
              disabled={hasTimestamps}
              onChange={setDurationSec}
            />
            <StackedSliderRow
              label="Maks Kata / Baris"
              value={maxWords}
              min={1}
              max={8}
              step={1}
              suffix=" kata"
              decimals={0}
              onChange={(v) => setMaxWords(Math.max(1, Math.min(8, Math.round(v))))}
            />
            <SwitchRow
              label="Ganti Subtitle Lama"
              checked={replaceExisting}
              onCheckedChange={setReplaceExisting}
            />

            {errorMsg && (
              <div className="rounded-[6px] border border-red-500/30 bg-red-500/10 px-2.5 py-1.5 text-[10.5px] text-red-400">
                {errorMsg}
              </div>
            )}

            {/* Daftar Subtitle Aktif */}
            <div className="space-y-1.5 pt-1">
              <PanelTitle>Daftar Subtitle ({subtitleClips.length})</PanelTitle>
              {subtitleClips.length === 0 ? (
                <PanelEmptyState
                  title="Belum ada subtitle"
                  subtitle='Tempel naskah atau impor .srt lalu klik "Tambah Subtitle". Semua klip otomatis masuk grup "Subtitle".'
                />
              ) : (
                <div className="space-y-1">
                  {subtitleClips.map((clip) => {
                    const isSelected = selectedIds.includes(clip.id);
                    const start = clip.start ?? 0;
                    const end = start + (clip.duration ?? 2);
                    return (
                      <div
                        key={clip.id}
                        className={`group flex items-center gap-1.5 rounded-[5px] border px-2 py-1.5 transition-colors ${
                          isSelected
                            ? "border-[#f4f4f5]/70 bg-[#1d1d24]"
                            : "border-[#222229] bg-[#141418] hover:border-[#32323c] hover:bg-[#191920]"
                        }`}
                      >
                        <button
                          type="button"
                          onClick={() => {
                            onSelect([clip.id]);
                            onSeek?.(start);
                          }}
                          className="min-w-0 flex-1 cursor-pointer text-left"
                        >
                          <div className="mono text-[9.5px] text-[#71717a]">
                            {formatSubtitleTime(start)} – {formatSubtitleTime(end)}
                          </div>
                          <div className="truncate text-[11px] text-[#e4e4e7]">
                            {clip.text || clip.name}
                          </div>
                        </button>
                        {onDeleteNode && (
                          <button
                            type="button"
                            title="Hapus klip subtitle"
                            onClick={() => onDeleteNode(clip.id)}
                            className="inline-flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded text-[#71717a] opacity-0 transition-opacity hover:bg-[#27272f] hover:text-red-400 group-hover:opacity-100"
                          >
                            <HugeiconsIcon icon={Cancel01Icon} size={11} strokeWidth={1.8} />
                          </button>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </PanelContent>

          {/* Footer tombol panjang Tambah Subtitle */}
          <PanelFooter>
            <Button
              variant="primary"
              size="sm"
              disabled={busy || parsedPreviewCues.length === 0}
              onClick={() => void handleAddSubtitles()}
              className="w-full justify-center font-semibold"
            >
              {busy
                ? "Menambahkan Subtitle..."
                : parsedPreviewCues.length > 0
                  ? `Tambah Subtitle (${parsedPreviewCues.length} klip)`
                  : "Tambah Subtitle"}
            </Button>
          </PanelFooter>
        </>
      )}
    </div>
  );
}
