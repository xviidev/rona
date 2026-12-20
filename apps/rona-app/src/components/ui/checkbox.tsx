import { Checkbox as BaseCheckbox } from "@base-ui/react/checkbox";
import { cn } from "@/lib/utils";

/**
 * Checkbox Rona berbasis `@base-ui/react/checkbox` (tanpa `<input type="checkbox">` native):
 * - Kotak `15×15px`, radius `4px`, off `#16161a` + border `#202026`, on `#4f46e5` + centang putih.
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
  const box = (
    <BaseCheckbox.Root
      checked={checked}
      onCheckedChange={onCheckedChange}
      disabled={disabled}
      className={cn(
        "inline-flex h-[15px] w-[15px] shrink-0 cursor-pointer items-center justify-center rounded-[4px] border border-[#202026] bg-[#16161a] text-white transition-colors hover:border-[#383845] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[#4f46e5] disabled:cursor-not-allowed disabled:opacity-45 data-[checked]:border-[#4f46e5] data-[checked]:bg-[#4f46e5]",
        !label && className
      )}
    >
      <BaseCheckbox.Indicator className="flex items-center justify-center">
        <svg width="10" height="10" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path
            d="M2.5 6.2L5 8.7L9.5 3.5"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </BaseCheckbox.Indicator>
    </BaseCheckbox.Root>
  );

  if (!label) return box;

  return (
    <label
      className={cn(
        "inline-flex cursor-pointer items-center gap-2 text-[11.5px] text-[#fafafa] select-none",
        disabled && "cursor-not-allowed opacity-45",
        className
      )}
    >
      {box}
      <span>{label}</span>
    </label>
  );
}
