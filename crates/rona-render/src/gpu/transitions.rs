use super::copy_tex;
use super::color::VideoQuadParams;
use super::pool::{upload_nv12_to_yuv_planes, SLOT_AUX_PARAMS, SLOT_CUSTOM_TR, SLOT_TEX_COPY, SLOT_TRANSITION, UNIFORM_STRIDE};
use super::GpuEngine;
use rona_core::{BlendMode, FilterEffect, TransitionKind};

impl GpuEngine {
    /// Saves `accum` into `tr_save_tex` in VRAM before rendering transition clips A/B.
    pub(crate) fn gpu_accum_save_for_transition(&self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.ensure_tr_save_tex(&self.device);
        pool.tr_save_is_opaque = pool.accum_is_opaque;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_save_accum_enc"),
            });
        copy_tex(
            &mut encoder,
            &pool.current_accum().tex,
            &pool.tr_save_tex.as_ref().unwrap().tex,
            w,
            h,
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Restores `accum` from `tr_save_tex` in VRAM after rendering transition clips A/B.
    pub(crate) fn gpu_accum_restore_after_transition(&self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.accum_is_opaque = pool.tr_save_is_opaque;
        let save_tex = pool.tr_save_tex.as_ref().ok_or("tr_save_tex missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_restore_accum_enc"),
            });
        copy_tex(&mut encoder, &save_tex.tex, &pool.current_accum().tex, w, h);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Uploads a raw RGBA8 transition clip directly into `scratch_a` (is_a=true) or `scratch_b` (is_a=false).
    pub(crate) fn gpu_transition_upload_slot_rgba(
        &self,
        is_a: bool,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as usize) * (h as usize) * 4;
        if rgba.len() < needed {
            return Err("Transition slot RGBA buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let dst = if is_a {
            &pool.scratch_a.tex
        } else {
            &pool.scratch_b.tex
        };
        self.queue.write_texture(
            dst.as_image_copy(),
            &rgba[..needed],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    /// Uploads a raw NV12 transition clip directly into `scratch_a` (is_a=true) or `scratch_b` (is_a=false)
    /// via GPU `nv12_to_rgba` (2.67x less pipe/PCIe traffic than RGBA).
    pub(crate) fn gpu_transition_upload_slot_nv12(
        &self,
        is_a: bool,
        nv12: &[u8],
        width: u32,
        height: u32,
        bt709: bool,
        tv_range: bool,
    ) -> Result<(), String> {
        let w = width.max(2);
        let h = height.max(2);
        let nv12_bytes = (w as u64) * (h as u64) * 3 / 2;
        if (nv12.len() as u64) < nv12_bytes {
            return Err("Transition slot NV12 buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;

        let padded_len = ((nv12_bytes + 3) & !3) as usize;
        if nv12.len() >= padded_len {
            self.queue
                .write_buffer(&pool.nv12_in_buf, 0, &nv12[..padded_len]);
        } else {
            let mut padded = vec![0u8; padded_len];
            padded[..nv12_bytes as usize].copy_from_slice(&nv12[..nv12_bytes as usize]);
            self.queue.write_buffer(&pool.nv12_in_buf, 0, &padded);
        }

        let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let params: [f32; 4] = [
            w as f32,
            h as f32,
            if bt709 { 1.0 } else { 0.0 },
            if tv_range { 1.0 } else { 0.0 },
        ];
        self.queue
            .write_buffer(&pool.param_buf, aux_off, bytemuck::cast_slice(&params));

        let bg = if is_a {
            &pool.bg_nv12_to_scratch_a
        } else {
            &pool.bg_nv12_to_scratch_b
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_upload_nv12_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_tr_upload_nv12_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Copies current `accum` into `scratch_a` (is_a=true) or `scratch_b` (is_a=false) in VRAM.
    pub(crate) fn gpu_transition_capture_accum_to_slot(
        &self,
        is_a: bool,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let dst = if is_a {
            &pool.scratch_a.tex
        } else {
            &pool.scratch_b.tex
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_capture_accum_enc"),
            });
        copy_tex(&mut encoder, &pool.current_accum().tex, dst, w, h);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders a Vello scene directly into `scratch_a` or `scratch_b` in VRAM (zero CPU readback).
    pub(crate) fn gpu_transition_render_scene_to_slot(
        &self,
        is_a: bool,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: vello::peniko::Color,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let dst = if is_a {
            &pool.scratch_a.tex
        } else {
            &pool.scratch_b.tex
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_render_scene_enc"),
            });
        self.encode_vello_into_pixel_tex(&mut encoder, pool, scene, w, h, base_color)?;
        copy_tex(&mut encoder, &pool.pixel_tex.tex, dst, w, h);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Uploads raw A/B buffers and executes GPU transition directly into `accum`.
    #[allow(dead_code, clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_transition(
        &self,
        buf_a: &[u8],
        buf_b: &[u8],
        width: u32,
        height: u32,
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        custom_wgsl: Option<&str>,
        post_filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as usize) * (h as usize) * 4;
        if buf_a.len() < needed || buf_b.len() < needed {
            return Err("Transition buffer too small".to_string());
        }
        self.gpu_transition_upload_slot_rgba(true, buf_a, w, h)?;
        self.gpu_transition_upload_slot_rgba(false, buf_b, w, h)?;
        self.gpu_accum_composite_transition_from_vram(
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

    /// Executes transition compute shader directly from `scratch_a` (clip A) and `scratch_b` (clip B)
    /// in VRAM, applies `post_filters`, and composites into `accum` (zero CPU readback).
    /// Legacy `CustomWgsl` transitions run seamlessly via the `texture <-> buffer` compatibility bridge.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_transition_from_vram(
        &self,
        width: u32,
        height: u32,
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        custom_wgsl: Option<&str>,
        post_filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);

        let custom_direct = kind == TransitionKind::CustomWgsl
            && custom_wgsl.is_some_and(|s| s.contains("@binding(3)"));
        let custom_pipe_opt = if custom_direct {
            let wgsl = custom_wgsl.unwrap();
            let has_src_a = wgsl.contains("@binding(4)");
            Some((
                has_src_a,
                self.get_or_compile_pipeline(wgsl, true, true, has_src_a),
            ))
        } else {
            None
        };
        let custom_1buf = if kind == TransitionKind::CustomWgsl && !custom_direct {
            custom_wgsl.filter(|s| !s.trim().is_empty()).map(|custom_src| {
                let has_extra = custom_src.contains("@binding(2)");
                (
                    has_extra,
                    self.get_or_compile_pipeline(custom_src, has_extra, false, false),
                )
            })
        } else {
            None
        };

        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        if custom_pipe_opt.is_some() || custom_1buf.is_some() {
            pool.ensure_custom_bridge_buffers(&self.device);
        }

        let tr_off = SLOT_TRANSITION * UNIFORM_STRIDE;
        let kind_id: f32 = match kind {
            TransitionKind::Crossfade | TransitionKind::Blur | TransitionKind::CustomWgsl => 0.0,
            TransitionKind::DipToBlack => 1.0,
            TransitionKind::DipToWhite => 2.0,
            TransitionKind::Wipe => 3.0,
            TransitionKind::Slide => 4.0,
            TransitionKind::Push => 5.0,
            TransitionKind::ZoomIn => 6.0,
            TransitionKind::ZoomOut => 7.0,
            TransitionKind::Glitch => 8.0,
        };
        let params: [f32; 4] = [w as f32, h as f32, kind_id, progress.clamp(0.0, 1.0)];
        let mut extra = [0.0_f32; 16];
        extra[0] = direction_deg;
        self.queue
            .write_buffer(&pool.param_buf, tr_off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&pool.extra_buf, tr_off, bytemuck::cast_slice(&extra));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_tr_enc"),
            });

        if let Some((has_src_a, custom)) = custom_pipe_opt {
            // Custom WGSL transition via texture <-> buffer bridge
            let buf_a = pool.custom_buf_a.as_ref().unwrap();
            let buf_b = pool.custom_buf_b.as_ref().unwrap();
            let buf_out = pool.custom_buf_out.as_ref().unwrap();
            self.encode_tex_to_buf(&mut encoder, pool, &pool.scratch_a.view, buf_a, w, h);
            self.encode_tex_to_buf(&mut encoder, pool, &pool.scratch_b.view, buf_b, w, h);
            let out_binding_buf = if has_src_a { buf_out } else { buf_a };
            let bg_entries_5 = [
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: out_binding_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: tr_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.extra_buf,
                        offset: tr_off,
                        size: std::num::NonZeroU64::new(64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: buf_b.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: buf_a.as_entire_binding(),
                },
            ];
            let entries_slice = if has_src_a {
                &bg_entries_5[..]
            } else {
                &bg_entries_5[..4]
            };
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_accum_tr_custom_bg"),
                layout: &custom.0,
                entries: entries_slice,
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_accum_tr_custom_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&custom.1);
                pass.set_bind_group(0, &bg, &[]);
                pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            self.encode_buf_to_straight_tex(
                &mut encoder,
                pool,
                out_binding_buf,
                &pool.pixel_tex.view,
                w,
                h,
            );
        } else {
            // Native 2D wgpu::Texture transition shader
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_accum_tr_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.transition.1);
            pass.set_bind_group(0, &pool.bg_transition, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }

        if let Some((has_extra, custom_pipe)) = custom_1buf {
            let buf_a = pool.custom_buf_a.as_ref().unwrap();
            self.encode_tex_to_buf(&mut encoder, pool, &pool.pixel_tex.view, buf_a, w, h);
            let c_off = SLOT_CUSTOM_TR * UNIFORM_STRIDE;
            let c_params: [f32; 4] = [w as f32, h as f32, 0.0, progress.clamp(0.0, 1.0)];
            self.queue
                .write_buffer(&pool.param_buf, c_off, bytemuck::cast_slice(&c_params));
            let mut bg_entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buf_a.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: c_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ];
            if has_extra {
                bg_entries.push(wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.extra_buf,
                        offset: tr_off,
                        size: std::num::NonZeroU64::new(64),
                    }),
                });
            }
            let c_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_accum_tr_custom_1buf_bg"),
                layout: &custom_pipe.0,
                entries: &bg_entries,
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_accum_tr_custom_1buf_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&custom_pipe.1);
                pass.set_bind_group(0, &c_bg, &[]);
                pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            self.encode_buf_to_straight_tex(&mut encoder, pool, buf_a, &pool.pixel_tex.view, w, h);
        }

        if !post_filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, w, h, post_filters);
        }
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            w,
            h,
            opacity,
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Executes a built-in NV12 + NV12 transition in ONE single `CommandEncoder` / `queue.submit()`
    /// using 2-plane YUV textures (`R8Unorm` + `Rg8Unorm`) for both clip A and clip B
    /// (cuts transition submits from 3 -> 1 and eliminates `nv12_in_buf` staging copies).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_transition_nv12_batched(
        &self,
        nv12_a: &[u8],
        bt709_a: bool,
        tv_a: bool,
        nv12_b: &[u8],
        bt709_b: bool,
        tv_b: bool,
        width: u32,
        height: u32,
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        post_filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(2);
        let h = height.max(2);
        let needed = (w as usize) * (h as usize) * 3 / 2;
        if nv12_a.len() < needed || nv12_b.len() < needed {
            return Err("Batched NV12 transition buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.ensure_yuv_b_textures(&self.device, &self.pipelines);

        upload_nv12_to_yuv_planes(&self.queue, &pool.yuv_y_tex.tex, &pool.yuv_uv_tex.tex, nv12_a, w, h);
        {
            let yb = pool.yuv_b_y_tex.as_ref().unwrap();
            let uvb = pool.yuv_b_uv_tex.as_ref().unwrap();
            upload_nv12_to_yuv_planes(&self.queue, &yb.tex, &uvb.tex, nv12_b, w, h);
        }

        let id_quad = VideoQuadParams::identity_fullframe(w, h);
        let words_a = id_quad.to_yuv_uniform_words(w, h, w, h, bt709_a, tv_a);
        let words_b = id_quad.to_yuv_uniform_words(w, h, w, h, bt709_b, tv_b);
        self.queue.write_buffer(
            &pool.extra_buf,
            SLOT_TEX_COPY * UNIFORM_STRIDE,
            bytemuck::cast_slice(&words_a),
        );
        self.queue.write_buffer(
            &pool.extra_buf,
            SLOT_AUX_PARAMS * UNIFORM_STRIDE,
            bytemuck::cast_slice(&words_b),
        );

        let tr_off = SLOT_TRANSITION * UNIFORM_STRIDE;
        let kind_id: f32 = match kind {
            TransitionKind::Crossfade | TransitionKind::Blur | TransitionKind::CustomWgsl => 0.0,
            TransitionKind::DipToBlack => 1.0,
            TransitionKind::DipToWhite => 2.0,
            TransitionKind::Wipe => 3.0,
            TransitionKind::Slide => 4.0,
            TransitionKind::Push => 5.0,
            TransitionKind::ZoomIn => 6.0,
            TransitionKind::ZoomOut => 7.0,
            TransitionKind::Glitch => 8.0,
        };
        let params: [f32; 4] = [w as f32, h as f32, kind_id, progress.clamp(0.0, 1.0)];
        let mut extra = [0.0_f32; 16];
        extra[0] = direction_deg;
        self.queue
            .write_buffer(&pool.param_buf, tr_off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&pool.extra_buf, tr_off, bytemuck::cast_slice(&extra));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_nv12_batched_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_tr_yuv_a_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.video_quad_yuv.1);
            pass.set_bind_group(0, &pool.bg_yuv_a_to_scratch_a, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        {
            let bg_b = pool.bg_yuv_b_to_scratch_b.as_ref().unwrap();
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_tr_yuv_b_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.video_quad_yuv.1);
            pass.set_bind_group(0, bg_b, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_tr_batched_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.transition.1);
            pass.set_bind_group(0, &pool.bg_transition, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        if !post_filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, w, h, post_filters);
        }
        let was_opaque = pool.accum_is_opaque;
        pool.accum_is_opaque = false;
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            w,
            h,
            opacity,
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        pool.accum_is_opaque = was_opaque;
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }
}
