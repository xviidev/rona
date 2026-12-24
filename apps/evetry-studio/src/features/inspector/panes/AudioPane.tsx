import { useMemo, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  ArrowRight01Icon,
  Delete02Icon,
  UndoIcon,
  ViewIcon,
  ViewOffIcon,
  VolumeHighIcon,
  VolumeMute02Icon,
} from "@hugeicons/core-free-icons";
import {
  CompactNumberRow,
  IconButton,
  PanelEmptyState,
  PanelSearchInput,
  PanelSection,
  PillToggle,
  RonaSlider,
  SliderWithBadge,
  SwitchRow,
  Tooltip,
} from "@/components/ui";
import { Button as AriaButton } from "react-aria-components";
import { PreviewGridCard } from "@/components/ui/preview-card";
import {
  buildEffectDefaultParams,
  EffectParamsEditor,
} from "@/features/inspector/EffectParamsEditor";
import type {
  AttachedEffectSummary,
  EffectDescriptor,
  LayerSummary,
  StudioState,
} from "@/lib/rona-types";

export interface AudioPaneProps {
  activeTab: string;
  layer: LayerSummary;
  state: StudioState | null;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onAttachLayerEffect?: (
    parentId: string,
    effectId: string,
    name?: string | null,
  ) => void;
  onRemoveNodeById?: (nodeId: string) => void;
}

const VOLUME_PRESETS = [
  { label: "0%", value: 0 },
  { label: "50%", value: 0.5 },
  { label: "100%", value: 1 },
  { label: "150%", value: 1.5 },
  { label: "200%", value: 2 },
] as const;

const PAN_PRESETS = [
  { label: "L 100%", value: -1 },
  { label: "L 50%", value: -0.5 },
  { label: "Center", value: 0 },
  { label: "R 50%", value: 0.5 },
  { label: "R 100%", value: 1 },
] as const;

const FADE_PRESETS = [
  { label: "None", sec: 0 },
  { label: "0.25s", sec: 0.25 },
  { label: "0.5s", sec: 0.5 },
  { label: "1.0s", sec: 1.0 },
  { label: "2.0s", sec: 2.0 },
] as const;

function formatDecibels(linearGain: number, muted: boolean): string {
  if (muted || linearGain <= 0.0001) return "-∞ dB";
  const db = 20 * Math.log10(linearGain);
  if (Math.abs(db) < 0.05) return "0.0 dB";
  return `${db > 0 ? "+" : ""}${db.toFixed(1)} dB`;
}

function formatPanLabel(pan: number): string {
  if (Math.abs(pan) < 0.02) return "Center";
  const pct = Math.round(Math.abs(pan) * 100);
  return pan < 0 ? `L ${pct}%` : `R ${pct}%`;
}

type AudioFxKind =
  | "eq"
  | "lowpass"
  | "highpass"
  | "compressor"
  | "reverb"
  | "delay"
  | "generic";

function classifyAudioFx(
  effectId: string,
  label?: string,
): { kind: AudioFxKind; badge: string } {
  const key = `${effectId} ${label ?? ""}`.toLowerCase();
  if (
    key.includes("lowpass") ||
    key.includes("low-pass") ||
    key.includes("low pass") ||
    key.includes("lpf")
  ) {
    return { kind: "lowpass", badge: "LPF" };
  }
  if (
    key.includes("highpass") ||
    key.includes("high-pass") ||
    key.includes("high pass") ||
    key.includes("hpf")
  ) {
    return { kind: "highpass", badge: "HPF" };
  }
  if (
    key.includes("compressor") ||
    key.includes("limiter") ||
    key.includes("dynamics")
  ) {
    return { kind: "compressor", badge: "CMP" };
  }
  if (key.includes("eq") || key.includes("equalizer") || key.includes("band")) {
    return { kind: "eq", badge: "EQ" };
  }
  if (key.includes("reverb") || key.includes("room") || key.includes("hall")) {
    return { kind: "reverb", badge: "REV" };
  }
  if (key.includes("delay") || key.includes("echo")) {
    return { kind: "delay", badge: "DLY" };
  }
  return { kind: "generic", badge: "FX" };
}

