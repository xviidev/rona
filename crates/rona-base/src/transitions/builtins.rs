use rona_core::{base_id, ParamValue, TransitionSpec};

use crate::descriptor::{ParamSchema, TransitionDescriptor};

const DIP_BLACK_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let t = clamp(params.x, 0.0, 1.0);
    let black = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var out_c: vec4<f32>;
    if (t < 0.5) {
        out_c = mix(textureLoad(tex_a, coord, 0), black, t * 2.0);
    } else {
        out_c = mix(black, textureLoad(tex_b, coord, 0), (t - 0.5) * 2.0);
    }
    textureStore(dst_tex, coord, out_c);
}
"#;

const DIP_WHITE_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let t = clamp(params.x, 0.0, 1.0);
    let white = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    var out_c: vec4<f32>;
    if (t < 0.5) {
        out_c = mix(textureLoad(tex_a, coord, 0), white, t * 2.0);
    } else {
        out_c = mix(white, textureLoad(tex_b, coord, 0), (t - 0.5) * 2.0);
    }
    textureStore(dst_tex, coord, out_c);
}
"#;

const SLIDE_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let t = clamp(params.x, 0.0, 1.0);
    let dir = vec2<f32>(cos(params.y), sin(params.y));
    let uv_b = uv - dir * (1.0 - t);
    if (uv_b.x >= 0.0 && uv_b.x <= 1.0 && uv_b.y >= 0.0 && uv_b.y <= 1.0) {
        let cb = vec2<i32>(clamp(uv_b * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
        textureStore(dst_tex, vec2<i32>(gid.xy), textureLoad(tex_b, cb, 0));
    } else {
        textureStore(dst_tex, vec2<i32>(gid.xy), textureLoad(tex_a, vec2<i32>(gid.xy), 0));
    }
}
"#;

const PUSH_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let t = clamp(params.x, 0.0, 1.0);
    let dir = vec2<f32>(cos(params.y), sin(params.y));
    let uv_b = uv - dir * (1.0 - t);
    if (uv_b.x >= 0.0 && uv_b.x <= 1.0 && uv_b.y >= 0.0 && uv_b.y <= 1.0) {
        let cb = vec2<i32>(clamp(uv_b * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
        textureStore(dst_tex, vec2<i32>(gid.xy), textureLoad(tex_b, cb, 0));
    } else {
        let uv_a = uv + dir * t;
        let ca = vec2<i32>(clamp(uv_a * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
        textureStore(dst_tex, vec2<i32>(gid.xy), textureLoad(tex_a, ca, 0));
    }
}
"#;

const ZOOM_IN_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let t = clamp(params.x, 0.0, 1.0);
    let uv_a = (uv - 0.5) / (1.0 + t * 0.45) + 0.5;
    let uv_b = (uv - 0.5) * (1.0 + (1.0 - t) * 0.35) + 0.5;
    let ca = vec2<i32>(clamp(uv_a * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
    let cb = vec2<i32>(clamp(uv_b * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
    textureStore(dst_tex, vec2<i32>(gid.xy), mix(textureLoad(tex_a, ca, 0), textureLoad(tex_b, cb, 0), t));
}
"#;

const ZOOM_OUT_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let t = clamp(params.x, 0.0, 1.0);
    let uv_a = (uv - 0.5) * (1.0 + t * 0.45) + 0.5;
    let uv_b = (uv - 0.5) / (1.0 + (1.0 - t) * 0.35) + 0.5;
    let ca = vec2<i32>(clamp(uv_a * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
    let cb = vec2<i32>(clamp(uv_b * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
    textureStore(dst_tex, vec2<i32>(gid.xy), mix(textureLoad(tex_a, ca, 0), textureLoad(tex_b, cb, 0), t));
}
"#;

const GLITCH_WGSL: &str = r#"
@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let t = clamp(params.x, 0.0, 1.0);
    let intensity = sin(t * 3.14159265);
    let band = floor(uv.y * 24.0);
    let jitter = (fract(sin(band * 91.7 + t * 47.3) * 43758.5453) - 0.5) * 0.12 * intensity;
    let uv_j = vec2<f32>(clamp(uv.x + jitter, 0.0, 1.0), uv.y);
    let c = vec2<i32>(clamp(uv_j * vec2<f32>(dims), vec2<f32>(0.0), vec2<f32>(dims) - 1.0));
    let a = textureLoad(tex_a, c, 0);
    let b = textureLoad(tex_b, c, 0);
    textureStore(dst_tex, vec2<i32>(gid.xy), mix(a, b, t));
}
"#;

pub fn dip_black_descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: base_id::TRANSITION_DIP_BLACK.into(),
        label: "Dip Hitam".into(),
        category: "Dissolve".into(),
        params: Vec::new(),
        shader: None,
        wgsl: Some(DIP_BLACK_WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn dip_white_descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: base_id::TRANSITION_DIP_WHITE.into(),
        label: "Dip Putih".into(),
        category: "Dissolve".into(),
        params: Vec::new(),
        shader: None,
        wgsl: Some(DIP_WHITE_WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn slide_descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: base_id::TRANSITION_SLIDE.into(),
        label: "Slide".into(),
        category: "Motion".into(),
        params: vec![
            ParamSchema::float("direction_deg", "Direction", 0.0, 0.0, 360.0, 15.0).with_unit("deg"),
        ],
        shader: None,
        wgsl: Some(SLIDE_WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn push_descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: base_id::TRANSITION_PUSH.into(),
        label: "Push".into(),
        category: "Motion".into(),
        params: vec![
            ParamSchema::float("direction_deg", "Direction", 0.0, 0.0, 360.0, 15.0).with_unit("deg"),
        ],
        shader: None,
        wgsl: Some(PUSH_WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn zoom_in_descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: base_id::TRANSITION_ZOOM_IN.into(),
        label: "Zoom In".into(),
        category: "Zoom".into(),
        params: Vec::new(),
        shader: None,
        wgsl: Some(ZOOM_IN_WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn zoom_out_descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: base_id::TRANSITION_ZOOM_OUT.into(),
        label: "Zoom Out".into(),
        category: "Zoom".into(),
        params: Vec::new(),
        shader: None,
        wgsl: Some(ZOOM_OUT_WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn glitch_descriptor() -> TransitionDescriptor {
    TransitionDescriptor {
        id: base_id::TRANSITION_GLITCH.into(),
        label: "Glitch".into(),
        category: "Stylize".into(),
        params: Vec::new(),
        shader: None,
        wgsl: Some(GLITCH_WGSL.into()),
        passes: Vec::new(),
    }
}

pub fn slide_spec(direction_deg: f32) -> TransitionSpec {
    TransitionSpec::new(base_id::TRANSITION_SLIDE)
        .with_param("direction_deg", ParamValue::Float(direction_deg))
}
