import { Slider as AriaSlider, SliderThumb, SliderTrack } from "react-aria-components";
import { DragNumberInput } from "@/components/ui/input";
import { cn } from "@/lib/utils";

/**
 * Slider Rona berbasis `react-aria-components` — monokrom minimalis ala egui:
 * - Rail ramping `2.5px` (`#26262e`) dengan fill putih `#e4e4e7`
 * - Thumb memanjang vertikal (`8×14px`, radius `4px`, inti gelap `#141418` + garis tepi putih tipis)
 */
export interface RonaSliderProps {
  value: number;
  min: number;
  max: number;
  step?: number;
  disabled?: boolean;
  onChange: (value: number) => void;
  onCommit?: (value: number) => void;
  className?: string;
}

export function RonaSlider({
  value,
  min,
  max,
  step = 1,
  disabled = false,
  onChange,
  onCommit,
  className,
}: RonaSliderProps) {
  const clamped = Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : min;

  return (
    <AriaSlider
      value={clamped}
      minValue={min}
      maxValue={max}
      step={step}
      isDisabled={disabled}
      aria-label="Slider"
      onChange={(next) => {
        const v = Array.isArray(next) ? next[0] : next;
        if (typeof v === "number" && Number.isFinite(v)) {
          onChange(v);
        }
      }}
      onChangeEnd={(next) => {
        if (!onCommit) return;
        const v = Array.isArray(next) ? next[0] : next;
        if (typeof v === "number" && Number.isFinite(v)) {
          onCommit(v);
        }
      }}
      className={cn("w-full touch-none select-none", disabled && "opacity-40", className)}
    >
      <SliderTrack className="relative flex h-4 w-full cursor-pointer items-center">
        {({ state }) => {
          const pct = Math.max(0, Math.min(100, state.getThumbPercent(0) * 100));
          return (
            <>
              <div className="h-[2.5px] w-full rounded-full bg-[#26262e]" />
              <div
                style={{ width: `${pct}%` }}
                className="pointer-events-none absolute left-0 h-[2.5px] rounded-full bg-[#e4e4e7]"
              />
              <SliderThumb className="top-1/2 h-[14px] w-[8px] rounded-[4px] border-[1.5px] border-[#e4e4e7] bg-[#141418] shadow-sm transition-all duration-100 outline-none data-[hovered]:border-white data-[hovered]:bg-[#1e1e24] data-[dragging]:scale-y-110 data-[dragging]:border-white data-[focus-visible]:ring-1 data-[focus-visible]:ring-white/40" />
            </>
          );
        }}
      </SliderTrack>
    </AriaSlider>
  );
}

/**
 * Slider penuh selebar kontainer dengan label & angka scrubbable.
 */
export interface StackedSliderRowProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  speed?: number;
  suffix?: string;
  decimals?: number;
  disabled?: boolean;
  onChange: (value: number) => void;
  onCommit?: (value: number) => void;
  className?: string;
}

export function StackedSliderRow({
  label,
  value,
  min,
  max,
  step = 1,
  speed,
  suffix = "",
  decimals = 0,
  disabled = false,
  onChange,
  onCommit,
  className,
}: StackedSliderRowProps) {
  return (
    <div className={cn("space-y-[3px]", className)}>
      <div className="flex items-center justify-between gap-2">
        <span className="truncate text-[11.5px] text-[#7e7e88]">{label}</span>
        <DragNumberInput
          value={value}
          min={min}
          max={max}
          step={step}
          speed={speed ?? step}
          suffix={suffix}
          decimals={decimals}
          disabled={disabled}
          onChange={onChange}
          onCommit={onCommit}
          className="h-[22px] min-w-[52px] rounded-[4px] border border-[#23232a] bg-[#141418] px-2 text-right text-[11px]"
        />
      </div>
      <RonaSlider
        value={value}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        onChange={onChange}
        onCommit={onCommit}
      />
    </div>
  );
}
