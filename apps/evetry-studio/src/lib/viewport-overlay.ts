import type { OverlayBox, OverlayFrame } from "@/lib/rona-types";

export interface GuideStyle {
  stroke: string;
  dash?: number[];
  halo?: boolean;
}

export const GUIDE_STYLE: Record<string, GuideStyle> = {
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

export const CURSOR_MAP: Record<string, string> = {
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
  crosshair: "crosshair",
};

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

/**
 * Menggambar seluruh overlay viewport (outline scene, hover, multi-select, Smart Guides
 * bergaya Illustrator dengan T-caps, marquee, kurva Text on Path, OBB seleksi, dan handle gizmo)
 * ke Canvas 2D HiDPI tanpa menyentuh DOM/React tree.
 */
export function drawOverlayCanvas(
  ctx: CanvasRenderingContext2D,
  overlay: OverlayFrame,
  vw: number,
  vh: number,
  isPlaying = false,
  labelsOnly = false,
): void {
  ctx.clearRect(0, 0, vw, vh);
  if (isPlaying) return;

  // Hybrid GPU mode: seluruh vektor gizmo, handles, guides, bezier, & Shape Builder sudah
  // dirender atomik di Rust Vello pada swapchain yang sama (0-frame desync).
  // Canvas 2D hanya menggambar badge teks kecil pada Smart Guides (mis. "24 px").
  if (labelsOnly) {
    for (const g of overlay.guides) {
      if (!g.label) continue;
      const mx = (g.from.x + g.to.x) * 0.5;
      const my = (g.from.y + g.to.y) * 0.5;
      ctx.save();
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
      ctx.restore();
    }
    return;
  }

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

  // 2. Hover outline (transparan saat tidak terseleksi; opacity 1 setara gizmo saat aktif)
  if (overlay.hover_outline) {
    const ho = overlay.hover_outline;
    const inMembers = Boolean(overlay.member_outlines?.some((m) => m.node_id === ho.node_id));
    const isSelected = inMembers || overlay.selection_box?.node_id === ho.node_id;
    if (!inMembers) {
      ctx.save();
      ctx.strokeStyle = isSelected ? "#ffffff" : "rgba(255,255,255,0.38)";
      ctx.lineJoin = "round";
      ctx.lineCap = "round";
      if (ho.paths && ho.paths.length > 0) {
        ctx.lineWidth = isSelected ? 1.25 : 1;
        for (const hp of ho.paths) {
          if (!hp.points || hp.points.length < 2) continue;
          ctx.beginPath();
          ctx.moveTo(hp.points[0].x, hp.points[0].y);
          for (let i = 1; i < hp.points.length; i++) {
            ctx.lineTo(hp.points[i].x, hp.points[i].y);
          }
          if (hp.closed) ctx.closePath();
          ctx.stroke();
        }
      } else {
        ctx.lineWidth = isSelected ? 1.25 : 0.75;
        traceBoxPath(ctx, ho.bounds);
        ctx.stroke();
      }
      ctx.restore();
    }
  }

  // 3. Member outlines (single-select shape contour & multi-select, opacity 1 setara gizmo)
  if (overlay.member_outlines && overlay.member_outlines.length > 0) {
    const isMulti = overlay.member_outlines.length > 1;
    ctx.save();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.25;
    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    for (const mo of overlay.member_outlines) {
      if (mo.paths && mo.paths.length > 0) {
        for (const mp of mo.paths) {
          if (!mp.points || mp.points.length < 2) continue;
          ctx.beginPath();
          ctx.moveTo(mp.points[0].x, mp.points[0].y);
          for (let i = 1; i < mp.points.length; i++) {
            ctx.lineTo(mp.points[i].x, mp.points[i].y);
          }
          if (mp.closed) ctx.closePath();
          ctx.stroke();
        }
      } else if (isMulti) {
        traceBoxPath(ctx, mo.bounds);
        ctx.stroke();
      }
    }
    ctx.restore();
  }

  // 4. Smart guides & angle snap guides (T-caps & crisp hairlines)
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
  const SCRIPT_AMBER = "#f59e0b";
  if (overlay.selection_box) {
    ctx.save();
    traceBoxPath(ctx, overlay.selection_box);
    ctx.strokeStyle = "rgba(0,0,0,0.55)";
    ctx.lineWidth = 2.5;
    ctx.stroke();
    ctx.strokeStyle = overlay.selection_box.script_controlled ? SCRIPT_AMBER : "#ffffff";
    ctx.lineWidth = 1.25;
    ctx.stroke();
    ctx.restore();
  }

  // 8. Gizmo handles
  for (const h of overlay.handles) {
    const { x, y } = h.screen_pos;
    const isScript = Boolean(h.script_controlled);
    const fillCol = isScript ? SCRIPT_AMBER : "#ffffff";
    ctx.save();
    ctx.shadowColor = "rgba(0,0,0,0.45)";
    ctx.shadowBlur = 3;
    ctx.shadowOffsetX = 0;
    ctx.shadowOffsetY = 1;

    if (h.kind === "pivot") {
      ctx.strokeStyle = fillCol;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(x, y, 5, 0, Math.PI * 2);
      ctx.stroke();
      ctx.fillStyle = fillCol;
      ctx.beginPath();
      ctx.arc(x, y, 1.8, 0, Math.PI * 2);
      ctx.fill();
    } else if (h.kind === "rotate") {
      ctx.translate(x, y);
      ctx.fillStyle = "#18181b";
      ctx.strokeStyle = isScript ? SCRIPT_AMBER : "rgba(255,255,255,0.65)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(0, 0, 12, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();

      ctx.shadowColor = "transparent";
      ctx.strokeStyle = isScript ? SCRIPT_AMBER : "#ffffff";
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
      ctx.fillStyle = fillCol;
      ctx.fill();
      ctx.strokeStyle = "rgba(24,24,27,0.4)";
      ctx.lineWidth = 1;
      ctx.stroke();
    } else {
      ctx.fillStyle = fillCol;
      ctx.strokeStyle = "rgba(24,24,27,0.4)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.arc(x, y, 5.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
    ctx.restore();
  }

  // 8. Vector Edit Mode overlay (segments, Bezier tangent handles, anchor vertices, Pen preview)
  const ve = overlay.vector_edit;
  if (ve) {
    // 8a0. Planar Regions (Paint Bucket & Shape Builder hover highlight)
    if (ve.regions && ve.regions.length > 0) {
      for (const reg of ve.regions) {
        if (reg.polygon.length < 3) continue;
        ctx.save();
        ctx.beginPath();
        ctx.moveTo(reg.polygon[0].x, reg.polygon[0].y);
        for (let i = 1; i < reg.polygon.length; i++) {
          ctx.lineTo(reg.polygon[i].x, reg.polygon[i].y);
        }
        ctx.closePath();
        if (reg.hovered) {
          ctx.fillStyle = reg.filled ? "rgba(255,255,255,0.18)" : "rgba(255,255,255,0.10)";
          ctx.fill();
          ctx.strokeStyle = "rgba(255,255,255,0.9)";
          ctx.lineWidth = 1.5;
          ctx.stroke();
        } else if (!reg.filled) {
          ctx.setLineDash([3, 3]);
          ctx.strokeStyle = "rgba(161,161,170,0.45)";
          ctx.lineWidth = 1;
          ctx.stroke();
        }
        ctx.restore();
      }
    }

    // 8a. Segments
    for (const seg of ve.segments) {
      ctx.save();
      ctx.beginPath();
      ctx.moveTo(seg.p0.x, seg.p0.y);
      ctx.bezierCurveTo(seg.c1.x, seg.c1.y, seg.c2.x, seg.c2.y, seg.p3.x, seg.p3.y);
      // Dark halo for contrast on bright shapes
      ctx.strokeStyle = "rgba(9,9,11,0.75)";
      ctx.lineWidth = seg.hovered ? 4.5 : 3;
      ctx.stroke();
      ctx.strokeStyle = seg.hovered ? "#ffffff" : "rgba(244,244,245,0.9)";
      ctx.lineWidth = seg.hovered ? 2.2 : 1.35;
      ctx.stroke();
      ctx.restore();
    }

    // 8a2. Lasso freehand selection polygon
    if (ve.lasso_polygon && ve.lasso_polygon.length >= 2) {
      ctx.save();
      ctx.beginPath();
      ctx.moveTo(ve.lasso_polygon[0].x, ve.lasso_polygon[0].y);
      for (let i = 1; i < ve.lasso_polygon.length; i++) {
        ctx.lineTo(ve.lasso_polygon[i].x, ve.lasso_polygon[i].y);
      }
      ctx.closePath();
      ctx.fillStyle = "rgba(255,255,255,0.08)";
      ctx.fill();
      ctx.setLineDash([4, 3]);
      ctx.strokeStyle = "rgba(250,250,250,0.9)";
      ctx.lineWidth = 1.25;
      ctx.stroke();
      ctx.restore();
    }

    // 8a3. Shape Builder merge drag trail
    if (ve.shape_builder_trail && ve.shape_builder_trail.length >= 2) {
      ctx.save();
      ctx.beginPath();
      ctx.moveTo(ve.shape_builder_trail[0].x, ve.shape_builder_trail[0].y);
      for (let i = 1; i < ve.shape_builder_trail.length; i++) {
        ctx.lineTo(ve.shape_builder_trail[i].x, ve.shape_builder_trail[i].y);
      }
      ctx.strokeStyle = "rgba(9,9,11,0.7)";
      ctx.lineWidth = 4;
      ctx.stroke();
      ctx.setLineDash([5, 3]);
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.8;
      ctx.stroke();
      ctx.restore();
    }

    // 8a4. Variable Width profile handles
    if (ve.width_handles && ve.width_handles.length > 0) {
      for (const wh of ve.width_handles) {
        ctx.save();
        ctx.strokeStyle = "rgba(250,250,250,0.9)";
        ctx.lineWidth = 1.4;
        ctx.beginPath();
        ctx.moveTo(wh.left_pos.x, wh.left_pos.y);
        ctx.lineTo(wh.right_pos.x, wh.right_pos.y);
        ctx.stroke();

        for (const pt of [wh.left_pos, wh.right_pos]) {
          ctx.beginPath();
          ctx.arc(pt.x, pt.y, 4, 0, Math.PI * 2);
          ctx.fillStyle = "#ffffff";
          ctx.fill();
          ctx.strokeStyle = "#18181b";
          ctx.lineWidth = 1.3;
          ctx.stroke();
        }
        ctx.beginPath();
        ctx.arc(wh.center_pos.x, wh.center_pos.y, 3, 0, Math.PI * 2);
        ctx.fillStyle = "#18181b";
        ctx.fill();
        ctx.strokeStyle = "#ffffff";
        ctx.lineWidth = 1.3;
        ctx.stroke();
        ctx.restore();
      }
    }

    // 8b. Pen rubber-band preview (cubic Bezier live preview)
    if (ve.pen_preview) {
      const pp = ve.pen_preview;
      ctx.save();
      ctx.setLineDash([4, 4]);
      ctx.strokeStyle = "rgba(250,250,250,0.85)";
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      ctx.moveTo(pp.p0.x, pp.p0.y);
      ctx.bezierCurveTo(pp.c1.x, pp.c1.y, pp.c2.x, pp.c2.y, pp.p3.x, pp.p3.y);
      ctx.stroke();
      ctx.restore();
    }

    // 8c. Bezier tangent handle stems & diamond grips
    for (const h of ve.handles) {
      ctx.save();
      ctx.strokeStyle = "rgba(212,212,216,0.75)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(h.anchor_pos.x, h.anchor_pos.y);
      ctx.lineTo(h.handle_pos.x, h.handle_pos.y);
      ctx.stroke();

      const r = h.hovered ? 4.5 : 3.6;
      ctx.translate(h.handle_pos.x, h.handle_pos.y);
      ctx.rotate(Math.PI / 4);
      ctx.fillStyle = h.hovered ? "#ffffff" : "#18181b";
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.35;
      ctx.fillRect(-r, -r, r * 2, r * 2);
      ctx.strokeRect(-r, -r, r * 2, r * 2);
      ctx.restore();
    }

    // 8d. Anchor vertices
    for (const v of ve.vertices) {
      ctx.save();
      const radius = v.hovered ? 5.5 : v.selected ? 5 : 4.2;
      ctx.shadowColor = "rgba(0,0,0,0.5)";
      ctx.shadowBlur = 3;
      ctx.beginPath();
      ctx.arc(v.screen_pos.x, v.screen_pos.y, radius, 0, Math.PI * 2);
      if (v.selected) {
        ctx.fillStyle = "#18181b";
        ctx.fill();
        ctx.strokeStyle = "#ffffff";
        ctx.lineWidth = 2;
        ctx.stroke();
      } else {
        ctx.fillStyle = "#ffffff";
        ctx.fill();
        ctx.strokeStyle = "#18181b";
        ctx.lineWidth = 1.4;
        ctx.stroke();
      }
      ctx.restore();
    }
  }

  // 9. Multi-Layer Interactive Shape Builder overlay
  if (overlay.shape_builder) {
    const sb = overlay.shape_builder;
    for (const reg of sb.regions) {
      if (reg.polygon.length < 3) continue;
      ctx.save();
      ctx.beginPath();
      ctx.moveTo(reg.polygon[0].x, reg.polygon[0].y);
      for (let i = 1; i < reg.polygon.length; i++) {
        ctx.lineTo(reg.polygon[i].x, reg.polygon[i].y);
      }
      ctx.closePath();

      if (reg.in_drag) {
        ctx.fillStyle = sb.is_erase_mode
          ? "rgba(239,68,68,0.32)"
          : "rgba(255,255,255,0.34)";
      } else if (reg.hovered) {
        ctx.fillStyle = sb.is_erase_mode
          ? "rgba(239,68,68,0.24)"
          : "rgba(255,255,255,0.22)";
      } else {
        ctx.fillStyle = "rgba(255,255,255,0.06)";
      }
      ctx.fill();

      ctx.setLineDash([4, 3]);
      ctx.strokeStyle =
        reg.in_drag || reg.hovered
          ? sb.is_erase_mode
            ? "rgba(248,113,113,0.95)"
            : "rgba(255,255,255,0.95)"
          : "rgba(212,212,216,0.45)";
      ctx.lineWidth = reg.in_drag || reg.hovered ? 1.5 : 1;
      ctx.stroke();
      ctx.restore();
    }

    if (sb.drag_trail && sb.drag_trail.length >= 2) {
      ctx.save();
      ctx.beginPath();
      ctx.moveTo(sb.drag_trail[0].x, sb.drag_trail[0].y);
      for (let i = 1; i < sb.drag_trail.length; i++) {
        ctx.lineTo(sb.drag_trail[i].x, sb.drag_trail[i].y);
      }
      ctx.strokeStyle = "rgba(9,9,11,0.75)";
      ctx.lineWidth = 4;
      ctx.stroke();
      ctx.setLineDash([5, 3]);
      ctx.strokeStyle = sb.is_erase_mode ? "#f87171" : "#ffffff";
      ctx.lineWidth = 1.8;
      ctx.stroke();
      ctx.restore();
    }
  }

  // 10. Interactive Crop Edit overlay (Canvas 2D fallback parity)
  if (overlay.crop_edit) {
    const ce = overlay.crop_edit;
    const fc = ce.full_corners;
    const cc = ce.crop_corners;

    // 10a. Dimmed outside region (evenodd between full frame & crop window)
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(fc[0].x, fc[0].y);
    for (let i = 1; i < 4; i++) ctx.lineTo(fc[i].x, fc[i].y);
    ctx.closePath();
    ctx.moveTo(cc[0].x, cc[0].y);
    for (let i = 1; i < 4; i++) ctx.lineTo(cc[i].x, cc[i].y);
    ctx.closePath();
    ctx.fillStyle = "rgba(9,9,11,0.60)";
    ctx.fill("evenodd");
    ctx.restore();

    // 10b. Dashed outline of full original frame
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(fc[0].x, fc[0].y);
    for (let i = 1; i < 4; i++) ctx.lineTo(fc[i].x, fc[i].y);
    ctx.closePath();
    ctx.setLineDash([4, 4]);
    ctx.strokeStyle = "rgba(255,255,255,0.38)";
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.restore();

    // 10c. Rule-of-thirds grid inside crop window
    const lerpPt = (a: { x: number; y: number }, b: { x: number; y: number }, t: number) => ({
      x: a.x + (b.x - a.x) * t,
      y: a.y + (b.y - a.y) * t,
    });
    ctx.save();
    ctx.strokeStyle = ce.is_dragging ? "rgba(255,255,255,0.45)" : "rgba(255,255,255,0.27)";
    ctx.lineWidth = 0.75;
    for (const t of [1 / 3, 2 / 3]) {
      const vt0 = lerpPt(cc[0], cc[1], t);
      const vt1 = lerpPt(cc[3], cc[2], t);
      ctx.beginPath();
      ctx.moveTo(vt0.x, vt0.y);
      ctx.lineTo(vt1.x, vt1.y);
      ctx.stroke();

      const ht0 = lerpPt(cc[0], cc[3], t);
      const ht1 = lerpPt(cc[1], cc[2], t);
      ctx.beginPath();
      ctx.moveTo(ht0.x, ht0.y);
      ctx.lineTo(ht1.x, ht1.y);
      ctx.stroke();
    }
    ctx.restore();

    // 10d. Crisp active crop border with subtle halo
    ctx.save();
    ctx.beginPath();
    ctx.moveTo(cc[0].x, cc[0].y);
    for (let i = 1; i < 4; i++) ctx.lineTo(cc[i].x, cc[i].y);
    ctx.closePath();
    ctx.strokeStyle = "rgba(9,9,11,0.55)";
    ctx.lineWidth = 3;
    ctx.stroke();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.25;
    ctx.stroke();
    ctx.restore();

    // 10e. Rotated L-bracket corners & edge bars
    const unit = (a: { x: number; y: number }, b: { x: number; y: number }) => {
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const len = Math.hypot(dx, dy) || 1;
      return { x: dx / len, y: dy / len };
    };
    const ux = unit(cc[0], cc[1]);
    const uy = unit(cc[0], cc[3]);
    const arm = 14;
    const edgeHalf = 11;

    for (const h of ce.handles) {
      if (h.kind === "inside") continue;
      const p = h.screen_pos;
      const hl = h.hovered || h.active;
      ctx.save();
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.beginPath();
      if (
        h.kind === "north_west" ||
        h.kind === "north_east" ||
        h.kind === "south_east" ||
        h.kind === "south_west"
      ) {
        const sx = h.kind === "north_west" || h.kind === "south_west" ? 1 : -1;
        const sy = h.kind === "north_west" || h.kind === "north_east" ? 1 : -1;
        ctx.moveTo(p.x + ux.x * sx * arm, p.y + ux.y * sx * arm);
        ctx.lineTo(p.x, p.y);
        ctx.lineTo(p.x + uy.x * sy * arm, p.y + uy.y * sy * arm);
      } else if (h.kind === "north" || h.kind === "south") {
        ctx.moveTo(p.x - ux.x * edgeHalf, p.y - ux.y * edgeHalf);
        ctx.lineTo(p.x + ux.x * edgeHalf, p.y + ux.y * edgeHalf);
      } else {
        ctx.moveTo(p.x - uy.x * edgeHalf, p.y - uy.y * edgeHalf);
        ctx.lineTo(p.x + uy.x * edgeHalf, p.y + uy.y * edgeHalf);
      }
      ctx.strokeStyle = "rgba(9,9,11,0.78)";
      ctx.lineWidth = hl ? 6.5 : 5.5;
      ctx.stroke();
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = hl ? 4 : 3.25;
      ctx.stroke();
      ctx.restore();
    }
  }
}
