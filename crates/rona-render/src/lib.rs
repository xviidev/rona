pub mod context;
#[cfg(not(target_arch = "wasm32"))]
pub mod frame_cache;
pub mod gpu_frame_store;
pub mod provider;
pub mod registry;
#[cfg(feature = "svg")]
pub mod svg;
pub mod surface;
pub mod target;
pub mod text;

mod gpu;
mod pipeline;
mod vector;

pub use context::{RenderConfig, RenderContext, RenderError};
pub use pipeline::compositing::blurred_bg_dims;
pub use vector::shapes::build_item_local_bezpath;
pub use gpu_frame_store::GpuExternalFrameStore;
pub use provider::{AssetStore, FrameProvider, SceneTransitionProvider, TransitionSource};
pub use registry::EffectRegistry;
#[cfg(feature = "svg")]
pub use svg::{
    render_items_to_svg, render_items_to_svg_with_fonts, render_plan_to_svg, scene_to_svg,
};
#[cfg(not(target_arch = "wasm32"))]
pub use frame_cache::{merge_time_ranges, HybridFrameCache};
pub use surface::{GizmoHandleGpu, PresentParams, SurfacePresenter, MAX_SDF_GIZMO_HANDLES};
pub use target::{AsyncExportTicket, ExportFormat, RenderOutput, RenderTarget};
pub use text::{
    FontRegistry, GpuGlyph, GpuGlyphRun, TextLayoutMetrics, TextLineMetrics, TextStyleSpec,
    BUNDLED_FALLBACK_FONT, MAX_LINE_HEIGHT, MIN_LINE_HEIGHT,
};
pub use wgpu;

pub mod prelude {
    pub use crate::context::{RenderConfig, RenderContext, RenderError};
    pub use crate::gpu_frame_store::GpuExternalFrameStore;
    pub use crate::provider::{AssetStore, FrameProvider, TransitionSource};
    pub use crate::registry::EffectRegistry;
    pub use crate::surface::{PresentParams, SurfacePresenter};
    pub use crate::target::{AsyncExportTicket, ExportFormat, RenderOutput, RenderTarget};
    pub use crate::text::{FontRegistry, TextLayoutMetrics, TextLineMetrics, TextStyleSpec};
}

/// Validates WGSL compute shader structure without requiring an active GPU context.
/// For full GPU compilation validation, prefer `RenderContext::validate_wgsl`.
pub fn validate_wgsl(source: &str) -> Result<(), RenderError> {
    RenderContext::validate_wgsl_static(source)
}

/// Saves a straight-RGBA8 buffer to a PNG file on disk.
pub fn save_rgba_png(path: &std::path::Path, rgba: &[u8], w: u32, h: u32) -> Result<(), RenderError> {
    image::save_buffer(path, rgba, w, h, image::ColorType::Rgba8)
        .map_err(|e| RenderError::Io(format!("Failed to save PNG: {e}")))
}

