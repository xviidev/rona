import {
  Button as AriaButton,
  ListBox,
  ListBoxItem,
  Popover,
  Select as AriaSelect,
  SelectValue,
} from "react-aria-components";
import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowDown01Icon } from "@hugeicons/core-free-icons";
import { LabeledRow } from "@/components/ui/input";
import { cn } from "@/lib/utils";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
}

/**
 * Dropdown select berbasis `react-aria-components` dengan gaya minimalis monokrom.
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
  return (
    <AriaSelect
      selectedKey={value}
      isDisabled={disabled}
      aria-label={placeholder}
      onSelectionChange={(key) => {
        if (typeof key === "string") {
          onChange(key as T);
        }
      }}
      className="w-full"
    >
      <AriaButton
        className={cn(
          "inline-flex h-6 w-full cursor-pointer items-center justify-between gap-1.5 rounded-[5px] border border-[#23232a] bg-[#141418] px-2 text-[11.5px] text-[#f4f4f5] transition-colors outline-none data-[hovered]:border-[#32323b] data-[hovered]:bg-[#1a1a20] data-[focus-visible]:border-white/40 data-[disabled]:cursor-not-allowed data-[disabled]:opacity-40",
          className
        )}
      >
        <SelectValue className="truncate text-left">
          {({ defaultChildren }) => defaultChildren || placeholder}
        </SelectValue>
        <span aria-hidden="true" className="shrink-0 text-[#7e7e88]">
          <HugeiconsIcon icon={ArrowDown01Icon} size={11} strokeWidth={1.8} />
        </span>
      </AriaButton>

      <Popover
        offset={4}
        placement="bottom end"
        className="z-50 min-w-[var(--trigger-width)] rounded-[7px] border border-[#26262e] bg-[#16161b] p-1 shadow-[0_12px_32px_rgba(0,0,0,0.65)] outline-none"
      >
        <ListBox className="max-h-60 overflow-y-auto outline-none">
          {(options ?? []).map((opt) => (
            <ListBoxItem
              key={opt.value}
              id={opt.value}
              textValue={opt.label}
              className="flex cursor-pointer items-center justify-between gap-2 rounded-[4px] px-2 py-1 text-[11.5px] text-[#a1a1aa] outline-none select-none data-[focused]:bg-[#222229] data-[focused]:text-[#f4f4f5] data-[selected]:bg-[#25252d] data-[selected]:font-medium data-[selected]:text-[#f4f4f5]"
            >
              {({ isSelected }) => (
                <>
                  <span className="truncate">{opt.label}</span>
                  {isSelected && <span className="text-[10px] text-[#f4f4f5]">✓</span>}
                </>
              )}
            </ListBoxItem>
          ))}
        </ListBox>
      </Popover>
    </AriaSelect>
  );
}

/** Baris dropdown sejajar grid kolom kanan inspector (lebar kontrol default `128px`). */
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
