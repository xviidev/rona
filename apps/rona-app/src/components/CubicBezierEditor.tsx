import { useEffect, useRef, useState } from "react";

interface CubicBezierEditorProps {
  points: [number, number, number, number];
  onCommit: (next: [number, number, number, number]) => void;
}

const SVG_W = 204;
const SVG_H = 140;
const PAD_X = 16;
const PAD_Y = 26;
const PLOT_W = SVG_W - PAD_X * 2;
const PLOT_H = SVG_H - PAD_Y * 2;

function toSvgX(x: number): number {
  return PAD_X + x * PLOT_W;
}

function toSvgY(y: number): number {
  return PAD_Y + (1 - y) * PLOT_H;
}

function fromSvgX(px: number): number {
  return Math.max(0, Math.min(1, (px - PAD_X) / PLOT_W));
}

function fromSvgY(py: number): number {
  return Math.max(-0.6, Math.min(1.6, 1 - (py - PAD_Y) / PLOT_H));
}

function round2(v: number): number {
  return Math.round(v * 100) / 100;
}

export function CubicBezierEditor({ points, onCommit }: CubicBezierEditorProps) {
  const [local, setLocal] = useState<[number, number, number, number]>(points);
  const [dragging, setDragging] = useState<1 | 2 | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);

  useEffect(() => {
    if (!dragging) {
      setLocal(points);
    }
  }, [points[0], points[1], points[2], points[3], dragging]);

  const [x1, y1, x2, y2] = local;

  const updateFromPointer = (clientX: number, clientY: number, handle: 1 | 2) => {
    const svg = svgRef.current;
    if (!svg) return;
    const rect = svg.getBoundingClientRect();
    const sx = ((clientX - rect.left) / rect.width) * SVG_W;
    const sy = ((clientY - rect.top) / rect.height) * SVG_H;
    const nx = round2(fromSvgX(sx));
    const ny = round2(fromSvgY(sy));
    setLocal((prev) =>
      handle === 1 ? [nx, ny, prev[2], prev[3]] : [prev[0], prev[1], nx, ny]
    );
  };

  const handlePointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    if (!dragging) return;
    updateFromPointer(e.clientX, e.clientY, dragging);
  };

  const handlePointerUp = () => {
    if (!dragging) return;
    setDragging(null);
    onCommit(local);
  };

  const p0x = toSvgX(0);
  const p0y = toSvgY(0);
  const p3x = toSvgX(1);
  const p3y = toSvgY(1);
  const c1x = toSvgX(x1);
  const c1y = toSvgY(y1);
  const c2x = toSvgX(x2);
  const c2y = toSvgY(y2);

  const commitIdx = (idx: 0 | 1 | 2 | 3, val: number) => {
    if (!Number.isFinite(val)) return;
    const clamped =
      idx === 0 || idx === 2
        ? Math.max(0, Math.min(1, val))
        : Math.max(-1.5, Math.min(2.5, val));
    const next: [number, number, number, number] = [...local] as [number, number, number, number];
    next[idx] = round2(clamped);
    setLocal(next);
    onCommit(next);
  };

  return (
    <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-950/90 p-2">
      <div className="flex items-center justify-between text-[10px] text-zinc-400">
        <span className="font-medium text-zinc-300">Editor Kurva CubicBezier</span>
        <span className="mono text-[9.5px] text-indigo-300">
          ({x1.toFixed(2)}, {y1.toFixed(2)}, {x2.toFixed(2)}, {y2.toFixed(2)})
        </span>
      </div>

      <svg
        ref={svgRef}
        viewBox={`0 0 ${SVG_W} ${SVG_H}`}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        className="w-full touch-none select-none rounded border border-zinc-800/80 bg-zinc-900/70"
      >
        {/* Plot box [0..1]x[0..1] */}
        <rect
          x={PAD_X}
          y={PAD_Y}
          width={PLOT_W}
          height={PLOT_H}
          fill="none"
          stroke="#27272a"
          strokeWidth="1"
        />
        {[0.25, 0.5, 0.75].map((g) => (
          <g key={g}>
            <line
              x1={toSvgX(g)}
              y1={PAD_Y}
              x2={toSvgX(g)}
              y2={PAD_Y + PLOT_H}
              stroke="#27272a"
              strokeWidth="0.75"
              strokeDasharray="2 2"
            />
            <line
              x1={PAD_X}
              y1={toSvgY(g)}
              x2={PAD_X + PLOT_W}
              y2={toSvgY(g)}
              stroke="#27272a"
              strokeWidth="0.75"
              strokeDasharray="2 2"
            />
          </g>
        ))}

        {/* Linear diagonal guide */}
        <line
          x1={p0x}
          y1={p0y}
          x2={p3x}
          y2={p3y}
          stroke="#3f3f46"
          strokeWidth="1"
          strokeDasharray="3 3"
        />

        {/* Handle stems */}
        <line x1={p0x} y1={p0y} x2={c1x} y2={c1y} stroke="#818cf8" strokeWidth="1.2" strokeOpacity="0.8" />
        <line x1={p3x} y1={p3y} x2={c2x} y2={c2y} stroke="#34d399" strokeWidth="1.2" strokeOpacity="0.8" />

        {/* Cubic Bezier curve */}
        <path
          d={`M ${p0x} ${p0y} C ${c1x} ${c1y}, ${c2x} ${c2y}, ${p3x} ${p3y}`}
          fill="none"
          stroke="#e4e4e7"
          strokeWidth="2.2"
          strokeLinecap="round"
        />

        {/* Endpoints */}
        <circle cx={p0x} cy={p0y} r="3" fill="#71717a" />
        <circle cx={p3x} cy={p3y} r="3" fill="#71717a" />

        {/* Draggable Handle P1 */}
        <circle
          cx={c1x}
          cy={c1y}
          r={dragging === 1 ? 6 : 5}
          fill="#6366f1"
          stroke="#ffffff"
          strokeWidth="1.5"
          className="cursor-grab active:cursor-grabbing"
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            setDragging(1);
            updateFromPointer(e.clientX, e.clientY, 1);
          }}
        />

        {/* Draggable Handle P2 */}
        <circle
          cx={c2x}
          cy={c2y}
          r={dragging === 2 ? 6 : 5}
          fill="#10b981"
          stroke="#ffffff"
          strokeWidth="1.5"
          className="cursor-grab active:cursor-grabbing"
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            setDragging(2);
            updateFromPointer(e.clientX, e.clientY, 2);
          }}
        />
      </svg>

      {/* Numeric inputs for P1 & P2 */}
      <div className="grid grid-cols-4 gap-1">
        {(
          [
            { idx: 0 as const, label: "X1", val: x1, color: "text-indigo-300" },
            { idx: 1 as const, label: "Y1", val: y1, color: "text-indigo-300" },
            { idx: 2 as const, label: "X2", val: x2, color: "text-emerald-300" },
            { idx: 3 as const, label: "Y2", val: y2, color: "text-emerald-300" },
          ] as const
        ).map((item) => (
          <label key={item.label} className="space-y-0.5">
            <span className={`block text-center text-[9px] font-medium ${item.color}`}>
              {item.label}
            </span>
            <input
              type="number"
              step={0.05}
              value={item.val}
              onChange={(e) => commitIdx(item.idx, Number(e.target.value))}
              className="mono h-6 w-full rounded border border-zinc-800 bg-zinc-900 px-1 text-center text-[10px] text-zinc-100 focus:border-indigo-500 focus:outline-none"
            />
          </label>
        ))}
      </div>
    </div>
  );
}
