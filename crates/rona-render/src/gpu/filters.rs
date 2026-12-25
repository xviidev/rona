use super::copy_tex;
use super::pool::{GpuSurfacePool, MAX_FILTER_BATCH_PASSES, UNIFORM_STRIDE};
use super::GpuEngine;
use crate::registry::{GpuEffectOp, ResolvedAssetTexture};
use std::collections::HashMap;
use std::sync::atomic::Ordering;

#[allow(clippy::enum_variant_names)]
enum FilterPass {
    CustomShader {
        wgsl: String,
        params: [f32; 4],
        extra: [f32; 16],
        has_extra: bool,
        has_aux: bool,
    },
    CustomTextureShader {
        wgsl: String,
        params: [f32; 4],
        extra: [f32; 16],
        has_extra: bool,
    },
    CustomMultiPass {
        passes: Vec<rona_core::ShaderPassSpec>,
        frame_time: f32,
        mix: f32,
        extra: [f32; 16],
        asset_textures: HashMap<String, ResolvedAssetTexture>,
    },
}

impl GpuEngine {
    /// Encodes all generic WGSL effect passes on `pool.pixel_tex` (ping-ponging with `pool.aux_tex`
    /// and optional HDR `f32_tex_a`/`f32_tex_b`) inside `encoder`.
    /// Upon return, the final filtered result is guaranteed to reside in `pool.pixel_tex`.
    pub(crate) fn encode_filters_in_place(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &mut GpuSurfacePool,
        w: u32,
        h: u32,
        filters: &[GpuEffectOp],
    ) {
        let mut all_passes: Vec<FilterPass> = Vec::new();
        for f in filters {
            match f {
                GpuEffectOp::MultiPassShader {
                    passes,
                    mix,
                    extra,
                    asset_textures,
                } if *mix > 0.004 && !passes.is_empty() => {
                    let frame_time = f32::from_bits(
                        self.current_frame_time_bits.load(Ordering::Relaxed),
                    );
                    all_passes.push(FilterPass::CustomMultiPass {
                        passes: passes.clone(),
                        frame_time,
                        mix: mix.clamp(0.0, 1.0),
                        extra: *extra,
                        asset_textures: asset_textures.clone(),
                    });
                }
                GpuEffectOp::CustomShader { wgsl, mix, extra } if *mix > 0.004 => {
                    let frame_time = f32::from_bits(
                        self.current_frame_time_bits.load(Ordering::Relaxed),
                    );
                    if super::pipelines::is_texture_wgsl(wgsl) {
                        let has_extra = wgsl.contains("@binding(3)");
                        all_passes.push(FilterPass::CustomTextureShader {
                            wgsl: wgsl.clone(),
                            params: [w as f32, h as f32, frame_time, mix.clamp(0.0, 1.0)],
                            extra: *extra,
                            has_extra,
                        });
                    } else {
                        let has_extra = wgsl.contains("@binding(2)");
                        let has_aux = wgsl.contains("@binding(3)");
                        all_passes.push(FilterPass::CustomShader {
                            wgsl: wgsl.clone(),
                            params: [w as f32, h as f32, frame_time, mix.clamp(0.0, 1.0)],
                            extra: *extra,
                            has_extra,
                            has_aux,
                        });
                    }
                }
                _ => {}
            }
        }

        if all_passes.is_empty() {
            return;
        }

        if all_passes.iter().any(|p| {
            matches!(p, FilterPass::CustomMultiPass { passes, .. } if passes.iter().any(|sp| sp.format == rona_core::PassTargetFormat::Rgba16Float))
        }) {
            pool.ensure_f32_textures(&self.device);
        }
        if all_passes
            .iter()
            .any(|p| matches!(p, FilterPass::CustomShader { .. }))
        {
            pool.ensure_custom_bridge_buffers(&self.device);
        }

        // Pre-upload any external asset textures (LUT strips, grain, displacement maps) into VRAM cache.
        for p in &all_passes {
            if let FilterPass::CustomMultiPass { asset_textures, .. } = p {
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
            }
        }

        let wg_x = w.div_ceil(8);
        let wg_y = h.div_ceil(8);
        let needed = (w as u64) * (h as u64) * 4;
        let mut src_in_pixel = true;

        for chunk in all_passes.chunks(MAX_FILTER_BATCH_PASSES) {
            for (slot_idx, pass_item) in chunk.iter().enumerate() {
                let u_off = (slot_idx as u64) * UNIFORM_STRIDE;
                let param_res = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &pool.param_buf,
                    offset: u_off,
                    size: std::num::NonZeroU64::new(16),
                });
                let extra_res = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &pool.extra_buf,
                    offset: u_off,
                    size: std::num::NonZeroU64::new(64),
                });

                match pass_item {
                    FilterPass::CustomShader {
                        wgsl,
                        params,
                        extra,
                        has_extra,
                        has_aux,
                    } => {
                        let cur_view = if src_in_pixel {
                            &pool.pixel_tex.view
                        } else {
                            &pool.aux_tex.view
                        };
                        let buf_a = pool.custom_buf_a.as_ref().unwrap();
                        let buf_b = pool.custom_buf_b.as_ref().unwrap();
                        self.encode_tex_to_buf(encoder, pool, cur_view, buf_a, w, h);
                        if *has_aux {
                            encoder.copy_buffer_to_buffer(buf_a, 0, buf_b, 0, needed);
                        }
                        let Ok(pipe) =
                            self.get_or_compile_pipeline(wgsl, *has_extra, *has_aux, false)
                        else {
                            continue;
                        };
                        self.queue
                            .write_buffer(&pool.param_buf, u_off, bytemuck::cast_slice(params));
                        if *has_extra {
                            self.queue
                                .write_buffer(&pool.extra_buf, u_off, bytemuck::cast_slice(extra));
                        }
                        let mut entries = vec![
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: buf_a.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: param_res,
                            },
                        ];
                        if *has_extra {
                            entries.push(wgpu::BindGroupEntry {
                                binding: 2,
                                resource: extra_res,
                            });
                        }
                        if *has_aux {
                            entries.push(wgpu::BindGroupEntry {
                                binding: 3,
                                resource: buf_b.as_entire_binding(),
                            });
                        }
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("rona_clip_shader_bg"),
                            layout: &pipe.0,
                            entries: &entries,
                        });
                        {
                            let mut cpass =
                                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                    label: Some("rona_clip_shader_pass"),
                                    timestamp_writes: None,
                                });
                            cpass.set_pipeline(&pipe.1);
                            cpass.set_bind_group(0, &bg, &[]);
                            cpass.dispatch_workgroups(wg_x, wg_y, 1);
                        }
                        self.encode_buf_to_straight_tex(
                            encoder,
                            pool,
                            buf_a,
                            &pool.pixel_tex.view,
                            w,
                            h,
                        );
                        src_in_pixel = true;
                    }
                    FilterPass::CustomTextureShader {
                        wgsl,
                        params,
                        extra,
                        has_extra,
                    } => {
                        let (src_view, dst_view) = if src_in_pixel {
                            (&pool.pixel_tex.view, &pool.aux_tex.view)
                        } else {
                            (&pool.aux_tex.view, &pool.pixel_tex.view)
                        };
                        let Ok(pipe) = self.get_or_compile_texture_pipeline(wgsl, *has_extra)
                        else {
                            continue;
                        };
                        self.queue
                            .write_buffer(&pool.param_buf, u_off, bytemuck::cast_slice(params));
                        if *has_extra {
                            self.queue
                                .write_buffer(&pool.extra_buf, u_off, bytemuck::cast_slice(extra));
                        }
                        let mut entries = vec![
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(src_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(dst_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: param_res,
                            },
                        ];
                        if *has_extra {
                            entries.push(wgpu::BindGroupEntry {
                                binding: 3,
                                resource: extra_res,
                            });
                        }
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("rona_custom_tex_shader_bg"),
                            layout: &pipe.0,
                            entries: &entries,
                        });
                        {
                            let mut cpass =
                                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                    label: Some("rona_custom_tex_shader_pass"),
                                    timestamp_writes: None,
                                });
                            cpass.set_pipeline(&pipe.1);
                            cpass.set_bind_group(0, &bg, &[]);
                            cpass.dispatch_workgroups(wg_x, wg_y, 1);
                        }
                        src_in_pixel = !src_in_pixel;
                    }
                    FilterPass::CustomMultiPass {
                        passes,
                        frame_time,
                        mix,
                        extra,
                        asset_textures,
                    } => {
                        let needs_original = passes.iter().any(|sp| {
                            sp.inputs
                                .iter()
                                .any(|inp| matches!(inp, rona_core::PassInput::Original))
                        });
                        if needs_original {
                            let src_tex = if src_in_pixel {
                                &pool.pixel_tex.tex
                            } else {
                                &pool.aux_tex.tex
                            };
                            copy_tex(encoder, src_tex, &pool.scratch_a.tex, w, h);
                        }
                        let mut cur_is_hdr = false;
                        let mut hdr_in_a = true;
                        for (pass_idx, sp) in passes.iter().enumerate() {
                            let Some(wgsl) = sp.wgsl.as_deref() else {
                                continue;
                            };
                            let default_inputs = [rona_core::PassInput::Source];
                            let inputs = if sp.inputs.is_empty() {
                                &default_inputs[..]
                            } else {
                                sp.inputs.as_slice()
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
                            let pass_slot =
                                ((slot_idx + pass_idx) % MAX_FILTER_BATCH_PASSES) as u64;
                            let p_off = pass_slot * UNIFORM_STRIDE;
                            let p_params: [f32; 4] = [
                                pw as f32,
                                ph as f32,
                                *frame_time,
                                if pass_idx == passes.len() - 1 {
                                    *mix
                                } else {
                                    pass_idx as f32
                                },
                            ];
                            self.queue.write_buffer(
                                &pool.param_buf,
                                p_off,
                                bytemuck::cast_slice(&p_params),
                            );
                            self.queue.write_buffer(
                                &pool.extra_buf,
                                p_off,
                                bytemuck::cast_slice(extra),
                            );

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
                                    let write_pixel = cur_is_hdr || !src_in_pixel;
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
                                    offset: p_off,
                                    size: std::num::NonZeroU64::new(16),
                                }),
                            });
                            entries.push(wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: &pool.extra_buf,
                                    offset: p_off,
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
                                label: Some("rona_custom_multipass_bg"),
                                layout: &pipe.0,
                                entries: &entries,
                            });
                            {
                                let mut cpass =
                                    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                        label: Some("rona_custom_multipass_pass"),
                                        timestamp_writes: None,
                                    });
                                cpass.set_pipeline(&pipe.1);
                                cpass.set_bind_group(0, &bg, &[]);
                                cpass.dispatch_workgroups(pw.div_ceil(8), ph.div_ceil(8), 1);
                            }
                            cur_is_hdr = next_is_hdr;
                            hdr_in_a = next_hdr_in_a;
                            src_in_pixel = next_src_in_pixel;
                        }
                    }
                }
            }
        }

        if !src_in_pixel {
            copy_tex(encoder, &pool.aux_tex.tex, &pool.pixel_tex.tex, w, h);
        }
    }
}
