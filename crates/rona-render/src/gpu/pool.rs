use std::collections::HashMap;

pub(crate) const UNIFORM_STRIDE: u64 = 256;
pub(crate) const MAX_BATCH_PASSES: usize = 64;
pub(crate) const MAX_FILTER_BATCH_PASSES: usize = 56;
pub(crate) const SLOT_MASK_INIT: u64 = 56;
pub(crate) const SLOT_MASK_COMBINE: u64 = 57;
pub(crate) const SLOT_MASK_APPLY: u64 = 58;
pub(crate) const SLOT_TRANSITION: u64 = 59;
pub(crate) const SLOT_CUSTOM_TR: u64 = 60;
pub(crate) const SLOT_COMPOSITE: u64 = 61;
pub(crate) const SLOT_TEX_COPY: u64 = 62;
pub(crate) const SLOT_AUX_PARAMS: u64 = 63;

const VELLO_TARGET_POOL_CAP: usize = 8;

/// Reusable VRAM storage & readback surface pool owned per `RenderContext`.
/// Separates transient per-frame GPU surfaces (accum, scratch_a/b, mask, f32 blur ping-pong,
/// double-buffered async export ring) from static CPU asset caches.
pub(crate) struct GpuSurfacePool {
    pub(crate) capacity: u64,
    pub(crate) pixel_buf: wgpu::Buffer,
    pub(crate) aux_buf: wgpu::Buffer,
    pub(crate) accum_buf: wgpu::Buffer,
    pub(crate) scratch_a: wgpu::Buffer,
    pub(crate) scratch_b: wgpu::Buffer,
    pub(crate) tr_save_buf: Option<wgpu::Buffer>,
    pub(crate) mask_accum_buf: Option<wgpu::Buffer>,
    pub(crate) mask_target_buf: Option<wgpu::Buffer>,
    pub(crate) f32_buf_a: Option<wgpu::Buffer>,
    pub(crate) f32_buf_b: Option<wgpu::Buffer>,
    pub(crate) param_buf: wgpu::Buffer,
    pub(crate) extra_buf: wgpu::Buffer,
    pub(crate) readback: wgpu::Buffer,
    pub(crate) readback_ring: [wgpu::Buffer; 2],
    // Cached per-pool BindGroups (zero per-frame driver allocations for composite & NV12 export)
    pub(crate) bg_composite: wgpu::BindGroup,
    pub(crate) bg_nv12_accum_y: wgpu::BindGroup,
    pub(crate) bg_nv12_accum_uv: wgpu::BindGroup,
    pub(crate) bg_nv12_pixel_y: wgpu::BindGroup,
    pub(crate) bg_nv12_pixel_uv: wgpu::BindGroup,
}

impl GpuSurfacePool {
    pub(crate) fn allocate(
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
        needed: u64,
    ) -> Self {
        let storage_usage =
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let make_storage = |label: &'static str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: needed,
                usage: storage_usage,
                mapped_at_creation: false,
            })
        };
        let make_readback = |label: &'static str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: needed,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };

        let param_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_param_buf"),
            size: UNIFORM_STRIDE * (MAX_BATCH_PASSES as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let extra_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_extra_buf"),
            size: UNIFORM_STRIDE * (MAX_BATCH_PASSES as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let pixel_buf = make_storage("rona_pixel_buf");
        let aux_buf = make_storage("rona_aux_buf");
        let accum_buf = make_storage("rona_accum_buf");
        let scratch_a = make_storage("rona_scratch_a");
        let scratch_b = make_storage("rona_scratch_b");

        let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let bg_composite = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_cached_composite_bg"),
            layout: &pipelines.composite.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &param_buf,
                        offset: comp_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &extra_buf,
                        offset: comp_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });

        let make_nv12_bg = |src: &wgpu::Buffer, offset: u64, label: &'static str| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &pipelines.rgba_to_nv12.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: src.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: aux_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &param_buf,
                            offset,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            })
        };
        let bg_nv12_accum_y = make_nv12_bg(&accum_buf, 0, "rona_cached_nv12_accum_y");
        let bg_nv12_accum_uv = make_nv12_bg(&accum_buf, UNIFORM_STRIDE, "rona_cached_nv12_accum_uv");
        let bg_nv12_pixel_y = make_nv12_bg(&pixel_buf, 0, "rona_cached_nv12_pixel_y");
        let bg_nv12_pixel_uv = make_nv12_bg(&pixel_buf, UNIFORM_STRIDE, "rona_cached_nv12_pixel_uv");

        Self {
            capacity: needed,
            pixel_buf,
            aux_buf,
            accum_buf,
            scratch_a,
            scratch_b,
            tr_save_buf: None,
            mask_accum_buf: None,
            mask_target_buf: None,
            f32_buf_a: None,
            f32_buf_b: None,
            param_buf,
            extra_buf,
            readback: make_readback("rona_readback"),
            readback_ring: [make_readback("rona_rb_ring_0"), make_readback("rona_rb_ring_1")],
            bg_composite,
            bg_nv12_accum_y,
            bg_nv12_accum_uv,
            bg_nv12_pixel_y,
            bg_nv12_pixel_uv,
        }
    }

    pub(crate) fn ensure_f32_buffers(&mut self, device: &wgpu::Device) {
        let f32_size = self.capacity * 4;
        if self.f32_buf_a.is_none() {
            self.f32_buf_a = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_f32_a"),
                size: f32_size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
        }
        if self.f32_buf_b.is_none() {
            self.f32_buf_b = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_f32_b"),
                size: f32_size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
        }
    }

    pub(crate) fn ensure_tr_save_buf(&mut self, device: &wgpu::Device) {
        if self.tr_save_buf.is_none() {
            self.tr_save_buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_tr_save_buf"),
                size: self.capacity,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
    }

    pub(crate) fn ensure_mask_buffers(&mut self, device: &wgpu::Device) {
        let usage =
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        if self.mask_accum_buf.is_none() {
            self.mask_accum_buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_mask_accum_buf"),
                size: self.capacity,
                usage,
                mapped_at_creation: false,
            }));
        }
        if self.mask_target_buf.is_none() {
            self.mask_target_buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_mask_target_buf"),
                size: self.capacity,
                usage,
                mapped_at_creation: false,
            }));
        }
    }
}

struct VelloTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    last_used: u64,
}

pub(crate) struct VelloTargetPool {
    targets: HashMap<(u32, u32), VelloTarget>,
    tick: u64,
}

impl VelloTargetPool {
    pub(crate) fn new() -> Self {
        Self {
            targets: HashMap::new(),
            tick: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.targets.clear();
    }

    pub(crate) fn get_or_create(&mut self, device: &wgpu::Device, w: u32, h: u32) -> &wgpu::TextureView {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let key = (w, h);
        if !self.targets.contains_key(&key) {
            if self.targets.len() >= VELLO_TARGET_POOL_CAP {
                if let Some((&oldest_key, _)) =
                    self.targets.iter().min_by_key(|(_, entry)| entry.last_used)
                {
                    self.targets.remove(&oldest_key);
                }
            }
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("rona_vello_target"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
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
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.targets.insert(
                key,
                VelloTarget {
                    _texture: texture,
                    view,
                    last_used: tick,
                },
            );
        }
        let entry = self.targets.get_mut(&key).unwrap();
        entry.last_used = tick;
        &entry.view
    }
}
