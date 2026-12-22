//! Utilitas render real GPU preview untuk paket transisi, efek visual, dan preset animasi.
//!
//! Mengeksekusi shader WGSL / `Animation` asli milik paket (baik `base:*` maupun paket eksternal
//! user `user:*`/`vendor:*`) pada mini-scene ringan (mis. 120x76 px) tanpa perlu thumbnail statis.

use rona_base::EffectCatalog;
use rona_core::{
    evaluate_scene_simple, Color, Content, EffectSpec, Frame, Node, Paint, Scene, ShapeGeometry,
    TransitionSpec,
};
use rona_render::{AssetStore, RenderContext, SceneTransitionProvider};

/// Membangun mini-scene sintetis dan mengevaluasinya pada `progress` (`0.0..=1.0`),
/// lalu merendernya di GPU menggunakan `RenderContext` asli.
pub fn render_package_preview_rgba(
    renderer: &mut RenderContext,
    catalog: &EffectCatalog,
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
            // Clip A (gelap slate + lingkaran aksen hangat) -> Clip B (biru/slate terang + aksen)
            let mut clip_a = Node::new("ClipA", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(1.0));
            clip_a.style.fills = vec![Paint::solid(Color::hex("#1D2234")).into()];
            let mut badge_a = Node::new("BadgeA", Content::Shape(ShapeGeometry::Ellipse))
                .with_frame(Frame::rect(wf * 0.18, hf * 0.24, hf * 0.42, hf * 0.42))
                .with_timing(0.0, Some(1.0));
            badge_a.style.fills = vec![Paint::solid(Color::hex("#F59E0B")).into()];
            clip_a.children.push(badge_a);

            let mut clip_b = Node::new("ClipB", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(1.0, Some(1.0));
            clip_b.style.fills = vec![Paint::solid(Color::hex("#334155")).into()];
            let mut badge_b = Node::new("BadgeB", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(wf * 0.48, hf * 0.26, wf * 0.34, hf * 0.48))
                .with_timing(0.0, Some(1.0));
            badge_b.style.fills = vec![Paint::solid(Color::hex("#38BDF8")).into()];
            clip_b.children.push(badge_b);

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
            // Kartu referensi dengan bentuk warna-warni + efek sebagai child
            let mut bg = Node::new("Bg", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));
            bg.style.fills = vec![Paint::solid(Color::hex("#161B2E")).into()];

            let mut sun = Node::new("Sun", Content::Shape(ShapeGeometry::Ellipse))
                .with_frame(Frame::rect(wf * 0.24, hf * 0.22, hf * 0.34, hf * 0.34))
                .with_timing(0.0, Some(2.0));
            sun.style.fills = vec![Paint::solid(Color::hex("#FBBF24")).into()];

            let mut hill = Node::new("Hill", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(wf * 0.14, hf * 0.52, wf * 0.72, hf * 0.34))
                .with_timing(0.0, Some(2.0));
            hill.style.fills = vec![Paint::solid(Color::hex("#38BDF8")).into()];

            let spec = catalog
                .get_effect(id)
                .map(|d| d.default_spec())
                .unwrap_or_else(|| EffectSpec::new(id));
            let fx_node = Node::new("Fx", Content::Effect(spec))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));

            scene.root.children.push(bg);
            scene.root.children.push(sun);
            scene.root.children.push(hill);
            scene.root.children.push(fx_node);
            eval_time = t * 1.0;
        }
        "animation" => {
            // Latar gelap + kartu lanskap mini di tengah kanvas yang dianimasikan oleh preset asli
            let mut bg = Node::new("Bg", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));
            bg.style.fills = vec![Paint::solid(Color::hex("#111218")).into()];

            let card_w = wf * 0.56;
            let card_h = hf * 0.58;
            let card_x = (wf - card_w) * 0.5;
            let card_y = (hf - card_h) * 0.5;
            let mut card = Node::new("Card", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(card_x, card_y, card_w, card_h))
                .with_timing(0.0, Some(1.0));
            card.style.fills = vec![Paint::solid(Color::hex("#252942")).into()];

            let mut sun = Node::new("Sun", Content::Shape(ShapeGeometry::Ellipse))
                .with_frame(Frame::rect(card_w * 0.18, card_h * 0.18, card_h * 0.28, card_h * 0.28))
                .with_timing(0.0, Some(1.0));
            sun.style.fills = vec![Paint::solid(Color::hex("#F59E0B")).into()];

            let mut wave = Node::new("Wave", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(card_w * 0.12, card_h * 0.58, card_w * 0.76, card_h * 0.28))
                .with_timing(0.0, Some(1.0));
            wave.style.fills = vec![Paint::solid(Color::hex("#38BDF8")).into()];

            card.children.push(sun);
            card.children.push(wave);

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
        _ => {
            eval_time = 0.0;
        }
    }

    let plan = evaluate_scene_simple(&scene, eval_time);
    let mut tr_provider = SceneTransitionProvider::new(&scene, None);
    let empty_assets = AssetStore::empty();
    renderer.resize(w, h, w, h);
    renderer
        .render_to_rgba(&plan, Some(&mut tr_provider), &empty_assets)
        .map_err(|e| format!("Preview render error: {e}"))
}
