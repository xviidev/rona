import type {
  AppSettings,
  BrandKit,
  EffectDescriptor,
  ExportProgress,
  ImageExportOptions,
  LayerSummary,
  MediaItem,
  PlaybackTickResult,
  StudioState,
  VideoExportOptions,
  ViewportBackendInfo,
  ViewportInput,
} from "./rona-types";
import { downloadBrowserBlob, pickBrowserFiles } from "./platform";
import {
  drawSceneToCanvas,
  exportWebImage,
  exportWebVideoWithMediabunny,
  exportWebWavWithMediabunny,
  probeWebMediaWithMediabunny,
} from "./web-media-backend";
import {
  registerWebAudioAssetFile,
  unregisterWebAudioAssetFile,
  webAudioPreview,
} from "./web-audio-preview";

/**
 * Kontrak pluggable untuk mesin WASM + WebGPU (`crates/rona-wasm`) di Tahap 2.
 * Saat WASM engine terdaftar via `registerWasmStudioEngine`, semua panggilan web
 * otomatis didelegasikan ke mesin Rust/WebGPU tanpa mengubah React UI.
 */
export interface WasmStudioEngineAdapter {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  renderFrame(scale?: number): Promise<ArrayBuffer>;
  renderPackagePreview?(
    kind: string,
    id: string,
    progress: number,
    width: number,
    height: number
  ): Promise<Uint8Array | null> | Uint8Array | null;
  getViewportBackend?(): Promise<ViewportBackendInfo>;
  setViewportSurfaceLayout?(
    x: number,
    y: number,
    width: number,
    height: number,
    dpr: number,
    visible: boolean
  ): Promise<boolean>;
  presentNativeFrame?(scale?: number, force?: boolean, deferRerender?: boolean): Promise<boolean>;
  importBrowserMedia?(files: File[], addToTimeline: boolean): Promise<StudioState>;
  exportVideo?(
    state: StudioState,
    path: string,
    options: VideoExportOptions,
    onProgress?: (p: ExportProgress) => void
  ): Promise<string>;
  exportImage?(
    state: StudioState,
    path: string,
    options: ImageExportOptions
  ): Promise<string>;
}

let registeredWasmEngine: WasmStudioEngineAdapter | null = null;

export function registerWasmStudioEngine(engine: WasmStudioEngineAdapter | null): void {
  registeredWasmEngine = engine;
}

export function getRegisteredWasmEngine(): WasmStudioEngineAdapter | null {
  return registeredWasmEngine;
}

const DEFAULT_WEB_CATALOG: EffectDescriptor[] = [
  {
    id: "base:blur",
    label: "Gaussian Blur",
    category: "Blur",
    params: [
      { key: "radius", label: "Radius", default: { Float: 8 }, min: 0, max: 64, step: 0.5, unit: "px" },
    ],
  },
  {
    id: "base:color_adjust",
    label: "Color Adjust",
    category: "Color",
    params: [
      { key: "brightness", label: "Brightness", default: { Float: 0 }, min: -1, max: 1, step: 0.02 },
      { key: "contrast", label: "Contrast", default: { Float: 1 }, min: 0, max: 3, step: 0.02 },
      { key: "saturation", label: "Saturation", default: { Float: 1 }, min: 0, max: 3, step: 0.02 },
      { key: "hue", label: "Hue", default: { Float: 0 }, min: -180, max: 180, step: 1, unit: "°" },
    ],
  },
  {
    id: "base:chroma_key",
    label: "Chroma Key",
    category: "Keying",
    params: [
      { key: "color", label: "Warna Kunci", default: { Color: "#00FF00" } },
      { key: "similarity", label: "Similarity", default: { Float: 0.35 }, min: 0, max: 1, step: 0.01 },
      { key: "smoothness", label: "Smoothness", default: { Float: 0.1 }, min: 0, max: 1, step: 0.01 },
      { key: "spill", label: "Spill Suppression", default: { Float: 0.2 }, min: 0, max: 1, step: 0.01 },
    ],
  },
  {
    id: "base:vignette",
    label: "Vignette",
    category: "Color",
    params: [
      { key: "strength", label: "Strength", default: { Float: 0.45 }, min: 0, max: 1, step: 0.01 },
      { key: "radius", label: "Radius", default: { Float: 0.75 }, min: 0.1, max: 1.5, step: 0.01 },
    ],
  },
];

