use super::cache::VectorCache;
use crate::gpu::GpuEngine;
use crate::pipeline::compositing::GpuAccumState;
use crate::text::layout::draw_gpu_glyph_runs;
use crate::text::GpuGlyphRun;
use crate::registry::GpuEffectOp;
use rona_core::{BlendMode, ResolvedShadow};
use vello::kurbo::{Affine, BezPath, Shape, Stroke};
use vello::peniko::{Color, Fill, Mix};

/// Computes the exact screen-space blur radius from a local-space blur radius
/// and the combined 2D affine transform (object scale * camera zoom).
/// Preserves true geometric mean scale with zero artificial `.max(0.25)` floor.
pub(crate) fn affine_blur_radius(local_blur: f32, tr: Affine) -> f32 {
    let c = tr.as_coeffs();
    let sx = (c[0] * c[0] + c[1] * c[1]).sqrt();
    let sy = (c[2] * c[2] + c[3] * c[3]).sqrt();
    let scale = (sx * sy).sqrt() as f32;
    (local_blur * scale).max(0.0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_drop_shadows_for_shape(
    scene: &mut vello::Scene,
    shape: &impl Shape,
    fill_rule: Fill,
    tr: Affine,
    shadows: &[ResolvedShadow],
    corner_radius: f64,
    use_fast_rounded_rect: bool,
    can_flush_gpu_accum: bool,
    engine: &GpuEngine,
    out_w: u32,
    out_h: u32,
    gpu_accum: &mut Option<&mut GpuAccumState<'_>>,
) {
    for sh in shadows.iter().filter(|s| !s.inset) {
        if let Some([r, g, b, a]) = sh.color.to_rgba8() {
            let sh_tr = tr * Affine::translate((sh.offset.x as f64, sh.offset.y as f64));
            let base_alpha = (a as f32) * 0.8;
            let color = Color::from_rgba8(r, g, b, base_alpha.round().clamp(0.0, 255.0) as u8);
            let spread = sh.spread as f64;
            if sh.blur > 0.5 {
                if use_fast_rounded_rect {
                    let bb = shape.bounding_box().inflate(spread, spread);
                    if bb.width() > 0.0 && bb.height() > 0.0 {
                        let max_r = (bb.width().min(bb.height()) * 0.5).max(0.0);
                        let eff_r = (corner_radius + spread).clamp(0.0, max_r);
                        scene.draw_blurred_rounded_rect(sh_tr, bb, color, eff_r, (sh.blur as f64) * 0.45);
                    }
                    continue;
                }

                // True shape-accurate GPU Gaussian blur (matches draw_blurred_glyph_shadow)
                if can_flush_gpu_accum {
                    if let Some(ga) = gpu_accum.as_deref_mut() {
                        if ga.flush_scene(engine, scene, out_w, out_h).is_ok() {
                            let mut sh_scene = vello::Scene::new();
                            sh_scene.fill(fill_rule, sh_tr, color, None, shape);
                            if spread > 0.01 {
                                sh_scene.stroke(
                                    &Stroke::new(spread * 2.0),
                                    sh_tr,
                                    color,
                                    None,
                                    shape,
                                );
                            }
                            let blur_r = affine_blur_radius(sh.blur, tr).max(0.5);
                            if engine
                                .gpu_accum_composite_vello_scene(
                                    &sh_scene,
                                    out_w,
                                    out_h,
                                    &[GpuEffectOp::blur_op(blur_r)],
                                    BlendMode::Normal,
                                    1.0,
                                )
                                .is_ok()
                            {
                                continue;
                            }
                        }
                    }
                }

                // Shape-accurate soft multi-pass feather fallback when inside push_layer / crop / no gpu_accum
                let blur = sh.blur.max(0.5) as f64;
                let steps: usize = (blur.ceil() as usize).clamp(4, 12);
                let core_a = (base_alpha * 0.42).round().clamp(1.0, 255.0) as u8;
                scene.fill(fill_rule, sh_tr, Color::from_rgba8(r, g, b, core_a), None, shape);
                let per_step_a = (base_alpha / steps as f32).clamp(1.0, 128.0);
                for s in 1..=steps {
                    let frac = s as f32 / steps as f32;
                    let w = (spread.max(0.0) * 2.0 + blur * frac as f64 * 2.0).max(1.0);
                    let falloff = (1.0 - frac * 0.72).max(0.12);
                    let ca = (per_step_a * falloff).round().clamp(1.0, 255.0) as u8;
                    scene.stroke(
                        &Stroke::new(w),
                        sh_tr,
                        Color::from_rgba8(r, g, b, ca),
                        None,
                        shape,
                    );
                }
            } else {
                scene.fill(fill_rule, sh_tr, color, None, shape);
                if spread > 0.01 {
                    let spread_stroke = Stroke::new(spread * 2.0);
                    scene.stroke(&spread_stroke, sh_tr, color, None, shape);
                }
            }
        }
    }
}

pub(crate) fn draw_inner_shadows_for_shape(
    scene: &mut vello::Scene,
    shape: &impl Shape,
    tr: Affine,
    shadows: &[ResolvedShadow],
    bw: f64,
    bh: f64,
) {
    if !shadows.iter().any(|s| s.inset) {
        return;
    }
    let bb = shape.bounding_box();
    let outer_pad = bw.max(bh).max(bb.width()).max(bb.height()).max(64.0) * 2.0;
    let outer_rect = bb.inflate(outer_pad, outer_pad);
    let mut ring = BezPath::new();
    ring.move_to((outer_rect.x0, outer_rect.y0));
    ring.line_to((outer_rect.x1, outer_rect.y0));
    ring.line_to((outer_rect.x1, outer_rect.y1));
    ring.line_to((outer_rect.x0, outer_rect.y1));
    ring.close_path();
    for el in shape.path_elements(0.1) {
        ring.push(el);
    }
    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, shape);
    for sh in shadows.iter().filter(|s| s.inset) {
        if let Some([r, g, b, a]) = sh.color.to_rgba8() {
            let sh_tr = tr * Affine::translate((sh.offset.x as f64, sh.offset.y as f64));
            let blur = sh.blur.max(0.0);
            let choke = sh.spread.clamp(0.0, 1.0);
            if blur <= 0.5 {
                let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.85).round() as u8);
                scene.fill(Fill::EvenOdd, sh_tr, color, None, &ring);
            } else {
                let steps: usize = (blur.ceil() as usize).clamp(3, 10);
                let base_alpha = (a as f32 / 255.0) * 0.85;
                if choke > 0.01 {
                    let choke_w = (blur * choke * 2.0).max(1.0) as f64;
                    let choke_col =
                        Color::from_rgba8(r, g, b, (base_alpha * 255.0).round() as u8);
                    scene.fill(Fill::EvenOdd, sh_tr, choke_col, None, &ring);
                    scene.stroke(&Stroke::new(choke_w), sh_tr, choke_col, None, shape);
                } else {
                    let core_col =
                        Color::from_rgba8(r, g, b, (base_alpha * 0.45 * 255.0).round() as u8);
                    scene.fill(Fill::EvenOdd, sh_tr, core_col, None, &ring);
                }
                let per_step_a = (base_alpha / steps as f32).clamp(0.01, 0.5);
                for s in 1..=steps {
                    let frac = s as f32 / steps as f32;
                    let w = (blur * (choke + (1.0 - choke) * frac) * 2.0).max(1.0) as f64;
                    let falloff = (1.0 - frac * 0.65).max(0.15);
                    let ca = (per_step_a * falloff * 255.0).round().clamp(1.0, 255.0) as u8;
                    scene.stroke(
                        &Stroke::new(w),
                        sh_tr,
                        Color::from_rgba8(r, g, b, ca),
                        None,
                        shape,
                    );
                }
            }
        }
    }
    scene.pop_layer();
}

