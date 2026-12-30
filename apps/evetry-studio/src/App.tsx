import { collectOfflineBuiltinPackages } from "./packages/loader";
import { hydrateInstalledPackages } from "./lib/package-registry";
import { useCallback, useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Icon,
  AdjustIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CircleIcon,
  ExportIcon,
  FolderOpenIcon,
  HomeIcon,
  ImageIcon,
  PauseIcon,
  PlayIcon,
  RedoIcon,
  SaveIcon,
  SnapIcon,
  SquareIcon,
  TextIcon,
  UndoIcon,
} from "@/components/icons";
import { ContextualToolsPopup, EditorToolbar, type CanvasToolMode } from "@/components/EditorToolbar";
import { ExportPanel } from "@/components/ExportPanel";
import { InspectorPanel } from "@/components/InspectorPanel";
import { LauncherView } from "@/components/LauncherView";
import { LeftSidebar } from "@/features/sidebar/LeftSidebar";
import { SceneSettingsDialog } from "@/components/SceneSettingsDialog";
import { SettingsModal, type SettingsPanelTab } from "@/components/SettingsModal";
import { AiCopilotDrawer } from "@/features/ai/AiCopilotDrawer";
import { WasmBootOverlay } from "@/components/WasmBootOverlay";
import { playbackClockStore } from "@/lib/playback-clock";
import { TimelineDock } from "@/components/TimelineDock";
import { Button } from "@/components/ui/button";
import { ViewportStage } from "@/components/ViewportStage";
import { useIsMobile } from "@/hooks/use-is-mobile";
import { isEditableEvent } from "@/lib/editable-target";
import {
  REEL_TRACK_AUDIO,
  REEL_TRACK_OVERLAY,
  REEL_TRACK_VIDEO,
  REEL_Z_AUDIO,
  REEL_Z_VIDEO,
  type ReelTrackRole,
  canAssignTrackRole,
  canDropNode,
  computeCanvasContainRect,
  computeRootInsertIndexForRole,
  computeVideoTrackTail,
  nextTopZForTrackRole,
  indexLayerTree,
  isLegacyTrackGroup,
  partitionReelLayers,
  resolveDefaultTrackRole,
} from "@/lib/reel-tracks";
import { ronaBridge } from "@/lib/rona-bridge";
import {
  findLayerById,
  type AppSettings,
  type ExportProgress,
  type ImageExportOptions,
  type MediaImportProgress,
  type ProjectIoProgress,
  type VideoExportOptions,
  type StudioState,
  type ViewportInput,
} from "@/lib/rona-types";

