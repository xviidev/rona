import { useCallback, useEffect, useRef, useState } from "react";
import { isEditableEvent } from "@/lib/editable-target";
import { ronaBridge } from "@/lib/rona-bridge";
import { playbackClockStore } from "@/lib/playback-clock";
import { mountWebGpuRonaEngine } from "@/lib/wasm-engine-loader";
import type { KeymapConfig, Modifiers, MotionTrackQuad, MotionTrackSummary, OverlayFrame, StudioState, ViewportInput } from "@/lib/rona-types";
import { CURSOR_MAP, drawOverlayCanvas } from "@/lib/viewport-overlay";

// Host-side keybinding map: user/settings dapat mengubah ini tanpa menyentuh Rust.
export const KEYMAP = {
  additiveSelect: (ev: { shiftKey: boolean }) => !!ev.shiftKey,
  constrain: (ev: { shiftKey: boolean }) => !!ev.shiftKey,
  fromCenter: (ev: { altKey: boolean }) => !!ev.altKey,
  bypassSnap: (ev: { altKey: boolean; ctrlKey: boolean; metaKey: boolean }) =>
    !!ev.altKey || !!ev.ctrlKey || !!ev.metaKey,
  panPointer: (ev: { button: number }) => ev.button === 1,
  zoomWheel: (ev: { ctrlKey: boolean; metaKey: boolean }) => !!ev.ctrlKey || !!ev.metaKey,
};

function getModifiers(ev: { shiftKey: boolean; altKey: boolean; ctrlKey: boolean; metaKey: boolean }): Modifiers {
  return {
    additive_select: KEYMAP.additiveSelect(ev),
    constrain: KEYMAP.constrain(ev),
    from_center: KEYMAP.fromCenter(ev),
    bypass_snap: KEYMAP.bypassSnap(ev),
    edit_pivot: ev.altKey,
  };
}

interface ViewportStageProps {
  state: StudioState | null;
  nativeGpu?: boolean;
  editorMode?: "forma" | "reel";
  statusText: string;
  toolMode?: "select" | "scale" | "hand";
  onSelectTool?: (next: "select" | "scale" | "hand") => void;
  keymap?: KeymapConfig;
  onState: (next: StudioState) => void;
  activeTrack?: MotionTrackSummary | null;
  onUpdateTrackQuad?: (trackId: string, quad: MotionTrackQuad) => void;
  onInput: (
    input: ViewportInput,
    opts?: {
      skipReactState?: boolean;
      includeLayers?: boolean;
      presentScale?: number;
      deferRerender?: boolean;
      forceRerender?: boolean;
      onPresented?: (presented: boolean) => void;
    }
  ) => Promise<StudioState | null>;
}

function keyActive(ev: { shiftKey: boolean; altKey: boolean; ctrlKey: boolean; metaKey: boolean }, choice: string): boolean {
  if (choice === "shift") return ev.shiftKey;
  if (choice === "alt") return ev.altKey;
  if (choice === "ctrl") return ev.ctrlKey || ev.metaKey;
  if (choice === "meta") return ev.metaKey;
  return false;
}

