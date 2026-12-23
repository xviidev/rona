import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { cn } from "@/lib/utils";

export interface ScrollAreaProps {
  children: ReactNode;
  className?: string;
  viewportClassName?: string;
}

/**
 * Kontainer scroll standar Rona mengikuti standar custom monochrome motion scrollbar TimelineDock:
 * - Native scrollbar disembunyikan (`.no-scrollbar`) agar zero layout shift
 * - Overlay thumb monokrom tipis (4px) muncul halus saat hover/scroll & mendukung pointer drag
 */
export function ScrollArea({
  children,
  className,
  viewportClassName,
}: ScrollAreaProps) {
  const viewportRef = useRef<HTMLDivElement>(null);
  const hideTimerRef = useRef<number | null>(null);
  const [metrics, setMetrics] = useState({ top: 0, scrollH: 0, clientH: 0 });
  const [active, setActive] = useState(false);
  const [hoverTrack, setHoverTrack] = useState(false);
  const [dragging, setDragging] = useState(false);

  const refresh = useCallback(() => {
    const el = viewportRef.current;
    if (!el) return;
    setMetrics((prev) =>
      prev.top === el.scrollTop &&
      prev.scrollH === el.scrollHeight &&
      prev.clientH === el.clientHeight
        ? prev
        : { top: el.scrollTop, scrollH: el.scrollHeight, clientH: el.clientHeight }
    );
  }, []);

  const bumpActive = useCallback(() => {
    setActive(true);
    if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    hideTimerRef.current = window.setTimeout(() => {
      setActive(false);
    }, 900);
  }, []);

  useEffect(() => {
    const el = viewportRef.current;
    if (!el) return;
    refresh();
    const ro = new ResizeObserver(() => refresh());
    ro.observe(el);
    if (el.firstElementChild) {
      ro.observe(el.firstElementChild);
    }
    return () => {
      ro.disconnect();
      if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    };
  }, [refresh, children]);

  const maxScroll = Math.max(0, metrics.scrollH - metrics.clientH);
  const hasOverflow = maxScroll > 2 && metrics.clientH > 24;
  const trackPad = 4;
  const trackH = Math.max(0, metrics.clientH - trackPad * 2);
  const thumbH = hasOverflow
    ? Math.max(24, Math.round((metrics.clientH / metrics.scrollH) * trackH))
    : 0;
  const thumbMaxY = Math.max(0, trackH - thumbH);
  const thumbY = hasOverflow && maxScroll > 0 ? Math.round((metrics.top / maxScroll) * thumbMaxY) : 0;
  const visible = hasOverflow && (active || hoverTrack || dragging);

  const handleThumbPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    const el = viewportRef.current;
    if (!el || thumbMaxY <= 0) return;
    e.preventDefault();
    e.stopPropagation();
    setDragging(true);
    const startY = e.clientY;
    const startTop = el.scrollTop;

    const onMove = (ev: PointerEvent) => {
      const dy = ev.clientY - startY;
      el.scrollTop = Math.max(0, Math.min(maxScroll, startTop + (dy / thumbMaxY) * maxScroll));
      refresh();
    };
    const onUp = () => {
      setDragging(false);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  return (
    <div
      className={cn("relative min-h-0 flex-1 overflow-hidden", className)}
      onMouseEnter={() => {
        refresh();
        setHoverTrack(true);
      }}
      onMouseLeave={() => setHoverTrack(false)}
    >
      <div
        ref={viewportRef}
        onScroll={() => {
          refresh();
          bumpActive();
        }}
        className={cn("no-scrollbar h-full w-full overflow-y-auto overflow-x-hidden", viewportClassName)}
      >
        {children}
      </div>

      {/* Custom monochrome overlay vertical scrollbar (standar TimelineDock) */}
      {hasOverflow && (
        <div
          aria-hidden
          className={cn(
            "pointer-events-none absolute top-[4px] right-[2px] bottom-[4px] z-20 w-[6px] transition-opacity duration-200",
            visible ? "opacity-100" : "opacity-0"
          )}
        >
          <div
            onPointerDown={handleThumbPointerDown}
            style={{
              height: `${thumbH}px`,
              transform: `translateY(${thumbY}px)`,
            }}
            className={cn(
              "pointer-events-auto mx-auto rounded-full transition-[width,background-color] duration-150",
              dragging
                ? "w-[5px] bg-zinc-200/80"
                : hoverTrack
                  ? "w-[5px] bg-zinc-300/55 hover:bg-zinc-200/75"
                  : "w-[4px] bg-zinc-400/40"
            )}
          />
        </div>
      )}
    </div>
  );
}