function AudioFxCurveGlyph({
  kind,
  compact = false,
}: {
  kind: AudioFxKind;
  compact?: boolean;
}) {
  const stroke = compact ? 1.6 : 1.5;
  const vb = compact ? "0 0 24 24" : "0 0 120 54";

  if (compact) {
    switch (kind) {
      case "eq":
        return (
          <svg
            viewBox={vb}
            className="h-3.5 w-3.5"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M3 16c3 0 3.5-8 6-8s3 10 6 10 3-6 6-6"
              stroke="currentColor"
              strokeWidth={stroke}
              strokeLinecap="round"
            />
            <circle cx="9" cy="8" r="1.4" fill="currentColor" />
            <circle cx="15" cy="18" r="1.4" fill="currentColor" />
          </svg>
        );
      case "lowpass":
        return (
          <svg
            viewBox={vb}
            className="h-3.5 w-3.5"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M3 8h7c3 0 5 1 6.5 4.5L21 19"
              stroke="currentColor"
              strokeWidth={stroke}
              strokeLinecap="round"
            />
          </svg>
        );
      case "highpass":
        return (
          <svg
            viewBox={vb}
            className="h-3.5 w-3.5"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M3 19l4.5-6.5C9 9 11 8 14 8h7"
              stroke="currentColor"
              strokeWidth={stroke}
              strokeLinecap="round"
            />
          </svg>
        );
      case "compressor":
        return (
          <svg
            viewBox={vb}
            className="h-3.5 w-3.5"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M4 19l8-8 8-3"
              stroke="currentColor"
              strokeWidth={stroke}
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <circle cx="12" cy="11" r="1.5" fill="currentColor" />
          </svg>
        );
      case "reverb":
      case "delay":
        return (
          <svg
            viewBox={vb}
            className="h-3.5 w-3.5"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M5 6v12M9.5 9v6M14 11v2M18.5 11.5v1"
              stroke="currentColor"
              strokeWidth={stroke}
              strokeLinecap="round"
            />
          </svg>
        );
      default:
        return (
          <svg
            viewBox={vb}
            className="h-3.5 w-3.5"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M4 12h2l2-5 3 10 2.5-7 2 3.5H20"
              stroke="currentColor"
              strokeWidth={stroke}
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        );
    }
  }

  return (
    <div className="pointer-events-none relative flex h-full w-full items-center justify-center bg-[#0c0c10]">
      <svg
        viewBox={vb}
        className="pointer-events-none h-full w-full"
        fill="none"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        {/* Subtle studio analyzer grid */}
        <path
          d="M0 18H120M0 36H120M30 0V54M60 0V54M90 0V54"
          stroke="#18181f"
          strokeWidth="1"
        />
        {kind === "eq" && (
          <>
            <path
              d="M0 34 C14 34, 18 17, 30 17 C42 17, 46 37, 60 37 C74 37, 78 21, 90 21 C102 21, 108 32, 120 32 L120 54 L0 54 Z"
              fill="#fafafa"
              fillOpacity="0.08"
            />
            <path
              d="M0 34 C14 34, 18 17, 30 17 C42 17, 46 37, 60 37 C74 37, 78 21, 90 21 C102 21, 108 32, 120 32"
              stroke="#e4e4e7"
              strokeWidth={stroke}
              strokeLinecap="round"
            />
            <circle
              cx="30"
              cy="17"
              r="2.6"
              fill="#0c0c10"
              stroke="#fafafa"
              strokeWidth="1.4"
            />
            <circle
              cx="60"
              cy="37"
              r="2.6"
              fill="#0c0c10"
              stroke="#fafafa"
              strokeWidth="1.4"
            />
            <circle
              cx="90"
              cy="21"
              r="2.6"
              fill="#0c0c10"
              stroke="#fafafa"
              strokeWidth="1.4"
            />
          </>
        )}
        {kind === "lowpass" && (
          <>
            <path
              d="M0 18 L54 18 C68 18, 76 23, 84 36 L98 54 L0 54 Z"
              fill="#fafafa"
              fillOpacity="0.08"
            />
            <line
              x1="68"
              y1="8"
              x2="68"
              y2="54"
              stroke="#3f3f46"
              strokeDasharray="2 2"
              strokeWidth="1"
            />
            <path
              d="M0 18 L54 18 C68 18, 76 23, 84 36 L98 54"
              stroke="#e4e4e7"
              strokeWidth={stroke}
              strokeLinecap="round"
            />
            <circle
              cx="68"
              cy="20.5"
              r="2.6"
              fill="#0c0c10"
              stroke="#fafafa"
              strokeWidth="1.4"
            />
          </>
        )}
        {kind === "highpass" && (
          <>
            <path
              d="M22 54 L36 36 C44 23, 52 18, 66 18 L120 18 L120 54 Z"
              fill="#fafafa"
              fillOpacity="0.08"
            />
            <line
              x1="52"
              y1="8"
              x2="52"
              y2="54"
              stroke="#3f3f46"
              strokeDasharray="2 2"
              strokeWidth="1"
            />
            <path
              d="M22 54 L36 36 C44 23, 52 18, 66 18 L120 18"
              stroke="#e4e4e7"
              strokeWidth={stroke}
              strokeLinecap="round"
            />
            <circle
              cx="52"
              cy="20.5"
              r="2.6"
              fill="#0c0c10"
              stroke="#fafafa"
              strokeWidth="1.4"
            />
          </>
        )}
        {kind === "compressor" && (
          <>
            <line
              x1="18"
              y1="48"
              x2="102"
              y2="8"
              stroke="#2f2f38"
              strokeDasharray="3 3"
              strokeWidth="1"
            />
            <path
              d="M18 48 L58 29 L102 18 L102 48 Z"
              fill="#fafafa"
              fillOpacity="0.07"
            />
            <path
              d="M18 48 L58 29 L102 18"
              stroke="#e4e4e7"
              strokeWidth={stroke}
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <circle
              cx="58"
              cy="29"
              r="2.6"
              fill="#0c0c10"
              stroke="#fafafa"
              strokeWidth="1.4"
            />
          </>
        )}
        {(kind === "reverb" || kind === "delay") && (
          <>
            {[16, 26, 36, 46, 56, 66, 76, 86, 96, 106].map((x, i) => {
              const h = Math.max(3, Math.round(34 * Math.pow(0.76, i)));
              const y = Math.round(27 - h / 2);
              return (
                <rect
                  key={x}
                  x={x - 1.6}
                  y={y}
                  width="3.2"
                  height={h}
                  rx="1.6"
                  fill="#e4e4e7"
                  fillOpacity={Math.max(0.18, 0.95 - i * 0.08)}
                />
              );
            })}
          </>
        )}
        {kind === "generic" && (
          <path
            d="M0 27 H20 L28 16 L36 38 L44 12 L52 42 L60 19 L68 35 L76 22 L84 31 L92 25 L100 27 H120"
            stroke="#e4e4e7"
            strokeWidth={stroke}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        )}
      </svg>
    </div>
  );
}