const WEB_SETTINGS_KEY = "evetry_studio_web_settings_v1";
const WEB_PROJECT_KEY_PREFIX = "evetry_studio_web_project_v1";

function webProjectKey(mode: "forma" | "reel"): string {
  return `${WEB_PROJECT_KEY_PREFIX}_${mode}`;
}

function inferMediaKind(file: File): "video" | "audio" | "image" {
  if (file.type.startsWith("video/")) return "video";
  if (file.type.startsWith("audio/")) return "audio";
  if (file.type.startsWith("image/")) return "image";
  const ext = file.name.split(".").pop()?.toLowerCase() ?? "";
  if (["mp4", "mov", "webm", "mkv", "avi", "m4v", "ogv"].includes(ext)) return "video";
  if (["mp3", "wav", "ogg", "m4a", "aac", "flac", "opus"].includes(ext)) return "audio";
  return "image";
}

function newId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `web-${Date.now()}-${Math.random().toString(16).slice(2, 10)}`;
}

let webSettings: AppSettings = {
  default_mode: "forma",
  snap_threshold_px: 5.5,
  angle_magnet_deg: 3.5,
  keymap: {
    additive_select: "shift",
    constrain: "shift",
    from_center: "alt",
    bypass_snap: "ctrl",
    edit_pivot: "alt",
    pan_button: "middle",
  },
};

function computeSceneRect(st: StudioState) {
  const sw = st.scene.width * st.camera.zoom;
  const sh = st.scene.height * st.camera.zoom;
  const cx = st.camera.viewport_w * 0.5 + st.camera.pan.x;
  const cy = st.camera.viewport_h * 0.5 + st.camera.pan.y;
  return {
    min_x: cx - sw * 0.5,
    min_y: cy - sh * 0.5,
    max_x: cx + sw * 0.5,
    max_y: cy + sh * 0.5,
  };
}

function fitCameraToScene(st: StudioState, padding = 48) {
  const availW = Math.max(64, st.camera.viewport_w - padding * 2);
  const availH = Math.max(64, st.camera.viewport_h - padding * 2);
  const z = Math.min(availW / Math.max(1, st.scene.width), availH / Math.max(1, st.scene.height));
  st.camera.zoom = Math.max(0.08, Math.min(4, z));
  st.camera.pan = { x: 0, y: 0 };
  st.overlay.scene_rect = computeSceneRect(st);
}

function createInitialState(mode: "forma" | "reel"): StudioState {
  const isReel = mode === "reel";
  const width = isReel ? 1280 : 1080;
  const height = isReel ? 720 : 1080;
  const duration = isReel ? 8 : 5;
  const bgId = newId();
  const titleId = newId();
  const st: StudioState = {
    scene: {
      name: isReel ? "Reel Web Project" : "Forma Web Canvas",
      width,
      height,
      fps: 30,
      duration,
      bg_hex: isReel ? "#0E131F" : "#18181C",
      root_script: null,
      inputs: [],
    },
    clock: { time: 0, fps: 30, is_playing: false, duration },
    camera: { pan: { x: 0, y: 0 }, zoom: 0.55, viewport_w: 960, viewport_h: 600 },
    snap_enabled: true,
    selected: [titleId],
    needs_render: true,
    layers: [
      {
        id: bgId,
        name: "Background",
        kind: "rect",
        visible: true,
        locked: false,
        x: 0,
        y: 0,
        w: width,
        h: height,
        rotation: 0,
        scale_x: 1,
        scale_y: 1,
        skew_x: 0,
        skew_y: 0,
        anchor_x: 0.5,
        anchor_y: 0.5,
        opacity: 1,
        blend_mode: "normal",
        corner_radius: 0,
        fill_hex: "#141418",
        start: 0,
        duration,
        child_count: 0,
        attached_effects: [],
        children: [],
      },
      {
        id: titleId,
        name: "Headline",
        kind: "text",
        visible: true,
        locked: false,
        x: Math.round(width * 0.15),
        y: Math.round(height * 0.42),
        w: Math.round(width * 0.7),
        h: 96,
        rotation: 0,
        scale_x: 1,
        scale_y: 1,
        skew_x: 0,
        skew_y: 0,
        anchor_x: 0.5,
        anchor_y: 0.5,
        opacity: 1,
        blend_mode: "normal",
        corner_radius: 0,
        fill_hex: "#FAFAFA",
        text: "Evetry Studio",
        font_size: isReel ? 72 : 64,
        font_family: "Inter",
        font_weight: 700,
        text_align: "center",
        vertical_align: "middle",
        text_sizing: "fixed",
        start: 0,
        duration,
        child_count: 0,
        attached_effects: [],
        children: [],
      },
    ],
    media_count: 0,
    media: [],
    catalog: DEFAULT_WEB_CATALOG,
    can_undo: false,
    can_redo: false,
    undo_count: 0,
    redo_count: 0,
    project_path: null,
    overlay: {
      scene_rect: { min_x: 0, min_y: 0, max_x: width, max_y: height },
      hover_outline: null,
      member_outlines: [],
      selection_box: null,
      handles: [],
      guides: [],
      marquee_rect: null,
      hud: null,
      cursor: "default",
    },
    recent_projects: [],
    templates: [],
    brand_kit: { brand_name: "Evetry", colors: ["#FAFAFA", "#141418", "#3B82F6", "#10B981"], font_family: "Inter" },
  };
  fitCameraToScene(st, 48);
  return st;
}

