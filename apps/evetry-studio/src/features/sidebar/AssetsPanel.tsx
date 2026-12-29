import { useMemo, useState } from "react";
import { GpuPackagePreview } from "@/components/ui/gpu-package-preview";
import {
  PanelContent,
  PanelEmptyState,
  PanelHeaderTabs,
  PanelSearchInput,
  PanelTab,
  PanelTabs,
} from "@/components/ui/panel";
import { PreviewGridCard } from "@/components/ui/preview-card";
import { packageSupportsMode, type MediaImportProgress, type StudioState } from "@/lib/rona-types";
import { MediaPanel } from "./MediaPanel";

export interface AssetsPanelProps {
  mode: "forma" | "reel";
  state: StudioState | null;
  pendingImports?: MediaImportProgress[];
  onAddNode: (kind: string, name?: string | null) => void;
  onImportMedia?: (options?: { addToTimeline?: boolean; asOverlay?: boolean }) => void;
  onPasteMedia?: (options?: { asOverlay?: boolean }) => void;
  onAddMediaToTimeline?: (assetId: string, asOverlay: boolean) => void;
  onRemoveMediaAsset?: (assetId: string) => void;
}

const ASSET_TABS = [
  { id: "media", label: "Media" },
  { id: "shapes", label: "Shapes" },
  { id: "elements", label: "Elements" },
  { id: "effects", label: "Effects" },
] as const;

type AssetSubTab = (typeof ASSET_TABS)[number]["id"];

