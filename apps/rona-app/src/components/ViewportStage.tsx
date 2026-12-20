import { useCallback, useEffect, useRef, useState } from "react";
import { ronaBridge } from "@/lib/rona-bridge";
import type { KeymapConfig, Modifiers, OverlayBox, OverlayFrame, StudioState, ViewportInput } from "@/lib/rona-types";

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

interface GuideStyle {
  stroke: string;
  dash?: number[];
  halo?: boolean;
}

const GUIDE_STYLE: Record<string, GuideStyle> = {
  scene_center: { stroke: "rgba(250,250,250,0.92)", halo: true },
  object_center: { stroke: "rgba(250,250,250,0.92)", halo: true },
  angle_snap: { stroke: "rgba(250,250,250,0.92)", halo: true },
  scene_edge: { stroke: "rgba(228,228,231,0.82)", dash: [4, 3], halo: true },
  object_edge: { stroke: "rgba(228,228,231,0.82)", dash: [4, 3], halo: true },
  equal_spacing: { stroke: "rgba(250,250,250,0.92)", dash: [2, 2], halo: true },
  equal_size: { stroke: "rgba(250,250,250,0.92)", dash: [3, 2], halo: true },
  safe_area: { stroke: "rgba(161,161,170,0.55)", dash: [6, 4], halo: false },
  grid: { stroke: "rgba(113,113,122,0.32)", halo: false },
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

function snapHalfPx(v: number): number {
  return Math.floor(v) + 0.5;
}

function traceBoxPath(ctx: CanvasRenderingContext2D, box: OverlayBox): void {
  const c = box.corners;
  if (c.length < 4) return;
  ctx.beginPath();
  ctx.moveTo(c[0].x, c[0].y);
  for (let i = 1; i < c.length; i++) {
    ctx.lineTo(c[i].x, c[i].y);
  }
  ctx.closePath();
}

function traceRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  const rr = Math.min(r, w * 0.5, h * 0.5);
  ctx.beginPath();
  ctx.moveTo(x + rr, y);
  ctx.lineTo(x + w - rr, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + rr);
  ctx.lineTo(x + w, y + h - rr);
  ctx.quadraticCurveTo(x + w, y + h, x + w - rr, y + h);
  ctx.lineTo(x + rr, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - rr);
  ctx.lineTo(x, y + rr);
  ctx.quadraticCurveTo(x, y, x + rr, y);
  ctx.closePath();
}

