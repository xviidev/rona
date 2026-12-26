import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
} from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowDown01Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
import { ScrollArea } from "@/components/ui/scroll-area";
import { cn } from "@/lib/utils";

/**
 * Kontainer Panel standar Rona — port 1:1 dari `crates/rona-app/src/components/panel.rs`.
 * - Panel kiri default lebar `310px` dengan garis tepi 1px di kanan.
 * - Panel kanan default lebar `300px` dengan garis tepi 1px di kiri.
 * - Background `SIDEBAR` (`#141417`), header fixed `48px` dengan judul `14px` dan tombol tutup `×` opsional (`28×28`).
 */
export interface PanelProps {
  side?: "left" | "right";
  presentation?: "side" | "sheet";
  defaultDetent?: "half" | "full";
  sheetBottomOffset?: string;
  title: string;
  width?: number;
  onClose?: () => void;
  closeTitle?: string;
  headerRight?: ReactNode;
  className?: string;
  children: ReactNode;
}

export function Panel({
  side = "left",
  presentation = "side",
  defaultDetent = "half",
  sheetBottomOffset = "calc(56px + env(safe-area-inset-bottom, 0px))",
  title,
  width,
  onClose,
  closeTitle = "Tutup panel",
  headerRight,
  className,
  children,
}: PanelProps) {
  const resolvedWidth = width ?? (side === "left" ? 310 : 300);
  const [detent, setDetent] = useState<"half" | "full">(defaultDetent);
  const dragStartYRef = useRef<number | null>(null);
  const draggedRef = useRef(false);

  useEffect(() => {
    setDetent(defaultDetent);
  }, [defaultDetent]);

  if (presentation === "sheet") {
    const handlePointerDown = (e: PointerEvent<HTMLDivElement>) => {
      dragStartYRef.current = e.clientY;
      draggedRef.current = false;
      e.currentTarget.setPointerCapture(e.pointerId);
    };

    const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
      if (dragStartYRef.current === null) return;
      const dy = e.clientY - dragStartYRef.current;
      if (Math.abs(dy) > 10) {
        draggedRef.current = true;
      }
    };

    const handlePointerUp = (e: PointerEvent<HTMLDivElement>) => {
      if (dragStartYRef.current === null) return;
      const dy = e.clientY - dragStartYRef.current;
      dragStartYRef.current = null;
      if (e.currentTarget.hasPointerCapture(e.pointerId)) {
        e.currentTarget.releasePointerCapture(e.pointerId);
      }

      if (!draggedRef.current) {
        setDetent((prev) => (prev === "half" ? "full" : "half"));
        return;
      }

      if (dy < -36) {
        setDetent("full");
      } else if (dy > 56) {
        if (detent === "full") {
          setDetent("half");
        } else {
          onClose?.();
        }
      } else if (dy > 32 && detent === "full") {
        setDetent("half");
      }
    };

    return (
      <aside
        style={{
          bottom: sheetBottomOffset,
          height: detent === "full" ? "calc(82dvh - 56px)" : "46dvh",
          maxHeight: "calc(100dvh - 104px)",
        }}
        className={cn(
          "fixed inset-x-0 z-40 flex flex-col overflow-hidden rounded-t-2xl border-t border-[#26262e] bg-[#121215]/98 text-[#fafafa] shadow-[0_-12px_36px_rgba(0,0,0,0.65)] backdrop-blur-xl transition-[height] duration-200 ease-out select-none",
          className
        )}
      >
        {/* Drag / Tap Handle to switch Half <-> Full detent or swipe down to dismiss */}
        <div
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={() => {
            dragStartYRef.current = null;
          }}
          title={detent === "full" ? "Collapse sheet" : "Expand sheet"}
          className="flex h-5 shrink-0 cursor-ns-resize touch-none items-center justify-center"
        >
          <span className="h-1 w-9 rounded-full bg-[#3a3a44]" />
        </div>

        {/* Compact Sheet Header */}
        <div className="flex h-10 shrink-0 items-center justify-between border-b border-[#1f1f25] pl-4 pr-2.5">
          <span className="truncate text-[14px] font-medium leading-none text-[#fafafa]">
            {title}
          </span>
          <div className="flex shrink-0 items-center gap-1">
            {headerRight}
            {onClose && (
              <button
                type="button"
                onClick={onClose}
                title={closeTitle}
                className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-md text-[#8a8a93] transition-colors duration-100 hover:bg-[#1e1e24] hover:text-white"
              >
                <HugeiconsIcon icon={Cancel01Icon} size={15} strokeWidth={1.8} />
              </button>
            )}
          </div>
        </div>

        {/* Sheet Body */}
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden">{children}</div>
      </aside>
    );
  }

  return (
    <aside
      style={{ width: resolvedWidth }}
      className={cn(
        "flex h-full shrink-0 flex-col bg-[#121215] text-[#fafafa] select-none",
        side === "left" ? "border-r border-[#1f1f25]" : "border-l border-[#1f1f25]",
        className
      )}
    >
      {/* Header 48px persis panel_body() di egui */}
      <div className="flex h-12 shrink-0 items-center justify-between pl-4 pr-3">
        <span className="truncate text-[14px] font-normal leading-none text-[#fafafa]">
          {title}
        </span>
        <div className="flex shrink-0 items-center gap-1">
          {headerRight}
          {onClose && (
            <button
              type="button"
              onClick={onClose}
              title={closeTitle}
              className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-[4px] text-[#8a8a93] transition-colors duration-100 hover:bg-[#1e1e24] hover:text-white"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={14} strokeWidth={1.8} />
            </button>
          )}
        </div>
      </div>

      {/* Isi Panel */}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden">{children}</div>
    </aside>
  );
}

/** Judul konsisten untuk sub-bagian di dalam panel (`panel_title`: 12px strong `#fafafa`). */
export function PanelTitle({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("text-[12px] font-semibold leading-snug text-[#fafafa]", className)}>
      {children}
    </div>
  );
}

