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
    let x0 = max(i32(gid.x) - 1, 0);
    let x1 = min(i32(gid.x) + 1, i32(w) - 1);
    let y0 = max(i32(gid.y) - 1, 0);
    let y1 = min(i32(gid.y) + 1, i32(h) - 1);
    let n0 = textureLoad(src_tex, vec2<i32>(i32(gid.x), y0), 0);
    let n1 = textureLoad(src_tex, vec2<i32>(i32(gid.x), y1), 0);
    let n2 = textureLoad(src_tex, vec2<i32>(x0, i32(gid.y)), 0);
    let n3 = textureLoad(src_tex, vec2<i32>(x1, i32(gid.y)), 0);
    let w_sum = n0.a + n1.a + n2.a + n3.a;
    if (w_sum > 0.002 && c.a > 0.002) {
        let avg = (n0.rgb * n0.a + n1.rgb * n1.a + n2.rgb * n2.a + n3.rgb * n3.a) / w_sum;
        c = vec4<f32>(c.rgb + (c.rgb - avg) * extra[0].x, c.a);
    }
    textureStore(dst_tex, coord, clamp(c, vec4<f32>(0.0), vec4<f32>(1.0)));
}
