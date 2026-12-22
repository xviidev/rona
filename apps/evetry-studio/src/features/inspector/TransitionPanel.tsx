import { useMemo, useState } from "react";
import type { EffectDescriptor, LayerSummary } from "../../lib/rona-types";
import {
  PanelContent,
  PanelFooter,
  StackedSliderRow,
  SubtleButton,
} from "../../components/ui";
import { GpuPackagePreview } from "../../components/ui/gpu-package-preview";
import { PreviewGridCard } from "../../components/ui/preview-card";

export interface TransitionPanelProps {
  layer: LayerSummary | null;
  transitions: EffectDescriptor[];
  onUpdate: (patch: Record<string, unknown>) => void;
  onApplyPreset?: (transitionId: string) => void;
  onRemove: () => void;
  onOpenCurve: () => void;
}

/**
 * Panel Transisi 100% dinamis dari katalog `state.transitions` (`base:*` & paket eksternal user)
 * dengan real GPU hover preview lewat `GpuPackagePreview`.
 */
export function TransitionPanel({
  layer,
  transitions,
  onUpdate,
  onApplyPreset,
  onRemove,
  onOpenCurve,
}: TransitionPanelProps) {
  const [hoveredId, setHoveredId] = useState<string | null>(null);

  const items = useMemo(() => {
    const list: Array<{
      id: string;
      label: string;
      hasDirection: boolean;
    }> = [{ id: "none", label: "Tidak Ada", hasDirection: false }];

    for (const desc of transitions) {
      list.push({
        id: desc.id,
        label: desc.label || desc.id.replace(/^base:/, "").replace(/^vendor:/, ""),
        hasDirection: (desc.params ?? []).some((p) => p.key === "direction_deg"),
      });
    }

    if (!list.some((item) => item.id === "vendor:custom_transition")) {
      list.push({
        id: "vendor:custom_transition",
        label: "WGSL Kustom",
        hasDirection: true,
      });
    }
    return list;
  }, [transitions]);

  const currentId = layer ? (layer.transition_id || transitions[0]?.id || "base:crossfade") : "none";
  const currentItem = items.find((p) => p.id === currentId) ?? items[0];
  const duration = Math.max(0.15, Math.min(4.0, layer?.duration ?? 0.6));
  const direction = layer?.transition_direction ?? 0;
  const wgsl = layer?.transition_wgsl ?? "";

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <PanelContent innerClassName="p-3">
        <div className="grid grid-cols-2 gap-2">
          {items.map((preset) => {
            const selected = currentId === preset.id;
            return (
              <PreviewGridCard
                key={preset.id}
                label={preset.label}
                selected={selected}
                onHoverChange={(h) => setHoveredId(h ? preset.id : null)}
                onPress={() => {
                  if (preset.id === "none") {
                    onRemove();
                  } else if (!layer && onApplyPreset) {
                    onApplyPreset(preset.id);
                  } else {
                    onUpdate({ transition_id: preset.id });
                  }
                }}
                preview={
                  preset.id === "none" ? (
                    <div className="flex h-full w-full items-center justify-center bg-[#0e0e12]">
                      <div className="h-[1px] w-7 rotate-[-28deg] bg-[#3f3f46]" />
                    </div>
                  ) : (
                    <GpuPackagePreview
                      kind="transition"
                      id={preset.id}
                      hovered={hoveredId === preset.id}
                    />
                  )
                }
              />
            );
          })}
        </div>

        {currentId === "vendor:custom_transition" ? (
          <div className="mt-3 space-y-1.5">
            <label className="block text-[11px] font-medium text-[#a1a1aa]">
              Shader WGSL Kustom
            </label>
            <textarea
              value={wgsl}
              onChange={(e) => onUpdate({ transition_wgsl: e.target.value })}
              placeholder="// @compute fn main(...) — gunakan binding tex_a, tex_b, dst_tex, params"
              rows={5}
              className="w-full rounded-[6px] border border-[#23232a] bg-[#0e0e12] p-2 font-mono text-[10.5px] text-[#e4e4e7] placeholder:text-[#52525b] outline-none focus:border-[#fafafa]/40"
            />
          </div>
        ) : null}
      </PanelContent>

      {layer && (
        <PanelFooter className="space-y-2.5">
          <StackedSliderRow
            label="Durasi"
            value={duration}
            min={0.15}
            max={4.0}
            step={0.05}
            suffix=" dtk"
            decimals={2}
            onChange={(v) => onUpdate({ transition_duration: v })}
          />

          {currentItem?.hasDirection ? (
            <StackedSliderRow
              label="Arah"
              value={direction}
              min={0}
              max={360}
              step={15}
              suffix="°"
              decimals={0}
              onChange={(v) => onUpdate({ transition_direction: v })}
            />
          ) : null}

          <div className="flex items-center justify-between gap-2 pt-0.5">
            <span className="text-[11px] text-[#a1a1aa]">
              Kurva:{" "}
              <span className="font-medium text-[#fafafa]">
                {layer.transition_easing || "ease_in_out"}
              </span>
            </span>
            <SubtleButton onPress={onOpenCurve} className="h-6 px-2 text-[10.5px]">
              Edit Kurva
            </SubtleButton>
          </div>
        </PanelFooter>
      )}
    </div>
  );
}
