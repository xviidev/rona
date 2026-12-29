import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  AddCircleIcon,
  ArrowDown01Icon,
  BendToolIcon,
  Cancel01Icon,
  Cursor02Icon,
  DashedLineCircleIcon,
  DiameterIcon,
  FitToScreenIcon,
  HandIcon,
  ImageUpscaleIcon,
  MinusSignCircleIcon,
  MousePointerIcon,
  PenTool03Icon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { Tooltip } from "@/components/ui/tooltip";
import type { StudioState, VectorEditTool, ViewportInput } from "@/lib/rona-types";

export type CanvasToolMode = "select" | "hand" | "scale";

type UnifiedToolId = CanvasToolMode | "direct_select" | "pen";

interface UnifiedToolItem {
  id: UnifiedToolId;
  label: string;
  shortcut: string;
  icon: typeof MousePointerIcon;
}

interface EditorToolbarProps {
  state: StudioState | null;
  mode?: "forma" | "reel";
  toolMode: CanvasToolMode;
  onSelectTool: (mode: CanvasToolMode) => void;
  onFit: () => void;
  onInput: (input: ViewportInput) => void;
  showZoomPct?: boolean;
}

export interface ContextualToolsPopupProps {
  state: StudioState | null;
  mode: "forma" | "reel";
  isMobile?: boolean;
  onSelectTool: (mode: CanvasToolMode) => void;
  onInput: (input: ViewportInput) => void;
}

const UNIFIED_TOOLS: readonly UnifiedToolItem[] = [
  { id: "select", label: "Select", shortcut: "V", icon: MousePointerIcon },
  { id: "direct_select", label: "Direct Selection", shortcut: "A", icon: Cursor02Icon },
  { id: "pen", label: "Pen Tool", shortcut: "P", icon: PenTool03Icon },
  { id: "hand", label: "Hand", shortcut: "H", icon: HandIcon },
  { id: "scale", label: "Scale", shortcut: "K", icon: ImageUpscaleIcon },
];

const VECTOR_SUB_TOOLS: readonly (readonly [
  VectorEditTool,
  string,
  string,
  typeof DashedLineCircleIcon,
])[] = [
  ["move", "Direct Selection", "A", Cursor02Icon],
  ["pen", "Pen Tool", "P", PenTool03Icon],
  ["lasso", "Lasso", "L", DashedLineCircleIcon],
  ["cut", "Add Node", "C", AddCircleIcon],
  ["erase", "Remove", "E", MinusSignCircleIcon],
  ["bend", "Bend", "B", BendToolIcon],
  ["variable_width", "Variable Width", "Shift+W", DiameterIcon],
];

