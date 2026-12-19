import { HugeiconsIcon } from "@hugeicons/react";
import {
  FolderOpenIcon,
  Layers01Icon,
  SparklesIcon,
  Video01Icon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import type { RecentProjectEntry, TemplateEntry } from "@/lib/rona-types";

interface LauncherViewProps {
  recent: RecentProjectEntry[];
  templates: TemplateEntry[];
  onStartMode: (mode: "forma" | "reel") => void;
  onOpenProject: (path?: string) => void;
  onApplyTemplate: (templateId: string, mode: "forma" | "reel") => void;
}

export function LauncherView({
  recent,
  templates,
  onStartMode,
  onOpenProject,
  onApplyTemplate,
}: LauncherViewProps) {
  return (
    <div className="flex flex-1 flex-col overflow-y-auto bg-zinc-950 px-8 py-10">
      <div className="mx-auto w-full max-w-5xl space-y-8">
        <div className="flex items-end justify-between border-b border-zinc-800 pb-6">
          <div>
            <h1 className="text-2xl font-bold tracking-tight text-white">Rona Studio</h1>
            <p className="mt-1 text-sm text-zinc-400">
              Schema v1 · Pilih ruang kerja untuk mulai mendesain atau mengedit video.
            </p>
          </div>
          <Button onClick={() => onOpenProject()}>
            <HugeiconsIcon icon={FolderOpenIcon} size={14} strokeWidth={1.8} /> Open .rona
          </Button>
        </div>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <button
            onClick={() => onStartMode("forma")}
            className="flex cursor-pointer flex-col items-start gap-2 rounded-xl border border-zinc-800 bg-zinc-900/70 p-5 text-left transition-colors hover:border-blue-500/70 hover:bg-zinc-900"
          >
            <HugeiconsIcon icon={Layers01Icon} size={24} strokeWidth={1.7} className="text-blue-400" />
            <div className="text-base font-semibold text-white">Forma — Design Studio</div>
            <p className="text-xs text-zinc-400">
              Fokus kanvas grafis, thumbnail, poster, social post, dan slide presentasi.
            </p>
          </button>

          <button
            onClick={() => onStartMode("reel")}
            className="flex cursor-pointer flex-col items-start gap-2 rounded-xl border border-zinc-800 bg-zinc-900/70 p-5 text-left transition-colors hover:border-emerald-500/70 hover:bg-zinc-900"
          >
            <HugeiconsIcon icon={Video01Icon} size={24} strokeWidth={1.7} className="text-emerald-400" />
            <div className="text-base font-semibold text-white">Reel — Video &amp; Motion Editor</div>
            <p className="text-xs text-zinc-400">
              Timeline multi-track penuh, keyframe &amp; easing, trim/split klip, waveform audio, dan export MP4.
            </p>
          </button>
        </div>

        {templates.length > 0 && (
          <section className="space-y-3">
            <h2 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wider text-zinc-400">
              <HugeiconsIcon icon={SparklesIcon} size={14} strokeWidth={1.8} /> Quick Templates
            </h2>
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-5">
              {templates.map((tpl) => (
                <button
                  key={tpl.id}
                  onClick={() =>
                    onApplyTemplate(
                      tpl.id,
                      tpl.category === "Video" || tpl.category === "Motion" ? "reel" : "forma"
                    )
                  }
                  className="cursor-pointer rounded-lg border border-zinc-800 bg-zinc-900/60 p-3 text-left transition-colors hover:border-blue-500/70 hover:bg-zinc-900"
                >
                  <div className="truncate text-xs font-semibold text-zinc-100">{tpl.name}</div>
                  <div className="mono mt-1 text-[10px] text-zinc-500">
                    {tpl.width}×{tpl.height} · {tpl.duration}s
                  </div>
                </button>
              ))}
            </div>
          </section>
        )}

        <section className="space-y-3">
          <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-400">
            Recent Projects
          </h2>
          {recent.length === 0 ? (
            <p className="rounded-lg border border-dashed border-zinc-800 p-4 text-xs text-zinc-500">
              Belum ada proyek tersimpan. Proyek `.rona` yang kamu simpan atau buka akan muncul di sini.
            </p>
          ) : (
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              {recent.map((r) => (
                <button
                  key={r.path}
                  onClick={() => onOpenProject(r.path)}
                  className="flex cursor-pointer items-center justify-between rounded-lg border border-zinc-800 bg-zinc-900/50 px-3.5 py-2.5 text-left transition-colors hover:border-zinc-600 hover:bg-zinc-900"
                >
                  <div className="min-w-0">
                    <div className="truncate text-xs font-medium text-zinc-100">{r.name}</div>
                    <div className="truncate text-[10px] text-zinc-500">{r.path}</div>
                  </div>
                  <span className="mono shrink-0 pl-2 text-[10px] text-zinc-400">
                    {r.width}×{r.height}
                  </span>
                </button>
              ))}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
