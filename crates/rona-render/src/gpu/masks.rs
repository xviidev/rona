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
    /// Renders `target_scene` + `masks` + optional `post_filters` 100% GPU-resident in `GpuSurfacePool`
    /// and composites the masked result onto `accum_buf` with zero CPU readbacks.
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
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.ensure_mask_buffers(&self.device);

        // 1. Render target scene into pixel_buf and copy to mask_target_buf
        {
            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_mask_target_enc"),
            });
            self.encode_vello_into_pixel_buf(
                &mut enc,
                pool,
                target_scene,
                w,
                h,
                vello::peniko::Color::TRANSPARENT,
            )?;
            let target_buf = pool.mask_target_buf.as_ref().unwrap();
            enc.copy_buffer_to_buffer(&pool.pixel_buf, 0, target_buf, 0, needed);

            // Initialize mask_accum_buf (0.0 by default, or 1.0 if first mask is Subtract)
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

            let mask_accum_buf = pool.mask_accum_buf.as_ref().unwrap();
            let init_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_mask_init_bg"),
                layout: &self.pipelines.mask.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: mask_accum_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: pool.pixel_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.param_buf,
                            offset: init_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.extra_buf,
                            offset: init_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            });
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

        // 2. Render each mask layer, optionally feather-blur in VRAM, and combine into mask_accum_buf
        for (idx, mask) in masks.iter().enumerate() {
            let mw = mask.width.max(1);
            let mh = mask.height.max(1);
            let m_bytes = (mw as u64) * (mh as u64) * 4;
            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_mask_layer_enc"),
            });
            self.encode_vello_into_pixel_buf(
                &mut enc,
                pool,
                &mask.scene,
                mw,
                mh,
                vello::peniko::Color::TRANSPARENT,
            )?;
            if mask.feather > 0.5 {
                let blur = [FilterEffect::Blur { radius: mask.feather }];
                self.encode_filters_in_place(&mut enc, pool, mw, mh, m_bytes, &blur);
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

            let mask_accum_buf = pool.mask_accum_buf.as_ref().unwrap();
            let comb_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_mask_combine_bg"),
                layout: &self.pipelines.mask.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: mask_accum_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: pool.pixel_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.param_buf,
                            offset: comb_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.extra_buf,
                            offset: comb_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            });
            {
                let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_mask_combine_pass"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.pipelines.mask.1);
                cpass.set_bind_group(0, &comb_bg, &[]);
                cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            self.queue.submit(Some(enc.finish()));
        }

        // 3. Copy mask_target_buf -> pixel_buf, apply mask_accum_buf, run optional post_filters, composite onto accum_buf
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rona_mask_apply_enc"),
        });
        let target_buf = pool.mask_target_buf.as_ref().unwrap();
        let mask_accum_buf = pool.mask_accum_buf.as_ref().unwrap();
        enc.copy_buffer_to_buffer(target_buf, 0, &pool.pixel_buf, 0, needed);

        let apply_off = SLOT_MASK_APPLY * UNIFORM_STRIDE;
        let apply_params: [f32; 4] = [w as f32, h as f32, 2.0, 0.0];
        let apply_extra: [f32; 4] = [0.0; 4];
        self.queue
            .write_buffer(&pool.param_buf, apply_off, bytemuck::cast_slice(&apply_params));
        self.queue
            .write_buffer(&pool.extra_buf, apply_off, bytemuck::cast_slice(&apply_extra));

        let apply_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_mask_apply_bg"),
            layout: &self.pipelines.mask.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: pool.pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: mask_accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: apply_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.extra_buf,
                        offset: apply_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        {
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_mask_apply_pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pipelines.mask.1);
            cpass.set_bind_group(0, &apply_bg, &[]);
            cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }

        if !post_filters.is_empty() {
            self.encode_filters_in_place(&mut enc, pool, w, h, needed, post_filters);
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
