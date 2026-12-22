import { Switch as AriaSwitch } from "react-aria-components";
import { LabeledRow } from "@/components/ui/input";
import { cn } from "@/lib/utils";

/**
 * Widget toggle switch Rona berbasis `react-aria-components` — monokrom memanjang ala egui:
 * - Track memanjang `36×17px`, radius `4px`, hairline border `#2a2a32`, on `#f4f4f5`
 * - Knob persegi memanjang `14×11px`, radius `2.5px`, transisi geser halus 140ms
 */
export interface RonaSwitchProps {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  disabled?: boolean;
  ariaLabel?: string;
  className?: string;
}

export function RonaSwitch({
  checked,
  onCheckedChange,
  disabled = false,
  ariaLabel,
  className,
}: RonaSwitchProps) {
  return (
    <AriaSwitch
      isSelected={checked}
      onChange={onCheckedChange}
      isDisabled={disabled}
      aria-label={ariaLabel}
      className={cn(
        "group inline-flex shrink-0 cursor-pointer items-center outline-none select-none data-[disabled]:cursor-not-allowed data-[disabled]:opacity-35",
        className
      )}
    >
      <span className="relative inline-flex h-[18px] w-[34px] items-center rounded-[4px] border border-[#2a2a32] bg-[#18181d] p-[2px] transition-colors duration-150 group-data-[hovered]:border-[#3f3f49] group-data-[focus-visible]:ring-1 group-data-[focus-visible]:ring-white/40 group-data-[selected]:border-[#f4f4f5] group-data-[selected]:bg-[#f4f4f5]">
        <span className="block h-[12px] w-[12px] rounded-[3px] bg-[#8a8a93] transition-transform duration-150 ease-out group-data-[selected]:translate-x-[16px] group-data-[selected]:bg-[#09090b]" />
      </span>
    </AriaSwitch>
  );
}

/** Baris toggle switch berlabel standar `26px`. */
export function SwitchRow({
  label,
  checked,
  onCheckedChange,
  disabled = false,
  className,
}: {
  label: string;
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  disabled?: boolean;
  className?: string;
}) {
  return (
    <LabeledRow label={label} className={className}>
      <RonaSwitch
        checked={checked}
        onCheckedChange={onCheckedChange}
        disabled={disabled}
        ariaLabel={label}
      />
    </LabeledRow>
  );
}
