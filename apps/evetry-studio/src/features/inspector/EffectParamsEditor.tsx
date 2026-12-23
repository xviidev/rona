import { HugeiconsIcon } from "@hugeicons/react";
import { ColorPickerIcon } from "@hugeicons/core-free-icons";
import type { EffectDescriptor, EffectParamSchema } from "../../lib/rona-types";
import {
  ColorPickerRow,
  IconButton,
  Input,
  LabeledRow,
  StackedSliderRow,
  SwitchRow,
  Tooltip,
} from "../../components/ui";

declare global {
  interface Window {
    EyeDropper?: new () => { open: () => Promise<{ sRGBHex: string }> };
  }
}

type ResolvedParamKind =
  | { type: "color"; defaultHex: string }
  | { type: "bool"; defaultVal: boolean }
  | { type: "int"; defaultVal: number; min: number; max: number; step: number; unit: string }
  | { type: "float"; defaultVal: number; min: number; max: number; step: number; unit: string }
  | { type: "string"; defaultVal: string };

const CHROMA_PRESETS = [
  { hex: "#00FF00", label: "Green Screen" },
  { hex: "#0000FF", label: "Blue Screen" },
  { hex: "#FFFFFF", label: "White" },
  { hex: "#000000", label: "Black" },
];

function resolveParamSchema(p: EffectParamSchema): ResolvedParamKind {
  const def = p.default;
  const min = p.min ?? p.kind?.min ?? 0;
  const max = p.max ?? p.kind?.max ?? 1;
  const unit = p.unit ?? "";

  if (def && typeof def === "object" && !Array.isArray(def)) {
    const rec = def as Record<string, unknown>;
    if ("Color" in rec) {
      const c = rec.Color;
      const hex =
        typeof c === "string"
          ? c
          : c && typeof c === "object" && "0" in (c as Record<string, unknown>)
            ? String((c as Record<string, unknown>)["0"])
            : "#00FF00";
      return { type: "color", defaultHex: hex.startsWith("#") ? hex : "#00FF00" };
    }
    if ("Bool" in rec) {
      return { type: "bool", defaultVal: Boolean(rec.Bool) };
    }
    if ("Int" in rec) {
      return {
        type: "int",
        defaultVal: Number(rec.Int ?? 0),
        min,
        max: p.max ?? p.kind?.max ?? 100,
        step: p.step ?? p.kind?.step ?? 1,
        unit,
      };
    }
    if ("Float" in rec) {
      return {
        type: "float",
        defaultVal: Number(rec.Float ?? 0),
        min,
        max,
        step: p.step ?? p.kind?.step ?? 0.01,
        unit,
      };
    }
    if ("String" in rec) {
      return { type: "string", defaultVal: String(rec.String ?? "") };
    }
  }

  if (typeof def === "boolean" || p.kind?.type === "bool") {
    return { type: "bool", defaultVal: Boolean(def) };
  }
  if (
    (typeof def === "string" && def.startsWith("#")) ||
    p.kind?.type === "color" ||
    p.key.toLowerCase().includes("color")
  ) {
    return {
      type: "color",
      defaultHex: typeof def === "string" && def.startsWith("#") ? def : "#00FF00",
    };
  }
  if (typeof def === "string" || p.kind?.type === "string") {
    return { type: "string", defaultVal: typeof def === "string" ? def : "" };
  }
  return {
    type: "float",
    defaultVal: typeof def === "number" ? def : min,
    min,
    max,
    step: p.step ?? p.kind?.step ?? 0.01,
    unit,
  };
}

/** Builds a map of schema default values for one-click effect reset. */
export function buildEffectDefaultParams(
  descriptor?: EffectDescriptor
): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const schema of descriptor?.params ?? []) {
    const resolved = resolveParamSchema(schema);
    if (resolved.type === "color") {
      out[schema.key] = resolved.defaultHex;
    } else {
      out[schema.key] = resolved.defaultVal;
    }
  }
  return out;
}

export interface EffectParamsEditorProps {
  effectId: string;
  descriptor?: EffectDescriptor;
  params: Record<string, unknown>;
  onChangeParam: (key: string, value: unknown) => void;
}

/**
 * Typed effect parameter editor:
 * - Color -> ColorPickerRow + Eyedropper API + key color presets (Chroma Key)
 * - Bool -> SwitchRow
 * - Float / Int -> StackedSliderRow using min/max/step/unit from PackageCatalog
 * - String -> Text Input
 */
