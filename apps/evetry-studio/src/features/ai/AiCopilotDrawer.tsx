import { useEffect, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  Cancel01Icon,
  FitToScreenIcon,
  Settings01Icon,
  SparklesIcon,
} from "@hugeicons/core-free-icons";
import { Button, IconButton } from "@/components/ui/button";
import { ronaBridge } from "@/lib/rona-bridge";
import type { AiAgentMessageInput, AppSettings, StudioState } from "@/lib/rona-types";
import { Message, type CopilotMessageItem } from "./elements/Message";
import { PromptInput } from "./elements/PromptInput";

export interface AiCopilotDrawerProps {
  open: boolean;
  state: StudioState;
  settings: AppSettings;
  onClose: () => void;
  onOpenSettings: () => void;
  onApplyState: (next: StudioState, statusText?: string) => void;
  onUndo: () => void;
}

const STARTER_PROMPTS = [
  "Inspect this scene and summarize all layers",
  "Create a clean bold headline title centered on canvas",
  "Add a smooth ease-out entrance animation to the selected layer",
  "Create a dark minimalist lower-third banner at the bottom",
];

export function AiCopilotDrawer({
  open,
  state,
  settings,
  onClose,
  onOpenSettings,
  onApplyState,
  onUndo,
}: AiCopilotDrawerProps) {
  const [floating, setFloating] = useState(false);
  const [width, setWidth] = useState(390);
  const [messages, setMessages] = useState<CopilotMessageItem[]>([]);
  const [input, setInput] = useState("");
  const [loading, setLoading] = useState(false);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const resizingRef = useRef(false);

  const chatBinding = settings.ai?.chat;
  const activeProvider = settings.ai?.providers?.find((p) => p.id === chatBinding?.provider_id);
  const activeModel = chatBinding?.model?.trim() || activeProvider?.models?.[0] || "";
  const isConfigured = Boolean(activeProvider && activeProvider.base_url.trim() && activeModel);

  const selectedLayer =
    state.selected.length > 0
      ? state.layers.find((l) => l.id === state.selected[0])
      : undefined;

  const contextLabel = selectedLayer
    ? `Selected: ${selectedLayer.name} (${selectedLayer.kind})`
    : `Scene: ${state.scene.width}×${state.scene.height} · ${state.layers.length} layers`;

  useEffect(() => {
    const el = scrollRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [messages, loading]);

  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (!resizingRef.current) return;
      const nextW = Math.min(580, Math.max(330, window.innerWidth - e.clientX - 56));
      setWidth(nextW);
    };
    const onUp = () => {
      resizingRef.current = false;
      document.body.style.cursor = "";
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  if (!open) return null;

  const sendPrompt = async (overrideText?: string) => {
    const text = (overrideText ?? input).trim();
    if (!text || loading) return;

    if (!isConfigured || !activeProvider) {
      onOpenSettings();
      return;
    }

    const userMsg: CopilotMessageItem = {
      id: `u_${Date.now()}`,
      role: "user",
      content: text,
      createdAt: Date.now(),
    };

    const nextHistory = [...messages, userMsg];
    setMessages(nextHistory);
    setInput("");
    setLoading(true);

    try {
      const apiMessages: AiAgentMessageInput[] = nextHistory
        .filter((m) => !m.error)
        .slice(-16)
        .map((m) => ({ role: m.role, content: m.content }));

      const res = await ronaBridge.aiAgentChat({
        messages: apiMessages,
        baseUrl: activeProvider.base_url,
        apiKey: activeProvider.api_key,
        model: activeModel,
        customHeaders: activeProvider.custom_headers,
        httpSpec: chatBinding?.endpoint,
        maxSteps: 8,
        currentState: state,
      });

      if (res.mutated && res.state) {
        onApplyState(res.state, `AI Copilot updated scene (${res.steps.length} step${res.steps.length === 1 ? "" : "s"})`);
      }

      const assistantMsg: CopilotMessageItem = {
        id: `a_${Date.now()}`,
        role: "assistant",
        content: res.reply,
        steps: res.steps,
        mutated: res.mutated,
        model: res.model,
        createdAt: Date.now(),
      };
      setMessages((prev) => [...prev, assistantMsg]);
    } catch (err) {
      const errMsg: CopilotMessageItem = {
        id: `e_${Date.now()}`,
        role: "assistant",
        content: err instanceof Error ? err.message : String(err),
        error: true,
        createdAt: Date.now(),
      };
      setMessages((prev) => [...prev, errMsg]);
    } finally {
      setLoading(false);
    }
  };

  const containerClass = floating
    ? "fixed bottom-16 right-16 z-40 flex h-[min(660px,78vh)] w-[430px] flex-col overflow-hidden rounded-2xl border border-[#272730] bg-[#0c0c10] shadow-[0_24px_70px_rgba(0,0,0,0.75)]"
    : "relative flex h-full shrink-0 flex-col border-l border-[#1f1f26] bg-[#0c0c10]";

  return (
    <aside
      className={containerClass}
      style={floating ? undefined : { width }}
      aria-label="AI Copilot"
    >
      {/* Left Resize Handle (Docked Mode) */}
      {!floating && (
        <div
          onMouseDown={() => {
            resizingRef.current = true;
            document.body.style.cursor = "col-resize";
          }}
          className="absolute inset-y-0 left-0 z-10 w-1.5 cursor-col-resize transition-colors hover:bg-[#3f3f4a]"
          title="Drag to resize AI Copilot"
        />
      )}

      {/* Header */}
      <header className="flex h-11 shrink-0 items-center justify-between border-b border-[#1c1c23] px-3.5">
        <div className="flex min-w-0 items-center gap-2">
          <div className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-[#27272f] bg-[#141419] text-[#fafafa]">
            <HugeiconsIcon icon={SparklesIcon} size={13} strokeWidth={1.8} />
          </div>
          <div className="min-w-0">
            <div className="truncate text-[12.5px] font-semibold tracking-tight text-[#fafafa]">
              AI Copilot
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1">
          {messages.length > 0 && (
            <IconButton
              title="New conversation"
              onClick={() => setMessages([])}
              className="h-7 w-7 rounded-md"
            >
              <HugeiconsIcon icon={Add01Icon} size={13} strokeWidth={1.8} />
            </IconButton>
          )}
          <IconButton
            title={floating ? "Dock to side panel" : "Float panel"}
            onClick={() => setFloating((v) => !v)}
            className="h-7 w-7 rounded-md"
          >
            <HugeiconsIcon icon={FitToScreenIcon} size={13} strokeWidth={1.8} />
          </IconButton>
          <IconButton
            title="AI Settings"
            onClick={onOpenSettings}
            className="h-7 w-7 rounded-md"
          >
            <HugeiconsIcon icon={Settings01Icon} size={13} strokeWidth={1.8} />
          </IconButton>
          <IconButton
            title="Close AI Copilot (Ctrl+J)"
            onClick={onClose}
            className="h-7 w-7 rounded-md"
          >
            <HugeiconsIcon icon={Cancel01Icon} size={13} strokeWidth={1.8} />
          </IconButton>
        </div>
      </header>

      {/* Unconfigured Provider Banner */}
      {!isConfigured && (
        <div className="border-b border-[#24242d] bg-[#131318] px-3.5 py-2.5">
          <div className="flex items-center justify-between gap-2">
            <div className="min-w-0">
              <div className="text-[11.5px] font-medium text-[#fafafa]">No Chat Model Configured</div>
              <div className="text-[10.5px] text-[#71717a]">
                Add OpenAI, Gemini, OpenRouter, or Ollama in Settings to activate Copilot.
              </div>
            </div>
            <Button size="sm" variant="primary" onClick={onOpenSettings} className="shrink-0">
              Configure
            </Button>
          </div>
        </div>
      )}

      {/* Conversation Viewport */}
      <div ref={scrollRef} className="flex-1 space-y-5 overflow-y-auto px-4 py-4">
        {messages.length === 0 ? (
          <div className="flex h-full flex-col justify-between py-2">
            <div className="space-y-2 pt-4">
              <div className="flex h-9 w-9 items-center justify-center rounded-xl border border-[#26262f] bg-[#141419] text-[#fafafa]">
                <HugeiconsIcon icon={SparklesIcon} size={17} strokeWidth={1.7} />
              </div>
              <h3 className="text-[14px] font-semibold tracking-tight text-[#fafafa]">
                What would you like to build?
              </h3>
              <p className="text-[12px] leading-relaxed text-[#71717a]">
                AI Copilot can inspect your scene, create and style layers, apply effects, and write animations directly on your canvas with full Undo support.
              </p>
            </div>

            <div className="space-y-1.5 pt-4">
              <div className="text-[10.5px] font-medium uppercase tracking-wider text-[#52525b]">
                Suggestions
              </div>
              <div className="flex flex-col gap-1.5">
                {STARTER_PROMPTS.map((prompt) => (
                  <button
                    key={prompt}
                    type="button"
                    disabled={!isConfigured || loading}
                    onClick={() => void sendPrompt(prompt)}
                    className="rounded-xl border border-[#202028] bg-[#111116] px-3 py-2 text-left text-[12px] text-[#d4d4d8] transition-colors hover:border-[#343440] hover:bg-[#16161d] hover:text-[#fafafa] disabled:opacity-45"
                  >
                    {prompt}
                  </button>
                ))}
              </div>
            </div>
          </div>
        ) : (
          <>
            {messages.map((m) => (
              <Message
                key={m.id}
                item={m}
                onUndo={m.mutated ? onUndo : undefined}
              />
            ))}
            {loading && (
              <div className="flex items-center gap-2.5 pl-1 text-[12px] text-[#a1a1aa]">
                <div className="flex h-5 w-5 items-center justify-center rounded-md border border-[#27272f] bg-[#141419]">
                  <span className="h-2.5 w-2.5 animate-spin rounded-full border-[1.5px] border-[#fafafa] border-t-transparent" />
                </div>
                <span>Thinking & inspecting scene...</span>
              </div>
            )}
          </>
        )}
      </div>

      {/* Prompt Composer */}
      <div className="shrink-0 border-t border-[#1c1c23] bg-[#0a0a0d] p-3">
        <PromptInput
          value={input}
          onChange={setInput}
          onSubmit={() => void sendPrompt()}
          disabled={!isConfigured}
          loading={loading}
          contextLabel={contextLabel}
          modelLabel={isConfigured ? activeModel : null}
          onOpenSettings={onOpenSettings}
        />
      </div>
    </aside>
  );
}
