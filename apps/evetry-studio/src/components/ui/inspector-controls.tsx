import { ChevronLeftIcon, ChevronRightIcon, KeyframeIcon, UndoIcon } from "@/components/icons";
import { IconButton } from "@/components/ui/button";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { RonaSlider } from "./slider";
import { cn } from "@/lib/utils";

/**
 * Baris kontrol 2-kolom standar Inspector ala `rona-app`:
 * label rata kiri di warna muted, kontrol rata kanan dengan jarak lega.
 */
export function InspectorRow({
  label,
  children,
  className,
}: {
  label: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex min-h-[30px] items-center justify-between gap-3", className)}>
      <span className="truncate text-[12px] font-normal text-[#a1a1aa]">{label}</span>
      <div className="flex shrink-0 items-center justify-end">{children}</div>
    </div>
  );
}

/**
 * Tombol `Reset` halus di kanan header section (persis `rona-app`).
 */
export function SectionResetButton({
  onClick,
  disabled = false,
  label = "Reset",
}: {
  onClick: () => void;
  disabled?: boolean;
  label?: string;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      title={label}
      className={cn(
        "inline-flex h-[22px] items-center gap-1 rounded-[5px] border border-[#26262e] bg-[#16161a] px-2 text-[10.5px] font-normal transition-colors",
        disabled
          ? "cursor-not-allowed text-[#52525b] opacity-50"
          : "cursor-pointer text-[#a1a1aa] hover:border-[#383845] hover:bg-[#1f1f26] hover:text-[#fafafa]"
      )}
    >
      <UndoIcon size={11} strokeWidth={1.8} />
      <span>{label}</span>
    </button>
  );
}

/**
 * Pill pemilih warna ala `rona-app`: `[ #FBBF24  [■] ]`.
 * Menampilkan input hex monospace + swatch warna rounded yang membuka native color picker.
 */
export function ColorPill({
  value,
  onChange,
  disabled = false,
  className,
}: {
  value: string;
  onChange: (hex: string) => void;
  disabled?: boolean;
  className?: string;
}) {
  const normalized = (value || "#FFFFFF").trim();
  const [draft, setDraft] = useState(normalized.toUpperCase());
  const colorInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setDraft(normalized.toUpperCase());
  }, [normalized]);

  const hex6 = /^#[0-9a-fA-F]{6,8}$/.test(normalized)
    ? normalized.slice(0, 7)
    : "#ffffff";

  const commitDraft = (raw: string) => {
    const clean = raw.trim();
    const withHash = clean.startsWith("#") ? clean : `#${clean}`;
    if (/^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(withHash)) {
      onChange(withHash.toUpperCase());
    } else {
      setDraft(normalized.toUpperCase());
    }
  };

  return (
    <div
      className={cn(
        "inline-flex h-[30px] items-center gap-2 rounded-[7px] border border-[#26262e] bg-[#141418] pl-2.5 pr-1.5 transition-colors focus-within:border-[#3f3f4a]",
        disabled && "pointer-events-none opacity-45",
        className
      )}
    >
      <input
        type="text"
        value={draft}
        disabled={disabled}
        spellCheck={false}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => commitDraft(draft)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            commitDraft(draft);
            (e.target as HTMLInputElement).blur();
          } else if (e.key === "Escape") {
            setDraft(normalized.toUpperCase());
            (e.target as HTMLInputElement).blur();
          }
        }}
        className="w-[68px] bg-transparent font-mono text-[11.5px] font-medium tracking-wide text-[#fafafa] focus:outline-none"
      />
      <button
        type="button"
        disabled={disabled}
        onClick={() => colorInputRef.current?.click()}
        title="Pilih warna"
        className="relative h-[20px] w-[30px] shrink-0 cursor-pointer rounded-[4px] border border-white/15 shadow-inner transition-transform active:scale-95"
        style={{ backgroundColor: hex6 }}
      >
        <input
          ref={colorInputRef}
          type="color"
          value={hex6}
          disabled={disabled}
          onChange={(e) => onChange(e.target.value.toUpperCase())}
          className="pointer-events-none absolute inset-0 h-full w-full opacity-0"
          tabIndex={-1}
        />
      </button>
    </div>
  );
}

