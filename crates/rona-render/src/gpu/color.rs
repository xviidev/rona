use super::pool::{SLOT_AUX_PARAMS, UNIFORM_STRIDE};
use super::GpuEngine;
use rona_core::{BlendMode, FilterEffect};

impl GpuEngine {
    /// Uploads a straight-RGBA8 frame directly into `accum_buf` (base-video fast path, zero Vello).
    pub(crate) fn gpu_accum_upload_rgba(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        if rgba.len() < needed as usize {
            return Err("RGBA upload buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        self.queue.write_buffer(&pool.accum_buf, 0, &rgba[..needed as usize]);
        Ok(())
    }

    /// Uploads an NV12 frame and converts it to straight-RGBA8 in `accum_buf` directly on GPU.
    #[allow(dead_code)]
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
        let rgba_bytes = (w as u64) * (h as u64) * 4;
        if (nv12.len() as u64) < nv12_bytes {
            return Err("NV12 upload buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(rgba_bytes)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;

        let padded_len = ((nv12_bytes + 3) & !3) as usize;
        if nv12.len() >= padded_len {
            self.queue.write_buffer(&pool.pixel_buf, 0, &nv12[..padded_len]);
        } else {
            let mut padded = vec![0u8; padded_len];
            padded[..nv12_bytes as usize].copy_from_slice(&nv12[..nv12_bytes as usize]);
            self.queue.write_buffer(&pool.pixel_buf, 0, &padded);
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

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_nv12_to_rgba_bg"),
            layout: &self.pipelines.nv12_to_rgba.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: pool.pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pool.accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: u_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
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
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Uploads a straight-RGBA8 video frame to `pixel_buf`, runs `filters` in-place in VRAM,
    /// and composites directly onto `accum_buf` in a single `CommandEncoder` (zero CPU readback).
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
        let needed = (w as u64) * (h as u64) * 4;
        if rgba.len() < needed as usize {
            return Err("Filtered RGBA upload buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        self.queue
            .write_buffer(&pool.pixel_buf, 0, &rgba[..needed as usize]);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_upload_filtered_enc"),
            });
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, w, h, needed, filters);
        }
        if replace_accum && blend_mode == BlendMode::Normal && opacity >= 0.996 {
            encoder.copy_buffer_to_buffer(&pool.pixel_buf, 0, &pool.accum_buf, 0, needed);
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
}
