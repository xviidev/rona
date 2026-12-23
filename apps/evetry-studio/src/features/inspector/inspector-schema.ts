import type { LayerSummary } from "@/lib/rona-types";

/**
 * 10 Panel Domain Tetap di Right Rail Inspector.
 * Urutan selalu konsisten (fixed layout); panel yang tidak relevan untuk node terpilih
 * tetap tampil pada posisinya dalam status non-aktif (disabled).
 */
export type InspectorRailPanelId =
  | "transform"
  | "text"
  | "shape"
  | "color"
  | "mask_warp"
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
      { id: "geometry", label: "Geometri" },
      { id: "layout", label: "Tata Letak" },
      { id: "timing", label: "Waktu & Klip" },
    ],
  },
  {
    id: "text",
    label: "Teks",
    shortLabel: "Teks",
    title: "Teks",
    tabs: [
      { id: "typography", label: "Tipografi" },
      { id: "background", label: "Latar Belakang" },
      { id: "karaoke", label: "Karaoke" },
    ],
  },
  {
    id: "shape",
    label: "Bentuk",
    shortLabel: "Bentuk",
    title: "Bentuk",
    tabs: [
      { id: "geometry", label: "Bentuk" },
      { id: "corners", label: "Sudut" },
      { id: "path", label: "Path" },
    ],
  },
  {
    id: "color",
    label: "Warna & Gaya",
    shortLabel: "Warna",
    title: "Warna & Gaya",
    tabs: [
      { id: "fill", label: "Isi" },
      { id: "stroke_shadow", label: "Garis & Bayangan" },
      { id: "blend", label: "Campuran" },
      { id: "adjust", label: "Koreksi" },
    ],
  },
  {
    id: "mask_warp",
    label: "Mask & Warp",
    shortLabel: "Mask",
    title: "Mask & Warp",
    tabs: [
      { id: "crop", label: "Crop" },
      { id: "mask", label: "Masking" },
      { id: "warp", label: "Warp" },
    ],
  },
  {
    id: "effects",
    label: "Efek & Transisi",
    shortLabel: "Efek",
    title: "Efek & Transisi",
    tabs: [
      { id: "stack", label: "Tumpukan" },
      { id: "params", label: "Parameter" },
      { id: "transition", label: "Transisi" },
    ],
  },
  {
    id: "audio",
    label: "Audio",
    shortLabel: "Audio",
    title: "Audio",
    tabs: [
      { id: "mixer", label: "Mixer" },
      { id: "fade", label: "Amplop" },
      { id: "fx", label: "Efek Audio" },
    ],
  },
  {
    id: "animation",
    label: "Animasi",
    shortLabel: "Animasi",
    title: "Animasi",
    tabs: [
      { id: "presets", label: "Preset Gerak" },
      { id: "keyframes", label: "Keyframe" },
    ],
  },
  {
    id: "curve",
    label: "Kurva",
    shortLabel: "Kurva",
    title: "Kurva",
    tabs: [
      { id: "easing", label: "Easing" },
      { id: "speed", label: "Kecepatan" },
      { id: "loop", label: "Pengulangan" },
    ],
  },
  {
    id: "properties",
    label: "Properti",
    shortLabel: "Info",
    title: "Properti",
    tabs: [
      { id: "general", label: "Umum" },
      { id: "inputs", label: "Input" },
      { id: "script", label: "Skrip" },
      { id: "meta", label: "Metadata" },
    ],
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
  const isShape = kind === "shape" || kind === "rect" || kind === "ellipse" || kind === "polygon" || kind === "star" || kind === "line" || kind === "path";
  const isVideo = kind === "video";
  const isImage = kind === "image";
  const isAudio = kind === "audio";
  const isEffect = kind === "effect" || Boolean(layer.effect_id);
  const isTransition = kind === "transition";
  const isComposition = kind === "composition";
  const isGroup = kind === "group" || kind === "empty" || kind === "frame";
  const isVisual = !isAudio && !isEffect && !isTransition;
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
    isGroup,
    isVisual,
  };
}

