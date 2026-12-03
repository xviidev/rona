use super::copy_tex;
use super::pool::{SLOT_MASK_APPLY, SLOT_MASK_COMBINE, SLOT_MASK_INIT, UNIFORM_STRIDE};
use super::GpuEngine;
use rona_core::{BlendMode, FilterEffect, MaskCombineMode, MaskKind};

/// Descriptor for a single GPU-resident mask pass (zero mid-frame CPU readback).
pub(crate) struct GpuMaskLayer {
    pub(crate) scene: vello::Scene,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) kind: MaskKind,
    pub(crate) mode: MaskCombineMode,
    pub(crate) feather: f32,
}

impl GpuEngine {
    /// Renders `target_scene` + `masks` + optional `post_filters` 100% GPU-resident on 2D `wgpu::Texture`s
    /// and composites the masked result onto `accum` with zero CPU readbacks.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_masked_scene(
        &self,
        target_scene: &vello::Scene,
        masks: &[GpuMaskLayer],
        width: u32,
        height: u32,
        post_filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let mut max_w = w;
        let mut max_h = h;
        for m in masks {
            max_w = max_w.max(m.width.max(1));
            max_h = max_h.max(m.height.max(1));
        }
        let _op = self.lock_op();
        self.ensure_pool(max_w, max_h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.ensure_mask_textures(&self.device);

        let make_mask_bg = |pool: &super::pool::GpuSurfacePool,
                            dst: &wgpu::TextureView,
                            cur: &wgpu::TextureView,
                            src: &wgpu::TextureView,
                            slot: u64,
                            label: &'static str| {
            let off = slot * UNIFORM_STRIDE;
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.pipelines.mask.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(dst),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(cur),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.param_buf,
                            offset: off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.extra_buf,
                            offset: off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            })
        };

        let mut mask_is_a = true;

        // 1. Render target scene into pixel_tex, copy to mask_target_tex, and initialize mask_accum_a
        {
            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_mask_target_enc"),
            });
            self.encode_vello_into_pixel_tex(
                &mut enc,
                pool,
                target_scene,
                w,
                h,
                vello::peniko::Color::TRANSPARENT,
            )?;
            let target_tex = pool.mask_target_tex.as_ref().unwrap();
            copy_tex(&mut enc, &pool.pixel_tex.tex, &target_tex.tex, w, h);

            let first_init = if let Some(first) = masks.first() {
                if first.mode == MaskCombineMode::Subtract {
                    1.0_f32
                } else {
                    0.0_f32
                }
            } else {
                1.0_f32
            };
            let init_off = SLOT_MASK_INIT * UNIFORM_STRIDE;
            let init_params: [f32; 4] = [w as f32, h as f32, 0.0, first_init];
            let init_extra: [f32; 4] = [0.0; 4];
            self.queue
                .write_buffer(&pool.param_buf, init_off, bytemuck::cast_slice(&init_params));
            self.queue
                .write_buffer(&pool.extra_buf, init_off, bytemuck::cast_slice(&init_extra));

            let mask_a = pool.mask_accum_a.as_ref().unwrap();
            let mask_b = pool.mask_accum_b.as_ref().unwrap();
            let init_bg = make_mask_bg(
                pool,
                &mask_a.view,
                &mask_b.view,
                &pool.pixel_tex.view,
                SLOT_MASK_INIT,
                "rona_mask_init_bg",
            );
            {
                let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_mask_init_pass"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.pipelines.mask.1);
                cpass.set_bind_group(0, &init_bg, &[]);
                cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            self.queue.submit(Some(enc.finish()));
        }

        // 2. Render each mask layer, optionally feather-blur in VRAM, and ping-pong combine into mask_accum
        for (idx, mask) in masks.iter().enumerate() {
            let mw = mask.width.max(1);
            let mh = mask.height.max(1);
            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_mask_layer_enc"),
            });
            self.encode_vello_into_pixel_tex(
                &mut enc,
                pool,
                &mask.scene,
                mw,
                mh,
                vello::peniko::Color::TRANSPARENT,
            )?;
            if mask.feather > 0.5 {
                let blur = [FilterEffect::Blur { radius: mask.feather }];
                self.encode_filters_in_place(&mut enc, pool, mw, mh, &blur);
            }

            let is_lum = matches!(mask.kind, MaskKind::Luminance | MaskKind::InvertedLuminance);
            let is_inv = matches!(
                mask.kind,
                MaskKind::InvertedAlpha | MaskKind::InvertedLuminance
            );
            let mode_bits: u32 = if idx == 0 && mask.mode != MaskCombineMode::Subtract {
                0 // Add onto 0.0
            } else {
                match mask.mode {
                    MaskCombineMode::Add => 0,
                    MaskCombineMode::Subtract => 1,
                    MaskCombineMode::Intersect => 2,
                    MaskCombineMode::Exclude => 3,
                }
            };
            let flags = mode_bits | (u32::from(is_lum) << 3) | (u32::from(is_inv) << 4);
            let comb_off = SLOT_MASK_COMBINE * UNIFORM_STRIDE;
            let comb_params: [f32; 4] = [w as f32, h as f32, 1.0, flags as f32];
            let comb_extra: [f32; 4] = [mw as f32, mh as f32, 0.0, 0.0];
            self.queue
                .write_buffer(&pool.param_buf, comb_off, bytemuck::cast_slice(&comb_params));
            self.queue
                .write_buffer(&pool.extra_buf, comb_off, bytemuck::cast_slice(&comb_extra));

            let mask_a = pool.mask_accum_a.as_ref().unwrap();
            let mask_b = pool.mask_accum_b.as_ref().unwrap();
            let (cur_v, dst_v) = if mask_is_a {
                (&mask_a.view, &mask_b.view)
            } else {
                (&mask_b.view, &mask_a.view)
            };
            let comb_bg = make_mask_bg(
                pool,
                dst_v,
                cur_v,
                &pool.pixel_tex.view,
                SLOT_MASK_COMBINE,
                "rona_mask_combine_bg",
            );
            {
                let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_mask_combine_pass"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.pipelines.mask.1);
                cpass.set_bind_group(0, &comb_bg, &[]);
                cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            mask_is_a = !mask_is_a;
            if idx + 1 < masks.len() {
                self.queue.submit(Some(enc.finish()));
            } else {
                // Fuse final mask combine with apply + post_filters + composite in 1 CommandEncoder
                let apply_off = SLOT_MASK_APPLY * UNIFORM_STRIDE;
                let apply_params: [f32; 4] = [w as f32, h as f32, 2.0, 0.0];
                let apply_extra: [f32; 4] = [0.0; 4];
                self.queue
                    .write_buffer(&pool.param_buf, apply_off, bytemuck::cast_slice(&apply_params));
                self.queue
                    .write_buffer(&pool.extra_buf, apply_off, bytemuck::cast_slice(&apply_extra));
                {
                    let target_tex = pool.mask_target_tex.as_ref().unwrap();
                    let final_mask = if mask_is_a {
                        pool.mask_accum_a.as_ref().unwrap()
                    } else {
                        pool.mask_accum_b.as_ref().unwrap()
                    };
                    let apply_bg = make_mask_bg(
                        pool,
                        &pool.pixel_tex.view,
                        &target_tex.view,
                        &final_mask.view,
                        SLOT_MASK_APPLY,
                        "rona_mask_apply_bg",
                    );
                    let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_mask_apply_pass"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.mask.1);
                    cpass.set_bind_group(0, &apply_bg, &[]);
                    cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                }
                if !post_filters.is_empty() {
                    self.encode_filters_in_place(&mut enc, pool, w, h, post_filters);
                }
                self.encode_composite_pixel_over_accum(
                    &mut enc,
                    pool,
                    w,
                    h,
                    opacity,
                    Self::blend_mode_to_u32(blend_mode),
                    [0.0; 4],
                );
                self.queue.submit(Some(enc.finish()));
                return Ok(());
            }
        }

        // 3. Fallback when masks is empty: apply init mask onto mask_target_tex -> pixel_tex
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rona_mask_apply_enc"),
        });

        let apply_off = SLOT_MASK_APPLY * UNIFORM_STRIDE;
        let apply_params: [f32; 4] = [w as f32, h as f32, 2.0, 0.0];
        let apply_extra: [f32; 4] = [0.0; 4];
        self.queue
            .write_buffer(&pool.param_buf, apply_off, bytemuck::cast_slice(&apply_params));
        self.queue
            .write_buffer(&pool.extra_buf, apply_off, bytemuck::cast_slice(&apply_extra));

        {
            let target_tex = pool.mask_target_tex.as_ref().unwrap();
            let final_mask = if mask_is_a {
                pool.mask_accum_a.as_ref().unwrap()
            } else {
                pool.mask_accum_b.as_ref().unwrap()
            };
            let apply_bg = make_mask_bg(
                pool,
                &pool.pixel_tex.view,
                &target_tex.view,
                &final_mask.view,
                SLOT_MASK_APPLY,
                "rona_mask_apply_bg",
            );
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_mask_apply_pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pipelines.mask.1);
            cpass.set_bind_group(0, &apply_bg, &[]);
            cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }

        if !post_filters.is_empty() {
            self.encode_filters_in_place(&mut enc, pool, w, h, post_filters);
        }
        self.encode_composite_pixel_over_accum(
            &mut enc,
            pool,
            w,
            h,
            opacity,
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        self.queue.submit(Some(enc.finish()));
        Ok(())
    }
}