/** Header melayang di bagian atas panel (`panel_header`: margin 14×10, garis batas bawah 1px). */
export function PanelHeader({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "shrink-0 border-b border-[#1f1f25] bg-[#121215] px-[14px] py-[10px]",
        className
      )}
    >
      {children}
    </div>
  );
}

/** Header melayang dengan tab menempel tepat di garis batas bawah (`panel_header_tabs`, tanpa garis berlapis). */
export function PanelHeaderTabs({
  header,
  tabs,
  className,
}: {
  header: ReactNode;
  tabs: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("shrink-0 bg-[#121215]", className)}>
      <div className="px-[14px] pt-[10px] pb-[6px]">{header}</div>
      {tabs}
    </div>
  );
}

/** Footer melayang di bagian bawah panel (`panel_footer`: margin 14×10, garis batas atas 1px). */
export function PanelFooter({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "shrink-0 border-t border-[#1f1f25] bg-[#121215] px-[14px] py-[10px]",
        className
      )}
    >
      {children}
    </div>
  );
}

/**
 * Area isi panel yang dapat di-scroll secara vertikal tanpa pergeseran horizontal (`panel_content`).
 * Margin dalam 14px horizontal × 10px vertikal, jarak antar blok 10px.
 */
export function PanelContent({
  children,
  className,
  innerClassName,
}: {
  children: ReactNode;
  className?: string;
  innerClassName?: string;
}) {
  return (
    <ScrollArea className={className}>
      <div className={cn("space-y-[10px] px-[14px] py-[10px] text-[12px]", innerClassName)}>
        {children}
      </div>
    </ScrollArea>
  );
}

/**
 * Grup konten datar tanpa lipatan (dipakai saat 1 panel/tab sudah mewakili 1 topik tunggal).
 */
export function PanelGroup({
  title,
  headerRight,
  children,
  className,
}: {
  title?: string;
  headerRight?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("space-y-2.5 py-2", className)}>
      {(title || headerRight) && (
        <div className="flex h-6 items-center justify-between gap-2">
          {title ? (
            <span className="truncate text-[12px] font-medium text-[#e4e4e7]">{title}</span>
          ) : (
            <span />
          )}
          {headerRight && <div className="flex shrink-0 items-center gap-1">{headerRight}</div>}
        </div>
      )}
      <div className="space-y-2.5">{children}</div>
    </section>
  );
}

