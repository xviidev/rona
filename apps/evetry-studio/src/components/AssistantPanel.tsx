import { useEffect, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Delete02Icon,
  SentIcon,
  Settings01Icon,
  SparklesIcon,
} from "@hugeicons/core-free-icons";
import { IconButton } from "@/components/ui/button";
import { Panel } from "@/components/ui/panel";
import { Tooltip } from "@/components/ui/tooltip";

export interface AssistantPanelProps {
  activeLayerName?: string | null;
  onClose: () => void;
  onRun: (prompt: string) => Promise<string>;
  onOpenSettings?: () => void;
}

interface ChatEntry {
  id: number;
  role: "user" | "assistant" | "error";
  text: string;
}

const QUICK_PROMPTS = [
  { label: "Add heading", prompt: "tambah teks 'Heading'" },
  { label: "Add rectangle", prompt: "tambah rect" },
  { label: "Dark canvas", prompt: "background #0f172a" },
  { label: "Duplicate", prompt: "duplikat" },
  { label: "Group selection", prompt: "group" },
  { label: "Fit canvas", prompt: "fit" },
];

export function AssistantPanel({
  activeLayerName,
  onClose,
  onRun,
  onOpenSettings,
}: AssistantPanelProps) {
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  const [entries, setEntries] = useState<ChatEntry[]>([]);
  const nextIdRef = useRef(1);
  const feedRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const el = feedRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [entries, busy]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const submit = async (raw: string) => {
    const q = raw.trim();
    if (!q || busy) return;
    setPrompt("");
    const userId = nextIdRef.current++;
    setEntries((prev) => [...prev, { id: userId, role: "user", text: q }]);
    setBusy(true);
    try {
      const reply = await onRun(q);
      setEntries((prev) => [
        ...prev,
        { id: nextIdRef.current++, role: "assistant", text: reply },
      ]);
    } catch (err) {
      setEntries((prev) => [
        ...prev,
        { id: nextIdRef.current++, role: "error", text: String(err) },
      ]);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Panel
      side="right"
      title="AI Assistant"
      width={300}
      onClose={onClose}
      closeTitle="Close AI panel (Esc)"
      headerRight={
        <div className="flex items-center gap-1">
          {entries.length > 0 && (
            <Tooltip label="Clear chat">
              <IconButton
                size="sm"
                onClick={() => setEntries([])}
                className="h-6 w-6 text-[#71717a] data-[hovered]:text-[#f4f4f5]"
              >
                <HugeiconsIcon icon={Delete02Icon} size={13} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          )}
          {onOpenSettings && (
            <Tooltip label="AI provider settings">
              <IconButton
                size="sm"
                onClick={onOpenSettings}
                className="h-6 w-6 text-[#71717a] data-[hovered]:text-[#f4f4f5]"
              >
                <HugeiconsIcon icon={Settings01Icon} size={13} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          )}
        </div>
      }
    >
      <div className="flex h-full min-h-0 flex-col bg-[#0e0e11]">
        {/* Context bar */}
        <div className="flex items-center justify-between border-b border-[#1c1c22] bg-[#121216] px-3 py-1.5 text-[10.5px] text-[#71717a]">
          <span className="truncate">
            {activeLayerName ? (
              <>
                Selection: <span className="text-[#d4d4d8]">{activeLayerName}</span>
              </>
            ) : (
              "Scene context"
            )}
          </span>
          <span className="mono text-[9.5px] text-[#52525b]">Ctrl+K</span>
        </div>

        {/* Message Feed */}
        <div
          ref={feedRef}
          className="min-h-0 flex-1 space-y-2.5 overflow-y-auto px-3 py-3 select-text"
        >
          {entries.length === 0 ? (
            <div className="flex h-full flex-col justify-between gap-4">
              <div className="space-y-2 pt-2">
                <div className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-[#23232a] bg-[#16161b] text-[#d4d4d8]">
                  <HugeiconsIcon icon={SparklesIcon} size={14} strokeWidth={1.8} />
                </div>
                <div className="space-y-1">
                  <p className="text-[12px] font-medium text-[#e4e4e7]">
                    Scene Command Assistant
                  </p>
                  <p className="text-[11px] leading-relaxed text-[#71717a]">
                    Create layers, adjust colors, duplicate, group, or run quick scene actions directly from natural commands.
                  </p>
                </div>
              </div>

              <div className="space-y-1.5">
                <div className="text-[10px] font-medium uppercase tracking-wider text-[#52525b]">
                  Quick actions
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  {QUICK_PROMPTS.map((item) => (
                    <button
                      key={item.label}
                      type="button"
                      onClick={() => void submit(item.prompt)}
                      className="cursor-pointer rounded-[6px] border border-[#23232a] bg-[#141418] px-2.5 py-1.5 text-left text-[11px] text-[#d4d4d8] transition-colors hover:border-[#3f3f46] hover:bg-[#1a1a21] hover:text-[#fafafa]"
                    >
                      {item.label}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          ) : (
            <>
              {entries.map((entry) => (
                <div
                  key={entry.id}
                  className={
                    entry.role === "user"
                      ? "ml-6 rounded-[8px] border border-[#2a2a33] bg-[#1b1b22] px-2.5 py-2 text-[11.5px] leading-relaxed text-[#fafafa]"
                      : entry.role === "error"
                        ? "rounded-[8px] border border-red-500/30 bg-red-950/30 px-2.5 py-2 text-[11px] leading-relaxed text-red-300"
                        : "mr-4 rounded-[8px] border border-[#1f1f26] bg-[#131318] px-2.5 py-2 text-[11.5px] leading-relaxed text-[#d4d4d8]"
                  }
                >
                  <div className="mb-0.5 text-[9.5px] font-medium uppercase tracking-wider text-[#71717a]">
                    {entry.role === "user"
                      ? "You"
                      : entry.role === "error"
                        ? "Error"
                        : "Assistant"}
                  </div>
                  <div className="whitespace-pre-wrap break-words">{entry.text}</div>
                </div>
              ))}
              {busy && (
                <div className="mr-4 rounded-[8px] border border-[#1f1f26] bg-[#131318] px-2.5 py-2 text-[11px] text-[#71717a]">
                  Running command…
                </div>
              )}
            </>
          )}
        </div>

        {/* Composer */}
        <form
          className="border-t border-[#1f1f25] bg-[#121216] p-2.5"
          onSubmit={(e) => {
            e.preventDefault();
            void submit(prompt);
          }}
        >
          <div className="flex items-end gap-1.5 rounded-[8px] border border-[#26262e] bg-[#0e0e11] px-2.5 py-1.5 focus-within:border-[#52525b]">
            <textarea
              ref={inputRef}
              rows={1}
              value={prompt}
              disabled={busy}
              onChange={(e) => setPrompt(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  void submit(prompt);
                }
              }}
              placeholder="Ask or run a scene command…"
              className="max-h-24 min-h-[22px] flex-1 resize-none bg-transparent py-0.5 text-[11.5px] leading-snug text-[#fafafa] placeholder:text-[#52525b] focus:outline-none"
            />
            <button
              type="submit"
              disabled={busy || !prompt.trim()}
              title="Send (Enter)"
              className="flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[5px] bg-[#fafafa] text-[#09090b] transition-opacity hover:bg-white disabled:cursor-not-allowed disabled:opacity-30"
            >
              <HugeiconsIcon icon={SentIcon} size={12} strokeWidth={2} />
            </button>
          </div>
        </form>
      </div>
    </Panel>
  );
}