interface WorkspaceBucket {
  state: StudioState;
  undoStack: StudioState[];
  redoStack: StudioState[];
}

const workspaces: Record<"forma" | "reel", WorkspaceBucket> = {
  forma: { state: createInitialState("forma"), undoStack: [], redoStack: [] },
  reel: { state: createInitialState("reel"), undoStack: [], redoStack: [] },
};

let activeMode: "forma" | "reel" = "forma";

export function getPreferredWebEditorMode(): "forma" | "reel" {
  return activeMode;
}
let counter = 1;

function bucket(): WorkspaceBucket {
  return workspaces[activeMode];
}

function cloneState(s: StudioState): StudioState {
  return JSON.parse(JSON.stringify(s)) as StudioState;
}

function pushUndo(): void {
  const b = bucket();
  b.undoStack.push(cloneState(b.state));
  if (b.undoStack.length > 50) b.undoStack.shift();
  b.redoStack = [];
  b.state.can_undo = b.undoStack.length > 0;
  b.state.can_redo = false;
}

function findMut(layers: LayerSummary[], id: string): LayerSummary | null {
  for (const l of layers) {
    if (l.id === id) return l;
    if (l.children?.length) {
      const hit = findMut(l.children, id);
      if (hit) return hit;
    }
  }
  return null;
}

function removeFromTree(layers: LayerSummary[], ids: Set<string>): LayerSummary[] {
  return layers
    .filter((l) => !ids.has(l.id))
    .map((l) => ({
      ...l,
      attached_effects: (l.attached_effects ?? []).filter((fx) => !ids.has(fx.id)),
      children: l.children ? removeFromTree(l.children, ids) : [],
    }));
}

function updateEffectParamRecursive(layers: LayerSummary[], fxId: string, patch: Record<string, unknown>): boolean {
  for (const l of layers) {
    const attached = (l.attached_effects ?? []).find((f) => f.id === fxId);
    if (attached) {
      if (typeof patch.visible === "boolean") attached.visible = patch.visible;
      if (patch.effect_params && typeof patch.effect_params === "object") {
        attached.effect_params = {
          ...(attached.effect_params ?? {}),
          ...(patch.effect_params as Record<string, unknown>),
        };
      }
      return true;
    }
    if (l.children?.length && updateEffectParamRecursive(l.children, fxId, patch)) return true;
  }
  return false;
}