export function EffectParamsEditor({
  effectId,
  descriptor,
  params,
  onChangeParam,
}: EffectParamsEditorProps) {
  const schemas = descriptor?.params ?? [];
  if (schemas.length === 0) {
    return (
      <p className="text-[11px] text-[#71717a]">
        This effect has no configurable parameters.
      </p>
    );
  }

  const isChromaKey = effectId === "base:chroma_key";
  const supportsEyeDropper = typeof window !== "undefined" && Boolean(window.EyeDropper);

  return (
    <div className="space-y-2.5">
      {schemas.map((schema) => {
        const resolved = resolveParamSchema(schema);
        const raw = params[schema.key];

        if (resolved.type === "color") {
          const hex =
            typeof raw === "string" && raw.startsWith("#") ? raw : resolved.defaultHex;
          return (
            <div key={schema.key} className="space-y-2">
              <div className="flex items-center gap-1.5">
                <div className="min-w-0 flex-1">
                  <ColorPickerRow
                    label={schema.label}
                    value={hex}
                    onChange={(nextHex) => onChangeParam(schema.key, nextHex)}
                  />
                </div>
                {supportsEyeDropper ? (
                  <Tooltip label="Pick color from screen">
                    <IconButton
                      size="sm"
                      aria-label="Pick color from screen"
                      onPress={async () => {
                        try {
                          if (!window.EyeDropper) return;
                          const dropper = new window.EyeDropper();
                          const res = await dropper.open();
                          if (res?.sRGBHex) {
                            onChangeParam(schema.key, res.sRGBHex.toUpperCase());
                          }
                        } catch {
                          // Cancelled by user
                        }
                      }}
                    >
                      <HugeiconsIcon icon={ColorPickerIcon} size={13} strokeWidth={1.7} />
                    </IconButton>
                  </Tooltip>
                ) : null}
              </div>

              {isChromaKey ? (
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[10.5px] text-[#71717a]">Key Presets</span>
                  <div className="flex items-center gap-1.5">
                    {CHROMA_PRESETS.map((preset) => {
                      const active = hex.toUpperCase() === preset.hex;
                      return (
                        <Tooltip key={preset.hex} label={preset.label}>
                          <IconButton
                            size="sm"
                            aria-label={preset.label}
                            onPress={() => onChangeParam(schema.key, preset.hex)}
                            className={`h-5 w-5 rounded-[4px] border p-0 ${
                              active
                                ? "border-[#fafafa] ring-1 ring-[#fafafa]/40"
                                : "border-[#32323c] hover:border-[#71717a]"
                            }`}
                            style={{ backgroundColor: preset.hex }}
                          />
                        </Tooltip>
                      );
                    })}
                  </div>
                </div>
              ) : null}
            </div>
          );
        }

        if (resolved.type === "bool") {
          const checked = typeof raw === "boolean" ? raw : resolved.defaultVal;
          return (
            <SwitchRow
              key={schema.key}
              label={schema.label}
              checked={checked}
              onCheckedChange={(v) => onChangeParam(schema.key, v)}
            />
          );
        }

        if (resolved.type === "string") {
          const textVal = typeof raw === "string" ? raw : resolved.defaultVal;
          return (
            <LabeledRow key={schema.key} label={schema.label}>
              <Input
                value={textVal}
                onChange={(e) => onChangeParam(schema.key, e.target.value)}
                className="w-[140px]"
              />
            </LabeledRow>
          );
        }

        const numVal = typeof raw === "number" ? raw : resolved.defaultVal;
        const decimals =
          resolved.type === "int"
            ? 0
            : resolved.step < 0.05
              ? 2
              : resolved.step < 0.5
                ? 1
                : 0;
        const suffix = resolved.unit ? ` ${resolved.unit}` : "";

        return (
          <StackedSliderRow
            key={schema.key}
            label={schema.label}
            value={numVal}
            min={resolved.min}
            max={resolved.max}
            step={resolved.step}
            suffix={suffix}
            decimals={decimals}
            onChange={(v) =>
              onChangeParam(schema.key, resolved.type === "int" ? Math.round(v) : v)
            }
          />
        );
      })}
    </div>
  );
}
