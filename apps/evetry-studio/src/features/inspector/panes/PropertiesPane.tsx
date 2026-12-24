import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { CodeIcon, Delete02Icon } from "@hugeicons/core-free-icons";
import { CodeScriptEditor } from "@/components/CodeScriptEditor";
import { Button, IconButton, SubtleButton } from "@/components/ui/button";
import { ColorPickerRow } from "@/components/ui/color-picker";
import { CompactNumberRow, Input, LabeledRow } from "@/components/ui/input";
import { PanelSection } from "@/components/ui/panel";
import { RonaSelect } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
import { Tooltip } from "@/components/ui/tooltip";
import type { LayerSummary, StudioState } from "@/lib/rona-types";

export interface PropertiesPaneProps {
  activeTab: string;
  layer?: LayerSummary;
  state: StudioState | null;
  onPatchNode: (nodeId: string, patch: Record<string, unknown>) => void;
  onUpdateScene?: (patch: Record<string, unknown>) => void | Promise<void>;
}

const DOM_SCRIPT_SNIPPETS = [
  {
    label: "Rotate t",
    code: "// Animate rotation over time t\nnode.transform.rotation = t * 45;",
  },
  {
    label: "querySelector",
    code: '// Access another node in the scene DOM tree\nconst target = scene.querySelector("#title");\nif (target) {\n  target.style.opacity = clamp(t / 1.0, 0, 1);\n}',
  },
  {
    label: "Children",
    code: "// Iterate over child nodes\nfor (const child of node.children) {\n  child.style.opacity = 0.85;\n}",
  },
];

