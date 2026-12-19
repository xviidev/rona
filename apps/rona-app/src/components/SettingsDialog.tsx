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
import type { AppSettings, KeyChoice } from "@/lib/rona-types";

interface SettingsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  settings: AppSettings;
  onSave: (next: AppSettings) => void;
}

const KEY_OPTIONS: KeyChoice[] = ["shift", "alt", "ctrl", "meta"];

export function SettingsDialog({ open, onOpenChange, settings, onSave }: SettingsDialogProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);

  useEffect(() => {
    if (open) setDraft(settings);
  }, [open, settings]);

  const setKey = (field: keyof AppSettings["keymap"], val: string) => {
    setDraft((prev) => ({ ...prev, keymap: { ...prev.keymap, [field]: val } }));
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="w-[420px]">
        <DialogHeader>
          <DialogTitle>
            <span className="flex items-center gap-2">
              <HugeiconsIcon icon={SlidersHorizontalIcon} size={15} strokeWidth={1.8} className="text-zinc-400" />
              Settings &amp; Shortcuts
            </span>
          </DialogTitle>
          <DialogClose className="cursor-pointer rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white">
            <HugeiconsIcon icon={Cancel01Icon} size={14} strokeWidth={1.9} />
          </DialogClose>
        </DialogHeader>

        <div className="space-y-4 p-4 text-xs">
          <div className="space-y-2">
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
