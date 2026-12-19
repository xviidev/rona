import { useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Cancel01Icon, SentIcon, SparklesIcon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

interface AssistantPanelProps {
  open: boolean;
  onClose: () => void;
  onRun: (prompt: string) => Promise<string>;
}

const SUGGESTIONS = [
  "tambah teks 'Promo Spesial'",
  "tambah rect",
  "background #0f172a",
  "duplikat",
  "group",
  "fit",
];

export function AssistantPanel({ open, onClose, onRun }: AssistantPanelProps) {
  const [prompt, setPrompt] = useState("");
  const [log, setLog] = useState<{ role: "user" | "ai"; text: string }[]>([]);

  if (!open) return null;

  const submit = async (text: string) => {
    const q = text.trim();
    if (!q) return;
    setPrompt("");
    setLog((prev) => [...prev, { role: "user", text: q }]);
    try {
      const msg = await onRun(q);
      setLog((prev) => [...prev, { role: "ai", text: msg }]);
    } catch (err) {
      setLog((prev) => [...prev, { role: "ai", text: `Error: ${err}` }]);
    }
  };

  return (
    <div className="fixed bottom-4 right-4 z-40 flex w-80 flex-col overflow-hidden rounded-xl border border-zinc-700 bg-zinc-900/95 shadow-2xl backdrop-blur">
      <div className="flex items-center justify-between border-b border-zinc-800 px-3 py-2 text-xs font-semibold">
        <span className="flex items-center gap-1.5 text-blue-300">
          <HugeiconsIcon icon={SparklesIcon} size={14} strokeWidth={1.8} /> AI Command (Offline)
        </span>
        <button
          onClick={onClose}
          title="Tutup (Esc)"
          className="cursor-pointer rounded p-0.5 text-zinc-400 hover:bg-zinc-800 hover:text-white"
        >
          <HugeiconsIcon icon={Cancel01Icon} size={14} strokeWidth={1.9} />
        </button>
      </div>

      <div className="max-h-48 space-y-1.5 overflow-y-auto p-3 text-xs">
        {log.length === 0 ? (
          <div className="flex flex-wrap gap-1">
            {SUGGESTIONS.map((s) => (
              <button
                key={s}
                onClick={() => void submit(s)}
                className="cursor-pointer rounded border border-zinc-700 bg-zinc-800/80 px-2 py-1 text-[10px] text-zinc-200 transition-colors hover:border-blue-500 hover:bg-zinc-800"
              >
                {s}
              </button>
            ))}
          </div>
        ) : (
          log.map((m, i) => (
            <div
              key={i}
              className={`rounded-md px-2 py-1.5 ${
                m.role === "user" ? "ml-6 bg-blue-600/30 text-blue-100" : "mr-6 bg-zinc-800 text-zinc-200"
              }`}
            >
              {m.text}
            </div>
          ))
        )}
      </div>

      <form
        className="flex gap-1.5 border-t border-zinc-800 p-2"
        onSubmit={(e) => {
          e.preventDefault();
          void submit(prompt);
        }}
      >
        <Input
          autoFocus
          placeholder="Ketik perintah (mis. tambah teks 'Halo')"
          value={prompt}
          onChange={(e) => setPrompt(e.target.value)}
        />
        <Button size="icon" variant="primary" type="submit" title="Kirim perintah">
          <HugeiconsIcon icon={SentIcon} size={14} strokeWidth={1.8} />
        </Button>
      </form>
    </div>
  );
}
