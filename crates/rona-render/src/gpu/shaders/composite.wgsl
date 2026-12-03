// 100% Texture-based GPU Compositor, Vello Un-premultiply, Zero-Copy Sampler & Custom-WGSL Bridge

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

// 1. Vello Texture (premultiplied rgba8unorm) -> straight rgba8unorm storage texture
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var tex_out_straight: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> tex_dims: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn tex_to_straight(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(tex_dims.x);
    let h = u32(tex_dims.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(src_tex, coord, 0);
    let a = clamp(c.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (a >= 0.999) {
        rgb = clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (a > 0.002) {
        rgb = clamp(c.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(tex_out_straight, coord, vec4<f32>(rgb, a));
}

// 2. GPU Texture Layer Compositor (Porter-Duff SrcOver + 17 BlendModes + Clear + Hardware Bilinear Upsample + ROI)
@group(0) @binding(0) var comp_dst_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var comp_dst_in: texture_2d<f32>;
@group(0) @binding(2) var comp_src: texture_2d<f32>;
@group(0) @binding(3) var comp_sampler: sampler;
@group(0) @binding(4) var<uniform> params: vec4<f32>;
@group(0) @binding(5) var<uniform> clear_col: vec4<f32>;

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
    let mode = u32(params.w + 0.5);

    // Mode 97: tight-bbox ROI SrcOver blit (`clear_col = vec4(roi_x, roi_y, roi_w, roi_h)`)
    // Caller pre-copied dst_in -> dst_out so transparent ROI pixels can skip write.
    if (mode == 97u) {
        let rx = u32(clear_col.x);
        let ry = u32(clear_col.y);
        let rw = u32(clear_col.z);
        let rh = u32(clear_col.w);
        if (gid.x >= rw || gid.y >= rh) { return; }
        let dx = rx + gid.x;
        let dy = ry + gid.y;
        if (dx >= w || dy >= h) { return; }
        let s_raw = textureLoad(comp_src, vec2<i32>(i32(gid.x), i32(gid.y)), 0);
        let sa = s_raw.a * clamp(params.z, 0.0, 1.0);
        if (sa <= 0.0005) { return; }
        let dcoord = vec2<i32>(i32(dx), i32(dy));
        let d = textureLoad(comp_dst_in, dcoord, 0);
        let da = d.a;
        let out_a = sa + da * (1.0 - sa);
        if (out_a <= 0.0005) {
            textureStore(comp_dst_out, dcoord, vec4<f32>(0.0));
            return;
        }
        let out_rgb = clamp((s_raw.rgb * sa + d.rgb * da * (1.0 - sa)) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
        textureStore(comp_dst_out, dcoord, vec4<f32>(out_rgb, out_a));
        return;
    }

    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));

    if (mode == 99u) {
        textureStore(comp_dst_out, coord, clamp(clear_col, vec4<f32>(0.0), vec4<f32>(1.0)));
        return;
    }

    if (mode == 98u) {
        // Hardware bilinear upsample from (sw, sh) sub-region of comp_src
        let tex_dims_f = vec2<f32>(textureDimensions(comp_src, 0));
        let sw = max(clear_col.x, 1.0);
        let sh = max(clear_col.y, 1.0);
        let u = clamp(((f32(gid.x) + 0.5) / f32(w)) * sw, 0.5, max(sw - 0.5, 0.5)) / max(tex_dims_f.x, 1.0);
        let v = clamp(((f32(gid.y) + 0.5) / f32(h)) * sh, 0.5, max(sh - 0.5, 0.5)) / max(tex_dims_f.y, 1.0);
        let s_raw = textureSampleLevel(comp_src, comp_sampler, vec2<f32>(u, v), 0.0);
        let d = textureLoad(comp_dst_in, coord, 0);
        let opacity = clamp(params.z, 0.0, 1.0);
        let sa = s_raw.a * opacity;
        if (sa <= 0.0005) {
            textureStore(comp_dst_out, coord, d);
            return;
        }
        let da = d.a;
        let out_a = sa + da * (1.0 - sa);
        if (out_a <= 0.0005) {
            textureStore(comp_dst_out, coord, vec4<f32>(0.0));
            return;
        }
        let out_rgb = clamp((s_raw.rgb * sa + d.rgb * da * (1.0 - sa)) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
        textureStore(comp_dst_out, coord, vec4<f32>(out_rgb, out_a));
        return;
    }

    let opacity = clamp(params.z, 0.0, 1.0);
    let s_raw = textureLoad(comp_src, coord, 0);
    let d = textureLoad(comp_dst_in, coord, 0);
    let sa = s_raw.a * opacity;
    if (sa <= 0.0005) {
        textureStore(comp_dst_out, coord, d);
        return;
    }

    let da = d.a;
    if (mode == 16u) {
        let out_a = clamp(da + sa, 0.0, 1.0);
        let pre = d.rgb * da + s_raw.rgb * sa;
        let out_rgb = select(vec3<f32>(0.0), clamp(pre / max(out_a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0)), out_a > 0.001);
        textureStore(comp_dst_out, coord, vec4<f32>(out_rgb, out_a));
        return;
    }

    let out_a = sa + da * (1.0 - sa);
    if (out_a <= 0.0005) {
        textureStore(comp_dst_out, coord, vec4<f32>(0.0));
        return;
    }
    var blended = s_raw.rgb;
    if (mode != 0u) {
        blended = blend_rgb(d.rgb, s_raw.rgb, mode);
    }
    let src_term = sa * ((1.0 - da) * s_raw.rgb + da * blended);
    let dst_term = da * (1.0 - sa) * d.rgb;
    let out_rgb = clamp((src_term + dst_term) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
    textureStore(comp_dst_out, coord, vec4<f32>(out_rgb, out_a));
}

// 3. Straight rgba8unorm texture -> premultiplied rgba8unorm storage texture (zero-copy preview output)
@group(0) @binding(0) var s2p_src_tex: texture_2d<f32>;
@group(0) @binding(1) var s2p_dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> s2p_params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn straight_to_premul_tex(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(s2p_params.x);
    let h = u32(s2p_params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(s2p_src_tex, coord, 0);
    textureStore(s2p_dst_tex, coord, vec4<f32>(c.rgb * c.a, c.a));
}

// 4. Direct 1-pass premultiplied Vello rgba8unorm Texture + straight accum_in -> straight accum_out
@group(0) @binding(0) var tc_dst_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var tc_dst_in: texture_2d<f32>;
@group(0) @binding(2) var tc_src_tex: texture_2d<f32>;
@group(0) @binding(3) var<uniform> tc_params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn tex_composite_layer(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(tc_params.x);
    let h = u32(tc_params.y);
    if (gid.x >= w || gid.y >= h) { return; }

    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let c = textureLoad(tc_src_tex, coord, 0);
    let d = textureLoad(tc_dst_in, coord, 0);
    let raw_a = clamp(c.a, 0.0, 1.0);
    let sa = raw_a * clamp(tc_params.z, 0.0, 1.0);
    if (sa <= 0.0005) {
        textureStore(tc_dst_out, coord, d);
        return;
    }

    var s_rgb = vec3<f32>(0.0);
    if (raw_a >= 0.999) {
        s_rgb = clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (raw_a > 0.002) {
        s_rgb = clamp(c.rgb / raw_a, vec3<f32>(0.0), vec3<f32>(1.0));
    }

    let mode = u32(tc_params.w + 0.5);
    let da = d.a;

    if (mode == 16u) {
        let out_a = clamp(da + sa, 0.0, 1.0);
        let pre = d.rgb * da + s_rgb * sa;
        let out_rgb = select(vec3<f32>(0.0), clamp(pre / max(out_a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0)), out_a > 0.001);
        textureStore(tc_dst_out, coord, vec4<f32>(out_rgb, out_a));
        return;
    }

    let out_a = sa + da * (1.0 - sa);
    if (out_a <= 0.0005) {
        textureStore(tc_dst_out, coord, vec4<f32>(0.0));
        return;
    }
    var blended = s_rgb;
    if (mode != 0u) {
        blended = blend_rgb(d.rgb, s_rgb, mode);
    }
    let src_term = sa * ((1.0 - da) * s_rgb + da * blended);
    let dst_term = da * (1.0 - sa) * d.rgb;
    let out_rgb = clamp((src_term + dst_term) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
    textureStore(tc_dst_out, coord, vec4<f32>(out_rgb, out_a));
}

// 5. Hardware bilinear sampled external Texture -> straight rgba8unorm accum texture (zero-copy Android MediaCodec / HW video input)
// ts_params = (out_w, out_h, src_w, src_h); ts_extra = (fit_mode, 0, 0, 0) [0=Contain, 1=Cover, 2=Fill, 3=None]
@group(0) @binding(0) var ts_dst_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var ts_src_tex: texture_2d<f32>;
@group(0) @binding(2) var ts_sampler: sampler;
@group(0) @binding(3) var<uniform> ts_params: vec4<f32>;
@group(0) @binding(4) var<uniform> ts_extra: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn tex_sample_to_accum(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ow = u32(ts_params.x);
    let oh = u32(ts_params.y);
    if (gid.x >= ow || gid.y >= oh) { return; }

    let out_wf = ts_params.x;
    let out_hf = ts_params.y;
    let src_wf = max(ts_params.z, 1.0);
    let src_hf = max(ts_params.w, 1.0);
    let fit = u32(ts_extra.x + 0.5);

    let px = f32(gid.x) + 0.5;
    let py = f32(gid.y) + 0.5;
    var uv: vec2<f32>;

    if (fit == 2u) {
        uv = vec2<f32>(px / out_wf, py / out_hf);
    } else if (fit == 3u) {
        let ox = (out_wf - src_wf) * 0.5;
        let oy = (out_hf - src_hf) * 0.5;
        uv = vec2<f32>((px - ox) / src_wf, (py - oy) / src_hf);
    } else {
        let sx = out_wf / src_wf;
        let sy = out_hf / src_hf;
        let scale = select(min(sx, sy), max(sx, sy), fit == 1u);
        let draw_w = src_wf * scale;
        let draw_h = src_hf * scale;
        let ox = (out_wf - draw_w) * 0.5;
        let oy = (out_hf - draw_h) * 0.5;
        uv = vec2<f32>((px - ox) / draw_w, (py - oy) / draw_h);
    }

    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        textureStore(ts_dst_out, coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    let c = textureSampleLevel(ts_src_tex, ts_sampler, uv, 0.0);
    textureStore(ts_dst_out, coord, clamp(c, vec4<f32>(0.0), vec4<f32>(1.0)));
}

// 6. Custom-WGSL compatibility bridge: straight rgba8unorm texture -> linear array<u32> storage buffer
@group(0) @binding(0) var br_t2b_src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> br_t2b_dst: array<u32>;
@group(0) @binding(2) var<uniform> br_t2b_params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn tex_to_buf(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(br_t2b_params.x);
    let h = u32(br_t2b_params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let c = textureLoad(br_t2b_src, vec2<i32>(i32(gid.x), i32(gid.y)), 0);
    br_t2b_dst[gid.y * w + gid.x] = pack_rgba(c);
}

// 7. Custom-WGSL compatibility bridge: linear array<u32> storage buffer -> straight rgba8unorm texture
@group(0) @binding(0) var<storage, read> br_b2t_src: array<u32>;
@group(0) @binding(1) var br_b2t_dst: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> br_b2t_params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn buf_to_straight_tex(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(br_b2t_params.x);
    let h = u32(br_b2t_params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let c = unpack_rgba(br_b2t_src[gid.y * w + gid.x]);
    textureStore(br_b2t_dst, vec2<i32>(i32(gid.x), i32(gid.y)), c);
}
