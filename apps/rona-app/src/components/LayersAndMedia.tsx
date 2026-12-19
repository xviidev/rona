import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  ArrowUp01Icon,
  CircleIcon,
  Folder01Icon,
  Image01Icon,
  Layers01Icon,
  LockIcon,
  MusicNote01Icon,
  SparklesIcon,
  SquareIcon,
  SquareUnlock01Icon,
  TextIcon,
  Video01Icon,
  ViewIcon,
  ViewOffIcon,
} from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import type { BrandKit, LayerSummary, StudioState } from "@/lib/rona-types";

interface LayersAndMediaProps {
  state: StudioState | null;
  onSelect: (ids: string[]) => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLock: (id: string, locked: boolean) => void;
  onReorder: (id: string, targetIndex: number) => void;
  onAddNode: (kind: string, name?: string | null) => void;
  onApplyTemplate: (templateId: string) => void;
  onApplyBrandColor: (hex: string) => void;
  onSaveBrandKit: (kit: BrandKit) => void;
}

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
  state,
  onSelect,
  onToggleVisible,
  onToggleLock,
  onReorder,
  onAddNode,
  onApplyTemplate,
  onApplyBrandColor,
}: LayersAndMediaProps) {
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
    <aside className="flex h-full w-68 shrink-0 flex-col border-r border-zinc-800 bg-zinc-950/95">
      <Tabs defaultValue="layers" className="flex h-full flex-col">
        <TabsList className="grid grid-cols-5">
          <TabsTrigger value="layers" className="px-1 text-[10px]">Layers</TabsTrigger>
          <TabsTrigger value="media" className="px-1 text-[10px]">Media</TabsTrigger>
          <TabsTrigger value="shapes" className="px-1 text-[10px]">Assets</TabsTrigger>
          <TabsTrigger value="templates" className="px-1 text-[10px]">Tpl</TabsTrigger>
          <TabsTrigger value="brand" className="px-1 text-[10px]">Brand</TabsTrigger>
        </TabsList>

        <TabsContent value="layers" className="space-y-1">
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
                        ? "border-blue-500/80 bg-blue-600/20 text-zinc-100"
                        : "border-transparent text-zinc-300 hover:bg-zinc-900"
                    }`}
                  >
                    <HugeiconsIcon
                      icon={kindIcon}
                      size={13}
                      strokeWidth={1.7}
                      className={`shrink-0 ${layer.kind === "group" ? "text-teal-400" : "text-zinc-400"}`}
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

                  {/* Tampilkan child layer di dalam grup dengan indentasi halus */}
                  {layer.children && layer.children.length > 0 && (
                    <div className="ml-4 space-y-0.5 border-l border-teal-500/30 pl-2">
                      {layer.children.map((ch) => {
                        const chActive = selectedSet.has(ch.id);
                        return (
                          <div
                            key={ch.id}
                            onClick={(ev) => handleRowSelect(ev, ch)}
                            className={`flex cursor-pointer items-center gap-1.5 rounded px-2 py-1 text-[11px] transition-colors ${
                              chActive
                                ? "bg-teal-600/25 text-teal-100 ring-1 ring-teal-400/60"
                                : "text-zinc-400 hover:bg-zinc-900 hover:text-zinc-200"
                            }`}
                          >
                            <HugeiconsIcon icon={layerKindIcon(ch.kind)} size={11} strokeWidth={1.7} className="shrink-0 opacity-75" />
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
        </TabsContent>

        <TabsContent value="media" className="space-y-1.5">
          {media.length === 0 ? (
            <p className="rounded-lg border border-dashed border-zinc-800 p-3 text-xs leading-relaxed text-zinc-500">
              Drag &amp; drop gambar/video/audio ke kanvas atau tekan <b>Ctrl+V</b> untuk paste gambar dari clipboard.
            </p>
          ) : (
            media.map((m) => (
              <div key={m.id} className="flex items-center gap-2 rounded-md border border-zinc-800 bg-zinc-900/70 p-2 text-xs">
                <HugeiconsIcon
                  icon={
                    m.kind.toLowerCase().includes("video")
                      ? Video01Icon
                      : m.kind.toLowerCase().includes("audio")
                        ? MusicNote01Icon
                        : Image01Icon
                  }
                  size={15}
                  strokeWidth={1.7}
                  className="shrink-0 text-zinc-400"
                />
                <div className="min-w-0 flex-1">
                  <div className="truncate font-medium text-zinc-200">{m.name}</div>
                  <div className="mono mt-0.5 text-[10px] text-zinc-400">
                    {m.duration_secs != null
                      ? `${m.kind} · ${m.duration_secs.toFixed(1)}s`
                      : `${m.kind}${m.width ? ` · ${m.width}×${m.height}` : ""}`}
                  </div>
                </div>
              </div>
            ))
          )}
        </TabsContent>

        <TabsContent value="shapes" className="space-y-3">
          <div className="space-y-1.5">
            <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-400">Shapes &amp; Text</div>
            <div className="grid grid-cols-2 gap-1.5">
              <Button onClick={() => onAddNode("rect", "Card")}>
                <HugeiconsIcon icon={SquareIcon} size={13} strokeWidth={1.8} /> Card
              </Button>
              <Button onClick={() => onAddNode("ellipse", "Circle")}>
                <HugeiconsIcon icon={CircleIcon} size={13} strokeWidth={1.8} /> Circle
              </Button>
              <Button className="col-span-2" onClick={() => onAddNode("text", "Headline")}>
                <HugeiconsIcon icon={TextIcon} size={13} strokeWidth={1.8} /> Headline Text
              </Button>
            </div>
          </div>
          <div className="space-y-1.5">
            <div className="text-[10px] font-semibold uppercase tracking-wider text-zinc-400">Visual Effects (base:*)</div>
            <div className="space-y-1">
              {(state?.catalog ?? []).map((fx) => (
                <button
                  key={fx.id}
                  onClick={() => onAddNode(`effect:${fx.id}`)}
                  className="flex w-full cursor-pointer items-center justify-between rounded border border-zinc-800 bg-zinc-900/60 px-2 py-1.5 text-left text-[11px] text-zinc-200 transition-colors hover:border-blue-500 hover:bg-zinc-900"
                >
                  <span className="flex items-center gap-1.5">
                    <HugeiconsIcon icon={SparklesIcon} size={12} strokeWidth={1.7} className="text-amber-400" />
                    {fx.label}
                  </span>
                  <span className="text-[9px] text-zinc-500">{fx.category}</span>
                </button>
              ))}
            </div>
          </div>
        </TabsContent>

        <TabsContent value="templates" className="space-y-1.5">
          {templates.map((tpl) => (
            <button
              key={tpl.id}
              onClick={() => onApplyTemplate(tpl.id)}
              className="w-full cursor-pointer rounded-md border border-zinc-800 bg-zinc-900/60 p-2.5 text-left transition-colors hover:border-blue-500 hover:bg-zinc-900"
            >
              <div className="text-xs font-semibold text-zinc-100">{tpl.name}</div>
              <div className="mono mt-0.5 text-[10px] text-zinc-400">
                {tpl.category} · {tpl.width}×{tpl.height} · {tpl.duration}s
              </div>
            </button>
          ))}
        </TabsContent>

        <TabsContent value="brand" className="space-y-3">
          <div className="text-xs font-semibold text-zinc-200">{brand?.brand_name ?? "Rona Brand"}</div>
          <div className="grid grid-cols-3 gap-2">
            {(brand?.colors ?? []).map((hex) => (
              <button
                key={hex}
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
        </TabsContent>
      </Tabs>
    </aside>
  );
}
