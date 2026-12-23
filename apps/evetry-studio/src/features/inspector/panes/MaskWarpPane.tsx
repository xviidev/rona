import { useState } from "react";
import { Button, PillToggle } from "@/components/ui/button";
import { SectionResetButton, SliderWithBadge } from "@/components/ui/inspector-controls";
import { PanelSection } from "@/components/ui/panel";
import { RonaSelect, SelectRow } from "@/components/ui/select";
import { SwitchRow } from "@/components/ui/switch";
import type { CropEdges, LayerSummary, StudioState } from "@/lib/rona-types";

const WARP_PRESETS = [
  { id: "none", label: "None" },
  { id: "arc", label: "Arc" },
  { id: "arch", label: "Arch" },
  { id: "bulge", label: "Bulge" },
  { id: "flag", label: "Flag" },
  { id: "wave", label: "Wave" },
  { id: "rise", label: "Rise" },
  { id: "fish", label: "Fish" },
  { id: "inflate", label: "Inflate" },
] as const;

const CROP_ASPECT_PRESETS = [
  { id: "full", label: "Full", ratio: null },
  { id: "16:9", label: "16:9", ratio: 16 / 9 },
  { id: "4:3", label: "4:3", ratio: 4 / 3 },
  { id: "1:1", label: "1:1", ratio: 1 },
  { id: "9:16", label: "9:16", ratio: 9 / 16 },
] as const;

interface MaskWarpPaneProps {
  activeTab: string;
  layer: LayerSummary;
  state: StudioState | null;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onEnterCropEdit?: (nodeId: string) => void;
  onApplyCropEdit?: () => void;
}

function collectMaskCandidates(
  layers: LayerSummary[],
  targetId: string
): Array<{ value: string; label: string }> {
  const out: Array<{ value: string; label: string }> = [{ value: "__none__", label: "None" }];
  const walk = (nodes: LayerSummary[], prefix: string) => {
    for (const cand of nodes) {
      const isLegacyTrack =
        cand.kind.toLowerCase() === "group" &&
        (cand.role === "reel_track_audio" ||
          cand.role === "reel_track_video" ||
          cand.role === "reel_track_overlay");
      if (
        !isLegacyTrack &&
        cand.id !== targetId &&
        cand.kind.toLowerCase() !== "audio" &&
        cand.kind.toLowerCase() !== "transition"
      ) {
        out.push({
          value: cand.id,
          label: prefix
            ? `${prefix} / ${cand.name} (${cand.kind})`
            : `${cand.name} (${cand.kind})`,
        });
      }
      if (cand.children?.length) {
        const nextPrefix = isLegacyTrack
          ? prefix
          : prefix
            ? `${prefix} / ${cand.name}`
            : cand.name;
        walk(cand.children, nextPrefix);
      }
    }
  };
  walk(layers, "");
  return out;
}

