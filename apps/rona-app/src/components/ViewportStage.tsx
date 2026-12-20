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
  dash?: string;
  halo?: boolean;
}

const GUIDE_STYLE: Record<string, GuideStyle> = {
  scene_center: { stroke: "rgba(250,250,250,0.92)", halo: true },
  object_center: { stroke: "rgba(250,250,250,0.92)", halo: true },
  angle_snap: { stroke: "rgba(250,250,250,0.92)", halo: true },
  scene_edge: { stroke: "rgba(228,228,231,0.82)", dash: "4 3", halo: true },
  object_edge: { stroke: "rgba(228,228,231,0.82)", dash: "4 3", halo: true },
  equal_spacing: { stroke: "rgba(228,228,231,0.85)", dash: "2 2", halo: true },
  equal_size: { stroke: "rgba(250,250,250,0.92)", dash: "3 2", halo: true },
  safe_area: { stroke: "rgba(161,161,170,0.55)", dash: "6 4", halo: false },
  grid: { stroke: "rgba(113,113,122,0.32)", halo: false },
};

function getModifiers(ev: { shiftKey: boolean; altKey: boolean; ctrlKey: boolean; metaKey: boolean }): Modifiers {
  return {
    additive_select: KEYMAP.additiveSelect(ev),
    constrain: KEYMAP.constrain(ev),
    from_center: KEYMAP.fromCenter(ev),
    bypass_snap: KEYMAP.bypassSnap(ev),
  };
}

