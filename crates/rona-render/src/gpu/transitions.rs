use super::copy_tex;
use super::color::VideoQuadParams;
use super::pool::{upload_nv12_to_yuv_planes, SLOT_AUX_PARAMS, SLOT_TEX_COPY, SLOT_TRANSITION, UNIFORM_STRIDE};
use super::GpuEngine;
use crate::registry::{GpuEffectOp, GpuTransitionOp};
use rona_core::BlendMode;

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
        pool.flush_pending_encoder(&self.queue);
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
        pool.flush_pending_encoder(&self.queue);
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
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);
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
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);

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
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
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
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);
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
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);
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
        op: &GpuTransitionOp,
        progress: f32,
        post_filters: &[GpuEffectOp],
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
            op,
            progress,
            post_filters,
            blend_mode,
            opacity,
        )
    }

    /// Encodes any generic `GpuTransitionOp` (`MultiPassWgsl` or legacy `CustomWgsl`)
    /// from `pool.scratch_a` (clip A) and `pool.scratch_b` (clip B) into `pool.pixel_tex`.
    fn encode_transition_into_pixel_tex(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &mut super::pool::GpuSurfacePool,
        w: u32,
        h: u32,
        op: &GpuTransitionOp,
        progress: f32,
    ) {
        let tr_off = SLOT_TRANSITION * UNIFORM_STRIDE;
        let clamped_progress = progress.clamp(0.0, 1.0);

        match op {
            GpuTransitionOp::MultiPassWgsl {
                passes,
                direction_deg,
                extra: custom_extra,
                asset_textures,
            } => {
                if passes
                    .iter()
                    .any(|sp| sp.format == rona_core::PassTargetFormat::Rgba16Float)
                {
                    pool.ensure_f32_textures(&self.device);
                }
                for tex in asset_textures.values() {
                    pool.ensure_asset_texture(
                        &self.device,
                        &self.queue,
                        tex.cache_key,
                        tex.width,
                        tex.height,
                        &tex.rgba,
                    );
                }
                let mut extra = *custom_extra;
                if extra[0] == 0.0 {
                    extra[0] = *direction_deg;
                }
                self.queue
                    .write_buffer(&pool.extra_buf, tr_off, bytemuck::cast_slice(&extra));

                let mut cur_is_hdr = false;
                let mut hdr_in_a = true;
                let mut src_in_pixel = true;
                let mut executed_any = false;

                for (pass_idx, sp) in passes.iter().enumerate() {
                    let Some(wgsl) = sp.wgsl.as_deref() else {
                        continue;
                    };
                    let default_first = [rona_core::PassInput::TexA, rona_core::PassInput::TexB];
                    let default_next = [rona_core::PassInput::Source];
                    let inputs = if !sp.inputs.is_empty() {
                        sp.inputs.as_slice()
                    } else if pass_idx == 0 {
                        &default_first[..]
                    } else {
                        &default_next[..]
                    };
                    let has_sampler = sp.sampler != rona_core::PassSampler::None;
                    let Ok(pipe) = self.get_or_compile_multipass_pipeline(
                        wgsl,
                        &sp.entry,
                        sp.format,
                        inputs.len(),
                        has_sampler,
                    ) else {
                        break;
                    };
                    let scale = sp.scale.clamp(0.0625, 2.0);
                    let pw = ((w as f32) * scale).round().max(1.0) as u32;
                    let ph = ((h as f32) * scale).round().max(1.0) as u32;
                    let p_params: [f32; 4] = [pw as f32, ph as f32, clamped_progress, pass_idx as f32];
                    self.queue
                        .write_buffer(&pool.param_buf, tr_off, bytemuck::cast_slice(&p_params));

                    let src_view: &wgpu::TextureView = if cur_is_hdr {
                        if hdr_in_a {
                            &pool.f32_tex_a.as_ref().unwrap().view
                        } else {
                            &pool.f32_tex_b.as_ref().unwrap().view
                        }
                    } else if src_in_pixel {
                        &pool.pixel_tex.view
                    } else {
                        &pool.aux_tex.view
                    };

                    let (dst_view, next_is_hdr, next_hdr_in_a, next_src_in_pixel): (
                        &wgpu::TextureView,
                        bool,
                        bool,
                        bool,
                    ) = match sp.format {
                        rona_core::PassTargetFormat::Rgba16Float => {
                            let write_a = !cur_is_hdr || !hdr_in_a;
                            let v = if write_a {
                                &pool.f32_tex_a.as_ref().unwrap().view
                            } else {
                                &pool.f32_tex_b.as_ref().unwrap().view
                            };
                            (v, true, write_a, src_in_pixel)
                        }
                        rona_core::PassTargetFormat::Rgba8Unorm => {
                            let write_pixel = !executed_any || cur_is_hdr || !src_in_pixel;
                            let v = if write_pixel {
                                &pool.pixel_tex.view
                            } else {
                                &pool.aux_tex.view
                            };
                            (v, false, hdr_in_a, write_pixel)
                        }
                    };

                    let mut entries =
                        Vec::with_capacity(3 + inputs.len() + usize::from(has_sampler));
                    entries.push(wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(dst_view),
                    });
                    entries.push(wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.param_buf,
                            offset: tr_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    });
                    entries.push(wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.extra_buf,
                            offset: tr_off,
                            size: std::num::NonZeroU64::new(64),
                        }),
                    });
                    for (inp_i, inp) in inputs.iter().enumerate() {
                        let view = match inp {
                            rona_core::PassInput::Source => src_view,
                            rona_core::PassInput::Original | rona_core::PassInput::TexA => {
                                &pool.scratch_a.view
                            }
                            rona_core::PassInput::TexB => &pool.scratch_b.view,
                            rona_core::PassInput::Asset(key) => asset_textures
                                .get(key)
                                .and_then(|t| pool.get_asset_texture_view(t.cache_key))
                                .unwrap_or(&pool.fallback_asset_tex.view),
                        };
                        entries.push(wgpu::BindGroupEntry {
                            binding: 3 + inp_i as u32,
                            resource: wgpu::BindingResource::TextureView(view),
                        });
                    }
                    if has_sampler {
                        let samp = match sp.sampler {
                            rona_core::PassSampler::Nearest => &self.pipelines.nearest_sampler,
                            _ => &self.pipelines.linear_sampler,
                        };
                        entries.push(wgpu::BindGroupEntry {
                            binding: 3 + inputs.len() as u32,
                            resource: wgpu::BindingResource::Sampler(samp),
                        });
                    }
                    let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("rona_tr_multipass_bg"),
                        layout: &pipe.0,
                        entries: &entries,
                    });
                    {
                        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_tr_multipass_pass"),
                            timestamp_writes: None,
                        });
                        pass.set_pipeline(&pipe.1);
                        pass.set_bind_group(0, &bg, &[]);
                        pass.dispatch_workgroups(pw.div_ceil(8), ph.div_ceil(8), 1);
                    }
                    cur_is_hdr = next_is_hdr;
                    hdr_in_a = next_hdr_in_a;
                    src_in_pixel = next_src_in_pixel;
                    executed_any = true;
                }

                if executed_any && !cur_is_hdr && !src_in_pixel {
                    copy_tex(encoder, &pool.aux_tex.tex, &pool.pixel_tex.tex, w, h);
                } else if !executed_any {
                    let src_fallback = if clamped_progress < 0.5 {
                        &pool.scratch_a.tex
                    } else {
                        &pool.scratch_b.tex
                    };
                    copy_tex(encoder, src_fallback, &pool.pixel_tex.tex, w, h);
                }
            }
            GpuTransitionOp::CustomWgsl {
                wgsl,
                direction_deg,
                extra: custom_extra,
            } => {
                let mut extra = *custom_extra;
                if extra[0] == 0.0 {
                    extra[0] = *direction_deg;
                }
                self.queue
                    .write_buffer(&pool.extra_buf, tr_off, bytemuck::cast_slice(&extra));

                if super::pipelines::is_texture_wgsl(wgsl) {
                    let has_extra = wgsl.contains("@binding(4)");
                    if let Ok(custom_tex) =
                        self.get_or_compile_transition_texture_pipeline(wgsl, has_extra)
                    {
                        let params: [f32; 4] = [
                            clamped_progress,
                            extra[0].to_radians(),
                            extra[1],
                            extra[2],
                        ];
                        self.queue
                            .write_buffer(&pool.param_buf, tr_off, bytemuck::cast_slice(&params));
                        let bg_entries_5 = [
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&pool.scratch_a.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&pool.scratch_b.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(&pool.pixel_tex.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: &pool.param_buf,
                                    offset: tr_off,
                                    size: std::num::NonZeroU64::new(16),
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: &pool.extra_buf,
                                    offset: tr_off,
                                    size: std::num::NonZeroU64::new(64),
                                }),
                            },
                        ];
                        let entries_slice = if has_extra {
                            &bg_entries_5[..]
                        } else {
                            &bg_entries_5[..4]
                        };
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("rona_accum_tr_custom_tex_bg"),
                            layout: &custom_tex.0,
                            entries: entries_slice,
                        });
                        {
                            let mut pass =
                                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                    label: Some("rona_accum_tr_custom_tex_pass"),
                                    timestamp_writes: None,
                                });
                            pass.set_pipeline(&custom_tex.1);
                            pass.set_bind_group(0, &bg, &[]);
                            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
                        }
                        return;
                    }
                } else if wgsl.contains("@binding(3)") {
                    let has_src_a = wgsl.contains("@binding(4)");
                    if let Ok(custom) = self.get_or_compile_pipeline(wgsl, true, true, has_src_a) {
                        pool.ensure_custom_bridge_buffers(&self.device);
                        let params: [f32; 4] = [w as f32, h as f32, 0.0, clamped_progress];
                        self.queue
                            .write_buffer(&pool.param_buf, tr_off, bytemuck::cast_slice(&params));
                        let buf_a = pool.custom_buf_a.as_ref().unwrap();
                        let buf_b = pool.custom_buf_b.as_ref().unwrap();
                        let buf_out = pool.custom_buf_out.as_ref().unwrap();
                        self.encode_tex_to_buf(encoder, pool, &pool.scratch_a.view, buf_a, w, h);
                        self.encode_tex_to_buf(encoder, pool, &pool.scratch_b.view, buf_b, w, h);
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
                            let mut pass =
                                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                    label: Some("rona_accum_tr_custom_pass"),
                                    timestamp_writes: None,
                                });
                            pass.set_pipeline(&custom.1);
                            pass.set_bind_group(0, &bg, &[]);
                            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
                        }
                        self.encode_buf_to_straight_tex(
                            encoder,
                            pool,
                            out_binding_buf,
                            &pool.pixel_tex.view,
                            w,
                            h,
                        );
                        return;
                    }
                }

                // Graceful fallback if custom shader failed validation
                let src_fallback = if clamped_progress < 0.5 {
                    &pool.scratch_a.tex
                } else {
                    &pool.scratch_b.tex
                };
                copy_tex(encoder, src_fallback, &pool.pixel_tex.tex, w, h);
            }
        }
    }

    /// Executes transition compute shader directly from `scratch_a` (clip A) and `scratch_b` (clip B)
    /// in VRAM, applies `post_filters`, and composites into `accum` (zero CPU readback).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_transition_from_vram(
        &self,
        width: u32,
        height: u32,
        op: &GpuTransitionOp,
        progress: f32,
        post_filters: &[GpuEffectOp],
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
        pool.flush_pending_encoder(&self.queue);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_tr_enc"),
            });

        self.encode_transition_into_pixel_tex(&mut encoder, pool, w, h, op, progress);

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

    /// Executes an NV12 + NV12 transition in ONE single `CommandEncoder` / `queue.submit()`
    /// for ANY `GpuTransitionOp` (`base:*` or external `vendor:*`) using 2-plane YUV textures.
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
        op: &GpuTransitionOp,
        progress: f32,
        post_filters: &[GpuEffectOp],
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
        pool.flush_pending_encoder(&self.queue);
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
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        {
            let bg_b = pool.bg_yuv_b_to_scratch_b.as_ref().unwrap();
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_tr_yuv_b_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.video_quad_yuv.1);
            pass.set_bind_group(0, bg_b, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.encode_transition_into_pixel_tex(&mut encoder, pool, w, h, op, progress);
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
