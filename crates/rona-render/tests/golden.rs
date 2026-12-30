//! Schema v1 integration tests for `rona-render` + `rona-base`.
//!
//! Exercises the end-to-end pipeline: `rona_core::evaluate_scene` -> `RenderContext`
//! (with `EffectRegistry::with_base()` + custom `vendor:*` shaders) -> RGBA / SVG outputs.

use rona_base::{EffectDescriptor, EffectDomain, ParamSchema};
use rona_core::{
    evaluate_scene, Bindable, BlendMode, Color, Content, CornerSpec, EffectSpec, EvalContext,
    Frame, GradientStop, Layout, Length, MaskCombineMode, MaskKind, MaskSpec, Node, Paint, ParamValue,
    Scene, ShaderSource, ShadowSpec, ShapeGeometry, StrokeSpec, Style, TextDoc, Timing,
    TransitionSpec, Vec2,
};
use rona_render::{scene_to_svg, AssetStore, EffectRegistry, RenderConfig, RenderContext};

fn rect_node(name: &str, x: f32, y: f32, w: f32, h: f32, hex: &str) -> Node {
    let mut node = Node::new(name, Content::shape(ShapeGeometry::Rect));
    node.frame = Frame::sized(w, h);
    node.frame.x = Length::Px(x);
    node.frame.y = Length::Px(y);
    node.style.fills.push(Bindable::Static(Paint::solid(hex)));
    node
}

#[test]
fn svg_export_renders_v1_shapes_gradients_and_text() {
    let mut bg = rect_node("BG", 0.0, 0.0, 320.0, 180.0, "#101828FF");
    bg.style.fills = vec![Bindable::Static(Paint::LinearGradient {
        start: Vec2::new(0.0, 0.0),
        end: Vec2::new(1.0, 1.0),
        stops: vec![
            GradientStop {
                offset: 0.0,
                color: Color::from("#1E293BFF"),
            },
            GradientStop {
                offset: 1.0,
                color: Color::from("#0F172AFF"),
            },
        ],
    })];

    let mut card = rect_node("Card", 24.0, 24.0, 140.0, 90.0, "#38BDF8FF");
    card.style.corners = CornerSpec::all(12.0);
    card.style.strokes.push(StrokeSpec {
        paint: Bindable::Static(Paint::solid("#FFFFFFFF")),
        width: 2.0,
        ..Default::default()
    });
    card.style.shadows.push(ShadowSpec {
        offset: Vec2::new(0.0, 4.0),
        blur: 8.0,
        spread: 0.0,
        color: Bindable::Static(Color::from("#00000066")),
        inset: false,
    });

    let mut title = Node::new("Title", Content::Text(TextDoc::plain("RONA V1")));
    title.frame = Frame::sized(200.0, 40.0);
    title.frame.x = Length::Px(24.0);
    title.frame.y = Length::Px(130.0);
    title.style.fills.push(Bindable::Static(Paint::solid("#F8FAFCFF")));

    let mut scene = Scene::new("svg_v1_scene", 320, 180, 30);
    scene.root = scene.root.with_child(bg).with_child(card).with_child(title);

    let svg = scene_to_svg(&scene, &[]);
    assert!(svg.starts_with("<svg"), "Expected valid SVG root");
    assert!(svg.contains("linearGradient"), "Expected gradient definition");
    assert!(svg.contains("RONA V1"), "Expected text content in SVG");
}

#[test]
fn registry_supports_base_catalog_and_vendor_override() {
    let mut reg = EffectRegistry::with_base();
    assert!(reg.get_effect("base:blur").is_some());
    assert!(reg.get_effect("base:color_adjust").is_some());
    assert!(reg.get_effect("base:chroma_key").is_some());
    assert!(reg.get_transition("base:crossfade").is_some());
    assert!(reg.get_transition("base:wipe").is_some());

    let custom_wgsl = r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (id.x >= w || id.y >= h) { return; }
    let idx = id.y * w + id.x;
    pixels[idx] = 0xFF336699u;
}
"#;
    reg.register_effect(EffectDescriptor {
        id: "vendor:studio/flat_blue".to_string(),
        label: "Flat Blue".to_string(),
        category: "Vendor".to_string(),
        mode: String::new(),
        domain: EffectDomain::Visual,
        params: vec![ParamSchema::float("mix", "Mix", 1.0, 0.0, 1.0, 0.05)],
        requires: vec![],
        shader: None,
        wgsl: Some(custom_wgsl.to_string()),
        passes: Vec::new(),
        dsp_chain: None,
    });
    assert!(reg.get_effect("vendor:studio/flat_blue").is_some());
}

