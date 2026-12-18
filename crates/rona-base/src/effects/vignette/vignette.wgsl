@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> params: vec4<f32>; // (intensity, radius, 0, 0)

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src_tex);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let px = textureLoad(src_tex, coord, 0);

    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let dist = distance(uv, vec2<f32>(0.5, 0.5)) * 1.4142135;
    let radius = clamp(params.y, 0.05, 1.5);
    let vig = smoothstep(radius, radius + 0.55, dist) * clamp(params.x, 0.0, 1.0);
    let rgb = px.rgb * (1.0 - vig);

    textureStore(dst_tex, coord, vec4<f32>(rgb, px.a));
}