function drawOverlayCanvas(
  ctx: CanvasRenderingContext2D,
  overlay: OverlayFrame,
  vw: number,
  vh: number,
): void {
  ctx.clearRect(0, 0, vw, vh);

  // 1. Scene outline
  const sr = overlay.scene_rect;
  ctx.save();
  ctx.strokeStyle = "rgba(255,255,255,0.18)";
  ctx.lineWidth = 1;
  ctx.strokeRect(
    snapHalfPx(sr.min_x),
    snapHalfPx(sr.min_y),
    Math.max(1, Math.round(sr.max_x - sr.min_x)),
    Math.max(1, Math.round(sr.max_y - sr.min_y)),
  );
  ctx.restore();

  // 2. Hover box
  if (overlay.hover_box) {
    ctx.save();
    ctx.strokeStyle = "rgba(255,255,255,0.55)";
    ctx.lineWidth = 1;
    traceBoxPath(ctx, overlay.hover_box);
    ctx.stroke();
    ctx.restore();
  }

  // 3. Member boxes (multi-select)
  if (overlay.member_boxes.length > 0) {
    ctx.save();
    ctx.strokeStyle = "rgba(255,255,255,0.45)";
    ctx.lineWidth = 1;
    for (const mb of overlay.member_boxes) {
      traceBoxPath(ctx, mb);
      ctx.stroke();
    }
    ctx.restore();
  }

  // 4. Smart guides & angle snap guides (Illustrator-grade T-caps & crisp hairlines)
  for (const g of overlay.guides) {
    const style = GUIDE_STYLE[g.kind] ?? { stroke: "rgba(228,228,231,0.82)", halo: true };
    const isVert = Math.abs(g.from.x - g.to.x) < 0.25;
    const isHoriz = Math.abs(g.from.y - g.to.y) < 0.25;
    const x1 = isVert ? snapHalfPx(g.from.x) : g.from.x;
    const y1 = isHoriz ? snapHalfPx(g.from.y) : g.from.y;
    const x2 = isVert ? snapHalfPx(g.to.x) : g.to.x;
    const y2 = isHoriz ? snapHalfPx(g.to.y) : g.to.y;

    ctx.save();
    if (style.halo) {
      ctx.strokeStyle = "rgba(9,9,11,0.45)";
      ctx.lineWidth = 2.25;
      ctx.beginPath();
      ctx.moveTo(x1, y1);
      ctx.lineTo(x2, y2);
      ctx.stroke();
    }
    ctx.strokeStyle = style.stroke;
    ctx.lineWidth = 1;
    if (style.dash) ctx.setLineDash(style.dash);
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.stroke();
    ctx.setLineDash([]);

    // T-caps tegak lurus untuk jarak/ukuran sama (gaya Illustrator/Figma)
    if (g.kind === "equal_spacing" || g.kind === "equal_size") {
      const dx = x2 - x1;
      const dy = y2 - y1;
      const len = Math.hypot(dx, dy);
      if (len > 1) {
        const nx = (-dy / len) * 4.5;
        const ny = (dx / len) * 4.5;
        ctx.strokeStyle = "rgba(9,9,11,0.5)";
        ctx.lineWidth = 2.25;
        ctx.beginPath();
        ctx.moveTo(x1 - nx, y1 - ny);
        ctx.lineTo(x1 + nx, y1 + ny);
        ctx.moveTo(x2 - nx, y2 - ny);
        ctx.lineTo(x2 + nx, y2 + ny);
        ctx.stroke();

        ctx.strokeStyle = style.stroke;
        ctx.lineWidth = 1.1;
        ctx.beginPath();
        ctx.moveTo(x1 - nx, y1 - ny);
        ctx.lineTo(x1 + nx, y1 + ny);
        ctx.moveTo(x2 - nx, y2 - ny);
        ctx.lineTo(x2 + nx, y2 + ny);
        ctx.stroke();
      }
    } else if (g.kind === "object_edge" || g.kind === "object_center") {
      // Titik penanda ujung kecil agar tepi/tengah objek yang tersnap terlihat presisi
      ctx.fillStyle = style.stroke;
      ctx.beginPath();
      ctx.arc(x1, y1, 2, 0, Math.PI * 2);
      ctx.arc(x2, y2, 2, 0, Math.PI * 2);
      ctx.fill();
    }

    if (g.label) {
      const mx = (x1 + x2) * 0.5;
      const my = (y1 + y2) * 0.5;
      ctx.font = "500 10px ui-monospace, SFMono-Regular, Menlo, monospace";
      const tw = ctx.measureText(g.label).width;
      const bw = Math.max(36, Math.ceil(tw) + 12);
      const bh = 18;
      traceRoundedRect(ctx, mx - bw * 0.5, my - bh * 0.5, bw, bh, 4);
      ctx.fillStyle = "rgba(9,9,11,0.88)";
      ctx.fill();
      ctx.strokeStyle = "rgba(63,63,70,0.85)";
      ctx.lineWidth = 1;
      ctx.stroke();
      ctx.fillStyle = "#fafafa";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(g.label, mx, my + 0.5);
    }
    ctx.restore();
  }

  // 5. Marquee selection rect
  if (overlay.marquee_rect) {
    const mr = overlay.marquee_rect;
    const mw = Math.max(0, mr.max_x - mr.min_x);
    const mh = Math.max(0, mr.max_y - mr.min_y);
    ctx.save();
    ctx.fillStyle = "rgba(255,255,255,0.08)";
    ctx.fillRect(mr.min_x, mr.min_y, mw, mh);
    ctx.strokeStyle = "rgba(250,250,250,0.75)";
    ctx.lineWidth = 1;
    ctx.strokeRect(snapHalfPx(mr.min_x), snapHalfPx(mr.min_y), Math.round(mw), Math.round(mh));
    ctx.restore();
  }

  // 6. Text on Path curve guides
  for (const pg of overlay.path_guides ?? []) {
    if (!pg.points || pg.points.length < 2) continue;
    ctx.save();
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(pg.points[0].x, pg.points[0].y);
    for (let i = 1; i < pg.points.length; i++) {
      ctx.lineTo(pg.points[i].x, pg.points[i].y);
    }
    if (pg.closed) ctx.closePath();
    ctx.strokeStyle = "rgba(9,9,11,0.55)";
    ctx.lineWidth = 2.5;
    ctx.stroke();
    ctx.strokeStyle = "rgba(250,250,250,0.88)";
    ctx.lineWidth = 1.25;
    ctx.setLineDash([4, 3]);
    ctx.stroke();
    ctx.restore();
  }

  // 7. Selection OBB double hairline
  if (overlay.selection_box) {
    ctx.save();
    traceBoxPath(ctx, overlay.selection_box);
    ctx.strokeStyle = "rgba(0,0,0,0.55)";
    ctx.lineWidth = 2.5;
    ctx.stroke();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.25;
    ctx.stroke();
    ctx.restore();
  }

  // 8. Gizmo handles (Canvas shadow jauh lebih ringan daripada SVG feDropShadow)
  for (const h of overlay.handles) {
    const { x, y } = h.screen_pos;
    ctx.save();
    ctx.shadowColor = "rgba(0,0,0,0.45)";
    ctx.shadowBlur = 3;
    ctx.shadowOffsetX = 0;
    ctx.shadowOffsetY = 1;

    if (h.kind === "pivot") {
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(x, y, 5, 0, Math.PI * 2);
      ctx.stroke();
      ctx.fillStyle = "#ffffff";
      ctx.beginPath();
      ctx.arc(x, y, 1.8, 0, Math.PI * 2);
      ctx.fill();
    } else if (h.kind === "rotate") {
      ctx.translate(x, y);
      ctx.fillStyle = "#18181b";
      ctx.strokeStyle = "rgba(255,255,255,0.65)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(0, 0, 12, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();

      // Ikon panah rotasi melingkar
      ctx.shadowColor = "transparent";
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.4;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.beginPath();
      ctx.arc(0, 0, 4.8, -Math.PI * 0.85, Math.PI * 0.68, false);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(-4.5, -5.0);
      ctx.lineTo(-4.5, -1.5);
      ctx.lineTo(-1.0, -1.5);
      ctx.stroke();
    } else if (h.kind === "n" || h.kind === "s" || h.kind === "e" || h.kind === "w") {
      const vertical = h.kind === "e" || h.kind === "w";
      const rw = vertical ? 5 : 18;
      const rh = vertical ? 18 : 5;
      ctx.translate(x, y);
      ctx.rotate((h.rotation_deg * Math.PI) / 180);
      traceRoundedRect(ctx, -rw * 0.5, -rh * 0.5, rw, rh, 2.5);
      ctx.fillStyle = "#ffffff";
      ctx.fill();
      ctx.strokeStyle = "rgba(24,24,27,0.4)";
      ctx.lineWidth = 1;
      ctx.stroke();
    } else {
      ctx.fillStyle = "#ffffff";
      ctx.strokeStyle = "rgba(24,24,27,0.4)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(x, y, 5.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
    ctx.restore();
  }
}

interface ViewportStageProps {
  state: StudioState | null;
  nativeGpu?: boolean;
  statusText: string;
  keymap?: KeymapConfig;
  onState: (next: StudioState) => void;
  onInput: (input: ViewportInput) => Promise<void>;
}

function keyActive(ev: { shiftKey: boolean; altKey: boolean; ctrlKey: boolean; metaKey: boolean }, choice: string): boolean {
  if (choice === "shift") return ev.shiftKey;
  if (choice === "alt") return ev.altKey;
  if (choice === "ctrl") return ev.ctrlKey || ev.metaKey;
  if (choice === "meta") return ev.metaKey;
  return false;
}

export function ViewportStage({ state, nativeGpu = false, statusText, keymap, onInput }: ViewportStageProps) {
  const containerRef = useRef<HTMLElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const overlayCanvasRef = useRef<HTMLCanvasElement>(null);
  const isDraggingRef = useRef(false);
  const pendingOverlayRef = useRef<OverlayFrame | null>(null);
  const renderInFlightRef = useRef(false);
  const renderQueuedRef = useRef(false);
  // Satu antrean sequential terpadu untuk pointer, wheel, dan resize agar urutan IPC 100% deterministik
  const queueInFlightRef = useRef(false);
  const wheelRafRef = useRef(0);
  const queueRef = useRef<ViewportInput[]>([]);
  const onInputRef = useRef(onInput);
  onInputRef.current = onInput;

  const flushQueue = async () => {
    if (queueInFlightRef.current) return;
    queueInFlightRef.current = true;
    try {
      while (queueRef.current.length > 0) {
        const next = queueRef.current.shift()!;
        if (next.type === "zoom_at") {
          next.factor = Math.max(0.35, Math.min(2.85, next.factor));
        }
        await onInputRef.current(next);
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
  const nativeGpuRef = useRef(nativeGpu);
  nativeGpuRef.current = nativeGpu;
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
    const curOverlay = stateRef.current?.overlay ?? null;
    if (!curOverlay) {
      ctx.clearRect(0, 0, vw, vh);
      return;
    }
    drawOverlayCanvas(ctx, curOverlay, vw, vh);
  }, []);

  const requestRender = useCallback(async (scale?: number, force = false) => {
    if (!ronaBridge.isAvailable()) return;
    const targetScale = scale ?? computeTargetScale(stateRef.current);
    if (renderInFlightRef.current) {
      renderQueuedRef.current = true;
      queuedScaleRef.current = targetScale;
      queuedForceRef.current = queuedForceRef.current || force;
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
        void requestRender(nextScale, nextForce);
      }
    }
  }, [computeTargetScale, drawStage]);

  useEffect(() => {
    drawOverlay();
    if (!nativeGpu) {
      drawStage();
    }
    if (!state) return;
    if (nativeGpu) {
      const mustRerender = state.needs_render || !hasPresentedNativeRef.current;
      if (mustRerender) {
        pendingOverlayRef.current = state.overlay;
      }
      void requestRender(computeTargetScale(state), mustRerender);
    } else if (state.needs_render || !lastFrameRef.current) {
      pendingOverlayRef.current = state.overlay;
      void requestRender(computeTargetScale(state), true);
    }
  }, [state, nativeGpu, computeTargetScale, drawStage, drawOverlay, requestRender]);

  // Saat zoom berhenti (idle 180ms), render ulang preview versi resolusi tinggi (1.5x–3x) agar vektor & teks tajam
  useEffect(() => {
    if (!state || state.clock.is_playing) return;
    const desired = computeTargetScale(state);
    if (zoomSettleTimerRef.current !== null) {
      window.clearTimeout(zoomSettleTimerRef.current);
      zoomSettleTimerRef.current = null;
    }
    const hasFrame = nativeGpu ? hasPresentedNativeRef.current : Boolean(lastFrameRef.current);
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
  }, [state?.camera.zoom, state?.clock.is_playing, nativeGpu, computeTargetScale, requestRender]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const syncLayout = () => {
      const w = Math.max(1, Math.round(el.clientWidth));
      const h = Math.max(1, Math.round(el.clientHeight));
      const dpr = window.devicePixelRatio || 1;
      drawOverlay();
      enqueueRef.current({ type: "resize", width: w, height: h, scale_factor: dpr });
      if (nativeGpuRef.current && ronaBridge.isAvailable()) {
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
      if (nativeGpuRef.current && ronaBridge.isAvailable()) {
        void ronaBridge
          .setViewportSurfaceLayout(0, 0, 0, 0, window.devicePixelRatio || 1, false)
          .catch(() => {});
      }
    };
  }, [nativeGpu]);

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
  const spaceHeldRef = useRef(false);
  const toolModeRef = useRef<"select" | "scale" | "hand">("select");
  const selectTool = useCallback((next: "select" | "scale" | "hand") => {
    toolModeRef.current = next;
    setToolMode(next);
  }, []);

  useEffect(() => {
    const isTextTarget = (t: EventTarget | null) =>
      t instanceof HTMLElement &&
      (t.tagName === "INPUT" ||
        t.tagName === "TEXTAREA" ||
        t.tagName === "SELECT" ||
        t.isContentEditable);

    const onKeyDown = (ev: KeyboardEvent) => {
      if (isTextTarget(ev.target)) return;
      if (!ev.ctrlKey && !ev.metaKey && !ev.altKey) {
        if (ev.key === "h" || ev.key === "H") {
          selectTool("hand");
          return;
        }
        if (ev.key === "k" || ev.key === "K") {
          selectTool("scale");
          return;
        }
        if (ev.key === "v" || ev.key === "V") {
          selectTool("select");
          return;
        }
        if (ev.key === "Escape" && !isDraggingRef.current && toolModeRef.current !== "select") {
          selectTool("select");
          return;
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

  const overlay = state?.overlay;
  const activeCursor = overlay?.cursor ?? "default";
  const cursorMap: Record<string, string> = {
    default: "default",
    pointer: "pointer",
    grab: "grab",
    grabbing: "grabbing",
    move: "move",
    rotate: "grab",
    resize_nw_se: "nwse-resize",
    resize_ne_sw: "nesw-resize",
    resize_ns: "ns-resize",
    resize_ew: "ew-resize",
  };

  return (
    <section
      ref={containerRef}
      style={{ cursor: spacePanning ? "grabbing" : (spaceHeld || toolMode === "hand") ? "grab" : (cursorMap[activeCursor] ?? "default") }}
      className={`relative h-full w-full overflow-hidden ${nativeGpu ? "bg-transparent" : "bg-[radial-gradient(#27272a_1px,transparent_1px)] [background-size:16px_16px] bg-zinc-950"}`}
      onPointerDown={(ev) => {
        isDraggingRef.current = true;
        ev.currentTarget.setPointerCapture(ev.pointerId);
        const isSpacePan = (spaceHeldRef.current || toolModeRef.current === "hand") && ev.button === 0;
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
      onPointerUp={(ev) => {
        isDraggingRef.current = false;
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
        // Setelah drag selesai, render ulang di resolusi tajam penuh
        const latest = stateRef.current;
        if (latest && !latest.clock.is_playing) {
          void requestRender(computeTargetScale(latest), true);
        }
      }}
    >
      {!nativeGpu && (
        <canvas ref={canvasRef} className="pointer-events-none absolute inset-0 h-full w-full" />
      )}

      <canvas
        ref={overlayCanvasRef}
        className="pointer-events-none absolute inset-0 h-full w-full"
      />

      {/* Gizmo HUD dirender sebagai HTML murni dengan CSS presisi */}
      {overlay?.hud && (
        <div
          style={{
            transform: `translate3d(${overlay.hud.anchor.x}px, ${overlay.hud.anchor.y}px, 0) translate(-50%, -50%)`,
          }}
          className={`mono pointer-events-none absolute left-0 top-0 rounded-md border px-2 py-0.5 text-[11px] font-medium shadow-md ${
            overlay.hud.snapped
              ? "border-zinc-200 bg-zinc-100 text-zinc-950"
              : "border-white/25 bg-zinc-900/90 text-zinc-100 backdrop-blur-sm"
          }`}
        >
          {overlay.hud.text}
        </div>
      )}

      {/* Viewport Bottom Status Pill (klik Zoom untuk 100%, tombol Fit untuk Scroll-to-Fit) */}
      <div
        onPointerDown={(ev) => ev.stopPropagation()}
        className="mono absolute bottom-4 left-1/2 z-20 flex -translate-x-1/2 items-center gap-2 rounded-full border border-[#202026] bg-[#141417]/90 px-3 py-1 text-[11px] text-[#8a8a93] backdrop-blur"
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
                    ? "bg-[#4f46e5] text-white"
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
        <span className="text-[#d4d4d8]">{statusText}</span>
      </div>
    </section>
  );
}
