@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var blur_tex: texture_2d<f32>;
@group(0) @binding(4) var orig_tex: texture_2d<f32>;
@group(0) @binding(5) var lin_sampler: sampler;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let orig = textureLoad(orig_tex, coord, 0);
    let blur_dims = vec2<f32>(textureDimensions(blur_tex));
    let half_dims = max(round(vec2<f32>(f32(w), f32(h)) * 0.5), vec2<f32>(1.0));
    let min_uv = vec2<f32>(0.5) / blur_dims;
    let max_uv = max(half_dims - vec2<f32>(0.5), vec2<f32>(0.5)) / blur_dims;
    let uv = ((vec2<f32>(gid.xy) + 0.5) * 0.5) / blur_dims;
    let b = textureSampleLevel(blur_tex, lin_sampler, clamp(uv, min_uv, max_uv), 0.0);
    let glow_col = extra[0].rgb;
    let intensity = max(extra[1].y, 0.0);
    let add_rgb = b.rgb * glow_col * intensity;
    let out_a = clamp(orig.a + b.a * intensity * 0.5, 0.0, 1.0);
    let out_rgb = clamp(orig.rgb + add_rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    textureStore(dst_tex, coord, vec4<f32>(out_rgb, out_a));
}