/**
 * Menentukan apakah sebuah Panel di Right Rail aktif untuk node saat ini.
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
    return { enabled: false, reason: "Pilih layer terlebih dahulu untuk membuka panel ini." };
  }

  switch (panelId) {
    case "transform":
      return { enabled: true };
    case "text":
      return c.isText
        ? { enabled: true }
        : { enabled: false, reason: "Panel Teks hanya aktif untuk node Teks." };
    case "shape":
      return c.isShape || c.isText
        ? { enabled: true }
        : { enabled: false, reason: "Panel Bentuk aktif untuk node Bentuk atau Teks di Path." };
    case "color":
      return c.isVisual
        ? { enabled: true }
        : { enabled: false, reason: "Node non-visual tidak memiliki pengaturan warna." };
    case "mask_warp":
      return c.isVisual
        ? { enabled: true }
        : { enabled: false, reason: "Mask & Warp hanya berlaku untuk node visual." };
    case "effects":
      return c.isVisual || c.isEffect || c.isTransition
        ? { enabled: true }
        : { enabled: false, reason: "Gunakan panel Audio untuk efek audio murni." };
    case "audio":
      return c.isAudio || c.isVideo || c.isComposition
        ? { enabled: true }
        : { enabled: false, reason: "Panel Audio hanya aktif untuk Video, Audio, atau Komposisi." };
    case "animation":
      return { enabled: true };
    case "curve":
      return { enabled: true };
    case "properties":
      return { enabled: true };
    default:
      return { enabled: true };
  }
}

/**
 * Menentukan apakah sebuah Tab di dalam Panel aktif untuk node saat ini.
 * Layout tab tetap 1 baris penuh; tab yang tidak berlaku tetap terlihat dalam state disabled.
 */
