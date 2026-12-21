import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type { AppSettings, BrandKit, ExportProgress,
  MediaImportProgress, GizmoConfig,
  InteractionConfig, ImageExportOptions, ScriptCatalog, ScriptValidationResult, StudioState, VideoExportOptions, ViewportBackendInfo, ViewportInput } from "./rona-types";

interface TauriGlobal {
  core?: {
    invoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  };
  event?: {
    listen<T = unknown>(
      event: string,
      cb: (ev: { payload: T }) => void
    ): Promise<() => void>;
  };
  webview?: {
    getCurrentWebview?: () => {
      onDragDropEvent?: (
        cb: (event: { payload: { type: string; paths?: string[] } }) => void
      ) => Promise<() => void>;
    };
  };
}

function getTauri(): TauriGlobal | null {
  return (window as unknown as { __TAURI__?: TauriGlobal }).__TAURI__ ?? null;
}

function invoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const t = getTauri();
  if (!t?.core?.invoke) {
    return Promise.reject(new Error("Tauri IPC tidak tersedia di lingkungan ini"));
  }
  return t.core.invoke<T>(cmd, args);
}


const FALLBACK_SCRIPT_CATALOG: ScriptCatalog = {
  engine: "boa-ecmascript-scene-dom-v1",
  globals: [
    { name: "scene", kind: "namespace", detail: "SceneRoot", doc: "Root DOM Tree aktif." },
    { name: "node", kind: "variable", detail: "SceneNode", doc: "Node pemilik skrip." },
    { name: "inputs", kind: "variable", detail: "Record<string, any>", doc: "Nilai input scene." },
    { name: "t", kind: "variable", detail: "number", doc: "Waktu global (detik)." },
    { name: "localTime", kind: "variable", detail: "number", doc: "Waktu lokal node (detik)." },
    { name: "duration", kind: "variable", detail: "number", doc: "Durasi scene (detik)." },
    { name: "progress", kind: "variable", detail: "number", doc: "Rasio t / duration (0..1)." },
    { name: "fps", kind: "variable", detail: "number", doc: "Frame rate scene." },
    { name: "ease", kind: "namespace", detail: "Easing", doc: "Fungsi easing bawaan." },
  ],
  scene_members: [
    { name: "querySelector", kind: "method", detail: "(selector: string) => SceneNode | null", doc: "Cari node pertama berdasarkan selector.", insert_text: 'querySelector("#")' },
    { name: "querySelectorAll", kind: "method", detail: "(selector: string) => SceneNode[]", doc: "Cari semua node cocok selector.", insert_text: 'querySelectorAll(".")' },
    { name: "createNode", kind: "method", detail: "(type: string, opts?) => SceneNode", doc: "Buat node baru.", insert_text: 'createNode("text", { name: "" })' },
    { name: "defineInputs", kind: "method", detail: "(schema) => Record<string, any>", doc: "Deklarasi input UI.", insert_text: "defineInputs({\n  \n})" },
    { name: "inputs", kind: "namespace", detail: "InputBuilders", doc: "Helper input deklaratif." },
  ],
  node_members: [
    { name: "x", kind: "property", detail: "number", doc: "Posisi X (px)." },
    { name: "y", kind: "property", detail: "number", doc: "Posisi Y (px)." },
    { name: "width", kind: "property", detail: "number", doc: "Lebar node (px)." },
    { name: "height", kind: "property", detail: "number", doc: "Tinggi node (px)." },
    { name: "opacity", kind: "property", detail: "number", doc: "Opasitas 0..1." },
    { name: "text", kind: "property", detail: "string", doc: "Isi teks node." },
    { name: "transform", kind: "property", detail: "TransformProxy", doc: "Properti transformasi." },
    { name: "style", kind: "property", detail: "StyleProxy", doc: "Properti gaya visual." },
    { name: "append", kind: "method", detail: "(child) => SceneNode", doc: "Tambahkan child node." },
  ],
  inputs_members: [
    { name: "text", kind: "method", detail: "(key, defaultVal) => string", doc: "Input teks." },
    { name: "number", kind: "method", detail: "(key, defaultVal, opts?) => number", doc: "Input angka." },
    { name: "color", kind: "method", detail: "(key, defaultHex) => string", doc: "Input warna." },
    { name: "boolean", kind: "method", detail: "(key, defaultVal) => boolean", doc: "Input boolean." },
  ],
  ease_members: [
    { name: "linear", kind: "method", detail: "(t: number) => number", doc: "Linear easing." },
    { name: "outCubic", kind: "method", detail: "(t: number) => number", doc: "Ease-out cubic." },
    { name: "inOutCubic", kind: "method", detail: "(t: number) => number", doc: "Ease-in-out cubic." },
  ],
  sub_members: {},
  node_types: ["group", "text", "rect", "ellipse", "polygon", "star", "image", "video", "audio", "effect"],
  effects: [],
  transitions: [],
};

