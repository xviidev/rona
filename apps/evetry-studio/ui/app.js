// Rona Studio v1 — Frontend Vanilla ES Module (Zero-npm Tauri v2)
// Menggunakan window.__TAURI__.core.invoke untuk berbicara dengan ViewportSession Rust.

const invoke = window.__TAURI__?.core?.invoke;

const stageCanvas = document.getElementById("stage-canvas");
const stageCtx = stageCanvas.getContext("2d");
const overlaySvg = document.getElementById("overlay-svg");
const viewportEl = document.getElementById("viewport-container");

const layerListEl = document.getElementById("layer-list");
const layerCountEl = document.getElementById("layer-count");
const inspectorBodyEl = document.getElementById("inspector-body");
const inspectorKindEl = document.getElementById("inspector-kind");
const selectEffectEl = document.getElementById("select-effect");

const btnAddRect = document.getElementById("btn-add-rect");
const btnAddEllipse = document.getElementById("btn-add-ellipse");
const btnAddText = document.getElementById("btn-add-text");
const btnImportMedia = document.getElementById("btn-import-media");
const btnExportPng = document.getElementById("btn-export-png");
const btnUndo = document.getElementById("btn-undo");
const btnRedo = document.getElementById("btn-redo");
const btnOpen = document.getElementById("btn-open");
const btnSave = document.getElementById("btn-save");
const btnFit = document.getElementById("btn-fit");
const btnSnap = document.getElementById("btn-snap");
const btnDelete = document.getElementById("btn-delete");
const btnReset = document.getElementById("btn-reset");

const btnPlay = document.getElementById("btn-play");
const btnStepBack = document.getElementById("btn-step-back");
const btnStepFwd = document.getElementById("btn-step-fwd");
const timeScrubber = document.getElementById("time-scrubber");
const timeReadout = document.getElementById("time-readout");
const fpsReadout = document.getElementById("fps-readout");
const hudZoom = document.getElementById("hud-zoom");
const hudScene = document.getElementById("hud-scene");
const hudStatus = document.getElementById("hud-status");

let currentState = null;
let sceneBitmapCanvas = document.createElement("canvas");
let sceneBitmapCtx = sceneBitmapCanvas.getContext("2d");
let renderInFlight = false;
let renderQueued = false;
let pendingOverlay = null;
let pointerMovePending = null;
let pointerMoveInFlight = false;
let lastFrameTime = performance.now();
let catalogLoaded = false;

const CURSOR_MAP = {
  default: "default",
  move: "move",
  grabbing: "grabbing",
  resize_ns: "ns-resize",
  resize_ew: "ew-resize",
  resize_nw_se: "nwse-resize",
  resize_ne_sw: "nesw-resize",
  rotate: "crosshair",
};

const GUIDE_COLOR = {
  scene_edge: "#38bdf8",
  scene_center: "#f43f5e",
  safe_area: "#f59e0b",
  object_edge: "#a855f7",
  object_center: "#ec4899",
  angle_snap: "#f59e0b",
  equal_spacing: "#22d3ee",
};

// Host-side keybinding map: users/UI can remap these without touching Rust.
const KEYMAP = {
  additiveSelect: (ev) => !!ev.shiftKey,
  constrain: (ev) => !!ev.shiftKey,
  fromCenter: (ev) => !!ev.altKey,
  bypassSnap: (ev) => !!ev.altKey || !!ev.ctrlKey || !!ev.metaKey,
  panPointer: (ev) => ev.button === 1,
  zoomWheel: (ev) => !!ev.ctrlKey || !!ev.metaKey,
};

function getModifiers(ev) {
  return {
    additive_select: KEYMAP.additiveSelect(ev),
    constrain: KEYMAP.constrain(ev),
    from_center: KEYMAP.fromCenter(ev),
    bypass_snap: KEYMAP.bypassSnap(ev),
  };
}

function getButton(ev) {
  if (ev.button === 1) return "middle";
  if (ev.button === 2) return "secondary";
  return "primary";
}

function getLocalPos(ev) {
  const rect = viewportEl.getBoundingClientRect();
  return {
    x: ev.clientX - rect.left,
    y: ev.clientY - rect.top,
  };
}

async function sendInput(input) {
  if (!invoke) return;
  try {
    const res = await invoke("send_input", { input });
    applyState(res.state);
  } catch (err) {
    hudStatus.textContent = `Error: ${err}`;
  }
}

async function requestFrameRender() {
  if (!invoke) return;
  if (renderInFlight) {
    renderQueued = true;
    return;
  }
  renderInFlight = true;
  try {
    const raw = await invoke("render_frame");
    const buffer = raw instanceof ArrayBuffer ? raw : new Uint8Array(raw).buffer;
    if (buffer.byteLength >= 8) {
      const view = new DataView(buffer);
      const w = view.getUint32(0, true);
      const h = view.getUint32(4, true);
      const rgba = new Uint8ClampedArray(buffer, 8);
      if (rgba.length === w * h * 4) {
        if (sceneBitmapCanvas.width !== w || sceneBitmapCanvas.height !== h) {
          sceneBitmapCanvas.width = w;
          sceneBitmapCanvas.height = h;
        }
        const imgData = new ImageData(rgba, w, h);
        sceneBitmapCtx.putImageData(imgData, 0, 0);
        drawStageCanvas();
        if (pendingOverlay) {
          drawOverlaySvg(pendingOverlay);
          pendingOverlay = null;
        }
        hudStatus.textContent = "GPU OK";
      }
    }
  } catch (err) {
    hudStatus.textContent = `Render err: ${err}`;
  } finally {
    renderInFlight = false;
    if (renderQueued) {
      renderQueued = false;
      requestFrameRender();
    }
  }
}

function rectXYWH(r) {
  if (!r) return null;
  if (typeof r.min_x === "number") {
    return {
      x: r.min_x,
      y: r.min_y,
      width: Math.max(0, r.max_x - r.min_x),
      height: Math.max(0, r.max_y - r.min_y),
    };
  }
  return { x: r.x || 0, y: r.y || 0, width: r.width || 0, height: r.height || 0 };
}

