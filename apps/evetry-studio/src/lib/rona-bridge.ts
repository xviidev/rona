import { fetchOnlinePackages } from "../packages/loader";
import type {
  AiAgentChatResult,
  AiAgentMessageInput,
  AiAgentToolStep,
  HttpEndpointSpec,
  AppSettings,
  BooleanOp,
  BrandKit,
  ExportProgress,
  GizmoConfig,
  ImageExportOptions,
  InteractionConfig,
  MediaImportProgress,
  PackagePreviewKind,
  PlaybackTickResult,
  ProjectIoProgress,
  ScriptCatalog,
  ScriptRunResult,
  ScriptValidationResult,
  AiTranscribeResult,
  StudioState,
  VideoExportOptions,
  ViewportBackendInfo,
  ViewportInput,
} from "./rona-types";
import { getPlatformCapabilities, isDesktopTauri, pickBrowserFiles } from "./platform";
import { webStudioRuntime } from "./web-studio-runtime";

interface TauriGlobal {
  core?: {
    invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
  };
  event?: {
    listen: <T>(event: string, handler: (event: { payload: T }) => void) => Promise<() => void>;
  };
  webview?: {
    getCurrentWebview?: () => {
      onDragDropEvent?: (
        handler: (event: { payload: { type: string; paths?: string[] } }) => void
      ) => Promise<() => void>;
    };
  };
}

function getTauri(): TauriGlobal | undefined {
  return (window as unknown as { __TAURI__?: TauriGlobal }).__TAURI__;
}

async function getTauriDialog() {
  return import("@tauri-apps/plugin-dialog");
}

function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const api = getTauri()?.core?.invoke;
  if (!api) {
    return Promise.reject(
      new Error(`Perintah desktop '${cmd}' membutuhkan Evetry Studio Desktop (Tauri).`)
    );
  }
  return api<T>(cmd, args);
}

