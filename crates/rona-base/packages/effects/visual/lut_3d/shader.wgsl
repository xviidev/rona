@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;
@group(0) @binding(4) var lut_tex: texture_2d<f32>;
@group(0) @binding(5) var lut_sampler: sampler;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(src_tex, coord, 0);
    let intensity = clamp(extra[0].x, 0.0, 1.0);
    let lut_dims = textureDimensions(lut_tex);

    var graded = c.rgb;
    if (lut_dims.x >= 64u && lut_dims.y >= 8u) {
        // Horizontal 3D LUT strip (N*N x N, e.g. 256x16 or 1024x32)
        let n = f32(lut_dims.y);
        let b_scaled = clamp(c.b, 0.0, 1.0) * (n - 1.0);
        let b0 = floor(b_scaled);
        let b1 = min(b0 + 1.0, n - 1.0);
        let bf = fract(b_scaled);
        let u0 = (b0 * n + clamp(c.r, 0.0, 1.0) * (n - 1.0) + 0.5) / f32(lut_dims.x);
        let u1 = (b1 * n + clamp(c.r, 0.0, 1.0) * (n - 1.0) + 0.5) / f32(lut_dims.x);
        let v = (clamp(c.g, 0.0, 1.0) * (n - 1.0) + 0.5) / n;
        let s0 = textureSampleLevel(lut_tex, lut_sampler, vec2<f32>(u0, v), 0.0).rgb;
        let s1 = textureSampleLevel(lut_tex, lut_sampler, vec2<f32>(u1, v), 0.0).rgb;
        graded = mix(s0, s1, bf);
    } else {
        // Default cinematic teal-orange film curve when no external LUT image is bound
        let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let s_curve = clamp((c.rgb - vec3<f32>(0.5)) * 1.12 + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
        let sh = pow(1.0 - lum, 2.0);
        let hi = pow(lum, 2.0);
        var g = s_curve;
        g.r = g.r + 0.055 * hi - 0.03 * sh;
        g.g = g.g + 0.015 * hi + 0.01 * sh;
        g.b = g.b - 0.045 * hi + 0.05 * sh;
        let l2 = 0.2126 * g.r + 0.7152 * g.g + 0.0722 * g.b;
        graded = mix(vec3<f32>(l2), g, 1.1);
    }
    let out_rgb = mix(c.rgb, clamp(graded, vec3<f32>(0.0), vec3<f32>(1.0)), intensity);
    textureStore(dst_tex, coord, vec4<f32>(out_rgb, c.a));
}
