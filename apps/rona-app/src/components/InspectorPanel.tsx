import { useEffect, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  CodeIcon,
  EaseInOutIcon,
  KeyframeAddIcon,
  KeyframeRemoveIcon,
  Layers01Icon,
  LockIcon,
  SlidersHorizontalIcon,
  SparklesIcon,
  SquareUnlock01Icon,
  TextIcon,
  ViewIcon,
  ViewOffIcon,
  VolumeHighIcon,
  VolumeMute02Icon,
} from "@hugeicons/core-free-icons";
import { CubicBezierEditor } from "@/components/CubicBezierEditor";
import { EASING_PRESETS } from "@/components/TimelineDock";
import { Input } from "@/components/ui/input";
import { findLayerWithAbsStart, type LayerSummary, type StudioState } from "@/lib/rona-types";

export type StudioMode = "reel" | "forma";

type InspectorTabId =
  | "teks"
  | "dasar"
  | "sesuaikan"
  | "mask"
  | "efek"
  | "suara"
  | "animasi"
  | "properti";

interface InspectorPanelProps {
  mode: StudioMode;
  state: StudioState | null;
  curveMode?: boolean;
  onUpdateNode: (nodeId: string, patch: Record<string, unknown>) => void | Promise<void>;
  onAddNode?: (kind: string, name?: string | null) => void;
  onSetTiming: (nodeId: string, start: number, duration: number | null) => void;
  onToggleKeyframe?: (nodeId: string) => void;
  onSetKeyframeEasing?: (nodeId: string, time: number, easing: string) => void;
}

const ANCHOR_PRESETS = [
  [0, 0], [0.5, 0], [1, 0],
  [0, 0.5], [0.5, 0.5], [1, 0.5],
  [0, 1], [0.5, 1], [1, 1],
];

const ANIM_PRESETS = [
  { id: "none", label: "None" },
  { id: "pop_in", label: "Pop In" },
  { id: "fade_in", label: "Fade In" },
  { id: "fade_out", label: "Fade Out" },
  { id: "slide_up", label: "Slide Up" },
  { id: "slide_down", label: "Slide Down" },
  { id: "slide_left", label: "Slide Left" },
  { id: "slide_right", label: "Slide Right" },
];

const BLEND_MODES: { value: string; label: string }[] = [
  { value: "normal", label: "Normal" },
  { value: "multiply", label: "Multiply" },
  { value: "screen", label: "Screen" },
  { value: "overlay", label: "Overlay" },
  { value: "darken", label: "Darken" },
  { value: "lighten", label: "Lighten" },
  { value: "color_dodge", label: "Color Dodge" },
  { value: "color_burn", label: "Color Burn" },
  { value: "hard_light", label: "Hard Light" },
  { value: "soft_light", label: "Soft Light" },
  { value: "difference", label: "Difference" },
  { value: "exclusion", label: "Exclusion" },
  { value: "hue", label: "Hue" },
  { value: "saturation", label: "Saturation" },
  { value: "color", label: "Color" },
  { value: "luminosity", label: "Luminosity" },
  { value: "plus_lighter", label: "Plus Lighter" },
];

const FONT_FAMILIES = [
  "Inter",
  "Plus Jakarta Sans",
  "Poppins",
  "Montserrat",
  "Playfair Display",
  "JetBrains Mono",
  "Georgia",
  "Arial",
  "sans-serif",
];

const FONT_WEIGHTS: { value: number; label: string }[] = [
  { value: 300, label: "300 Light" },
  { value: 400, label: "400 Regular" },
  { value: 500, label: "500 Medium" },
  { value: 600, label: "600 SemiBold" },
  { value: 700, label: "700 Bold" },
  { value: 800, label: "800 ExtraBold" },
  { value: 900, label: "900 Black" },
];

const QUICK_EFFECTS = [
  { kind: "effect:base:blur", name: "Blur", label: "Gaussian Blur" },
  { kind: "effect:base:color_adjust", name: "Color Adjust", label: "Color Adjust" },
  { kind: "effect:base:vignette", name: "Vignette", label: "Vignette" },
  { kind: "effect:base:chromatic_aberration", name: "Chromatic", label: "Chromatic Aberration" },
];

function buildVisibleTabs(mode: StudioMode, layer: LayerSummary): { id: InspectorTabId; label: string }[] {
  const isText = layer.kind === "text" || layer.text != null;
  const isAudio = layer.kind === "audio";
  const hasAudio = layer.kind === "video" || layer.kind === "audio";

  if (mode === "forma") {
    const tabs: { id: InspectorTabId; label: string }[] = [];
    if (isText) tabs.push({ id: "teks", label: "Teks" });
    tabs.push({ id: "dasar", label: "Dasar" });
    tabs.push({ id: "sesuaikan", label: "Sesuaikan" });
    tabs.push({ id: "properti", label: "Properti" });
    return tabs;
  }

  const tabs: { id: InspectorTabId; label: string }[] = [];
  if (isText) tabs.push({ id: "teks", label: "Teks" });
  tabs.push({ id: "dasar", label: "Dasar" });
  if (!isAudio) {
    tabs.push({ id: "sesuaikan", label: "Sesuaikan" });
    tabs.push({ id: "mask", label: "Mask" });
    tabs.push({ id: "efek", label: "Efek" });
  }
  if (hasAudio) tabs.push({ id: "suara", label: "Suara" });
  tabs.push({ id: "animasi", label: "Animasi" });
  tabs.push({ id: "properti", label: "Properti" });
  return tabs;
}

function defaultTabFor(mode: StudioMode, layer: LayerSummary, curveMode: boolean): InspectorTabId {
  if (mode === "reel") {
    if (curveMode) return "animasi";
    if (layer.effect_id) return "efek";
    if (layer.kind === "audio") return "suara";
  }
  if (layer.kind === "text" || layer.text != null) return "teks";
  return "dasar";
}