export function getTabAvailability(
  panelId: InspectorRailPanelId,
  tabId: string,
  layer: LayerSummary | undefined,
  ctx: InspectorContext
): AvailabilityResult {
  const panelAvail = getPanelAvailability(panelId, layer, ctx);
  if (!panelAvail.enabled) return panelAvail;

  const c = classifyLayer(layer);

  if (c.isCanvas) {
    if (panelId === "transform") {
      return tabId === "geometry"
        ? { enabled: true }
        : { enabled: false, reason: "Pengaturan kanvas tersedia di tab Geometri." };
    }
    if (panelId === "color") {
      return tabId === "fill"
        ? { enabled: true }
        : { enabled: false, reason: "Latar kanvas diatur di tab Isi." };
    }
    if (panelId === "properties") {
      return tabId === "general" || tabId === "inputs"
        ? { enabled: true }
        : { enabled: false, reason: "Pilih node untuk mengedit skrip atau metadata node." };
    }
    return { enabled: false };
  }

  switch (panelId) {
    case "transform":
      if (tabId === "geometry") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Node non-visual tidak memiliki posisi atau ukuran kanvas." };
      }
      if (tabId === "layout") {
        return c.isGroup || c.isComposition || (layer?.child_count ?? 0) > 0
          ? { enabled: true }
          : { enabled: false, reason: "Tata Letak (Auto-Layout) aktif untuk Group / Kontainer." };
      }
      if (tabId === "timing") {
        if (ctx.mode === "forma" && !c.isImage && !c.isVideo && !c.isAudio && !c.isComposition) {
          return { enabled: false, reason: "Waktu & Klip aktif untuk media atau mode Reel." };
        }
        return { enabled: true };
      }
      return { enabled: true };

    case "text":
      return c.isText
        ? { enabled: true }
        : { enabled: false, reason: "Hanya aktif untuk node Teks." };

    case "shape":
      if (tabId === "geometry") {
        return c.isShape
          ? { enabled: true }
          : { enabled: false, reason: "Geometri bentuk hanya aktif untuk node Bentuk." };
      }
      if (tabId === "corners") {
        return c.isShape
          ? { enabled: true }
          : { enabled: false, reason: "Pengaturan sudut hanya aktif untuk node Bentuk." };
      }
      if (tabId === "path") {
        return c.isText || c.isShape
          ? { enabled: true }
          : { enabled: false, reason: "Path aktif untuk Teks di Path atau node Bentuk." };
      }
      return { enabled: true };

    case "color":
      if (tabId === "fill") {
        return c.isText || c.isShape || c.isGroup
          ? { enabled: true }
          : { enabled: false, reason: "Media Video/Gambar tidak menggunakan Fill solid." };
      }
      if (tabId === "stroke_shadow") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Hanya aktif untuk node visual." };
      }
      if (tabId === "blend") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Hanya aktif untuk node visual." };
      }
      if (tabId === "adjust") {
        return c.isVideo || c.isImage || c.isComposition
          ? { enabled: true }
          : { enabled: false, reason: "Koreksi Warna aktif untuk Video, Gambar, atau Komposisi." };
      }
      return { enabled: true };

    case "mask_warp":
      if (tabId === "crop") {
        return c.isVideo || c.isImage || c.isComposition || c.isShape
          ? { enabled: true }
          : { enabled: false, reason: "Crop aktif untuk Video, Gambar, Bentuk, atau Komposisi." };
      }
      return c.isVisual
        ? { enabled: true }
        : { enabled: false, reason: "Hanya aktif untuk node visual." };

    case "effects":
      if (ctx.hasTransitionBoundary) {
        return tabId === "transition"
          ? { enabled: true }
          : { enabled: false, reason: "Sedang mengedit batas transisi klip." };
      }
      if (tabId === "stack") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Tumpukan Efek aktif untuk node visual." };
      }
      if (tabId === "params") {
        return c.isEffect || (layer?.attached_effects?.length ?? 0) > 0
          ? { enabled: true }
          : { enabled: false, reason: "Tambahkan efek terlebih dahulu untuk mengatur parameternya." };
      }
      if (tabId === "transition") {
        return c.isTransition || ctx.mode === "reel"
          ? { enabled: true }
          : { enabled: false, reason: "Transisi tersedia di mode Reel atau pada node Transisi." };
      }
      return { enabled: true };

    case "audio":
      return c.isAudio || c.isVideo || c.isComposition
        ? { enabled: true }
        : { enabled: false, reason: "Hanya aktif untuk Video, Audio, atau Komposisi." };

    case "animation":
      if (tabId === "presets") {
        return c.isVisual
          ? { enabled: true }
          : { enabled: false, reason: "Preset gerak visual hanya aktif untuk node visual." };
      }
      return { enabled: true };

    case "curve":
      if (tabId === "easing") {
        return { enabled: true };
      }
      if (tabId === "speed") {
        return c.isVideo || c.isAudio || c.isComposition
          ? { enabled: true }
          : { enabled: false, reason: "Kurva Kecepatan hanya aktif untuk Video, Audio, atau Komposisi." };
      }
      if (tabId === "loop") {
        return (layer?.keyframes?.length ?? 0) > 0
          ? { enabled: true }
          : { enabled: false, reason: "Tambahkan minimal 1 keyframe untuk mengatur pengulangan kurva." };
      }
      return { enabled: true };

    case "properties":
      if (tabId === "inputs") {
        return c.isComposition
          ? { enabled: true }
          : { enabled: false, reason: "Input Komposisi hanya aktif untuk node Komposisi (Pre-Comp)." };
      }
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
 * Smart Auto-Focus: menentukan panel & tab yang otomatis aktif saat memilih node baru
 * atau masuk ke mode khusus (Curve Mode / Transition Boundary).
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

  // Auto-focus domain primer saat ganti ke node spesialis
  if (nodeChanged) {
    if (c.isText) {
      const nextTab = prevPanel === "text" && getTabAvailability("text", prevTab, layer, ctx).enabled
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
  }

  // Pertahankan panel aktif bila masih valid untuk node baru; jika tidak, fallback ke Transform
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
