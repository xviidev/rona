import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Cancel01Icon, SlidersHorizontalIcon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type {
  AppSettings,
  GizmoConfig,
  InteractionConfig,
  KeyChoice,
  TextResizeBehavior,
} from "@/lib/rona-types";

interface SettingsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  settings: AppSettings;
  onSave: (next: AppSettings) => void;
}

const KEY_OPTIONS: KeyChoice[] = ["shift", "alt", "ctrl", "meta"];

const DEFAULT_GIZMO: GizmoConfig = {
  show_selection_box: true,
  show_hover_box: true,
  show_member_boxes: true,
  show_corner_handles: true,
  show_edge_handles: true,
  show_rotate_handle: true,
  show_pivot_handle: true,
  show_hud: true,
  show_guides: true,
  rotate_placement: "top",
  lock_aspect_ratio: false,
  handle_hit_radius_px: 12,
  rotate_stem_px: 30,
};

const DEFAULT_INTERACTION: InteractionConfig = {
  read_only: false,
  allow_select: true,
  allow_multiselect: true,
  allow_marquee: true,
  allow_move: true,
  allow_resize: true,
  allow_rotate: true,
  allow_pivot: true,
  allow_pan: true,
  allow_zoom: true,
  allow_double_click_scope: true,
  text_resize_behavior: "hybrid",
};

