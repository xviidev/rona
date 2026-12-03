use super::copy_tex;
use super::pool::{SLOT_AUX_PARAMS, UNIFORM_STRIDE};
use super::GpuEngine;
use rona_core::{BlendMode, FilterEffect};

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
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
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
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;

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
