//! Utilitas render real GPU preview untuk paket transisi, efek visual, dan preset animasi.
//!
//! Mengeksekusi shader WGSL / `Animation` asli milik paket (baik `base:*` maupun paket eksternal
//! user `user:*`/`vendor:*`) pada mini-scene fotografi ringan (mis. 120x76 px) dengan aset
//! sampel ter-embed (`preview_a.jpg` dan `preview_b.jpg`).

use std::collections::HashMap;
use std::sync::OnceLock;

use rona_base::PackageCatalog;
use rona_core::{
    evaluate_scene_simple, Bindable, Color, Content, CornerSpec, EffectSpec, Frame, MediaFit,
    Node, Paint, Scene, ShapeGeometry, StrokeSpec, TransitionSpec, Vec2,
};
use rona_render::{AssetStore, RenderContext, SceneTransitionProvider};

const PREVIEW_SCENE_A_KEY: &str = "preview/scene_a.jpg";
const PREVIEW_SCENE_B_KEY: &str = "preview/scene_b.jpg";
const PREVIEW_SCENE_A_BYTES: &[u8] = include_bytes!("../assets/preview_a.jpg");
const PREVIEW_SCENE_B_BYTES: &[u8] = include_bytes!("../assets/preview_b.jpg");

fn preview_bundled_assets() -> &'static HashMap<String, Vec<u8>> {
    static ASSETS: OnceLock<HashMap<String, Vec<u8>>> = OnceLock::new();
    ASSETS.get_or_init(|| {
        let mut map = HashMap::with_capacity(2);
        map.insert(PREVIEW_SCENE_A_KEY.to_string(), PREVIEW_SCENE_A_BYTES.to_vec());
        map.insert(PREVIEW_SCENE_B_KEY.to_string(), PREVIEW_SCENE_B_BYTES.to_vec());
        map
    })
}

fn preview_image_content(src: &str) -> Content {
    Content::Image {
        asset_id: None,
        src: Bindable::Static(src.to_string()),
        fit: MediaFit::Cover,
        focal: Vec2::new(0.5, 0.5),
    }
}