let cachedScriptCatalogPromise: Promise<ScriptCatalog> | null = null;

export const ronaBridge = {
  isAvailable(): boolean {
    return Boolean(getTauri()?.core?.invoke);
  },
  getViewportBackend(): Promise<ViewportBackendInfo> {
    if (!this.isAvailable()) {
      return Promise.resolve({
        native_gpu: false,
        adapter: null,
        backend: "canvas2d",
        error: null,
      });
    }
    return invoke<ViewportBackendInfo>("get_viewport_backend");
  },
  setViewportSurfaceLayout(
    x: number,
    y: number,
    width: number,
    height: number,
    dpr: number,
    visible: boolean
  ): Promise<boolean> {
    return invoke<boolean>("set_viewport_surface_layout", { x, y, width, height, dpr, visible });
  },
  presentNativeFrame(scale = 1.0, force = false): Promise<boolean> {
    return invoke<boolean>("present_native_frame", { scale, force });
  },
  // Native OS file dialogs (tanpa window.prompt)
  async pickOpenMedia(): Promise<string[]> {
    if (!this.isAvailable()) return [];
    const selected = await openDialog({
      multiple: true,
      title: "Import Media",
      filters: [
        {
          name: "Media (Gambar, Video, Audio)",
          extensions: [
            "png", "jpg", "jpeg", "webp", "bmp", "gif", "svg",
            "mp4", "mov", "mkv", "webm", "avi", "m4v",
            "mp3", "wav", "flac", "ogg", "m4a", "aac",
          ],
        },
        { name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "bmp", "gif", "svg"] },
        { name: "Videos", extensions: ["mp4", "mov", "mkv", "webm", "avi", "m4v"] },
        { name: "Audio", extensions: ["mp3", "wav", "flac", "ogg", "m4a", "aac"] },
      ],
    });
    if (!selected) return [];
    return Array.isArray(selected) ? selected : [selected];
  },
  async pickOpenProject(): Promise<string | null> {
    if (!this.isAvailable()) return null;
    const selected = await openDialog({
      multiple: false,
      title: "Buka Proyek Rona",
      filters: [{ name: "Rona Project", extensions: ["rona"] }],
    });
    return typeof selected === "string" ? selected : null;
  },
  async pickSaveProject(defaultPath = "project.rona"): Promise<string | null> {
    if (!this.isAvailable()) return null;
    const selected = await saveDialog({
      title: "Simpan Proyek Rona",
      defaultPath,
      filters: [{ name: "Rona Project", extensions: ["rona"] }],
    });
    return typeof selected === "string" ? selected : null;
  },
  async pickExportTarget(format: "png" | "mp4" | "wav" | "seq"): Promise<string | null> {
    if (!this.isAvailable()) return null;
    if (format === "seq") {
      const selected = await openDialog({
        directory: true,
        multiple: false,
        title: "Pilih Folder Output PNG Sequence",
      });
      return typeof selected === "string" ? selected : null;
    }
    const spec = {
      png: { title: "Export PNG", defaultPath: "render.png", name: "PNG Image", ext: ["png"] },
      mp4: { title: "Export Video MP4", defaultPath: "output.mp4", name: "MP4 Video", ext: ["mp4"] },
      wav: { title: "Export Audio WAV", defaultPath: "mixdown.wav", name: "WAV Audio", ext: ["wav"] },
    }[format];
    const selected = await saveDialog({
      title: spec.title,
      defaultPath: spec.defaultPath,
      filters: [{ name: spec.name, extensions: spec.ext }],
    });
    return typeof selected === "string" ? selected : null;
  },

  async pickExportFile(ext: string, defaultName: string): Promise<string | null> {
    if (!this.isAvailable()) return null;
    const upper = ext.toUpperCase();
    const selected = await saveDialog({
      title: `Ekspor ${upper}`,
      defaultPath: defaultName,
      filters: [{ name: `${upper} File`, extensions: [ext] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  setActiveEditor: (mode: "forma" | "reel") =>
    invoke<StudioState>("set_active_editor", { mode }),
  getState: () => invoke<StudioState>("get_state"),
  sendInput: (input: ViewportInput) =>
    invoke<{ events: unknown[]; state: StudioState }>("send_input", { input }),
  renderFrame: (scale = 1) => invoke<ArrayBuffer>("render_frame", { scale }),
  addNode: (kind: string, name: string | null = null) =>
    invoke<StudioState>("add_node", { kind, name }),
  updateNode: (nodeId: string, patch: Record<string, unknown>) =>
    invoke<StudioState>("update_node", { nodeId, patch }),
  deleteSelected: () => invoke<StudioState>("delete_selected"),
  duplicateSelected: () => invoke<StudioState>("duplicate_selected"),
  groupSelected: () => invoke<StudioState>("group_selected"),
  ungroupSelected: () => invoke<StudioState>("ungroup_selected"),
  reorderNode: (nodeId: string, targetIndex: number) =>
    invoke<StudioState>("reorder_node", { nodeId, targetIndex }),
  setNodeTiming: (
    nodeId: string,
    start: number,
    duration: number | null,
    preview = false,
    inPoint: number | null = null
  ) => invoke<StudioState>("set_node_timing", { nodeId, start, duration, inPoint, preview }),
  toggleKeyframeAtPlayhead: (nodeId: string) =>
    invoke<StudioState>("toggle_keyframe_at_playhead", { nodeId }),
  togglePropKeyframe: (nodeId: string, prop: string, value?: number) =>
    invoke<StudioState>("toggle_prop_keyframe", { nodeId, prop, value: value ?? null }),
  moveKeyframe: (nodeId: string, fromTime: number, toTime: number) =>
    invoke<StudioState>("move_keyframe", { nodeId, fromTime, toTime }),
  setKeyframeEasing: (nodeId: string, time: number, easing: string) =>
    invoke<StudioState>("set_keyframe_easing", { nodeId, time, easing }),
  reorderVideoClip: (nodeId: string, targetIndex: number) =>
    invoke<StudioState>("reorder_video_clip", { nodeId, targetIndex }),
  splitNodeAtPlayhead: (nodeId: string) =>
    invoke<StudioState>("split_node_at_playhead", { nodeId }),
  setSnapEnabled: (enabled: boolean) =>
    invoke<StudioState>("set_snap_enabled", { enabled }),
  setSnapConfig: (thresholdPx: number, angleMagnetDeg: number) =>
    invoke<StudioState>("set_snap_config", { thresholdPx, angleMagnetDeg }),
  setGizmoConfig: (config: GizmoConfig) =>
    invoke<StudioState>("set_gizmo_config", { config }),
  setInteractionConfig: (config: InteractionConfig) =>
    invoke<StudioState>("set_interaction_config", { config }),
  importMedia: (path: string, addToTimeline = true, asOverlay = false) =>
    invoke<StudioState>("import_media", { path, addToTimeline, asOverlay }),
  importMediaBytes: (name: string, bytes: number[], addToTimeline = true, asOverlay = false) =>
    invoke<StudioState>("import_media_bytes", { name, bytes, addToTimeline, asOverlay }),
  addMediaToTimeline: (assetId: string, asOverlay = false) =>
    invoke<StudioState>("add_media_to_timeline", { assetId, asOverlay }),
  removeMediaAsset: (assetId: string) =>
    invoke<StudioState>("remove_media_asset", { assetId }),
  exportPng: (path: string) => invoke<string>("export_png", { path }),
  exportWav: (path: string) => invoke<string>("export_wav", { path }),
  exportMp4: (path: string) => invoke<string>("export_mp4", { path }),
  exportVideo: (path: string, options: VideoExportOptions) =>
    invoke<string>("export_video", { path, options }),
  exportImage: (path: string, options: ImageExportOptions) =>
    invoke<string>("export_image", { path, options }),
  exportImageSequence: (dir: string) =>
    invoke<{ dir: string; frames: number; fps: number }>("export_image_sequence", { dir }),
  updateSceneSettings: (patch: Record<string, unknown>) =>
    invoke<StudioState>("update_scene_settings", { patch }),
  applyTemplate: (templateId: string) =>
    invoke<StudioState>("apply_template", { templateId }),
  saveBrandKit: (kit: BrandKit) => invoke<BrandKit>("save_brand_kit", { kit }),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    invoke<AppSettings>("save_settings", { settings }),
  runAiCommand: (prompt: string) =>
    invoke<{ message: string; state: StudioState }>("run_ai_command", { prompt }),
  undo: () => invoke<StudioState>("undo"),
  redo: () => invoke<StudioState>("redo"),
  saveProject: (path: string | null) =>
    invoke<StudioState>("save_project", { path }),
  openProject: (path: string) => invoke<StudioState>("open_project", { path }),
  resetDemo: () => invoke<StudioState>("reset_demo_scene"),
  listSystemFonts: () => invoke<string[]>("list_system_fonts"),
  registerFontBytes: (bytes: number[]) =>
    invoke<void>("register_font_bytes", { bytes }),
  getScriptCatalog(forceRefresh = false): Promise<ScriptCatalog> {
    if (!this.isAvailable()) {
      return Promise.resolve(FALLBACK_SCRIPT_CATALOG);
    }
    if (!cachedScriptCatalogPromise || forceRefresh) {
      cachedScriptCatalogPromise = invoke<ScriptCatalog>("get_script_catalog").catch(
        () => FALLBACK_SCRIPT_CATALOG
      );
    }
    return cachedScriptCatalogPromise;
  },
  validateScript(source: string): Promise<ScriptValidationResult> {
    if (!this.isAvailable()) {
      return Promise.resolve({ ok: true });
    }
    return invoke<ScriptValidationResult>("validate_script", { source });
  },
  pumpAudio: () => invoke<number>("pump_audio"),
  onMediaImportProgress(handler: (progress: MediaImportProgress) => void): () => void {
    const listen = getTauri()?.event?.listen;
    if (!listen) return () => {};
    let unlisten: (() => void) | undefined;
    void listen<MediaImportProgress>("media-import-progress", (ev) => {
      if (ev?.payload) handler(ev.payload);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  },
  onExportProgress(handler: (progress: ExportProgress) => void): () => void {
    const listen = getTauri()?.event?.listen;
    if (!listen) return () => {};
    let unlisten: (() => void) | undefined;
    void listen<ExportProgress>("export-progress", (ev) => {
      if (ev?.payload) handler(ev.payload);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  },
  onDropFiles(handler: (paths: string[]) => void): () => void {
    const wv = getTauri()?.webview?.getCurrentWebview?.();
    if (!wv?.onDragDropEvent) return () => {};
    let unlisten: (() => void) | undefined;
    wv.onDragDropEvent((ev) => {
      if (ev.payload.type === "drop" && ev.payload.paths?.length) {
        handler(ev.payload.paths);
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  },
};
