@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> params: array<vec4<f32>, 4>;
// params[0] = (exposure, brightness, contrast, saturation)
// params[1] = (temperature, tint, fade, vibrance)

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src_tex);
    if (gid.x >= dims.x || gid.y >= dims.y) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let px = textureLoad(src_tex, coord, 0);

    var rgb = px.rgb;
    let exposure = params[0].x;
    let brightness = params[0].y;
    let contrast = params[0].z;
    let saturation = params[0].w;
    let temp = params[1].x;
    let tint = params[1].y;
    let fade = params[1].z;

    rgb = rgb * exp2(exposure) + vec3<f32>(brightness);
    rgb = (rgb - 0.5) * (1.0 + contrast) + 0.5;
    rgb = rgb + vec3<f32>(temp * 0.1, tint * 0.08, -temp * 0.1);

    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    rgb = mix(vec3<f32>(luma), rgb, 1.0 + saturation);
    rgb = mix(rgb, max(rgb, vec3<f32>(fade * 0.25)), fade);

    textureStore(dst_tex, coord, vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), px.a));
}