export function ViewportStage({ state, nativeGpu = false, editorMode = "forma", statusText, toolMode: toolModeProp, onSelectTool, keymap, activeTrack = null, onUpdateTrackQuad, onState, onInput }: ViewportStageProps) {
  const containerRef = useRef<HTMLElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const overlayCanvasRef = useRef<HTMLCanvasElement>(null);
  const hudRef = useRef<HTMLDivElement>(null);
  const editorModeRef = useRef(editorMode);
  editorModeRef.current = editorMode;
  const [toastText, setToastText] = useState<string | null>(null);
  const [toastIsError, setToastIsError] = useState(false);
  const [draftQuad, setDraftQuad] = useState<MotionTrackQuad | null>(null);
  const draggingCornerRef = useRef<keyof MotionTrackQuad | null>(null);
  const draggingBodyRef = useRef<{
    startNx: number;
    startNy: number;
    origin: MotionTrackQuad;
  } | null>(null);

  useEffect(() => {
    setDraftQuad(null);
    draggingCornerRef.current = null;
    draggingBodyRef.current = null;
  }, [activeTrack?.id, activeTrack?.reference_quad]);

  useEffect(() => {
    const trimmed = statusText.trim();
    if (!trimmed || trimmed === "Ready") {
      setToastText(null);
      return;
    }
    const isErr = /error|fail|gagal|cannot|unable|invalid|denied/i.test(trimmed);
    setToastIsError(isErr);
    setToastText(trimmed);
    const timer = window.setTimeout(() => {
      setToastText((cur) => (cur === trimmed ? null : cur));
    }, isErr ? 5500 : 3200);
    return () => window.clearTimeout(timer);
  }, [statusText]);

  const isDraggingRef = useRef(false);
  const isManualPanRef = useRef(false);
  const activePointerIdRef = useRef<number | null>(null);
  const lastDragStateSyncRef = useRef(0);
  const lastPointerRef = useRef<{ x: number; y: number; modifiers: Modifiers } | null>(null);
  const autoPanRafRef = useRef<number | null>(null);
  const autoPanLastTsRef = useRef(0);
  const autoPanEdgeStartTsRef = useRef(0);
  const pendingOverlayRef = useRef<OverlayFrame | null>(null);
  const renderInFlightRef = useRef(false);
  const renderQueuedRef = useRef(false);
  // Satu antrean sequential terpadu untuk pointer, wheel, dan resize agar urutan IPC 100% deterministik
  const queueInFlightRef = useRef(false);
  const wheelRafRef = useRef(0);
  const queueRef = useRef<ViewportInput[]>([]);
  const onInputRef = useRef(onInput);
  onInputRef.current = onInput;
  const onStateRef = useRef(onState);
  onStateRef.current = onState;
  const liveMoveHandlerRef = useRef<(nextState: StudioState, isZoomStep?: boolean, alreadyPresented?: boolean) => Promise<void>>(async () => {});
  const zoomSettleRenderRef = useRef<() => void>(() => {});
  const computeTargetScaleRef = useRef<(s: StudioState | null) => number>(() => 1);

  const flushQueue = async () => {
    if (queueInFlightRef.current) return;
    queueInFlightRef.current = true;
    try {
      while (queueRef.current.length > 0) {
        const next = queueRef.current.shift()!;
        if (next.type === "zoom_at") {
          next.factor = Math.max(0.35, Math.min(2.85, next.factor));
        }
        const isHotPath =
          next.type === "pointer_move" || next.type === "zoom_at" || next.type === "pan";
        // Auto-pan mengirim pasangan [pan, pointer_move] berurutan: tunda present pada `pan`
        // agar kamera & posisi objek yang di-drag dirender atomik dalam 1 frame (0 kedip/getar).
        const hasImmediateDragFollowup =
          next.type === "pan" &&
          queueRef.current.length > 0 &&
          queueRef.current[0].type === "pointer_move";
        const nowTs = performance.now();
        const wantLayers =
          !isHotPath ||
          (isDraggingRef.current && nowTs - lastDragStateSyncRef.current >= 120);
        let alreadyPresented = false;
        const canAtomicPresent =
          isHotPath && nativeGpuRef.current && !hasImmediateDragFollowup;
        const atomicScale = canAtomicPresent ? computeTargetScaleRef.current(stateRef.current) : undefined;
        const liveState = await onInputRef.current(
          next,
          isHotPath
            ? {
                skipReactState: true,
                includeLayers: wantLayers,
                presentScale: atomicScale,
                deferRerender: next.type === "zoom_at",
                onPresented: (ok) => {
                  alreadyPresented = ok;
                  if (ok) {
                    hasPresentedNativeRef.current = true;
                    if (atomicScale !== undefined) {
                      renderedScaleRef.current = atomicScale;
                    }
                  }
                },
              }
            : undefined
        );
        if (liveState && isHotPath && !hasImmediateDragFollowup) {
          await liveMoveHandlerRef.current(liveState, next.type === "zoom_at", alreadyPresented);
        }
      }
    } finally {
      queueInFlightRef.current = false;
      if (queueRef.current.length > 0) {
        void flushQueue();
      }
    }
  };

  const enqueueInput = (input: ViewportInput) => {
    const q = queueRef.current;
    const last = q.length > 0 ? q[q.length - 1] : null;
    if (last && last.type === "pointer_move" && input.type === "pointer_move") {
      q[q.length - 1] = input;
    } else if (last && last.type === "resize" && input.type === "resize") {
      q[q.length - 1] = input;
    } else if (last && last.type === "zoom_at" && input.type === "zoom_at") {
      last.factor *= input.factor;
      last.pos = input.pos;
    } else if (last && last.type === "pan" && input.type === "pan") {
      last.delta = { x: last.delta.x + input.delta.x, y: last.delta.y + input.delta.y };
    } else {
      q.push(input);
    }
    if (input.type === "pan" || input.type === "pointer_move" || input.type === "zoom_at") {
      if (!queueInFlightRef.current && !wheelRafRef.current) {
        wheelRafRef.current = requestAnimationFrame(() => {
          wheelRafRef.current = 0;
          void flushQueue();
        });
      }
    } else {
      void flushQueue();
    }
  };
  const enqueueRef = useRef(enqueueInput);
  enqueueRef.current = enqueueInput;
  const stateRef = useRef<StudioState | null>(state);
  stateRef.current = state;
  const lastFrameRef = useRef<{ w: number; h: number; canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D; imageData?: ImageData } | null>(null);
  const renderedScaleRef = useRef(1);
  const queuedScaleRef = useRef<number | null>(null);
  const queuedForceRef = useRef(false);
  const queuedDeferRef = useRef(false);
  const isZoomingRef = useRef(false);
  const gpuZoomSettleTimerRef = useRef<number | null>(null);
  const pendingZoomLogRef = useRef(0);
  const pendingZoomPosRef = useRef<{ x: number; y: number }>({ x: 0, y: 0 });
  const zoomAnimRafRef = useRef<number | null>(null);
  const zoomAnimLastTsRef = useRef(0);
  const renderWaitersRef = useRef<Array<() => void>>([]);
  const webGpuCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const [webGpuActive, setWebGpuActive] = useState(false);
  const [isBuffering, setIsBuffering] = useState(false);
  useEffect(() => {
    return playbackClockStore.subscribe((live) => {
      setIsBuffering((prev) => (prev === live.isBuffering ? prev : live.isBuffering));
    });
  }, []);
  const effectiveGpu = nativeGpu || webGpuActive;
  const nativeGpuRef = useRef(effectiveGpu);
  nativeGpuRef.current = effectiveGpu;

  useEffect(() => {
    if (ronaBridge.isNativeDesktop()) return;
    const canvas = webGpuCanvasRef.current;
    if (!canvas) return;
    let cancelled = false;
    void mountWebGpuRonaEngine(canvas).then((info) => {
      if (cancelled || !info?.native_gpu) return;
      hasPresentedNativeRef.current = false;
      setWebGpuActive(true);
      void ronaBridge.getState().then((next) => {
        if (!cancelled) onStateRef.current(next);
      });
    });
    return () => {
      cancelled = true;
    };
  }, []);
  const hasPresentedNativeRef = useRef(false);
  const zoomSettleTimerRef = useRef<number | null>(null);

  const computeTargetScale = useCallback((st: StudioState | null): number => {
    if (!st) return 1;
    // Pada native GPU / WebGPU, backend merender hanya area kamera yang terlihat 1:1 piksel fisik,
    // sehingga playback saat zoom maupun drag gizmo tetap tajam tanpa menurunkan resolusi ke 720px.
    if (nativeGpuRef.current) {
      return 1;
    }
    const maxEdge = Math.max(st.scene.width || 1, st.scene.height || 1);
    if (st.clock.is_playing || isDraggingRef.current) {
      return Math.max(0.25, Math.min(1, 720 / maxEdge));
    }
    const dpr = window.devicePixelRatio || 1;
    const effective = st.camera.zoom * dpr;
    if (effective <= 1.15) return 1;
    if (effective <= 1.65) return 1.5;
    if (effective <= 2.15) return 2;
    if (effective <= 2.65) return 2.5;
    return 3;
  }, []);

  // Selalu baca stateRef.current agar tidak pernah terkena stale closure saat renderFrame() selesai terlambat
  const drawStage = useCallback(() => {
    const curState = stateRef.current;
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas || !curState) return;
    const dpr = window.devicePixelRatio || 1;
    const vw = Math.max(1, container.clientWidth);
    const vh = Math.max(1, container.clientHeight);
    if (canvas.width !== Math.round(vw * dpr) || canvas.height !== Math.round(vh * dpr)) {
      canvas.width = Math.round(vw * dpr);
      canvas.height = Math.round(vh * dpr);
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, vw, vh);

    const sr = curState.overlay.scene_rect;
    const sw = Math.max(1, sr.max_x - sr.min_x);
    const sh = Math.max(1, sr.max_y - sr.min_y);
    ctx.fillStyle = curState.scene.bg_hex || "#0e131f";
    ctx.fillRect(sr.min_x, sr.min_y, sw, sh);

    if (lastFrameRef.current) {
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(lastFrameRef.current.canvas, sr.min_x, sr.min_y, sw, sh);
    }
  }, []);

  const drawOverlay = useCallback(() => {
    const container = containerRef.current;
    const canvas = overlayCanvasRef.current;
    if (!container || !canvas) return;
    const dpr = window.devicePixelRatio || 1;
    const vw = Math.max(1, container.clientWidth);
    const vh = Math.max(1, container.clientHeight);
    const targetW = Math.round(vw * dpr);
    const targetH = Math.round(vh * dpr);
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const curPlaying = Boolean(stateRef.current?.clock.is_playing);
    const curOverlay = stateRef.current?.overlay ?? null;
    if (!curOverlay || curPlaying) {
      ctx.clearRect(0, 0, vw, vh);
      if (hudRef.current) hudRef.current.style.display = "none";
      return;
    }
    drawOverlayCanvas(ctx, curOverlay, vw, vh, false, nativeGpuRef.current);
    const hudEl = hudRef.current;
    if (hudEl) {
      const hud = curOverlay.hud;
      if (hud) {
        hudEl.style.display = "block";
        hudEl.style.transform = `translate3d(${hud.anchor.x}px, ${hud.anchor.y}px, 0) translate(-50%, -50%)`;
        hudEl.textContent = hud.text;
        hudEl.dataset.snapped = hud.snapped ? "1" : "0";
      } else {
        hudEl.style.display = "none";
      }
    }
  }, []);

  const requestRender = useCallback(async (scale?: number, force = false, deferRerender = false): Promise<void> => {
    if (!ronaBridge.isAvailable()) return;
    const targetScale = scale ?? computeTargetScale(stateRef.current);
    if (renderInFlightRef.current) {
      renderQueuedRef.current = true;
      queuedScaleRef.current = targetScale;
      queuedForceRef.current = queuedForceRef.current || force;
      queuedDeferRef.current = !queuedForceRef.current && deferRerender;
      await new Promise<void>((resolve) => {
        renderWaitersRef.current.push(resolve);
      });
      return;
    }
    renderInFlightRef.current = true;
    try {
      if (nativeGpuRef.current) {
        const presented = await ronaBridge.presentNativeFrame(targetScale, force, deferRerender);
        if (presented) {
          hasPresentedNativeRef.current = true;
          if (force || stateRef.current?.needs_render) {
            renderedScaleRef.current = targetScale;
          }
          pendingOverlayRef.current = null;
          return;
        }
      }
      const buf = await ronaBridge.renderFrame(targetScale);
      if (buf.byteLength < 8) return;
      const view = new DataView(buf);
      const payloadBytes = buf.byteLength - 8;
      const w = view.getUint32(payloadBytes, true);
      const h = view.getUint32(payloadBytes + 4, true);
      const rgba = new Uint8ClampedArray(buf, 0, payloadBytes);
      let stage = lastFrameRef.current;
      if (!stage) {
        const c = document.createElement("canvas");
        const cctx = c.getContext("2d");
        if (!cctx) return;
        stage = { w: 0, h: 0, canvas: c, ctx: cctx };
        lastFrameRef.current = stage;
      }
      if (stage.w !== w || stage.h !== h || !stage.imageData) {
        stage.w = w;
        stage.h = h;
        stage.canvas.width = w;
        stage.canvas.height = h;
        stage.imageData = stage.ctx.createImageData(w, h);
      }
      stage.imageData.data.set(rgba);
      stage.ctx.putImageData(stage.imageData, 0, 0);
      renderedScaleRef.current = targetScale;
      drawStage();
      pendingOverlayRef.current = null;
    } catch {
      // Abaikan kegagalan render sementara selama resize awal
    } finally {
      renderInFlightRef.current = false;
      if (renderQueuedRef.current) {
        renderQueuedRef.current = false;
        const nextScale = queuedScaleRef.current ?? computeTargetScale(stateRef.current);
        const nextForce = queuedForceRef.current;
        const nextDefer = queuedDeferRef.current;
        queuedScaleRef.current = null;
        queuedForceRef.current = false;
        queuedDeferRef.current = false;
        await requestRender(nextScale, nextForce, nextDefer);
      } else {
        const waiters = renderWaitersRef.current.splice(0);
        for (const resolve of waiters) resolve();
      }
    }
  }, [computeTargetScale, drawStage]);

  computeTargetScaleRef.current = computeTargetScale;

  zoomSettleRenderRef.current = () => {
    const latest = stateRef.current;
    if (!latest || latest.clock.is_playing) return;
    onStateRef.current(latest);
    if (nativeGpuRef.current) {
      // force=false + defer=false: hanya render ulang bila cache_key berubah (bebas kedip redundan)
      void requestRender(computeTargetScale(latest), false, false).then(() => {
        drawOverlay();
      });
    }
  };

  liveMoveHandlerRef.current = async (liveState: StudioState, isZoomStep = false, alreadyPresented = false) => {
    stateRef.current = liveState;
    // Perbarui kursor langsung di DOM tanpa menunggu siklus render React
    const el = containerRef.current;
    if (el && !spaceHeldRef.current && toolModeRef.current !== "hand") {
      el.style.cursor = CURSOR_MAP[liveState.overlay.cursor] ?? "default";
    }
    if (alreadyPresented) {
      // Sudah di-present atomik oleh send_input_and_present (1× IPC): cukup gambar overlay.
      pendingOverlayRef.current = null;
      drawOverlay();
    } else if (liveState.needs_render) {
      // Frame-locked sync: tunggu GPU selesai merender state terbaru dulu baru gambar overlay gizmo
      // di tick yang sama agar objek & bounding box 100% menempel (0 frame lag / desync saat drag cepat).
      pendingOverlayRef.current = liveState.overlay;
      await requestRender(computeTargetScale(liveState), false, false);
      drawOverlay();
    } else if (nativeGpuRef.current) {
      // Zoom/pan pada native GPU surface: present frame-locked di tick yang sama dengan overlay.
      // Saat zoom aktif, defer_rerender=true hanya dipakai bila tekstur cached menutupi seluruh view baru.
      await requestRender(computeTargetScale(liveState), false, isZoomStep);
      drawOverlay();
    } else {
      // Pan/kamera berubah pada 2D canvas: gambar ulang bitmap cached di scene_rect terbaru
      // di tick yang sama persis dengan overlay gizmo (0 frame lag / desync).
      drawStage();
      drawOverlay();
    }
    // Saat drag atau zoom aktif, sinkronkan angka Inspector/badge zoom secara throttled (~8Hz)
    if (isDraggingRef.current || isZoomStep) {
      const now = performance.now();
      if (now - lastDragStateSyncRef.current >= 120) {
        lastDragStateSyncRef.current = now;
        onStateRef.current(liveState);
      }
    }
  };

  useEffect(() => {
    // Saat drag atau zoom aktif, flushQueue sudah menjalankan render + drawOverlay secara frame-locked;
    // jangan memicu render paralel kedua dari sinkronisasi Inspector/zoom badge throttled (8Hz).
    if (isDraggingRef.current || isZoomingRef.current) return;
    if (!state) {
      drawOverlay();
      return;
    }
    if (effectiveGpu) {
      // Selama playback GPU aktif, loop atomik tick_and_present sudah merender & mempresentasikan frame.
      if (state.clock.is_playing && hasPresentedNativeRef.current) {
        drawOverlay();
        return;
      }
      const mustRerender = state.needs_render || !hasPresentedNativeRef.current;
      if (mustRerender) {
        pendingOverlayRef.current = state.overlay;
        void requestRender(computeTargetScale(state), true, false).then(() => {
          drawOverlay();
        });
      } else {
        void requestRender(computeTargetScale(state), false, isZoomingRef.current).then(() => {
          drawOverlay();
        });
      }
    } else if (state.needs_render || !lastFrameRef.current) {
      pendingOverlayRef.current = state.overlay;
      void requestRender(computeTargetScale(state), true).then(() => {
        drawOverlay();
      });
    } else {
      drawStage();
      drawOverlay();
    }
  }, [state, effectiveGpu, computeTargetScale, drawStage, drawOverlay, requestRender]);

  // Saat zoom berhenti (idle 180ms), render ulang preview versi resolusi tinggi (khusus fallback 2D non-GPU)
  useEffect(() => {
    if (!state || state.clock.is_playing || effectiveGpu) return;
    const desired = computeTargetScale(state);
    if (zoomSettleTimerRef.current !== null) {
      window.clearTimeout(zoomSettleTimerRef.current);
      zoomSettleTimerRef.current = null;
    }
    const hasFrame = effectiveGpu ? hasPresentedNativeRef.current : Boolean(lastFrameRef.current);
    if (desired !== renderedScaleRef.current && hasFrame) {
      zoomSettleTimerRef.current = window.setTimeout(() => {
        zoomSettleTimerRef.current = null;
        const latest = stateRef.current;
        if (!latest || latest.clock.is_playing) return;
        const nextScale = computeTargetScale(latest);
        if (nextScale !== renderedScaleRef.current) {
          void requestRender(nextScale, true);
        }
      }, 180);
    }
    return () => {
      if (zoomSettleTimerRef.current !== null) {
        window.clearTimeout(zoomSettleTimerRef.current);
        zoomSettleTimerRef.current = null;
      }
    };
  }, [state?.camera.zoom, state?.clock.is_playing, effectiveGpu, computeTargetScale, requestRender]);

  // Setelah scrub saat pause, lakukan polling ringan 2x agar frame video exact dari background worker langsung tampil
  useEffect(() => {
    if (!state || state.clock.is_playing || !effectiveGpu) return;
    const t1 = window.setTimeout(() => {
      const latest = stateRef.current;
      if (!latest || latest.clock.is_playing) return;
      void requestRender(computeTargetScale(latest), false, false);
    }, 120);
    const t2 = window.setTimeout(() => {
      const latest = stateRef.current;
      if (!latest || latest.clock.is_playing) return;
      void requestRender(computeTargetScale(latest), false, false);
    }, 320);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
    };
  }, [state?.clock.time, state?.clock.is_playing, effectiveGpu, computeTargetScale, requestRender]);

  useEffect(() => {
    return () => {
      if (gpuZoomSettleTimerRef.current !== null) {
        window.clearTimeout(gpuZoomSettleTimerRef.current);
        gpuZoomSettleTimerRef.current = null;
      }
    };
  }, []);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const syncLayout = () => {
      const w = Math.max(1, Math.round(el.clientWidth));
      const h = Math.max(1, Math.round(el.clientHeight));
      const dpr = window.devicePixelRatio || 1;
      if (!nativeGpuRef.current) drawStage();
      drawOverlay();
      enqueueRef.current({ type: "resize", width: w, height: h, scale_factor: dpr });
      if (nativeGpuRef.current) {
        const rect = el.getBoundingClientRect();
        void ronaBridge
          .setViewportSurfaceLayout(rect.left, rect.top, rect.width, rect.height, dpr, true)
          .catch(() => {});
      }
    };
    syncLayout();
    const ro = new ResizeObserver(syncLayout);
    ro.observe(el);
    window.addEventListener("resize", syncLayout);
    return () => {
      ro.disconnect();
      window.removeEventListener("resize", syncLayout);
      if (nativeGpuRef.current) {
        void ronaBridge
          .setViewportSurfaceLayout(0, 0, 0, 0, window.devicePixelRatio || 1, false)
          .catch(() => {});
      }
    };
  }, [effectiveGpu]);

  // Native non-passive wheel listener masuk ke antrean terpadu agar scroll kencang di Windows/WebView2 stabil
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const onWheel = (ev: WheelEvent) => {
      ev.preventDefault();
      // Normalisasi deltaMode (0 = pixel, 1 = line, 2 = page) agar konsisten antar mouse & trackpad Windows
      const scale = ev.deltaMode === 1 ? 16 : ev.deltaMode === 2 ? 400 : 1;
      const dx = ev.deltaX * scale;
      const dy = ev.deltaY * scale;
      if (dx === 0 && dy === 0) return;

      const isShiftHoriz = ev.shiftKey && !KEYMAP.zoomWheel(ev);
      if (isShiftHoriz) {
        const horiz = Math.abs(dx) > 0.5 ? dx : dy;
        enqueueRef.current({ type: "pan", delta: { x: -horiz, y: 0 } });
        return;
      }
      const isZoom = KEYMAP.zoomWheel(ev) || (Math.abs(dx) <= 1.5 && Math.abs(dy) > 0);
      if (isZoom) {
        const rect = el.getBoundingClientRect();
        const pos = { x: ev.clientX - rect.left, y: ev.clientY - rect.top };
        const scheduleZoomSettle = () => {
          if (gpuZoomSettleTimerRef.current !== null) {
            window.clearTimeout(gpuZoomSettleTimerRef.current);
          }
          gpuZoomSettleTimerRef.current = window.setTimeout(() => {
            gpuZoomSettleTimerRef.current = null;
            isZoomingRef.current = false;
            zoomSettleRenderRef.current();
          }, 80);
        };
        isZoomingRef.current = true;
        if (gpuZoomSettleTimerRef.current !== null) {
          window.clearTimeout(gpuZoomSettleTimerRef.current);
          gpuZoomSettleTimerRef.current = null;
        }
        // Trackpad pinch / smooth-scroll (delta kecil atau Ctrl+wheel): terapkan 1:1 langsung tanpa inersia buatan
        // agar tidak pernah melayang atau "ngezoom sendiri".
        const isTrackpadOrFine = ev.ctrlKey || Math.abs(dy) < 40;
        if (isTrackpadOrFine) {
          if (zoomAnimRafRef.current !== null) {
            cancelAnimationFrame(zoomAnimRafRef.current);
            zoomAnimRafRef.current = null;
          }
          pendingZoomLogRef.current = 0;
          zoomAnimLastTsRef.current = 0;
          const fineLog = Math.max(-0.2, Math.min(0.2, -dy * (ev.ctrlKey ? 0.006 : 0.0012)));
          enqueueRef.current({
            type: "zoom_at",
            pos,
            factor: Math.exp(fineLog),
          });
          scheduleZoomSettle();
          return;
        }
        // Mouse wheel diskrit: micro-glide singkat (~50ms) dengan batas ketat & batal instan saat balik arah.
        const deltaLog = Math.max(-0.22, Math.min(0.22, -dy * 0.0011));
        if (
          pendingZoomLogRef.current !== 0 &&
          Math.sign(deltaLog) !== Math.sign(pendingZoomLogRef.current)
        ) {
          pendingZoomLogRef.current = 0;
        }
        pendingZoomLogRef.current = Math.max(
          -0.35,
          Math.min(0.35, pendingZoomLogRef.current + deltaLog)
        );
        pendingZoomPosRef.current = pos;
        if (zoomAnimRafRef.current === null) {
          zoomAnimLastTsRef.current = 0;
          const stepZoom = (ts: number) => {
            zoomAnimRafRef.current = null;
            const rem = pendingZoomLogRef.current;
            if (Math.abs(rem) < 0.002) {
              pendingZoomLogRef.current = 0;
              zoomAnimLastTsRef.current = 0;
              scheduleZoomSettle();
              return;
            }
            if (queueInFlightRef.current) {
              zoomAnimRafRef.current = requestAnimationFrame(stepZoom);
              return;
            }
            const dt =
              zoomAnimLastTsRef.current > 0
                ? Math.min(0.033, Math.max(0.004, (ts - zoomAnimLastTsRef.current) / 1000))
                : 1 / 60;
            zoomAnimLastTsRef.current = ts;
            // Redaman cepat (~50ms settle) agar halus di 3-4 frame tapi langsung berhenti tepat saat scroll berhenti
            const alpha = 1 - Math.exp(-dt * 38);
            const stepLog = Math.abs(rem) < 0.006 ? rem : rem * alpha;
            pendingZoomLogRef.current = rem - stepLog;
            enqueueRef.current({
              type: "zoom_at",
              pos: pendingZoomPosRef.current,
              factor: Math.exp(stepLog),
            });
            if (Math.abs(pendingZoomLogRef.current) >= 0.002) {
              zoomAnimRafRef.current = requestAnimationFrame(stepZoom);
            } else {
              pendingZoomLogRef.current = 0;
              zoomAnimLastTsRef.current = 0;
              scheduleZoomSettle();
            }
          };
          zoomAnimRafRef.current = requestAnimationFrame(stepZoom);
        }
      } else {
        enqueueRef.current({ type: "pan", delta: { x: -dx, y: -dy } });
      }
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", onWheel);
      if (zoomAnimRafRef.current !== null) {
        cancelAnimationFrame(zoomAnimRafRef.current);
        zoomAnimRafRef.current = null;
      }
      pendingZoomLogRef.current = 0;
    };
  }, []);

  // Mode alat viewport ala Figma: Select (V), Scale (K), Hand (H) + Space+Drag pan
  const [spaceHeld, setSpaceHeld] = useState(false);
  const [localToolMode, setLocalToolMode] = useState<"select" | "scale" | "hand">("select");
  const toolMode = toolModeProp ?? localToolMode;
  const [spacePanning, setSpacePanning] = useState(false);
  const spaceHeldRef = useRef(false);
  const toolModeRef = useRef<"select" | "scale" | "hand">(toolMode);
  toolModeRef.current = toolMode;
  const selectTool = useCallback((next: "select" | "scale" | "hand") => {
    toolModeRef.current = next;
    if (onSelectTool) {
      onSelectTool(next);
    } else {
      setLocalToolMode(next);
    }
  }, [onSelectTool]);

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (isEditableEvent(ev)) return;
      if (!ev.ctrlKey && !ev.metaKey && !ev.altKey) {
        if (ev.key === "h" || ev.key === "H") {
          if (stateRef.current?.overlay?.vector_edit || stateRef.current?.overlay?.pen_drawing_armed || stateRef.current?.overlay?.direct_selection_armed) {
            enqueueRef.current({ type: "exit_vector_edit" });
          }
          selectTool("hand");
          return;
        }
        const cropActive = Boolean(stateRef.current?.overlay?.crop_edit);
        if (cropActive) {
          if (ev.key === "Enter") {
            ev.preventDefault();
            enqueueRef.current({ type: "apply_crop_edit" });
            return;
          }
          if (ev.key === "Escape") {
            ev.preventDefault();
            enqueueRef.current({ type: "cancel_crop_edit" });
            return;
          }
          return;
        }
        const sbActive = Boolean(stateRef.current?.overlay?.shape_builder);
        if (sbActive) {
          if (ev.key === "Enter") {
            ev.preventDefault();
            enqueueRef.current({ type: "apply_multi_shape_builder" });
            return;
          }
          if (ev.key === "Escape") {
            ev.preventDefault();
            enqueueRef.current({ type: "cancel_multi_shape_builder" });
            return;
          }
          return;
        }
        const veActive = Boolean(stateRef.current?.overlay?.vector_edit);
        if (veActive) {
          const k = ev.key.toLowerCase();
          if (k === "a") {
            enqueueRef.current({ type: "set_vector_tool", tool: "move" });
            return;
          }
          if (k === "v") {
            enqueueRef.current({ type: "exit_vector_edit" });
            selectTool("select");
            return;
          }
          if (k === "l") {
            enqueueRef.current({ type: "set_vector_tool", tool: "lasso" });
            return;
          }
          if (k === "p") {
            enqueueRef.current({ type: "set_vector_tool", tool: "pen" });
            return;
          }
          if (k === "b") {
            enqueueRef.current({ type: "set_vector_tool", tool: "bend" });
            return;
          }
          if (k === "c") {
            enqueueRef.current({ type: "set_vector_tool", tool: "cut" });
            return;
          }
          if (k === "g") {
            enqueueRef.current({ type: "set_vector_tool", tool: "paint" });
            return;
          }
          if (k === "e") {
            enqueueRef.current({ type: "set_vector_tool", tool: "erase" });
            return;
          }
          if (k === "m") {
            enqueueRef.current({ type: "set_vector_tool", tool: "shape_builder" });
            return;
          }
          if (k === "w" && ev.shiftKey) {
            ev.preventDefault();
            enqueueRef.current({ type: "set_vector_tool", tool: "variable_width" });
            return;
          }
          if (ev.key === "Delete" || ev.key === "Backspace") {
            ev.preventDefault();
            ev.stopPropagation();
            enqueueRef.current({ type: "delete_selected_vertices" });
            return;
          }
          if (ev.key === "Escape" || ev.key === "Enter") {
            if (isDraggingRef.current) {
              isDraggingRef.current = false;
              activePointerIdRef.current = null;
              enqueueRef.current({ type: "cancel_drag" });
              return;
            }
            ev.preventDefault();
            enqueueRef.current({ type: "exit_vector_edit" });
            return;
          }
        }
        if ((ev.key === "k" || ev.key === "K") && editorModeRef.current !== "reel") {
          if (stateRef.current?.overlay?.vector_edit || stateRef.current?.overlay?.pen_drawing_armed || stateRef.current?.overlay?.direct_selection_armed) {
            enqueueRef.current({ type: "exit_vector_edit" });
          }
          selectTool("scale");
          return;
        }
        if (ev.key === "v" || ev.key === "V") {
          if (stateRef.current?.overlay?.pen_drawing_armed || stateRef.current?.overlay?.direct_selection_armed) {
            enqueueRef.current({ type: "exit_vector_edit" });
          }
          selectTool("select");
          return;
        }
        if ((ev.key === "m" || ev.key === "M") && ev.shiftKey) {
          if ((stateRef.current?.selected?.length ?? 0) >= 2) {
            ev.preventDefault();
            selectTool("select");
            enqueueRef.current({ type: "start_multi_shape_builder" });
          }
          return;
        }
        if (ev.key === "p" || ev.key === "P") {
          ev.preventDefault();
          selectTool("select");
          enqueueRef.current({ type: "start_pen_drawing" });
          return;
        }
        if (ev.key === "a" || ev.key === "A") {
          ev.preventDefault();
          selectTool("select");
          enqueueRef.current({ type: "start_direct_selection" });
          return;
        }
        if (ev.key === "Escape") {
          if (stateRef.current?.overlay?.pen_drawing_armed) {
            ev.preventDefault();
            enqueueRef.current({ type: "exit_vector_edit" });
            return;
          }
          if (isDraggingRef.current) {
            isDraggingRef.current = false;
            setSpacePanning(false);
            if (activePointerIdRef.current !== null && containerRef.current?.hasPointerCapture(activePointerIdRef.current)) {
              containerRef.current.releasePointerCapture(activePointerIdRef.current);
            }
            activePointerIdRef.current = null;
            enqueueRef.current({ type: "cancel_drag" });
            return;
          }
          if (toolModeRef.current !== "select") {
            selectTool("select");
            return;
          }
        }
      }
      if (ev.code !== "Space") return;
      if (!spaceHeldRef.current) {
        spaceHeldRef.current = true;
        setSpaceHeld(true);
        (window as unknown as { __ronaSpacePanned?: boolean }).__ronaSpacePanned = false;
      }
    };
    const onKeyUp = (ev: KeyboardEvent) => {
      if (ev.code !== "Space") return;
      spaceHeldRef.current = false;
      setSpaceHeld(false);
      setSpacePanning(false);
    };
    const onBlur = () => {
      spaceHeldRef.current = false;
      setSpaceHeld(false);
      setSpacePanning(false);
      stopAutoPan();
      lastPointerRef.current = null;
      isManualPanRef.current = false;
      if (isDraggingRef.current) {
        isDraggingRef.current = false;
        activePointerIdRef.current = null;
        enqueueRef.current({ type: "cancel_drag" });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  const stopAutoPan = useCallback(() => {
    if (autoPanRafRef.current !== null) {
      cancelAnimationFrame(autoPanRafRef.current);
      autoPanRafRef.current = null;
    }
    autoPanLastTsRef.current = 0;
    autoPanEdgeStartTsRef.current = 0;
  }, []);

  const ensureAutoPanLoop = useCallback(() => {
    if (autoPanRafRef.current !== null) return;
    const EDGE_MARGIN = 44;
    const edgeFactor = (pos: number, size: number) => {
      if (pos < EDGE_MARGIN) return Math.min(1.0, (EDGE_MARGIN - pos) / EDGE_MARGIN);
      if (pos > size - EDGE_MARGIN) return -Math.min(1.0, (pos - (size - EDGE_MARGIN)) / EDGE_MARGIN);
      return 0;
    };
    // Kurva kecepatan tenang & halus (maks ~246 px/s) dengan ramp-in 160ms agar tidak menyentak
    const speedPxPerSec = (f: number, ramp: number) =>
      Math.sign(f) * (36 + 210 * f * f) * ramp;

    const tick = (ts: number) => {
      autoPanRafRef.current = null;
      const st = stateRef.current;
      const ptr = lastPointerRef.current;
      const el = containerRef.current;
      const activeDrag = isDraggingRef.current && !isManualPanRef.current;
      if (!st || st.clock.is_playing || !ptr || !el || !activeDrag) {
        autoPanLastTsRef.current = 0;
        autoPanEdgeStartTsRef.current = 0;
        return;
      }
      const vw = el.clientWidth;
      const vh = el.clientHeight;
      if (vw <= EDGE_MARGIN * 2 || vh <= EDGE_MARGIN * 2) {
        autoPanLastTsRef.current = 0;
        autoPanEdgeStartTsRef.current = 0;
        return;
      }
      const fx = edgeFactor(ptr.x, vw);
      const fy = edgeFactor(ptr.y, vh);
      if (fx === 0 && fy === 0) {
        autoPanLastTsRef.current = 0;
        autoPanEdgeStartTsRef.current = 0;
        return;
      }
      if (autoPanEdgeStartTsRef.current === 0) {
        autoPanEdgeStartTsRef.current = ts;
      }
      const ramp = Math.min(1.0, Math.max(0.15, (ts - autoPanEdgeStartTsRef.current) / 160));
      if (!queueInFlightRef.current && queueRef.current.length === 0) {
        const dt =
          autoPanLastTsRef.current > 0
            ? Math.min(0.033, Math.max(0.006, (ts - autoPanLastTsRef.current) / 1000))
            : 1 / 60;
        autoPanLastTsRef.current = ts;
        const dx = speedPxPerSec(fx, ramp) * dt;
        const dy = speedPxPerSec(fy, ramp) * dt;
        // Masukkan [pan, pointer_move] berurutan dalam satu batch atomik (1 render per tick)
        queueRef.current.push({ type: "pan", delta: { x: dx, y: dy } });
        queueRef.current.push({
          type: "pointer_move",
          pos: { x: ptr.x, y: ptr.y },
          modifiers: ptr.modifiers,
        });
        void flushQueue();
      } else if (autoPanLastTsRef.current === 0) {
        autoPanLastTsRef.current = ts;
      }
      autoPanRafRef.current = requestAnimationFrame(tick);
    };

    autoPanRafRef.current = requestAnimationFrame(tick);
  }, []);

  useEffect(() => () => stopAutoPan(), [stopAutoPan]);

  const buildModifiers = (ev: React.PointerEvent): Modifiers => ({
    ...(keymap
      ? {
          additive_select: keyActive(ev, keymap.additive_select),
          constrain: keyActive(ev, keymap.constrain),
          from_center: keyActive(ev, keymap.from_center),
          bypass_snap: keyActive(ev, keymap.bypass_snap),
          edit_pivot: keyActive(ev, keymap.edit_pivot ?? "alt"),
        }
      : getModifiers(ev)),
    scale_mode: toolModeRef.current === "scale",
  });

  const getLocalPos = (ev: React.PointerEvent | React.WheelEvent) => {
    const rect = containerRef.current!.getBoundingClientRect();
    return { x: ev.clientX - rect.left, y: ev.clientY - rect.top };
  };

  const isPlaying = Boolean(state?.clock.is_playing);
  const overlay = state?.overlay;
  const activeCursor = isPlaying ? "default" : (overlay?.cursor ?? "default");

  return (
    <section
      ref={containerRef}
      style={{ cursor: spacePanning ? "grabbing" : isPlaying ? "default" : (spaceHeld || toolMode === "hand") ? "grab" : (CURSOR_MAP[activeCursor] ?? "default") }}
      className={`relative h-full w-full overflow-hidden ${nativeGpu ? "bg-transparent" : "bg-[radial-gradient(#27272a_1px,transparent_1px)] [background-size:16px_16px] bg-zinc-950"}`}
      onPointerDown={(ev) => {
        if (zoomAnimRafRef.current !== null) {
          cancelAnimationFrame(zoomAnimRafRef.current);
          zoomAnimRafRef.current = null;
        }
        pendingZoomLogRef.current = 0;
        zoomAnimLastTsRef.current = 0;
        const playingNow = Boolean(stateRef.current?.clock.is_playing);
        const isSpacePan = (spaceHeldRef.current || toolModeRef.current === "hand") && ev.button === 0;
        const isPanAction = KEYMAP.panPointer(ev) || isSpacePan;
        if (playingNow && !isPanAction) return;
        isDraggingRef.current = true;
        isManualPanRef.current = isPanAction;
        activePointerIdRef.current = ev.pointerId;
        ev.currentTarget.setPointerCapture(ev.pointerId);
        if (isSpacePan) {
          setSpacePanning(true);
          (window as unknown as { __ronaSpacePanned?: boolean }).__ronaSpacePanned = true;
        }
        const pos = getLocalPos(ev);
        const modifiers = buildModifiers(ev);
        lastPointerRef.current = { x: pos.x, y: pos.y, modifiers };
        enqueueInput({
          type: "pointer_down",
          pos,
          pan: isPanAction,
          modifiers,
        });
      }}
      onPointerMove={(ev) => {
        if (stateRef.current?.clock.is_playing && !isDraggingRef.current) return;
        const pos = getLocalPos(ev);
        const modifiers = buildModifiers(ev);
        lastPointerRef.current = { x: pos.x, y: pos.y, modifiers };
        enqueueInput({
          type: "pointer_move",
          pos,
          modifiers,
        });
        if (isDraggingRef.current && !isManualPanRef.current) {
          ensureAutoPanLoop();
        }
      }}
      onPointerLeave={() => {
        if (!isDraggingRef.current) {
          lastPointerRef.current = null;
          stopAutoPan();
        }
      }}
      onPointerCancel={(ev) => {
        if (!isDraggingRef.current) return;
        isDraggingRef.current = false;
        isManualPanRef.current = false;
        activePointerIdRef.current = null;
        stopAutoPan();
        setSpacePanning(false);
        if (ev.currentTarget.hasPointerCapture(ev.pointerId)) {
          ev.currentTarget.releasePointerCapture(ev.pointerId);
        }
        enqueueInput({ type: "cancel_drag" });
      }}
      onPointerUp={(ev) => {
        if (stateRef.current?.clock.is_playing && !isDraggingRef.current) return;
        isDraggingRef.current = false;
        isManualPanRef.current = false;
        activePointerIdRef.current = null;
        stopAutoPan();
        setSpacePanning(false);
        if (ev.currentTarget.hasPointerCapture(ev.pointerId)) {
          ev.currentTarget.releasePointerCapture(ev.pointerId);
        }
        const pos = getLocalPos(ev);
        const modifiers = buildModifiers(ev);
        lastPointerRef.current = { x: pos.x, y: pos.y, modifiers };
        enqueueInput({
          type: "pointer_up",
          pos,
          modifiers,
        });
        // Setelah drag selesai, perbarui ke 2x SSAA saat idle (force=false otomatis cek cache_key)
        const latest = stateRef.current;
        if (latest && !latest.clock.is_playing) {
          const targetScale = computeTargetScale(latest);
          if (nativeGpuRef.current) {
            void requestRender(targetScale, false, false).then(() => {
              drawOverlay();
            });
          } else if (latest.needs_render || targetScale !== renderedScaleRef.current) {
            void requestRender(targetScale, true);
          } else {
            drawStage();
            drawOverlay();
          }
        }
      }}
    >
      {!ronaBridge.isNativeDesktop() && (
        <canvas
          ref={webGpuCanvasRef}
          data-rona-webgpu="true"
          className={`pointer-events-none absolute inset-0 h-full w-full ${webGpuActive ? "opacity-100" : "opacity-0"}`}
        />
      )}

      {!effectiveGpu && (
        <canvas ref={canvasRef} className="pointer-events-none absolute inset-0 h-full w-full" />
      )}

      <canvas
        ref={overlayCanvasRef}
        className="pointer-events-none absolute inset-0 h-full w-full"
      />

      {/* Gizmo HUD diperbarui langsung via ref pada hot-path pointer_move (nol re-render React) */}
      <div
        ref={hudRef}
        style={{ display: "none" }}
        data-snapped="0"
        className="mono pointer-events-none absolute left-0 top-0 rounded-md border border-white/25 bg-zinc-900/90 px-2 py-0.5 text-[11px] font-medium text-zinc-100 shadow-md backdrop-blur-sm data-[snapped=1]:border-zinc-200 data-[snapped=1]:bg-zinc-100 data-[snapped=1]:text-zinc-950"
      />

      {isBuffering && (
        <div
          role="status"
          aria-live="polite"
          className="pointer-events-none absolute top-3 left-1/2 z-40 flex -translate-x-1/2 items-center gap-2 rounded-full border border-zinc-700/80 bg-zinc-950/90 px-3 py-1 text-[11px] font-medium text-zinc-200 shadow-lg backdrop-blur-md"
        >
          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-zinc-100" />
          <span>Buffering frame...</span>
        </div>
      )}

      {toastText && !isBuffering && (
        <div
          role={toastIsError ? "alert" : "status"}
          aria-live="polite"
          className={`pointer-events-auto absolute top-3 left-1/2 z-40 flex max-w-[min(420px,calc(100%-24px))] -translate-x-1/2 items-center gap-2 rounded-full border px-3 py-1 text-[11px] font-medium shadow-lg backdrop-blur-md transition-opacity ${
            toastIsError
              ? "border-rose-500/40 bg-rose-950/90 text-rose-100"
              : "border-zinc-700/80 bg-zinc-950/90 text-zinc-200"
          }`}
        >
          <span className="truncate">{toastText}</span>
          <button
            type="button"
            onClick={() => setToastText(null)}
            aria-label="Dismiss status"
            className="shrink-0 cursor-pointer rounded-full px-1 text-xs leading-none opacity-70 hover:opacity-100"
          >
            ×
          </button>
        </div>
      )}

      {editorMode === "reel" && activeTrack && state && (() => {
        const quad = draftQuad ?? activeTrack.reference_quad;
        const cam = state.camera;
        const sw = state.scene.width;
        const sh = state.scene.height;
        const toScreen = (pt: [number, number]): [number, number] => [
          pt[0] * sw * cam.zoom + cam.pan.x,
          pt[1] * sh * cam.zoom + cam.pan.y,
        ];
        const tl = toScreen(quad.tl);
        const tr = toScreen(quad.tr);
        const br = toScreen(quad.br);
        const bl = toScreen(quad.bl);
        const corners: { key: keyof MotionTrackQuad; pos: [number, number]; label: string }[] = [
          { key: "tl", pos: tl, label: "TL" },
          { key: "tr", pos: tr, label: "TR" },
          { key: "br", pos: br, label: "BR" },
          { key: "bl", pos: bl, label: "BL" },
        ];
        const cx = (tl[0] + tr[0] + br[0] + bl[0]) * 0.25;
        const cy = (tl[1] + tr[1] + br[1] + bl[1]) * 0.25;
        const eventToNorm = (ev: React.PointerEvent): [number, number] | null => {
          const rect = containerRef.current?.getBoundingClientRect();
          if (!rect || sw <= 0 || sh <= 0 || cam.zoom <= 0) return null;
          const sx = ev.clientX - rect.left;
          const sy = ev.clientY - rect.top;
          return [
            (sx - cam.pan.x) / (sw * cam.zoom),
            (sy - cam.pan.y) / (sh * cam.zoom),
          ];
        };
        const updateCornerFromEvent = (key: keyof MotionTrackQuad, ev: React.PointerEvent): MotionTrackQuad => {
          const pt = eventToNorm(ev);
          if (!pt) return quad;
          const nx = Math.max(0, Math.min(1, pt[0]));
          const ny = Math.max(0, Math.min(1, pt[1]));
          const minSpan = 0.03;
          let left = Math.min(quad.tl[0], quad.bl[0]);
          let right = Math.max(quad.tr[0], quad.br[0]);
          let top = Math.min(quad.tl[1], quad.tr[1]);
          let bottom = Math.max(quad.bl[1], quad.br[1]);
          if (key === "tl") {
            left = Math.min(nx, right - minSpan);
            top = Math.min(ny, bottom - minSpan);
          } else if (key === "tr") {
            right = Math.max(nx, left + minSpan);
            top = Math.min(ny, bottom - minSpan);
          } else if (key === "br") {
            right = Math.max(nx, left + minSpan);
            bottom = Math.max(ny, top + minSpan);
          } else if (key === "bl") {
            left = Math.min(nx, right - minSpan);
            bottom = Math.max(ny, top + minSpan);
          }
          return {
            tl: [left, top],
            tr: [right, top],
            br: [right, bottom],
            bl: [left, bottom],
          };
        };
        const translateQuadFromEvent = (ev: React.PointerEvent): MotionTrackQuad => {
          const drag = draggingBodyRef.current;
          const pt = eventToNorm(ev);
          if (!drag || !pt) return quad;
          const orig = drag.origin;
          const xs = [orig.tl[0], orig.tr[0], orig.br[0], orig.bl[0]];
          const ys = [orig.tl[1], orig.tr[1], orig.br[1], orig.bl[1]];
          const minDx = -Math.min(...xs);
          const maxDx = 1 - Math.max(...xs);
          const minDy = -Math.min(...ys);
          const maxDy = 1 - Math.max(...ys);
          const dx = Math.max(minDx, Math.min(maxDx, pt[0] - drag.startNx));
          const dy = Math.max(minDy, Math.min(maxDy, pt[1] - drag.startNy));
          return {
            tl: [orig.tl[0] + dx, orig.tl[1] + dy],
            tr: [orig.tr[0] + dx, orig.tr[1] + dy],
            br: [orig.br[0] + dx, orig.br[1] + dy],
            bl: [orig.bl[0] + dx, orig.bl[1] + dy],
          };
        };
        const beginBodyDrag = (ev: React.PointerEvent) => {
          const pt = eventToNorm(ev);
          if (!pt) return;
          ev.stopPropagation();
          ev.currentTarget.setPointerCapture(ev.pointerId);
          draggingBodyRef.current = { startNx: pt[0], startNy: pt[1], origin: quad };
          setDraftQuad(quad);
        };
        const moveBodyDrag = (ev: React.PointerEvent) => {
          if (!draggingBodyRef.current) return;
          ev.stopPropagation();
          setDraftQuad(translateQuadFromEvent(ev));
        };
        const endBodyDrag = (ev: React.PointerEvent) => {
          if (!draggingBodyRef.current) return;
          ev.stopPropagation();
          const nextQuad = translateQuadFromEvent(ev);
          draggingBodyRef.current = null;
          setDraftQuad(null);
          onUpdateTrackQuad?.(activeTrack.id, nextQuad);
        };
        const topY = Math.min(tl[1], tr[1], br[1], bl[1]);
        const leftX = Math.min(tl[0], tr[0], br[0], bl[0]);
        return (
          <div className="pointer-events-none absolute inset-0 z-30 overflow-hidden">
            <svg className="h-full w-full">
              <polygon
                points={`${tl[0]},${tl[1]} ${tr[0]},${tr[1]} ${br[0]},${br[1]} ${bl[0]},${bl[1]}`}
                fill="rgba(244, 244, 245, 0.08)"
                stroke="#f4f4f5"
                strokeWidth={1.5}
                strokeDasharray="4 3"
                className="pointer-events-auto cursor-move"
                onPointerDown={beginBodyDrag}
                onPointerMove={moveBodyDrag}
                onPointerUp={endBodyDrag}
              />
              <line x1={cx - 8} y1={cy} x2={cx + 8} y2={cy} stroke="#f4f4f5" strokeWidth={1.25} />
              <line x1={cx} y1={cy - 8} x2={cx} y2={cy + 8} stroke="#f4f4f5" strokeWidth={1.25} />
            </svg>

            {/* Compact status pill above track box */}
            <div
              style={{ left: Math.max(8, leftX), top: Math.max(8, topY - 26) }}
              className="pointer-events-none absolute flex items-center gap-1.5 rounded-[5px] border border-[#2a2a33] bg-[#141418]/92 px-2 py-0.5 text-[10px] font-medium text-[#e4e4e7] shadow-lg backdrop-blur-sm"
            >
              <span>{activeTrack.name}</span>
              <span className="text-[#7e7e88]">·</span>
              <span className="font-mono text-[#a1a1aa]">
                {activeTrack.sample_count > 0
                  ? `${activeTrack.sample_count}f tracked`
                  : "Drag box to target"}
              </span>
            </div>

            {/* Center move handle */}
            <div
              role="button"
              aria-label="Move track region"
              style={{ left: cx, top: cy }}
              onPointerDown={beginBodyDrag}
              onPointerMove={moveBodyDrag}
              onPointerUp={endBodyDrag}
              className="pointer-events-auto absolute -ml-2.5 -mt-2.5 flex h-5 w-5 cursor-move items-center justify-center rounded-full border border-[#f4f4f5]/80 bg-[#141418]/80 shadow-md"
              title="Drag to move tracking region"
            >
              <span className="h-1.5 w-1.5 rounded-full bg-[#f4f4f5]" />
            </div>

            {corners.map(({ key, pos, label }) => (
              <div
                key={key}
                role="slider"
                aria-label={`Track corner ${label}`}
                style={{ left: pos[0], top: pos[1] }}
                onPointerDown={(ev) => {
                  ev.stopPropagation();
                  ev.currentTarget.setPointerCapture(ev.pointerId);
                  draggingCornerRef.current = key;
                  setDraftQuad(quad);
                }}
                onPointerMove={(ev) => {
                  if (draggingCornerRef.current !== key) return;
                  ev.stopPropagation();
                  setDraftQuad(updateCornerFromEvent(key, ev));
                }}
                onPointerUp={(ev) => {
                  if (draggingCornerRef.current !== key) return;
                  ev.stopPropagation();
                  const nextQuad = updateCornerFromEvent(key, ev);
                  draggingCornerRef.current = null;
                  setDraftQuad(null);
                  onUpdateTrackQuad?.(activeTrack.id, nextQuad);
                }}
                className="pointer-events-auto absolute -ml-1.5 -mt-1.5 flex h-3 w-3 cursor-grab items-center justify-center rounded-[3px] border border-[#09090b] bg-[#f4f4f5] shadow-md active:cursor-grabbing"
                title={`Drag ${label} corner`}
              />
            ))}
          </div>
        );
      })()}

    </section>
  );
}
