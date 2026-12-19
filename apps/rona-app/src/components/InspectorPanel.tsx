import { useEffect, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  EaseInOutIcon,
  CodeIcon,
  KeyframeAddIcon,
  KeyframeRemoveIcon,
  Layers01Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
  VolumeHighIcon,
  VolumeMute02Icon,
} from "@hugeicons/core-free-icons";
import { EASING_PRESETS } from "@/components/TimelineDock";
import { Input } from "@/components/ui/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { findLayerWithAbsStart, type LayerSummary, type StudioState } from "@/lib/rona-types";

interface InspectorPanelProps {
  state: StudioState | null;
  curveMode?: boolean;
  onUpdateNode: (nodeId: string, patch: Record<string, unknown>) => void | Promise<void>;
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
  { id: "slide_left", label: "Slide Left" },
];

export function InspectorPanel({
  state,
  curveMode = false,
  onUpdateNode,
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

  useEffect(() => {
    setDraft({});
  }, [rawLayer?.id]);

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

  return (
    <aside className="flex h-full w-72 shrink-0 flex-col border-l border-zinc-800 bg-zinc-950/95">
      <div className="flex h-9 shrink-0 items-center justify-between border-b border-zinc-800 px-3 text-xs font-semibold">
        <span className="flex items-center gap-1.5 text-zinc-100">
          <HugeiconsIcon icon={SlidersHorizontalIcon} size={13} strokeWidth={1.8} className="text-zinc-400" />
          Inspector
        </span>
        <span className="truncate pl-2 text-[11px] font-normal text-zinc-500">
          {layer?.kind ?? (selectedIds.length > 1 ? `${selectedIds.length} selected` : "—")}
        </span>
      </div>

      {!layer ? (
        <div className="p-3.5 text-xs leading-relaxed text-zinc-500">
          {selectedIds.length > 1
            ? "Beberapa layer terpilih. Putar/geser bersama lewat gizmo atau klik Group (Ctrl+G)."
            : "Klik objek di kanvas, daftar layer, atau timeline untuk mengedit properti."}
        </div>
      ) : (
        <Tabs
          key={curveMode ? `${layer.id}-curve` : layer.id}
          defaultValue={curveMode ? "motion" : layer.effect_id ? "effects" : "basic"}
          className="flex min-h-0 flex-1 flex-col"
        >
          <TabsList className="grid grid-cols-4">
            <TabsTrigger value="basic" className="flex items-center justify-center gap-1 px-1 text-[10px]">
              <HugeiconsIcon icon={Layers01Icon} size={11} strokeWidth={1.8} />
              Basic
            </TabsTrigger>
            <TabsTrigger value="effects" className="flex items-center justify-center gap-1 px-1 text-[10px]">
              <HugeiconsIcon icon={SparklesIcon} size={11} strokeWidth={1.8} />
              FX
            </TabsTrigger>
            <TabsTrigger value="motion" className="flex items-center justify-center gap-1 px-1 text-[10px]">
              <HugeiconsIcon icon={EaseInOutIcon} size={11} strokeWidth={1.8} />
              Motion
            </TabsTrigger>
            <TabsTrigger value="code" className="flex items-center justify-center gap-1 px-1 text-[10px]">
              <HugeiconsIcon icon={CodeIcon} size={11} strokeWidth={1.8} />
              Audio
            </TabsTrigger>
          </TabsList>

          <TabsContent value="basic" className="space-y-3 text-xs">
            <label className="block space-y-1">
              <span className="text-[11px] text-zinc-400">Name</span>
              <Input value={layer.name} onChange={(e) => patchNode(layer.id, { name: e.target.value })} />
            </label>

            <div className="grid grid-cols-2 gap-2">
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">X</span>
                <Input type="number" className="mono" value={Math.round(layer.x)} onChange={(e) => patchNode(layer.id, { x: Number(e.target.value) })} />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">Y</span>
                <Input type="number" className="mono" value={Math.round(layer.y)} onChange={(e) => patchNode(layer.id, { y: Number(e.target.value) })} />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">W</span>
                <Input type="number" min={1} className="mono" value={Math.round(layer.w)} onChange={(e) => patchNode(layer.id, { w: Number(e.target.value) })} />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">H</span>
                <Input type="number" min={1} className="mono" value={Math.round(layer.h)} onChange={(e) => patchNode(layer.id, { h: Number(e.target.value) })} />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">Rotation (°)</span>
                <Input type="number" className="mono" value={Number(layer.rotation.toFixed(1))} onChange={(e) => patchNode(layer.id, { rotation: Number(e.target.value) })} />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">Radius</span>
                <Input type="number" min={0} className="mono" value={Math.round(layer.corner_radius)} onChange={(e) => patchNode(layer.id, { corner_radius: Number(e.target.value) })} />
              </label>
            </div>

            <div className="grid grid-cols-2 gap-2 border-t border-zinc-800 pt-2.5">
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">Start (s)</span>
                <Input type="number" step={0.1} min={0} className="mono" value={Number((layer.start || 0).toFixed(2))} onChange={(e) => onSetTiming(layer.id, Number(e.target.value), layer.duration ?? null)} />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-zinc-400">Duration (s)</span>
                <Input type="number" step={0.1} min={0.1} className="mono" value={Number((layer.duration ?? state?.scene.duration ?? 6).toFixed(2))} onChange={(e) => onSetTiming(layer.id, layer.start || 0, Number(e.target.value))} />
              </label>
            </div>

            <div className="space-y-1.5">
              <span className="text-[11px] text-zinc-400">
                Anchor ({layer.anchor_x.toFixed(2)}, {layer.anchor_y.toFixed(2)})
              </span>
              <div className="grid w-fit grid-cols-3 gap-1 rounded-md border border-zinc-800 bg-zinc-900 p-1">
                {ANCHOR_PRESETS.map(([ax, ay], i) => {
                  const active = Math.abs(layer.anchor_x - ax) < 0.05 && Math.abs(layer.anchor_y - ay) < 0.05;
                  return (
                    <button
                      key={i}
                      onClick={() => patchNode(layer.id, { anchor_x: ax, anchor_y: ay })}
                      className={`h-4 w-4 cursor-pointer rounded-sm transition-colors ${active ? "bg-blue-500" : "bg-zinc-700 hover:bg-zinc-500"}`}
                    />
                  );
                })}
              </div>
            </div>

            <label className="block space-y-1">
              <div className="flex justify-between text-[11px] text-zinc-400">
                <span>Opacity</span>
                <span className="mono">{Math.round(layer.opacity * 100)}%</span>
              </div>
              <input type="range" min={0} max={1} step={0.01} value={layer.opacity} onChange={(e) => patchNode(layer.id, { opacity: Number(e.target.value) })} className="w-full cursor-pointer accent-blue-500" />
            </label>

            {layer.fill_hex && (
              <label className="flex items-center justify-between">
                <span className="text-[11px] text-zinc-400">Fill</span>
                <div className="flex items-center gap-1.5">
                  <span className="mono text-[10px] text-zinc-400">{layer.fill_hex.slice(0, 7).toUpperCase()}</span>
                  <input type="color" value={layer.fill_hex.slice(0, 7)} onChange={(e) => patchNode(layer.id, { fill_hex: e.target.value })} className="h-6 w-9 cursor-pointer rounded border border-zinc-700 bg-zinc-900" />
                </div>
              </label>
            )}

            {layer.text != null && (
              <div className="space-y-2 border-t border-zinc-800 pt-2.5">
                <label className="block space-y-1">
                  <span className="text-[11px] text-zinc-400">Text</span>
                  <Input value={layer.text} onChange={(e) => patchNode(layer.id, { text: e.target.value })} />
                </label>
                <label className="block space-y-1">
                  <span className="text-[11px] text-zinc-400">Font Size</span>
                  <Input type="number" min={8} max={300} className="mono" value={Math.round(layer.font_size ?? 48)} onChange={(e) => patchNode(layer.id, { font_size: Number(e.target.value) })} />
                </label>
              </div>
            )}
          </TabsContent>

          <TabsContent value="effects" className="space-y-3 text-xs">
            {!effectDesc ? (
              <p className="text-zinc-500">Pilih layer Efek (`base:*`) untuk mengatur parameter shader/color secara dinamis.</p>
            ) : (
              <>
                <div className="font-semibold text-zinc-200">{effectDesc.label}</div>
                {(effectDesc.params ?? []).map((p) => {
                  const val = layer.effect_params?.[p.key] ?? p.default ?? 0;
                  const numVal = typeof val === "number" ? val : typeof val === "object" && val && "Float" in val ? Number((val as { Float: number }).Float) : 0;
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
                          patchNode(layer.id, { effect_params: { [p.key]: Number(e.target.value) } })
                        }
                        className="w-full cursor-pointer accent-blue-500"
                      />
                    </label>
                  );
                })}
              </>
            )}
          </TabsContent>

          <TabsContent value="motion" className="space-y-3 text-xs">
            {/* Keyframe & Easing Curve Section */}
            {layer.kind !== "audio" && (
              <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-medium text-zinc-200">Keyframes ({kfs.length})</span>
                  {onToggleKeyframe && (
                    <button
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
                            onClick={() => onSetKeyframeEasing(layer.id, activeKf.time, preset.id)}
                            className={`flex cursor-pointer flex-col items-center gap-0.5 rounded border p-1.5 text-[9px] transition-colors ${
                              isCur
                                ? "border-blue-500 bg-blue-600/25 text-blue-100"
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
                  </div>
                ) : (
                  <p className="text-[10px] text-zinc-500">
                    Tambah keyframe di playhead untuk mengatur animasi &amp; kurva easing.
                  </p>
                )}
              </div>
            )}

            <div className="space-y-1.5">
              <div className="text-[11px] text-zinc-400">Animation Preset (`rona-base::presets`)</div>
              <div className="grid grid-cols-2 gap-1.5">
                {ANIM_PRESETS.map((p) => (
                  <button
                    key={p.id}
                    onClick={() => patchNode(layer.id, { anim_preset: p.id })}
                    className="cursor-pointer rounded-md border border-zinc-700/80 bg-zinc-900 px-2 py-2 text-xs text-zinc-200 transition-colors hover:border-blue-500 hover:bg-zinc-800"
                  >
                    {p.label}
                  </button>
                ))}
              </div>
            </div>
          </TabsContent>

          <TabsContent value="code" className="space-y-3 text-xs">
            <div className="space-y-2 border-b border-zinc-800 pb-3">
              <div className="flex items-center gap-1.5 text-[11px] font-semibold text-zinc-300">
                <HugeiconsIcon
                  icon={layer.audio_muted ? VolumeMute02Icon : VolumeHighIcon}
                  size={13}
                  strokeWidth={1.8}
                  className={layer.audio_muted ? "text-rose-400" : "text-emerald-400"}
                />
                Audio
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
                  className="w-full cursor-pointer accent-emerald-500"
                />
              </label>
              <label className="flex cursor-pointer items-center gap-2 text-zinc-300">
                <input
                  type="checkbox"
                  checked={!!layer.audio_muted}
                  onChange={(e) => patchNode(layer.id, { audio_muted: e.target.checked })}
                  className="accent-emerald-500"
                />
                Mute Audio
              </label>
            </div>

            <div className="space-y-1.5">
              <div className="flex items-center gap-1.5 text-[11px] font-semibold text-zinc-300">
                <HugeiconsIcon icon={CodeIcon} size={13} strokeWidth={1.8} className="text-blue-400" />
                Node Script (Boa JS)
              </div>
              <textarea
                rows={7}
                className="mono w-full rounded-md border border-zinc-700 bg-zinc-900 p-2 text-[11px] text-zinc-100 focus:border-blue-500 focus:outline-none"
                placeholder="// Contoh:&#10;// node.transform.rotation = t * 45;"
                defaultValue={layer.script ?? ""}
                onBlur={(e) => patchNode(layer.id, { script: e.target.value })}
              />
            </div>
          </TabsContent>
        </Tabs>
      )}
    </aside>
  );
}
