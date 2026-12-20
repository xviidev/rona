import { Slider as BaseSlider } from "@base-ui/react/slider";
import { DragNumberInput } from "@/components/ui/input";
import { cn } from "@/lib/utils";

/**
 * Slider Rona berbasis `@base-ui/react/slider` yang menyamai tampilan egui `Slider`:
 * - Rail tinggi `3px` (`#2a2a34`) dengan trailing fill `#4f46e5`
 * - Thumb bulat halus `12px` (`#fafafa` + ring border `#383845`, membesar tipis saat hover/drag)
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
    <BaseSlider.Root
      value={clamped}
      min={min}
      max={max}
      step={step}
      disabled={disabled}
      onValueChange={(next) => {
        const v = Array.isArray(next) ? next[0] : next;
        if (typeof v === "number" && Number.isFinite(v)) {
          onChange(v);
        }
      }}
      onValueCommitted={(next) => {
        if (!onCommit) return;
        const v = Array.isArray(next) ? next[0] : next;
        if (typeof v === "number" && Number.isFinite(v)) {
          onCommit(v);
        }
      }}
      className={cn("w-full touch-none select-none", disabled && "opacity-45", className)}
    >
      <BaseSlider.Control className="flex h-4 w-full cursor-pointer items-center">
        <BaseSlider.Track className="relative h-[3px] w-full rounded-full bg-[#2a2a34]">
          <BaseSlider.Indicator className="rounded-full bg-[#4f46e5]" />
          <BaseSlider.Thumb className="h-3 w-3 rounded-full border border-[#383845] bg-[#fafafa] shadow-sm transition-transform duration-100 hover:scale-110 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#4f46e5]/60 data-[dragging]:scale-115 data-[dragging]:border-[#4f46e5]" />
        </BaseSlider.Track>
      </BaseSlider.Control>
    </BaseSlider.Root>
  );
}

/**
 * Slider penuh selebar kontainer — port 1:1 dari `stacked_slider_row()` di `crates/rona-app/src/components/slider.rs`:
 * - Baris atas: label `11.5px` `#8a8a93` di kiri + nilai scrubbable (`DragNumberInput`) di kanan
 * - Baris bawah: slider penuh selebar kontainer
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
        <span className="truncate text-[11.5px] text-[#8a8a93]">{label}</span>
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
          className="h-[20px] min-w-[44px] rounded-[4px] border border-[#202026] bg-[#16161a] px-1.5 text-right text-[11px]"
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
