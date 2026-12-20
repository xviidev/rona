import { Switch as BaseSwitch } from "@base-ui/react/switch";
import { LabeledRow } from "@/components/ui/input";
import { cn } from "@/lib/utils";

/**
 * Widget toggle switch Rona berbasis `@base-ui/react/switch` — port 1:1 dari `toggle_switch()` di `input.rs`:
 * - Track `34×18px`, radius `4px` (`RADIUS_SM`), off `#2a2a34` (hover `#22222a`), on `#4f46e5`
 * - Knob `12×12px`, radius `3px`, transisi geser halus 140ms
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
    <BaseSwitch.Root
      checked={checked}
      onCheckedChange={onCheckedChange}
      disabled={disabled}
      aria-label={ariaLabel}
      className={cn(
        "relative inline-flex h-[18px] w-[34px] shrink-0 cursor-pointer items-center rounded-[4px] border border-[#202026] bg-[#2a2a34] p-[2px] transition-colors duration-150 hover:bg-[#22222a] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[#4f46e5] disabled:cursor-not-allowed disabled:opacity-40 data-[checked]:border-[#4f46e5] data-[checked]:bg-[#4f46e5]",
        className
      )}
    >
      <BaseSwitch.Thumb className="block h-3 w-3 rounded-[3px] bg-[#d4d4d8] transition-transform duration-150 ease-out data-[checked]:translate-x-[16px] data-[checked]:bg-white" />
    </BaseSwitch.Root>
  );
}

/** Baris toggle switch berlabel standar `26px` (`switch_row` di `input.rs`). */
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
