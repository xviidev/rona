import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  Cancel01Icon,
  Settings01Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { HttpEndpointEditor } from "@/components/HttpEndpointEditor";
import { Input, LabeledRow } from "@/components/ui/input";
import {
  Panel,
  PanelContent,
  PanelEmptyState,
  PanelFooter,
  PanelSection,
  PanelTab,
  PanelTabs,
  PanelTitle,
} from "@/components/ui/panel";
import { defaultEndpointForSlot, type AiCapabilitySlot } from "@/lib/ai-endpoint-presets";
import { RonaSelect } from "@/components/ui/select";
import { StackedSliderRow } from "@/components/ui/slider";
import { SwitchRow } from "@/components/ui/switch";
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

export interface SettingsPanelProps {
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
    label: "Groq",
    base_url: "https://api.groq.com/openai/v1",
    defaultModels: ["whisper-large-v3-turbo", "llama-3.3-70b-versatile"],
  },
  {
    label: "OpenRouter",
    base_url: "https://openrouter.ai/api/v1",
    defaultModels: ["openai/gpt-4o-mini", "anthropic/claude-3.5-sonnet"],
  },
  {
    label: "Gemini",
    base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
    defaultModels: ["gemini-2.5-flash", "gemini-2.5-pro"],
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

interface ProviderDraft {
  editIndex: number | null;
  id: string;
  name: string;
  base_url: string;
  models_url: string;
  api_key: string;
  custom_headers: string;
  models_text: string;
  show_key: boolean;
}

function emptyProviderDraft(): ProviderDraft {
  return {
    editIndex: null,
    id: `prov_${Date.now().toString(36)}`,
    name: "",
    base_url: "",
    models_url: "",
    api_key: "",
    custom_headers: "",
    models_text: "",
    show_key: false,
  };
}

function parseModelLines(raw: string): string[] {
  return Array.from(
    new Set(
      raw
        .split(/\r?\n|,/)
        .map((s) => s.trim())
        .filter(Boolean)
    )
  );
}

function normalizeAiConfig(ai?: AiSettingsConfig): AiSettingsConfig {
  return {
    providers: ai?.providers ? ai.providers.map((p) => ({ ...p, models: [...(p.models ?? [])] })) : [],
    chat: { provider_id: ai?.chat?.provider_id ?? "", model: ai?.chat?.model ?? "" },
    image: { provider_id: ai?.image?.provider_id ?? "", model: ai?.image?.model ?? "" },
    transcriber: {
      provider_id: ai?.transcriber?.provider_id ?? "",
      model: ai?.transcriber?.model ?? "",
    },
  };
}

/**
 * Panel kanan Pengaturan ter-dock (300px) — port 1:1 dari `crates/rona-app/src/views/settings_view.rs`.
 * Menggabungkan AI Providers fleksibel (Chat, Image Generator, Transcriber) bersama seluruh
 * pengaturan Viewport, Gizmo, Interaksi, dan Pintasan Studio.
 */
export function SettingsPanel({
  initialTab = "ai",
  settings,
  onClose,
  onSave,
}: SettingsPanelProps) {
  const [activeTab, setActiveTab] = useState<SettingsPanelTab>(initialTab);
  const [draft, setDraft] = useState<AppSettings>(() => ({
    ...settings,
    gizmo: { ...DEFAULT_GIZMO, ...(settings.gizmo ?? {}) },
    interaction: { ...DEFAULT_INTERACTION, ...(settings.interaction ?? {}) },
    ai: normalizeAiConfig(settings.ai),
  }));

  const [editingProvider, setEditingProvider] = useState<ProviderDraft | null>(null);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [testingChat, setTestingChat] = useState(false);
  const [feedback, setFeedback] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    setActiveTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    setDraft({
      ...settings,
      gizmo: { ...DEFAULT_GIZMO, ...(settings.gizmo ?? {}) },
      interaction: { ...DEFAULT_INTERACTION, ...(settings.interaction ?? {}) },
      ai: normalizeAiConfig(settings.ai),
    });
  }, [settings]);

  const gizmo: GizmoConfig = { ...DEFAULT_GIZMO, ...(draft.gizmo ?? {}) };
  const interaction: InteractionConfig = { ...DEFAULT_INTERACTION, ...(draft.interaction ?? {}) };
  const ai: AiSettingsConfig = draft.ai ?? DEFAULT_AI_CONFIG;

  const setGizmo = <K extends keyof GizmoConfig>(field: K, val: GizmoConfig[K]) => {
    setDraft((prev) => ({
      ...prev,
      gizmo: { ...DEFAULT_GIZMO, ...(prev.gizmo ?? {}), [field]: val },
    }));
  };

  const setInteraction = <K extends keyof InteractionConfig>(
    field: K,
    val: InteractionConfig[K]
  ) => {
    setDraft((prev) => ({
      ...prev,
      interaction: { ...DEFAULT_INTERACTION, ...(prev.interaction ?? {}), [field]: val },
    }));
  };

  const setAi = (updater: (cur: AiSettingsConfig) => AiSettingsConfig) => {
    setDraft((prev) => ({
      ...prev,
      ai: updater(normalizeAiConfig(prev.ai)),
    }));
  };

  const setKey = (field: keyof AppSettings["keymap"], val: string) => {
    setDraft((prev) => ({ ...prev, keymap: { ...prev.keymap, [field]: val } }));
  };

  const applyPreset = (preset: "design" | "video" | "simple" | "readonly") => {
    if (preset === "design") {
      setDraft((prev) => ({
        ...prev,
        gizmo: { ...DEFAULT_GIZMO },
        interaction: { ...DEFAULT_INTERACTION },
      }));
    } else if (preset === "video") {
      setDraft((prev) => ({
        ...prev,
        gizmo: { ...DEFAULT_GIZMO, lock_aspect_ratio: true },
        interaction: { ...DEFAULT_INTERACTION },
      }));
    } else if (preset === "simple") {
      setDraft((prev) => ({
        ...prev,
        gizmo: {
          ...DEFAULT_GIZMO,
          show_pivot_handle: false,
          show_member_outlines: false,
          lock_aspect_ratio: true,
          handle_hit_radius_px: 18,
        },
        interaction: {
          ...DEFAULT_INTERACTION,
          allow_multiselect: false,
          allow_marquee: false,
          allow_pivot: false,
          allow_double_click_scope: false,
        },
      }));
    } else {
      setDraft((prev) => ({
        ...prev,
        gizmo: {
          ...DEFAULT_GIZMO,
          show_selection_box: false,
          show_hover_outline: false,
          show_member_outlines: false,
          show_hud: false,
          show_guides: false,
        },
        interaction: { ...DEFAULT_INTERACTION, read_only: true },
      }));
    }
  };

  const handleSaveProviderDraft = () => {
    if (!editingProvider) return;
    const name = editingProvider.name.trim();
    if (!name) {
      setFeedback({ ok: false, text: "Nama provider wajib diisi." });
      return;
    }
    const entry: AiProviderEntry = {
      id: editingProvider.id || `prov_${Date.now().toString(36)}`,
      name,
      base_url: editingProvider.base_url.trim(),
      models_url: editingProvider.models_url.trim() || undefined,
      api_key: editingProvider.api_key.trim(),
      custom_headers: editingProvider.custom_headers.trim() || undefined,
      models: parseModelLines(editingProvider.models_text),
    };
    setAi((cur) => {
      const nextProviders = [...cur.providers];
      if (editingProvider.editIndex !== null && nextProviders[editingProvider.editIndex]) {
        nextProviders[editingProvider.editIndex] = entry;
      } else {
        nextProviders.push(entry);
      }
      return { ...cur, providers: nextProviders };
    });
    setEditingProvider(null);
    setFeedback({ ok: true, text: `Provider "${entry.name}" diperbarui. Klik Simpan untuk menerapkan.` });
  };

  const handleDeleteProvider = (index: number) => {
    const removed = ai.providers[index];
    setAi((cur) => {
      const nextProviders = cur.providers.filter((_, i) => i !== index);
      const clearIfMatch = <T extends { provider_id: string; model: string }>(b: T): T =>
        removed && b.provider_id === removed.id ? { ...b, provider_id: "", model: "" } : b;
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
      setFeedback({ ok: false, text: "Isi Base URL terlebih dahulu." });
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
      setFeedback({ ok: true, text: `${list.length} model dimuat.` });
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
      setFeedback({ ok: false, text: "Pilih Provider & Model Chat terlebih dahulu." });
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
      setFeedback({ ok: true, text: msg || "Koneksi berhasil!" });
    } catch (err) {
      setFeedback({ ok: false, text: String(err) });
    } finally {
      setTestingChat(false);
    }
  };

  const providerOptions = [
    { value: "", label: "— Tidak dipilih —" },
    ...ai.providers.map((p) => ({ value: p.id, label: p.name })),
  ];

  const renderTaskBinding = (
    title: string,
    slot: AiCapabilitySlot,
    modelPlaceholder: string,
    defaultOpen = false,
    onTestConnection?: () => void,
    testingConnection?: boolean
  ) => {
    const binding = ai[slot] ?? { provider_id: "", model: "" };
    const selectedProv = ai.providers.find((p) => p.id === binding.provider_id);
    const modelList = selectedProv?.models ?? [];
    const endpoint = binding.endpoint ?? defaultEndpointForSlot(slot);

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
      <PanelSection title={title} defaultOpen={defaultOpen}>
        <div className="space-y-2 py-0.5">
          <LabeledRow label="Provider">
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
          </LabeledRow>
          <LabeledRow label="Model">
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
          </LabeledRow>

          <HttpEndpointEditor
            slot={slot}
            spec={endpoint}
            onChange={(nextSpec) => patchSlot({ endpoint: nextSpec })}
            onTestConnection={onTestConnection}
            testingConnection={testingConnection}
          />
        </div>
      </PanelSection>
    );
  };

  return (
    <Panel
      side="right"
      title="Pengaturan"
      width={340}
      onClose={onClose}
      closeTitle="Tutup Pengaturan"
    >
      <PanelTabs>
        <PanelTab
          active={activeTab === "ai"}
          onClick={() => setActiveTab("ai")}
          icon={<HugeiconsIcon icon={SparklesIcon} size={12} strokeWidth={1.7} />}
        >
          AI
        </PanelTab>
        <PanelTab
          active={activeTab === "viewport"}
          onClick={() => setActiveTab("viewport")}
          icon={<HugeiconsIcon icon={SlidersHorizontalIcon} size={12} strokeWidth={1.7} />}
        >
          Viewport
        </PanelTab>
        <PanelTab
          active={activeTab === "keymap"}
          onClick={() => setActiveTab("keymap")}
          icon={<HugeiconsIcon icon={Settings01Icon} size={12} strokeWidth={1.7} />}
        >
          Pintasan
        </PanelTab>
      </PanelTabs>

      {activeTab === "ai" && (
        <PanelContent innerClassName="space-y-3">
          {feedback && (
            <div
              className={`rounded-[6px] border px-2.5 py-1.5 text-[10.5px] leading-snug ${
                feedback.ok
                  ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                  : "border-red-500/30 bg-red-500/10 text-red-400"
              }`}
            >
              {feedback.text}
            </div>
          )}

          {/* Pemetaan Tugas AI & Konfigurasi HTTP Endpoint (100% parity rona-app) */}
          <div className="space-y-1">
            {renderTaskBinding(
              "Asisten Chat",
              "chat",
              "gpt-4o-mini",
              true,
              () => void handleTestChatConnection(),
              testingChat
            )}
            {renderTaskBinding("Transcriber / Subtitle AI", "transcriber", "whisper-1", true)}
            {renderTaskBinding("Speech / Text-to-Speech", "speech", "gpt-4o-mini-tts", true)}
            {renderTaskBinding("Generator Gambar", "image", "gpt-image-1", true)}
          </div>

          {/* Daftar Provider AI */}
          <div className="space-y-2 border-t border-[#1f1f25] pt-3">
            <div className="flex items-center justify-between">
              <PanelTitle>AI Providers ({ai.providers.length})</PanelTitle>
              {!editingProvider && (
                <Button
                  variant="secondary"
                  size="sm"
                  className="gap-1"
                  onClick={() => {
                    setFeedback(null);
                    setEditingProvider(emptyProviderDraft());
                  }}
                >
                  <HugeiconsIcon icon={Add01Icon} size={11} strokeWidth={1.8} />
                  <span>Tambah</span>
                </Button>
              )}
            </div>

            {editingProvider && (
              <div className="space-y-2 rounded-[6px] border border-[#32323c] bg-[#16161b] p-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-semibold text-[#fafafa]">
                    {editingProvider.editIndex !== null ? "Edit Provider" : "Provider Baru"}
                  </span>
                  <button
                    type="button"
                    onClick={() => setEditingProvider(null)}
                    className="inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded text-[#8a8a93] hover:bg-[#23232a] hover:text-white"
                  >
                    <HugeiconsIcon icon={Cancel01Icon} size={11} strokeWidth={1.8} />
                  </button>
                </div>

                {/* Preset Cepat */}
                <div className="flex flex-wrap gap-1">
                  {PROVIDER_PRESETS.map((preset) => (
                    <button
                      key={preset.label}
                      type="button"
                      onClick={() =>
                        setEditingProvider((prev) =>
                          prev
                            ? {
                                ...prev,
                                name: preset.label === "Custom" ? prev.name : preset.label,
                                base_url:
                                  preset.label === "Custom" ? prev.base_url : preset.base_url,
                                models_text:
                                  preset.defaultModels.length > 0 && !prev.models_text.trim()
                                    ? preset.defaultModels.join("\n")
                                    : prev.models_text,
                              }
                            : null
                        )
                      }
                      className="cursor-pointer rounded-[4px] border border-[#27272f] bg-[#121216] px-1.5 py-0.5 text-[10px] text-[#a1a1aa] hover:border-[#3f3f49] hover:text-white"
                    >
                      {preset.label}
                    </button>
                  ))}
                </div>

                <div className="space-y-1.5">
                  <input
                    type="text"
                    value={editingProvider.name}
                    onChange={(e) =>
                      setEditingProvider((p) => (p ? { ...p, name: e.target.value } : null))
                    }
                    placeholder="Nama Provider (mis. Groq / OpenAI)"
                    className="h-7 w-full rounded-[4px] border border-[#27272f] bg-[#0e0e11] px-2 text-[11px] text-[#f4f4f5] placeholder-[#52525b] outline-none focus:border-[#52525b]"
                  />
                  <input
                    type="text"
                    value={editingProvider.base_url}
                    onChange={(e) =>
                      setEditingProvider((p) => (p ? { ...p, base_url: e.target.value } : null))
                    }
                    placeholder="Base URL (https://api.openai.com/v1)"
                    className="h-7 w-full rounded-[4px] border border-[#27272f] bg-[#0e0e11] px-2 text-[11px] text-[#f4f4f5] placeholder-[#52525b] outline-none focus:border-[#52525b]"
                  />
                  <div className="flex gap-1">
                    <input
                      type={editingProvider.show_key ? "text" : "password"}
                      value={editingProvider.api_key}
                      onChange={(e) =>
                        setEditingProvider((p) => (p ? { ...p, api_key: e.target.value } : null))
                      }
                      placeholder="API Key"
                      className="h-7 min-w-0 flex-1 rounded-[4px] border border-[#27272f] bg-[#0e0e11] px-2 text-[11px] text-[#f4f4f5] placeholder-[#52525b] outline-none focus:border-[#52525b]"
                    />
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() =>
                        setEditingProvider((p) => (p ? { ...p, show_key: !p.show_key } : null))
                      }
                    >
                      {editingProvider.show_key ? "Tutup" : "Lihat"}
                    </Button>
                  </div>
                  <input
                    type="text"
                    value={editingProvider.models_url}
                    onChange={(e) =>
                      setEditingProvider((p) => (p ? { ...p, models_url: e.target.value } : null))
                    }
                    placeholder="Models URL opsional (kosong = /models)"
                    className="h-7 w-full rounded-[4px] border border-[#27272f] bg-[#0e0e11] px-2 text-[11px] text-[#f4f4f5] placeholder-[#52525b] outline-none focus:border-[#52525b]"
                  />
                  <textarea
                    rows={2}
                    value={editingProvider.custom_headers}
                    onChange={(e) =>
                      setEditingProvider((p) =>
                        p ? { ...p, custom_headers: e.target.value } : null
                      )
                    }
                    placeholder="Custom Headers opsional (Header: Value)"
                    className="w-full resize-none rounded-[4px] border border-[#27272f] bg-[#0e0e11] px-2 py-1 text-[10.5px] text-[#f4f4f5] placeholder-[#52525b] outline-none focus:border-[#52525b]"
                  />
                  <div className="flex items-center justify-between">
                    <span className="text-[10.5px] text-[#8a8a93]">Daftar Model (1 per baris)</span>
                    <button
                      type="button"
                      disabled={fetchingModels}
                      onClick={() => void handleFetchModelsForDraft()}
                      className="cursor-pointer text-[10.5px] text-[#e4e4e7] underline-offset-2 hover:underline disabled:opacity-40"
                    >
                      {fetchingModels ? "Memuat..." : "Muat Model"}
                    </button>
                  </div>
                  <textarea
                    rows={3}
                    value={editingProvider.models_text}
                    onChange={(e) =>
                      setEditingProvider((p) => (p ? { ...p, models_text: e.target.value } : null))
                    }
                    placeholder="whisper-1&#10;gpt-4o-mini"
                    className="mono w-full resize-y rounded-[4px] border border-[#27272f] bg-[#0e0e11] px-2 py-1 text-[10.5px] text-[#f4f4f5] placeholder-[#52525b] outline-none focus:border-[#52525b]"
                  />
                </div>

                <div className="flex justify-end gap-1.5 pt-1">
                  <Button variant="ghost" size="sm" onClick={() => setEditingProvider(null)}>
                    Batal
                  </Button>
                  <Button variant="primary" size="sm" onClick={handleSaveProviderDraft}>
                    Simpan Provider
                  </Button>
                </div>
              </div>
            )}

            {ai.providers.length === 0 && !editingProvider ? (
              <PanelEmptyState
                title="Belum ada AI Provider"
                subtitle="Tambahkan provider OpenAI, Groq, OpenRouter, Gemini, AssemblyAI, atau Ollama untuk mengaktifkan Chat & Subtitle AI."
              />
            ) : (
              <div className="space-y-1.5">
                {ai.providers.map((prov, idx) => (
                  <div
                    key={prov.id}
                    className="flex items-center justify-between gap-2 rounded-[6px] border border-[#222229] bg-[#141418] px-2.5 py-2"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[11.5px] font-medium text-[#f4f4f5]">
                        {prov.name}
                      </div>
                      <div className="truncate text-[10px] text-[#71717a]">
                        {prov.models.length} model · {prov.api_key ? "Key tersimpan" : "Tanpa key"}
                      </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() =>
                          setEditingProvider({
                            editIndex: idx,
                            id: prov.id,
                            name: prov.name,
                            base_url: prov.base_url,
                            models_url: prov.models_url ?? "",
                            api_key: prov.api_key,
                            custom_headers: prov.custom_headers ?? "",
                            models_text: prov.models.join("\n"),
                            show_key: false,
                          })
                        }
                      >
                        Edit
                      </Button>
                      <button
                        type="button"
                        title="Hapus provider"
                        onClick={() => handleDeleteProvider(idx)}
                        className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded text-[#71717a] hover:bg-[#23232a] hover:text-red-400"
                      >
                        <HugeiconsIcon icon={Cancel01Icon} size={11} strokeWidth={1.8} />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </PanelContent>
      )}

      {activeTab === "viewport" && (
        <PanelContent innerClassName="space-y-3">
          <div className="space-y-1.5">
            <PanelTitle>Viewport Preset</PanelTitle>
            <div className="grid grid-cols-2 gap-1.5">
              {(
                [
                  ["design", "Design"],
                  ["video", "Video"],
                  ["simple", "Simple"],
                  ["readonly", "Read-Only"],
                ] as const
              ).map(([id, label]) => (
                <Button key={id} variant="secondary" size="sm" onClick={() => applyPreset(id)}>
                  {label}
                </Button>
              ))}
            </div>
          </div>

          <div className="space-y-1.5 border-t border-[#1f1f25] pt-3">
            <PanelTitle>Viewport Interaction</PanelTitle>
            {(
              [
                ["read_only", "Read-Only Mode"],
                ["allow_select", "Allow Object Selection"],
                ["allow_multiselect", "Allow Multi-Select"],
                ["allow_marquee", "Allow Marquee Drag"],
                ["allow_move", "Allow Move / Drag"],
                ["allow_resize", "Allow Resize Handles"],
                ["allow_rotate", "Allow Rotate Handle"],
                ["allow_pivot", "Allow Pivot Drag"],
                ["require_modifier_for_pivot", "Require Key for Pivot"],
                ["allow_pan", "Allow Camera Pan"],
                ["allow_zoom", "Allow Camera Zoom"],
                ["allow_double_click_scope", "Double-Click Enter Group"],
              ] as const
            ).map(([field, label]) => (
              <SwitchRow
                key={field}
                label={label}
                checked={Boolean(interaction[field])}
                onCheckedChange={(v) => setInteraction(field, v)}
              />
            ))}
            <LabeledRow label="Text Resize">
              <RonaSelect
                value={interaction.text_resize_behavior}
                onChange={(v) => setInteraction("text_resize_behavior", v as TextResizeBehavior)}
                options={[
                  { value: "hybrid", label: "Hybrid (Scale Font)" },
                  { value: "box_only", label: "Box Only (Figma)" },
                ]}
              />
            </LabeledRow>
          </div>

          <div className="space-y-1.5 border-t border-[#1f1f25] pt-3">
            <PanelTitle>Viewport Gizmo</PanelTitle>
            {(
              [
                ["show_selection_box", "Selection Outline Box"],
                ["show_hover_outline", "Hover Outline"],
                ["show_member_outlines", "Selection Member Outlines"],
                ["show_corner_handles", "Corner Handles"],
                ["show_edge_handles", "Edge Handles"],
                ["lock_aspect_ratio", "Lock Aspect Ratio"],
                ["show_rotate_handle", "Rotate Handle"],
                ["show_pivot_handle", "Pivot Handle"],
                ["show_hud", "Drag Info Pill (HUD)"],
                ["show_guides", "Smart Guides Overlay"],
              ] as const
            ).map(([field, label]) => (
              <SwitchRow
                key={field}
                label={label}
                checked={Boolean(gizmo[field])}
                onCheckedChange={(v) => setGizmo(field, v)}
              />
            ))}
            <LabeledRow label="Rotate Pos">
              <RonaSelect
                value={gizmo.rotate_placement}
                onChange={(v) => setGizmo("rotate_placement", v as "top" | "bottom")}
                options={[
                  { value: "top", label: "Top" },
                  { value: "bottom", label: "Bottom" },
                ]}
              />
            </LabeledRow>
            <StackedSliderRow
              label="Handle Hit Radius"
              value={gizmo.handle_hit_radius_px ?? 12}
              min={6}
              max={32}
              step={1}
              suffix=" px"
              decimals={0}
              onChange={(v) => setGizmo("handle_hit_radius_px", v)}
            />
            <StackedSliderRow
              label="Rotate Stem Distance"
              value={gizmo.rotate_stem_px ?? 30}
              min={14}
              max={64}
              step={2}
              suffix=" px"
              decimals={0}
              onChange={(v) => setGizmo("rotate_stem_px", v)}
            />
          </div>
        </PanelContent>
      )}

      {activeTab === "keymap" && (
        <PanelContent innerClassName="space-y-2.5">
          <PanelTitle>Modifier Pintasan</PanelTitle>
          {(
            [
              ["constrain_key", "Constrain / Aspect Ratio"],
              ["from_center_key", "Scale From Center"],
              ["bypass_snap_key", "Bypass Magnet Snap"],
              ["additive_select_key", "Additive Multi-Select"],
              ["pivot_modifier_key", "Pivot Drag Modifier"],
            ] as const
          ).map(([field, label]) => (
            <LabeledRow key={field} label={label}>
              <RonaSelect
                value={draft.keymap[field]}
                onChange={(v) => setKey(field, v)}
                options={KEY_OPTIONS.map((k) => ({ value: k, label: k.toUpperCase() }))}
              />
            </LabeledRow>
          ))}
        </PanelContent>
      )}

      <PanelFooter>
        <Button
          variant="primary"
          size="sm"
          className="w-full justify-center font-semibold"
          onClick={() => {
            onSave(draft);
            setFeedback({ ok: true, text: "Pengaturan tersimpan." });
          }}
        >
          Simpan Pengaturan
        </Button>
      </PanelFooter>
    </Panel>
  );
}
