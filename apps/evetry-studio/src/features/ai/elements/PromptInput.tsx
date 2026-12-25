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
    el.style.height = `${Math.min(el.scrollHeight, 128)}px`;
  }, [value]);

  const canSend = !loading && value.trim().length > 0;

  return (
    <div className="rounded-[6px] border border-[#23232a] bg-[#141418] transition-colors focus-within:border-[#3b3b47]">
      {/* Context & Model Strip */}
      <div className="flex items-center justify-between gap-2 border-b border-[#1c1c23] px-2.5 py-1">
        <span className="truncate text-[10px] text-[#7e7e88]">{contextLabel}</span>
        <button
          type="button"
          onClick={onOpenSettings}
          title="Configure AI Provider & Model"
          className="flex shrink-0 cursor-pointer items-center gap-1 rounded-[4px] border border-[#23232a] bg-[#101014] px-1.5 py-[1px] font-mono text-[9.5px] text-[#a1a1aa] transition-colors hover:border-[#353540] hover:text-[#f4f4f5]"
        >
          <HugeiconsIcon icon={Settings01Icon} size={9.5} strokeWidth={1.8} />
          <span className="max-w-[128px] truncate">{modelLabel ?? "Configure AI"}</span>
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
            ? "Configure an AI provider in Settings to chat..."
            : "Ask Copilot to edit, animate, or style..."
        }
        className="w-full resize-none bg-transparent px-2.5 pt-2 pb-1 text-[11.5px] leading-relaxed text-[#f4f4f5] placeholder-[#52525b] focus:outline-none disabled:opacity-50"
      />

      {/* Footer Controls */}
      <div className="flex items-center justify-between px-2 pb-1.5 pt-0.5">
        <span className="text-[9.5px] text-[#52525b]">Enter to send</span>
        <button
          type="button"
          disabled={!canSend}
          onClick={onSubmit}
          aria-label="Send message"
          className={
            canSend
              ? "flex h-6 cursor-pointer items-center gap-1 rounded-[4px] bg-[#f4f4f5] px-2 text-[11px] font-medium text-[#09090b] transition-colors hover:bg-white"
              : "flex h-6 cursor-not-allowed items-center gap-1 rounded-[4px] bg-[#1d1d24] px-2 text-[11px] font-medium text-[#52525b]"
          }
        >
          {loading ? (
            <>
              <span className="h-2.5 w-2.5 animate-spin rounded-full border-[1.5px] border-[#71717a] border-t-transparent" />
              <span>Working</span>
            </>
          ) : (
            <>
              <span>Send</span>
              <HugeiconsIcon icon={SentIcon} size={11} strokeWidth={2} />
            </>
          )}
        </button>
      </div>
    </div>
  );
}
