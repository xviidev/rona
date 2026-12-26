pub(crate) mod accum;
pub(crate) mod color;
pub(crate) mod filters;
pub(crate) mod glyph_atlas;
pub(crate) mod masks;
pub(crate) mod overlay_cache;
pub(crate) mod pipelines;
pub(crate) mod pool;
pub(crate) mod pool_lazy;
pub(crate) mod readback;
pub(crate) mod transitions;

#[cfg(not(target_arch = "wasm32"))]
use pipelines::block_on_sync;
use pipelines::{
    compile_custom_pipeline, validate_wgsl_source, BuiltinPipelines, PipelineLruCache,
};
use pool::{GpuSurfacePool, VelloTargetPool, SLOT_COMPOSITE, SLOT_TEX_COPY, UNIFORM_STRIDE};
use rona_core::BlendMode;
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
    pub(crate) readback_count: AtomicU64,
    pub(crate) overlay_cache_hits: AtomicU64,
    pub(crate) overlay_cache_misses: AtomicU64,
    pub(crate) current_frame_time_bits: std::sync::atomic::AtomicU32,
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::type_complexity)]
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
                antialiasing_support: vello::AaSupport {
                    area: true,
                    msaa8: false,
                    msaa16: true,
                },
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
            if let Some(pool) = guard.as_mut() {
                pool.flush_pending_encoder(&self.queue);
            }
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
        let round_bucket = |v: u32| -> u32 {
            let v = v.max(512);
            ((v + 255) & !255).min(4096)
        };
        let (needs_alloc, alloc_w, alloc_h) = match guard.as_ref() {
            Some(p) if p.width >= w && p.height >= h => (false, p.width, p.height),
            Some(p) => (
                true,
                round_bucket(p.width.max(w)),
                round_bucket(p.height.max(h)),
            ),
            None => (true, round_bucket(w), round_bucket(h)),
        };
        if needs_alloc {
            let mut prev_assets = std::collections::HashMap::new();
            let mut prev_layers = std::collections::HashMap::new();
            let mut prev_layer_clock = 0u64;
            let mut prev_layer_bytes = 0u64;
            if let Some(pool) = guard.as_mut() {
                pool.flush_pending_encoder(&self.queue);
                prev_assets = std::mem::take(&mut pool.asset_tex_cache);
                prev_layers = std::mem::take(&mut pool.layer_tex_cache);
                prev_layer_clock = pool.layer_tex_clock;
                prev_layer_bytes = pool.layer_tex_bytes;
            }
            let mut new_pool = GpuSurfacePool::allocate(
                &self.device,
                &self.pipelines,
                alloc_w,
                alloc_h,
            );
            new_pool.asset_tex_cache = prev_assets;
            new_pool.layer_tex_cache = prev_layers;
            new_pool.layer_tex_clock = prev_layer_clock;
            new_pool.layer_tex_bytes = prev_layer_bytes;
            *guard = Some(new_pool);
        }
        Ok(())
    }

    pub(crate) fn get_or_compile_pipeline(
        &self,
        wgsl_source: &str,
        has_extra_binding: bool,
        has_aux_binding: bool,
        has_src_a_binding: bool,
    ) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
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

    pub(crate) fn get_or_compile_texture_pipeline(
        &self,
        wgsl_source: &str,
        has_extra_binding: bool,
    ) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
        let mut cache = self
            .custom_pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        pipelines::compile_custom_texture_pipeline(
            &self.device,
            &mut cache,
            wgsl_source,
            has_extra_binding,
        )
    }

    pub(crate) fn get_or_compile_transition_texture_pipeline(
        &self,
        wgsl_source: &str,
        has_extra_binding: bool,
    ) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
        let mut cache = self
            .custom_pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        pipelines::compile_custom_transition_texture_pipeline(
            &self.device,
            &mut cache,
            wgsl_source,
            has_extra_binding,
        )
    }

    pub(crate) fn get_or_compile_multipass_pipeline(
        &self,
        wgsl_source: &str,
        entry_point: &str,
        target_format: rona_core::PassTargetFormat,
        input_count: usize,
        has_sampler: bool,
    ) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
        let mut cache = self
            .custom_pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        pipelines::compile_custom_multipass_pipeline(
            &self.device,
            &mut cache,
            wgsl_source,
            entry_point,
            target_format,
            input_count,
            has_sampler,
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
        pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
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
        pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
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
                        antialiasing_method: vello::AaConfig::Msaa16,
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
        pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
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

    #[allow(clippy::too_many_arguments)]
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
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        pool.flip_accum();
    }

}
