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

interface EditorToolbarProps {
  state: StudioState | null;
  toolMode: CanvasToolMode;
  onSelectTool: (mode: CanvasToolMode) => void;
  onFit: () => void;
  onInput: (input: ViewportInput) => void;
  showZoomPct?: boolean;
}

const CANVAS_TOOLS = [
  { id: "select", label: "Select", shortcut: "V", icon: MousePointerIcon },
  { id: "hand", label: "Hand", shortcut: "H", icon: HandIcon },
  { id: "scale", label: "Scale", shortcut: "K", icon: ImageUpscaleIcon },
] as const;

const VECTOR_SUB_TOOLS: readonly (readonly [
  VectorEditTool,
  string,
  string,
  typeof DashedLineCircleIcon,
])[] = [
  ["lasso", "Lasso", "L", DashedLineCircleIcon],
  ["cut", "Add Node", "C", AddCircleIcon],
  ["erase", "Remove", "E", MinusSignCircleIcon],
  ["bend", "Bend", "B", BendToolIcon],
  ["variable_width", "Variable Width", "Shift+W", DiameterIcon],
];

export function EditorToolbar({
  state,
  toolMode,
  onSelectTool,
  onFit,
  onInput,
  showZoomPct = true,
}: EditorToolbarProps) {
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [menuPos, setMenuPos] = useState<{ left: number; bottom: number } | null>(null);
  const triggerRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const openDropdown = useCallback(() => {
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
  const directActive = directArmed || ve?.tool === "move";
  const penActive = penArmed || ve?.tool === "pen";
  const activeCanvasTool =
    CANVAS_TOOLS.find((t) => t.id === toolMode) ?? CANVAS_TOOLS[0];
  const zoomPct = Math.round((state?.camera.zoom ?? 1) * 100);

  return (
    <div className="flex shrink-0 items-center gap-1">
      {/* V / H / K Dropdown (portaled so overflow-x-auto never clips it) */}
      <div ref={triggerRef} className="inline-flex items-center">
        <Tooltip label={`${activeCanvasTool.label} Tools`} shortcut={activeCanvasTool.shortcut}>
          <Button
            size="sm"
            variant={!directActive && !penActive && !ve ? "active" : "ghost"}
            onClick={openDropdown}
            className="h-7 gap-1 px-1.5"
          >
            <HugeiconsIcon icon={activeCanvasTool.icon} size={14} strokeWidth={1.8} />
            <HugeiconsIcon icon={ArrowDown01Icon} size={11} strokeWidth={1.9} className="text-zinc-400" />
          </Button>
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
            className="z-[9999] w-36 rounded-lg border border-[#2a2a33] bg-[#141418]/98 p-1 shadow-2xl backdrop-blur"
          >
            {CANVAS_TOOLS.map((t) => {
              const selected = toolMode === t.id && !directActive && !penActive && !ve;
              return (
                <Button
                  key={t.id}
                  size="sm"
                  variant={selected ? "primary" : "ghost"}
                  onClick={() => {
                    if (ve || penArmed || directArmed) {
                      onInput({ type: "exit_vector_edit" });
                    }
                    onSelectTool(t.id);
                    setDropdownOpen(false);
                  }}
                  className="h-7 w-full justify-between px-2 text-[11px]"
                >
                  <span className="inline-flex items-center gap-1.5">
                    <HugeiconsIcon icon={t.icon} size={13} strokeWidth={1.8} />
                    <span>{t.label}</span>
                  </span>
                  <span className={`font-mono text-[10px] ${selected ? "text-[#09090b]/70" : "text-zinc-500"}`}>
                    {t.shortcut}
                  </span>
                </Button>
              );
            })}
          </div>,
          document.body
        )}

      {/* Fit to Screen (separate button) */}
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

      <div className="mx-0.5 h-4 w-px bg-zinc-800" />

      {/* Direct Selection (A) — works directly on canvas shapes without Edit Path button */}
      <Tooltip label="Direct Selection" shortcut="A">
        <Button
          size="icon"
          variant={directActive ? "primary" : "ghost"}
          onClick={() => {
            onSelectTool("select");
            onInput({ type: "start_direct_selection" });
          }}
          className="h-7 w-7"
        >
          <HugeiconsIcon icon={Cursor02Icon} size={14} strokeWidth={1.8} />
        </Button>
      </Tooltip>

      {/* Pen Tool (P) — creates new standalone Path node */}
      <Tooltip label="Pen Tool" shortcut="P">
        <Button
          size="icon"
          variant={penActive ? "primary" : "ghost"}
          onClick={() => {
            onSelectTool("select");
            onInput({ type: "start_pen_drawing" });
          }}
          className="h-7 w-7"
        >
          <HugeiconsIcon icon={PenTool03Icon} size={14} strokeWidth={1.8} />
        </Button>
      </Tooltip>

      {/* Contextual Interactive Crop controls */}
      {ce && (
        <>
          <div className="mx-0.5 h-4 w-px bg-zinc-800" />
          <span className="px-1 text-[11px] text-zinc-400">
            Drag edges · Alt: Symmetric · Drag inside: Pan
          </span>
          <Tooltip label="Apply Crop" shortcut="Enter">
            <Button
              size="sm"
              variant="primary"
              onClick={() => onInput({ type: "apply_crop_edit" })}
              className="h-7 px-2 text-[11px]"
            >
              Apply
            </Button>
          </Tooltip>
          <Tooltip label="Cancel Crop" shortcut="Esc">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => onInput({ type: "cancel_crop_edit" })}
              className="h-7 gap-1 px-2 text-[11px] text-zinc-300 hover:text-white"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.9} />
              <span>Cancel</span>
            </Button>
          </Tooltip>
        </>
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

      {/* Contextual Multi-Layer Shape Builder controls */}
      {sb && (
        <>
          <div className="mx-0.5 h-4 w-px bg-zinc-800" />
          <span className="px-1 text-[11px] text-zinc-400">
            Drag: Merge · Alt: Remove
          </span>
          <Tooltip label="Apply Shape Builder" shortcut="Enter">
            <Button
              size="sm"
              variant="primary"
              onClick={() => onInput({ type: "apply_multi_shape_builder" })}
              className="h-7 px-2 text-[11px]"
            >
              Apply
            </Button>
          </Tooltip>
          <Tooltip label="Cancel Shape Builder" shortcut="Esc">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => onInput({ type: "cancel_multi_shape_builder" })}
              className="h-7 gap-1 px-2 text-[11px] text-zinc-300 hover:text-white"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.9} />
              <span>Cancel</span>
            </Button>
          </Tooltip>
        </>
      )}

      {/* Contextual Vector Sub-Tools when editing a path */}
      {ve && (
        <>
          <div className="mx-0.5 h-4 w-px bg-zinc-800" />
          {VECTOR_SUB_TOOLS.map(([toolId, label, shortcut, icon]) => (
            <Tooltip key={toolId} label={label} shortcut={shortcut}>
              <Button
                size="icon"
                variant={ve.tool === toolId ? "primary" : "ghost"}
                onClick={() => onInput({ type: "set_vector_tool", tool: toolId })}
                className="h-7 w-7"
              >
                <HugeiconsIcon icon={icon} size={13} strokeWidth={1.8} />
              </Button>
            </Tooltip>
          ))}
          <Tooltip label="Done Editing Path" shortcut="Esc">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => onInput({ type: "exit_vector_edit" })}
              className="h-7 gap-1 px-2 text-[11px] text-zinc-300 hover:text-white"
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
