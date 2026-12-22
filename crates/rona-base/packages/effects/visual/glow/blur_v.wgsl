@group(0) @binding(0) var dst_hdr: texture_storage_2d<rgba16float, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;
@group(0) @binding(4) var lin_sampler: sampler;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let radius = clamp(extra[1].x * 0.5, 0.5, 48.0);
    let sigma = max(radius * 0.45, 0.5);
    let inv2s2 = 1.0 / (2.0 * sigma * sigma);
    let taps = min(i32(ceil(radius)), 16);
    let step_px = max(radius / f32(taps), 1.0);
    let dims = vec2<f32>(textureDimensions(src_tex));
    let uv = (vec2<f32>(gid.xy) + 0.5) / dims;
    var acc = textureSampleLevel(src_tex, lin_sampler, uv, 0.0);
    var wsum = 1.0;
    for (var i = 1; i <= taps; i = i + 1) {
        let d = f32(i) * step_px;
        let wt = exp(-(d * d) * inv2s2);
        let dv = vec2<f32>(0.0, d / dims.y);
        acc = acc + (textureSampleLevel(src_tex, lin_sampler, clamp(uv + dv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)
                   + textureSampleLevel(src_tex, lin_sampler, clamp(uv - dv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)) * wt;
        wsum = wsum + 2.0 * wt;
    }
    textureStore(dst_hdr, vec2<i32>(i32(gid.x), i32(gid.y)), acc / wsum);
}
