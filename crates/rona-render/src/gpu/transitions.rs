use super::pool::{SLOT_CUSTOM_TR, SLOT_TRANSITION, UNIFORM_STRIDE};
use super::GpuEngine;
use rona_core::{BlendMode, FilterEffect, TransitionKind};

impl GpuEngine {
    /// Saves `accum_buf` into `tr_save_buf` in VRAM before rendering transition clips A/B.
    pub(crate) fn gpu_accum_save_for_transition(&self, width: u32, height: u32) -> Result<(), String> {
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
        pool.ensure_tr_save_buf(&self.device);
        let save_buf = pool.tr_save_buf.as_ref().unwrap();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_save_accum_enc"),
            });
        encoder.copy_buffer_to_buffer(&pool.accum_buf, 0, save_buf, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Restores `accum_buf` from `tr_save_buf` in VRAM after rendering transition clips A/B.
    pub(crate) fn gpu_accum_restore_after_transition(&self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let save_buf = pool.tr_save_buf.as_ref().ok_or("tr_save_buf missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_restore_accum_enc"),
            });
        encoder.copy_buffer_to_buffer(save_buf, 0, &pool.accum_buf, 0, needed);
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
        let needed = (w as u64) * (h as u64) * 4;
        if rgba.len() < needed as usize {
            return Err("Transition slot RGBA buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let dst = if is_a { &pool.scratch_a } else { &pool.scratch_b };
        self.queue.write_buffer(dst, 0, &rgba[..needed as usize]);
        Ok(())
    }

    /// Copies current `accum_buf` into `scratch_a` (is_a=true) or `scratch_b` (is_a=false) in VRAM.
    pub(crate) fn gpu_transition_capture_accum_to_slot(
        &self,
        is_a: bool,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let dst = if is_a { &pool.scratch_a } else { &pool.scratch_b };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_capture_accum_enc"),
            });
        encoder.copy_buffer_to_buffer(&pool.accum_buf, 0, dst, 0, needed);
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
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let dst = if is_a { &pool.scratch_a } else { &pool.scratch_b };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_render_scene_enc"),
            });
        self.encode_vello_into_pixel_buf(&mut encoder, pool, scene, w, h, base_color)?;
        encoder.copy_buffer_to_buffer(&pool.pixel_buf, 0, dst, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Uploads raw A/B buffers and executes GPU transition directly into `accum_buf`.
    #[allow(clippy::too_many_arguments)]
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
        let needed = (w as u64) * (h as u64) * 4;
        if buf_a.len() < needed as usize || buf_b.len() < needed as usize {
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
    /// in VRAM, applies `post_filters`, and composites into `accum_buf` (zero CPU readback).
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
        let needed = (w as u64) * (h as u64) * 4;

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
        self.ensure_pool(needed)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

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

        let (bgl, pipe, has_src_a): (&wgpu::BindGroupLayout, &wgpu::ComputePipeline, bool) =
            if let Some((has_a, ref custom)) = custom_pipe_opt {
                (&custom.0, &custom.1, has_a)
            } else {
                (&self.pipelines.transition.0, &self.pipelines.transition.1, true)
            };

        let bg_entries_5 = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: pool.pixel_buf.as_entire_binding(),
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
                resource: pool.scratch_b.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: pool.scratch_a.as_entire_binding(),
            },
        ];
        let owned_bg = if std::ptr::eq(bgl, &self.pipelines.transition.0) && has_src_a {
            None
        } else {
            let entries_slice: &[wgpu::BindGroupEntry<'_>] = if has_src_a {
                &bg_entries_5
            } else {
                &bg_entries_5[..4]
            };
            Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_accum_tr_bg"),
                layout: bgl,
                entries: entries_slice,
            }))
        };
        let bg: &wgpu::BindGroup = owned_bg.as_ref().unwrap_or(&pool.bg_transition);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_tr_enc"),
            });
        if !has_src_a {
            encoder.copy_buffer_to_buffer(&pool.scratch_a, 0, &pool.pixel_buf, 0, needed);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_accum_tr_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }

        if let Some((has_extra, custom_pipe)) = custom_1buf {
            let c_off = SLOT_CUSTOM_TR * UNIFORM_STRIDE;
            let c_params: [f32; 4] = [w as f32, h as f32, 0.0, progress.clamp(0.0, 1.0)];
            self.queue
                .write_buffer(&pool.param_buf, c_off, bytemuck::cast_slice(&c_params));
            let mut bg_entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: pool.pixel_buf.as_entire_binding(),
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
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_accum_tr_custom_1buf_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&custom_pipe.1);
            pass.set_bind_group(0, &c_bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }

        if !post_filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, w, h, needed, post_filters);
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
}
