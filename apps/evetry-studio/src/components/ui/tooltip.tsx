import * as React from "react";
import { createPortal } from "react-dom";
import { cn } from "@/lib/utils";

export interface TooltipProps {
  label: string;
  shortcut?: string;
  side?: "top" | "bottom";
  className?: string;
  children: React.ReactElement;
}

/**
 * Monochrome enterprise tooltip rendered in a document.body portal so it is
 * never clipped by ancestor overflow-hidden / overflow-x-auto containers.
 */
export function Tooltip({
  label,
  shortcut,
  side = "top",
  className,
  children,
}: TooltipProps) {
  const triggerRef = React.useRef<HTMLSpanElement>(null);
  const [open, setOpen] = React.useState(false);
  const [coords, setCoords] = React.useState<{ x: number; y: number } | null>(null);

  const show = React.useCallback(() => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    setCoords({
      x: rect.left + rect.width / 2,
      y: side === "top" ? rect.top - 6 : rect.bottom + 6,
    });
    setOpen(true);
  }, [side]);

  const hide = React.useCallback(() => {
    setOpen(false);
  }, []);

  React.useEffect(() => {
    if (!open) return;
    const onScrollOrResize = () => setOpen(false);
    window.addEventListener("scroll", onScrollOrResize, true);
    window.addEventListener("resize", onScrollOrResize);
    return () => {
      window.removeEventListener("scroll", onScrollOrResize, true);
      window.removeEventListener("resize", onScrollOrResize);
    };
  }, [open]);

  return (
    <>
      <span
        ref={triggerRef}
        onMouseEnter={show}
        onMouseLeave={hide}
        onFocus={show}
        onBlur={hide}
        onPointerDown={hide}
        className={cn("inline-flex shrink-0 items-center", className)}
      >
        {children}
      </span>
      {open &&
        coords &&
        typeof document !== "undefined" &&
        createPortal(
          <span
            role="tooltip"
            style={{
              position: "fixed",
              left: coords.x,
              top: coords.y,
              transform:
                side === "top" ? "translate(-50%, -100%)" : "translate(-50%, 0)",
            }}
            className="pointer-events-none z-[9999] flex items-center gap-1.5 whitespace-nowrap rounded-md border border-[#2a2a33] bg-[#141418]/95 px-2 py-1 text-[11px] font-medium text-zinc-100 shadow-xl backdrop-blur-sm"
          >
            <span>{label}</span>
            {shortcut && (
              <span className="font-mono text-[10px] font-normal text-zinc-400">
                {shortcut}
              </span>
            )}
          </span>,
          document.body
        )}
    </>
  );
}