function drawStageCanvas() {
  if (!currentState) return;
  const dpr = window.devicePixelRatio || 1;
  const cssW = viewportEl.clientWidth;
  const cssH = viewportEl.clientHeight;
  const targetW = Math.max(1, Math.round(cssW * dpr));
  const targetH = Math.max(1, Math.round(cssH * dpr));
  if (stageCanvas.width !== targetW || stageCanvas.height !== targetH) {
    stageCanvas.width = targetW;
    stageCanvas.height = targetH;
  }

  stageCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
  stageCtx.clearRect(0, 0, cssW, cssH);

  const sr = rectXYWH(currentState.overlay?.scene_rect);
  if (!sr) return;

  // Bayangan lembut di belakang kanvas Scene
  stageCtx.save();
  stageCtx.shadowColor = "rgba(0, 0, 0, 0.55)";
  stageCtx.shadowBlur = 28;
  stageCtx.fillStyle = "#0e131f";
  stageCtx.fillRect(sr.x, sr.y, sr.width, sr.height);
  stageCtx.restore();

  if (sceneBitmapCanvas.width > 0 && sceneBitmapCanvas.height > 0) {
    stageCtx.imageSmoothingEnabled = true;
    stageCtx.drawImage(sceneBitmapCanvas, sr.x, sr.y, sr.width, sr.height);
  }
}

function svgEl(tag, attrs = {}) {
  const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attrs)) {
    el.setAttribute(k, String(v));
  }
  return el;
}

