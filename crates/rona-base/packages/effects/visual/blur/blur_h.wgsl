@group(0) @binding(0) var dst_hdr: texture_storage_2d<rgba16float, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;
@group(0) @binding(4) var lin_sampler: sampler;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let radius = clamp(extra[0].x, 0.0, 100.0);
    if (radius < 0.25) {
        textureStore(dst_hdr, coord, textureLoad(src_tex, coord, 0));
        return;
    }
    let sigma = max(radius * 0.45, 0.5);
    let inv2s2 = 1.0 / (2.0 * sigma * sigma);
    let taps = min(i32(ceil(radius)), 24);
    let step_px = max(radius / f32(taps), 1.0);
    let tex_dims = vec2<f32>(textureDimensions(src_tex));
    let active_dims = vec2<f32>(f32(w), f32(h));
    let min_uv = vec2<f32>(0.5) / tex_dims;
    let max_uv = max(active_dims - vec2<f32>(0.5), vec2<f32>(0.5)) / tex_dims;
    let uv = (vec2<f32>(gid.xy) + 0.5) / tex_dims;
    var acc = textureSampleLevel(src_tex, lin_sampler, clamp(uv, min_uv, max_uv), 0.0);
    var wsum = 1.0;
    // Bilinear tap-pairing: menggabungkan 2 tap bersebelahan menjadi 1 hardware linear fetch
    // (matematis identik, 2x lebih sedikit texture fetch).
    for (var i = 1; i <= taps; i = i + 2) {
        let d1 = f32(i) * step_px;
        let w1 = exp(-(d1 * d1) * inv2s2);
        if (i + 1 <= taps) {
            let d2 = f32(i + 1) * step_px;
            let w2 = exp(-(d2 * d2) * inv2s2);
            let w12 = w1 + w2;
            let d12 = (d1 * w1 + d2 * w2) / max(w12, 1e-6);
            let du = vec2<f32>(d12 / tex_dims.x, 0.0);
            acc = acc + (textureSampleLevel(src_tex, lin_sampler, clamp(uv + du, min_uv, max_uv), 0.0)
                       + textureSampleLevel(src_tex, lin_sampler, clamp(uv - du, min_uv, max_uv), 0.0)) * w12;
            wsum = wsum + 2.0 * w12;
        } else {
            let du = vec2<f32>(d1 / tex_dims.x, 0.0);
            acc = acc + (textureSampleLevel(src_tex, lin_sampler, clamp(uv + du, min_uv, max_uv), 0.0)
                       + textureSampleLevel(src_tex, lin_sampler, clamp(uv - du, min_uv, max_uv), 0.0)) * w1;
            wsum = wsum + 2.0 * w1;
        }
    }
    textureStore(dst_hdr, coord, acc / wsum);
}
