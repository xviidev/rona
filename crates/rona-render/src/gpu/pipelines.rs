use std::collections::HashMap;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

pub(crate) const COMPOSITE_WGSL: &str = include_str!("shaders/composite.wgsl");
pub(crate) const MASK_WGSL: &str = include_str!("shaders/mask.wgsl");
pub(crate) const YUV_CONVERT_WGSL: &str = include_str!("shaders/yuv_convert.wgsl");
pub(crate) const HW_BLEND_WGSL: &str = include_str!("shaders/hw_blend.wgsl");
pub(crate) const HW_QUAD_BLEND_WGSL: &str = include_str!("shaders/hw_quad_blend.wgsl");
pub(crate) const VIDEO_QUAD_WGSL: &str = include_str!("shaders/video_quad.wgsl");
pub(crate) const GLYPH_ATLAS_WGSL: &str = include_str!("shaders/glyph_atlas.wgsl");

const PIPELINE_CACHE_CAP: usize = 64;

pub(crate) fn block_on_sync<F: Future>(fut: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut fut = pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PipelineKey {
    pub(crate) source_hash: u64,
    pub(crate) source_len: usize,
    pub(crate) binding_flags: u8,
}

pub(crate) struct PipelineLruCache {
    entries: HashMap<PipelineKey, (u64, Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>)>,
    tick: u64,
}

impl PipelineLruCache {
    pub(crate) fn new() -> Self {
        Self {
            entries: HashMap::new(),
            tick: 0,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn get(
        &mut self,
        key: PipelineKey,
    ) -> Option<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let entry = self.entries.get_mut(&key)?;
        entry.0 = tick;
        Some(Arc::clone(&entry.1))
    }

    pub(crate) fn insert(
        &mut self,
        key: PipelineKey,
        value: Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>,
    ) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        if !self.entries.contains_key(&key) && self.entries.len() >= PIPELINE_CACHE_CAP {
            if let Some((&oldest_key, _)) = self.entries.iter().min_by_key(|(_, (t, _))| *t) {
                self.entries.remove(&oldest_key);
            }
        }
        self.entries.insert(key, (tick, value));
    }
}

pub(crate) struct BuiltinPipelines {
    pub(crate) tex_to_straight: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) composite: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) straight_to_premul_tex: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) tex_composite: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) tex_sample_to_accum: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) tex_to_buf: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) buf_to_straight_tex: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) mask: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) sdf_mask: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) video_quad: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) video_quad_yuv: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) rgba_to_nv12: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) nv12_to_rgba: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) nv12_overlay_nv12: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    pub(crate) hw_blend: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    pub(crate) hw_quad_blend: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    pub(crate) glyph_atlas: (wgpu::BindGroupLayout, wgpu::RenderPipeline),
    pub(crate) linear_sampler: wgpu::Sampler,
    pub(crate) nearest_sampler: wgpu::Sampler,
}

impl BuiltinPipelines {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let composite_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_composite_wgsl"),
            source: wgpu::ShaderSource::Wgsl(COMPOSITE_WGSL.into()),
        });
        let yuv_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_yuv_convert_wgsl"),
            source: wgpu::ShaderSource::Wgsl(YUV_CONVERT_WGSL.into()),
        });
        let mask_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_mask_wgsl"),
            source: wgpu::ShaderSource::Wgsl(MASK_WGSL.into()),
        });
        let vq_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_video_quad_wgsl"),
            source: wgpu::ShaderSource::Wgsl(VIDEO_QUAD_WGSL.into()),
        });

        Self {
            tex_to_straight: build_tex_to_straight(device, &composite_mod),
            composite: build_composite(device, &composite_mod),
            straight_to_premul_tex: build_straight_to_premul_tex(device, &composite_mod),
            tex_composite: build_tex_composite(device, &composite_mod),
            tex_sample_to_accum: build_tex_sample_to_accum(device, &composite_mod),
            tex_to_buf: build_tex_to_buf(device, &composite_mod),
            buf_to_straight_tex: build_buf_to_straight_tex(device, &composite_mod),
            mask: build_mask(device, &mask_mod),
            sdf_mask: build_sdf_mask(device, &mask_mod),
            video_quad: build_video_quad(device, &vq_mod),
            video_quad_yuv: build_video_quad_yuv(device, &vq_mod),
            rgba_to_nv12: build_rgba_to_nv12(device, &yuv_mod),
            nv12_to_rgba: build_nv12_to_rgba(device, &yuv_mod),
            nv12_overlay_nv12: build_nv12_overlay_pipe(device, &yuv_mod),
            hw_blend: build_hw_blend(device),
            hw_quad_blend: build_hw_quad_blend(device),
            glyph_atlas: build_glyph_atlas(device),
            linear_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("rona_linear_sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            }),
            nearest_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("rona_nearest_sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Nearest,
                min_filter: wgpu::FilterMode::Nearest,
                mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                ..Default::default()
            }),
        }
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, has_dynamic_offset: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset,
            min_binding_size: None,
        },
        count: None,
    }
}

