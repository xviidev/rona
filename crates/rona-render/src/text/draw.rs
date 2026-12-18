//! Text rendering into Vello scenes and GPU glyph atlas fast paths.

use super::fonts::{FontRegistry, GpuGlyphRun};
use super::layout::{
    compute_text_doc_visual_metrics, layout_text_doc_lines, seg_vertical_extents, TextDocSegment,
};
use crate::gpu::GpuEngine;
use crate::pipeline::compositing::GpuAccumState;
use crate::registry::GpuEffectOp;
use crate::vector::cache::VectorCache;
use crate::vector::effects::draw_blurred_glyph_shadow;
use crate::vector::shapes::{
    draw_paint_fill, effective_crop_bounds, map_stroke_spec_with_width, paint_to_peniko_gradient,
};
use rona_core::{
    Color as RonaColor, Paint, RenderItem, ResolvedShadow, ResolvedTextDoc, StrokeAlign,
    TextAlign, TextBackgroundMode, VerticalAlign,
};
use vello::kurbo::{self, Affine, BezPath, Rect, RoundedRect, Stroke};
use vello::peniko::{Color, Fill, FontData, Mix};

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text_doc_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    item_opacity: f32,
    gpu_accum: &mut Option<&mut GpuAccumState<'_>>,
) {
    let layout = layout_text_doc_lines(doc, fonts);
    let has_any_segment = layout.lines.iter().any(|l| !l.segments.is_empty());
    if !has_any_segment {
        return;
    }

    let (vis_top, vis_bot, line_inks) = compute_text_doc_visual_metrics(&layout);
    let vis_h = (vis_bot - vis_top).max(1.0);
    let vis_mid_y = (vis_top + vis_bot) * 0.5;
    let mw = if doc.align != TextAlign::Center {
        doc.max_width
            .filter(|&w| w > 1.0)
            .map(|w| (w as f64).max(layout.max_line_w))
            .unwrap_or(layout.max_line_w.max(1.0))
    } else {
        layout.max_line_w.max(1.0)
    };
    let x0 = -mw * 0.5;
    let y0 = if let Some(mh) = doc.max_height.filter(|&h| h > 1.0) {
        let box_h = (mh as f64).max(vis_h);
        match doc.vertical_align {
            VerticalAlign::Top => -box_h * 0.5 - vis_top,
            VerticalAlign::Middle => -vis_mid_y,
            VerticalAlign::Bottom => box_h * 0.5 - vis_bot,
        }
    } else {
        -vis_mid_y
    };

    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let text_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    if text_cropped {
        if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
            return;
        }
        let (pad_x, pad_y) = doc
            .background
            .as_ref()
            .map(|b| (b.padding.x as f64, b.padding.y as f64))
            .unwrap_or((0.0, 0.0));
        let full_w = mw + pad_x * 2.0;
        let full_h = vis_h + pad_y * 2.0;
        let clip_rect = Rect::new(
            -full_w * 0.5 + full_w * cl,
            -full_h * 0.5 + full_h * ct,
            -full_w * 0.5 + full_w * cr,
            -full_h * 0.5 + full_h * cb,
        );
        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
    }

    if let Some(bg) = doc.background.as_ref() {
        let rx = bg.corner_radius.max(0.0) as f64;
        let px = bg.padding.x as f64;
        let py = bg.padding.y as f64;
        match bg.mode {
            TextBackgroundMode::Box => {
                let rect = Rect::new(
                    x0 - px,
                    -vis_h * 0.5 - py,
                    x0 + mw + px,
                    vis_h * 0.5 + py,
                );
                let shape = RoundedRect::from_rect(rect, rx);
                draw_paint_fill(scene, &bg.paint, Fill::NonZero, tr, &shape, rect, 1.0);
            }
            TextBackgroundMode::PerLine => {
                struct LineBox {
                    idx: usize,
                    x0: f64,
                    x1: f64,
                    y0: f64,
                    y1: f64,
                }
                let mut boxes: Vec<LineBox> = Vec::with_capacity(line_inks.len());
                for (i, ink) in line_inks.iter().enumerate() {
                    let line = &layout.lines[ink.idx];
                    let lw = line.width.max(1.0);
                    let lx = match doc.align {
                        TextAlign::Left | TextAlign::Justify => x0,
                        TextAlign::Center => x0 + (mw - lw) * 0.5,
                        TextAlign::Right => x0 + (mw - lw),
                    };
                    let has_prev = i > 0 && line_inks[i - 1].idx + 1 == ink.idx;
                    let has_next =
                        i + 1 < line_inks.len() && line_inks[i + 1].idx == ink.idx + 1;
                    let y_top = if has_prev {
                        let prev = &line_inks[i - 1];
                        y0 + (prev.bot + ink.top) * 0.5
                    } else {
                        y0 + ink.top - py
                    };
                    let y_bot = if has_next {
                        let next = &line_inks[i + 1];
                        y0 + (ink.bot + next.top) * 0.5
                    } else {
                        y0 + ink.bot + py
                    }
                    .max(y_top + 1.0);
                    boxes.push(LineBox {
                        idx: ink.idx,
                        x0: lx - px,
                        x1: lx + lw + px,
                        y0: y_top,
                        y1: y_bot,
                    });
                }
                if !boxes.is_empty() {
                    let mut union_rect =
                        Rect::new(boxes[0].x0, boxes[0].y0, boxes[0].x1, boxes[0].y1);
                    for b in &boxes[1..] {
                        union_rect = union_rect.union(Rect::new(b.x0, b.y0, b.x1, b.y1));
                    }

                    let semi_transparent_solid = match &bg.paint {
                        Paint::Solid(c) => c.to_rgba8().and_then(|[r, g, b, a]| {
                            if a < 255 {
                                Some((r, g, b, a as f32 / 255.0))
                            } else {
                                None
                            }
                        }),
                        _ => None,
                    };
                    let fill_paint = if let Some((r, g, b, layer_a)) = semi_transparent_solid {
                        scene.push_layer(
                            Fill::NonZero,
                            Mix::Normal,
                            layer_a,
                            tr,
                            &union_rect.inflate(2.0, 2.0),
                        );
                        Paint::Solid(RonaColor::from_rgba8([r, g, b, 255]))
                    } else {
                        bg.paint.clone()
                    };

                    const KAPPA: f64 = 0.5522847498;
                    for i in 0..boxes.len() {
                        let b = &boxes[i];
                        let prev = if i > 0 && boxes[i - 1].idx + 1 == b.idx {
                            Some(&boxes[i - 1])
                        } else {
                            None
                        };
                        let next = if i + 1 < boxes.len() && boxes[i + 1].idx == b.idx + 1 {
                            Some(&boxes[i + 1])
                        } else {
                            None
                        };
                        let h = (b.y1 - b.y0).max(1.0);
                        let w = (b.x1 - b.x0).max(1.0);
                        let max_r = rx.min(h * 0.5).min(w * 0.5);

                        let r_tl = match prev {
                            None => max_r,
                            Some(p) if b.x0 < p.x0 - 0.5 => max_r.min((p.x0 - b.x0) * 0.5),
                            _ => 0.0,
                        };
                        let r_tr = match prev {
                            None => max_r,
                            Some(p) if b.x1 > p.x1 + 0.5 => max_r.min((b.x1 - p.x1) * 0.5),
                            _ => 0.0,
                        };
                        let r_bl = match next {
                            None => max_r,
                            Some(n) if b.x0 < n.x0 - 0.5 => max_r.min((n.x0 - b.x0) * 0.5),
                            _ => 0.0,
                        };
                        let r_br = match next {
                            None => max_r,
                            Some(n) if b.x1 > n.x1 + 0.5 => max_r.min((b.x1 - n.x1) * 0.5),
                            _ => 0.0,
                        };

                        let y1_draw = if next.is_some() { b.y1 + 0.5 } else { b.y1 };
                        let rect = Rect::new(b.x0, b.y0, b.x1, y1_draw);
                        let shape = RoundedRect::from_rect(
                            rect,
                            kurbo::RoundedRectRadii::new(r_tl, r_tr, r_br, r_bl),
                        );
                        draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &shape, union_rect, 1.0);
                    }

                    if rx > 0.5 {
                        for i in 0..boxes.len().saturating_sub(1) {
                            let a = &boxes[i];
                            let b = &boxes[i + 1];
                            if b.idx != a.idx + 1 {
                                continue;
                            }
                            let y_seam = a.y1;
                            let ha = (a.y1 - a.y0).max(1.0);
                            let hb = (b.y1 - b.y0).max(1.0);

                            let dl = (a.x0 - b.x0).abs();
                            if dl > 1.0 {
                                let r = if a.x0 > b.x0 {
                                    rx.min(dl * 0.5).min(ha * 0.5)
                                } else {
                                    rx.min(dl * 0.5).min(hb * 0.5)
                                };
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x0 > b.x0 {
                                        let cx = a.x0;
                                        p.move_to((cx + 0.5, y_seam + 0.5));
                                        p.line_to((cx + 0.5, y_seam - r));
                                        p.line_to((cx, y_seam - r));
                                        p.curve_to(
                                            (cx, y_seam - c),
                                            (cx - c, y_seam),
                                            (cx - r, y_seam),
                                        );
                                        p.line_to((cx - r, y_seam + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x0;
                                        p.move_to((cx + 0.5, y_seam - 0.5));
                                        p.line_to((cx + 0.5, y_seam + r));
                                        p.line_to((cx, y_seam + r));
                                        p.curve_to(
                                            (cx, y_seam + c),
                                            (cx - c, y_seam),
                                            (cx - r, y_seam),
                                        );
                                        p.line_to((cx - r, y_seam - 0.5));
                                        p.close_path();
                                    }
                                    draw_paint_fill(
                                        scene,
                                        &fill_paint,
                                        Fill::NonZero,
                                        tr,
                                        &p,
                                        union_rect,
                                        1.0,
                                    );
                                }
                            }

                            let dr = (a.x1 - b.x1).abs();
                            if dr > 1.0 {
                                let r = if a.x1 < b.x1 {
                                    rx.min(dr * 0.5).min(ha * 0.5)
                                } else {
                                    rx.min(dr * 0.5).min(hb * 0.5)
                                };
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x1 < b.x1 {
                                        let cx = a.x1;
                                        p.move_to((cx - 0.5, y_seam + 0.5));
                                        p.line_to((cx - 0.5, y_seam - r));
                                        p.line_to((cx, y_seam - r));
                                        p.curve_to(
                                            (cx, y_seam - c),
                                            (cx + c, y_seam),
                                            (cx + r, y_seam),
                                        );
                                        p.line_to((cx + r, y_seam + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x1;
                                        p.move_to((cx - 0.5, y_seam - 0.5));
                                        p.line_to((cx - 0.5, y_seam + r));
                                        p.line_to((cx, y_seam + r));
                                        p.curve_to(
                                            (cx, y_seam + c),
                                            (cx + c, y_seam),
                                            (cx + r, y_seam),
                                        );
                                        p.line_to((cx + r, y_seam - 0.5));
                                        p.close_path();
                                    }
                                    draw_paint_fill(
                                        scene,
                                        &fill_paint,
                                        Fill::NonZero,
                                        tr,
                                        &p,
                                        union_rect,
                                        1.0,
                                    );
                                }
                            }
                        }
                    }

                    if semi_transparent_solid.is_some() {
                        scene.pop_layer();
                    }
                }
            }
        }
    }

    struct PositionedSeg<'a> {
        seg: &'a TextDocSegment<'a>,
        span_tr: Affine,
        seg_bounds: Rect,
        sw: f64,
        ink_top: f64,
        ink_bot: f64,
        is_active: bool,
    }

    let mut positioned: Vec<PositionedSeg<'_>> = Vec::new();
    let mut cursor_y = y0;
    for line in &layout.lines {
        let line_x0 = match doc.align {
            TextAlign::Left | TextAlign::Justify => x0,
            TextAlign::Center => x0 + (mw - line.width) * 0.5,
            TextAlign::Right => x0 + (mw - line.width),
        };
        let mut cursor_x = line_x0;
        for seg in &line.segments {
            let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
            let sw = seg.width.max(1.0);
            let sh = seg.height.max(seg.font_size as f64);
            let seg_baseline = seg
                .runs
                .first()
                .and_then(|r| r.glyphs.first())
                .map(|g| g.y as f64)
                .unwrap_or(seg.font_size as f64 * 0.82);
            let (seg_asc, seg_desc) = seg_vertical_extents(seg);
            let ink_top = seg_baseline - seg_asc;
            let ink_bot = seg_baseline + seg_desc;

            let base_span_tr = tr
                * Affine::translate((
                    cursor_x + seg.span.offset.x as f64,
                    cursor_y + baseline_off + seg.span.offset.y as f64,
                ));
            let pop_scale = seg.span.scale.max(0.1) as f64;
            let rot_rad = (seg.span.rotation as f64).to_radians();
            let span_tr = if (pop_scale - 1.0).abs() > 0.001 || rot_rad.abs() > 1e-4 {
                let cx = sw * 0.5;
                let cy = (ink_top + ink_bot) * 0.5;
                base_span_tr
                    * Affine::translate((cx, cy))
                    * Affine::rotate(rot_rad)
                    * Affine::scale(pop_scale)
                    * Affine::translate((-cx, -cy))
            } else {
                base_span_tr
            };
            positioned.push(PositionedSeg {
                seg,
                span_tr,
                seg_bounds: Rect::new(0.0, 0.0, sw, sh),
                sw,
                ink_top,
                ink_bot,
                is_active: seg.span.active_progress > 0.001,
            });
            cursor_x += seg.width;
        }
        cursor_y += line.height;
    }

    // Pass 1 (batched blurred shadows): render ALL blurred text shadows across all words into
    // a single ROI-bounded (or full-canvas) Vello scene + ONE GPU Gaussian blur pass!
    let item_op = item_opacity.clamp(0.0, 1.0);
    let can_gpu_blur_batch = !text_cropped && gpu_accum.is_some();
    let mut max_blur_r = 0.0_f32;
    let mut sh_min_x = f64::INFINITY;
    let mut sh_min_y = f64::INFINITY;
    let mut sh_max_x = f64::NEG_INFINITY;
    let mut sh_max_y = f64::NEG_INFINITY;
    let mut has_batched_shadows = false;
    if can_gpu_blur_batch {
        for ps in &positioned {
            let active_sh_slice: &[ResolvedShadow] = match ps.seg.span.drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if !sh_spec.inset && sh_spec.blur > 0.5 && sh_spec.color.to_rgba8().is_some() {
                    let sh_tr = ps.span_tr
                        * Affine::translate((sh_spec.offset.x as f64, sh_spec.offset.y as f64));
                    let blur_r =
                        (sh_spec.blur * ((sx_scale + sy_scale) * 0.5).max(0.25)).max(0.5);
                    max_blur_r = max_blur_r.max(blur_r);
                    has_batched_shadows = true;
                    let b = ps.seg_bounds;
                    for (px, py) in [(b.x0, b.y0), (b.x1, b.y0), (b.x0, b.y1), (b.x1, b.y1)] {
                        let pt = sh_tr * vello::kurbo::Point::new(px, py);
                        sh_min_x = sh_min_x.min(pt.x);
                        sh_min_y = sh_min_y.min(pt.y);
                        sh_max_x = sh_max_x.max(pt.x);
                        sh_max_y = sh_max_y.max(pt.y);
                    }
                }
            }
        }
    }
    let mut blurred_shadows_drawn = false;
    if has_batched_shadows {
        if let Some(ga) = gpu_accum.as_deref_mut() {
            let pad = (max_blur_r as f64 * 3.25 + 16.0).ceil();
            let rx0 = ((sh_min_x - pad).floor() as i64).clamp(0, out_w as i64) as u32;
            let ry0 = ((sh_min_y - pad).floor() as i64).clamp(0, out_h as i64) as u32;
            let rx1 = ((sh_max_x + pad).ceil() as i64).clamp(0, out_w as i64) as u32;
            let ry1 = ((sh_max_y + pad).ceil() as i64).clamp(0, out_h as i64) as u32;
            let rw = rx1.saturating_sub(rx0);
            let rh = ry1.saturating_sub(ry0);
            let use_roi = sh_min_x.is_finite()
                && rw >= 4
                && rh >= 4
                && (rw as u64) * (rh as u64) * 2 < (out_w as u64) * (out_h as u64);
            let roi_shift = if use_roi {
                Affine::translate((-(rx0 as f64), -(ry0 as f64)))
            } else {
                Affine::IDENTITY
            };

            let mut sh_scene = vello::Scene::new();
            for ps in &positioned {
                let span_opacity = ps.seg.span.opacity.clamp(0.0, 1.0);
                let active_sh_slice: &[ResolvedShadow] = match ps.seg.span.drop_shadow.as_ref() {
                    Some(ash) => std::slice::from_ref(ash),
                    None => item.style.shadows.as_slice(),
                };
                for sh_spec in active_sh_slice {
                    if !sh_spec.inset && sh_spec.blur > 0.5 {
                        if let Some([r, g, b, a]) = sh_spec.color.to_rgba8() {
                            let sh_color = Color::from_rgba8(
                                r,
                                g,
                                b,
                                ((a as f32) * 0.65 * span_opacity).round() as u8,
                            );
                            let sh_tr = roi_shift
                                * ps.span_tr
                                * Affine::translate((
                                    sh_spec.offset.x as f64,
                                    sh_spec.offset.y as f64,
                                ));
                            draw_gpu_glyph_runs(&mut sh_scene, cache, &ps.seg.runs, sh_tr, sh_color);
                        }
                    }
                }
            }
            if ga.flush_scene(engine, scene, out_w, out_h).is_ok() {
                let ok = if use_roi {
                    engine
                        .gpu_accum_composite_vello_scene_roi(
                            &sh_scene,
                            out_w,
                            out_h,
                            rx0,
                            ry0,
                            rw,
                            rh,
                            &[GpuEffectOp::Blur { radius: max_blur_r }],
                            item_op,
                        )
                        .is_ok()
                } else {
                    engine
                        .gpu_accum_composite_vello_scene(
                            &sh_scene,
                            out_w,
                            out_h,
                            &[GpuEffectOp::Blur { radius: max_blur_r }],
                            rona_core::BlendMode::Normal,
                            item_op,
                        )
                        .is_ok()
                };
                if ok {
                    blurred_shadows_drawn = true;
                }
            }
        }
    }

    // Pass 2 & 3 (z-ordered): draw inactive words first, then active karaoke words ON TOP
    // so scaled/highlighted active captions never get covered by subsequent words.
    for pass_active in [false, true] {
        for ps in &positioned {
            if ps.is_active != pass_active {
                continue;
            }
            let seg = ps.seg;
            let span_tr = ps.span_tr;
            let seg_bounds = ps.seg_bounds;
            let sw = ps.sw;
            let ink_top = ps.ink_top;
            let ink_bot = ps.ink_bot;

            let span_opacity = (seg.span.opacity * item_op).clamp(0.0, 1.0);
            let pushed_span_layer = span_opacity < 0.999;
            if pushed_span_layer {
                scene.push_layer(
                    Fill::NonZero,
                    Mix::Normal,
                    span_opacity,
                    span_tr,
                    &seg_bounds.inflate(80.0, 80.0),
                );
            }

            if let Some(sp_bg) = seg.span.background.as_ref() {
                let pad_x = sp_bg.padding.x.max(0.0) as f64;
                let pad_y = sp_bg.padding.y.max(0.0) as f64;
                let pill_r = sp_bg.corner_radius.max(0.0) as f64;
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, &sp_bg.paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            } else if let Some(hl_paint) = seg.span.highlight.as_ref() {
                let pad_x = (seg.font_size as f64 * 0.16).clamp(3.0, 10.0);
                let pad_y = (seg.font_size as f64 * 0.08).clamp(1.5, 6.0);
                let pill_r = (seg.font_size as f64 * 0.28).clamp(4.0, 14.0);
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, hl_paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            }

            let active_sh_slice: &[ResolvedShadow] = match seg.span.drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if sh_spec.blur > 0.5 && blurred_shadows_drawn {
                    continue;
                }
                if let Some([r, g, b, a]) = sh_spec.color.to_rgba8() {
                    let sh_color = Color::from_rgba8(r, g, b, ((a as f32) * 0.65).round() as u8);
                    let mut eff_accum_opt: Option<&mut GpuAccumState<'_>> =
                        if !text_cropped && !pushed_span_layer {
                            gpu_accum.as_deref_mut()
                        } else {
                            None
                        };
                    let eff_accum = &mut eff_accum_opt;
                    draw_blurred_glyph_shadow(
                        scene,
                        &seg.runs,
                        span_tr,
                        sh_spec,
                        sh_color,
                        engine,
                        cache,
                        out_w,
                        out_h,
                        sx_scale,
                        sy_scale,
                        eff_accum,
                    );
                }
            }

            let eff_stroke = seg
                .span
                .stroke
                .as_ref()
                .or(doc.stroke.as_ref())
                .or(item.style.strokes.first());
            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align == StrokeAlign::Outside {
                    let vstroke = map_stroke_spec_with_width(st, st.width * 2.0);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        cache,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                }
            }

            draw_gpu_glyph_runs_paint(
                scene,
                cache,
                &seg.runs,
                span_tr,
                &seg.span.fill,
                seg_bounds,
                None,
            );

            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align != StrokeAlign::Outside {
                    let w = if st.align == StrokeAlign::Inside {
                        st.width * 0.65
                    } else {
                        st.width
                    };
                    let vstroke = map_stroke_spec_with_width(st, w);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        cache,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                }
            }

            if seg.span.underline || seg.span.strikethrough {
                let deco_color = match &seg.span.fill {
                    Paint::Solid(c) => c.to_rgba8()
                        .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
                        .unwrap_or(Color::WHITE),
                    Paint::LinearGradient { stops, .. }
                    | Paint::RadialGradient { stops, .. }
                    | Paint::ConicGradient { stops, .. } => stops
                        .first()
                        .and_then(|s| s.color.to_rgba8())
                        .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
                        .unwrap_or(Color::WHITE),
                };
                let thick = (seg.font_size as f64 * 0.07).max(1.5);
                let base_y = seg.font_size as f64 * 0.92;
                if seg.span.underline {
                    let u_rect = Rect::new(0.0, base_y + thick, sw, base_y + thick * 2.0);
                    scene.fill(Fill::NonZero, span_tr, deco_color, None, &u_rect);
                }
                if seg.span.strikethrough {
                    let sy = base_y - seg.font_size as f64 * 0.32;
                    let s_rect = Rect::new(0.0, sy, sw, sy + thick);
                    scene.fill(Fill::NonZero, span_tr, deco_color, None, &s_rect);
                }
            }
            if pushed_span_layer {
                scene.pop_layer();
            }
        }
    }

    if text_cropped {
        scene.pop_layer();
    }
}

