import { useEffect, useRef, useState } from "react";
import {
  Button as AriaButton,
  Dialog as AriaDialog,
  DialogTrigger,
  Popover as AriaPopover,
  Slider as AriaSlider,
  SliderThumb,
  SliderTrack,
} from "react-aria-components";
import { cn } from "@/lib/utils";

const PRESET_SWATCHES = [
  "#fafafa",
  "#09090b",
  "#4f46e5",
  "#38bdf8",
  "#4ade80",
  "#fbbf24",
  "#f43f5e",
  "#c084fc",
];

function clamp(v: number, min: number, max: number) {
  return Math.min(max, Math.max(min, v));
}

function parseHexRgba(hex: string): [number, number, number, number] {
  const clean = hex.trim().replace(/^#/, "");
  if (clean.length === 3 || clean.length === 4) {
    const r = parseInt(clean[0] + clean[0], 16) || 0;
    const g = parseInt(clean[1] + clean[1], 16) || 0;
    const b = parseInt(clean[2] + clean[2], 16) || 0;
    const a = clean.length === 4 ? parseInt(clean[3] + clean[3], 16) || 255 : 255;
    return [r, g, b, a];
  }
  if (clean.length === 6 || clean.length === 8) {
    const r = parseInt(clean.slice(0, 2), 16) || 0;
    const g = parseInt(clean.slice(2, 4), 16) || 0;
    const b = parseInt(clean.slice(4, 6), 16) || 0;
    const a = clean.length === 8 ? parseInt(clean.slice(6, 8), 16) : 255;
    return [r, g, b, Number.isNaN(a) ? 255 : a];
  }
  return [255, 255, 255, 255];
}

function toHex(r: number, g: number, b: number, a: number, allowAlpha: boolean): string {
  const h = (n: number) => clamp(Math.round(n), 0, 255).toString(16).padStart(2, "0");
  return allowAlpha && a < 255 ? `#${h(r)}${h(g)}${h(b)}${h(a)}` : `#${h(r)}${h(g)}${h(b)}`;
}

function rgbToHsv(r: number, g: number, b: number): [number, number, number] {
  const rf = r / 255;
  const gf = g / 255;
  const bf = b / 255;
  const max = Math.max(rf, gf, bf);
  const min = Math.min(rf, gf, bf);
  const d = max - min;
  let h = 0;
  if (d > 1e-6) {
    if (max === rf) h = ((gf - bf) / d + (gf < bf ? 6 : 0)) / 6;
    else if (max === gf) h = ((bf - rf) / d + 2) / 6;
    else h = ((rf - gf) / d + 4) / 6;
  }
  const s = max > 1e-6 ? d / max : 0;
  return [h, s, max];
}

function hsvToRgb(h: number, s: number, v: number): [number, number, number] {
  const i = Math.floor(h * 6);
  const f = h * 6 - i;
  const p = v * (1 - s);
  const q = v * (1 - f * s);
  const t = v * (1 - (1 - f) * s);
  const mod = ((i % 6) + 6) % 6;
  const [rf, gf, bf] =
    mod === 0
      ? [v, t, p]
      : mod === 1
        ? [q, v, p]
        : mod === 2
          ? [p, v, t]
          : mod === 3
            ? [p, q, v]
            : mod === 4
              ? [t, p, v]
              : [v, p, q];
  return [Math.round(rf * 255), Math.round(gf * 255), Math.round(bf * 255)];
}

/**
 * Pemilih warna Rona berbasis `react-aria-components` — port 1:1 dari `color_picker_field` di `color_picker.rs`:
 * - Baris utama: label `11.5px #8a8a93` kiri + pill `[swatch | hex input]` kanan (`#16161a`, border `#202026`, radius `6px`)
 * - Popover: SV Square 2D, Hue Bar (+ EyeDropper jika tersedia di browser/WebView), Alpha Bar opsional, dan 8 preset warna
 */
export interface ColorSwatchPickerProps {
  value: string;
  allowAlpha?: boolean;
  /** Jika true, hanya menampilkan kotak swatch (tanpa input hex inline) untuk baris sempit. */
  compact?: boolean;
  onChange: (hex: string) => void;
  className?: string;
}

export function ColorSwatchPicker({
  value,
  allowAlpha = false,
  compact = false,
  onChange,
  className,
}: ColorSwatchPickerProps) {
  const [r, g, b, rawA] = parseHexRgba(value || "#ffffff");
  const a = allowAlpha ? rawA : 255;
  const [hsv, setHsv] = useState<[number, number, number]>(() => rgbToHsv(r, g, b));
  const [hexDraft, setHexDraft] = useState(value || "#ffffff");
  const [open, setOpen] = useState(false);
  const svRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setHexDraft(value || "#ffffff");
    const [nr, ng, nb] = parseHexRgba(value || "#ffffff");
    const [nh, ns, nv] = rgbToHsv(nr, ng, nb);
    setHsv(([oh]) => [ns > 0.01 && nv > 0.01 ? nh : oh, ns, nv]);
  }, [value]);

  const emitHsv = (nh: number, ns: number, nv: number, na = a) => {
    setHsv([nh, ns, nv]);
    const [nr, ng, nb] = hsvToRgb(nh, ns, nv);
    const nextHex = toHex(nr, ng, nb, na, allowAlpha);
    setHexDraft(nextHex);
    onChange(nextHex);
  };

  const handleSvPointer = (clientX: number, clientY: number) => {
    const rect = svRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) return;
    const ns = clamp((clientX - rect.left) / rect.width, 0, 1);
    const nv = clamp(1 - (clientY - rect.top) / rect.height, 0, 1);
    emitHsv(hsv[0], ns, nv);
  };

  const [hr, hg, hb] = hsvToRgb(hsv[0], 1, 1);
  const hueHex = toHex(hr, hg, hb, 255, false);
  const swatchCss = `rgba(${r}, ${g}, ${b}, ${(a / 255).toFixed(3)})`;

  const hasEyeDropper =
    typeof window !== "undefined" && "EyeDropper" in window;

  return (
    <DialogTrigger isOpen={open} onOpenChange={setOpen}>
      {compact ? (
        <AriaButton
          aria-label="Pilih warna"
          className={cn(
            "h-5 w-5 shrink-0 cursor-pointer rounded-[4px] border transition-colors outline-none",
            open ? "border-white/60" : "border-[#32323b] data-[hovered]:border-white/40",
            className
          )}
          style={{ backgroundColor: swatchCss }}
        />
      ) : (
        <div
          className={cn(
            "inline-flex h-6 items-center gap-1.5 rounded-[5px] border bg-[#141418] px-[5px] py-[3px] transition-colors",
            open ? "border-white/40" : "border-[#23232a] hover:border-[#32323b]",
            className
          )}
        >
          <AriaButton
            aria-label="Pilih warna"
            className="h-3.5 w-3.5 shrink-0 cursor-pointer rounded-[3px] border border-white/15 outline-none"
            style={{ backgroundColor: swatchCss }}
          />
          <input
            type="text"
            value={hexDraft}
            onChange={(e) => {
              const v = e.target.value;
              setHexDraft(v);
              if (/^#?([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(v.trim())) {
                const normalized = v.trim().startsWith("#") ? v.trim() : `#${v.trim()}`;
                onChange(normalized);
              }
            }}
            onBlur={() => setHexDraft(value || "#ffffff")}
            className="mono w-[68px] bg-transparent text-[11px] text-[#fafafa] focus:outline-none"
          />
        </div>
      )}

      <AriaPopover
        offset={6}
        placement="bottom end"
        className="z-50 w-[228px] rounded-[8px] border border-[#26262e] bg-[#16161b] p-2.5 shadow-[0_16px_40px_rgba(0,0,0,0.72)] outline-none"
      >
        <AriaDialog aria-label="Pemilih warna" className="space-y-2.5 outline-none">
              {/* SV Square 2D */}
              <div
                ref={svRef}
                onPointerDown={(e) => {
                  e.currentTarget.setPointerCapture(e.pointerId);
                  handleSvPointer(e.clientX, e.clientY);
                }}
                onPointerMove={(e) => {
                  if (e.buttons !== 1) return;
                  handleSvPointer(e.clientX, e.clientY);
                }}
                style={{ backgroundColor: hueHex }}
                className="relative h-[132px] w-full cursor-crosshair overflow-hidden rounded-[4px] border border-[#202026]"
              >
                <div className="absolute inset-0 bg-gradient-to-r from-white to-transparent" />
                <div className="absolute inset-0 bg-gradient-to-t from-black to-transparent" />
                <span
                  style={{
                    left: `${hsv[1] * 100}%`,
                    top: `${(1 - hsv[2]) * 100}%`,
                  }}
                  className="pointer-events-none absolute h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow"
                />
              </div>

              {/* Hue Bar + EyeDropper */}
              <div className="flex items-center gap-2">
                {hasEyeDropper && (
                  <button
                    type="button"
                    title="Ambil warna dari layar"
                    onClick={() => {
                      const ED = (
                        window as unknown as {
                          EyeDropper?: new () => { open: () => Promise<{ sRGBHex: string }> };
                        }
                      ).EyeDropper;
                      if (!ED) return;
                      void new ED()
                        .open()
                        .then((res) => {
                          if (res?.sRGBHex) onChange(res.sRGBHex);
                        })
                        .catch(() => {});
                    }}
                    className="inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[4px] border border-[#202026] bg-[#16161a] text-[11px] text-[#8a8a93] hover:bg-[#22222a] hover:text-[#fafafa]"
                  >
                    💧
                  </button>
                )}
                <AriaSlider
                  aria-label="Hue"
                  value={Math.round(hsv[0] * 360)}
                  minValue={0}
                  maxValue={360}
                  step={1}
                  onChange={(next) => {
                    const deg = Array.isArray(next) ? next[0] : next;
                    if (typeof deg === "number") emitHsv(deg / 360, hsv[1], hsv[2]);
                  }}
                  className="w-full touch-none select-none"
                >
                  <SliderTrack
                    style={{
                      background:
                        "linear-gradient(to right, #ff0000, #ffff00, #00ff00, #00ffff, #0000ff, #ff00ff, #ff0000)",
                    }}
                    className="relative flex h-2.5 w-full cursor-pointer items-center rounded-full border border-[#23232a]"
                  >
                    <SliderThumb className="top-1/2 h-[14px] w-[8px] rounded-[4px] border-[1.5px] border-white bg-[#141418] shadow outline-none" />
                  </SliderTrack>
                </AriaSlider>
              </div>

              {/* Alpha Bar (opsional) */}
              {allowAlpha && (
                <div className="flex items-center gap-2">
                  <span className="w-8 text-[10.5px] text-[#8a8a93]">Alpha</span>
                  <AriaSlider
                    aria-label="Alpha"
                    value={a}
                    minValue={0}
                    maxValue={255}
                    step={1}
                    onChange={(next) => {
                      const val = Array.isArray(next) ? next[0] : next;
                      if (typeof val === "number") emitHsv(hsv[0], hsv[1], hsv[2], val);
                    }}
                    className="w-full touch-none select-none"
                  >
                    <SliderTrack className="relative flex h-4 w-full cursor-pointer items-center">
                      {({ state }) => (
                        <>
                          <div className="h-[3px] w-full rounded-full bg-[#26262e]" />
                          <div
                            style={{ width: `${state.getThumbPercent(0) * 100}%` }}
                            className="pointer-events-none absolute left-0 h-[3px] rounded-full bg-[#e4e4e7]"
                          />
                          <SliderThumb className="top-1/2 h-[14px] w-[8px] rounded-[4px] border-[1.5px] border-[#e4e4e7] bg-[#141418] shadow outline-none" />
                        </>
                      )}
                    </SliderTrack>
                  </AriaSlider>
                  <span className="mono w-8 text-right text-[10.5px] text-[#8a8a93]">
                    {Math.round((a / 255) * 100)}%
                  </span>
                </div>
              )}

              {/* 8 Preset Swatches */}
              <div className="grid grid-cols-8 gap-1.5 pt-0.5">
                {PRESET_SWATCHES.map((sw) => (
                  <button
                    key={sw}
                    type="button"
                    title={sw}
                    onClick={() => onChange(sw)}
                    style={{ backgroundColor: sw }}
                    className="h-5 w-5 cursor-pointer rounded-[4px] border border-white/15 transition-transform hover:scale-110"
                  />
                ))}
              </div>
        </AriaDialog>
      </AriaPopover>
    </DialogTrigger>
  );
}

export interface ColorPickerRowProps {
  label: string;
  value: string;
  allowAlpha?: boolean;
  onChange: (hex: string) => void;
  className?: string;
}

export function ColorPickerRow({
  label,
  value,
  allowAlpha = false,
  onChange,
  className,
}: ColorPickerRowProps) {
  return (
    <div className={cn("flex h-[26px] w-full items-center justify-between gap-2", className)}>
      <span className="min-w-0 truncate text-[11.5px] text-[#8a8a93]">{label}</span>
      <ColorSwatchPicker value={value} allowAlpha={allowAlpha} onChange={onChange} />
    </div>
  );
}
