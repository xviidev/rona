import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Cancel01Icon, Download01Icon } from "@hugeicons/core-free-icons";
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

export type ExportFormat = "png" | "mp4" | "wav" | "seq";

interface ExportDialogProps {
  format: ExportFormat | null;
  exporting: boolean;
  onClose: () => void;
  onConfirm: (format: ExportFormat, targetPath: string) => void;
}

const META: Record<ExportFormat, { title: string; label: string; defaultPath: string; hint: string }> = {
  png: {
    title: "Export PNG",
    label: "Output PNG file path",
    defaultPath: "render.png",
    hint: "Renders the current playhead frame on a background thread.",
  },
  mp4: {
    title: "Export Video MP4",
    label: "Output MP4 file path",
    defaultPath: "output.mp4",
    hint: "Renders frames + audio mixdown and encodes via FFmpeg in the background.",
  },
  wav: {
    title: "Export Audio WAV",
    label: "Output WAV file path",
    defaultPath: "mixdown.wav",
    hint: "Mixes down active audio layers to 48kHz stereo WAV.",
  },
  seq: {
    title: "Export PNG Sequence",
    label: "Output folder path",
    defaultPath: "frames",
    hint: "Saves frame_00001.png, frame_00002.png, ... in the target folder.",
  },
};

export function ExportDialog({
  format,
  exporting,
  onClose,
  onConfirm,
}: ExportDialogProps) {
  const [targetPath, setTargetPath] = useState("");

  useEffect(() => {
    if (format) {
      setTargetPath(META[format].defaultPath);
    }
  }, [format]);

  const meta = format ? META[format] : null;

  return (
    <Dialog
      open={format !== null}
      onOpenChange={(open) => {
        if (!open && !exporting) onClose();
      }}
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            <span className="flex items-center gap-2">
              <HugeiconsIcon icon={Download01Icon} size={15} strokeWidth={1.8} className="text-blue-400" />
              {meta?.title ?? "Export"}
            </span>
          </DialogTitle>
          <DialogClose
            className="cursor-pointer rounded p-1 text-zinc-400 hover:bg-zinc-800 hover:text-white disabled:opacity-40"
            disabled={exporting}
          >
            <HugeiconsIcon icon={Cancel01Icon} size={14} strokeWidth={1.9} />
          </DialogClose>
        </DialogHeader>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!format || exporting) return;
            const trimmed = targetPath.trim();
            if (!trimmed) return;
            onConfirm(format, trimmed);
          }}
        >
          <div className="space-y-3 p-4 text-xs">
            <label className="block space-y-1">
              <span className="text-[11px] text-zinc-400">{meta?.label}</span>
              <Input
                autoFocus
                disabled={exporting}
                value={targetPath}
                onChange={(e) => setTargetPath(e.target.value)}
                placeholder={meta?.defaultPath}
                className="mono"
              />
            </label>
            <p className="text-[11px] text-zinc-400">{meta?.hint}</p>
          </div>

          <DialogFooter>
            <Button type="button" variant="ghost" disabled={exporting} onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={exporting || !targetPath.trim()}>
              {exporting ? "Exporting..." : "Export"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
