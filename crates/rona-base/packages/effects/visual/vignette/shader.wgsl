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
    let nx = (f32(gid.x) / max(f32(w), 1.0)) * 2.0 - 1.0;
    let ny = (f32(gid.y) / max(f32(h), 1.0)) * 2.0 - 1.0;
    let dist = sqrt(nx * nx + ny * ny);
    let intensity = clamp(extra[0].x, 0.0, 1.0);
    let rad = clamp(extra[0].y, 0.1, 1.5);
    let vig = clamp(1.0 - max(dist / rad - 0.5, 0.0) * intensity, 0.0, 1.0);
    let out_c = vec4<f32>(c.rgb * vig, c.a);
    textureStore(dst_tex, coord, clamp(mix(c, out_c, sys.w), vec4<f32>(0.0), vec4<f32>(1.0)));
}
