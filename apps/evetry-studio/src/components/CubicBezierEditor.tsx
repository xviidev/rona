import { useCallback, useEffect, useRef, useState } from "react";

interface CubicBezierEditorProps {
  points: [number, number, number, number];
  onChange?: (points: [number, number, number, number]) => void;
  onCommit?: (points: [number, number, number, number]) => void;
}

const PAD = 18;
const W = 216;
const H = 148;
const GW = W - PAD * 2;
const GH = H - PAD * 2;

const toSvgX = (x: number) => PAD + Math.max(0, Math.min(1, x)) * GW;
const toSvgY = (y: number) => PAD + (1 - Math.max(-0.4, Math.min(1.4, y))) * GH;

export function CubicBezierEditor({ points, onChange, onCommit }: CubicBezierEditorProps) {
  const svgRef = useRef<SVGSVGElement | null>(null);
  const [dragging, setDragging] = useState<1 | 2 | null>(null);
  const [localPts, setLocalPts] = useState<[number, number, number, number]>(points);

  useEffect(() => {
    if (!dragging) setLocalPts(points);
  }, [points, dragging]);

  const updateFromClient = useCallback(
    (clientX: number, clientY: number, handle: 1 | 2, commit: boolean) => {
      const svg = svgRef.current;
      if (!svg) return;
      const rect = svg.getBoundingClientRect();
      const sx = ((clientX - rect.left) / rect.width) * W;
      const sy = ((clientY - rect.top) / rect.height) * H;
      const nx = Math.max(0, Math.min(1, (sx - PAD) / GW));
      const ny = Math.max(-0.35, Math.min(1.35, 1 - (sy - PAD) / GH));
      const next: [number, number, number, number] =
        handle === 1
          ? [Number(nx.toFixed(3)), Number(ny.toFixed(3)), localPts[2], localPts[3]]
          : [localPts[0], localPts[1], Number(nx.toFixed(3)), Number(ny.toFixed(3))];
      setLocalPts(next);
      onChange?.(next);
      if (commit) onCommit?.(next);
    },
    [localPts, onChange, onCommit]
  );

  useEffect(() => {
    if (!dragging) return;
    const onMove = (e: PointerEvent) => updateFromClient(e.clientX, e.clientY, dragging, false);
    const onUp = (e: PointerEvent) => {
      updateFromClient(e.clientX, e.clientY, dragging, true);
      setDragging(null);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [dragging, updateFromClient]);

  const [x1, y1, x2, y2] = localPts;
  const p0x = toSvgX(0);
  const p0y = toSvgY(0);
  const p3x = toSvgX(1);
  const p3y = toSvgY(1);
  const c1x = toSvgX(x1);
  const c1y = toSvgY(y1);
  const c2x = toSvgX(x2);
  const c2y = toSvgY(y2);

  return (
    <div className="rounded-[7px] border border-[#23232a] bg-[#0e0e12] p-2">
      <svg
        ref={svgRef}
        viewBox={`0 0 ${W} ${H}`}
        className="w-full h-auto select-none touch-none"
      >
        {/* Grid tipis monokrom */}
        {[0.25, 0.5, 0.75].map((t) => (
          <g key={t}>
            <line
              x1={toSvgX(t)}
              y1={PAD}
              x2={toSvgX(t)}
              y2={H - PAD}
              stroke="#1e1e24"
              strokeWidth="1"
            />
            <line
              x1={PAD}
              y1={toSvgY(t)}
              x2={W - PAD}
              y2={toSvgY(t)}
              stroke="#1e1e24"
              strokeWidth="1"
            />
          </g>
        ))}
        {/* Frame 0..1 */}
        <rect
          x={PAD}
          y={PAD}
          width={GW}
          height={GH}
          fill="none"
          stroke="#272730"
          strokeWidth="1"
        />
        {/* Garis referensi linear */}
        <line
          x1={p0x}
          y1={p0y}
          x2={p3x}
          y2={p3y}
          stroke="#32323c"
          strokeDasharray="3 3"
          strokeWidth="1"
        />
        {/* Tangkai handle */}
        <line x1={p0x} y1={p0y} x2={c1x} y2={c1y} stroke="#71717a" strokeWidth="1.25" />
        <line x1={p3x} y1={p3y} x2={c2x} y2={c2y} stroke="#71717a" strokeWidth="1.25" />
        {/* Kurva utama */}
        <path
          d={`M ${p0x} ${p0y} C ${c1x} ${c1y}, ${c2x} ${c2y}, ${p3x} ${p3y}`}
          fill="none"
          stroke="#fafafa"
          strokeWidth="2"
          strokeLinecap="round"
        />
        {/* Titik ujung */}
        <circle cx={p0x} cy={p0y} r="2.5" fill="#71717a" />
        <circle cx={p3x} cy={p3y} r="2.5" fill="#71717a" />
        {/* Handle P1 */}
        <circle
          cx={c1x}
          cy={c1y}
          r="5"
          fill="#fafafa"
          stroke="#0e0e12"
          strokeWidth="1.75"
          className="cursor-grab active:cursor-grabbing"
          onPointerDown={(e) => {
            e.preventDefault();
            setDragging(1);
          }}
        />
        {/* Handle P2 */}
        <circle
          cx={c2x}
          cy={c2y}
          r="5"
          fill="#a1a1aa"
          stroke="#0e0e12"
          strokeWidth="1.75"
          className="cursor-grab active:cursor-grabbing"
          onPointerDown={(e) => {
            e.preventDefault();
            setDragging(2);
          }}
        />
      </svg>
      <div className="mt-1.5 flex items-center justify-between text-[10px] font-mono tabular-nums text-[#71717a]">
        <span>
          P1 ({x1.toFixed(2)}, {y1.toFixed(2)})
        </span>
        <span>
          P2 ({x2.toFixed(2)}, {y2.toFixed(2)})
        </span>
      </div>
    </div>
  );
}
