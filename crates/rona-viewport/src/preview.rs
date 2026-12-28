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
    Node, Paint, Scene, ShadowSpec, ShapeGeometry, SpanActiveStyle, SpanTiming, StrokeAlign,
    StrokeSpec, TextAlign, TextBackground, TextBackgroundMode, TextDoc, TextSpan, TextTransform,
    TransitionSpec, Vec2, VerticalAlign,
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

/// Membangun mini-scene preview untuk seluruh jenis paket (`transition`, `effect`, `animation`,
/// `shape`, `element`, `text`, `subtitle`) pada `progress` (`0.0..=1.0`).
fn build_package_preview_scene(
    catalog: &PackageCatalog,
    kind: &str,
    id: &str,
    progress: f32,
    w: u32,
    h: u32,
) -> (Scene, f64) {
    let t = progress.clamp(0.0, 1.0) as f64;
    let wf = w as f32;
    let hf = h as f32;

    let mut scene = Scene::new("Preview", w, h, 30);
    scene.root.timing.duration = Some(2.0);
    

    let eval_time: f64 = match kind {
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
            0.5 + t * 0.998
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
            t * 1.0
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
            (t * dur).min(dur - 0.001).max(0.0)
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
            0.0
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
            target_eval
        }
        "text" => {
            let mut bg = Node::new("Bg", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));
            bg.style.fills = vec![Paint::solid(Color::hex("#0E0E11")).into()];
            scene.root.children.push(bg);

            let mut target_eval = 0.0_f64;
            if let Some(desc) = catalog.get_text_preset(id) {
                let sample = if desc.sample_text.trim().is_empty() {
                    desc.label.clone()
                } else {
                    desc.sample_text.clone()
                };
                // Skalakan ukuran font agar terbaca proporsional di kartu preview kecil (mis. 120×76)
                let char_len = sample.chars().count().max(4) as f32;
                let max_by_w = (wf * 0.84) / (char_len * 0.58);
                let max_by_h = hf * 0.42;
                let scaled_fs = (desc.font_size * (hf / 190.0))
                    .clamp(11.0, max_by_w.min(max_by_h).max(11.0));
                let scale_ratio = (scaled_fs / desc.font_size.max(1.0)).clamp(0.15, 1.0);

                let mut doc = TextDoc::plain(sample);
                doc.font_family = desc.font_family.clone();
                doc.font_size = scaled_fs;
                doc.font_weight = desc.font_weight;
                doc.italic = desc.italic;
                doc.letter_spacing = desc.letter_spacing * scale_ratio;
                doc.line_height = desc.line_height.max(1.05);
                doc.align = TextAlign::Center;
                doc.vertical_align = VerticalAlign::Middle;
                doc.text_transform = if desc.uppercase {
                    TextTransform::Uppercase
                } else {
                    TextTransform::None
                };
                if let Some(bg_hex) = desc.bg_hex.as_deref().filter(|s| !s.is_empty()) {
                    doc.background = Some(TextBackground {
                        paint: Bindable::Static(Paint::solid(Color::hex(bg_hex))),
                        padding: Vec2::new(
                            (desc.bg_padding_x * scale_ratio).clamp(4.0, 12.0),
                            (desc.bg_padding_y * scale_ratio).clamp(2.0, 7.0),
                        ),
                        corner_radius: (desc.bg_radius * scale_ratio).clamp(2.0, 8.0),
                        mode: TextBackgroundMode::default()
                    });
                }

                let mut node = Node::new("TextPreset", Content::Text(doc))
                    .with_frame(Frame::rect(wf * 0.06, hf * 0.08, wf * 0.88, hf * 0.84))
                    .with_timing(0.0, Some(1.2));
                node.style.fills = vec![Bindable::Static(Paint::solid(Color::hex(desc.fill_hex.as_str())))];
                if let Some(st_hex) = desc.stroke_hex.as_deref().filter(|s| !s.is_empty()) {
                    if desc.stroke_width > 0.0 {
                        node.style.strokes = vec![StrokeSpec {
                            paint: Bindable::Static(Paint::solid(Color::hex(st_hex))),
                            width: (desc.stroke_width * scale_ratio).clamp(0.8, 3.5),
                            align: StrokeAlign::Outside,
                            ..StrokeSpec::default()
                        }];
                    }
                }
                if let Some(sh_hex) = desc.shadow_hex.as_deref().filter(|s| !s.is_empty()) {
                    if desc.shadow_blur > 0.0 || desc.shadow_offset_x != 0.0 || desc.shadow_offset_y != 0.0 {
                        node.style.shadows = vec![ShadowSpec {
                            color: Bindable::Static(Color::hex(sh_hex)),
                            offset: Vec2::new(
                                desc.shadow_offset_x * scale_ratio,
                                desc.shadow_offset_y * scale_ratio,
                            ),
                            blur: (desc.shadow_blur * scale_ratio).clamp(0.0, 8.0),
                            spread: 0.0,
                            inset: false,
                        }];
                    }
                }
                if let Some(anim_id) = desc.anim_in.as_deref() {
                    if let Some(anim_desc) = catalog.get_animation(anim_id) {
                        node.anim = anim_desc.animation.clone();
                        let dur = anim_desc.default_duration.max(0.25);
                        node.timing.duration = Some(dur);
                        target_eval = (t * dur).min(dur - 0.001).max(0.0);
                    }
                }
                scene.root.children.push(node);
            }
            target_eval
        }
        "subtitle" => {
            let mut bg = Node::new("Bg", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(0.0, 0.0, wf, hf))
                .with_timing(0.0, Some(2.0));
            bg.style.fills = vec![Paint::solid(Color::hex("#0E0E11")).into()];
            scene.root.children.push(bg);

            let mut target_eval = t * 0.998;
            if let Some(desc) = catalog.get_subtitle_preset(id) {
                let scaled_fs = (hf * 0.29).clamp(11.0, 22.0);
                let scale_ratio = (scaled_fs / desc.font_size.max(1.0)).clamp(0.15, 1.0);
                let active_paint = Paint::solid(Color::hex(desc.active_hex.as_str()));
                let active_scale = desc.active_scale.clamp(1.0, 1.28);

                let spans = vec![
                    TextSpan {
                        text: Bindable::Static("TEKS".to_string()),
                        timing: Some(SpanTiming {
                            start_sec: 0.0,
                            end_sec: 0.5,
                        }),
                        active_style: Some(SpanActiveStyle {
                            fill: Some(active_paint.clone()),
                            scale: Some(active_scale),
                            ..SpanActiveStyle::default()
                        }),
                        ..TextSpan::default()
                    },
                    TextSpan {
                        text: Bindable::Static(" ".to_string()),
                        ..TextSpan::default()
                    },
                    TextSpan {
                        text: Bindable::Static("AKTIF".to_string()),
                        timing: Some(SpanTiming {
                            start_sec: 0.5,
                            end_sec: 1.05,
                        }),
                        active_style: Some(SpanActiveStyle {
                            fill: Some(active_paint),
                            scale: Some(active_scale),
                            ..SpanActiveStyle::default()
                        }),
                        ..TextSpan::default()
                    },
                ];

                let mut doc = TextDoc {
                    spans,
                    font_family: desc.font_family.clone(),
                    font_size: scaled_fs,
                    font_weight: desc.font_weight,
                    align: TextAlign::Center,
                    vertical_align: VerticalAlign::Middle,
                    text_transform: if desc.uppercase {
                        TextTransform::Uppercase
                    } else {
                        TextTransform::None
                    },
                    ..TextDoc::default()
                };
                if let Some(bg_hex) = desc.bg_hex.as_deref().filter(|s| !s.is_empty()) {
                    doc.background = Some(TextBackground {
                        paint: Bindable::Static(Paint::solid(Color::hex(bg_hex))),
                        padding: Vec2::new(6.0, 3.0),
                        corner_radius: (desc.bg_radius * scale_ratio).clamp(2.0, 8.0),
                        mode: TextBackgroundMode::default()
                    });
                }

                let mut node = Node::new("SubtitlePreset", Content::Text(doc))
                    .with_frame(Frame::rect(wf * 0.04, hf * 0.08, wf * 0.92, hf * 0.84))
                    .with_timing(0.0, Some(1.05));
                node.style.fills = vec![Bindable::Static(Paint::solid(Color::hex(desc.text_hex.as_str())))];
                if let Some(st_hex) = desc.stroke_hex.as_deref().filter(|s| !s.is_empty()) {
                    if desc.stroke_width > 0.0 {
                        node.style.strokes = vec![StrokeSpec {
                            paint: Bindable::Static(Paint::solid(Color::hex(st_hex))),
                            width: (desc.stroke_width * scale_ratio).clamp(0.9, 3.2),
                            align: StrokeAlign::Outside,
                            ..StrokeSpec::default()
                        }];
                    }
                }
                if let Some(sh_hex) = desc.shadow_hex.as_deref().filter(|s| !s.is_empty()) {
                    if desc.shadow_blur > 0.0 {
                        node.style.shadows = vec![ShadowSpec {
                            color: Bindable::Static(Color::hex(sh_hex)),
                            offset: Vec2::new(0.0, 1.5),
                            blur: (desc.shadow_blur * scale_ratio).clamp(0.5, 6.0),
                            spread: 0.0,
                            inset: false,
                        }];
                    }
                }
                scene.root.children.push(node);
                target_eval = (t * 1.0).clamp(0.0, 0.998);
            }
            target_eval
        }
        _ => {
            0.0
        }
    };

    (scene, eval_time)
}

