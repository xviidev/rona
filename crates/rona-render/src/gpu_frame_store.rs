//! Zero-CPU GPU-resident external frame store implementing [`FrameProvider`].
//!
//! Used by WebGPU (`crates/rona-wasm` + Mediabunny `VideoFrame` / `ImageBitmap`)
//! and hardware-decoded desktop/mobile video pipelines so decoded frames stay 100%
//! in GPU VRAM and enter `rona-render` via [`FrameProvider::sample_video_texture_fit`]
//! with zero CPU readback or `copyTo()` byte transfers.

use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use crate::provider::FrameProvider;
use rona_core::MediaFit;

struct GpuFrameSlot {
    _texture: Option<wgpu::Texture>,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
    pts_secs: f64,
}

/// GPU-resident video/image texture registry implementing [`FrameProvider`].
///
/// Never allocates or returns CPU RGBA/NV12 byte buffers — `sample_video_texture_fit`
/// hands `rona-render` a direct `wgpu::TextureView` already residing in VRAM.
#[derive(Default)]
pub struct GpuExternalFrameStore {
    slots: HashMap<Uuid, GpuFrameSlot>,
}

impl GpuExternalFrameStore {
    pub fn new() -> Self {
        Self {
            slots: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn pts_for(&self, asset_id: Uuid) -> Option<f64> {
        self.slots.get(&asset_id).map(|s| s.pts_secs)
    }

    pub fn remove(&mut self, asset_id: Uuid) {
        self.slots.remove(&asset_id);
    }

    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// Registers an externally-owned GPU `TextureView` (e.g. Vulkan/DX12/Metal hardware decoder
    /// surface or WebGPU texture) with zero CPU byte copies.
    pub fn insert_texture_view(
        &mut self,
        asset_id: Uuid,
        view: wgpu::TextureView,
        width: u32,
        height: u32,
        pts_secs: f64,
    ) {
        self.slots.insert(
            asset_id,
            GpuFrameSlot {
                _texture: None,
                view,
                width: width.max(1),
                height: height.max(1),
                pts_secs,
            },
        );
    }

    /// Zero-CPU GPU-to-GPU upload on `wasm32`/WebGPU from a browser `VideoFrame`,
    /// `ImageBitmap`, `HTMLCanvasElement`, or `OffscreenCanvas` via
    /// `wgpu::Queue::copy_external_image_to_texture`.
    #[cfg(target_arch = "wasm32")]
    pub fn upload_external_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        asset_id: Uuid,
        source: wgpu::ExternalImageSource,
        width: u32,
        height: u32,
        pts_secs: f64,
    ) {
        let w = width.max(1);
        let h = height.max(1);
        let needs_alloc = match self.slots.get(&asset_id) {
            Some(slot) => slot._texture.is_none() || slot.width != w || slot.height != h,
            None => true,
        };
        if needs_alloc {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("rona_gpu_external_video_frame"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.slots.insert(
                asset_id,
                GpuFrameSlot {
                    _texture: Some(texture),
                    view,
                    width: w,
                    height: h,
                    pts_secs,
                },
            );
        }

        if let Some(slot) = self.slots.get_mut(&asset_id) {
            slot.pts_secs = pts_secs;
            if let Some(tex) = slot._texture.as_ref() {
                queue.copy_external_image_to_texture(
                    &wgpu::CopyExternalImageSourceInfo {
                        source,
                        origin: wgpu::Origin2d::ZERO,
                        flip_y: false,
                    },
                    wgpu::CopyExternalImageDestInfo {
                        texture: tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                        color_space: wgpu::PredefinedColorSpace::Srgb,
                        premultiplied_alpha: false,
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
    }
}

impl FrameProvider for GpuExternalFrameStore {
    fn sample_video_frame(
        &mut self,
        _asset_id: Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        // Strictly GPU-only: never triggers CPU byte transfer.
        None
    }

    fn sample_video_texture_fit(
        &mut self,
        asset_id: Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
        _fit: MediaFit,
    ) -> Option<(wgpu::TextureView, u32, u32)> {
        self.slots
            .get(&asset_id)
            .map(|slot| (slot.view.clone(), slot.width, slot.height))
    }
}
