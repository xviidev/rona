import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowDown01Icon, CodeIcon } from "@hugeicons/core-free-icons";
import type { AiAgentToolStep } from "@/lib/rona-types";

const TOOL_LABELS: Record<string, string> = {
  inspect_project: "Inspect Project",
  get_rona_api: "Read Scripting API",
  run_rona_script: "Execute Scene Script",
  list_effects: "List Effects Catalog",
  edit_clip: "Edit Timeline Clip",
  auto_subtitle: "Generate Subtitles",
  generate_image_asset: "Generate Image Asset",
  list_ai_providers: "List AI Providers",
};

function formatToolName(name: string): string {
  return (
    TOOL_LABELS[name] ??
    name
      .split("_")
      .map((w) => (w ? w[0].toUpperCase() + w.slice(1) : ""))
      .join(" ")
  );
}

export function ToolCallCard({ step }: { step: AiAgentToolStep }) {
  const [expanded, setExpanded] = useState(false);

  const scriptPreview =
    step.name === "run_rona_script" && typeof step.arguments?.script === "string"
      ? step.arguments.script
      : null;

  return (
    <div className="overflow-hidden rounded-lg border border-[#22222a] bg-[#101014]">
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        className="flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left transition-colors hover:bg-[#15151b]"
      >
        <div className="flex min-w-0 items-center gap-2">
          <span
            className={
              step.ok
                ? "h-1.5 w-1.5 shrink-0 rounded-full bg-[#e4e4e7]"
                : "h-1.5 w-1.5 shrink-0 rounded-full bg-[#ef4444]"
            }
          />
          <HugeiconsIcon
            icon={CodeIcon}
            size={12}
            strokeWidth={1.8}
            className="shrink-0 text-[#71717a]"
          />
          <span className="truncate text-[11.5px] font-medium text-[#e4e4e7]">
            {formatToolName(step.name)}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <span className="font-mono text-[10px] text-[#71717a]">{step.duration_ms}ms</span>
          <span
            className={
              step.ok
                ? "rounded border border-[#27272f] bg-[#18181e] px-1.5 py-0.5 text-[9.5px] font-medium text-[#a1a1aa]"
                : "rounded border border-[#ef4444]/40 bg-[#ef4444]/10 px-1.5 py-0.5 text-[9.5px] font-medium text-[#fca5a5]"
            }
          >
            {step.ok ? "Done" : "Error"}
          </span>
          <HugeiconsIcon
            icon={ArrowDown01Icon}
            size={12}
            strokeWidth={1.8}
            className={
              expanded
                ? "rotate-180 text-[#71717a] transition-transform"
                : "text-[#71717a] transition-transform"
            }
          />
        </div>
      </button>

      {expanded && (
        <div className="space-y-2 border-t border-[#1d1d24] bg-[#0b0b0e] p-2.5 text-[11px]">
          {scriptPreview ? (
            <div>
              <div className="mb-1 text-[10px] font-medium uppercase tracking-wider text-[#71717a]">
                Script
              </div>
              <pre className="max-h-48 overflow-auto rounded-md border border-[#1f1f27] bg-[#09090c] p-2 font-mono text-[10.5px] leading-relaxed text-[#d4d4d8] select-text">
                {scriptPreview}
              </pre>
            </div>
          ) : (
            <div>
              <div className="mb-1 text-[10px] font-medium uppercase tracking-wider text-[#71717a]">
                Arguments
              </div>
              <pre className="max-h-36 overflow-auto rounded-md border border-[#1f1f27] bg-[#09090c] p-2 font-mono text-[10.5px] leading-relaxed text-[#a1a1aa] select-text">
                {JSON.stringify(step.arguments, null, 2)}
              </pre>
            </div>
          )}

          <div>
            <div className="mb-1 text-[10px] font-medium uppercase tracking-wider text-[#71717a]">
              Result
            </div>
            <pre className="max-h-40 overflow-auto rounded-md border border-[#1f1f27] bg-[#09090c] p-2 font-mono text-[10.5px] leading-relaxed text-[#a1a1aa] select-text">
              {typeof step.output === "string"
                ? step.output
                : JSON.stringify(step.output, null, 2)}
            </pre>
          </div>
        </div>
      )}
    </div>
  );
}