// ============================================================================
// PANEL TABS & PANEL TAB (port 1:1 dari panel_tabs & panel_tab di egui)
// ============================================================================

interface PanelTabsContextValue {
  registerActiveEl: (el: HTMLButtonElement | null) => void;
  wasDraggedRef: React.MutableRefObject<boolean>;
}

const PanelTabsContext = createContext<PanelTabsContextValue | null>(null);

/**
 * Kontainer tab panel 1 baris persis `panel_tabs()` di egui:
 * - Scroll horizontal memakai mouse wheel biasa (tanpa perlu Shift) & klik-drag (threshold 3.5px)
 * - Indikator fade halus `‹` / `›` saat tab meluber ke kiri/kanan
 * - Garis indikator aktif 2px `#f4f4f5` yang berjalan halus (`sliding underline`, 160ms)
 */
export function PanelTabs({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  const scrollerRef = useRef<HTMLDivElement>(null);
  const activeElRef = useRef<HTMLButtonElement | null>(null);
  const dragStateRef = useRef({ active: false, startX: 0, startScroll: 0, dist: 0 });
  const wasDraggedRef = useRef(false);

  const [indicator, setIndicator] = useState<{ left: number; width: number } | null>(null);
  const [overflow, setOverflow] = useState({ left: false, right: false });
  const [dragging, setDragging] = useState(false);

  const updateIndicatorFromEl = useCallback((el: HTMLButtonElement | null) => {
    if (!el) {
      setIndicator((prev) => (prev === null ? prev : null));
      return;
    }
    const left = el.offsetLeft;
    const width = el.offsetWidth;
    setIndicator((prev) =>
      prev && prev.left === left && prev.width === width ? prev : { left, width }
    );
  }, []);

  const syncMetrics = useCallback(() => {
    const scroller = scrollerRef.current;
    if (!scroller) return;
    const maxScroll = Math.max(0, scroller.scrollWidth - scroller.clientWidth);
    const nextLeft = scroller.scrollLeft > 2;
    const nextRight = scroller.scrollLeft < maxScroll - 2;
    setOverflow((prev) =>
      prev.left === nextLeft && prev.right === nextRight
        ? prev
        : { left: nextLeft, right: nextRight }
    );
    updateIndicatorFromEl(activeElRef.current);
  }, [updateIndicatorFromEl]);

  const registerActiveEl = useCallback(
    (el: HTMLButtonElement | null) => {
      activeElRef.current = el;
      updateIndicatorFromEl(el);
    },
    [updateIndicatorFromEl]
  );

  const ctxValue = useMemo(
    () => ({ registerActiveEl, wasDraggedRef }),
    [registerActiveEl]
  );

  useLayoutEffect(() => {
    syncMetrics();
  }, [children, syncMetrics]);

  useEffect(() => {
    const scroller = scrollerRef.current;
    if (!scroller) return;
    const ro = new ResizeObserver(() => syncMetrics());
    ro.observe(scroller);
    return () => ro.disconnect();
  }, [syncMetrics]);

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    const scroller = scrollerRef.current;
    if (!scroller) return;
    const maxScroll = scroller.scrollWidth - scroller.clientWidth;
    if (maxScroll <= 1) return;
    const delta = Math.abs(e.deltaX) > 0.1 ? e.deltaX : e.deltaY;
    if (Math.abs(delta) > 0.1) {
      e.preventDefault();
      scroller.scrollLeft = Math.max(0, Math.min(maxScroll, scroller.scrollLeft + delta));
      syncMetrics();
    }
  };

  const handlePointerDown = (e: PointerEvent<HTMLDivElement>) => {
    const scroller = scrollerRef.current;
    if (!scroller || e.button !== 0) return;
    if (scroller.scrollWidth - scroller.clientWidth <= 1) return;
    dragStateRef.current = {
      active: true,
      startX: e.clientX,
      startScroll: scroller.scrollLeft,
      dist: 0,
    };
    wasDraggedRef.current = false;
  };

  const handlePointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const scroller = scrollerRef.current;
    const d = dragStateRef.current;
    if (!scroller || !d.active) return;
    const dx = e.clientX - d.startX;
    d.dist = Math.max(d.dist, Math.abs(dx));
    if (d.dist > 3.5) {
      wasDraggedRef.current = true;
      if (!dragging) setDragging(true);
      const maxScroll = Math.max(0, scroller.scrollWidth - scroller.clientWidth);
      scroller.scrollLeft = Math.max(0, Math.min(maxScroll, d.startScroll - dx));
      syncMetrics();
    }
  };

  const endDrag = () => {
    dragStateRef.current.active = false;
    if (dragging) setDragging(false);
    // Reset flag setelah siklus click selesai
    window.setTimeout(() => {
      wasDraggedRef.current = false;
    }, 0);
  };

  return (
    <PanelTabsContext.Provider value={ctxValue}>
      <div
        className={cn(
          "relative shrink-0 border-b border-[#1f1f25] bg-[#121215] px-[14px]",
          className
        )}
      >
        <div
          ref={scrollerRef}
          onScroll={syncMetrics}
          onWheel={handleWheel}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
          onPointerLeave={endDrag}
          className={cn(
            "no-scrollbar relative flex items-center gap-[14px] overflow-x-auto",
            dragging && "cursor-grabbing"
          )}
        >
          {children}

          {/* Sliding active underline 2px (#f4f4f5) */}
          {indicator && (
            <span
              aria-hidden
              style={{
                transform: `translateX(${indicator.left}px)`,
                width: `${indicator.width}px`,
              }}
              className="pointer-events-none absolute bottom-0 left-0 h-[1.5px] bg-[#f4f4f5] transition-[transform,width] duration-150 ease-out"
            />
          )}
        </div>

        {/* Petunjuk overflow kiri */}
        {overflow.left && (
          <div
            aria-hidden
            className="pointer-events-none absolute inset-y-0 left-[14px] flex w-4 items-center bg-gradient-to-r from-[#121215] via-[#121215]/85 to-transparent text-[12px] text-[#8a8a93]"
          >
            ‹
          </div>
        )}

        {/* Petunjuk overflow kanan */}
        {overflow.right && (
          <div
            aria-hidden
            className="pointer-events-none absolute inset-y-0 right-[14px] flex w-4 items-center justify-end bg-gradient-to-l from-[#121215] via-[#121215]/85 to-transparent text-[12px] text-[#8a8a93]"
          >
            ›
          </div>
        )}
      </div>
    </PanelTabsContext.Provider>
  );
}

