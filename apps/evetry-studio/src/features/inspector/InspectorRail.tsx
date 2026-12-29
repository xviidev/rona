import { HugeiconsIcon } from "@hugeicons/react";
import {
  AlignSelectionIcon,
  ArrowLeft01Icon,
  BlurIcon,
  EaseInOutIcon,
  InfoIcon,
  KeyframeAddIcon,
  LayerMask01Icon,
  MagnetIcon,
  Shapes01Icon,
  SparklesIcon,
  SwatchBookIcon,
  TextIcon,
  VolumeHighIcon,
} from "@hugeicons/core-free-icons";
import { RailButton, RailNav } from "@/components/ui/rail";
import type { LayerSummary } from "@/lib/rona-types";
import {
  INSPECTOR_PANELS,
  getPanelAvailability,
  type InspectorContext,
  type InspectorRailPanelId,
} from "./inspector-schema";

const PANEL_ICON: Record<InspectorRailPanelId, typeof AlignSelectionIcon> = {
  transform: AlignSelectionIcon,
  text: TextIcon,
  shape: Shapes01Icon,
  color: SwatchBookIcon,
  mask_warp: LayerMask01Icon,
  effects: BlurIcon,
  audio: VolumeHighIcon,
  animation: KeyframeAddIcon,
  curve: EaseInOutIcon,
  track: MagnetIcon,
  properties: InfoIcon,
};

export interface InspectorRailProps {
  activePanel: InspectorRailPanelId | null;
  layer: LayerSummary | undefined;
  context: InspectorContext;
  onSelectPanel: (panelId: InspectorRailPanelId) => void;
  aiOpen?: boolean;
  onToggleAi?: () => void;
  orientation?: "vertical" | "horizontal";
  onBackToLeftDock?: () => void;
}

/**
 * Right Rail vertically aligned with Left Rail on desktop, and rendered as a
 * contextual horizontal bottom dock on mobile (with sticky Back/Deselect button).
 * Only displays domain panels relevant to the active selection.
 */
export function InspectorRail({
  activePanel,
  layer,
  context,
  onSelectPanel,
  aiOpen = false,
  onToggleAi,
  orientation = "vertical",
  onBackToLeftDock,
}: InspectorRailProps) {
  const visiblePanels = INSPECTOR_PANELS.filter(
    (panel) => getPanelAvailability(panel.id, layer, context).enabled
  );
  const isHorizontal = orientation === "horizontal";

  return (
    <RailNav side="right" orientation={orientation} ariaLabel="Inspector Rail">
      {isHorizontal && onBackToLeftDock && (
        <div className="sticky left-0 z-10 -ml-2 flex shrink-0 items-center bg-[#101013] pl-2 pr-1.5 shadow-[8px_0_12px_-6px_rgba(0,0,0,0.75)]">
          <button
            type="button"
            onClick={onBackToLeftDock}
            title="Back to main dock (deselect)"
            aria-label="Back to main dock"
            className="flex h-[44px] w-[42px] shrink-0 cursor-pointer flex-col items-center justify-center gap-0.5 rounded-[7px] bg-[#1a1a21] text-[#fafafa] transition-colors hover:bg-[#25252e]"
          >
            <HugeiconsIcon icon={ArrowLeft01Icon} size={16} strokeWidth={2} />
            <span className="text-[9px] leading-none font-medium text-[#b4b4bd]">Back</span>
          </button>
          <div className="ml-1.5 h-6 w-px bg-[#23232a]" />
        </div>
      )}
      {visiblePanels.map((panel) => {
        const isActive = activePanel === panel.id;
        return (
          <RailButton
            key={panel.id}
            side="right"
            orientation={orientation}
            icon={PANEL_ICON[panel.id]}
            label={panel.shortLabel}
            title={`${panel.label}${isActive ? " (click to close)" : ""}`}
            active={isActive}
            onClick={() => onSelectPanel(panel.id)}
          />
        );
      })}
      {onToggleAi && (
        <div
          className={
            isHorizontal
              ? "ml-auto flex shrink-0 items-center pl-1"
              : "mt-auto flex flex-col items-center pt-2"
          }
        >
          <div
            className={
              isHorizontal ? "mr-1.5 h-6 w-px bg-[#23232a]" : "mb-1.5 h-px w-6 bg-[#23232a]"
            }
          />
          <RailButton
            side="right"
            orientation={orientation}
            icon={SparklesIcon}
            label="AI"
            title="AI Copilot (Ctrl+J)"
            active={aiOpen}
            onClick={onToggleAi}
          />
        </div>
      )}
    </RailNav>
  );
}