function drawOverlaySvg(overlay) {
  overlaySvg.innerHTML = "";
  if (!overlay) return;

  // 1. Garis batas kanvas Scene
  if (overlay.scene_rect) {
    const r = rectXYWH(overlay.scene_rect);
    overlaySvg.appendChild(
      svgEl("rect", {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        fill: "none",
        stroke: "rgba(148, 163, 184, 0.35)",
        "stroke-width": 1,
      })
    );
  }

  // Ekspos geometri overlay terbaru agar floating toolbar HTML/React mudah menempel di atas/bawah objek
  window.ronaOverlay = overlay;

  const cornersPoints = (box) => {
    if (Array.isArray(box?.corners) && box.corners.length === 4) {
      return box.corners.map((c) => `${c.x},${c.y}`).join(" ");
    }
    const r = rectXYWH(box?.screen_rect);
    return `${r.x},${r.y} ${r.x + r.width},${r.y} ${r.x + r.width},${r.y + r.height} ${r.x},${r.y + r.height}`;
  };

  // Defs bayangan lembut monokrom
  const defs = svgEl("defs");
  defs.innerHTML = `
    <filter id="gizmo-shadow" x="-50%" y="-50%" width="200%" height="200%">
      <feDropShadow dx="0" dy="1" stdDeviation="1.8" flood-color="#000000" flood-opacity="0.38" />
    </filter>
  `;
  overlaySvg.appendChild(defs);

  // 2. Hover box (mengikuti rotasi OBB)
  if (overlay.hover_outline) {
    overlaySvg.appendChild(
      svgEl("polygon", {
        points: cornersPoints(overlay.hover_outline.bounds),
        fill: "none",
        stroke: "rgba(255, 255, 255, 0.55)",
        "stroke-width": 1,
        "stroke-dasharray": "4 3",
      })
    );
  }

  // 3. Multi-selection member boxes (OBB)
  for (const mo of overlay.member_outlines || []) {
    overlaySvg.appendChild(
      svgEl("polygon", {
        points: cornersPoints(mo.bounds),
        fill: "none",
        stroke: "rgba(255, 255, 255, 0.45)",
        "stroke-width": 1,
      })
    );
  }

  // 4. Smart magnet guides
  for (const g of overlay.guides || []) {
    const color = GUIDE_COLOR[g.kind] || "#f43f5e";
    overlaySvg.appendChild(
      svgEl("line", {
        x1: g.from.x,
        y1: g.from.y,
        x2: g.to.x,
        y2: g.to.y,
        stroke: color,
        "stroke-width": 1,
        "stroke-dasharray": g.kind === "safe_area" ? "5 4" : "none",
      })
    );
    if (g.label) {
      const mx = (g.from.x + g.to.x) / 2;
      const my = (g.from.y + g.to.y) / 2;
      const pill = svgEl("rect", {
        x: mx - 20,
        y: my - 9,
        width: 40,
        height: 16,
        rx: 4,
        fill: color,
      });
      const txt = svgEl("text", {
        x: mx,
        y: my + 3,
        "text-anchor": "middle",
        fill: "#0b0f19",
        "font-size": 10,
        "font-weight": 700,
        "font-family": "ui-monospace, monospace",
      });
      txt.textContent = g.label;
      overlaySvg.appendChild(pill);
      overlaySvg.appendChild(txt);
    }
  }

  // 5. Simple Monochrome Canva-Style Selection Box (OBB + Rotated Pills + Floating Rotate Button)
  if (overlay.selection_box) {
    const pts = cornersPoints(overlay.selection_box);
    const rot = overlay.selection_box.rotation_deg || 0;

    // Double hairline (hitam tipis + putih tajam) agar selalu kontras di latar gelap maupun terang
    overlaySvg.appendChild(
      svgEl("polygon", {
        points: pts,
        fill: "none",
        stroke: "rgba(0, 0, 0, 0.45)",
        "stroke-width": 2.4,
        "stroke-linejoin": "round",
      })
    );
    overlaySvg.appendChild(
      svgEl("polygon", {
        points: pts,
        fill: "none",
        stroke: "#ffffff",
        "stroke-width": 1.25,
        "stroke-linejoin": "round",
      })
    );

    for (const h of overlay.handles || []) {
      const { x, y } = h.screen_pos;
      if (h.kind === "rotate") {
        // Tombol bulat putih melayang (tanpa stem) memakai ikon SVG rotate custom
        const g = svgEl("g", { filter: "url(#gizmo-shadow)" });
        g.appendChild(
          svgEl("circle", {
            cx: x,
            cy: y,
            r: 12,
            fill: "#ffffff",
            stroke: "#18181b",
            "stroke-width": 1,
            "stroke-opacity": 0.28,
          })
        );
        const iconG = svgEl("g", {
          transform: `translate(${x - 7}, ${y - 7}) scale(${14 / 24})`,
          fill: "none",
          stroke: "#111827",
          "stroke-width": 2,
          "stroke-linecap": "round",
          "stroke-linejoin": "round",
        });
        iconG.appendChild(
          svgEl("path", {
            d: "M3.99219 2V5.13219C3.99219 5.42605 4.35943 5.55908 4.54746 5.33333C6.37759 3.2875 9.03718 2 11.9973 2C17.5173 2 21.9922 6.47715 21.9922 12C21.9922 15.9582 19.6937 19.3793 16.3592 21",
          })
        );
        iconG.appendChild(
          svgEl("path", {
            d: "M11.7269 22.0003C12.1938 22.0003 12.6533 21.9691 13.1033 21.9086M2.25756 8.66699C2.14516 9.06418 2.05696 9.4656 1.99219 9.86925M2.02676 13.5383C2.09706 13.9384 2.18863 14.3345 2.30071 14.7247M3.8251 17.9966C4.06343 18.35 4.32178 18.6902 4.59928 19.0149M7.42075 21.361C7.77446 21.5634 8.14261 21.7466 8.52446 21.9086",
          })
        );
        g.appendChild(iconG);
        overlaySvg.appendChild(g);
      } else if (h.kind === "pivot") {
        // Titik poros monokrom minimalis
        overlaySvg.appendChild(
          svgEl("circle", {
            cx: x,
            cy: y,
            r: 3,
            fill: "#ffffff",
            stroke: "#18181b",
            "stroke-width": 1.25,
            "fill-opacity": 0.9,
          })
        );
      } else if (h.kind === "north" || h.kind === "south") {
        // Pill putih sisi atas/bawah yang ikut berotasi
        overlaySvg.appendChild(
          svgEl("rect", {
            x: x - 8,
            y: y - 2.5,
            width: 16,
            height: 5,
            rx: 2.5,
            fill: "#ffffff",
            stroke: "#18181b",
            "stroke-width": 1,
            "stroke-opacity": 0.35,
            transform: `rotate(${rot}, ${x}, ${y})`,
            filter: "url(#gizmo-shadow)",
          })
        );
      } else if (h.kind === "east" || h.kind === "west") {
        // Pill putih sisi kanan/kiri yang ikut berotasi
        overlaySvg.appendChild(
          svgEl("rect", {
            x: x - 2.5,
            y: y - 8,
            width: 5,
            height: 16,
            rx: 2.5,
            fill: "#ffffff",
            stroke: "#18181b",
            "stroke-width": 1,
            "stroke-opacity": 0.35,
            transform: `rotate(${rot}, ${x}, ${y})`,
            filter: "url(#gizmo-shadow)",
          })
        );
      } else {
        // Lingkaran putih sudut (gaya Canva)
        overlaySvg.appendChild(
          svgEl("circle", {
            cx: x,
            cy: y,
            r: 5.5,
            fill: "#ffffff",
            stroke: "#18181b",
            "stroke-width": 1,
            "stroke-opacity": 0.35,
            filter: "url(#gizmo-shadow)",
          })
        );
      }
    }
  }

  // 5b. Context-Aware Gizmo HUD Pill (berlawanan dengan tombol Rotate; tanpa garis putus-putus)
  if (overlay.hud) {
    const hud = overlay.hud;
    const text = hud.text || "";
    const bw = Math.max(46, text.length * 6.8 + 16);
    const bh = 20;
    const bx = hud.anchor.x - bw * 0.5;
    const by = hud.anchor.y - bh * 0.5;

    overlaySvg.appendChild(
      svgEl("rect", {
        x: bx,
        y: by,
        width: bw,
        height: bh,
        rx: 6,
        fill: hud.snapped ? "#fbbf24" : "#111827",
        stroke: hud.snapped ? "#f59e0b" : "rgba(255, 255, 255, 0.28)",
        "stroke-width": 1,
        filter: "url(#gizmo-shadow)",
      })
    );
    const txt = svgEl("text", {
      x: hud.anchor.x,
      y: by + 13.5,
      "text-anchor": "middle",
      fill: hud.snapped ? "#0b0f19" : "#f8fafc",
      "font-size": 10.5,
      "font-weight": 600,
      "font-family": "ui-monospace, SFMono-Regular, Menlo, monospace",
    });
    txt.textContent = text;
    overlaySvg.appendChild(txt);
  }

  // 6. Marquee selection box
  if (overlay.marquee_rect) {
    const m = rectXYWH(overlay.marquee_rect);
    overlaySvg.appendChild(
      svgEl("rect", {
        x: m.x,
        y: m.y,
        width: m.width,
        height: m.height,
        fill: "rgba(59, 130, 246, 0.14)",
        stroke: "#60a5fa",
        "stroke-width": 1,
        "stroke-dasharray": "4 3",
      })
    );
  }

  viewportEl.style.cursor = CURSOR_MAP[overlay.cursor] || "default";
}

function renderLayerList(state) {
  const layers = state.layers || [];
  const selectedSet = new Set(state.selected || []);
  layerCountEl.textContent = String(layers.length);
  layerListEl.innerHTML = "";

  // Tampilkan urutan paling atas di daftar = layer paling depan
  for (let i = layers.length - 1; i >= 0; i--) {
    const layer = layers[i];
    const row = document.createElement("div");
    row.className = "layer-item" + (selectedSet.has(layer.id) ? " selected" : "");
    row.innerHTML = `
      <span class="layer-name">${escapeHtml(layer.name)}</span>
      <span class="layer-kind">${escapeHtml(layer.kind)}</span>
    `;
    row.addEventListener("click", (ev) => {
      const ids = KEYMAP.additiveSelect(ev)
        ? Array.from(new Set([...(state.selected || []), layer.id]))
        : [layer.id];
      sendInput({ type: "select_nodes", ids });
    });
    layerListEl.appendChild(row);
  }
}