#[test]
fn gpu_pipeline_renders_v1_scene_effects_masks_and_layout() {
    let Ok(mut ctx) = RenderContext::new_headless(RenderConfig::new(128, 128)) else {
        // Headless environment without GPU/llvmpipe skips hardware execution.
        return;
    };

    let bg = rect_node("BG", 0.0, 0.0, 128.0, 128.0, "#1E293BFF");

    // Flex container with two child shapes
    let mut row = Node::new("Row", Content::Empty);
    row.frame = Frame::sized(128.0, 64.0);
    row.layout = Some(Layout::row(8.0));
    row = row
        .with_child(rect_node("A", 0.0, 0.0, 48.0, 48.0, "#EF4444FF"))
        .with_child(rect_node("B", 0.0, 0.0, 48.0, 48.0, "#22C55EFF"));

    // Masked target
    let mut mask = Node::new("CircleMask", Content::shape(ShapeGeometry::Ellipse));
    mask.frame = Frame::sized(48.0, 48.0);
    mask.frame.x = Length::Px(40.0);
    mask.frame.y = Length::Px(64.0);
    mask.style.fills.push(Bindable::Static(Paint::solid("#FFFFFFFF")));
    let mask_id = mask.id;

    let mut masked = rect_node("Masked", 32.0, 56.0, 64.0, 64.0, "#38BDF8FF");
    masked.style.blend_mode = BlendMode::Normal;
    masked.style.masks.push(MaskSpec {
        mask_node_id: Some(mask_id),
        kind: MaskKind::Alpha,
        mode: MaskCombineMode::Add,
        feather: 1.0,
        keep_mask_visible: false,
    });

    // Base effect node (base:color_adjust)
    let color_fx = Node::new(
        "Grade",
        Content::Effect(
            EffectSpec::new("base:color_adjust")
                .with_param("brightness", ParamValue::Float(0.05))
                .with_param("contrast", ParamValue::Float(1.1)),
        ),
    );

    // Inline vendor:* WGSL effect node
    let vendor_wgsl = r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (id.x >= w || id.y >= h) { return; }
    let idx = id.y * w + id.x;
    pixels[idx] = pixels[idx];
}
"#;
    let vendor_fx = Node::new(
        "PassThroughVendor",
        Content::Effect(
            EffectSpec::new("vendor:test/noop")
                .with_shader(ShaderSource::wgsl(vendor_wgsl))
                .with_param("mix", ParamValue::Float(1.0)),
        ),
    );

    // Transition node (inactive at t=0.0, ensures planner handles it cleanly)
    let mut tr = Node::new(
        "Fade",
        Content::Transition(TransitionSpec::new("base:crossfade")),
    );
    tr.timing = Timing {
        start: 2.0,
        duration: Some(1.0),
    };
    tr.style = Style::default();

    let mut scene = Scene::new("gpu_v1_scene", 128, 128, 30);
    scene.root = scene
        .root
        .with_child(bg)
        .with_child(row)
        .with_child(mask)
        .with_child(masked)
        .with_child(color_fx)
        .with_child(vendor_fx)
        .with_child(tr);

    let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
    let rgba = ctx
        .render_to_rgba(&plan, None, &AssetStore::empty())
        .expect("GPU Schema v1 integration render failed");
    assert_eq!(rgba.len(), 128 * 128 * 4);
    // Top-left background pixel should be opaque
    assert!(rgba[3] > 240, "Expected opaque rendered frame");
}

#[test]
fn gpu_zero_copy_texture_wgsl_vendor_and_base_override() {
    let Ok(mut ctx) = RenderContext::new_headless(RenderConfig::new(64, 64)) else {
        return;
    };

    // Zero-copy texture_2d -> texture_storage_2d WGSL shader (no tex<->buf bridge copy!)
    let zero_copy_wgsl = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (id.x >= w || id.y >= h) { return; }
    let c = textureLoad(src_tex, vec2<i32>(i32(id.x), i32(id.y)), 0);
    // Swap R and B channels directly in VRAM
    textureStore(dst_tex, vec2<i32>(i32(id.x), i32(id.y)), vec4<f32>(c.b, c.g, c.r, c.a));
}
"#;

    // Register as a custom vendor:* effect
    ctx.registry_mut().register_effect(EffectDescriptor {
        id: "vendor:fast/swap_rb".to_string(),
        label: "Swap RB (Zero-Copy)".to_string(),
        category: "Vendor".to_string(),
        mode: String::new(),
        domain: EffectDomain::Visual,
        params: vec![ParamSchema::float("mix", "Mix", 1.0, 0.0, 1.0, 0.05)],
        requires: vec![],
        shader: None,
        wgsl: Some(zero_copy_wgsl.to_string()),
        passes: Vec::new(),
        dsp_chain: None,
    });

    // Pure red background (#FF0000FF) -> after Swap RB should become pure blue (#0000FFFF)
    let bg = rect_node("RedBG", 0.0, 0.0, 64.0, 64.0, "#FF0000FF");
    let fx = Node::new(
        "SwapRB",
        Content::Effect(
            EffectSpec::new("vendor:fast/swap_rb").with_param("mix", ParamValue::Float(1.0)),
        ),
    );
    let mut scene = Scene::new("zero_copy_tex_test", 64, 64, 30);
    scene.root = scene.root.with_child(bg).with_child(fx);

    let plan = evaluate_scene(&scene, 0.0, &EvalContext::default());
    let rgba = ctx
        .render_to_rgba(&plan, None, &AssetStore::empty())
        .expect("Zero-copy texture WGSL render failed");
    let idx = (32 * 64 + 32) * 4;
    assert!(rgba[idx] < 15, "Expected R ~ 0 after RB swap, got {}", rgba[idx]);
    assert!(rgba[idx + 2] > 240, "Expected B ~ 255 after RB swap, got {}", rgba[idx + 2]);
    assert!(rgba[idx + 3] > 240, "Expected opaque alpha");
}
