// 100% GPU-resident Video Quad compute shader:
// Evaluates full 2D affine transform (position/PiP, scale, rotation, skew, anchor),
// crop bounds, and per-corner rounded-rect SDF with analytical anti-aliasing.
//
// Entry points:
// - `main`: reads straight RGBA from `src_tex` (zero-copy GPU texture or RGBA)
// - `video_quad_yuv`: FUSED 2-plane YUV (`R8Unorm` Y + `Rg8Unorm` UV) -> RGB + 2D Affine + Crop + RoundedRect SDF
//   in 1 compute pass (0 `aux_tex` unpack, ~50% less VRAM bandwidth, hardware bilinear chroma upsampling!).

struct VideoQuadUniform {
    dims: vec4<f32>,      // (out_w, out_h, src_w, src_h)
    inv_row0: vec4<f32>,  // (inv_a, inv_c, inv_e, lbw)
    inv_row1: vec4<f32>,  // (inv_b, inv_d, inv_f, lbh)
    crop: vec4<f32>,      // (cl, cr, ct, cb) in [0, 1]
    radii: vec4<f32>,     // (tl, tr, br, bl) in local item units
};

struct VideoQuadYuvUniform {
    dims: vec4<f32>,        // (out_w, out_h, src_w, src_h)
    inv_row0: vec4<f32>,    // (inv_a, inv_c, inv_e, lbw)
    inv_row1: vec4<f32>,    // (inv_b, inv_d, inv_f, lbh)
    crop: vec4<f32>,        // (cl, cr, ct, cb) in [0, 1]
    radii: vec4<f32>,       // (tl, tr, br, bl) in local item units
    color_flags: vec4<f32>, // (bt709, tv_range, 0, 0)
};

@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_sampler: sampler;
@group(0) @binding(3) var<uniform> u: VideoQuadUniform;