fn tex_2d_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn storage_tex_entry(binding: u32, format: wgpu::TextureFormat) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn finish_compute_pipe(
    device: &wgpu::Device,
    label: &str,
    module: &wgpu::ShaderModule,
    entry_point: &str,
    entries: &[wgpu::BindGroupLayoutEntry],
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries,
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pl),
        module,
        entry_point: Some(entry_point),
        compilation_options: Default::default(),
        cache: None,
    });
    (bgl, pipeline)
}

fn build_tex_to_straight(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_tex_to_straight",
        module,
        "tex_to_straight",
        &[
            tex_2d_entry(0, false),
            storage_tex_entry(1, wgpu::TextureFormat::Rgba8Unorm),
            uniform_entry(2, false),
        ],
    )
}

fn build_composite(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_composite_layer",
        module,
        "composite_layer",
        &[
            storage_tex_entry(0, wgpu::TextureFormat::Rgba8Unorm),
            tex_2d_entry(1, false),
            tex_2d_entry(2, true),
            sampler_entry(3),
            uniform_entry(4, false),
            uniform_entry(5, false),
        ],
    )
}

fn build_straight_to_premul_tex(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_straight_to_premul_tex",
        module,
        "straight_to_premul_tex",
        &[
            tex_2d_entry(0, false),
            storage_tex_entry(1, wgpu::TextureFormat::Rgba8Unorm),
            uniform_entry(2, false),
        ],
    )
}

fn build_tex_composite(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_tex_composite_layer",
        module,
        "tex_composite_layer",
        &[
            storage_tex_entry(0, wgpu::TextureFormat::Rgba8Unorm),
            tex_2d_entry(1, false),
            tex_2d_entry(2, false),
            uniform_entry(3, false),
        ],
    )
}

fn build_tex_sample_to_accum(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_tex_sample_to_accum",
        module,
        "tex_sample_to_accum",
        &[
            storage_tex_entry(0, wgpu::TextureFormat::Rgba8Unorm),
            tex_2d_entry(1, true),
            sampler_entry(2),
            uniform_entry(3, false),
            uniform_entry(4, false),
        ],
    )
}

fn build_tex_to_buf(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_tex_to_buf",
        module,
        "tex_to_buf",
        &[
            tex_2d_entry(0, false),
            storage_entry(1, false),
            uniform_entry(2, false),
        ],
    )
}

fn build_buf_to_straight_tex(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_buf_to_straight_tex",
        module,
        "buf_to_straight_tex",
        &[
            storage_entry(0, true),
            storage_tex_entry(1, wgpu::TextureFormat::Rgba8Unorm),
            uniform_entry(2, false),
        ],
    )
}



fn build_mask(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_mask",
        module,
        "main",
        &[
            storage_tex_entry(0, wgpu::TextureFormat::Rgba8Unorm),
            tex_2d_entry(1, false),
            tex_2d_entry(2, true),
            sampler_entry(3),
            uniform_entry(4, false),
            uniform_entry(5, false),
        ],
    )
}

fn build_sdf_mask(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_sdf_mask",
        module,
        "sdf_mask_combine",
        &[
            storage_tex_entry(0, wgpu::TextureFormat::Rgba8Unorm),
            tex_2d_entry(1, false),
            uniform_entry(6, false),
        ],
    )
}

fn build_video_quad(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_video_quad",
        module,
        "main",
        &[
            storage_tex_entry(0, wgpu::TextureFormat::Rgba8Unorm),
            tex_2d_entry(1, true),
            sampler_entry(2),
            uniform_entry(3, false),
        ],
    )
}

fn build_video_quad_yuv(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rona_video_quad_yuv",
        module,
        "video_quad_yuv",
        &[
            storage_tex_entry(0, wgpu::TextureFormat::Rgba8Unorm),
            sampler_entry(2),
            tex_2d_entry(4, true),
            tex_2d_entry(5, true),
            uniform_entry(6, false),
        ],
    )
}


