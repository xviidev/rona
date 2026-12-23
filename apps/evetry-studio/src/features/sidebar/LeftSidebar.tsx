import type { ReelTrackRole } from "@/lib/reel-tracks";
import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  CodeIcon,
  Folder01Icon,
  Image01Icon,
  Layers01Icon,
  Settings01Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
  TextIcon,
  Video01Icon,
} from "@hugeicons/core-free-icons";
import { Panel } from "@/components/ui/panel";
import { RailButton, RailNav } from "@/components/ui/rail";
import type { AppSettings, BrandKit, MediaImportProgress, StudioState } from "@/lib/rona-types";
import { AssetsPanel } from "./AssetsPanel";
import { LayersPanel } from "./LayersPanel";
import { TextPanel } from "./TextPanel";
import {
  BrandKitPanel,
  DataInputsPanel,
  ProjectsPanel,
  ScriptPanel,
  TemplatesPanel,
} from "./SidebarSubPanels";

export type LeftRailSection =
  | "templates"
  | "layers"
  | "assets"
  | "text"
  | "brand"
  | "data"
  | "script"
  | "projects";

export interface LeftSidebarProps {
  mode: "forma" | "reel";
  state: StudioState | null;
  pendingImports?: MediaImportProgress[];
  onSelect: (ids: string[]) => void;
  onToggleVisible: (id: string, visible: boolean) => void;
  onToggleLock: (id: string, locked: boolean) => void;
  onMoveNode: (id: string, targetParentId: string | null, targetIndex: number | null, targetZ?: number, zUpdates?: Array<{ id: string; z: number }>, targetRole?: ReelTrackRole) => void;
  onChangeTrackRole?: (id: string, targetRole: ReelTrackRole) => void;
  onAddNode: (kind: string, name?: string | null) => void;
  onImportMedia?: (options?: { addToTimeline?: boolean; asOverlay?: boolean }) => void;
  onPasteMedia?: (options?: { asOverlay?: boolean }) => void;
  onAddMediaToTimeline?: (assetId: string, asOverlay: boolean) => void;
  onRemoveMediaAsset?: (assetId: string) => void;
  onApplyTemplate: (templateId: string) => void;
  onApplyBrandColor: (hex: string) => void;
  onSaveBrandKit: (kit: BrandKit) => void;
  onUpdateScene?: (patch: Record<string, unknown>) => void;
  onResetDemo?: () => void;
  onOpenProjectDialog?: () => void;
  onSaveProject?: () => void;
  onOpenRecentProject?: (path: string) => void;
  onSeek?: (time: number) => void;
  onDeleteNode?: (id: string) => void;
  settings?: AppSettings;
  onStateSync?: (next: StudioState, statusMessage?: string) => void;
  onOpenAiSettings?: () => void;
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

export function LeftSidebar({
  mode,
  state,
  pendingImports = [],
  onSelect,
  onToggleVisible,
  onToggleLock,
  onMoveNode,
  onChangeTrackRole,
  onAddNode,
  onImportMedia,
  onPasteMedia,
  onAddMediaToTimeline,
  onRemoveMediaAsset,
  onApplyTemplate,
  onApplyBrandColor,
  onUpdateScene,
  onResetDemo,
  onOpenProjectDialog,
  onSaveProject,
  onOpenRecentProject,
  onSeek,
  onDeleteNode,
  settings,
  onStateSync,
  onOpenAiSettings,
}: LeftSidebarProps) {
  const [activeSection, setActiveSection] = useState<LeftRailSection>(
    mode === "reel" ? "assets" : "layers"
  );
  const [drawerOpen, setDrawerOpen] = useState(true);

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

  return (
    <div className="flex h-full shrink-0 select-none bg-[#0e0e11]">
      {/* Vertical Icon Rail — monokrom minimalis */}
      <RailNav side="left" ariaLabel="Navigasi Alat Kiri">
        {railItems.map((item) => {
          const isActive = drawerOpen && activeSection === item.id;
          return (
            <RailButton
              key={item.id}
              side="left"
              icon={item.icon}
              label={item.label}
              title={`${item.label}${isActive ? " (klik untuk tutup)" : ""}`}
              active={isActive}
              onClick={() => toggleSection(item.id)}
            />
          );
        })}
      </RailNav>

      {/* Collapsible Left Panel */}
      {drawerOpen && (
        <Panel
          side="left"
          title={SECTION_TITLE[activeSection]}
          width={310}
          onClose={() => setDrawerOpen(false)}
          closeTitle="Tutup panel kiri"
        >
          {activeSection === "layers" && (
            <LayersPanel
              mode={mode}
              layers={state?.layers ?? []}
              selectedIds={state?.selected ?? []}
              onSelect={onSelect}
              onToggleVisible={onToggleVisible}
              onToggleLock={onToggleLock}
              onMoveNode={onMoveNode}
              onChangeTrackRole={onChangeTrackRole}
            />
          )}

          {activeSection === "assets" && (
            <AssetsPanel
              mode={mode}
              state={state}
              pendingImports={pendingImports}
              onAddNode={onAddNode}
              onImportMedia={onImportMedia}
              onPasteMedia={onPasteMedia}
              onAddMediaToTimeline={onAddMediaToTimeline}
              onRemoveMediaAsset={onRemoveMediaAsset}
            />
          )}

          {activeSection === "text" && (
            <TextPanel
              mode={mode}
              state={state}
              settings={settings}
              onAddNode={onAddNode}
              onSelect={onSelect}
              onSeek={onSeek}
              onDeleteNode={onDeleteNode}
              onStateSync={onStateSync}
              onOpenAiSettings={onOpenAiSettings}
            />
          )}

          {activeSection === "templates" && (
            <TemplatesPanel state={state} onApplyTemplate={onApplyTemplate} />
          )}

          {activeSection === "brand" && (
            <BrandKitPanel state={state} onApplyBrandColor={onApplyBrandColor} />
          )}

          {activeSection === "data" && (
            <DataInputsPanel state={state} onUpdateScene={onUpdateScene} />
          )}

          {activeSection === "script" && (
            <ScriptPanel state={state} onUpdateScene={onUpdateScene} />
          )}

          {activeSection === "projects" && (
            <ProjectsPanel
              mode={mode}
              state={state}
              onUpdateScene={onUpdateScene}
              onResetDemo={onResetDemo}
              onOpenProjectDialog={onOpenProjectDialog}
              onSaveProject={onSaveProject}
              onOpenRecentProject={onOpenRecentProject}
            />
          )}
        </Panel>
      )}
    </div>
  );
}
