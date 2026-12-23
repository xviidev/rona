import { useCallback, useEffect, useRef, useState } from "react";
import { isEditableEvent } from "@/lib/editable-target";
import { ronaBridge } from "@/lib/rona-bridge";
import { mountWebGpuRonaEngine } from "@/lib/wasm-engine-loader";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  BendToolIcon,
  Cancel01Icon,
  Cursor01Icon,
  DashedLineCircleIcon,
  EraserIcon,
  PaintBucketIcon,
  PenTool01Icon,
  Scissor01Icon,
  Shapes01Icon,
  SlidersHorizontalIcon,
} from "@hugeicons/core-free-icons";
import { Button, IconButton } from "@/components/ui/button";
import type { KeymapConfig, Modifiers, OverlayFrame, StudioState, VectorEditTool, ViewportInput } from "@/lib/rona-types";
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
  keymap?: KeymapConfig;
  onState: (next: StudioState) => void;
  onInput: (input: ViewportInput) => Promise<StudioState | null>;
}

function keyActive(ev: { shiftKey: boolean; altKey: boolean; ctrlKey: boolean; metaKey: boolean }, choice: string): boolean {
  if (choice === "shift") return ev.shiftKey;
  if (choice === "alt") return ev.altKey;
  if (choice === "ctrl") return ev.ctrlKey || ev.metaKey;
  if (choice === "meta") return ev.metaKey;
  return false;
}