function renderInspector(state) {
  const selectedIds = state.selected || [];
  if (selectedIds.length === 0) {
    inspectorKindEl.textContent = "—";
    inspectorBodyEl.innerHTML =
      `<p class="empty-hint">Klik objek di kanvas atau daftar layer untuk mengedit properti.</p>`;
    return;
  }

  const node = (state.layers || []).find((l) => l.id === selectedIds[0]);
  if (!node) return;

  // Jangan merusak fokus input saat pengguna sedang mengetik di inspector
  if (inspectorBodyEl.dataset.activeNodeId === node.id && inspectorBodyEl.contains(document.activeElement)) {
    syncNumericFields(node);
    return;
  }

  inspectorBodyEl.dataset.activeNodeId = node.id;
  inspectorKindEl.textContent = node.effect_id || node.kind;

  const commit = async (patch) => {
    if (!invoke) return;
    try {
      const next = await invoke("update_node", { nodeId: node.id, patch });
      applyState(next);
    } catch (err) {
      hudStatus.textContent = `Update err: ${err}`;
    }
  };

  inspectorBodyEl.innerHTML = "";

  // Nama
  inspectorBodyEl.appendChild(makeTextField("Name", node.name, (val) => commit({ name: val })));

  // Posisi & Ukuran
  const gridPos = document.createElement("div");
  gridPos.className = "field-grid-2";
  gridPos.appendChild(makeNumberField("X", node.x, 1, "x", (v) => commit({ x: v })));
  gridPos.appendChild(makeNumberField("Y", node.y, 1, "y", (v) => commit({ y: v })));
  gridPos.appendChild(makeNumberField("Width", node.w, 1, "w", (v) => commit({ w: v })));
  gridPos.appendChild(makeNumberField("Height", node.h, 1, "h", (v) => commit({ h: v })));
  inspectorBodyEl.appendChild(gridPos);

  const gridStyle = document.createElement("div");
  gridStyle.className = "field-grid-2";
  gridStyle.appendChild(makeNumberField("Rotation (°)", node.rotation, 1, "rotation", (v) => commit({ rotation: v })));
  gridStyle.appendChild(makeNumberField("Opacity", node.opacity, 0.05, "opacity", (v) => commit({ opacity: v })));
  inspectorBodyEl.appendChild(gridStyle);

  // 3x3 Anchor Point Grid
  inspectorBodyEl.appendChild(
    makeAnchorGrid(node.anchor_x ?? 0.5, node.anchor_y ?? 0.5, (ax, ay) =>
      commit({ anchor_x: ax, anchor_y: ay })
    )
  );

  if (node.kind === "rect") {
    inspectorBodyEl.appendChild(
      makeNumberField("Corner Radius", node.corner_radius, 1, "corner_radius", (v) =>
        commit({ corner_radius: v })
      )
    );
  }

  if (node.kind === "rect" || node.kind === "ellipse" || node.kind === "text") {
    inspectorBodyEl.appendChild(
      makeColorField("Fill Color", node.fill_hex, (hex) => commit({ fill_hex: hex }))
    );
  }

  if (node.kind === "text") {
    const div = document.createElement("div");
    div.className = "divider";
    inspectorBodyEl.appendChild(div);
    inspectorBodyEl.appendChild(
      makeTextField("Text Content", node.text || "", (val) => commit({ text: val }))
    );
    inspectorBodyEl.appendChild(
      makeNumberField("Font Size", node.font_size || 48, 1, "font_size", (v) =>
        commit({ font_size: v })
      )
    );
  }

  // Auto-UI untuk node efek base:*
  if (node.kind === "effect" && node.effect_id) {
    const div = document.createElement("div");
    div.className = "divider";
    inspectorBodyEl.appendChild(div);

    const desc = (state.catalog || []).find((c) => c.id === node.effect_id);
    const paramsObj = node.effect_params || {};
    if (desc && Array.isArray(desc.params)) {
      for (const p of desc.params) {
        const val = paramsObj[p.key] ?? p.default ?? 0;
        if (typeof val === "number") {
          inspectorBodyEl.appendChild(
            makeNumberField(p.label || p.key, val, p.step || 0.05, `fx_${p.key}`, (v) =>
              commit({ effect_params: { [p.key]: v } })
            )
          );
        }
      }
    }
  }
}

function syncNumericFields(node) {
  const map = {
    x: node.x,
    y: node.y,
    w: node.w,
    h: node.h,
    rotation: node.rotation,
    opacity: node.opacity,
  };
  for (const [key, val] of Object.entries(map)) {
    const el = inspectorBodyEl.querySelector(`input[data-field="${key}"]`);
    if (el && document.activeElement !== el) {
      el.value = Number(val).toFixed(key === "opacity" ? 2 : 1);
    }
  }
}

function makeAnchorGrid(ax, ay, onChange) {
  const wrap = document.createElement("div");
  wrap.className = "field-group";
  const lbl = document.createElement("label");
  lbl.textContent = `Anchor Point (${Number(ax).toFixed(1)}, ${Number(ay).toFixed(1)})`;

  const grid = document.createElement("div");
  grid.className = "anchor-grid";
  const coords = [0, 0.5, 1];
  for (const y of coords) {
    for (const x of coords) {
      const btn = document.createElement("button");
      btn.type = "button";
      const active = Math.abs(ax - x) < 0.06 && Math.abs(ay - y) < 0.06;
      btn.className = "anchor-dot" + (active ? " active" : "");
      btn.title = `Anchor (${x}, ${y})`;
      btn.addEventListener("click", () => onChange(x, y));
      grid.appendChild(btn);
    }
  }
  wrap.append(lbl, grid);
  return wrap;
}

function makeTextField(label, value, onChange) {
  const wrap = document.createElement("div");
  wrap.className = "field-group";
  const lbl = document.createElement("label");
  lbl.textContent = label;
  const input = document.createElement("input");
  input.type = "text";
  input.className = "input";
  input.value = value;
  input.addEventListener("change", () => onChange(input.value));
  wrap.append(lbl, input);
  return wrap;
}

