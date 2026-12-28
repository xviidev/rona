use super::pool::{aligned_rgba_bpr, DIRTY_PARAM0, SLOT_AUX_PARAMS, SLOT_COMPOSITE, UNIFORM_STRIDE};
use super::GpuEngine;
use crate::target::{AsyncExportTicket, ExportFormat};
use std::sync::atomic::Ordering;

fn strip_row_padding_into(
    data: &[u8],
    unpadded_bpr: u32,
    padded_bpr: u32,
    height: u32,
    dst: &mut Vec<u8>,
) {
    let ub = unpadded_bpr as usize;
    let pb = padded_bpr as usize;
    let h = height as usize;
    let total = ub * h;
    dst.clear();
    if dst.capacity() < total {
        dst.reserve(total - dst.capacity());
    }
    if pb == ub {
        dst.extend_from_slice(&data[..total]);
    } else {
        for row in 0..h {
            let start = row * pb;
            dst.extend_from_slice(&data[start..start + ub]);
        }
    }
}

fn strip_row_padding(data: &[u8], unpadded_bpr: u32, padded_bpr: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((unpadded_bpr as usize) * (height as usize));
    strip_row_padding_into(data, unpadded_bpr, padded_bpr, height, &mut out);
    out
}

impl GpuEngine {
    /// Copies `accum` directly into an existing `wgpu::TextureView` (`Rgba8Unorm`, premultiplied) — zero CPU readback.
    pub(crate) fn gpu_accum_copy_to_texture_view(
        &self,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.prepare_batched_slots(&self.queue, DIRTY_PARAM0);
        let params: [f32; 4] = [w as f32, h as f32, 1.0, 0.0];
        self.queue
            .write_buffer(&pool.param_buf, 0, bytemuck::cast_slice(&params));
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_straight_to_premul_bg"),
            layout: &self.pipelines.straight_to_premul_tex.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pool.current_accum().view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(target_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: 0,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut encoder = pool.take_batched_encoder_or_create(&self.device, "rona_straight_to_premul_enc");
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_straight_to_premul_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.straight_to_premul_tex.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders a `vello::Scene` directly into an existing `wgpu::TextureView` (zero-alloc, zero-copy).
    pub(crate) fn render_vello_scene_into_texture_view(
        &self,
        scene: &vello::Scene,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        base_color: [f64; 4],
        aa_config: vello::AaConfig,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let to_u8 = |c: f64| -> u8 { (c.clamp(0.0, 1.0) * 255.0).round() as u8 };
        let color = vello::peniko::Color::from_rgba8(
            to_u8(base_color[0]),
            to_u8(base_color[1]),
            to_u8(base_color[2]),
            to_u8(base_color[3]),
        );

        let _op = self.lock_op();
        let mut renderer = self
            .vello_renderer
            .lock()
            .map_err(|_| "Vello renderer lock poisoned".to_string())?;
        renderer
            .render_to_texture(
                &self.device,
                &self.queue,
                scene,
                target_view,
                &vello::RenderParams {
                    base_color: color,
                    width: w,
                    height: h,
                    antialiasing_method: aa_config,
                },
            )
            .map_err(|e| format!("Vello texture view render error: {e:?}"))
    }

    /// Allocates a new `Rgba8Unorm` texture and renders `scene` into it (zero CPU readback).
    pub(crate) fn create_output_texture(&self, width: u32, height: u32) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rona_preview_output"),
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
                | wgpu::TextureUsages::COPY_SRC,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
        })
    }

    /// Synchronous single final readback of `accum` texture as straight RGBA8.
    pub(crate) fn gpu_accum_finish_rgba(&self, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let w = width.max(1);
        let h = height.max(1);
        let unpadded_bpr = w * 4;
        let padded_bpr = aligned_rgba_bpr(w);
        let copy_len = (padded_bpr as u64) * (h as u64);
        let _op = self.lock_op();
        self.record_readback();
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        let mut encoder = pool.take_batched_encoder_or_create(&self.device, "rona_accum_finish_enc");
        encoder.copy_texture_to_buffer(
            pool.current_accum().tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &pool.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let sub_idx = self.queue.submit(Some(encoder.finish()));

        let slice = pool.readback.slice(..copy_len);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub_idx),
                timeout: None,
            })
            .map_err(|e| format!("wgpu readback poll error: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("wgpu readback recv error: {e}"))?
            .map_err(|e| format!("wgpu readback map error: {e:?}"))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("wgpu readback mapped_range error: {e:?}"))?;
        let out = strip_row_padding(&data, unpadded_bpr, padded_bpr, h);
        drop(data);
        pool.readback.unmap();
        Ok(out)
    }

    /// Synchronous single final readback of a `vello::Scene` as straight RGBA8.
    pub(crate) fn render_vello_scene_rgba(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: vello::peniko::Color,
    ) -> Result<Vec<u8>, String> {
        let w = width.max(1);
        let h = height.max(1);
        let unpadded_bpr = w * 4;
        let padded_bpr = aligned_rgba_bpr(w);
        let copy_len = (padded_bpr as u64) * (h as u64);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        self.record_readback();
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_vello_rgba_enc"),
            });
        self.encode_vello_into_pixel_tex(&mut encoder, pool, scene, w, h, base_color)?;
        encoder.copy_texture_to_buffer(
            pool.pixel_tex.tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &pool.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let sub_idx = self.queue.submit(Some(encoder.finish()));

        let slice = pool.readback.slice(..copy_len);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub_idx),
                timeout: None,
            })
            .map_err(|e| format!("wgpu vello readback poll error: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("wgpu vello readback recv error: {e}"))?
            .map_err(|e| format!("wgpu vello readback map error: {e:?}"))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("wgpu vello readback mapped_range error: {e:?}"))?;
        let out = strip_row_padding(&data, unpadded_bpr, padded_bpr, h);
        drop(data);
        pool.readback.unmap();
        Ok(out)
    }

    /// Submits an async export readback (NV12 or RGBA8) into `readback_ring[slot]` WITHOUT blocking.
    /// Stores `wgpu::SubmissionIndex` in `AsyncExportTicket` so `collect_export_async` waits
    /// specifically for frame `N-1` while GPU encodes frame `N` in parallel.
    pub(crate) fn submit_export_async(
        &self,
        slot: usize,
        from_accum: bool,
        scene_opt: Option<(&vello::Scene, vello::peniko::Color)>,
        width: u32,
        height: u32,
        format: ExportFormat,
    ) -> Result<AsyncExportTicket, String> {
        let slot_idx = slot % 3;
        let w = width.max(1);
        let h = height.max(1);
        if matches!(format, ExportFormat::Nv12 { .. }) && (!w.is_multiple_of(4) || !h.is_multiple_of(2)) {
            return Err(format!(
                "NV12 requires width % 4 == 0 and height % 2 == 0, got {w}x{h}"
            ));
        }

        let unpadded_bpr = w * 4;
        let padded_bpr = aligned_rgba_bpr(w);
        let byte_len = match format {
            ExportFormat::Rgba8 => (padded_bpr as u64) * (h as u64),
            ExportFormat::Nv12 { .. } => (w as u64) * (h as u64) * 3 / 2,
        };

        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        self.record_readback();

        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        if scene_opt.is_some() {
            pool.flush_pending_encoder(&self.queue);
        } else if matches!(format, ExportFormat::Nv12 { .. }) {
            pool.prepare_batched_slots(&self.queue, DIRTY_PARAM0);
        }
        let mut encoder = if scene_opt.is_some() {
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_export_async_enc"),
                })
        } else {
            pool.take_batched_encoder_or_create(&self.device, "rona_export_async_enc")
        };

        if let Some((scene, base_color)) = scene_opt {
            self.encode_vello_into_pixel_tex(&mut encoder, pool, scene, w, h, base_color)?;
        }

        match format {
            ExportFormat::Rgba8 => {
                let src_tex = if from_accum {
                    &pool.current_accum().tex
                } else {
                    &pool.pixel_tex.tex
                };
                encoder.copy_texture_to_buffer(
                    src_tex.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &pool.readback_ring[slot_idx],
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded_bpr),
                            rows_per_image: Some(h),
                        },
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
            }
            ExportFormat::Nv12 { bt709 } => {
                let bt_flag = if bt709 { 1.0_f32 } else { 0.0_f32 };
                let params: [f32; 4] = [w as f32, h as f32, bt_flag, 0.0];
                self.queue
                    .write_buffer(&pool.param_buf, 0, bytemuck::cast_slice(&params));

                let bg = if from_accum {
                    pool.bg_nv12_from_accum()
                } else {
                    &pool.bg_nv12_from_pixel
                };
                let w4 = w / 4;
                let h2 = h / 2;

                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_nv12_async_fused"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.pipelines.rgba_to_nv12.1);
                    pass.set_bind_group(0, bg, &[]);
                    pass.dispatch_workgroups(w4.div_ceil(8), h2.div_ceil(8), 1);
                }
                encoder.copy_buffer_to_buffer(
                    &pool.nv12_out_buf,
                    0,
                    &pool.readback_ring[slot_idx],
                    0,
                    byte_len,
                );
            }
        }

        let submission_index = self.queue.submit(Some(encoder.finish()));

        let rb_buf = pool.readback_ring[slot_idx].clone();
        let slice = rb_buf.slice(..byte_len);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::Poll);

        Ok(AsyncExportTicket {
            slot: slot_idx,
            format,
            byte_len,
            unpadded_bpr,
            padded_bpr,
            height: h,
            submission_index: Some(submission_index),
            rx: Some(rx),
            pre_encoded: None,
            readback_buf: Some(rb_buf),
        })
    }

    /// Fused 1-submit export path: uploads NV12 -> `nv12_overlay_nv12` (1-pass fast-skip) or
    /// `nv12_to_rgba` -> `overlay_cache_tex` -> `rgba_to_nv12` (or RGBA8) -> `readback_ring[slot]`
    /// in ONE `CommandEncoder` and ONE `queue.submit()`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn submit_export_nv12_fused_cached_overlay(
        &self,
        slot: usize,
        nv12: &[u8],
        src_bt709: bool,
        src_tv_range: bool,
        overlay_key: Option<u64>,
        width: u32,
        height: u32,
        format: ExportFormat,
    ) -> Result<AsyncExportTicket, String> {
        let slot_idx = slot % 3;
        let w = width.max(4);
        let h = height.max(2);
        let nv12_bytes = (w as u64) * (h as u64) * 3 / 2;
        if (nv12.len() as u64) < nv12_bytes {
            return Err("Fused NV12 upload buffer too small".to_string());
        }
        let unpadded_bpr = w * 4;
        let padded_bpr = aligned_rgba_bpr(w);
        let byte_len = match format {
            ExportFormat::Rgba8 => (padded_bpr as u64) * (h as u64),
            ExportFormat::Nv12 { .. } => nv12_bytes,
        };

        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        self.record_readback();

        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);

        let padded_len = ((nv12_bytes + 3) & !3) as usize;
        if nv12.len() >= padded_len {
            self.queue.write_buffer(&pool.nv12_in_buf, 0, &nv12[..padded_len]);
        } else {
            let mut padded = vec![0u8; padded_len];
            padded[..nv12_bytes as usize].copy_from_slice(&nv12[..nv12_bytes as usize]);
            self.queue.write_buffer(&pool.nv12_in_buf, 0, &padded);
        }

        let aux_off = SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let in_params: [f32; 4] = [
            w as f32,
            h as f32,
            if src_bt709 { 1.0 } else { 0.0 },
            if src_tv_range { 1.0 } else { 0.0 },
        ];
        self.queue
            .write_buffer(&pool.param_buf, aux_off, bytemuck::cast_slice(&in_params));

        let use_overlay = overlay_key.is_some_and(|k| {
            pool.overlay_cache_key == Some((k, w, h)) && pool.bg_comp_ov_a_to_b.is_some()
        });
        if use_overlay {
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            let comp_params: [f32; 4] = [w as f32, h as f32, 1.0, 0.0];
            let clear_col: [f32; 4] = [0.0; 4];
            self.queue
                .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&comp_params));
            self.queue
                .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&clear_col));
        }

        if let ExportFormat::Nv12 { bt709 } = format {
            let out_params: [f32; 4] = [w as f32, h as f32, if bt709 { 1.0 } else { 0.0 }, 0.0];
            self.queue
                .write_buffer(&pool.param_buf, 0, bytemuck::cast_slice(&out_params));
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_fused_1submit_export_enc"),
            });

        // Fast 1-pass NV12 + cached RGBA overlay texture -> NV12 (fast-skips ~90% transparent 4x2 blocks!)
        let direct_1pass = matches!(format, ExportFormat::Nv12 { bt709 } if bt709 == src_bt709)
            && src_tv_range
            && use_overlay
            && pool.bg_nv12_overlay.is_some();

        if direct_1pass {
            let bg_nv12_ov = pool.bg_nv12_overlay.as_ref().unwrap();
            let w4 = w / 4;
            let h2 = h / 2;
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_1pass_nv12_overlay_nv12"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipelines.nv12_overlay_nv12.1);
                pass.set_bind_group(0, bg_nv12_ov, &[]);
                pass.dispatch_workgroups(w4.div_ceil(8), h2.div_ceil(8), 1);
            }
            encoder.copy_buffer_to_buffer(
                &pool.nv12_out_buf,
                0,
                &pool.readback_ring[slot_idx],
                0,
                byte_len,
            );
            self.overlay_cache_hits.fetch_add(1, Ordering::Relaxed);
        } else {
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_fused_nv12_to_rgba"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
                pass.set_bind_group(0, pool.bg_nv12_to_accum(), &[]);
                pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
            }

            if use_overlay {
                {
                    let bg_ov = if pool.accum_is_a {
                        pool.bg_comp_ov_a_to_b.as_ref().unwrap()
                    } else {
                        pool.bg_comp_ov_b_to_a.as_ref().unwrap()
                    };
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_fused_overlay_hit"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.pipelines.composite.1);
                    pass.set_bind_group(0, bg_ov, &[]);
                    pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
                }
                pool.flip_accum();
                self.overlay_cache_hits.fetch_add(1, Ordering::Relaxed);
            }

            match format {
                ExportFormat::Rgba8 => {
                    encoder.copy_texture_to_buffer(
                        pool.current_accum().tex.as_image_copy(),
                        wgpu::TexelCopyBufferInfo {
                            buffer: &pool.readback_ring[slot_idx],
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(padded_bpr),
                                rows_per_image: Some(h),
                            },
                        },
                        wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                ExportFormat::Nv12 { .. } => {
                    let w4 = w / 4;
                    let h2 = h / 2;
                    {
                        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_fused_rgba_to_nv12"),
                            timestamp_writes: None,
                        });
                        pass.set_pipeline(&self.pipelines.rgba_to_nv12.1);
                        pass.set_bind_group(0, pool.bg_nv12_from_accum(), &[]);
                        pass.dispatch_workgroups(w4.div_ceil(8), h2.div_ceil(8), 1);
                    }
                    encoder.copy_buffer_to_buffer(
                        &pool.nv12_out_buf,
                        0,
                        &pool.readback_ring[slot_idx],
                        0,
                        byte_len,
                    );
                }
            }
        }

        let submission_index = self.queue.submit(Some(encoder.finish()));

        let rb_buf = pool.readback_ring[slot_idx].clone();
        let slice = rb_buf.slice(..byte_len);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::Poll);

        Ok(AsyncExportTicket {
            slot: slot_idx,
            format,
            byte_len,
            unpadded_bpr,
            padded_bpr,
            height: h,
            submission_index: Some(submission_index),
            rx: Some(rx),
            pre_encoded: None,
            readback_buf: Some(rb_buf),
        })
    }

    /// Waits for the exact `submission_index` in `ticket` and writes the mapped export bytes into `dst`,
    /// reusing `dst`'s heap allocation across frames.
    pub(crate) fn collect_export_async_into(
        &self,
        ticket: AsyncExportTicket,
        dst: &mut Vec<u8>,
    ) -> Result<(), String> {
        if let Some(pre) = ticket.pre_encoded {
            let len = (ticket.byte_len as usize).min(pre.len());
            dst.clear();
            dst.extend_from_slice(&pre[..len]);
            return Ok(());
        }
        let sub_idx = ticket.submission_index.ok_or("Missing submission_index")?;
        let rx = ticket.rx.ok_or("Missing map_async receiver")?;
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub_idx),
                timeout: None,
            })
            .map_err(|e| format!("wgpu async poll error: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("wgpu async recv error: {e}"))?
            .map_err(|e| format!("wgpu async map_async error: {e:?}"))?;
        let rb = if let Some(buf) = ticket.readback_buf {
            buf
        } else {
            let guard = self
                .pool
                .lock()
                .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
            let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
            pool.readback_ring[ticket.slot % 3].clone()
        };
        let slice = rb.slice(..ticket.byte_len);
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("wgpu async mapped_range error: {e:?}"))?;
        match ticket.format {
            ExportFormat::Rgba8 => {
                strip_row_padding_into(&data, ticket.unpadded_bpr, ticket.padded_bpr, ticket.height, dst);
            }
            ExportFormat::Nv12 { .. } => {
                let len = (ticket.byte_len as usize).min(data.len());
                dst.clear();
                dst.extend_from_slice(&data[..len]);
            }
        }
        drop(data);
        rb.unmap();
        Ok(())
    }

    /// Waits for the exact `submission_index` in `ticket` and returns the mapped export bytes.
    pub(crate) fn collect_export_async(&self, ticket: AsyncExportTicket) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(ticket.byte_len as usize);
        self.collect_export_async_into(ticket, &mut out)?;
        Ok(out)
    }

    pub(crate) fn record_readback(&self) {
        self.readback_count.fetch_add(1, Ordering::Relaxed);
    }
}
