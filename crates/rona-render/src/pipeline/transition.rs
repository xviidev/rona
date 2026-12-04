use super::{execute_render_plan, BuiltFrame};
use crate::gpu::GpuEngine;
use crate::provider::{AssetStore, FrameProvider, TransitionSource};
use crate::text::fonts::FontRegistry;
use crate::vector::cache::VectorCache;
use rona_core::{BlendMode, FilterEffect, TransitionKind};
use vello::peniko::Color;

/// Executes a `Transition` node 100% GPU-resident in VRAM (`scratch_a` / `scratch_b` -> `accum_buf`).
/// Zero mid-frame CPU readback even when both clip A and clip B are full `TransitionSource::Plan`s.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_gpu_transition<'f>(
    in_a: TransitionSource,
    in_b: TransitionSource,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    kind: TransitionKind,
    progress: f32,
    direction_deg: f32,
    custom_wgsl: Option<&str>,
    post_filters: &[FilterEffect],
    blend_mode: BlendMode,
    opacity: f32,
    assets: &AssetStore<'_>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
    engine: &GpuEngine,
    fonts: &mut FontRegistry,
    cache: &mut VectorCache,
) -> Result<(), String> {
    if kind != TransitionKind::CustomWgsl {
        if let (
            TransitionSource::RawNv12 {
                data: data_a,
                bt709: bt709_a,
                tv_range: tv_a,
            },
            TransitionSource::RawNv12 {
                data: data_b,
                bt709: bt709_b,
                tv_range: tv_b,
            },
        ) = (&in_a, &in_b)
        {
            return engine.gpu_accum_composite_transition_nv12_batched(
                data_a,
                *bt709_a,
                *tv_a,
                data_b,
                *bt709_b,
                *tv_b,
                w,
                h,
                kind,
                progress,
                direction_deg,
                post_filters,
                blend_mode,
                opacity,
            );
        }
    }
    let needs_plan = matches!(in_a, TransitionSource::Plan(_))
        || matches!(in_b, TransitionSource::Plan(_));
    if !needs_plan {
        for (is_a, side) in [(true, in_a), (false, in_b)] {
            match side {
                TransitionSource::RawRgba(buf) => {
                    engine.gpu_transition_upload_slot_rgba(is_a, &buf, w, h)?;
                }
                TransitionSource::RawNv12 {
                    data,
                    bt709,
                    tv_range,
                } => {
                    engine.gpu_transition_upload_slot_nv12(is_a, &data, w, h, bt709, tv_range)?;
                }
                TransitionSource::Plan(_) => unreachable!(),
            }
        }
        return engine.gpu_accum_composite_transition_from_vram(
            w,
            h,
            kind,
            progress,
            direction_deg,
            custom_wgsl,
            post_filters,
            blend_mode,
            opacity,
        );
    }

    engine.gpu_accum_save_for_transition(w, h)?;
    for (is_a, side) in [(true, in_a), (false, in_b)] {
        match side {
            TransitionSource::RawRgba(buf) => {
                engine.gpu_transition_upload_slot_rgba(is_a, &buf, w, h)?;
            }
            TransitionSource::RawNv12 {
                data,
                bt709,
                tv_range,
            } => {
                engine.gpu_transition_upload_slot_nv12(is_a, &data, w, h, bt709, tv_range)?;
            }
            TransitionSource::Plan(sub_plan) => {
                match execute_render_plan(
                    &sub_plan,
                    dw,
                    dh,
                    w,
                    h,
                    None,
                    assets,
                    frames.as_deref_mut(),
                    engine,
                    fonts,
                    cache,
                    false,
                )? {
                    BuiltFrame::GpuAccumulated { width, height } => {
                        engine.gpu_transition_capture_accum_to_slot(is_a, width, height)?;
                    }
                    BuiltFrame::Scene {
                        scene: sub_scene,
                        base_color_rgba: bc,
                    } => {
                        let base_color = Color::from_rgba8(bc[0], bc[1], bc[2], bc[3]);
                        engine.gpu_transition_render_scene_to_slot(
                            is_a, &sub_scene, w, h, base_color,
                        )?;
                    }
                    BuiltFrame::PreRenderedRgba(rgba) => {
                        engine.gpu_transition_upload_slot_rgba(is_a, &rgba, w, h)?;
                    }
                }
            }
        }
    }
    engine.gpu_accum_restore_after_transition(w, h)?;
    engine.gpu_accum_composite_transition_from_vram(
        w,
        h,
        kind,
        progress,
        direction_deg,
        custom_wgsl,
        post_filters,
        blend_mode,
        opacity,
    )
}
