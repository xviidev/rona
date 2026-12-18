@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(src_tex, coord, 0);

    let intensity = clamp(params.w, 0.0, 1.0);
    let warm = extra[0].x;
    let film_contrast = extra[0].y;
    let shadow_teal = extra[0].z;
    let sat_boost = extra[0].w;

    let x = max(c.rgb, vec3<f32>(0.0));
    let filmic = clamp(
        (x * (2.51 * x + vec3<f32>(0.03))) / (x * (2.43 * x + vec3<f32>(0.59)) + vec3<f32>(0.14)),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let sh_w = pow(1.0 - clamp(lum, 0.0, 1.0), 1.6);
    let hi_w = pow(clamp(lum, 0.0, 1.0), 1.4);
    var graded = mix(c.rgb, filmic, film_contrast);
    graded = graded + vec3<f32>(-shadow_teal * 0.06, shadow_teal * 0.02, shadow_teal * 0.07) * sh_w;
    graded = graded + vec3<f32>(warm * 0.08, warm * 0.03, -warm * 0.05) * hi_w;
    let gl = 0.2126 * graded.r + 0.7152 * graded.g + 0.0722 * graded.b;
    graded = mix(vec3<f32>(gl), graded, sat_boost);

    let out_rgb = mix(c.rgb, clamp(graded, vec3<f32>(0.0), vec3<f32>(1.0)), intensity);
    textureStore(dst_tex, coord, clamp(vec4<f32>(out_rgb, c.a), vec4<f32>(0.0), vec4<f32>(1.0)));
}
