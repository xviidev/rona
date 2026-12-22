@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var tex_a: texture_2d<f32>;
@group(0) @binding(4) var tex_b: texture_2d<f32>;

fn mix_straight_rgba(a: vec4<f32>, b: vec4<f32>, t: f32) -> vec4<f32> {
    let pa = vec4<f32>(a.rgb * a.a, a.a);
    let pb = vec4<f32>(b.rgb * b.a, b.a);
    let pm = mix(pa, pb, t);
    let out_a = clamp(pm.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (out_a >= 0.999) {
        rgb = clamp(pm.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (out_a > 0.002) {
        rgb = clamp(pm.rgb / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec4<f32>(rgb, out_a);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let p = clamp(sys.z, 0.0, 1.0);
    let dip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var res = vec4<f32>(0.0);
    if (p < 0.5) {
        res = mix_straight_rgba(dip, textureLoad(tex_a, coord, 0), clamp(1.0 - p * 2.0, 0.0, 1.0));
    } else {
        res = mix_straight_rgba(dip, textureLoad(tex_b, coord, 0), clamp((p - 0.5) * 2.0, 0.0, 1.0));
    }
    textureStore(dst_tex, coord, res);
}