fn build_rgba_to_nv12(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "rgba_to_nv12",
        module,
        "rgba_to_nv12",
        &[
            tex_2d_entry(0, false),
            storage_entry(1, false),
            uniform_entry(2, false),
        ],
    )
}

fn build_nv12_to_rgba(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "nv12_to_rgba",
        module,
        "nv12_to_rgba",
        &[
            storage_entry(0, true),
            storage_tex_entry(1, wgpu::TextureFormat::Rgba8Unorm),
            uniform_entry(2, false),
        ],
    )
}

fn build_nv12_overlay_pipe(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
    finish_compute_pipe(
        device,
        "nv12_overlay_nv12",
        module,
        "nv12_overlay_nv12",
        &[
            storage_entry(0, true),
            storage_entry(1, false),
            uniform_entry(2, false),
            tex_2d_entry(3, false),
        ],
    )
}


fn build_hw_blend(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rona_hw_blend_wgsl"),
        source: wgpu::ShaderSource::Wgsl(HW_BLEND_WGSL.into()),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rona_hw_blend_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rona_hw_blend_pl"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rona_hw_blend_pipe"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_blend"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    (bgl, pipeline)
}


fn build_hw_quad_blend(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rona_hw_quad_blend_wgsl"),
        source: wgpu::ShaderSource::Wgsl(HW_QUAD_BLEND_WGSL.into()),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rona_hw_quad_blend_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rona_hw_quad_blend_pl"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rona_hw_quad_blend_pipe"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_quad"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_quad"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    (bgl, pipeline)
}

fn build_glyph_atlas(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rona_glyph_atlas_wgsl"),
        source: wgpu::ShaderSource::Wgsl(GLYPH_ATLAS_WGSL.into()),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rona_glyph_atlas_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rona_glyph_atlas_pl"),
        bind_group_layouts: &[Some(&bgl)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rona_glyph_atlas_pipe"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_glyph"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_glyph"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    (bgl, pipeline)
}

fn storage_binding_is_read_only(wgsl_source: &str, binding: u32) -> bool {
    let needle = format!("@binding({binding})");
    if let Some(idx) = wgsl_source.find(&needle) {
        let rest = &wgsl_source[idx..];
        let decl = rest.split(';').next().unwrap_or(rest);
        if decl.contains("read_write") {
            return false;
        }
        if decl.contains("read") {
            return true;
        }
    }
    false
}

fn try_compile_compute_pipe(
    device: &wgpu::Device,
    shader_label: &str,
    pipe_label: &str,
    wgsl_source: &str,
    entry_point: &str,
    entries: &[wgpu::BindGroupLayoutEntry],
) -> Result<(wgpu::BindGroupLayout, wgpu::ComputePipeline), String> {
    #[cfg(not(target_arch = "wasm32"))]
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(shader_label),
        source: wgpu::ShaderSource::Wgsl(wgsl_source.into()),
    });
    let pair = finish_compute_pipe(device, pipe_label, &module, entry_point, entries);

    #[cfg(not(target_arch = "wasm32"))]
    if let Some(err) = block_on_sync(scope.pop()) {
        return Err(format!("Custom WGSL pipeline validation failed ({pipe_label}): {err}"));
    }

    Ok(pair)
}

pub(crate) fn compile_custom_pipeline(
    device: &wgpu::Device,
    cache: &mut PipelineLruCache,
    wgsl_source: &str,
    has_extra_binding: bool,
    has_aux_binding: bool,
    has_src_a_binding: bool,
) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
    let aux_read_only = has_aux_binding && storage_binding_is_read_only(wgsl_source, 3);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    wgsl_source.hash(&mut hasher);
    let binding_flags = (u8::from(has_extra_binding))
        | (u8::from(has_aux_binding) << 1)
        | (u8::from(has_src_a_binding) << 2)
        | (u8::from(aux_read_only) << 3);
    let key = PipelineKey {
        source_hash: hasher.finish(),
        source_len: wgsl_source.len(),
        binding_flags,
    };
    if let Some(entry) = cache.get(key) {
        return Ok(entry);
    }

    let mut entries = vec![storage_entry(0, false), uniform_entry(1, false)];
    if has_extra_binding {
        entries.push(uniform_entry(2, false));
    }
    if has_aux_binding {
        entries.push(storage_entry(3, aux_read_only));
    }
    if has_src_a_binding {
        entries.push(storage_entry(4, true));
    }
    let pair = Arc::new(try_compile_compute_pipe(
        device,
        "rona_custom_wgsl",
        "rona_custom_wgsl_pipe",
        wgsl_source,
        "main",
        &entries,
    )?);
    cache.insert(key, Arc::clone(&pair));
    Ok(pair)
}

