use rona_core::{evaluate_scene, EvalContext, MediaFit, Node, Package, RenderPlan, Scene};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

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

    /// Optional native-resolution RGBA8 path: returns `(src_w, src_h, rgba_bytes)` independent of
    /// gizmo/box size so scaling and `MediaFit` run 100% on GPU via `Affine` (0 CPU resize on drag).
    fn sample_video_frame_native(
        &mut self,
        _asset_id: Uuid,
        _media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        None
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

    /// Optional native-resolution NV12 path: returns `(src_w, src_h, nv12_bytes, bt709, tv_range)`
    /// (`src_w % 4 == 0 && src_h % 2 == 0`) independent of gizmo/box size for 100% GPU scaling + YUV->RGBA.
    fn sample_video_frame_nv12_native(
        &mut self,
        _asset_id: Uuid,
        _media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>, bool, bool)> {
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

/// Generic `FrameProvider` wrapper that automatically resolves `Content::Transition`
/// `target_a` / `target_b` nodes from `Scene` into GPU-resident `TransitionSource::Plan`s
/// whenever the inner provider does not supply pre-sampled transition frames.
///
/// Works identically across Desktop (Tauri/FFmpeg), Web (WASM WebGPU), and `rona-export`
/// with zero CPU readback and full preservation of per-clip child effects, transforms, and masks.
pub struct SceneTransitionProvider<'a, 'b> {
    scene: &'a Scene,
    inner: Option<&'a mut (dyn FrameProvider + 'b)>,
}

impl<'a, 'b> SceneTransitionProvider<'a, 'b> {
    pub fn new(scene: &'a Scene, inner: Option<&'a mut (dyn FrameProvider + 'b)>) -> Self {
        Self { scene, inner }
    }

    fn find_node<'n>(root: &'n Node, target: Uuid) -> Option<&'n Node> {
        if root.id == target {
            return Some(root);
        }
        for child in &root.children {
            if let Some(found) = Self::find_node(child, target) {
                return Some(found);
            }
        }
        None
    }

    fn build_single_node_plan(scene: &Scene, node: &Node, timeline_time: f64) -> RenderPlan {
        let mut isolated = node.clone();
        isolated.visible = true;
        let scene_dur = scene.effective_duration().unwrap_or(6.0).max(0.1);
        let start = isolated.timing.start.max(0.0);
        let dur = isolated.timing.duration.unwrap_or(scene_dur).max(0.05);
        let max_t = (start + dur - 0.001).max(start);
        let eval_time = timeline_time.clamp(start, max_t);

        let mut sub_scene = Scene::new(scene.root.name.clone(), scene.width, scene.height, scene.fps);
        sub_scene.root.timing = scene.root.timing.clone();
        sub_scene.inputs = scene.inputs.clone();
        sub_scene.root.timing = scene.root.timing.clone();
        sub_scene.root.children.push(isolated);
        evaluate_scene(&sub_scene, eval_time, &EvalContext::default())
    }

    pub fn sample_from_scene(
        scene: &Scene,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        timeline_time: f64,
    ) -> Option<(TransitionSource, TransitionSource)> {
        let id_a = target_a?;
        let id_b = target_b?;
        let node_a = Self::find_node(&scene.root, id_a)?;
        let node_b = Self::find_node(&scene.root, id_b)?;
        let plan_a = Self::build_single_node_plan(scene, node_a, timeline_time);
        let plan_b = Self::build_single_node_plan(scene, node_b, timeline_time);
        Some((
            TransitionSource::Plan(Box::new(plan_a)),
            TransitionSource::Plan(Box::new(plan_b)),
        ))
    }
}

impl FrameProvider for SceneTransitionProvider<'_, '_> {
    fn sample_video_frame(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        self.inner
            .as_deref_mut()?
            .sample_video_frame(asset_id, media_time, width, height)
    }

    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        self.inner
            .as_deref_mut()?
            .sample_video_frame_fit(asset_id, media_time, width, height, fit)
    }

    fn sample_video_frame_native(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>)> {
        self.inner
            .as_deref_mut()?
            .sample_video_frame_native(asset_id, media_time)
    }

    fn sample_video_frame_nv12_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: MediaFit,
    ) -> Option<(Arc<Vec<u8>>, bool, bool)> {
        self.inner
            .as_deref_mut()?
            .sample_video_frame_nv12_fit(asset_id, media_time, width, height, fit)
    }

    fn sample_video_frame_nv12_native(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
    ) -> Option<(u32, u32, Arc<Vec<u8>>, bool, bool)> {
        self.inner
            .as_deref_mut()?
            .sample_video_frame_nv12_native(asset_id, media_time)
    }

    fn sample_video_texture_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        fit: MediaFit,
    ) -> Option<(wgpu::TextureView, u32, u32)> {
        self.inner
            .as_deref_mut()?
            .sample_video_texture_fit(asset_id, media_time, width, height, fit)
    }

    fn sample_transition_sources(
        &mut self,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(TransitionSource, TransitionSource)> {
        if let Some(ref mut fp) = self.inner {
            if let Some(pair) = fp.sample_transition_sources(target_a, target_b, timeline_time, width, height) {
                return Some(pair);
            }
        }
        Self::sample_from_scene(self.scene, target_a, target_b, timeline_time)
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
    pub elements: &'a [Package],
    pub asset_paths: Option<&'a HashMap<Uuid, PathBuf>>,
    bundled: Option<BundledOverlay<'a>>,
    pub custom_fonts: &'a [&'a [u8]],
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
        }
    }

    pub const fn with_elements(mut self, elements: &'a [Package]) -> Self {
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

    /// Creates a zero-clone child `AssetStore` that overlays `extra_bundled` on top of `self`.
    #[cfg(test)]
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
        }
    }

    pub fn asset_path(&self, asset_id: Uuid) -> Option<&'a PathBuf> {
        self.asset_paths.and_then(|m| m.get(&asset_id))
    }

    pub fn bundled_asset(&self, rel_path: &str) -> Option<&'a [u8]> {
        self.bundled.as_ref().and_then(|o| o.get(rel_path))
    }

    pub fn find_element(&self, target_id: Uuid) -> Option<&'a Package> {
        self.elements.iter().find(|e| e.manifest.id == target_id)
    }
}
