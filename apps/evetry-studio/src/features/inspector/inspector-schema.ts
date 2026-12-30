import type { LayerSummary } from "@/lib/rona-types";

/**
 * 11 Fixed Domain Panels in the Inspector Right Rail.
 * Ordering is always consistent; panels irrelevant to the active selection are filtered out
 * by the rail with synchronous auto-focus fallback.
 */
export type InspectorRailPanelId =
  | "transform"
  | "text"
  | "shape"
  | "color"
  | "mask_warp"
  | "track"
  | "effects"
  | "audio"
  | "animation"
  | "curve"
  | "properties";

export interface InspectorTabDef {
  id: string;
  label: string;
}

export interface InspectorPanelDef {
  id: InspectorRailPanelId;
  label: string;
  shortLabel: string;
  title: string;
  tabs: InspectorTabDef[];
}

export interface InspectorContext {
  mode: "forma" | "reel";
  curveMode?: boolean;
  hasTransitionBoundary?: boolean;
}

export interface AvailabilityResult {
  enabled: boolean;
  reason?: string;
}

export const INSPECTOR_PANELS: InspectorPanelDef[] = [
  {
    id: "transform",
    label: "Transform",
    shortLabel: "Trans",
    title: "Transform",
    tabs: [
      { id: "geometry", label: "Geometry" },
      { id: "layout", label: "Layout" },
      { id: "warp", label: "Warp" },
      { id: "timing", label: "Timing" },
    ],
  },
  {
    id: "text",
    label: "Text",
    shortLabel: "Text",
    title: "Text",
    tabs: [
      { id: "typography", label: "Typography" },
      { id: "style", label: "Style" },
      { id: "background", label: "Background" },
      { id: "subtitle", label: "Subtitle" },
    ],
  },
  {
    id: "shape",
    label: "Shape",
    shortLabel: "Shape",
    title: "Shape",
    tabs: [
      { id: "geometry", label: "Geometry" },
      { id: "corners", label: "Corners" },
      { id: "path", label: "Path" },
      { id: "morph", label: "Morph" },
    ],
  },
  {
    id: "color",
    label: "Color",
    shortLabel: "Color",
    title: "Color",
    tabs: [
      { id: "fill", label: "Fill" },
      { id: "stroke_shadow", label: "Stroke" },
      { id: "blend", label: "Blend" },
      { id: "adjust", label: "Adjust" },
    ],
  },
  {
    id: "mask_warp",
    label: "Mask & Crop",
    shortLabel: "Mask",
    title: "Mask & Crop",
    tabs: [
      { id: "crop", label: "Crop" },
      { id: "mask", label: "Mask" },
    ],
  },
  {
    id: "track",
    label: "Tracking",
    shortLabel: "Tracking",
    title: "Motion Tracking",
    tabs: [{ id: "tracker", label: "Track Points" }],
  },
  {
    id: "effects",
    label: "Effects",
    shortLabel: "FX",
    title: "Effects",
    tabs: [
      { id: "stack", label: "Stack" },
      { id: "params", label: "Params" },
      { id: "transition", label: "Transition" },
    ],
  },
  {
    id: "audio",
    label: "Audio",
    shortLabel: "Audio",
    title: "Audio",
    tabs: [
      { id: "mixer", label: "Mixer" },
      { id: "fade", label: "Envelope" },
      { id: "fx", label: "Audio FX" },
    ],
  },
  {
    id: "animation",
    label: "Animation",
    shortLabel: "Anim",
    title: "Animation",
    tabs: [
      { id: "presets", label: "Presets" },
      { id: "keyframes", label: "Keyframes" },
    ],
  },
  {
    id: "curve",
    label: "Curve",
    shortLabel: "Curve",
    title: "Curve",
    tabs: [
      { id: "easing", label: "Easing" },
      { id: "loop", label: "Loop" },
    ],
  },
  {
    id: "properties",
    label: "Info",
    shortLabel: "Info",
    title: "Info",
    tabs: [{ id: "general", label: "Info" }],
  },
];

