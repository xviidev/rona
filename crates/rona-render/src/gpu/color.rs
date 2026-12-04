use super::copy_tex;
use super::pool::{upload_nv12_to_yuv_planes, SLOT_AUX_PARAMS, UNIFORM_STRIDE};
use super::GpuEngine;
use rona_core::{BlendMode, FilterEffect};

/// Parameters for 100% GPU Video Quad rendering (`video_quad.wgsl`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct VideoQuadParams {
    pub(crate) inv_a: f32,
    pub(crate) inv_b: f32,
    pub(crate) inv_c: f32,
    pub(crate) inv_d: f32,
    pub(crate) inv_e: f32,
    pub(crate) inv_f: f32,
    pub(crate) lbw: f32,
    pub(crate) lbh: f32,
    pub(crate) crop: [f32; 4],
    pub(crate) radii: [f32; 4],
}

impl VideoQuadParams {
    pub(crate) fn to_uniform_words(&self, out_w: u32, out_h: u32, src_w: u32, src_h: u32) -> [f32; 20] {
        [
            out_w as f32,
            out_h as f32,
            src_w.max(1) as f32,
            src_h.max(1) as f32,
            self.inv_a,
            self.inv_c,
            self.inv_e,
            self.lbw,
            self.inv_b,
            self.inv_d,
            self.inv_f,
            self.lbh,
            self.crop[0],
            self.crop[1],
            self.crop[2],
            self.crop[3],
            self.radii[0],
            self.radii[1],
            self.radii[2],
            self.radii[3],
        ]
    }

    pub(crate) fn identity_fullframe(w: u32, h: u32) -> Self {
        let wf = w.max(1) as f32;
        let hf = h.max(1) as f32;
        Self {
            inv_a: 1.0,
            inv_b: 0.0,
            inv_c: 0.0,
            inv_d: 1.0,
            inv_e: -0.5 * wf,
            inv_f: -0.5 * hf,
            lbw: wf,
            lbh: hf,
            crop: [0.0, 1.0, 0.0, 1.0],
            radii: [0.0; 4],
        }
    }

    pub(crate) fn to_yuv_uniform_words(
        &self,
        out_w: u32,
        out_h: u32,
        src_w: u32,
        src_h: u32,
        bt709: bool,
        tv_range: bool,
    ) -> [f32; 24] {
        let base = self.to_uniform_words(out_w, out_h, src_w, src_h);
        let mut out = [0.0_f32; 24];
        out[..20].copy_from_slice(&base);
        out[20] = if bt709 { 1.0 } else { 0.0 };
        out[21] = if tv_range { 1.0 } else { 0.0 };
        out
    }
}

