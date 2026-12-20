import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  ArrowUp01Icon,
  Cancel01Icon,
  CircleIcon,
  CodeIcon,
  Folder01Icon,
  Image01Icon,
  Layers01Icon,
  LockIcon,
  MusicNote01Icon,
  Settings01Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
  SquareIcon,
  SquareUnlock01Icon,
  TextIcon,
  Video01Icon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import type { BrandKit, LayerSummary, StudioState } from "@/lib/rona-types";

export type LeftRailSection = "templates" | "layers" | "assets" | "text" | "brand" | "data" | "script" | "projects";

interface LayersAndMediaProps {
  mode: "forma" | "reel";
  state: StudioState | null;
  onSelect: (ids: string[]) => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLock: (id: string, locked: boolean) => void;
  onReorder: (id: string, targetIndex: number) => void;
  onAddNode: (kind: string, name?: string | null) => void;
  onImportMedia?: () => void;
  onApplyTemplate: (templateId: string) => void;
  onApplyBrandColor: (hex: string) => void;
  onSaveBrandKit: (kit: BrandKit) => void;
  onUpdateScene?: (patch: Record<string, unknown>) => void;
  onResetDemo?: () => void;
  onOpenProjectDialog?: () => void;
  onSaveProject?: () => void;
  onOpenRecentProject?: (path: string) => void;
}

interface RailItem {
  id: LeftRailSection;
  label: string;
  icon: typeof Layers01Icon;
}

const FORMA_RAIL: RailItem[] = [
  { id: "templates", label: "Template", icon: SparklesIcon },
  { id: "layers", label: "Layer", icon: Layers01Icon },
  { id: "assets", label: "Assets", icon: Image01Icon },
  { id: "text", label: "Teks", icon: TextIcon },
  { id: "brand", label: "Brand", icon: SlidersHorizontalIcon },
  { id: "data", label: "Data", icon: Settings01Icon },
  { id: "script", label: "Script", icon: CodeIcon },
  { id: "projects", label: "Proyek", icon: Folder01Icon },
];

const REEL_RAIL: RailItem[] = [
  { id: "templates", label: "Template", icon: SparklesIcon },
  { id: "assets", label: "Assets", icon: Video01Icon },
  { id: "text", label: "Teks", icon: TextIcon },
  { id: "layers", label: "Layer", icon: Layers01Icon },
  { id: "brand", label: "Brand", icon: SlidersHorizontalIcon },
  { id: "data", label: "Data", icon: Settings01Icon },
  { id: "script", label: "Script", icon: CodeIcon },
  { id: "projects", label: "Proyek", icon: Folder01Icon },
];

const SECTION_TITLE: Record<LeftRailSection, string> = {
  templates: "Template",
  layers: "Layer",
  assets: "Assets & Media",
  text: "Teks",
  brand: "Brand Kit",
  data: "Data & Variabel",
  script: "Script (Boa JS)",
  projects: "Proyek & Kanvas",
};

const CANVAS_PRESETS = [
  { label: "16:9 HD", w: 1920, h: 1080 },
  { label: "9:16 Reels", w: 1080, h: 1920 },
  { label: "1:1 Square", w: 1080, h: 1080 },
  { label: "4:5 Feed", w: 1080, h: 1350 },
];

const SCRIPT_SNIPPETS = [
  {
    label: "Rotasi Halus",
    code: "// Putar semua child perlahan\n// node.transform.rotation = t * 30;\n",
  },
  {
    label: "Denyut Skala",
    code: "// Efek pulse berdasarkan waktu t\n// const s = 1 + Math.sin(t * 4) * 0.08;\n",
  },
];

function layerKindIcon(kind: string) {
  const k = kind.toLowerCase();
  if (k === "group") return Folder01Icon;
  if (k === "text") return TextIcon;
  if (k === "video") return Video01Icon;
  if (k === "audio") return MusicNote01Icon;
  if (k === "image") return Image01Icon;
  if (k === "ellipse") return CircleIcon;
  if (k === "effect") return SparklesIcon;
  return SquareIcon;
}

