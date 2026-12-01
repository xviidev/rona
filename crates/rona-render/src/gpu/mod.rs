pub(crate) mod color;
pub(crate) mod filters;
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
}

impl GpuEngine {
    pub(crate) fn new_headless() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on_sync(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .or_else(|_| {
            block_on_sync(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                apply_limit_buckets: false,
            }))
        })
        .map_err(|e| format!("No wgpu adapter available: {e:?}"))?;

        let (device, queue) = block_on_sync(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rona_render_wgpu"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            memory_hints: Default::default(),
            trace: Default::default(),
            experimental_features: Default::default(),
        }))
        .map_err(|e| format!("Failed to create wgpu device: {e:?}"))?;

        Self::from_device_queue(device, queue)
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
        })
    }

    pub(crate) fn readback_count(&self) -> u64 {
        self.readback_count.load(Ordering::Relaxed)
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

    pub(crate) fn ensure_pool(&self, needed: u64) -> Result<(), String> {
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let needs_alloc = guard.as_ref().map(|p| p.capacity < needed).unwrap_or(true);
        if needs_alloc {
            *guard = Some(GpuSurfacePool::allocate(&self.device, needed));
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

    /// Renders `scene` into a pooled Vello texture and encodes `tex_to_straight` -> `pool.pixel_buf`.
    pub(crate) fn encode_vello_into_pixel_buf(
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
                    resource: pool.pixel_buf.as_entire_binding(),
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

    pub(crate) fn encode_composite_pixel_over_accum(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pool: &GpuSurfacePool,
        w: u32,
        h: u32,
        opacity: f32,
        mode_id: u32,
        clear_col: [f32; 4],
    ) {
        let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let params: [f32; 4] = [w as f32, h as f32, opacity.clamp(0.0, 1.0), mode_id as f32];
        self.queue
            .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&pool.extra_buf, comp_off, bytemuck::cast_slice(&clear_col));

        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_composite_bg"),
            layout: &self.pipelines.composite.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: pool.accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pool.pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.param_buf,
                        offset: comp_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool.extra_buf,
                        offset: comp_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rona_composite_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipelines.composite.1);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
    }

    pub(crate) fn gpu_accum_begin(
        &self,
        width: u32,
        height: u32,
        base_color_rgba: [u8; 4],
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;
        let clear = [
            base_color_rgba[0] as f32 / 255.0,
            base_color_rgba[1] as f32 / 255.0,
            base_color_rgba[2] as f32 / 255.0,
            base_color_rgba[3] as f32 / 255.0,
        ];
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_begin_enc"),
            });
        self.encode_composite_pixel_over_accum(&mut encoder, pool, w, h, 1.0, 99, clear);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders `scene` + optional `filters` and composites onto `accum_buf` in 1 `CommandEncoder` (zero readback).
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
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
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
        self.encode_vello_into_pixel_buf(
            &mut encoder,
            pool,
            scene,
            w,
            h,
            vello::peniko::Color::TRANSPARENT,
        )?;
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, pool, w, h, needed, filters);
        }
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            w,
            h,
            opacity,
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders downsampled `BlurredSource` background, applies Gaussian blur in VRAM, and bilinearly
    /// upsamples directly onto `accum_buf` in 1 `CommandEncoder` (zero CPU readback).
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
        let out_bytes = (ow as u64) * (oh as u64) * 4;
        let bg_bytes = (bw as u64) * (bh as u64) * 4;
        let _op = self.lock_op();
        self.ensure_pool(out_bytes.max(bg_bytes))?;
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
        self.encode_vello_into_pixel_buf(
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
        self.encode_filters_in_place(&mut encoder, pool, bw, bh, bg_bytes, &blur_filter);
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

    /// Applies Adjustment Layer `filters` directly on `accum_buf` in VRAM (zero readback).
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
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_pool(needed)?;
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
        encoder.copy_buffer_to_buffer(&pool.accum_buf, 0, &pool.pixel_buf, 0, needed);
        self.encode_filters_in_place(&mut encoder, pool, w, h, needed, filters);
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            pool,
            w,
            h,
            opacity.clamp(0.0, 1.0),
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Runs a custom WGSL `ShaderEffect` compute shader directly on `accum_buf` in VRAM (zero readback).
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
        self.ensure_pool(needed)?;
        let guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_ref().ok_or("GPU surface pool missing")?;

        let params: [f32; 4] = [w as f32, h as f32, time, mix];
        self.queue
            .write_buffer(&pool.param_buf, 0, bytemuck::cast_slice(&params));
        if has_extra {
            self.queue
                .write_buffer(&pool.extra_buf, 0, bytemuck::cast_slice(extra));
        }

        let mut entries = vec![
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
                resource: pool.aux_buf.as_entire_binding(),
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
        encoder.copy_buffer_to_buffer(&pool.accum_buf, 0, &pool.pixel_buf, 0, needed);
        if has_aux {
            encoder.copy_buffer_to_buffer(&pool.accum_buf, 0, &pool.aux_buf, 0, needed);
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
        encoder.copy_buffer_to_buffer(&pool.pixel_buf, 0, &pool.accum_buf, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }
}