impl GpuEngine {
    /// Uploads a straight-RGBA8 frame directly into `accum` texture (base-video fast path, zero Vello).
    pub(crate) fn gpu_accum_upload_rgba(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as usize) * (h as usize) * 4;
        if rgba.len() < needed {
            return Err("RGBA upload buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.accum_is_opaque = false;
        self.queue.write_texture(
            pool.current_accum().tex.as_image_copy(),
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

    /// Uploads an NV12 frame and converts it to straight-RGBA8 directly into `accum` texture on GPU.
    pub(crate) fn gpu_accum_upload_nv12(
        &self,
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
            return Err("NV12 upload buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.accum_is_opaque = true;

        let padded_len = ((nv12_bytes + 3) & !3) as usize;
        if nv12.len() >= padded_len {
            self.queue.write_buffer(&pool.nv12_in_buf, 0, &nv12[..padded_len]);
        } else {
            let mut padded = vec![0u8; padded_len];
            padded[..nv12_bytes as usize].copy_from_slice(&nv12[..nv12_bytes as usize]);
            self.queue.write_buffer(&pool.nv12_in_buf, 0, &padded);
        }

        let u_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let params: [f32; 4] = [
            w as f32,
            h as f32,
            if bt709 { 1.0 } else { 0.0 },
            if tv_range { 1.0 } else { 0.0 },
        ];
        self.queue
            .write_buffer(&pool.param_buf, u_off, bytemuck::cast_slice(&params));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_nv12_to_rgba_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_to_rgba_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
            pass.set_bind_group(0, pool.bg_nv12_to_accum(), &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Uploads a straight-RGBA8 video frame to `pixel_tex`, runs `filters` in-place in VRAM,
    /// and composites directly onto `accum` in a single `CommandEncoder` (zero CPU readback).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_upload_filtered_rgba(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
        filters: &[FilterEffect],
        replace_accum: bool,
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as usize) * (h as usize) * 4;
        if rgba.len() < needed {
            return Err("Filtered RGBA upload buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        self.queue.write_texture(
            pool.pixel_tex.tex.as_image_copy(),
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

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_upload_filtered_enc"),
            });
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, w, h, filters);
        }
        if replace_accum && blend_mode == BlendMode::Normal && opacity >= 0.996 {
            copy_tex(&mut encoder, &pool.pixel_tex.tex, &pool.current_accum().tex, w, h);
            pool.accum_is_opaque = false;
        } else {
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

    /// Uploads an NV12 video frame directly into `pixel_tex`, runs GPU `filters` in-place,
    /// and replaces or composites onto `accum` (0 CPU RGBA decode, 0 Vello).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_upload_filtered_nv12(
        &self,
        nv12: &[u8],
        width: u32,
        height: u32,
        bt709: bool,
        tv_range: bool,
        filters: &[FilterEffect],
        replace_accum: bool,
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(2);
        let h = height.max(2);
        let nv12_bytes = (w as u64) * (h as u64) * 3 / 2;
        if (nv12.len() as u64) < nv12_bytes {
            return Err("Filtered NV12 upload buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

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

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_upload_filtered_nv12_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_to_pixel_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
            pass.set_bind_group(0, &pool.bg_nv12_to_pixel, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, w, h, filters);
        }
        if replace_accum && blend_mode == BlendMode::Normal && opacity >= 0.996 {
            copy_tex(&mut encoder, &pool.pixel_tex.tex, &pool.current_accum().tex, w, h);
            pool.accum_is_opaque = false;
        } else {
            let was_opaque = pool.accum_is_opaque;
            pool.accum_is_opaque = false;
            self.encode_composite_pixel_over_accum(
                &mut encoder,
                pool,
                w,
                h,
                opacity.clamp(0.0, 1.0),
                Self::blend_mode_to_u32(blend_mode),
                [0.0; 4],
            );
            pool.accum_is_opaque = was_opaque;
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders an NV12 video clip with arbitrary 2D affine transform (PiP/position/scale/rotation/skew/anchor),
    /// crop, rounded corners (SDF), optional filters, opacity, and blend mode 100% on GPU (0 Vello!).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_video_quad_nv12(
        &self,
        nv12: &[u8],
        src_w: u32,
        src_h: u32,
        bt709: bool,
        tv_range: bool,
        out_w: u32,
        out_h: u32,
        quad: VideoQuadParams,
        filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let sw = src_w.max(2);
        let sh = src_h.max(2);
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let nv12_bytes = (sw as u64) * (sh as u64) * 3 / 2;
        if (nv12.len() as u64) < nv12_bytes {
            return Err("VideoQuad NV12 buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(ow.max(sw), oh.max(sh))?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        upload_nv12_to_yuv_planes(
            &self.queue,
            &pool.yuv_y_tex.tex,
            &pool.yuv_uv_tex.tex,
            nv12,
            sw,
            sh,
        );
        let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let vq_words = quad.to_yuv_uniform_words(ow, oh, sw, sh, bt709, tv_range);
        self.queue
            .write_buffer(&pool.extra_buf, aux_off, bytemuck::cast_slice(&vq_words));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_video_quad_yuv_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_video_quad_yuv_fused_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.video_quad_yuv.1);
            pass.set_bind_group(0, &pool.bg_video_quad_yuv_to_pixel, &[]);
            pass.dispatch_workgroups((ow + 7) / 8, (oh + 7) / 8, 1);
        }
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, ow, oh, filters);
        }
        let was_opaque = pool.accum_is_opaque;
        pool.accum_is_opaque = false;
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            ow,
            oh,
            opacity.clamp(0.0, 1.0),
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        pool.accum_is_opaque = was_opaque;
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders a zero-copy GPU `wgpu::TextureView` video clip with arbitrary 2D affine transform,
    /// crop, rounded corners (SDF), optional filters, opacity, and blend mode 100% on GPU (0 Vello!).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_video_quad_texture(
        &self,
        tex_view: &wgpu::TextureView,
        src_w: u32,
        src_h: u32,
        out_w: u32,
        out_h: u32,
        quad: VideoQuadParams,
        filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let sw = src_w.max(1);
        let sh = src_h.max(1);
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let _op = self.lock_op();
        self.ensure_pool(ow, oh)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let vq_words = quad.to_uniform_words(ow, oh, sw, sh);
        self.queue
            .write_buffer(&pool.extra_buf, aux_off, bytemuck::cast_slice(&vq_words));

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_video_quad_ext_tex_bg"),
            layout: &self.pipelines.video_quad.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pool.pixel_tex.view),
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
                        buffer: &pool.extra_buf,
                        offset: aux_off,
                        size: std::num::NonZeroU64::new(80),
                    }),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_video_quad_tex_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_video_quad_tex_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.video_quad.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((ow + 7) / 8, (oh + 7) / 8, 1);
        }
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, ow, oh, filters);
        }
        let was_opaque = pool.accum_is_opaque;
        pool.accum_is_opaque = false;
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            ow,
            oh,
            opacity.clamp(0.0, 1.0),
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        pool.accum_is_opaque = was_opaque;
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }
}
