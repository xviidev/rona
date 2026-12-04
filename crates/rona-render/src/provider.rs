use rona_core::{MediaFit, RenderItem, RenderPlan, RonaPackage};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;
use vello::kurbo::Affine;

/// Input for one side of a GPU-resident transition (clip A or clip B).
/// Supports raw RGBA frames or full sub-`RenderPlan` trees rendered directly into VRAM
/// (`scratch_a` / `scratch_b`) with zero CPU readback.
#[derive(Clone)]
pub enum TransitionSource {
    RawRgba(Arc<Vec<u8>>),
    RawNv12 {
        data: Arc<Vec<u8>>,
        bt709: bool,
        tv_range: bool,
    },
    Plan(Box<RenderPlan>),
}

/// Video and transition frame provider trait implemented by `rona-reel` / `rona-app` / `rona-media`.
pub trait FrameProvider {
    /// Returns a shared RGBA8 frame (`width * height * 4` bytes) for `asset_id` at `media_time`.
    fn sample_video_frame(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Arc<Vec<u8>>>;

    /// Variant with explicit `MediaFit` (`Contain` / `Cover` / `Fill` / `None`).
    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        _fit: MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        self.sample_video_frame(asset_id, media_time, width, height)
    }

    /// Optional zero-swscale NV12 upload path: returns `(nv12_bytes, bt709, tv_range)`
    /// (`width * height * 3 / 2` bytes) for GPU-side NV12 -> RGBA conversion (2.67x less PCIe traffic).
    fn sample_video_frame_nv12_fit(
        &mut self,
        _asset_id: Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
        _fit: MediaFit,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        None
    }

    /// Optional zero-copy GPU texture input path (e.g. Android `MediaCodec` `AHardwareBuffer` -> Vulkan -> `wgpu::TextureView`,
    /// or desktop hardware decoder surface): returns `(texture_view, src_width, src_height)` with ZERO CPU byte copies.
    fn sample_video_texture_fit(
        &mut self,
        _asset_id: Uuid,
        _media_time: f64,
        _width: u32,
        _height: u32,
        _fit: MediaFit,
    ) -> Option<(wgpu::TextureView, u32, u32)> {
        None
    }

    /// Optional: provides `(source_a, source_b)` for `ResolvedNodeBody::Transition`.
    /// Returning `TransitionSource::Plan` renders each clip 100% GPU-resident into VRAM
    /// without mid-frame CPU readback.
    fn sample_transition_sources(
        &mut self,
        _target_a: Option<Uuid>,
        _target_b: Option<Uuid>,
        _timeline_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<(TransitionSource, TransitionSource)> {
        None
    }
}

/// Extension trait for rendering `RonaBody::Custom` nodes on GPU and SVG backends.
pub trait CustomNodeRenderer {
    fn render_gpu(
        &self,
        _scene: &mut vello::Scene,
        _transform: Affine,
        _item: &RenderItem,
        _kind: &str,
        _data: &HashMap<String, rona_core::serde_json::Value>,
    ) {
    }

    fn render_svg(
        &self,
        _item: &RenderItem,
        _kind: &str,
        _data: &HashMap<String, rona_core::serde_json::Value>,
    ) -> Option<String> {
        None
    }
}

/// Layered zero-clone lookup for bundled `.rona` binary assets (supports nested `ComponentRef` overlays).
#[derive(Clone, Copy)]
struct BundledOverlay<'a> {
    current: &'a HashMap<String, Vec<u8>>,
    parent: Option<&'a BundledOverlay<'a>>,
}

impl<'a> BundledOverlay<'a> {
    fn get(&self, key: &str) -> Option<&'a [u8]> {
        if let Some(v) = self.current.get(key) {
            return Some(v.as_slice());
        }
        let mut cur = self.parent;
        while let Some(p) = cur {
            if let Some(v) = p.current.get(key) {
                return Some(v.as_slice());
            }
            cur = p.parent;
        }
        None
    }
}

/// Zero-clone borrowed asset store passed into `RenderContext` render calls.
/// Eliminates per-frame `HashMap::clone()` of bundled assets and supports nested `ComponentRef` overlays.
#[derive(Clone, Copy)]
pub struct AssetStore<'a> {
    pub elements: &'a [RonaPackage],
    pub asset_paths: Option<&'a HashMap<Uuid, PathBuf>>,
    bundled: Option<BundledOverlay<'a>>,
    pub custom_fonts: &'a [&'a [u8]],
    pub custom_renderer: Option<&'a dyn CustomNodeRenderer>,
}

impl<'a> Default for AssetStore<'a> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<'a> AssetStore<'a> {
    pub const fn empty() -> Self {
        Self {
            elements: &[],
            asset_paths: None,
            bundled: None,
            custom_fonts: &[],
            custom_renderer: None,
        }
    }

    pub const fn with_elements(mut self, elements: &'a [RonaPackage]) -> Self {
        self.elements = elements;
        self
    }

    pub const fn with_asset_paths(mut self, asset_paths: &'a HashMap<Uuid, PathBuf>) -> Self {
        self.asset_paths = Some(asset_paths);
        self
    }

    pub const fn with_bundled_assets(mut self, bundled: &'a HashMap<String, Vec<u8>>) -> Self {
        self.bundled = Some(BundledOverlay {
            current: bundled,
            parent: None,
        });
        self
    }

    pub const fn with_custom_fonts(mut self, custom_fonts: &'a [&'a [u8]]) -> Self {
        self.custom_fonts = custom_fonts;
        self
    }

    pub const fn with_custom_renderer(
        mut self,
        custom_renderer: &'a dyn CustomNodeRenderer,
    ) -> Self {
        self.custom_renderer = Some(custom_renderer);
        self
    }

    /// Creates a zero-clone child `AssetStore` that overlays `extra_bundled` on top of `self`.
    pub(crate) fn with_bundled_overlay(&'a self, extra_bundled: &'a HashMap<String, Vec<u8>>) -> Self {
        if extra_bundled.is_empty() {
            return *self;
        }
        Self {
            elements: self.elements,
            asset_paths: self.asset_paths,
            bundled: Some(BundledOverlay {
                current: extra_bundled,
                parent: self.bundled.as_ref(),
            }),
            custom_fonts: self.custom_fonts,
            custom_renderer: self.custom_renderer,
        }
    }

    pub fn asset_path(&self, asset_id: Uuid) -> Option<&'a PathBuf> {
        self.asset_paths.and_then(|m| m.get(&asset_id))
    }

    pub fn bundled_asset(&self, rel_path: &str) -> Option<&'a [u8]> {
        self.bundled.as_ref().and_then(|o| o.get(rel_path))
    }

    pub fn find_element(&self, target_id: Uuid) -> Option<&'a RonaPackage> {
        self.elements.iter().find(|e| e.manifest.id == target_id)
    }
}