export function AudioPane({
  activeTab,
  layer,
  state,
  onPatchNode,
  onAttachLayerEffect,
  onRemoveNodeById,
}: AudioPaneProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [collapsedIds, setCollapsedIds] = useState<Record<string, boolean>>({});

  const muted = Boolean(layer.audio_muted);
  const volume = layer.audio_volume ?? 1;
  const volumePct = Math.round(volume * 100);
  const pan = layer.audio_pan ?? 0;
  const fadeIn = layer.audio_fade_in ?? 0;
  const fadeOut = layer.audio_fade_out ?? 0;
  const clipDuration = Math.max(0.5, layer.duration ?? 10);

  const audioCatalog = useMemo<EffectDescriptor[]>(
    () => state?.audio_effects ?? [],
    [state?.audio_effects],
  );

  const audioIds = useMemo(
    () => new Set(audioCatalog.map((d) => d.id)),
    [audioCatalog],
  );

  const attachedAudioEffects = useMemo<AttachedEffectSummary[]>(
    () =>
      (layer.attached_effects ?? []).filter(
        (fx) => audioIds.has(fx.effect_id) || fx.effect_id.includes("audio/"),
      ),
    [layer.attached_effects, audioIds],
  );

  const filteredCatalog = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return audioCatalog;
    return audioCatalog.filter(
      (fx) =>
        fx.label.toLowerCase().includes(q) || fx.id.toLowerCase().includes(q),
    );
  }, [audioCatalog, searchQuery]);

  const toggleCollapsed = (id: string) => {
    setCollapsedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  const resetEffectParams = (nodeId: string, desc?: EffectDescriptor) => {
    const defaults = buildEffectDefaultParams(desc);
    if (Object.keys(defaults).length > 0) {
      onPatchNode(nodeId, { effect_params: defaults });
    }
  };

  // ==================== TAB: ENVELOPE (FADE) ====================
  if (activeTab === "fade") {
    const isFadeDefault = fadeIn < 0.005 && fadeOut < 0.005;
    const maxFade = Number(Math.min(30, clipDuration).toFixed(2));
    const inRatio = Math.min(0.48, fadeIn / clipDuration);
    const outRatio = Math.min(0.48, fadeOut / clipDuration);
    const xIn = Number((inRatio * 100).toFixed(2));
    const xOut = Number(((1 - outRatio) * 100).toFixed(2));

    return (
      <div className="space-y-1">
        <PanelSection
          title="Fade Envelope"
          defaultOpen
          headerRight={
            <Tooltip label="Reset fade envelope">
              <IconButton
                size="sm"
                className="h-5 w-5"
                aria-label="Reset fade envelope"
                isDisabled={isFadeDefault}
                onPress={() =>
                  onPatchNode(layer.id, { audio_fade_in: 0, audio_fade_out: 0 })
                }
              >
                <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          }
        >
          {/* Monochrome visual envelope preview */}
          <div className="rounded-[6px] border border-[#202026] bg-[#101014] px-2 py-1.5">
            <svg
              viewBox="0 0 100 28"
              preserveAspectRatio="none"
              className="h-7 w-full overflow-visible"
              aria-hidden="true"
            >
              <polygon
                points={`0,26 ${xIn},4 ${xOut},4 100,26`}
                fill="rgba(255,255,255,0.08)"
              />
              <polyline
                points={`0,26 ${xIn},4 ${xOut},4 100,26`}
                fill="none"
                stroke="#e4e4e7"
                strokeWidth="1.25"
                vectorEffect="non-scaling-stroke"
              />
              <circle cx={xIn} cy="4" r="1.6" fill="#ffffff" />
              <circle cx={xOut} cy="4" r="1.6" fill="#ffffff" />
            </svg>
            <div className="mt-1 flex items-center justify-between text-[10px] text-[#71717a]">
              <span className="mono">In {fadeIn.toFixed(2)}s</span>
              <span className="mono">Clip {clipDuration.toFixed(1)}s</span>
              <span className="mono">Out {fadeOut.toFixed(2)}s</span>
            </div>
          </div>

          <div className="grid grid-cols-5 gap-1 pt-0.5">
            {FADE_PRESETS.map((preset) => {
              const active =
                Math.abs(fadeIn - preset.sec) < 0.02 &&
                Math.abs(fadeOut - preset.sec) < 0.02;
              return (
                <PillToggle
                  key={preset.label}
                  active={active}
                  onClick={() => {
                    const clamped = Math.min(preset.sec, clipDuration * 0.45);
                    onPatchNode(layer.id, {
                      audio_fade_in: Number(clamped.toFixed(2)),
                      audio_fade_out: Number(clamped.toFixed(2)),
                    });
                  }}
                  className="h-6 justify-center px-1 text-[10px]"
                >
                  {preset.label}
                </PillToggle>
              );
            })}
          </div>

          <div className="space-y-2 pt-1">
            <CompactNumberRow
              label="Fade In"
              value={Number(fadeIn.toFixed(2))}
              min={0}
              max={maxFade}
              step={0.1}
              speed={0.1}
              decimals={2}
              unit="s"
              onChange={(v) =>
                onPatchNode(layer.id, { audio_fade_in: Math.max(0, v) })
              }
            />
            <CompactNumberRow
              label="Fade Out"
              value={Number(fadeOut.toFixed(2))}
              min={0}
              max={maxFade}
              step={0.1}
              speed={0.1}
              decimals={2}
              unit="s"
              onChange={(v) =>
                onPatchNode(layer.id, { audio_fade_out: Math.max(0, v) })
              }
            />
          </div>
        </PanelSection>
      </div>
    );
  }

  // ==================== TAB: AUDIO FX ====================
  if (activeTab === "fx") {
    return (
      <div>
        <PanelSection
          title={`Audio Effects (${attachedAudioEffects.length})`}
          defaultOpen
        >
          <div className="space-y-2.5">
            {attachedAudioEffects.length === 0 ? (
              <PanelEmptyState
                title="No audio effects"
                subtitle={`Add an audio effect below to process ${layer.name}.`}
              />
            ) : (
              <div className="space-y-2">
                {attachedAudioEffects.map((fx) => {
                  const desc = audioCatalog.find((d) => d.id === fx.effect_id);
                  const isCollapsed = Boolean(collapsedIds[fx.id]);
                  const hasParams = (desc?.params?.length ?? 0) > 0;
                  const fxMeta = classifyAudioFx(
                    fx.effect_id,
                    desc?.label ?? fx.name,
                  );
                  return (
                    <div
                      key={fx.id}
                      className={`space-y-2 rounded-[8px] border bg-[#121216] p-2.5 transition-colors ${
                        fx.visible
                          ? "border-[#26262e] hover:border-[#363642]"
                          : "border-[#1d1d24] opacity-70"
                      }`}
                    >
                      <div
                        className={`flex items-center justify-between gap-1.5 ${
                          !isCollapsed ? "border-b border-[#1e1e25] pb-2" : ""
                        }`}
                      >
                        <AriaButton
                          onPress={() => toggleCollapsed(fx.id)}
                          aria-label={
                            isCollapsed
                              ? "Expand parameters"
                              : "Collapse parameters"
                          }
                          className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 rounded-[4px] py-0.5 text-left outline-none focus-visible:ring-1 focus-visible:ring-[#fafafa]/40"
                        >
                          <span className="flex h-5 w-4 shrink-0 items-center justify-center text-[#8a8a93]">
                            <HugeiconsIcon
                              icon={
                                isCollapsed ? ArrowRight01Icon : ArrowDown01Icon
                              }
                              size={11}
                              strokeWidth={2}
                            />
                          </span>
                          <div
                            className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-[5px] border ${
                              fx.visible
                                ? "border-[#2e2e38] bg-[#1a1a21] text-[#fafafa]"
                                : "border-[#22222a] bg-[#141418] text-[#52525b]"
                            }`}
                          >
                            <AudioFxCurveGlyph kind={fxMeta.kind} compact />
                          </div>
                          <div className="flex min-w-0 flex-col">
                            <span
                              className={`truncate text-[11.5px] font-medium leading-tight ${
                                fx.visible
                                  ? "text-[#fafafa]"
                                  : "text-[#71717a] line-through"
                              }`}
                            >
                              {desc?.label ?? fx.name}
                            </span>
                            <div className="flex items-center gap-1.5">
                              <span
                                className={`h-1.5 w-1.5 rounded-full ${
                                  fx.visible ? "bg-[#fafafa]" : "bg-[#3f3f46]"
                                }`}
                              />
                              <span className="mono text-[9px] tracking-wider text-[#71717a]">
                                {fx.visible ? fxMeta.badge : "BYPASS"}
                              </span>
                            </div>
                          </div>
                        </AriaButton>

                        <div className="flex shrink-0 items-center gap-0.5">
                          {hasParams && (
                            <Tooltip label="Reset audio effect parameters">
                              <IconButton
                                size="sm"
                                className="h-5 w-5"
                                aria-label="Reset audio effect parameters"
                                onPress={() => resetEffectParams(fx.id, desc)}
                              >
                                <HugeiconsIcon
                                  icon={UndoIcon}
                                  size={12}
                                  strokeWidth={1.8}
                                />
                              </IconButton>
                            </Tooltip>
                          )}
                          <Tooltip
                            label={
                              fx.visible ? "Bypass effect" : "Enable effect"
                            }
                          >
                            <IconButton
                              size="sm"
                              className="h-5 w-5"
                              aria-label={
                                fx.visible ? "Bypass effect" : "Enable effect"
                              }
                              onPress={() =>
                                onPatchNode(fx.id, { visible: !fx.visible })
                              }
                            >
                              <HugeiconsIcon
                                icon={fx.visible ? ViewIcon : ViewOffIcon}
                                size={12}
                                strokeWidth={1.8}
                              />
                            </IconButton>
                          </Tooltip>
                          {onRemoveNodeById && (
                            <Tooltip label="Remove effect">
                              <IconButton
                                size="sm"
                                aria-label="Remove effect"
                                className="h-5 w-5 hover:bg-rose-500/15 hover:text-rose-400"
                                onPress={() => onRemoveNodeById(fx.id)}
                              >
                                <HugeiconsIcon
                                  icon={Delete02Icon}
                                  size={12}
                                  strokeWidth={1.8}
                                />
                              </IconButton>
                            </Tooltip>
                          )}
                        </div>
                      </div>

                      {!isCollapsed && (
                        <EffectParamsEditor
                          effectId={fx.effect_id}
                          descriptor={desc}
                          params={
                            (fx.effect_params ?? {}) as Record<string, unknown>
                          }
                          onChangeParam={(key, val) =>
                            onPatchNode(fx.id, {
                              effect_params: { [key]: val },
                            })
                          }
                        />
                      )}
                    </div>
                  );
                })}
              </div>
            )}

            {onAttachLayerEffect && audioCatalog.length > 0 && (
              <div className="space-y-2 pt-1">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[10.5px] font-medium text-[#71717a]">
                    Add Audio Effect
                  </span>
                  <span className="mono text-[10px] text-[#52525b]">
                    {filteredCatalog.length} / {audioCatalog.length}
                  </span>
                </div>
                {audioCatalog.length > 4 && (
                  <PanelSearchInput
                    value={searchQuery}
                    onChange={setSearchQuery}
                    placeholder="Search audio effects..."
                  />
                )}
                {filteredCatalog.length === 0 ? (
                  <p className="py-2 text-center text-[11px] text-[#71717a]">
                    No audio effects match "{searchQuery}".
                  </p>
                ) : (
                  <div className="grid grid-cols-2 gap-2">
                    {filteredCatalog.map((fx) => {
                      const meta = classifyAudioFx(fx.id, fx.label);
                      const isActive = attachedAudioEffects.some(
                        (a) => a.effect_id === fx.id,
                      );
                      return (
                        <PreviewGridCard
                          key={fx.id}
                          label={fx.label}
                          badge={meta.badge}
                          selected={isActive}
                          onPress={() =>
                            onAttachLayerEffect(layer.id, fx.id, fx.label)
                          }
                          preview={<AudioFxCurveGlyph kind={meta.kind} />}
                        />
                      );
                    })}
                  </div>
                )}
              </div>
            )}
          </div>
        </PanelSection>
      </div>
    );
  }

  // ==================== TAB: MIXER (DEFAULT) ====================
  const isMixerDefault =
    !muted && Math.abs(volume - 1) < 0.005 && Math.abs(pan) < 0.02;
  const isAudioOnly = layer.kind.toLowerCase() === "audio";
  const speed = layer.media_speed ?? 1;
  const loopMedia = Boolean(layer.media_loop);

  return (
    <div className="space-y-1">
      <PanelSection
        title="Audio Mixer"
        defaultOpen
        headerRight={
          <div className="flex items-center gap-1">
            <HugeiconsIcon
              icon={muted ? VolumeMute02Icon : VolumeHighIcon}
              size={13}
              strokeWidth={1.8}
              className={muted ? "text-rose-400" : "text-[#d4d4d8]"}
            />
            <Tooltip label="Reset audio mixer">
              <IconButton
                size="sm"
                className="h-5 w-5"
                aria-label="Reset audio mixer"
                isDisabled={isMixerDefault}
                onPress={() =>
                  onPatchNode(layer.id, {
                    audio_muted: false,
                    audio_volume: 1,
                    audio_pan: 0,
                  })
                }
              >
                <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          </div>
        }
      >
        <SwitchRow
          label="Mute"
          checked={muted}
          onCheckedChange={(v) => onPatchNode(layer.id, { audio_muted: v })}
        />

        <div className="space-y-1.5">
          <SliderWithBadge
            label="Volume"
            value={volumePct}
            min={0}
            max={200}
            step={1}
            unit="%"
            onChange={(pct) =>
              onPatchNode(layer.id, { audio_volume: pct / 100 })
            }
          />
          <div className="flex items-center justify-between text-[10px] text-[#71717a]">
            <span>Gain</span>
            <span
              className={`mono ${muted ? "text-rose-400" : "text-[#d4d4d8]"}`}
            >
              {formatDecibels(volume, muted)}
            </span>
          </div>
          <div className="grid grid-cols-5 gap-1">
            {VOLUME_PRESETS.map((preset) => (
              <PillToggle
                key={preset.label}
                active={!muted && Math.abs(volume - preset.value) < 0.02}
                onClick={() =>
                  onPatchNode(layer.id, {
                    audio_volume: preset.value,
                    ...(preset.value > 0 && muted
                      ? { audio_muted: false }
                      : {}),
                  })
                }
                className="h-6 justify-center px-1 text-[10px]"
              >
                {preset.label}
              </PillToggle>
            ))}
          </div>
        </div>

        <div className="space-y-1.5 pt-1">
          <div className="flex items-center justify-between text-[11px] text-[#8a8a93]">
            <span>Stereo Pan</span>
            <div className="flex items-center gap-1">
              <span className="mono text-[#fafafa]">{formatPanLabel(pan)}</span>
              {Math.abs(pan) >= 0.02 && (
                <Tooltip label="Center stereo pan">
                  <IconButton
                    size="sm"
                    className="h-5 w-5"
                    aria-label="Center stereo pan"
                    onPress={() => onPatchNode(layer.id, { audio_pan: 0 })}
                  >
                    <HugeiconsIcon
                      icon={UndoIcon}
                      size={12}
                      strokeWidth={1.8}
                    />
                  </IconButton>
                </Tooltip>
              )}
            </div>
          </div>
          <RonaSlider
            value={pan}
            min={-1}
            max={1}
            step={0.05}
            onChange={(v) => onPatchNode(layer.id, { audio_pan: v })}
          />
          <div className="grid grid-cols-5 gap-1">
            {PAN_PRESETS.map((preset) => (
              <PillToggle
                key={preset.label}
                active={Math.abs(pan - preset.value) < 0.03}
                onClick={() =>
                  onPatchNode(layer.id, { audio_pan: preset.value })
                }
                className="h-6 justify-center px-1 text-[10px]"
              >
                {preset.label}
              </PillToggle>
            ))}
          </div>
        </div>
      </PanelSection>

      {isAudioOnly && (
        <PanelSection
          title="Playback"
          defaultOpen
          headerRight={
            <Tooltip label="Reset audio playback">
              <IconButton
                size="sm"
                className="h-5 w-5"
                aria-label="Reset audio playback"
                isDisabled={Math.abs(speed - 1) < 0.005 && !loopMedia}
                onPress={() =>
                  onPatchNode(layer.id, { audio_speed: 1, audio_loop: false })
                }
              >
                <HugeiconsIcon icon={UndoIcon} size={12} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          }
        >
          <CompactNumberRow
            label="Speed"
            value={Number(speed.toFixed(2))}
            min={0.1}
            max={8}
            step={0.05}
            speed={0.05}
            decimals={2}
            unit="×"
            onChange={(v) =>
              onPatchNode(layer.id, { audio_speed: Math.max(0.1, v) })
            }
          />
          <SwitchRow
            label="Loop Audio"
            checked={loopMedia}
            onCheckedChange={(v) => onPatchNode(layer.id, { audio_loop: v })}
          />
        </PanelSection>
      )}
    </div>
  );
}