export function SettingsDialog({ open, onOpenChange, settings, onSave }: SettingsDialogProps) {
  const [draft, setDraft] = useState<AppSettings>(() => ({
    ...settings,
    gizmo: { ...DEFAULT_GIZMO, ...(settings.gizmo ?? {}) },
    interaction: { ...DEFAULT_INTERACTION, ...(settings.interaction ?? {}) },
  }));

  useEffect(() => {
    if (open) {
      setDraft({
        ...settings,
        gizmo: { ...DEFAULT_GIZMO, ...(settings.gizmo ?? {}) },
        interaction: { ...DEFAULT_INTERACTION, ...(settings.interaction ?? {}) },
      });
    }
  }, [open, settings]);

  const gizmo: GizmoConfig = { ...DEFAULT_GIZMO, ...(draft.gizmo ?? {}) };
  const interaction: InteractionConfig = { ...DEFAULT_INTERACTION, ...(draft.interaction ?? {}) };

  const setGizmo = <K extends keyof GizmoConfig>(field: K, val: GizmoConfig[K]) => {
    setDraft((prev) => ({
      ...prev,
      gizmo: { ...DEFAULT_GIZMO, ...(prev.gizmo ?? {}), [field]: val },
    }));
  };

  const setInteraction = <K extends keyof InteractionConfig>(field: K, val: InteractionConfig[K]) => {
    setDraft((prev) => ({
      ...prev,
      interaction: { ...DEFAULT_INTERACTION, ...(prev.interaction ?? {}), [field]: val },
    }));
  };

  const applyPreset = (preset: "design" | "video" | "simple" | "readonly") => {
    if (preset === "design") {
      setDraft((prev) => ({ ...prev, gizmo: { ...DEFAULT_GIZMO }, interaction: { ...DEFAULT_INTERACTION } }));
    } else if (preset === "video") {
      setDraft((prev) => ({
        ...prev,
        gizmo: { ...DEFAULT_GIZMO, lock_aspect_ratio: true },
        interaction: { ...DEFAULT_INTERACTION },
      }));
    } else if (preset === "simple") {
      setDraft((prev) => ({
        ...prev,
        gizmo: {
          ...DEFAULT_GIZMO,
          show_pivot_handle: false,
          show_member_boxes: false,
          lock_aspect_ratio: true,
          handle_hit_radius_px: 18,
        },
        interaction: {
          ...DEFAULT_INTERACTION,
          allow_multiselect: false,
          allow_marquee: false,
          allow_pivot: false,
          allow_double_click_scope: false,
        },
      }));
    } else {
      setDraft((prev) => ({
        ...prev,
        gizmo: {
          ...DEFAULT_GIZMO,
          show_selection_box: false,
          show_hover_box: false,
          show_member_boxes: false,
          show_hud: false,
          show_guides: false,
        },
        interaction: { ...DEFAULT_INTERACTION, read_only: true },
      }));
    }
  };

  const setKey = (field: keyof AppSettings["keymap"], val: string) => {
    setDraft((prev) => ({ ...prev, keymap: { ...prev.keymap, [field]: val } }));
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="w-[460px]">
        <DialogHeader>
          <DialogTitle>
            <span className="flex items-center gap-2">
              <HugeiconsIcon icon={SlidersHorizontalIcon} size={15} strokeWidth={1.8} className="text-zinc-400" />
              Settings &amp; Viewport
            </span>
          </DialogTitle>
          <DialogClose className="cursor-pointer rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white">
            <HugeiconsIcon icon={Cancel01Icon} size={14} strokeWidth={1.9} />
          </DialogClose>
        </DialogHeader>

        <div className="max-h-[70vh] space-y-4 overflow-y-auto p-4 text-xs">
          <div className="space-y-1.5">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
              Viewport Preset
            </div>
            <div className="grid grid-cols-4 gap-1.5">
              {(
                [
                  ["design", "Design"],
                  ["video", "Video"],
                  ["simple", "Simple"],
                  ["readonly", "Read-Only"],
                ] as const
              ).map(([id, label]) => (
                <Button key={id} variant="default" size="sm" onClick={() => applyPreset(id)}>
                  {label}
                </Button>
              ))}
            </div>
          </div>

          <div className="space-y-2 border-t border-zinc-800 pt-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
              Viewport Interaction
            </div>
            {(
              [
                ["read_only", "Read-Only Mode (Lock All Editing)"],
                ["allow_select", "Allow Object Selection"],
                ["allow_multiselect", "Allow Multi-Select"],
                ["allow_marquee", "Allow Marquee Drag Selection"],
                ["allow_move", "Allow Move / Drag Objects"],
                ["allow_resize", "Allow Resize Handles"],
                ["allow_rotate", "Allow Rotate Handle"],
                ["allow_pivot", "Allow Pivot Drag"],
                ["allow_pan", "Allow Camera Pan"],
                ["allow_zoom", "Allow Camera Zoom"],
                ["allow_double_click_scope", "Double-Click Enter Group Scope"],
              ] as const
            ).map(([field, label]) => (
              <label key={field} className="flex cursor-pointer items-center justify-between gap-2 text-zinc-300">
                <span>{label}</span>
                <input
                  type="checkbox"
                  checked={interaction[field]}
                  onChange={(e) => setInteraction(field, e.target.checked)}
                  className="h-3.5 w-3.5 cursor-pointer rounded border-zinc-700 bg-zinc-950 accent-indigo-500"
                />
              </label>
            ))}
            <div className="flex items-center justify-between pt-0.5">
              <span className="text-zinc-300">Text Corner Resize</span>
              <select
                value={interaction.text_resize_behavior}
                onChange={(e) => setInteraction("text_resize_behavior", e.target.value as TextResizeBehavior)}
                className="h-7 cursor-pointer rounded border border-zinc-700 bg-zinc-950 px-2 text-xs text-zinc-100"
              >
                <option value="hybrid" className="bg-zinc-900 text-zinc-100">
                  Hybrid (Scale Font Size)
                </option>
                <option value="box_only" className="bg-zinc-900 text-zinc-100">
                  Box Only (Figma Style)
                </option>
              </select>
            </div>
          </div>

          <div className="space-y-2 border-t border-zinc-800 pt-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
              Viewport Gizmo
            </div>
            {(
              [
                ["show_selection_box", "Selection Outline Box"],
                ["show_hover_box", "Hover Highlight Box"],
                ["show_member_boxes", "Multi-Select Member Boxes"],
                ["show_corner_handles", "Corner Handles"],
                ["show_edge_handles", "Edge Handles (Left/Right/Top/Bottom)"],
                ["lock_aspect_ratio", "Lock Aspect Ratio on Corner (Shift = Free)"],
                ["show_rotate_handle", "Rotate Handle"],
                ["show_pivot_handle", "Pivot Handle"],
                ["show_hud", "Drag Info Pill (HUD)"],
                ["show_guides", "Smart Guides Overlay"],
              ] as const
            ).map(([field, label]) => (
              <label key={field} className="flex cursor-pointer items-center justify-between gap-2 text-zinc-300">
                <span>{label}</span>
                <input
                  type="checkbox"
                  checked={Boolean(gizmo[field])}
                  onChange={(e) => setGizmo(field, e.target.checked)}
                  className="h-3.5 w-3.5 cursor-pointer rounded border-zinc-700 bg-zinc-950 accent-indigo-500"
                />
              </label>
            ))}
            <div className="flex items-center justify-between pt-0.5">
              <span className="text-zinc-300">Rotate Handle Position</span>
              <select
                value={gizmo.rotate_placement}
                onChange={(e) => setGizmo("rotate_placement", e.target.value as "top" | "bottom")}
                className="h-7 cursor-pointer rounded border border-zinc-700 bg-zinc-950 px-2 text-xs text-zinc-100"
              >
                <option value="top" className="bg-zinc-900 text-zinc-100">
                  Top
                </option>
                <option value="bottom" className="bg-zinc-900 text-zinc-100">
                  Bottom
                </option>
              </select>
            </div>
            <label className="block space-y-1 pt-1">
              <div className="flex justify-between text-zinc-300">
                <span>Handle Hit Radius</span>
                <span className="mono">{(gizmo.handle_hit_radius_px ?? 12).toFixed(0)} px</span>
              </div>
              <input
                type="range"
                min={6}
                max={32}
                step={1}
                value={gizmo.handle_hit_radius_px ?? 12}
                onChange={(e) => setGizmo("handle_hit_radius_px", Number(e.target.value))}
                className="w-full cursor-pointer accent-indigo-500"
              />
            </label>
            <label className="block space-y-1">
              <div className="flex justify-between text-zinc-300">
                <span>Rotate Stem Distance</span>
                <span className="mono">{(gizmo.rotate_stem_px ?? 30).toFixed(0)} px</span>
              </div>
              <input
                type="range"
                min={14}
                max={64}
                step={2}
                value={gizmo.rotate_stem_px ?? 30}
                onChange={(e) => setGizmo("rotate_stem_px", Number(e.target.value))}
                className="w-full cursor-pointer accent-indigo-500"
              />
            </label>
          </div>

          <div className="space-y-2 border-t border-zinc-800 pt-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
              Magnet / Snapping
            </div>
            <label className="block space-y-1">
              <div className="flex justify-between text-zinc-300">
                <span>Position Threshold</span>
                <span className="mono">{draft.snap_threshold_px.toFixed(1)} px</span>
              </div>
              <input
                type="range"
                min={2}
                max={24}
                step={0.5}
                value={draft.snap_threshold_px}
                onChange={(e) => setDraft({ ...draft, snap_threshold_px: Number(e.target.value) })}
                className="w-full cursor-pointer accent-blue-500"
              />
            </label>
            <label className="block space-y-1">
              <div className="flex justify-between text-zinc-300">
                <span>Rotation Magnet (45° steps)</span>
                <span className="mono">{draft.angle_magnet_deg.toFixed(1)}°</span>
              </div>
              <input
                type="range"
                min={1}
                max={15}
                step={0.5}
                value={draft.angle_magnet_deg}
                onChange={(e) => setDraft({ ...draft, angle_magnet_deg: Number(e.target.value) })}
                className="w-full cursor-pointer accent-amber-400"
              />
            </label>
          </div>

          <div className="space-y-2 border-t border-zinc-800 pt-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
              Gizmo Keymap (Host-side)
            </div>
            {(
              [
                ["additive_select", "Multi-select"],
                ["constrain", "Constrain / Aspect Lock"],
                ["from_center", "Resize From Center"],
                ["bypass_snap", "Bypass Snap"],
              ] as const
            ).map(([field, label]) => (
              <div key={field} className="flex items-center justify-between">
                <span className="text-zinc-300">{label}</span>
                <select
                  value={draft.keymap[field]}
                  onChange={(e) => setKey(field, e.target.value)}
                  className="h-7 cursor-pointer rounded border border-zinc-700 bg-zinc-950 px-2 text-xs text-zinc-100 uppercase"
                >
                  {KEY_OPTIONS.map((k) => (
                    <option key={k} value={k} className="bg-zinc-900 text-zinc-100">
                      {k}
                    </option>
                  ))}
                </select>
              </div>
            ))}
          </div>
        </div>

        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              onSave(draft);
              onOpenChange(false);
            }}
          >
            Save Settings
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
