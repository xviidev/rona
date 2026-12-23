import { HugeiconsIcon } from "@hugeicons/react";
import {
  CircleIcon,
  CodeIcon,
  EaseInOutIcon,
  KeyframeAddIcon,
  Scissor01Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
  SquareIcon,
  TextIcon,
  VolumeHighIcon,
} from "@hugeicons/core-free-icons";
import type { LayerSummary } from "@/lib/rona-types";
import { cn } from "@/lib/utils";
import {
  INSPECTOR_PANELS,
  getPanelAvailability,
  type InspectorContext,
  type InspectorRailPanelId,
} from "./inspector-schema";

const PANEL_ICON: Record<InspectorRailPanelId, typeof SlidersHorizontalIcon> = {
  transform: SlidersHorizontalIcon,
  text: TextIcon,
  shape: SquareIcon,
  color: CircleIcon,
  mask_warp: Scissor01Icon,
  effects: SparklesIcon,
  audio: VolumeHighIcon,
  animation: KeyframeAddIcon,
  curve: EaseInOutIcon,
  properties: CodeIcon,
};

export interface InspectorRailProps {
  activePanel: InspectorRailPanelId | null;
  layer: LayerSummary | undefined;
  context: InspectorContext;
  onSelectPanel: (panelId: InspectorRailPanelId) => void;
}

/**
 * Right Rail vertikal yang menempel di tepi kanan kanvas (simetris dengan Left Rail).
 * Menampilkan 10 tombol domain tetap; domain yang tidak berlaku untuk node saat ini
 * tetap di posisinya dalam keadaan non-aktif (redup + tooltip penjelasan).
 */
export function InspectorRail({
  activePanel,
  layer,
  context,
  onSelectPanel,
}: InspectorRailProps) {
  return (
    <nav
      aria-label="Inspector Rail"
      className="flex h-full w-[48px] shrink-0 flex-col items-center gap-0.5 border-l border-[#1f1f25] bg-[#101013] py-2 select-none"
    >
      {INSPECTOR_PANELS.map((panel) => {
        const avail = getPanelAvailability(panel.id, layer, context);
        const isActive = activePanel === panel.id && avail.enabled;
        const IconComp = PANEL_ICON[panel.id];

        return (
          <button
            key={panel.id}
            type="button"
            disabled={!avail.enabled}
            onClick={() => avail.enabled && onSelectPanel(panel.id)}
            title={avail.enabled ? panel.label : `${panel.label} — ${avail.reason ?? "Tidak aktif untuk node ini"}`}
            className={cn(
              "group relative flex h-[40px] w-[40px] shrink-0 flex-col items-center justify-center gap-0.5 rounded-[7px] transition-colors",
              !avail.enabled
                ? "cursor-not-allowed text-[#3f3f46] opacity-40"
                : isActive
                  ? "cursor-pointer bg-[#1e1e26] text-[#fafafa]"
                  : "cursor-pointer text-[#8a8a93] hover:bg-[#18181f] hover:text-[#e4e4e7]"
            )}
          >
            {isActive && (
              <span
                aria-hidden
                className="absolute top-2 bottom-2 right-0 w-[2px] rounded-l-full bg-[#fafafa]"
              />
            )}
            <HugeiconsIcon
              icon={IconComp}
              size={15}
              strokeWidth={isActive ? 2 : 1.7}
            />
            <span className="max-w-[38px] truncate text-[9px] leading-none font-medium">
              {panel.shortLabel}
            </span>
          </button>
        );
      })}
    </nav>
  );
}
