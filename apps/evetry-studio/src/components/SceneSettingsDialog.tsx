import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Cancel01Icon, Settings01Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { ColorPickerRow } from "@/components/ui/color-picker";
import type { StudioState } from "@/lib/rona-types";

interface SceneSettingsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  state: StudioState | null;
  mode?: "forma" | "reel";
  onApply: (patch: Record<string, unknown>) => void;
}

const PRESETS = [
  { label: "16:9 FHD", w: 1920, h: 1080 },
  { label: "16:9 HD", w: 1280, h: 720 },
  { label: "9:16 Reels", formaLabel: "9:16 Portrait", w: 1080, h: 1920 },
  { label: "1:1 Square", w: 1080, h: 1080 },
];

export function SceneSettingsDialog({
  open,
  onOpenChange,
  state,
  mode = "reel",
  onApply,
}: SceneSettingsDialogProps) {
  const [name, setName] = useState("Rona Scene");
  const [width, setWidth] = useState(1280);
  const [height, setHeight] = useState(720);
  const [fps, setFps] = useState(30);
  const [duration, setDuration] = useState(6);
  const [bgHex, setBgHex] = useState("#0e131f");

  useEffect(() => {
    if (open && state) {
      setName(state.scene.name);
      setWidth(state.scene.width);
      setHeight(state.scene.height);
      setFps(state.scene.fps);
      setDuration(state.scene.duration);
      setBgHex((state.scene.bg_hex ?? "#0e131f").slice(0, 7));
    }
  }, [open, state]);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            <span className="flex items-center gap-2">
              <HugeiconsIcon icon={Settings01Icon} size={15} strokeWidth={1.8} className="text-zinc-400" />
              {mode === "forma" ? "Canvas Settings" : "Scene Settings"}
            </span>
          </DialogTitle>
          <DialogClose className="cursor-pointer rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white">
            <HugeiconsIcon icon={Cancel01Icon} size={14} strokeWidth={1.9} />
          </DialogClose>
        </DialogHeader>

        <div className="space-y-3 p-4 text-xs">
          <div className="flex flex-wrap gap-1.5">
            {PRESETS.map((p) => {
              const label = mode === "forma" && "formaLabel" in p ? p.formaLabel : p.label;
              return (
                <Button
                  key={p.label}
                  size="sm"
                  onClick={() => {
                    setWidth(p.w);
                    setHeight(p.h);
                  }}
                >
                  {label}
                </Button>
              );
            })}
          </div>

          <label className="block space-y-1">
            <span className="text-[11px] text-zinc-400">Name</span>
            <Input value={name} onChange={(e) => setName(e.target.value)} />
          </label>

          <div className="grid grid-cols-2 gap-2">
            <label className="space-y-1">
              <span className="text-[11px] text-zinc-400">Width</span>
              <Input type="number" className="mono" value={width} onChange={(e) => setWidth(Number(e.target.value))} />
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-zinc-400">Height</span>
              <Input type="number" className="mono" value={height} onChange={(e) => setHeight(Number(e.target.value))} />
            </label>
            {mode !== "forma" && (
              <>
                <label className="space-y-1">
                  <span className="text-[11px] text-zinc-400">FPS</span>
                  <Input type="number" className="mono" value={fps} onChange={(e) => setFps(Number(e.target.value))} />
                </label>
                <label className="space-y-1">
                  <span className="text-[11px] text-zinc-400">Duration (s)</span>
                  <Input
                    type="number"
                    step={0.1}
                    className="mono"
                    value={duration}
                    onChange={(e) => setDuration(Number(e.target.value))}
                  />
                </label>
              </>
            )}
          </div>

          <ColorPickerRow
            label="Background"
            value={bgHex}
            onChange={(hex) => setBgHex(hex)}
          />
        </div>

        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              onApply(
                mode === "forma"
                  ? { name, width, height, bg_hex: bgHex }
                  : { name, width, height, fps, duration, bg_hex: bgHex }
              );
              onOpenChange(false);
            }}
          >
            Apply
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
