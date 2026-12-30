//! Text rendering into Vello scenes and GPU glyph atlas fast paths.

use super::fonts::{is_color_or_bitmap_glyph, FontRegistry, GpuGlyphRun};
use super::layout::{
    compute_text_doc_visual_metrics, layout_text_doc_lines, seg_vertical_extents, TextDocSegment,
};
use crate::gpu::GpuEngine;
use crate::pipeline::compositing::GpuAccumState;
use crate::registry::GpuEffectOp;
use crate::vector::cache::VectorCache;
use crate::vector::effects::{affine_blur_radius, draw_blurred_glyph_shadow};
use crate::vector::shapes::{
    draw_paint_fill, draw_stroke, draw_stroke_with_width, effective_crop_bounds, map_stroke_spec_with_width, paint_to_peniko_gradient, unwarped_item_size, warp_bezpath,
};
use rona_core::{
    Color as RonaColor, Paint, RenderItem, ResolvedShadow, ResolvedTextDoc, ResolvedTextPath, ResolvedWarpMesh, StrokeAlign,
    TextAlign, TextBackgroundMode, TextPathAlign, TextPathEffect, TextPathSide, VerticalAlign,
};
use vello::kurbo::{self, Affine, BezPath, Rect, RoundedRect, Stroke};
use vello::peniko::{BlendMode as PenikoBlendMode, Color, Compose, Fill, FontData, Mix};