function makeNumberField(label, value, step, fieldKey, onChange) {
  const wrap = document.createElement("div");
  wrap.className = "field-group";
  const lbl = document.createElement("label");
  lbl.textContent = label;
  const input = document.createElement("input");
  input.type = "number";
  input.step = String(step);
  input.className = "input";
  input.dataset.field = fieldKey;
  input.value = Number(value).toFixed(step < 1 ? 2 : 1);
  input.addEventListener("change", () => {
    const parsed = parseFloat(input.value);
    if (!Number.isNaN(parsed)) onChange(parsed);
  });
  wrap.append(lbl, input);
  return wrap;
}

function makeColorField(label, hex, onChange) {
  const wrap = document.createElement("div");
  wrap.className = "field-group";
  const lbl = document.createElement("label");
  lbl.textContent = label;
  const row = document.createElement("div");
  row.className = "input-color-row";
  const picker = document.createElement("input");
  picker.type = "color";
  picker.value = normalizeHex6(hex);
  const text = document.createElement("input");
  text.type = "text";
  text.className = "input";
  text.value = hex;

  picker.addEventListener("input", () => {
    text.value = picker.value;
    onChange(picker.value);
  });
  text.addEventListener("change", () => {
    picker.value = normalizeHex6(text.value);
    onChange(text.value);
  });

  row.append(picker, text);
  wrap.append(lbl, row);
  return wrap;
}

function normalizeHex6(hex) {
  if (typeof hex === "string" && /^#[0-9a-fA-F]{6}/.test(hex)) {
    return hex.slice(0, 7);
  }
  return "#ffffff";
}

function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;",
    "<": "&lt;",
    ">": "&gt;",
    '"': "&quot;",
    "'": "&#39;",
  }[ch]));
}

function populateEffectCatalog(catalog) {
  if (catalogLoaded || !Array.isArray(catalog)) return;
  catalogLoaded = true;
  for (const fx of catalog) {
    const opt = document.createElement("option");
    opt.value = fx.id;
    opt.textContent = `+ ${fx.label} (${fx.id})`;
    selectEffectEl.appendChild(opt);
  }
}

function applyState(state) {
  if (!state) return;
  currentState = state;
  populateEffectCatalog(state.catalog);

  // HUD & Playback bar
  const zoomPct = Math.round((state.camera?.zoom || 1) * 100);
  hudZoom.textContent = `${zoomPct}%`;
  hudScene.textContent = `${state.scene.width}×${state.scene.height}`;
  fpsReadout.textContent = `${state.clock.fps} fps`;

  const dur = Math.max(0.1, state.clock.duration || 6.0);
  const t = state.clock.time || 0;
  timeScrubber.max = String(dur);
  timeScrubber.value = String(t);
  timeReadout.textContent = `${t.toFixed(2)}s / ${dur.toFixed(2)}s`;
  btnPlay.textContent = state.clock.is_playing ? "⏸ Pause" : "▶ Play";

  btnSnap.classList.toggle("active", !!state.snap_enabled);
  if (btnUndo) btnUndo.disabled = !state.can_undo;
  if (btnRedo) btnRedo.disabled = !state.can_redo;
  if (window.__ronaSyncParity) window.__ronaSyncParity(state);
  btnSnap.textContent = state.snap_enabled ? "Magnet: ON" : "Magnet: OFF";

  renderLayerList(state);
  renderInspector(state);

  if (state.needs_render) {
    // Tahan overlay sampai bitmap GPU terbaru mendarat agar gizmo & objek bergerak 100% serempak
    pendingOverlay = state.overlay;
    requestFrameRender();
  } else {
    pendingOverlay = null;
    drawStageCanvas();
    drawOverlaySvg(state.overlay);
  }
}

// --- Event Listeners Viewport ---
viewportEl.addEventListener("pointerdown", (ev) => {
  viewportEl.setPointerCapture(ev.pointerId);
  sendInput({
    type: "pointer_down",
    pos: getLocalPos(ev),
    pan: KEYMAP.panPointer(ev),
    modifiers: getModifiers(ev),
  });
});

async function flushPointerMove() {
  if (pointerMoveInFlight || !pointerMovePending) return;
  pointerMoveInFlight = true;
  const payload = pointerMovePending;
  pointerMovePending = null;
  await sendInput(payload);
  pointerMoveInFlight = false;
  if (pointerMovePending) {
    flushPointerMove();
  }
}

viewportEl.addEventListener("pointermove", (ev) => {
  pointerMovePending = {
    type: "pointer_move",
    pos: getLocalPos(ev),
    modifiers: getModifiers(ev),
  };
  flushPointerMove();
});

viewportEl.addEventListener("pointerup", (ev) => {
  if (viewportEl.hasPointerCapture(ev.pointerId)) {
    viewportEl.releasePointerCapture(ev.pointerId);
  }
  sendInput({
    type: "pointer_up",
    pos: getLocalPos(ev),
    modifiers: getModifiers(ev),
  });
});

viewportEl.addEventListener(
  "wheel",
  (ev) => {
    ev.preventDefault();
    const isZoom = KEYMAP.zoomWheel(ev) || Math.abs(ev.deltaX) === 0;
    if (isZoom) {
      const factor = Math.max(0.5, Math.min(2.0, 1.0 - ev.deltaY * 0.002));
      sendInput({
        type: "zoom_at",
        pos: getLocalPos(ev),
        factor,
      });
    } else {
      sendInput({
        type: "pan",
        delta: { x: -ev.deltaX, y: -ev.deltaY },
      });
    }
  },
  { passive: false }
);

// --- Toolbar & Keyboard ---
btnAddRect.addEventListener("click", async () => {
  if (!invoke) return;
  applyState(await invoke("add_node", { kind: "rect", name: null }));
});

btnAddEllipse.addEventListener("click", async () => {
  if (!invoke) return;
  applyState(await invoke("add_node", { kind: "ellipse", name: null }));
});

btnAddText.addEventListener("click", async () => {
  if (!invoke) return;
  applyState(await invoke("add_node", { kind: "text", name: null }));
});

selectEffectEl.addEventListener("change", async () => {
  const id = selectEffectEl.value;
  if (!id || !invoke) return;
  selectEffectEl.value = "";
  applyState(await invoke("add_node", { kind: `effect:${id}`, name: null }));
});