export function LayersAndMedia({
  mode,
  state,
  onSelect,
  onToggleVisible,
  onToggleLock,
  onReorder,
  onAddNode,
  onImportMedia,
  onApplyTemplate,
  onApplyBrandColor,
  onUpdateScene,
  onResetDemo,
  onOpenProjectDialog,
  onSaveProject,
  onOpenRecentProject,
}: LayersAndMediaProps) {
  const [activeSection, setActiveSection] = useState<LeftRailSection>(
    mode === "reel" ? "assets" : "layers"
  );
  const [drawerOpen, setDrawerOpen] = useState(true);
  const [assetSubTab, setAssetSubTab] = useState<"media" | "shapes" | "effects">("media");
  const [newInputKey, setNewInputKey] = useState("");
  const [newInputLabel, setNewInputLabel] = useState("");
  const [newInputKind, setNewInputKind] = useState<"text" | "number" | "color" | "boolean">("text");
  const [scriptDraft, setScriptDraft] = useState(state?.scene.root_script ?? "");

  useEffect(() => {
    setScriptDraft(state?.scene.root_script ?? "");
  }, [state?.scene.root_script, state?.scene.name]);

  // Saat berpindah mode Forma <-> Reel, buka seksi default yang paling relevan
  useEffect(() => {
    setActiveSection(mode === "reel" ? "assets" : "layers");
    setDrawerOpen(true);
  }, [mode]);

  const railItems = mode === "reel" ? REEL_RAIL : FORMA_RAIL;

  const toggleSection = (id: LeftRailSection) => {
    if (drawerOpen && activeSection === id) {
      setDrawerOpen(false);
    } else {
      setActiveSection(id);
      setDrawerOpen(true);
    }
  };

  const layers = state?.layers ?? [];
  const reversed = [...layers].map((l, idx) => ({ layer: l, idx })).reverse();
  const media = state?.media ?? [];
  const templates = state?.templates ?? [];
  const brand = state?.brand_kit;
  const selectedSet = new Set(state?.selected ?? []);

  const handleRowSelect = (ev: React.MouseEvent, layer: LayerSummary) => {
    const active = selectedSet.has(layer.id);
    if (ev.shiftKey) {
      const next = active
        ? (state?.selected ?? []).filter((id) => id !== layer.id)
        : [...(state?.selected ?? []), layer.id];
      onSelect(next);
    } else {
      onSelect([layer.id]);
    }
  };

  return (
    <div className="flex h-full shrink-0 select-none bg-zinc-950">
      {/* Far-Left Vertical Icon Rail (persis dock egui Reel & Forma) */}
      <nav
        aria-label="Navigasi Alat Kiri"
        className="flex h-full w-14 shrink-0 flex-col items-center gap-1 border-r border-zinc-800/90 bg-zinc-950 px-1 py-2"
      >
        {railItems.map((item) => {
          const isActive = drawerOpen && activeSection === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => toggleSection(item.id)}
              title={`${item.label}${isActive ? " (klik untuk tutup)" : ""}`}
              className={`flex w-12 cursor-pointer flex-col items-center justify-center gap-1 rounded-lg py-2 transition-colors ${
                isActive
                  ? "bg-zinc-800/90 text-zinc-100 ring-1 ring-zinc-700"
                  : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200"
              }`}
            >
              <HugeiconsIcon icon={item.icon} size={17} strokeWidth={1.75} />
              <span className="text-[9px] font-medium leading-none tracking-tight">
                {item.label}
              </span>
            </button>
          );
        })}
      </nav>

      {/* Collapsible Drawer Panel */}
      {drawerOpen && (
        <aside className="flex h-full w-64 shrink-0 flex-col border-r border-zinc-800 bg-zinc-950">
          <div className="flex h-10 shrink-0 items-center justify-between border-b border-zinc-800/90 px-3">
            <span className="text-[11px] font-semibold tracking-wide text-zinc-200">
              {SECTION_TITLE[activeSection]}
            </span>
            <button
              type="button"
              onClick={() => setDrawerOpen(false)}
              title="Tutup panel kiri"
              className="cursor-pointer rounded p-1 text-zinc-500 transition-colors hover:bg-zinc-800 hover:text-zinc-200"
            >
              <HugeiconsIcon icon={Cancel01Icon} size={13} strokeWidth={1.8} />
            </button>
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto p-2.5">
            {activeSection === "layers" && (
              <div className="space-y-1">
                {reversed.length === 0 ? (
                  <div className="flex flex-col items-center gap-1.5 rounded-lg border border-dashed border-zinc-800 p-4 text-center text-xs text-zinc-500">
                    <HugeiconsIcon icon={Layers01Icon} size={18} strokeWidth={1.6} className="text-zinc-600" />
                    <span>Belum ada layer di scene.</span>
                  </div>
                ) : (
                  reversed.map(({ layer, idx }) => {
                    const active = selectedSet.has(layer.id);
                    const kindIcon = layerKindIcon(layer.kind);
                    return (
                      <div key={layer.id} className="space-y-0.5">
                        <div
                          onClick={(ev) => handleRowSelect(ev, layer)}
                          className={`group flex cursor-pointer items-center gap-2 rounded-md border px-2 py-1.5 text-xs transition-colors ${
                            active
                              ? "border-indigo-500/80 bg-indigo-600/20 text-zinc-100"
                              : "border-transparent text-zinc-300 hover:bg-zinc-900"
                          }`}
                        >
                          <HugeiconsIcon
                            icon={kindIcon}
                            size={13}
                            strokeWidth={1.7}
                            className={`shrink-0 ${layer.kind === "group" ? "text-zinc-200" : "text-zinc-400"}`}
                          />
                          <div className="min-w-0 flex-1">
                            <div className="truncate font-medium">{layer.name}</div>
                            <div className="text-[10px] text-zinc-500">
                              {layer.kind}
                              {layer.child_count > 0 ? ` (${layer.child_count})` : ""}
                            </div>
                          </div>
                          <div
                            className="flex items-center gap-0.5 opacity-75 group-hover:opacity-100"
                            onClick={(ev) => ev.stopPropagation()}
                          >
                            <button
                              title="Naikkan layer"
                              onClick={() => onReorder(layer.id, Math.min(layers.length - 1, idx + 1))}
                              className="cursor-pointer rounded p-0.5 hover:bg-zinc-700"
                            >
                              <HugeiconsIcon icon={ArrowUp01Icon} size={12} strokeWidth={1.9} />
                            </button>
                            <button
                              title="Turunkan layer"
                              onClick={() => onReorder(layer.id, Math.max(0, idx - 1))}
                              className="cursor-pointer rounded p-0.5 hover:bg-zinc-700"
                            >
                              <HugeiconsIcon icon={ArrowDown01Icon} size={12} strokeWidth={1.9} />
                            </button>
                            <button
                              title="Toggle visibilitas"
                              onClick={() => onToggleVisible(layer.id, !layer.visible)}
                              className="cursor-pointer rounded p-0.5 hover:bg-zinc-700"
                            >
                              <HugeiconsIcon
                                icon={layer.visible ? ViewIcon : ViewOffIcon}
                                size={12}
                                strokeWidth={1.8}
                                className={layer.visible ? "" : "text-zinc-500"}
                              />
                            </button>
                            <button
                              title="Toggle kunci"
                              onClick={() => onToggleLock(layer.id, !layer.locked)}
                              className="cursor-pointer rounded p-0.5 hover:bg-zinc-700"
                            >
                              <HugeiconsIcon
                                icon={layer.locked ? LockIcon : SquareUnlock01Icon}
                                size={12}
                                strokeWidth={1.8}
                                className={layer.locked ? "text-amber-400" : "text-zinc-400"}
                              />
                            </button>
                          </div>
                        </div>

                        {layer.children && layer.children.length > 0 && (
                          <div className="ml-4 space-y-0.5 border-l border-zinc-700/70 pl-2">
                            {layer.children.map((ch) => {
                              const chActive = selectedSet.has(ch.id);
                              return (
                                <div
                                  key={ch.id}
                                  onClick={(ev) => handleRowSelect(ev, ch)}
                                  className={`flex cursor-pointer items-center gap-1.5 rounded px-2 py-1 text-[11px] transition-colors ${
                                    chActive
                                      ? "bg-indigo-600/20 text-zinc-100 ring-1 ring-indigo-500/60"
                                      : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200"
                                  }`}
                                >
                                  <HugeiconsIcon
                                    icon={layerKindIcon(ch.kind)}
                                    size={11}
                                    strokeWidth={1.7}
                                    className="shrink-0 opacity-75"
                                  />
                                  <span className="truncate">{ch.name}</span>
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    );
                  })
                )}
              </div>
            )}

            {activeSection === "assets" && (
              <div className="space-y-3">
                {/* Sub-tab ringkas ala egui Assets panel */}
                <div className="grid grid-cols-3 gap-1 rounded-lg bg-zinc-900 p-0.5">
                  {(
                    [
                      { id: "media", label: "Media" },
                      { id: "shapes", label: "Bentuk" },
                      { id: "effects", label: "Efek" },
                    ] as const
                  ).map((sub) => (
                    <button
                      key={sub.id}
                      type="button"
                      onClick={() => setAssetSubTab(sub.id)}
                      className={`cursor-pointer rounded-md py-1 text-[10px] font-medium transition-colors ${
                        assetSubTab === sub.id
                          ? "bg-zinc-800 text-zinc-100 shadow-sm"
                          : "text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      {sub.label}
                    </button>
                  ))}
                </div>

                {assetSubTab === "media" && (
                  <div className="space-y-2">
                    {onImportMedia && (
                      <Button variant="primary" className="w-full justify-center" onClick={onImportMedia}>
                        <HugeiconsIcon icon={Video01Icon} size={13} strokeWidth={1.8} />
                        Impor Media
                      </Button>
                    )}
                    {media.length === 0 ? (
                      <p className="rounded-lg border border-dashed border-zinc-800 p-3 text-xs leading-relaxed text-zinc-500">
                        Klik <b>Impor Media</b>, drag &amp; drop berkas ke kanvas, atau tekan <b>Ctrl+V</b> untuk paste gambar.
                      </p>
                    ) : (
                      media.map((m) => (
                        <div
                          key={m.id}
                          className="flex items-center gap-2 rounded-md border border-zinc-800 bg-zinc-900/70 p-1.5 text-xs"
                        >
                          {m.thumbnail_data_url ? (
                            <img
                              src={m.thumbnail_data_url}
                              alt={m.name}
                              className="h-10 w-14 shrink-0 rounded border border-zinc-800 bg-zinc-950 object-cover"
                            />
                          ) : (
                            <div className="flex h-10 w-14 shrink-0 items-center justify-center rounded border border-zinc-800 bg-zinc-950 text-zinc-400">
                              <HugeiconsIcon
                                icon={
                                  m.kind.toLowerCase().includes("video")
                                    ? Video01Icon
                                    : m.kind.toLowerCase().includes("audio")
                                      ? MusicNote01Icon
                                      : Image01Icon
                                }
                                size={16}
                                strokeWidth={1.7}
                              />
                            </div>
                          )}
                          <div className="min-w-0 flex-1">
                            <div className="truncate font-medium text-zinc-200">{m.name}</div>
                            <div className="mono mt-0.5 text-[10px] text-zinc-400">
                              {m.duration_secs != null
                                ? `${m.kind}${m.width ? ` · ${m.width}×${m.height}` : ""} · ${m.duration_secs.toFixed(1)}s`
                                : `${m.kind}${m.width ? ` · ${m.width}×${m.height}` : ""}`}
                            </div>
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                )}

                {assetSubTab === "shapes" && (
                  <div className="grid grid-cols-2 gap-1.5">
                    <Button onClick={() => onAddNode("rect", "Card")}>
                      <HugeiconsIcon icon={SquareIcon} size={13} strokeWidth={1.8} /> Persegi
                    </Button>
                    <Button onClick={() => onAddNode("ellipse", "Circle")}>
                      <HugeiconsIcon icon={CircleIcon} size={13} strokeWidth={1.8} /> Lingkaran
                    </Button>
                  </div>
                )}

                {assetSubTab === "effects" && (
                  <div className="space-y-1">
                    {(state?.catalog ?? []).map((fx) => (
                      <button
                        key={fx.id}
                        type="button"
                        onClick={() => onAddNode(`effect:${fx.id}`)}
                        className="flex w-full cursor-pointer items-center justify-between rounded-md border border-zinc-800 bg-zinc-900/60 px-2.5 py-1.5 text-left text-[11px] text-zinc-200 transition-colors hover:border-zinc-600 hover:bg-zinc-900"
                      >
                        <span className="flex items-center gap-1.5">
                          <HugeiconsIcon icon={SparklesIcon} size={12} strokeWidth={1.7} className="text-zinc-400" />
                          {fx.label}
                        </span>
                        <span className="text-[9px] text-zinc-500">{fx.category}</span>
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}

            {activeSection === "text" && (
              <div className="space-y-2">
                <p className="text-[11px] text-zinc-500">
                  Klik preset untuk menambahkan layer teks langsung ke kanvas.
                </p>
                <button
                  type="button"
                  onClick={() => onAddNode("text", "Headline")}
                  className="flex w-full cursor-pointer flex-col items-start rounded-lg border border-zinc-800 bg-zinc-900/60 px-3 py-2.5 text-left transition-colors hover:border-zinc-600 hover:bg-zinc-900"
                >
                  <span className="text-base font-bold tracking-tight text-zinc-100">Judul Utama</span>
                  <span className="text-[10px] text-zinc-500">Headline · Bold</span>
                </button>
                <button
                  type="button"
                  onClick={() => onAddNode("text", "Subheading")}
                  className="flex w-full cursor-pointer flex-col items-start rounded-lg border border-zinc-800 bg-zinc-900/60 px-3 py-2 text-left transition-colors hover:border-zinc-600 hover:bg-zinc-900"
                >
                  <span className="text-sm font-semibold text-zinc-200">Subjudul</span>
                  <span className="text-[10px] text-zinc-500">Subheading · Medium</span>
                </button>
                <button
                  type="button"
                  onClick={() => onAddNode("text", mode === "reel" ? "Caption" : "Body Text")}
                  className="flex w-full cursor-pointer flex-col items-start rounded-lg border border-zinc-800 bg-zinc-900/60 px-3 py-2 text-left transition-colors hover:border-zinc-600 hover:bg-zinc-900"
                >
                  <span className="text-xs text-zinc-300">
                    {mode === "reel" ? "Teks Caption / Subtitle" : "Teks Paragraf"}
                  </span>
                  <span className="text-[10px] text-zinc-500">
                    {mode === "reel" ? "Lower Third · Regular" : "Body · Regular"}
                  </span>
                </button>
              </div>
            )}

            {activeSection === "templates" && (
              <div className="space-y-1.5">
                {templates.map((tpl) => (
                  <button
                    key={tpl.id}
                    type="button"
                    onClick={() => onApplyTemplate(tpl.id)}
                    className="w-full cursor-pointer rounded-md border border-zinc-800 bg-zinc-900/60 p-2.5 text-left transition-colors hover:border-zinc-600 hover:bg-zinc-900"
                  >
                    <div className="text-xs font-semibold text-zinc-100">{tpl.name}</div>
                    <div className="mono mt-0.5 text-[10px] text-zinc-400">
                      {tpl.category} · {tpl.width}×{tpl.height} · {tpl.duration}s
                    </div>
                  </button>
                ))}
              </div>
            )}

            {activeSection === "brand" && (
              <div className="space-y-3">
                <div className="text-xs font-semibold text-zinc-200">{brand?.brand_name ?? "Rona Brand"}</div>
                <div className="grid grid-cols-3 gap-2">
                  {(brand?.colors ?? []).map((hex) => (
                    <button
                      key={hex}
                      type="button"
                      onClick={() => onApplyBrandColor(hex)}
                      title={`Terapkan ${hex} ke layer terpilih`}
                      className="flex cursor-pointer flex-col items-center gap-1 rounded-md border border-zinc-800 p-1.5 transition-colors hover:border-zinc-500"
                    >
                      <span className="h-7 w-full rounded" style={{ background: hex }} />
                      <span className="mono text-[9px] text-zinc-400">{hex}</span>
                    </button>
                  ))}
                </div>
                <p className="text-[10px] text-zinc-500">
                  Klik swatch warna untuk langsung mewarnai layer yang sedang dipilih.
                </p>
              </div>
            )}

            {activeSection === "data" && (
              <div className="space-y-3 text-xs">
                <p className="text-[11px] leading-relaxed text-zinc-400">
                  Variabel input parametrik scene (`scene.inputs`) untuk template dinamis dan binding data.
                </p>
                <div className="space-y-1.5">
                  {(state?.scene.inputs ?? []).length === 0 ? (
                    <div className="rounded-md border border-dashed border-zinc-800 p-2.5 text-[11px] text-zinc-500">
                      Belum ada variabel input. Tambahkan di bawah.
                    </div>
                  ) : (
                    (state?.scene.inputs ?? []).map((inp) => {
                      const ktype = typeof inp.kind === "object" && inp.kind ? inp.kind.type : "text";
                      return (
                        <div
                          key={inp.key}
                          className="space-y-1.5 rounded-md border border-zinc-800 bg-zinc-900/60 p-2"
                        >
                          <div className="flex items-center justify-between gap-1">
                            <div className="min-w-0">
                              <div className="truncate text-[11px] font-medium text-zinc-100">
                                {inp.label}
                              </div>
                              <div className="mono text-[9.5px] text-zinc-500">
                                {inp.key} · {ktype}
                              </div>
                            </div>
                            <button
                              type="button"
                              onClick={() => onUpdateScene?.({ remove_input_key: inp.key })}
                              className="cursor-pointer rounded p-1 text-zinc-500 hover:bg-zinc-800 hover:text-zinc-200"
                              title="Hapus variabel"
                            >
                              <HugeiconsIcon icon={Cancel01Icon} size={11} strokeWidth={1.8} />
                            </button>
                          </div>
                          {ktype === "color" ? (
                            <div className="flex items-center justify-between">
                              <span className="mono text-[10px] text-zinc-400">
                                {String(inp.default_value ?? "#6366F1")}
                              </span>
                              <input
                                type="color"
                                value={String(inp.default_value ?? "#6366F1").slice(0, 7)}
                                onChange={(e) =>
                                  onUpdateScene?.({
                                    upsert_input: {
                                      key: inp.key,
                                      label: inp.label,
                                      kind: "color",
                                      default_value: e.target.value,
                                    },
                                  })
                                }
                                className="h-6 w-9 cursor-pointer rounded border border-zinc-700 bg-zinc-950"
                              />
                            </div>
                          ) : ktype === "boolean" ? (
                            <label className="flex cursor-pointer items-center gap-2 text-[11px] text-zinc-300">
                              <input
                                type="checkbox"
                                checked={Boolean(inp.default_value)}
                                onChange={(e) =>
                                  onUpdateScene?.({
                                    upsert_input: {
                                      key: inp.key,
                                      label: inp.label,
                                      kind: "boolean",
                                      default_value: e.target.checked,
                                    },
                                  })
                                }
                                className="accent-indigo-500"
                              />
                              Aktif
                            </label>
                          ) : ktype === "number" ? (
                            <input
                              type="number"
                              value={Number(inp.default_value ?? 0)}
                              onChange={(e) =>
                                onUpdateScene?.({
                                  upsert_input: {
                                    key: inp.key,
                                    label: inp.label,
                                    kind: "number",
                                    default_value: Number(e.target.value),
                                  },
                                })
                              }
                              className="mono h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-xs text-zinc-100"
                            />
                          ) : (
                            <input
                              type="text"
                              value={String(inp.default_value ?? "")}
                              onChange={(e) =>
                                onUpdateScene?.({
                                  upsert_input: {
                                    key: inp.key,
                                    label: inp.label,
                                    kind: "text",
                                    default_value: e.target.value,
                                  },
                                })
                              }
                              className="h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-xs text-zinc-100"
                            />
                          )}
                        </div>
                      );
                    })
                  )}
                </div>

                {/* Add New Input Form */}
                <div className="space-y-1.5 rounded-lg border border-zinc-800 bg-zinc-900/40 p-2.5">
                  <div className="text-[11px] font-medium text-zinc-200">Tambah Variabel</div>
                  <input
                    type="text"
                    placeholder="key (mis: title_text)"
                    value={newInputKey}
                    onChange={(e) => setNewInputKey(e.target.value)}
                    className="mono h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-[11px] text-zinc-100"
                  />
                  <input
                    type="text"
                    placeholder="Label tampilan"
                    value={newInputLabel}
                    onChange={(e) => setNewInputLabel(e.target.value)}
                    className="h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-[11px] text-zinc-100"
                  />
                  <div className="flex gap-1.5">
                    <select
                      value={newInputKind}
                      onChange={(e) =>
                        setNewInputKind(e.target.value as "text" | "number" | "color" | "boolean")
                      }
                      className="h-7 flex-1 cursor-pointer rounded border border-zinc-800 bg-zinc-950 px-2 text-[11px] text-zinc-100"
                    >
                      <option value="text">Teks</option>
                      <option value="number">Angka</option>
                      <option value="color">Warna</option>
                      <option value="boolean">Boolean</option>
                    </select>
                    <Button
                      size="sm"
                      variant="default"
                      className="h-7 px-2.5 text-[11px]"
                      onClick={() => {
                        const key = newInputKey.trim().replace(/\s+/g, "_");
                        if (!key) return;
                        onUpdateScene?.({
                          upsert_input: {
                            key,
                            label: newInputLabel.trim() || key,
                            kind: newInputKind,
                          },
                        });
                        setNewInputKey("");
                        setNewInputLabel("");
                      }}
                    >
                      Tambah
                    </Button>
                  </div>
                </div>
              </div>
            )}

            {activeSection === "script" && (
              <div className="space-y-3 text-xs">
                <div className="flex items-center justify-between">
                  <span className="text-[11px] font-medium text-zinc-200">Scene Script (Boa JS)</span>
                  <Button
                    size="sm"
                    variant="default"
                    className="h-6 px-2 text-[10px]"
                    onClick={() => onUpdateScene?.({ root_script: scriptDraft })}
                  >
                    Terapkan
                  </Button>
                </div>
                <textarea
                  rows={10}
                  value={scriptDraft}
                  onChange={(e) => setScriptDraft(e.target.value)}
                  placeholder={"// Script level scene (dievaluasi setiap frame)\n// Variabel tersedia: t, duration, fps, width, height"}
                  className="mono w-full resize-y rounded-md border border-zinc-800 bg-zinc-900 p-2 text-[11px] text-zinc-100 focus:border-indigo-500 focus:outline-none"
                />
                <div className="space-y-1">
                  <span className="text-[10px] text-zinc-400">Sisipkan Snippet Cepat</span>
                  <div className="grid grid-cols-2 gap-1">
                    {SCRIPT_SNIPPETS.map((sn) => (
                      <button
                        key={sn.label}
                        type="button"
                        onClick={() => setScriptDraft((prev) => (prev ? `${prev}\n${sn.code}` : sn.code))}
                        className="cursor-pointer rounded border border-zinc-800 bg-zinc-900 px-2 py-1 text-[10px] text-zinc-300 hover:border-indigo-500 hover:text-zinc-100"
                      >
                        + {sn.label}
                      </button>
                    ))}
                  </div>
                </div>
                <p className="text-[10px] leading-relaxed text-zinc-500">
                  Script per-node dapat diedit melalui panel kanan → tab <span className="text-zinc-300">Properti</span>.
                </p>
              </div>
            )}

            {activeSection === "projects" && (
              <div className="space-y-3 text-xs">
                {/* Quick File Actions */}
                <div className="grid grid-cols-3 gap-1">
                  <Button
                    size="sm"
                    variant="default"
                    className="h-7 px-1.5 text-[10.5px]"
                    onClick={() => onResetDemo?.()}
                  >
                    Baru
                  </Button>
                  <Button
                    size="sm"
                    variant="default"
                    className="h-7 px-1.5 text-[10.5px]"
                    onClick={() => onOpenProjectDialog?.()}
                  >
                    Buka
                  </Button>
                  <Button
                    size="sm"
                    variant="default"
                    className="h-7 px-1.5 text-[10.5px]"
                    onClick={() => onSaveProject?.()}
                  >
                    Simpan
                  </Button>
                </div>

                {/* Scene & Canvas Settings */}
                {state && (
                  <div className="space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/50 p-2.5">
                    <div className="text-[11px] font-medium text-zinc-200">Pengaturan Kanvas</div>
                    <input
                      type="text"
                      value={state.scene.name}
                      onChange={(e) => onUpdateScene?.({ name: e.target.value })}
                      className="h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-xs text-zinc-100"
                    />
                    <div className="grid grid-cols-2 gap-1">
                      {CANVAS_PRESETS.map((pr) => {
                        const active = state.scene.width === pr.w && state.scene.height === pr.h;
                        return (
                          <button
                            key={pr.label}
                            type="button"
                            onClick={() => onUpdateScene?.({ width: pr.w, height: pr.h })}
                            className={`cursor-pointer rounded border px-1.5 py-1 text-[10px] transition-colors ${
                              active
                                ? "border-indigo-500 bg-indigo-500/20 text-indigo-200"
                                : "border-zinc-800 bg-zinc-950 text-zinc-400 hover:text-zinc-200"
                            }`}
                          >
                            {pr.label}
                          </button>
                        );
                      })}
                    </div>
                    <div className="grid grid-cols-2 gap-1.5">
                      <label className="space-y-0.5">
                        <span className="text-[10px] text-zinc-400">FPS</span>
                        <input
                          type="number"
                          min={1}
                          max={120}
                          value={state.scene.fps}
                          onChange={(e) => onUpdateScene?.({ fps: Number(e.target.value) })}
                          className="mono h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-xs text-zinc-100"
                        />
                      </label>
                      {mode === "reel" && (
                        <label className="space-y-0.5">
                          <span className="text-[10px] text-zinc-400">Durasi (dtk)</span>
                          <input
                            type="number"
                            min={0.5}
                            step={0.5}
                            value={Number(state.scene.duration.toFixed(1))}
                            onChange={(e) => onUpdateScene?.({ duration: Number(e.target.value) })}
                            className="mono h-7 w-full rounded border border-zinc-800 bg-zinc-950 px-2 text-xs text-zinc-100"
                          />
                        </label>
                      )}
                    </div>
                    <label className="flex items-center justify-between pt-1">
                      <span className="text-[10px] text-zinc-400">Latar Kanvas</span>
                      <div className="flex items-center gap-1.5">
                        <span className="mono text-[10px] text-zinc-400">
                          {(state.scene.bg_hex ?? "#0E131F").toUpperCase()}
                        </span>
                        <input
                          type="color"
                          value={(state.scene.bg_hex ?? "#0E131F").slice(0, 7)}
                          onChange={(e) => onUpdateScene?.({ bg_hex: e.target.value })}
                          className="h-6 w-8 cursor-pointer rounded border border-zinc-700 bg-zinc-950"
                        />
                      </div>
                    </label>
                  </div>
                )}

                {/* Recent Projects */}
                <div className="space-y-1.5">
                  <div className="text-[11px] font-medium text-zinc-300">Proyek Terakhir</div>
                  {(state?.recent_projects ?? []).length === 0 ? (
                    <div className="rounded-md border border-dashed border-zinc-800 p-2 text-[10.5px] text-zinc-500">
                      Belum ada riwayat proyek tersimpan.
                    </div>
                  ) : (
                    (state?.recent_projects ?? []).map((rp) => (
                      <button
                        key={rp.path}
                        type="button"
                        onClick={() => onOpenRecentProject?.(rp.path)}
                        className="w-full cursor-pointer rounded-md border border-zinc-800 bg-zinc-900/60 p-2 text-left transition-colors hover:border-zinc-600 hover:bg-zinc-900"
                      >
                        <div className="truncate text-[11px] font-medium text-zinc-100">{rp.name}</div>
                        <div className="mono truncate text-[9.5px] text-zinc-500">
                          {rp.width}×{rp.height} · {rp.path}
                        </div>
                      </button>
                    ))
                  )}
                </div>
              </div>
            )}
          </div>
        </aside>
      )}
    </div>
  );
}