export function getPanelDef(id: InspectorRailPanelId): InspectorPanelDef {
  return INSPECTOR_PANELS.find((p) => p.id === id) ?? INSPECTOR_PANELS[0];
}

function classifyLayer(layer: LayerSummary | undefined) {
  if (!layer) {
    return {
      isCanvas: true,
      isText: false,
      isShape: false,
      isVideo: false,
      isImage: false,
      isAudio: false,
      isEffect: false,
      isTransition: false,
      isComposition: false,
      isGroup: false,
      isVisual: false,
    };
  }
  const kind = (layer.kind || "").toLowerCase();
  const isText = kind === "text" || layer.text != null;
  const isShape =
    kind === "shape" ||
    kind === "rect" ||
    kind === "ellipse" ||
    kind === "polygon" ||
    kind === "star" ||
    kind === "line" ||
    kind === "path";
  const isVideo = kind === "video";
  const isImage = kind === "image";
  const isAudio = kind === "audio";
  const isEffect = kind === "effect" || Boolean(layer.effect_id);
  const isTransition = kind === "transition";
  const isComposition = kind === "composition";
  const isTrackPoint = kind === "track_point" || layer.role === "track_point";
  const isGroup = !isTrackPoint && (kind === "group" || kind === "empty" || kind === "frame");
  const isVisual = !isAudio && !isEffect && !isTransition && !isTrackPoint;
  return {
    isCanvas: false,
    isText,
    isShape,
    isVideo,
    isImage,
    isAudio,
    isEffect,
    isTransition,
    isComposition,
    isTrackPoint,
    isGroup,
    isVisual,
  };
}

/**
 * Determines whether a Right Rail panel is active for the current selection.
 */
export function getPanelAvailability(
  panelId: InspectorRailPanelId,
  layer: LayerSummary | undefined,
  ctx: InspectorContext
): AvailabilityResult {
  const c = classifyLayer(layer);

  if (ctx.hasTransitionBoundary && panelId === "effects") {
    return { enabled: true };
  }

  if (c.isCanvas) {
    if (panelId === "transform" || panelId === "color" || panelId === "properties") {
      return { enabled: true };
    }
    return { enabled: false, reason: "Select a layer to access this panel." };
  }

  switch (panelId) {
    case "transform":
      return { enabled: true };
    case "text":
      return c.isText
        ? { enabled: true }
        : { enabled: false, reason: "Text panel is only active for Text layers." };
    case "shape":
      return c.isShape || c.isText
        ? { enabled: true }
        : { enabled: false, reason: "Shape panel is active for Shape or Text on Path layers." };
    case "color":
      return c.isVisual
        ? { enabled: true }
        : { enabled: false, reason: "Non-visual layers do not have color settings." };
    case "mask_warp":
      return c.isVisual
        ? { enabled: true }
        : { enabled: false, reason: "Mask & Crop only applies to visual layers." };
    case "track":
      if (ctx.mode === "forma") {
        return { enabled: false, reason: "Motion Tracking is available in Reel mode." };
      }
      return { enabled: true };
    case "effects":
      return c.isVisual || c.isEffect || c.isTransition
        ? { enabled: true }
        : { enabled: false, reason: "Use the Audio panel for audio-only effects." };
    case "audio":
      if (ctx.mode === "forma") {
        return { enabled: false, reason: "Audio is available in Reel mode." };
      }
      return c.isAudio || c.isVideo || c.isComposition
        ? { enabled: true }
        : { enabled: false, reason: "Audio panel is only active for Video, Audio, or Composition." };
    case "animation":
      if (ctx.mode === "forma") {
        return { enabled: false, reason: "Animation is available in Reel mode." };
      }
      return { enabled: true };
    case "curve":
      if (ctx.mode === "forma") {
        return { enabled: false, reason: "Curve is available in Reel mode." };
      }
      return { enabled: true };
    case "properties":
      return { enabled: true };
    default:
      return { enabled: true };
  }
}

