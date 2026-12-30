import { useEffect, useMemo, useState } from "react";
import { CubicBezierEditor } from "../../components/CubicBezierEditor";
import { PanelContent } from "../../components/ui";
import { PreviewGridCard } from "../../components/ui/preview-card";

export interface EasingPresetDef {
  id: string;
  label: string;
  cubic?: [number, number, number, number];
  evalFn: (t: number) => number;
}

const c1 = 1.70158;
const c3 = c1 + 1;

export const EASING_PRESETS: EasingPresetDef[] = [
  { id: "linear", label: "Linear", cubic: [0, 0, 1, 1], evalFn: (t) => t },
  { id: "ease_in", label: "Ease In", cubic: [0.42, 0, 1, 1], evalFn: (t) => t * t },
  { id: "ease_out", label: "Ease Out", cubic: [0, 0, 0.58, 1], evalFn: (t) => 1 - (1 - t) * (1 - t) },
  {
    id: "ease_in_out",
    label: "Ease In-Out",
    cubic: [0.42, 0, 0.58, 1],
    evalFn: (t) => (t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2),
  },
  { id: "quad_in", label: "Quad In", cubic: [0.11, 0, 0.5, 0], evalFn: (t) => t * t },
  { id: "quad_out", label: "Quad Out", cubic: [0.5, 1, 0.89, 1], evalFn: (t) => 1 - (1 - t) * (1 - t) },
  {
    id: "quad_in_out",
    label: "Quad In-Out",
    cubic: [0.45, 0, 0.55, 1],
    evalFn: (t) => (t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2),
  },
  { id: "cubic_in", label: "Cubic In", cubic: [0.32, 0, 0.67, 0], evalFn: (t) => t * t * t },
  { id: "cubic_out", label: "Cubic Out", cubic: [0.33, 1, 0.68, 1], evalFn: (t) => 1 - Math.pow(1 - t, 3) },
  {
    id: "cubic_in_out",
    label: "Cubic In-Out",
    cubic: [0.65, 0, 0.35, 1],
    evalFn: (t) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2),
  },
  { id: "quart_out", label: "Quart Out", cubic: [0.25, 1, 0.5, 1], evalFn: (t) => 1 - Math.pow(1 - t, 4) },
  { id: "quint_out", label: "Quint Out", cubic: [0.22, 1, 0.36, 1], evalFn: (t) => 1 - Math.pow(1 - t, 5) },
  {
    id: "expo_out",
    label: "Expo Out",
    cubic: [0.16, 1, 0.3, 1],
    evalFn: (t) => (t === 1 ? 1 : 1 - Math.pow(2, -10 * t)),
  },
  {
    id: "back_out",
    label: "Back Out",
    cubic: [0.34, 1.56, 0.64, 1],
    evalFn: (t) => 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2),
  },
  {
    id: "elastic_out",
    label: "Elastic Out",
    evalFn: (t) => {
      if (t === 0 || t === 1) return t;
      return Math.pow(2, -10 * t) * Math.sin((t * 10 - 0.75) * ((2 * Math.PI) / 3)) + 1;
    },
  },
  {
    id: "bounce_out",
    label: "Bounce Out",
    evalFn: (t) => {
      const n1 = 7.5625;
      const d1 = 2.75;
      if (t < 1 / d1) return n1 * t * t;
      if (t < 2 / d1) {
        const u = t - 1.5 / d1;
        return n1 * u * u + 0.75;
      }
      if (t < 2.5 / d1) {
        const u = t - 2.25 / d1;
        return n1 * u * u + 0.9375;
      }
      const u = t - 2.625 / d1;
      return n1 * u * u + 0.984375;
    },
  },
];

