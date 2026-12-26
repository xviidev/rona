import type { ReactNode } from "react";
import { HugeiconsIcon, type IconSvgElement } from "@hugeicons/react";
import { cn } from "@/lib/utils";

export interface RailNavProps {
  side: "left" | "right";
  orientation?: "vertical" | "horizontal";
  ariaLabel: string;
  children: ReactNode;
  className?: string;
}

/**
 * Uniform icon rail (left & right):
 * - Desktop (`vertical`): 48px wide vertical bar, #101013 background, 1px side divider.
 * - Mobile (`horizontal`): bottom horizontal scrollable dock with safe-area padding.
 */
export function RailNav({
  side,
  orientation = "vertical",
  ariaLabel,
  children,
  className,
}: RailNavProps) {
  if (orientation === "horizontal") {
    return (
      <nav
        aria-label={ariaLabel}
        className={cn(
          "no-scrollbar flex w-full shrink-0 flex-row items-center gap-1 overflow-x-auto border-t border-[#1f1f25] bg-[#101013] px-2 pt-1.5 pb-[calc(6px+env(safe-area-inset-bottom,0px))] select-none",
          className
        )}
      >
        {children}
      </nav>
    );
  }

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
  orientation?: "vertical" | "horizontal";
  icon: IconSvgElement;
  label: string;
  title?: string;
  active: boolean;
  onClick: () => void;
  className?: string;
}

/**
 * Standard monochrome rail button (shared by Left & Right rails):
 * - Desktop (`vertical`): 44×40px compact pill, 15px icon + 8.5px label.
 * - Mobile (`horizontal`): 52×44px touch-friendly pill, 16px icon + 9.5px label.
 */
export function RailButton({
  orientation = "vertical",
  icon,
  label,
  title,
  active,
  onClick,
  className,
}: RailButtonProps) {
  const isHorizontal = orientation === "horizontal";
  return (
    <button
      type="button"
      onClick={onClick}
      title={title ?? label}
      aria-pressed={active}
      className={cn(
        "group relative flex shrink-0 cursor-pointer flex-col items-center justify-center rounded-[7px] transition-colors",
        isHorizontal ? "h-[44px] min-w-[52px] gap-1 px-1.5" : "h-[40px] w-[44px] gap-0.5",
        active
          ? "bg-[#22222b] text-[#fafafa]"
          : "text-[#8a8a93] hover:bg-[#18181f] hover:text-[#e4e4e7]",
        className
      )}
    >
      <HugeiconsIcon icon={icon} size={isHorizontal ? 16 : 15} strokeWidth={active ? 2 : 1.7} />
      <span
        className={cn(
          "truncate leading-none font-medium",
          isHorizontal ? "max-w-[56px] text-[9.5px]" : "max-w-[44px] text-[8.5px]"
        )}
      >
        {label}
      </span>
    </button>
  );
}
