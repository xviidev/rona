import {
  AlignSelectionIcon,
  EaseInOutIcon,
  KeyframeAddIcon,
  LayerMask01Icon,
  Settings01Icon,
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
  effects: SparklesIcon,
  audio: VolumeHighIcon,
  animation: KeyframeAddIcon,
  curve: EaseInOutIcon,
  properties: Settings01Icon,
};

export interface InspectorRailProps {
  activePanel: InspectorRailPanelId | null;
  layer: LayerSummary | undefined;
  context: InspectorContext;
  onSelectPanel: (panelId: InspectorRailPanelId) => void;
}

/**
 * Right Rail vertically aligned with Left Rail (uses shared RailNav & RailButton).
 * Only displays domain panels relevant to the active selection.
 */
export function InspectorRail({
  activePanel,
  layer,
  context,
  onSelectPanel,
}: InspectorRailProps) {
  const visiblePanels = INSPECTOR_PANELS.filter(
    (panel) => getPanelAvailability(panel.id, layer, context).enabled
  );

  return (
    <RailNav side="right" ariaLabel="Inspector Rail">
      {visiblePanels.map((panel) => {
        const isActive = activePanel === panel.id;
        return (
          <RailButton
            key={panel.id}
            side="right"
            icon={PANEL_ICON[panel.id]}
            label={panel.shortLabel}
            title={`${panel.label}${isActive ? " (click to close)" : ""}`}
            active={isActive}
            onClick={() => onSelectPanel(panel.id)}
          />
        );
      })}
    </RailNav>
  );
}