const FALLBACK_SCRIPT_CATALOG: ScriptCatalog = {
  engine: "rona-script",
  globals: [
    { name: "scene", kind: "variable", detail: "SceneDOM", doc: "Root DOM tree aktif Evetry Studio." },
    { name: "time", kind: "variable", detail: "number", doc: "Waktu playhead saat ini (detik)." },
    { name: "duration", kind: "variable", detail: "number", doc: "Durasi total scene (detik)." },
    { name: "width", kind: "variable", detail: "number", doc: "Lebar kanvas (px)." },
    { name: "height", kind: "variable", detail: "number", doc: "Tinggi kanvas (px)." },
    { name: "fps", kind: "variable", detail: "number", doc: "Frame rate scene." },
    { name: "inputs", kind: "variable", detail: "Record<string, any>", doc: "Nilai input scene." },
    { name: "ease", kind: "namespace", detail: "EasingFunctions", doc: "Fungsi kurva easing." },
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

/**
 * Bridge terpadu Evetry Studio untuk Windows Desktop (Tauri v2) & Web Browser.
 * Seluruh komponen React memakai satu kontrak ini; fitur khusus platform
 * otomatis diarahkan ke Tauri native atau Web Studio Runtime.
 */
export const ronaBridge = {
  isAvailable(): boolean {
    return true;
  },
  isNativeDesktop(): boolean {
    return isDesktopTauri();
  },
  getCapabilities() {
    return getPlatformCapabilities();
  },
  getViewportBackend(): Promise<ViewportBackendInfo> {
    if (!isDesktopTauri()) {
      return webStudioRuntime.getViewportBackend();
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
    if (!isDesktopTauri()) {
      return webStudioRuntime.setViewportSurfaceLayout(x, y, width, height, dpr, visible);
    }
    return invoke<boolean>("set_viewport_surface_layout", { x, y, width, height, dpr, visible });
  },
  presentNativeFrame(scale = 1.0, force = false, deferRerender = false): Promise<boolean> {
    if (!isDesktopTauri()) {
      return webStudioRuntime.presentNativeFrame(scale, force, deferRerender);
    }
    return invoke<boolean>("present_native_frame", {
      scale,
      force,
      deferRerender,
    });
  },

  // File dialogs: OS native (Tauri) atau browser picker (Web)
  async pickOpenMedia(): Promise<string[]> {
    if (!isDesktopTauri()) {
      const files = await pickBrowserFiles("image/*,video/*,audio/*", true);
      if (files.length > 0) {
        await webStudioRuntime.importBrowserMedia(files, false);
        return files.map((f) => f.name);
      }
      return [];
    }
    const { open: openDialog } = await getTauriDialog();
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
    if (!isDesktopTauri()) return "__web_open__";
    const { open: openDialog } = await getTauriDialog();
    const selected = await openDialog({
      multiple: false,
      title: "Buka Proyek Evetry Studio",
      filters: [{ name: "Rona Project", extensions: ["rona"] }],
    });
    return typeof selected === "string" ? selected : null;
  },
  async pickSaveProject(defaultPath = "project.rona"): Promise<string | null> {
    if (!isDesktopTauri()) return defaultPath;
    const { save: saveDialog } = await getTauriDialog();
    const selected = await saveDialog({
      title: "Simpan Proyek Evetry Studio",
      defaultPath,
      filters: [{ name: "Rona Project", extensions: ["rona"] }],
    });
    return typeof selected === "string" ? selected : null;
  },
  async pickExportTarget(format: "png" | "mp4" | "wav" | "seq"): Promise<string | null> {
    if (!isDesktopTauri()) {
      if (format === "png") return "evetry-render.png";
      if (format === "mp4") return "evetry-output.mp4";
      if (format === "wav") return "evetry-mixdown.wav";
      return null;
    }
    const { open: openDialog, save: saveDialog } = await getTauriDialog();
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
    if (!isDesktopTauri()) return defaultName;
    const { save: saveDialog } = await getTauriDialog();
    const upper = ext.toUpperCase();
    const selected = await saveDialog({
      title: `Ekspor ${upper}`,
      defaultPath: defaultName,
      filters: [{ name: `${upper} File`, extensions: [ext] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  setActiveEditor: (mode: "forma" | "reel") =>
    isDesktopTauri()
      ? invoke<StudioState>("set_active_editor", { mode })
      : webStudioRuntime.setActiveEditor(mode),
  getState: () =>
    isDesktopTauri() ? invoke<StudioState>("get_state") : webStudioRuntime.getState(),
  sendInput: (input: ViewportInput, includeLayers?: boolean) =>
    isDesktopTauri()
      ? invoke<{ events: unknown[]; state: StudioState }>("send_input", {
          input,
          ...(includeLayers !== undefined ? { includeLayers } : {}),
        })
      : webStudioRuntime.sendInput(input),
  sendInputAndPresent: (
    input: ViewportInput,
    opts?: {
      includeLayers?: boolean;
      scale?: number;
      force?: boolean;
      deferRerender?: boolean;
    }
  ): Promise<{ events: unknown[]; state: StudioState; presented: boolean }> =>
    isDesktopTauri()
      ? invoke<{ events: unknown[]; state: StudioState; presented: boolean }>("send_input_and_present", {
          input,
          ...(opts?.includeLayers !== undefined ? { includeLayers: opts.includeLayers } : {}),
          scale: opts?.scale ?? 1,
          force: opts?.force ?? false,
          deferRerender: opts?.deferRerender ?? false,
        })
      : webStudioRuntime.sendInput(input).then((r) => ({ ...r, presented: false })),
  tickPlayback: (dtSecs: number): Promise<PlaybackTickResult> =>
    isDesktopTauri()
      ? invoke<PlaybackTickResult>("tick_playback", { dtSecs })
      : webStudioRuntime.tickPlayback(dtSecs),
  tickAndPresent: (scale = 1): Promise<PlaybackTickResult> =>
    isDesktopTauri()
      ? invoke<PlaybackTickResult>("tick_and_present", { scale })
      : webStudioRuntime.tickAndPresent(scale),
  renderFrame: (scale = 1) =>
    isDesktopTauri()
      ? invoke<ArrayBuffer>("render_frame", { scale })
      : webStudioRuntime.renderFrame(scale),
  addNode: (
    kind: string,
    name: string | null = null,
    parentId: string | null = null,
    role: string | null = null,
    select = true
  ) =>
    isDesktopTauri()
      ? invoke<StudioState>("add_node", { kind, name, parentId, role, select })
      : webStudioRuntime.addNode(kind, name, parentId, role, select),
  applyAnimationPreset: (
    nodeId: string,
    presetId: string | null,
    phase: "in" | "loop" | "out" | "all" | null = null
  ) =>
    isDesktopTauri()
      ? invoke<StudioState>("apply_animation_preset", { nodeId, presetId, phase })
      : webStudioRuntime.invokeStudioCommand<StudioState>("apply_animation_preset", {
          nodeId,
          presetId,
          phase,
        }),
  renderPackagePreview: async (
    kind: PackagePreviewKind,
    id: string,
    progress: number,
    width = 120,
    height = 76
  ): Promise<Uint8Array | null> => {
    try {
      if (isDesktopTauri()) {
        const buf = await invoke<ArrayBuffer>("render_package_preview", {
          kind,
          id,
          progress,
          width,
          height,
        });
        return new Uint8Array(buf);
      }
      return await webStudioRuntime.renderPackagePreview(kind, id, progress, width, height);
    } catch {
      return null;
    }
  },
  loadExternalPackages: (dir: string | null = null) => {
    cachedScriptCatalogPromise = null;
    return isDesktopTauri()
      ? invoke<StudioState>("load_external_packages", { dir })
      : webStudioRuntime.getState();
  },
  registerPackageFiles: (files: Array<[string, string]>) => {
    cachedScriptCatalogPromise = null;
    return isDesktopTauri()
      ? invoke<StudioState>("register_package_files", { files })
      : webStudioRuntime.invokeStudioCommand<StudioState>("register_package_files", { files });
  },
  loadOnlinePackages: async (indexUrl: string, signal?: AbortSignal) => {
    const files = await fetchOnlinePackages(indexUrl, signal);
    return files.length > 0 ? ronaBridge.registerPackageFiles(files) : ronaBridge.getState();
  },
  compactChildren: (parentId: string | null = null) =>
    isDesktopTauri()
      ? invoke<StudioState>("compact_children", { parentId })
      : webStudioRuntime.invokeStudioCommand<StudioState>("compact_children", { parentId }),
  updateNode: (nodeId: string, patch: Record<string, unknown>) =>
    isDesktopTauri()
      ? invoke<StudioState>("update_node", { nodeId, patch })
      : webStudioRuntime.updateNode(nodeId, patch),
  attachLayerEffect: (parentId: string, effectId: string, name: string | null = null) =>
    isDesktopTauri()
      ? invoke<StudioState>("attach_layer_effect", { parentId, effectId, name })
      : webStudioRuntime.attachLayerEffect(parentId, effectId, name),
  removeNodeById: (nodeId: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("remove_node_by_id", { nodeId })
      : webStudioRuntime.removeNodeById(nodeId),
  deleteSelected: () =>
    isDesktopTauri()
      ? invoke<StudioState>("delete_selected")
      : webStudioRuntime.deleteSelected(),
  duplicateSelected: () =>
    isDesktopTauri()
      ? invoke<StudioState>("duplicate_selected")
      : webStudioRuntime.duplicateSelected(),
  groupSelected: () =>
    isDesktopTauri() ? invoke<StudioState>("group_selected") : webStudioRuntime.invokeStudioCommand<StudioState>("group_selected"),
  ungroupSelected: () =>
    isDesktopTauri() ? invoke<StudioState>("ungroup_selected") : webStudioRuntime.invokeStudioCommand<StudioState>("ungroup_selected"),
  booleanOp: (op: BooleanOp) =>
    isDesktopTauri() ? invoke<StudioState>("boolean_op", { op }) : webStudioRuntime.invokeStudioCommand<StudioState>("boolean_op", { op }),
  reorderNode: (nodeId: string, targetIndex: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("reorder_node", { nodeId, targetIndex })
      : webStudioRuntime.invokeStudioCommand<StudioState>("reorder_node", { nodeId, targetIndex }),
  setNodeTiming: (
    nodeId: string,
    start: number,
    duration: number | null,
    preview = false,
    inPoint: number | null = null
  ) =>
    isDesktopTauri()
      ? invoke<StudioState>("set_node_timing", { nodeId, start, duration, inPoint, preview })
      : webStudioRuntime.invokeStudioCommand<StudioState>("set_node_timing", { nodeId, start, duration, inPoint, preview }, () => webStudioRuntime.updateNode(nodeId, { start, duration })),
  toggleKeyframeAtPlayhead: (nodeId: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("toggle_keyframe_at_playhead", { nodeId })
      : webStudioRuntime.invokeStudioCommand<StudioState>("toggle_keyframe_at_playhead", { nodeId }),
  togglePropKeyframe: (nodeId: string, prop: string, value?: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("toggle_prop_keyframe", { nodeId, prop, value: value ?? null })
      : webStudioRuntime.invokeStudioCommand<StudioState>("toggle_prop_keyframe", { nodeId, prop, value: value ?? null }),
  moveKeyframe: (nodeId: string, fromTime: number, toTime: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("move_keyframe", { nodeId, fromTime, toTime })
      : webStudioRuntime.invokeStudioCommand<StudioState>("move_keyframe", { nodeId, fromTime, toTime }),
  setKeyframeEasing: (nodeId: string, time: number, easing: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("set_keyframe_easing", { nodeId, time, easing })
      : webStudioRuntime.invokeStudioCommand<StudioState>("set_keyframe_easing", { nodeId, time, easing }),
  reorderVideoClip: (nodeId: string, targetIndex: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("reorder_video_clip", { nodeId, targetIndex })
      : webStudioRuntime.invokeStudioCommand<StudioState>("reorder_video_clip", { nodeId, targetIndex }),
  moveNode: (nodeId: string, targetParentId: string | null, targetIndex?: number | null) =>
    isDesktopTauri()
      ? invoke<StudioState>("move_node", {
          nodeId,
          targetParentId: targetParentId ?? null,
          targetIndex: targetIndex ?? null,
        })
      : webStudioRuntime.invokeStudioCommand<StudioState>("move_node", {
          nodeId,
          targetParentId: targetParentId ?? null,
          targetIndex: targetIndex ?? null,
        }),
  upsertTransition: (
    clipAId: string,
    clipBId: string,
    transitionId: string,
    duration?: number | null
  ) =>
    isDesktopTauri()
      ? invoke<StudioState>("upsert_transition", {
          clipAId,
          clipBId,
          transitionId,
          duration: duration ?? null,
        })
      : webStudioRuntime.invokeStudioCommand<StudioState>("upsert_transition", {
          clipAId,
          clipBId,
          transitionId,
          duration: duration ?? null,
        }),
  splitNodeAtPlayhead: (nodeId: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("split_node_at_playhead", { nodeId })
      : webStudioRuntime.invokeStudioCommand<StudioState>("split_node_at_playhead", { nodeId }),
  setSnapEnabled: (enabled: boolean) =>
    isDesktopTauri()
      ? invoke<StudioState>("set_snap_enabled", { enabled })
      : webStudioRuntime.setSnapEnabled(enabled),
  setSnapConfig: (thresholdPx: number, angleMagnetDeg: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("set_snap_config", { thresholdPx, angleMagnetDeg })
      : webStudioRuntime.invokeStudioCommand<StudioState>("set_snap_config", { thresholdPx, angleMagnetDeg }),
  setGizmoConfig: (config: GizmoConfig) =>
    isDesktopTauri()
      ? invoke<StudioState>("set_gizmo_config", { config })
      : webStudioRuntime.invokeStudioCommand<StudioState>("set_gizmo_config", { config }),
  setInteractionConfig: (config: InteractionConfig) =>
    isDesktopTauri()
      ? invoke<StudioState>("set_interaction_config", { config })
      : webStudioRuntime.invokeStudioCommand<StudioState>("set_interaction_config", { config }),
  setViewportConfig: (config: Record<string, unknown>) =>
    isDesktopTauri()
      ? invoke<StudioState>("set_viewport_config", { config })
      : webStudioRuntime.invokeStudioCommand<StudioState>("set_viewport_config", { config }),
  importMedia: (
    path: string,
    addToTimeline = false,
    asOverlay = false,
    parentId: string | null = null,
    startTime: number | null = null
  ) =>
    isDesktopTauri()
      ? invoke<StudioState>("import_media", { path, addToTimeline, asOverlay, parentId, startTime })
      : webStudioRuntime.getState(),
  importMediaBytes: (
    name: string,
    bytes: number[],
    addToTimeline = true,
    asOverlay = false,
    parentId: string | null = null,
    startTime: number | null = null
  ) => {
    if (!isDesktopTauri()) {
      const file = new File([new Uint8Array(bytes)], name);
      return webStudioRuntime.importBrowserMedia([file], addToTimeline);
    }
    return invoke<StudioState>("import_media_bytes", {
      name,
      bytes,
      addToTimeline,
      asOverlay,
      parentId,
      startTime,
    });
  },
  addMediaToTimeline: (
    assetId: string,
    asOverlay = false,
    parentId: string | null = null,
    startTime: number | null = null
  ) =>
    isDesktopTauri()
      ? invoke<StudioState>("add_media_to_timeline", { assetId, asOverlay, parentId, startTime })
      : webStudioRuntime.addMediaToTimeline(assetId, asOverlay, parentId, startTime),
  removeMediaAsset: (assetId: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("remove_media_asset", { assetId })
      : webStudioRuntime.removeMediaAsset(assetId),
  exportPng: (path: string) =>
    isDesktopTauri()
      ? invoke<string>("export_png", { path })
      : webStudioRuntime.exportPngToBrowser(path || "evetry-render.png", 1),
  exportWav: (path: string) =>
    isDesktopTauri()
      ? invoke<string>("export_wav", { path })
      : webStudioRuntime.exportWav(path || "evetry-mixdown.wav"),
  exportMp4: (path: string) =>
    isDesktopTauri()
      ? invoke<string>("export_mp4", { path })
      : webStudioRuntime.exportVideo(path || "evetry-output.mp4", {
          format: "mp4",
          quality: "high",
          encoder: "auto",
          include_audio: true,
          audio_bitrate_kbps: 192,
        }),
  exportVideo: (path: string, options: VideoExportOptions) =>
    isDesktopTauri()
      ? invoke<string>("export_video", { path, options })
      : webStudioRuntime.exportVideo(path || `evetry-output.${options.format}`, options),
  exportImage: (path: string, options: ImageExportOptions) =>
    isDesktopTauri()
      ? invoke<string>("export_image", { path, options })
      : webStudioRuntime.exportImage(path || `evetry-render.${options.format}`, options),
  exportImageSequence: (dir: string) =>
    invoke<{ dir: string; frames: number; fps: number }>("export_image_sequence", { dir }),
  updateSceneSettings: (patch: Record<string, unknown>) =>
    isDesktopTauri()
      ? invoke<StudioState>("update_scene_settings", { patch })
      : webStudioRuntime.updateSceneSettings(patch),
  applyTemplate: (templateId: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("apply_template", { templateId })
      : webStudioRuntime.invokeStudioCommand<StudioState>("apply_template", { templateId }),
  saveBrandKit: (kit: BrandKit) =>
    isDesktopTauri()
      ? invoke<BrandKit>("save_brand_kit", { kit })
      : webStudioRuntime.saveBrandKit(kit),
  getSettings: () =>
    isDesktopTauri()
      ? invoke<AppSettings>("get_settings")
      : Promise.resolve(webStudioRuntime.getSettings()),
  saveSettings: (settings: AppSettings) =>
    isDesktopTauri()
      ? invoke<AppSettings>("save_settings", { settings })
      : webStudioRuntime.saveSettings(settings),
  aiFetchModels: async (
    baseUrl: string,
    modelsUrl: string | null,
    apiKey: string,
    customHeaders: string | null = null
  ): Promise<string[]> => {
    if (isDesktopTauri()) {
      return invoke<string[]>("ai_fetch_models", {
        baseUrl,
        modelsUrl,
        apiKey,
        customHeaders,
      });
    }
    const endpoint =
      modelsUrl?.trim() || `${baseUrl.replace(/\/+$/, "")}/models`;
    const headers: Record<string, string> = {};
    if (apiKey.trim()) headers["Authorization"] = `Bearer ${apiKey.trim()}`;
    for (const line of (customHeaders ?? "").split(/\r?\n/)) {
      const idx = line.indexOf(":");
      if (idx > 0) {
        headers[line.slice(0, idx).trim()] = line.slice(idx + 1).trim();
      }
    }
    const res = await fetch(endpoint, { headers });
    if (!res.ok) throw new Error(`Gagal memuat model (${res.status})`);
    const json = (await res.json()) as { data?: Array<{ id?: string }>; models?: Array<{ name?: string; id?: string }> };
    const list: string[] = [];
    if (Array.isArray(json.data)) {
      for (const item of json.data) if (item?.id) list.push(item.id);
    } else if (Array.isArray(json.models)) {
      for (const item of json.models) {
        const id = item?.id ?? item?.name;
        if (id) list.push(id);
      }
    }
    return Array.from(new Set(list)).sort();
  },
  aiTestChat: async (
    baseUrl: string,
    apiKey: string,
    model: string,
    customHeaders: string | null = null
  ): Promise<string> => {
    if (isDesktopTauri()) {
      return invoke<string>("ai_test_chat", {
        baseUrl,
        apiKey,
        model,
        customHeaders,
      });
    }
    const endpoint = `${baseUrl.replace(/\/+$/, "")}/chat/completions`;
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    if (apiKey.trim()) headers["Authorization"] = `Bearer ${apiKey.trim()}`;
    for (const line of (customHeaders ?? "").split(/\r?\n/)) {
      const idx = line.indexOf(":");
      if (idx > 0) {
        headers[line.slice(0, idx).trim()] = line.slice(idx + 1).trim();
      }
    }
    const res = await fetch(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({
        model,
        messages: [{ role: "user", content: "Reply with OK" }],
        max_tokens: 8,
      }),
    });
    if (!res.ok) {
      const txt = await res.text().catch(() => "");
      throw new Error(`Uji koneksi gagal (${res.status}): ${txt.slice(0, 120)}`);
    }
    return `Terhubung ke ${model}`;
  },
  aiTranscribeTimeline: async (
    providerName: string,
    baseUrl: string,
    apiKey: string,
    model: string,
    language: string | null = null,
    customHeaders: string | null = null
  ): Promise<AiTranscribeResult> => {
    if (isDesktopTauri()) {
      return invoke<AiTranscribeResult>("ai_transcribe_timeline", {
        providerName,
        baseUrl,
        apiKey,
        model,
        language,
        customHeaders,
      });
    }
    throw new Error(
      "Transkripsi audio timeline otomatis saat ini tersedia di aplikasi Desktop (Tauri). Di Web, gunakan Impor .SRT/.VTT atau tempel naskah."
    );
  },
  aiAgentChat: async (params: {
    messages: AiAgentMessageInput[];
    baseUrl: string;
    apiKey: string;
    model: string;
    customHeaders?: string;
    httpSpec?: HttpEndpointSpec;
    maxSteps?: number;
    currentState?: StudioState | null;
  }): Promise<AiAgentChatResult> => {
    if (isDesktopTauri()) {
      return invoke<AiAgentChatResult>("ai_agent_chat", {
        messages: params.messages,
        baseUrl: params.baseUrl,
        apiKey: params.apiKey,
        model: params.model,
        customHeaders: params.customHeaders ?? null,
        httpSpec: params.httpSpec ?? null,
        maxSteps: params.maxSteps ?? 8,
      });
    }

    // Web Browser SPA parity: direct OpenAI-compatible tool-calling ReAct loop
    const base = params.baseUrl.trim().replace(/\/+$/, "");
    if (!base) {
      throw new Error("Base URL AI belum dikonfigurasi di Settings > AI.");
    }
    const endpoint = params.httpSpec?.endpoint_path?.trim()
      ? params.httpSpec.endpoint_path.startsWith("http")
        ? params.httpSpec.endpoint_path
        : `${base}/${params.httpSpec.endpoint_path.replace(/^\/+/, "")}`
      : `${base}/chat/completions`;

    const headers: Record<string, string> = {
      "Content-Type": "application/json",
    };
    if (params.apiKey.trim()) {
      headers["Authorization"] = `Bearer ${params.apiKey.trim()}`;
    }
    if (params.customHeaders) {
      for (const line of params.customHeaders.split(/\r?\n/)) {
        const idx = line.indexOf(":");
        if (idx > 0) {
          const k = line.slice(0, idx).trim();
          const v = line.slice(idx + 1).trim();
          if (k && v) headers[k] = v;
        }
      }
    }

    const cur = params.currentState ?? (await ronaBridge.getState());
    const sceneSummary = {
      scene: cur.scene,
      playhead: cur.clock.time,
      selected: cur.selected,
      layers: cur.layers.map((l) => ({
        id: l.id,
        name: l.name,
        kind: l.kind,
        x: l.x,
        y: l.y,
        w: l.w,
        h: l.h,
        rotation: l.rotation,
        opacity: l.opacity,
        start: l.start,
        duration: l.duration,
        text: l.text,
      })),
    };

    const webTools = [
      {
        type: "function",
        function: {
          name: "get_rona_api",
          description: "Inspect available scripting API, scene properties, effects, and easing functions.",
          parameters: { type: "object", properties: {} },
        },
      },
      {
        type: "function",
        function: {
          name: "run_rona_script",
          description: "Execute a JavaScript scene mutation script against the active project with Undo support.",
          parameters: {
            type: "object",
            properties: {
              script: { type: "string", description: "JavaScript source using scene.querySelector, scene.createNode, node.set, node.anim, etc." },
            },
            required: ["script"],
          },
        },
      },
    ];

    const llmMessages: Array<Record<string, unknown>> = [
      {
        role: "system",
        content:
          `You are Evetry Studio AI Copilot. Reply concisely in the user's language (Indonesian or English). ` +
          `Use tools to edit the scene directly. Active project: ${JSON.stringify(sceneSummary)}`,
      },
      ...params.messages.map((m) => ({ role: m.role, content: m.content })),
    ];

    const steps: AiAgentToolStep[] = [];
    let mutated = false;
    let latestState: StudioState = cur;
    let finalReply = "";
    const maxTurns = Math.min(Math.max(params.maxSteps ?? 6, 1), 10);

    for (let turn = 0; turn < maxTurns; turn++) {
      const resp = await fetch(endpoint, {
        method: "POST",
        headers,
        body: JSON.stringify({
          model: params.model,
          messages: llmMessages,
          tools: webTools,
          tool_choice: "auto",
          temperature: 0.2,
        }),
      });
      if (!resp.ok) {
        const errText = (await resp.text()).slice(0, 320);
        throw new Error(`HTTP ${resp.status}: ${errText}`);
      }
      const data = await resp.json();
      const msg = data?.choices?.[0]?.message;
      const toolCalls = Array.isArray(msg?.tool_calls) ? msg.tool_calls : [];

      if (toolCalls.length === 0) {
        finalReply = typeof msg?.content === "string" ? msg.content : "";
        break;
      }

      llmMessages.push({
        role: "assistant",
        content: msg?.content ?? null,
        tool_calls: toolCalls,
      });

      for (const tc of toolCalls) {
        const callId = String(tc.id ?? `call_${turn}_${steps.length}`);
        const fnName = String(tc.function?.name ?? "");
        let fnArgs: Record<string, unknown> = {};
        try {
          fnArgs =
            typeof tc.function?.arguments === "string"
              ? JSON.parse(tc.function.arguments || "{}")
              : (tc.function?.arguments ?? {});
        } catch {
          fnArgs = {};
        }

        const t0 = performance.now();
        let ok = true;
        let output: unknown = {};
        try {
          if (fnName === "get_rona_api") {
            output = await ronaBridge.getScriptCatalog();
          } else if (fnName === "run_rona_script") {
            const scriptSrc = String(fnArgs.script ?? "");
            const baked = await ronaBridge.bakeScript(scriptSrc);
            ok = baked.ok;
            output = {
              ok: baked.ok,
              mutations_applied: baked.mutations_applied,
              logs: baked.logs,
              error: baked.error,
            };
            if (baked.ok && baked.state) {
              mutated = true;
              latestState = baked.state;
            }
          } else {
            ok = false;
            output = { error: `Unknown tool: ${fnName}` };
          }
        } catch (err) {
          ok = false;
          output = { error: String(err) };
        }
        const duration_ms = Math.round(performance.now() - t0);
        steps.push({ id: callId, name: fnName, arguments: fnArgs, output, ok, duration_ms });
        llmMessages.push({
          role: "tool",
          tool_call_id: callId,
          content: JSON.stringify(output),
        });
      }
    }

    if (!finalReply.trim()) {
      finalReply =
        steps.length > 0
          ? `Selesai menjalankan ${steps.length} langkah pada scene.`
          : "Tidak ada respons dari model AI.";
    }

    return {
      reply: finalReply,
      steps,
      mutated,
      model: params.model,
      state: latestState,
    };
  },
  runAiCommand: (prompt: string) =>
    isDesktopTauri()
      ? invoke<{ message: string; state: StudioState }>("run_ai_command", { prompt })
      : webStudioRuntime.invokeStudioCommand<{ message: string; state: StudioState }>("run_ai_command", { prompt }),
  undo: () => (isDesktopTauri() ? invoke<StudioState>("undo") : webStudioRuntime.undo()),
  redo: () => (isDesktopTauri() ? invoke<StudioState>("redo") : webStudioRuntime.redo()),
  addPage: (opts?: { name?: string | null; width?: number | null; height?: number | null; duplicateCurrent?: boolean }) =>
    isDesktopTauri()
      ? invoke<StudioState>("add_page", {
          name: opts?.name ?? null,
          width: opts?.width ?? null,
          height: opts?.height ?? null,
          duplicateCurrent: opts?.duplicateCurrent ?? false,
        })
      : webStudioRuntime.invokeStudioCommand<StudioState>("add_page", {
          name: opts?.name ?? null,
          width: opts?.width ?? null,
          height: opts?.height ?? null,
          duplicateCurrent: opts?.duplicateCurrent ?? false,
        }),
  selectPage: (index: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("select_page", { index })
      : webStudioRuntime.invokeStudioCommand<StudioState>("select_page", { index }),
  duplicatePage: (index: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("duplicate_page", { index })
      : webStudioRuntime.invokeStudioCommand<StudioState>("duplicate_page", { index }),
  deletePage: (index: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("delete_page", { index })
      : webStudioRuntime.invokeStudioCommand<StudioState>("delete_page", { index }),
  renamePage: (index: number, name: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("rename_page", { index, name })
      : webStudioRuntime.invokeStudioCommand<StudioState>("rename_page", { index, name }),
  movePage: (from: number, to: number) =>
    isDesktopTauri()
      ? invoke<StudioState>("move_page", { from, to })
      : webStudioRuntime.invokeStudioCommand<StudioState>("move_page", { from, to }),
  createMotionTrack: (sourceNodeId: string, mode: string, name?: string | null) =>
    isDesktopTauri()
      ? invoke<StudioState>("create_motion_track", { sourceNodeId, mode, name: name ?? null })
      : webStudioRuntime.invokeStudioCommand<StudioState>("create_motion_track", { sourceNodeId, mode, name: name ?? null }),
  renameMotionTrack: (trackId: string, name: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("rename_motion_track", { trackId, name })
      : webStudioRuntime.invokeStudioCommand<StudioState>("rename_motion_track", { trackId, name }),
  updateMotionTrackQuad: (trackId: string, quad: { tl: [number, number]; tr: [number, number]; br: [number, number]; bl: [number, number] }, referenceTime?: number | null) =>
    isDesktopTauri()
      ? invoke<StudioState>("update_motion_track_quad", { trackId, quad, referenceTime: referenceTime ?? null })
      : webStudioRuntime.invokeStudioCommand<StudioState>("update_motion_track_quad", { trackId, quad, referenceTime: referenceTime ?? null }),
  deleteMotionTrack: (trackId: string) =>
    isDesktopTauri()
      ? invoke<StudioState>("delete_motion_track", { trackId })
      : webStudioRuntime.invokeStudioCommand<StudioState>("delete_motion_track", { trackId }),
  applyMotionTrack: (trackId: string, targetNodeId: string, applyMode: "transform" | "corner_pin", includeScale: boolean, includeRotation: boolean) =>
    isDesktopTauri()
      ? invoke<StudioState>("apply_motion_track", { trackId, targetNodeId, applyMode, includeScale, includeRotation })
      : webStudioRuntime.invokeStudioCommand<StudioState>("apply_motion_track", { trackId, targetNodeId, applyMode, includeScale, includeRotation }),
  runMotionTrack: (trackId: string, direction: "forward" | "backward") =>
    isDesktopTauri()
      ? invoke<StudioState>("run_motion_track", { trackId, direction })
      : Promise.reject(new Error("Frame-sequence motion tracking is currently available on Desktop")),
  saveProject: (path: string | null) =>
    isDesktopTauri()
      ? invoke<StudioState>("save_project", { path })
      : webStudioRuntime.saveProjectToBrowser(),
  openProject: (path: string, expectedMode?: string | null) =>
    isDesktopTauri()
      ? invoke<StudioState>("open_project", { path, expectedMode: expectedMode ?? null })
      : webStudioRuntime.pickAndOpenProject(),
  resetDemo: () =>
    isDesktopTauri()
      ? invoke<StudioState>("reset_demo_scene")
      : webStudioRuntime.resetDemo(),
  listSystemFonts: () =>
    isDesktopTauri()
      ? invoke<string[]>("list_system_fonts")
      : webStudioRuntime.invokeStudioCommand<string[]>("list_system_fonts", undefined, () => ["Inter", "Outfit", "Space Grotesk", "JetBrains Mono", "Georgia"]),
  listFontWeights: (family: string) =>
    isDesktopTauri()
      ? invoke<number[]>("list_font_weights", { family })
      : webStudioRuntime.invokeStudioCommand<number[]>("list_font_weights", { family }, () => [300, 400, 500, 600, 700, 800, 900]),
  registerFontBytes: (bytes: number[]) =>
    isDesktopTauri()
      ? invoke<void>("register_font_bytes", { bytes })
      : webStudioRuntime.invokeStudioCommand<void>("register_font_bytes", { bytes }, () => undefined),
  getScriptCatalog(forceRefresh = false): Promise<ScriptCatalog> {
    if (!cachedScriptCatalogPromise || forceRefresh) {
      cachedScriptCatalogPromise = (
        isDesktopTauri()
          ? invoke<ScriptCatalog>("get_script_catalog")
          : webStudioRuntime.invokeStudioCommand<ScriptCatalog>(
              "get_script_catalog",
              {},
              () => FALLBACK_SCRIPT_CATALOG
            )
      ).catch(() => FALLBACK_SCRIPT_CATALOG);
    }
    return cachedScriptCatalogPromise;
  },
  validateScript(source: string): Promise<ScriptValidationResult> {
    if (isDesktopTauri()) {
      return invoke<ScriptValidationResult>("validate_script", { source });
    }
    return webStudioRuntime.invokeStudioCommand<ScriptValidationResult>(
      "validate_script",
      { source },
      () => ({ ok: true })
    );
  },
  runScript(source: string, time?: number): Promise<ScriptRunResult> {
    if (isDesktopTauri()) {
      return invoke<ScriptRunResult>("run_script", { source, time: time ?? null });
    }
    return webStudioRuntime.invokeStudioCommand<ScriptRunResult>(
      "run_script",
      { source, time: time ?? null },
      () => ({
        ok: false,
        error: "Script runtime is not available in preview mode.",
        logs: [],
        overrides: {},
        mutations_applied: 0,
      })
    );
  },
  bakeScript(source: string, time?: number): Promise<ScriptRunResult> {
    if (isDesktopTauri()) {
      return invoke<ScriptRunResult>("bake_script", { source, time: time ?? null });
    }
    return webStudioRuntime.invokeStudioCommand<ScriptRunResult>(
      "bake_script",
      { source, time: time ?? null },
      () => ({
        ok: false,
        error: "Script runtime is not available in preview mode.",
        logs: [],
        overrides: {},
        mutations_applied: 0,
      })
    );
  },
  pumpAudio: () => (isDesktopTauri() ? invoke<number>("pump_audio") : Promise.resolve(0)),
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
    if (!isDesktopTauri()) {
      return webStudioRuntime.onExportProgress(handler);
    }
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
  onProjectIoProgress(handler: (progress: ProjectIoProgress) => void): () => void {
    if (!isDesktopTauri()) {
      return () => {};
    }
    const listen = getTauri()?.event?.listen;
    if (!listen) return () => {};
    let unlisten: (() => void) | undefined;
    void listen<ProjectIoProgress>("project-io-progress", (ev) => {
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
