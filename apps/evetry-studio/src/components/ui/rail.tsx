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
 * Uniform vertical icon rail (left & right): 48px wide, #101013 background, 1px divider.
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
 * Standard monochrome rail button (shared by Left & Right rails):
 * 40×40px pill surface without side indicator bars, 15px icon + 9px label.
 */
export function RailButton({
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
      aria-pressed={active}
      className={cn(
        "group relative flex h-[40px] w-[44px] shrink-0 cursor-pointer flex-col items-center justify-center gap-0.5 rounded-[7px] transition-colors",
        active
          ? "bg-[#22222b] text-[#fafafa]"
          : "text-[#8a8a93] hover:bg-[#18181f] hover:text-[#e4e4e7]"
      )}
    >
      <HugeiconsIcon icon={icon} size={15} strokeWidth={active ? 2 : 1.7} />
      <span className="max-w-[44px] truncate text-[8.5px] leading-none font-medium">
        {label}
      </span>
    </button>
  );
}