function CurvePreviewSvg({
  preset,
  hovered,
  selected,
}: {
  preset: EasingPresetDef;
  hovered: boolean;
  selected: boolean;
}) {
  const [phase, setPhase] = useState<number | null>(null);

  useEffect(() => {
    if (!hovered) {
      setPhase(null);
      return;
    }
    let raf = 0;
    const start = performance.now();
    const loop = (now: number) => {
      const cycle = ((now - start) % 1200) / 1200;
      const p = cycle < 0.82 ? cycle / 0.82 : 1;
      setPhase(p);
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [hovered]);

  const W = 104;
  const H = 54;
  const px = 14;
  const py = 10;
  const gw = W - px * 2;
  const gh = H - py * 2;

  const pathD = useMemo(() => {
    const steps = 28;
    const pts: string[] = [];
    for (let i = 0; i <= steps; i++) {
      const t = i / steps;
      const y = Math.max(-0.22, Math.min(1.22, preset.evalFn(t)));
      const sx = px + t * gw;
      const sy = py + (1 - y) * gh;
      pts.push(`${i === 0 ? "M" : "L"} ${sx.toFixed(1)} ${sy.toFixed(1)}`);
    }
    return pts.join(" ");
  }, [preset, gw, gh]);

  const dotX = phase !== null ? px + phase * gw : null;
  const dotY =
    phase !== null
      ? py + (1 - Math.max(-0.22, Math.min(1.22, preset.evalFn(phase)))) * gh
      : null;

  return (
    <svg viewBox={`0 0 ${W} ${H}`} className="h-full w-full">
      <line
        x1={px}
        y1={py + gh}
        x2={px + gw}
        y2={py}
        stroke="#23232a"
        strokeWidth="1"
        strokeDasharray="2 2"
      />
      <path
        d={pathD}
        fill="none"
        stroke={selected ? "#fafafa" : "#a1a1aa"}
        strokeWidth={selected ? "1.8" : "1.4"}
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      {dotX !== null && dotY !== null ? (
        <circle cx={dotX} cy={dotY} r="3" fill="#fafafa" />
      ) : null}
    </svg>
  );
}

export interface CurvePanelProps {
  subtitle?: string;
  currentEasing: string;
  currentPoints?: [number, number, number, number] | null;
  onSelectEasing: (easing: string) => void;
}

/**
 * Panel Kurva 100% setara egui (`panels/clip/curve.rs`):
 * - Header subtitle + tombol "Selesai"
 * - CubicBezierEditor monokrom interaktif
 * - Grid 2-kolom 16 preset kurva dengan animasi dot real-time saat hover
 */
const EASING_CANONICAL_TO_PRESET: Record<string, string> = {
  ease_in_quad: "quad_in",
  ease_out_quad: "quad_out",
  ease_in_out_quad: "quad_in_out",
  ease_in_cubic: "cubic_in",
  ease_out_cubic: "cubic_out",
  ease_in_out_cubic: "cubic_in_out",
  ease_out_quart: "quart_out",
  ease_out_quint: "quint_out",
  ease_out_expo: "expo_out",
  ease_out_back: "back_out",
  ease_out_elastic: "elastic_out",
  ease_out_bounce: "bounce_out",
};

function normalizeEasingPresetId(raw: string): string {
  const key = raw.trim().toLowerCase();
  return EASING_CANONICAL_TO_PRESET[key] ?? key;
}

export function CurvePanel({
  subtitle,
  currentEasing,
  currentPoints,
  onSelectEasing,
}: CurvePanelProps) {
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const normalizedEasing = useMemo(() => normalizeEasingPresetId(currentEasing), [currentEasing]);
  const initialPts: [number, number, number, number] = useMemo(() => {
    if (currentPoints && currentPoints.length === 4) return currentPoints;
    const match = EASING_PRESETS.find((p) => p.id === normalizedEasing);
    return match?.cubic ?? [0.42, 0, 0.58, 1];
  }, [normalizedEasing, currentPoints]);

  const [bezierPts, setBezierPts] = useState<[number, number, number, number]>(initialPts);

  useEffect(() => {
    setBezierPts(initialPts);
  }, [initialPts]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {subtitle ? (
        <div className="border-b border-[#1f1f25] px-3 py-1.5 text-[10.5px] text-[#71717a]">
          {subtitle}
        </div>
      ) : null}
      <PanelContent innerClassName="space-y-3 p-3">
        <div className="space-y-1.5">
          <div className="flex items-center justify-between">
            <span className="text-[11px] font-medium text-[#a1a1aa]">Custom Bezier Curve</span>
            <span className="font-mono text-[10px] text-[#71717a]">{currentEasing}</span>
          </div>
          <CubicBezierEditor
            points={bezierPts}
            onChange={setBezierPts}
            onCommit={(pts) => {
              const serialized = `cubic_bezier(${pts[0].toFixed(3)},${pts[1].toFixed(3)},${pts[2].toFixed(3)},${pts[3].toFixed(3)})`;
              onSelectEasing(serialized);
            }}
          />
        </div>

        <div className="space-y-1.5">
          <span className="block text-[11px] font-medium text-[#a1a1aa]">Curve Presets</span>
          <div className="grid grid-cols-2 gap-2">
            {EASING_PRESETS.map((preset) => {
              const selected = normalizedEasing === preset.id;
              return (
                <PreviewGridCard
                  key={preset.id}
                  label={preset.label}
                  selected={selected}
                  onHoverChange={(h) => setHoveredId(h ? preset.id : null)}
                  onPress={() => {
                    if (preset.cubic) setBezierPts(preset.cubic);
                    onSelectEasing(preset.id);
                  }}
                  preview={
                    <CurvePreviewSvg
                      preset={preset}
                      hovered={hoveredId === preset.id}
                      selected={selected}
                    />
                  }
                />
              );
            })}
          </div>
        </div>
      </PanelContent>
    </div>
  );
}
