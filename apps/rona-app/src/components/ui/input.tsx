import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { Input as AriaInput } from "react-aria-components";
import { cn } from "@/lib/utils";

/**
 * Input teks dasar Rona berbasis `react-aria-components` yang menyamai tema `theme.rs`:
 * `INPUT (#16161a)` + `BORDER (#202026)` + `RADIUS_SM (4px)` + fokus `#f4f4f5`.
 */
export function Input({ className, ...props }: ComponentProps<typeof AriaInput>) {
  return (
    <AriaInput
      className={cn(
        "h-6 w-full rounded-[4px] border border-[#23232a] bg-[#141418] px-2 text-[11.5px] text-[#fafafa] placeholder:text-[#52525b] transition-colors hover:border-[#32323b] focus:border-[#f4f4f5] focus:outline-none disabled:cursor-not-allowed disabled:opacity-45",
        className
      )}
      {...props}
    />
  );
}

/**
 * Baris properti standar terpusat vertikal (`labeled_row` di `input.rs`):
 * tinggi `26px`, label `11.5px #8a8a93` di kiri, kontrol rata kanan.
 */
export function LabeledRow({
  label,
  children,
  className,
}: {
  label: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex h-[26px] w-full items-center justify-between gap-2", className)}>
      <span className="min-w-0 truncate text-[11.5px] text-[#8a8a93]">{label}</span>
      <div className="flex shrink-0 items-center justify-end gap-1">{children}</div>
    </div>
  );
}

// ============================================================================
// DRAG NUMBER INPUT (port 1:1 perilaku egui::DragValue)
// ============================================================================

export interface DragNumberInputProps {
  value: number;
  min?: number;
  max?: number;
  step?: number;
  speed?: number;
  decimals?: number;
  suffix?: string;
  disabled?: boolean;
  onChange: (value: number) => void;
  onCommit?: (value: number) => void;
  className?: string;
}

function clampAndRound(v: number, min?: number, max?: number, decimals = 0): number {
  let out = v;
  if (min !== undefined) out = Math.max(min, out);
  if (max !== undefined) out = Math.min(max, out);
  const factor = Math.pow(10, decimals);
  return Math.round(out * factor) / factor;
}

/**
 * Input angka scrubbable persis `egui::DragValue`:
 * - Drag horizontal (`ew-resize`) untuk mengubah angka secara halus (tahan Shift untuk presisi 0.2×)
 * - Klik tanpa drag untuk mengetik angka langsung, Enter / blur untuk commit, Esc untuk batal
 */
export function DragNumberInput({
  value,
  min,
  max,
  step = 1,
  speed,
  decimals = 0,
  suffix = "",
  disabled = false,
  onChange,
  onCommit,
  className,
}: DragNumberInputProps) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  const dragRef = useRef<{
    active: boolean;
    moved: boolean;
    startX: number;
    startVal: number;
    lastVal: number;
  }>({ active: false, moved: false, startX: 0, startVal: 0, lastVal: 0 });

  useEffect(() => {
    if (editing) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [editing]);

  const formatted = `${Number.isFinite(value) ? value.toFixed(decimals) : "0"}${suffix}`;
  const effectiveSpeed = speed ?? step;

  const commitDraft = () => {
    setEditing(false);
    const cleaned = draft.replace(suffix, "").trim().replace(",", ".");
    const parsed = Number.parseFloat(cleaned);
    if (Number.isFinite(parsed)) {
      const next = clampAndRound(parsed, min, max, decimals);
      onChange(next);
      onCommit?.(next);
    }
  };

  if (editing) {
    return (
      <input
        ref={inputRef}
        type="text"
        inputMode="decimal"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commitDraft}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            commitDraft();
          } else if (e.key === "Escape") {
            e.preventDefault();
            setEditing(false);
          }
        }}
        className={cn(
          "mono h-full w-full bg-[#25252e] px-1.5 text-center text-[11.5px] text-[#fafafa] focus:outline-none",
          className
        )}
      />
    );
  }

  return (
    <div
      role="spinbutton"
      tabIndex={disabled ? -1 : 0}
      aria-valuenow={value}
      aria-valuemin={min}
      aria-valuemax={max}
      onKeyDown={(e) => {
        if (disabled) return;
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          setDraft(Number.isFinite(value) ? value.toFixed(decimals) : "0");
          setEditing(true);
        } else if (e.key === "ArrowUp" || e.key === "ArrowRight") {
          e.preventDefault();
          const next = clampAndRound(value + step, min, max, decimals);
          onChange(next);
          onCommit?.(next);
        } else if (e.key === "ArrowDown" || e.key === "ArrowLeft") {
          e.preventDefault();
          const next = clampAndRound(value - step, min, max, decimals);
          onChange(next);
          onCommit?.(next);
        }
      }}
      onPointerDown={(e) => {
        if (disabled || e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        dragRef.current = {
          active: true,
          moved: false,
          startX: e.clientX,
          startVal: value,
          lastVal: value,
        };
      }}
      onPointerMove={(e) => {
        const d = dragRef.current;
        if (!d.active) return;
        const dx = e.clientX - d.startX;
        if (!d.moved && Math.abs(dx) < 3) return;
        d.moved = true;
        const mult = e.shiftKey ? 0.2 : 1;
        const next = clampAndRound(d.startVal + dx * effectiveSpeed * 0.5 * mult, min, max, decimals);
        if (next !== d.lastVal) {
          d.lastVal = next;
          onChange(next);
        }
      }}
      onPointerUp={(e) => {
        const d = dragRef.current;
        if (!d.active) return;
        d.active = false;
        if (e.currentTarget.hasPointerCapture(e.pointerId)) {
          e.currentTarget.releasePointerCapture(e.pointerId);
        }
        if (d.moved) {
          onCommit?.(d.lastVal);
        } else {
          setDraft(Number.isFinite(value) ? value.toFixed(decimals) : "0");
          setEditing(true);
        }
      }}
      className={cn(
        "mono inline-flex h-full cursor-ew-resize items-center justify-center px-1.5 text-[11.5px] text-[#fafafa] transition-colors hover:bg-[#1e1e24] focus-visible:bg-[#25252e] focus-visible:outline-none select-none",
        disabled && "pointer-events-none opacity-45",
        className
      )}
    >
      {formatted}
    </div>
  );
}

