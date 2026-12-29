import { useMemo, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  FolderOpenIcon,
  Layers01Icon,
  SparklesIcon,
  Video01Icon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { getPlatformCapabilities } from "@/lib/platform";
import type { RecentProjectEntry, TemplateEntry } from "@/lib/rona-types";

interface LauncherViewProps {
  recent: RecentProjectEntry[];
  templates: TemplateEntry[];
  onStartMode: (mode: "forma" | "reel") => void;
  onOpenProject: (path?: string, mode?: "forma" | "reel") => void;
  onApplyTemplate: (templateId: string, mode: "forma" | "reel") => void;
}

export function LauncherView({
  recent,
  templates,
  onStartMode,
  onOpenProject,
  onApplyTemplate,
}: LauncherViewProps) {
  const caps = getPlatformCapabilities();
  const [tplFilter, setTplFilter] = useState<"all" | "forma" | "reel">("all");

  const filteredTemplates = useMemo(() => {
    if (tplFilter === "all") return templates;
    return templates.filter((tpl) => {
      const m = (tpl.mode ?? "").trim().toLowerCase();
      if (!m || m === "both") return true;
      return m === tplFilter;
    });
  }, [templates, tplFilter]);

  return (
    <div className="flex flex-1 flex-col overflow-y-auto bg-[#0e0e11] px-8 py-10">
      <div className="mx-auto w-full max-w-5xl space-y-8">
        <div className="flex items-end justify-between border-b border-[#1f1f25] pb-6">
          <div>
            <div className="flex items-center gap-2.5">
              <h1 className="text-2xl font-semibold tracking-tight text-[#fafafa]">
                Evetry Studio
              </h1>
              <span className="rounded-[5px] border border-[#23232a] bg-[#141418] px-2 py-0.5 text-[10.5px] font-medium text-[#a1a1aa]">
                {caps.badgeLabel}
              </span>
            </div>
            <p className="mt-1.5 text-[13px] text-[#71717a]">
              Pilih ruang kerja untuk mulai mendesain atau mengedit video.
            </p>
          </div>
          <Button variant="subtle" onClick={() => onOpenProject()}>
            <HugeiconsIcon icon={FolderOpenIcon} size={14} strokeWidth={1.8} />
            <span>Buka Proyek</span>
          </Button>
        </div>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <button
            type="button"
            onClick={() => onStartMode("forma")}
            className="group flex cursor-pointer flex-col items-start gap-2.5 rounded-[10px] border border-[#23232a] bg-[#141418] p-5 text-left transition-colors hover:border-[#fafafa]/45 hover:bg-[#191920]"
          >
            <div className="flex h-9 w-9 items-center justify-center rounded-[7px] border border-[#272730] bg-[#1c1c23] text-[#fafafa]">
              <HugeiconsIcon icon={Layers01Icon} size={18} strokeWidth={1.7} />
            </div>
            <div className="text-[15px] font-medium text-[#fafafa]">Forma — Design Studio</div>
            <p className="text-[12px] leading-relaxed text-[#8a8a93]">
              Kanvas grafis presisi untuk poster, thumbnail, social post, dan slide presentasi.
            </p>
          </button>

          <button
            type="button"
            onClick={() => onStartMode("reel")}
            className="group flex cursor-pointer flex-col items-start gap-2.5 rounded-[10px] border border-[#23232a] bg-[#141418] p-5 text-left transition-colors hover:border-[#fafafa]/45 hover:bg-[#191920]"
          >
            <div className="flex h-9 w-9 items-center justify-center rounded-[7px] border border-[#272730] bg-[#1c1c23] text-[#fafafa]">
              <HugeiconsIcon icon={Video01Icon} size={18} strokeWidth={1.7} />
            </div>
            <div className="text-[15px] font-medium text-[#fafafa]">
              Reel — Video &amp; Motion Editor
            </div>
            <p className="text-[12px] leading-relaxed text-[#8a8a93]">
              Timeline multi-track penuh, keyframe &amp; kurva easing, efek per-layer, audio waveform, dan ekspor video.
            </p>
          </button>
        </div>

        {templates.length > 0 && (
          <section className="space-y-3">
            <div className="flex items-center justify-between gap-3">
              <h2 className="flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-wider text-[#71717a]">
                <HugeiconsIcon icon={SparklesIcon} size={13} strokeWidth={1.8} /> Quick Templates
              </h2>
              <div className="flex items-center gap-1 rounded-[6px] border border-[#23232a] bg-[#141418] p-0.5">
                {(["all", "forma", "reel"] as const).map((tab) => (
                  <button
                    key={tab}
                    type="button"
                    onClick={() => setTplFilter(tab)}
                    className={`cursor-pointer rounded-[4px] px-2 py-0.5 text-[10.5px] font-medium capitalize transition-colors ${
                      tplFilter === tab
                        ? "bg-[#272730] text-[#fafafa]"
                        : "text-[#71717a] hover:text-[#d4d4d8]"
                    }`}
                  >
                    {tab}
                  </button>
                ))}
              </div>
            </div>
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-5">
              {filteredTemplates.map((tpl) => {
                const targetMode: "forma" | "reel" =
                  tpl.mode === "reel"
                    ? "reel"
                    : tpl.mode === "forma"
                      ? "forma"
                      : tplFilter === "reel"
                        ? "reel"
                        : "forma";
                const badge =
                  tpl.mode === "reel" ? "Reel" : tpl.mode === "forma" ? "Forma" : "Blank";

                return (
                  <button
                    key={tpl.id}
                    type="button"
                    onClick={() => onApplyTemplate(tpl.id, targetMode)}
                    className="cursor-pointer rounded-[8px] border border-[#23232a] bg-[#141418] p-3 text-left transition-colors hover:border-[#fafafa]/40 hover:bg-[#191920]"
                  >
                    <div className="flex items-center justify-between gap-1.5">
                      <div className="truncate text-[12px] font-medium text-[#fafafa]">
                        {tpl.name}
                      </div>
                      <span className="shrink-0 rounded border border-[#23232a] bg-[#0e0e12] px-1 py-[1px] text-[9px] font-medium text-[#a1a1aa]">
                        {badge}
                      </span>
                    </div>
                    <div className="mt-1 text-[10.5px] text-[#71717a]">
                      {tpl.width}×{tpl.height} · {tpl.category}
                    </div>
                  </button>
                );
              })}
            </div>
          </section>
        )}

        {recent.length > 0 && (
          <section className="space-y-3">
            <h2 className="text-[11px] font-medium uppercase tracking-wider text-[#71717a]">
              Proyek Terbaru
            </h2>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              {recent.map((item) => {
                const normalizedMode = (item.mode ?? "").trim().toLowerCase();
                const entryMode: "forma" | "reel" | undefined =
                  normalizedMode === "forma" || normalizedMode === "reel"
                    ? normalizedMode
                    : undefined;
                const modeLabel =
                  entryMode === "forma" ? "Forma" : entryMode === "reel" ? "Reel" : null;

                return (
                  <button
                    key={item.path}
                    type="button"
                    onClick={() => onOpenProject(item.path, entryMode)}
                    className="flex cursor-pointer items-center justify-between rounded-[8px] border border-[#23232a] bg-[#141418] px-3.5 py-2.5 text-left transition-colors hover:border-[#fafafa]/40 hover:bg-[#191920]"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <div className="truncate text-[12px] font-medium text-[#fafafa]">
                          {item.name}
                        </div>
                        {modeLabel && (
                          <span className="shrink-0 rounded border border-[#23232a] bg-[#0e0e12] px-1 py-[1px] text-[9px] font-medium text-[#a1a1aa]">
                            {modeLabel}
                          </span>
                        )}
                      </div>
                      <div className="truncate text-[10.5px] text-[#71717a]">{item.path}</div>
                    </div>
                    <span className="shrink-0 pl-2 font-mono text-[10.5px] text-[#8a8a93]">
                      {item.width}×{item.height}
                    </span>
                  </button>
                );
              })}
            </div>
          </section>
        )}
      </div>
    </div>
  );
}
