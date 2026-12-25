import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Copy01Icon, SparklesIcon, UndoIcon } from "@hugeicons/core-free-icons";
import { ToolCallCard } from "./ToolCallCard";
import type { AiAgentToolStep } from "@/lib/rona-types";

export interface CopilotMessageItem {
  id: string;
  role: "user" | "assistant";
  content: string;
  steps?: AiAgentToolStep[];
  mutated?: boolean;
  model?: string;
  error?: boolean;
  createdAt: number;
}

function renderInlineMarkdown(text: string): React.ReactNode[] {
  const tokens = text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
  return tokens.map((tok, i) => {
    if (tok.startsWith("**") && tok.endsWith("**") && tok.length > 4) {
      return (
        <strong key={i} className="font-semibold text-[#fafafa]">
          {tok.slice(2, -2)}
        </strong>
      );
    }
    if (tok.startsWith("`") && tok.endsWith("`") && tok.length > 2) {
      return (
        <code
          key={i}
          className="rounded border border-[#27272f] bg-[#16161c] px-1 py-0.5 font-mono text-[11px] text-[#e4e4e7]"
        >
          {tok.slice(1, -1)}
        </code>
      );
    }
    return tok;
  });
}

function CodeBlock({ code, lang }: { code: string; lang: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="my-2 overflow-hidden rounded-lg border border-[#23232b] bg-[#09090c]">
      <div className="flex items-center justify-between border-b border-[#1d1d24] bg-[#111116] px-2.5 py-1">
        <span className="font-mono text-[10px] text-[#71717a]">{lang || "code"}</span>
        <button
          type="button"
          onClick={() => {
            void navigator.clipboard?.writeText(code);
            setCopied(true);
            setTimeout(() => setCopied(false), 1400);
          }}
          className="flex items-center gap-1 text-[10px] text-[#a1a1aa] hover:text-[#fafafa]"
        >
          <HugeiconsIcon icon={Copy01Icon} size={11} strokeWidth={1.8} />
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <pre className="max-h-60 overflow-auto p-2.5 font-mono text-[11px] leading-relaxed text-[#d4d4d8] select-text">
        {code}
      </pre>
    </div>
  );
}

function MarkdownBody({ content }: { content: string }) {
  const segments = content.split(/(```[\s\S]*?```)/g);
  return (
    <div className="space-y-1.5 text-[12.5px] leading-[1.55] text-[#d4d4d8] select-text">
      {segments.map((seg, idx) => {
        if (seg.startsWith("```") && seg.endsWith("```")) {
          const inner = seg.slice(3, -3);
          const nl = inner.indexOf("\n");
          const lang = nl >= 0 ? inner.slice(0, nl).trim() : "";
          const code = nl >= 0 ? inner.slice(nl + 1).trimEnd() : inner.trim();
          return <CodeBlock key={idx} code={code} lang={lang} />;
        }
        const lines = seg.split("\n");
        return (
          <div key={idx} className="space-y-1">
            {lines.map((line, li) => {
              const trimmed = line.trim();
              if (!trimmed) return <div key={li} className="h-1" />;
              if (trimmed.startsWith("### ")) {
                return (
                  <h4 key={li} className="pt-1 text-[12.5px] font-semibold text-[#fafafa]">
                    {renderInlineMarkdown(trimmed.slice(4))}
                  </h4>
                );
              }
              if (trimmed.startsWith("## ")) {
                return (
                  <h3 key={li} className="pt-1 text-[13px] font-semibold text-[#fafafa]">
                    {renderInlineMarkdown(trimmed.slice(3))}
                  </h3>
                );
              }
              if (trimmed.startsWith("- ") || trimmed.startsWith("* ")) {
                return (
                  <div key={li} className="flex items-start gap-2 pl-1">
                    <span className="mt-[7px] h-1 w-1 shrink-0 rounded-full bg-[#71717a]" />
                    <span className="min-w-0 flex-1">{renderInlineMarkdown(trimmed.slice(2))}</span>
                  </div>
                );
              }
              return <p key={li}>{renderInlineMarkdown(line)}</p>;
            })}
          </div>
        );
      })}
    </div>
  );
}

export function Message({
  item,
  onUndo,
}: {
  item: CopilotMessageItem;
  onUndo?: () => void;
}) {
  const [copied, setCopied] = useState(false);

  if (item.role === "user") {
    return (
      <div className="flex justify-end">
        <div className="max-w-[85%] rounded-2xl rounded-br-sm border border-[#2a2a33] bg-[#1a1a21] px-3.5 py-2 text-[12.5px] leading-[1.5] text-[#fafafa] select-text">
          {item.content}
        </div>
      </div>
    );
  }

  return (
    <div className="group space-y-2">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <div className="flex h-5 w-5 items-center justify-center rounded-md border border-[#27272f] bg-[#141419] text-[#fafafa]">
            <HugeiconsIcon icon={SparklesIcon} size={11} strokeWidth={1.9} />
          </div>
          <span className="text-[11.5px] font-medium text-[#e4e4e7]">Copilot</span>
          {item.model && (
            <span className="rounded border border-[#22222a] bg-[#121217] px-1.5 py-0.5 font-mono text-[9.5px] text-[#71717a]">
              {item.model}
            </span>
          )}
        </div>
        <div className="flex items-center gap-1 opacity-0 transition-opacity group-hover:opacity-100">
          <button
            type="button"
            onClick={() => {
              void navigator.clipboard?.writeText(item.content);
              setCopied(true);
              setTimeout(() => setCopied(false), 1200);
            }}
            className="flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-[#71717a] hover:bg-[#191920] hover:text-[#e4e4e7]"
          >
            <HugeiconsIcon icon={Copy01Icon} size={11} strokeWidth={1.8} />
            {copied ? "Copied" : "Copy"}
          </button>
        </div>
      </div>

      {/* Tool Call Steps */}
      {item.steps && item.steps.length > 0 && (
        <div className="space-y-1.5 pl-7">
          {item.steps.map((step) => (
            <ToolCallCard key={step.id} step={step} />
          ))}
        </div>
      )}

      {/* Assistant Prose */}
      <div className="pl-7">
        {item.error ? (
          <div className="rounded-lg border border-[#ef4444]/40 bg-[#ef4444]/10 px-3 py-2 text-[12px] text-[#fca5a5] select-text">
            {item.content}
          </div>
        ) : (
          <MarkdownBody content={item.content} />
        )}

        {item.mutated && onUndo && (
          <div className="mt-2 flex items-center gap-2">
            <span className="inline-flex items-center gap-1.5 rounded-md border border-[#25252e] bg-[#131318] px-2 py-0.5 text-[10.5px] text-[#a1a1aa]">
              <span className="h-1.5 w-1.5 rounded-full bg-[#e4e4e7]" />
              Scene updated
            </span>
            <button
              type="button"
              onClick={onUndo}
              className="inline-flex items-center gap-1 rounded-md border border-[#272730] bg-[#16161c] px-2 py-0.5 text-[10.5px] font-medium text-[#d4d4d8] transition-colors hover:border-[#3f3f4a] hover:bg-[#1f1f27] hover:text-[#fafafa]"
            >
              <HugeiconsIcon icon={UndoIcon} size={11} strokeWidth={1.8} />
              Undo
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
