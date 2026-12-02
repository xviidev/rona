use super::pool::{GpuSurfacePool, MAX_FILTER_BATCH_PASSES, UNIFORM_STRIDE};
use super::GpuEngine;
use rona_core::{parse_hex_rgba, FilterEffect};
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
    },
    CustomShader {
        wgsl: String,
        params: [f32; 4],
        extra: [f32; 16],
        has_extra: bool,
        has_aux: bool,
    },
}

impl GpuEngine {
    /// Encodes all `FilterEffect` passes in-place on `pool.pixel_buf` inside `encoder` (zero CPU readback).
    pub(crate) fn encode_filters_in_place(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &mut GpuSurfacePool,
        w: u32,
        h: u32,
        needed: u64,
        filters: &[FilterEffect],
    ) {
        let mut all_passes: Vec<FilterPass> = Vec::new();
        for f in filters {
            match f {
                FilterEffect::Brightness { delta } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 1.0, *delta],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::Contrast { factor } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 2.0, factor.max(0.0)],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::Saturation { factor } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 3.0, factor.max(0.0)],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::ColorTint { color, amount } => {
                    if let Some([r, g, b, _]) = parse_hex_rgba(color) {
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
                FilterEffect::Vignette { intensity, radius } => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = *radius;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 5.0, intensity.clamp(0.0, 1.0)],
                        extra: ex,
                    });
                }
                FilterEffect::Pixelate { size } if *size > 1.5 => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 6.0, *size],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::HueRotate { deg } => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 7.0, *deg],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::Blur { radius } if *radius >= 0.3 => {
                    let sigma = (*radius * 0.75).max(0.4);
                    all_passes.push(FilterPass::Gauss { op: 0.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                    all_passes.push(FilterPass::Gauss { op: 1.0, arg0: sigma, extra: [0.0; 16], src_is_a: true });
                    all_passes.push(FilterPass::Gauss { op: 2.0, arg0: sigma, extra: [0.0; 16], src_is_a: false });
                    all_passes.push(FilterPass::Gauss { op: 3.0, arg0: 0.0, extra: [0.0; 16], src_is_a: true });
                }
                FilterEffect::MotionBlur { angle_deg, distance } if *distance >= 0.5 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = angle_deg.to_radians();
                    all_passes.push(FilterPass::Gauss { op: 0.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                    all_passes.push(FilterPass::Gauss { op: 5.0, arg0: *distance, extra: ex, src_is_a: true });
                    all_passes.push(FilterPass::Gauss { op: 3.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                }
                FilterEffect::Sharpen { amount } if *amount > 0.01 => {
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 10.0, amount.clamp(0.0, 2.0)],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::ChromaticAberration { offset, angle_deg } if *offset >= 0.5 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = *angle_deg;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 11.0, *offset],
                        extra: ex,
                    });
                }
                FilterEffect::Noise { amount, monochrome } if *amount > 0.005 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = if *monochrome { 1.0 } else { 0.0 };
                    ex[1] = (self.noise_seed.fetch_add(1, Ordering::Relaxed) & 0x00FF_FFFF) as f32;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 12.0, amount.clamp(0.0, 1.0) * 0.25],
                        extra: ex,
                    });
                }
                FilterEffect::Glow {
                    color,
                    radius,
                    intensity,
                } if *intensity > 0.01 => {
                    if let Some([r, g, b, _]) = parse_hex_rgba(color) {
                        let mut ex = [0.0_f32; 16];
                        ex[0] = r as f32 / 255.0;
                        ex[1] = g as f32 / 255.0;
                        ex[2] = b as f32 / 255.0;
                        let sigma = (radius.max(2.0) * 0.5).max(1.0);
                        all_passes.push(FilterPass::Gauss { op: 0.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                        all_passes.push(FilterPass::Gauss { op: 1.0, arg0: sigma, extra: [0.0; 16], src_is_a: true });
                        all_passes.push(FilterPass::Gauss { op: 2.0, arg0: sigma, extra: [0.0; 16], src_is_a: false });
                        all_passes.push(FilterPass::Gauss { op: 4.0, arg0: intensity.clamp(0.0, 2.0), extra: ex, src_is_a: true });
                    }
                }
                FilterEffect::Adjust(adj) if !adj.is_neutral() => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = adj.exposure;
                    ex[1] = adj.brightness;
                    ex[2] = adj.contrast;
                    ex[3] = adj.saturation;
                    ex[4] = adj.vibrance;
                    ex[5] = adj.temperature;
                    ex[6] = adj.tint;
                    ex[7] = adj.fade;
                    ex[8] = adj.highlights;
                    ex[9] = adj.shadows;
                    ex[10] = adj.whites;
                    ex[11] = adj.blacks;
                    ex[12] = adj.clarity;
                    all_passes.push(FilterPass::Standard {
                        params: [w as f32, h as f32, 14.0, 1.0],
                        extra: ex,
                    });
                    if adj.sharpen > 0.01 {
                        all_passes.push(FilterPass::Standard {
                            params: [w as f32, h as f32, 10.0, adj.sharpen.clamp(0.0, 2.0)],
                            extra: [0.0; 16],
                        });
                    }
                }
                FilterEffect::ChromaKey {
                    color,
                    similarity,
                    smoothness,
                    spill,
                } => {
                    if let Some([r, g, b, _]) = parse_hex_rgba(color) {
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
                FilterEffect::Lut3D {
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
                FilterEffect::Shader {
                    source,
                    uniforms,
                    mix,
                    ..
                } if *mix > 0.004 => {
                    let wgsl_opt = source
                        .inline_code()
                        .map(ToOwned::to_owned)
                        .or_else(|| source.file_path().and_then(|p| std::fs::read_to_string(p).ok()));
                    if let Some(wgsl) = wgsl_opt {
                        let mut extra = [0.0_f32; 16];
                        let mut keys: Vec<&String> = uniforms.keys().collect();
                        keys.sort();
                        let mut eidx = 0usize;
                        for k in keys {
                            if eidx >= 16 {
                                break;
                            }
                            match uniforms.get(k) {
                                Some(rona_core::ShaderUniform::Float(v)) => {
                                    extra[eidx] = *v;
                                    eidx += 1;
                                }
                                Some(rona_core::ShaderUniform::Vec2(v)) if eidx + 2 <= 16 => {
                                    extra[eidx] = v[0];
                                    extra[eidx + 1] = v[1];
                                    eidx += 2;
                                }
                                Some(rona_core::ShaderUniform::Vec3(v)) if eidx + 3 <= 16 => {
                                    extra[eidx..eidx + 3].copy_from_slice(v);
                                    eidx += 3;
                                }
                                Some(rona_core::ShaderUniform::Vec4(v)) if eidx + 4 <= 16 => {
                                    extra[eidx..eidx + 4].copy_from_slice(v);
                                    eidx += 4;
                                }
                                Some(rona_core::ShaderUniform::Color(hex)) if eidx + 4 <= 16 => {
                                    if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                                        extra[eidx] = r as f32 / 255.0;
                                        extra[eidx + 1] = g as f32 / 255.0;
                                        extra[eidx + 2] = b as f32 / 255.0;
                                        extra[eidx + 3] = a as f32 / 255.0;
                                        eidx += 4;
                                    }
                                }
                                _ => {}
                            }
                        }
                        let frame_time = f32::from_bits(
                            self.current_frame_time_bits.load(Ordering::Relaxed),
                        );
                        let has_extra = wgsl.contains("@binding(2)");
                        let has_aux = wgsl.contains("@binding(3)");
                        all_passes.push(FilterPass::CustomShader {
                            wgsl,
                            params: [w as f32, h as f32, frame_time, mix.clamp(0.0, 1.0)],
                            extra,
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
            pool.ensure_f32_buffers(&self.device);
        }

        let wg_x = (w + 7) / 8;
        let wg_y = (h + 7) / 8;
        let mut src_in_pixel = true;

        let chunks: Vec<&[FilterPass]> = all_passes.chunks(MAX_FILTER_BATCH_PASSES).collect();
        let last_chunk_idx = chunks.len().saturating_sub(1);
        for (ci, chunk) in chunks.into_iter().enumerate() {
            let mut gauss_bg_a_to_b: Option<wgpu::BindGroup> = None;
            let mut gauss_bg_b_to_a: Option<wgpu::BindGroup> = None;

            for (slot, pass_item) in chunk.iter().enumerate() {
                let u_off = (slot as u64) * UNIFORM_STRIDE;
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
                        let (bgl, pipeline) = match pass_item {
                            FilterPass::Standard { .. } => {
                                (&self.pipelines.filters.0, &self.pipelines.filters.1)
                            }
                            FilterPass::ChromaKey { .. } => {
                                (&self.pipelines.chroma_key.0, &self.pipelines.chroma_key.1)
                            }
                            FilterPass::Lut3D { .. } => {
                                (&self.pipelines.lut3d.0, &self.pipelines.lut3d.1)
                            }
                            _ => unreachable!(),
                        };
                        self.queue
                            .write_buffer(&pool.param_buf, u_off, bytemuck::cast_slice(params));
                        self.queue
                            .write_buffer(&pool.extra_buf, u_off, bytemuck::cast_slice(extra));
                        let (src_buf, dst_buf) = if src_in_pixel {
                            (&pool.pixel_buf, &pool.aux_buf)
                        } else {
                            (&pool.aux_buf, &pool.pixel_buf)
                        };
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("rona_flt_bg"),
                            layout: bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: dst_buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: param_res,
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: extra_res,
                                },
                                wgpu::BindGroupEntry {
                                    binding: 3,
                                    resource: src_buf.as_entire_binding(),
                                },
                            ],
                        });
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_flt_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(pipeline);
                        cpass.set_bind_group(0, &bg, &[]);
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
                        if !src_in_pixel {
                            encoder.copy_buffer_to_buffer(&pool.aux_buf, 0, &pool.pixel_buf, 0, needed);
                            src_in_pixel = true;
                        }
                        if *has_aux {
                            encoder.copy_buffer_to_buffer(&pool.pixel_buf, 0, &pool.aux_buf, 0, needed);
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
                                resource: pool.pixel_buf.as_entire_binding(),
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
                                resource: pool.aux_buf.as_entire_binding(),
                            });
                        }
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("rona_clip_shader_bg"),
                            layout: &pipe.0,
                            entries: &entries,
                        });
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_clip_shader_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(&pipe.1);
                        cpass.set_bind_group(0, &bg, &[]);
                        cpass.dispatch_workgroups(wg_x, wg_y, 1);
                    }
                    FilterPass::Gauss {
                        op,
                        arg0,
                        extra,
                        src_is_a,
                    } => {
                        if !src_in_pixel {
                            encoder.copy_buffer_to_buffer(&pool.aux_buf, 0, &pool.pixel_buf, 0, needed);
                            src_in_pixel = true;
                        }
                        let params = [w as f32, h as f32, *op, *arg0];
                        self.queue
                            .write_buffer(&pool.param_buf, u_off, bytemuck::cast_slice(&params));
                        self.queue
                            .write_buffer(&pool.extra_buf, u_off, bytemuck::cast_slice(extra));
                        let (gauss_bgl, gauss_pipeline) =
                            (&self.pipelines.blur.0, &self.pipelines.blur.1);
                        let bg = if *src_is_a {
                            gauss_bg_a_to_b.get_or_insert_with(|| {
                                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("rona_gauss_bg_ab"),
                                    layout: gauss_bgl,
                                    entries: &[
                                        wgpu::BindGroupEntry {
                                            binding: 0,
                                            resource: pool.pixel_buf.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 1,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &pool.param_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(16),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 2,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &pool.extra_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(64),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 3,
                                            resource: pool.f32_buf_a.as_ref().unwrap().as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 4,
                                            resource: pool.f32_buf_b.as_ref().unwrap().as_entire_binding(),
                                        },
                                    ],
                                })
                            })
                        } else {
                            gauss_bg_b_to_a.get_or_insert_with(|| {
                                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("rona_gauss_bg_ba"),
                                    layout: gauss_bgl,
                                    entries: &[
                                        wgpu::BindGroupEntry {
                                            binding: 0,
                                            resource: pool.pixel_buf.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 1,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &pool.param_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(16),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 2,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &pool.extra_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(64),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 3,
                                            resource: pool.f32_buf_b.as_ref().unwrap().as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 4,
                                            resource: pool.f32_buf_a.as_ref().unwrap().as_entire_binding(),
                                        },
                                    ],
                                })
                            })
                        };
                        let dyn_off = u_off as u32;
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_gauss_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(gauss_pipeline);
                        cpass.set_bind_group(0, &*bg, &[dyn_off, dyn_off]);
                        cpass.dispatch_workgroups(wg_x, wg_y, 1);
                    }
                }
            }
            if !src_in_pixel {
                encoder.copy_buffer_to_buffer(&pool.aux_buf, 0, &pool.pixel_buf, 0, needed);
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