/**
 * Kontrol segmen penuh ala `rona-app` (`Kotak | Per Baris`, `Luar | Tengah | Dalam`).
 */
export function SegmentedControl<T extends string>({
  value,
  options,
  onChange,
  disabled = false,
  className,
}: {
  value: T;
  options: Array<{ value: T; label: string; disabled?: boolean }>;
  onChange: (value: T) => void;
  disabled?: boolean;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "grid w-full gap-1 rounded-[8px] border border-[#23232b] bg-[#141418] p-[3px]",
        disabled && "opacity-45",
        className
      )}
      style={{ gridTemplateColumns: `repeat(${options.length}, minmax(0, 1fr))` }}
    >
      {options.map((opt) => {
        const isActive = value === opt.value;
        const isDisabled = disabled || Boolean(opt.disabled);
        return (
          <button
            key={opt.value}
            type="button"
            disabled={isDisabled}
            onClick={() => !isDisabled && onChange(opt.value)}
            className={cn(
              "h-[26px] rounded-[5px] px-2 text-[11.5px] font-medium transition-all",
              isDisabled
                ? "cursor-not-allowed text-[#52525b]"
                : isActive
                  ? "cursor-pointer border border-[#3a3a46] bg-[#25252e] text-[#fafafa] shadow-xs"
                  : "cursor-pointer border border-transparent text-[#8a8a93] hover:text-[#e4e4e7]"
            )}
          >
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

/**
 * Input angka dengan badge satuan di kanan ala `rona-app`: `[   16   | px ]`.
 * Mendukung ketik langsung, arrow up/down, dan drag-scrub horizontal pada badge satuan.
 */
export function UnitNumberInput({
  value,
  unit = "px",
  min,
  max,
  step = 1,
  precision = 0,
  disabled = false,
  onChange,
  className,
}: {
  value: number;
  unit?: string;
  min?: number;
  max?: number;
  step?: number;
  precision?: number;
  disabled?: boolean;
  onChange: (next: number) => void;
  className?: string;
}) {
  const safeValue = Number.isFinite(value) ? value : 0;
  const formatted = precision > 0 ? safeValue.toFixed(precision) : String(Math.round(safeValue));
  const [draft, setDraft] = useState(formatted);
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    if (!editing) {
      setDraft(formatted);
    }
  }, [formatted, editing]);

  const clampVal = (n: number) => {
    let out = n;
    if (min !== undefined) out = Math.max(min, out);
    if (max !== undefined) out = Math.min(max, out);
    return precision > 0 ? Number(out.toFixed(precision)) : Math.round(out);
  };

  const commit = (raw: string) => {
    const parsed = parseFloat(raw.replace(",", "."));
    if (Number.isFinite(parsed)) {
      onChange(clampVal(parsed));
    } else {
      setDraft(formatted);
    }
  };

  const handleScrubStart = (e: React.PointerEvent<HTMLSpanElement>) => {
    if (disabled) return;
    e.preventDefault();
    const startX = e.clientX;
    const startVal = safeValue;
    const onMove = (ev: PointerEvent) => {
      const dx = ev.clientX - startX;
      const mult = ev.shiftKey ? step * 5 : step;
      onChange(clampVal(startVal + Math.round(dx / 3) * mult));
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  return (
    <div
      className={cn(
        "inline-flex h-[30px] w-[112px] items-stretch overflow-hidden rounded-[7px] border border-[#26262e] bg-[#141418] transition-colors focus-within:border-[#3f3f4a]",
        disabled && "pointer-events-none opacity-45",
        className
      )}
    >
      <input
        type="text"
        inputMode="decimal"
        value={draft}
        disabled={disabled}
        onFocus={() => setEditing(true)}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => {
          setEditing(false);
          commit(draft);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            setEditing(false);
            commit(draft);
            (e.target as HTMLInputElement).blur();
          } else if (e.key === "Escape") {
            setEditing(false);
            setDraft(formatted);
            (e.target as HTMLInputElement).blur();
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            onChange(clampVal(safeValue + (e.shiftKey ? step * 10 : step)));
          } else if (e.key === "ArrowDown") {
            e.preventDefault();
            onChange(clampVal(safeValue - (e.shiftKey ? step * 10 : step)));
          }
        }}
        className="min-w-0 flex-1 bg-transparent px-2 text-center font-mono text-[12px] text-[#fafafa] focus:outline-none"
      />
      {unit && (
        <span
          onPointerDown={handleScrubStart}
          title="Geser kiri/kanan untuk mengubah nilai"
          className="flex shrink-0 cursor-ew-resize items-center border-l border-[#23232b] bg-[#18181d] px-2 text-[11px] text-[#8a8a93] select-none hover:text-[#d4d4d8]"
        >
          {unit}
        </span>
      )}
    </div>
  );
}

/**
 * Slider dengan label kiri dan kotak badge nilai di kanan ala `rona-app`:
 * `Radius Sudut                [ 12 px ]`
 * `━━━━━━○──────────────────────────────`
 */
export function SliderWithBadge({
  label,
  value,
  min,
  max,
  step = 1,
  unit = "px",
  precision = 0,
  disabled = false,
  onChange,
  className,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  precision?: number;
  disabled?: boolean;
  onChange: (next: number) => void;
  className?: string;
}) {
  const safeVal = Number.isFinite(value) ? value : min;
  const display = precision > 0 ? safeVal.toFixed(precision) : String(Math.round(safeVal));

  return (
    <div className={cn("space-y-2 py-0.5", disabled && "pointer-events-none opacity-45", className)}>
      <div className="flex items-center justify-between gap-2">
        <span className="truncate text-[12px] font-normal text-[#a1a1aa]">{label}</span>
        <span className="inline-flex h-[26px] min-w-[58px] items-center justify-center rounded-[6px] border border-[#26262e] bg-[#141418] px-2 font-mono text-[11.5px] text-[#fafafa]">
          {unit ? `${display} ${unit}` : display}
        </span>
      </div>
      <RonaSlider
        value={safeVal}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        onChange={onChange}
      />
    </div>
  );
}

export interface KeyframeStepperProps {
  active: boolean;
  hasTrack?: boolean;
  hasPrev?: boolean;
  hasNext?: boolean;
  disabled?: boolean;
  title?: string;
  onPrev?: () => void;
  onToggle: () => void;
  onNext?: () => void;
}

/** Unified Prev / Diamond / Next keyframe stepper shared by Transform, Color, and Morph panes. */
export function KeyframeStepper({
  active,
  hasTrack = false,
  hasPrev = false,
  hasNext = false,
  disabled = false,
  title,
  onPrev,
  onToggle,
  onNext,
}: KeyframeStepperProps) {
  return (
    <div className="flex shrink-0 items-center gap-0.5">
      <IconButton
        size="sm"
        disabled={disabled || !hasPrev || !onPrev}
        onClick={onPrev}
        title="Previous keyframe"
        className="h-5 w-4 rounded-[4px]"
      >
        <ChevronLeftIcon size={11} strokeWidth={1.8} />
      </IconButton>
      <IconButton
        size="sm"
        disabled={disabled}
        onClick={onToggle}
        title={title ?? (active ? "Remove keyframe" : "Add keyframe")}
        className="h-5 w-5 rounded-[4px]"
      >
        <KeyframeIcon
          size={11}
          strokeWidth={1.8}
          filled={active}
          className={active ? "text-[#fafafa]" : hasTrack ? "text-[#a1a1aa]" : "text-[#71717a]"}
        />
      </IconButton>
      <IconButton
        size="sm"
        disabled={disabled || !hasNext || !onNext}
        onClick={onNext}
        title="Next keyframe"
        className="h-5 w-4 rounded-[4px]"
      >
        <ChevronRightIcon size={11} strokeWidth={1.8} />
      </IconButton>
    </div>
  );
}