/// Renders text glyph drop shadow 100% GPU-resident with zero CPU readback.
/// When `sh.blur > 0.5` and `gpu_accum` is available, flushes the current scene to `accum_buf`,
/// renders the shadow glyphs into `GpuSurfacePool`, applies Gaussian blur in VRAM, and composites
/// directly onto `accum_buf`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_blurred_glyph_shadow(
    scene: &mut vello::Scene,
    runs: &[GpuGlyphRun],
    text_tr: Affine,
    sh: &ResolvedShadow,
    sh_color: Color,
    engine: &GpuEngine,
    cache: &mut VectorCache,
    out_w: u32,
    out_h: u32,
    gpu_accum: &mut Option<&mut GpuAccumState<'_>>,
) {
    let sh_tr = text_tr * Affine::translate((sh.offset.x as f64, sh.offset.y as f64));
    if sh.blur > 0.5 {
        if let Some(ga) = gpu_accum.as_deref_mut() {
            if ga.flush_scene(engine, scene, out_w, out_h).is_ok() {
                let mut sh_scene = vello::Scene::new();
                draw_gpu_glyph_runs(&mut sh_scene, cache, runs, sh_tr, sh_color);
                let blur_r = affine_blur_radius(sh.blur, text_tr).max(0.5);
                if engine
                    .gpu_accum_composite_vello_scene(
                        &sh_scene,
                        out_w,
                        out_h,
                        &[GpuEffectOp::blur_op(blur_r)],
                        BlendMode::Normal,
                        1.0,
                    )
                    .is_ok()
                {
                    return;
                }
            }
        }
    }
    draw_gpu_glyph_runs(scene, cache, runs, sh_tr, sh_color);
}