/// Returns `true` when a custom WGSL shader declares the zero-copy 2D texture contract
/// (`texture_2d<f32>` + `texture_storage_2d`).
pub(crate) fn is_texture_wgsl(wgsl_source: &str) -> bool {
    wgsl_source.contains("texture_2d<f32>") && wgsl_source.contains("texture_storage_2d")
}

/// Compiles a zero-copy 2D texture effect WGSL shader:
/// `@binding(0) src_tex: texture_2d<f32>`,
/// `@binding(1) dst_tex: texture_storage_2d<rgba8unorm, write>`,
/// `@binding(2) var<uniform> params: vec4<f32>` (or `array<vec4<f32>, 4>`),
/// optional `@binding(3) var<uniform> extra: array<vec4<f32>, 4>`.
pub(crate) fn compile_custom_texture_pipeline(
    device: &wgpu::Device,
    cache: &mut PipelineLruCache,
    wgsl_source: &str,
    has_extra_binding: bool,
) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    wgsl_source.hash(&mut hasher);
    // Bit 4 distinguishes zero-copy effect texture pipelines from legacy storage-buffer pipelines.
    let binding_flags = (1u8 << 4) | u8::from(has_extra_binding);
    let key = PipelineKey {
        source_hash: hasher.finish(),
        source_len: wgsl_source.len(),
        binding_flags,
    };
    if let Some(entry) = cache.get(key) {
        return Ok(entry);
    }

    let mut entries = vec![
        tex_2d_entry(0, false),
        storage_tex_entry(1, wgpu::TextureFormat::Rgba8Unorm),
        uniform_entry(2, false),
    ];
    if has_extra_binding {
        entries.push(uniform_entry(3, false));
    }
    let pair = Arc::new(try_compile_compute_pipe(
        device,
        "rona_custom_tex_wgsl",
        "rona_custom_tex_wgsl_pipe",
        wgsl_source,
        "main",
        &entries,
    )?);
    cache.insert(key, Arc::clone(&pair));
    Ok(pair)
}

/// Compiles a zero-copy 2D texture transition WGSL shader (`rona-base` and external user packages):
/// `@binding(0) tex_a: texture_2d<f32>`,
/// `@binding(1) tex_b: texture_2d<f32>`,
/// `@binding(2) dst_tex: texture_storage_2d<rgba8unorm, write>`,
/// `@binding(3) var<uniform> params: vec4<f32>` (`progress, direction_rad, softness, 0`),
/// optional `@binding(4) var<uniform> extra: array<vec4<f32>, 4>`.
pub(crate) fn compile_custom_transition_texture_pipeline(
    device: &wgpu::Device,
    cache: &mut PipelineLruCache,
    wgsl_source: &str,
    has_extra_binding: bool,
) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    wgsl_source.hash(&mut hasher);
    // Bit 5 distinguishes zero-copy 2D texture transition pipelines.
    let binding_flags = (1u8 << 5) | u8::from(has_extra_binding);
    let key = PipelineKey {
        source_hash: hasher.finish(),
        source_len: wgsl_source.len(),
        binding_flags,
    };
    if let Some(entry) = cache.get(key) {
        return Ok(entry);
    }

    let mut entries = vec![
        tex_2d_entry(0, false),
        tex_2d_entry(1, false),
        storage_tex_entry(2, wgpu::TextureFormat::Rgba8Unorm),
        uniform_entry(3, false),
    ];
    if has_extra_binding {
        entries.push(uniform_entry(4, false));
    }
    let pair = Arc::new(try_compile_compute_pipe(
        device,
        "rona_custom_tr_tex_wgsl",
        "rona_custom_tr_tex_wgsl_pipe",
        wgsl_source,
        "main",
        &entries,
    )?);
    cache.insert(key, Arc::clone(&pair));
    Ok(pair)
}

