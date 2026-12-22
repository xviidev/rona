@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(src_tex, coord, 0);
    var rgb = c.rgb;
    let exp_val = extra[0].x;
    let bright = extra[0].y;
    let cont = extra[0].z;
    let sat = extra[0].w;
    let vib = extra[1].x;
    let temp = extra[1].y;
    let tint_v = extra[1].z;
    let fade_v = extra[1].w;
    let hi = extra[2].x;
    let sh = extra[2].y;
    let wh = extra[2].z;
    let bl = extra[2].w;
    let clar = extra[3].x;

    rgb = rgb * exp2(exp_val) + vec3<f32>(bright);
    rgb.r = rgb.r + temp * 0.14 + tint_v * 0.06;
    rgb.g = rgb.g - tint_v * 0.10;
    rgb.b = rgb.b - temp * 0.14 + tint_v * 0.06;

    let lum = 0.2126 * rgb.r + 0.7152 * rgb.g + 0.0722 * rgb.b;
    let sh_mask = pow(1.0 - clamp(lum, 0.0, 1.0), 2.0);
    let hi_mask = pow(clamp(lum, 0.0, 1.0), 2.0);
    rgb = rgb + vec3<f32>(sh * 0.35 * sh_mask + hi * 0.35 * hi_mask);
    rgb = rgb + vec3<f32>(bl * 0.25 * (1.0 - clamp(lum * 2.0, 0.0, 1.0)));
    rgb = rgb + vec3<f32>(wh * 0.25 * clamp((lum - 0.5) * 2.0, 0.0, 1.0));

    let cf = max(1.0 + cont + clar * 0.35, 0.0);
    rgb = (rgb - vec3<f32>(0.5)) * cf + vec3<f32>(0.5);

    let f_amt = clamp(fade_v, 0.0, 1.0) * 0.25;
    rgb = rgb * (1.0 - f_amt) + vec3<f32>(f_amt);

    let l2 = 0.2126 * rgb.r + 0.7152 * rgb.g + 0.0722 * rgb.b;
    let max_c = max(rgb.r, max(rgb.g, rgb.b));
    let min_c = min(rgb.r, min(rgb.g, rgb.b));
    let cur_sat = max_c - min_c;
    let vib_factor = 1.0 + vib * (1.0 - cur_sat);
    rgb = mix(vec3<f32>(l2), rgb, max((1.0 + sat) * vib_factor, 0.0));
    textureStore(dst_tex, coord, clamp(vec4<f32>(rgb, c.a), vec4<f32>(0.0), vec4<f32>(1.0)));
}