function cornersPoints(box: OverlayBox): string {
  return box.corners.map((c) => `${c.x.toFixed(1)},${c.y.toFixed(1)}`).join(" ");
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
    } else if (last && last.type === "set_scroll" && input.type === "set_scroll") {
      q[q.length - 1] = {
        type: "set_scroll",
        norm_x: input.norm_x ?? last.norm_x,
        norm_y: input.norm_y ?? last.norm_y,
      };
    } else {
      q.push(input);
    }
    if (input.type === "zoom_at" || input.type === "pan" || input.type === "set_scroll") {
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
  }, [state, nativeGpu, computeTargetScale, drawStage, requestRender]);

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

  // Space + drag (klik kiri) untuk menggeser/pan kanvas dari frontend (ala Figma / Photoshop)
  const [spaceHeld, setSpaceHeld] = useState(false);
  const [handTool, setHandTool] = useState(false);
  const [spacePanning, setSpacePanning] = useState(false);
  const spaceHeldRef = useRef(false);
  const handToolRef = useRef(false);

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
          handToolRef.current = true;
          setHandTool(true);
          return;
        }
        if (ev.key === "v" || ev.key === "V") {
          handToolRef.current = false;
          setHandTool(false);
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
      style={{ cursor: spacePanning ? "grabbing" : (spaceHeld || handTool) ? "grab" : (cursorMap[activeCursor] ?? "default") }}
      className={`relative h-full w-full overflow-hidden ${nativeGpu ? "bg-transparent" : "bg-[radial-gradient(#27272a_1px,transparent_1px)] [background-size:16px_16px] bg-zinc-950"}`}
      onPointerDown={(ev) => {
        isDraggingRef.current = true;
        ev.currentTarget.setPointerCapture(ev.pointerId);
        const isSpacePan = (spaceHeldRef.current || handToolRef.current) && ev.button === 0;
        if (isSpacePan) {
          setSpacePanning(true);
          (window as unknown as { __ronaSpacePanned?: boolean }).__ronaSpacePanned = true;
        }
        enqueueInput({
          type: "pointer_down",
          pos: getLocalPos(ev),
          pan: KEYMAP.panPointer(ev) || isSpacePan,
          modifiers: keymap
            ? {
                additive_select: keyActive(ev, keymap.additive_select),
                constrain: keyActive(ev, keymap.constrain),
                from_center: keyActive(ev, keymap.from_center),
                bypass_snap: keyActive(ev, keymap.bypass_snap),
              }
            : getModifiers(ev),
        });
      }}
      onPointerMove={(ev) => {
        enqueueInput({
          type: "pointer_move",
          pos: getLocalPos(ev),
          modifiers: keymap
            ? {
                additive_select: keyActive(ev, keymap.additive_select),
                constrain: keyActive(ev, keymap.constrain),
                from_center: keyActive(ev, keymap.from_center),
                bypass_snap: keyActive(ev, keymap.bypass_snap),
              }
            : getModifiers(ev),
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
          modifiers: keymap
            ? {
                additive_select: keyActive(ev, keymap.additive_select),
                constrain: keyActive(ev, keymap.constrain),
                from_center: keyActive(ev, keymap.from_center),
                bypass_snap: keyActive(ev, keymap.bypass_snap),
              }
            : getModifiers(ev),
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

      {overlay && (
        <svg className="pointer-events-none absolute inset-0 h-full w-full" xmlns="http://www.w3.org/2000/svg">
          <defs>
            <filter id="gizmo-shadow" x="-30%" y="-30%" width="160%" height="160%">
              <feDropShadow dx="0" dy="1" stdDeviation="1.5" floodColor="#000000" floodOpacity="0.45" />
            </filter>
          </defs>

          {/* Scene outline */}
          <rect
            x={overlay.scene_rect.min_x}
            y={overlay.scene_rect.min_y}
            width={Math.max(1, overlay.scene_rect.max_x - overlay.scene_rect.min_x)}
            height={Math.max(1, overlay.scene_rect.max_y - overlay.scene_rect.min_y)}
            fill="none"
            stroke="rgba(255,255,255,0.18)"
            strokeWidth={1}
          />

          {/* Hover box */}
          {overlay.hover_box && (
            <polygon
              points={cornersPoints(overlay.hover_box)}
              fill="none"
              stroke="rgba(255,255,255,0.55)"
              strokeWidth={1}
            />
          )}

          {/* Member boxes */}
          {overlay.member_boxes.map((mb, i) => (
            <polygon
              key={mb.node_id ?? i}
              points={cornersPoints(mb)}
              fill="none"
              stroke="rgba(255,255,255,0.45)"
              strokeWidth={1}
            />
          ))}

          {/* Smart guides & angle snap guide (monochrome shadcn style) */}
          {overlay.guides.map((g, i) => {
            const style = GUIDE_STYLE[g.kind] ?? { stroke: "rgba(228,228,231,0.82)", halo: true };
            return (
              <g key={i}>
                {style.halo && (
                  <line
                    x1={g.from.x}
                    y1={g.from.y}
                    x2={g.to.x}
                    y2={g.to.y}
                    stroke="rgba(9,9,11,0.45)"
                    strokeWidth={2.25}
                  />
                )}
                <line
                  x1={g.from.x}
                  y1={g.from.y}
                  x2={g.to.x}
                  y2={g.to.y}
                  stroke={style.stroke}
                  strokeWidth={1}
                  strokeDasharray={style.dash}
                />
                {g.label && (() => {
                  const mx = (g.from.x + g.to.x) * 0.5;
                  const my = (g.from.y + g.to.y) * 0.5;
                  const bw = Math.max(36, g.label.length * 6.2 + 10);
                  return (
                    <g>
                      <rect
                        x={mx - bw * 0.5}
                        y={my - 9}
                        width={bw}
                        height={18}
                        rx={4}
                        fill="rgba(9,9,11,0.88)"
                        stroke="rgba(63,63,70,0.85)"
                        strokeWidth={1}
                      />
                      <text
                        x={mx}
                        y={my + 3.5}
                        textAnchor="middle"
                        fill="#fafafa"
                        fontSize={10}
                        fontFamily="ui-monospace, SFMono-Regular, Menlo, monospace"
                      >
                        {g.label}
                      </text>
                    </g>
                  );
                })()}
              </g>
            );
          })}

          {/* Marquee */}
          {overlay.marquee_rect && (
            <rect
              x={overlay.marquee_rect.min_x}
              y={overlay.marquee_rect.min_y}
              width={Math.max(0, overlay.marquee_rect.max_x - overlay.marquee_rect.min_x)}
              height={Math.max(0, overlay.marquee_rect.max_y - overlay.marquee_rect.min_y)}
              fill="rgba(255,255,255,0.08)"
              stroke="rgba(250,250,250,0.75)"
              strokeWidth={1}
            />
          )}

          {/* Text on Path curve guide (visible in select mode) */}
          {(overlay.path_guides ?? []).map((pg, i) => {
            if (!pg.points || pg.points.length < 2) return null;
            const pts = pg.points.map((pt) => `${pt.x},${pt.y}`).join(" ");
            return pg.closed ? (
              <g key={`pg-${pg.node_id}-${i}`}>
                <polygon
                  points={pts}
                  fill="none"
                  stroke="rgba(9,9,11,0.55)"
                  strokeWidth={2.5}
                />
                <polygon
                  points={pts}
                  fill="none"
                  stroke="rgba(250,250,250,0.88)"
                  strokeWidth={1.25}
                  strokeDasharray="4 3"
                />
              </g>
            ) : (
              <g key={`pg-${pg.node_id}-${i}`}>
                <polyline
                  points={pts}
                  fill="none"
                  stroke="rgba(9,9,11,0.55)"
                  strokeWidth={2.5}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
                <polyline
                  points={pts}
                  fill="none"
                  stroke="rgba(250,250,250,0.88)"
                  strokeWidth={1.25}
                  strokeDasharray="4 3"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </g>
            );
          })}

          {/* Selection OBB double hairline */}
          {overlay.selection_box && (
            <>
              <polygon
                points={cornersPoints(overlay.selection_box)}
                fill="none"
                stroke="rgba(0,0,0,0.55)"
                strokeWidth={2.5}
              />
              <polygon
                points={cornersPoints(overlay.selection_box)}
                fill="none"
                stroke="#ffffff"
                strokeWidth={1.25}
              />
            </>
          )}

          {/* Handles */}
          {overlay.handles.map((h, i) => {
            const { x, y } = h.screen_pos;
            if (h.kind === "pivot") {
              return (
                <g key={i} filter="url(#gizmo-shadow)">
                  <circle cx={x} cy={y} r={5} fill="none" stroke="#ffffff" strokeWidth={1.5} />
                  <circle cx={x} cy={y} r={1.8} fill="#ffffff" />
                </g>
              );
            }
            if (h.kind === "rotate") {
              return (
                <g key={i} transform={`translate(${x},${y})`} filter="url(#gizmo-shadow)">
                  <circle r={12} fill="#18181b" stroke="rgba(255,255,255,0.65)" strokeWidth={1} />
                  <path
                    d="M-4.5-1.5A5 5 0 1 1-2.5 4.2M-4.5-5v3.5h3.5"
                    fill="none"
                    stroke="#ffffff"
                    strokeWidth={1.4}
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </g>
              );
            }
            if (h.kind === "n" || h.kind === "s" || h.kind === "e" || h.kind === "w") {
              const vertical = h.kind === "e" || h.kind === "w";
              const rw = vertical ? 5 : 18;
              const rh = vertical ? 18 : 5;
              return (
                <rect
                  key={i}
                  x={-rw / 2}
                  y={-rh / 2}
                  width={rw}
                  height={rh}
                  rx={2.5}
                  fill="#ffffff"
                  stroke="rgba(24,24,27,0.4)"
                  strokeWidth={1}
                  transform={`translate(${x},${y}) rotate(${h.rotation_deg})`}
                  filter="url(#gizmo-shadow)"
                />
              );
            }
            return (
              <circle
                key={i}
                cx={x}
                cy={y}
                r={5.5}
                fill="#ffffff"
                stroke="rgba(24,24,27,0.4)"
                strokeWidth={1}
                filter="url(#gizmo-shadow)"
              />
            );
          })}
        </svg>
      )}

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

      {/* Floating Horizontal Scrollbar (data dari OverlayFrame.scrollbars.x) */}
      {overlay?.scrollbars?.x.visible && (() => {
        const sb = overlay.scrollbars.x;
        const startDrag = (ev: React.PointerEvent<HTMLDivElement>) => {
          ev.stopPropagation();
          const track = ev.currentTarget;
          const rect = track.getBoundingClientRect();
          const usable = Math.max(1, rect.width * (1 - sb.thumb_size));
          const applyClientX = (clientX: number) => {
            const rel = (clientX - rect.left - (rect.width * sb.thumb_size) * 0.5) / usable;
            enqueueInput({ type: "set_scroll", norm_x: Math.max(0, Math.min(1, rel)) });
          };
          track.setPointerCapture(ev.pointerId);
          applyClientX(ev.clientX);
          const onMove = (me: PointerEvent) => applyClientX(me.clientX);
          const onUp = () => {
            window.removeEventListener("pointermove", onMove);
            window.removeEventListener("pointerup", onUp);
          };
          window.addEventListener("pointermove", onMove);
          window.addEventListener("pointerup", onUp);
        };
        return (
          <div
            onPointerDown={startDrag}
            className="absolute bottom-1 left-2 right-4 z-20 h-2.5 cursor-pointer select-none"
          >
            <div className="relative h-full w-full rounded-full bg-transparent">
              <div
                style={{
                  left: `${sb.thumb_start * 100}%`,
                  width: `${sb.thumb_size * 100}%`,
                }}
                className="absolute top-[2px] h-[6px] rounded-full bg-zinc-400/35 transition-colors hover:bg-zinc-200/60"
              />
            </div>
          </div>
        );
      })()}

      {/* Floating Vertical Scrollbar (data dari OverlayFrame.scrollbars.y) */}
      {overlay?.scrollbars?.y.visible && (() => {
        const sb = overlay.scrollbars.y;
        const startDrag = (ev: React.PointerEvent<HTMLDivElement>) => {
          ev.stopPropagation();
          const track = ev.currentTarget;
          const rect = track.getBoundingClientRect();
          const usable = Math.max(1, rect.height * (1 - sb.thumb_size));
          const applyClientY = (clientY: number) => {
            const rel = (clientY - rect.top - (rect.height * sb.thumb_size) * 0.5) / usable;
            enqueueInput({ type: "set_scroll", norm_y: Math.max(0, Math.min(1, rel)) });
          };
          track.setPointerCapture(ev.pointerId);
          applyClientY(ev.clientY);
          const onMove = (me: PointerEvent) => applyClientY(me.clientY);
          const onUp = () => {
            window.removeEventListener("pointermove", onMove);
            window.removeEventListener("pointerup", onUp);
          };
          window.addEventListener("pointermove", onMove);
          window.addEventListener("pointerup", onUp);
        };
        return (
          <div
            onPointerDown={startDrag}
            className="absolute bottom-4 right-1 top-2 z-20 w-2.5 cursor-pointer select-none"
          >
            <div className="relative h-full w-full rounded-full bg-transparent">
              <div
                style={{
                  top: `${sb.thumb_start * 100}%`,
                  height: `${sb.thumb_size * 100}%`,
                }}
                className="absolute left-[2px] w-[6px] rounded-full bg-zinc-400/35 transition-colors hover:bg-zinc-200/60"
              />
            </div>
          </div>
        );
      })()}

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
        {handTool && (
          <>
            <span className="text-[#52525b]">•</span>
            <button
              type="button"
              title="Mode Tangan aktif — klik atau tekan V untuk kembali ke Select"
              onClick={() => {
                handToolRef.current = false;
                setHandTool(false);
              }}
              className="cursor-pointer text-[#fafafa]"
            >
              Hand
            </button>
          </>
        )}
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
