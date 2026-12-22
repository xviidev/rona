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
    let rad = radians(extra[0].x);
    let cd = cos(rad); let sd = sin(rad);
    let nx = f32(gid.x) / max(f32(w), 1.0) - 0.5;
    let ny = f32(gid.y) / max(f32(h), 1.0) - 0.5;
    let max_proj = max(abs(cd) + abs(sd), 1e-4);
    let proj = (nx * cd + ny * sd) / max_proj + 0.5;
    let soft = max(extra[0].y, 0.001);
    let m = smoothstep(p - soft, p + soft, proj);
    let a = textureLoad(tex_a, coord, 0);
    let b = textureLoad(tex_b, coord, 0);
    textureStore(dst_tex, coord, mix_straight_rgba(b, a, m));
}
