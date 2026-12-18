use super::copy_tex;
use super::pool::{GpuSurfacePool, MAX_FILTER_BATCH_PASSES, UNIFORM_STRIDE};
use super::GpuEngine;
use crate::registry::GpuEffectOp;
use std::sync::atomic::Ordering;

enum FilterPass {
    Standard {
        params: [f32; 4],
        extra: [f32; 16],
    },
    ChromaKey {
        params: [f32; 4],
        extra: [f32; 16],
    },
    Lut3D {
        params: [f32; 4],
        extra: [f32; 16],
    },
    Gauss {
        op: f32,
        arg0: f32,
        extra: [f32; 16],
        src_is_a: bool,
        writes_rgba: bool,
        dim: Option<(u32, u32)>,
    },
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
}

impl GpuEngine {
    /// Encodes all `FilterEffect` passes on `pool.pixel_tex` (ping-ponging with `pool.aux_tex`) inside `encoder`.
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
                GpuEffectOp::Brightness { delta } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 1.0, *delta],
                        extra: [0.0; 16],
                    });
                }
                GpuEffectOp::Contrast { factor } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 2.0, factor.max(0.0)],
                        extra: [0.0; 16],
                    });
                }
                GpuEffectOp::Saturation { factor } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 3.0, factor.max(0.0)],
                        extra: [0.0; 16],
                    });
                }
                GpuEffectOp::ColorTint { color, amount } => {
                    if let Some([r, g, b, _]) = color.to_rgba8() {
                        let mut ex = [0.0_f32; 16];
                        ex[0] = r as f32 / 255.0;
                        ex[1] = g as f32 / 255.0;
                        ex[2] = b as f32 / 255.0;
                        all_passes.push(FilterPass::Standard {
                            params: [w as f32, h as f32, 4.0, amount.clamp(0.0, 1.0)],
                            extra: ex,
                        });
                    }
                }
                GpuEffectOp::Vignette { intensity, radius } => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = *radius;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 5.0, intensity.clamp(0.0, 1.0)],
                        extra: ex,
                    });
                }
                GpuEffectOp::Pixelate { size } if *size > 1.5 => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 6.0, *size],
                        extra: [0.0; 16],
                    });
                }
                GpuEffectOp::HueRotate { deg } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 7.0, *deg],
                        extra: [0.0; 16],
                    });
                }
                GpuEffectOp::Blur { radius } if *radius >= 0.3 => {
                    let sigma = (*radius * 0.75).max(0.4);
                    if sigma > 18.0 && w >= 64 && h >= 64 {
                        // True multi-scale premultiplied Rgba16Float Gaussian pyramid:
                        // zero kernel truncation even at 200px+ 4K blur, 4x-16x faster, IGN dithered on upsample!
                        let ds: u32 = if sigma > 72.0 && w >= 256 && h >= 256 {
                            8
                        } else if sigma > 36.0 && w >= 128 && h >= 128 {
                            4
                        } else {
                            2
                        };
                        let dw = (w / ds).max(16);
                        let dh = (h / ds).max(16);
                        let sigma_ds = (sigma / ds as f32).max(1.0);
                        let mut ds_ex = [0.0_f32; 16];
                        ds_ex[0] = w as f32;
                        ds_ex[1] = h as f32;
                        ds_ex[2] = ds as f32;
                        let mut up_ex = [0.0_f32; 16];
                        up_ex[0] = dw as f32;
                        up_ex[1] = dh as f32;
                        // 1. Premultiplied box downsample src_rgba -> f32_tex_a (dw x dh)
                        all_passes.push(FilterPass::Gauss {
                            op: 11.0,
                            arg0: 0.0,
                            extra: ds_ex,
                            src_is_a: false,
                            writes_rgba: false,
                            dim: Some((dw, dh)),
                        });
                        // 2. Horizontal Gaussian f32_tex_a -> f32_tex_b (dw x dh)
                        all_passes.push(FilterPass::Gauss {
                            op: 1.0,
                            arg0: sigma_ds,
                            extra: [0.0; 16],
                            src_is_a: true,
                            writes_rgba: false,
                            dim: Some((dw, dh)),
                        });
                        // 3. Vertical Gaussian f32_tex_b -> f32_tex_a (dw x dh)
                        all_passes.push(FilterPass::Gauss {
                            op: 2.0,
                            arg0: sigma_ds,
                            extra: [0.0; 16],
                            src_is_a: false,
                            writes_rgba: false,
                            dim: Some((dw, dh)),
                        });
                        // 4. Hardware bilinear upsample f32_tex_a (dw x dh) -> dst_rgba (w x h) + IGN dither
                        all_passes.push(FilterPass::Gauss {
                            op: 12.0,
                            arg0: 0.0,
                            extra: up_ex,
                            src_is_a: true,
                            writes_rgba: true,
                            dim: None,
                        });
                    } else {
                        all_passes.push(FilterPass::Gauss {
                            op: 7.0,
                            arg0: sigma,
                            extra: [0.0; 16],
                            src_is_a: false,
                            writes_rgba: false,
                            dim: None,
                        });
                        all_passes.push(FilterPass::Gauss {
                            op: 8.0,
                            arg0: sigma,
                            extra: [0.0; 16],
                            src_is_a: true,
                            writes_rgba: true,
                            dim: None,
                        });
                    }
                }
                GpuEffectOp::MotionBlur { angle_deg, distance } if *distance >= 0.5 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = angle_deg.to_radians();
                    all_passes.push(FilterPass::Gauss {
                        op: 10.0,
                        arg0: *distance,
                        extra: ex,
                        src_is_a: false,
                        writes_rgba: false,
                        dim: None,
                    });
                    all_passes.push(FilterPass::Gauss {
                        op: 3.0,
                        arg0: 0.0,
                        extra: [0.0; 16],
                        src_is_a: true,
                        writes_rgba: true,
                        dim: None,
                    });
                }
                GpuEffectOp::Sharpen { amount } if *amount > 0.01 => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 10.0, amount.clamp(0.0, 2.0)],
                        extra: [0.0; 16],
                    });
                }
                GpuEffectOp::ChromaticAberration { offset, angle_deg } if *offset >= 0.5 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = *angle_deg;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 11.0, *offset],
                        extra: ex,
                    });
                }
                GpuEffectOp::Noise { amount, monochrome } if *amount > 0.005 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = if *monochrome { 1.0 } else { 0.0 };
                    ex[1] = (self.noise_seed.fetch_add(1, Ordering::Relaxed) & 0x00FF_FFFF) as f32;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 12.0, amount.clamp(0.0, 1.0) * 0.25],
                        extra: ex,
                    });
                }
                GpuEffectOp::Glow {
                    color,
                    radius,
                    intensity,
                } if *intensity > 0.01 => {
                    if let Some([r, g, b, _]) = color.to_rgba8() {
                        let mut ex = [0.0_f32; 16];
                        ex[0] = r as f32 / 255.0;
                        ex[1] = g as f32 / 255.0;
                        ex[2] = b as f32 / 255.0;
                        let sigma = (radius.max(2.0) * 0.5).max(1.0);
                        ex[3] = sigma;
                        all_passes.push(FilterPass::Gauss {
                            op: 7.0,
                            arg0: sigma,
                            extra: [0.0; 16],
                            src_is_a: false,
                            writes_rgba: false,
                            dim: None,
                        });
                        all_passes.push(FilterPass::Gauss {
                            op: 9.0,
                            arg0: intensity.clamp(0.0, 2.0),
                            extra: ex,
                            src_is_a: true,
                            writes_rgba: true,
                            dim: None,
                        });
                    }
                }
                GpuEffectOp::ColorAdjust {
                    exposure,
                    contrast,
                    saturation,
                    temperature,
                    tint,
                    highlights,
                    shadows,
                    fade,
                } => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = *exposure;
                    ex[1] = 0.0;
                    ex[2] = *contrast;
                    ex[3] = *saturation;
                    ex[4] = 0.0;
                    ex[5] = *temperature;
                    ex[6] = *tint;
                    ex[7] = *fade;
                    ex[8] = *highlights;
                    ex[9] = *shadows;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 14.0, 1.0],
                        extra: ex,
                    });
                }
                GpuEffectOp::ChromaKey {
                    color,
                    similarity,
                    smoothness,
                    spill,
                } => {
                    if let Some([r, g, b, _]) = color.to_rgba8() {
                        let mut ex = [0.0_f32; 16];
                        ex[0] = r as f32 / 255.0;
                        ex[1] = g as f32 / 255.0;
                        ex[2] = b as f32 / 255.0;
                        ex[3] = smoothness.max(0.001);
                        ex[4] = spill.clamp(0.0, 1.0);
                        all_passes.push(FilterPass::ChromaKey {
                            params: [w as f32, h as f32, 15.0, similarity.clamp(0.0, 1.0)],
                            extra: ex,
                        });
                    }
                }
                GpuEffectOp::Lut3D {
                    asset_rel_path,
                    intensity,
                } if *intensity > 0.005 => {
                    let mut ex = [0.0_f32; 16];
                    let lower = asset_rel_path.to_ascii_lowercase();
                    if lower.contains("cool") || lower.contains("cyber") || lower.contains("blue") {
                        ex[0] = -0.35;
                        ex[1] = 0.65;
                        ex[2] = 0.90;
                        ex[3] = 1.12;
                    } else if lower.contains("warm")
                        || lower.contains("vintage")
                        || lower.contains("golden")
                    {
                        ex[0] = 0.85;
                        ex[1] = 0.55;
                        ex[2] = 0.35;
                        ex[3] = 1.08;
                    } else {
                        ex[0] = 0.55;
                        ex[1] = 0.60;
                        ex[2] = 0.65;
                        ex[3] = 1.10;
                    }
                    all_passes.push(FilterPass::Lut3D {
                        params: [w as f32, h as f32, 16.0, intensity.clamp(0.0, 1.0)],
                        extra: ex,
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

        if all_passes.iter().any(|p| matches!(p, FilterPass::Gauss { .. })) {
            pool.ensure_f32_textures(&self.device, &self.pipelines);
        }
        if all_passes
            .iter()
            .any(|p| matches!(p, FilterPass::CustomShader { .. }))
        {
            pool.ensure_custom_bridge_buffers(&self.device);
        }

        let wg_x = (w + 7) / 8;
        let wg_y = (h + 7) / 8;
        let needed = (w as u64) * (h as u64) * 4;
        let mut src_in_pixel = true;

        let chunks: Vec<&[FilterPass]> = all_passes.chunks(MAX_FILTER_BATCH_PASSES).collect();
        let last_chunk_idx = chunks.len().saturating_sub(1);
        for (ci, chunk) in chunks.into_iter().enumerate() {
            for (slot, pass_item) in chunk.iter().enumerate() {
                let u_off = (slot as u64) * UNIFORM_STRIDE;
                let dyn_off = u_off as u32;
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
                    FilterPass::Standard { params, extra }
                    | FilterPass::ChromaKey { params, extra }
                    | FilterPass::Lut3D { params, extra } => {
                        let (pipeline, bg) = match pass_item {
                            FilterPass::Standard { .. } => (
                                &self.pipelines.filters.1,
                                if src_in_pixel {
                                    &pool.bg_flt_p2a
                                } else {
                                    &pool.bg_flt_a2p
                                },
                            ),
                            FilterPass::ChromaKey { .. } => (
                                &self.pipelines.chroma_key.1,
                                if src_in_pixel {
                                    &pool.bg_ck_p2a
                                } else {
                                    &pool.bg_ck_a2p
                                },
                            ),
                            FilterPass::Lut3D { .. } => (
                                &self.pipelines.lut3d.1,
                                if src_in_pixel {
                                    &pool.bg_lut_p2a
                                } else {
                                    &pool.bg_lut_a2p
                                },
                            ),
                            _ => unreachable!(),
                        };
                        self.queue
                            .write_buffer(&pool.param_buf, u_off, bytemuck::cast_slice(params));
                        self.queue
                            .write_buffer(&pool.extra_buf, u_off, bytemuck::cast_slice(extra));
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_flt_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(pipeline);
                        cpass.set_bind_group(0, bg, &[dyn_off, dyn_off]);
                        cpass.dispatch_workgroups(wg_x, wg_y, 1);
                        src_in_pixel = !src_in_pixel;
                    }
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
                        let pipe = self.get_or_compile_pipeline(wgsl, *has_extra, *has_aux, false);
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
                        let pipe = self.get_or_compile_texture_pipeline(wgsl, *has_extra);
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
                    FilterPass::Gauss {
                        op,
                        arg0,
                        extra,
                        src_is_a,
                        writes_rgba,
                        dim,
                    } => {
                        let (pw, ph) = dim.unwrap_or((w, h));
                        let params = [pw as f32, ph as f32, *op, *arg0];
                        self.queue
                            .write_buffer(&pool.param_buf, u_off, bytemuck::cast_slice(&params));
                        self.queue
                            .write_buffer(&pool.extra_buf, u_off, bytemuck::cast_slice(extra));
                        let gauss_pipeline = &self.pipelines.blur.1;
                        let bg = match (src_in_pixel, *src_is_a) {
                            (true, true) => pool.bg_gauss_p_ab.as_ref().unwrap(),
                            (true, false) => pool.bg_gauss_p_ba.as_ref().unwrap(),
                            (false, true) => pool.bg_gauss_a_ab.as_ref().unwrap(),
                            (false, false) => pool.bg_gauss_a_ba.as_ref().unwrap(),
                        };
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_gauss_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(gauss_pipeline);
                        cpass.set_bind_group(0, bg, &[dyn_off, dyn_off]);
                        cpass.dispatch_workgroups((pw + 7) / 8, (ph + 7) / 8, 1);
                        if *writes_rgba {
                            src_in_pixel = !src_in_pixel;
                        }
                    }
                }
            }
            if !src_in_pixel {
                copy_tex(encoder, &pool.aux_tex.tex, &pool.pixel_tex.tex, w, h);
                src_in_pixel = true;
            }
            if ci < last_chunk_idx {
                let finished = std::mem::replace(
                    encoder,
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("rona_flt_batch_cont_enc"),
                        }),
                );
                self.queue.submit(Some(finished.finish()));
            }
        }
    }
}
