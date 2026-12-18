@group(0) @binding(0) var tex_a: texture_2d<f32>;
@group(0) @binding(1) var tex_b: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> params: vec4<f32>; // (progress, direction_rad, softness, 0)

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(tex_a);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);

    let dir = vec2<f32>(cos(params.y), sin(params.y));
    let proj = dot(uv - vec2<f32>(0.5, 0.5), dir) + 0.5;
    let soft = max(params.z, 0.001);
    let edge = clamp(params.x, 0.0, 1.0);
    let m = smoothstep(edge - soft, edge + soft, proj);

    let a = textureLoad(tex_a, coord, 0);
    let b = textureLoad(tex_b, coord, 0);
    textureStore(dst_tex, coord, mix(b, a, m));
}