export function EditorToolbar({
  state,
  mode = "forma",
  toolMode,
  onSelectTool,
  onFit,
  onInput,
  showZoomPct = true,
}: EditorToolbarProps) {
  const availableTools =
    mode === "reel" ? UNIFIED_TOOLS.filter((t) => t.id !== "scale") : UNIFIED_TOOLS;
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [menuPos, setMenuPos] = useState<{ left: number; bottom: number } | null>(null);
  const triggerRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const toggleDropdown = useCallback(() => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    setMenuPos({
      left: rect.left,
      bottom: window.innerHeight - rect.top + 6,
    });
    setDropdownOpen((prev) => !prev);
  }, []);

  useEffect(() => {
    if (!dropdownOpen) return;
    const onDown = (ev: MouseEvent) => {
      const target = ev.target as Node;
      if (
        menuRef.current &&
        !menuRef.current.contains(target) &&
        triggerRef.current &&
        !triggerRef.current.contains(target)
      ) {
        setDropdownOpen(false);
      }
    };
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") setDropdownOpen(false);
    };
    const onClose = () => setDropdownOpen(false);
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onClose);
    };
  }, [dropdownOpen]);

  const ve = state?.overlay?.vector_edit ?? null;
  const sb = state?.overlay?.shape_builder ?? null;
  const ce = state?.overlay?.crop_edit ?? null;
  const singleSelectedId = state?.selected?.length === 1 ? state.selected[0] : null;
  const penArmed = Boolean(state?.overlay?.pen_drawing_armed);
  const directArmed = Boolean(state?.overlay?.direct_selection_armed);
  const directActive = directArmed || (ve !== null && ve.tool !== "pen");
  const penActive = penArmed || ve?.tool === "pen";

  const activeToolId: UnifiedToolId = penActive
    ? "pen"
    : directActive
      ? "direct_select"
      : toolMode;
  const activeTool =
    availableTools.find((t) => t.id === activeToolId) ?? availableTools[0];
  const zoomPct = Math.round((state?.camera.zoom ?? 1) * 100);

  const activateTool = useCallback(
    (id: UnifiedToolId) => {
      if (id === "direct_select") {
        onSelectTool("select");
        onInput({ type: "start_direct_selection" });
      } else if (id === "pen") {
        onSelectTool("select");
        onInput({ type: "start_pen_drawing" });
      } else {
        if (ve || penArmed || directArmed) {
          onInput({ type: "exit_vector_edit" });
        }
        onSelectTool(id);
      }
      setDropdownOpen(false);
    },
    [directArmed, onInput, onSelectTool, penArmed, ve]
  );

  return (
    <div className="flex shrink-0 items-center gap-1">
      {/* Microsoft Fluent-style Split Tool Button (Active Tool | Divider | Chevron) */}
      <div
        ref={triggerRef}
        className={`group inline-flex h-7 shrink-0 items-center overflow-hidden rounded-[6px] border transition-colors duration-100 ${
          penActive || directActive || dropdownOpen
            ? "border-[#32323b] bg-[#25252c] text-[#f4f4f5]"
            : "border-transparent bg-transparent text-[#a1a1aa] hover:border-[#23232a] hover:bg-[#1d1d22]/50"
        }`}
      >
        <Tooltip label={activeTool.label} shortcut={activeTool.shortcut}>
          <button
            type="button"
            onClick={() => activateTool(activeTool.id)}
            className="inline-flex h-full w-7 cursor-pointer items-center justify-center transition-colors hover:bg-[#1d1d22] hover:text-[#f4f4f5]"
          >
            <HugeiconsIcon icon={activeTool.icon} size={14} strokeWidth={1.8} />
          </button>
        </Tooltip>
        <div
          className={`h-3.5 w-px shrink-0 transition-colors ${
            penActive || directActive || dropdownOpen
              ? "bg-[#3a3a45]"
              : "bg-zinc-800 group-hover:bg-[#32323b]"
          }`}
        />
        <Tooltip label="Switch Tool">
          <button
            type="button"
            onClick={toggleDropdown}
            aria-label="Open tool menu"
            aria-expanded={dropdownOpen}
            className="inline-flex h-full w-[18px] cursor-pointer items-center justify-center text-[#7e7e88] transition-colors hover:bg-[#1d1d22] hover:text-[#f4f4f5]"
          >
            <HugeiconsIcon icon={ArrowDown01Icon} size={11} strokeWidth={1.9} />
          </button>
        </Tooltip>
      </div>

      {dropdownOpen &&
        menuPos &&
        typeof document !== "undefined" &&
        createPortal(
          <div
            ref={menuRef}
            style={{
              position: "fixed",
              left: menuPos.left,
              bottom: menuPos.bottom,
            }}
            className="z-[9999] w-44 rounded-lg border border-[#2a2a33] bg-[#141418]/98 p-1 shadow-2xl backdrop-blur"
          >
            {availableTools.map((t) => {
              const selected = activeTool.id === t.id;
              return (
                <Button
                  key={t.id}
                  size="sm"
                  variant={selected ? "primary" : "ghost"}
                  onClick={() => activateTool(t.id)}
                  className="h-7 w-full justify-between px-2 text-[11px]"
                >
                  <span className="inline-flex items-center gap-1.5">
                    <HugeiconsIcon icon={t.icon} size={13} strokeWidth={1.8} />
                    <span>{t.label}</span>
                  </span>
                  <span
                    className={`font-mono text-[10px] ${
                      selected ? "text-[#09090b]/70" : "text-zinc-500"
                    }`}
                  >
                    {t.shortcut}
                  </span>
                </Button>
              );
            })}
          </div>,
          document.body
        )}

      {/* Fit to Screen */}
      <Tooltip label="Fit to Screen" shortcut="Shift+1">
        <Button
          size="icon"
          variant="ghost"
          onClick={onFit}
          className="h-7 w-7"
        >
          <HugeiconsIcon icon={FitToScreenIcon} size={14} strokeWidth={1.8} />
        </Button>
      </Tooltip>

      {showZoomPct && (
        <Tooltip label="Reset Zoom 100%" shortcut="Shift+0">
          <Button
            size="sm"
            variant="ghost"
            onClick={() => onInput({ type: "set_zoom", zoom: 1 })}
            className="mono h-7 px-1.5 text-[11px] text-zinc-400 hover:text-zinc-100"
          >
            {zoomPct}%
          </Button>
        </Tooltip>
      )}

      {/* Quick Crop trigger when a single layer is selected */}
      {!ce && !sb && !ve && singleSelectedId && (
        <Tooltip label="Crop on Canvas">
          <Button
            size="sm"
            variant="ghost"
            onClick={() => onInput({ type: "enter_crop_edit", node_id: singleSelectedId })}
            className="h-7 px-2 text-[11px] text-zinc-300 hover:text-white"
          >
            Crop
          </Button>
        </Tooltip>
      )}
    </div>
  );
}

/**
 * Figma-style floating viewport popup for all dynamic/contextual editing tools
 * (Vector Edit sub-tools, armed Direct Selection / Pen hints, Interactive Crop,
 * and Multi-Layer Shape Builder). In Reel mode, anchored safely above the
 * floating Play/Transport dock so it never overlaps playback controls.
 */