/** Item tab panel (`panel_tab`: tinggi 30px, teks 12px, ikon opsional 13px, transisi warna halus). */
export function PanelTab({
  label,
  children,
  icon,
  active,
  disabled = false,
  onClick,
}: {
  label?: string;
  children?: ReactNode;
  icon?: ReactNode;
  active: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  const ctx = useContext(PanelTabsContext);
  const btnRef = useRef<HTMLButtonElement>(null);
  const content = label ?? children;

  useLayoutEffect(() => {
    if (active && ctx) {
      ctx.registerActiveEl(btnRef.current);
    }
  }, [active, ctx, label, children]);

  return (
    <button
      ref={btnRef}
      type="button"
      disabled={disabled}
      onClick={() => {
        if (disabled || ctx?.wasDraggedRef.current) return;
        btnRef.current?.scrollIntoView({ inline: "nearest", block: "nearest", behavior: "smooth" });
        onClick();
      }}
      className={cn(
        "relative inline-flex h-[30px] shrink-0 items-center gap-[5px] px-1 text-[12px] font-normal whitespace-nowrap transition-colors duration-150",
        disabled
          ? "cursor-not-allowed text-[#52525b] opacity-45"
          : active
            ? "cursor-pointer text-[#fafafa]"
            : "cursor-pointer text-[#8a8a93] hover:text-[#d4d4d8]"
      )}
    >
      {icon && <span className="inline-flex h-[13px] w-[13px] shrink-0 items-center justify-center">{icon}</span>}
      <span>{content}</span>
    </button>
  );
}

/**
 * Section yang dapat dilipat (collapsible) di dalam Panel tanpa kotak card (`panel_section`).
 * Header menampilkan judul `12.5px` + chevron berputar (`-90deg` ↔ `0deg`) + slot aksi opsional di kanan,
 * ditutup garis pemisah 1px `#202026`.
 */
export function PanelSection({
  title,
  defaultOpen = true,
  open: controlledOpen,
  onOpenChange,
  headerRight,
  children,
  className,
}: {
  title: string;
  defaultOpen?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  headerRight?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  const [uncontrolledOpen, setUncontrolledOpen] = useState(defaultOpen);
  const isOpen = controlledOpen ?? uncontrolledOpen;

  const toggle = () => {
    const next = !isOpen;
    if (controlledOpen === undefined) {
      setUncontrolledOpen(next);
    }
    onOpenChange?.(next);
  };

  return (
    <section className={cn("border-b border-[#1f1f25] pt-1 pb-2", className)}>
      <div className="flex h-6 items-center justify-between gap-2">
        <button
          type="button"
          onClick={toggle}
          className="group inline-flex min-w-0 cursor-pointer items-center gap-1.5 text-left"
        >
          <span className="truncate text-[12.5px] font-normal text-[#fafafa] transition-colors group-hover:text-white">
            {title}
          </span>
          <span
            className={cn(
              "inline-flex shrink-0 text-[#8a8a93] transition-transform duration-150 group-hover:text-[#fafafa]",
              isOpen ? "rotate-0" : "-rotate-90"
            )}
          >
            <HugeiconsIcon icon={ArrowDown01Icon} size={13} strokeWidth={1.9} />
          </span>
        </button>

        {headerRight && (
          <div className="flex shrink-0 items-center gap-1">{headerRight}</div>
        )}
      </div>

      {isOpen && <div className="mt-2 space-y-[7px]">{children}</div>}
    </section>
  );
}

/** Kartu section standar di dalam panel (`section_card`: `CARD` + `BORDER` + `RADIUS_MD` 7px + padding 11px). */
export function SectionCard({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "space-y-2 rounded-[7px] border border-[#1f1f25] bg-[#17171b] p-[11px]",
        className
      )}
    >
      {children}
    </div>
  );
}

