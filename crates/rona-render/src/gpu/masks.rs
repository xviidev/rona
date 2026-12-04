use super::color::VideoQuadParams;
use super::copy_tex;
use super::pool::{
    SLOT_AUX_PARAMS, SLOT_MASK_APPLY, SLOT_MASK_COMBINE, SLOT_MASK_INIT, UNIFORM_STRIDE,
};
use super::GpuEngine;
use rona_core::{BlendMode, FilterEffect, MaskCombineMode, MaskKind};

/// Analytic SDF mask primitive descriptor (Rect/RoundedRect, Circle, Ellipse, Polygon 3..16 verts).
#[derive(Clone, Debug)]
pub(crate) struct SdfMaskDesc {
    /// 0 = RoundedRect, 1 = Circle, 2 = Ellipse, 3 = Polygon (3..16 verts)
    pub(crate) shape_kind: u32,
    pub(crate) inv_a: f32,
    pub(crate) inv_b: f32,
    pub(crate) inv_c: f32,
    pub(crate) inv_d: f32,
    pub(crate) inv_e: f32,
    pub(crate) inv_f: f32,
    pub(crate) opacity: f32,
    pub(crate) shape_a: [f32; 4],
    pub(crate) shape_b: [f32; 4],
    pub(crate) verts: [[f32; 2]; 16],
    pub(crate) vert_count: u32,
}

impl SdfMaskDesc {
    fn to_uniform_words(&self, w: u32, h: u32, mode_bits: u32, is_inv: bool, feather_px: f32) -> [f32; 52] {
        let mut out = [0.0_f32; 52];
        let packed_flags = (mode_bits & 7)
            | (u32::from(is_inv) << 4)
            | ((self.vert_count.min(16)) << 8);
        // dims_flags
        out[0] = w as f32;
        out[1] = h as f32;
        out[2] = self.shape_kind as f32;
        out[3] = packed_flags as f32;
        // inv_row0: (inv_a, inv_c, inv_e, feather_px)
        out[4] = self.inv_a;
        out[5] = self.inv_c;
        out[6] = self.inv_e;
        out[7] = feather_px.max(0.0);
        // inv_row1: (inv_b, inv_d, inv_f, opacity)
        out[8] = self.inv_b;
        out[9] = self.inv_d;
        out[10] = self.inv_f;
        out[11] = self.opacity.clamp(0.0, 1.0);
        // shape_a & shape_b
        out[12..16].copy_from_slice(&self.shape_a);
        out[16..20].copy_from_slice(&self.shape_b);
        // verts: 8 x vec4<f32> = 32 floats
        for i in 0..16 {
            out[20 + i * 2] = self.verts[i][0];
            out[20 + i * 2 + 1] = self.verts[i][1];
        }
        out
    }
}

/// Mask raster source: either 100% GPU Analytic SDF (0 Vello, 0 blur pass) or Vello fallback.
pub(crate) enum GpuMaskSource {
    Vello {
        scene: vello::Scene,
        width: u32,
        height: u32,
    },
    Sdf(SdfMaskDesc),
}

/// Descriptor for a single GPU-resident mask pass (zero mid-frame CPU readback).
pub(crate) struct GpuMaskLayer {
    pub(crate) source: GpuMaskSource,
    pub(crate) kind: MaskKind,
    pub(crate) mode: MaskCombineMode,
    pub(crate) feather: f32,
}

/// Target content source to be masked in VRAM.
pub(crate) enum GpuMaskTarget<'a> {
    Vello(&'a vello::Scene),
    Nv12FullFrame {
        data: &'a [u8],
        bt709: bool,
        tv_range: bool,
    },
    Nv12VideoQuad {
        data: &'a [u8],
        src_w: u32,
        src_h: u32,
        bt709: bool,
        tv_range: bool,
        quad: VideoQuadParams,
    },
    TextureVideoQuad {
        view: &'a wgpu::TextureView,
        src_w: u32,
        src_h: u32,
        quad: VideoQuadParams,
    },
}