fn is_opaque_solid_paint(paint: &Paint) -> bool {
    match paint {
        Paint::Solid(c) => c.to_rgba8().map(|[_, _, _, a]| a == 255).unwrap_or(false),
        _ => false,
    }
}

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
    item_opacity: f32,
    gpu_accum: &mut Option<&mut GpuAccumState<'_>>,
) {
    if let Some(ref path_spec) = doc.path {
        if !path_spec.d.trim().is_empty() {
            draw_text_on_path_into_scene(scene, tr, item, doc, path_spec, fonts, cache, item_opacity);
            return;
        }
    }
    if let Some(ref warp) = item.style.warp {
        if warp.is_valid() {
            draw_warped_text_doc_into_scene(scene, tr, item, doc, warp, fonts, item_opacity);
            return;
        }
    }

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
                for ink in line_inks {
                    let line = &layout.lines[ink.idx];
                    let lw = line.width.max(1.0);
                    let lx = match doc.align {
                        TextAlign::Left | TextAlign::Justify => x0,
                        TextAlign::Center => x0 + (mw - lw) * 0.5,
                        TextAlign::Right => x0 + (mw - lw),
                    };
                    let y_top = y0 + ink.top - py;
                    let y_bot = (y0 + ink.bot + py).max(y_top + 1.0);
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
                        let prev = if i > 0
                            && boxes[i - 1].idx + 1 == b.idx
                            && boxes[i - 1].y1 >= b.y0 - 0.5
                        {
                            Some(&boxes[i - 1])
                        } else {
                            None
                        };
                        let next = if i + 1 < boxes.len()
                            && boxes[i + 1].idx == b.idx + 1
                            && b.y1 >= boxes[i + 1].y0 - 0.5
                        {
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

                        let y1_draw = match next {
                            Some(n) if b.y1 < n.y0 + 0.5 => n.y0 + 0.5,
                            _ => b.y1,
                        };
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
                            if b.idx != a.idx + 1 || a.y1 < b.y0 - 0.5 {
                                continue;
                            }

                            let dl = (a.x0 - b.x0).abs();
                            if dl > 1.0 {
                                let (y_corner, avail_h) = if a.x0 > b.x0 {
                                    (b.y0, (b.y0 - a.y0).max(0.0))
                                } else {
                                    (a.y1, (b.y1 - a.y1).max(0.0))
                                };
                                let r = rx.min(dl * 0.5).min(avail_h * 0.5);
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x0 > b.x0 {
                                        let cx = a.x0;
                                        p.move_to((cx + 0.5, y_corner + 0.5));
                                        p.line_to((cx + 0.5, y_corner - r));
                                        p.line_to((cx, y_corner - r));
                                        p.curve_to(
                                            (cx, y_corner - c),
                                            (cx - c, y_corner),
                                            (cx - r, y_corner),
                                        );
                                        p.line_to((cx - r, y_corner + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x0;
                                        p.move_to((cx + 0.5, y_corner - 0.5));
                                        p.line_to((cx + 0.5, y_corner + r));
                                        p.line_to((cx, y_corner + r));
                                        p.curve_to(
                                            (cx, y_corner + c),
                                            (cx - c, y_corner),
                                            (cx - r, y_corner),
                                        );
                                        p.line_to((cx - r, y_corner - 0.5));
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
                                let (y_corner, avail_h) = if a.x1 < b.x1 {
                                    (b.y0, (b.y0 - a.y0).max(0.0))
                                } else {
                                    (a.y1, (b.y1 - a.y1).max(0.0))
                                };
                                let r = rx.min(dr * 0.5).min(avail_h * 0.5);
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x1 < b.x1 {
                                        let cx = a.x1;
                                        p.move_to((cx - 0.5, y_corner + 0.5));
                                        p.line_to((cx - 0.5, y_corner - r));
                                        p.line_to((cx, y_corner - r));
                                        p.curve_to(
                                            (cx, y_corner - c),
                                            (cx + c, y_corner),
                                            (cx + r, y_corner),
                                        );
                                        p.line_to((cx + r, y_corner + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x1;
                                        p.move_to((cx - 0.5, y_corner - 0.5));
                                        p.line_to((cx - 0.5, y_corner + r));
                                        p.line_to((cx, y_corner + r));
                                        p.curve_to(
                                            (cx, y_corner + c),
                                            (cx + c, y_corner),
                                            (cx + r, y_corner),
                                        );
                                        p.line_to((cx + r, y_corner - 0.5));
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
        seg: &'a TextDocSegment,
        span_tr: Affine,
        seg_bounds: Rect,
        sw: f64,
        seg_baseline: f64,
        ink_top: f64,
        ink_bot: f64,
        is_active: bool,
    }

    let mut positioned: Vec<PositionedSeg<'_>> = Vec::new();
    let mut cursor_y = y0;
    let total_lines = layout.lines.len();
    for (line_idx, line) in layout.lines.iter().enumerate() {
        let line_x0 = match doc.align {
            TextAlign::Left | TextAlign::Justify => x0,
            TextAlign::Center => x0 + (mw - line.width) * 0.5,
            TextAlign::Right => x0 + (mw - line.width),
        };
        let justify_gap = if doc.align == TextAlign::Justify
            && line_idx + 1 < total_lines
            && line.segments.len() > 1
            && mw > line.width + 0.5
        {
            (mw - line.width) / (line.segments.len() - 1) as f64
        } else {
            0.0
        };
        let mut cursor_x = line_x0;
        for (seg_idx, seg) in line.segments.iter().enumerate() {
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
                    cursor_x + doc.spans[seg.span_idx].offset.x as f64,
                    cursor_y + baseline_off + doc.spans[seg.span_idx].offset.y as f64,
                ));
            let pop_scale = doc.spans[seg.span_idx].scale.max(0.1) as f64;
            let rot_rad = (doc.spans[seg.span_idx].rotation as f64).to_radians();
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
                seg_baseline,
                ink_top,
                ink_bot,
                is_active: doc.spans[seg.span_idx].active_progress > 0.001,
            });
            cursor_x += seg.width;
            if justify_gap > 0.0 && seg_idx + 1 < line.segments.len() {
                cursor_x += justify_gap;
            }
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
            let active_sh_slice: &[ResolvedShadow] = match doc.spans[ps.seg.span_idx].drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if !sh_spec.inset && sh_spec.blur > 0.5 && sh_spec.color.to_rgba8().is_some() {
                    let sh_tr = ps.span_tr
                        * Affine::translate((sh_spec.offset.x as f64, sh_spec.offset.y as f64));
                    let blur_r = affine_blur_radius(sh_spec.blur, ps.span_tr).max(0.5);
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
                let span_opacity = doc.spans[ps.seg.span_idx].opacity.clamp(0.0, 1.0);
                let active_sh_slice: &[ResolvedShadow] = match doc.spans[ps.seg.span_idx].drop_shadow.as_ref() {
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
                            &[GpuEffectOp::blur_op(max_blur_r)],
                            item_op,
                        )
                        .is_ok()
                } else {
                    engine
                        .gpu_accum_composite_vello_scene(
                            &sh_scene,
                            out_w,
                            out_h,
                            &[GpuEffectOp::blur_op(max_blur_r)],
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

            let span_opacity = (doc.spans[seg.span_idx].opacity * item_op).clamp(0.0, 1.0);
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

            if let Some(sp_bg) = doc.spans[seg.span_idx].background.as_ref() {
                let pad_x = sp_bg.padding.x.max(0.0) as f64;
                let pad_y = sp_bg.padding.y.max(0.0) as f64;
                let pill_r = sp_bg.corner_radius.max(0.0) as f64;
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, &sp_bg.paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            } else if let Some(hl_paint) = doc.spans[seg.span_idx].highlight.as_ref() {
                let pad_x = (seg.font_size as f64 * 0.16).clamp(3.0, 10.0);
                let pad_y = (seg.font_size as f64 * 0.08).clamp(1.5, 6.0);
                let pill_r = (seg.font_size as f64 * 0.28).clamp(4.0, 14.0);
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, hl_paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            }

            let active_sh_slice: &[ResolvedShadow] = match doc.spans[seg.span_idx].drop_shadow.as_ref() {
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
                        eff_accum,
                    );
                }
            }

            let eff_stroke = doc.spans[seg.span_idx]
                .stroke
                .as_ref()
                .or(doc.stroke.as_ref())
                .or(item.style.strokes.first());
            let span_fill = &doc.spans[seg.span_idx].fill;
            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align == StrokeAlign::Outside {
                    let vstroke = map_stroke_spec_with_width(st, st.width * 2.0);
                    if is_opaque_solid_paint(span_fill) {
                        draw_gpu_glyph_runs_paint(
                            scene,
                            cache,
                            &seg.runs,
                            span_tr,
                            &st.paint,
                            seg_bounds,
                            Some(&vstroke),
                        );
                    } else {
                        let pad = (st.width as f64) * 2.5 + 8.0;
                        let clip_rect = seg_bounds.inflate(pad, pad);
                        let mask_white = Paint::solid("#FFFFFF");
                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, span_tr, &clip_rect);
                        draw_gpu_glyph_runs_paint(
                            scene,
                            cache,
                            &seg.runs,
                            span_tr,
                            &st.paint,
                            seg_bounds,
                            Some(&vstroke),
                        );
                        scene.push_layer(
                            Fill::NonZero,
                            PenikoBlendMode::new(Mix::Normal, Compose::DestOut),
                            1.0,
                            span_tr,
                            &clip_rect,
                        );
                        draw_gpu_glyph_runs_paint(
                            scene,
                            cache,
                            &seg.runs,
                            span_tr,
                            &mask_white,
                            seg_bounds,
                            None,
                        );
                        scene.pop_layer();
                        scene.pop_layer();
                    }
                }
            }

            draw_gpu_glyph_runs_paint(
                scene,
                cache,
                &seg.runs,
                span_tr,
                span_fill,
                seg_bounds,
                None,
            );

            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align == StrokeAlign::Center {
                    let vstroke = map_stroke_spec_with_width(st, st.width);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        cache,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                } else if st.width > 0.001 && st.align == StrokeAlign::Inside {
                    let pad = (st.width as f64) * 2.5 + 8.0;
                    let clip_rect = seg_bounds.inflate(pad, pad);
                    let mask_white = Paint::solid("#FFFFFF");
                    let vstroke = map_stroke_spec_with_width(st, st.width * 2.0);
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, span_tr, &clip_rect);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        cache,
                        &seg.runs,
                        span_tr,
                        &mask_white,
                        seg_bounds,
                        None,
                    );
                    scene.push_layer(
                        Fill::NonZero,
                        PenikoBlendMode::new(Mix::Normal, Compose::SrcIn),
                        1.0,
                        span_tr,
                        &clip_rect,
                    );
                    draw_gpu_glyph_runs_paint(
                        scene,
                        cache,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                    scene.pop_layer();
                    scene.pop_layer();
                }
            }

            if doc.spans[seg.span_idx].underline || doc.spans[seg.span_idx].strikethrough {
                let deco_color = match &doc.spans[seg.span_idx].fill {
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
                let base_y = ps.seg_baseline;
                if doc.spans[seg.span_idx].underline {
                    let uy = base_y + (seg.font_size as f64 * 0.12).max(thick * 0.8);
                    let u_rect = Rect::new(0.0, uy, sw, uy + thick);
                    scene.fill(Fill::NonZero, span_tr, deco_color, None, &u_rect);
                }
                if doc.spans[seg.span_idx].strikethrough {
                    let sy = base_y - seg.font_size as f64 * 0.30;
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

/// Decomposes a rigid 2D similarity affine (`translate * rotate * uniform_scale`) into
/// `(eff_scale, x_axis_unit, y_axis_unit)`. Rejects skew, non-uniform scale (> 2%), or mirror.
fn decompose_rigid_affine(tr: Affine) -> Option<(f32, [f32; 2], [f32; 2])> {
    let c = tr.as_coeffs();
    let sx = c[0].hypot(c[1]);
    let sy = c[2].hypot(c[3]);
    if !sx.is_finite() || !sy.is_finite() || sx <= 1e-3 || sy <= 1e-3 {
        return None;
    }
    if ((sx - sy).abs() / sx.max(sy)) > 0.02 {
        return None;
    }
    // Positive determinant (no mirror) & near-orthogonal axes (no skew)
    let det = c[0] * c[3] - c[1] * c[2];
    if det <= 0.0 {
        return None;
    }
    let dot = (c[0] * c[2] + c[1] * c[3]).abs() / (sx * sy);
    if dot > 0.015 {
        return None;
    }
    let x_axis = [(c[0] / sx) as f32, (c[1] / sx) as f32];
    let y_axis = [(c[2] / sy) as f32, (c[3] / sy) as f32];
    Some((((sx + sy) * 0.5) as f32, x_axis, y_axis))
}

/// Attempts to render a `TextDoc` (including animated karaoke spans, 2D rotation, solid
/// rounded-rect/pill backgrounds, span highlights, and crisp drop shadows) directly via
/// the 100% GPU-resident `GpuGlyphAtlas` (`R8Unorm` shelf-packed texture + SDF rounded-rect
/// instanced draw call), bypassing Vello completely.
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
    if out_w.max(out_h) < 512
        || !item.masks.is_empty()
        || item.style.blend_mode != rona_core::BlendMode::Normal
        || item.style.crop.is_some()
        || !item.style.strokes.is_empty()
        || doc.stroke.is_some()
        || doc.path.is_some()
    {
        return Ok(false);
    }
    // Reject inset or blurred item-level shadows (hard/low-blur drop shadows are drawn on GPU!)
    if item
        .style
        .shadows
        .iter()
        .any(|sh| sh.inset || sh.blur > 0.5 || sh.color.to_rgba8().is_none())
    {
        return Ok(false);
    }
    // Check document background paint is solid if present
    if let Some(ref bg) = doc.background {
        let Paint::Solid(ref c) = bg.paint else {
            return Ok(false);
        };
        if c.to_rgba8().is_none() {
            return Ok(false);
        }
    }
    let Some((doc_scale, doc_x_axis, doc_y_axis)) = decompose_rigid_affine(tr) else {
        return Ok(false);
    };
    let Paint::Solid(ref base_col) = doc.fill else {
        return Ok(false);
    };
    let Some(base_rgba) = base_col.to_rgba8() else {
        return Ok(false);
    };
    for sp in &doc.spans {
        if sp.stroke.is_some() {
            return Ok(false);
        }
        if let Some(ref sh) = sp.drop_shadow {
            if sh.inset || sh.blur > 0.5 || sh.color.to_rgba8().is_none() {
                return Ok(false);
            }
        }
        if let Some(ref sp_bg) = sp.background {
            let Paint::Solid(ref c) = sp_bg.paint else {
                return Ok(false);
            };
            if c.to_rgba8().is_none() {
                return Ok(false);
            }
        }
        if let Some(ref hl) = sp.highlight {
            let Paint::Solid(ref c) = hl else {
                return Ok(false);
            };
            if c.to_rgba8().is_none() {
                return Ok(false);
            }
        }
        if !matches!(sp.fill, Paint::Solid(_)) {
            return Ok(false);
        }
    }

    let layout = layout_text_doc_lines(doc, fonts);
    let has_any_segment = layout.lines.iter().any(|l| !l.segments.is_empty());
    if !has_any_segment {
        return Ok(true);
    }
    // Multi-line PerLine backgrounds use concave corner bridges in Vello; handle Box and single-line PerLine here.
    if let Some(ref bg) = doc.background {
        if bg.mode == TextBackgroundMode::PerLine && layout.lines.len() > 1 {
            return Ok(false);
        }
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

    struct AtlasPositionedSeg<'a> {
        seg: &'a TextDocSegment,
        span_tr: Affine,
        sw: f64,
        seg_baseline: f64,
        ink_top: f64,
        ink_bot: f64,
        eff_scale: f32,
        x_axis: [f32; 2],
        y_axis: [f32; 2],
        span_op: f32,
        color: [f32; 4],
        is_active: bool,
    }

    let mut positioned: Vec<AtlasPositionedSeg<'_>> = Vec::new();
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
                    cursor_x + doc.spans[seg.span_idx].offset.x as f64,
                    cursor_y + baseline_off + doc.spans[seg.span_idx].offset.y as f64,
                ));
            let pop_scale = doc.spans[seg.span_idx].scale.max(0.1) as f64;
            let rot_rad = (doc.spans[seg.span_idx].rotation as f64).to_radians();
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

            let Some((eff_scale, x_axis, y_axis)) = decompose_rigid_affine(span_tr) else {
                return Ok(false);
            };
            // Fallback otomatis ke vektor Vello jika teks raksasa (> 180px) atau mengandung Color Emoji
            for run in &seg.runs {
                if run.font_size * eff_scale > crate::gpu::glyph_atlas::MAX_ATLAS_FONT_SIZE {
                    return Ok(false);
                }
                for g in &run.glyphs {
                    if is_color_or_bitmap_glyph(&run.font_bytes, run.face_index, g.id) {
                        return Ok(false);
                    }
                }
            }

            let rgba = match &doc.spans[seg.span_idx].fill {
                Paint::Solid(c) => c.to_rgba8().unwrap_or(base_rgba),
                _ => base_rgba,
            };
            let span_op = (opacity * doc.spans[seg.span_idx].opacity).clamp(0.0, 1.0);
            let color = [
                rgba[0] as f32 / 255.0,
                rgba[1] as f32 / 255.0,
                rgba[2] as f32 / 255.0,
                (rgba[3] as f32 / 255.0) * span_op,
            ];
            positioned.push(AtlasPositionedSeg {
                seg,
                span_tr,
                sw,
                seg_baseline,
                ink_top,
                ink_bot,
                eff_scale,
                x_axis,
                y_axis,
                span_op,
                color,
                is_active: doc.spans[seg.span_idx].active_progress > 0.001,
            });
            cursor_x += seg.width;
        }
        cursor_y += line.height;
    }

    let mut cmds: Vec<crate::gpu::glyph_atlas::GlyphAtlasDrawCmd<'_>> = Vec::new();
    let item_op = opacity.clamp(0.0, 1.0);

    // 1. Document-level solid rounded-rect background (Box or single-line PerLine)
    if let Some(ref bg) = doc.background {
        if let Paint::Solid(ref c) = bg.paint {
            if let Some(rgba) = c.to_rgba8() {
                let bg_color = [
                    rgba[0] as f32 / 255.0,
                    rgba[1] as f32 / 255.0,
                    rgba[2] as f32 / 255.0,
                    (rgba[3] as f32 / 255.0) * item_op,
                ];
                let rx = bg.corner_radius.max(0.0) * doc_scale;
                let px = bg.padding.x as f64;
                let py = bg.padding.y as f64;
                let rect_opt = match bg.mode {
                    TextBackgroundMode::Box => Some(Rect::new(
                        x0 - px,
                        -vis_h * 0.5 - py,
                        x0 + mw + px,
                        vis_h * 0.5 + py,
                    )),
                    TextBackgroundMode::PerLine => line_inks.first().map(|ink| {
                        let line = &layout.lines[ink.idx];
                        let lw = line.width.max(1.0);
                        let lx = match doc.align {
                            TextAlign::Left | TextAlign::Justify => x0,
                            TextAlign::Center => x0 + (mw - lw) * 0.5,
                            TextAlign::Right => x0 + (mw - lw),
                        };
                        let y_top = y0 + ink.top - py;
                        let y_bot = (y0 + ink.bot + py).max(y_top + 1.0);
                        Rect::new(lx - px, y_top, lx + lw + px, y_bot)
                    }),
                };
                if let Some(r) = rect_opt {
                    let origin = tr * vello::kurbo::Point::new(r.x0, r.y0);
                    let rw = (r.width() as f32) * doc_scale;
                    let rh = (r.height() as f32) * doc_scale;
                    cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd::RoundedRect {
                        ox: origin.x as f32,
                        oy: origin.y as f32,
                        w: rw,
                        h: rh,
                        corner_radius: rx,
                        x_axis: doc_x_axis,
                        y_axis: doc_y_axis,
                        color: bg_color,
                    });
                }
            }
        }
    }

    // 2. Z-ordered karaoke passes: inactive words first, active karaoke words on top
    for pass_active in [false, true] {
        for ps in &positioned {
            if ps.is_active != pass_active {
                continue;
            }
            // Per-span pill background or karaoke highlight
            if let Some(ref sp_bg) = doc.spans[ps.seg.span_idx].background {
                if let Paint::Solid(ref c) = sp_bg.paint {
                    if let Some(rgba) = c.to_rgba8() {
                        let pad_x = sp_bg.padding.x.max(0.0) as f64;
                        let pad_y = sp_bg.padding.y.max(0.0) as f64;
                        let pill_r = sp_bg.corner_radius.max(0.0) * ps.eff_scale;
                        let origin =
                            ps.span_tr * vello::kurbo::Point::new(-pad_x, ps.ink_top - pad_y);
                        let rw = ((ps.sw + pad_x * 2.0) as f32) * ps.eff_scale;
                        let rh = (((ps.ink_bot - ps.ink_top) + pad_y * 2.0).max(1.0) as f32)
                            * ps.eff_scale;
                        cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd::RoundedRect {
                            ox: origin.x as f32,
                            oy: origin.y as f32,
                            w: rw,
                            h: rh,
                            corner_radius: pill_r,
                            x_axis: ps.x_axis,
                            y_axis: ps.y_axis,
                            color: [
                                rgba[0] as f32 / 255.0,
                                rgba[1] as f32 / 255.0,
                                rgba[2] as f32 / 255.0,
                                (rgba[3] as f32 / 255.0) * ps.span_op,
                            ],
                        });
                    }
                }
            } else if let Some(Paint::Solid(ref c)) = doc.spans[ps.seg.span_idx].highlight {
                if let Some(rgba) = c.to_rgba8() {
                    let pad_x = (ps.seg.font_size as f64 * 0.16).clamp(3.0, 10.0);
                    let pad_y = (ps.seg.font_size as f64 * 0.08).clamp(1.5, 6.0);
                    let pill_r = ((ps.seg.font_size as f64 * 0.28).clamp(4.0, 14.0) as f32)
                        * ps.eff_scale;
                    let origin =
                        ps.span_tr * vello::kurbo::Point::new(-pad_x, ps.ink_top - pad_y);
                    let rw = ((ps.sw + pad_x * 2.0) as f32) * ps.eff_scale;
                    let rh = (((ps.ink_bot - ps.ink_top) + pad_y * 2.0).max(1.0) as f32)
                        * ps.eff_scale;
                    cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd::RoundedRect {
                        ox: origin.x as f32,
                        oy: origin.y as f32,
                        w: rw,
                        h: rh,
                        corner_radius: pill_r,
                        x_axis: ps.x_axis,
                        y_axis: ps.y_axis,
                        color: [
                            rgba[0] as f32 / 255.0,
                            rgba[1] as f32 / 255.0,
                            rgba[2] as f32 / 255.0,
                            (rgba[3] as f32 / 255.0) * ps.span_op,
                        ],
                    });
                }
            }

            // Hard / low-blur drop shadows (drawn before foreground glyphs)
            let active_sh_slice: &[ResolvedShadow] = match doc.spans[ps.seg.span_idx].drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if let Some([r, g, b, a]) = sh_spec.color.to_rgba8() {
                    let sh_color = [
                        r as f32 / 255.0,
                        g as f32 / 255.0,
                        b as f32 / 255.0,
                        (a as f32 / 255.0) * 0.65 * ps.span_op,
                    ];
                    let sh_tr = ps.span_tr
                        * Affine::translate((sh_spec.offset.x as f64, sh_spec.offset.y as f64));
                    for run in &ps.seg.runs {
                        let scaled_fs = run.font_size * ps.eff_scale;
                        for gl in &run.glyphs {
                            let pt = sh_tr * vello::kurbo::Point::new(gl.x as f64, gl.y as f64);
                            cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd::Glyph {
                                font_bytes: run.font_bytes.as_slice(),
                                face_index: run.face_index,
                                glyph_id: gl.id,
                                font_size: scaled_fs,
                                normalized_coords: run.normalized_coords.as_slice(),
                                x: pt.x as f32,
                                y: pt.y as f32,
                                x_axis: ps.x_axis,
                                y_axis: ps.y_axis,
                                color: sh_color,
                            });
                        }
                    }
                }
            }

            // Foreground glyphs
            for run in &ps.seg.runs {
                let scaled_fs = run.font_size * ps.eff_scale;
                for g in &run.glyphs {
                    let pt = ps.span_tr * vello::kurbo::Point::new(g.x as f64, g.y as f64);
                    cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd::Glyph {
                        font_bytes: run.font_bytes.as_slice(),
                        face_index: run.face_index,
                        glyph_id: g.id,
                        font_size: scaled_fs,
                        normalized_coords: run.normalized_coords.as_slice(),
                        x: pt.x as f32,
                        y: pt.y as f32,
                        x_axis: ps.x_axis,
                        y_axis: ps.y_axis,
                        color: ps.color,
                    });
                }
            }

            // Underline & strikethrough decorations (respecting rotation)
            if doc.spans[ps.seg.span_idx].underline || doc.spans[ps.seg.span_idx].strikethrough {
                let thick = (ps.seg.font_size as f64 * 0.07).max(1.5);
                let base_y = ps.seg_baseline;
                let rw = (ps.sw as f32) * ps.eff_scale;
                let rh = (thick as f32) * ps.eff_scale;
                if doc.spans[ps.seg.span_idx].underline {
                    let uy = base_y + (ps.seg.font_size as f64 * 0.12).max(thick * 0.8);
                    let p0 = ps.span_tr * vello::kurbo::Point::new(0.0, uy);
                    cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd::Rect {
                        ox: p0.x as f32,
                        oy: p0.y as f32,
                        w: rw,
                        h: rh,
                        x_axis: ps.x_axis,
                        y_axis: ps.y_axis,
                        color: ps.color,
                    });
                }
                if doc.spans[ps.seg.span_idx].strikethrough {
                    let sy = base_y - ps.seg.font_size as f64 * 0.30;
                    let p0 = ps.span_tr * vello::kurbo::Point::new(0.0, sy);
                    cmds.push(crate::gpu::glyph_atlas::GlyphAtlasDrawCmd::Rect {
                        ox: p0.x as f32,
                        oy: p0.y as f32,
                        w: rw,
                        h: rh,
                        x_axis: ps.x_axis,
                        y_axis: ps.y_axis,
                        color: ps.color,
                    });
                }
            }
        }
    }

    engine.gpu_accum_draw_glyph_atlas(out_w, out_h, &cmds)?;
    Ok(true)
}
fn sample_polyline_at(pts: &[(kurbo::Point, f64)], dist: f64) -> Option<(kurbo::Point, f64)> {
    if pts.len() < 2 {
        return None;
    }
    let total = pts.last()?.1;
    if total <= 1e-4 {
        return None;
    }
    let d = dist.clamp(0.0, total);
    let idx = pts
        .partition_point(|(_, acc)| *acc < d)
        .clamp(1, pts.len() - 1);
    let (p0, d0) = pts[idx - 1];
    let (p1, d1) = pts[idx];
    let seg_len = (d1 - d0).max(1e-6);
    let t = ((d - d0) / seg_len).clamp(0.0, 1.0);
    let pos = kurbo::Point::new(p0.x + (p1.x - p0.x) * t, p0.y + (p1.y - p0.y) * t);
    let angle = (p1.y - p0.y).atan2(p1.x - p0.x);
    Some((pos, angle))
}