/**
 * Determines whether a tab inside a panel is active for the current selection.
 */
export function getTabAvailability(
  panelId: InspectorRailPanelId,
  tabId: string,
  layer: LayerSummary | undefined,
  ctx: InspectorContext
): AvailabilityResult {
  const panelAvail = getPanelAvailability(panelId, layer, ctx);
  if (!panelAvail.enabled) return panelAvail;

  if (ctx.hasTransitionBoundary && panelId === "effects") {
    return tabId === "transition"
      ? { enabled: true }
      : { enabled: false, reason: "Editing clip transition boundary." };
  }

  const c = classifyLayer(layer);

  if (c.isCanvas) {
    if (panelId === "transform") {
      return tabId === "geometry"
        ? { enabled: true }
        : { enabled: false, reason: "Canvas settings are available in the Geometry tab." };
    }
    if (panelId === "color") {
      return tabId === "fill"
        ? { enabled: true }
        : { enabled: false, reason: "Canvas background is configured in the Fill tab." };
    }
    if (panelId === "properties") {
      return { enabled: true };
    }
    return { enabled: false };
  }

  switch (panelId) {
    case "transform":
      if (tabId === "geometry") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Non-visual layers have no canvas geometry." };
      }
      if (tabId === "layout") {
        return c.isGroup || c.isComposition
          ? { enabled: true }
          : { enabled: false, reason: "Auto Layout is active for Group / Container layers." };
      }
      if (tabId === "warp") {
        return c.isShape || c.isText
          ? { enabled: true }
          : { enabled: false, reason: "Warp only applies to Shape and Text layers." };
      }
      if (tabId === "timing") {
        if (ctx.mode === "forma") {
          return { enabled: false, reason: "Timing is available in Reel mode." };
        }
        return { enabled: true };
      }
      return { enabled: true };

    case "text":
      if (tabId === "subtitle" && ctx.mode === "forma") {
        return { enabled: false, reason: "Word timings are available in Reel mode." };
      }
      return c.isText
        ? { enabled: true }
        : { enabled: false, reason: "Only active for Text layers." };

    case "shape":
      if (tabId === "geometry") {
        const k = (layer?.kind || "").toLowerCase();
        const hasGeomParams = k === "polygon" || k === "star" || k === "line";
        return hasGeomParams
          ? { enabled: true }
          : { enabled: false, reason: "Geometry params apply to Polygon, Star, or Line." };
      }
      if (tabId === "corners") {
        const k = (layer?.kind || "").toLowerCase();
        const hasCorners = c.isShape && k !== "ellipse" && k !== "line";
        return hasCorners
          ? { enabled: true }
          : { enabled: false, reason: "Corner radius does not apply to Ellipse or Line." };
      }
      if (tabId === "path") {
        return c.isText || c.isShape
          ? { enabled: true }
          : { enabled: false, reason: "Path is active for Text on Path or Shape layers." };
      }
      if (tabId === "morph") {
        return c.isShape
          ? { enabled: true }
          : { enabled: false, reason: "Shape Morph is active for Shape layers." };
      }
      return { enabled: true };

    case "color":
      if (tabId === "fill") {
        return c.isText || c.isShape || c.isGroup
          ? { enabled: true }
          : { enabled: false, reason: "Video/Image layers do not use solid fills." };
      }
      if (tabId === "stroke_shadow") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Only active for visual layers." };
      }
      if (tabId === "blend") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Only active for visual layers." };
      }
      if (tabId === "adjust") {
        return c.isVideo || c.isImage || c.isComposition
          ? { enabled: true }
          : { enabled: false, reason: "Color Adjust is active for Video, Image, or Composition." };
      }
      return { enabled: true };

    case "mask_warp":
      if (tabId === "crop") {
        return c.isVideo || c.isImage || c.isComposition || c.isShape
          ? { enabled: true }
          : { enabled: false, reason: "Crop is active for Video, Image, Shape, or Composition." };
      }
      return c.isVisual
        ? { enabled: true }
        : { enabled: false, reason: "Only active for visual layers." };

    case "effects":
      if (ctx.hasTransitionBoundary) {
        return tabId === "transition"
          ? { enabled: true }
          : { enabled: false, reason: "Editing clip transition boundary." };
      }
      if (tabId === "stack") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Effect stack is active for visual layers." };
      }
      if (tabId === "params") {
        return c.isEffect || (layer?.attached_effects?.length ?? 0) > 0
          ? { enabled: true }
          : { enabled: false, reason: "Add an effect first to adjust its parameters." };
      }
      if (tabId === "transition") {
        return c.isTransition || ctx.mode === "reel"
          ? { enabled: true }
          : { enabled: false, reason: "Transitions are available in Reel mode or on Transition nodes." };
      }
      return { enabled: true };

    case "audio":
      return c.isAudio || c.isVideo || c.isComposition
        ? { enabled: true }
        : { enabled: false, reason: "Only active for Video, Audio, or Composition." };

    case "animation":
      if (tabId === "presets") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Motion presets only apply to visual layers." };
      }
      return { enabled: true };

    case "curve":
      if (tabId === "easing") {
        return { enabled: true };
      }
      if (tabId === "loop") {
        return (layer?.keyframes?.length ?? 0) > 0
          ? { enabled: true }
          : { enabled: false, reason: "Add at least 1 keyframe to configure curve loop." };
      }
      return { enabled: true };

    case "properties":
      return { enabled: true };

    default:
      return { enabled: true };
  }
}