// ============================================================================
// KEYFRAME CONTROLS (`‹ ◇ ›` — port 1:1 dari keyframe_controls di input.rs)
// ============================================================================

export interface KeyframeRowState {
  hasPrev: boolean;
  hasActive: boolean;
  hasNext: boolean;
}

export function KeyframeControls({
  state,
  onPrev,
  onToggle,
  onNext,
}: {
  state: KeyframeRowState;
  onPrev?: () => void;
  onToggle: () => void;
  onNext?: () => void;
}) {
  return (
    <div className="inline-flex items-center gap-[1px]">
      <button
        type="button"
        disabled={!state.hasPrev}
        onClick={onPrev}
        title="Keyframe sebelumnya"
        className={cn(
          "inline-flex h-[22px] w-[14px] items-center justify-center text-[13px] transition-colors",
          state.hasPrev
            ? "cursor-pointer text-[#8a8a93] hover:text-[#fafafa]"
            : "cursor-default text-[#52525b]/50"
        )}
      >
        ‹
      </button>
      <button
        type="button"
        onClick={onToggle}
        title={state.hasActive ? "Hapus keyframe properti ini" : "Tambah keyframe properti ini"}
        className={cn(
          "inline-flex h-[22px] w-[18px] cursor-pointer items-center justify-center transition-colors",
          state.hasActive ? "text-[#fbbf24]" : "text-[#8a8a93] hover:text-[#fbbf24]"
        )}
      >
        <svg width="11" height="11" viewBox="0 0 12 12" aria-hidden="true">
          <polygon
            points="6,1 11,6 6,11 1,6"
            fill={state.hasActive ? "currentColor" : "none"}
            stroke="currentColor"
            strokeWidth="1.4"
          />
        </svg>
      </button>
      <button
        type="button"
        disabled={!state.hasNext}
        onClick={onNext}
        title="Keyframe berikutnya"
        className={cn(
          "inline-flex h-[22px] w-[14px] items-center justify-center text-[13px] transition-colors",
          state.hasNext
            ? "cursor-pointer text-[#8a8a93] hover:text-[#fafafa]"
            : "cursor-default text-[#52525b]/50"
        )}
      >
        ›
      </button>
    </div>
  );
}

// ============================================================================
// COMPACT NUMBER ROW (port 1:1 dari compact_number_row & keyframed_number_row)
// ============================================================================

export interface CompactNumberRowProps {
  label: string;
  value: number;
  min?: number;
  max?: number;
  step?: number;
  speed?: number;
  decimals?: number;
  unit?: string;
  unitPlacement?: "start" | "end";
  disabled?: boolean;
  keyframe?: KeyframeRowState;
  onKeyframePrev?: () => void;
  onKeyframeToggle?: () => void;
  onKeyframeNext?: () => void;
  onChange: (value: number) => void;
  onCommit?: (value: number) => void;
  className?: string;
}