export function ViewportStage({ state, nativeGpu = false, editorMode = "forma", statusText, keymap, onState, onInput }: ViewportStageProps) {
  const containerRef = useRef<HTMLElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const overlayCanvasRef = useRef<HTMLCanvasElement>(null);
  const hudRef = useRef<HTMLDivElement>(null);
  const isDraggingRef = useRef(false);
  const activePointerIdRef = useRef<number | null>(null);
  const lastDragStateSyncRef = useRef(0);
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
  const liveMoveHandlerRef = useRef<(nextState: StudioState) => Promise<void>>(async () => {});

  const flushQueue = async () => {
    if (queueInFlightRef.current) return;
    queueInFlightRef.current = true;
    try {
      while (queueRef.current.length > 0) {
        const next = queueRef.current.shift()!;
        if (next.type === "zoom_at") {
          next.factor = Math.max(0.35, Math.min(2.85, next.factor));
        }
        const liveState = await onInputRef.current(next);
        if (next.type === "pointer_move" && liveState) {
          await liveMoveHandlerRef.current(liveState);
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
    if (input.type === "zoom_at" || input.type === "pan") {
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
  const lastFrameRef = useRef<{ w: number; h: number; bitmap: ImageBitmap } | null>(null);
  const renderedScaleRef = useRef(1);
  const queuedScaleRef = useRef<number | null>(null);
  const queuedForceRef = useRef(false);
  const renderWaitersRef = useRef<Array<() => void>>([]);
  const webGpuCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const [webGpuActive, setWebGpuActive] = useState(false);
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
    const maxEdge = Math.max(st.scene.width || 1, st.scene.height || 1);
    // Saat playback atau drag/resize aktif, batasi sisi terpanjang preview ke 720px (seperti preview_dims_for_canvas egui)
    // agar GPU readback + IPC + createImageBitmap ~7x lebih cepat dan elemen menempel erat ke gizmo.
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
      ctx.drawImage(lastFrameRef.current.bitmap, sr.min_x, sr.min_y, sw, sh);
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
    drawOverlayCanvas(ctx, curOverlay, vw, vh, false);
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

  const requestRender = useCallback(async (scale?: number, force = false): Promise<void> => {
    if (!ronaBridge.isAvailable()) return;
    const targetScale = scale ?? computeTargetScale(stateRef.current);
    if (renderInFlightRef.current) {
      renderQueuedRef.current = true;
      queuedScaleRef.current = targetScale;
      queuedForceRef.current = queuedForceRef.current || force;
      await new Promise<void>((resolve) => {
        renderWaitersRef.current.push(resolve);
      });
      return;
    }
    renderInFlightRef.current = true;
    try {
      if (nativeGpuRef.current) {
        const presented = await ronaBridge.presentNativeFrame(targetScale, force);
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
      const imgData = new ImageData(rgba, w, h);
      const bmp = await createImageBitmap(imgData);
      lastFrameRef.current?.bitmap.close();
      lastFrameRef.current = { w, h, bitmap: bmp };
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
        queuedScaleRef.current = null;
        queuedForceRef.current = false;
        await requestRender(nextScale, nextForce);
      } else {
        const waiters = renderWaitersRef.current.splice(0);
        for (const resolve of waiters) resolve();
      }
    }
  }, [computeTargetScale, drawStage]);

  liveMoveHandlerRef.current = async (liveState: StudioState) => {
    stateRef.current = liveState;
    // Perbarui kursor langsung di DOM tanpa menunggu siklus render React
    const el = containerRef.current;
    if (el && !spaceHeldRef.current && toolModeRef.current !== "hand") {
      el.style.cursor = CURSOR_MAP[liveState.overlay.cursor] ?? "default";
    }
    if (liveState.needs_render) {
      // Frame-locked sync: tunggu GPU selesai merender state terbaru dulu baru gambar overlay gizmo
      // di tick yang sama agar objek & bounding box 100% menempel (0 frame lag / desync saat drag cepat).
      pendingOverlayRef.current = liveState.overlay;
      await requestRender(computeTargetScale(liveState), false);
      drawOverlay();
    } else if (nativeGpuRef.current) {
      // Pan/kamera berubah pada native GPU surface: present ulang tekstur cached di posisi scene_rect terbaru
      // sebelum menggambar overlay agar kanvas & gizmo 100% menempel.
      await requestRender(computeTargetScale(liveState), false);
      drawOverlay();
    } else {
      // Pan/kamera berubah pada 2D canvas: gambar ulang bitmap cached di scene_rect terbaru
      // di tick yang sama persis dengan overlay gizmo (0 frame lag / desync).
      drawStage();
      drawOverlay();
    }
    // Saat drag aktif, sinkronkan angka Inspector secara throttled (~8Hz) agar React tree tetap ringan
    if (isDraggingRef.current) {
      const now = performance.now();
      if (now - lastDragStateSyncRef.current >= 120) {
        lastDragStateSyncRef.current = now;
        onStateRef.current(liveState);
      }
    }
  };

  useEffect(() => {
    // Saat drag aktif, flushQueue sudah menjalankan render + drawOverlay secara frame-locked;
    // jangan memicu render paralel kedua dari sinkronisasi Inspector throttled (8Hz).
    if (isDraggingRef.current) return;
    if (!state) {
      drawOverlay();
      return;
    }
    if (effectiveGpu) {
      const mustRerender = state.needs_render || !hasPresentedNativeRef.current;
      if (mustRerender) {
        pendingOverlayRef.current = state.overlay;
        void requestRender(computeTargetScale(state), true).then(() => {
          drawOverlay();
        });
      } else {
        void requestRender(computeTargetScale(state), false).then(() => {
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

  // Saat zoom berhenti (idle 180ms), render ulang preview versi resolusi tinggi (1.5x–3x) agar vektor & teks tajam
  useEffect(() => {
    if (!state || state.clock.is_playing) return;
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
        enqueueRef.current({ type: "zoom_at", pos, factor: Math.exp(-dy * 0.0018) });
      } else {
        enqueueRef.current({ type: "pan", delta: { x: -dx, y: -dy } });
      }
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  // Mode alat viewport ala Figma: Select (V), Scale (K), Hand (H) + Space+Drag pan
  const [spaceHeld, setSpaceHeld] = useState(false);
  const [toolMode, setToolMode] = useState<"select" | "scale" | "hand">("select");
  const [spacePanning, setSpacePanning] = useState(false);
  const [vectorMoreOpen, setVectorMoreOpen] = useState(false);
  const spaceHeldRef = useRef(false);
  const toolModeRef = useRef<"select" | "scale" | "hand">("select");
  const selectTool = useCallback((next: "select" | "scale" | "hand") => {
    toolModeRef.current = next;
    setToolMode(next);
  }, []);

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (isEditableEvent(ev)) return;
      if (!ev.ctrlKey && !ev.metaKey && !ev.altKey) {
        if (ev.key === "h" || ev.key === "H") {
          selectTool("hand");
          return;
        }
        const veActive = Boolean(stateRef.current?.overlay?.vector_edit);
        if (veActive) {
          const k = ev.key.toLowerCase();
          if (k === "v") {
            enqueueRef.current({ type: "set_vector_tool", tool: "move" });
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
        if (ev.key === "k" || ev.key === "K") {
          selectTool("scale");
          return;
        }
        if (ev.key === "v" || ev.key === "V") {
          selectTool("select");
          return;
        }
        if (ev.key === "Escape") {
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
        const playingNow = Boolean(stateRef.current?.clock.is_playing);
        const isSpacePan = (spaceHeldRef.current || toolModeRef.current === "hand") && ev.button === 0;
        const isPanAction = KEYMAP.panPointer(ev) || isSpacePan;
        if (playingNow && !isPanAction) return;
        isDraggingRef.current = true;
        activePointerIdRef.current = ev.pointerId;
        ev.currentTarget.setPointerCapture(ev.pointerId);
        if (isSpacePan) {
          setSpacePanning(true);
          (window as unknown as { __ronaSpacePanned?: boolean }).__ronaSpacePanned = true;
        }
        enqueueInput({
          type: "pointer_down",
          pos: getLocalPos(ev),
          pan: KEYMAP.panPointer(ev) || isSpacePan,
          modifiers: {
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
          },
        });
      }}
      onPointerMove={(ev) => {
        if (stateRef.current?.clock.is_playing && !isDraggingRef.current) return;
        enqueueInput({
          type: "pointer_move",
          pos: getLocalPos(ev),
          modifiers: {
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
          },
        });
      }}
      onPointerCancel={(ev) => {
        if (!isDraggingRef.current) return;
        isDraggingRef.current = false;
        activePointerIdRef.current = null;
        setSpacePanning(false);
        if (ev.currentTarget.hasPointerCapture(ev.pointerId)) {
          ev.currentTarget.releasePointerCapture(ev.pointerId);
        }
        enqueueInput({ type: "cancel_drag" });
      }}
      onPointerUp={(ev) => {
        if (stateRef.current?.clock.is_playing && !isDraggingRef.current) return;
        isDraggingRef.current = false;
        activePointerIdRef.current = null;
        setSpacePanning(false);
        if (ev.currentTarget.hasPointerCapture(ev.pointerId)) {
          ev.currentTarget.releasePointerCapture(ev.pointerId);
        }
        enqueueInput({
          type: "pointer_up",
          pos: getLocalPos(ev),
          modifiers: {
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
          },
        });
        // Setelah drag selesai, render ulang di resolusi tajam penuh hanya bila skala berubah atau scene kotor
        const latest = stateRef.current;
        if (latest && !latest.clock.is_playing) {
          const targetScale = computeTargetScale(latest);
          if (latest.needs_render || targetScale !== renderedScaleRef.current) {
            void requestRender(targetScale, true);
          } else if (!nativeGpuRef.current) {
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

      {/* Floating Vector Edit Toolbar (Figma-style monochrome pill) */}
      {!isPlaying && overlay?.vector_edit && (
        <div
          onPointerDown={(ev) => ev.stopPropagation()}
          className="absolute bottom-4 left-1/2 z-30 flex -translate-x-1/2 items-center gap-1 rounded-xl border border-[#2a2a33] bg-[#141417]/95 p-1 shadow-xl backdrop-blur"
        >
          {(
            [
              ["move", "Move", "V", Cursor01Icon],
              ["lasso", "Lasso", "L", DashedLineCircleIcon],
              ["pen", "Pen", "P", PenTool01Icon],
              ["paint", "Paint", "G", PaintBucketIcon],
              ["bend", "Bend", "B", BendToolIcon],
              ["cut", "Cut", "C", Scissor01Icon],
              ["erase", "Erase", "E", EraserIcon],
            ] as const satisfies readonly (readonly [VectorEditTool, string, string, typeof Cursor01Icon])[]
          ).map(([toolId, label, shortcut, icon]) => {
            const active = overlay.vector_edit?.tool === toolId;
            return (
              <Button
                key={toolId}
                variant={active ? "primary" : "ghost"}
                size="sm"
                title={`${label} (${shortcut})`}
                onClick={() => {
                  setVectorMoreOpen(false);
                  enqueueInput({ type: "set_vector_tool", tool: toolId });
                }}
                className="h-7 gap-1.5 px-2.5 text-[11px]"
              >
                <HugeiconsIcon icon={icon} size={13} strokeWidth={1.8} />
                <span>{label}</span>
              </Button>
            );
          })}
          <div className="relative">
            <Button
              variant={
                overlay.vector_edit.tool === "shape_builder" ||
                overlay.vector_edit.tool === "variable_width"
                  ? "primary"
                  : "ghost"
              }
              size="sm"
              title="More vector tools"
              onClick={() => setVectorMoreOpen((v) => !v)}
              className="h-7 gap-1 px-2 text-[11px]"
            >
              <span>More</span>
              <HugeiconsIcon icon={ArrowDown01Icon} size={11} strokeWidth={1.9} />
            </Button>
            {vectorMoreOpen && (
              <div className="absolute bottom-full right-0 mb-2 w-48 rounded-lg border border-[#2a2a33] bg-[#141417]/98 p-1 shadow-2xl backdrop-blur">
                {(
                  [
                    ["shape_builder", "Shape builder", "M", Shapes01Icon],
                    ["variable_width", "Variable width", "Shift+W", SlidersHorizontalIcon],
                  ] as const satisfies readonly (readonly [VectorEditTool, string, string, typeof Shapes01Icon])[]
                ).map(([toolId, label, shortcut, icon]) => {
                  const active = overlay.vector_edit?.tool === toolId;
                  return (
                    <Button
                      key={toolId}
                      variant={active ? "primary" : "ghost"}
                      size="sm"
                      onClick={() => {
                        setVectorMoreOpen(false);
                        enqueueInput({ type: "set_vector_tool", tool: toolId });
                      }}
                      className="h-7 w-full justify-between px-2 text-[11px]"
                    >
                      <span className="inline-flex items-center gap-1.5">
                        <HugeiconsIcon icon={icon} size={13} strokeWidth={1.8} />
                        <span>{label}</span>
                      </span>
                      <span className={`font-mono text-[10px] ${active ? "text-[#09090b]/70" : "text-[#71717a]"}`}>
                        {shortcut}
                      </span>
                    </Button>
                  );
                })}
              </div>
            )}
          </div>
          <div className="mx-0.5 h-4 w-px bg-[#2a2a33]" />
          <IconButton
            size="sm"
            title="Done (Esc)"
            onClick={() => {
              setVectorMoreOpen(false);
              enqueueInput({ type: "exit_vector_edit" });
            }}
            className="h-7 w-7 text-[#a1a1aa] hover:text-[#fafafa]"
          >
            <HugeiconsIcon icon={Cancel01Icon} size={13} strokeWidth={1.9} />
          </IconButton>
        </div>
      )}

      {/* Viewport Status & Tool Pill: di mode Reel diletakkan di atas agar tidak bertumpuk dengan tombol Play bawah */}
      {!isPlaying && !overlay?.vector_edit && (
      <div
        onPointerDown={(ev) => ev.stopPropagation()}
        className={`mono absolute left-1/2 z-20 flex max-w-[calc(100%-24px)] -translate-x-1/2 items-center gap-2 rounded-full border border-[#202026] bg-[#141417]/90 px-3 py-1 text-[11px] text-[#8a8a93] backdrop-blur ${editorMode === "reel" ? "top-3" : "bottom-4"}`}
      >
        <button
          type="button"
          title="Zoom 100% (Shift+0)"
          onClick={() => enqueueInput({ type: "set_zoom", zoom: 1 })}
          className="cursor-pointer text-[#fafafa] transition-colors hover:text-white"
        >
          {Math.round((state?.camera.zoom ?? 1) * 100)}%
        </button>
        <span className="text-[#52525b]">•</span>
        <button
          type="button"
          title="Pas-kan kanvas ke layar (0 / Shift+1)"
          onClick={() => enqueueInput({ type: "fit_scene", padding_px: 32 })}
          className="cursor-pointer transition-colors hover:text-[#fafafa]"
        >
          Fit
        </button>
        <span className="text-[#52525b]">•</span>
        <div className="inline-flex items-center gap-0.5 rounded-full bg-[#1c1c22] p-0.5">
          {(
            [
              ["select", "V", "Select (V)"],
              ["scale", "K", "Scale Proporsional ala Figma (K)"],
              ["hand", "H", "Hand / Pan (H)"],
            ] as const
          ).map(([id, keyLabel, title]) => (
            <button
              key={id}
              type="button"
              title={title}
              onClick={() => selectTool(id)}
              className={`cursor-pointer rounded-full px-1.5 py-0.5 text-[10px] font-semibold transition-colors ${
                toolMode === id
                  ? id === "scale"
                    ? "bg-[#f4f4f5] text-[#09090b]"
                    : "bg-[#25252e] text-[#fafafa]"
                  : "text-[#8a8a93] hover:text-[#fafafa]"
              }`}
            >
              {keyLabel}
            </button>
          ))}
        </div>
        <span className="text-[#52525b]">•</span>
        <span>
          {state?.scene.width ?? 1280}×{state?.scene.height ?? 720}
        </span>
        <span className="text-[#52525b]">•</span>
        <span title={statusText} className={`max-w-[280px] truncate ${/gagal|error|tidak tersedia|belum didukung/i.test(statusText) ? "text-rose-400" : "text-[#d4d4d8]"}`}>{statusText}</span>
      </div>
      )}
    </section>
  );
}
