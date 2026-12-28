use super::pool::{DIRTY_EXTRA_AUX, DIRTY_NV12_IN, DIRTY_PARAM_AUX};
use super::pool::{upload_nv12_to_yuv_planes, SLOT_AUX_PARAMS, UNIFORM_STRIDE};
use super::GpuEngine;
use crate::registry::GpuEffectOp;
use rona_core::BlendMode;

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
    pub(crate) fn to_uniform_words(self, out_w: u32, out_h: u32, src_w: u32, src_h: u32) -> [f32; 20] {
        self.to_uniform_words_premul(out_w, out_h, src_w, src_h, false)
    }

    pub(crate) fn to_uniform_words_premul(
        self,
        out_w: u32,
        out_h: u32,
        src_w: u32,
        src_h: u32,
        premul_src: bool,
    ) -> [f32; 20] {
        let sw = src_w.max(1) as f32;
        [
            out_w as f32,
            out_h as f32,
            if premul_src { -sw } else { sw },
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
        self,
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
        pool.flush_pending_encoder(&self.queue);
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
        pool.prepare_batched_slots(&self.queue, DIRTY_PARAM_AUX | DIRTY_NV12_IN);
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

        let mut encoder = pool.take_batched_encoder_or_create(&self.device, "rona_frame_batched_enc");
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_to_rgba_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
            pass.set_bind_group(0, pool.bg_nv12_to_accum(), &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        pool.pending_encoder = Some(encoder);
        pool.pending_dirty_slots |= DIRTY_PARAM_AUX | DIRTY_NV12_IN;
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
        filters: &[GpuEffectOp],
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
        pool.flush_pending_encoder(&self.queue);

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
            pass.dispatch_workgroups(ow.div_ceil(8), oh.div_ceil(8), 1);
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
        filters: &[GpuEffectOp],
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
        pool.flush_pending_encoder(&self.queue);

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
            pass.dispatch_workgroups(ow.div_ceil(8), oh.div_ceil(8), 1);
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

    /// Uploads a static RGBA8 image once into `pool.asset_tex_cache` and renders it via
    /// `video_quad.wgsl` (2D affine, crop, rounded-rect SDF, filters, blend mode) — 0 Vello!
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_cached_rgba_quad(
        &self,
        cache_key: u64,
        rgba: &[u8],
        src_w: u32,
        src_h: u32,
        out_w: u32,
        out_h: u32,
        quad: VideoQuadParams,
        filters: &[GpuEffectOp],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let sw = src_w.max(1);
        let sh = src_h.max(1);
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let needed = (sw as usize) * (sh as usize) * 4;
        if rgba.len() < needed {
            return Err("Cached image RGBA buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(ow, oh)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);

        let needs_upload = match pool.asset_tex_cache.get(&cache_key) {
            Some(surf) => surf.tex.width() != sw || surf.tex.height() != sh,
            None => true,
        };
        if needs_upload {
            if pool.asset_tex_cache.len() >= 64 {
                pool.asset_tex_cache.clear();
            }
            let surf = super::pool::TexSurface::new_sampled_2d(
                &self.device,
                "rona_cached_image_tex",
                sw,
                sh,
                wgpu::TextureFormat::Rgba8Unorm,
            );
            self.queue.write_texture(
                surf.tex.as_image_copy(),
                &rgba[..needed],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(sw * 4),
                    rows_per_image: Some(sh),
                },
                wgpu::Extent3d {
                    width: sw,
                    height: sh,
                    depth_or_array_layers: 1,
                },
            );
            pool.asset_tex_cache.insert(cache_key, surf);
        }
        let tex_view = &pool
            .asset_tex_cache
            .get(&cache_key)
            .ok_or("cached image texture missing")?
            .view;

        let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let vq_words = quad.to_uniform_words(ow, oh, sw, sh);
        self.queue
            .write_buffer(&pool.extra_buf, aux_off, bytemuck::cast_slice(&vq_words));

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_cached_img_quad_bg"),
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
                label: Some("rona_cached_img_quad_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_cached_img_quad_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.video_quad.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(ow.div_ceil(8), oh.div_ceil(8), 1);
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

    /// Checks whether a transform-invariant rasterized layer texture is already resident in VRAM.
    pub(crate) fn has_cached_layer(&self, cache_key: u64, tex_w: u32, tex_h: u32) -> bool {
        let tw = tex_w.max(1);
        let th = tex_h.max(1);
        self.pool
            .lock()
            .ok()
            .and_then(|g| {
                g.as_ref().and_then(|p| {
                    p.layer_tex_cache
                        .get(&cache_key)
                        .map(|e| e.surf.tex.width() == tw && e.surf.tex.height() == th)
                })
            })
            .unwrap_or(false)
    }

    /// Transform-invariant per-node VRAM layer cache:
    /// On cache miss (`scene_if_miss = Some`), rasterizes `scene` once into a premultiplied
    /// `Rgba8Unorm` texture stored in `pool.layer_tex_cache` (LRU, max 64 entries / 64 MiB).
    /// On cache hit (`scene_if_miss = None`), composites directly via `video_quad.wgsl` with
    /// hardware bilinear filtering + unpremultiply + arbitrary 2D affine, blend mode, and opacity.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_cached_layer(
        &self,
        cache_key: u64,
        tex_w: u32,
        tex_h: u32,
        scene_if_miss: Option<&vello::Scene>,
        shadow_blur_if_miss: Option<(&vello::Scene, f32)>,
        out_w: u32,
        out_h: u32,
        quad: VideoQuadParams,
        ndc_corners: [[f32; 2]; 4],
        filters: &[GpuEffectOp],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        const MAX_LAYER_CACHE_ENTRIES: usize = 24;
        const MAX_LAYER_CACHE_BYTES: u64 = 24 * 1024 * 1024;

        let tw = tex_w.max(1);
        let th = tex_h.max(1);
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let _op = self.lock_op();
        self.ensure_pool(ow, oh)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        let needs_raster = match pool.layer_tex_cache.get(&cache_key) {
            Some(entry) => entry.surf.tex.width() != tw || entry.surf.tex.height() != th,
            None => true,
        };
        if needs_raster {
            pool.flush_pending_encoder(&self.queue);
            let scene = scene_if_miss
                .ok_or_else(|| "Cached layer texture missing on hit path".to_string())?;
            let new_bytes = (tw as u64) * (th as u64) * 4;
            if let Some(old) = pool.layer_tex_cache.remove(&cache_key) {
                pool.layer_tex_bytes = pool.layer_tex_bytes.saturating_sub(old.byte_size);
            }
            while pool.layer_tex_cache.len() >= MAX_LAYER_CACHE_ENTRIES
                || (pool.layer_tex_bytes + new_bytes > MAX_LAYER_CACHE_BYTES
                    && !pool.layer_tex_cache.is_empty())
            {
                let lru_key = pool
                    .layer_tex_cache
                    .iter()
                    .min_by_key(|(_, e)| e.last_used)
                    .map(|(&k, _)| k);
                let Some(evict_k) = lru_key else {
                    break;
                };
                if let Some(old) = pool.layer_tex_cache.remove(&evict_k) {
                    pool.layer_tex_bytes = pool.layer_tex_bytes.saturating_sub(old.byte_size);
                }
            }
            let surf = super::pool::TexSurface::new(
                &self.device,
                "rona_cached_layer_tex",
                tw,
                th,
                wgpu::TextureFormat::Rgba8Unorm,
            );
            if let Some((sh_scene, blur_r)) = shadow_blur_if_miss {
                // Pass 1: Render shadow silhouette into Vello target, blur in-place, copy -> aux_tex,
                // and SUBMIT BEFORE rendering foreground `scene` (Vello submits immediately to queue
                // and reuses the shared Vello target texture!).
                let mut enc1 = self
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("rona_cached_layer_shadow_pass1"),
                    });
                self.encode_vello_into_pixel_tex(
                    &mut enc1,
                    pool,
                    sh_scene,
                    tw,
                    th,
                    vello::peniko::Color::TRANSPARENT,
                )?;
                self.encode_filters_in_place(
                    &mut enc1,
                    pool,
                    tw,
                    th,
                    &[GpuEffectOp::blur_op(blur_r)],
                );
                enc1.copy_texture_to_texture(
                    pool.pixel_tex.tex.as_image_copy(),
                    pool.aux_tex.tex.as_image_copy(),
                    wgpu::Extent3d {
                        width: tw,
                        height: th,
                        depth_or_array_layers: 1,
                    },
                );
                self.queue.submit(Some(enc1.finish()));

                // Pass 2: Render crisp foreground into pixel_tex, composite over blurred shadow (aux_tex)
                // into scratch_b (straight alpha), then convert straight -> premultiplied into `surf`
                // so `hw_quad_blend` blends identically to Vello's premultiplied output!
                let mut enc2 = self
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("rona_cached_layer_shadow_pass2"),
                    });
                self.encode_vello_into_pixel_tex(
                    &mut enc2,
                    pool,
                    scene,
                    tw,
                    th,
                    vello::peniko::Color::TRANSPARENT,
                )?;
                let comp_off = super::SLOT_COMPOSITE * UNIFORM_STRIDE;
                let params: [f32; 4] = [tw as f32, th as f32, 1.0, 0.0];
                let clear_col: [f32; 4] = [0.0; 4];
                self.queue
                    .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
                self.queue
                    .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&clear_col));
                let comp_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_cached_layer_shadow_comp_bg"),
                    layout: &self.pipelines.composite.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&pool.scratch_b.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&pool.aux_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&pool.pixel_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &pool.param_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &pool.extra_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                });
                {
                    let mut pass = enc2.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_cached_layer_shadow_comp_pass"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.pipelines.composite.1);
                    pass.set_bind_group(0, &comp_bg, &[]);
                    pass.dispatch_workgroups(tw.div_ceil(8), th.div_ceil(8), 1);
                }
                let s2p_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_cached_layer_s2p_bg"),
                    layout: &self.pipelines.straight_to_premul_tex.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&pool.scratch_b.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&surf.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &pool.param_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                });
                {
                    let mut pass = enc2.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_cached_layer_s2p_pass"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.pipelines.straight_to_premul_tex.1);
                    pass.set_bind_group(0, &s2p_bg, &[]);
                    pass.dispatch_workgroups(tw.div_ceil(8), th.div_ceil(8), 1);
                }
                self.queue.submit(Some(enc2.finish()));
            } else {
                let mut renderer = self
                    .vello_renderer
                    .lock()
                    .map_err(|_| "Vello renderer lock poisoned".to_string())?;
                renderer
                    .render_to_texture(
                        &self.device,
                        &self.queue,
                        scene,
                        &surf.view,
                        &vello::RenderParams {
                            base_color: vello::peniko::Color::TRANSPARENT,
                            width: tw,
                            height: th,
                            antialiasing_method: vello::AaConfig::Msaa16,
                        },
                    )
                    .map_err(|e| format!("Vello cached layer render error: {e:?}"))?;
            }
            let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
            let hw_quad_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_cached_layer_hw_quad_bg"),
                layout: &self.pipelines.hw_quad_blend.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&surf.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.extra_buf,
                            offset: aux_off,
                            size: std::num::NonZeroU64::new(48),
                        }),
                    },
                ],
            });
            pool.layer_tex_clock = pool.layer_tex_clock.wrapping_add(1);
            let tick = pool.layer_tex_clock;
            pool.layer_tex_bytes = pool.layer_tex_bytes.saturating_add(new_bytes);
            pool.layer_tex_cache.insert(
                cache_key,
                super::pool::CachedLayerEntry {
                    surf,
                    hw_quad_bg,
                    last_used: tick,
                    byte_size: new_bytes,
                },
            );
        } else {
            pool.layer_tex_clock = pool.layer_tex_clock.wrapping_add(1);
            let tick = pool.layer_tex_clock;
            if let Some(entry) = pool.layer_tex_cache.get_mut(&cache_key) {
                entry.last_used = tick;
            }
        }

        let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;

        // Fast path: 1 hardware-blended premultiplied affine quad directly onto opaque `accum`
        // (zero pixel_tex write, zero full-canvas compute dispatch, zero accum ping-pong!).
        if filters.is_empty() && blend_mode == BlendMode::Normal && pool.accum_is_opaque {
            pool.prepare_batched_slots(&self.queue, DIRTY_EXTRA_AUX);
            let mut encoder =
                pool.take_batched_encoder_or_create(&self.device, "rona_frame_batched_enc");
            let entry = pool
                .layer_tex_cache
                .get(&cache_key)
                .ok_or("cached layer texture missing")?;
            let uniform_words: [f32; 12] = [
                ndc_corners[0][0],
                ndc_corners[0][1],
                ndc_corners[1][0],
                ndc_corners[1][1],
                ndc_corners[2][0],
                ndc_corners[2][1],
                ndc_corners[3][0],
                ndc_corners[3][1],
                opacity.clamp(0.0, 1.0),
                0.0,
                0.0,
                0.0,
            ];
            self.queue.write_buffer(
                &pool.extra_buf,
                aux_off,
                bytemuck::cast_slice(&uniform_words),
            );
            {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rona_cached_layer_hw_quad_rpass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &pool.current_accum().view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                rpass.set_viewport(0.0, 0.0, ow as f32, oh as f32, 0.0, 1.0);
                rpass.set_pipeline(&self.pipelines.hw_quad_blend.1);
                rpass.set_bind_group(0, &entry.hw_quad_bg, &[]);
                rpass.draw(0..6, 0..1);
            }
            pool.pending_encoder = Some(encoder);
            pool.pending_dirty_slots |= DIRTY_EXTRA_AUX;
            return Ok(());
        }

        pool.flush_pending_encoder(&self.queue);
        let entry = pool
            .layer_tex_cache
            .get(&cache_key)
            .ok_or("cached layer texture missing")?;
        let tex_view = &entry.surf.view;
        let vq_words = quad.to_uniform_words_premul(ow, oh, tw, th, true);
        self.queue
            .write_buffer(&pool.extra_buf, aux_off, bytemuck::cast_slice(&vq_words));

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_cached_layer_quad_bg"),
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
                label: Some("rona_cached_layer_quad_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_cached_layer_quad_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.video_quad.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(ow.div_ceil(8), oh.div_ceil(8), 1);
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