pub(crate) struct TextPathGeometry {
    pub samples: Vec<(kurbo::Point, f64)>,
    pub total_len: f64,
    pub closed: bool,
    pub center: kurbo::Point,
    pub size: kurbo::Size,
}

#[inline]
fn effective_path_baseline_shift(
    baseline_offset: f32,
    align: TextPathAlign,
    side: TextPathSide,
    font_size: f32,
) -> f64 {
    let fs = font_size.max(8.0) as f64;
    let align_shift = match align {
        TextPathAlign::Baseline => 0.0,
        TextPathAlign::Center => fs * 0.34,
        TextPathAlign::Ascender => fs * 0.78,
        TextPathAlign::Descender => -fs * 0.22,
    };
    let side_shift = match side {
        TextPathSide::Outside => 0.0,
        TextPathSide::Inside => fs * 0.82,
    };
    let signed_off = match side {
        TextPathSide::Outside => -(baseline_offset as f64),
        TextPathSide::Inside => baseline_offset as f64,
    };
    signed_off + align_shift + side_shift
}

/// Sumber kebenaran tunggal polyline arc-length + pusat & bounding box kurva `Text on Path`.
/// Jika `target_size` diisi (mis. hasil resize gizmo `local_bounds`), kurva diskalakan dulu
/// sebelum arc-length & tangen dihitung agar teks 1:1 dengan garis panduan viewport.
pub(crate) fn build_text_path_geometry(
    d: &str,
    flip: bool,
    target_size: Option<(f64, f64)>,
) -> Option<TextPathGeometry> {
    let bez = BezPath::from_svg(d).ok()?;
    let mut raw_pts: Vec<kurbo::Point> = Vec::new();
    let mut cur = kurbo::Point::ZERO;
    let mut start_pt = kurbo::Point::ZERO;
    kurbo::flatten(bez.elements().iter().copied(), 0.35, |el| match el {
        kurbo::PathEl::MoveTo(p) => {
            cur = p;
            start_pt = p;
            raw_pts.push(p);
        }
        kurbo::PathEl::LineTo(p) => {
            if raw_pts.is_empty() {
                raw_pts.push(cur);
            }
            cur = p;
            raw_pts.push(p);
        }
        kurbo::PathEl::ClosePath => {
            if cur.distance(start_pt) > 1e-3 {
                raw_pts.push(start_pt);
            }
            cur = start_pt;
        }
        _ => {}
    });
    if raw_pts.len() < 2 {
        return None;
    }
    let closed = raw_pts
        .first()
        .zip(raw_pts.last())
        .is_some_and(|(a, b)| a.distance(*b) < 2.0);
    if flip {
        raw_pts.reverse();
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &p in &raw_pts {
        if p.x < min_x { min_x = p.x; }
        if p.x > max_x { max_x = p.x; }
        if p.y < min_y { min_y = p.y; }
        if p.y > max_y { max_y = p.y; }
    }
    if !min_x.is_finite() || !max_x.is_finite() {
        return None;
    }
    let center = kurbo::Point::new((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
    let raw_w = (max_x - min_x).max(24.0);
    let raw_h = (max_y - min_y).max(24.0);

    let size = if let Some((tw, th)) = target_size {
        let tw = tw.max(24.0);
        let th = th.max(24.0);
        let sx = tw / raw_w;
        let sy = th / raw_h;
        if (sx - 1.0).abs() > 1e-4 || (sy - 1.0).abs() > 1e-4 {
            for p in &mut raw_pts {
                p.x = center.x + (p.x - center.x) * sx;
                p.y = center.y + (p.y - center.y) * sy;
            }
        }
        kurbo::Size::new(tw, th)
    } else {
        kurbo::Size::new(raw_w, raw_h)
    };

    let mut samples: Vec<(kurbo::Point, f64)> = Vec::with_capacity(raw_pts.len());
    let mut acc = 0.0_f64;
    samples.push((raw_pts[0], 0.0));
    for w in raw_pts.windows(2) {
        let step = w[0].distance(w[1]);
        if step > 1e-4 {
            acc += step;
            samples.push((w[1], acc));
        }
    }
    let total_len = acc;
    if total_len < 1.0 || samples.len() < 2 {
        return None;
    }

    Some(TextPathGeometry {
        samples,
        total_len,
        closed,
        center,
        size,
    })
}

/// Mengambil titik polyline kurva `Text on Path` dalam ruang lokal Top-Left `[0..w, 0..h]`
/// yang 1:1 dengan `RenderItem.local_bounds` untuk ditampilkan sebagai garis panduan di viewport.
pub fn sample_text_path_local_points(d: &str, flip: bool) -> Option<(Vec<rona_core::Vec2>, bool, rona_core::Vec2)> {
    let geom = build_text_path_geometry(d, flip, None)?;
    let half_w = geom.size.width * 0.5;
    let half_h = geom.size.height * 0.5;
    let stride = (geom.samples.len() / 128).max(1);
    let mut pts = Vec::with_capacity(geom.samples.len() / stride + 2);
    for (idx, &(p, _)) in geom.samples.iter().enumerate() {
        if idx % stride == 0 || idx + 1 == geom.samples.len() {
            pts.push(rona_core::Vec2::new(
                (p.x - geom.center.x + half_w) as f32,
                (p.y - geom.center.y + half_h) as f32,
            ));
        }
    }
    Some((
        pts,
        geom.closed,
        rona_core::Vec2::new(geom.size.width as f32, geom.size.height as f32),
    ))
}

/// Pen yang mengekstrak outline vektor glyph `skrifa` langsung ke `kurbo::BezPath`.
struct KurboOutlinePen {
    path: BezPath,
    ox: f64,
    oy: f64,
}

impl skrifa::outline::OutlinePen for KurboOutlinePen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to((self.ox + x as f64, self.oy - y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to((self.ox + x as f64, self.oy - y as f64));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.path.quad_to(
            (self.ox + cx0 as f64, self.oy - cy0 as f64),
            (self.ox + x as f64, self.oy - y as f64),
        );
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.path.curve_to(
            (self.ox + cx0 as f64, self.oy - cy0 as f64),
            (self.ox + cx1 as f64, self.oy - cy1 as f64),
            (self.ox + x as f64, self.oy - y as f64),
        );
    }
    fn close(&mut self) {
        self.path.close_path();
    }
}

fn extract_glyph_bezpath(
    font_bytes: &[u8],
    face_index: u32,
    glyph_id: u32,
    font_size: f32,
    norm_coords: &[i16],
    ox: f64,
    oy: f64,
) -> Option<BezPath> {
    use skrifa::instance::{LocationRef, NormalizedCoord, Size};
    use skrifa::outline::DrawSettings;
    use skrifa::{FontRef, GlyphId, MetadataProvider};

    let font_ref = FontRef::from_index(font_bytes, face_index).ok()?;
    let outlines = font_ref.outline_glyphs();
    let outline = outlines.get(GlyphId::new(glyph_id))?;
    let coords: Vec<NormalizedCoord> = norm_coords
        .iter()
        .map(|&c| NormalizedCoord::from_bits(c))
        .collect();
    let settings = DrawSettings::unhinted(Size::new(font_size), LocationRef::new(&coords));
    let mut pen = KurboOutlinePen {
        path: BezPath::new(),
        ox,
        oy,
    };
    outline.draw(settings, &mut pen).ok()?;
    if pen.path.elements().is_empty() {
        None
    } else {
        Some(pen.path)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_on_path_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    path_spec: &ResolvedTextPath,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
    item_opacity: f32,
) {
    let target_sz = unwarped_item_size(item);
    let Some(geom) = build_text_path_geometry(&path_spec.d, path_spec.flip, Some(target_sz)) else {
        return;
    };
    let samples = &geom.samples;
    let total_len = geom.total_len;
    let closed = geom.closed;
    let center = geom.center;
    let bounds = Rect::new(
        -geom.size.width * 0.5,
        -geom.size.height * 0.5,
        geom.size.width * 0.5,
        geom.size.height * 0.5,
    );

    let mut flat_doc = doc.clone();
    flat_doc.max_width = None;
    flat_doc.max_height = None;
    let layout = layout_text_doc_lines(&flat_doc, fonts);
    let total_text_w: f64 = layout
        .lines
        .iter()
        .flat_map(|l| l.segments.iter())
        .map(|s| s.width)
        .sum();
    if total_text_w <= 0.1 {
        return;
    }

    let total_glyphs: usize = layout
        .lines
        .iter()
        .flat_map(|l| l.segments.iter())
        .flat_map(|s| s.runs.iter())
        .map(|r| r.glyphs.len())
        .sum();

    let extra_per_glyph = if path_spec.fit_to_path && total_glyphs > 1 {
        ((total_len - total_text_w) / (total_glyphs - 1) as f64).max(0.0)
    } else {
        0.0
    };
    let eff_text_w = total_text_w + extra_per_glyph * total_glyphs.saturating_sub(1) as f64;

    let align_offset = if path_spec.fit_to_path {
        0.0
    } else {
        match doc.align {
            TextAlign::Center => ((total_len - eff_text_w) * 0.5).max(0.0),
            TextAlign::Right => (total_len - eff_text_w).max(0.0),
            _ => 0.0,
        }
    };
    let start_dist = path_spec.start_offset as f64 * total_len + align_offset;
    let base_shift = effective_path_baseline_shift(
        path_spec.baseline_offset,
        path_spec.align,
        path_spec.side,
        doc.font_size,
    );

    let mut cursor_x = 0.0_f64;
    let mut glyph_idx_global = 0usize;
    for line in &layout.lines {
        for seg in &line.segments {
            let eff_opacity = (flat_doc.spans[seg.span_idx].opacity * item_opacity).clamp(0.0, 1.0);
            let is_gradient = !matches!(flat_doc.spans[seg.span_idx].fill, Paint::Solid(_));
            let solid_color = match &flat_doc.spans[seg.span_idx].fill {
                Paint::Solid(c) => c
                    .to_rgba8()
                    .map(|[r, g, b, a]| {
                        let af = (a as f32 / 255.0) * eff_opacity;
                        Color::from_rgba8(r, g, b, (af * 255.0).round() as u8)
                    })
                    .unwrap_or(Color::WHITE),
                _ => Color::WHITE,
            };
            let stroke_spec = flat_doc.spans[seg.span_idx]
                .stroke
                .as_ref()
                .or(doc.stroke.as_ref())
                .filter(|st| st.width > 0.01);

            for run in &seg.runs {
                let blob = cache.cached_font_blob(&run.font_bytes);
                let font = FontData::new(blob, run.face_index);
                let gcount = run.glyphs.len();
                for (gi, g) in run.glyphs.iter().enumerate() {
                    let next_x = if gi + 1 < gcount {
                        run.glyphs[gi + 1].x as f64
                    } else {
                        seg.width.max(g.x as f64 + run.font_size as f64 * 0.45)
                    };
                    let half_adv = ((next_x - g.x as f64).max(0.0) * 0.5).min(run.font_size as f64);
                    let mut dist = start_dist
                        + cursor_x
                        + g.x as f64
                        + half_adv
                        + extra_per_glyph * glyph_idx_global as f64;
                    glyph_idx_global += 1;

                    if closed {
                        dist = dist.rem_euclid(total_len);
                    } else if dist < 0.0 || dist > total_len {
                        continue;
                    }
                    let Some((pos, angle)) = sample_polyline_at(samples, dist) else {
                        continue;
                    };

                    let orient = match path_spec.effect {
                        TextPathEffect::Rainbow => Affine::rotate(angle),
                        TextPathEffect::StairStep => Affine::IDENTITY,
                        TextPathEffect::Skew => {
                            let tan_a = angle.tan().clamp(-1.4, 1.4);
                            Affine::new([1.0, tan_a, 0.0, 1.0, 0.0, 0.0])
                        }
                    };
                    let local_glyph_aff = Affine::translate((pos.x - center.x, pos.y - center.y))
                        * orient
                        * Affine::translate((-half_adv, base_shift));
                    let glyph_tr = tr * local_glyph_aff;

                    // Drop shadow per glyph (node.style.shadows)
                    for sh in &item.style.shadows {
                        if sh.inset {
                            continue;
                        }
                        if let Some([r, g_c, b, a]) = sh.color.to_rgba8() {
                            let sh_col = Color::from_rgba8(
                                r,
                                g_c,
                                b,
                                ((a as f32 / 255.0) * eff_opacity * 255.0).round() as u8,
                            );
                            let sh_tr = tr
                                * Affine::translate((sh.offset.x as f64, sh.offset.y as f64))
                                * local_glyph_aff;
                            let single = std::iter::once(vello::Glyph { id: g.id, x: 0.0, y: 0.0 });
                            scene
                                .draw_glyphs(&font)
                                .font_size(run.font_size)
                                .normalized_coords(&run.normalized_coords)
                                .brush(sh_col)
                                .transform(sh_tr)
                                .draw(Fill::NonZero, single);
                        }
                    }

                    if is_gradient {
                        if let Some(mut gpath) = extract_glyph_bezpath(
                            &run.font_bytes,
                            run.face_index,
                            g.id,
                            run.font_size,
                            &run.normalized_coords,
                            0.0,
                            0.0,
                        ) {
                            gpath.apply_affine(local_glyph_aff);
                            let span_fill = &flat_doc.spans[seg.span_idx].fill;
                            if let Some(st) = stroke_spec {
                                if st.align == StrokeAlign::Outside {
                                    if is_opaque_solid_paint(span_fill) {
                                        draw_stroke_with_width(scene, st, st.width * 2.0, tr, &gpath, bounds, eff_opacity);
                                    } else {
                                        let clip_rect = bounds.inflate((st.width as f64) * 2.5 + 8.0, (st.width as f64) * 2.5 + 8.0);
                                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
                                        draw_stroke_with_width(scene, st, st.width * 2.0, tr, &gpath, bounds, eff_opacity);
                                        scene.push_layer(
                                            Fill::NonZero,
                                            PenikoBlendMode::new(Mix::Normal, Compose::DestOut),
                                            1.0,
                                            tr,
                                            &clip_rect,
                                        );
                                        scene.fill(Fill::NonZero, tr, Color::WHITE, None, &gpath);
                                        scene.pop_layer();
                                        scene.pop_layer();
                                    }
                                }
                            }
                            draw_paint_fill(scene, span_fill, Fill::NonZero, tr, &gpath, bounds, eff_opacity);
                            if let Some(st) = stroke_spec {
                                match st.align {
                                    StrokeAlign::Center => {
                                        draw_stroke(scene, st, tr, &gpath, bounds, eff_opacity);
                                    }
                                    StrokeAlign::Inside => {
                                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &gpath);
                                        draw_stroke_with_width(scene, st, st.width * 2.0, tr, &gpath, bounds, eff_opacity);
                                        scene.pop_layer();
                                    }
                                    StrokeAlign::Outside => {}
                                }
                            }
                            continue;
                        }
                    }

                    let single = std::iter::once(vello::Glyph { id: g.id, x: 0.0, y: 0.0 });
                    let resolve_stroke_col = |p: &Paint| -> Color {
                        match p {
                            Paint::Solid(c) => c
                                .to_rgba8()
                                .map(|[r, g_c, b, a]| Color::from_rgba8(r, g_c, b, a))
                                .unwrap_or(Color::BLACK),
                            Paint::LinearGradient { stops, .. }
                            | Paint::RadialGradient { stops, .. }
                            | Paint::ConicGradient { stops, .. } => stops
                                .first()
                                .and_then(|s| s.color.to_rgba8())
                                .map(|[r, g_c, b, a]| Color::from_rgba8(r, g_c, b, a))
                                .unwrap_or(Color::BLACK),
                        }
                    };
                    if let Some(st) = stroke_spec {
                        if st.align == StrokeAlign::Outside {
                            let st_color = resolve_stroke_col(&st.paint);
                            let vello_stroke = map_stroke_spec_with_width(st, st.width * 2.0);
                            if is_opaque_solid_paint(&flat_doc.spans[seg.span_idx].fill) {
                                scene
                                    .draw_glyphs(&font)
                                    .font_size(run.font_size)
                                    .normalized_coords(&run.normalized_coords)
                                    .brush(st_color)
                                    .transform(glyph_tr)
                                    .draw(&vello_stroke, single.clone());
                            } else {
                                let fs = (run.font_size as f64) * 2.0 + (st.width as f64) * 2.5 + 8.0;
                                let g_clip = Rect::new(-fs, -fs, fs, fs);
                                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, glyph_tr, &g_clip);
                                scene
                                    .draw_glyphs(&font)
                                    .font_size(run.font_size)
                                    .normalized_coords(&run.normalized_coords)
                                    .brush(st_color)
                                    .transform(glyph_tr)
                                    .draw(&vello_stroke, single.clone());
                                scene.push_layer(
                                    Fill::NonZero,
                                    PenikoBlendMode::new(Mix::Normal, Compose::DestOut),
                                    1.0,
                                    glyph_tr,
                                    &g_clip,
                                );
                                scene
                                    .draw_glyphs(&font)
                                    .font_size(run.font_size)
                                    .normalized_coords(&run.normalized_coords)
                                    .brush(Color::WHITE)
                                    .transform(glyph_tr)
                                    .draw(Fill::NonZero, single.clone());
                                scene.pop_layer();
                                scene.pop_layer();
                            }
                        }
                    }
                    scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
                        .normalized_coords(&run.normalized_coords)
                        .brush(solid_color)
                        .transform(glyph_tr)
                        .draw(Fill::NonZero, single.clone());
                    if let Some(st) = stroke_spec {
                        let st_color = resolve_stroke_col(&st.paint);
                        match st.align {
                            StrokeAlign::Center => {
                                let vello_stroke = map_stroke_spec_with_width(st, st.width);
                                scene
                                    .draw_glyphs(&font)
                                    .font_size(run.font_size)
                                    .normalized_coords(&run.normalized_coords)
                                    .brush(st_color)
                                    .transform(glyph_tr)
                                    .draw(&vello_stroke, single);
                            }
                            StrokeAlign::Inside => {
                                let fs = (run.font_size as f64) * 2.0 + (st.width as f64) * 2.5 + 8.0;
                                let g_clip = Rect::new(-fs, -fs, fs, fs);
                                let vello_stroke = map_stroke_spec_with_width(st, st.width * 2.0);
                                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, glyph_tr, &g_clip);
                                scene
                                    .draw_glyphs(&font)
                                    .font_size(run.font_size)
                                    .normalized_coords(&run.normalized_coords)
                                    .brush(Color::WHITE)
                                    .transform(glyph_tr)
                                    .draw(Fill::NonZero, single.clone());
                                scene.push_layer(
                                    Fill::NonZero,
                                    PenikoBlendMode::new(Mix::Normal, Compose::SrcIn),
                                    1.0,
                                    glyph_tr,
                                    &g_clip,
                                );
                                scene
                                    .draw_glyphs(&font)
                                    .font_size(run.font_size)
                                    .normalized_coords(&run.normalized_coords)
                                    .brush(st_color)
                                    .transform(glyph_tr)
                                    .draw(&vello_stroke, single);
                                scene.pop_layer();
                                scene.pop_layer();
                            }
                            StrokeAlign::Outside => {}
                        }
                    }
                }
            }
            cursor_x += seg.width;
        }
    }
}

/// Merender `TextDoc` dengan distorsi vektor sejati (`Style.warp: ResolvedWarpMesh`)
/// melalui ekstraksi outline `skrifa` → `warp_bezpath` → Vello (tajam di semua zoom).
#[allow(clippy::too_many_arguments)]
fn draw_warped_text_doc_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    warp: &ResolvedWarpMesh,
    fonts: &mut FontRegistry,
    item_opacity: f32,
) {
    let layout = layout_text_doc_lines(doc, fonts);
    if !layout.lines.iter().any(|l| !l.segments.is_empty()) {
        return;
    }
    let (vis_top, vis_bot, _) = compute_text_doc_visual_metrics(&layout);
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
    let (uw, uh) = unwarped_item_size(item);
    let bounds = Rect::new(-uw * 0.5, -uh * 0.5, uw * 0.5, uh * 0.5);

    let mut cur_y = 0.0_f64;
    for line in &layout.lines {
        let lw = line.width.max(1.0);
        let mut cur_x = match doc.align {
            TextAlign::Left | TextAlign::Justify => x0,
            TextAlign::Center => x0 + (mw - lw) * 0.5,
            TextAlign::Right => x0 + (mw - lw),
        };
        for seg in &line.segments {
            let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
            let eff_opacity = (doc.spans[seg.span_idx].opacity * item_opacity).clamp(0.0, 1.0);
            let stroke_spec = doc.spans[seg.span_idx]
                .stroke
                .as_ref()
                .or(doc.stroke.as_ref())
                .filter(|st| st.width > 0.01);

            let mut seg_path = BezPath::new();
            for run in &seg.runs {
                for g in &run.glyphs {
                    if let Some(gp) = extract_glyph_bezpath(
                        &run.font_bytes,
                        run.face_index,
                        g.id,
                        run.font_size,
                        &run.normalized_coords,
                        cur_x + doc.spans[seg.span_idx].offset.x as f64 + g.x as f64,
                        y0 + cur_y + baseline_off + doc.spans[seg.span_idx].offset.y as f64 + g.y as f64,
                    ) {
                        seg_path.extend(gp.elements().iter().copied());
                    }
                }
            }
            if !seg_path.elements().is_empty() {
                let warped = warp_bezpath(&seg_path, bounds, warp);
                for sh in &item.style.shadows {
                    if sh.inset {
                        continue;
                    }
                    if let Some([r, g_c, b, a]) = sh.color.to_rgba8() {
                        let sh_col = Color::from_rgba8(
                            r,
                            g_c,
                            b,
                            ((a as f32 / 255.0) * eff_opacity * 255.0).round() as u8,
                        );
                        let sh_tr = tr * Affine::translate((sh.offset.x as f64, sh.offset.y as f64));
                        scene.fill(Fill::NonZero, sh_tr, sh_col, None, &warped);
                    }
                }
                let span_fill = &doc.spans[seg.span_idx].fill;
                if let Some(st) = stroke_spec {
                    if st.align == StrokeAlign::Outside {
                        if is_opaque_solid_paint(span_fill) {
                            draw_stroke_with_width(scene, st, st.width * 2.0, tr, &warped, bounds, eff_opacity);
                        } else {
                            let clip_rect = bounds.inflate((st.width as f64) * 2.5 + 8.0, (st.width as f64) * 2.5 + 8.0);
                            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
                            draw_stroke_with_width(scene, st, st.width * 2.0, tr, &warped, bounds, eff_opacity);
                            scene.push_layer(
                                Fill::NonZero,
                                PenikoBlendMode::new(Mix::Normal, Compose::DestOut),
                                1.0,
                                tr,
                                &clip_rect,
                            );
                            scene.fill(Fill::NonZero, tr, Color::WHITE, None, &warped);
                            scene.pop_layer();
                            scene.pop_layer();
                        }
                    }
                }
                draw_paint_fill(scene, span_fill, Fill::NonZero, tr, &warped, bounds, eff_opacity);
                if let Some(st) = stroke_spec {
                    match st.align {
                        StrokeAlign::Center => {
                            draw_stroke(scene, st, tr, &warped, bounds, eff_opacity);
                        }
                        StrokeAlign::Inside => {
                            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &warped);
                            draw_stroke_with_width(scene, st, st.width * 2.0, tr, &warped, bounds, eff_opacity);
                            scene.pop_layer();
                        }
                        StrokeAlign::Outside => {}
                    }
                }
            }
            cur_x += seg.width;
        }
        cur_y += line.height;
    }
}