btnFit.addEventListener("click", () => sendInput({ type: "fit_scene", padding_px: 32 }));

btnSnap.addEventListener("click", async () => {
  if (!invoke || !currentState) return;
  applyState(await invoke("set_snap_enabled", { enabled: !currentState.snap_enabled }));
});

btnDelete.addEventListener("click", async () => {
  if (!invoke) return;
  applyState(await invoke("delete_selected"));
});


btnImportMedia?.addEventListener("click", async () => {
  if (!invoke) return;
  const path = window.prompt("Masukkan path lengkap Gambar (.png/.jpg/.webp), Video (.mp4/.mov), atau Audio (.mp3/.wav):");
  if (!path) return;
  try {
    hudStatus.textContent = "Importing...";
    applyState(await invoke("import_media", { path }));
    hudStatus.textContent = "Media imported";
  } catch (err) {
    hudStatus.textContent = `Import err: ${err}`;
    window.alert(`Gagal impor media: ${err}`);
  }
});

btnExportPng?.addEventListener("click", async () => {
  if (!invoke) return;
  const path = window.prompt("Simpan hasil render PNG ke path:", "rona-render.png");
  if (!path) return;
  try {
    hudStatus.textContent = "Exporting PNG...";
    const saved = await invoke("export_png", { path });
    hudStatus.textContent = `Saved: ${saved}`;
  } catch (err) {
    hudStatus.textContent = `Export err: ${err}`;
    window.alert(`Gagal export PNG: ${err}`);
  }
});

// Dukungan native Drag & Drop file dari Windows Explorer ke jendela Tauri v2
if (window.__TAURI__?.webview?.getCurrentWebview) {
  window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(async (event) => {
    if (event.payload?.type === "drop" && Array.isArray(event.payload.paths)) {
      for (const path of event.payload.paths) {
        try {
          hudStatus.textContent = "Importing...";
          applyState(await invoke("import_media", { path }));
        } catch (err) {
          hudStatus.textContent = `Import err: ${err}`;
        }
      }
    }
  });
}

btnReset.addEventListener("click", async () => {
  if (!invoke) return;
  inspectorBodyEl.dataset.activeNodeId = "";
  applyState(await invoke("reset_demo_scene"));
});

btnPlay.addEventListener("click", () => {
  if (!currentState) return;
  sendInput({ type: "set_playing", playing: !currentState.clock.is_playing });
});

btnStepBack.addEventListener("click", () => {
  if (!currentState) return;
  const step = 1.0 / (currentState.clock.fps || 30);
  sendInput({ type: "seek", time: Math.max(0, currentState.clock.time - step) });
});

btnStepFwd.addEventListener("click", () => {
  if (!currentState) return;
  const step = 1.0 / (currentState.clock.fps || 30);
  sendInput({ type: "seek", time: currentState.clock.time + step });
});

timeScrubber.addEventListener("input", () => {
  sendInput({ type: "seek", time: parseFloat(timeScrubber.value) || 0 });
});

async function doUndo() {
  if (!invoke || !currentState?.can_undo) return;
  try {
    applyState(await invoke("undo"));
    hudStatus.textContent = "Undo";
  } catch (err) {
    hudStatus.textContent = String(err);
  }
}

async function doRedo() {
  if (!invoke || !currentState?.can_redo) return;
  try {
    applyState(await invoke("redo"));
    hudStatus.textContent = "Redo";
  } catch (err) {
    hudStatus.textContent = String(err);
  }
}

async function doSaveProject(forcePrompt = false) {
  if (!invoke) return;
  let path = !forcePrompt ? currentState?.project_path || null : null;
  if (!path) {
    path = window.prompt("Path file proyek .rona untuk disimpan:", "project.rona");
    if (!path) return;
  }
  try {
    applyState(await invoke("save_project", { path }));
    hudStatus.textContent = `Saved: ${path}`;
  } catch (err) {
    hudStatus.textContent = `Save error: ${err}`;
  }
}

async function doOpenProject() {
  if (!invoke) return;
  const path = window.prompt("Path file proyek .rona untuk dibuka:", currentState?.project_path || "project.rona");
  if (!path) return;
  try {
    applyState(await invoke("open_project", { path }));
    hudStatus.textContent = `Opened: ${path}`;
  } catch (err) {
    hudStatus.textContent = `Open error: ${err}`;
  }
}

if (btnUndo) btnUndo.addEventListener("click", doUndo);
if (btnRedo) btnRedo.addEventListener("click", doRedo);
if (btnSave) btnSave.addEventListener("click", () => doSaveProject(false));
if (btnOpen) btnOpen.addEventListener("click", doOpenProject);

window.addEventListener("keydown", async (ev) => {
  if (ev.target && ["INPUT", "TEXTAREA", "SELECT"].includes(ev.target.tagName)) return;
  const mod = ev.ctrlKey || ev.metaKey;
  if (mod && ev.key.toLowerCase() === "z") {
    ev.preventDefault();
    if (ev.shiftKey) await doRedo();
    else await doUndo();
    return;
  }
  if (mod && ev.key.toLowerCase() === "y") {
    ev.preventDefault();
    await doRedo();
    return;
  }
  if (mod && ev.key.toLowerCase() === "s") {
    ev.preventDefault();
    await doSaveProject(ev.shiftKey);
    return;
  }
  if (mod && ev.key.toLowerCase() === "o") {
    ev.preventDefault();
    await doOpenProject();
    return;
  }
  if (ev.code === "Space") {
    ev.preventDefault();
    if (currentState) {
      sendInput({ type: "set_playing", playing: !currentState.clock.is_playing });
    }
  } else if (ev.key === "Delete" || ev.key === "Backspace") {
    if (invoke) applyState(await invoke("delete_selected"));
  } else if (ev.key === "0") {
    sendInput({ type: "fit_scene", padding_px: 32 });
  } else if (ev.key === "Escape") {
    sendInput({ type: "clear_selection" });
  }
});

