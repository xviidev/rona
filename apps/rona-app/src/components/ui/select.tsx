import { Select as BaseSelect } from "@base-ui/react/select";
import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowDown01Icon } from "@hugeicons/core-free-icons";
import { LabeledRow } from "@/components/ui/input";
import { cn } from "@/lib/utils";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
}

/**
 * Dropdown select berbasis `@base-ui/react/select` yang menyamai tampilan `ComboBox` di `input.rs` egui:
 * - Tinggi `24px`, background `#16161a`, border `1px #202026` (`hover #383845`), radius `4px`, chevron `12px`
 * - Popup `#1c1c22` (`POPOVER`) + border `#202026` + item aktif `#25252e`
 */
export interface RonaSelectProps<T extends string = string> {
  value: T;
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  disabled?: boolean;
  placeholder?: string;
  className?: string;
}

export function RonaSelect<T extends string = string>({
  value,
  options,
  onChange,
  disabled = false,
  placeholder = "Pilih...",
  className,
}: RonaSelectProps<T>) {
  const selectedLabel = options.find((o) => o.value === value)?.label ?? placeholder;

  return (
    <BaseSelect.Root
      value={value}
      disabled={disabled}
      onValueChange={(next) => {
        if (typeof next === "string") {
          onChange(next as T);
        }
      }}
    >
      <BaseSelect.Trigger
        className={cn(
          "inline-flex h-6 w-full cursor-pointer items-center justify-between gap-1.5 rounded-[4px] border border-[#202026] bg-[#16161a] px-2 text-[11.5px] text-[#fafafa] transition-colors hover:border-[#383845] hover:bg-[#1e1e24] focus-visible:border-[#4f46e5] focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-45",
          className
        )}
      >
        <BaseSelect.Value className="truncate text-left">{selectedLabel}</BaseSelect.Value>
        <BaseSelect.Icon className="shrink-0 text-[#8a8a93]">
          <HugeiconsIcon icon={ArrowDown01Icon} size={12} strokeWidth={1.9} />
        </BaseSelect.Icon>
      </BaseSelect.Trigger>

      <BaseSelect.Portal>
        <BaseSelect.Positioner sideOffset={4} align="end" className="z-50">
          <BaseSelect.Popup className="max-h-60 min-w-[var(--anchor-width)] overflow-y-auto rounded-[7px] border border-[#202026] bg-[#1c1c22] p-1 shadow-xl outline-none">
            {options.map((opt) => (
              <BaseSelect.Item
                key={opt.value}
                value={opt.value}
                className="flex cursor-pointer items-center justify-between gap-2 rounded-[4px] px-2 py-1 text-[11.5px] text-[#d4d4d8] outline-none select-none data-[highlighted]:bg-[#22222a] data-[highlighted]:text-[#fafafa] data-[selected]:bg-[#25252e] data-[selected]:font-medium data-[selected]:text-[#fafafa]"
              >
                <BaseSelect.ItemText className="truncate">{opt.label}</BaseSelect.ItemText>
                <BaseSelect.ItemIndicator className="text-[10px] text-[#818cf8]">
                  ✓
                </BaseSelect.ItemIndicator>
              </BaseSelect.Item>
            ))}
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}

/** Baris dropdown sejajar grid kolom kanan inspector (`select_row`, lebar kontrol `128px` persis `INSPECTOR_CONTROL_W`). */
export function SelectRow<T extends string = string>({
  label,
  value,
  options,
  onChange,
  disabled = false,
  controlWidth = 128,
  className,
}: {
  label: string;
  value: T;
  options: SelectOption<T>[];
  onChange: (value: T) => void;
  disabled?: boolean;
  controlWidth?: number;
  className?: string;
}) {
  return (
    <LabeledRow label={label} className={className}>
      <div style={{ width: controlWidth }} className="shrink-0">
        <RonaSelect
          value={value}
          options={options}
          onChange={onChange}
          disabled={disabled}
        />
      </div>
    </LabeledRow>
  );
}