export function AssetsPanel({
  mode,
  state,
  pendingImports = [],
  onAddNode,
  onImportMedia,
  onPasteMedia,
  onAddMediaToTimeline,
  onRemoveMediaAsset,
}: AssetsPanelProps) {
  const [subTab, setSubTab] = useState<AssetSubTab>("media");
  const [shapeQuery, setShapeQuery] = useState("");
  const [shapeCategory, setShapeCategory] = useState("all");
  const [elementQuery, setElementQuery] = useState("");
  const [elementCategory, setElementCategory] = useState("all");
  const [hoveredElementId, setHoveredElementId] = useState<string | null>(null);
  const [effectQuery, setEffectQuery] = useState("");
  const [effectCategory, setEffectCategory] = useState("all");
  const [hoveredEffectId, setHoveredEffectId] = useState<string | null>(null);

  const shapes = useMemo(() => (state?.shapes ?? []).filter((s) => packageSupportsMode(s.mode, mode)), [state?.shapes, mode]);
  const shapeCategories = useMemo(() => {
    const cats = new Set<string>();
    for (const s of shapes) {
      if (s.category) cats.add(s.category);
    }
    return ["all", ...Array.from(cats)];
  }, [shapes]);

  const filteredShapes = useMemo(() => {
    const q = shapeQuery.trim().toLowerCase();
    return shapes.filter((item) => {
      if (shapeCategory !== "all" && item.category !== shapeCategory) return false;
      if (
        q &&
        !item.label.toLowerCase().includes(q) &&
        !(item.meta ?? "").toLowerCase().includes(q) &&
        !item.id.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [shapes, shapeQuery, shapeCategory]);

  const elements = useMemo(() => {
    const all = (state?.elements ?? []).filter((el) => packageSupportsMode(el.mode, mode));
    if (mode === "forma") {
      return all.filter((el) => el.duration == null || el.duration <= 0);
    }
    return all;
  }, [state?.elements, mode]);
  const elementCategories = useMemo(() => {
    const cats = new Set<string>();
    for (const el of elements) {
      if (el.category) cats.add(el.category);
    }
    return ["all", ...Array.from(cats)];
  }, [elements]);

  const filteredElements = useMemo(() => {
    const q = elementQuery.trim().toLowerCase();
    return elements.filter((el) => {
      if (elementCategory !== "all" && el.category !== elementCategory) return false;
      if (
        q &&
        !el.label.toLowerCase().includes(q) &&
        !(el.category ?? "").toLowerCase().includes(q) &&
        !(el.description ?? "").toLowerCase().includes(q) &&
        !el.id.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [elements, elementQuery, elementCategory]);

  const catalog = useMemo(() => (state?.catalog ?? []).filter((fx) => packageSupportsMode(fx.mode, mode)), [state?.catalog, mode]);
  const effectCategories = useMemo(() => {
    const cats = new Set<string>();
    for (const fx of catalog) {
      if (fx.category) cats.add(fx.category);
    }
    return ["all", ...Array.from(cats)];
  }, [catalog]);

  const filteredEffects = useMemo(() => {
    const q = effectQuery.trim().toLowerCase();
    return catalog.filter((fx) => {
      if (effectCategory !== "all" && fx.category !== effectCategory) return false;
      if (
        q &&
        !fx.label.toLowerCase().includes(q) &&
        !fx.category.toLowerCase().includes(q) &&
        !fx.id.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [catalog, effectQuery, effectCategory]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* Tab atas menyatu dengan garis pemisah Panel */}
      <PanelTabs>
        {ASSET_TABS.map((t) => (
          <PanelTab
            key={t.id}
            label={t.label}
            active={subTab === t.id}
            onClick={() => setSubTab(t.id)}
          />
        ))}
      </PanelTabs>

      {subTab === "media" && (
        <MediaPanel
          mode={mode}
          media={state?.media ?? []}
          pendingImports={pendingImports}
          onImportMedia={onImportMedia}
          onPasteMedia={onPasteMedia}
          onAddMediaToTimeline={onAddMediaToTimeline}
          onRemoveMediaAsset={onRemoveMediaAsset}
        />
      )}

      {subTab === "shapes" && (
        <div className="flex min-h-0 flex-1 flex-col">
          <PanelHeaderTabs
            header={
              <PanelSearchInput
                value={shapeQuery}
                onChange={setShapeQuery}
                placeholder="Search shapes..."
              />
            }
            tabs={
              <PanelTabs>
                {shapeCategories.map((cat) => (
                  <PanelTab
                    key={cat}
                    label={cat === "all" ? "All" : cat}
                    active={shapeCategory === cat}
                    onClick={() => setShapeCategory(cat)}
                  />
                ))}
              </PanelTabs>
            }
          />

          <PanelContent innerClassName="space-y-1.5">
            {filteredShapes.length === 0 ? (
              <PanelEmptyState>
                {shapes.length === 0
                  ? "No shape packages loaded."
                  : "No shapes match the current filter."}
              </PanelEmptyState>
            ) : (
              filteredShapes.map((shape) => {
                const metaLabel =
                  shape.meta ||
                  [
                    shape.category,
                    shape.width && shape.height
                      ? `${Math.round(shape.width)}×${Math.round(shape.height)}`
                      : "",
                  ]
                    .filter(Boolean)
                    .join(" · ");
                return (
                  <div
                    key={shape.id}
                    onClick={() => onAddNode(shape.id, shape.label)}
                    className="group flex cursor-pointer items-center gap-2.5 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-1.5 text-xs transition-colors hover:border-[#2e2e36] hover:bg-[#19191f]"
                  >
                    <div className="relative h-10 w-14 shrink-0 overflow-hidden rounded-[4px] border border-[#23232a] bg-[#0e0e11] transition-colors group-hover:border-[#32323b]">
                      <GpuPackagePreview
                        kind="shape"
                        id={shape.id}
                        hovered={false}
                        width={112}
                        height={80}
                      />
                    </div>

                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[11.5px] font-medium text-[#e4e4e7]">
                        {shape.label}
                      </div>
                      {metaLabel && (
                        <div className="mono mt-0.5 truncate text-[9.5px] text-[#7e7e88]">
                          {metaLabel}
                        </div>
                      )}
                    </div>

                    <button
                      type="button"
                      onClick={(ev) => {
                        ev.stopPropagation();
                        onAddNode(shape.id, shape.label);
                      }}
                      title={`Add ${shape.label}`}
                      className="inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[4px] border border-[#26262e] bg-[#1a1a20] text-[#d4d4d8] transition-colors hover:border-white/25 hover:bg-[#f4f4f5] hover:text-[#09090b]"
                    >
                      <svg
                        viewBox="0 0 12 12"
                        aria-hidden="true"
                        className="h-3 w-3"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.7"
                        strokeLinecap="round"
                      >
                        <path d="M6 2.25V9.75M2.25 6H9.75" />
                      </svg>
                    </button>
                  </div>
                );
              })
            )}
          </PanelContent>
        </div>
      )}

      {subTab === "elements" && (
        <div className="flex min-h-0 flex-1 flex-col">
          <PanelHeaderTabs
            header={
              <PanelSearchInput
                value={elementQuery}
                onChange={setElementQuery}
                placeholder="Search elements..."
              />
            }
            tabs={
              <PanelTabs>
                {elementCategories.map((cat) => (
                  <PanelTab
                    key={cat}
                    label={cat === "all" ? "All" : cat}
                    active={elementCategory === cat}
                    onClick={() => setElementCategory(cat)}
                  />
                ))}
              </PanelTabs>
            }
          />

          <PanelContent innerClassName="p-3">
            {filteredElements.length === 0 ? (
              <PanelEmptyState>
                {elements.length === 0
                  ? "No element packages loaded."
                  : "No elements match the current filter."}
              </PanelEmptyState>
            ) : (
              <div className="grid grid-cols-2 gap-2">
                {filteredElements.map((el) => (
                  <PreviewGridCard
                    key={el.id}
                    label={el.label}
                    badge={el.duration != null && el.duration > 0 ? "Anim" : undefined}
                    onHoverChange={(h) => setHoveredElementId(h ? el.id : null)}
                    onPress={() => onAddNode(el.id, el.label)}
                    preview={
                      <GpuPackagePreview
                        kind="element"
                        id={el.id}
                        hovered={hoveredElementId === el.id}
                        width={120}
                        height={76}
                      />
                    }
                  />
                ))}
              </div>
            )}
          </PanelContent>
        </div>
      )}

      {subTab === "effects" && (
        <div className="flex min-h-0 flex-1 flex-col">
          <PanelHeaderTabs
            header={
              <PanelSearchInput
                value={effectQuery}
                onChange={setEffectQuery}
                placeholder="Search effects..."
              />
            }
            tabs={
              <PanelTabs>
                {effectCategories.map((cat) => (
                  <PanelTab
                    key={cat}
                    label={cat === "all" ? "All" : cat}
                    active={effectCategory === cat}
                    onClick={() => setEffectCategory(cat)}
                  />
                ))}
              </PanelTabs>
            }
          />

          <PanelContent innerClassName="p-3">
            {filteredEffects.length === 0 ? (
              <PanelEmptyState>No effects match the current filter.</PanelEmptyState>
            ) : (
              <div className="grid grid-cols-2 gap-2">
                {filteredEffects.map((fx) => (
                  <PreviewGridCard
                    key={fx.id}
                    label={fx.label}
                    onHoverChange={(h) => setHoveredEffectId(h ? fx.id : null)}
                    onPress={() => onAddNode(`effect:${fx.id}`)}
                    preview={
                      <GpuPackagePreview
                        kind="effect"
                        id={fx.id}
                        hovered={hoveredEffectId === fx.id}
                      />
                    }
                  />
                ))}
              </div>
            )}
          </PanelContent>
        </div>
      )}
    </div>
  );
}