/** Kotak pencarian standar di dalam panel header (`search_input`: `INPUT` + `BORDER` + `RADIUS_MD` 7px). */
export function PanelSearchInput({
  value,
  onChange,
  placeholder = "Cari...",
  className,
}: {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  className?: string;
}) {
  return (
    <label
      className={cn(
        "flex items-center gap-2 rounded-[7px] border border-[#1f1f25] bg-[#141418] px-[10px] py-[6px] transition-colors focus-within:border-[#383845]",
        className
      )}
    >
      <svg
        width="13"
        height="13"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="shrink-0 text-[#52525b]"
        aria-hidden="true"
      >
        <circle cx="11" cy="11" r="8" />
        <path d="m21 21-4.3-4.3" />
      </svg>
      <input
        type="text"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        className="w-full bg-transparent text-[12px] text-[#fafafa] placeholder:text-[#52525b] focus:outline-none"
      />
    </label>
  );
}

/** Tampilan keadaan kosong di dalam panel (`empty_state`: `SectionCard` dengan judul 12px strong + subjudul 11px muted). */
export function PanelEmptyState({
  title,
  subtitle,
  children,
  className,
}: {
  title?: string;
  subtitle?: string;
  children?: ReactNode;
  className?: string;
}) {
  return (
    <SectionCard className={className}>
      {title && <div className="text-[12px] font-semibold text-[#fafafa]">{title}</div>}
      {subtitle && (
        <div className="text-[11px] leading-relaxed text-[#8a8a93]">{subtitle}</div>
      )}
      {children && (
        <div className="text-[11px] leading-relaxed text-[#8a8a93]">{children}</div>
      )}
    </SectionCard>
  );
}
