//! GPU-resident frame accumulator operations (begin, Vello scene compositing, adjustment effects).

use super::pool::{SLOT_COMPOSITE, UNIFORM_STRIDE};
use super::{copy_tex, GpuEngine};
use crate::registry::GpuEffectOp;
use rona_core::BlendMode;

impl GpuEngine {
    /// Mengembalikan `true` jika tekstur `accum` saat ini berstatus opaque (`dst.a == 1.0`).
    /// Digunakan `GpuGlyphAtlas` karena hardware `ALPHA_BLENDING` hanya akurat 1:1 terhadap
    /// format straight-alpha ketika target `accum` bersifat opaque.
    pub(crate) fn is_accum_opaque(&self) -> bool {
        self.pool
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|p| p.accum_is_opaque))
            .unwrap_or(false)
    }

    /// Samples a zero-copy GPU `wgpu::TextureView` (e.g. Android `MediaCodec` `AHardwareBuffer` or desktop HW surface)
    /// directly into `accum` using hardware bilinear filtering + `MediaFit` aspect handling (0 CPU byte copies!).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_upload_texture(
        &self,
        tex_view: &wgpu::TextureView,
        src_w: u32,
        src_h: u32,
        out_w: u32,
        out_h: u32,
        fit: rona_core::MediaFit,
    ) -> Result<(), String> {
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let _op = self.lock_op();
        self.ensure_pool(ow, oh)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.accum_is_opaque = true;

        let fit_u = match fit {
            rona_core::MediaFit::Contain => 0.0_f32,
            rona_core::MediaFit::Cover => 1.0_f32,
            rona_core::MediaFit::Fill => 2.0_f32,
            rona_core::MediaFit::None => 3.0_f32,
        };
        let off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let params: [f32; 4] = [ow as f32, oh as f32, src_w.max(1) as f32, src_h.max(1) as f32];
        let extra: [f32; 4] = [fit_u, 0.0, 0.0, 0.0];
        self.queue
            .write_buffer(&pool.param_buf, off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&pool.extra_buf, off, bytemuck::cast_slice(&extra));

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_tex_sample_to_accum_bg"),
            layout: &self.pipelines.tex_sample_to_accum.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pool.current_accum().view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.extra_buf,
                        offset: off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tex_sample_to_accum_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_tex_sample_to_accum_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.tex_sample_to_accum.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(ow.div_ceil(8), oh.div_ceil(8), 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    pub(crate) fn gpu_accum_begin(
        &self,
        width: u32,
        height: u32,
        base_color_rgba: [u8; 4],
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_begin_enc"),
            });
        let clear = [
            base_color_rgba[0] as f32 / 255.0,
            base_color_rgba[1] as f32 / 255.0,
            base_color_rgba[2] as f32 / 255.0,
            base_color_rgba[3] as f32 / 255.0,
        ];
        self.encode_composite_pixel_over_accum(&mut encoder, pool, w, h, 1.0, 99, clear);
        pool.accum_is_opaque = base_color_rgba[3] == 255;
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders `scene` + optional `filters` and composites onto `accum` in 1 `CommandEncoder` (zero readback).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_vello_scene(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        filters: &[GpuEffectOp],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_vello_enc"),
            });
        if filters.is_empty() {
            // Direct 1-pass Vello wgpu::Texture + accum_in -> accum_out composite (skips tex_to_straight + pixel_tex!)
            let mut targets = self
                .vello_targets
                .lock()
                .map_err(|_| "Vello target pool lock poisoned".to_string())?;
            let view = targets.get_or_create(&self.device, w, h);
            {
                let mut renderer = self
                    .vello_renderer
                    .lock()
                    .map_err(|_| "Vello renderer lock poisoned".to_string())?;
                renderer
                    .render_to_texture(
                        &self.device,
                        &self.queue,
                        scene,
                        view,
                        &vello::RenderParams {
                            base_color: vello::peniko::Color::TRANSPARENT,
                            width: w,
                            height: h,
                            antialiasing_method: vello::AaConfig::Area,
                        },
                    )
                    .map_err(|e| format!("Vello render error: {e:?}"))?;
            }
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            if blend_mode == BlendMode::Normal && pool.accum_is_opaque {
                let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_hw_blend_vello_bg"),
                    layout: &self.pipelines.hw_blend.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &pool.param_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                });
                self.encode_hw_blend_onto_accum(&mut encoder, pool, &bg, opacity, true, 0, 0, w, h);
            } else {
                let params: [f32; 4] = [
                    w as f32,
                    h as f32,
                    opacity.clamp(0.0, 1.0),
                    Self::blend_mode_to_u32(blend_mode) as f32,
                ];
                self.queue
                    .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
                let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_tex_composite_bg"),
                    layout: &self.pipelines.tex_composite.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&pool.next_accum().view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&pool.current_accum().view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &pool.param_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_tex_composite_pass"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.pipelines.tex_composite.1);
                    pass.set_bind_group(0, &bg, &[]);
                    pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
                }
                pool.flip_accum();
            }
        } else {
            self.encode_vello_into_pixel_tex(
                &mut encoder,
                pool,
                scene,
                w,
                h,
                vello::peniko::Color::TRANSPARENT,
            )?;
            self.encode_filters_in_place(&mut encoder, pool, w, h, filters);
            self.encode_composite_pixel_over_accum(
                &mut encoder,
                pool,
                w,
                h,
                opacity,
                Self::blend_mode_to_u32(blend_mode),
                [0.0; 4],
            );
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders a `vello::Scene` + optional `filters` strictly inside a tight bounding box `(roi_x, roi_y, roi_w, roi_h)`
    /// and SrcOver-blits it onto `accum` (mode 97) in 1 CommandEncoder.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_vello_scene_roi(
        &self,
        scene: &vello::Scene,
        out_w: u32,
        out_h: u32,
        roi_x: u32,
        roi_y: u32,
        roi_w: u32,
        roi_h: u32,
        filters: &[GpuEffectOp],
        opacity: f32,
    ) -> Result<(), String> {
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let rw = roi_w.max(1);
        let rh = roi_h.max(1);
        let _op = self.lock_op();
        self.ensure_pool(ow.max(rw), oh.max(rh))?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_vello_roi_enc"),
            });
        self.encode_vello_into_pixel_tex(
            &mut encoder,
            pool,
            scene,
            rw,
            rh,
            vello::peniko::Color::TRANSPARENT,
        )?;
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, rw, rh, filters);
        }
        if pool.accum_is_opaque && filters.is_empty() {
            let clip_w = rw.min(ow.saturating_sub(roi_x));
            let clip_h = rh.min(oh.saturating_sub(roi_y));
            if clip_w > 0 && clip_h > 0 {
                self.encode_hw_blend_onto_accum(
                    &mut encoder,
                    pool,
                    &pool.bg_hw_blend_pixel,
                    opacity,
                    false,
                    roi_x,
                    roi_y,
                    clip_w,
                    clip_h,
                );
            }
        } else {
            // Pre-copy current_accum -> next_accum so untouched pixels outside ROI remain intact
            copy_tex(
                &mut encoder,
                &pool.current_accum().tex,
                &pool.next_accum().tex,
                ow,
                oh,
            );
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            let params: [f32; 4] = [ow as f32, oh as f32, opacity.clamp(0.0, 1.0), 97.0];
            let roi_rect: [f32; 4] = [roi_x as f32, roi_y as f32, rw as f32, rh as f32];
            self.queue
                .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
            self.queue
                .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&roi_rect));
            {
                let bg = pool.bg_comp_pixel_over_accum();
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_composite_roi_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipelines.composite.1);
                pass.set_bind_group(0, bg, &[]);
                pass.dispatch_workgroups(rw.div_ceil(8), rh.div_ceil(8), 1);
            }
            pool.flip_accum();
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Applies Adjustment Layer `filters` directly on `accum` in VRAM (zero readback).
    pub(crate) fn gpu_accum_apply_adjustment(
        &self,
        width: u32,
        height: u32,
        filters: &[GpuEffectOp],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        if filters.is_empty() || opacity <= 0.004 {
            return Ok(());
        }
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_adj_enc"),
            });
        copy_tex(&mut encoder, &pool.current_accum().tex, &pool.pixel_tex.tex, w, h);
        self.encode_filters_in_place(&mut encoder, pool, w, h, filters);
        if opacity >= 0.996 && blend_mode == BlendMode::Normal {
            copy_tex(&mut encoder, &pool.pixel_tex.tex, &pool.current_accum().tex, w, h);
        } else {
            self.encode_composite_pixel_over_accum(
                &mut encoder,
                pool,
                w,
                h,
                opacity.clamp(0.0, 1.0),
                Self::blend_mode_to_u32(blend_mode),
                [0.0; 4],
            );
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

}
