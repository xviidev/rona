import type { ReactNode } from "react";
import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import { cn } from "@/lib/utils";

export interface RailNavProps {
  side: "left" | "right";
  ariaLabel: string;
  children: ReactNode;
  className?: string;
}

/**
 * Kontainer Rail vertikal seragam (kiri & kanan): lebar 48px, latar #101013, border 1px.
 */
export function RailNav({ side, ariaLabel, children, className }: RailNavProps) {
  return (
    <nav
      aria-label={ariaLabel}
      className={cn(
        "flex h-full w-[48px] shrink-0 flex-col items-center gap-0.5 bg-[#101013] py-2 select-none",
        side === "left" ? "border-r border-[#1f1f25]" : "border-l border-[#1f1f25]",
        className
      )}
    >
      {children}
    </nav>
  );
}

export interface RailButtonProps {
  side: "left" | "right";
  icon: IconSvgElement;
  label: string;
  title?: string;
  active: boolean;
  onClick: () => void;
}

/**
 * Tombol Rail standar Rona (identik untuk Rail Kiri dan Rail Kanan):
 * 40×40px, indikator garis aktif 2px di sisi luar, ikon 15px + label 9px.
 */
export function RailButton({
  side,
  icon,
  label,
  title,
  active,
  onClick,
}: RailButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title ?? label}
      className={cn(
        "group relative flex h-[40px] w-[40px] shrink-0 cursor-pointer flex-col items-center justify-center gap-0.5 rounded-[7px] transition-colors",
        active
          ? "bg-[#1e1e26] text-[#fafafa]"
          : "text-[#8a8a93] hover:bg-[#18181f] hover:text-[#e4e4e7]"
      )}
    >
      {active && (
        <span
          aria-hidden
          className={cn(
            "absolute top-2 bottom-2 w-[2px] bg-[#fafafa]",
            side === "left" ? "left-0 rounded-r-full" : "right-0 rounded-l-full"
          )}
        />
      )}
      <HugeiconsIcon icon={icon} size={15} strokeWidth={active ? 2 : 1.7} />
      <span className="max-w-[38px] truncate text-[9px] leading-none font-medium">
        {label}
      </span>
    </button>
  );
}