export function PropertiesPane({
  layer,
  state,
  onPatchNode,
  onUpdateScene,
}: PropertiesPaneProps) {
  const [newInputKey, setNewInputKey] = useState("");
  const [newInputLabel, setNewInputLabel] = useState("");
  const [newInputKind, setNewInputKind] = useState("text");

  // ==================== CANVAS MODE (NO LAYER SELECTED) ====================
  if (!layer) {
    if (!state || !onUpdateScene) {
      return null;
    }

    const sceneInputs = state.scene.inputs ?? [];

    return (
      <div className="space-y-2">
        <PanelSection title="Template Inputs" defaultOpen>
          {sceneInputs.length === 0 ? (
            <p className="text-[11px] text-[#71717a]">
              No dynamic inputs yet. Add an input to bind text (`${"{key}"}`) or color properties.
            </p>
          ) : (
            <div className="space-y-1.5">
              {sceneInputs.map((inp) => {
                const kType =
                  typeof inp.kind === "string" ? inp.kind : inp.kind?.type ?? "text";
                return (
                  <div
                    key={inp.key}
                    className="flex items-center justify-between gap-2 rounded-[4px] border border-[#22222a] bg-[#141418] px-2 py-1"
                  >
                    <div className="min-w-0">
                      <div className="truncate text-[11px] font-medium text-[#e4e4e7]">
                        {inp.label || inp.key}
                      </div>
                      <div className="truncate text-[10px] text-[#71717a]">
                        {inp.key} · {kType}
                      </div>
                    </div>
                    <Tooltip label="Remove input">
                      <IconButton
                        size="sm"
                        aria-label={`Remove ${inp.key}`}
                        className="h-5 w-5 hover:bg-rose-500/15 hover:text-rose-400"
                        onPress={() => onUpdateScene({ remove_input_key: inp.key })}
                      >
                        <HugeiconsIcon icon={Delete02Icon} size={12} strokeWidth={1.8} />
                      </IconButton>
                    </Tooltip>
                  </div>
                );
              })}
            </div>
          )}

          <div className="mt-2 space-y-1.5 border-t border-[#202026] pt-2">
            <div className="grid grid-cols-2 gap-1.5">
              <Input
                value={newInputKey}
                onChange={(e) => setNewInputKey(e.target.value)}
                placeholder="key (e.g. accent)"
              />
              <Input
                value={newInputLabel}
                onChange={(e) => setNewInputLabel(e.target.value)}
                placeholder="Label"
              />
            </div>
            <div className="flex items-center gap-1.5">
              <RonaSelect
                value={newInputKind}
                options={[
                  { value: "text", label: "Text" },
                  { value: "color", label: "Color" },
                  { value: "number", label: "Number" },
                  { value: "boolean", label: "Boolean" },
                ]}
                onChange={setNewInputKind}
              />
              <Button
                size="sm"
                onClick={() => {
                  const k = newInputKey.trim().replace(/\s+/g, "_");
                  if (!k) return;
                  onUpdateScene({
                    upsert_input: {
                      key: k,
                      label: newInputLabel.trim() || k,
                      kind: newInputKind,
                    },
                  });
                  setNewInputKey("");
                  setNewInputLabel("");
                }}
              >
                Add
              </Button>
            </div>
          </div>
        </PanelSection>
      </div>
    );
  }

  // ==================== SINGLE INFO TAB (ALL LAYER PROPERTIES) ====================
  return (
    <div className="space-y-1">
      <PanelSection title="Identity" defaultOpen>
        <LabeledRow label="Layer Name">
          <div className="w-[156px]">
            <Input
              value={layer.name}
              onChange={(e) => onPatchNode(layer.id, { name: e.target.value })}
            />
          </div>
        </LabeledRow>
      </PanelSection>

      {layer.kind === "composition" && (
        <PanelSection title="Composition (Pre-Comp)" defaultOpen>
          {(layer.composition_input_defs ?? []).map((def) => {
            const kType =
              typeof def.kind === "string" ? def.kind : def.kind?.type ?? "text";
            const curVal =
              layer.composition_inputs && def.key in layer.composition_inputs
                ? layer.composition_inputs[def.key]
                : def.default_value;
            if (kType === "color") {
              return (
                <ColorPickerRow
                  key={def.key}
                  label={def.label || def.key}
                  value={typeof curVal === "string" ? curVal : "#FFFFFF"}
                  onChange={(hex) =>
                    onPatchNode(layer.id, {
                      composition_inputs: { [def.key]: hex },
                    })
                  }
                />
              );
            }
            if (kType === "boolean") {
              return (
                <SwitchRow
                  key={def.key}
                  label={def.label || def.key}
                  checked={Boolean(curVal)}
                  onCheckedChange={(v) =>
                    onPatchNode(layer.id, {
                      composition_inputs: { [def.key]: v },
                    })
                  }
                />
              );
            }
            if (kType === "number") {
              return (
                <CompactNumberRow
                  key={def.key}
                  label={def.label || def.key}
                  value={typeof curVal === "number" ? curVal : 0}
                  step={0.1}
                  onChange={(v) =>
                    onPatchNode(layer.id, {
                      composition_inputs: { [def.key]: v },
                    })
                  }
                />
              );
            }
            return (
              <LabeledRow key={def.key} label={def.label || def.key}>
                <Input
                  value={typeof curVal === "string" ? curVal : String(curVal ?? "")}
                  onChange={(e) =>
                    onPatchNode(layer.id, {
                      composition_inputs: { [def.key]: e.target.value },
                    })
                  }
                />
              </LabeledRow>
            );
          })}

          <StackedSliderRow
            label="Speed"
            value={Number((layer.composition_speed ?? 1).toFixed(2))}
            min={0.25}
            max={4}
            step={0.05}
            suffix="x"
            onChange={(v) => onPatchNode(layer.id, { composition_speed: v })}
          />

          <CompactNumberRow
            label="In Point"
            value={Number((layer.composition_in_point ?? 0).toFixed(2))}
            min={0}
            step={0.1}
            unit="s"
            onChange={(v) => onPatchNode(layer.id, { composition_in_point: v })}
          />

          <SwitchRow
            label="Loop Composition"
            checked={Boolean(layer.composition_loop)}
            onCheckedChange={(v) => onPatchNode(layer.id, { composition_loop: v })}
          />
        </PanelSection>
      )}

      <PanelSection title="Node Metadata" defaultOpen>
        <div className="space-y-1 text-[11px]">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[#8a8a93]">ID</span>
            <span className="mono truncate text-[#fafafa]">{layer.id}</span>
          </div>
          <div className="flex items-center justify-between gap-2">
            <span className="text-[#8a8a93]">Type</span>
            <span className="mono text-[#fafafa]">{layer.kind}</span>
          </div>
          <div className="flex items-center justify-between gap-2">
            <span className="text-[#8a8a93]">Children</span>
            <span className="mono text-[#fafafa]">{layer.child_count}</span>
          </div>
          <div className="flex items-center justify-between gap-2">
            <span className="text-[#8a8a93]">Status</span>
            <span className="text-[#d4d4d8]">
              {layer.visible ? "Visible" : "Hidden"} · {layer.locked ? "Locked" : "Unlocked"}
            </span>
          </div>
        </div>
      </PanelSection>

      <PanelSection
        title="Scene Script (DOM Tree)"
        defaultOpen={Boolean(layer.script?.trim())}
        headerRight={
          <HugeiconsIcon icon={CodeIcon} size={12} strokeWidth={1.8} className="text-[#d4d4d8]" />
        }
      >
        <div className="flex flex-wrap gap-1">
          {DOM_SCRIPT_SNIPPETS.map((sn) => (
            <SubtleButton
              key={sn.label}
              onClick={() => {
                const current = layer.script ?? "";
                const nextVal = current.trim()
                  ? `${current.trimEnd()}\n\n${sn.code}`
                  : sn.code;
                onPatchNode(layer.id, { script: nextVal });
              }}
              className="h-5 px-1.5 text-[10px]"
            >
              + {sn.label}
            </SubtleButton>
          ))}
        </div>
        <CodeScriptEditor
          key={`script-${layer.id}`}
          value={layer.script ?? ""}
          layers={state?.layers ?? []}
          onCommit={(nextVal: string) => onPatchNode(layer.id, { script: nextVal })}
        />
      </PanelSection>
    </div>
  );
}
