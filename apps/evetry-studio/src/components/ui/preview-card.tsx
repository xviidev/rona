import type { ReactNode } from "react";
import { Button as AriaButton } from "react-aria-components";
import { cn } from "../../lib/utils";

export interface PreviewGridCardProps {
  label: string;
  selected?: boolean;
  onPress: () => void;
  onHoverChange?: (hovered: boolean) => void;
  preview: ReactNode;
  badge?: string;
  className?: string;
}

/**
 * Kartu preview 2-kolom bergaya egui `card.rs` (area preview 54px + label 11px)
 * dengan palet monokrom minimalis dan indikator seleksi tegas.
 */
export function PreviewGridCard({
  label,
  selected = false,
  onPress,
  onHoverChange,
  preview,
  badge,
  className,
}: PreviewGridCardProps) {
  return (
    <AriaButton
      onPress={onPress}
      onHoverChange={onHoverChange}
      className={cn(
        "group flex flex-col overflow-hidden rounded-[7px] border text-left outline-none cursor-pointer select-none",
        "bg-[#141418] hover:bg-[#1a1a20] focus-visible:ring-1 focus-visible:ring-[#fafafa]/50",
        selected
          ? "border-[#fafafa] ring-1 ring-[#fafafa]/35 bg-[#1b1b22]"
          : "border-[#23232a] hover:border-[#3a3a46]",
        className
      )}
    >
      <div className="relative h-[54px] w-full overflow-hidden bg-[#0e0e12] border-b border-[#1e1e24]">
        {preview}
        {badge ? (
          <span className="pointer-events-none absolute right-1.5 top-1 rounded bg-[#0e0e12]/80 px-1 py-[1px] text-[9px] font-medium text-[#a1a1aa] border border-[#23232a]">
            {badge}
          </span>
        ) : null}
      </div>
      <div className="flex items-center justify-between gap-1 px-2 py-1.5">
        <span
          className={cn(
            "truncate text-[11px] leading-tight",
            selected ? "font-medium text-[#fafafa]" : "text-[#a1a1aa] group-hover:text-[#e4e4e7]"
          )}
        >
          {label}
        </span>
        {selected ? (
          <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#fafafa]" />
        ) : null}
      </div>
    </AriaButton>
  );
}
