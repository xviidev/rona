import { useMemo, useState, type ReactNode } from "react";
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
import type { MediaImportProgress, StudioState } from "@/lib/rona-types";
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
  { id: "shapes", label: "Bentuk" },
  { id: "effects", label: "Efek" },
] as const;

type AssetSubTab = (typeof ASSET_TABS)[number]["id"];

type ShapeCategory = "all" | "basic" | "polygon" | "symbol";

const SHAPE_FILTER_TABS: ReadonlyArray<{ id: ShapeCategory; label: string }> = [
  { id: "all", label: "Semua" },
  { id: "basic", label: "Dasar" },
  { id: "polygon", label: "Poligon" },
  { id: "symbol", label: "Simbol" },
];

interface ShapeItem {
  kind: string;
  label: string;
  defaultName: string;
  category: Exclude<ShapeCategory, "all">;
  meta: string;
  svg: ReactNode;
}

const SHAPE_ITEMS: ShapeItem[] = [
  {
    kind: "rect",
    label: "Persegi Panjang",
    defaultName: "Card",
    category: "basic",
    meta: "Dasar · 260×160",
    svg: <rect x="4" y="6" width="24" height="16" rx="3.5" fill="currentColor" />,
  },
  {
    kind: "square",
    label: "Kotak",
    defaultName: "Square",
    category: "basic",
    meta: "Dasar · 180×180",
    svg: <rect x="7" y="5" width="18" height="18" rx="2" fill="currentColor" />,
  },
  {
    kind: "rounded_rect",
    label: "Kapsul",
    defaultName: "Pill",
    category: "basic",
    meta: "Dasar · Pill",
    svg: <rect x="3" y="9" width="26" height="10" rx="5" fill="currentColor" />,
  },
  {
    kind: "ellipse",
    label: "Lingkaran",
    defaultName: "Circle",
    category: "basic",
    meta: "Dasar · 160×160",
    svg: <circle cx="16" cy="14" r="9" fill="currentColor" />,
  },
  {
    kind: "oval",
    label: "Oval",
    defaultName: "Oval",
    category: "basic",
    meta: "Dasar · 240×140",
    svg: <ellipse cx="16" cy="14" rx="12" ry="7.5" fill="currentColor" />,
  },
  {
    kind: "line",
    label: "Garis",
    defaultName: "Line",
    category: "basic",
    meta: "Dasar · Stroke 4px",
    svg: (
      <line
        x1="4"
        y1="14"
        x2="28"
        y2="14"
        stroke="currentColor"
        strokeWidth="2.8"
        strokeLinecap="round"
      />
    ),
  },
  {
    kind: "triangle",
    label: "Segitiga",
    defaultName: "Triangle",
    category: "polygon",
    meta: "Poligon · 3 sisi",
    svg: <polygon points="16,4 26,23 6,23" fill="currentColor" />,
  },
  {
    kind: "diamond",
    label: "Belah Ketupat",
    defaultName: "Diamond",
    category: "polygon",
    meta: "Poligon · 4 sisi",
    svg: <polygon points="16,4 26,14 16,24 6,14" fill="currentColor" />,
  },
  {
    kind: "pentagon",
    label: "Segilima",
    defaultName: "Pentagon",
    category: "polygon",
    meta: "Poligon · 5 sisi",
    svg: <polygon points="16,4 26,11.5 22,23.5 10,23.5 6,11.5" fill="currentColor" />,
  },
  {
    kind: "hexagon",
    label: "Segienam",
    defaultName: "Hexagon",
    category: "polygon",
    meta: "Poligon · 6 sisi",
    svg: <polygon points="16,4 25,9 25,19 16,24 7,19 7,9" fill="currentColor" />,
  },
  {
    kind: "octagon",
    label: "Segidelapan",
    defaultName: "Octagon",
    category: "polygon",
    meta: "Poligon · 8 sisi",
    svg: (
      <polygon
        points="11.5,4.5 20.5,4.5 25.5,9.5 25.5,18.5 20.5,23.5 11.5,23.5 6.5,18.5 6.5,9.5"
        fill="currentColor"
      />
    ),
  },
  {
    kind: "star",
    label: "Bintang 5",
    defaultName: "Star",
    category: "polygon",
    meta: "Poligon · Bintang",
    svg: (
      <polygon
        points="16,3.5 19.2,10.3 26.7,11.2 21.1,16.4 22.6,23.8 16,20.1 9.4,23.8 10.9,16.4 5.3,11.2 12.8,10.3"
        fill="currentColor"
      />
    ),
  },
  {
    kind: "star_4",
    label: "Sparkle 4",
    defaultName: "Sparkle",
    category: "polygon",
    meta: "Poligon · 4 sudut",
    svg: <polygon points="16,3.5 19.2,10.8 26.5,14 19.2,17.2 16,24.5 12.8,17.2 5.5,14 12.8,10.8" fill="currentColor" />,
  },
  {
    kind: "star_8",
    label: "Starburst",
    defaultName: "Burst",
    category: "polygon",
    meta: "Poligon · 8 sudut",
    svg: (
      <polygon
        points="16,3.5 18.8,6.9 23.4,6.2 23.1,10.7 26.5,14 23.1,17.3 23.4,21.8 18.8,21.1 16,24.5 13.2,21.1 8.6,21.8 8.9,17.3 5.5,14 8.9,10.7 8.6,6.2 13.2,6.9"
        fill="currentColor"
      />
    ),
  },
  {
    kind: "arrow",
    label: "Panah",
    defaultName: "Arrow",
    category: "symbol",
    meta: "Simbol · Vektor",
    svg: <path d="M4 11.5h12.5V7l11 7-11 7v-4.5H4z" fill="currentColor" />,
  },
  {
    kind: "heart",
    label: "Hati",
    defaultName: "Heart",
    category: "symbol",
    meta: "Simbol · Vektor",
    svg: (
      <path
        d="M16 23.5S6.5 17.6 6.5 11.2c0-3 2.3-5.2 5-5.2 1.7 0 3.2.9 4.5 2.4C17.3 6.9 18.8 6 20.5 6c2.7 0 5 2.2 5 5.2 0 6.4-9.5 12.3-9.5 12.3z"
        fill="currentColor"
      />
    ),
  },
  {
    kind: "bubble",
    label: "Balon Bicara",
    defaultName: "Callout",
    category: "symbol",
    meta: "Simbol · Callout",
    svg: (
      <path
        d="M7.5 5h17A2.5 2.5 0 0 1 27 7.5v9a2.5 2.5 0 0 1-2.5 2.5H13l-4.5 4.2.7-4.2H7.5A2.5 2.5 0 0 1 5 16.5v-9A2.5 2.5 0 0 1 7.5 5z"
        fill="currentColor"
      />
    ),
  },
  {
    kind: "shield",
    label: "Perisai",
    defaultName: "Shield",
    category: "symbol",
    meta: "Simbol · Badge",
    svg: (
      <path
        d="M16 4l8.5 3.3v6.2c0 5-3.6 8.3-8.5 10.5-4.9-2.2-8.5-5.5-8.5-10.5V7.3L16 4z"
        fill="currentColor"
      />
    ),
  },
  {
    kind: "plus",
    label: "Tanda Plus",
    defaultName: "Plus",
    category: "symbol",
    meta: "Simbol · Vektor",
    svg: <path d="M13.5 5h5v6.5H25v5h-6.5V23h-5v-6.5H7v-5h6.5z" fill="currentColor" />,
  },
  {
    kind: "bookmark",
    label: "Bookmark",
    defaultName: "Bookmark",
    category: "symbol",
    meta: "Simbol · Pita",
    svg: <path d="M9.5 4.5h13a1.5 1.5 0 0 1 1.5 1.5v17.5l-8-4.7-8 4.7V6a1.5 1.5 0 0 1 1.5-1.5z" fill="currentColor" />,
  },
];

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
  const [shapeCategory, setShapeCategory] = useState<ShapeCategory>("all");
  const [effectQuery, setEffectQuery] = useState("");
  const [effectCategory, setEffectCategory] = useState("all");
  const [hoveredEffectId, setHoveredEffectId] = useState<string | null>(null);

  const filteredShapes = useMemo(() => {
    const q = shapeQuery.trim().toLowerCase();
    return SHAPE_ITEMS.filter((item) => {
      if (shapeCategory !== "all" && item.category !== shapeCategory) return false;
      if (
        q &&
        !item.label.toLowerCase().includes(q) &&
        !item.meta.toLowerCase().includes(q) &&
        !item.kind.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [shapeQuery, shapeCategory]);

  const catalog = state?.catalog ?? [];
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
                placeholder="Cari bentuk..."
              />
            }
            tabs={
              <PanelTabs>
                {SHAPE_FILTER_TABS.map((tab) => (
                  <PanelTab
                    key={tab.id}
                    label={tab.label}
                    active={shapeCategory === tab.id}
                    onClick={() => setShapeCategory(tab.id)}
                  />
                ))}
              </PanelTabs>
            }
          />

          <PanelContent innerClassName="space-y-1.5">
            {filteredShapes.length === 0 ? (
              <PanelEmptyState>Tidak ada bentuk yang cocok dengan filter.</PanelEmptyState>
            ) : (
              filteredShapes.map((shape) => (
                <div
                  key={shape.kind}
                  onClick={() => onAddNode(shape.kind, shape.defaultName)}
                  className="group flex cursor-pointer items-center gap-2.5 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-1.5 text-xs transition-colors hover:border-[#2e2e36] hover:bg-[#19191f]"
                >
                  <div className="flex h-10 w-14 shrink-0 items-center justify-center rounded-[4px] border border-[#23232a] bg-[#0e0e11] text-[#d4d4d8] transition-colors group-hover:border-[#32323b] group-hover:text-white">
                    <svg viewBox="0 0 32 28" aria-hidden="true" className="h-6 w-7">
                      {shape.svg}
                    </svg>
                  </div>

                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[11.5px] font-medium text-[#e4e4e7]">
                      {shape.label}
                    </div>
                    <div className="mono mt-0.5 truncate text-[9.5px] text-[#7e7e88]">
                      {shape.meta}
                    </div>
                  </div>

                  <button
                    type="button"
                    onClick={(ev) => {
                      ev.stopPropagation();
                      onAddNode(shape.kind, shape.defaultName);
                    }}
                    title={`Tambahkan ${shape.label}`}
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
              ))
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
                placeholder="Cari efek..."
              />
            }
            tabs={
              <PanelTabs>
                {effectCategories.map((cat) => (
                  <PanelTab
                    key={cat}
                    label={cat === "all" ? "Semua" : cat}
                    active={effectCategory === cat}
                    onClick={() => setEffectCategory(cat)}
                  />
                ))}
              </PanelTabs>
            }
          />

          <PanelContent innerClassName="p-3">
            {filteredEffects.length === 0 ? (
              <PanelEmptyState>Tidak ada efek yang cocok dengan filter.</PanelEmptyState>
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