@group(0) @binding(4) var y_tex: texture_2d<f32>;
@group(0) @binding(5) var uv_tex: texture_2d<f32>;
@group(0) @binding(6) var<uniform> yu: VideoQuadYuvUniform;

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, radii: vec4<f32>) -> f32 {
    // radii: x=tl, y=tr, z=br, w=bl (screen/local coords: +x right, +y down)
    var r = select(radii.x, radii.y, p.x >= 0.0);
    if (p.y >= 0.0) {
        r = select(radii.w, radii.z, p.x >= 0.0);
    }
    r = clamp(r, 0.0, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

fn eval_quad_uv_cov(
    gx: u32,
    gy: u32,
    inv_row0: vec4<f32>,
    inv_row1: vec4<f32>,
    crop: vec4<f32>,
    radii: vec4<f32>,
) -> vec3<f32> {
    let px = f32(gx) + 0.5;
    let py = f32(gy) + 0.5;

    let lx = inv_row0.x * px + inv_row0.y * py + inv_row0.z;
    let ly = inv_row1.x * px + inv_row1.y * py + inv_row1.z;

    let lbw = max(inv_row0.w, 1e-4);
    let lbh = max(inv_row1.w, 1e-4);

    let x0 = -0.5 * lbw + crop.x * lbw;
    let x1 = -0.5 * lbw + crop.y * lbw;
    let y0 = -0.5 * lbh + crop.z * lbh;
    let y1 = -0.5 * lbh + crop.w * lbh;

    let half_sz = vec2<f32>(max(0.5 * (x1 - x0), 0.0), max(0.5 * (y1 - y0), 0.0));
    if (half_sz.x <= 1e-4 || half_sz.y <= 1e-4) {
        return vec3<f32>(0.0, 0.0, 0.0);
    }
    let center = vec2<f32>(0.5 * (x0 + x1), 0.5 * (y0 + y1));
    let d = sd_rounded_box(vec2<f32>(lx, ly) - center, half_sz, radii);

    let sx = length(vec2<f32>(inv_row0.x, inv_row1.x));
    let sy = length(vec2<f32>(inv_row0.y, inv_row1.y));
    let px_scale = max(0.5 * (sx + sy), 1e-4);
    let cov = clamp(0.5 - d / px_scale, 0.0, 1.0);
    let u_norm = clamp((lx + 0.5 * lbw) / lbw, 0.0, 1.0);
    let v_norm = clamp((ly + 0.5 * lbh) / lbh, 0.0, 1.0);
    return vec3<f32>(u_norm, v_norm, cov);
}

fn yuv_to_rgb(y_raw: f32, u_raw: f32, v_raw: f32, bt709: bool, tv_range: bool) -> vec3<f32> {
    let y_v = select(y_raw, (y_raw - 16.0 / 255.0) * (255.0 / 219.0), tv_range);
    let u_v = select(u_raw - 0.5, (u_raw - 128.0 / 255.0) * (255.0 / 224.0), tv_range);
    let v_v = select(v_raw - 0.5, (v_raw - 128.0 / 255.0) * (255.0 / 224.0), tv_range);
    var r = 0.0;
    var g = 0.0;
    var b = 0.0;
    if (bt709) {
        r = y_v + 1.5748 * v_v;
        g = y_v - 0.187324 * u_v - 0.468124 * v_v;
        b = y_v + 1.8556 * u_v;
    } else {
        r = y_v + 1.402 * v_v;
        g = y_v - 0.344136 * u_v - 0.714136 * v_v;
        b = y_v + 1.772 * u_v;
    }
    return clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ow = u32(u.dims.x);
    let oh = u32(u.dims.y);
    if (gid.x >= ow || gid.y >= oh) {
        return;
    }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let uvc = eval_quad_uv_cov(gid.x, gid.y, u.inv_row0, u.inv_row1, u.crop, u.radii);
    if (uvc.z <= 0.0005) {
        textureStore(dst_tex, coord, vec4<f32>(0.0, 0.0, 0.0, 0.0));
        return;
    }

    let premul_src = u.dims.z < 0.0;
    let src_w = max(abs(u.dims.z), 1.0);
    let src_h = max(u.dims.w, 1.0);
    let tex_dims = vec2<f32>(textureDimensions(src_tex, 0));
    let inv_tex_dims = vec2<f32>(1.0 / max(tex_dims.x, 1.0), 1.0 / max(tex_dims.y, 1.0));
    let max_sx = max(src_w - 0.5, 0.5);
    let max_sy = max(src_h - 0.5, 0.5);

    // Rotation-aware source texel footprint per output pixel for anti-aliased downscaling
    let lbw = max(u.inv_row0.w, 1e-4);
    let lbh = max(u.inv_row1.w, 1e-4);
    let d_tex_dx = vec2<f32>(u.inv_row0.x * (src_w / lbw), u.inv_row1.x * (src_h / lbh));
    let d_tex_dy = vec2<f32>(u.inv_row0.y * (src_w / lbw), u.inv_row1.y * (src_h / lbh));
    let foot_x = length(d_tex_dx);
    let foot_y = length(d_tex_dy);

    if (foot_x <= 1.25 && foot_y <= 1.25) {
        let su = clamp(uvc.x * src_w, 0.5, max_sx) * inv_tex_dims.x;
        let sv = clamp(uvc.y * src_h, 0.5, max_sy) * inv_tex_dims.y;
        let col = textureSampleLevel(src_tex, src_sampler, vec2<f32>(su, sv), 0.0);
        var rgb = col.rgb;
        if (premul_src) {
            if (col.a >= 0.999) {
                rgb = clamp(col.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
            } else if (col.a > 0.002) {
                rgb = clamp(col.rgb / col.a, vec3<f32>(0.0), vec3<f32>(1.0));
            } else {
                rgb = vec3<f32>(0.0);
            }
        }
        textureStore(dst_tex, coord, vec4<f32>(rgb, clamp(col.a * uvc.z, 0.0, 1.0)));
        return;
    }

    // Adaptive NxN bilinear area-averaging (up to 4x4 taps = 8x8 texels) with premultiplied alpha weighting
    let nx = select(1, clamp(i32(ceil(foot_x * 0.6)), 2, 4), foot_x > 1.25);
    let ny = select(1, clamp(i32(ceil(foot_y * 0.6)), 2, 4), foot_y > 1.25);
    let center_tex = vec2<f32>(uvc.x * src_w, uvc.y * src_h);
    var sum_premul = vec3<f32>(0.0);
    var sum_a = 0.0;
    for (var iy: i32 = 0; iy < ny; iy = iy + 1) {
        let oy = (f32(iy) + 0.5) / f32(ny) - 0.5;
        for (var ix: i32 = 0; ix < nx; ix = ix + 1) {
            let ox = (f32(ix) + 0.5) / f32(nx) - 0.5;
            let st = center_tex + d_tex_dx * ox + d_tex_dy * oy;
            let su = clamp(st.x, 0.5, max_sx) * inv_tex_dims.x;
            let sv = clamp(st.y, 0.5, max_sy) * inv_tex_dims.y;
            let s = textureSampleLevel(src_tex, src_sampler, vec2<f32>(su, sv), 0.0);
            if (premul_src) {
                sum_premul = sum_premul + s.rgb;
            } else {
                sum_premul = sum_premul + s.rgb * s.a;
            }
            sum_a = sum_a + s.a;
        }
    }
    let inv_n = 1.0 / f32(nx * ny);
    let avg_a = clamp(sum_a * inv_n, 0.0, 1.0);
    let avg_premul = sum_premul * inv_n;
    var rgb = vec3<f32>(0.0);
    if (avg_a >= 0.999) {
        rgb = clamp(avg_premul, vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (avg_a > 0.002) {
        rgb = clamp(avg_premul / avg_a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(dst_tex, coord, vec4<f32>(rgb, clamp(avg_a * uvc.z, 0.0, 1.0)));
}

@compute @workgroup_size(8, 8, 1)
fn video_quad_yuv(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ow = u32(yu.dims.x);
    let oh = u32(yu.dims.y);
    if (gid.x >= ow || gid.y >= oh) {
        return;
    }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let uvc = eval_quad_uv_cov(gid.x, gid.y, yu.inv_row0, yu.inv_row1, yu.crop, yu.radii);
    if (uvc.z <= 0.0005) {
        textureStore(dst_tex, coord, vec4<f32>(0.0, 0.0, 0.0, 0.0));
        return;
    }

    let src_w = max(yu.dims.z, 2.0);
    let src_h = max(yu.dims.w, 2.0);
    let y_dims = vec2<f32>(textureDimensions(y_tex, 0));
    let uv_dims = vec2<f32>(textureDimensions(uv_tex, 0));

    let yu_c = clamp(uvc.x * src_w, 0.5, max(src_w - 0.5, 0.5)) / max(y_dims.x, 1.0);
    let yv_c = clamp(uvc.y * src_h, 0.5, max(src_h - 0.5, 0.5)) / max(y_dims.y, 1.0);
    let y_raw = textureSampleLevel(y_tex, src_sampler, vec2<f32>(yu_c, yv_c), 0.0).r;

    let cw = max(src_w * 0.5, 1.0);
    let ch = max(src_h * 0.5, 1.0);
    let uu_c = clamp(uvc.x * cw, 0.5, max(cw - 0.5, 0.5)) / max(uv_dims.x, 1.0);
    let uv_c = clamp(uvc.y * ch, 0.5, max(ch - 0.5, 0.5)) / max(uv_dims.y, 1.0);
    let uv_raw = textureSampleLevel(uv_tex, src_sampler, vec2<f32>(uu_c, uv_c), 0.0).rg;

    let bt709 = yu.color_flags.x > 0.5;
    let tv_range = yu.color_flags.y > 0.5;
    let rgb = yuv_to_rgb(y_raw, uv_raw.x, uv_raw.y, bt709, tv_range);

    textureStore(dst_tex, coord, vec4<f32>(rgb, clamp(uvc.z, 0.0, 1.0)));
}