export function InspectorPanel({
  mode,
  state,
  curveMode = false,
  onUpdateNode,
  onAddNode,
  onSetTiming,
  onToggleKeyframe,
  onSetKeyframeEasing,
}: InspectorPanelProps) {
  const selectedIds = state?.selected ?? [];
  const selectedInfo =
    selectedIds.length === 1 && state
      ? findLayerWithAbsStart(state.layers, selectedIds[0])
      : undefined;
  const rawLayer: LayerSummary | undefined = selectedInfo?.layer;

  const [draft, setDraft] = useState<Record<string, unknown>>({});
  const draftSeqRef = useRef(0);
  const [activeTab, setActiveTab] = useState<InspectorTabId>("dasar");
  const [pathRadius, setPathRadius] = useState(180);
  const [pathAmp, setPathAmp] = useState(44);
  const [warpPreset, setWarpPreset] = useState<string>("none");
  const [warpBend, setWarpBend] = useState(0.5);
  const [warpH, setWarpH] = useState(0.0);
  const [warpV, setWarpV] = useState(0.0);
  const [activePathPreset, setActivePathPreset] = useState<string>("none");

  useEffect(() => {
    setDraft({});
  }, [rawLayer?.id]);

  const layer: LayerSummary | undefined = rawLayer
    ? {
        ...rawLayer,
        ...(draft as Partial<LayerSummary>),
        effect_params:
          draft.effect_params && typeof draft.effect_params === "object"
            ? { ...(rawLayer.effect_params ?? {}), ...(draft.effect_params as Record<string, unknown>) }
            : rawLayer.effect_params,
      }
    : undefined;

  const visibleTabs = useMemo(
    () => (layer ? buildVisibleTabs(mode, layer) : []),
    [mode, layer?.id, layer?.kind, layer?.text != null]
  );

  useEffect(() => {
    if (!layer) return;
    if (curveMode && mode === "reel") {
      setActiveTab("animasi");
      return;
    }
    const valid = visibleTabs.some((t) => t.id === activeTab);
    if (!valid) {
      setActiveTab(defaultTabFor(mode, layer, curveMode));
    }
  }, [layer?.id, mode, curveMode, visibleTabs]);

  useEffect(() => {
    if (!layer) return;
    setActiveTab(defaultTabFor(mode, layer, curveMode));
  }, [layer?.id]);

  const patchNode = (nodeId: string, patch: Record<string, unknown>) => {
    const seq = ++draftSeqRef.current;
    setDraft((prev) => {
      const next: Record<string, unknown> = { ...prev, ...patch };
      if (
        prev.effect_params &&
        patch.effect_params &&
        typeof prev.effect_params === "object" &&
        typeof patch.effect_params === "object"
      ) {
        next.effect_params = {
          ...(prev.effect_params as Record<string, unknown>),
          ...(patch.effect_params as Record<string, unknown>),
        };
      }
      return next;
    });
    void Promise.resolve(onUpdateNode(nodeId, patch)).finally(() => {
      if (seq === draftSeqRef.current) {
        setDraft({});
      }
    });
  };

  const effectDesc = layer?.effect_id
    ? state?.catalog.find((c) => c.id === layer.effect_id)
    : undefined;

  const curTime = state?.clock.time ?? 0;
  const absStart = selectedInfo?.absStart ?? 0;
  const localT = Math.max(0, curTime - absStart);
  const kfs = layer?.keyframes ?? [];
  const hasKfHere = kfs.some((kf) => Math.abs(kf.time - localT) <= 0.05);
  const activeKf =
    kfs.find((kf) => Math.abs(kf.time - localT) <= 0.05) ??
    [...kfs].reverse().find((kf) => kf.time <= localT + 0.05) ??
    kfs[0] ??
    null;

  const scaleX = layer?.scale_x ?? 1;
  const scaleY = layer?.scale_y ?? 1;

  return (
    <aside className="flex h-full w-72 shrink-0 flex-col border-l border-zinc-800 bg-zinc-950/95">
      {/* Header */}
      <div className="flex h-9 shrink-0 items-center justify-between border-b border-zinc-800 px-3 text-xs font-semibold">
        <span className="flex items-center gap-1.5 text-zinc-100">
          <HugeiconsIcon icon={SlidersHorizontalIcon} size={13} strokeWidth={1.8} className="text-zinc-400" />
          Inspector
        </span>
        <div className="flex items-center gap-1.5">
          {layer && (
            <>
              <button
                type="button"
                title={layer.visible ? "Sembunyikan layer" : "Tampilkan layer"}
                onClick={() => patchNode(layer.id, { visible: !layer.visible })}
                className="cursor-pointer rounded p-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
              >
                <HugeiconsIcon icon={layer.visible ? ViewIcon : ViewOffIcon} size={12} strokeWidth={1.8} />
              </button>
              <button
                type="button"
                title={layer.locked ? "Buka kunci layer" : "Kunci layer"}
                onClick={() => patchNode(layer.id, { locked: !layer.locked })}
                className="cursor-pointer rounded p-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
              >
                <HugeiconsIcon icon={layer.locked ? LockIcon : SquareUnlock01Icon} size={12} strokeWidth={1.8} />
              </button>
            </>
          )}
          <span className="truncate rounded bg-zinc-900 px-1.5 py-0.5 text-[10px] font-normal text-zinc-400">
            {layer?.kind ?? (selectedIds.length > 1 ? `${selectedIds.length} terpilih` : "—")}
          </span>
        </div>
      </div>

      {!layer ? (
        <div className="p-3.5 text-xs leading-relaxed text-zinc-500">
          {selectedIds.length > 1
            ? "Beberapa layer terpilih. Putar/geser bersama lewat gizmo atau klik Group (Ctrl+G)."
            : "Klik objek di kanvas, daftar layer, atau timeline untuk mengedit properti."}
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col">
          {/* Contextual egui-style Tab Strip */}
          <div className="flex shrink-0 flex-wrap gap-0.5 border-b border-zinc-800 bg-zinc-950 px-1.5 py-1.5">
            {visibleTabs.map((tab) => {
              const active = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setActiveTab(tab.id)}
                  className={`cursor-pointer rounded px-2 py-1 text-[10.5px] font-medium transition-colors ${
                    active
                      ? "bg-indigo-500/20 text-indigo-300 ring-1 ring-inset ring-indigo-500/40"
                      : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200"
                  }`}
                >
                  {tab.label}
                </button>
              );
            })}
          </div>

          {/* Scrollable Tab Body */}
          <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3 text-xs">
            {/* ==================== TEKS ==================== */}
            {activeTab === "teks" && (
              <div className="space-y-3">
                <label className="block space-y-1">
                  <span className="flex items-center gap-1 text-[11px] text-zinc-400">
                    <HugeiconsIcon icon={TextIcon} size={11} strokeWidth={1.8} />
                    Isi Teks
                  </span>
                  <textarea
                    rows={3}
                    value={layer.text ?? ""}
                    onChange={(e) => patchNode(layer.id, { text: e.target.value })}
                    className="w-full resize-y rounded-md border border-zinc-800 bg-zinc-900 px-2 py-1.5 text-xs text-zinc-100 focus:border-indigo-500 focus:outline-none"
                  />
                </label>

                <label className="block space-y-1">
                  <span className="text-[11px] text-zinc-400">Font Family</span>
                  <select
                    value={layer.font_family ?? "Inter"}
                    onChange={(e) => patchNode(layer.id, { font_family: e.target.value })}
                    className="h-7 w-full cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-2 text-xs text-zinc-100"
                  >
                    {!FONT_FAMILIES.includes(layer.font_family ?? "Inter") && layer.font_family && (
                      <option value={layer.font_family} className="bg-zinc-900 text-zinc-100">
                        {layer.font_family}
                      </option>
                    )}
                    {FONT_FAMILIES.map((f) => (
                      <option key={f} value={f} className="bg-zinc-900 text-zinc-100">
                        {f}
                      </option>
                    ))}
                  </select>
                </label>

                <div className="grid grid-cols-2 gap-2">
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Ukuran (px)</span>
                    <Input
                      type="number"
                      min={6}
                      max={400}
                      className="mono h-7 text-xs"
                      value={Math.round(layer.font_size ?? 48)}
                      onChange={(e) => patchNode(layer.id, { font_size: Number(e.target.value) })}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Ketebalan</span>
                    <select
                      value={layer.font_weight ?? 700}
                      onChange={(e) => patchNode(layer.id, { font_weight: Number(e.target.value) })}
                      className="h-7 w-full cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-1.5 text-xs text-zinc-100"
                    >
                      {FONT_WEIGHTS.map((w) => (
                        <option key={w.value} value={w.value} className="bg-zinc-900 text-zinc-100">
                          {w.label}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>

                <div className="grid grid-cols-2 gap-2">
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Line Height</span>
                    <Input
                      type="number"
                      step={0.05}
                      min={0.6}
                      max={4}
                      className="mono h-7 text-xs"
                      value={Number((layer.line_height ?? 1.2).toFixed(2))}
                      onChange={(e) => patchNode(layer.id, { line_height: Number(e.target.value) })}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Letter Spacing</span>
                    <Input
                      type="number"
                      step={0.5}
                      min={-20}
                      max={60}
                      className="mono h-7 text-xs"
                      value={Number((layer.letter_spacing ?? 0).toFixed(1))}
                      onChange={(e) => patchNode(layer.id, { letter_spacing: Number(e.target.value) })}
                    />
                  </label>
                </div>

                {/* Horizontal Alignment */}
                <div className="space-y-1">
                  <span className="text-[11px] text-zinc-400">Perataan Horizontal</span>
                  <div className="grid grid-cols-4 gap-1">
                    {(["left", "center", "right", "justify"] as const).map((al) => {
                      const active = (layer.text_align ?? "left") === al;
                      return (
                        <button
                          key={al}
                          type="button"
                          onClick={() => patchNode(layer.id, { text_align: al })}
                          className={`cursor-pointer rounded border py-1 text-[10px] capitalize transition-colors ${
                            active
                              ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                              : "border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          {al}
                        </button>
                      );
                    })}
                  </div>
                </div>

                {/* Vertical Alignment & Italic */}
                <div className="grid grid-cols-4 gap-1">
                  {(["top", "middle", "bottom"] as const).map((val) => {
                    const active = (layer.vertical_align ?? "top") === val;
                    return (
                      <button
                        key={val}
                        type="button"
                        onClick={() => patchNode(layer.id, { vertical_align: val })}
                        className={`cursor-pointer rounded border py-1 text-[10px] capitalize transition-colors ${
                          active
                            ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                            : "border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                        }`}
                      >
                        {val}
                      </button>
                    );
                  })}
                  <button
                    type="button"
                    onClick={() => patchNode(layer.id, { italic: !layer.italic })}
                    className={`cursor-pointer rounded border py-1 text-[10px] italic transition-colors ${
                      layer.italic
                        ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                        : "border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                    }`}
                  >
                    Italic
                  </button>
                </div>

                {/* Text Transform */}
                <label className="block space-y-1">
                  <span className="text-[11px] text-zinc-400">Transformasi Huruf</span>
                  <select
                    value={layer.text_transform ?? "none"}
                    onChange={(e) => patchNode(layer.id, { text_transform: e.target.value })}
                    className="h-7 w-full cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-2 text-xs text-zinc-100"
                  >
                    <option value="none" className="bg-zinc-900 text-zinc-100">Normal</option>
                    <option value="uppercase" className="bg-zinc-900 text-zinc-100">UPPERCASE</option>
                    <option value="lowercase" className="bg-zinc-900 text-zinc-100">lowercase</option>
                    <option value="title_case" className="bg-zinc-900 text-zinc-100">Title Case</option>
                    <option value="capitalize" className="bg-zinc-900 text-zinc-100">Capitalize</option>
                  </select>
                </label>

                {/* Mode Ukuran Teks (Hybrid Figma + Illustrator) */}
                <div className="space-y-1 border-t border-zinc-800 pt-2.5">
                  <span className="text-[11px] text-zinc-400">Mode Ukuran Teks</span>
                  <div className="grid grid-cols-3 gap-1">
                    {(
                      [
                        { id: "auto_width", label: "Auto Width", title: "Point Type: kotak gizmo pas mengikuti teks" },
                        { id: "auto_height", label: "Auto Height", title: "Lebar tetap (word-wrap), tinggi otomatis" },
                        { id: "fixed", label: "Fixed Box", title: "Area Type: lebar & tinggi kotak terkunci" },
                      ] as const
                    ).map((m) => {
                      const active = (layer.text_sizing ?? "auto_width") === m.id;
                      return (
                        <button
                          key={m.id}
                          type="button"
                          title={m.title}
                          onClick={() => patchNode(layer.id, { text_sizing: m.id })}
                          className={`cursor-pointer rounded border py-1 text-[10px] transition-colors ${
                            active
                              ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                              : "border-zinc-800 bg-zinc-900 text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          {m.label}
                        </button>
                      );
                    })}
                  </div>
                </div>

                {/* Text on Path (Circle, Arc, Wave, Spiral, Custom SVG) */}
                <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] font-medium text-zinc-200">Teks di Path (Melengkung)</span>
                    {(() => {
                    const shapeLayers = (state?.layers ?? []).filter(
                      (cand) =>
                        cand.id !== layer.id &&
                        ["rect", "ellipse", "shape", "polygon", "line", "path"].includes(cand.kind)
                    );
                    return (
                      <label className="block space-y-1 pt-0.5">
                        <span className="text-[10px] text-zinc-400">Ambil Kurva dari Shape di Scene</span>
                        <select
                          value=""
                          disabled={shapeLayers.length === 0}
                          onChange={(e) => {
                            const sid = e.target.value;
                            if (!sid) return;
                            setActivePathPreset("custom");
                            patchNode(layer.id, { text_path_from_shape_id: sid });
                          }}
                          className="h-7 w-full cursor-pointer rounded border border-zinc-700 bg-zinc-950 px-2 text-[11px] text-zinc-100 disabled:cursor-not-allowed disabled:opacity-50"
                        >
                          <option value="" className="bg-zinc-900 text-zinc-400">
                            {shapeLayers.length > 0
                              ? "Pilih shape yang ada di canvas..."
                              : "Belum ada shape di scene"}
                          </option>
                          {shapeLayers.map((sh) => (
                            <option key={sh.id} value={sh.id} className="bg-zinc-900 text-zinc-100">
                              {sh.name} ({sh.kind})
                            </option>
                          ))}
                        </select>
                      </label>
                    );
                  })()}

                  {layer.text_path_d && (
                      <button
                        type="button"
                        onClick={() => {
                          setActivePathPreset("none");
                          patchNode(layer.id, { text_path_preset: "none" });
                        }}
                        className="cursor-pointer text-[10px] text-zinc-400 hover:text-zinc-200"
                      >
                        Reset
                      </button>
                    )}
                  </div>
                  <div className="grid grid-cols-3 gap-1">
                    {[
                      { id: "none", label: "Normal" },
                      { id: "circle", label: "Lingkaran" },
                      { id: "arc_up", label: "Busur Atas" },
                      { id: "arc_down", label: "Busur Bawah" },
                      { id: "wave", label: "Gelombang" },
                      { id: "spiral", label: "Spiral" },
                    ].map((pr) => {
                      const isCur = pr.id === "none" ? !layer.text_path_d : activePathPreset === pr.id && Boolean(layer.text_path_d);
                      return (
                        <button
                          key={pr.id}
                          type="button"
                          onClick={() => {
                            setActivePathPreset(pr.id);
                            patchNode(layer.id, {
                              text_path_preset: pr.id,
                              text_path_radius: pathRadius,
                              text_path_amplitude: pathAmp,
                            });
                          }}
                          className={`cursor-pointer rounded border py-1 text-[10px] transition-colors ${
                            isCur
                              ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                              : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          {pr.label}
                        </button>
                      );
                    })}
                  </div>

                  {layer.text_path_d && (
                    <div className="space-y-2 pt-1">
                      <label className="block space-y-1">
                        <div className="flex justify-between text-[10px] text-zinc-400">
                          <span>Radius / Ukuran Kurva</span>
                          <span className="mono">{pathRadius} px</span>
                        </div>
                        <input
                          type="range"
                          min={50}
                          max={460}
                          step={5}
                          value={pathRadius}
                          onChange={(e) => {
                            const r = Number(e.target.value);
                            setPathRadius(r);
                            if (activePathPreset !== "none") {
                              patchNode(layer.id, {
                                text_path_preset: activePathPreset,
                                text_path_radius: r,
                                text_path_amplitude: pathAmp,
                              });
                            }
                          }}
                          className="w-full cursor-pointer accent-indigo-500"
                        />
                      </label>

                      {activePathPreset === "wave" && (
                        <label className="block space-y-1">
                          <div className="flex justify-between text-[10px] text-zinc-400">
                            <span>Amplitudo Gelombang</span>
                            <span className="mono">{pathAmp} px</span>
                          </div>
                          <input
                            type="range"
                            min={-140}
                            max={140}
                            step={2}
                            value={pathAmp}
                            onChange={(e) => {
                              const a = Number(e.target.value);
                              setPathAmp(a);
                              patchNode(layer.id, {
                                text_path_preset: "wave",
                                text_path_radius: pathRadius,
                                text_path_amplitude: a,
                              });
                            }}
                            className="w-full cursor-pointer accent-indigo-500"
                          />
                        </label>
                      )}

                      <label className="block space-y-1">
                        <div className="flex justify-between text-[10px] text-zinc-400">
                          <span>Offset di Kurva</span>
                          <span className="mono">{Math.round((layer.text_path_offset ?? 0) * 100)}%</span>
                        </div>
                        <input
                          type="range"
                          min={-0.5}
                          max={1}
                          step={0.01}
                          value={layer.text_path_offset ?? 0}
                          onChange={(e) =>
                            patchNode(layer.id, { text_path_offset: Number(e.target.value) })
                          }
                          className="w-full cursor-pointer accent-indigo-500"
                        />
                      </label>

                      <label className="block space-y-1">
                        <div className="flex justify-between text-[10px] text-zinc-400">
                          <span>Jarak Baseline</span>
                          <span className="mono">{Math.round(layer.text_path_baseline ?? 0)} px</span>
                        </div>
                        <input
                          type="range"
                          min={-100}
                          max={100}
                          step={1}
                          value={layer.text_path_baseline ?? 0}
                          onChange={(e) =>
                            patchNode(layer.id, { text_path_baseline: Number(e.target.value) })
                          }
                          className="w-full cursor-pointer accent-indigo-500"
                        />
                      </label>

                      <div className="grid grid-cols-2 gap-1.5">
                        <label className="block space-y-1">
                          <span className="text-[10px] text-zinc-400">Posisi di Kurva</span>
                          <select
                            value={layer.text_path_align ?? "baseline"}
                            onChange={(e) =>
                              patchNode(layer.id, { text_path_align: e.target.value })
                            }
                            className="h-7 w-full cursor-pointer rounded border border-zinc-800 bg-zinc-950 px-1.5 text-[10px] text-zinc-200"
                          >
                            <option value="baseline">Baseline</option>
                            <option value="center">Tengah (Center)</option>
                            <option value="ascender">Dalam (Ascender)</option>
                            <option value="descender">Luar (Descender)</option>
                          </select>
                        </label>
                        <label className="block space-y-1">
                          <span className="text-[10px] text-zinc-400">Sisi Kurva</span>
                          <select
                            value={layer.text_path_side ?? "outside"}
                            onChange={(e) =>
                              patchNode(layer.id, { text_path_side: e.target.value })
                            }
                            className="h-7 w-full cursor-pointer rounded border border-zinc-800 bg-zinc-950 px-1.5 text-[10px] text-zinc-200"
                          >
                            <option value="outside">Luar (Outside)</option>
                            <option value="inside">Dalam (Inside)</option>
                          </select>
                        </label>
                      </div>

                      <label className="block space-y-1">
                        <span className="text-[10px] text-zinc-400">Efek Orientasi Huruf</span>
                        <div className="grid grid-cols-3 gap-1">
                          {[
                            { id: "rainbow", label: "Rainbow" },
                            { id: "stair_step", label: "Stair Step" },
                            { id: "skew", label: "Skew" },
                          ].map((ef) => {
                            const active = (layer.text_path_effect ?? "rainbow") === ef.id;
                            return (
                              <button
                                key={ef.id}
                                type="button"
                                onClick={() => patchNode(layer.id, { text_path_effect: ef.id })}
                                className={`cursor-pointer rounded border py-1 text-[10px] transition-colors ${
                                  active
                                    ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                                    : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
                                }`}
                              >
                                {ef.label}
                              </button>
                            );
                          })}
                        </div>
                      </label>

                      <label className="flex cursor-pointer items-center justify-between text-[11px] text-zinc-300">
                        <span>Rentangkan ke Kurva (Fit)</span>
                        <input
                          type="checkbox"
                          checked={Boolean(layer.text_path_fit)}
                          onChange={(e) =>
                            patchNode(layer.id, { text_path_fit: e.target.checked })
                          }
                          className="h-3.5 w-3.5 cursor-pointer accent-indigo-500"
                        />
                      </label>

                      <label className="flex cursor-pointer items-center justify-between text-[11px] text-zinc-300">
                        <span>Balik Arah Kurva (Flip)</span>
                        <input
                          type="checkbox"
                          checked={Boolean(layer.text_path_flip)}
                          onChange={(e) =>
                            patchNode(layer.id, { text_path_flip: e.target.checked })
                          }
                          className="h-3.5 w-3.5 cursor-pointer accent-indigo-500"
                        />
                      </label>

                      <label className="block space-y-1">
                        <span className="text-[10px] text-zinc-400">Custom SVG Path (d)</span>
                        <input
                          type="text"
                          value={layer.text_path_d}
                          onChange={(e) => {
                            setActivePathPreset("custom");
                            patchNode(layer.id, { text_path_d: e.target.value });
                          }}
                          className="mono h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-[10px] text-zinc-200"
                        />
                      </label>
                    </div>
                  )}
                </div>
                {/* Envelope Warp / Distorsi Bentuk (Style.warp — Bicubic Mesh) */}
                <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] font-medium text-zinc-200">Warp / Distorsi Bentuk</span>
                    {layer.has_warp && (
                      <button
                        type="button"
                        onClick={() => {
                          setWarpPreset("none");
                          patchNode(layer.id, { warp_preset: "none" });
                        }}
                        className="cursor-pointer text-[10px] text-zinc-400 hover:text-zinc-200"
                      >
                        Reset
                      </button>
                    )}
                  </div>
                  <div className="grid grid-cols-3 gap-1">
                    {[
                      { id: "none", label: "Normal" },
                      { id: "arc", label: "Arc" },
                      { id: "arch", label: "Arch" },
                      { id: "arc_upper", label: "Arc Atas" },
                      { id: "arc_lower", label: "Arc Bawah" },
                      { id: "flag", label: "Flag" },
                      { id: "wave", label: "Wave" },
                      { id: "bulge", label: "Bulge" },
                      { id: "fish", label: "Fish" },
                      { id: "rise", label: "Rise" },
                      { id: "squeeze", label: "Squeeze" },
                      { id: "perspective", label: "Perspektif" },
                    ].map((wp) => {
                      const isCur = wp.id === "none" ? !layer.has_warp : warpPreset === wp.id && Boolean(layer.has_warp);
                      return (
                        <button
                          key={wp.id}
                          type="button"
                          onClick={() => {
                            setWarpPreset(wp.id);
                            patchNode(layer.id, {
                              warp_preset: wp.id,
                              warp_bend: warpBend,
                              warp_h_distort: warpH,
                              warp_v_distort: warpV,
                              warp_intensity: layer.warp_intensity ?? 1.0,
                            });
                          }}
                          className={`cursor-pointer rounded border py-1 text-[10px] transition-colors ${
                            isCur
                              ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                              : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          {wp.label}
                        </button>
                      );
                    })}
                  </div>
                  {layer.has_warp && (
                    <div className="space-y-2 pt-1">
                      <label className="block space-y-1">
                        <div className="flex justify-between text-[10px] text-zinc-400">
                          <span>Lengkungan (Bend)</span>
                          <span className="mono">{Math.round(warpBend * 100)}%</span>
                        </div>
                        <input
                          type="range"
                          min={-1}
                          max={1}
                          step={0.05}
                          value={warpBend}
                          onChange={(e) => {
                            const b = Number(e.target.value);
                            setWarpBend(b);
                            if (warpPreset !== "none") {
                              patchNode(layer.id, {
                                warp_preset: warpPreset,
                                warp_bend: b,
                                warp_h_distort: warpH,
                                warp_v_distort: warpV,
                                warp_intensity: layer.warp_intensity ?? 1.0,
                              });
                            }
                          }}
                          className="w-full cursor-pointer accent-indigo-500"
                        />
                      </label>
                      <div className="grid grid-cols-2 gap-2">
                        <label className="block space-y-1">
                          <div className="flex justify-between text-[10px] text-zinc-400">
                            <span>Distorsi H</span>
                            <span className="mono">{Math.round(warpH * 100)}%</span>
                          </div>
                          <input
                            type="range"
                            min={-1}
                            max={1}
                            step={0.05}
                            value={warpH}
                            onChange={(e) => {
                              const h = Number(e.target.value);
                              setWarpH(h);
                              if (warpPreset !== "none") {
                                patchNode(layer.id, {
                                  warp_preset: warpPreset,
                                  warp_bend: warpBend,
                                  warp_h_distort: h,
                                  warp_v_distort: warpV,
                                  warp_intensity: layer.warp_intensity ?? 1.0,
                                });
                              }
                            }}
                            className="w-full cursor-pointer accent-indigo-500"
                          />
                        </label>
                        <label className="block space-y-1">
                          <div className="flex justify-between text-[10px] text-zinc-400">
                            <span>Distorsi V</span>
                            <span className="mono">{Math.round(warpV * 100)}%</span>
                          </div>
                          <input
                            type="range"
                            min={-1}
                            max={1}
                            step={0.05}
                            value={warpV}
                            onChange={(e) => {
                              const v = Number(e.target.value);
                              setWarpV(v);
                              if (warpPreset !== "none") {
                                patchNode(layer.id, {
                                  warp_preset: warpPreset,
                                  warp_bend: warpBend,
                                  warp_h_distort: warpH,
                                  warp_v_distort: v,
                                  warp_intensity: layer.warp_intensity ?? 1.0,
                                });
                              }
                            }}
                            className="w-full cursor-pointer accent-indigo-500"
                          />
                        </label>
                      </div>
                      <label className="block space-y-1">
                        <div className="flex justify-between text-[10px] text-zinc-400">
                          <span>Intensitas Warp</span>
                          <span className="mono">{Math.round((layer.warp_intensity ?? 1) * 100)}%</span>
                        </div>
                        <input
                          type="range"
                          min={0}
                          max={1.5}
                          step={0.05}
                          value={layer.warp_intensity ?? 1}
                          onChange={(e) =>
                            patchNode(layer.id, { warp_intensity: Number(e.target.value) })
                          }
                          className="w-full cursor-pointer accent-indigo-500"
                        />
                      </label>
                    </div>
                  )}
                </div>

                {/* Text Color */}
                {layer.fill_hex && (
                  <label className="flex items-center justify-between border-t border-zinc-800 pt-2.5">
                    <span className="text-[11px] text-zinc-400">Warna Teks</span>
                    <div className="flex items-center gap-1.5">
                      <span className="mono text-[10px] text-zinc-400">
                        {layer.fill_hex.slice(0, 7).toUpperCase()}
                      </span>
                      <input
                        type="color"
                        value={layer.fill_hex.slice(0, 7)}
                        onChange={(e) => patchNode(layer.id, { fill_hex: e.target.value })}
                        className="h-6 w-9 cursor-pointer rounded border border-zinc-700 bg-zinc-900"
                      />
                    </div>
                  </label>
                )}
              </div>
            )}

            {/* ==================== DASAR ==================== */}
            {activeTab === "dasar" && (
              <div className="space-y-3">
                <label className="block space-y-1">
                  <span className="text-[11px] text-zinc-400">Nama Layer</span>
                  <Input
                    className="h-7 text-xs"
                    value={layer.name}
                    onChange={(e) => patchNode(layer.id, { name: e.target.value })}
                  />
                </label>

                {/* Quick Align to Canvas */}
                {state && (
                  <div className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Sejajarkan ke Kanvas</span>
                    <div className="grid grid-cols-6 gap-1">
                      {[
                        { label: "⇤", title: "Rata Kiri", patch: { x: 0 } },
                        { label: "↔", title: "Tengah Horizontal", patch: { x: Math.round((state.scene.width - layer.w) / 2) } },
                        { label: "⇥", title: "Rata Kanan", patch: { x: Math.round(state.scene.width - layer.w) } },
                        { label: "⤒", title: "Rata Atas", patch: { y: 0 } },
                        { label: "↕", title: "Tengah Vertikal", patch: { y: Math.round((state.scene.height - layer.h) / 2) } },
                        { label: "⤓", title: "Rata Bawah", patch: { y: Math.round(state.scene.height - layer.h) } },
                      ].map((al) => (
                        <button
                          key={al.title}
                          type="button"
                          title={al.title}
                          onClick={() => patchNode(layer.id, al.patch)}
                          className="cursor-pointer rounded border border-zinc-800 bg-zinc-900 py-1 text-[11px] text-zinc-300 transition-colors hover:border-indigo-500 hover:bg-zinc-800 hover:text-zinc-100"
                        >
                          {al.label}
                        </button>
                      ))}
                    </div>
                  </div>
                )}

                <div className="grid grid-cols-2 gap-2">
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">X</span>
                    <Input
                      type="number"
                      className="mono h-7 text-xs"
                      value={Math.round(layer.x)}
                      onChange={(e) => patchNode(layer.id, { x: Number(e.target.value) })}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Y</span>
                    <Input
                      type="number"
                      className="mono h-7 text-xs"
                      value={Math.round(layer.y)}
                      onChange={(e) => patchNode(layer.id, { y: Number(e.target.value) })}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">W</span>
                    <Input
                      type="number"
                      min={1}
                      className="mono h-7 text-xs"
                      value={Math.round(layer.w)}
                      onChange={(e) => patchNode(layer.id, { w: Number(e.target.value) })}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">H</span>
                    <Input
                      type="number"
                      min={1}
                      className="mono h-7 text-xs"
                      value={Math.round(layer.h)}
                      onChange={(e) => patchNode(layer.id, { h: Number(e.target.value) })}
                    />
                  </label>
                </div>

                {/* Scale & Flip */}
                <div className="space-y-1.5 border-t border-zinc-800 pt-2.5">
                  <div className="flex items-center justify-between text-[11px] text-zinc-400">
                    <span>Skala &amp; Balik</span>
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        onClick={() => patchNode(layer.id, { scale_x: -scaleX })}
                        className="cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 text-[10px] text-zinc-300 hover:border-zinc-600"
                      >
                        Flip H
                      </button>
                      <button
                        type="button"
                        onClick={() => patchNode(layer.id, { scale_y: -scaleY })}
                        className="cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-1.5 py-0.5 text-[10px] text-zinc-300 hover:border-zinc-600"
                      >
                        Flip V
                      </button>
                      {(Math.abs(scaleX - 1) > 0.01 || Math.abs(scaleY - 1) > 0.01) && (
                        <button
                          type="button"
                          onClick={() => patchNode(layer.id, { scale_x: 1, scale_y: 1 })}
                          className="cursor-pointer text-[10px] text-indigo-400 hover:text-indigo-300"
                        >
                          Reset
                        </button>
                      )}
                    </div>
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    <label className="space-y-1">
                      <span className="text-[10px] text-zinc-500">Scale X</span>
                      <Input
                        type="number"
                        step={0.05}
                        className="mono h-7 text-xs"
                        value={Number(scaleX.toFixed(2))}
                        onChange={(e) => patchNode(layer.id, { scale_x: Number(e.target.value) })}
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-[10px] text-zinc-500">Scale Y</span>
                      <Input
                        type="number"
                        step={0.05}
                        className="mono h-7 text-xs"
                        value={Number(scaleY.toFixed(2))}
                        onChange={(e) => patchNode(layer.id, { scale_y: Number(e.target.value) })}
                      />
                    </label>
                  </div>
                </div>

                {/* Rotation & Radius */}
                <div className="grid grid-cols-2 gap-2">
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Rotasi (°)</span>
                    <Input
                      type="number"
                      className="mono h-7 text-xs"
                      value={Number(layer.rotation.toFixed(1))}
                      onChange={(e) => patchNode(layer.id, { rotation: Number(e.target.value) })}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Sudut (px)</span>
                    <Input
                      type="number"
                      min={0}
                      className="mono h-7 text-xs"
                      value={Math.round(layer.corner_radius)}
                      onChange={(e) => patchNode(layer.id, { corner_radius: Number(e.target.value) })}
                    />
                  </label>
                </div>

                {/* Anchor 3x3 */}
                <div className="flex items-center justify-between border-t border-zinc-800 pt-2.5">
                  <span className="text-[11px] text-zinc-400">
                    Anchor ({layer.anchor_x.toFixed(2)}, {layer.anchor_y.toFixed(2)})
                  </span>
                  <div className="grid w-fit grid-cols-3 gap-1 rounded-md border border-zinc-800 bg-zinc-900 p-1">
                    {ANCHOR_PRESETS.map(([ax, ay], i) => {
                      const active =
                        Math.abs(layer.anchor_x - ax) < 0.05 && Math.abs(layer.anchor_y - ay) < 0.05;
                      return (
                        <button
                          key={i}
                          type="button"
                          onClick={() => patchNode(layer.id, { anchor_x: ax, anchor_y: ay })}
                          className={`h-3.5 w-3.5 cursor-pointer rounded-sm transition-colors ${
                            active ? "bg-indigo-500" : "bg-zinc-700 hover:bg-zinc-500"
                          }`}
                        />
                      );
                    })}
                  </div>
                </div>

                {/* Media Fit */}
                {(layer.kind === "image" || layer.kind === "video") && (
                  <div className="space-y-1.5 border-t border-zinc-800 pt-2.5">
                    <span className="text-[11px] text-zinc-400">Media Fit</span>
                    <select
                      value={layer.media_fit ?? "cover"}
                      onChange={(e) => patchNode(layer.id, { media_fit: e.target.value })}
                      className="h-7 w-full cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-2 text-xs text-zinc-100"
                    >
                      <option value="cover" className="bg-zinc-900 text-zinc-100">Cover (Auto-crop)</option>
                      <option value="contain" className="bg-zinc-900 text-zinc-100">Contain (Utuh)</option>
                      <option value="fill" className="bg-zinc-900 text-zinc-100">Fill (Stretch)</option>
                      <option value="none" className="bg-zinc-900 text-zinc-100">None (Piksel asli)</option>
                    </select>
                  </div>
                )}

                {/* Video Playback (Speed / Reverse / Loop) */}
                {mode === "reel" && layer.kind === "video" && (
                  <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                    <div className="flex items-center justify-between text-[11px] text-zinc-300">
                      <span className="font-medium">Kecepatan Video</span>
                      <span className="mono text-indigo-300">{(layer.video_speed ?? 1).toFixed(2)}x</span>
                    </div>
                    <input
                      type="range"
                      min={0.25}
                      max={4}
                      step={0.05}
                      value={layer.video_speed ?? 1}
                      onChange={(e) => patchNode(layer.id, { video_speed: Number(e.target.value) })}
                      className="w-full cursor-pointer accent-indigo-500"
                    />
                    <div className="grid grid-cols-4 gap-1">
                      {[0.5, 1, 1.5, 2].map((spd) => (
                        <button
                          key={spd}
                          type="button"
                          onClick={() => patchNode(layer.id, { video_speed: spd })}
                          className={`cursor-pointer rounded border py-0.5 text-[10px] ${
                            Math.abs((layer.video_speed ?? 1) - spd) < 0.02
                              ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                              : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
                          }`}
                        >
                          {spd}x
                        </button>
                      ))}
                    </div>
                    <div className="flex items-center justify-between pt-1 text-[11px] text-zinc-300">
                      <label className="flex cursor-pointer items-center gap-1.5">
                        <input
                          type="checkbox"
                          checked={Boolean(layer.video_reversed)}
                          onChange={(e) => patchNode(layer.id, { video_reversed: e.target.checked })}
                          className="accent-indigo-500"
                        />
                        Reverse
                      </label>
                      <label className="flex cursor-pointer items-center gap-1.5">
                        <input
                          type="checkbox"
                          checked={Boolean(layer.video_loop)}
                          onChange={(e) => patchNode(layer.id, { video_loop: e.target.checked })}
                          className="accent-indigo-500"
                        />
                        Loop
                      </label>
                    </div>
                  </div>
                )}

                {/* Timing (Reel only) */}
                {mode === "reel" && (
                  <div className="grid grid-cols-2 gap-2 border-t border-zinc-800 pt-2.5">
                    <label className="space-y-1">
                      <span className="text-[11px] text-zinc-400">Mulai (dtk)</span>
                      <Input
                        type="number"
                        step={0.1}
                        min={0}
                        className="mono h-7 text-xs"
                        value={Number((layer.start || 0).toFixed(2))}
                        onChange={(e) => onSetTiming(layer.id, Number(e.target.value), layer.duration ?? null)}
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-[11px] text-zinc-400">Durasi (dtk)</span>
                      <Input
                        type="number"
                        step={0.1}
                        min={0.1}
                        className="mono h-7 text-xs"
                        value={Number((layer.duration ?? state?.scene.duration ?? 6).toFixed(2))}
                        onChange={(e) => onSetTiming(layer.id, layer.start || 0, Number(e.target.value))}
                      />
                    </label>
                  </div>
                )}
              </div>
            )}

            {/* ==================== SESUAIKAN (APPEARANCE) ==================== */}
            {activeTab === "sesuaikan" && (
              <div className="space-y-3">
                <label className="block space-y-1">
                  <div className="flex justify-between text-[11px] text-zinc-400">
                    <span>Opasitas</span>
                    <span className="mono">{Math.round(layer.opacity * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.01}
                    value={layer.opacity}
                    onChange={(e) => patchNode(layer.id, { opacity: Number(e.target.value) })}
                    className="w-full cursor-pointer accent-indigo-500"
                  />
                </label>

                <label className="block space-y-1">
                  <span className="text-[11px] text-zinc-400">Blend Mode</span>
                  <select
                    value={layer.blend_mode ?? "normal"}
                    onChange={(e) => patchNode(layer.id, { blend_mode: e.target.value })}
                    className="h-7 w-full cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-2 text-xs text-zinc-100"
                  >
                    {BLEND_MODES.map((bm) => (
                      <option key={bm.value} value={bm.value} className="bg-zinc-900 text-zinc-100">
                        {bm.label}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="flex cursor-pointer items-center justify-between rounded-md border border-zinc-800 bg-zinc-900/50 px-2.5 py-1.5 text-[11px] text-zinc-300">
                  <span>Clip Content (Potong Anak)</span>
                  <input
                    type="checkbox"
                    checked={Boolean(layer.clip_content)}
                    onChange={(e) => patchNode(layer.id, { clip_content: e.target.checked })}
                    className="h-3.5 w-3.5 cursor-pointer accent-indigo-500"
                  />
                </label>

                {/* Fill */}
                {layer.fill_hex && (
                  <label className="flex items-center justify-between border-t border-zinc-800 pt-2.5">
                    <span className="text-[11px] text-zinc-400">Warna Isi (Fill)</span>
                    <div className="flex items-center gap-1.5">
                      <span className="mono text-[10px] text-zinc-400">
                        {layer.fill_hex.slice(0, 7).toUpperCase()}
                      </span>
                      <input
                        type="color"
                        value={layer.fill_hex.slice(0, 7)}
                        onChange={(e) => patchNode(layer.id, { fill_hex: e.target.value })}
                        className="h-6 w-9 cursor-pointer rounded border border-zinc-700 bg-zinc-900"
                      />
                    </div>
                  </label>
                )}

                {/* Stroke */}
                <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                  <div className="flex items-center justify-between">
                    <span className="text-[11px] font-medium text-zinc-200">Garis Tepi (Stroke)</span>
                    {(layer.stroke_width ?? 0) > 0 && (
                      <button
                        type="button"
                        onClick={() => patchNode(layer.id, { stroke_width: 0 })}
                        className="cursor-pointer text-[10px] text-zinc-400 hover:text-zinc-200"
                      >
                        Hapus
                      </button>
                    )}
                  </div>
                  <div className="grid grid-cols-2 items-end gap-2">
                    <label className="space-y-1">
                      <span className="text-[10px] text-zinc-400">Tebal (px)</span>
                      <Input
                        type="number"
                        min={0}
                        max={80}
                        step={1}
                        className="mono h-7 text-xs"
                        value={Math.round(layer.stroke_width ?? 0)}
                        onChange={(e) => patchNode(layer.id, { stroke_width: Number(e.target.value) })}
                      />
                    </label>
                    <label className="flex items-center justify-between pb-0.5">
                      <span className="text-[10px] text-zinc-400">Warna</span>
                      <input
                        type="color"
                        value={(layer.stroke_hex ?? "#ffffff").slice(0, 7)}
                        onChange={(e) => patchNode(layer.id, { stroke_hex: e.target.value })}
                        className="h-6 w-9 cursor-pointer rounded border border-zinc-700 bg-zinc-950"
                      />
                    </label>
                  </div>
                </div>

                {/* Drop Shadow */}
                <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                  <label className="flex cursor-pointer items-center justify-between text-[11px] font-medium text-zinc-200">
                    <span>Bayangan (Shadow)</span>
                    <input
                      type="checkbox"
                      checked={Boolean(layer.shadow_enabled)}
                      onChange={(e) => patchNode(layer.id, { shadow_enabled: e.target.checked })}
                      className="h-3.5 w-3.5 cursor-pointer accent-indigo-500"
                    />
                  </label>
                  {layer.shadow_enabled && (
                    <div className="space-y-2 pt-1">
                      <div className="flex items-center justify-between">
                        <span className="text-[10px] text-zinc-400">Warna Bayangan</span>
                        <input
                          type="color"
                          value={(layer.shadow_hex ?? "#000000").slice(0, 7)}
                          onChange={(e) => patchNode(layer.id, { shadow_hex: e.target.value })}
                          className="h-6 w-9 cursor-pointer rounded border border-zinc-700 bg-zinc-950"
                        />
                      </div>
                      <label className="block space-y-1">
                        <div className="flex justify-between text-[10px] text-zinc-400">
                          <span>Blur</span>
                          <span className="mono">{Math.round(layer.shadow_blur ?? 16)} px</span>
                        </div>
                        <input
                          type="range"
                          min={0}
                          max={80}
                          step={1}
                          value={layer.shadow_blur ?? 16}
                          onChange={(e) => patchNode(layer.id, { shadow_blur: Number(e.target.value) })}
                          className="w-full cursor-pointer accent-indigo-500"
                        />
                      </label>
                      <div className="grid grid-cols-2 gap-2">
                        <label className="space-y-1">
                          <span className="text-[10px] text-zinc-400">Offset X</span>
                          <Input
                            type="number"
                            className="mono h-7 text-xs"
                            value={Math.round(layer.shadow_offset_x ?? 0)}
                            onChange={(e) => patchNode(layer.id, { shadow_offset_x: Number(e.target.value) })}
                          />
                        </label>
                        <label className="space-y-1">
                          <span className="text-[10px] text-zinc-400">Offset Y</span>
                          <Input
                            type="number"
                            className="mono h-7 text-xs"
                            value={Math.round(layer.shadow_offset_y ?? 8)}
                            onChange={(e) => patchNode(layer.id, { shadow_offset_y: Number(e.target.value) })}
                          />
                        </label>
                      </div>
                    </div>
                  )}
                </div>
              </div>
            )}

            {/* ==================== MASK ==================== */}
            {activeTab === "mask" && (
              <div className="space-y-2.5 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-medium text-zinc-200">Mask &amp; Feather (GPU)</span>
                  {layer.mask?.mask_node_id && (
                    <button
                      type="button"
                      onClick={() => patchNode(layer.id, { mask: null })}
                      className="cursor-pointer text-[10px] text-zinc-400 hover:text-zinc-200"
                    >
                      Hapus Mask
                    </button>
                  )}
                </div>
                <label className="block space-y-1">
                  <span className="text-[10px] text-zinc-400">Mask Layer</span>
                  <select
                    value={layer.mask?.mask_node_id ?? ""}
                    onChange={(e) => {
                      const mid = e.target.value;
                      if (!mid) {
                        patchNode(layer.id, { mask: null });
                      } else {
                        patchNode(layer.id, {
                          mask: {
                            mask_node_id: mid,
                            kind: layer.mask?.kind ?? "alpha",
                            feather: layer.mask?.feather ?? 12,
                            keep_mask_visible: layer.mask?.keep_mask_visible ?? false,
                          },
                        });
                      }
                    }}
                    className="h-7 w-full cursor-pointer rounded border border-zinc-700 bg-zinc-950 px-2 text-xs text-zinc-100"
                  >
                    <option value="" className="bg-zinc-900 text-zinc-400">
                      Tanpa Mask
                    </option>
                    {(state?.layers ?? [])
                      .filter((cand) => cand.id !== layer.id && cand.kind !== "audio")
                      .map((cand) => (
                        <option key={cand.id} value={cand.id} className="bg-zinc-900 text-zinc-100">
                          {cand.name} ({cand.kind})
                        </option>
                      ))}
                  </select>
                </label>

                {layer.mask?.mask_node_id && (
                  <>
                    <label className="block space-y-1">
                      <span className="text-[10px] text-zinc-400">Mode Mask</span>
                      <select
                        value={layer.mask.kind}
                        onChange={(e) =>
                          patchNode(layer.id, {
                            mask: { ...layer.mask, kind: e.target.value },
                          })
                        }
                        className="h-7 w-full cursor-pointer rounded border border-zinc-700 bg-zinc-950 px-2 text-xs text-zinc-100"
                      >
                        <option value="alpha" className="bg-zinc-900 text-zinc-100">Alpha</option>
                        <option value="inverted_alpha" className="bg-zinc-900 text-zinc-100">Inverted Alpha</option>
                        <option value="luminance" className="bg-zinc-900 text-zinc-100">Luminance</option>
                        <option value="inverted_luminance" className="bg-zinc-900 text-zinc-100">Inverted Luminance</option>
                      </select>
                    </label>
                    <label className="block space-y-1">
                      <div className="flex justify-between text-[10px] text-zinc-400">
                        <span>Feather / Blur Mask</span>
                        <span className="mono">{(layer.mask.feather ?? 0).toFixed(0)} px</span>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={80}
                        step={1}
                        value={layer.mask.feather ?? 0}
                        onChange={(e) =>
                          patchNode(layer.id, {
                            mask: { ...layer.mask, feather: Number(e.target.value) },
                          })
                        }
                        className="w-full cursor-pointer accent-indigo-500"
                      />
                    </label>
                    <label className="flex cursor-pointer items-center justify-between text-[11px] text-zinc-300">
                      <span>Tampilkan Layer Mask</span>
                      <input
                        type="checkbox"
                        checked={Boolean(layer.mask.keep_mask_visible)}
                        onChange={(e) =>
                          patchNode(layer.id, {
                            mask: { ...layer.mask, keep_mask_visible: e.target.checked },
                          })
                        }
                        className="h-3.5 w-3.5 cursor-pointer accent-indigo-500"
                      />
                    </label>
                  </>
                )}
              </div>
            )}

            {/* ==================== EFEK ==================== */}
            {activeTab === "efek" && (
              <div className="space-y-3">
                {!effectDesc ? (
                  <div className="space-y-2.5">
                    <p className="text-[11px] leading-relaxed text-zinc-400">
                      Pilih layer Efek (`base:*`) untuk mengatur parameter shader, atau tambahkan adjustment layer efek baru di atas layer ini.
                    </p>
                    {onAddNode && (
                      <div className="grid grid-cols-1 gap-1.5">
                        {QUICK_EFFECTS.map((fx) => (
                          <button
                            key={fx.kind}
                            type="button"
                            onClick={() => onAddNode(fx.kind, fx.name)}
                            className="flex w-full cursor-pointer items-center gap-2 rounded-md border border-zinc-800 bg-zinc-900 px-2.5 py-1.5 text-left text-[11px] text-zinc-200 transition-colors hover:border-indigo-500 hover:bg-zinc-800"
                          >
                            <HugeiconsIcon icon={SparklesIcon} size={12} strokeWidth={1.8} className="text-indigo-400" />
                            <span>Tambah {fx.label}</span>
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                ) : (
                  <div className="space-y-3">
                    <div className="flex items-center gap-1.5 font-semibold text-zinc-100">
                      <HugeiconsIcon icon={SparklesIcon} size={13} strokeWidth={1.8} className="text-indigo-400" />
                      {effectDesc.label}
                    </div>
                    {(effectDesc.params ?? []).map((p) => {
                      const val = layer.effect_params?.[p.key] ?? p.default ?? 0;
                      const numVal =
                        typeof val === "number"
                          ? val
                          : typeof val === "object" && val && "Float" in val
                            ? Number((val as { Float: number }).Float)
                            : 0;
                      return (
                        <label key={p.key} className="block space-y-1">
                          <div className="flex justify-between text-[11px] text-zinc-400">
                            <span>{p.label}</span>
                            <span className="mono">{numVal.toFixed(2)}</span>
                          </div>
                          <input
                            type="range"
                            min={p.kind?.min ?? 0}
                            max={p.kind?.max ?? 1}
                            step={p.kind?.step ?? 0.01}
                            value={numVal}
                            onChange={(e) =>
                              patchNode(layer.id, {
                                effect_params: { [p.key]: Number(e.target.value) },
                              })
                            }
                            className="w-full cursor-pointer accent-indigo-500"
                          />
                        </label>
                      );
                    })}
                  </div>
                )}
              </div>
            )}

            {/* ==================== SUARA ==================== */}
            {activeTab === "suara" && (
              <div className="space-y-3">
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-1.5 text-[11px] font-semibold text-zinc-200">
                    <HugeiconsIcon
                      icon={layer.audio_muted ? VolumeMute02Icon : VolumeHighIcon}
                      size={13}
                      strokeWidth={1.8}
                      className={layer.audio_muted ? "text-rose-400" : "text-indigo-400"}
                    />
                    Kontrol Audio
                  </div>
                  <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-zinc-300">
                    <input
                      type="checkbox"
                      checked={Boolean(layer.audio_muted)}
                      onChange={(e) => patchNode(layer.id, { audio_muted: e.target.checked })}
                      className="accent-indigo-500"
                    />
                    Mute
                  </label>
                </div>

                <label className="block space-y-1">
                  <div className="flex justify-between text-[11px] text-zinc-400">
                    <span>Volume</span>
                    <span className="mono">{Math.round((layer.audio_volume ?? 1) * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={2}
                    step={0.05}
                    value={layer.audio_volume ?? 1}
                    onChange={(e) => patchNode(layer.id, { audio_volume: Number(e.target.value) })}
                    className="w-full cursor-pointer accent-indigo-500"
                  />
                </label>

                <label className="block space-y-1">
                  <div className="flex items-center justify-between text-[11px] text-zinc-400">
                    <span>Stereo Pan</span>
                    <div className="flex items-center gap-1.5">
                      <span className="mono">
                        {Math.abs(layer.audio_pan ?? 0) < 0.02
                          ? "Center"
                          : (layer.audio_pan ?? 0) < 0
                            ? `L ${Math.round(Math.abs(layer.audio_pan ?? 0) * 100)}%`
                            : `R ${Math.round((layer.audio_pan ?? 0) * 100)}%`}
                      </span>
                      {Math.abs(layer.audio_pan ?? 0) >= 0.02 && (
                        <button
                          type="button"
                          onClick={() => patchNode(layer.id, { audio_pan: 0 })}
                          className="cursor-pointer text-[10px] text-indigo-400 hover:text-indigo-300"
                        >
                          0
                        </button>
                      )}
                    </div>
                  </div>
                  <input
                    type="range"
                    min={-1}
                    max={1}
                    step={0.05}
                    value={layer.audio_pan ?? 0}
                    onChange={(e) => patchNode(layer.id, { audio_pan: Number(e.target.value) })}
                    className="w-full cursor-pointer accent-indigo-500"
                  />
                </label>

                <div className="grid grid-cols-2 gap-2 border-t border-zinc-800 pt-2.5">
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Fade In (dtk)</span>
                    <Input
                      type="number"
                      min={0}
                      max={30}
                      step={0.1}
                      className="mono h-7 text-xs"
                      value={Number((layer.audio_fade_in ?? 0).toFixed(2))}
                      onChange={(e) => patchNode(layer.id, { audio_fade_in: Number(e.target.value) })}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-[11px] text-zinc-400">Fade Out (dtk)</span>
                    <Input
                      type="number"
                      min={0}
                      max={30}
                      step={0.1}
                      className="mono h-7 text-xs"
                      value={Number((layer.audio_fade_out ?? 0).toFixed(2))}
                      onChange={(e) => patchNode(layer.id, { audio_fade_out: Number(e.target.value) })}
                    />
                  </label>
                </div>
              </div>
            )}

            {/* ==================== ANIMASI ==================== */}
            {activeTab === "animasi" && (
              <div className="space-y-3">
                {layer.kind !== "audio" && (
                  <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                    <div className="flex items-center justify-between">
                      <span className="flex items-center gap-1 text-[11px] font-medium text-zinc-200">
                        <HugeiconsIcon icon={EaseInOutIcon} size={12} strokeWidth={1.8} className="text-indigo-400" />
                        Keyframes ({kfs.length})
                      </span>
                      {onToggleKeyframe && (
                        <button
                          type="button"
                          onClick={() => onToggleKeyframe(layer.id)}
                          className={`flex cursor-pointer items-center gap-1 rounded border px-2 py-0.5 text-[10px] font-medium transition-colors ${
                            hasKfHere
                              ? "border-amber-400/70 bg-amber-500/20 text-amber-300"
                              : "border-zinc-700 bg-zinc-800 text-zinc-200 hover:border-zinc-500"
                          }`}
                        >
                          <HugeiconsIcon
                            icon={hasKfHere ? KeyframeRemoveIcon : KeyframeAddIcon}
                            size={12}
                            strokeWidth={1.8}
                          />
                          {hasKfHere ? "Hapus KF" : "Tambah KF"}
                        </button>
                      )}
                    </div>

                    {activeKf && onSetKeyframeEasing ? (
                      <div className="space-y-1.5 pt-1">
                        <div className="flex items-center justify-between text-[10px] text-zinc-400">
                          <span>Kurva Easing</span>
                          <span className="mono text-amber-300">@{activeKf.time.toFixed(2)}s</span>
                        </div>
                        <div className="grid grid-cols-3 gap-1">
                          {EASING_PRESETS.map((preset) => {
                            const isCur = activeKf.easing === preset.id;
                            return (
                              <button
                                key={preset.id}
                                type="button"
                                onClick={() => onSetKeyframeEasing(layer.id, activeKf.time, preset.id)}
                                className={`flex cursor-pointer flex-col items-center gap-0.5 rounded border p-1.5 text-[9px] transition-colors ${
                                  isCur
                                    ? "border-indigo-500 bg-indigo-500/20 text-indigo-100"
                                    : "border-zinc-800 bg-zinc-950/70 text-zinc-300 hover:border-zinc-600"
                                }`}
                              >
                                <svg width="16" height="16" viewBox="0 0 16 16">
                                  <path
                                    d={preset.path}
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth="1.6"
                                    strokeLinecap="round"
                                    strokeLinejoin="round"
                                  />
                                </svg>
                                <span className="truncate">{preset.label}</span>
                              </button>
                            );
                          })}
                        </div>
                        <CubicBezierEditor
                          points={activeKf.points ?? [0.42, 0, 0.58, 1]}
                          onCommit={([x1, y1, x2, y2]) =>
                            onSetKeyframeEasing(
                              layer.id,
                              activeKf.time,
                              `cubic_bezier(${x1},${y1},${x2},${y2})`
                            )
                          }
                        />
                      </div>
                    ) : (
                      <p className="text-[10px] text-zinc-500">
                        Tambah keyframe di playhead untuk mengatur animasi &amp; kurva easing.
                      </p>
                    )}
                  </div>
                )}

                <div className="space-y-1.5">
                  <div className="text-[11px] text-zinc-400">Preset Animasi (`rona-base`)</div>
                  <div className="grid grid-cols-2 gap-1.5">
                    {ANIM_PRESETS.map((p) => (
                      <button
                        key={p.id}
                        type="button"
                        onClick={() => patchNode(layer.id, { anim_preset: p.id })}
                        className="cursor-pointer rounded-md border border-zinc-800 bg-zinc-900 px-2 py-1.5 text-[11px] text-zinc-200 transition-colors hover:border-indigo-500 hover:bg-zinc-800"
                      >
                        {p.label}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
            )}

            {/* ==================== PROPERTI ==================== */}
            {activeTab === "properti" && (
              <div className="space-y-3">
                <div className="space-y-1.5 rounded-lg border border-zinc-800 bg-zinc-900/50 p-2.5 text-[11px]">
                  <div className="flex items-center gap-1.5 font-semibold text-zinc-200">
                    <HugeiconsIcon icon={Layers01Icon} size={12} strokeWidth={1.8} className="text-zinc-400" />
                    Metadata Node
                  </div>
                  <div className="flex justify-between text-zinc-400">
                    <span>ID</span>
                    <span className="mono text-zinc-200">{layer.id}</span>
                  </div>
                  <div className="flex justify-between text-zinc-400">
                    <span>Tipe</span>
                    <span className="mono text-zinc-200">{layer.kind}</span>
                  </div>
                  <div className="flex justify-between text-zinc-400">
                    <span>Status</span>
                    <span className="text-zinc-200">
                      {layer.visible ? "Terlihat" : "Tersembunyi"} · {layer.locked ? "Terkunci" : "Bebas"}
                    </span>
                  </div>
                </div>

                <div className="space-y-1.5">
                  <div className="flex items-center gap-1.5 text-[11px] font-semibold text-zinc-200">
                    <HugeiconsIcon icon={CodeIcon} size={13} strokeWidth={1.8} className="text-indigo-400" />
                    Node Script (Boa JS)
                  </div>
                  <textarea
                    rows={8}
                    className="mono w-full rounded-md border border-zinc-800 bg-zinc-900 p-2 text-[11px] text-zinc-100 focus:border-indigo-500 focus:outline-none"
                    placeholder="// Contoh:&#10;// node.transform.rotation = t * 45;"
                    defaultValue={layer.script ?? ""}
                    key={`script-${layer.id}`}
                    onBlur={(e) => patchNode(layer.id, { script: e.target.value })}
                  />
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </aside>
  );
}