function renderWebCanvasRgba(state: StudioState, scale = 1, includeTrailer = true): ArrayBuffer {
  const w = Math.max(1, Math.round(state.scene.width * scale));
  const h = Math.max(1, Math.round(state.scene.height * scale));
  if (typeof document === "undefined") {
    return new Uint8Array(w * h * 4 + (includeTrailer ? 8 : 0)).buffer;
  }
  const canvas = document.createElement("canvas");
  drawSceneToCanvas(canvas, state, state.clock.time, w, h);
  const ctx = canvas.getContext("2d");
  if (!ctx) return new Uint8Array(w * h * 4 + (includeTrailer ? 8 : 0)).buffer;
  const imgData = ctx.getImageData(0, 0, canvas.width, canvas.height);
  if (!includeTrailer) {
    return imgData.data.buffer.slice(0);
  }
  const out = new ArrayBuffer(imgData.data.byteLength + 8);
  new Uint8Array(out, 0, imgData.data.byteLength).set(imgData.data);
  const dv = new DataView(out);
  dv.setUint32(imgData.data.byteLength, canvas.width, true);
  dv.setUint32(imgData.data.byteLength + 4, canvas.height, true);
  return out;
}

/**
 * Runtime Web Studio (Tahap 1): menyediakan seluruh API `ronaBridge` secara lokal di browser
 * agar satu codebase React UI jalan mulus di Windows (Tauri) maupun Web Browser.
 */
const exportProgressListeners = new Set<(p: ExportProgress) => void>();

function emitExportProgress(p: ExportProgress): void {
  for (const cb of exportProgressListeners) {
    try {
      cb(p);
    } catch {
      // ignore listener errors
    }
  }
}