pub use crate::text::draw::sample_text_path_local_points;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::cache::LruCache;
    use rona_base::{EffectDescriptor, EffectDomain, ParamSchema};
    use rona_core::{
        evaluate_scene, Bindable, Content, EffectSpec, EvalContext, Frame, MaskCombineMode,
        MaskKind, MaskSpec, Node, Paint, ParamValue, Scene, ShaderSource, ShapeGeometry,
        Style, TextDoc, Timing, TransitionSpec,
    };
    use std::collections::HashMap;
    use std::sync::Arc;
    use uuid::Uuid;

    #[test]
    fn lru_cache_promotes_hits_and_respects_byte_budget() {
        let mut cache = LruCache::new(4, 100);
        cache.insert(1, 40, "one");
        cache.insert(2, 40, "two");
        assert_eq!(cache.get(1), Some("one"));
        cache.insert(3, 40, "three");
        assert_eq!(cache.get(2), None);
        assert_eq!(cache.get(1), Some("one"));
        assert_eq!(cache.get(3), Some("three"));
        assert_eq!(cache.total_bytes, 80);
    }

    #[test]
    fn asset_store_zero_clone_overlay_lookup_works() {
        let mut base = HashMap::new();
        base.insert("a.png".to_string(), vec![1u8, 2, 3]);
        base.insert("shared.png".to_string(), vec![10u8]);

        let mut overlay = HashMap::new();
        overlay.insert("shared.png".to_string(), vec![99u8]);
        overlay.insert("b.png".to_string(), vec![4u8, 5]);

        let store = AssetStore::empty().with_bundled_assets(&base);
        let child = store.with_bundled_overlay(&overlay);

        assert_eq!(child.bundled_asset("a.png"), Some([1u8, 2, 3].as_slice()));
        assert_eq!(child.bundled_asset("assets/a.png"), Some([1u8, 2, 3].as_slice()));
        assert_eq!(child.bundled_asset("shared.png"), Some([99u8].as_slice()));
        assert_eq!(child.bundled_asset("b.png"), Some([4u8, 5].as_slice()));
        assert_eq!(store.bundled_asset("shared.png"), Some([10u8].as_slice()));
    }

    #[test]
    fn asset_store_rejects_untrusted_local_paths_by_default_and_enforces_allowed_roots() {
        let tmp_root = std::env::temp_dir().join(format!("rona_asset_sec_{}", uuid::Uuid::new_v4()));
        let allowed = tmp_root.join("project");
        let outside = tmp_root.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let inside_file = allowed.join("hero.png");
        let outside_file = outside.join("secret.png");
        std::fs::write(&inside_file, b"PNG").unwrap();
        std::fs::write(&outside_file, b"SECRET").unwrap();

        // Default AssetStore::empty() menolak semua path disk mentah (termasuk file valid sekalipun).
        let empty = AssetStore::empty();
        assert!(empty.resolve_local_path(inside_file.to_str().unwrap()).is_none());
        assert!(empty.resolve_local_path("\\\\attacker\\share\\probe.png").is_none());
        assert!(empty.resolve_local_path("file:///C:/Windows/win.ini").is_none());

        // Dengan allowed_roots: menerima file di dalam root, menolak traversal keluar root & UNC.
        let roots = [allowed.clone()];
        let scoped = AssetStore::empty().with_allowed_roots(&roots);
        assert!(scoped.resolve_local_path("hero.png").is_some());
        assert!(scoped.resolve_local_path(inside_file.to_str().unwrap()).is_some());
        assert!(scoped.resolve_local_path("../outside/secret.png").is_none());
        assert!(scoped.resolve_local_path(outside_file.to_str().unwrap()).is_none());
        assert!(scoped.resolve_local_path("\\\\attacker\\share\\probe.png").is_none());

        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn effect_registry_resolves_base_and_vendor_with_identical_contract() {
        let mut reg = EffectRegistry::with_base();
        assert!(reg.get_effect("base:blur").is_some());
        assert!(reg.get_effect("base:color_adjust").is_some());
        assert!(reg.get_transition("base:crossfade").is_some());
        assert!(reg.get_transition("base:wipe").is_some());

        // Register a custom vendor:* effect using the exact same EffectDescriptor contract
        let vendor_wgsl = r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (id.x >= w || id.y >= h) { return; }
    let idx = id.y * w + id.x;
    pixels[idx] = 0xFF00FF00u;
}
"#;
        reg.register_effect(EffectDescriptor {
            id: "vendor:acme/green_fill".to_string(),
            label: "Green Fill".to_string(),
            category: "Vendor".to_string(),
            mode: String::new(),
            domain: EffectDomain::Visual,
            params: vec![ParamSchema::float("mix", "Mix", 1.0, 0.0, 1.0, 0.05)],
            requires: vec![],
            shader: None,
            wgsl: Some(vendor_wgsl.to_string()),
            passes: Vec::new(),
            dsp_chain: None,
        });

        let resolved = rona_core::ResolvedEffect {
            id: "vendor:acme/green_fill".to_string(),
            params: HashMap::from([("mix".to_string(), ParamValue::Float(1.0))]),
            shader: None,
            requires: vec![],
        };
        let ops = reg.resolve_effect_ops(&resolved, &AssetStore::empty(), 1.0, |_| None);
        assert_eq!(ops.len(), 1);
        assert!(matches!(ops[0], crate::registry::GpuEffectOp::CustomShader { .. }));

        // Audio effects must be ignored by the visual renderer
        let audio_fx = rona_core::ResolvedEffect {
            id: "base:audio/eq".to_string(),
            params: HashMap::new(),
            shader: None,
            requires: vec![],
        };
        assert!(reg
            .resolve_effect_ops(&audio_fx, &AssetStore::empty(), 1.0, |_| None)
            .is_empty());
    }

    #[test]
    fn scene_v1_svg_export_renders_shape_and_text() {
        let mut bg = Node::new("BG", Content::Shape(ShapeGeometry::Rect));
        bg.frame = Frame::sized(320.0, 180.0);
        bg.style.fills.push(Bindable::Static(Paint::solid("#102030")));

        let mut txt = Node::new("Title", Content::Text(TextDoc::plain("RONA V1")));
        txt.style.fills.push(Bindable::Static(Paint::solid("#FFFFFF")));

        let mut scene = Scene::new("svg_test", 320, 180, 30);
        scene.root = scene.root.with_child(bg).with_child(txt);

        let svg = scene_to_svg(&scene, &[]);
        assert!(svg.contains("<svg"), "Expected valid SVG root");
        assert!(svg.contains("RONA V1") || svg.contains("<rect"));
    }

    static GPU_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn gpu_render_base_effect_and_vendor_wgsl_if_adapter_available() {
        let _gpu_guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut ctx) = RenderContext::new_headless(RenderConfig::new(64, 64)) else {
            // Headless VM without GPU/llvmpipe skips hardware execution gracefully
            return;
        };

        let mut bg = Node::new("BG", Content::Shape(ShapeGeometry::Rect));
        bg.frame = Frame::sized(64.0, 64.0);
        bg.style.fills.push(Bindable::Static(Paint::solid("#804020")));

        // Apply base:blur effect node
        let blur_fx = Node::new("Blur", Content::Effect(EffectSpec::new("base:blur").with_param("radius", ParamValue::Float(4.0))));
        // Apply vendor:* custom WGSL effect node
        let vendor_wgsl = r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (id.x >= w || id.y >= h) { return; }
    let idx = id.y * w + id.x;
    pixels[idx] = 0xFF22CC44u;
}
"#;
        let vendor_fx = Node::new(
            "VendorTint",
            Content::Effect(
                EffectSpec::new("vendor:test/fill")
                    .with_shader(ShaderSource::wgsl(vendor_wgsl))
                    .with_param("mix", ParamValue::Float(1.0)),
            ),
        );

        let mut scene = Scene::new("gpu_test", 64, 64, 30);
        scene.root = scene.root.with_child(bg).with_child(blur_fx).with_child(vendor_fx);

        let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("GPU Schema v1 effect render failed");
        let c = (32 * 64 + 32) * 4;
        assert!(rgba[c + 3] > 200, "Expected opaque output pixel");
    }

    #[test]
    fn gpu_mask_and_transition_v1_if_adapter_available() {
        let _gpu_guard = GPU_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(mut ctx) = RenderContext::new_headless(RenderConfig::new(64, 64)) else {
            return;
        };

        let mut mask_node = Node::new("CircleMask", Content::Shape(ShapeGeometry::Ellipse));
        mask_node.frame = Frame::rect(16.0, 16.0, 32.0, 32.0);
        mask_node
            .style
            .fills
            .push(Bindable::Static(Paint::solid("#FFFFFF")));
        let mask_id = mask_node.id;

        let mut target = Node::new("Target", Content::Shape(ShapeGeometry::Rect));
        target.frame = Frame::sized(64.0, 64.0);
        target
            .style
            .fills
            .push(Bindable::Static(Paint::solid("#FF0055")));
        target.style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 2.0,
            keep_mask_visible: false,
        });

        let mut scene = Scene::new("gpu_test", 64, 64, 30);
        scene.root = scene.root.with_child(mask_node).with_child(target);
        let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
        let rgba = ctx
            .render_to_rgba(&plan, None, &AssetStore::empty())
            .expect("GPU mask render failed");
        let center_a = rgba[(32 * 64 + 32) * 4 + 3];
        let corner_a = rgba[(2 * 64 + 2) * 4 + 3];
        assert!(center_a > 200, "Center inside mask should be opaque");
        assert!(corner_a < 20, "Corner outside mask should be transparent");

        // Transition node via base:crossfade
        struct StubTr {
            a: Arc<Vec<u8>>,
            b: Arc<Vec<u8>>,
        }
        impl FrameProvider for StubTr {
            fn sample_video_frame(&mut self, _: Uuid, _: f64, _: u32, _: u32) -> Option<Arc<Vec<u8>>> {
                None
            }
            fn sample_transition_sources(
                &mut self,
                _: Option<Uuid>,
                _: Option<Uuid>,
                _: f64,
                _: u32,
                _: u32,
            ) -> Option<(TransitionSource, TransitionSource)> {
                Some((
                    TransitionSource::RawRgba(Arc::clone(&self.a)),
                    TransitionSource::RawRgba(Arc::clone(&self.b)),
                ))
            }
        }
        let mut tr = Node::new(
            "Crossfade",
            Content::Transition(TransitionSpec::new("base:crossfade")),
        );
        tr.timing = Timing { start: 0.0, duration: Some(1.0) };
        tr.style = Style::default();
        let mut tr_scene = Scene::new("gpu_test", 64, 64, 30);
        tr_scene.root = tr_scene.root.with_child(tr);
        let tr_plan = evaluate_scene(&tr_scene, 0.5, &EvalContext::default());
        let mut prov = StubTr {
            a: Arc::new(vec![200u8; 64 * 64 * 4]),
            b: Arc::new(vec![40u8; 64 * 64 * 4]),
        };
        let out = ctx
            .render_to_rgba(&tr_plan, Some(&mut prov), &AssetStore::empty())
            .expect("GPU transition render failed");
        assert_eq!(out.len(), 64 * 64 * 4);

        // Regresi Z-index Reel: meski target_a & target_b memiliki frame.z lebih besar dari node
        // Transition (mis. klip lama REEL_Z_VIDEO = 1000 sementara transisi z = 0), target klip
        // tidak boleh digambar ulang menimpa hasil transisi.
        let mut clip_a = Node::new("ClipRed", Content::Shape(ShapeGeometry::Rect))
            .with_frame(Frame::full())
            .with_timing(0.0, Some(2.0));
        clip_a.frame.z = 1000;
        clip_a.style.fills = vec![rona_core::Bindable::Static(Paint::solid("#FF0000"))];
        let id_a = clip_a.id;

        let mut clip_b = Node::new("ClipBlue", Content::Shape(ShapeGeometry::Rect))
            .with_frame(Frame::full())
            .with_timing(2.0, Some(2.0));
        clip_b.frame.z = 1000;
        clip_b.style.fills = vec![rona_core::Bindable::Static(Paint::solid("#0000FF"))];
        let id_b = clip_b.id;

        let mut tr_spec = TransitionSpec::new("base:crossfade");
        tr_spec.target_a = Some(id_a);
        tr_spec.target_b = Some(id_b);
        let mut tr_z0 = Node::new("TrZ0", Content::Transition(tr_spec))
            .with_frame(Frame::full())
            .with_timing(1.5, Some(1.0));
        tr_z0.frame.z = 0; // sengaja z = 0 < 1000

        let mut z_scene = Scene::new("tr_z_regression", 64, 64, 30);
        z_scene.root.children.push(clip_a);
        z_scene.root.children.push(clip_b);
        z_scene.root.children.push(tr_z0);

        let mid_plan = evaluate_scene(&z_scene, 2.0, &EvalContext::default());
        let mut scene_tr_prov = SceneTransitionProvider::new(&z_scene, None);
        let mid_rgba = ctx
            .render_to_rgba(&mid_plan, Some(&mut scene_tr_prov), &AssetStore::empty())
            .expect("GPU scene transition render failed");
        let px_r = mid_rgba[(32 * 64 + 32) * 4];
        let px_b = mid_rgba[(32 * 64 + 32) * 4 + 2];
        assert!(
            px_r > 40 && px_b > 40,
            "Pada titik tengah crossfade (t=2.0s), warna harus campuran merah & biru, bukan tertimpa penuh oleh ClipBlue (got R={px_r}, B={px_b})"
        );
    }
}