// Resize observer untuk menjaga koordinat kamera sinkron
const ro = new ResizeObserver(() => {
  const w = Math.max(1, Math.round(viewportEl.clientWidth));
  const h = Math.max(1, Math.round(viewportEl.clientHeight));
  sendInput({
    type: "resize",
    width: w,
    height: h,
    scale_factor: window.devicePixelRatio || 1,
  });
});

// Loop playback (hanya aktif tick saat is_playing = true -> 0% CPU/GPU saat diam)
function animationLoop(now) {
  const dt = Math.min(0.1, (now - lastFrameTime) / 1000);
  lastFrameTime = now;
  if (currentState?.clock?.is_playing) {
    sendInput({ type: "tick", dt_secs: dt });
  }
  requestAnimationFrame(animationLoop);
}

async function init() {
  if (!invoke) {
    hudStatus.textContent = "Run inside Tauri v2 (cargo tauri dev)";
    return;
  }
  const initial = await invoke("get_state");
  applyState(initial);
  ro.observe(viewportEl);
  await sendInput({
    type: "resize",
    width: Math.max(1, Math.round(viewportEl.clientWidth)),
    height: Math.max(1, Math.round(viewportEl.clientHeight)),
    scale_factor: window.devicePixelRatio || 1,
  });
  await sendInput({ type: "fit_scene", padding_px: 32 });
  requestAnimationFrame(animationLoop);
}

init();


