pub(crate) mod color;
pub(crate) mod filters;
pub(crate) mod glyph_atlas;
pub(crate) mod masks;
pub(crate) mod pipelines;
pub(crate) mod pool;
pub(crate) mod readback;
pub(crate) mod transitions;

use pipelines::{
    block_on_sync, compile_custom_pipeline, validate_wgsl_source, BuiltinPipelines,
    PipelineLruCache,
};
use pool::{GpuSurfacePool, VelloTargetPool, SLOT_COMPOSITE, SLOT_TEX_COPY, UNIFORM_STRIDE};
use rona_core::{BlendMode, FilterEffect};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Copies a `w x h` region from `src` texture to `dst` texture on the GPU (zero CPU involvement).
pub(crate) fn copy_tex(
    encoder: &mut wgpu::CommandEncoder,
    src: &wgpu::Texture,
    dst: &wgpu::Texture,
    w: u32,
    h: u32,
) {
    encoder.copy_texture_to_texture(
        src.as_image_copy(),
        dst.as_image_copy(),
        wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
    );
}

/// Isolated per-session GPU rendering engine (`wgpu` + `vello` + `GpuSurfacePool`).
/// Owns zero global state (`OnceLock` free).
pub(crate) struct GpuEngine {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) vello_renderer: Mutex<vello::Renderer>,
    pub(crate) pipelines: BuiltinPipelines,
    pub(crate) custom_pipelines: Mutex<PipelineLruCache>,
    pub(crate) pool: Mutex<Option<GpuSurfacePool>>,
    pub(crate) vello_targets: Mutex<VelloTargetPool>,
    pub(crate) op_lock: Mutex<()>,
    pub(crate) noise_seed: AtomicU64,
    pub(crate) readback_count: AtomicU64,
    pub(crate) overlay_cache_hits: AtomicU64,
    pub(crate) overlay_cache_misses: AtomicU64,
    pub(crate) current_frame_time_bits: std::sync::atomic::AtomicU32,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) wgsl_file_cache: Mutex<
        std::collections::HashMap<
            String,
            (std::time::Instant, Option<std::time::SystemTime>, String),
        >,
    >,
}

