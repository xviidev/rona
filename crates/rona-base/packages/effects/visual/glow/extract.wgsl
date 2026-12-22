@group(0) @binding(0) var dst_hdr: texture_storage_2d<rgba16float, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;
@group(0) @binding(4) var lin_sampler: sampler;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let tex_dims = vec2<f32>(textureDimensions(src_tex));
    let full_dims = min(vec2<f32>(f32(w), f32(h)) * 2.0, tex_dims);
    let min_uv = vec2<f32>(0.5) / tex_dims;
    let max_uv = max(full_dims - vec2<f32>(0.5), vec2<f32>(0.5)) / tex_dims;
    let uv = clamp(((vec2<f32>(gid.xy) + 0.5) * 2.0) / tex_dims, min_uv, max_uv);
    let c = textureSampleLevel(src_tex, lin_sampler, uv, 0.0);
    textureStore(dst_hdr, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(c.rgb * c.a, c.a));
}
