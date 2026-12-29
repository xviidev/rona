import { CurvePanel } from "@/features/inspector/CurvePanel";
import { CompactNumberRow } from "@/components/ui/input";
import {
  InspectorRow,
  SectionResetButton,
  SegmentedControl,
  SliderWithBadge,
} from "@/components/ui/inspector-controls";
import { PanelEmptyState, PanelGroup } from "@/components/ui/panel";
import { RonaSwitch, SwitchRow } from "@/components/ui/switch";
import type { AnimLoopSpec, KeyframeSummary, LayerSummary } from "@/lib/rona-types";

export interface CurvePaneProps {
  activeTab: string;
  layer: LayerSummary;
  trLayer?: LayerSummary | null;
  curveLayer?: LayerSummary | null;
  activeKfForCurve?: KeyframeSummary | null;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onSetKeyframeEasing?: (nodeId: string, time: number, easing: string) => void;
}

export function CurvePane({
  activeTab,
  layer,
  trLayer,
  curveLayer,
  activeKfForCurve,
  onPatchNode,
  onSetKeyframeEasing,
}: CurvePaneProps) {
  // ==================== TAB 1: EASING ====================
  if (activeTab === "easing") {
    const target = curveLayer ?? layer;
    return (
      <div className="-mx-[12px]">
        <CurvePanel
          subtitle={
            trLayer
              ? `${trLayer.name} · ${trLayer.transition_id || "base:crossfade"}`
              : activeKfForCurve
                ? `${target.name} · t = ${activeKfForCurve.time.toFixed(2)} s`
                : `${layer.name} · add a keyframe to apply an easing curve`
          }
          currentEasing={
            trLayer
              ? trLayer.transition_easing || "ease_in_out"
              : activeKfForCurve?.easing || "ease_in_out"
          }
          currentPoints={
            trLayer
              ? trLayer.transition_easing_points ?? null
              : activeKfForCurve?.points ?? null
          }
          onSelectEasing={(ease) => {
            if (trLayer) {
              onPatchNode(trLayer.id, { transition_easing: ease });
            } else if (activeKfForCurve && onSetKeyframeEasing) {
              onSetKeyframeEasing(target.id, activeKfForCurve.time, ease);
            }
          }}
        />
      </div>
    );
  }

  // ==================== TAB 2: SPEED ====================
  if (activeTab === "speed") {
    const curSpeed = layer.media_speed ?? layer.video_speed ?? 1;
    const isDefault = Math.abs(curSpeed - 1) < 0.005 && !layer.video_reversed;

    return (
      <PanelGroup
        title="Clip Speed"
        headerRight={
          <SectionResetButton
            label="Reset clip speed"
            disabled={isDefault}
            onClick={() =>
              onPatchNode(layer.id, {
                media_speed: 1,
                ...(layer.kind === "video" ? { video_reversed: false } : {}),
              })
            }
          />
        }
      >
        <div className="space-y-3 py-1">
          <SliderWithBadge
            label="Speed"
            value={Number((curSpeed * 100).toFixed(0))}
            min={10}
            max={400}
            step={5}
            unit="%"
            onChange={(pct) =>
              onPatchNode(layer.id, { media_speed: Number((pct / 100).toFixed(2)) })
            }
          />
          {layer.kind === "video" && (
            <InspectorRow label="Reverse Playback">
              <RonaSwitch
                checked={Boolean(layer.video_reversed)}
                onCheckedChange={(v) => onPatchNode(layer.id, { video_reversed: v })}
              />
            </InspectorRow>
          )}
        </div>
      </PanelGroup>
    );
  }

  // ==================== TAB 3: LOOP ====================
  if (activeTab === "loop") {
    const hasKeyframes =
      (layer.keyframes?.length ?? 0) > 0 ||
      Object.values(layer.prop_keyframes ?? {}).some((times) => times.length > 0);
    const loopSpec: AnimLoopSpec = layer.anim_loop_spec ?? {
      mode: "clamp",
      count: null,
      fit_to_duration: false,
    };
    const isDefault =
      loopSpec.mode === "clamp" &&
      (loopSpec.count ?? null) === null &&
      !loopSpec.fit_to_duration;

    const patchLoop = (next: Partial<AnimLoopSpec>) => {
      onPatchNode(layer.id, {
        anim_loop_spec: {
          mode: next.mode ?? loopSpec.mode,
          count: "count" in next ? next.count : loopSpec.count ?? null,
          fit_to_duration:
            "fit_to_duration" in next
              ? Boolean(next.fit_to_duration)
              : Boolean(loopSpec.fit_to_duration),
        },
      });
    };

    return (
      <PanelGroup
        title="Keyframe Loop"
        headerRight={
          hasKeyframes ? (
            <SectionResetButton
              label="Reset keyframe loop"
              disabled={isDefault}
              onClick={() =>
                onPatchNode(layer.id, {
                  anim_loop_spec: {
                    mode: "clamp",
                    count: null,
                    fit_to_duration: false,
                  },
                })
              }
            />
          ) : undefined
        }
      >
        {!hasKeyframes ? (
          <PanelEmptyState
            title="No keyframe tracks"
            subtitle="Add keyframes to this layer to configure Repeat or Ping-Pong track looping."
          />
        ) : (
          <div className="space-y-2.5 py-1">
            <SegmentedControl
              value={loopSpec.mode}
              options={[
                { value: "clamp", label: "Clamp" },
                { value: "repeat", label: "Repeat" },
                { value: "ping_pong", label: "Ping-Pong" },
              ]}
              onChange={(mode) =>
                patchLoop({ mode: mode as AnimLoopSpec["mode"] })
              }
            />

            {loopSpec.mode !== "clamp" && (
              <>
                <CompactNumberRow
                  label="Cycles (0 = ∞)"
                  value={loopSpec.count ?? 0}
                  min={0}
                  max={50}
                  step={1}
                  onChange={(v) => {
                    const n = Math.max(0, Math.round(v));
                    patchLoop({ count: n === 0 ? null : n });
                  }}
                />
                <SwitchRow
                  label="Fit to Clip Duration"
                  checked={Boolean(loopSpec.fit_to_duration)}
                  onCheckedChange={(v) => patchLoop({ fit_to_duration: v })}
                />
              </>
            )}
          </div>
        )}
      </PanelGroup>
    );
  }

  return null;
}
