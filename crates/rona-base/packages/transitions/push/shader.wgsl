@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var tex_a: texture_2d<f32>;
@group(0) @binding(4) var tex_b: texture_2d<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let p = clamp(sys.z, 0.0, 1.0);
    let rad = radians(extra[0].x);
    let dx = cos(rad); let dy = sin(rad);
    let shift_bx = i32(round(-f32(w) * (1.0 - p) * dx));
    let shift_by = i32(round(-f32(h) * (1.0 - p) * dy));
    let shift_ax = i32(round(f32(w) * p * dx));
    let shift_ay = i32(round(f32(h) * p * dy));
    let bx = i32(gid.x) - shift_bx;
    let by = i32(gid.y) - shift_by;
    let ax = i32(gid.x) - shift_ax;
    let ay = i32(gid.y) - shift_ay;
    if (bx >= 0 && bx < i32(w) && by >= 0 && by < i32(h)) {
        textureStore(dst_tex, coord, textureLoad(tex_b, vec2<i32>(bx, by), 0));
    } else if (ax >= 0 && ax < i32(w) && ay >= 0 && ay < i32(h)) {
        textureStore(dst_tex, coord, textureLoad(tex_a, vec2<i32>(ax, ay), 0));
    } else {
        textureStore(dst_tex, coord, vec4<f32>(0.0));
    }
}
