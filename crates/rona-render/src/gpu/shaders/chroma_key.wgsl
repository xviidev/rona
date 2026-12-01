@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read_write> src_copy: array<u32>;

fn unpack_rgba(p: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(p & 255u) / 255.0,
        f32((p >> 8u) & 255u) / 255.0,
        f32((p >> 16u) & 255u) / 255.0,
        f32((p >> 24u) & 255u) / 255.0,
    );
}

fn pack_rgba(c: vec4<f32>) -> u32 {
    let cl = clamp(c, vec4<f32>(0.0), vec4<f32>(1.0));
    let r = u32(round(cl.r * 255.0));
    let g = u32(round(cl.g * 255.0));
    let b = u32(round(cl.b * 255.0));
    let a = u32(round(cl.a * 255.0));
    return r | (g << 8u) | (b << 16u) | (a << 24u);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let c = unpack_rgba(src_copy[idx]);

    let key_rgb = extra[0].rgb;
    let sim = clamp(params.w, 0.0, 1.0);
    let smooth_v = max(extra[0].w, 0.001);
    let spill = clamp(extra[1].x, 0.0, 1.0);

    let px_y = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
    let px_cb = -0.168736 * c.r - 0.331264 * c.g + 0.5 * c.b;
    let px_cr = 0.5 * c.r - 0.418688 * c.g - 0.081312 * c.b;
    let key_cb = -0.168736 * key_rgb.r - 0.331264 * key_rgb.g + 0.5 * key_rgb.b;
    let key_cr = 0.5 * key_rgb.r - 0.418688 * key_rgb.g - 0.081312 * key_rgb.b;

    let d = distance(vec2<f32>(px_cb, px_cr), vec2<f32>(key_cb, key_cr));
    let key_alpha = smoothstep(sim, sim + smooth_v, d);
    let spill_zone = 1.0 - smoothstep(sim, sim + smooth_v * 2.5 + 0.15, d);
    let desat_rgb = mix(c.rgb, vec3<f32>(px_y), spill * spill_zone);

    pixels[idx] = pack_rgba(vec4<f32>(desat_rgb, c.a * key_alpha));
}
