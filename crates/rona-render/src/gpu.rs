use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

fn noop_waker() -> Waker {
    unsafe fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    unsafe fn wake(_: *const ()) {}
    unsafe fn wake_by_ref(_: *const ()) {}
    unsafe fn drop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

fn block_on_sync<F: Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    loop {
        match Pin::as_mut(&mut fut).poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

struct ReusableBuffers {
    capacity: u64,
    pixel_buf: wgpu::Buffer,
    param_buf: wgpu::Buffer,
    extra_buf: wgpu::Buffer,
    readback: wgpu::Buffer,
}

/// Konteks GPU `wgpu` headless untuk mengeksekusi `ShaderEffect` / WGSL kustom.
pub struct WgpuShaderRunner {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline_cache: Mutex<Vec<(u64, Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>)>>,
    scratch_buffers: Mutex<Option<ReusableBuffers>>,
}

impl WgpuShaderRunner {
    pub fn shared() -> Option<&'static Self> {
        static RUNNER: OnceLock<Option<WgpuShaderRunner>> = OnceLock::new();
        RUNNER.get_or_init(Self::try_init).as_ref()
    }

    fn try_init() -> Option<Self> {
        let instance = wgpu::Instance::default();
        let adapter = block_on_sync(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;
        let (device, queue) = block_on_sync(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("rona_render_wgpu"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                memory_hints: Default::default(),
            },
            None,
        ))
        .ok()?;
        Some(Self {
            device,
            queue,
            pipeline_cache: Mutex::new(Vec::new()),
            scratch_buffers: Mutex::new(None),
        })
    }

    fn get_or_compile_pipeline(
        &self,
        wgsl_source: &str,
        has_extra_binding: bool,
    ) -> Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)> {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        wgsl_source.hash(&mut hasher);
        has_extra_binding.hash(&mut hasher);
        let key = hasher.finish();

        if let Ok(guard) = self.pipeline_cache.lock() {
            if let Some((_, entry)) = guard.iter().find(|(k, _)| *k == key) {
                return Arc::clone(entry);
            }
        }

        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("rona_custom_wgsl"),
                source: wgpu::ShaderSource::Wgsl(wgsl_source.into()),
            });

        let mut entries = vec![
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ];
        if has_extra_binding {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            });
        }

        let bgl = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("rona_wgsl_bgl"),
                entries: &entries,
            });

        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("rona_wgsl_pl"),
                bind_group_layouts: &[&bgl],
                push_constant_ranges: &[],
            });

        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("rona_wgsl_pipe"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });

        let entry = Arc::new((bgl, pipeline));
        if let Ok(mut guard) = self.pipeline_cache.lock() {
            if guard.len() >= 16 {
                guard.remove(0);
            }
            guard.push((key, Arc::clone(&entry)));
        }
        entry
    }

    /// Menjalankan compute shader WGSL pada buffer piksel RGBA8 (`width × height`).
    /// Shader diharapkan mendeklarasikan `@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;`
    /// dan `@group(0) @binding(1) var<uniform> params: vec4<f32>;` (`x=width, y=height, z=time, w=mix`).
    pub fn run_compute_rgba(
        &self,
        rgba: &mut [u8],
        width: u32,
        height: u32,
        wgsl_source: &str,
        time: f32,
        mix: f32,
    ) -> Result<(), String> {
        self.run_compute_rgba_with_uniforms(rgba, width, height, wgsl_source, time, mix, &[0.0; 16])
    }

    pub fn run_compute_rgba_with_uniforms(
        &self,
        rgba: &mut [u8],
        width: u32,
        height: u32,
        wgsl_source: &str,
        time: f32,
        mix: f32,
        extra_uniforms: &[f32; 16],
    ) -> Result<(), String> {
        let expected_len = (width as usize) * (height as usize) * 4;
        if rgba.len() < expected_len || width == 0 || height == 0 {
            return Err("Ukuran buffer tidak valid untuk WGSL".to_string());
        }

        let has_extra = wgsl_source.contains("@binding(2)");
        let cached = self.get_or_compile_pipeline(wgsl_source, has_extra);
        let (bgl, pipeline) = (&cached.0, &cached.1);

        let needed = expected_len as u64;
        let mut scratch_guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let needs_alloc = scratch_guard
            .as_ref()
            .map(|b| b.capacity < needed)
            .unwrap_or(true);
        if needs_alloc {
            let pixel_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_px_buf"),
                size: needed,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let param_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_param_buf"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let extra_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_extra_buf"),
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_readback"),
                size: needed,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *scratch_guard = Some(ReusableBuffers {
                capacity: needed,
                pixel_buf,
                param_buf,
                extra_buf,
                readback,
            });
        }
        let bufs = scratch_guard.as_ref().unwrap();
        let (pixel_buf, param_buf, extra_buf, readback) = (
            &bufs.pixel_buf,
            &bufs.param_buf,
            &bufs.extra_buf,
            &bufs.readback,
        );

        self.queue.write_buffer(pixel_buf, 0, &rgba[..expected_len]);

        let params: [f32; 4] = [width as f32, height as f32, time, mix];
        self.queue
            .write_buffer(param_buf, 0, bytemuck::cast_slice(&params));
        if has_extra {
            self.queue
                .write_buffer(extra_buf, 0, bytemuck::cast_slice(extra_uniforms));
        }

        let mut bg_entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: pixel_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: param_buf.as_entire_binding(),
            },
        ];
        if has_extra {
            bg_entries.push(wgpu::BindGroupEntry {
                binding: 2,
                resource: extra_buf.as_entire_binding(),
            });
        }
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_wgsl_bg"),
            layout: bgl,
            entries: &bg_entries,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_wgsl_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_wgsl_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((width + 7) / 8, (height + 7) / 8, 1);
        }
        encoder.copy_buffer_to_buffer(pixel_buf, 0, readback, 0, needed);
        self.queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..needed);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| format!("WGSL readback recv error: {e}"))?
            .map_err(|e| format!("WGSL map_async error: {e:?}"))?;

        let data = slice.get_mapped_range();
        rgba[..expected_len].copy_from_slice(&data);
        drop(data);
        readback.unmap();
        Ok(())
    }
}
