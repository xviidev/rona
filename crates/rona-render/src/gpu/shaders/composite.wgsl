// Texture (premultiplied rgba8unorm) -> straight RGBA8 storage buffer
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> tex_out_pixels: array<u32>;
@group(0) @binding(2) var<uniform> tex_dims: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn tex_to_straight(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(tex_dims.x);
    let h = u32(tex_dims.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let c = textureLoad(src_tex, vec2<i32>(i32(gid.x), i32(gid.y)), 0);
    let a = clamp(c.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (a >= 0.999) {
        rgb = c.rgb;
    } else if (a > 0.002) {
        rgb = clamp(c.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let r = u32(round(rgb.r * 255.0));
    let g = u32(round(rgb.g * 255.0));
    let b = u32(round(rgb.b * 255.0));
    let au = u32(round(a * 255.0));
    tex_out_pixels[gid.y * w + gid.x] = r | (g << 8u) | (b << 16u) | (au << 24u);
}

// GPU Layer Compositor (Porter-Duff SrcOver + 17 BlendModes + Clear + Bilinear Upsample)
@group(0) @binding(0) var<storage, read_write> dst_px: array<u32>;
@group(0) @binding(1) var<storage, read> src_px: array<u32>;
@group(0) @binding(2) var<uniform> params: vec4<f32>;
@group(0) @binding(3) var<uniform> clear_col: vec4<f32>;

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

fn blend_channel_overlay(cb: f32, cs: f32) -> f32 {
    if (cb <= 0.5) { return 2.0 * cb * cs; }
    return 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs);
}

fn blend_channel_soft_light(cb: f32, cs: f32) -> f32 {
    if (cs <= 0.5) {
        return cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb);
    }
    var d = sqrt(cb);
    if (cb <= 0.25) {
        d = ((16.0 * cb - 12.0) * cb + 4.0) * cb;
    }
    return cb + (2.0 * cs - 1.0) * (d - cb);
}

fn hsl_lum(c: vec3<f32>) -> f32 {
    return 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
}

fn hsl_clip_color(c_in: vec3<f32>) -> vec3<f32> {
    var c = c_in;
    let l = hsl_lum(c);
    let n = min(c.r, min(c.g, c.b));
    let x = max(c.r, max(c.g, c.b));
    if (n < 0.0) {
        c = vec3<f32>(l) + (c - vec3<f32>(l)) * (l / max(l - n, 1e-5));
    }
    if (x > 1.0) {
        c = vec3<f32>(l) + (c - vec3<f32>(l)) * ((1.0 - l) / max(x - l, 1e-5));
    }
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn hsl_set_lum(c: vec3<f32>, l: f32) -> vec3<f32> {
    let d = l - hsl_lum(c);
    return hsl_clip_color(c + vec3<f32>(d));
}

fn hsl_sat(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
}

fn hsl_set_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let cmin = min(c.r, min(c.g, c.b));
    let cmax = max(c.r, max(c.g, c.b));
    let span = cmax - cmin;
    if (span <= 1e-5) {
        return vec3<f32>(0.0);
    }
    return ((c - vec3<f32>(cmin)) / span) * s;
}

fn blend_rgb(cb: vec3<f32>, cs: vec3<f32>, mode: u32) -> vec3<f32> {
    if (mode == 1u) { return cb * cs; }
    if (mode == 2u) { return 1.0 - (1.0 - cb) * (1.0 - cs); }
    if (mode == 3u) {
        return vec3<f32>(
            blend_channel_overlay(cb.r, cs.r),
            blend_channel_overlay(cb.g, cs.g),
            blend_channel_overlay(cb.b, cs.b),
        );
    }
    if (mode == 4u) { return min(cb, cs); }
    if (mode == 5u) { return max(cb, cs); }
    if (mode == 6u) {
        return clamp(cb / max(1.0 - cs, vec3<f32>(0.001)), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (mode == 7u) {
        return 1.0 - clamp((1.0 - cb) / max(cs, vec3<f32>(0.001)), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (mode == 8u) {
        return vec3<f32>(
            blend_channel_overlay(cs.r, cb.r),
            blend_channel_overlay(cs.g, cb.g),
            blend_channel_overlay(cs.b, cb.b),
        );
    }
    if (mode == 9u) {
        return vec3<f32>(
            blend_channel_soft_light(cb.r, cs.r),
            blend_channel_soft_light(cb.g, cs.g),
            blend_channel_soft_light(cb.b, cs.b),
        );
    }
    if (mode == 10u) { return abs(cb - cs); }
    if (mode == 11u) { return cb + cs - 2.0 * cb * cs; }
    if (mode == 12u) { return hsl_set_lum(hsl_set_sat(cs, hsl_sat(cb)), hsl_lum(cb)); }
    if (mode == 13u) { return hsl_set_lum(hsl_set_sat(cb, hsl_sat(cs)), hsl_lum(cb)); }
    if (mode == 14u) { return hsl_set_lum(cs, hsl_lum(cb)); }
    if (mode == 15u) { return hsl_set_lum(cb, hsl_lum(cs)); }
    return cs;
}

@compute @workgroup_size(8, 8, 1)
fn composite_layer(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let mode = u32(params.w + 0.5);

    if (mode == 99u) {
        dst_px[idx] = pack_rgba(clear_col);
        return;
    }

    if (mode == 98u) {
        let sw = max(clear_col.x, 1.0);
        let sh = max(clear_col.y, 1.0);
        let sw_u = u32(sw);
        let sh_u = u32(sh);
        let u = ((f32(gid.x) + 0.5) / f32(w)) * sw - 0.5;
        let v = ((f32(gid.y) + 0.5) / f32(h)) * sh - 0.5;
        let x0 = u32(clamp(floor(u), 0.0, sw - 1.0));
        let y0 = u32(clamp(floor(v), 0.0, sh - 1.0));
        let x1 = min(x0 + 1u, sw_u - 1u);
        let y1 = min(y0 + 1u, sh_u - 1u);
        let fx = clamp(u - floor(u), 0.0, 1.0);
        let fy = clamp(v - floor(v), 0.0, 1.0);
        let c00 = unpack_rgba(src_px[y0 * sw_u + x0]);
        let c10 = unpack_rgba(src_px[y0 * sw_u + x1]);
        let c01 = unpack_rgba(src_px[y1 * sw_u + x0]);
        let c11 = unpack_rgba(src_px[y1 * sw_u + x1]);
        let top = mix(c00, c10, fx);
        let bot = mix(c01, c11, fx);
        let s_raw = mix(top, bot, fy);
        let opacity = clamp(params.z, 0.0, 1.0);
        let sa = s_raw.a * opacity;
        if (sa <= 0.0005) { return; }
        let d = unpack_rgba(dst_px[idx]);
        let da = d.a;
        let out_a = sa + da * (1.0 - sa);
        if (out_a <= 0.0005) {
            dst_px[idx] = 0u;
            return;
        }
        let out_rgb = clamp((s_raw.rgb * sa + d.rgb * da * (1.0 - sa)) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
        dst_px[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
        return;
    }

    // Mode 97: tight-bbox ROI SrcOver blit (`clear_col = vec4(roi_x, roi_y, roi_w, roi_h)`)
    if (mode == 97u) {
        let rx = u32(clear_col.x);
        let ry = u32(clear_col.y);
        let rw = u32(clear_col.z);
        let rh = u32(clear_col.w);
        if (gid.x >= rw || gid.y >= rh) { return; }
        let dx = rx + gid.x;
        let dy = ry + gid.y;
        if (dx >= w || dy >= h) { return; }
        let s_raw = unpack_rgba(src_px[gid.y * rw + gid.x]);
        let sa = s_raw.a * clamp(params.z, 0.0, 1.0);
        if (sa <= 0.0005) { return; }
        let didx = dy * w + dx;
        let d = unpack_rgba(dst_px[didx]);
        let da = d.a;
        let out_a = sa + da * (1.0 - sa);
        if (out_a <= 0.0005) {
            dst_px[didx] = 0u;
            return;
        }
        let out_rgb = clamp((s_raw.rgb * sa + d.rgb * da * (1.0 - sa)) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
        dst_px[didx] = pack_rgba(vec4<f32>(out_rgb, out_a));
        return;
    }

    let opacity = clamp(params.z, 0.0, 1.0);
    let s_raw = unpack_rgba(src_px[idx]);
    let sa = s_raw.a * opacity;
    if (sa <= 0.0005) { return; }

    let d = unpack_rgba(dst_px[idx]);
    let da = d.a;

    if (mode == 16u) {
        let out_a = clamp(da + sa, 0.0, 1.0);
        let pre = d.rgb * da + s_raw.rgb * sa;
        let out_rgb = select(vec3<f32>(0.0), clamp(pre / max(out_a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0)), out_a > 0.001);
        dst_px[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
        return;
    }

    let out_a = sa + da * (1.0 - sa);
    if (out_a <= 0.0005) {
        dst_px[idx] = 0u;
        return;
    }
    var blended = s_raw.rgb;
    if (mode != 0u) {
        blended = blend_rgb(d.rgb, s_raw.rgb, mode);
    }
    let src_term = sa * ((1.0 - da) * s_raw.rgb + da * blended);
    let dst_term = da * (1.0 - sa) * d.rgb;
    let out_rgb = clamp((src_term + dst_term) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
    dst_px[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
}

// Straight RGBA8 storage buffer -> premultiplied rgba8unorm storage texture
@group(0) @binding(0) var<storage, read> b2t_src_px: array<u32>;
@group(0) @binding(1) var b2t_dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> b2t_params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn buf_to_tex(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(b2t_params.x);
    let h = u32(b2t_params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let p = b2t_src_px[gid.y * w + gid.x];
    let r = f32(p & 255u) / 255.0;
    let g = f32((p >> 8u) & 255u) / 255.0;
    let b = f32((p >> 16u) & 255u) / 255.0;
    let a = f32((p >> 24u) & 255u) / 255.0;
    textureStore(b2t_dst_tex, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(r * a, g * a, b * a, a));
}
