//! GPU-resident overlay texture cache (single-layer and static/dynamic split).

use super::pool::{SLOT_COMPOSITE, UNIFORM_STRIDE};
use super::{copy_tex, GpuEngine};
use std::sync::atomic::Ordering;

impl GpuEngine {
    /// Records `key` as observed for `(width, height)` and returns `true` if the exact same key
    /// was already seen on the previous frame (meaning the overlay stack is static and worth
    /// capturing into `overlay_cache_tex`, rather than animating every frame).
    pub(crate) fn should_capture_overlay_cache(&self, key: u64, width: u32, height: u32) -> bool {
        let w = width.max(1);
        let h = height.max(1);
        let cur = (key, w, h);
        let Ok(mut guard) = self.pool.lock() else {
            return false;
        };
        let Some(pool) = guard.as_mut() else {
            return false;
        };
        let is_repeated = pool.overlay_cache_last_seen == Some(cur);
        pool.overlay_cache_last_seen = Some(cur);
        is_repeated
    }

    /// Checks whether `overlay_cache_tex` currently holds `(key, w, h)` without submitting any GPU work.
    pub(crate) fn has_cached_overlay(&self, key: u64, width: u32, height: u32) -> bool {
        let w = width.max(1);
        let h = height.max(1);
        self.pool
            .lock()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|p| {
                    p.overlay_cache_key == Some((key, w, h)) && p.bg_comp_ov_a_to_b.is_some()
                })
            })
            .unwrap_or(false)
    }

    /// If `overlay_cache_tex` already holds the rendered overlay for `(key, w, h)`,
    /// composites it directly onto `accum` in 1 compute pass and returns `Ok(true)`.
    pub(crate) fn gpu_accum_composite_cached_overlay(
        &self,
        key: u64,
        width: u32,
        height: u32,
    ) -> Result<bool, String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);
        if pool.overlay_cache_key != Some((key, w, h)) {
            return Ok(false);
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_overlay_cache_hit_enc"),
            });
        if pool.accum_is_opaque {
            let Some(ref bg_hw) = pool.bg_hw_blend_overlay else {
                return Ok(false);
            };
            self.encode_hw_blend_onto_accum(&mut encoder, pool, bg_hw, 1.0, false, 0, 0, w, h);
        } else {
            let bg = if pool.accum_is_a {
                pool.bg_comp_ov_a_to_b.as_ref()
            } else {
                pool.bg_comp_ov_b_to_a.as_ref()
            };
            let Some(bg) = bg else {
                return Ok(false);
            };
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            let params: [f32; 4] = [w as f32, h as f32, 1.0, 0.0];
            let clear_col: [f32; 4] = [0.0; 4];
            self.queue
                .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
            self.queue
                .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&clear_col));
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_overlay_cache_hit_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipelines.composite.1);
                pass.set_bind_group(0, bg, &[]);
                pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
            }
            pool.flip_accum();
        }
        self.queue.submit(Some(encoder.finish()));
        self.overlay_cache_hits.fetch_add(1, Ordering::Relaxed);
        Ok(true)
    }

    /// Saves `accum` -> `tr_save_tex` and clears `accum` to transparent so overlay items
    /// can be rendered in isolation and then cached in `overlay_cache_tex`.
    pub(crate) fn gpu_overlay_cache_begin(&self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);
        pool.ensure_tr_save_tex(&self.device);
        pool.ensure_overlay_cache(&self.device, &self.pipelines);
        pool.tr_save_is_opaque = pool.accum_is_opaque;
        pool.accum_is_opaque = false;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_overlay_cache_begin_enc"),
            });
        copy_tex(
            &mut encoder,
            &pool.current_accum().tex,
            &pool.tr_save_tex.as_ref().unwrap().tex,
            w,
            h,
        );
        self.encode_composite_pixel_over_accum(&mut encoder, pool, w, h, 1.0, 99, [0.0; 4]);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Saves `accum` into `tr_save_tex` and initializes `accum` from `static_overlay_tex`
    /// if `static_key` hits (returning `Ok(true)` so static logo+shadow items are skipped!).
    pub(crate) fn gpu_overlay_cache_begin_with_static(
        &self,
        static_key: u64,
        width: u32,
        height: u32,
    ) -> Result<bool, String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);
        pool.ensure_tr_save_tex(&self.device);
        pool.ensure_overlay_cache(&self.device, &self.pipelines);
        pool.ensure_static_overlay_tex(&self.device);
        pool.tr_save_is_opaque = pool.accum_is_opaque;
        pool.accum_is_opaque = false;
        let static_hit = pool.static_overlay_key == Some((static_key, w, h));
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_overlay_cache_begin_static_enc"),
            });
        copy_tex(
            &mut encoder,
            &pool.current_accum().tex,
            &pool.tr_save_tex.as_ref().unwrap().tex,
            w,
            h,
        );
        if static_hit {
            copy_tex(
                &mut encoder,
                &pool.static_overlay_tex.as_ref().unwrap().tex,
                &pool.current_accum().tex,
                w,
                h,
            );
        } else {
            self.encode_composite_pixel_over_accum(&mut encoder, pool, w, h, 1.0, 99, [0.0; 4]);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(static_hit)
    }

    /// Snapshots the rendered static overlay prefix (e.g. logo + shadow) from `accum` into `static_overlay_tex`.
    pub(crate) fn gpu_overlay_cache_save_static(
        &self,
        static_key: u64,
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
        pool.flush_pending_encoder(&self.queue);
        pool.ensure_static_overlay_tex(&self.device);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_overlay_cache_save_static_enc"),
            });
        copy_tex(
            &mut encoder,
            &pool.current_accum().tex,
            &pool.static_overlay_tex.as_ref().unwrap().tex,
            w,
            h,
        );
        pool.static_overlay_key = Some((static_key, w, h));
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Captures rendered overlay from `accum` into `overlay_cache_tex`, restores `tr_save_tex`
    /// back into `accum`, and composites `overlay_cache_tex` over `accum` in 1 encoder.
    pub(crate) fn gpu_overlay_cache_finish_and_composite(
        &self,
        key: u64,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.flush_pending_encoder(&self.queue);

        let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let params: [f32; 4] = [w as f32, h as f32, 1.0, 0.0];
        let clear_col: [f32; 4] = [0.0; 4];
        self.queue
            .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&clear_col));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_overlay_cache_finish_enc"),
            });
        {
            let ov_tex = pool
                .overlay_cache_tex
                .as_ref()
                .ok_or("overlay_cache_tex missing")?;
            let save_tex = pool.tr_save_tex.as_ref().ok_or("tr_save_tex missing")?;
            copy_tex(&mut encoder, &pool.current_accum().tex, &ov_tex.tex, w, h);
            copy_tex(&mut encoder, &save_tex.tex, &pool.current_accum().tex, w, h);
        }
        pool.accum_is_opaque = pool.tr_save_is_opaque;
        if pool.accum_is_opaque {
            let bg_hw = pool
                .bg_hw_blend_overlay
                .as_ref()
                .ok_or("bg_hw_blend_overlay missing")?;
            self.encode_hw_blend_onto_accum(&mut encoder, pool, bg_hw, 1.0, false, 0, 0, w, h);
        } else {
            {
                let bg = if pool.accum_is_a {
                    pool.bg_comp_ov_a_to_b.as_ref()
                } else {
                    pool.bg_comp_ov_b_to_a.as_ref()
                }
                .ok_or("bg_comp_ov missing")?;
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_overlay_cache_finish_comp"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipelines.composite.1);
                pass.set_bind_group(0, bg, &[]);
                pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
            }
            pool.flip_accum();
        }
        pool.overlay_cache_key = Some((key, w, h));
        self.queue.submit(Some(encoder.finish()));
        self.overlay_cache_misses.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

}
