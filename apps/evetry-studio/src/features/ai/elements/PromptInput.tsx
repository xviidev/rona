import { useRef, useEffect } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { SentIcon, Settings01Icon } from "@hugeicons/core-free-icons";

export interface PromptInputProps {
  value: string;
  onChange: (next: string) => void;
  onSubmit: () => void;
  disabled?: boolean;
  loading?: boolean;
  contextLabel: string;
  modelLabel: string | null;
  onOpenSettings: () => void;
}

export function PromptInput({
  value,
  onChange,
  onSubmit,
  disabled = false,
  loading = false,
  contextLabel,
  modelLabel,
  onOpenSettings,
}: PromptInputProps) {
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 140)}px`;
  }, [value]);

  const canSend = !disabled && !loading && value.trim().length > 0;

  return (
    <div className="rounded-xl border border-[#26262f] bg-[#111116] transition-colors focus-within:border-[#3f3f4c]">
      {/* Context & Model Header Strip */}
      <div className="flex items-center justify-between gap-2 border-b border-[#1c1c23] px-3 py-1.5">
        <span className="truncate text-[10.5px] text-[#71717a]">{contextLabel}</span>
        <button
          type="button"
          onClick={onOpenSettings}
          title="Configure AI Provider & Model"
          className="flex shrink-0 items-center gap-1 rounded-md border border-[#24242d] bg-[#16161c] px-1.5 py-0.5 font-mono text-[10px] text-[#a1a1aa] transition-colors hover:border-[#3f3f4a] hover:text-[#fafafa]"
        >
          <HugeiconsIcon icon={Settings01Icon} size={10} strokeWidth={1.8} />
          <span className="max-w-[140px] truncate">{modelLabel ?? "Configure AI"}</span>
        </button>
      </div>

      {/* Textarea */}
      <textarea
        ref={textareaRef}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            if (canSend) onSubmit();
          }
        }}
        rows={2}
        disabled={loading}
        placeholder={
          disabled
            ? "Configure an AI provider in Settings to start chatting..."
            : "Ask Copilot to edit, animate, style, or build on this scene..."
        }
        className="w-full resize-none bg-transparent px-3 pt-2.5 pb-1 text-[12.5px] leading-relaxed text-[#fafafa] placeholder-[#52525b] focus:outline-none disabled:opacity-50"
      />

      {/* Footer Controls */}
      <div className="flex items-center justify-between px-2.5 pb-2 pt-1">
        <span className="text-[10px] text-[#52525b]">
          Enter to send · Shift+Enter for newline
        </span>
        <button
          type="button"
          disabled={!canSend}
          onClick={onSubmit}
          aria-label="Send message"
          className={
            canSend
              ? "flex h-7 items-center gap-1.5 rounded-lg bg-[#fafafa] px-2.5 text-[11.5px] font-medium text-[#09090b] transition-colors hover:bg-[#e4e4e7]"
              : "flex h-7 items-center gap-1.5 rounded-lg bg-[#1d1d24] px-2.5 text-[11.5px] font-medium text-[#52525b] cursor-not-allowed"
          }
        >
          {loading ? (
            <>
              <span className="h-3 w-3 animate-spin rounded-full border-2 border-[#71717a] border-t-transparent" />
              <span>Working</span>
            </>
          ) : (
            <>
              <span>Send</span>
              <HugeiconsIcon icon={SentIcon} size={12} strokeWidth={2} />
            </>
          )}
        </button>
      </div>
    </div>
  );
}
