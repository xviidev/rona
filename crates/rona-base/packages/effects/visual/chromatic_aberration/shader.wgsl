@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    var c = textureLoad(src_tex, coord, 0);
    let off = extra[0].x;
    let rad = radians(extra[0].y);
    let dx = i32(round(cos(rad) * off));
    let dy = i32(round(sin(rad) * off));
    let rx = clamp(i32(gid.x) + dx, 0, i32(w) - 1);
    let ry = clamp(i32(gid.y) + dy, 0, i32(h) - 1);
    let bx = clamp(i32(gid.x) - dx, 0, i32(w) - 1);
    let by = clamp(i32(gid.y) - dy, 0, i32(h) - 1);
    let sr = textureLoad(src_tex, vec2<i32>(rx, ry), 0);
    let sb = textureLoad(src_tex, vec2<i32>(bx, by), 0);
    let out_a = max(c.a, max(sr.a, sb.a));
    if (out_a > 0.002) {
        c = vec4<f32>(
            clamp((sr.r * sr.a) / out_a, 0.0, 1.0),
            clamp((c.g * c.a) / out_a, 0.0, 1.0),
            clamp((sb.b * sb.a) / out_a, 0.0, 1.0),
            out_a,
        );
    }
    textureStore(dst_tex, coord, clamp(c, vec4<f32>(0.0), vec4<f32>(1.0)));
}
