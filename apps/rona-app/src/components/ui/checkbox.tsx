import { Checkbox as AriaCheckbox } from "react-aria-components";
import { cn } from "@/lib/utils";

/**
 * Checkbox Rona berbasis `react-aria-components` dengan estetika monokrom minimalis.
 */
export interface RonaCheckboxProps {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  label?: string;
  disabled?: boolean;
  className?: string;
}

export function RonaCheckbox({
  checked,
  onCheckedChange,
  label,
  disabled = false,
  className,
}: RonaCheckboxProps) {
  return (
    <AriaCheckbox
      isSelected={checked}
      onChange={onCheckedChange}
      isDisabled={disabled}
      className={cn(
        "group inline-flex cursor-pointer items-center gap-2 text-[11.5px] text-[#e4e4e7] outline-none select-none data-[disabled]:cursor-not-allowed data-[disabled]:opacity-40",
        className
      )}
    >
      <span className="inline-flex h-[14px] w-[14px] shrink-0 items-center justify-center rounded-[3.5px] border border-[#2e2e36] bg-[#141418] text-[#09090b] transition-colors group-data-[hovered]:border-[#52525b] group-data-[focus-visible]:ring-1 group-data-[focus-visible]:ring-white/40 group-data-[selected]:border-[#f4f4f5] group-data-[selected]:bg-[#f4f4f5]">
        {checked && (
          <svg width="9" height="9" viewBox="0 0 12 12" fill="none" aria-hidden="true">
            <path
              d="M2.5 6.2L5 8.7L9.5 3.5"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        )}
      </span>
      {label && <span>{label}</span>}
    </AriaCheckbox>
  );
}
