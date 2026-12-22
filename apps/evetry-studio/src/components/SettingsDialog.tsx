import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Cancel01Icon, SlidersHorizontalIcon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { RonaSelect } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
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
  require_modifier_for_pivot: true,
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
                ["require_modifier_for_pivot", "Require Key for Pivot"],
                ["allow_pan", "Allow Camera Pan"],
                ["allow_zoom", "Allow Camera Zoom"],
                ["allow_double_click_scope", "Double-Click Enter Group Scope"],
              ] as const
            ).map(([field, label]) => (
              <SwitchRow
                key={field}
                label={label}
                checked={Boolean(interaction[field])}
                onCheckedChange={(v) => setInteraction(field, v)}
              />
            ))}
            <div className="flex items-center justify-between gap-2 pt-0.5">
              <span className="text-[11.5px] text-[#8a8a93]">Text Corner Resize</span>
              <div className="w-[180px] shrink-0">
                <RonaSelect
                  value={interaction.text_resize_behavior}
                  onChange={(v) => setInteraction("text_resize_behavior", v as TextResizeBehavior)}
                  options={[
                    { value: "hybrid", label: "Hybrid (Scale Font Size)" },
                    { value: "box_only", label: "Box Only (Figma Style)" },
                  ]}
                />
              </div>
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
              <SwitchRow
                key={field}
                label={label}
                checked={Boolean(gizmo[field])}
                onCheckedChange={(v) => setGizmo(field, v)}
              />
            ))}
            <div className="flex items-center justify-between gap-2 pt-0.5">
              <span className="text-[11.5px] text-[#8a8a93]">Rotate Handle Position</span>
              <div className="w-[128px] shrink-0">
                <RonaSelect
                  value={gizmo.rotate_placement}
                  onChange={(v) => setGizmo("rotate_placement", v as "top" | "bottom")}
                  options={[
                    { value: "top", label: "Top" },
                    { value: "bottom", label: "Bottom" },
                  ]}
                />
              </div>
            </div>
            <StackedSliderRow
              label="Handle Hit Radius"
              value={gizmo.handle_hit_radius_px ?? 12}
              min={6}
              max={32}
              step={1}
              suffix=" px"
              decimals={0}
              onChange={(v) => setGizmo("handle_hit_radius_px", v)}
            />
            <StackedSliderRow
              label="Rotate Stem Distance"
              value={gizmo.rotate_stem_px ?? 30}
              min={14}
              max={64}
              step={2}
              suffix=" px"
              decimals={0}
              onChange={(v) => setGizmo("rotate_stem_px", v)}
            />
          </div>

          <div className="space-y-2 border-t border-[#202026] pt-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#8a8a93]">
              Magnet / Snapping
            </div>
            <StackedSliderRow
              label="Position Threshold"
              value={draft.snap_threshold_px}
              min={2}
              max={24}
              step={0.5}
              suffix=" px"
              decimals={1}
              onChange={(v) => setDraft({ ...draft, snap_threshold_px: v })}
            />
            <StackedSliderRow
              label="Rotation Magnet (45° steps)"
              value={draft.angle_magnet_deg}
              min={1}
              max={15}
              step={0.5}
              suffix="°"
              decimals={1}
              onChange={(v) => setDraft({ ...draft, angle_magnet_deg: v })}
            />
          </div>

          <div className="space-y-2 border-t border-[#202026] pt-3">
            <div className="text-[11px] font-semibold uppercase tracking-wider text-[#8a8a93]">
              Gizmo Keymap (Host-side)
            </div>
            {(
              [
                ["additive_select", "Multi-select"],
                ["constrain", "Constrain / Aspect Lock"],
                ["from_center", "Resize From Center"],
                ["bypass_snap", "Bypass Snap"],
                ["edit_pivot", "Pivot Drag (Hold)"],
              ] as const
            ).map(([field, label]) => (
              <div key={field} className="flex items-center justify-between gap-2">
                <span className="text-[11.5px] text-[#8a8a93]">{label}</span>
                <div className="w-[128px] shrink-0">
                  <RonaSelect
                    value={draft.keymap[field] ?? "alt"}
                    onChange={(v) => setKey(field, v)}
                    options={KEY_OPTIONS.map((k) => ({ value: k, label: k.toUpperCase() }))}
                  />
                </div>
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