export function ContextualToolsPopup({
  state,
  mode,
  isMobile = false,
  onSelectTool,
  onInput,
}: ContextualToolsPopupProps) {
  const ve = state?.overlay?.vector_edit ?? null;
  const sb = state?.overlay?.shape_builder ?? null;
  const ce = state?.overlay?.crop_edit ?? null;
  const penArmed = Boolean(state?.overlay?.pen_drawing_armed);
  const directArmed = Boolean(state?.overlay?.direct_selection_armed);

  const hasContextual = Boolean(ve || sb || ce || penArmed || directArmed);
  if (!hasContextual) return null;

  const bottomClass =
    mode === "reel"
      ? isMobile
        ? "bottom-[54px]"
        : "bottom-[66px]"
      : isMobile
        ? "bottom-2"
        : "bottom-3.5";

  return (
    <div
      className={`pointer-events-auto absolute left-1/2 z-30 flex max-w-[calc(100%-24px)] -translate-x-1/2 items-center gap-1 overflow-x-auto rounded-2xl border border-white/[0.1] bg-[#111217]/95 px-2.5 py-1.5 shadow-[0_14px_36px_rgba(0,0,0,0.6),0_1px_0_rgba(255,255,255,0.06)_inset] backdrop-blur-xl ${bottomClass}`}
    >
      {/* Interactive Crop controls */}
      {ce && (
        <>
          <span className="shrink-0 px-1 text-[11px] text-zinc-400">
            Drag edges · Alt: Symmetric · Drag inside: Pan
          </span>
          <div className="mx-0.5 h-4 w-px shrink-0 bg-white/[0.1]" />
          <Tooltip label="Apply Crop" shortcut="Enter">
            <Button
              size="sm"
              variant="primary"
              onClick={() => onInput({ type: "apply_crop_edit" })}
              className="h-7 shrink-0 px-2.5 text-[11px]"
            >
              Apply
            </Button>
          </Tooltip>
          <Tooltip label="Cancel Crop" shortcut="Esc">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => onInput({ type: "cancel_crop_edit" })}
              className="h-7 shrink-0 gap-1 px-2 text-[11px] text-zinc-300 hover:text-white"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.9} />
              <span>Cancel</span>
            </Button>
          </Tooltip>
        </>
      )}

      {/* Multi-Layer Shape Builder controls */}
      {!ce && sb && (
        <>
          <span className="shrink-0 px-1 text-[11px] text-zinc-400">
            Drag: Merge · Alt: Remove
          </span>
          <div className="mx-0.5 h-4 w-px shrink-0 bg-white/[0.1]" />
          <Tooltip label="Apply Shape Builder" shortcut="Enter">
            <Button
              size="sm"
              variant="primary"
              onClick={() => onInput({ type: "apply_multi_shape_builder" })}
              className="h-7 shrink-0 px-2.5 text-[11px]"
            >
              Apply
            </Button>
          </Tooltip>
          <Tooltip label="Cancel Shape Builder" shortcut="Esc">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => onInput({ type: "cancel_multi_shape_builder" })}
              className="h-7 shrink-0 gap-1 px-2 text-[11px] text-zinc-300 hover:text-white"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.9} />
              <span>Cancel</span>
            </Button>
          </Tooltip>
        </>
      )}

      {/* Vector Edit Sub-Tools */}
      {!ce && !sb && ve && (
        <>
          {VECTOR_SUB_TOOLS.map(([toolId, label, shortcut, icon]) => (
            <Tooltip key={toolId} label={label} shortcut={shortcut}>
              <Button
                size="icon"
                variant={ve.tool === toolId ? "primary" : "ghost"}
                onClick={() => onInput({ type: "set_vector_tool", tool: toolId })}
                className="h-7 w-7 shrink-0"
              >
                <HugeiconsIcon icon={icon} size={13} strokeWidth={1.8} />
              </Button>
            </Tooltip>
          ))}
          <div className="mx-0.5 h-4 w-px shrink-0 bg-white/[0.1]" />
          <Tooltip label="Done Editing Path" shortcut="Esc">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                onInput({ type: "exit_vector_edit" });
                onSelectTool("select");
              }}
              className="h-7 shrink-0 gap-1 px-2 text-[11px] text-zinc-300 hover:text-white"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.9} />
              <span>Done</span>
            </Button>
          </Tooltip>
        </>
      )}

      {/* Armed Direct Selection or Pen Drawing hint pill */}
      {!ce && !sb && !ve && (directArmed || penArmed) && (
        <>
          <span className="inline-flex shrink-0 items-center gap-1.5 px-1 text-[11px] text-zinc-300">
            <HugeiconsIcon
              icon={penArmed ? PenTool03Icon : Cursor02Icon}
              size={13}
              strokeWidth={1.8}
              className="text-zinc-200"
            />
            <span>
              {penArmed
                ? "Pen Tool · Click to add point, drag for curve"
                : "Direct Selection · Click a vector layer to edit nodes"}
            </span>
          </span>
          <div className="mx-0.5 h-4 w-px shrink-0 bg-white/[0.1]" />
          <Tooltip label="Exit Tool" shortcut="Esc">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                onInput({ type: "exit_vector_edit" });
                onSelectTool("select");
              }}
              className="h-7 shrink-0 gap-1 px-2 text-[11px] text-zinc-300 hover:text-white"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.9} />
              <span>Done</span>
            </Button>
          </Tooltip>
        </>
      )}
    </div>
  );
}