export const webStudioRuntime = {
  async setActiveEditor(mode: "forma" | "reel"): Promise<StudioState> {
    activeMode = mode;
    webAudioPreview.stop();
    if (registeredWasmEngine) return registeredWasmEngine.invoke("set_active_editor", { mode });
    return cloneState(bucket().state);
  },

  async getState(): Promise<StudioState> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("get_state");
    return cloneState(bucket().state);
  },

  async sendInput(input: ViewportInput): Promise<{ events: unknown[]; state: StudioState }> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("send_input", { input });
    const st = bucket().state;
    if (input.type === "resize") {
      st.camera.viewport_w = Math.max(1, input.width);
      st.camera.viewport_h = Math.max(1, input.height);
      st.overlay.scene_rect = computeSceneRect(st);
    } else if (input.type === "zoom_at") {
      st.camera.zoom = Math.max(0.08, Math.min(8, st.camera.zoom * input.factor));
      st.overlay.scene_rect = computeSceneRect(st);
    } else if (input.type === "set_zoom") {
      st.camera.zoom = Math.max(0.08, Math.min(8, input.zoom));
      st.overlay.scene_rect = computeSceneRect(st);
    } else if (input.type === "pan") {
      st.camera.pan.x += input.delta.x;
      st.camera.pan.y += input.delta.y;
      st.overlay.scene_rect = computeSceneRect(st);
    } else if (input.type === "fit_scene" || input.type === "zoom_to_selection") {
      fitCameraToScene(st, input.padding_px ?? 48);
    } else if (input.type === "select_nodes") {
      st.selected = [...input.ids];
    } else if (input.type === "clear_selection") {
      st.selected = [];
    } else if (input.type === "seek") {
      st.clock.time = Math.max(0, Math.min(st.scene.duration, input.time));
      st.needs_render = true;
    } else if (input.type === "set_playing") {
      if (input.playing) webAudioPreview.unlockFromUserGesture();
      st.clock.is_playing = input.playing;
    } else if (input.type === "tick" && st.clock.is_playing) {
      st.clock.time = (st.clock.time + input.dt_secs) % Math.max(0.5, st.scene.duration);
      st.needs_render = true;
    }
    webAudioPreview.sync(st, {
      explicitSeek: input.type === "seek",
      isTick: input.type === "tick",
    });
    return { events: [], state: cloneState(st) };
  },

  async tickPlayback(dtSecs: number): Promise<PlaybackTickResult> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke<PlaybackTickResult>("tick_playback", { dtSecs });
    }
    const st = bucket().state;
    const dur = Math.max(0.5, st.scene.duration);
    if (st.clock.is_playing) {
      st.clock.time = (st.clock.time + dtSecs) % dur;
      st.needs_render = true;
    }
    webAudioPreview.sync(st, { isTick: true });
    return {
      time: st.clock.time,
      is_playing: st.clock.is_playing,
      duration: dur,
      needs_render: st.needs_render,
      is_buffering: false,
      cached_ranges: [],
    };
  },

  async tickAndPresent(scale = 1): Promise<PlaybackTickResult> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke<PlaybackTickResult>("tick_and_present", { scale });
    }
    return this.tickPlayback(1 / 60);
  },

  async renderPackagePreview(
    kind: string,
    id: string,
    progress: number,
    width: number,
    height: number
  ): Promise<Uint8Array | null> {
    if (!registeredWasmEngine?.renderPackagePreview) return null;
    try {
      const bytes = await registeredWasmEngine.renderPackagePreview(
        kind,
        id,
        progress,
        width,
        height
      );
      if (!bytes) return null;
      return bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    } catch {
      return null;
    }
  },

  async renderFrame(scale = 1): Promise<ArrayBuffer> {
    if (registeredWasmEngine) return registeredWasmEngine.renderFrame(scale);
    return renderWebCanvasRgba(bucket().state, scale);
  },

  async addNode(
    kind: string,
    name: string | null = null,
    parentId: string | null = null,
    role: string | null = null,
    select = true
  ): Promise<StudioState> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke("add_node", { kind, name, parentId, role, select });
    }
    pushUndo();
    const st = bucket().state;
    const idx = counter++;
    const id = newId();
    const offset = (idx % 6) * 28;
    const isEffect = kind.startsWith("effect:");
    const layer: LayerSummary = {
      id,
      name: name || (isEffect ? kind.replace("effect:", "") : `${kind.toUpperCase()} ${idx}`),
      kind: isEffect ? "effect" : kind,
      visible: true,
      locked: false,
      x: isEffect ? 0 : 180 + offset,
      y: isEffect ? 0 : 140 + offset,
      w: isEffect ? st.scene.width : kind === "text" ? 420 : 240,
      h: isEffect ? st.scene.height : kind === "text" ? 80 : 160,
      rotation: 0,
      scale_x: 1,
      scale_y: 1,
      skew_x: 0,
      skew_y: 0,
      anchor_x: 0.5,
      anchor_y: 0.5,
      opacity: 1,
      blend_mode: "normal",
      corner_radius: kind === "rect" ? 16 : 0,
      fill_hex: kind === "ellipse" ? "#EC4899" : kind === "text" ? "#FAFAFA" : "#3B82F6",
      text: kind === "text" ? `Headline ${idx}` : null,
      font_size: kind === "text" ? 52 : null,
      font_family: kind === "text" ? "Inter" : null,
      font_weight: kind === "text" ? 700 : null,
      text_align: kind === "text" ? "center" : null,
      vertical_align: kind === "text" ? "middle" : null,
      effect_id: isEffect ? kind.replace("effect:", "") : null,
      effect_params: isEffect ? {} : null,
      start: 0,
      duration: st.scene.duration,
      child_count: 0,
      attached_effects: [],
      children: [],
    };
    st.layers.push(layer);
    st.selected = [id];
    return cloneState(st);
  },

  async updateNode(nodeId: string, patch: Record<string, unknown>): Promise<StudioState> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("update_node", { nodeId, patch });
    const st = bucket().state;
    const node = findMut(st.layers, nodeId);
    if (node) {
      if (patch.effect_params && typeof patch.effect_params === "object") {
        node.effect_params = {
          ...(node.effect_params ?? {}),
          ...(patch.effect_params as Record<string, unknown>),
        };
        const rest = { ...patch };
        delete rest.effect_params;
        Object.assign(node, rest);
      } else {
        Object.assign(node, patch);
      }
    } else {
      updateEffectParamRecursive(st.layers, nodeId, patch);
    }
    webAudioPreview.sync(st);
    return cloneState(st);
  },

  async attachLayerEffect(parentId: string, effectId: string, name: string | null = null): Promise<StudioState> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke("attach_layer_effect", { parentId, effectId, name });
    }
    pushUndo();
    const st = bucket().state;
    const parent = findMut(st.layers, parentId);
    if (parent) {
      const desc = st.catalog.find((c) => c.id === effectId);
      parent.attached_effects = parent.attached_effects ?? [];
      parent.attached_effects.push({
        id: newId(),
        name: name || desc?.label || effectId,
        visible: true,
        effect_id: effectId,
        effect_params: {},
      });
    }
    return cloneState(st);
  },

  async removeNodeById(nodeId: string): Promise<StudioState> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("remove_node_by_id", { nodeId });
    pushUndo();
    const st = bucket().state;
    st.layers = removeFromTree(st.layers, new Set([nodeId]));
    st.selected = st.selected.filter((id) => id !== nodeId);
    webAudioPreview.sync(st);
    return cloneState(st);
  },

  async deleteSelected(): Promise<StudioState> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("delete_selected");
    const st = bucket().state;
    if (st.selected.length > 0) {
      pushUndo();
      st.layers = removeFromTree(st.layers, new Set(st.selected));
      st.selected = [];
      webAudioPreview.sync(st);
    }
    return cloneState(st);
  },

  async duplicateSelected(): Promise<StudioState> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("duplicate_selected");
    const st = bucket().state;
    if (st.selected.length === 0) return cloneState(st);
    pushUndo();
    const newIds: string[] = [];
    for (const sid of st.selected) {
      const src = findMut(st.layers, sid);
      if (src) {
        const copy = JSON.parse(JSON.stringify(src)) as LayerSummary;
        copy.id = newId();
        copy.name = `${src.name} Copy`;
        copy.x += 24;
        copy.y += 24;
        st.layers.push(copy);
        newIds.push(copy.id);
      }
    }
    st.selected = newIds;
    return cloneState(st);
  },

  async undo(): Promise<StudioState> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("undo");
    const b = bucket();
    const prev = b.undoStack.pop();
    if (prev) {
      b.redoStack.push(cloneState(b.state));
      b.state = prev;
      b.state.can_undo = b.undoStack.length > 0;
      b.state.can_redo = b.redoStack.length > 0;
    }
    return cloneState(b.state);
  },

  async redo(): Promise<StudioState> {
    if (registeredWasmEngine) return registeredWasmEngine.invoke("redo");
    const b = bucket();
    const next = b.redoStack.pop();
    if (next) {
      b.undoStack.push(cloneState(b.state));
      b.state = next;
      b.state.can_undo = b.undoStack.length > 0;
      b.state.can_redo = b.redoStack.length > 0;
    }
    return cloneState(b.state);
  },

  async importBrowserMedia(files: File[], addToTimeline = false): Promise<StudioState> {
    if (registeredWasmEngine?.importBrowserMedia) {
      return registeredWasmEngine.importBrowserMedia(files, addToTimeline);
    }
    const st = bucket().state;
    for (const f of files) {
      const url = URL.createObjectURL(f);
      const kind = inferMediaKind(f);
      const probed = await probeWebMediaWithMediabunny(f, url).catch(() => ({
        width: null,
        height: null,
        duration_secs: kind === "image" ? null : 5,
        thumbnail_data_url: kind === "image" ? url : null,
        waveform_peaks: [] as number[],
      }));
      const assetId = newId();
      if (kind === "audio" || kind === "video") {
        registerWebAudioAssetFile(assetId, f);
      }
      const item: MediaItem = {
        id: assetId,
        name: f.name,
        kind,
        path: url,
        width: probed.width,
        height: probed.height,
        duration_secs: probed.duration_secs ?? (kind === "image" ? null : 5),
        waveform_peaks: probed.waveform_peaks,
        thumbnail_data_url: probed.thumbnail_data_url ?? (kind === "image" ? url : null),
      };
      st.media.push(item);
      st.media_count = st.media.length;
      if (addToTimeline) {
        await this.addNode(kind, f.name);
        const created = st.layers[st.layers.length - 1];
        if (created) {
          created.asset_id = assetId;
          created.asset_name = f.name;
          if (probed.width && probed.height) {
            const fit = Math.min(
              (st.scene.width * 0.7) / probed.width,
              (st.scene.height * 0.7) / probed.height,
              1
            );
            created.w = Math.max(48, Math.round(probed.width * fit));
            created.h = Math.max(48, Math.round(probed.height * fit));
          }
          if (probed.duration_secs && probed.duration_secs > 0) {
            created.duration = probed.duration_secs;
            if (probed.duration_secs > st.scene.duration) {
              st.scene.duration = probed.duration_secs;
              st.clock.duration = probed.duration_secs;
            }
          }
        }
      }
    }
    st.needs_render = true;
    return cloneState(st);
  },

  async pickAndOpenProject(): Promise<StudioState> {
    const files = await pickBrowserFiles(".rona,.json,application/json", false);
    const f = files[0];
    if (!f) return cloneState(bucket().state);
    const txt = await f.text();
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(txt) as Record<string, unknown>;
    } catch (err) {
      throw new Error(`Invalid project file JSON: ${err instanceof Error ? err.message : String(err)}`);
    }
    const projMode = typeof parsed.mode === "string" ? parsed.mode.trim().toLowerCase() : "";
    if (projMode && projMode !== "all" && projMode !== activeMode) {
      throw new Error(
        `Cannot open a '${projMode}' project inside the '${activeMode}' editor. Switch to '${projMode}' mode first.`
      );
    }
    if (registeredWasmEngine) {
      const nextState = await registeredWasmEngine.invoke<StudioState>("import_scene_json", {
        json: txt,
      });
      bucket().state = nextState;
      return cloneState(nextState);
    }
    if (parsed?.scene && Array.isArray(parsed.layers)) {
      pushUndo();
      bucket().state = parsed as unknown as StudioState;
      return cloneState(bucket().state);
    }
    throw new Error("Unsupported project file format. Expected a .rona.json export.");
  },

  async saveProjectToBrowser(): Promise<StudioState> {
    const key = webProjectKey(activeMode);
    if (registeredWasmEngine) {
      const latest = await this.getState();
      const json = await registeredWasmEngine.invoke<string>("export_scene_json");
      try {
        localStorage.setItem(key, json);
      } catch {
        // Storage quota penuh
      }
      const blob = new Blob([json], { type: "application/json" });
      const safeName = (latest.scene.name || "evetry-project").replace(/[^a-zA-Z0-9_-]+/g, "_");
      downloadBrowserBlob(blob, `${safeName}.rona.json`);
      return latest;
    }
    const st = bucket().state;
    const json = JSON.stringify({ ...st, mode: activeMode }, null, 2);
    try {
      localStorage.setItem(key, json);
    } catch {
      // Storage quota penuh
    }
    const blob = new Blob([json], { type: "application/json" });
    const safeName = (st.scene.name || "evetry-project").replace(/[^a-zA-Z0-9_-]+/g, "_");
    downloadBrowserBlob(blob, `${safeName}.rona.json`);
    return cloneState(st);
  },

  async exportPngToBrowser(filename = "evetry-render.png", scale = 1): Promise<string> {
    if (registeredWasmEngine?.exportImage) {
      const latest = await this.getState();
      return registeredWasmEngine.exportImage(latest, filename, {
        format: "png",
        scale,
        quality: 100,
      });
    }
    const st = bucket().state;
    const w = Math.max(1, Math.round(st.scene.width * scale));
    const h = Math.max(1, Math.round(st.scene.height * scale));
    const rgba = new Uint8ClampedArray(renderWebCanvasRgba(st, scale, false));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (ctx) {
      ctx.putImageData(new ImageData(rgba, w, h), 0, 0);
      const blob = await new Promise<Blob | null>((res) => canvas.toBlob(res, "image/png"));
      if (blob) downloadBrowserBlob(blob, filename);
    }
    return filename;
  },

  onExportProgress(cb: (p: ExportProgress) => void): () => void {
    exportProgressListeners.add(cb);
    return () => {
      exportProgressListeners.delete(cb);
    };
  },

  getViewportBackend(): Promise<ViewportBackendInfo> {
    if (registeredWasmEngine?.getViewportBackend) {
      return registeredWasmEngine.getViewportBackend();
    }
    return Promise.resolve({
      native_gpu: false,
      adapter: null,
      backend: "canvas2d-fallback",
      error: null,
    });
  },

  setViewportSurfaceLayout(
    x: number,
    y: number,
    width: number,
    height: number,
    dpr: number,
    visible: boolean
  ): Promise<boolean> {
    if (registeredWasmEngine?.setViewportSurfaceLayout) {
      return registeredWasmEngine.setViewportSurfaceLayout(x, y, width, height, dpr, visible);
    }
    return Promise.resolve(false);
  },

  presentNativeFrame(scale = 1.0, force = false, deferRerender = false): Promise<boolean> {
    if (registeredWasmEngine?.presentNativeFrame) {
      return registeredWasmEngine.presentNativeFrame(scale, force, deferRerender);
    }
    return Promise.resolve(false);
  },

  async exportVideo(path: string, options: VideoExportOptions): Promise<string> {
    if (registeredWasmEngine?.exportVideo) {
      const latest = await this.getState();
      return registeredWasmEngine.exportVideo(latest, path, options, emitExportProgress);
    }
    return exportWebVideoWithMediabunny(bucket().state, path, options, emitExportProgress);
  },

  async exportImage(path: string, options: ImageExportOptions): Promise<string> {
    if (registeredWasmEngine?.exportImage) {
      const latest = await this.getState();
      return registeredWasmEngine.exportImage(latest, path, options);
    }
    return exportWebImage(bucket().state, path, options);
  },

  async exportWav(path: string): Promise<string> {
    const latest = registeredWasmEngine ? await this.getState() : bucket().state;
    return exportWebWavWithMediabunny(latest, path || "mixdown.wav");
  },

  async addMediaToTimeline(
    assetId: string,
    asOverlay = false,
    parentId: string | null = null,
    startTime: number | null = null
  ): Promise<StudioState> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke("add_media_to_timeline", {
        assetId,
        asOverlay,
        parentId,
        startTime,
      });
    }
    const st = bucket().state;
    const item = st.media.find((m) => m.id === assetId);
    if (item) {
      await this.addNode(item.kind, item.name);
      const created = st.layers[st.layers.length - 1];
      if (created) {
        created.asset_id = item.id;
        created.asset_name = item.name;
      }
    }
    return cloneState(st);
  },

  async removeMediaAsset(assetId: string): Promise<StudioState> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke("remove_media_asset", { assetId });
    }
    unregisterWebAudioAssetFile(assetId);
    const st = bucket().state;
    st.media = st.media.filter((m) => m.id !== assetId);
    st.media_count = st.media.length;
    return cloneState(st);
  },

  async setSnapEnabled(enabled: boolean): Promise<StudioState> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke("set_snap", { enabled });
    }
    bucket().state.snap_enabled = enabled;
    return cloneState(bucket().state);
  },

  getSettings(): AppSettings {
    try {
      const raw = localStorage.getItem(WEB_SETTINGS_KEY);
      if (raw) return JSON.parse(raw) as AppSettings;
    } catch {
      // fallback
    }
    return webSettings;
  },

  async saveSettings(settings: AppSettings): Promise<AppSettings> {
    webSettings = settings;
    try {
      localStorage.setItem(WEB_SETTINGS_KEY, JSON.stringify(settings));
    } catch {
      // ignore
    }
    if (registeredWasmEngine) {
      await registeredWasmEngine.invoke("save_settings", { settings });
    }
    return settings;
  },

  async saveBrandKit(kit: BrandKit): Promise<BrandKit> {
    bucket().state.brand_kit = kit;
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke<BrandKit>("save_brand_kit", { kit });
    }
    return kit;
  },

  async updateSceneSettings(patch: Record<string, unknown>): Promise<StudioState> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke("update_scene_settings", { patch });
    }
    pushUndo();
    Object.assign(bucket().state.scene, patch);
    return cloneState(bucket().state);
  },

  async resetDemo(): Promise<StudioState> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke<StudioState>("reset_demo_scene");
    }
    pushUndo();
    bucket().state = createInitialState(activeMode);
    return cloneState(bucket().state);
  },

  async invokeStudioCommand<T = StudioState>(
    cmd: string,
    args?: Record<string, unknown>,
    fallback?: () => T | Promise<T>
  ): Promise<T> {
    if (registeredWasmEngine) {
      return registeredWasmEngine.invoke<T>(cmd, args);
    }
    if (fallback) {
      return fallback();
    }
    return this.getState() as unknown as T;
  },
};
