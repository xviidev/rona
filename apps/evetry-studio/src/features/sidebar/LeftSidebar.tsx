import type { ReelTrackRole } from "@/lib/reel-tracks";
import { useEffect, useState } from "react";
import {
  CodeIcon,
  Folder01Icon,
  Image01Icon,
  Layers01Icon,
  Settings01Icon,
  SlidersHorizontalIcon,
  AiCollageTemplateIcon,
  SwatchBookIcon,
  TextIcon,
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
  onMoveNode: (
    id: string,
    targetParentId: string | null,
    targetIndex: number | null,
    targetZ?: number,
    zUpdates?: Array<{ id: string; z: number }>,
    targetRole?: ReelTrackRole
  ) => void;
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
  onRenameNode?: (id: string, name: string) => void;
  onDeleteNode?: (id: string) => void;
  settings?: AppSettings;
  onStateSync?: (next: StudioState, statusMessage?: string) => void;
  onOpenAiSettings?: () => void;
  settingsOpen?: boolean;
  onToggleSettings?: () => void;
  isMobile?: boolean;
  hideMobileRail?: boolean;
}

interface RailItem {
  id: LeftRailSection;
  label: string;
  icon: typeof Layers01Icon;
}

/**
 * Unified left rail shared identically across Forma and Reel modes
 * (consistent order, icons, and concise English labels).
 */
const LEFT_RAIL: RailItem[] = [
  { id: "templates", label: "Templates", icon: AiCollageTemplateIcon },
  { id: "layers", label: "Layers", icon: Layers01Icon },
  { id: "assets", label: "Assets", icon: Image01Icon },
  { id: "text", label: "Text", icon: TextIcon },
  { id: "brand", label: "Brand", icon: SwatchBookIcon },
  { id: "data", label: "Data", icon: SlidersHorizontalIcon },
  { id: "script", label: "Script", icon: CodeIcon },
  { id: "projects", label: "Project", icon: Folder01Icon },
];

const SECTION_TITLE: Record<LeftRailSection, string> = {
  templates: "Templates",
  layers: "Layers",
  assets: "Assets",
  text: "Text",
  brand: "Brand Kit",
  data: "Variables",
  script: "Script",
  projects: "Project",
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
  onSaveBrandKit,
  onUpdateScene,
  onResetDemo,
  onOpenProjectDialog,
  onSaveProject,
  onOpenRecentProject,
  onSeek,
  onRenameNode,
  onDeleteNode,
  settings,
  onStateSync,
  onOpenAiSettings,
  settingsOpen = false,
  onToggleSettings,
  isMobile = false,
  hideMobileRail = false,
}: LeftSidebarProps) {
  const [activeSection, setActiveSection] = useState<LeftRailSection>(
    mode === "reel" ? "assets" : "layers"
  );
  const [drawerOpen, setDrawerOpen] = useState(!isMobile);

  useEffect(() => {
    setActiveSection(mode === "reel" ? "assets" : "layers");
    setDrawerOpen(!isMobile);
  }, [mode, isMobile]);

  useEffect(() => {
    if (isMobile && hideMobileRail) {
      setDrawerOpen(false);
    }
  }, [isMobile, hideMobileRail]);

  const toggleSection = (id: LeftRailSection) => {
    if (drawerOpen && activeSection === id) {
      setDrawerOpen(false);
    } else {
      setActiveSection(id);
      setDrawerOpen(true);
    }
  };

  const mobileDetent: "half" | "full" =
    activeSection === "layers" || activeSection === "text" || activeSection === "brand"
      ? "half"
      : "full";

  const showPanel = drawerOpen && !(isMobile && hideMobileRail);

  const railNode = !(isMobile && hideMobileRail) ? (
    <RailNav
      side="left"
      orientation={isMobile ? "horizontal" : "vertical"}
      ariaLabel="Left Tool Navigation"
    >
      {LEFT_RAIL.map((item) => {
        const isActive = showPanel && activeSection === item.id;
        return (
          <RailButton
            key={item.id}
            side="left"
            orientation={isMobile ? "horizontal" : "vertical"}
            icon={item.icon}
            label={item.label}
            title={`${item.label}${isActive ? " (click to collapse)" : ""}`}
            active={isActive}
            onClick={() => toggleSection(item.id)}
          />
        );
      })}
      {onToggleSettings && (
        <div
          className={
            isMobile
              ? "ml-auto flex shrink-0 items-center pl-1"
              : "mt-auto flex flex-col items-center pt-2"
          }
        >
          <div
            className={isMobile ? "mr-1.5 h-6 w-px bg-[#23232a]" : "mb-1.5 h-px w-6 bg-[#23232a]"}
          />
          <RailButton
            side="left"
            orientation={isMobile ? "horizontal" : "vertical"}
            icon={Settings01Icon}
            label="Settings"
            title="Settings & Shortcuts"
            active={settingsOpen}
            onClick={onToggleSettings}
          />
        </div>
      )}
    </RailNav>
  ) : null;

  return (
    <div
      className={
        isMobile
          ? "w-full shrink-0 select-none bg-[#0e0e11]"
          : "flex h-full shrink-0 select-none bg-[#0e0e11]"
      }
    >
      {railNode}

      {showPanel && (
        <Panel
          side="left"
          presentation={isMobile ? "sheet" : "side"}
          defaultDetent={mobileDetent}
          title={SECTION_TITLE[activeSection]}
          width={310}
          onClose={() => setDrawerOpen(false)}
          closeTitle="Close left panel"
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
              onRenameNode={onRenameNode}
              onDeleteNode={onDeleteNode}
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
            <TemplatesPanel mode={mode} state={state} onApplyTemplate={onApplyTemplate} />
          )}

          {activeSection === "brand" && (
            <BrandKitPanel
              state={state}
              onApplyBrandColor={onApplyBrandColor}
              onSaveBrandKit={onSaveBrandKit}
            />
          )}

          {activeSection === "data" && (
            <DataInputsPanel state={state} onUpdateScene={onUpdateScene} />
          )}

          {activeSection === "script" && (
            <ScriptPanel mode={mode} state={state} onUpdateScene={onUpdateScene} onStateSync={onStateSync} />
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