export function CompactNumberRow({
  label,
  value,
  min,
  max,
  step = 1,
  speed,
  decimals = 0,
  unit = "",
  unitPlacement = "end",
  disabled = false,
  keyframe,
  onKeyframePrev,
  onKeyframeToggle,
  onKeyframeNext,
  onChange,
  onCommit,
  className,
}: CompactNumberRowProps) {
  const hasUnit = unit.length > 0;
  const numW = keyframe ? (hasUnit ? 54 : 76) : hasUnit ? 64 : 86;

  return (
    <LabeledRow label={label} className={className}>
      {/* Pil angka + badge satuan (`24px`, `INPUT` + `BORDER` + `RADIUS_SM`) */}
      <div className="inline-flex h-6 items-stretch overflow-hidden rounded-[4px] border border-[#23232a] bg-[#141418]">
        {hasUnit && unitPlacement === "start" && (
          <span className="inline-flex w-[22px] shrink-0 items-center justify-center border-r border-[#23232a] bg-[#18181c] text-[10.5px] text-[#8a8a93]">
            {unit}
          </span>
        )}
        <div style={{ width: numW }} className="h-full shrink-0">
          <DragNumberInput
            value={value}
            min={min}
            max={max}
            step={step}
            speed={speed}
            decimals={decimals}
            disabled={disabled}
            onChange={onChange}
            onCommit={onCommit}
            className="w-full"
          />
        </div>
        {hasUnit && unitPlacement === "end" && (
          <span className="inline-flex w-[22px] shrink-0 items-center justify-center border-l border-[#23232a] bg-[#18181c] text-[10.5px] text-[#8a8a93]">
            {unit}
          </span>
        )}
      </div>

      {/* Kontrol keyframe `‹ ◇ ›` paling kanan bila diaktifkan */}
      {keyframe && onKeyframeToggle && (
        <div className="ml-1">
          <KeyframeControls
            state={keyframe}
            onPrev={onKeyframePrev}
            onToggle={onKeyframeToggle}
            onNext={onKeyframeNext}
          />
        </div>
      )}
    </LabeledRow>
  );
}

// ============================================================================
// SEGMENTED GROUP (port 1:1 dari segmented_group di input.rs)
// ============================================================================

export interface SegmentedOption<T extends string | number> {
  value: T;
  label?: string;
  icon?: ReactNode;
  title?: string;
}

/**
 * Kontainer segmented control tunggal (`segmented_group` di `input.rs`):
 * - Track luar: tinggi `28px`, `INPUT (#16161a)`, border `1px #202026`, radius `4px`, padding `3px`, gap `2px`
 * - Item aktif: `CONTROL_BG (#2a2a34)` + border `1px #383845` + teks `#fafafa`
 * - Item non-aktif: transparan `#8a8a93`, hover `#22222a` `#d4d4d8`
 */
export function SegmentedGroup<T extends string | number>({
  label,
  value,
  options,
  disabled = false,
  onChange,
  className,
}: {
  label?: string;
  value: T;
  options: SegmentedOption<T>[];
  disabled?: boolean;
  onChange: (value: T) => void;
  className?: string;
}) {
  return (
    <div className={cn("space-y-1.5", className)}>
      {label && <div className="text-[11.5px] text-[#8a8a93]">{label}</div>}
      <div
        role="radiogroup"
        style={{ gridTemplateColumns: `repeat(${options.length}, minmax(0, 1fr))` }}
        className="grid h-7 w-full gap-[2px] rounded-[4px] border border-[#23232a] bg-[#141418] p-[3px]"
      >
        {options.map((opt) => {
          const active = opt.value === value;
          return (
            <button
              key={String(opt.value)}
              type="button"
              role="radio"
              aria-checked={active}
              title={opt.title ?? opt.label}
              disabled={disabled}
              onClick={() => onChange(opt.value)}
              className={cn(
                "inline-flex h-full cursor-pointer items-center justify-center gap-[5px] rounded-[3px] border text-[11px] font-normal transition-colors duration-100 select-none disabled:cursor-not-allowed disabled:opacity-45",
                active
                  ? "border-[#383845] bg-[#2a2a34] text-[#fafafa]"
                  : "border-transparent bg-transparent text-[#8a8a93] hover:bg-[#22222a] hover:text-[#d4d4d8]"
              )}
            >
              {opt.icon && (
                <span className="inline-flex h-3 w-3 shrink-0 items-center justify-center">
                  {opt.icon}
                </span>
              )}
              {opt.label && <span className="truncate">{opt.label}</span>}
            </button>
          );
        })}
      </div>
    </div>
  );
}
