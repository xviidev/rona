use std::collections::HashMap;

pub(crate) const UNIFORM_STRIDE: u64 = 256;
pub(crate) const MAX_BATCH_PASSES: usize = 64;
pub(crate) const MAX_FILTER_BATCH_PASSES: usize = 56;
pub(crate) const SLOT_MASK_INIT: u64 = 56;
pub(crate) const SLOT_MASK_COMBINE: u64 = 57;
pub(crate) const SLOT_MASK_APPLY: u64 = 58;
pub(crate) const SLOT_TRANSITION: u64 = 59;
pub(crate) const SLOT_CUSTOM_TR: u64 = 60;
pub(crate) const SLOT_COMPOSITE: u64 = 61;
pub(crate) const SLOT_TEX_COPY: u64 = 62;
pub(crate) const SLOT_AUX_PARAMS: u64 = 63;

const VELLO_TARGET_POOL_CAP: usize = 8;

/// Computes the 256-byte aligned `bytes_per_row` required by `copy_texture_to_buffer`.
pub(crate) fn aligned_rgba_bpr(width: u32) -> u32 {
    let raw = width.max(1) * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    ((raw + align - 1) / align) * align
}

pub(crate) struct TexSurface {
    pub(crate) tex: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
}

impl TexSurface {
    pub(crate) fn new(
        device: &wgpu::Device,
        label: &'static str,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | if format == wgpu::TextureFormat::Rgba8Unorm {
                    wgpu::TextureUsages::RENDER_ATTACHMENT
                } else {
                    wgpu::TextureUsages::empty()
                },
            format,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Self { tex, view }
    }

    pub(crate) fn new_sampled_2d(
        device: &wgpu::Device,
        label: &'static str,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            format,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Self { tex, view }
    }
}

/// Uploads packed NV12 bytes directly into 2D `R8Unorm` (Y) and `Rg8Unorm` (UV) textures
/// (zero staging buffer, zero RGBA unpack pass, hardware bilinear chroma upsampling).
pub(crate) fn upload_nv12_to_yuv_planes(
    queue: &wgpu::Queue,
    y_tex: &wgpu::Texture,
    uv_tex: &wgpu::Texture,
    nv12: &[u8],
    sw: u32,
    sh: u32,
) {
    let y_len = (sw as usize) * (sh as usize);
    let uv_w = (sw / 2).max(1);
    let uv_h = (sh / 2).max(1);
    let uv_len = (sw as usize) * (uv_h as usize);
    queue.write_texture(
        y_tex.as_image_copy(),
        &nv12[..y_len],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(sw),
            rows_per_image: Some(sh),
        },
        wgpu::Extent3d {
            width: sw,
            height: sh,
            depth_or_array_layers: 1,
        },
    );
    queue.write_texture(
        uv_tex.as_image_copy(),
        &nv12[y_len..y_len + uv_len],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(sw),
            rows_per_image: Some(uv_h),
        },
        wgpu::Extent3d {
            width: uv_w,
            height: uv_h,
            depth_or_array_layers: 1,
        },
    );
}