export function firstEnabledTab(
  panelId: InspectorRailPanelId,
  layer: LayerSummary | undefined,
  ctx: InspectorContext
): string {
  const def = getPanelDef(panelId);
  const found = def.tabs.find((t) => getTabAvailability(panelId, t.id, layer, ctx).enabled);
  return found?.id ?? def.tabs[0].id;
}

/**
 * Smart Auto-Focus: resolves the panel & tab when switching selection or entering Curve/Transition mode.
 */
export function getAutoFocusTarget(
  layer: LayerSummary | undefined,
  prevPanel: InspectorRailPanelId,
  prevTab: string,
  ctx: InspectorContext,
  nodeChanged: boolean
): { panel: InspectorRailPanelId; tab: string } {
  if (ctx.hasTransitionBoundary) {
    return { panel: "effects", tab: "transition" };
  }
  if (ctx.curveMode) {
    return { panel: "curve", tab: "easing" };
  }

  const c = classifyLayer(layer);

  if (c.isCanvas) {
    const keepPanel = getPanelAvailability(prevPanel, undefined, ctx).enabled ? prevPanel : "transform";
    const keepTab = getTabAvailability(keepPanel, prevTab, undefined, ctx).enabled
      ? prevTab
      : firstEnabledTab(keepPanel, undefined, ctx);
    return { panel: keepPanel, tab: keepTab };
  }

  if (nodeChanged) {
    if (c.isText) {
      const nextTab =
        prevPanel === "text" && getTabAvailability("text", prevTab, layer, ctx).enabled
          ? prevTab
          : "typography";
      return { panel: "text", tab: nextTab };
    }
    if (c.isAudio) {
      return { panel: "audio", tab: "mixer" };
    }
    if (c.isEffect) {
      return { panel: "effects", tab: "params" };
    }
    if (c.isTransition) {
      return { panel: "effects", tab: "transition" };
    }
    if (c.isTrackPoint && ctx.mode !== "forma") {
      return { panel: "track", tab: "tracker" };
    }
  }

  const nextPanel: InspectorRailPanelId = getPanelAvailability(prevPanel, layer, ctx).enabled
    ? prevPanel
    : c.isShape
      ? "shape"
      : "transform";

  const nextTab = getTabAvailability(nextPanel, prevTab, layer, ctx).enabled
    ? prevTab
    : firstEnabledTab(nextPanel, layer, ctx);

  return { panel: nextPanel, tab: nextTab };
}
