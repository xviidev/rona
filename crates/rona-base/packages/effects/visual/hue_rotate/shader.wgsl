@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(src_tex, coord, 0);
    let rad = radians(extra[0].x);
    let s = sin(rad); let co = cos(rad);
    let nr = c.r * (0.213 + 0.787 * co - 0.213 * s) + c.g * (0.715 - 0.715 * co - 0.715 * s) + c.b * (0.072 - 0.072 * co + 0.928 * s);
    let ng = c.r * (0.213 - 0.213 * co + 0.143 * s) + c.g * (0.715 + 0.285 * co + 0.140 * s) + c.b * (0.072 - 0.072 * co - 0.283 * s);
    let nb = c.r * (0.213 - 0.213 * co - 0.787 * s) + c.g * (0.715 - 0.715 * co + 0.715 * s) + c.b * (0.072 + 0.928 * co + 0.072 * s);
    let out_c = vec4<f32>(nr, ng, nb, c.a);
    textureStore(dst_tex, coord, clamp(mix(c, out_c, sys.w), vec4<f32>(0.0), vec4<f32>(1.0)));
}