/// Reusable 2D `wgpu::Texture` & readback surface pool owned per `RenderContext`.
/// All compositing, filtering, blur (`Rgba16Float`), masking, transitions, and overlay caching
/// operate natively on 2D `wgpu::Texture`s with hardware 2D tile caching and `wgpu::Sampler`.
/// Linear `StorageBuffer`s are retained strictly for packed NV12 I/O and the lazy Custom-WGSL bridge.
pub(crate) struct GpuSurfacePool {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixel_tex: TexSurface,
    pub(crate) aux_tex: TexSurface,
    pub(crate) accum_a: TexSurface,
    pub(crate) accum_b: TexSurface,
    pub(crate) accum_is_a: bool,
    pub(crate) accum_is_opaque: bool,
    pub(crate) tr_save_is_opaque: bool,
    pub(crate) scratch_a: TexSurface,
    pub(crate) scratch_b: TexSurface,
    pub(crate) yuv_y_tex: TexSurface,
    pub(crate) yuv_uv_tex: TexSurface,
    pub(crate) yuv_b_y_tex: Option<TexSurface>,
    pub(crate) yuv_b_uv_tex: Option<TexSurface>,
    pub(crate) tr_save_tex: Option<TexSurface>,
    pub(crate) mask_accum_a: Option<TexSurface>,
    pub(crate) mask_accum_b: Option<TexSurface>,
    pub(crate) mask_target_tex: Option<TexSurface>,
    pub(crate) f32_tex_a: Option<TexSurface>,
    pub(crate) f32_tex_b: Option<TexSurface>,
    pub(crate) overlay_cache_tex: Option<TexSurface>,
    pub(crate) overlay_cache_key: Option<(u64, u32, u32)>,
    pub(crate) static_overlay_tex: Option<TexSurface>,
    pub(crate) static_overlay_key: Option<(u64, u32, u32)>,
    // Packed NV12 linear staging buffers (I/O boundary with video decoders/encoders)
    pub(crate) nv12_in_buf: wgpu::Buffer,
    pub(crate) nv12_out_buf: wgpu::Buffer,
    // Lazy Custom-WGSL compatibility bridge buffers (allocated only when custom WGSL shaders run)
    pub(crate) custom_buf_a: Option<wgpu::Buffer>,
    pub(crate) custom_buf_b: Option<wgpu::Buffer>,
    pub(crate) custom_buf_out: Option<wgpu::Buffer>,
    pub(crate) param_buf: wgpu::Buffer,
    pub(crate) extra_buf: wgpu::Buffer,
    pub(crate) readback: wgpu::Buffer,
    pub(crate) readback_ring: [wgpu::Buffer; 3],
    // Cached per-pool BindGroups (zero per-frame driver allocations)
    pub(crate) bg_comp_a_to_b: wgpu::BindGroup,
    pub(crate) bg_comp_b_to_a: wgpu::BindGroup,
    pub(crate) bg_nv12_from_accum_a: wgpu::BindGroup,
    pub(crate) bg_nv12_from_accum_b: wgpu::BindGroup,
    pub(crate) bg_nv12_from_pixel: wgpu::BindGroup,
    pub(crate) bg_nv12_to_accum_a: wgpu::BindGroup,
    pub(crate) bg_nv12_to_accum_b: wgpu::BindGroup,
    pub(crate) bg_nv12_to_pixel: wgpu::BindGroup,
    #[allow(dead_code)]
    pub(crate) bg_nv12_to_aux: wgpu::BindGroup,
    pub(crate) bg_nv12_to_scratch_a: wgpu::BindGroup,
    pub(crate) bg_nv12_to_scratch_b: wgpu::BindGroup,
    #[allow(dead_code)]
    pub(crate) bg_video_quad_aux_to_pixel: wgpu::BindGroup,
    pub(crate) bg_video_quad_yuv_to_pixel: wgpu::BindGroup,
    pub(crate) bg_yuv_a_to_scratch_a: wgpu::BindGroup,
    pub(crate) bg_yuv_b_to_scratch_b: Option<wgpu::BindGroup>,
    pub(crate) bg_flt_p2a: wgpu::BindGroup,
    pub(crate) bg_flt_a2p: wgpu::BindGroup,
    pub(crate) bg_ck_p2a: wgpu::BindGroup,
    pub(crate) bg_ck_a2p: wgpu::BindGroup,
    pub(crate) bg_lut_p2a: wgpu::BindGroup,
    pub(crate) bg_lut_a2p: wgpu::BindGroup,
    pub(crate) bg_transition: wgpu::BindGroup,
    pub(crate) bg_gauss_p_ab: Option<wgpu::BindGroup>,
    pub(crate) bg_gauss_p_ba: Option<wgpu::BindGroup>,
    pub(crate) bg_gauss_a_ab: Option<wgpu::BindGroup>,
    pub(crate) bg_gauss_a_ba: Option<wgpu::BindGroup>,
    pub(crate) bg_comp_ov_a_to_b: Option<wgpu::BindGroup>,
    pub(crate) bg_comp_ov_b_to_a: Option<wgpu::BindGroup>,
    pub(crate) bg_nv12_overlay: Option<wgpu::BindGroup>,
    pub(crate) bg_hw_blend_pixel: wgpu::BindGroup,
    pub(crate) bg_hw_blend_overlay: Option<wgpu::BindGroup>,
    pub(crate) bg_mask_init: Option<wgpu::BindGroup>,
    pub(crate) bg_mask_comb_a2b: Option<wgpu::BindGroup>,
    pub(crate) bg_mask_comb_b2a: Option<wgpu::BindGroup>,
    pub(crate) bg_mask_apply_a: Option<wgpu::BindGroup>,
    pub(crate) bg_mask_apply_b: Option<wgpu::BindGroup>,
    pub(crate) bg_nv12_to_mask_target: Option<wgpu::BindGroup>,
    pub(crate) bg_sdf_mask_a2b: Option<wgpu::BindGroup>,
    pub(crate) bg_sdf_mask_b2a: Option<wgpu::BindGroup>,
    pub(crate) bg_video_quad_aux_to_mask_target: Option<wgpu::BindGroup>,
    pub(crate) bg_video_quad_yuv_to_mask_target: Option<wgpu::BindGroup>,
    pub(crate) glyph_atlas: Option<super::glyph_atlas::GpuGlyphAtlas>,
}