export function MaskWarpPane({
  activeTab,
  layer,
  state,
  onPatchNode,
  onEnterCropEdit,
  onApplyCropEdit,
}: MaskWarpPaneProps) {
  const [warpPreset, setWarpPreset] = useState<string>("none");
  const [warpBend, setWarpBend] = useState(0.5);
  const [warpH, setWarpH] = useState(0.0);
  const [warpV, setWarpV] = useState(0.0);

  if (activeTab === "crop") {
    const crop: CropEdges = layer.crop ?? { top: 0, right: 0, bottom: 0, left: 0 };
    const isDefault =
      crop.top < 0.001 && crop.right < 0.001 && crop.bottom < 0.001 && crop.left < 0.001;

    const patchEdge = (edge: keyof CropEdges, pct: number) => {
      const v = Math.max(0, Math.min(0.95, pct / 100));
      const next: CropEdges = { ...crop, [edge]: v };
      if (edge === "left" && next.left + next.right > 0.95) {
        next.right = Math.max(0, 0.95 - next.left);
      } else if (edge === "right" && next.left + next.right > 0.95) {
        next.left = Math.max(0, 0.95 - next.right);
      } else if (edge === "top" && next.top + next.bottom > 0.95) {
        next.bottom = Math.max(0, 0.95 - next.top);
      } else if (edge === "bottom" && next.top + next.bottom > 0.95) {
        next.top = Math.max(0, 0.95 - next.bottom);
      }
      onPatchNode(layer.id, { crop: next });
    };

    const applyAspectPreset = (ratio: number | null) => {
      if (ratio === null) {
        onPatchNode(layer.id, { crop: null });
        return;
      }
      const w = Math.max(1, layer.width || 100);
      const h = Math.max(1, layer.height || 100);
      const curRatio = w / h;
      if (Math.abs(curRatio - ratio) < 0.005) {
        onPatchNode(layer.id, { crop: null });
        return;
      }
      if (curRatio > ratio) {
        // Wider than target -> crop left & right symmetrically
        const keepFrac = ratio / curRatio;
        const inset = Math.max(0, Math.min(0.475, (1 - keepFrac) * 0.5));
        onPatchNode(layer.id, { crop: { top: 0, bottom: 0, left: inset, right: inset } });
      } else {
        // Taller than target -> crop top & bottom symmetrically
        const keepFrac = curRatio / ratio;
        const inset = Math.max(0, Math.min(0.475, (1 - keepFrac) * 0.5));
        onPatchNode(layer.id, { crop: { top: inset, bottom: inset, left: 0, right: 0 } });
      }
    };

    return (
      <div className="space-y-3">
        <PanelSection
          title="Edge Crop"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={isDefault}
              onClick={() => onPatchNode(layer.id, { crop: null })}
            />
          }
        >
          {onEnterCropEdit && (
            <Button
              size="sm"
              variant={state?.overlay?.crop_edit?.node_id === layer.id ? "primary" : "secondary"}
              onClick={() =>
                state?.overlay?.crop_edit?.node_id === layer.id
                  ? onApplyCropEdit?.()
                  : onEnterCropEdit(layer.id)
              }
              className="h-7 w-full justify-center text-[11px]"
            >
              {state?.overlay?.crop_edit?.node_id === layer.id ? "Done Cropping" : "Crop on Canvas"}
            </Button>
          )}

          <div className="grid grid-cols-5 gap-1">
            {CROP_ASPECT_PRESETS.map((preset) => (
              <PillToggle
                key={preset.id}
                active={preset.ratio === null && isDefault}
                onClick={() => applyAspectPreset(preset.ratio)}
                className="h-6 justify-center px-1 text-[10px]"
              >
                {preset.label}
              </PillToggle>
            ))}
          </div>

          <div className="space-y-2 pt-1">
            <SliderWithBadge
              label="Top"
              value={Math.round(crop.top * 100)}
              min={0}
              max={95}
              step={1}
              unit="%"
              onChange={(pct) => patchEdge("top", pct)}
            />
            <SliderWithBadge
              label="Bottom"
              value={Math.round(crop.bottom * 100)}
              min={0}
              max={95}
              step={1}
              unit="%"
              onChange={(pct) => patchEdge("bottom", pct)}
            />
            <SliderWithBadge
              label="Left"
              value={Math.round(crop.left * 100)}
              min={0}
              max={95}
              step={1}
              unit="%"
              onChange={(pct) => patchEdge("left", pct)}
            />
            <SliderWithBadge
              label="Right"
              value={Math.round(crop.right * 100)}
              min={0}
              max={95}
              step={1}
              unit="%"
              onChange={(pct) => patchEdge("right", pct)}
            />
          </div>
        </PanelSection>
      </div>
    );
  }

  if (activeTab === "mask") {
    const hasMask = Boolean(layer.mask?.mask_node_id);
    const maskOptions = collectMaskCandidates(state?.layers ?? [], layer.id);

    return (
      <div className="space-y-3">
        <PanelSection
          title="Layer Mask"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={!hasMask}
              onClick={() => onPatchNode(layer.id, { mask: null })}
            />
          }
        >
          <div className="space-y-1">
            <span className="text-[11px] text-[#8a8a93]">Mask Source</span>
            <RonaSelect
              value={layer.mask?.mask_node_id ?? "__none__"}
              onChange={(mid) => {
                if (!mid || mid === "__none__") {
                  onPatchNode(layer.id, { mask: null });
                } else {
                  onPatchNode(layer.id, {
                    mask: {
                      mask_node_id: mid,
                      kind: layer.mask?.kind ?? "alpha",
                      feather: layer.mask?.feather ?? 12,
                      keep_mask_visible: layer.mask?.keep_mask_visible ?? false,
                    },
                  });
                }
              }}
              options={maskOptions}
            />
          </div>

          {layer.mask?.mask_node_id && (
            <div className="space-y-2 pt-1">
              <SelectRow
                label="Mode"
                value={layer.mask.kind}
                onChange={(v) =>
                  onPatchNode(layer.id, {
                    mask: { ...layer.mask, kind: v },
                  })
                }
                options={[
                  { value: "alpha", label: "Alpha" },
                  { value: "inverted_alpha", label: "Inverted Alpha" },
                  { value: "luminance", label: "Luminance" },
                  { value: "inverted_luminance", label: "Inverted Luminance" },
                ]}
              />
              <SliderWithBadge
                label="Feather"
                value={Math.round(layer.mask.feather ?? 0)}
                min={0}
                max={80}
                step={1}
                unit="px"
                onChange={(v) =>
                  onPatchNode(layer.id, {
                    mask: { ...layer.mask, feather: v },
                  })
                }
              />
              <SwitchRow
                label="Keep Mask Visible"
                checked={Boolean(layer.mask.keep_mask_visible)}
                onCheckedChange={(v) =>
                  onPatchNode(layer.id, {
                    mask: { ...layer.mask, keep_mask_visible: v },
                  })
                }
              />
            </div>
          )}
        </PanelSection>
      </div>
    );
  }

  if (activeTab === "warp") {
    const hasWarp = Boolean(layer.has_warp);

    const patchWarp = (next: {
      preset?: string;
      bend?: number;
      h?: number;
      v?: number;
      intensity?: number;
    }) => {
      const p = next.preset ?? warpPreset;
      const b = next.bend ?? warpBend;
      const h = next.h ?? warpH;
      const v = next.v ?? warpV;
      const intensity = next.intensity ?? (layer.warp_intensity ?? 1.0);
      if (p === "none") {
        onPatchNode(layer.id, { warp_preset: "none" });
      } else {
        onPatchNode(layer.id, {
          warp_preset: p,
          warp_bend: b,
          warp_h_distort: h,
          warp_v_distort: v,
          warp_intensity: intensity,
        });
      }
    };

    return (
      <div className="space-y-3">
        <PanelSection
          title="Mesh Warp"
          defaultOpen
          headerRight={
            <SectionResetButton
              disabled={!hasWarp}
              onClick={() => {
                setWarpPreset("none");
                onPatchNode(layer.id, { warp_preset: "none" });
              }}
            />
          }
        >
          <div className="grid grid-cols-3 gap-1">
            {WARP_PRESETS.map((wp) => {
              const isCur =
                wp.id === "none" ? !hasWarp : warpPreset === wp.id && hasWarp;
              return (
                <PillToggle
                  key={wp.id}
                  active={isCur}
                  onClick={() => {
                    setWarpPreset(wp.id);
                    patchWarp({ preset: wp.id });
                  }}
                  className="h-6 justify-center text-[10px]"
                >
                  {wp.label}
                </PillToggle>
              );
            })}
          </div>

          {hasWarp && (
            <div className="space-y-2 pt-1">
              <SliderWithBadge
                label="Bend"
                value={Math.round(warpBend * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => {
                  const b = pct / 100;
                  setWarpBend(b);
                  if (warpPreset !== "none") {
                    patchWarp({ bend: b });
                  }
                }}
              />
              <SliderWithBadge
                label="Horizontal"
                value={Math.round(warpH * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => {
                  const h = pct / 100;
                  setWarpH(h);
                  if (warpPreset !== "none") {
                    patchWarp({ h });
                  }
                }}
              />
              <SliderWithBadge
                label="Vertical"
                value={Math.round(warpV * 100)}
                min={-100}
                max={100}
                step={5}
                unit="%"
                onChange={(pct) => {
                  const v = pct / 100;
                  setWarpV(v);
                  if (warpPreset !== "none") {
                    patchWarp({ v });
                  }
                }}
              />
              <SliderWithBadge
                label="Intensity"
                value={Math.round((layer.warp_intensity ?? 1) * 100)}
                min={0}
                max={150}
                step={5}
                unit="%"
                onChange={(pct) =>
                  onPatchNode(layer.id, { warp_intensity: pct / 100 })
                }
              />
            </div>
          )}
        </PanelSection>
      </div>
    );
  }

  return null;
}
