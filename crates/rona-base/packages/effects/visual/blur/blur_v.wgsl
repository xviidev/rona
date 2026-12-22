@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;
@group(0) @binding(4) var lin_sampler: sampler;

fn ign_dither(coord: vec2<u32>) -> f32 {
    let n = fract(52.9829189 * fract(dot(vec2<f32>(coord), vec2<f32>(0.06711056, 0.00583715))));
    return (n - 0.5) * (0.9 / 255.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let radius = clamp(extra[0].x, 0.0, 100.0);
    let tex_dims = vec2<f32>(textureDimensions(src_tex));
    let active_dims = vec2<f32>(f32(w), f32(h));
    let min_uv = vec2<f32>(0.5) / tex_dims;
    let max_uv = max(active_dims - vec2<f32>(0.5), vec2<f32>(0.5)) / tex_dims;
    let uv = (vec2<f32>(gid.xy) + 0.5) / tex_dims;
    var acc = textureSampleLevel(src_tex, lin_sampler, clamp(uv, min_uv, max_uv), 0.0);
    var wsum = 1.0;
    if (radius >= 0.25) {
        let sigma = max(radius * 0.45, 0.5);
        let inv2s2 = 1.0 / (2.0 * sigma * sigma);
        let taps = min(i32(ceil(radius)), 24);
        let step_px = max(radius / f32(taps), 1.0);
        for (var i = 1; i <= taps; i = i + 2) {
            let d1 = f32(i) * step_px;
            let w1 = exp(-(d1 * d1) * inv2s2);
            if (i + 1 <= taps) {
                let d2 = f32(i + 1) * step_px;
                let w2 = exp(-(d2 * d2) * inv2s2);
                let w12 = w1 + w2;
                let d12 = (d1 * w1 + d2 * w2) / max(w12, 1e-6);
                let dv = vec2<f32>(0.0, d12 / tex_dims.y);
                acc = acc + (textureSampleLevel(src_tex, lin_sampler, clamp(uv + dv, min_uv, max_uv), 0.0)
                           + textureSampleLevel(src_tex, lin_sampler, clamp(uv - dv, min_uv, max_uv), 0.0)) * w12;
                wsum = wsum + 2.0 * w12;
            } else {
                let dv = vec2<f32>(0.0, d1 / tex_dims.y);
                acc = acc + (textureSampleLevel(src_tex, lin_sampler, clamp(uv + dv, min_uv, max_uv), 0.0)
                           + textureSampleLevel(src_tex, lin_sampler, clamp(uv - dv, min_uv, max_uv), 0.0)) * w1;
                wsum = wsum + 2.0 * w1;
            }
        }
    }
    let pm = acc / wsum;
    let a = clamp(pm.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (a > 0.002) {
        rgb = pm.rgb / a;
    }
    let d = ign_dither(gid.xy);
    textureStore(dst_tex, coord, clamp(vec4<f32>(rgb + vec3<f32>(d), a), vec4<f32>(0.0), vec4<f32>(1.0)));
}
