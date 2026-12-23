import * as React from "react";
import { cn } from "@/lib/utils";

export interface TooltipProps {
  label: string;
  shortcut?: string;
  side?: "top" | "bottom";
  className?: string;
  children: React.ReactElement;
}

/**
 * Monochrome enterprise tooltip for icon buttons and toolbars.
 * Renders cleanly on hover or keyboard focus with optional shortcut badge.
 */
export function Tooltip({
  label,
  shortcut,
  side = "top",
  className,
  children,
}: TooltipProps) {
  return (
    <span className={cn("group/tooltip relative inline-flex shrink-0 items-center", className)}>
      {children}
      <span
        role="tooltip"
        className={cn(
          "pointer-events-none absolute left-1/2 z-50 flex -translate-x-1/2 items-center gap-1.5 whitespace-nowrap rounded-md border border-[#2a2a33] bg-[#141418]/95 px-2 py-1 text-[11px] font-medium text-zinc-100 opacity-0 shadow-xl backdrop-blur-sm transition-opacity duration-100 group-hover/tooltip:opacity-100 group-focus-within/tooltip:opacity-100",
          side === "top" ? "bottom-full mb-1.5" : "top-full mt-1.5"
        )}
      >
        <span>{label}</span>
        {shortcut && (
          <span className="font-mono text-[10px] font-normal text-zinc-400">
            {shortcut}
          </span>
        )}
      </span>
    </span>
  );
}
