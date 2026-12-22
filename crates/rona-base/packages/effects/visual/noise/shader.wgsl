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
    let amt = clamp(extra[0].x, 0.0, 1.0);
    let mono = extra[0].y > 0.5;
    let seed = u32(sys.z * 60.0);
    var h0 = (gid.x * 374761393u) ^ (gid.y * 668265263u) ^ (seed * 2246822519u) ^ 0x9e3779b9u;
    h0 = (h0 ^ (h0 >> 13u)) * 1274126177u;
    let n0 = (f32(h0 & 255u) / 255.0 - 0.5) * amt;
    if (mono) {
        c = vec4<f32>(c.rgb + vec3<f32>(n0), c.a);
    } else {
        var h1 = h0 ^ 0x85ebca6bu;
        h1 = (h1 ^ (h1 >> 13u)) * 1274126177u;
        var h2 = h1 ^ 0xc2b2ae35u;
        h2 = (h2 ^ (h2 >> 13u)) * 1274126177u;
        let n1 = (f32(h1 & 255u) / 255.0 - 0.5) * amt;
        let n2 = (f32(h2 & 255u) / 255.0 - 0.5) * amt;
        c = vec4<f32>(c.rgb + vec3<f32>(n0, n1, n2), c.a);
    }
    textureStore(dst_tex, coord, clamp(c, vec4<f32>(0.0), vec4<f32>(1.0)));
}
