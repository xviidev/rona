import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  Cancel01Icon,
  Cursor02Icon,
  Delete02Icon,
  Settings01Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { HttpEndpointEditor } from "@/components/HttpEndpointEditor";
import { Button, IconButton } from "@/components/ui/button";
import { Input, LabeledRow } from "@/components/ui/input";
import { RonaSelect } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
import { defaultEndpointForSlot, type AiCapabilitySlot } from "@/lib/ai-endpoint-presets";
import { ronaBridge } from "@/lib/rona-bridge";
import type {
  AiProviderEntry,
  AiSettingsConfig,
  AppSettings,
  GizmoConfig,
  InteractionConfig,
  KeyChoice,
  TextResizeBehavior,
} from "@/lib/rona-types";

export type SettingsPanelTab = "ai" | "viewport" | "keymap";

export interface SettingsModalProps {
  open: boolean;
  initialTab?: SettingsPanelTab;
  settings: AppSettings;
  onClose: () => void;
  onSave: (next: AppSettings) => void;
}

const KEY_OPTIONS: KeyChoice[] = ["shift", "alt", "ctrl", "meta"];

const DEFAULT_GIZMO: GizmoConfig = {
  show_selection_box: true,
  show_hover_outline: true,
  show_member_outlines: true,
  show_corner_handles: true,
  show_edge_handles: true,
  show_rotate_handle: true,
  show_pivot_handle: true,
  show_hud: true,
  show_guides: true,
  rotate_placement: "top",
  lock_aspect_ratio: false,
  handle_hit_radius_px: 12,
  rotate_stem_px: 30,
};

const DEFAULT_INTERACTION: InteractionConfig = {
  read_only: false,
  allow_select: true,
  allow_multiselect: true,
  allow_marquee: true,
  allow_move: true,
  allow_resize: true,
  allow_rotate: true,
  allow_pivot: true,
  require_modifier_for_pivot: true,
  allow_pan: true,
  allow_zoom: true,
  allow_double_click_scope: true,
  text_resize_behavior: "hybrid",
};

const DEFAULT_AI_CONFIG: AiSettingsConfig = {
  providers: [],
  chat: { provider_id: "", model: "" },
  image: { provider_id: "", model: "" },
  transcriber: { provider_id: "", model: "" },
};

const PROVIDER_PRESETS: Array<{
  label: string;
  base_url: string;
  defaultModels: string[];
}> = [
  {
    label: "OpenAI",
    base_url: "https://api.openai.com/v1",
    defaultModels: ["gpt-4o-mini", "gpt-4o", "whisper-1", "gpt-image-1"],
  },
  {
    label: "Gemini",
    base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
    defaultModels: ["gemini-2.5-flash", "gemini-2.5-pro"],
  },
  {
    label: "OpenRouter",
    base_url: "https://openrouter.ai/api/v1",
    defaultModels: ["openai/gpt-4o-mini", "anthropic/claude-3.5-sonnet"],
  },
  {
    label: "Groq",
    base_url: "https://api.groq.com/openai/v1",
    defaultModels: ["llama-3.3-70b-versatile", "whisper-large-v3-turbo"],
  },
  {
    label: "DeepSeek",
    base_url: "https://api.deepseek.com/v1",
    defaultModels: ["deepseek-chat", "deepseek-reasoner"],
  },
  {
    label: "AssemblyAI",
    base_url: "https://api.assemblyai.com",
    defaultModels: ["universal-2"],
  },
  {
    label: "Ollama",
    base_url: "http://localhost:11434/v1",
    defaultModels: ["llama3.2", "qwen2.5"],
  },
  {
    label: "Custom",
    base_url: "",
    defaultModels: [],
  },
];

const STUDIO_SHORTCUTS: Array<{ keys: string[]; label: string }> = [
  { keys: ["Space"], label: "Play / Pause timeline" },
  { keys: ["Ctrl", "J"], label: "Toggle AI Copilot" },
  { keys: ["Ctrl", ","], label: "Open Settings" },
  { keys: ["Ctrl", "Z"], label: "Undo" },
  { keys: ["Ctrl", "Shift", "Z"], label: "Redo" },
  { keys: ["Ctrl", "D"], label: "Duplicate selected layer" },
  { keys: ["Del"], label: "Delete selected layer" },
  { keys: ["S"], label: "Split clip at playhead" },
];

interface ProviderDraft {
  editIndex: number | null;
  id: string;
  name: string;
  base_url: string;
  models_url: string;
  api_key: string;
  models_text: string;
  custom_headers: string;
}

function parseModelLines(raw: string): string[] {
  return Array.from(
    new Set(
      raw
        .split(/[\n,]/)
        .map((s) => s.trim())
        .filter(Boolean)
    )
  );
}

function slugifyId(name: string): string {
  const s = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return s || `provider-${Date.now()}`;
}