/// Membangun mini-scene fotografi dan mengevaluasinya pada `progress` (`0.0..=1.0`),
/// lalu merendernya di GPU menggunakan `RenderContext` asli (output RGBA8 untuk Desktop).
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
    renderer.registry_mut().register_catalog(catalog);
    let (scene, eval_time) = build_package_preview_scene(catalog, kind, id, progress, w, h);

    let plan = evaluate_scene_simple(&scene, eval_time);
    let mut tr_provider = SceneTransitionProvider::new(&scene, None);
    let assets = AssetStore::empty().with_bundled_assets(preview_bundled_assets());
    renderer.resize(w, h, w, h);
    renderer
        .render_to_rgba(&plan, Some(&mut tr_provider), &assets)
        .map_err(|e| format!("Preview render error: {e}"))
}

/// Zero-CPU WebGPU variant: merender preview paket langsung ke `wgpu::TextureView`
/// tanpa GPU→CPU readback (wajib untuk WebGPU `wasm32` agar tidak memblokir main thread).
#[allow(clippy::too_many_arguments)]
pub fn render_package_preview_to_texture(
    renderer: &mut RenderContext,
    catalog: &PackageCatalog,
    kind: &str,
    id: &str,
    progress: f32,
    width: u32,
    height: u32,
    target_view: &rona_render::wgpu::TextureView,
) -> Result<(), String> {
    let w = width.clamp(32, 320);
    let h = height.clamp(24, 240);
    renderer.registry_mut().register_catalog(catalog);
    let (scene, eval_time) = build_package_preview_scene(catalog, kind, id, progress, w, h);

    let plan = evaluate_scene_simple(&scene, eval_time);
    let mut tr_provider = SceneTransitionProvider::new(&scene, None);
    let assets = AssetStore::empty().with_bundled_assets(preview_bundled_assets());
    renderer.resize(w, h, w, h);
    renderer
        .render_to_texture(&plan, Some(&mut tr_provider), &assets, target_view)
        .map_err(|e| format!("Preview texture render error: {e}"))
}