impl GpuSurfacePool {
    pub(crate) fn allocate(
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
        width: u32,
        height: u32,
    ) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let padded_bpr = aligned_rgba_bpr(w) as u64;
        let readback_capacity = (padded_bpr * (h as u64)).max(256);
        let nv12_capacity = ((((w as u64) * (h as u64) * 3 / 2) + 3) & !3).max(256);

        let storage_usage =
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let make_readback = |label: &'static str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: readback_capacity,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };

        let param_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_param_buf"),
            size: UNIFORM_STRIDE * (MAX_BATCH_PASSES as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let extra_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_extra_buf"),
            size: UNIFORM_STRIDE * (MAX_BATCH_PASSES as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let nv12_in_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_nv12_in_buf"),
            size: nv12_capacity,
            usage: storage_usage,
            mapped_at_creation: false,
        });
        let nv12_out_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_nv12_out_buf"),
            size: nv12_capacity,
            usage: storage_usage,
            mapped_at_creation: false,
        });

        let rgba8 = wgpu::TextureFormat::Rgba8Unorm;
        let pixel_tex = TexSurface::new(device, "rona_pixel_tex", w, h, rgba8);
        let aux_tex = TexSurface::new(device, "rona_aux_tex", w, h, rgba8);
        let accum_a = TexSurface::new(device, "rona_accum_a_tex", w, h, rgba8);
        let accum_b = TexSurface::new(device, "rona_accum_b_tex", w, h, rgba8);
        let scratch_a = TexSurface::new(device, "rona_scratch_a_tex", w, h, rgba8);
        let scratch_b = TexSurface::new(device, "rona_scratch_b_tex", w, h, rgba8);
        let yuv_y_tex = TexSurface::new_sampled_2d(device, "rona_yuv_y_tex", w, h, wgpu::TextureFormat::R8Unorm);
        let yuv_uv_tex = TexSurface::new_sampled_2d(device, "rona_yuv_uv_tex", (w / 2).max(1), (h / 2).max(1), wgpu::TextureFormat::Rg8Unorm);

        let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let make_comp_bg = |dst_out: &wgpu::TextureView,
                            dst_in: &wgpu::TextureView,
                            src: &wgpu::TextureView,
                            label: &'static str| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &pipelines.composite.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(dst_out),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(dst_in),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &param_buf,
                            offset: comp_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &extra_buf,
                            offset: comp_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            })
        };
        let bg_comp_a_to_b =
            make_comp_bg(&accum_b.view, &accum_a.view, &pixel_tex.view, "rona_comp_a2b_bg");
        let bg_comp_b_to_a =
            make_comp_bg(&accum_a.view, &accum_b.view, &pixel_tex.view, "rona_comp_b2a_bg");

        let make_r2n_bg = |src_view: &wgpu::TextureView, label: &'static str| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &pipelines.rgba_to_nv12.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(src_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: nv12_out_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &param_buf,
                            offset: 0,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            })
        };
        let bg_nv12_from_accum_a = make_r2n_bg(&accum_a.view, "rona_r2n_accum_a_bg");
        let bg_nv12_from_accum_b = make_r2n_bg(&accum_b.view, "rona_r2n_accum_b_bg");
        let bg_nv12_from_pixel = make_r2n_bg(&pixel_tex.view, "rona_r2n_pixel_bg");

        let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let make_n2r_bg = |dst_view: &wgpu::TextureView, label: &'static str| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &pipelines.nv12_to_rgba.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: nv12_in_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(dst_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &param_buf,
                            offset: aux_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            })
        };
        let bg_nv12_to_accum_a = make_n2r_bg(&accum_a.view, "rona_n2r_accum_a_bg");
        let bg_nv12_to_accum_b = make_n2r_bg(&accum_b.view, "rona_n2r_accum_b_bg");
        let bg_nv12_to_pixel = make_n2r_bg(&pixel_tex.view, "rona_n2r_pixel_bg");
        let bg_nv12_to_aux = make_n2r_bg(&aux_tex.view, "rona_n2r_aux_bg");
        let bg_nv12_to_scratch_a = make_n2r_bg(&scratch_a.view, "rona_n2r_scratch_a_bg");
        let bg_nv12_to_scratch_b = make_n2r_bg(&scratch_b.view, "rona_n2r_scratch_b_bg");
        let make_vq_yuv_bg = |dst: &wgpu::TextureView,
                              y_v: &wgpu::TextureView,
                              uv_v: &wgpu::TextureView,
                              slot: u64,
                              label: &'static str| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &pipelines.video_quad_yuv.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(dst),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(y_v),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(uv_v),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &extra_buf,
                            offset: slot * UNIFORM_STRIDE,
                            size: std::num::NonZeroU64::new(96),
                        }),
                    },
                ],
            })
        };
        let bg_video_quad_yuv_to_pixel = make_vq_yuv_bg(
            &pixel_tex.view,
            &yuv_y_tex.view,
            &yuv_uv_tex.view,
            SLOT_AUX_PARAMS,
            "rona_vq_yuv_to_pixel_bg",
        );
        let bg_yuv_a_to_scratch_a = make_vq_yuv_bg(
            &scratch_a.view,
            &yuv_y_tex.view,
            &yuv_uv_tex.view,
            SLOT_TEX_COPY,
            "rona_yuv_a_to_scratch_a_bg",
        );
        let bg_video_quad_aux_to_pixel = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_video_quad_aux_to_pixel_bg"),
            layout: &pipelines.video_quad.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pixel_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&aux_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &extra_buf,
                        offset: aux_off,
                        size: std::num::NonZeroU64::new(80),
                    }),
                },
            ],
        });

        let make_4bind_bg = |layout: &wgpu::BindGroupLayout,
                             src: &wgpu::TextureView,
                             dst: &wgpu::TextureView,
                             label: &'static str| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(dst),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &param_buf,
                            offset: 0,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &extra_buf,
                            offset: 0,
                            size: std::num::NonZeroU64::new(64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                ],
            })
        };
        let bg_flt_p2a =
            make_4bind_bg(&pipelines.filters.0, &pixel_tex.view, &aux_tex.view, "rona_flt_p2a_bg");
        let bg_flt_a2p =
            make_4bind_bg(&pipelines.filters.0, &aux_tex.view, &pixel_tex.view, "rona_flt_a2p_bg");
        let bg_ck_p2a =
            make_4bind_bg(&pipelines.chroma_key.0, &pixel_tex.view, &aux_tex.view, "rona_ck_p2a_bg");
        let bg_ck_a2p =
            make_4bind_bg(&pipelines.chroma_key.0, &aux_tex.view, &pixel_tex.view, "rona_ck_a2p_bg");
        let bg_lut_p2a =
            make_4bind_bg(&pipelines.lut3d.0, &pixel_tex.view, &aux_tex.view, "rona_lut_p2a_bg");
        let bg_lut_a2p =
            make_4bind_bg(&pipelines.lut3d.0, &aux_tex.view, &pixel_tex.view, "rona_lut_a2p_bg");

        let tr_off = SLOT_TRANSITION * UNIFORM_STRIDE;
        let bg_transition = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_cached_transition_bg"),
            layout: &pipelines.transition.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pixel_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &param_buf,
                        offset: tr_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &extra_buf,
                        offset: tr_off,
                        size: std::num::NonZeroU64::new(64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&scratch_b.view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&scratch_a.view),
                },
            ],
        });

        let bg_hw_blend_pixel = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_hw_blend_pixel_bg"),
            layout: &pipelines.hw_blend.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pixel_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &param_buf,
                        offset: comp_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });

        Self {
            width: w,
            height: h,
            pixel_tex,
            aux_tex,
            accum_a,
            accum_b,
            accum_is_a: true,
            accum_is_opaque: false,
            tr_save_is_opaque: false,
            scratch_a,
            scratch_b,
            yuv_y_tex,
            yuv_uv_tex,
            yuv_b_y_tex: None,
            yuv_b_uv_tex: None,
            tr_save_tex: None,
            mask_accum_a: None,
            mask_accum_b: None,
            mask_target_tex: None,
            f32_tex_a: None,
            f32_tex_b: None,
            overlay_cache_tex: None,
            overlay_cache_key: None,
            static_overlay_tex: None,
            static_overlay_key: None,
            nv12_in_buf,
            nv12_out_buf,
            custom_buf_a: None,
            custom_buf_b: None,
            custom_buf_out: None,
            param_buf,
            extra_buf,
            readback: make_readback("rona_readback"),
            readback_ring: [
                make_readback("rona_rb_ring_0"),
                make_readback("rona_rb_ring_1"),
                make_readback("rona_rb_ring_2"),
            ],
            bg_comp_a_to_b,
            bg_comp_b_to_a,
            bg_nv12_from_accum_a,
            bg_nv12_from_accum_b,
            bg_nv12_from_pixel,
            bg_nv12_to_accum_a,
            bg_nv12_to_accum_b,
            bg_nv12_to_pixel,
            bg_nv12_to_aux,
            bg_nv12_to_scratch_a,
            bg_nv12_to_scratch_b,
            bg_video_quad_aux_to_pixel,
            bg_video_quad_yuv_to_pixel,
            bg_yuv_a_to_scratch_a,
            bg_yuv_b_to_scratch_b: None,
            bg_flt_p2a,
            bg_flt_a2p,
            bg_ck_p2a,
            bg_ck_a2p,
            bg_lut_p2a,
            bg_lut_a2p,
            bg_transition,
            bg_gauss_p_ab: None,
            bg_gauss_p_ba: None,
            bg_gauss_a_ab: None,
            bg_gauss_a_ba: None,
            bg_comp_ov_a_to_b: None,
            bg_comp_ov_b_to_a: None,
            bg_nv12_overlay: None,
            bg_hw_blend_pixel,
            bg_hw_blend_overlay: None,
            bg_mask_init: None,
            bg_mask_comb_a2b: None,
            bg_mask_comb_b2a: None,
            bg_mask_apply_a: None,
            bg_mask_apply_b: None,
            bg_nv12_to_mask_target: None,
            bg_sdf_mask_a2b: None,
            bg_sdf_mask_b2a: None,
            bg_video_quad_aux_to_mask_target: None,
            bg_video_quad_yuv_to_mask_target: None,
            glyph_atlas: None,
        }
    }

    pub(crate) fn current_accum(&self) -> &TexSurface {
        if self.accum_is_a {
            &self.accum_a
        } else {
            &self.accum_b
        }
    }

    pub(crate) fn next_accum(&self) -> &TexSurface {
        if self.accum_is_a {
            &self.accum_b
        } else {
            &self.accum_a
        }
    }

    pub(crate) fn flip_accum(&mut self) {
        self.accum_is_a = !self.accum_is_a;
    }

    pub(crate) fn bg_comp_pixel_over_accum(&self) -> &wgpu::BindGroup {
        if self.accum_is_a {
            &self.bg_comp_a_to_b
        } else {
            &self.bg_comp_b_to_a
        }
    }

    pub(crate) fn bg_nv12_from_accum(&self) -> &wgpu::BindGroup {
        if self.accum_is_a {
            &self.bg_nv12_from_accum_a
        } else {
            &self.bg_nv12_from_accum_b
        }
    }

    pub(crate) fn bg_nv12_to_accum(&self) -> &wgpu::BindGroup {
        if self.accum_is_a {
            &self.bg_nv12_to_accum_a
        } else {
            &self.bg_nv12_to_accum_b
        }
    }

    pub(crate) fn ensure_f32_textures(
        &mut self,
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
    ) {
        let blur_bgl = &pipelines.blur.0;
        let f16 = wgpu::TextureFormat::Rgba16Float;
        if self.f32_tex_a.is_none() {
            self.f32_tex_a = Some(TexSurface::new(device, "rona_f16_a_tex", self.width, self.height, f16));
        }
        if self.f32_tex_b.is_none() {
            self.f32_tex_b = Some(TexSurface::new(device, "rona_f16_b_tex", self.width, self.height, f16));
        }
        if self.bg_gauss_p_ab.is_none() {
            let a = self.f32_tex_a.as_ref().unwrap();
            let b = self.f32_tex_b.as_ref().unwrap();
            let make_bg = |src_rgba: &wgpu::TextureView,
                           dst_rgba: &wgpu::TextureView,
                           src_f32: &wgpu::TextureView,
                           dst_f32: &wgpu::TextureView,
                           label: &'static str| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: blur_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(src_rgba),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.param_buf,
                                offset: 0,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.extra_buf,
                                offset: 0,
                                size: std::num::NonZeroU64::new(64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(src_f32),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(dst_f32),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(dst_rgba),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                        },
                    ],
                })
            };
            self.bg_gauss_p_ab = Some(make_bg(
                &self.pixel_tex.view,
                &self.aux_tex.view,
                &a.view,
                &b.view,
                "rona_gauss_p_ab_bg",
            ));
            self.bg_gauss_p_ba = Some(make_bg(
                &self.pixel_tex.view,
                &self.aux_tex.view,
                &b.view,
                &a.view,
                "rona_gauss_p_ba_bg",
            ));
            self.bg_gauss_a_ab = Some(make_bg(
                &self.aux_tex.view,
                &self.pixel_tex.view,
                &a.view,
                &b.view,
                "rona_gauss_a_ab_bg",
            ));
            self.bg_gauss_a_ba = Some(make_bg(
                &self.aux_tex.view,
                &self.pixel_tex.view,
                &b.view,
                &a.view,
                "rona_gauss_a_ba_bg",
            ));
        }
    }

    pub(crate) fn ensure_overlay_cache(
        &mut self,
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
    ) {
        if self.overlay_cache_tex.is_none() {
            let ov = TexSurface::new(
                device,
                "rona_overlay_cache_tex",
                self.width,
                self.height,
                wgpu::TextureFormat::Rgba8Unorm,
            );
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            let make_ov_comp = |dst_out: &wgpu::TextureView,
                                dst_in: &wgpu::TextureView,
                                label: &'static str| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &pipelines.composite.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(dst_out),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(dst_in),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&ov.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.param_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.extra_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                })
            };
            let bg_ab = make_ov_comp(&self.accum_b.view, &self.accum_a.view, "rona_comp_ov_a2b");
            let bg_ba = make_ov_comp(&self.accum_a.view, &self.accum_b.view, "rona_comp_ov_b2a");
            let bg_nv12 = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_cached_nv12_overlay_bg"),
                layout: &pipelines.nv12_overlay_nv12.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.nv12_in_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.nv12_out_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.param_buf,
                            offset: 0,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&ov.view),
                    },
                ],
            });
            let bg_hw_ov = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_hw_blend_ov_bg"),
                layout: &pipelines.hw_blend.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&ov.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.param_buf,
                            offset: comp_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            });
            self.overlay_cache_tex = Some(ov);
            self.bg_comp_ov_a_to_b = Some(bg_ab);
            self.bg_comp_ov_b_to_a = Some(bg_ba);
            self.bg_nv12_overlay = Some(bg_nv12);
            self.bg_hw_blend_overlay = Some(bg_hw_ov);
            self.overlay_cache_key = None;
        }
    }

    pub(crate) fn ensure_static_overlay_tex(&mut self, device: &wgpu::Device) {
        if self.static_overlay_tex.is_none() {
            self.static_overlay_tex = Some(TexSurface::new(
                device,
                "rona_static_overlay_tex",
                self.width,
                self.height,
                wgpu::TextureFormat::Rgba8Unorm,
            ));
        }
    }

    pub(crate) fn ensure_yuv_b_textures(
        &mut self,
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
    ) {
        if self.yuv_b_y_tex.is_none() {
            let yb = TexSurface::new_sampled_2d(
                device,
                "rona_yuv_b_y_tex",
                self.width,
                self.height,
                wgpu::TextureFormat::R8Unorm,
            );
            let uvb = TexSurface::new_sampled_2d(
                device,
                "rona_yuv_b_uv_tex",
                (self.width / 2).max(1),
                (self.height / 2).max(1),
                wgpu::TextureFormat::Rg8Unorm,
            );
            let bg_b = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_yuv_b_to_scratch_b_bg"),
                layout: &pipelines.video_quad_yuv.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&self.scratch_b.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&yb.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&uvb.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.extra_buf,
                            offset: SLOT_AUX_PARAMS * UNIFORM_STRIDE,
                            size: std::num::NonZeroU64::new(96),
                        }),
                    },
                ],
            });
            self.yuv_b_y_tex = Some(yb);
            self.yuv_b_uv_tex = Some(uvb);
            self.bg_yuv_b_to_scratch_b = Some(bg_b);
        }
    }

    pub(crate) fn ensure_glyph_atlas(
        &mut self,
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
    ) {
        if self.glyph_atlas.is_none() {
            self.glyph_atlas = Some(super::glyph_atlas::GpuGlyphAtlas::new(device, pipelines));
        }
    }

    pub(crate) fn ensure_tr_save_tex(&mut self, device: &wgpu::Device) {
        if self.tr_save_tex.is_none() {
            self.tr_save_tex = Some(TexSurface::new(
                device,
                "rona_tr_save_tex",
                self.width,
                self.height,
                wgpu::TextureFormat::Rgba8Unorm,
            ));
        }
    }

    pub(crate) fn ensure_mask_textures(
        &mut self,
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
    ) {
        let rgba8 = wgpu::TextureFormat::Rgba8Unorm;
        if self.mask_accum_a.is_none() {
            self.mask_accum_a =
                Some(TexSurface::new(device, "rona_mask_accum_a_tex", self.width, self.height, rgba8));
        }
        if self.mask_accum_b.is_none() {
            self.mask_accum_b =
                Some(TexSurface::new(device, "rona_mask_accum_b_tex", self.width, self.height, rgba8));
        }
        if self.mask_target_tex.is_none() {
            self.mask_target_tex =
                Some(TexSurface::new(device, "rona_mask_target_tex", self.width, self.height, rgba8));
        }
        if self.bg_mask_init.is_none() {
            let ma = self.mask_accum_a.as_ref().unwrap();
            let mb = self.mask_accum_b.as_ref().unwrap();
            let mt = self.mask_target_tex.as_ref().unwrap();
            let make_bg = |dst: &wgpu::TextureView,
                           cur: &wgpu::TextureView,
                           src: &wgpu::TextureView,
                           slot: u64,
                           label: &'static str| {
                let off = slot * UNIFORM_STRIDE;
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &pipelines.mask.0,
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
                            resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.param_buf,
                                offset: off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.extra_buf,
                                offset: off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                })
            };
            self.bg_mask_init = Some(make_bg(
                &ma.view,
                &mb.view,
                &self.pixel_tex.view,
                SLOT_MASK_INIT,
                "rona_cached_mask_init_bg",
            ));
            self.bg_mask_comb_a2b = Some(make_bg(
                &mb.view,
                &ma.view,
                &self.pixel_tex.view,
                SLOT_MASK_COMBINE,
                "rona_cached_mask_comb_a2b_bg",
            ));
            self.bg_mask_comb_b2a = Some(make_bg(
                &ma.view,
                &mb.view,
                &self.pixel_tex.view,
                SLOT_MASK_COMBINE,
                "rona_cached_mask_comb_b2a_bg",
            ));
            self.bg_mask_apply_a = Some(make_bg(
                &self.pixel_tex.view,
                &mt.view,
                &ma.view,
                SLOT_MASK_APPLY,
                "rona_cached_mask_apply_a_bg",
            ));
            self.bg_mask_apply_b = Some(make_bg(
                &self.pixel_tex.view,
                &mt.view,
                &mb.view,
                SLOT_MASK_APPLY,
                "rona_cached_mask_apply_b_bg",
            ));
            let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
            self.bg_nv12_to_mask_target = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_cached_nv12_to_mask_target_bg"),
                layout: &pipelines.nv12_to_rgba.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.nv12_in_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&mt.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.param_buf,
                            offset: aux_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            }));
            let sdf_off = SLOT_MASK_COMBINE * UNIFORM_STRIDE;
            let make_sdf_bg = |dst: &wgpu::TextureView,
                               cur: &wgpu::TextureView,
                               label: &'static str| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &pipelines.sdf_mask.0,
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
                            binding: 6,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.extra_buf,
                                offset: sdf_off,
                                size: std::num::NonZeroU64::new(208),
                            }),
                        },
                    ],
                })
            };
            self.bg_sdf_mask_a2b = Some(make_sdf_bg(&mb.view, &ma.view, "rona_cached_sdf_mask_a2b_bg"));
            self.bg_sdf_mask_b2a = Some(make_sdf_bg(&ma.view, &mb.view, "rona_cached_sdf_mask_b2a_bg"));
            self.bg_video_quad_yuv_to_mask_target =
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_cached_vq_yuv_to_mask_target_bg"),
                    layout: &pipelines.video_quad_yuv.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&mt.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&self.yuv_y_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&self.yuv_uv_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.extra_buf,
                                offset: aux_off,
                                size: std::num::NonZeroU64::new(96),
                            }),
                        },
                    ],
                }));
            self.bg_video_quad_aux_to_mask_target =
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_cached_vq_aux_to_mask_target_bg"),
                    layout: &pipelines.video_quad.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&mt.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&self.aux_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &self.extra_buf,
                                offset: aux_off,
                                size: std::num::NonZeroU64::new(80),
                            }),
                        },
                    ],
                }));
        }
    }

    /// Lazily allocates linear `StorageBuffer`s for the Custom-WGSL compatibility bridge.
    pub(crate) fn ensure_custom_bridge_buffers(&mut self, device: &wgpu::Device) {
        let buf_size = ((self.width as u64) * (self.height as u64) * 4).max(256);
        let usage =
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        if self.custom_buf_a.is_none() {
            self.custom_buf_a = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_custom_bridge_a"),
                size: buf_size,
                usage,
                mapped_at_creation: false,
            }));
        }
        if self.custom_buf_b.is_none() {
            self.custom_buf_b = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_custom_bridge_b"),
                size: buf_size,
                usage,
                mapped_at_creation: false,
            }));
        }
        if self.custom_buf_out.is_none() {
            self.custom_buf_out = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_custom_bridge_out"),
                size: buf_size,
                usage,
                mapped_at_creation: false,
            }));
        }
    }
}

struct VelloTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    last_used: u64,
}

pub(crate) struct VelloTargetPool {
    targets: HashMap<(u32, u32), VelloTarget>,
    tick: u64,
}

impl VelloTargetPool {
    pub(crate) fn new() -> Self {
        Self {
            targets: HashMap::new(),
            tick: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.targets.clear();
    }

    pub(crate) fn get_or_create(&mut self, device: &wgpu::Device, w: u32, h: u32) -> &wgpu::TextureView {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let key = (w, h);
        if !self.targets.contains_key(&key) {
            if self.targets.len() >= VELLO_TARGET_POOL_CAP {
                if let Some((&oldest_key, _)) =
                    self.targets.iter().min_by_key(|(_, entry)| entry.last_used)
                {
                    self.targets.remove(&oldest_key);
                }
            }
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("rona_vello_target"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                format: wgpu::TextureFormat::Rgba8Unorm,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.targets.insert(
                key,
                VelloTarget {
                    _texture: texture,
                    view,
                    last_used: tick,
                },
            );
        }
        let entry = self.targets.get_mut(&key).unwrap();
        entry.last_used = tick;
        &entry.view
    }
}