impl GpuEngine {
    /// Asynchronous headless GPU initialization — required for WebGPU (`wasm32`) and async runtimes.
    pub(crate) async fn new_headless_async() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
        {
            Ok(a) => a,
            Err(_) => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                    apply_limit_buckets: false,
                })
                .await
                .map_err(|e| format!("No wgpu adapter available: {e:?}"))?,
        };

        let info = adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu {
            tracing::warn!(
                "rona-render headless memakai SOFTWARE CPU adapter: {} (backend={:?}, driver={} {}) — performa render akan jauh lebih lambat dari GPU hardware!",
                info.name,
                info.backend,
                info.driver,
                info.driver_info
            );
        } else {
            tracing::info!(
                "rona-render headless GPU adapter: {} (type={:?}, backend={:?}, driver={} {})",
                info.name,
                info.device_type,
                info.backend,
                info.driver,
                info.driver_info
            );
        }

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("rona_render_wgpu"),
                required_features: wgpu::Features::empty(),
                required_limits: adapter.limits(),
                memory_hints: Default::default(),
                trace: Default::default(),
                experimental_features: Default::default(),
            })
            .await
            .map_err(|e| format!("Failed to create wgpu device: {e:?}"))?;

        Self::from_device_queue(device, queue)
    }

    pub(crate) fn new_headless() -> Result<Self, String> {
        #[cfg(target_arch = "wasm32")]
        {
            return Err("On wasm32/WebGPU, use RenderContext::new_headless_async() or RenderContext::from_wgpu()".to_string());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            block_on_sync(Self::new_headless_async())
        }
    }

    pub(crate) fn from_device_queue(
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Result<Self, String> {
        let vello_renderer = vello::Renderer::new(
            &device,
            vello::RendererOptions {
                use_cpu: false,
                antialiasing_support: vello::AaSupport::area_only(),
                num_init_threads: std::num::NonZeroUsize::new(1),
                pipeline_cache: None,
            },
        )
        .map_err(|e| format!("Failed to initialize Vello renderer: {e:?}"))?;

        let pipelines = BuiltinPipelines::new(&device);

        Ok(Self {
            device,
            queue,
            vello_renderer: Mutex::new(vello_renderer),
            pipelines,
            custom_pipelines: Mutex::new(PipelineLruCache::new()),
            pool: Mutex::new(None),
            vello_targets: Mutex::new(VelloTargetPool::new()),
            op_lock: Mutex::new(()),
            noise_seed: AtomicU64::new(1),
            readback_count: AtomicU64::new(0),
            overlay_cache_hits: AtomicU64::new(0),
            overlay_cache_misses: AtomicU64::new(0),
            current_frame_time_bits: std::sync::atomic::AtomicU32::new(0),
            #[cfg(not(target_arch = "wasm32"))]
            wgsl_file_cache: Mutex::new(std::collections::HashMap::new()),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn read_wgsl_file_cached(&self, path: &str) -> Option<String> {
        let now = std::time::Instant::now();
        if let Ok(mut cache) = self.wgsl_file_cache.lock() {
            if let Some((checked, mtime, src)) = cache.get_mut(path) {
                if now.duration_since(*checked) < std::time::Duration::from_secs(2) {
                    return Some(src.clone());
                }
                let cur_mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
                if cur_mtime == *mtime {
                    *checked = now;
                    return Some(src.clone());
                }
            }
        }
        let src = std::fs::read_to_string(path).ok()?;
        let cur_mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        if let Ok(mut cache) = self.wgsl_file_cache.lock() {
            if cache.len() >= 64 {
                cache.clear();
            }
            cache.insert(path.to_string(), (now, cur_mtime, src.clone()));
        }
        Some(src)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn read_wgsl_file_cached(&self, _path: &str) -> Option<String> {
        None
    }

    pub(crate) fn readback_count(&self) -> u64 {
        self.readback_count.load(Ordering::Relaxed)
    }

    pub(crate) fn overlay_cache_stats(&self) -> (u64, u64) {
        (
            self.overlay_cache_hits.load(Ordering::Relaxed),
            self.overlay_cache_misses.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn validate_wgsl(&self, source: &str) -> Result<(), String> {
        validate_wgsl_source(source, Some(&self.device))
    }

    pub(crate) fn validate_wgsl_static(source: &str) -> Result<(), String> {
        validate_wgsl_source(source, None)
    }

    pub(crate) fn trim_scratch_buffers(&self) {
        let _op = self.lock_op();
        if let Ok(mut guard) = self.pool.lock() {
            *guard = None;
        }
        if let Ok(mut targets) = self.vello_targets.lock() {
            targets.clear();
        }
        if let Ok(mut cache) = self.custom_pipelines.lock() {
            cache.clear();
        }
    }

    pub(crate) fn lock_op(&self) -> std::sync::MutexGuard<'_, ()> {
        self.op_lock.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Ensures the pooled 2D `wgpu::Texture`s are at least `width x height` (never shrinks to avoid thrashing).
    pub(crate) fn ensure_pool(&self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let (needs_alloc, alloc_w, alloc_h) = match guard.as_ref() {
            Some(p) if p.width >= w && p.height >= h => (false, p.width, p.height),
            Some(p) => (true, p.width.max(w), p.height.max(h)),
            None => (true, w, h),
        };
        if needs_alloc {
            *guard = Some(GpuSurfacePool::allocate(
                &self.device,
                &self.pipelines,
                alloc_w,
                alloc_h,
            ));
        }
        Ok(())
    }

    pub(crate) fn get_or_compile_pipeline(
        &self,
        wgsl_source: &str,
        has_extra_binding: bool,
        has_aux_binding: bool,
        has_src_a_binding: bool,
    ) -> Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)> {
        let mut guard = self
            .custom_pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        compile_custom_pipeline(
            &self.device,
            &mut guard,
            wgsl_source,
            has_extra_binding,
            has_aux_binding,
            has_src_a_binding,
        )
    }

    pub(crate) fn blend_mode_to_u32(mode: BlendMode) -> u32 {
        match mode {
            BlendMode::Normal => 0,
            BlendMode::Multiply => 1,
            BlendMode::Screen => 2,
            BlendMode::Overlay => 3,
            BlendMode::Darken => 4,
            BlendMode::Lighten => 5,
            BlendMode::ColorDodge => 6,
            BlendMode::ColorBurn => 7,
            BlendMode::HardLight => 8,
            BlendMode::SoftLight => 9,
            BlendMode::Difference => 10,
            BlendMode::Exclusion => 11,
            BlendMode::Hue => 12,
            BlendMode::Saturation => 13,
            BlendMode::Color => 14,
            BlendMode::Luminosity => 15,
            BlendMode::PlusLighter => 16,
        }
    }

    /// Custom-WGSL bridge: packs `src_view` (`Rgba8Unorm`) into linear `dst_buf` (`array<u32>`).
    pub(crate) fn encode_tex_to_buf(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &GpuSurfacePool,
        src_view: &wgpu::TextureView,
        dst_buf: &wgpu::Buffer,
        w: u32,
        h: u32,
    ) {
        let off = SLOT_TEX_COPY * UNIFORM_STRIDE;
        let dims: [f32; 4] = [w as f32, h as f32, 0.0, 0.0];
        self.queue
            .write_buffer(&pool.param_buf, off, bytemuck::cast_slice(&dims));
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_tex_to_buf_bg"),
            layout: &self.pipelines.tex_to_buf.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: dst_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rona_tex_to_buf_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipelines.tex_to_buf.1);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
    }

    /// Custom-WGSL bridge: unpacks linear `src_buf` (`array<u32>`) into `dst_view` (`Rgba8Unorm`).
    pub(crate) fn encode_buf_to_straight_tex(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &GpuSurfacePool,
        src_buf: &wgpu::Buffer,
        dst_view: &wgpu::TextureView,
        w: u32,
        h: u32,
    ) {
        let off = SLOT_TEX_COPY * UNIFORM_STRIDE;
        let dims: [f32; 4] = [w as f32, h as f32, 0.0, 0.0];
        self.queue
            .write_buffer(&pool.param_buf, off, bytemuck::cast_slice(&dims));
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_buf_to_straight_tex_bg"),
            layout: &self.pipelines.buf_to_straight_tex.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: src_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(dst_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rona_buf_to_straight_tex_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipelines.buf_to_straight_tex.1);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
    }

    /// Renders `scene` into a pooled Vello texture and encodes `tex_to_straight` -> `pool.pixel_tex`.
    pub(crate) fn encode_vello_into_pixel_tex(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &GpuSurfacePool,
        scene: &vello::Scene,
        w: u32,
        h: u32,
        base_color: vello::peniko::Color,
    ) -> Result<(), String> {
        let mut targets = self
            .vello_targets
            .lock()
            .map_err(|_| "Vello target pool lock poisoned".to_string())?;
        let view = targets.get_or_create(&self.device, w, h);
        {
            let mut renderer = self
                .vello_renderer
                .lock()
                .map_err(|_| "Vello renderer lock poisoned".to_string())?;
            renderer
                .render_to_texture(
                    &self.device,
                    &self.queue,
                    scene,
                    view,
                    &vello::RenderParams {
                        base_color,
                        width: w,
                        height: h,
                        antialiasing_method: vello::AaConfig::Area,
                    },
                )
                .map_err(|e| format!("Vello render error: {e:?}"))?;
        }

        let tex_off = SLOT_TEX_COPY * UNIFORM_STRIDE;
        let dims: [f32; 4] = [w as f32, h as f32, 0.0, 0.0];
        self.queue
            .write_buffer(&pool.param_buf, tex_off, bytemuck::cast_slice(&dims));

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_tex_to_straight_bg"),
            layout: &self.pipelines.tex_to_straight.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&pool.pixel_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: tex_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rona_tex_to_straight_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipelines.tex_to_straight.1);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        Ok(())
    }

    /// Hardware RenderPass SrcOver alpha-blending directly onto an opaque `current_accum` texture
    /// (zero ping-pong, zero full-screen copy, supports tight ROI scissor rectangles).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode_hw_blend_onto_accum(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &GpuSurfacePool,
        bg: &wgpu::BindGroup,
        opacity: f32,
        is_premul: bool,
        vp_x: u32,
        vp_y: u32,
        vp_w: u32,
        vp_h: u32,
    ) {
        let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let params: [f32; 4] = [
            opacity.clamp(0.0, 1.0),
            if is_premul { 1.0 } else { 0.0 },
            vp_x as f32,
            vp_y as f32,
        ];
        self.queue
            .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rona_hw_blend_rpass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &pool.current_accum().view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rpass.set_viewport(vp_x as f32, vp_y as f32, vp_w as f32, vp_h as f32, 0.0, 1.0);
        rpass.set_scissor_rect(vp_x, vp_y, vp_w, vp_h);
        rpass.set_pipeline(&self.pipelines.hw_blend.1);
        rpass.set_bind_group(0, bg, &[]);
        rpass.draw(0..3, 0..1);
    }

    pub(crate) fn encode_composite_pixel_over_accum(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &mut GpuSurfacePool,
        w: u32,
        h: u32,
        opacity: f32,
        mode_id: u32,
        clear_col: [f32; 4],
    ) {
        if mode_id == 0 && pool.accum_is_opaque {
            self.encode_hw_blend_onto_accum(
                encoder,
                pool,
                &pool.bg_hw_blend_pixel,
                opacity,
                false,
                0,
                0,
                w,
                h,
            );
            return;
        }
        let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let params: [f32; 4] = [w as f32, h as f32, opacity.clamp(0.0, 1.0), mode_id as f32];
        self.queue
            .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&clear_col));

        {
            let bg = pool.bg_comp_pixel_over_accum();
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_composite_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.composite.1);
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        pool.flip_accum();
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
                pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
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
                pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            pool.flip_accum();
        }
        pool.overlay_cache_key = Some((key, w, h));
        self.queue.submit(Some(encoder.finish()));
        self.overlay_cache_misses.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Samples a zero-copy GPU `wgpu::TextureView` (e.g. Android `MediaCodec` `AHardwareBuffer` or desktop HW surface)
    /// directly into `accum` using hardware bilinear filtering + `MediaFit` aspect handling (0 CPU byte copies!).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_upload_texture(
        &self,
        tex_view: &wgpu::TextureView,
        src_w: u32,
        src_h: u32,
        out_w: u32,
        out_h: u32,
        fit: rona_core::MediaFit,
    ) -> Result<(), String> {
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let _op = self.lock_op();
        self.ensure_pool(ow, oh)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.accum_is_opaque = true;

        let fit_u = match fit {
            rona_core::MediaFit::Contain => 0.0_f32,
            rona_core::MediaFit::Cover => 1.0_f32,
            rona_core::MediaFit::Fill => 2.0_f32,
            rona_core::MediaFit::None => 3.0_f32,
        };
        let off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let params: [f32; 4] = [ow as f32, oh as f32, src_w.max(1) as f32, src_h.max(1) as f32];
        let extra: [f32; 4] = [fit_u, 0.0, 0.0, 0.0];
        self.queue
            .write_buffer(&pool.param_buf, off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&pool.extra_buf, off, bytemuck::cast_slice(&extra));

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_tex_sample_to_accum_bg"),
            layout: &self.pipelines.tex_sample_to_accum.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pool.current_accum().view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.extra_buf,
                        offset: off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tex_sample_to_accum_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_tex_sample_to_accum_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.tex_sample_to_accum.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((ow + 7) / 8, (oh + 7) / 8, 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    pub(crate) fn gpu_accum_begin(
        &self,
        width: u32,
        height: u32,
        base_color_rgba: [u8; 4],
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
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_begin_enc"),
            });
        let clear = [
            base_color_rgba[0] as f32 / 255.0,
            base_color_rgba[1] as f32 / 255.0,
            base_color_rgba[2] as f32 / 255.0,
            base_color_rgba[3] as f32 / 255.0,
        ];
        self.encode_composite_pixel_over_accum(&mut encoder, pool, w, h, 1.0, 99, clear);
        pool.accum_is_opaque = base_color_rgba[3] == 255;
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders `scene` + optional `filters` and composites onto `accum` in 1 `CommandEncoder` (zero readback).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_vello_scene(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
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
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_vello_enc"),
            });
        if filters.is_empty() {
            // Direct 1-pass Vello wgpu::Texture + accum_in -> accum_out composite (skips tex_to_straight + pixel_tex!)
            let mut targets = self
                .vello_targets
                .lock()
                .map_err(|_| "Vello target pool lock poisoned".to_string())?;
            let view = targets.get_or_create(&self.device, w, h);
            {
                let mut renderer = self
                    .vello_renderer
                    .lock()
                    .map_err(|_| "Vello renderer lock poisoned".to_string())?;
                renderer
                    .render_to_texture(
                        &self.device,
                        &self.queue,
                        scene,
                        view,
                        &vello::RenderParams {
                            base_color: vello::peniko::Color::TRANSPARENT,
                            width: w,
                            height: h,
                            antialiasing_method: vello::AaConfig::Area,
                        },
                    )
                    .map_err(|e| format!("Vello render error: {e:?}"))?;
            }
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            if blend_mode == BlendMode::Normal && pool.accum_is_opaque {
                let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_hw_blend_vello_bg"),
                    layout: &self.pipelines.hw_blend.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &pool.param_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                });
                self.encode_hw_blend_onto_accum(&mut encoder, pool, &bg, opacity, true, 0, 0, w, h);
            } else {
                let params: [f32; 4] = [
                    w as f32,
                    h as f32,
                    opacity.clamp(0.0, 1.0),
                    Self::blend_mode_to_u32(blend_mode) as f32,
                ];
                self.queue
                    .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
                let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("rona_tex_composite_bg"),
                    layout: &self.pipelines.tex_composite.0,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&pool.next_accum().view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&pool.current_accum().view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &pool.param_buf,
                                offset: comp_off,
                                size: std::num::NonZeroU64::new(16),
                            }),
                        },
                    ],
                });
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rona_tex_composite_pass"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(&self.pipelines.tex_composite.1);
                    pass.set_bind_group(0, &bg, &[]);
                    pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
                }
                pool.flip_accum();
            }
        } else {
            self.encode_vello_into_pixel_tex(
                &mut encoder,
                pool,
                scene,
                w,
                h,
                vello::peniko::Color::TRANSPARENT,
            )?;
            self.encode_filters_in_place(&mut encoder, pool, w, h, filters);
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

    /// Renders a `vello::Scene` + optional `filters` strictly inside a tight bounding box `(roi_x, roi_y, roi_w, roi_h)`
    /// and SrcOver-blits it onto `accum` (mode 97) in 1 CommandEncoder.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_vello_scene_roi(
        &self,
        scene: &vello::Scene,
        out_w: u32,
        out_h: u32,
        roi_x: u32,
        roi_y: u32,
        roi_w: u32,
        roi_h: u32,
        filters: &[FilterEffect],
        opacity: f32,
    ) -> Result<(), String> {
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let rw = roi_w.max(1);
        let rh = roi_h.max(1);
        let _op = self.lock_op();
        self.ensure_pool(ow.max(rw), oh.max(rh))?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_vello_roi_enc"),
            });
        self.encode_vello_into_pixel_tex(
            &mut encoder,
            pool,
            scene,
            rw,
            rh,
            vello::peniko::Color::TRANSPARENT,
        )?;
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, rw, rh, filters);
        }
        if pool.accum_is_opaque && filters.is_empty() {
            let clip_w = rw.min(ow.saturating_sub(roi_x));
            let clip_h = rh.min(oh.saturating_sub(roi_y));
            if clip_w > 0 && clip_h > 0 {
                self.encode_hw_blend_onto_accum(
                    &mut encoder,
                    pool,
                    &pool.bg_hw_blend_pixel,
                    opacity,
                    false,
                    roi_x,
                    roi_y,
                    clip_w,
                    clip_h,
                );
            }
        } else {
            // Pre-copy current_accum -> next_accum so untouched pixels outside ROI remain intact
            copy_tex(
                &mut encoder,
                &pool.current_accum().tex,
                &pool.next_accum().tex,
                ow,
                oh,
            );
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            let params: [f32; 4] = [ow as f32, oh as f32, opacity.clamp(0.0, 1.0), 97.0];
            let roi_rect: [f32; 4] = [roi_x as f32, roi_y as f32, rw as f32, rh as f32];
            self.queue
                .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
            self.queue
                .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&roi_rect));
            {
                let bg = pool.bg_comp_pixel_over_accum();
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_composite_roi_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipelines.composite.1);
                pass.set_bind_group(0, bg, &[]);
                pass.dispatch_workgroups((rw + 7) / 8, (rh + 7) / 8, 1);
            }
            pool.flip_accum();
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Uploads NV12 once -> converts to RGBA -> hardware-bilinearly downsamples to `(bw, bh)` ->
    /// applies GPU Gaussian blur -> hardware-bilinearly upsamples directly onto `accum` (zero CPU downsample!).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_blurred_nv12(
        &self,
        nv12: &[u8],
        src_w: u32,
        src_h: u32,
        bt709: bool,
        tv_range: bool,
        bw: u32,
        bh: u32,
        out_w: u32,
        out_h: u32,
        blur_radius: f32,
        opacity: f32,
    ) -> Result<(), String> {
        let sw = src_w.max(2);
        let sh = src_h.max(2);
        let bw = bw.max(1);
        let bh = bh.max(1);
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let nv12_bytes = (sw as u64) * (sh as u64) * 3 / 2;
        if (nv12.len() as u64) < nv12_bytes {
            return Err("BlurredSource NV12 buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_pool(ow.max(sw).max(bw), oh.max(sh).max(bh))?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;

        let padded_len = ((nv12_bytes + 3) & !3) as usize;
        if nv12.len() >= padded_len {
            self.queue.write_buffer(&pool.nv12_in_buf, 0, &nv12[..padded_len]);
        } else {
            let mut padded = vec![0u8; padded_len];
            padded[..nv12_bytes as usize].copy_from_slice(&nv12[..nv12_bytes as usize]);
            self.queue.write_buffer(&pool.nv12_in_buf, 0, &padded);
        }

        let aux_off = crate::gpu::pool::SLOT_AUX_PARAMS * UNIFORM_STRIDE;
        let in_params: [f32; 4] = [
            sw as f32,
            sh as f32,
            if bt709 { 1.0 } else { 0.0 },
            if tv_range { 1.0 } else { 0.0 },
        ];
        self.queue
            .write_buffer(&pool.param_buf, aux_off, bytemuck::cast_slice(&in_params));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_blurred_nv12_enc"),
            });
        // 1) NV12 -> aux_tex (at sw x sh)
        let n2a_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_blurred_nv12_to_aux_bg"),
            layout: &self.pipelines.nv12_to_rgba.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: pool.nv12_in_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&pool.aux_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: aux_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_blurred_nv12_to_aux_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.nv12_to_rgba.1);
            pass.set_bind_group(0, &n2a_bg, &[]);
            pass.dispatch_workgroups((sw + 7) / 8, (sh + 7) / 8, 1);
        }

        // 2) Hardware bilinear downsample aux_tex (sw x sh) -> pixel_tex (bw x bh)
        let ds_off = SLOT_TEX_COPY * UNIFORM_STRIDE;
        let ds_params: [f32; 4] = [bw as f32, bh as f32, sw as f32, sh as f32];
        let ds_extra: [f32; 4] = [1.0, 0.0, 0.0, 0.0]; // Cover
        self.queue
            .write_buffer(&pool.param_buf, ds_off, bytemuck::cast_slice(&ds_params));
        self.queue
            .write_buffer(&pool.extra_buf, ds_off, bytemuck::cast_slice(&ds_extra));
        let ds_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_blurred_nv12_ds_bg"),
            layout: &self.pipelines.tex_sample_to_accum.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&pool.pixel_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&pool.aux_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: ds_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.extra_buf,
                        offset: ds_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_blurred_nv12_ds_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipelines.tex_sample_to_accum.1);
            pass.set_bind_group(0, &ds_bg, &[]);
            pass.dispatch_workgroups((bw + 7) / 8, (bh + 7) / 8, 1);
        }

        // 3) Gaussian blur on pixel_tex (bw x bh) + hardware bilinear upsample onto accum (ow x oh)
        let blur_filter = [FilterEffect::Blur {
            radius: blur_radius,
        }];
        self.encode_filters_in_place(&mut encoder, pool, bw, bh, &blur_filter);
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            ow,
            oh,
            opacity.clamp(0.0, 1.0),
            98,
            [bw as f32, bh as f32, 0.0, 0.0],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders downsampled `BlurredSource` background, applies Gaussian blur in VRAM, and hardware-bilinearly
    /// upsamples directly onto `accum` in 1 `CommandEncoder` (zero CPU readback).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn gpu_accum_composite_blurred_bg(
        &self,
        scene: &vello::Scene,
        bw: u32,
        bh: u32,
        out_w: u32,
        out_h: u32,
        blur_radius: f32,
        opacity: f32,
    ) -> Result<(), String> {
        let bw = bw.max(1);
        let bh = bh.max(1);
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let _op = self.lock_op();
        self.ensure_pool(ow.max(bw), oh.max(bh))?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_blurred_bg_enc"),
            });
        self.encode_vello_into_pixel_tex(
            &mut encoder,
            pool,
            scene,
            bw,
            bh,
            vello::peniko::Color::TRANSPARENT,
        )?;
        let blur_filter = [FilterEffect::Blur {
            radius: blur_radius,
        }];
        self.encode_filters_in_place(&mut encoder, pool, bw, bh, &blur_filter);
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            ow,
            oh,
            opacity.clamp(0.0, 1.0),
            98,
            [bw as f32, bh as f32, 0.0, 0.0],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Applies Adjustment Layer `filters` directly on `accum` in VRAM (zero readback).
    pub(crate) fn gpu_accum_apply_adjustment(
        &self,
        width: u32,
        height: u32,
        filters: &[FilterEffect],
        blend_mode: BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        if filters.is_empty() || opacity <= 0.004 {
            return Ok(());
        }
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_adj_enc"),
            });
        copy_tex(&mut encoder, &pool.current_accum().tex, &pool.pixel_tex.tex, w, h);
        self.encode_filters_in_place(&mut encoder, pool, w, h, filters);
        if opacity >= 0.996 && blend_mode == BlendMode::Normal {
            copy_tex(&mut encoder, &pool.pixel_tex.tex, &pool.current_accum().tex, w, h);
        } else {
            self.encode_composite_pixel_over_accum(
                &mut encoder,
                pool,
                w,
                h,
                opacity.clamp(0.0, 1.0),
                Self::blend_mode_to_u32(blend_mode),
                [0.0; 4],
            );
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Runs a custom WGSL `ShaderEffect` compute shader on `accum` via the texture<->buffer compatibility bridge.
    pub(crate) fn gpu_accum_apply_shader_effect(
        &self,
        width: u32,
        height: u32,
        wgsl_source: &str,
        time: f32,
        mix: f32,
        extra: &[f32; 16],
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let has_extra = wgsl_source.contains("@binding(2)");
        let has_aux = wgsl_source.contains("@binding(3)");
        let pipe = self.get_or_compile_pipeline(wgsl_source, has_extra, has_aux, false);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.ensure_custom_bridge_buffers(&self.device);

        let params: [f32; 4] = [w as f32, h as f32, time, mix];
        self.queue
            .write_buffer(&pool.param_buf, 0, bytemuck::cast_slice(&params));
        if has_extra {
            self.queue
                .write_buffer(&pool.extra_buf, 0, bytemuck::cast_slice(extra));
        }

        let buf_a = pool.custom_buf_a.as_ref().unwrap();
        let buf_b = pool.custom_buf_b.as_ref().unwrap();
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: buf_a.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &pool.param_buf,
                    offset: 0,
                    size: std::num::NonZeroU64::new(16),
                }),
            },
        ];
        if has_extra {
            entries.push(wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &pool.extra_buf,
                    offset: 0,
                    size: std::num::NonZeroU64::new(64),
                }),
            });
        }
        if has_aux {
            entries.push(wgpu::BindGroupEntry {
                binding: 3,
                resource: buf_b.as_entire_binding(),
            });
        }
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_accum_shader_bg"),
            layout: &pipe.0,
            entries: &entries,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_shader_enc"),
            });
        self.encode_tex_to_buf(&mut encoder, pool, &pool.current_accum().view, buf_a, w, h);
        if has_aux {
            encoder.copy_buffer_to_buffer(buf_a, 0, buf_b, 0, needed);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_accum_shader_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipe.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        self.encode_buf_to_straight_tex(&mut encoder, pool, buf_a, &pool.current_accum().view, w, h);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }
}