impl GpuEngine {
    /// Renders `target` (direct GPU NV12/Texture video or Vello scene) + `masks` (Analytic SDF or Vello)
    /// + optional `post_filters` 100% GPU-resident on 2D `wgpu::Texture`s using cached `BindGroup`s
    /// and composites the masked result onto `accum` with zero CPU readbacks.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_masked_scene(
        &self,
        target: GpuMaskTarget<'_>,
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
        match &target {
            GpuMaskTarget::Nv12VideoQuad { src_w, src_h, .. }
            | GpuMaskTarget::TextureVideoQuad { src_w, src_h, .. } => {
                max_w = max_w.max((*src_w).max(1));
                max_h = max_h.max((*src_h).max(1));
            }
            _ => {}
        }
        for m in masks {
            if let GpuMaskSource::Vello {
                width: mw,
                height: mh,
                ..
            } = &m.source
            {
                max_w = max_w.max((*mw).max(1));
                max_h = max_h.max((*mh).max(1));
            }
        }
        let _op = self.lock_op();
        self.ensure_pool(max_w, max_h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.ensure_mask_textures(&self.device, &self.pipelines);

        let mut mask_is_a = true;

        // 1. Populate `mask_target_tex` and initialize `mask_accum_a`
        {
            let mut enc = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_mask_target_enc"),
                });
            match target {
                GpuMaskTarget::Nv12FullFrame {
                    data,
                    bt709,
                    tv_range,
                } => {
                    let nv12_bytes = (w as u64) * (h as u64) * 3 / 2;
                    let padded_len = ((nv12_bytes + 3) & !3) as usize;
                    if data.len() >= padded_len {
                        self.queue
                            .write_buffer(&pool.nv12_in_buf, 0, &data[..padded_len]);
                    } else {
                        let mut padded = vec![0u8; padded_len];
                        padded[..nv12_bytes as usize]
                            .copy_from_slice(&data[..nv12_bytes as usize]);
                        self.queue.write_buffer(&pool.nv12_in_buf, 0, &padded);
                    }
                    let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
                    let in_params: [f32; 4] = [
                        w as f32,
                        h as f32,
                        if bt709 { 1.0 } else { 0.0 },
                        if tv_range { 1.0 } else { 0.0 },
                    ];
                    self.queue.write_buffer(
                        &pool.param_buf,
                        aux_off,
                        bytemuck::cast_slice(&in_params),
                    );
                    let bg_n2m = pool.bg_nv12_to_mask_target.as_ref().unwrap();
                    let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_mask_nv12_target_pass"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
                    cpass.set_bind_group(0, bg_n2m, &[]);
                    cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                }
                GpuMaskTarget::Nv12VideoQuad {
                    data,
                    src_w,
                    src_h,
                    bt709,
                    tv_range,
                    quad,
                } => {
                    let sw = src_w.max(2);
                    let sh = src_h.max(2);
                    let nv12_bytes = (sw as u64) * (sh as u64) * 3 / 2;
                    let padded_len = ((nv12_bytes + 3) & !3) as usize;
                    if data.len() >= padded_len {
                        self.queue
                            .write_buffer(&pool.nv12_in_buf, 0, &data[..padded_len]);
                    } else {
                        let mut padded = vec![0u8; padded_len];
                        padded[..nv12_bytes as usize]
                            .copy_from_slice(&data[..nv12_bytes as usize]);
                        self.queue.write_buffer(&pool.nv12_in_buf, 0, &padded);
                    }
                    let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
                    let in_params: [f32; 4] = [
                        sw as f32,
                        sh as f32,
                        if bt709 { 1.0 } else { 0.0 },
                        if tv_range { 1.0 } else { 0.0 },
                    ];
                    self.queue.write_buffer(
                        &pool.param_buf,
                        aux_off,
                        bytemuck::cast_slice(&in_params),
                    );
                    let vq_words = quad.to_uniform_words(w, h, sw, sh);
                    self.queue.write_buffer(
                        &pool.extra_buf,
                        aux_off,
                        bytemuck::cast_slice(&vq_words),
                    );
                    {
                        let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_mask_vq_nv12_to_aux_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
                        cpass.set_bind_group(0, &pool.bg_nv12_to_aux, &[]);
                        cpass.dispatch_workgroups((sw + 7) / 8, (sh + 7) / 8, 1);
                    }
                    {
                        let bg_vq = pool.bg_video_quad_aux_to_mask_target.as_ref().unwrap();
                        let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_mask_vq_target_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(&self.pipelines.video_quad.1);
                        cpass.set_bind_group(0, bg_vq, &[]);
                        cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                    }
                }
                GpuMaskTarget::TextureVideoQuad {
                    view,
                    src_w,
                    src_h,
                    quad,
                } => {
                    let sw = src_w.max(1);
                    let sh = src_h.max(1);
                    let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
                    let vq_words = quad.to_uniform_words(w, h, sw, sh);
                    self.queue.write_buffer(
                        &pool.extra_buf,
                        aux_off,
                        bytemuck::cast_slice(&vq_words),
                    );
                    let mt = pool.mask_target_tex.as_ref().unwrap();
                    let bg_vq = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("rona_mask_vq_ext_tex_bg"),
                        layout: &self.pipelines.video_quad.0,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&mt.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(
                                    &self.pipelines.linear_sampler,
                                ),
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
                    let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_mask_vq_ext_tex_pass"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.video_quad.1);
                    cpass.set_bind_group(0, &bg_vq, &[]);
                    cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                }
                GpuMaskTarget::Vello(scene) => {
                    self.encode_vello_into_pixel_tex(
                        &mut enc,
                        pool,
                        scene,
                        w,
                        h,
                        vello::peniko::Color::TRANSPARENT,
                    )?;
                    let target_tex = pool.mask_target_tex.as_ref().unwrap();
                    copy_tex(&mut enc, &pool.pixel_tex.tex, &target_tex.tex, w, h);
                }
            }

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