function normalizeAiConfig(src?: AiSettingsConfig): AiSettingsConfig {
  return {
    providers: Array.isArray(src?.providers) ? src.providers.map((p) => ({ ...p, models: [...(p.models ?? [])] })) : [],
    chat: {
      provider_id: src?.chat?.provider_id ?? "",
      model: src?.chat?.model ?? "",
      endpoint: src?.chat?.endpoint,
    },
    image: {
      provider_id: src?.image?.provider_id ?? "",
      model: src?.image?.model ?? "",
      endpoint: src?.image?.endpoint,
    },
    transcriber: {
      provider_id: src?.transcriber?.provider_id ?? "",
      model: src?.transcriber?.model ?? "",
      endpoint: src?.transcriber?.endpoint,
    },
    speech: src?.speech
      ? {
          provider_id: src.speech.provider_id ?? "",
          model: src.speech.model ?? "",
          endpoint: src.speech.endpoint,
        }
      : undefined,
  };
}

const NAV_ITEMS: Array<{
  id: SettingsPanelTab;
  label: string;
  description: string;
  icon: typeof SparklesIcon;
}> = [
  {
    id: "ai",
    label: "AI & Models",
    description: "Providers, API keys & routing",
    icon: SparklesIcon,
  },
  {
    id: "viewport",
    label: "Viewport & Gizmos",
    description: "Handles, snapping & interaction",
    icon: SlidersHorizontalIcon,
  },
  {
    id: "keymap",
    label: "Keyboard & Modifiers",
    description: "Modifier keys & shortcuts",
    icon: Cursor02Icon,
  },
];