pub(crate) fn draw_gpu_glyph_runs(
    scene: &mut vello::Scene,
    cache: &mut VectorCache,
    runs: &[GpuGlyphRun],
    tr: Affine,
    color: Color,
) {
    for run in runs {
        let blob = cache.cached_font_blob(&run.font_bytes);
        let font = FontData::new(blob, run.face_index);
        let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        scene
            .draw_glyphs(&font)
            .font_size(run.font_size)
            .normalized_coords(&run.normalized_coords)
            .brush(color)
            .transform(tr)
            .draw(Fill::NonZero, glyphs);
    }
}

pub(crate) fn draw_gpu_glyph_runs_paint(
    scene: &mut vello::Scene,
    cache: &mut VectorCache,
    runs: &[GpuGlyphRun],
    tr: Affine,
    paint: &Paint,
    bounds: Rect,
    stroke: Option<&Stroke>,
) {
    match paint {
        Paint::Solid(c) => {
            if let Some([r, g, b, a]) = c.to_rgba8() {
                let color = Color::from_rgba8(r, g, b, a);
                for run in runs {
                    let blob = cache.cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
                        .normalized_coords(&run.normalized_coords)
                        .brush(color)
                        .transform(tr);
                    if let Some(st) = stroke {
                        builder.draw(st, glyphs);
                    } else {
                        builder.draw(Fill::NonZero, glyphs);
                    }
                }
            }
        }
        _ => {
            if let Some(grad) = paint_to_peniko_gradient(paint, bounds, 1.0) {
                for run in runs {
                    let blob = cache.cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
                        .normalized_coords(&run.normalized_coords)
                        .brush(&grad)
                        .transform(tr);
                    if let Some(st) = stroke {
                        builder.draw(st, glyphs);
                    } else {
                        builder.draw(Fill::NonZero, glyphs);
                    }
                }
            }
        }
    }
}

