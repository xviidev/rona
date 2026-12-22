@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;
@group(0) @binding(4) var lin_sampler: sampler;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let dist = clamp(extra[0].x, 0.0, 64.0);
    if (dist < 0.25) {
        textureStore(dst_tex, coord, textureLoad(src_tex, coord, 0));
        return;
    }
    let rad = radians(extra[0].y);
    let tex_dims = vec2<f32>(textureDimensions(src_tex));
    let active_dims = vec2<f32>(f32(w), f32(h));
    let min_uv = vec2<f32>(0.5) / tex_dims;
    let max_uv = max(active_dims - vec2<f32>(0.5), vec2<f32>(0.5)) / tex_dims;
    let dir = vec2<f32>(cos(rad), sin(rad)) / tex_dims;
    let uv = (vec2<f32>(gid.xy) + 0.5) / tex_dims;
    let samples = clamp(i32(ceil(dist)), 1, 12);
    var acc = vec4<f32>(0.0);
    for (var i = -samples; i <= samples; i = i + 1) {
        let t = f32(i) / f32(samples) * dist;
        let s = textureSampleLevel(src_tex, lin_sampler, clamp(uv + dir * t, min_uv, max_uv), 0.0);
        acc = acc + vec4<f32>(s.rgb * s.a, s.a);
    }
    let pm = acc / f32(samples * 2 + 1);
    let a = clamp(pm.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (a > 0.002) { rgb = pm.rgb / a; }
    textureStore(dst_tex, coord, clamp(vec4<f32>(rgb, a), vec4<f32>(0.0), vec4<f32>(1.0)));
}
