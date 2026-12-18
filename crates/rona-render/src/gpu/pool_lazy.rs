//! Lazy GPU pool allocations (F32 blur, overlay cache, YUV B, glyph atlas, masks, bridge buffers)
//! and reusable Vello render-target pool.

use super::pool::{
    GpuSurfacePool, TexSurface, SLOT_AUX_PARAMS, SLOT_COMPOSITE, SLOT_MASK_APPLY,
    SLOT_MASK_COMBINE, SLOT_MASK_INIT, UNIFORM_STRIDE, VELLO_TARGET_POOL_CAP,
};
use std::collections::HashMap;

impl GpuSurfacePool {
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
