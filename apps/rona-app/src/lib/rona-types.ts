export interface Vec2 {
  x: number;
  y: number;
}

export interface Rect2D {
  min_x: number;
  min_y: number;
  max_x: number;
  max_y: number;
}

export interface Modifiers {
  additive_select: boolean;
  constrain: boolean;
  from_center: boolean;
  bypass_snap: boolean;
}

export type ViewportInput =
  | { type: "resize"; width: number; height: number; scale_factor: number }
  | { type: "pointer_down"; pos: Vec2; pan: boolean; modifiers: Modifiers }
  | { type: "pointer_move"; pos: Vec2; modifiers: Modifiers }
  | { type: "pointer_up"; pos: Vec2; modifiers: Modifiers }
  | { type: "pan"; delta: Vec2 }
  | { type: "zoom_at"; pos: Vec2; factor: number }
  | { type: "fit_scene"; padding_px: number }
  | { type: "seek"; time: number }
  | { type: "set_playing"; playing: boolean }
  | { type: "tick"; dt_secs: number }
  | { type: "clear_selection" }
  | { type: "select_nodes"; ids: string[] }
  | { type: "cancel_drag" }
  | { type: "double_click"; pos: Vec2 }
  | { type: "set_edit_scope"; group_id: string | null }
  | { type: "set_auto_keyframe"; enabled: boolean }
  | { type: "set_preview_quality"; quality: "quarter" | "half" | "full" };

export interface OverlayBox {
  node_id?: string | null;
  screen_rect: Rect2D;
  corners: [Vec2, Vec2, Vec2, Vec2];
  rotation_deg: number;
}

export interface GizmoHandle {
  kind: string;
  screen_pos: Vec2;
  rotation_deg: number;
}

export interface GuideLine {
  from: Vec2;
  to: Vec2;
  kind: string;
  label?: string | null;
}

export interface GizmoHud {
  anchor: Vec2;
  placement: "below" | "above";
  text: string;
  snapped: boolean;
}

export interface OverlayFrame {
  scene_rect: Rect2D;
  hover_box?: OverlayBox | null;
  member_boxes: OverlayBox[];
  selection_box?: OverlayBox | null;
  handles: GizmoHandle[];
  guides: GuideLine[];
  marquee_rect?: Rect2D | null;
  hud?: GizmoHud | null;
  cursor: string;
}

export interface LayerSummary {
  id: string;
  name: string;
  kind: string;
  visible: boolean;
  locked: boolean;
  x: number;
  y: number;
  w: number;
  h: number;
  rotation: number;
  anchor_x: number;
  anchor_y: number;
  opacity: number;
  corner_radius: number;
  fill_hex?: string | null;
  text?: string | null;
  font_size?: number | null;
  start: number;
  duration?: number | null;
  child_count: number;
  effect_id?: string | null;
  script?: string | null;
  audio_volume?: number;
  audio_muted?: boolean;
  effect_params?: Record<string, unknown> | null;
  keyframes?: KeyframeSummary[];
  children?: LayerSummary[];
}

export interface KeyframeSummary {
  time: number;
  easing: string;
}

export type StudioLayer = LayerSummary;
export type StudioMedia = MediaItem;

export function findLayerById(layers: LayerSummary[], id: string): LayerSummary | undefined {
  for (const layer of layers) {
    if (layer.id === id) return layer;
    if (layer.children?.length) {
      const hit = findLayerById(layer.children, id);
      if (hit) return hit;
    }
  }
  return undefined;
}

export function findLayerWithAbsStart(
  layers: LayerSummary[],
  id: string,
  accStart = 0,
  parentId: string | null = null
): { layer: LayerSummary; absStart: number; parentId: string | null } | undefined {
  for (const layer of layers) {
    const absStart = accStart + Math.max(0, layer.start || 0);
    if (layer.id === id) return { layer, absStart, parentId };
    if (layer.children?.length) {
      const hit = findLayerWithAbsStart(layer.children, id, absStart, layer.id);
      if (hit) return hit;
    }
  }
  return undefined;
}

export interface BrandKit {
  brand_name: string;
  colors: string[];
  font_family: string;
}

export interface RecentProjectEntry {
  name: string;
  path: string;
  width: number;
  height: number;
  updated_at: number;
}

export interface TemplateEntry {
  id: string;
  name: string;
  category: string;
  width: number;
  height: number;
  duration: number;
}

export type KeyChoice = "shift" | "alt" | "ctrl" | "meta";

export interface KeymapConfig {
  additive_select: KeyChoice;
  constrain: KeyChoice;
  from_center: KeyChoice;
  bypass_snap: KeyChoice;
  pan_button: "middle" | "right";
}

export interface AppSettings {
  default_mode: "forma" | "reel";
  snap_threshold_px: number;
  angle_magnet_deg: number;
  keymap: KeymapConfig;
}

export interface MediaItem {
  id: string;
  name: string;
  kind: string;
  path: string;
  width?: number | null;
  height?: number | null;
  duration_secs?: number | null;
  waveform_peaks: number[];
}

export interface EffectParamSchema {
  key: string;
  label: string;
  kind: { type: string; min?: number; max?: number; step?: number };
  default?: unknown;
}

export interface EffectDescriptor {
  id: string;
  label: string;
  category: string;
  params: EffectParamSchema[];
}

export interface StudioState {
  scene: {
    name: string;
    width: number;
    height: number;
    fps: number;
    duration: number;
    bg_hex?: string;
  };
  clock: {
    time: number;
    duration?: number | null;
    fps: number;
    is_playing: boolean;
  };
  camera: {
    pan: Vec2;
    zoom: number;
    viewport_w: number;
    viewport_h: number;
  };
  snap_enabled: boolean;
  snap_threshold_px?: number;
  angle_magnet_deg?: number;
  templates?: TemplateEntry[];
  brand_kit?: BrandKit;
  recent_projects?: RecentProjectEntry[];
  needs_render: boolean;
  selected: string[];
  overlay: OverlayFrame;
  layers: LayerSummary[];
  media_count: number;
  media: MediaItem[];
  can_undo: boolean;
  can_redo: boolean;
  undo_count: number;
  redo_count: number;
  project_path?: string | null;
  catalog: EffectDescriptor[];
}
