import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  ArrowDown01Icon,
  Cancel01Icon,
  Cursor02Icon,
  Delete02Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
  UndoIcon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { HttpEndpointEditor } from "@/components/HttpEndpointEditor";
import { Button, IconButton } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { RonaSelect, SelectRow } from "@/components/ui/select";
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
import { cn } from "@/lib/utils";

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
    providers: Array.isArray(src?.providers)
      ? src.providers.map((p) => ({ ...p, models: [...(p.models ?? [])] }))
      : [],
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
  icon: typeof SparklesIcon;
}> = [
  { id: "ai", label: "AI & Models", icon: SparklesIcon },
  { id: "viewport", label: "Viewport", icon: SlidersHorizontalIcon },
  { id: "keymap", label: "Keymap", icon: Cursor02Icon },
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

  const setKey = (field: keyof AppSettings["keymap"], val: KeyChoice) =>
    setKeymap((prev) => ({ ...prev, [field]: val }));

  const patchGizmo = <K extends keyof GizmoConfig>(key: K, val: GizmoConfig[K]) =>
    setGizmo((prev) => ({ ...prev, [key]: val }));

  const patchInteraction = <K extends keyof InteractionConfig>(key: K, val: InteractionConfig[K]) =>
    setInteraction((prev) => ({ ...prev, [key]: val }));

  const activePreset: "full" | "safe" | "readonly" | null = interaction.read_only
    ? "readonly"
    : !interaction.allow_pivot && gizmo.lock_aspect_ratio
      ? "safe"
      : interaction.allow_pivot && !gizmo.lock_aspect_ratio && gizmo.show_selection_box
        ? "full"
        : null;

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
    setFeedback({ ok: true, text: `Provider "${name}" staged. Click Save to apply.` });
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
      setFeedback({ ok: false, text: "Select a Chat Provider and Model first." });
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
    { value: "", label: "Not configured" },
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

  const renderSlotRow = (
    title: string,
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
      <div key={slot}>
        <button
          type="button"
          onClick={() => setExpandedSlot(isExpanded ? null : slot)}
          className="flex h-[34px] w-full cursor-pointer items-center justify-between gap-2 px-3 text-left transition-colors hover:bg-[#16161c]"
        >
          <span className="text-[11.5px] font-medium text-[#e4e4e7]">{title}</span>
          <div className="flex min-w-0 items-center gap-2">
            {selectedProv && binding.model ? (
              <span className="max-w-[240px] truncate rounded-[4px] border border-[#25252d] bg-[#16161b] px-1.5 py-[1px] font-mono text-[10px] text-[#d4d4d8]">
                {selectedProv.name} · {binding.model}
              </span>
            ) : (
              <span className="text-[10.5px] text-[#52525b]">Unassigned</span>
            )}
            <HugeiconsIcon
              icon={ArrowDown01Icon}
              size={12}
              strokeWidth={1.8}
              className={cn(
                "shrink-0 text-[#71717a] transition-transform duration-150",
                isExpanded && "rotate-180 text-[#d4d4d8]"
              )}
            />
          </div>
        </button>

        {isExpanded && (
          <div className="space-y-2.5 border-t border-[#1c1c23] bg-[#141418] px-3 py-3">
            <div className="grid grid-cols-2 gap-2.5">
              <div className="space-y-1">
                <label className="block text-[10.5px] text-[#7e7e88]">Provider</label>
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
                <label className="block text-[10.5px] text-[#7e7e88]">Model</label>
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
    <Dialog
      open={open}
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose();
      }}
    >
      <DialogContent className="w-[740px] max-w-[92vw] overflow-hidden p-0">
        {/* Header */}
        <DialogHeader>
          <DialogTitle>Settings</DialogTitle>
          <DialogClose
            title="Close"
            className="inline-flex h-6 w-6 items-center justify-center rounded-[5px] text-[#7e7e88] transition-colors hover:bg-[#1e1e24] hover:text-[#f4f4f5]"
          >
            <HugeiconsIcon icon={Cancel01Icon} size={13} strokeWidth={1.8} />
          </DialogClose>
        </DialogHeader>

        {/* Split Body */}
        <div className="flex h-[min(540px,74vh)]">
          {/* Left Navigation */}
          <aside className="flex w-[164px] shrink-0 flex-col border-r border-[#1f1f25] bg-[#101014] p-2">
            <nav className="space-y-0.5">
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
                    className={cn(
                      "flex h-[28px] w-full cursor-pointer items-center gap-2 rounded-[5px] px-2 text-left text-[11.5px] transition-colors",
                      active
                        ? "bg-[#202028] font-medium text-[#f4f4f5]"
                        : "text-[#8a8a93] hover:bg-[#17171d] hover:text-[#d4d4d8]"
                    )}
                  >
                    <HugeiconsIcon
                      icon={item.icon}
                      size={13}
                      strokeWidth={1.8}
                      className={active ? "shrink-0 text-[#f4f4f5]" : "shrink-0 text-[#6e6e78]"}
                    />
                    <span className="truncate">{item.label}</span>
                  </button>
                );
              })}
            </nav>
          </aside>

          {/* Right Content Pane */}
          <div className="min-w-0 flex-1 overflow-y-auto bg-[#141418] px-4 py-3.5">
            {feedback && (
              <div
                className={cn(
                  "mb-3 flex items-center justify-between gap-2 rounded-[5px] border px-2.5 py-1.5 text-[11px]",
                  feedback.ok
                    ? "border-[#2a2a33] bg-[#18181e] text-[#e4e4e7]"
                    : "border-[#ef4444]/40 bg-[#ef4444]/10 text-[#fca5a5]"
                )}
              >
                <span className="min-w-0 truncate">{feedback.text}</span>
                <button
                  type="button"
                  onClick={() => setFeedback(null)}
                  className="shrink-0 cursor-pointer text-[#71717a] hover:text-[#f4f4f5]"
                  aria-label="Dismiss"
                >
                  <HugeiconsIcon icon={Cancel01Icon} size={11} strokeWidth={1.8} />
                </button>
              </div>
            )}

            {/* TAB: AI & MODELS */}
            {activeTab === "ai" && (
              <div className="space-y-4">
                {/* Providers */}
                <section className="space-y-2">
                  <div className="flex items-center justify-between">
                    <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                      Providers
                    </h3>
                    {!editingProvider && (
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => openNewProvider()}
                        className="h-[22px] gap-1 px-2 text-[10.5px]"
                      >
                        <HugeiconsIcon icon={Add01Icon} size={11} strokeWidth={2} />
                        Add
                      </Button>
                    )}
                  </div>

                  {/* Quick Presets */}
                  {!editingProvider && (
                    <div className="flex flex-wrap gap-1">
                      {PROVIDER_PRESETS.map((pr) => (
                        <button
                          key={pr.label}
                          type="button"
                          onClick={() => openNewProvider(pr)}
                          className="h-[22px] cursor-pointer rounded-[4px] border border-[#23232a] bg-[#101014] px-2 text-[10.5px] text-[#8a8a93] transition-colors hover:border-[#34343f] hover:bg-[#191920] hover:text-[#f4f4f5]"
                        >
                          + {pr.label}
                        </button>
                      ))}
                    </div>
                  )}

                  {/* Inline Provider Editor */}
                  {editingProvider && (
                    <div className="space-y-2.5 rounded-[6px] border border-[#2a2a33] bg-[#101014] p-3">
                      <div className="flex items-center justify-between border-b border-[#1c1c23] pb-2">
                        <span className="text-[11.5px] font-medium text-[#f4f4f5]">
                          {editingProvider.editIndex === null
                            ? "New Provider"
                            : `Edit ${editingProvider.name}`}
                        </span>
                        <button
                          type="button"
                          onClick={() => setEditingProvider(null)}
                          className="cursor-pointer text-[11px] text-[#7e7e88] hover:text-[#f4f4f5]"
                        >
                          Cancel
                        </button>
                      </div>

                      <div className="grid grid-cols-2 gap-2.5">
                        <div className="space-y-1">
                          <label className="block text-[10.5px] text-[#7e7e88]">Name</label>
                          <Input
                            value={editingProvider.name}
                            onChange={(e) =>
                              setEditingProvider((p) => (p ? { ...p, name: e.target.value } : null))
                            }
                            placeholder="OpenAI, Gemini, Ollama..."
                          />
                        </div>
                        <div className="space-y-1">
                          <label className="block text-[10.5px] text-[#7e7e88]">Base URL</label>
                          <Input
                            value={editingProvider.base_url}
                            onChange={(e) =>
                              setEditingProvider((p) =>
                                p ? { ...p, base_url: e.target.value } : null
                              )
                            }
                            placeholder="https://api.openai.com/v1"
                            className="font-mono"
                          />
                        </div>
                      </div>

                      <div className="space-y-1">
                        <label className="block text-[10.5px] text-[#7e7e88]">API Key</label>
                        <div className="flex items-center gap-1.5">
                          <Input
                            type={showApiKey ? "text" : "password"}
                            value={editingProvider.api_key}
                            onChange={(e) =>
                              setEditingProvider((p) =>
                                p ? { ...p, api_key: e.target.value } : null
                              )
                            }
                            placeholder="sk-... (optional for local Ollama)"
                            className="flex-1 font-mono"
                          />
                          <IconButton
                            title={showApiKey ? "Hide API key" : "Show API key"}
                            onClick={() => setShowApiKey((v) => !v)}
                            className="h-6 w-6 shrink-0 rounded-[4px] border border-[#23232a] bg-[#141418]"
                          >
                            <HugeiconsIcon
                              icon={showApiKey ? ViewOffIcon : ViewIcon}
                              size={12}
                              strokeWidth={1.8}
                            />
                          </IconButton>
                        </div>
                      </div>

                      <div className="space-y-1">
                        <div className="flex items-center justify-between">
                          <label className="text-[10.5px] text-[#7e7e88]">
                            Models (one per line)
                          </label>
                          <Button
                            size="sm"
                            variant="ghost"
                            disabled={fetchingModels}
                            onClick={() => void handleFetchModelsForDraft()}
                            className="h-[20px] px-1.5 text-[10.5px]"
                          >
                            {fetchingModels ? "Fetching..." : "Fetch Models"}
                          </Button>
                        </div>
                        <textarea
                          value={editingProvider.models_text}
                          onChange={(e) =>
                            setEditingProvider((p) =>
                              p ? { ...p, models_text: e.target.value } : null
                            )
                          }
                          rows={3}
                          spellCheck={false}
                          placeholder={"gpt-4o-mini\ngpt-4o"}
                          className="w-full rounded-[4px] border border-[#23232a] bg-[#141418] px-2 py-1.5 font-mono text-[11px] leading-[16px] text-[#f4f4f5] placeholder-[#52525b] focus:border-white/35 focus:outline-none"
                        />
                      </div>

                      <div className="grid grid-cols-2 gap-2.5">
                        <div className="space-y-1">
                          <label className="block text-[10.5px] text-[#7e7e88]">
                            Models URL (optional)
                          </label>
                          <Input
                            value={editingProvider.models_url}
                            onChange={(e) =>
                              setEditingProvider((p) =>
                                p ? { ...p, models_url: e.target.value } : null
                              )
                            }
                            placeholder="{base_url}/models"
                            className="font-mono"
                          />
                        </div>
                        <div className="space-y-1">
                          <label className="block text-[10.5px] text-[#7e7e88]">
                            Custom Headers
                          </label>
                          <Input
                            value={editingProvider.custom_headers}
                            onChange={(e) =>
                              setEditingProvider((p) =>
                                p ? { ...p, custom_headers: e.target.value } : null
                              )
                            }
                            placeholder="Key: Value"
                            className="font-mono"
                          />
                        </div>
                      </div>

                      <div className="flex justify-end gap-1.5 border-t border-[#1c1c23] pt-2">
                        <Button size="sm" variant="ghost" onClick={() => setEditingProvider(null)}>
                          Cancel
                        </Button>
                        <Button size="sm" variant="primary" onClick={saveProviderDraft}>
                          {editingProvider.editIndex === null ? "Add Provider" : "Update"}
                        </Button>
                      </div>
                    </div>
                  )}

                  {/* Configured Provider List */}
                  {ai.providers.length === 0 ? (
                    <div className="rounded-[6px] border border-dashed border-[#24242c] bg-[#101014] px-3 py-4 text-center text-[11px] text-[#71717a]">
                      No providers configured. Pick a preset above or click Add.
                    </div>
                  ) : (
                    <div className="divide-y divide-[#1a1a20] overflow-hidden rounded-[6px] border border-[#1f1f25] bg-[#101014]">
                      {ai.providers.map((p, idx) => (
                        <div
                          key={p.id}
                          className="flex items-center justify-between gap-2 px-3 py-2"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="text-[11.5px] font-medium text-[#f4f4f5]">
                                {p.name}
                              </span>
                              <span className="rounded-[4px] border border-[#23232a] bg-[#16161b] px-1.5 py-[0.5px] font-mono text-[9.5px] text-[#a1a1aa]">
                                {p.models.length} model{p.models.length === 1 ? "" : "s"}
                              </span>
                              {p.api_key ? (
                                <span className="text-[10px] text-[#71717a]">Key set</span>
                              ) : (
                                <span className="text-[10px] text-[#f59e0b]">No key</span>
                              )}
                            </div>
                            <div className="truncate font-mono text-[10px] text-[#6e6e78]">
                              {p.base_url}
                            </div>
                          </div>
                          <div className="flex shrink-0 items-center gap-1">
                            <Button
                              size="sm"
                              variant="ghost"
                              onClick={() => openEditProvider(p, idx)}
                              className="h-6 px-2 text-[11px]"
                            >
                              Edit
                            </Button>
                            <IconButton
                              title="Remove provider"
                              onClick={() => removeProvider(idx)}
                              className="h-6 w-6 text-[#71717a] hover:text-[#ef4444]"
                            >
                              <HugeiconsIcon icon={Delete02Icon} size={12} strokeWidth={1.8} />
                            </IconButton>
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </section>

                {/* Capability Routing */}
                <section className="space-y-2">
                  <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                    Capability Routing
                  </h3>
                  <div className="divide-y divide-[#1a1a20] overflow-hidden rounded-[6px] border border-[#1f1f25] bg-[#101014]">
                    {renderSlotRow(
                      "Chat Agent",
                      "chat",
                      "gpt-4o-mini",
                      () => void handleTestChatConnection(),
                      testingChat
                    )}
                    {renderSlotRow("Image Generation", "image", "gpt-image-1")}
                    {renderSlotRow("Audio Transcriber", "transcriber", "whisper-1")}
                  </div>
                </section>
              </div>
            )}

            {/* TAB: VIEWPORT */}
            {activeTab === "viewport" && (
              <div className="space-y-4">
                {/* Preset */}
                <section className="space-y-2">
                  <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                    Interaction Preset
                  </h3>
                  <div className="grid grid-cols-3 gap-0.5 rounded-[6px] border border-[#23232a] bg-[#101014] p-0.5">
                    {(
                      [
                        { id: "full", label: "Full Editor" },
                        { id: "safe", label: "Safe Edit" },
                        { id: "readonly", label: "Read-Only" },
                      ] as const
                    ).map((pr) => {
                      const active = activePreset === pr.id;
                      return (
                        <button
                          key={pr.id}
                          type="button"
                          onClick={() => applyPreset(pr.id)}
                          className={cn(
                            "h-[24px] cursor-pointer rounded-[4px] text-[11px] transition-colors",
                            active
                              ? "bg-[#25252d] font-medium text-[#f4f4f5]"
                              : "text-[#8a8a93] hover:text-[#e4e4e7]"
                          )}
                        >
                          {pr.label}
                        </button>
                      );
                    })}
                  </div>
                </section>

                {/* Snapping */}
                <section className="space-y-2">
                  <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                    Snapping & Magnets
                  </h3>
                  <div className="grid grid-cols-2 gap-4 rounded-[6px] border border-[#1f1f25] bg-[#101014] px-3 py-2.5">
                    <StackedSliderRow
                      label="Snap Threshold"
                      value={snapPx}
                      min={2}
                      max={24}
                      step={1}
                      suffix=" px"
                      onChange={setSnapPx}
                    />
                    <StackedSliderRow
                      label="Angle Magnet"
                      value={angleDeg}
                      min={1}
                      max={15}
                      step={1}
                      suffix="°"
                      onChange={setAngleDeg}
                    />
                  </div>
                </section>

                {/* Gizmo Elements */}
                <section className="space-y-2">
                  <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                    Gizmo Overlays
                  </h3>
                  <div className="space-y-2.5 rounded-[6px] border border-[#1f1f25] bg-[#101014] px-3 py-2.5">
                    <div className="grid grid-cols-2 gap-x-5 gap-y-0.5">
                      {(
                        [
                          ["show_selection_box", "Selection Box"],
                          ["show_hover_outline", "Hover Outline"],
                          ["show_member_outlines", "Multi-Select Outlines"],
                          ["show_corner_handles", "Corner Handles"],
                          ["show_edge_handles", "Edge Handles"],
                          ["show_rotate_handle", "Rotate Handle"],
                          ["show_pivot_handle", "Pivot Handle"],
                          ["show_hud", "Transform HUD"],
                          ["show_guides", "Alignment Guides"],
                          ["lock_aspect_ratio", "Lock Aspect Ratio"],
                        ] as Array<[keyof GizmoConfig, string]>
                      ).map(([key, label]) => (
                        <SwitchRow
                          key={key}
                          label={label}
                          checked={Boolean(gizmo[key])}
                          onCheckedChange={(v) => patchGizmo(key, v as never)}
                        />
                      ))}
                    </div>

                    <div className="space-y-2 border-t border-[#1b1b21] pt-2.5">
                      <div className="grid grid-cols-2 gap-x-5 gap-y-1">
                        <SelectRow
                          label="Rotate Handle"
                          value={gizmo.rotate_placement}
                          controlWidth={112}
                          options={[
                            { value: "top", label: "Top" },
                            { value: "bottom", label: "Bottom" },
                          ]}
                          onChange={(v) => patchGizmo("rotate_placement", v as "top" | "bottom")}
                        />
                        <SelectRow
                          label="Text Resize"
                          value={interaction.text_resize_behavior}
                          controlWidth={112}
                          options={[
                            { value: "hybrid", label: "Hybrid" },
                            { value: "reflow_only", label: "Reflow Only" },
                            { value: "scale_font_always", label: "Scale Font" },
                          ]}
                          onChange={(v) =>
                            patchInteraction("text_resize_behavior", v as TextResizeBehavior)
                          }
                        />
                      </div>

                      <div className="grid grid-cols-2 gap-4 pt-1">
                        <StackedSliderRow
                          label="Hit Radius"
                          value={gizmo.handle_hit_radius_px ?? 12}
                          min={6}
                          max={28}
                          step={1}
                          suffix=" px"
                          onChange={(v) => patchGizmo("handle_hit_radius_px", v)}
                        />
                        <StackedSliderRow
                          label="Rotate Stem"
                          value={gizmo.rotate_stem_px ?? 30}
                          min={12}
                          max={64}
                          step={2}
                          suffix=" px"
                          onChange={(v) => patchGizmo("rotate_stem_px", v)}
                        />
                      </div>
                    </div>
                  </div>
                </section>

                {/* Interaction */}
                <section className="space-y-2">
                  <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                    Interaction
                  </h3>
                  <div className="grid grid-cols-2 gap-x-5 gap-y-0.5 rounded-[6px] border border-[#1f1f25] bg-[#101014] px-3 py-2">
                    <SwitchRow
                      label="Read-Only Mode"
                      checked={interaction.read_only}
                      onCheckedChange={(v) => patchInteraction("read_only", v)}
                    />
                    <SwitchRow
                      label="Allow Pivot Edit"
                      checked={interaction.allow_pivot}
                      onCheckedChange={(v) => patchInteraction("allow_pivot", v)}
                    />
                    <SwitchRow
                      label="Modifier for Pivot"
                      checked={Boolean(interaction.require_modifier_for_pivot)}
                      onCheckedChange={(v) => patchInteraction("require_modifier_for_pivot", v)}
                    />
                    <SwitchRow
                      label="Double-Click Scope"
                      checked={interaction.allow_double_click_scope}
                      onCheckedChange={(v) => patchInteraction("allow_double_click_scope", v)}
                    />
                  </div>
                </section>
              </div>
            )}

            {/* TAB: KEYMAP */}
            {activeTab === "keymap" && (
              <div className="space-y-4">
                <section className="space-y-2">
                  <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                    Modifier Keys
                  </h3>
                  <div className="divide-y divide-[#1a1a20] rounded-[6px] border border-[#1f1f25] bg-[#101014] px-3">
                    {(
                      [
                        ["constrain", "Constrain Axis / Aspect"],
                        ["bypass_snap", "Temporarily Bypass Snap"],
                        ["additive_select", "Additive Multi-Select"],
                        ["edit_pivot", "Edit Pivot Point"],
                        ["scale_mode", "Proportional Scale Mode"],
                      ] as Array<[keyof AppSettings["keymap"], string]>
                    ).map(([field, label]) => (
                      <div key={field} className="py-1">
                        <SelectRow
                          label={label}
                          value={keymap[field] ?? "shift"}
                          controlWidth={104}
                          options={KEY_OPTIONS.map((k) => ({ value: k, label: k.toUpperCase() }))}
                          onChange={(v) => setKey(field, v as KeyChoice)}
                        />
                      </div>
                    ))}
                  </div>
                </section>

                <section className="space-y-2">
                  <h3 className="text-[10.5px] font-medium uppercase tracking-[0.06em] text-[#7e7e88]">
                    Studio Shortcuts
                  </h3>
                  <div className="divide-y divide-[#1a1a20] rounded-[6px] border border-[#1f1f25] bg-[#101014] px-3">
                    {STUDIO_SHORTCUTS.map((sc) => (
                      <div
                        key={sc.label}
                        className="flex h-[30px] items-center justify-between gap-2"
                      >
                        <span className="text-[11.5px] text-[#a1a1aa]">{sc.label}</span>
                        <div className="flex items-center gap-1">
                          {sc.keys.map((k) => (
                            <kbd
                              key={k}
                              className="inline-flex h-[19px] min-w-[20px] items-center justify-center rounded-[4px] border border-[#26262e] bg-[#16161b] px-1.5 font-mono text-[10px] text-[#e4e4e7]"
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
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between border-t border-[#1f1f25] bg-[#101014] px-4 py-2.5">
          {activeTab === "viewport" ? (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setSnapPx(8);
                setAngleDeg(5);
                setGizmo({ ...DEFAULT_GIZMO });
                setInteraction({ ...DEFAULT_INTERACTION });
                setFeedback({ ok: true, text: "Viewport defaults restored." });
              }}
              className="gap-1 text-[#7e7e88] hover:text-[#f4f4f5]"
            >
              <HugeiconsIcon icon={UndoIcon} size={11} strokeWidth={1.8} />
              Reset Defaults
            </Button>
          ) : (
            <span className="text-[10.5px] text-[#52525b]">Esc to close</span>
          )}
          <div className="flex items-center gap-1.5">
            <Button size="sm" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button size="sm" variant="primary" onClick={handleCommitSave}>
              Save
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