/// Compiles one pass of a declarative multi-pass WGSL render graph (`ShaderPassSpec`).
///
/// Deterministic bindings:
/// - `@binding(0)`: `dst_tex` (`texture_storage_2d<rgba8unorm | rgba16float, write>`)
/// - `@binding(1)`: `sys` (`var<uniform> vec4<f32>`)
/// - `@binding(2)`: `extra` (`var<uniform> array<vec4<f32>, 4>`)
/// - `@binding(3..3+input_count)`: `texture_2d<f32>` inputs in `pass.inputs` order
/// - `@binding(3+input_count)`: optional `sampler` when `has_sampler == true`
pub(crate) fn compile_custom_multipass_pipeline(
    device: &wgpu::Device,
    cache: &mut PipelineLruCache,
    wgsl_source: &str,
    entry_point: &str,
    target_format: rona_core::PassTargetFormat,
    input_count: usize,
    has_sampler: bool,
) -> Result<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>, String> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    wgsl_source.hash(&mut hasher);
    entry_point.hash(&mut hasher);
    target_format.hash(&mut hasher);
    input_count.hash(&mut hasher);
    has_sampler.hash(&mut hasher);
    // Bit 6 distinguishes declarative multi-pass pipelines.
    let binding_flags = (1u8 << 6)
        | (u8::from(matches!(target_format, rona_core::PassTargetFormat::Rgba16Float)))
        | (u8::from(has_sampler) << 1)
        | (((input_count.min(7)) as u8) << 2);
    let key = PipelineKey {
        source_hash: hasher.finish(),
        source_len: wgsl_source.len(),
        binding_flags,
    };
    if let Some(entry) = cache.get(key) {
        return Ok(entry);
    }

    let wgpu_fmt = match target_format {
        rona_core::PassTargetFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        rona_core::PassTargetFormat::Rgba16Float => wgpu::TextureFormat::Rgba16Float,
    };
    let mut entries = vec![
        storage_tex_entry(0, wgpu_fmt),
        uniform_entry(1, false),
        uniform_entry(2, false),
    ];
    for i in 0..input_count {
        entries.push(tex_2d_entry(3 + i as u32, has_sampler));
    }
    if has_sampler {
        entries.push(sampler_entry(3 + input_count as u32));
    }

    let pair = Arc::new(try_compile_compute_pipe(
        device,
        "rona_custom_multipass_wgsl",
        "rona_custom_multipass_pipe",
        wgsl_source,
        entry_point,
        &entries,
    )?);
    cache.insert(key, Arc::clone(&pair));
    Ok(pair)
}

pub(crate) fn validate_wgsl_source(source: &str, device: Option<&wgpu::Device>) -> Result<(), String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("WGSL shader source is empty".to_string());
    }
    if !trimmed.contains("@compute") {
        return Err("WGSL compute shader must declare a @compute entry point".to_string());
    }
    if !trimmed.contains("@workgroup_size") {
        return Err("WGSL compute shader must specify @workgroup_size(...)".to_string());
    }
    if !trimmed.contains("fn main") {
        return Err("WGSL compute shader must define a `fn main` entry point".to_string());
    }

    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut depth_brace = 0i32;
    let mut depth_paren = 0i32;
    let mut depth_bracket = 0i32;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err("WGSL shader contains an unterminated block comment".to_string());
            }
            continue;
        }
        match bytes[i] {
            b'{' => depth_brace += 1,
            b'}' => {
                depth_brace -= 1;
                if depth_brace < 0 {
                    return Err("WGSL shader has an unmatched closing '}'".to_string());
                }
            }
            b'(' => depth_paren += 1,
            b')' => {
                depth_paren -= 1;
                if depth_paren < 0 {
                    return Err("WGSL shader has an unmatched closing ')'".to_string());
                }
            }
            b'[' => depth_bracket += 1,
            b']' => {
                depth_bracket -= 1;
                if depth_bracket < 0 {
                    return Err("WGSL shader has an unmatched closing ']'".to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    if depth_brace != 0 || depth_paren != 0 || depth_bracket != 0 {
        return Err(format!(
            "WGSL shader has unbalanced delimiters (braces={depth_brace}, parens={depth_paren}, brackets={depth_bracket})"
        ));
    }

    if let Some(dev) = device {
        let scope = dev.push_error_scope(wgpu::ErrorFilter::Validation);
        let _module = dev.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_wgsl_validate"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        if let Some(err) = block_on_sync(scope.pop()) {
            return Err(format!("WGSL compilation error: {err}"));
        }
    }

    Ok(())
}