export function SettingsModal({
  open,
  initialTab = "ai",
  settings,
  onClose,
  onSave,
}: SettingsModalProps) {
  const [activeTab, setActiveTab] = useState<SettingsPanelTab>(initialTab);
  const [snapPx, setSnapPx] = useState(settings.snap_threshold_px);
  const [angleDeg, setAngleDeg] = useState(settings.angle_magnet_deg);
  const [keymap, setKeymap] = useState(settings.keymap);
  const [gizmo, setGizmo] = useState<GizmoConfig>({ ...DEFAULT_GIZMO, ...(settings.gizmo ?? {}) });
  const [interaction, setInteraction] = useState<InteractionConfig>({
    ...DEFAULT_INTERACTION,
    ...(settings.interaction ?? {}),
  });
  const [ai, setAi] = useState<AiSettingsConfig>(() => normalizeAiConfig(settings.ai));

  const [editingProvider, setEditingProvider] = useState<ProviderDraft | null>(null);
  const [showApiKey, setShowApiKey] = useState(false);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [testingChat, setTestingChat] = useState(false);
  const [feedback, setFeedback] = useState<{ ok: boolean; text: string } | null>(null);
  const [expandedSlot, setExpandedSlot] = useState<AiCapabilitySlot | null>("chat");

  useEffect(() => {
    if (!open) return;
    setActiveTab(initialTab);
    setSnapPx(settings.snap_threshold_px);
    setAngleDeg(settings.angle_magnet_deg);
    setKeymap(settings.keymap);
    setGizmo({ ...DEFAULT_GIZMO, ...(settings.gizmo ?? {}) });
    setInteraction({ ...DEFAULT_INTERACTION, ...(settings.interaction ?? {}) });
    setAi(normalizeAiConfig(settings.ai));
    setEditingProvider(null);
    setFeedback(null);
  }, [open, initialTab, settings]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const setKey = (field: keyof AppSettings["keymap"], val: KeyChoice) =>
    setKeymap((prev) => ({ ...prev, [field]: val }));

  const patchGizmo = <K extends keyof GizmoConfig>(key: K, val: GizmoConfig[K]) =>
    setGizmo((prev) => ({ ...prev, [key]: val }));

  const patchInteraction = <K extends keyof InteractionConfig>(key: K, val: InteractionConfig[K]) =>
    setInteraction((prev) => ({ ...prev, [key]: val }));

  const applyPreset = (preset: "full" | "safe" | "readonly") => {
    if (preset === "full") {
      setGizmo({ ...DEFAULT_GIZMO });
      setInteraction({ ...DEFAULT_INTERACTION });
    } else if (preset === "safe") {
      setGizmo({ ...DEFAULT_GIZMO, lock_aspect_ratio: true });
      setInteraction({
        ...DEFAULT_INTERACTION,
        allow_pivot: false,
        allow_double_click_scope: false,
      });
    } else {
      setGizmo({
        ...DEFAULT_GIZMO,
        show_selection_box: false,
        show_hover_outline: false,
        show_member_outlines: false,
        show_hud: false,
        show_guides: false,
      });
      setInteraction({ ...DEFAULT_INTERACTION, read_only: true });
    }
  };

  const openNewProvider = (preset?: (typeof PROVIDER_PRESETS)[number]) => {
    setFeedback(null);
    setShowApiKey(false);
    setEditingProvider({
      editIndex: null,
      id: preset && preset.label !== "Custom" ? slugifyId(preset.label) : "",
      name: preset && preset.label !== "Custom" ? preset.label : "",
      base_url: preset?.base_url ?? "",
      models_url: "",
      api_key: "",
      models_text: (preset?.defaultModels ?? []).join("\n"),
      custom_headers: "",
    });
  };

  const openEditProvider = (p: AiProviderEntry, index: number) => {
    setFeedback(null);
    setShowApiKey(false);
    setEditingProvider({
      editIndex: index,
      id: p.id,
      name: p.name,
      base_url: p.base_url,
      models_url: p.models_url ?? "",
      api_key: p.api_key,
      models_text: (p.models ?? []).join("\n"),
      custom_headers: p.custom_headers ?? "",
    });
  };

  const saveProviderDraft = () => {
    if (!editingProvider) return;
    const name = editingProvider.name.trim();
    const base_url = editingProvider.base_url.trim();
    if (!name) {
      setFeedback({ ok: false, text: "Provider name is required." });
      return;
    }
    if (!base_url) {
      setFeedback({ ok: false, text: "Base URL is required." });
      return;
    }
    const id = editingProvider.id.trim() || slugifyId(name);
    const entry: AiProviderEntry = {
      id,
      name,
      base_url,
      models_url: editingProvider.models_url.trim() || undefined,
      api_key: editingProvider.api_key.trim(),
      models: parseModelLines(editingProvider.models_text),
      custom_headers: editingProvider.custom_headers.trim() || undefined,
    };

    setAi((cur) => {
      const nextProviders = [...cur.providers];
      if (editingProvider.editIndex === null) {
        let uniqueId = entry.id;
        let n = 2;
        while (nextProviders.some((p) => p.id === uniqueId)) {
          uniqueId = `${entry.id}-${n++}`;
        }
        entry.id = uniqueId;
        nextProviders.push(entry);
      } else {
        nextProviders[editingProvider.editIndex] = entry;
      }

      const nextChat =
        !cur.chat.provider_id && entry.models.length > 0
          ? { ...cur.chat, provider_id: entry.id, model: entry.models[0] }
          : cur.chat;

      return { ...cur, providers: nextProviders, chat: nextChat };
    });

    setEditingProvider(null);
    setFeedback({ ok: true, text: `Provider "${name}" saved. Click Save Changes to persist.` });
  };

  const removeProvider = (index: number) => {
    const removed = ai.providers[index];
    setAi((cur) => {
      const nextProviders = cur.providers.filter((_, i) => i !== index);
      const clearIfMatch = <T extends { provider_id: string; model: string }>(b: T): T =>
        b.provider_id === removed?.id ? { ...b, provider_id: "", model: "" } : b;
      return {
        providers: nextProviders,
        chat: clearIfMatch(cur.chat),
        image: clearIfMatch(cur.image),
        transcriber: clearIfMatch(cur.transcriber),
        speech: cur.speech ? clearIfMatch(cur.speech) : undefined,
      };
    });
    if (editingProvider?.editIndex === index) {
      setEditingProvider(null);
    }
  };

  const handleFetchModelsForDraft = async () => {
    if (!editingProvider || fetchingModels) return;
    if (!editingProvider.base_url.trim() && !editingProvider.models_url.trim()) {
      setFeedback({ ok: false, text: "Fill Base URL first." });
      return;
    }
    setFetchingModels(true);
    setFeedback(null);
    try {
      const list = await ronaBridge.aiFetchModels(
        editingProvider.base_url.trim(),
        editingProvider.models_url.trim() || null,
        editingProvider.api_key.trim(),
        editingProvider.custom_headers.trim() || null
      );
      const merged = Array.from(
        new Set([...parseModelLines(editingProvider.models_text), ...list])
      );
      setEditingProvider((prev) => (prev ? { ...prev, models_text: merged.join("\n") } : null));
      setFeedback({ ok: true, text: `Fetched ${list.length} models.` });
    } catch (err) {
      setFeedback({ ok: false, text: String(err) });
    } finally {
      setFetchingModels(false);
    }
  };

  const handleTestChatConnection = async () => {
    const prov = ai.providers.find((p) => p.id === ai.chat.provider_id);
    const model = ai.chat.model.trim();
    if (!prov || !model) {
      setFeedback({ ok: false, text: "Select a Chat Provider & Model first." });
      return;
    }
    setTestingChat(true);
    setFeedback(null);
    try {
      const msg = await ronaBridge.aiTestChat(
        prov.base_url,
        prov.api_key,
        model,
        prov.custom_headers ?? null
      );
      setFeedback({ ok: true, text: msg || "Connection successful." });
    } catch (err) {
      setFeedback({ ok: false, text: String(err) });
    } finally {
      setTestingChat(false);
    }
  };

  const providerOptions = [
    { value: "", label: "— Not configured —" },
    ...ai.providers.map((p) => ({ value: p.id, label: p.name })),
  ];

  const handleCommitSave = () => {
    onSave({
      ...settings,
      snap_threshold_px: snapPx,
      angle_magnet_deg: angleDeg,
      keymap,
      gizmo,
      interaction,
      ai,
    });
    onClose();
  };

  const renderSlotCard = (
    title: string,
    subtitle: string,
    slot: AiCapabilitySlot,
    modelPlaceholder: string,
    onTestConnection?: () => void,
    testingConnection?: boolean
  ) => {
    const binding = ai[slot] ?? { provider_id: "", model: "" };
    const selectedProv = ai.providers.find((p) => p.id === binding.provider_id);
    const modelList = selectedProv?.models ?? [];
    const endpoint = binding.endpoint ?? defaultEndpointForSlot(slot);
    const isExpanded = expandedSlot === slot;

    const patchSlot = (patch: Partial<typeof binding>) => {
      setAi((cur) => ({
        ...cur,
        [slot]: {
          ...(cur[slot] ?? { provider_id: "", model: "" }),
          ...patch,
        },
      }));
    };

    return (
      <div className="rounded-xl border border-[#1f1f26] bg-[#121216] transition-colors">
        <button
          type="button"
          onClick={() => setExpandedSlot(isExpanded ? null : slot)}
          className="flex w-full items-center justify-between px-4 py-3 text-left"
        >
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="text-[12.5px] font-medium text-[#fafafa]">{title}</span>
              {selectedProv && binding.model ? (
                <span className="rounded-md border border-[#27272f] bg-[#18181d] px-1.5 py-0.5 font-mono text-[10px] text-[#d4d4d8]">
                  {selectedProv.name} · {binding.model}
                </span>
              ) : (
                <span className="rounded-md border border-[#23232a] px-1.5 py-0.5 text-[10px] text-[#71717a]">
                  Unassigned
                </span>
              )}
            </div>
            <p className="mt-0.5 text-[11px] text-[#71717a]">{subtitle}</p>
          </div>
          <span className="ml-3 text-[11px] text-[#71717a]">{isExpanded ? "Hide" : "Configure"}</span>
        </button>

        {isExpanded && (
          <div className="space-y-3 border-t border-[#1e1e25] px-4 py-3.5">
            <div className="grid grid-cols-2 gap-3">
              <div className="space-y-1">
                <label className="text-[11px] font-medium text-[#a1a1aa]">Provider</label>
                <RonaSelect
                  value={binding.provider_id}
                  options={providerOptions}
                  onChange={(pid) => {
                    const prov = ai.providers.find((p) => p.id === pid);
                    patchSlot({
                      provider_id: pid,
                      model: prov?.models?.[0] ?? "",
                    });
                  }}
                />
              </div>
              <div className="space-y-1">
                <label className="text-[11px] font-medium text-[#a1a1aa]">Model</label>
                {modelList.length > 0 ? (
                  <RonaSelect
                    value={modelList.includes(binding.model) ? binding.model : modelList[0]}
                    options={modelList.map((m) => ({ value: m, label: m }))}
                    onChange={(m) => patchSlot({ model: m })}
                  />
                ) : (
                  <Input
                    value={binding.model}
                    onChange={(e) => patchSlot({ model: e.target.value })}
                    placeholder={modelPlaceholder}
                  />
                )}
              </div>
            </div>

            <HttpEndpointEditor
              slot={slot}
              spec={endpoint}
              onChange={(nextSpec) => patchSlot({ endpoint: nextSpec })}
              onTestConnection={onTestConnection}
              testingConnection={testingConnection}
            />
          </div>
        )}
      </div>
    );
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-[2px]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      role="dialog"
      aria-modal="true"
      aria-label="Studio Settings"
    >
      <div className="flex h-[min(680px,86vh)] w-[min(860px,94vw)] overflow-hidden rounded-2xl border border-[#24242c] bg-[#0d0d10] shadow-[0_24px_80px_rgba(0,0,0,0.75)]">
        {/* Left Navigation Sidebar */}
        <aside className="flex w-[224px] shrink-0 flex-col border-r border-[#1c1c23] bg-[#0a0a0d] p-3">
          <div className="flex items-center gap-2 px-2 pb-3 pt-1">
            <div className="flex h-7 w-7 items-center justify-center rounded-lg border border-[#24242c] bg-[#141418] text-[#e4e4e7]">
              <HugeiconsIcon icon={Settings01Icon} size={14} strokeWidth={1.8} />
            </div>
            <div className="min-w-0">
              <div className="text-[13px] font-semibold tracking-tight text-[#fafafa]">Settings</div>
              <div className="text-[10.5px] text-[#71717a]">Workspace & AI</div>
            </div>
          </div>

          <nav className="mt-1 flex-1 space-y-1">
            {NAV_ITEMS.map((item) => {
              const active = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => {
                    setActiveTab(item.id);
                    setFeedback(null);
                  }}
                  className={
                    active
                      ? "flex w-full items-start gap-2.5 rounded-lg border border-[#27272f] bg-[#17171d] px-2.5 py-2 text-left transition-colors"
                      : "flex w-full items-start gap-2.5 rounded-lg border border-transparent px-2.5 py-2 text-left transition-colors hover:bg-[#131318]"
                  }
                >
                  <HugeiconsIcon
                    icon={item.icon}
                    size={15}
                    strokeWidth={1.8}
                    className={active ? "mt-0.5 shrink-0 text-[#fafafa]" : "mt-0.5 shrink-0 text-[#71717a]"}
                  />
                  <div className="min-w-0">
                    <div className={active ? "text-[12px] font-medium text-[#fafafa]" : "text-[12px] font-medium text-[#a1a1aa]"}>
                      {item.label}
                    </div>
                    <div className="truncate text-[10.5px] text-[#71717a]">{item.description}</div>
                  </div>
                </button>
              );
            })}
          </nav>

          <div className="mt-auto border-t border-[#1b1b22] px-2 pt-3 text-[10.5px] text-[#52525b]">
            Press <kbd className="rounded border border-[#27272f] bg-[#141418] px-1 py-0.5 font-mono text-[9.5px] text-[#a1a1aa]">Esc</kbd> to close
          </div>
        </aside>

        {/* Right Main Content Column */}
        <div className="flex min-w-0 flex-1 flex-col bg-[#0d0d10]">
          {/* Header */}
          <header className="flex h-13 shrink-0 items-center justify-between border-b border-[#1c1c23] px-6">
            <div>
              <h2 className="text-[14px] font-semibold tracking-tight text-[#fafafa]">
                {NAV_ITEMS.find((n) => n.id === activeTab)?.label}
              </h2>
              <p className="text-[11px] text-[#71717a]">
                {NAV_ITEMS.find((n) => n.id === activeTab)?.description}
              </p>
            </div>
            <IconButton title="Close Settings" onClick={onClose} className="h-7 w-7 rounded-lg">
              <HugeiconsIcon icon={Cancel01Icon} size={14} strokeWidth={1.8} />
            </IconButton>
          </header>

          {/* Scrollable Body */}
          <div className="flex-1 overflow-y-auto px-6 py-5">
            {feedback && (
              <div
                className={
                  feedback.ok
                    ? "mb-4 rounded-lg border border-[#27272f] bg-[#141419] px-3.5 py-2 text-[11.5px] text-[#e4e4e7]"
                    : "mb-4 rounded-lg border border-[#ef4444]/40 bg-[#ef4444]/10 px-3.5 py-2 text-[11.5px] text-[#fca5a5]"
                }
              >
                {feedback.text}
              </div>
            )}

            {activeTab === "ai" && (
              <div className="space-y-6">
                {/* Providers Section */}
                <section className="space-y-3">
                  <div className="flex items-center justify-between">
                    <div>
                      <h3 className="text-[12.5px] font-semibold text-[#fafafa]">AI Providers</h3>
                      <p className="text-[11px] text-[#71717a]">
                        Connect OpenAI-compatible endpoints (OpenAI, Gemini, OpenRouter, Groq, DeepSeek, Ollama).
                      </p>
                    </div>
                    {!editingProvider && (
                      <Button size="sm" variant="primary" onClick={() => openNewProvider()} className="gap-1.5">
                        <HugeiconsIcon icon={Add01Icon} size={12} strokeWidth={2} />
                        Add Provider
                      </Button>
                    )}
                  </div>

                  {/* Quick Add Presets */}
                  {!editingProvider && (
                    <div className="flex flex-wrap gap-1.5">
                      {PROVIDER_PRESETS.map((pr) => (
                        <button
                          key={pr.label}
                          type="button"
                          onClick={() => openNewProvider(pr)}
                          className="rounded-md border border-[#23232b] bg-[#121216] px-2.5 py-1 text-[11px] text-[#a1a1aa] transition-colors hover:border-[#3f3f4a] hover:bg-[#191920] hover:text-[#fafafa]"
                        >
                          + {pr.label}
                        </button>
                      ))}
                    </div>
                  )}

                  {/* Provider Editor Form */}
                  {editingProvider && (
                    <div className="space-y-3.5 rounded-xl border border-[#2c2c36] bg-[#121217] p-4">
                      <div className="flex items-center justify-between">
                        <span className="text-[12px] font-semibold text-[#fafafa]">
                          {editingProvider.editIndex === null ? "New AI Provider" : `Edit ${editingProvider.name}`}
                        </span>
                        <button
                          type="button"
                          onClick={() => setEditingProvider(null)}
                          className="text-[11px] text-[#71717a] hover:text-[#e4e4e7]"
                        >
                          Cancel
                        </button>
                      </div>

                      <div className="grid grid-cols-2 gap-3">
                        <div className="space-y-1">
                          <label className="text-[11px] text-[#a1a1aa]">Provider Name</label>
                          <Input
                            value={editingProvider.name}
                            onChange={(e) =>
                              setEditingProvider((p) => (p ? { ...p, name: e.target.value } : null))
                            }
                            placeholder="e.g. OpenAI, Gemini, Ollama"
                          />
                        </div>
                        <div className="space-y-1">
                          <label className="text-[11px] text-[#a1a1aa]">Base URL</label>
                          <Input
                            value={editingProvider.base_url}
                            onChange={(e) =>
                              setEditingProvider((p) => (p ? { ...p, base_url: e.target.value } : null))
                            }
                            placeholder="https://api.openai.com/v1"
                          />
                        </div>
                      </div>

                      <div className="space-y-1">
                        <label className="text-[11px] text-[#a1a1aa]">API Key</label>
                        <div className="flex gap-1.5">
                          <Input
                            type={showApiKey ? "text" : "password"}
                            value={editingProvider.api_key}
                            onChange={(e) =>
                              setEditingProvider((p) => (p ? { ...p, api_key: e.target.value } : null))
                            }
                            placeholder="sk-... (optional for local Ollama)"
                            className="flex-1 font-mono"
                          />
                          <IconButton
                            title={showApiKey ? "Hide API key" : "Show API key"}
                            onClick={() => setShowApiKey((v) => !v)}
                            className="h-8 w-8 rounded-md border border-[#26262e]"
                          >
                            <HugeiconsIcon icon={showApiKey ? ViewOffIcon : ViewIcon} size={13} strokeWidth={1.8} />
                          </IconButton>
                        </div>
                      </div>

                      <div className="space-y-1">
                        <div className="flex items-center justify-between">
                          <label className="text-[11px] text-[#a1a1aa]">Available Models (one per line)</label>
                          <Button
                            size="sm"
                            variant="ghost"
                            disabled={fetchingModels}
                            onClick={() => void handleFetchModelsForDraft()}
                            className="h-6 px-2 text-[10.5px]"
                          >
                            {fetchingModels ? "Fetching..." : "Fetch Models"}
                          </Button>
                        </div>
                        <textarea
                          value={editingProvider.models_text}
                          onChange={(e) =>
                            setEditingProvider((p) => (p ? { ...p, models_text: e.target.value } : null))
                          }
                          rows={3}
                          placeholder={"gpt-4o-mini\ngpt-4o"}
                          className="w-full rounded-lg border border-[#26262e] bg-[#0e0e12] px-2.5 py-2 font-mono text-[11px] text-[#e4e4e7] placeholder-[#52525b] focus:border-[#52525b] focus:outline-none"
                        />
                      </div>

                      <div className="grid grid-cols-2 gap-3">
                        <div className="space-y-1">
                          <label className="text-[11px] text-[#a1a1aa]">Models Endpoint (optional)</label>
                          <Input
                            value={editingProvider.models_url}
                            onChange={(e) =>
                              setEditingProvider((p) => (p ? { ...p, models_url: e.target.value } : null))
                            }
                            placeholder="Defaults to {base_url}/models"
                          />
                        </div>
                        <div className="space-y-1">
                          <label className="text-[11px] text-[#a1a1aa]">Custom Headers (Key: Value)</label>
                          <Input
                            value={editingProvider.custom_headers}
                            onChange={(e) =>
                              setEditingProvider((p) => (p ? { ...p, custom_headers: e.target.value } : null))
                            }
                            placeholder="HTTP-Referer: https://evetry.app"
                          />
                        </div>
                      </div>

                      <div className="flex justify-end gap-2 pt-1">
                        <Button size="sm" variant="ghost" onClick={() => setEditingProvider(null)}>
                          Cancel
                        </Button>
                        <Button size="sm" variant="primary" onClick={saveProviderDraft}>
                          {editingProvider.editIndex === null ? "Add Provider" : "Update Provider"}
                        </Button>
                      </div>
                    </div>
                  )}

                  {/* Configured Provider Cards */}
                  {ai.providers.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-[#26262e] bg-[#101014] px-4 py-6 text-center">
                      <p className="text-[12px] font-medium text-[#d4d4d8]">No AI providers configured yet</p>
                      <p className="mt-1 text-[11px] text-[#71717a]">
                        Pick a preset above or add a custom OpenAI-compatible endpoint to power AI Copilot.
                      </p>
                    </div>
                  ) : (
                    <div className="grid grid-cols-1 gap-2">
                      {ai.providers.map((p, idx) => (
                        <div
                          key={p.id}
                          className="flex items-center justify-between rounded-xl border border-[#1f1f26] bg-[#121216] px-4 py-3"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="text-[12.5px] font-medium text-[#fafafa]">{p.name}</span>
                              <span className="rounded border border-[#26262e] bg-[#18181e] px-1.5 py-0.5 font-mono text-[10px] text-[#a1a1aa]">
                                {p.models.length} model{p.models.length === 1 ? "" : "s"}
                              </span>
                              {p.api_key ? (
                                <span className="text-[10px] text-[#71717a]">API key set</span>
                              ) : (
                                <span className="text-[10px] text-[#f59e0b]">No key</span>
                              )}
                            </div>
                            <div className="mt-0.5 truncate font-mono text-[10.5px] text-[#71717a]">
                              {p.base_url}
                            </div>
                          </div>
                          <div className="ml-3 flex items-center gap-1.5">
                            <Button size="sm" variant="ghost" onClick={() => openEditProvider(p, idx)}>
                              Edit
                            </Button>
                            <IconButton
                              title="Remove provider"
                              onClick={() => removeProvider(idx)}
                              className="h-7 w-7 text-[#71717a] hover:text-[#ef4444]"
                            >
                              <HugeiconsIcon icon={Delete02Icon} size={13} strokeWidth={1.8} />
                            </IconButton>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </section>

                {/* Model Routing Section */}
                <section className="space-y-3">
                  <div>
                    <h3 className="text-[12.5px] font-semibold text-[#fafafa]">Capability Routing</h3>
                    <p className="text-[11px] text-[#71717a]">
                      Assign which provider and model handles each studio AI capability.
                    </p>
                  </div>
                  <div className="space-y-2.5">
                    {renderSlotCard(
                      "Chat Agent & Copilot",
                      "Powers the detached AI Copilot drawer with live scene tool calling",
                      "chat",
                      "gpt-4o-mini",
                      () => void handleTestChatConnection(),
                      testingChat
                    )}
                    {renderSlotCard(
                      "Image Generation",
                      "Generates custom artwork and assets directly into the media library",
                      "image",
                      "gpt-image-1"
                    )}
                    {renderSlotCard(
                      "Audio Transcriber (STT)",
                      "Generates word-level timed captions from timeline audio",
                      "transcriber",
                      "whisper-1"
                    )}
                  </div>
                </section>
              </div>
            )}

            {activeTab === "viewport" && (
              <div className="space-y-6">
                {/* Interaction Presets */}
                <section className="space-y-2.5">
                  <div>
                    <h3 className="text-[12.5px] font-semibold text-[#fafafa]">Interaction Preset</h3>
                    <p className="text-[11px] text-[#71717a]">
                      Quickly configure viewport editability and gizmo behavior.
                    </p>
                  </div>
                  <div className="grid grid-cols-3 gap-2">
                    {[
                      { id: "full" as const, title: "Full Editor", desc: "All handles, pivot & guides" },
                      { id: "safe" as const, title: "Safe Edit", desc: "Locked aspect, no pivot" },
                      { id: "readonly" as const, title: "Read-Only", desc: "Pan & zoom inspection only" },
                    ].map((pr) => (
                      <button
                        key={pr.id}
                        type="button"
                        onClick={() => applyPreset(pr.id)}
                        className="rounded-xl border border-[#22222a] bg-[#121216] p-3 text-left transition-colors hover:border-[#3f3f4a] hover:bg-[#17171d]"
                      >
                        <div className="text-[12px] font-medium text-[#fafafa]">{pr.title}</div>
                        <div className="mt-0.5 text-[10.5px] text-[#71717a]">{pr.desc}</div>
                      </button>
                    ))}
                  </div>
                </section>

                {/* Snapping & Magnets */}
                <section className="space-y-3 rounded-xl border border-[#1f1f26] bg-[#121216] p-4">
                  <h3 className="text-[12.5px] font-semibold text-[#fafafa]">Snapping & Magnets</h3>
                  <div className="grid grid-cols-2 gap-4">
                    <StackedSliderRow
                      label="Snap Threshold"
                      value={snapPx}
                      min={2}
                      max={24}
                      step={1}
                      displayValue={`${snapPx} px`}
                      onChange={setSnapPx}
                    />
                    <StackedSliderRow
                      label="Angle Magnet"
                      value={angleDeg}
                      min={1}
                      max={15}
                      step={1}
                      displayValue={`${angleDeg}°`}
                      onChange={setAngleDeg}
                    />
                  </div>
                </section>

                {/* Gizmo Elements */}
                <section className="space-y-3 rounded-xl border border-[#1f1f26] bg-[#121216] p-4">
                  <h3 className="text-[12.5px] font-semibold text-[#fafafa]">Gizmo Overlay Elements</h3>
                  <div className="grid grid-cols-2 gap-x-6 gap-y-2">
                    {(
                      [
                        ["show_selection_box", "Selection Outline Box"],
                        ["show_hover_outline", "Hover Outline"],
                        ["show_member_outlines", "Multi-Select Outlines"],
                        ["show_corner_handles", "Corner Resize Handles"],
                        ["show_edge_handles", "Edge Resize Handles"],
                        ["show_rotate_handle", "Rotate Handle"],
                        ["show_pivot_handle", "Pivot Handle"],
                        ["show_hud", "Transform HUD Pill"],
                        ["show_guides", "Smart Alignment Guides"],
                        ["lock_aspect_ratio", "Lock Aspect Ratio by Default"],
                      ] as Array<[keyof GizmoConfig, string]>
                    ).map(([key, label]) => (
                      <SwitchRow
                        key={key}
                        label={label}
                        checked={Boolean(gizmo[key])}
                        onChange={(v) => patchGizmo(key, v as never)}
                      />
                    ))}
                  </div>

                  <div className="grid grid-cols-2 gap-4 border-t border-[#1e1e25] pt-3">
                    <LabeledRow label="Rotate Handle Position">
                      <RonaSelect
                        value={gizmo.rotate_placement}
                        options={[
                          { value: "top", label: "Top" },
                          { value: "bottom", label: "Bottom" },
                        ]}
                        onChange={(v) => patchGizmo("rotate_placement", v as "top" | "bottom")}
                      />
                    </LabeledRow>
                    <LabeledRow label="Text Resize Mode">
                      <RonaSelect
                        value={interaction.text_resize_behavior}
                        options={[
                          { value: "hybrid", label: "Hybrid (Reflow + Scale)" },
                          { value: "reflow_only", label: "Reflow Only" },
                          { value: "scale_font_always", label: "Scale Font Always" },
                        ]}
                        onChange={(v) => patchInteraction("text_resize_behavior", v as TextResizeBehavior)}
                      />
                    </LabeledRow>
                    <StackedSliderRow
                      label="Handle Hit Radius"
                      value={gizmo.handle_hit_radius_px}
                      min={6}
                      max={28}
                      step={1}
                      displayValue={`${gizmo.handle_hit_radius_px} px`}
                      onChange={(v) => patchGizmo("handle_hit_radius_px", v)}
                    />
                    <StackedSliderRow
                      label="Rotate Stem Length"
                      value={gizmo.rotate_stem_px}
                      min={12}
                      max={64}
                      step={2}
                      displayValue={`${gizmo.rotate_stem_px} px`}
                      onChange={(v) => patchGizmo("rotate_stem_px", v)}
                    />
                  </div>
                </section>
              </div>
            )}

            {activeTab === "keymap" && (
              <div className="space-y-6">
                <section className="space-y-3 rounded-xl border border-[#1f1f26] bg-[#121216] p-4">
                  <div>
                    <h3 className="text-[12.5px] font-semibold text-[#fafafa]">Viewport Modifier Keys</h3>
                    <p className="text-[11px] text-[#71717a]">
                      Customize which modifier keys control snapping, aspect constraints, and pivot editing.
                    </p>
                  </div>
                  <div className="grid grid-cols-2 gap-3 pt-1">
                    {(
                      [
                        ["constrain", "Constrain Axis / Aspect"],
                        ["bypass_snap", "Temporarily Bypass Snap"],
                        ["additive_select", "Additive Multi-Select"],
                        ["edit_pivot", "Edit Pivot Point"],
                        ["scale_mode", "Proportional Scale Mode"],
                      ] as Array<[keyof AppSettings["keymap"], string]>
                    ).map(([field, label]) => (
                      <LabeledRow key={field} label={label}>
                        <RonaSelect
                          value={keymap[field]}
                          options={KEY_OPTIONS.map((k) => ({ value: k, label: k.toUpperCase() }))}
                          onChange={(v) => setKey(field, v as KeyChoice)}
                        />
                      </LabeledRow>
                    ))}
                  </div>
                </section>

                <section className="space-y-2.5 rounded-xl border border-[#1f1f26] bg-[#121216] p-4">
                  <h3 className="text-[12.5px] font-semibold text-[#fafafa]">Studio Shortcuts</h3>
                  <div className="divide-y divide-[#1c1c23]">
                    {STUDIO_SHORTCUTS.map((sc) => (
                      <div key={sc.label} className="flex items-center justify-between py-2">
                        <span className="text-[12px] text-[#d4d4d8]">{sc.label}</span>
                        <div className="flex items-center gap-1">
                          {sc.keys.map((k) => (
                            <kbd
                              key={k}
                              className="rounded-md border border-[#2a2a33] bg-[#18181e] px-1.5 py-0.5 font-mono text-[10.5px] text-[#e4e4e7]"
                            >
                              {k}
                            </kbd>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                </section>
              </div>
            )}
          </div>

          {/* Footer Bar */}
          <footer className="flex h-14 shrink-0 items-center justify-between border-t border-[#1c1c23] bg-[#0a0a0d] px-6">
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setSnapPx(8);
                setAngleDeg(5);
                setGizmo({ ...DEFAULT_GIZMO });
                setInteraction({ ...DEFAULT_INTERACTION });
                setFeedback({ ok: true, text: "Viewport & snap defaults restored (click Save Changes)." });
              }}
              className="text-[#71717a] hover:text-[#e4e4e7]"
            >
              Reset Viewport Defaults
            </Button>
            <div className="flex items-center gap-2">
              <Button size="sm" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button size="sm" variant="primary" onClick={handleCommitSave}>
                Save Changes
              </Button>
            </div>
          </footer>
        </div>
      </div>
    </div>
  );
}