function fmtTimecode(sec: number): string {
  const s = Math.max(0, Number.isFinite(sec) ? sec : 0);
  const mins = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(mins).padStart(2, "0")}:${rem.toFixed(2).padStart(5, "0")}`;
}

const DEFAULT_SETTINGS: AppSettings = {
  default_mode: "forma",
  snap_threshold_px: 5.5,
  angle_magnet_deg: 3.5,
  gizmo: {
    show_selection_box: true,
    show_hover_outline: true,
    show_member_outlines: true,
    show_corner_handles: true,
    show_edge_handles: true,
    show_rotate_handle: true,
    show_pivot_handle: true,
    show_hud: true,
    show_guides: true,
    rotate_placement: "top",
    lock_aspect_ratio: false,
    handle_hit_radius_px: 12,
    rotate_stem_px: 30,
  },
  interaction: {
    read_only: false,
    allow_select: true,
    allow_multiselect: true,
    allow_marquee: true,
    allow_move: true,
    allow_resize: true,
    allow_rotate: true,
    allow_pivot: true,
    require_modifier_for_pivot: true,
    allow_pan: true,
    allow_zoom: true,
    allow_double_click_scope: true,
    text_resize_behavior: "hybrid",
  },
  keymap: {
    additive_select: "shift",
    constrain: "shift",
    from_center: "alt",
    bypass_snap: "ctrl",
    edit_pivot: "alt",
    pan_button: "middle",
  },
};

function LiveTimecode({
  fallbackTime,
  format,
}: {
  fallbackTime: number;
  format: (t: number) => string;
}) {
  const spanRef = useRef<HTMLSpanElement | null>(null);
  useEffect(() => {
    if (spanRef.current && !playbackClockStore.get().isPlaying) {
      spanRef.current.textContent = format(fallbackTime);
    }
  }, [fallbackTime, format]);
  useEffect(() => {
    return playbackClockStore.subscribe((live) => {
      if (spanRef.current) {
        spanRef.current.textContent = format(live.time);
      }
    });
  }, [format]);
  return (
    <span ref={spanRef} className="font-semibold text-zinc-100">
      {format(fallbackTime)}
    </span>
  );
}

export default function App() {
  const [state, setState] = useState<StudioState | null>(null);
  const [status, setStatus] = useState("Ready");
  const [nativeGpu, setNativeGpu] = useState(false);
  const [mode, setMode] = useState<"launcher" | "forma" | "reel">("launcher");
  const [sceneOpen, setSceneOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsPanelTab>("ai");
  const [aiOpen, setAiOpen] = useState(false);
  const [exportPanelOpen, setExportPanelOpen] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [exportProgress, setExportProgress] = useState<ExportProgress | null>(null);
  const [projectIoProgress, setProjectIoProgress] = useState<ProjectIoProgress | null>(null);
  const [pendingImports, setPendingImports] = useState<MediaImportProgress[]>([]);
  const [exportMessage, setExportMessage] = useState("");
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [activeCompoundId, setActiveCompoundId] = useState<string | null>(null);
  const [curveMode, setCurveMode] = useState(false);
  const [activeTrackId, setActiveTrackId] = useState<string | null>(null);
  const [isTracking, setIsTracking] = useState(false);
  const [toolMode, setToolMode] = useState<CanvasToolMode>("select");
  const [transitionBoundary, setTransitionBoundary] = useState<{
    clipAId: string;
    clipBId: string;
    cutTime: number;
  } | null>(null);

  // Sequence counter global: hanya buang response yang benar-benar lebih lama dari yang sudah diterapkan
  const stateSeqRef = useRef(0);
  const lastAppliedSeqRef = useRef(0);
  const latestStateRef = useRef<StudioState | null>(null);
  latestStateRef.current = state;
  const mergeHotState = useCallback((incoming: StudioState): StudioState => {
    const raw = incoming as StudioState & { partial?: boolean };
    if (!raw.partial) return incoming;
    const prev = latestStateRef.current;
    if (!prev) return incoming;
    const delta = { ...raw };
    delete delta.partial;
    return { ...prev, ...delta } as StudioState;
  }, []);
  const applyState = useCallback((seq: number, next: StudioState) => {
    if (seq >= lastAppliedSeqRef.current) {
      lastAppliedSeqRef.current = seq;
      const resolved = mergeHotState(next);
      latestStateRef.current = resolved;
      setState(resolved);
    }
  }, [mergeHotState]);

  const runAction = useCallback(async (label: string, fn: () => Promise<StudioState>) => {
    const seq = ++stateSeqRef.current;
    try {
      const next = await fn();
      applyState(seq, next);
      setStatus(label);
    } catch (err) {
      setStatus(String(err));
    }
  }, [applyState]);

  const inferProjectMode = useCallback((next: StudioState, fallbackMode?: "forma" | "reel"): "forma" | "reel" => {
    const explicit = (next.project_mode ?? "").trim().toLowerCase();
    if (explicit === "forma" || explicit === "reel") return explicit;
    if (fallbackMode) return fallbackMode;
    const hasReelLayers = next.layers.some((l) => {
      const k = l.kind.toLowerCase();
      const r = (l.role ?? "").toLowerCase();
      return k === "video" || k === "audio" || r === "video" || r === "audio" || r === "subtitle";
    });
    if (hasReelLayers) return "reel";
    const hasReelMedia = (next.media ?? []).some((m) => {
      const k = m.kind.toLowerCase();
      return k.includes("video") || k.includes("audio");
    });
    return hasReelMedia ? "reel" : "forma";
  }, []);

  const handleOpenProjectPath = useCallback(
    async (path: string, switchModeFromProject: boolean, hintedMode?: "forma" | "reel") => {
      const seq = ++stateSeqRef.current;
      const expectedMode =
        !switchModeFromProject && (mode === "forma" || mode === "reel") ? mode : null;
      try {
        const next = await ronaBridge.openProject(path, expectedMode);
        applyState(seq, next);
        setActiveCompoundId(null);
        setTransitionBoundary(null);
        setStatus(`Opened: ${path}`);
        if (switchModeFromProject) {
          setMode(inferProjectMode(next, hintedMode));
        }
      } catch (err) {
        setStatus(`Failed to open project: ${String(err)}`);
      }
    },
    [applyState, inferProjectMode, mode]
  );

  // Sistem track Reel berbasis `node.role` + `node.frame.z` (tanpa 3 Group pembungkus palsu).
  const handleAddNode = useCallback(
    async (kind: string, name?: string | null, label?: string) => {
      const role = mode === "reel" ? resolveDefaultTrackRole(kind, false) : null;
      await runAction(label ?? `Added ${kind}`, async () => {
        let next = await ronaBridge.addNode(kind, name ?? null, null, role, true);
        if (mode === "reel" && role && next.selected?.[0]) {
          const addedId = next.selected[0];
          next = await ronaBridge.updateNode(addedId, { z: nextTopZForTrackRole(next.layers, role, addedId) });
        }
        return next;
      });
    },
    [mode, runAction]
  );

  const handleAddMediaToTimeline = useCallback(
    async (assetId: string, asOverlay: boolean) => {
      const asset = state?.media?.find((m) => m.id === assetId);
      const kind = asset?.kind ?? "image";
      const layers = state?.layers ?? [];
      const role = mode === "reel" ? resolveDefaultTrackRole(kind, asOverlay) : null;
      const isMainVideo = mode === "reel" && role === REEL_TRACK_VIDEO;
      const videoClips = isMainVideo ? partitionReelLayers(layers).video : [];
      const startTime = isMainVideo
        ? computeVideoTrackTail(videoClips, asset?.duration_secs ?? 5.0)
        : null;
      await runAction(
        asOverlay ? "Added as overlay" : "Added to timeline",
        async () => {
          let next = await ronaBridge.addMediaToTimeline(assetId, asOverlay, null, startTime);
          if (mode === "reel" && role && next.selected?.[0]) {
            const addedId = next.selected[0];
            const fitPatch = isMainVideo
              ? computeCanvasContainRect(
                  next.scene.width,
                  next.scene.height,
                  asset?.width,
                  asset?.height
                )
              : {};
            next = await ronaBridge.updateNode(addedId, {
              role,
              z: nextTopZForTrackRole(next.layers, role, addedId),
              ...fitPatch,
            });
            const insertIdx = computeRootInsertIndexForRole(next.layers, role, addedId);
            next = await ronaBridge.moveNode(addedId, null, insertIdx);
          }
          if (isMainVideo) {
            next = await ronaBridge.compactChildren(null);
          }
          return next;
        }
      );
    },
    [mode, state?.layers, state?.media, runAction]
  );

  const handleChangeTrackRole = useCallback(
    async (id: string, targetRole: ReelTrackRole) => {
      const layers = state?.layers ?? [];
      const indexMap = indexLayerTree(layers);
      const entry = indexMap.get(id);
      if (!entry || !canAssignTrackRole(entry.layer, targetRole)) {
        setStatus("Layer cannot be moved to that track");
        return;
      }
      const touchesVideo =
        entry.trackRole === REEL_TRACK_VIDEO || targetRole === REEL_TRACK_VIDEO;
      await runAction("Track & Z-order updated", async () => {
        const mediaAsset =
          targetRole === REEL_TRACK_VIDEO && entry.layer.asset_id
            ? state?.media?.find((m) => m.id === entry.layer.asset_id)
            : undefined;
        const fitPatch =
          targetRole === REEL_TRACK_VIDEO && state
            ? computeCanvasContainRect(
                state.scene.width,
                state.scene.height,
                mediaAsset?.width ?? entry.layer.w,
                mediaAsset?.height ?? entry.layer.h
              )
            : {};
        let next = await ronaBridge.updateNode(id, {
          role: targetRole,
          z: nextTopZForTrackRole(layers, targetRole, id),
          ...fitPatch,
        });
        const insertIdx = computeRootInsertIndexForRole(next.layers, targetRole, id);
        next = await ronaBridge.moveNode(id, null, insertIdx);
        if (touchesVideo) {
          next = await ronaBridge.compactChildren(null);
        }
        return next;
      });
    },
    [state?.layers, runAction]
  );

  const handleMoveNode = useCallback(
    async (
      id: string,
      targetParentId: string | null,
      targetIndex?: number | null,
      targetZ?: number,
      zUpdates?: Array<{ id: string; z: number }>,
      targetRole?: ReelTrackRole
    ) => {
      const layers = state?.layers ?? [];
      const indexMap = indexLayerTree(layers);
      const entry = indexMap.get(id);
      if (mode === "reel") {
        if (!entry || !canDropNode(entry.layer, targetParentId, true, indexMap)) {
          setStatus("Layer cannot be moved to that location");
          return;
        }
      }
      const touchesVideoTrack =
        mode === "reel" &&
        (entry?.trackRole === REEL_TRACK_VIDEO || targetRole === REEL_TRACK_VIDEO);
      await runAction("Layer moved", async () => {
        let next = await ronaBridge.moveNode(id, targetParentId, targetIndex ?? null);
        if (mode === "reel" && targetParentId === null && targetRole && entry?.layer.role !== targetRole) {
          next = await ronaBridge.updateNode(id, { role: targetRole });
        }
        if (targetParentId !== null) {
          // Reset frame.z ke 0 saat masuk menjadi child agar Z relatif terhadap parent bersih
          if (entry && entry.layer.z !== 0) {
            next = await ronaBridge.updateNode(id, { z: 0 });
          }
        } else if (zUpdates && zUpdates.length > 0) {
          for (const u of zUpdates) {
            const cur = indexMap.get(u.id)?.layer;
            if (!cur || cur.z !== u.z) {
              next = await ronaBridge.updateNode(u.id, { z: u.z });
            }
          }
        } else {
          const resolvedZ =
            typeof targetZ === "number" && Number.isFinite(targetZ)
              ? targetZ
              : mode === "reel" && targetRole === REEL_TRACK_VIDEO
                ? REEL_Z_VIDEO
                : mode === "reel" && targetRole === REEL_TRACK_AUDIO
                  ? REEL_Z_AUDIO
                  : mode === "reel" && targetRole === REEL_TRACK_OVERLAY
                    ? nextTopZForTrackRole(layers, REEL_TRACK_OVERLAY, id)
                    : undefined;
          if (typeof resolvedZ === "number" && entry?.layer.z !== resolvedZ) {
            next = await ronaBridge.updateNode(id, { z: resolvedZ });
          }
        }
        if (touchesVideoTrack) {
          next = await ronaBridge.compactChildren(null);
        }
        return next;
      });
    },
    [mode, state?.layers, runAction]
  );

  const handleDeleteSelected = useCallback(async () => {
    const layers = state?.layers ?? [];
    const selected = state?.selected ?? [];
    if (selected.length === 0) return;
    const indexMap = indexLayerTree(layers);
    const touchesVideo =
      mode === "reel" &&
      selected.some((id) => indexMap.get(id)?.trackRole === REEL_TRACK_VIDEO);
    await runAction("Deleted", async () => {
      let next = await ronaBridge.deleteSelected();
      if (touchesVideo) {
        next = await ronaBridge.compactChildren(null);
      }
      return next;
    });
  }, [mode, state?.layers, state?.selected, runAction]);

  const handleRemoveNodeById = useCallback(
    async (nodeId: string) => {
      const layers = state?.layers ?? [];
      const indexMap = indexLayerTree(layers);
      const entry = indexMap.get(nodeId);
      const touchesVideo = mode === "reel" && entry?.trackRole === REEL_TRACK_VIDEO;
      await runAction("Removed node", async () => {
        let next = await ronaBridge.removeNodeById(nodeId);
        if (touchesVideo) {
          next = await ronaBridge.compactChildren(null);
        }
        return next;
      });
    },
    [mode, state?.layers, runAction]
  );

  const handleDuplicateSelected = useCallback(async () => {
    const selected = state?.selected ?? [];
    if (selected.length === 0) return;
    await runAction("Duplicated", () => ronaBridge.duplicateSelected());
  }, [state?.selected, runAction]);

  const handleSplitSelected = useCallback(async () => {
    const selected = state?.selected ?? [];
    if (selected.length !== 1) return;
    await runAction("Split clip", () => ronaBridge.splitNodeAtPlayhead(selected[0]));
  }, [state?.selected, runAction]);

  useEffect(() => {
    let active = true;
    void ronaBridge
      .getViewportBackend()
      .then((info) => {
        if (!active) return;
        setNativeGpu(Boolean(info.native_gpu));
      })
      .catch(() => {
        if (active) setNativeGpu(false);
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    const showNativeHole = nativeGpu && mode !== "launcher";
    document.documentElement.classList.toggle("native-gpu-viewport", showNativeHole);
    if (nativeGpu && mode === "launcher") {
      void ronaBridge.setViewportSurfaceLayout(0, 0, 0, 0, window.devicePixelRatio || 1, false).catch(() => {});
    }
    return () => {
      document.documentElement.classList.remove("native-gpu-viewport");
    };
  }, [nativeGpu, mode]);

  const switchEditorMode = useCallback(
    async (nextMode: "forma" | "reel") => {
      setMode(nextMode);
      setExportPanelOpen(false);
      setActiveCompoundId(null);
      if (!ronaBridge.isAvailable()) return;
      await runAction(nextMode === "reel" ? "Editor Reel" : "Editor Forma", () =>
        ronaBridge.setActiveEditor(nextMode)
      );
    },
    [runAction]
  );

  const handleExportVideo = useCallback(
    async (options: VideoExportOptions) => {
      if (exporting) return;
      const ext = options.format;
      const baseName = (state?.scene.name || "output").replace(/[^a-zA-Z0-9_-]+/g, "_");
      const targetPath = await ronaBridge.pickExportFile(ext, `${baseName}.${ext}`);
      if (!targetPath) return;
      setExporting(true);
      setExportMessage("");
      setExportProgress({
        current: 0,
        total: 0,
        percent: 0,
        fps: 0,
        stage: `Preparing ${ext.toUpperCase()} export...`,
        encoder: null,
      });
      setStatus(`Exporting ${ext.toUpperCase()}...`);
      try {
        const res = await ronaBridge.exportVideo(targetPath, options);
        setExportMessage(`Done: ${res}`);
        setStatus(`Export complete: ${res}`);
      } catch (err) {
        const msg = `Export failed: ${err}`;
        setExportMessage(msg);
        setStatus(msg);
      } finally {
        setExporting(false);
      }
    },
    [exporting, state?.scene.name]
  );

  const handleExportImage = useCallback(
    async (options: ImageExportOptions) => {
      if (exporting) return;
      const ext = options.format === "jpeg" ? "jpg" : options.format;
      const baseName = (state?.scene.name || "design").replace(/[^a-zA-Z0-9_-]+/g, "_");
      const targetPath = await ronaBridge.pickExportFile(ext, `${baseName}.${ext}`);
      if (!targetPath) return;
      setExporting(true);
      setExportMessage("");
      setStatus(`Exporting ${options.format.toUpperCase()}...`);
      try {
        const res = await ronaBridge.exportImage(targetPath, options);
        setExportMessage(`Saved: ${res}`);
        setStatus(`Exported ${options.format.toUpperCase()}: ${res}`);
      } catch (err) {
        const msg = `Export failed: ${err}`;
        setExportMessage(msg);
        setStatus(msg);
      } finally {
        setExporting(false);
      }
    },
    [exporting, state?.scene.name]
  );

  const handleInput = useCallback(async (
    input: ViewportInput,
    opts?: {
      skipReactState?: boolean;
      includeLayers?: boolean;
      presentScale?: number;
      deferRerender?: boolean;
      forceRerender?: boolean;
      onPresented?: (presented: boolean) => void;
    }
  ): Promise<StudioState | null> => {
    if (!ronaBridge.isAvailable()) return null;
    const seq = ++stateSeqRef.current;
    try {
      const res =
        opts?.presentScale !== undefined
          ? await ronaBridge.sendInputAndPresent(input, {
              includeLayers: opts.includeLayers,
              scale: opts.presentScale,
              force: opts.forceRerender,
              deferRerender: opts.deferRerender,
            })
          : await ronaBridge.sendInput(input, opts?.includeLayers);
      if ("presented" in res && typeof res.presented === "boolean") {
        opts?.onPresented?.(res.presented);
      }
      const merged = mergeHotState(res.state);
      latestStateRef.current = merged;
      // Hot-path dari ViewportStage (pointer_move, zoom_at, pan) dirender frame-locked langsung
      // tanpa memicu re-render penuh React tree; pemanggil luar (mis. tombol zoom toolbar) tetap sinkron.
      if (!opts?.skipReactState && input.type !== "pointer_move") {
        applyState(seq, merged);
      }
      return merged;
    } catch (err) {
      setStatus(String(err));
      return null;
    }
  }, [applyState, mergeHotState]);

  // Coalescing single-flight untuk updateNode cepat (slider opacity, color picker, efek, volume)
  const nodePatchInFlightRef = useRef(false);
  const nodePatchQueueRef = useRef<Map<string, Record<string, unknown>>>(new Map());
  const nodePatchWaitersRef = useRef<Array<() => void>>([]);

  const flushNodePatches = useCallback(async () => {
    if (nodePatchInFlightRef.current) return;
    nodePatchInFlightRef.current = true;
    try {
      while (nodePatchQueueRef.current.size > 0) {
        const entries = Array.from(nodePatchQueueRef.current.entries());
        nodePatchQueueRef.current.clear();
        for (const [id, patch] of entries) {
          const seq = ++stateSeqRef.current;
          try {
            const next = await ronaBridge.updateNode(id, patch);
            applyState(seq, next);
          } catch (err) {
            setStatus(String(err));
          }
        }
      }
    } finally {
      nodePatchInFlightRef.current = false;
      const waiters = nodePatchWaitersRef.current.splice(0);
      for (const resolve of waiters) resolve();
    }
  }, [applyState]);

  const handleUpdateNode = useCallback(
    (id: string, patch: Record<string, unknown>): Promise<void> => {
      if (!ronaBridge.isAvailable()) return Promise.resolve();
      const prev = nodePatchQueueRef.current.get(id);
      if (prev) {
        const merged: Record<string, unknown> = { ...prev, ...patch };
        if (
          prev.effect_params &&
          patch.effect_params &&
          typeof prev.effect_params === "object" &&
          typeof patch.effect_params === "object"
        ) {
          merged.effect_params = {
            ...(prev.effect_params as Record<string, unknown>),
            ...(patch.effect_params as Record<string, unknown>),
          };
        }
        nodePatchQueueRef.current.set(id, merged);
      } else {
        nodePatchQueueRef.current.set(id, { ...patch });
      }
      return new Promise<void>((resolve) => {
        nodePatchWaitersRef.current.push(resolve);
        void flushNodePatches();
      });
    },
    [flushNodePatches]
  );

  // Pastikan activeCompoundId selalu valid jika grup dihapus atau dibongkar
  useEffect(() => {
    if (!activeCompoundId || !state) return;
    const exists = state.layers.some(
      (l) => l.id === activeCompoundId && l.kind === "group" && (l.child_count > 0 || (l.children?.length ?? 0) > 0)
    );
    if (!exists) setActiveCompoundId(null);
  }, [activeCompoundId, state]);

  useEffect(() => {
    if (!ronaBridge.isAvailable()) {
      setStatus("Preview Mode (Tauri IPC not connected)");
      return;
    }
    void runAction("Ready", async () => {
      const offlinePackages = collectOfflineBuiltinPackages();
      let latest: StudioState | null = null;
      if (offlinePackages.length > 0) {
        latest = await ronaBridge.registerPackageFiles(offlinePackages);
      }
      const hydrated = await hydrateInstalledPackages();
      return hydrated ?? latest ?? ronaBridge.getState();
    });
    void ronaBridge.getSettings().then((s) => {
      if (s?.keymap) {
        setSettings({
          ...DEFAULT_SETTINGS,
          ...s,
          gizmo: { ...DEFAULT_SETTINGS.gizmo!, ...(s.gizmo ?? {}) },
          keymap: { ...DEFAULT_SETTINGS.keymap, ...s.keymap },
        });
      }
    }).catch(() => {});
    const unsubDrop = ronaBridge.onDropFiles((paths) => {
      for (const fp of paths) {
        void ronaBridge
          .importMedia(fp, false, false)
          .then((next) => {
            const seq = ++stateSeqRef.current;
            applyState(seq, next);
            setStatus(`Imported: ${fp.split(/[\\/]/).pop()}`);
          })
          .catch((err) => setStatus(`Import failed: ${err}`));
      }
    });
    const unsubMediaProgress = ronaBridge.onMediaImportProgress((ev) => {
      setPendingImports((prev) => {
        const idx = prev.findIndex((item) => item.job_id === ev.job_id);
        if (ev.done && !ev.error) {
          return prev.filter((item) => item.job_id !== ev.job_id);
        }
        if (idx >= 0) {
          const next = [...prev];
          next[idx] = ev;
          return next;
        }
        return [ev, ...prev];
      });
      if (ev.done && ev.error) {
        window.setTimeout(() => {
          setPendingImports((prev) => prev.filter((item) => item.job_id !== ev.job_id));
        }, 4500);
      }
      if (!ev.done) {
        setStatus(`${ev.stage} ${ev.name} (${ev.percent}%)`);
      }
    });
    const unsubProgress = ronaBridge.onExportProgress((p) => {
      setExportProgress(p);
      const fpsLabel = p.fps && p.fps > 0 ? ` • ${p.fps.toFixed(1)} fps` : "";
      const frameLabel = p.total > 0 ? ` ${p.current}/${p.total} frames` : "";
      setStatus(`${p.stage}${frameLabel} (${p.percent}%)${fpsLabel}`);
    });
    const unsubProjectIo = ronaBridge.onProjectIoProgress((p) => {
      setProjectIoProgress(p);
      setStatus(`${p.stage} (${p.percent}%)`);
      if (p.done) {
        window.setTimeout(() => {
          setProjectIoProgress((cur) => (cur === p ? null : cur));
        }, p.error ? 3500 : 700);
      }
    });
    return () => {
      unsubDrop();
      unsubMediaProgress();
      unsubProgress();
      unsubProjectIo();
    };
  }, [runAction]);

  const handleImportMedia = useCallback(
    async (options?: { addToTimeline?: boolean; asOverlay?: boolean }) => {
      try {
        const paths = await ronaBridge.pickOpenMedia();
        if (!ronaBridge.isNativeDesktop()) {
          if (paths.length > 0) {
            const next = await ronaBridge.getState();
            const seq = ++stateSeqRef.current;
            applyState(seq, next);
            setStatus(`Imported: ${paths.join(", ")}`);
          }
          return;
        }
        const addToTimeline = options?.addToTimeline ?? false;
        const asOverlay = options?.asOverlay ?? false;
        for (const fp of paths) {
          void ronaBridge
            .importMedia(fp, addToTimeline, asOverlay)
            .then(async (importedState) => {
              let next = importedState;
              if (addToTimeline && mode === "reel" && next.selected?.[0]) {
                const addedId = next.selected[0];
                const addedLayer = findLayerById(next.layers, addedId);
                const kind = addedLayer?.kind ?? "video";
                const role = resolveDefaultTrackRole(kind, asOverlay);
                const isMainVideo = role === REEL_TRACK_VIDEO;
                const asset = addedLayer?.asset_id
                  ? next.media?.find((m) => m.id === addedLayer.asset_id)
                  : undefined;
                const fitPatch = isMainVideo
                  ? computeCanvasContainRect(
                      next.scene.width,
                      next.scene.height,
                      asset?.width ?? addedLayer?.w,
                      asset?.height ?? addedLayer?.h
                    )
                  : {};
                next = await ronaBridge.updateNode(addedId, {
                  role,
                  z: nextTopZForTrackRole(next.layers, role, addedId),
                  ...fitPatch,
                });
                const insertIdx = computeRootInsertIndexForRole(next.layers, role, addedId);
                next = await ronaBridge.moveNode(addedId, null, insertIdx);
                if (isMainVideo) {
                  next = await ronaBridge.compactChildren(null);
                }
              }
              const seq = ++stateSeqRef.current;
              applyState(seq, next);
              setStatus(`Imported: ${fp.split(/[\\/]/).pop()}`);
            })
            .catch((err) => setStatus(`Import failed: ${err}`));
        }
      } catch (err) {
        setStatus(`Import error: ${err}`);
      }
    },
    [applyState, mode]
  );

  const handlePasteMedia = useCallback(
    async (options?: { asOverlay?: boolean }) => {
      if (!ronaBridge.isAvailable()) return;
      try {
        if (!navigator.clipboard?.read) {
          setStatus("Press Ctrl+V to paste an image from clipboard");
          return;
        }
        const clipItems = await navigator.clipboard.read();
        for (const item of clipItems) {
          const imgType = item.types.find((t) => t.startsWith("image/"));
          if (!imgType) continue;
          const blob = await item.getType(imgType);
          const buf = new Uint8Array(await blob.arrayBuffer());
          const ext = imgType.split("/")[1] || "png";
          const asOverlay = options?.asOverlay ?? false;
          const layers = state?.layers ?? [];
          const role = mode === "reel" ? resolveDefaultTrackRole("image", asOverlay) : null;
          const isMainVideo = mode === "reel" && role === REEL_TRACK_VIDEO;
          const startTime = isMainVideo
            ? computeVideoTrackTail(partitionReelLayers(layers).video, 5.0)
            : null;
          let next = await ronaBridge.importMediaBytes(
            `clipboard.${ext}`,
            Array.from(buf),
            true,
            asOverlay,
            null,
            startTime
          );
          if (mode === "reel" && role && next.selected?.[0]) {
            const addedId = next.selected[0];
            const addedLayer = findLayerById(next.layers, addedId);
            const asset = addedLayer?.asset_id
              ? next.media?.find((m) => m.id === addedLayer.asset_id)
              : undefined;
            const fitPatch = isMainVideo
              ? computeCanvasContainRect(
                  next.scene.width,
                  next.scene.height,
                  asset?.width ?? addedLayer?.w,
                  asset?.height ?? addedLayer?.h
                )
              : {};
            next = await ronaBridge.updateNode(addedId, {
              role,
              z: nextTopZForTrackRole(next.layers, role, addedId),
              ...fitPatch,
            });
          }
          const seq = ++stateSeqRef.current;
          applyState(seq, next);
          setStatus("Image pasted from clipboard");
          return;
        }
        setStatus("Clipboard does not contain an image");
      } catch {
        setStatus("Press Ctrl+V to paste an image from clipboard");
      }
    },
    [applyState, mode, state?.layers]
  );

  // Clipboard image paste (Ctrl+V)
  useEffect(() => {
    const onPaste = async (ev: ClipboardEvent) => {
      if (isEditableEvent(ev)) return;
      if (!ronaBridge.isAvailable() || !ev.clipboardData) return;
      const items = Array.from(ev.clipboardData.items);
      const img = items.find((i) => i.type.startsWith("image/"));
      if (!img) return;
      const file = img.getAsFile();
      if (!file) return;
      const buf = new Uint8Array(await file.arrayBuffer());
      try {
        const layers = state?.layers ?? [];
        const role = mode === "reel" ? resolveDefaultTrackRole("image", false) : null;
        const isMainVideo = mode === "reel" && role === REEL_TRACK_VIDEO;
        const startTime = isMainVideo
          ? computeVideoTrackTail(partitionReelLayers(layers).video, 5.0)
          : null;
        let next = await ronaBridge.importMediaBytes(
          file.name || "clipboard.png",
          Array.from(buf),
          true,
          false,
          null,
          startTime
        );
        if (mode === "reel" && role && next.selected?.[0]) {
          const addedId = next.selected[0];
          const addedLayer = findLayerById(next.layers, addedId);
          const asset = addedLayer?.asset_id
            ? next.media?.find((m) => m.id === addedLayer.asset_id)
            : undefined;
          const fitPatch = isMainVideo
            ? computeCanvasContainRect(
                next.scene.width,
                next.scene.height,
                asset?.width ?? addedLayer?.w,
                asset?.height ?? addedLayer?.h
              )
            : {};
          next = await ronaBridge.updateNode(addedId, {
            role,
            z: nextTopZForTrackRole(next.layers, role, addedId),
            ...fitPatch,
          });
        }
        const seq = ++stateSeqRef.current;
        applyState(seq, next);
        setStatus("Image pasted from clipboard");
      } catch (err) {
        setStatus(`Paste failed: ${err}`);
      }
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [applyState, mode, state?.layers]);

  // Sinkronkan playbackClockStore setiap kali state clock berubah dari luar loop playback (seek/pause/load)
  useEffect(() => {
    if (!state) return;
    playbackClockStore.update({
      time: state.clock.time,
      isPlaying: state.clock.is_playing,
      isBuffering: false,
    });
  }, [state?.clock.time, state?.clock.is_playing]);

  // Frame-locked atomic playback loop (1× IPC tick_and_present per frame, 0× full-App React setState di 60Hz).
  // Monotonic clock, After Effects-style frame buffering, dan GPU RAM Preview Cache dijalankan di backend.
  useEffect(() => {
    if (mode === "launcher" || !state?.clock.is_playing || !ronaBridge.isAvailable()) return;
    let cancelled = false;
    let tickInFlight = false;
    let raf = 0;
    const step = () => {
      if (cancelled) return;
      if (!tickInFlight) {
        tickInFlight = true;
        const seq = stateSeqRef.current;
        void ronaBridge
          .tickAndPresent(1)
          .then(async (tickRes) => {
            if (cancelled || seq < lastAppliedSeqRef.current) return;
            playbackClockStore.update({
              time: tickRes.time,
              isPlaying: tickRes.is_playing,
              isBuffering: Boolean(tickRes.is_buffering),
              cachedRanges: tickRes.cached_ranges,
              diskCachedRanges: tickRes.disk_cached_ranges,
            });
            if (!tickRes.is_playing) {
              const refreshSeq = ++stateSeqRef.current;
              const fresh = await ronaBridge.getState();
              if (!cancelled) applyState(refreshSeq, fresh);
            }
          })
          .catch(() => {})
          .finally(() => {
            tickInFlight = false;
          });
      }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
      playbackClockStore.update({ isBuffering: false });
    };
  }, [mode, state?.clock.is_playing, applyState]);

  // Global keyboard shortcuts
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (isEditableEvent(ev)) return;
      const mod = ev.ctrlKey || ev.metaKey;

      if (mod && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        setSettingsOpen(false); setExportPanelOpen(false); setAiOpen((v) => !v);
      } else if (mod && ev.key.toLowerCase() === "b") {
        const sel = state?.selected ?? [];
        if (sel.length === 1) {
          ev.preventDefault();
          void handleSplitSelected();
        }
      } else if (mod && ev.key.toLowerCase() === "z") {
        ev.preventDefault();
        void runAction(ev.shiftKey ? "Redo" : "Undo", () =>
          ev.shiftKey ? ronaBridge.redo() : ronaBridge.undo()
        );
      } else if (mod && ev.key.toLowerCase() === "y") {
        ev.preventDefault();
        void runAction("Redo", () => ronaBridge.redo());
      } else if (mod && ev.key.toLowerCase() === "s") {
        ev.preventDefault();
        const target = !ev.shiftKey ? state?.project_path ?? null : null;
        void (async () => {
          const path = target ?? (await ronaBridge.pickSaveProject(state?.project_path ?? "project.rona"));
          if (path) await runAction(`Saved: ${path}`, () => ronaBridge.saveProject(path));
        })();
      } else if (mod && ev.key.toLowerCase() === "o") {
        ev.preventDefault();
        void (async () => {
          const path = await ronaBridge.pickOpenProject();
          if (path) {
            await handleOpenProjectPath(path, false);
          }
        })();
      } else if (mod && ev.key.toLowerCase() === "d") {
        ev.preventDefault();
        void handleDuplicateSelected();
      } else if (mod && ev.key.toLowerCase() === "g") {
        ev.preventDefault();
        if (ev.shiftKey) setActiveCompoundId(null);
        void runAction(ev.shiftKey ? "Ungrouped" : "Grouped", () =>
          ev.shiftKey ? ronaBridge.ungroupSelected() : ronaBridge.groupSelected()
        );
      } else if (ev.code === "Space") {
        // Cegah scroll halaman; untuk Reel, Play/Pause dipicu saat keyup jika tidak dipakai untuk Space+Drag pan.
        ev.preventDefault();
      } else if (ev.key === "Delete" || ev.key === "Backspace") {
        void handleDeleteSelected();
      } else if ((ev.shiftKey && ev.code === "Digit0") || (mod && ev.code === "Digit0")) {
        ev.preventDefault();
        void handleInput({ type: "set_zoom", zoom: 1.0 });
      } else if (ev.shiftKey && ev.code === "Digit1") {
        ev.preventDefault();
        void handleInput({ type: "fit_scene", padding_px: 32 });
      } else if (ev.shiftKey && ev.code === "Digit2") {
        ev.preventDefault();
        void handleInput({ type: "zoom_to_selection", padding_px: 48 });
      } else if (ev.key === "0") {
        void handleInput({ type: "fit_scene", padding_px: 32 });
      } else if (mod && ev.key.toLowerCase() === "a") {
        ev.preventDefault();
        const layers = state?.layers ?? [];
        const allIds = layers.flatMap((l) =>
          isLegacyTrackGroup(l) ? (l.children ?? []).map((c) => c.id) : [l.id]
        );
        if (allIds.length > 0) void handleInput({ type: "select_nodes", ids: allIds });
      } else if (!mod && (ev.key.toLowerCase() === "k") && mode === "reel") {
        ev.preventDefault();
        if (state?.clock.is_playing) void handleInput({ type: "set_playing", playing: false });
      } else if (!mod && (ev.key.toLowerCase() === "l") && mode === "reel") {
        ev.preventDefault();
        if (state && !state.clock.is_playing) {
          void handleInput({ type: "set_playing", playing: true });
        } else if (state) {
          const dur = Math.max(0.1, state.scene.duration ?? 6);
          void handleInput({ type: "seek", time: Math.min(dur, state.clock.time + 0.5) });
        }
      } else if (!mod && (ev.key.toLowerCase() === "j") && mode === "reel") {
        ev.preventDefault();
        if (state) {
          void handleInput({ type: "set_playing", playing: false });
          void handleInput({ type: "seek", time: Math.max(0, state.clock.time - 0.5) });
        }
      } else if (!mod && ev.key === "," && mode === "reel") {
        ev.preventDefault();
        if (state) {
          const step = 1 / Math.max(1, state.clock.fps || 30);
          void handleInput({ type: "seek", time: Math.max(0, state.clock.time - step) });
        }
      } else if (!mod && ev.key === "." && mode === "reel") {
        ev.preventDefault();
        if (state) {
          const step = 1 / Math.max(1, state.clock.fps || 30);
          const dur = Math.max(0.1, state.scene.duration ?? 6);
          void handleInput({ type: "seek", time: Math.min(dur, state.clock.time + step) });
        }
      } else if (ev.key === "Home" && mode === "reel") {
        ev.preventDefault();
        void handleInput({ type: "seek", time: 0 });
      } else if (ev.key === "End" && mode === "reel") {
        ev.preventDefault();
        if (state) void handleInput({ type: "seek", time: Math.max(0.1, state.scene.duration ?? 6) });
      } else if (!mod && (ev.key === "[" || ev.key === "]")) {
        const sel = state?.selected ?? [];
        if (sel.length === 1 && state) {
          const idx = state.layers.findIndex((l) => l.id === sel[0]);
          if (idx >= 0) {
            const target = ev.key === "]" ? Math.min(state.layers.length - 1, idx + 1) : Math.max(0, idx - 1);
            if (target !== idx) {
              ev.preventDefault();
              void runAction("Reordered", () => ronaBridge.reorderNode(sel[0], target));
            }
          }
        }
      } else if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "j") {
        ev.preventDefault();
        setAiOpen((v) => !v);
      } else if ((ev.metaKey || ev.ctrlKey) && ev.key === ",") {
        ev.preventDefault();
        setSettingsOpen((v) => !v);
      } else if (ev.key === "Escape") {
        if (state?.overlay?.crop_edit) {
          ev.preventDefault();
          void handleInput({ type: "cancel_crop_edit" });
          return;
        }
        void handleInput({ type: "cancel_drag" });
        if (aiOpen) {
          setAiOpen(false);
        } else if (activeCompoundId) {
          const parentId = activeCompoundId;
          setActiveCompoundId(null);
          void handleInput({ type: "set_edit_scope", group_id: null });
          void handleInput({ type: "select_nodes", ids: [parentId] });
        } else {
          setCurveMode(false);
          void handleInput({ type: "clear_selection" });
        }
      } else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(ev.key)) {
        const sel = state?.selected ?? [];
        if (sel.length !== 1 || !state) return;
        const layer = findLayerById(state.layers, sel[0]);
        if (!layer) return;
        ev.preventDefault();
        const d = ev.shiftKey ? 10 : 1;
        const patch: Record<string, unknown> = {};
        if (ev.key === "ArrowLeft") patch.x = layer.x - d;
        if (ev.key === "ArrowRight") patch.x = layer.x + d;
        if (ev.key === "ArrowUp") patch.y = layer.y - d;
        if (ev.key === "ArrowDown") patch.y = layer.y + d;
        void runAction("Nudged", () => ronaBridge.updateNode(layer.id, patch));
      }
    };
    const onKeyUp = (ev: KeyboardEvent) => {
      if (ev.code !== "Space") return;
      if (isEditableEvent(ev)) return;
      const panned = Boolean((window as unknown as { __ronaSpacePanned?: boolean }).__ronaSpacePanned);
      (window as unknown as { __ronaSpacePanned?: boolean }).__ronaSpacePanned = false;
      if (!panned && mode === "reel" && state) {
        void handleInput({ type: "set_playing", playing: !state.clock.is_playing });
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, [state, mode, aiOpen, activeCompoundId, runAction, handleInput, handleOpenProjectPath, handleSplitSelected, handleDuplicateSelected, handleDeleteSelected]);

  const curTime = state?.clock.time ?? 0;
  const totalDur = Math.max(0.1, state?.scene.duration ?? 6);
  const fps = state?.clock.fps ?? 30;
  const frameStep = 1 / fps;
  const isPlaying = state?.clock.is_playing ?? false;
  const canvasZoomPct = Math.round((state?.camera.zoom ?? 1) * 100);

  const zoomCanvasBy = (factor: number) => {
    void handleInput({
      type: "zoom_at",
      pos: {
        x: (state?.camera.viewport_w ?? 800) / 2,
        y: (state?.camera.viewport_h ?? 500) / 2,
      },
      factor,
    });
  };

  const fitCanvas = () => {
    void handleInput({ type: "fit_scene", padding_px: 32 });
  };

  const isMobile = useIsMobile();
  const hasSelection = (state?.selected?.length ?? 0) > 0 || Boolean(transitionBoundary);
  const handleBackToLeftDock = () => {
    setTransitionBoundary(null);
    setCurveMode(false);
    void handleInput({ type: "select_nodes", ids: [] });
  };

  return (
    <div className={`flex h-[100dvh] w-screen flex-col overflow-hidden text-zinc-100 ${nativeGpu && mode !== "launcher" ? "bg-transparent" : "bg-[#0e0e11]"}`}>
      {/* Minimal Topbar ala egui + shadcn/ui */}
      <header className="no-scrollbar flex h-11 shrink-0 items-center justify-between gap-2 overflow-x-auto border-b border-[#1f1f25]/90 bg-[#0e0e11] px-3">
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            size="icon"
            variant={mode === "launcher" ? "active" : "ghost"}
            title="Launcher / Recent Projects"
            onClick={() => {
              if (state?.clock.is_playing) {
                void handleInput({ type: "set_playing", playing: false });
              }
              setMode("launcher");
            }}
          >
            <HomeIcon size={14} strokeWidth={1.8} />
          </Button>

          <span className="px-1 text-[13px] font-medium tracking-[-0.01em] text-[#fafafa]">
            {mode === "launcher" ? "Evetry Studio" : mode === "forma" ? "Forma" : "Reel"}
          </span>

          {mode !== "launcher" && (
            <>
              <div className="mx-1 h-4 w-px bg-zinc-800" />
              <Button
                size="icon"
                variant="ghost"
                disabled={!state?.can_undo}
                title="Undo (Ctrl+Z)"
                onClick={() => void runAction("Undo", () => ronaBridge.undo())}
              >
                <UndoIcon size={14} strokeWidth={1.8} />
              </Button>
              <Button
                size="icon"
                variant="ghost"
                disabled={!state?.can_redo}
                title="Redo (Ctrl+Shift+Z)"
                onClick={() => void runAction("Redo", () => ronaBridge.redo())}
              >
                <RedoIcon size={14} strokeWidth={1.8} />
              </Button>
              <div className="hidden items-center gap-1.5 md:flex">
                <div className="mx-1 h-4 w-px bg-zinc-800" />
                <Button
                  size="icon"
                  variant="ghost"
                  title="Open .rona (Ctrl+O)"
                  onClick={() => {
                    void (async () => {
                      const p = await ronaBridge.pickOpenProject();
                      if (p) {
                        await handleOpenProjectPath(p, false);
                      }
                    })();
                  }}
                >
                  <FolderOpenIcon size={14} strokeWidth={1.8} />
                </Button>
                <Button
                  size="icon"
                  variant="ghost"
                  title="Save .rona (Ctrl+S)"
                  onClick={() => {
                    void (async () => {
                      const p =
                        state?.project_path ?? (await ronaBridge.pickSaveProject("project.rona"));
                      if (p) await runAction(`Saved: ${p}`, () => ronaBridge.saveProject(p));
                    })();
                  }}
                >
                  <SaveIcon size={14} strokeWidth={1.8} />
                </Button>
              </div>
            </>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {mode !== "launcher" && (
            <>
              <button
                type="button"
                onClick={() => { setSettingsOpen(false); setExportPanelOpen((v) => !v); }}
                className={`inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors ${
                  exportPanelOpen
                    ? "bg-white text-[#09090b] ring-1 ring-white/40"
                    : "bg-[#f4f4f5] text-[#09090b] hover:bg-white"
                }`}
              >
                <ExportIcon size={13} strokeWidth={2} />
                <span>{exporting ? `${exportProgress?.percent ?? 0}%` : "Export"}</span>
              </button>

              <div className="mx-0.5 h-4 w-px bg-zinc-800" />

              <Button
                size="icon"
                variant="ghost"
                title={mode === "forma" ? "Canvas Settings" : "Scene Settings"}
                onClick={() => setSceneOpen(true)}
              >
                <AdjustIcon size={14} strokeWidth={1.8} />
              </Button>
            </>
          )}
        </div>
      </header>

      {mode === "launcher" ? (
        <LauncherView
          recent={state?.recent_projects ?? []}
          templates={state?.templates ?? []}
          onStartMode={(m) => void switchEditorMode(m)}
          onOpenProject={(p, entryMode) => {
            void (async () => {
              const target = p ?? (await ronaBridge.pickOpenProject());
              if (target) {
                await handleOpenProjectPath(target, true, entryMode);
              }
            })();
          }}
          onApplyTemplate={(tid, m) => {
            void (async () => {
              await switchEditorMode(m);
              await runAction("Template applied", () => ronaBridge.applyTemplate(tid));
            })();
          }}
        />
      ) : (
        /* Responsive Shell: 3-Column on Desktop, Vertical Stack + Single Contextual Bottom Dock on Mobile */
        <main className={`flex min-h-0 flex-1 overflow-hidden ${isMobile ? "flex-col" : "flex-row"} ${nativeGpu ? "bg-transparent" : "bg-[#0e0e11]"}`}>
          {(() => {
            const leftSidebarNode = (
              <LeftSidebar
            isMobile={isMobile}
            hideMobileRail={hasSelection}
            mode={mode}
            state={state}
            onSelect={(ids) => {
              setTransitionBoundary(null);
              void handleInput({ type: "select_nodes", ids });
            }}
            onToggleVisible={(id, visible) =>
              void runAction("Visibility updated", () => ronaBridge.updateNode(id, { visible }))
            }
            onToggleLock={(id, locked) =>
              void runAction("Lock updated", () => ronaBridge.updateNode(id, { locked }))
            }
            onMoveNode={(id, targetParentId, targetIndex, targetZ, zUpdates, targetRole) =>
              void handleMoveNode(id, targetParentId, targetIndex, targetZ, zUpdates, targetRole)
            }
            onChangeTrackRole={(id, targetRole) => void handleChangeTrackRole(id, targetRole)}
            onAddNode={(kind, name) => void handleAddNode(kind, name)}
            onSeek={(t) => void handleInput({ type: "seek", time: t })}
            onRenameNode={(id, name) =>
              void runAction("Layer renamed", () => ronaBridge.updateNode(id, { name }))
            }
            onDeleteNode={(id) =>
              void runAction("Layer deleted", () => ronaBridge.removeNodeById(id))
            }
            settings={settings}
            settingsOpen={settingsOpen}
            onToggleSettings={() => {
              setExportPanelOpen(false);
              setAiOpen(false);
              setSettingsOpen((v) => !v);
            }}
            onOpenAiSettings={() => {
              setExportPanelOpen(false);
              setAiOpen(false);
              setSettingsInitialTab("ai");
              setSettingsOpen(true);
            }}
            onStateSync={(next, msg) => {
              const seq = ++stateSeqRef.current;
              applyState(seq, next);
              if (msg) setStatus(msg);
            }}
            pendingImports={pendingImports}
            onImportMedia={(opts) => void handleImportMedia(opts)}
            onPasteMedia={(opts) => void handlePasteMedia(opts)}
            onAddMediaToTimeline={(assetId, asOverlay) =>
              void handleAddMediaToTimeline(assetId, asOverlay)
            }
            onRemoveMediaAsset={(assetId) =>
              void runAction("Media removed", () => ronaBridge.removeMediaAsset(assetId))
            }
            onApplyTemplate={(tid) => {
              setActiveCompoundId(null);
              void runAction("Template applied", () => ronaBridge.applyTemplate(tid));
            }}
            onApplyBrandColor={(hex) => {
              const sel = state?.selected ?? [];
              if (sel.length === 1)
                void runAction(`Applied ${hex}`, () =>
                  ronaBridge.updateNode(sel[0], { fill_hex: hex })
                );
            }}
            onSaveBrandKit={(kit) => void ronaBridge.saveBrandKit(kit)}
            onUpdateScene={(patch) =>
              void runAction("Scene updated", () => ronaBridge.updateSceneSettings(patch))
            }
            onResetDemo={() => {
              setActiveCompoundId(null);
              void runAction("New project created", () => ronaBridge.resetDemo());
            }}
            onOpenProjectDialog={() => {
              void (async () => {
                const path = await ronaBridge.pickOpenProject();
                if (path) await handleOpenProjectPath(path, false);
              })();
            }}
            onSaveProject={() => {
              void (async () => {
                const path = state?.project_path ?? (await ronaBridge.pickSaveProject(state?.project_path ?? "project.rona"));
                if (path) await runAction(`Saved: ${path}`, () => ronaBridge.saveProject(path));
              })();
            }}
            onOpenRecentProject={(path) => {
              void handleOpenProjectPath(path, false);
            }}
          />
            );
            const viewportNode = (
              <div className="relative flex min-w-0 flex-1 overflow-hidden">
              <ViewportStage
                state={state}
                nativeGpu={nativeGpu}
                editorMode={mode === "reel" ? "reel" : "forma"}
                statusText={status}
                toolMode={toolMode}
                onSelectTool={setToolMode}
                keymap={settings.keymap}
                activeTrack={
                  mode === "reel"
                    ? (state?.tracks ?? []).find((tr) => tr.id === activeTrackId) ?? null
                    : null
                }
                onUpdateTrackQuad={(trackId, quad) => {
                  void runAction("Track surface updated", () =>
                    ronaBridge.updateMotionTrackQuad(trackId, quad)
                  );
                }}
                onState={setState}
                onInput={handleInput}
              />

              {/* Figma-style Floating Contextual Tools Popup (Crop, Shape Builder, Vector Sub-Tools) */}
              <ContextualToolsPopup
                state={state}
                mode={mode === "reel" ? "reel" : "forma"}
                isMobile={isMobile}
                onSelectTool={setToolMode}
                onInput={(inp) => void handleInput(inp)}
              />

              {/* Floating Enterprise Transport & Zoom Control Dock (Mode Reel) */}
              <AnimatePresence>
                {mode === "reel" && (
                  <motion.div
                    initial={{ opacity: 0, y: 10, scale: 0.96 }}
                    animate={{ opacity: 1, y: 0, scale: 1 }}
                    exit={{ opacity: 0, y: 8, scale: 0.96 }}
                    transition={{ type: "spring", stiffness: 420, damping: 32 }}
                    className={`pointer-events-auto absolute left-1/2 z-30 flex -translate-x-1/2 items-center rounded-2xl border border-white/[0.09] bg-[#0c0d11]/90 shadow-[0_14px_36px_rgba(0,0,0,0.6),0_1px_0_rgba(255,255,255,0.06)_inset] backdrop-blur-xl ${isMobile ? "bottom-2 gap-1.5 px-2.5 py-1" : "bottom-3.5 gap-2.5 px-3 py-1.5"}`}
                  >
                    <div className="flex items-center gap-2 pl-0.5">
                      <span
                        className={`h-1.5 w-1.5 rounded-full transition-colors ${
                          isPlaying
                            ? "animate-pulse bg-white shadow-[0_0_8px_rgba(255,255,255,0.75)]"
                            : "bg-zinc-600"
                        }`}
                      />
                      <div className="mono flex items-center gap-1 text-[11px] tracking-tight tabular-nums">
                        <LiveTimecode fallbackTime={curTime} format={fmtTimecode} />
                        <span className="text-zinc-600">/</span>
                        <span className="text-zinc-500">{fmtTimecode(totalDur)}</span>
                      </div>
                    </div>

                    <div className="h-4 w-px bg-white/[0.08]" />

                    <div className="flex items-center gap-1">
                      <motion.button
                        type="button"
                        whileHover={{ scale: 1.06 }}
                        whileTap={{ scale: 0.9 }}
                        transition={{ type: "spring", stiffness: 520, damping: 30 }}
                        onClick={() =>
                          void handleInput({ type: "seek", time: Math.max(0, curTime - frameStep) })
                        }
                        title="Step back 1 frame"
                        className="inline-flex h-6.5 w-6.5 cursor-pointer items-center justify-center rounded-lg text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-zinc-100"
                      >
                        <ChevronLeftIcon size={13} strokeWidth={1.9} />
                      </motion.button>
                      <motion.button
                        type="button"
                        whileHover={{ scale: 1.06 }}
                        whileTap={{ scale: 0.91 }}
                        transition={{ type: "spring", stiffness: 520, damping: 28 }}
                        onClick={() => {
                          if (state)
                            void handleInput({ type: "set_playing", playing: !isPlaying });
                        }}
                        title="Play / Pause (Space)"
                        className="inline-flex h-7.5 w-7.5 cursor-pointer items-center justify-center rounded-full bg-zinc-100 text-zinc-950 shadow-[0_2px_10px_rgba(255,255,255,0.18)] transition-colors hover:bg-white"
                      >
                        <AnimatePresence mode="wait" initial={false}>
                          <motion.span
                            key={isPlaying ? "pause" : "play"}
                            initial={{ opacity: 0, scale: 0.7 }}
                            animate={{ opacity: 1, scale: 1 }}
                            exit={{ opacity: 0, scale: 0.7 }}
                            transition={{ duration: 0.1 }}
                            className="inline-flex"
                          >
                            <Icon
                              icon={isPlaying ? PauseIcon : PlayIcon}
                              size={13}
                              strokeWidth={2.2}
                            />
                          </motion.span>
                        </AnimatePresence>
                      </motion.button>
                      <motion.button
                        type="button"
                        whileHover={{ scale: 1.06 }}
                        whileTap={{ scale: 0.9 }}
                        transition={{ type: "spring", stiffness: 520, damping: 30 }}
                        onClick={() =>
                          void handleInput({
                            type: "seek",
                            time: Math.min(totalDur, curTime + frameStep),
                          })
                        }
                        title="Step forward 1 frame"
                        className="inline-flex h-6.5 w-6.5 cursor-pointer items-center justify-center rounded-lg text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-zinc-100"
                      >
                        <ChevronRightIcon size={13} strokeWidth={1.9} />
                      </motion.button>
                    </div>

                    {!isMobile && (
                      <>
                        <div className="h-4 w-px bg-white/[0.08]" />
                        <div className="flex items-center gap-0.5 rounded-lg border border-white/[0.06] bg-white/[0.03] p-0.5">
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.88 }}
                        onClick={() => zoomCanvasBy(0.85)}
                        title="Zoom out canvas"
                        className="inline-flex h-5.5 w-5.5 cursor-pointer items-center justify-center rounded-md text-xs text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-zinc-100"
                      >
                        −
                      </motion.button>
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.94 }}
                        onClick={fitCanvas}
                        title="Fit canvas to screen (0)"
                        className="mono min-w-[42px] cursor-pointer rounded-md px-1.5 py-0.5 text-center text-[10.5px] font-medium text-zinc-200 transition-colors hover:bg-white/[0.08] hover:text-white"
                      >
                        {canvasZoomPct}%
                      </motion.button>
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.88 }}
                        onClick={() => zoomCanvasBy(1.18)}
                        title="Zoom in canvas"
                        className="inline-flex h-5.5 w-5.5 cursor-pointer items-center justify-center rounded-md text-xs text-zinc-400 transition-colors hover:bg-white/[0.08] hover:text-zinc-100"
                      >
                        +
                      </motion.button>
                        </div>
                      </>
                    )}
                  </motion.div>
                )}
              </AnimatePresence>
              </div>
            );
            const exportPanelNode = (
              <ExportPanel
                  isMobile={isMobile}
                  mode={mode}
                  state={state}
                  exporting={exporting}
                  progress={exportProgress}
                  lastMessage={exportMessage}
                  onClose={() => setExportPanelOpen(false)}
                  onExportVideo={(opts) => void handleExportVideo(opts)}
                  onExportImage={(opts) => void handleExportImage(opts)}
                />
            );
            const inspectorPanelNode = (
              <InspectorPanel
                  isMobile={isMobile}
                  showMobileRail={hasSelection}
                  onBackToLeftDock={handleBackToLeftDock}
                  mode={mode}
                  state={state}
                  curveMode={curveMode}
                  transitionBoundary={transitionBoundary}
                  onApplyBoundaryTransition={(transitionId, overridePair) => {
                    const pair = transitionBoundary ?? overridePair;
                    if (!pair) return;
                    void runAction("Transition applied", () =>
                      ronaBridge.upsertTransition(
                        pair.clipAId,
                        pair.clipBId,
                        transitionId,
                        0.6
                      )
                    );
                  }}
                  onCloseTransitionBoundary={() => setTransitionBoundary(null)}
                  onBooleanOp={(op) =>
                    void runAction(`Boolean: ${op}`, () => ronaBridge.booleanOp(op))
                  }
                  onStartShapeBuilder={() =>
                    void handleInput({ type: "start_multi_shape_builder" })
                  }
                  aiOpen={aiOpen}
                  onToggleAi={() => {
                    setExportPanelOpen(false);
                    setAiOpen((v) => !v);
                  }}
                  onUpdateNode={handleUpdateNode}
                  onUpdateScene={(patch) =>
                    void runAction("Scene updated", () => ronaBridge.updateSceneSettings(patch))
                  }
                  onAddNode={(kind, name) => void handleAddNode(kind, name)}
                  onAttachLayerEffect={(parentId, effectId, name) =>
                    void runAction(`Attached ${effectId}`, () =>
                      ronaBridge.attachLayerEffect(parentId, effectId, name ?? null)
                    )
                  }
                  tracks={state?.tracks ?? []}
                  activeTrackId={activeTrackId}
                  isTracking={isTracking}
                  onSelectTrack={setActiveTrackId}
                  onCreateTrack={(sourceNodeId, trackMode) => {
                    void (async () => {
                      const next = await runAction("Track created", () =>
                        ronaBridge.createMotionTrack(sourceNodeId, trackMode)
                      );
                      const last = next?.tracks?.[next.tracks.length - 1];
                      if (last) setActiveTrackId(last.id);
                    })();
                  }}
                  onRenameTrack={(trackId, name) => {
                    void runAction("Track renamed", () =>
                      ronaBridge.renameMotionTrack(trackId, name)
                    );
                  }}
                  onDeleteTrack={(trackId) => {
                    void runAction("Track deleted", () => ronaBridge.deleteMotionTrack(trackId));
                    if (activeTrackId === trackId) setActiveTrackId(null);
                  }}
                  onRunTrack={(trackId, direction) => {
                    void (async () => {
                      setIsTracking(true);
                      setStatus(`Tracking ${direction}...`);
                      try {
                        await runAction(
                          `Tracked ${direction}`,
                          () => ronaBridge.runMotionTrack(trackId, direction)
                        );
                      } finally {
                        setIsTracking(false);
                      }
                    })();
                  }}
                  onResetTrackQuad={(trackId) => {
                    void runAction("Track quad reset", () =>
                      ronaBridge.updateMotionTrackQuad(trackId, {
                        tl: [0.3, 0.3],
                        tr: [0.7, 0.3],
                        br: [0.7, 0.7],
                        bl: [0.3, 0.7],
                      })
                    );
                  }}
                  onApplyTrack={(trackId, targetNodeId, opts) => {
                    void runAction("Track applied", () =>
                      ronaBridge.applyMotionTrack(
                        trackId,
                        targetNodeId,
                        opts.mode,
                        opts.applyScale,
                        opts.applyRotation
                      )
                    );
                  }}
                  onRemoveNodeById={(nodeId) => void handleRemoveNodeById(nodeId)}
                  onApplyAnimationPreset={(nodeId, presetId, phase) =>
                    void runAction(
                      presetId ? "Animation preset applied" : "Animation reset",
                      () => ronaBridge.applyAnimationPreset(nodeId, presetId, phase ?? null)
                    )
                  }
                  onExitCurveMode={() => setCurveMode(false)}
                  onEnterVectorEdit={(nodeId) =>
                    void handleInput({ type: "enter_vector_edit", node_id: nodeId })
                  }
                  onEnterCropEdit={(nodeId) =>
                    void handleInput({ type: "enter_crop_edit", node_id: nodeId })
                  }
                  onApplyCropEdit={() => void handleInput({ type: "apply_crop_edit" })}
                  onSetSelectedVertexRadius={(radius) =>
                    void handleInput({ type: "set_selected_vertex_radius", radius })
                  }
                  onSetSelectedVertexMirroring={(mirroring) =>
                    void handleInput({ type: "set_selected_vertex_mirroring", mirroring })
                  }
                  onSetTiming={(id, start, duration) =>
                    void runAction("Timing updated", () =>
                      ronaBridge.setNodeTiming(id, start, duration)
                    )
                  }
                  onToggleKeyframe={(id) =>
                    void runAction("Keyframe toggled", () => ronaBridge.toggleKeyframeAtPlayhead(id))
                  }
                  onTogglePropKeyframe={(id, prop, value) =>
                    void runAction("Property keyframe toggled", () =>
                      ronaBridge.togglePropKeyframe(id, prop, value)
                    )
                  }
                  onSeek={(time) => {
                    void handleInput({ type: "seek", time });
                  }}
                  onSetKeyframeEasing={(id, time, easing) =>
                    void runAction(`Easing: ${easing}`, () =>
                      ronaBridge.setKeyframeEasing(id, time, easing)
                    )
                  }
                />
            );
            const bottomTimelineNode =
              mode === "reel" ? (
              <TimelineDock
                isMobile={isMobile}
                state={state}
                toolbarSlot={
                  <div className="flex items-center gap-1">
                    <EditorToolbar
                      mode="reel"
                      showZoomPct={false}
                      state={state}
                      toolMode={toolMode}
                      onSelectTool={setToolMode}
                      onFit={fitCanvas}
                      onInput={(inp) => void handleInput(inp)}
                    />
                    <div className="mx-0.5 h-3.5 w-px bg-zinc-800" />
                    <Button
                      size="icon"
                      variant={state?.snap_enabled ? "active" : "ghost"}
                      title="Toggle Magnet Snapping"
                      onClick={() =>
                        void runAction("Magnet toggled", () =>
                          ronaBridge.setSnapEnabled(!(state?.snap_enabled ?? true))
                        )
                      }
                    >
                      <SnapIcon size={13} strokeWidth={1.8} />
                    </Button>
                  </div>
                }
                activeCompoundId={activeCompoundId}
                curveMode={curveMode}
                onActiveCompoundChange={(gid) => {
                  setActiveCompoundId(gid);
                  void handleInput({ type: "set_edit_scope", group_id: gid });
                }}
                onCurveModeChange={setCurveMode}
                onPlayToggle={() => {
                  if (state)
                    void handleInput({ type: "set_playing", playing: !state.clock.is_playing });
                }}
                onSeek={(time) => { void handleInput({ type: "seek", time }); }}
                onSelectNode={(id, additive) => {
                  setTransitionBoundary(null);
                  const current = state?.selected ?? [];
                  const ids = additive
                    ? current.includes(id)
                      ? current.filter((x) => x !== id)
                      : [...current, id]
                    : [id];
                  void handleInput({ type: "select_nodes", ids });
                }}
                  onOpenTransitionBoundary={(boundary) => {
                    setExportPanelOpen(false);
                    setCurveMode(false);
                    setTransitionBoundary({
                      clipAId: boundary.clipAId,
                      clipBId: boundary.clipBId,
                      cutTime: boundary.cutTime,
                    });
                    void (async () => {
                      await handleInput({
                        type: "select_nodes",
                        ids: boundary.existingTransitionId ? [boundary.existingTransitionId] : [],
                      });
                      await handleInput({ type: "seek", time: boundary.cutTime });
                    })();
                  }}
                onSplitSelected={() => void handleSplitSelected()}
                onDuplicateSelected={() => void handleDuplicateSelected()}
                onDeleteSelected={() => void handleDeleteSelected()}
                onGroupSelected={() => {
                  void runAction("Grouped", () => ronaBridge.groupSelected());
                }}
                onUngroupSelected={() => {
                  void runAction("Ungrouped", () => ronaBridge.ungroupSelected());
                }}
                onAddAdjustment={() => {
                  const firstFx = state?.catalog?.[0]?.id;
                  void handleAddNode(firstFx ? `effect:${firstFx}` : "rect", "Adjustment", "Added Adjustment");
                }}
                onToggleVisible={(id, visible) =>
                  void runAction("Visibility updated", () =>
                    ronaBridge.updateNode(id, { visible })
                  )
                }
                onToggleLock={(id, locked) =>
                  void runAction("Lock updated", () => ronaBridge.updateNode(id, { locked }))
                }
                onSetNodesZ={(updates) => {
                  if (updates.length === 0) return;
                  void runAction("Z-order updated", async () => {
                    let next = state!;
                    for (const { id, z } of updates) {
                      next = await ronaBridge.updateNode(id, { z });
                    }
                    return next;
                  });
                }}
                onSetTiming={(id, start, duration, preview, inPoint) =>
                  runAction(preview ? "Updating clip" : "Clip updated", () =>
                    ronaBridge.setNodeTiming(id, start, duration, Boolean(preview), inPoint ?? null)
                  )
                }
                onToggleKeyframe={(id) =>
                  void runAction("Keyframe toggled", () =>
                    ronaBridge.toggleKeyframeAtPlayhead(id)
                  )
                }
                onMoveKeyframe={(id, fromTime, toTime) =>
                  runAction("Keyframe moved", () =>
                    ronaBridge.moveKeyframe(id, fromTime, toTime)
                  )
                }
                onSetKeyframeEasing={(id, time, easing) =>
                  void runAction(`Easing: ${easing}`, () =>
                    ronaBridge.setKeyframeEasing(id, time, easing)
                  )
                }
                onReorderVideoClip={(id, targetIndex) =>
                  runAction("Video reordered", () =>
                    ronaBridge.reorderVideoClip(id, targetIndex)
                  )
                }
              />
            ) : (
              /* Forma Bottom Toolbar & Zoom Dock */
              <section className="flex shrink-0 flex-col border-t border-[#1f1f25] bg-[#0e0e11] select-none">
                <div className="no-scrollbar flex h-9 items-center justify-between gap-2 overflow-x-auto px-3">
                  <div className="flex items-center gap-1">
                    <Button
                      size="icon"
                      variant="ghost"
                      title="Add Rectangle"
                      onClick={() => void handleAddNode("rect", null, "Added Rect")}
                    >
                      <SquareIcon size={14} strokeWidth={1.8} />
                    </Button>
                    <Button
                      size="icon"
                      variant="ghost"
                      title="Add Ellipse"
                      onClick={() =>
                        void handleAddNode("ellipse", null, "Added Ellipse")
                      }
                    >
                      <CircleIcon size={14} strokeWidth={1.8} />
                    </Button>
                    <Button
                      size="icon"
                      variant="ghost"
                      title="Add Text"
                      onClick={() => void handleAddNode("text", null, "Added Text")}
                    >
                      <TextIcon size={14} strokeWidth={1.8} />
                    </Button>
                    <Button
                      size="icon"
                      variant="ghost"
                      title="Import Media"
                      onClick={() => void handleImportMedia()}
                    >
                      <ImageIcon size={14} strokeWidth={1.8} />
                    </Button>
                    <div className="mx-1 h-4 w-px bg-zinc-800" />
                    <EditorToolbar
                      mode="forma"
                      showZoomPct={false}
                      state={state}
                      toolMode={toolMode}
                      onSelectTool={setToolMode}
                      onFit={fitCanvas}
                      onInput={(inp) => void handleInput(inp)}
                    />
                    <div className="mx-1 h-4 w-px bg-zinc-800" />
                    <Button
                      size="icon"
                      variant={state?.snap_enabled ? "active" : "ghost"}
                      title="Toggle Magnet Snapping"
                      onClick={() =>
                        void runAction("Magnet toggled", () =>
                          ronaBridge.setSnapEnabled(!(state?.snap_enabled ?? true))
                        )
                      }
                    >
                      <SnapIcon size={14} strokeWidth={1.8} />
                    </Button>
                  </div>

                  <div className="flex items-center gap-1 text-[11px] text-zinc-400">
                    <button
                      type="button"
                      onClick={() => zoomCanvasBy(0.85)}
                      title="Zoom out canvas"
                      className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
                    >
                      −
                    </button>
                    <button
                      type="button"
                      onClick={fitCanvas}
                      title="Fit canvas to screen (0)"
                      className="mono min-w-[40px] cursor-pointer rounded-md px-1 py-0.5 text-center text-zinc-200 hover:bg-zinc-800"
                    >
                      {canvasZoomPct}%
                    </button>
                    <button
                      type="button"
                      onClick={() => zoomCanvasBy(1.18)}
                      title="Zoom in canvas"
                      className="inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-zinc-400 hover:bg-zinc-800 hover:text-zinc-100"
                    >
                      +
                    </button>
                  </div>
                </div>
                <div className="no-scrollbar flex h-10 items-center gap-1.5 overflow-x-auto border-t border-[#1c1c22] bg-[#0b0b0e] px-3">
                  {(() => {
                    const pages = state?.pages ?? [
                      {
                        id: "page-1",
                        name: "Page 1",
                        width: state?.scene.width ?? 1080,
                        height: state?.scene.height ?? 1080,
                        bg_hex: state?.scene.bg_hex ?? "#18181C",
                        layer_count: state?.layers.length ?? 0,
                      },
                    ];
                    const activeIdx = state?.active_page_index ?? 0;
                    return (
                      <>
                        {pages.map((pg, idx) => {
                          const isActive = idx === activeIdx;
                          return (
                            <div
                              key={pg.id}
                              className={`group flex h-7 shrink-0 items-center gap-1.5 rounded-md border px-2 text-[11px] transition-colors ${
                                isActive
                                  ? "border-zinc-400/70 bg-zinc-800/90 text-zinc-100"
                                  : "border-zinc-800/80 bg-zinc-900/60 text-zinc-400 hover:border-zinc-700 hover:text-zinc-200"
                              }`}
                            >
                              <button
                                type="button"
                                onClick={() =>
                                  void runAction(`Switched to ${pg.name}`, () =>
                                    ronaBridge.selectPage(idx)
                                  )
                                }
                                className="flex cursor-pointer items-center gap-1.5"
                                title={`${pg.name} (${pg.width}×${pg.height})`}
                              >
                                <span
                                  className="h-3 w-3 rounded-[3px] border border-white/20"
                                  style={{ backgroundColor: pg.bg_hex || "#18181C" }}
                                />
                                <span className="max-w-[96px] truncate font-medium">{pg.name}</span>
                                <span className="mono text-[10px] text-zinc-500">
                                  {pg.width}×{pg.height}
                                </span>
                              </button>
                              <button
                                type="button"
                                title="Duplicate page"
                                onClick={() =>
                                  void runAction(`Duplicated ${pg.name}`, () =>
                                    ronaBridge.duplicatePage(idx)
                                  )
                                }
                                className="cursor-pointer rounded px-0.5 text-[10px] text-zinc-500 opacity-0 transition-opacity hover:text-zinc-100 group-hover:opacity-100"
                              >
                                ⧉
                              </button>
                              {pages.length > 1 && (
                                <button
                                  type="button"
                                  title="Delete page"
                                  onClick={() =>
                                    void runAction(`Deleted ${pg.name}`, () =>
                                      ronaBridge.deletePage(idx)
                                    )
                                  }
                                  className="cursor-pointer rounded px-0.5 text-[10px] text-zinc-500 opacity-0 transition-opacity hover:text-rose-400 group-hover:opacity-100"
                                >
                                  ×
                                </button>
                              )}
                            </div>
                          );
                        })}
                        <button
                          type="button"
                          onClick={() =>
                            void runAction("Page added", () => ronaBridge.addPage())
                          }
                          title="Add new page"
                          className="inline-flex h-7 shrink-0 cursor-pointer items-center gap-1 rounded-md border border-dashed border-zinc-700/80 px-2.5 text-[11px] font-medium text-zinc-300 transition-colors hover:border-zinc-500 hover:bg-zinc-800/70 hover:text-zinc-100"
                        >
                          <span>+</span>
                          <span>Add Page</span>
                        </button>
                        <span className="ml-auto shrink-0 pl-2 text-[10px] text-zinc-500">
                          {pages.length} {pages.length === 1 ? "page" : "pages"}
                        </span>
                      </>
                    );
                  })()}
                </div>
              </section>
            );

            if (isMobile) {
              return (
                <div className={`flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden ${nativeGpu ? "bg-transparent" : "bg-[#0e0e11]"}`}>
                  {viewportNode}
                  {bottomTimelineNode}
                  <div className="shrink-0">
                    {leftSidebarNode}
                    {inspectorPanelNode}
                    {exportPanelOpen && exportPanelNode}
                  </div>
                </div>
              );
            }

            return (
              <>
                {leftSidebarNode}
                <div className={`flex min-w-0 flex-1 flex-col overflow-hidden ${nativeGpu ? "bg-transparent" : "bg-[#0e0e11]"}`}>
                  <div className="flex min-h-0 flex-1 overflow-hidden">
                    {viewportNode}
                    {exportPanelOpen ? exportPanelNode : inspectorPanelNode}
                  </div>
                  {bottomTimelineNode}
                </div>
              </>
            );
          })()}

          {state && (
            <AiCopilotDrawer
              open={aiOpen}
              state={state}
              settings={settings}
              onClose={() => setAiOpen(false)}
              onOpenSettings={() => {
                setSettingsInitialTab("ai");
                setSettingsOpen(true);
              }}
              onApplyState={(next, statusText) => {
                const seq = ++stateSeqRef.current;
                applyState(seq, next);
                if (statusText) setStatus(statusText);
              }}
              onUndo={() => void runAction("Undo AI", () => ronaBridge.undo())}
            />
          )}
        </main>
      )}

      <SceneSettingsDialog
        open={sceneOpen}
        onOpenChange={setSceneOpen}
        mode={mode === "reel" ? "reel" : "forma"}
        state={state}
        onApply={(patch) => void runAction("Scene updated", () => ronaBridge.updateSceneSettings(patch))}
      />

      {projectIoProgress && (
        <div
          className="pointer-events-none fixed bottom-4 left-1/2 z-[110] -translate-x-1/2"
          role="status"
          aria-live="polite"
        >
          <div className="flex w-72 flex-col gap-1.5 rounded-xl border border-zinc-800/90 bg-zinc-950/92 px-3.5 py-2.5 shadow-[0_8px_30px_rgba(0,0,0,0.45)] backdrop-blur-md">
            <div className="flex items-center justify-between text-[11px] text-zinc-200">
              <span className="truncate pr-2 font-medium">{projectIoProgress.stage}</span>
              <span className="font-mono tabular-nums text-zinc-400">
                {Math.max(0, Math.min(100, Math.round(projectIoProgress.percent)))}%
              </span>
            </div>
            <div className="h-[3px] w-full overflow-hidden rounded-full bg-zinc-800">
              <div
                className={`h-full rounded-full transition-[width] duration-200 ease-out ${
                  projectIoProgress.error ? "bg-rose-500" : "bg-blue-500"
                }`}
                style={{ width: `${Math.max(4, Math.min(100, projectIoProgress.percent))}%` }}
              />
            </div>
          </div>
        </div>
      )}

      <WasmBootOverlay active={mode !== "launcher"} />

      <SettingsModal
        open={settingsOpen}
        initialTab={settingsInitialTab}
        settings={settings}
        onClose={() => setSettingsOpen(false)}
        onSave={(next) => {
          setSettings(next);
          void ronaBridge.saveSettings(next).catch(() => {});
          const seq = ++stateSeqRef.current;
          void (async () => {
            try {
              let st = await ronaBridge.setSnapConfig(
                next.snap_threshold_px,
                next.angle_magnet_deg
              );
              if (next.gizmo) {
                st = await ronaBridge.setGizmoConfig(next.gizmo);
              }
              if (next.interaction) {
                st = await ronaBridge.setInteractionConfig(next.interaction);
              }
              applyState(seq, st);
            } catch {
              // Ignore transient sync failures
            }
          })();
          setStatus("Settings saved");
        }}
      />

    </div>
  );
}
