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

function formatErrorMessage(err: unknown): string {
  if (typeof err === "string") return err.trim() || "Unknown error.";
  if (err instanceof Error) return err.message || String(err);
  if (err && typeof err === "object") {
    const rec = err as Record<string, unknown>;
    if (typeof rec.message === "string" && rec.message.trim()) return rec.message;
    if (typeof rec.error === "string" && rec.error.trim()) return rec.error;
    try {
      return JSON.stringify(err);
    } catch {
      return String(err);
    }
  }
  return String(err || "Unknown error.");
}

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
  const [width, setWidth] = useState(340);
  const [messages, setMessages] = useState<CopilotMessageItem[]>([]);
  const [input, setInput] = useState("");
  const [loading, setLoading] = useState(false);

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const resizingRef = useRef(false);
  const reqIdRef = useRef(0);

  const chatBinding = settings.ai?.chat;
  const activeProvider =
    settings.ai?.providers?.find((p) => p.id === chatBinding?.provider_id) ??
    settings.ai?.providers?.[0];
  const activeModel = chatBinding?.model?.trim() || activeProvider?.models?.[0] || "";
  const isConfigured = Boolean(activeProvider && activeProvider.base_url.trim() && activeModel);

  const selectedLayer =
    state.selected.length > 0
      ? state.layers.find((l) => l.id === state.selected[0])
      : undefined;

  const contextLabel = selectedLayer
    ? `Selected: ${selectedLayer.name} (${selectedLayer.kind})`
    : `${state.scene.width}×${state.scene.height} · ${state.layers.length} layer${state.layers.length === 1 ? "" : "s"}`;

  useEffect(() => {
    const el = scrollRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [messages, loading]);

  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (!resizingRef.current) return;
      const nextW = Math.min(540, Math.max(296, window.innerWidth - e.clientX));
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

  const handleStop = () => {
    reqIdRef.current += 1;
    setLoading(false);
    setMessages((prev) => [
      ...prev,
      {
        id: `c_${Date.now()}`,
        role: "assistant",
        content: "Request cancelled.",
        error: true,
        createdAt: Date.now(),
      },
    ]);
  };

  const sendPrompt = async (overrideText?: string) => {
    const text = (overrideText ?? input).trim();
    if (!text || loading) return;

    const userMsg: CopilotMessageItem = {
      id: `u_${Date.now()}`,
      role: "user",
      content: text,
      createdAt: Date.now(),
    };

    if (!isConfigured || !activeProvider) {
      const missingReason = !activeProvider
        ? "No AI provider is configured yet."
        : !activeProvider.base_url.trim()
          ? `Provider "${activeProvider.name}" is missing a Base URL.`
          : `No model selected for "${activeProvider.name}".`;
      setMessages((prev) => [
        ...prev,
        userMsg,
        {
          id: `e_${Date.now() + 1}`,
          role: "assistant",
          content: `${missingReason} Open Settings → AI & Models to finish setup.`,
          error: true,
          createdAt: Date.now(),
        },
      ]);
      setInput("");
      return;
    }

    const nextHistory = [...messages, userMsg];
    setMessages(nextHistory);
    setInput("");
    setLoading(true);
    const myReqId = ++reqIdRef.current;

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

      if (myReqId !== reqIdRef.current) return;

      if (res?.mutated && res?.state) {
        const stepCount = Array.isArray(res.steps) ? res.steps.length : 0;
        onApplyState(
          res.state,
          `AI Copilot updated scene (${stepCount} step${stepCount === 1 ? "" : "s"})`
        );
      }

      const replyText =
        typeof res?.reply === "string" && res.reply.trim()
          ? res.reply
          : "No response returned from the AI model.";

      const assistantMsg: CopilotMessageItem = {
        id: `a_${Date.now()}`,
        role: "assistant",
        content: replyText,
        steps: Array.isArray(res?.steps) ? res.steps : [],
        mutated: Boolean(res?.mutated),
        model: res?.model || activeModel,
        createdAt: Date.now(),
      };
      setMessages((prev) => [...prev, assistantMsg]);
    } catch (err) {
      console.error("[AiCopilot] aiAgentChat failed:", err);
      if (myReqId !== reqIdRef.current) return;
      const errMsg: CopilotMessageItem = {
        id: `e_${Date.now()}`,
        role: "assistant",
        content: formatErrorMessage(err),
        error: true,
        createdAt: Date.now(),
      };
      setMessages((prev) => [...prev, errMsg]);
    } finally {
      if (myReqId === reqIdRef.current) {
        setLoading(false);
      }
    }
  };

  const containerClass = floating
    ? "fixed bottom-4 right-4 z-40 flex h-[min(620px,78vh)] w-[380px] flex-col overflow-hidden rounded-[10px] border border-[#26262e] bg-[#111114] shadow-[0_24px_64px_rgba(0,0,0,0.75)]"
    : "relative flex h-full shrink-0 flex-col border-l border-[#1f1f25] bg-[#111114]";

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
          className="absolute inset-y-0 left-0 z-10 w-1 cursor-col-resize transition-colors hover:bg-[#3f3f4a]"
          title="Drag to resize"
        />
      )}

      {/* Compact Studio Header (matches Inspector / LeftSidebar density) */}
      <header className="flex h-[38px] shrink-0 items-center justify-between border-b border-[#1f1f25] bg-[#131317] px-3">
        <div className="flex min-w-0 items-center gap-2">
          <HugeiconsIcon
            icon={SparklesIcon}
            size={13}
            strokeWidth={1.8}
            className="shrink-0 text-[#e4e4e7]"
          />
          <span className="truncate text-[12px] font-medium tracking-[-0.01em] text-[#f4f4f5]">
            AI Copilot
          </span>
        </div>

        <div className="flex items-center gap-0.5">
          {messages.length > 0 && (
            <IconButton
              title="New chat"
              onClick={() => {
                reqIdRef.current += 1;
                setLoading(false);
                setMessages([]);
              }}
              className="h-6 w-6 rounded-[5px]"
            >
              <HugeiconsIcon icon={Add01Icon} size={12} strokeWidth={1.8} />
            </IconButton>
          )}
          <IconButton
            title={floating ? "Dock to right" : "Float window"}
            onClick={() => setFloating((v) => !v)}
            className="h-6 w-6 rounded-[5px]"
          >
            <HugeiconsIcon icon={FitToScreenIcon} size={12} strokeWidth={1.8} />
          </IconButton>
          <IconButton
            title="AI Settings"
            onClick={onOpenSettings}
            className="h-6 w-6 rounded-[5px]"
          >
            <HugeiconsIcon icon={Settings01Icon} size={12} strokeWidth={1.8} />
          </IconButton>
          <IconButton
            title="Close (Ctrl+J)"
            onClick={onClose}
            className="h-6 w-6 rounded-[5px]"
          >
            <HugeiconsIcon icon={Cancel01Icon} size={12} strokeWidth={1.8} />
          </IconButton>
        </div>
      </header>

      {/* Unconfigured Provider Strip */}
      {!isConfigured && (
        <div className="flex items-center justify-between gap-2 border-b border-[#1f1f25] bg-[#141418] px-3 py-2">
          <div className="min-w-0">
            <div className="text-[11px] font-medium text-[#f4f4f5]">AI not configured</div>
            <div className="truncate text-[10px] text-[#7e7e88]">
              Add a provider & model in Settings.
            </div>
          </div>
          <Button size="sm" variant="primary" onClick={onOpenSettings} className="shrink-0">
            Configure
          </Button>
        </div>
      )}

      {/* Conversation Viewport */}
      <div ref={scrollRef} className="flex-1 space-y-4 overflow-y-auto px-3 py-3">
        {messages.length === 0 ? (
          <div className="flex h-full flex-col justify-between py-1">
            <div className="space-y-1.5 pt-2">
              <h3 className="text-[12.5px] font-medium text-[#f4f4f5]">
                Ask Copilot to edit this scene
              </h3>
              <p className="text-[11px] leading-relaxed text-[#7e7e88]">
                Inspect layers, style elements, add keyframes, or run scene scripts directly with full Undo support.
              </p>
            </div>

            <div className="space-y-1.5 pt-3">
              <div className="text-[10px] font-medium uppercase tracking-[0.06em] text-[#52525b]">
                Quick prompts
              </div>
              <div className="flex flex-col gap-1">
                {STARTER_PROMPTS.map((prompt) => (
                  <button
                    key={prompt}
                    type="button"
                    disabled={loading}
                    onClick={() => void sendPrompt(prompt)}
                    className="cursor-pointer rounded-[5px] border border-[#1f1f25] bg-[#141418] px-2.5 py-1.5 text-left text-[11px] text-[#a1a1aa] transition-colors hover:border-[#2e2e38] hover:bg-[#191920] hover:text-[#f4f4f5] disabled:opacity-45"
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
              <Message key={m.id} item={m} onUndo={m.mutated ? onUndo : undefined} />
            ))}
            {loading && (
              <div className="flex items-center justify-between gap-2 rounded-[5px] border border-[#1f1f25] bg-[#141418] px-2.5 py-2 text-[11px] text-[#a1a1aa]">
                <div className="flex min-w-0 items-center gap-2">
                  <span className="h-2.5 w-2.5 shrink-0 animate-spin rounded-full border-[1.5px] border-[#e4e4e7] border-t-transparent" />
                  <span className="truncate">Thinking ({activeModel})...</span>
                </div>
                <button
                  type="button"
                  onClick={handleStop}
                  className="shrink-0 cursor-pointer rounded-[4px] border border-[#2a2a33] px-1.5 py-0.5 text-[10px] text-[#a1a1aa] hover:border-[#3f3f4a] hover:text-[#f4f4f5]"
                >
                  Stop
                </button>
              </div>
            )}
          </>
        )}
      </div>

      {/* Prompt Composer */}
      <div className="shrink-0 border-t border-[#1f1f25] bg-[#101014] p-2.5">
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