/// Membangun mini-scene fotografi dan mengevaluasinya pada `progress` (`0.0..=1.0`),
/// lalu merendernya di GPU menggunakan `RenderContext` asli.
pub fn render_package_preview_rgba(
    renderer: &mut RenderContext,
    catalog: &PackageCatalog,
    kind: &str,
    id: &str,
    progress: f32,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let w = width.clamp(32, 320);
    let h = height.clamp(24, 240);
    let t = progress.clamp(0.0, 1.0) as f64;
    let wf = w as f32;
    let hf = h as f32;

    renderer.registry_mut().register_catalog(catalog);

    let mut scene = Scene::new("Preview", w, h, 30);
    scene.root.timing.duration = Some(2.0);
    let eval_time: f64;

    match kind {
        "transition" => {
            // Clip A (pegunungan golden-hour hangat) -> Clip B (kota pesisir blue-hour dingin)
            let clip_a = Node::new("ClipA", preview_image_content(PREVIEW_SCENE_A_KEY))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(1.0));

            let clip_b = Node::new("ClipB", preview_image_content(PREVIEW_SCENE_B_KEY))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(1.0, Some(1.0));

            let aid = clip_a.id;
            let bid = clip_b.id;

            let mut spec = catalog
                .get_transition(id)
                .map(|d| d.default_spec())
                .unwrap_or_else(|| TransitionSpec::new(id));
            spec.target_a = Some(aid);
            spec.target_b = Some(bid);

            let tr_node = Node::new("Transition", Content::Transition(spec))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.5, Some(1.0));

            scene.root.children.push(clip_a);
            scene.root.children.push(clip_b);
            scene.root.children.push(tr_node);
            eval_time = 0.5 + t * 0.998;
        }
        "effect" => {
            // Foto referensi full-frame dengan efek asli diterapkan di atasnya
            let photo = Node::new("Photo", preview_image_content(PREVIEW_SCENE_A_KEY))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));

            let spec = catalog
                .get_effect(id)
                .map(|d| d.default_spec())
                .unwrap_or_else(|| EffectSpec::new(id));
            let fx_node = Node::new("Fx", Content::Effect(spec))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));

            scene.root.children.push(photo);
            scene.root.children.push(fx_node);
            eval_time = t * 1.0;
        }
        "animation" => {
            // Latar studio gelap monokrom + kartu foto rounded yang dianimasikan oleh preset asli
            let mut bg = Node::new("Bg", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));
            bg.style.fills = vec![Paint::solid(Color::hex("#0C0C0F")).into()];

            let card_w = wf * 0.66;
            let card_h = hf * 0.66;
            let card_x = (wf - card_w) * 0.5;
            let card_y = (hf - card_h) * 0.5;
            let mut card = Node::new("Card", preview_image_content(PREVIEW_SCENE_A_KEY))
                .with_frame(Frame::rect(card_x, card_y, card_w, card_h))
                .with_timing(0.0, Some(1.0));
            card.style.corners = CornerSpec::all(8.0);

            let mut dur = 1.0_f64;
            if let Some(desc) = catalog.get_animation(id) {
                card.anim = desc.animation.clone();
                dur = desc.default_duration.max(0.2);
                card.timing.duration = Some(dur);
            }

            scene.root.children.push(bg);
            scene.root.children.push(card);
            eval_time = (t * dur).min(dur - 0.001).max(0.0);
        }
        "shape" => {
            let mut bg = Node::new("Bg", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(1.0));
            bg.style.fills = vec![Paint::solid(Color::hex("#0E0E11")).into()];
            scene.root.children.push(bg);

            if let Some(desc) = catalog.get_shape(id) {
                let dw = desc.width.max(1.0);
                let dh = desc.height.max(1.0);
                let pad_scale = 0.62_f32;
                let fit = ((wf * pad_scale) / dw).min((hf * pad_scale) / dh);
                let sx = (wf - dw) * 0.5;
                let sy = (hf - dh) * 0.5;

                let mut shape_node = Node::new("Shape", Content::Shape(desc.geometry.clone()))
                    .with_frame(Frame::rect(sx, sy, dw, dh))
                    .with_timing(0.0, Some(1.0));
                shape_node.transform.scale = Vec2::new(fit, fit);

                if !desc.fill_hex.is_empty() {
                    shape_node.style.fills =
                        vec![Bindable::Static(Paint::solid(Color::hex(desc.fill_hex.as_str())))];
                }
                if desc.corners > 0.0 {
                    shape_node.style.corners = CornerSpec::all(desc.corners);
                }
                if desc.stroke_width > 0.0 && !desc.stroke_hex.is_empty() {
                    shape_node.style.strokes = vec![StrokeSpec {
                        paint: Bindable::Static(Paint::solid(Color::hex(desc.stroke_hex.as_str()))),
                        width: (desc.stroke_width / fit.max(0.1)).max(desc.stroke_width),
                        ..StrokeSpec::default()
                    }];
                }
                scene.root.children.push(shape_node);
            }
            eval_time = 0.0;
        }
        "element" => {
            let mut bg = Node::new("Bg", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));
            bg.style.fills = vec![Paint::solid(Color::hex("#0E0E11")).into()];
            scene.root.children.push(bg);

            let mut target_eval = 0.0_f64;
            if let Some(desc) = catalog.get_element(id) {
                if let Some(el_scene) = desc.scene.as_ref() {
                    let dw = desc.width.max(1) as f32;
                    let dh = desc.height.max(1) as f32;
                    let pad_scale = 0.78_f32;
                    let fit = ((wf * pad_scale) / dw).min((hf * pad_scale) / dh);
                    let tw = dw * fit;
                    let th = dh * fit;
                    let sx = (wf - tw) * 0.5;
                    let sy = (hf - th) * 0.5;

                    let wrapper = Node::new(
                        "Element",
                        Content::Composition {
                            element_id: Some(desc.id.clone()),
                            scene: Some(Box::new(el_scene.clone())),
                            in_point: 0.0,
                            speed: 1.0,
                            loop_media: desc.duration.is_some(),
                            inputs: std::collections::HashMap::new(),
                        },
                    )
                    .with_frame(Frame::rect(sx, sy, tw, th))
                    .with_timing(0.0, Some(2.0));
                    scene.root.children.push(wrapper);

                    if let Some(dur) = desc.duration.filter(|d| *d > 0.05) {
                        target_eval = (t * dur).min(dur - 0.001).max(0.0);
                    }
                }
            }
            eval_time = target_eval;
        }
        _ => {
            eval_time = 0.0;
        }
    }

    let plan = evaluate_scene_simple(&scene, eval_time);
    let mut tr_provider = SceneTransitionProvider::new(&scene, None);
    let assets = AssetStore::empty().with_bundled_assets(preview_bundled_assets());
    renderer.resize(w, h, w, h);
    renderer
        .render_to_rgba(&plan, Some(&mut tr_provider), &assets)
        .map_err(|e| format!("Preview render error: {e}"))
}