// === Desktop Parity: Media Bin, Timeline Tracks, Scene Modal, Layer Ops, Export ===
(function initDesktopParity() {
  const tabLayers = document.getElementById("tab-layers");
  const tabMedia = document.getElementById("tab-media");
  const mediaListEl = document.getElementById("media-list");
  const mediaCountEl = document.getElementById("media-count");
  const timelineTracksEl = document.getElementById("timeline-tracks");
  const btnDuplicate = document.getElementById("btn-duplicate");
  const btnGroup = document.getElementById("btn-group");
  const btnUngroup = document.getElementById("btn-ungroup");
  const btnZoomIn = document.getElementById("btn-zoom-in");
  const btnZoomOut = document.getElementById("btn-zoom-out");
  const selectExport = document.getElementById("select-export");
  const btnSceneSettings = document.getElementById("btn-scene-settings");
  const sceneModal = document.getElementById("scene-modal");
  const btnCloseSceneModal = document.getElementById("btn-close-scene-modal");
  const btnApplyScene = document.getElementById("btn-apply-scene");

  if (tabLayers && tabMedia && mediaListEl) {
    tabLayers.addEventListener("click", () => {
      tabLayers.classList.add("active");
      tabMedia.classList.remove("active");
      layerListEl.style.display = "";
      mediaListEl.style.display = "none";
    });
    tabMedia.addEventListener("click", () => {
      tabMedia.classList.add("active");
      tabLayers.classList.remove("active");
      layerListEl.style.display = "none";
      mediaListEl.style.display = "";
    });
  }

  function renderMediaAndTracks(state) {
    if (!state) return;
    if (mediaCountEl) mediaCountEl.textContent = String((state.media || []).length);
    if (mediaListEl) {
      mediaListEl.innerHTML = "";
      const items = state.media || [];
      if (items.length === 0) {
        mediaListEl.innerHTML = '<p class="empty-hint">Belum ada media. Klik + Media atau drag &amp; drop gambar/video/audio.</p>';
      } else {
        for (const m of items) {
          const card = document.createElement("div");
          card.className = "media-item";
          const meta =
            m.duration_secs != null
              ? `${m.kind} · ${m.duration_secs.toFixed(1)}s`
              : `${m.kind}${m.width ? ` · ${m.width}×${m.height}` : ""}`;
          card.innerHTML = `<div>${m.name}</div><div class="media-meta">${meta}</div>`;
          mediaListEl.appendChild(card);
        }
      }
    }
    if (timelineTracksEl) {
      timelineTracksEl.innerHTML = "";
      const dur = Math.max(0.5, state.scene?.duration || 6.0);
      const curTime = state.clock?.time || 0;
      const playPct = Math.max(0, Math.min(100, (curTime / dur) * 100));
      const mediaMap = new Map((state.media || []).map((m) => [m.name, m]));
      const layers = [...(state.layers || [])].reverse();
      for (const layer of layers) {
        const row = document.createElement("div");
        row.className = "track-row";
        const start = Math.max(0, layer.start || 0);
        const ldur = layer.duration != null ? layer.duration : dur - start;
        const leftPct = Math.max(0, Math.min(100, (start / dur) * 100));
        const widthPct = Math.max(2, Math.min(100 - leftPct, (ldur / dur) * 100));
        const isAudio = (layer.kind || "").toLowerCase().includes("audio");
        const isSel = (state.selected || []).includes(layer.id);

        const clip = document.createElement("div");
        clip.className = `track-clip${isAudio ? " audio" : ""}${isSel ? " selected" : ""}`;
        clip.style.left = `${leftPct}%`;
        clip.style.width = `${widthPct}%`;
        clip.textContent = layer.name || layer.kind;
        if (isAudio) {
          const m = mediaMap.get(layer.name);
          if (m && Array.isArray(m.waveform_peaks) && m.waveform_peaks.length) {
            const wf = document.createElement("div");
            wf.className = "waveform-bars";
            for (const p of m.waveform_peaks) {
              const b = document.createElement("span");
              b.style.height = `${Math.max(12, Math.round(p * 100))}%`;
              wf.appendChild(b);
            }
            clip.appendChild(wf);
          }
        }
        row.appendChild(clip);
        const ph = document.createElement("div");
        ph.className = "track-playhead";
        ph.style.left = `${playPct}%`;
        row.appendChild(ph);
        row.addEventListener("click", () => {
          sendInput({ type: "select_nodes", ids: [layer.id] });
        });
        timelineTracksEl.appendChild(row);
      }
    }
  }

  window.__ronaSyncParity = renderMediaAndTracks;

  if (btnDuplicate) {
    btnDuplicate.addEventListener("click", async () => {
      if (!invoke) return;
      try { applyState(await invoke("duplicate_selected")); } catch (e) { hudStatus.textContent = String(e); }
    });
  }
  if (btnGroup) {
    btnGroup.addEventListener("click", async () => {
      if (!invoke) return;
      try { applyState(await invoke("group_selected")); } catch (e) { hudStatus.textContent = String(e); }
    });
  }
  if (btnUngroup) {
    btnUngroup.addEventListener("click", async () => {
      if (!invoke) return;
      try { applyState(await invoke("ungroup_selected")); } catch (e) { hudStatus.textContent = String(e); }
    });
  }
  if (btnZoomIn) {
    btnZoomIn.addEventListener("click", () => {
      const rect = viewportEl.getBoundingClientRect();
      sendInput({ type: "zoom_at", pos: { x: rect.width * 0.5, y: rect.height * 0.5 }, factor: 1.2 });
    });
  }
  if (btnZoomOut) {
    btnZoomOut.addEventListener("click", () => {
      const rect = viewportEl.getBoundingClientRect();
      sendInput({ type: "zoom_at", pos: { x: rect.width * 0.5, y: rect.height * 0.5 }, factor: 0.833 });
    });
  }
  if (selectExport) {
    selectExport.addEventListener("change", async () => {
      const mode = selectExport.value;
      selectExport.value = "";
      if (!invoke || !mode) return;
      try {
        if (mode === "png") {
          const path = window.prompt("Path output PNG:", "render.png");
          if (!path) return;
          const saved = await invoke("export_png", { path });
          hudStatus.textContent = `PNG exported: ${saved}`;
        } else if (mode === "wav") {
          const path = window.prompt("Path output Audio WAV:", "mixdown.wav");
          if (!path) return;
          const saved = await invoke("export_wav", { path });
          hudStatus.textContent = `WAV exported: ${saved}`;
        } else if (mode === "seq") {
          const dir = window.prompt("Folder output PNG sequence:", "frames");
          if (!dir) return;
          const res = await invoke("export_image_sequence", { dir });
          hudStatus.textContent = `Exported ${res.frames} frames @ ${res.fps}fps → ${res.dir}`;
        }
      } catch (err) {
        hudStatus.textContent = `Export error: ${err}`;
      }
    });
  }

  // Scene Settings Modal
  if (btnSceneSettings && sceneModal) {
    btnSceneSettings.addEventListener("click", () => {
      if (!currentState?.scene) return;
      document.getElementById("scene-name-input").value = currentState.scene.name || "";
      document.getElementById("scene-w-input").value = currentState.scene.width || 1280;
      document.getElementById("scene-h-input").value = currentState.scene.height || 720;
      document.getElementById("scene-fps-input").value = currentState.scene.fps || 30;
      document.getElementById("scene-dur-input").value = currentState.scene.duration || 6.0;
      document.getElementById("scene-bg-input").value = (currentState.scene.bg_hex || "#0e131f").toLowerCase();
      sceneModal.style.display = "flex";
    });
    if (btnCloseSceneModal) {
      btnCloseSceneModal.addEventListener("click", () => { sceneModal.style.display = "none"; });
    }
    sceneModal.querySelectorAll(".preset-btn").forEach((b) => {
      b.addEventListener("click", () => {
        document.getElementById("scene-w-input").value = b.dataset.w;
        document.getElementById("scene-h-input").value = b.dataset.h;
      });
    });
    if (btnApplyScene) {
      btnApplyScene.addEventListener("click", async () => {
        if (!invoke) return;
        const patch = {
          name: document.getElementById("scene-name-input").value.trim(),
          width: parseInt(document.getElementById("scene-w-input").value, 10) || 1280,
          height: parseInt(document.getElementById("scene-h-input").value, 10) || 720,
          fps: parseInt(document.getElementById("scene-fps-input").value, 10) || 30,
          duration: parseFloat(document.getElementById("scene-dur-input").value) || 6.0,
          bg_hex: document.getElementById("scene-bg-input").value || "#0e131f",
        };
        try {
          applyState(await invoke("update_scene_settings", { patch }));
          sceneModal.style.display = "none";
          hudStatus.textContent = `Scene: ${patch.width}×${patch.height} @ ${patch.fps}fps`;
        } catch (err) {
          hudStatus.textContent = String(err);
        }
      });
    }
  }

  // Extra keyboard shortcuts: Ctrl+D, Ctrl+G, Ctrl+Shift+G, Arrow nudge
  window.addEventListener("keydown", async (ev) => {
    if (ev.target && ["INPUT", "TEXTAREA", "SELECT"].includes(ev.target.tagName)) return;
    if (!invoke) return;
    const mod = ev.ctrlKey || ev.metaKey;
    if (mod && ev.key.toLowerCase() === "d") {
      ev.preventDefault();
      try { applyState(await invoke("duplicate_selected")); } catch (e) { hudStatus.textContent = String(e); }
    } else if (mod && ev.key.toLowerCase() === "g") {
      ev.preventDefault();
      try {
        applyState(await invoke(ev.shiftKey ? "ungroup_selected" : "group_selected"));
      } catch (e) {
        hudStatus.textContent = String(e);
      }
    } else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(ev.key)) {
      const sel = currentState?.selected || [];
      if (sel.length !== 1) return;
      const layer = (currentState?.layers || []).find((l) => l.id === sel[0]);
      if (!layer) return;
      ev.preventDefault();
      const step = ev.shiftKey ? 10 : 1;
      const patch = {};
      if (ev.key === "ArrowLeft") patch.x = (layer.x || 0) - step;
      if (ev.key === "ArrowRight") patch.x = (layer.x || 0) + step;
      if (ev.key === "ArrowUp") patch.y = (layer.y || 0) - step;
      if (ev.key === "ArrowDown") patch.y = (layer.y || 0) + step;
      try { applyState(await invoke("update_node", { nodeId: layer.id, patch })); } catch (e) { hudStatus.textContent = String(e); }
    }
  });

  // Pump real-time audio buffer gently during playback (no-op if built without audio-output).
  setInterval(() => {
    if (invoke && currentState?.clock?.is_playing) {
      invoke("pump_audio").catch(() => {});
    }
  }, 40);
})();