/// Attempts to render a `TextDoc` (including animated karaoke spans) directly via the
/// 100% GPU-resident `GpuGlyphAtlas` (`R8Unorm` shelf-packed texture + 1 instanced draw call),
/// bypassing Vello completely when the text is axis-aligned, solid-filled, unstroked, and unshadowed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_draw_text_doc_glyph_atlas(
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    tr: Affine,
    out_w: u32,
    out_h: u32,
    opacity: f32,
    fonts: &mut FontRegistry,
    engine: &GpuEngine,
) -> Result<bool, String> {
    if out_w < 512
        || !item.masks.is_empty()
        || item.style.blend_mode != rona_core::BlendMode::Normal
        || item.style.crop.is_some()
        || !item.style.strokes.is_empty()
        || !item.style.shadows.is_empty()
        
        || doc.stroke.is_some()
        || doc.background.is_some()
    {
        return Ok(false);
    }
    let coeffs = tr.as_coeffs();
    // Require axis-aligned (no rotation/skew) and positive uniform/near-uniform scale
    if coeffs[1].abs() > 1e-4 || coeffs[2].abs() > 1e-4 || coeffs[0] <= 1e-3 || coeffs[3] <= 1e-3 {
        return Ok(false);
    }
    if ((coeffs[0] - coeffs[3]).abs() / coeffs[0].max(coeffs[3])) > 0.02 {
        return Ok(false);
    }
    let Paint::Solid(ref base_col) = doc.fill else {
        return Ok(false);
    };
    let Some(base_rgba) = base_col.to_rgba8() else {
        return Ok(false);
    };
    for sp in &doc.spans {
        if sp.stroke.is_some()
            || sp.drop_shadow.is_some()
            || sp.background.is_some()
            || sp.rotation.abs() > 0.05
        {
            return Ok(false);
        }
        if !matches!(sp.fill, Paint::Solid(_)) {
            return Ok(false);
        }
    }

    let layout = layout_text_doc_lines(doc, fonts);
    if layout.lines.is_empty() {
        return Ok(true);
    }
    let mw = doc
        .max_width
        .filter(|w| *w > 1.0)
        .map(|w| w as f64)
        .unwrap_or(layout.max_line_w)
        .max(1.0);
    let total_h = layout.block_h.max(1.0);
    let x0 = -mw * 0.5;
    let y0 = match doc.vertical_align {
        VerticalAlign::Top => -total_h * 0.5,
        VerticalAlign::Middle => -total_h * 0.5,
        VerticalAlign::Bottom => -total_h * 0.5,
    };

    let mut cmds: Vec<crate::gpu::glyph_atlas::GlyphAtlasDrawCmd<'_>> = Vec::new();
    let mut cursor_y = y0;
    for line in &layout.lines {
        let line_x0 = match doc.align {
            TextAlign::Left | TextAlign::Justify => x0,
            TextAlign::Center => x0 + (mw - line.width) * 0.5,
            TextAlign::Right => x0 + (mw - line.width),
        };
        let mut cursor_x = line_x0;
        for seg in &line.segments {
            let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
            let sw = seg.width.max(1.0);
            let seg_baseline = seg
                .runs
                .first()
                .and_then(|r| r.glyphs.first())
                .map(|g| g.y as f64)
                .unwrap_or(seg.font_size as f64 * 0.82);
            let (seg_asc, seg_desc) = seg_vertical_extents(seg);
            let ink_top = seg_baseline - seg_asc;
            let ink_bot = seg_baseline + seg_desc;

            let base_span_tr = tr
                * Affine::translate((
                    cursor_x + seg.span.offset.x as f64,
                    cursor_y + baseline_off + seg.span.offset.y as f64,
                ));
            let pop_scale = seg.span.scale.max(0.1) as f64;
            let span_tr = if (pop_scale - 1.0).abs() > 0.001 {
                let cx = sw * 0.5;
                let cy = (ink_top + ink_bot) * 0.5;
                base_span_tr
                    * Affine::translate((cx, cy))
                    * Affine::scale(pop_scale)
                    * Affine::translate((-cx, -cy))
            } else {
                base_span_tr
            };

            let sc = span_tr.as_coeffs();
            let eff_scale = ((sc[0].abs() + sc[3].abs()) * 0.5) as f32;
            let rgba = match &seg.span.fill {
                Paint::Solid(c) => c.to_rgba8().unwrap_or(base_rgba),
                _ => base_rgba,
            };
            let span_op = (opacity * seg.span.opacity).clamp(0.0, 1.0);
            let color = [
                rgba[0] as f32 / 255.0,
                rgba[1] as f32 / 255.0,
                rgba[2] as f32 / 255.0,
                (rgba[3] as f32 / 255.0) * span_op,
            ];
            for run in &seg.runs {
                let scaled_fs = run.font_size * eff_scale;
                for g in &run.glyphs {
                    let pt = span_tr * vello::kurbo::Point::new(g.x as f64, g.y as f64);
                    cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd {
                        font_bytes: run.font_bytes.as_slice(),
                        face_index: run.face_index,
                        glyph_id: g.id,
                        font_size: scaled_fs,
                        x: pt.x as f32,
                        y: pt.y as f32,
                        color,
                    });
                }
            }
            cursor_x += seg.width;
        }
        cursor_y += line.height;
    }

    engine.gpu_accum_draw_glyph_atlas(out_w, out_h, &cmds)?;
    Ok(true)
}