            let init_bg = pool.bg_mask_init.as_ref().unwrap();
            {
                let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_mask_init_pass"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.pipelines.mask.1);
                cpass.set_bind_group(0, init_bg, &[]);
                cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }

            // Fast single-submit path when there is exactly 1 Analytic SDF mask:
            // fuse target + mask_init + sdf_mask_combine + mask_apply + post_filters + composite
            // into ONE CommandEncoder (zero Vello, zero Gaussian blur, 1 queue.submit)!
            if masks.len() == 1 {
                if let GpuMaskSource::Sdf(ref sdf) = masks[0].source {
                    let mask = &masks[0];
                    let is_inv = matches!(
                        mask.kind,
                        MaskKind::InvertedAlpha | MaskKind::InvertedLuminance
                    );
                    let mode_bits: u32 = if mask.mode == MaskCombineMode::Subtract { 1 } else { 0 };
                    let sdf_off = SLOT_MASK_COMBINE * UNIFORM_STRIDE;
                    let sdf_words = sdf.to_uniform_words(w, h, mode_bits, is_inv, mask.feather);
                    self.queue.write_buffer(
                        &pool.extra_buf,
                        sdf_off,
                        bytemuck::cast_slice(&sdf_words),
                    );
                    {
                        let sdf_bg = pool.bg_sdf_mask_a2b.as_ref().unwrap();
                        let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_sdf_mask_combine_fused_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(&self.pipelines.sdf_mask.1);
                        cpass.set_bind_group(0, sdf_bg, &[]);
                        cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                    }
                    // mask_is_a flipped to false -> mask_accum_b holds final mask
                    let apply_off = SLOT_MASK_APPLY * UNIFORM_STRIDE;
                    let apply_params: [f32; 4] = [w as f32, h as f32, 2.0, 0.0];
                    let apply_extra: [f32; 4] = [0.0; 4];
                    self.queue.write_buffer(
                        &pool.param_buf,
                        apply_off,
                        bytemuck::cast_slice(&apply_params),
                    );
                    self.queue.write_buffer(
                        &pool.extra_buf,
                        apply_off,
                        bytemuck::cast_slice(&apply_extra),
                    );
                    {
                        let apply_bg = pool.bg_mask_apply_b.as_ref().unwrap();
                        let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_mask_apply_fused_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(&self.pipelines.mask.1);
                        cpass.set_bind_group(0, apply_bg, &[]);
                        cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                    }
                    if !post_filters.is_empty() {
                        self.encode_filters_in_place(&mut enc, pool, w, h, post_filters);
                    }
                    let was_opaque = pool.accum_is_opaque;
                    pool.accum_is_opaque = false;
                    self.encode_composite_pixel_over_accum(
                        &mut enc,
                        pool,
                        w,
                        h,
                        opacity,
                        Self::blend_mode_to_u32(blend_mode),
                        [0.0; 4],
                    );
                    pool.accum_is_opaque = was_opaque;
                    self.queue.submit(Some(enc.finish()));
                    return Ok(());
                }
            }

            self.queue.submit(Some(enc.finish()));
        }

        // 2. Render each mask layer (Analytic SDF or Vello + optional feather blur) and ping-pong combine
        for (idx, mask) in masks.iter().enumerate() {
            let mut enc = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_mask_layer_enc"),
                });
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

            let mut used_vello_feather = false;
            match &mask.source {
                GpuMaskSource::Sdf(sdf) => {
                    let sdf_off = SLOT_MASK_COMBINE * UNIFORM_STRIDE;
                    let sdf_words = sdf.to_uniform_words(w, h, mode_bits, is_inv, mask.feather);
                    self.queue.write_buffer(
                        &pool.extra_buf,
                        sdf_off,
                        bytemuck::cast_slice(&sdf_words),
                    );
                    let sdf_bg = if mask_is_a {
                        pool.bg_sdf_mask_a2b.as_ref().unwrap()
                    } else {
                        pool.bg_sdf_mask_b2a.as_ref().unwrap()
                    };
                    let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_sdf_mask_combine_pass"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.sdf_mask.1);
                    cpass.set_bind_group(0, sdf_bg, &[]);
                    cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                }
                GpuMaskSource::Vello {
                    scene,
                    width: mw_in,
                    height: mh_in,
                } => {
                    let mw = (*mw_in).max(1);
                    let mh = (*mh_in).max(1);
                    let has_feather = mask.feather > 0.5;
                    used_vello_feather = has_feather;
                    self.encode_vello_into_pixel_tex(
                        &mut enc,
                        pool,
                        scene,
                        mw,
                        mh,
                        vello::peniko::Color::TRANSPARENT,
                    )?;
                    if has_feather {
                        let blur = [FilterEffect::Blur {
                            radius: mask.feather,
                        }];
                        self.encode_filters_in_place(&mut enc, pool, mw, mh, &blur);
                    }
                    let is_lum =
                        matches!(mask.kind, MaskKind::Luminance | MaskKind::InvertedLuminance);
                    let flags = mode_bits | (u32::from(is_lum) << 3) | (u32::from(is_inv) << 4);
                    let comb_off = SLOT_MASK_COMBINE * UNIFORM_STRIDE;
                    let comb_params: [f32; 4] = [w as f32, h as f32, 1.0, flags as f32];
                    let comb_extra: [f32; 4] = [mw as f32, mh as f32, 0.0, 0.0];
                    self.queue.write_buffer(
                        &pool.param_buf,
                        comb_off,
                        bytemuck::cast_slice(&comb_params),
                    );
                    self.queue.write_buffer(
                        &pool.extra_buf,
                        comb_off,
                        bytemuck::cast_slice(&comb_extra),
                    );
                    let comb_bg = if mask_is_a {
                        pool.bg_mask_comb_a2b.as_ref().unwrap()
                    } else {
                        pool.bg_mask_comb_b2a.as_ref().unwrap()
                    };
                    let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_mask_combine_pass"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.mask.1);
                    cpass.set_bind_group(0, comb_bg, &[]);
                    cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                }
            }
            mask_is_a = !mask_is_a;

            let can_fuse_final =
                idx + 1 == masks.len() && !(used_vello_feather && !post_filters.is_empty());
            if can_fuse_final {
                let apply_off = SLOT_MASK_APPLY * UNIFORM_STRIDE;
                let apply_params: [f32; 4] = [w as f32, h as f32, 2.0, 0.0];
                let apply_extra: [f32; 4] = [0.0; 4];
                self.queue.write_buffer(
                    &pool.param_buf,
                    apply_off,
                    bytemuck::cast_slice(&apply_params),
                );
                self.queue.write_buffer(
                    &pool.extra_buf,
                    apply_off,
                    bytemuck::cast_slice(&apply_extra),
                );
                {
                    let apply_bg = if mask_is_a {
                        pool.bg_mask_apply_a.as_ref().unwrap()
                    } else {
                        pool.bg_mask_apply_b.as_ref().unwrap()
                    };
                    let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_mask_apply_pass"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.mask.1);
                    cpass.set_bind_group(0, apply_bg, &[]);
                    cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                }
                if !post_filters.is_empty() {
                    self.encode_filters_in_place(&mut enc, pool, w, h, post_filters);
                }
                let was_opaque = pool.accum_is_opaque;
                pool.accum_is_opaque = false;
                self.encode_composite_pixel_over_accum(
                    &mut enc,
                    pool,
                    w,
                    h,
                    opacity,
                    Self::blend_mode_to_u32(blend_mode),
                    [0.0; 4],
                );
                pool.accum_is_opaque = was_opaque;
                self.queue.submit(Some(enc.finish()));
                return Ok(());
            }
            self.queue.submit(Some(enc.finish()));
        }

        // 3. Separate apply + post_filters + composite (when masks is empty or Vello feather + post_filters both active)
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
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
            let apply_bg = if mask_is_a {
                pool.bg_mask_apply_a.as_ref().unwrap()
            } else {
                pool.bg_mask_apply_b.as_ref().unwrap()
            };
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_mask_apply_pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pipelines.mask.1);
            cpass.set_bind_group(0, apply_bg, &[]);
            cpass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }

        if !post_filters.is_empty() {
            self.encode_filters_in_place(&mut enc, pool, w, h, post_filters);
        }
        let was_opaque = pool.accum_is_opaque;
        pool.accum_is_opaque = false;
        self.encode_composite_pixel_over_accum(
            &mut enc,
            pool,
            w,
            h,
            opacity,
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        pool.accum_is_opaque = was_opaque;
        self.queue.submit(Some(enc.finish()));
        Ok(())
    }
}
