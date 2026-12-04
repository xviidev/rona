// 100% GPU-resident Texture mask operations (Alpha / Luminance / Inverted / Combine / Apply)
// + Analytic SDF Mask (`sdf_mask_combine`) for Rect, RoundedRect, Circle, Ellipse, and Polygon (3..16 verts)
// with zero Vello and zero Gaussian blur passes!
//
// `main` params: (w, h, op, mode_or_flags)
// op == 0: clear dst_tex to mode_or_flags (0.0 or 1.0)
// op == 1: combine src_tex (size sw x sh in extra.xy, hardware bilinear scaled) with cur_tex into dst_tex
//          flags in params.w: bit 0..2 = combine mode (0=Add, 1=Sub, 2=Intersect, 3=Exclude),
//                             bit 3 = is_luminance, bit 4 = is_inverted
// op == 2: apply src_tex (mask_accum) alpha onto cur_tex (target_tex) into dst_tex
@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var cur_tex: texture_2d<f32>;
@group(0) @binding(2) var src_tex: texture_2d<f32>;
@group(0) @binding(3) var src_sampler: sampler;
@group(0) @binding(4) var<uniform> params: vec4<f32>;
@group(0) @binding(5) var<uniform> extra: vec4<f32>;

fn combine_mask_alpha(cur: f32, m: f32, mode: u32) -> f32 {
    if (mode == 0u) { // Add (Porter-Duff SrcOver alpha)
        return clamp(cur + m * (1.0 - cur), 0.0, 1.0);
    } else if (mode == 1u) { // Subtract (DestOut)
        return clamp(cur * (1.0 - m), 0.0, 1.0);
    } else if (mode == 2u) { // Intersect (DestIn)
        return clamp(cur * m, 0.0, 1.0);
    } else if (mode == 3u) { // Exclude (Xor)
        return clamp(cur * (1.0 - m) + m * (1.0 - cur), 0.0, 1.0);
    }
    return clamp(cur, 0.0, 1.0);
}

fn sample_mask_src(gx: u32, gy: u32, w: u32, h: u32, sw: f32, sh: f32) -> vec4<f32> {
    let sw_u = u32(max(sw, 1.0));
    let sh_u = u32(max(sh, 1.0));
    if (sw_u == w && sh_u == h) {
        return textureLoad(src_tex, vec2<i32>(i32(gx), i32(gy)), 0);
    }
    let tex_dims_f = vec2<f32>(textureDimensions(src_tex, 0));
    let u = clamp(((f32(gx) + 0.5) / f32(w)) * sw, 0.5, max(sw - 0.5, 0.5)) / max(tex_dims_f.x, 1.0);
    let v = clamp(((f32(gy) + 0.5) / f32(h)) * sh, 0.5, max(sh - 0.5, 0.5)) / max(tex_dims_f.y, 1.0);
    return textureSampleLevel(src_tex, src_sampler, vec2<f32>(u, v), 0.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let op = u32(params.z + 0.5);

    if (op == 0u) {
        let init_a = clamp(params.w, 0.0, 1.0);
        textureStore(dst_tex, coord, vec4<f32>(1.0, 1.0, 1.0, init_a));
        return;
    }

    if (op == 1u) {
        let flags = u32(params.w + 0.5);
        let mode = flags & 7u;
        let is_lum = ((flags >> 3u) & 1u) == 1u;
        let is_inv = ((flags >> 4u) & 1u) == 1u;
        let sc = sample_mask_src(gid.x, gid.y, w, h, extra.x, extra.y);
        var m = sc.a;
        if (is_lum) {
            m = (0.2126 * sc.r + 0.7152 * sc.g + 0.0722 * sc.b) * sc.a;
        }
        if (is_inv) {
            m = 1.0 - m;
        }
        m = clamp(m, 0.0, 1.0);
        let cur = textureLoad(cur_tex, coord, 0).a;
        let out_a = combine_mask_alpha(cur, m, mode);
        textureStore(dst_tex, coord, vec4<f32>(1.0, 1.0, 1.0, out_a));
        return;
    }

    if (op == 2u) {
        let tgt = textureLoad(cur_tex, coord, 0);
        let m = textureLoad(src_tex, coord, 0).a;
        textureStore(dst_tex, coord, vec4<f32>(tgt.rgb, clamp(tgt.a * m, 0.0, 1.0)));
        return;
    }
}

// ============================================================================
// Analytic SDF Mask Combine (zero Vello, zero Gaussian blur pass)
// ============================================================================
struct SdfMaskUniform {
    dims_flags: vec4<f32>, // (w, h, shape_kind, packed_flags)
    inv_row0: vec4<f32>,   // (inv_a, inv_c, inv_e, feather_px)
    inv_row1: vec4<f32>,   // (inv_b, inv_d, inv_f, opacity)
    shape_a: vec4<f32>,    // Rect:(hw,hh,cx,cy) | Circle:(r,0,0,0) | Ellipse:(rx,ry,0,0)
    shape_b: vec4<f32>,    // Rect corner radii (tl, tr, br, bl)
    verts: array<vec4<f32>, 8>, // Up to 16 polygon vertices packed 2 per vec4
};

@group(0) @binding(6) var<uniform> sdf_u: SdfMaskUniform;

fn get_poly_vert(i: u32) -> vec2<f32> {
    let packed = sdf_u.verts[i >> 1u];
    if ((i & 1u) == 0u) {
        return packed.xy;
    }
    return packed.zw;
}

fn sdf_rounded_rect(p: vec2<f32>, b: vec2<f32>, radii: vec4<f32>) -> f32 {
    var r = select(radii.x, radii.y, p.x >= 0.0);
    if (p.y >= 0.0) {
        r = select(radii.w, radii.z, p.x >= 0.0);
    }
    r = clamp(r, 0.0, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

fn sdf_ellipse(p: vec2<f32>, rx_in: f32, ry_in: f32) -> f32 {
    let rx = max(rx_in, 1e-4);
    let ry = max(ry_in, 1e-4);
    let q = p / vec2<f32>(rx, ry);
    let k0 = length(q);
    if (k0 <= 1e-5) {
        return -min(rx, ry);
    }
    let k1 = length(p / vec2<f32>(rx * rx, ry * ry));
    return k0 * (k0 - 1.0) / max(k1, 1e-6);
}

fn sdf_polygon(p: vec2<f32>, n: u32) -> f32 {
    if (n < 3u) {
        return 1e6;
    }
    let v0 = get_poly_vert(0u);
    var d2 = dot(p - v0, p - v0);
    var s = 1.0;
    for (var i = 0u; i < n; i = i + 1u) {
        let vi = get_poly_vert(i);
        let prev_i = select(i - 1u, n - 1u, i == 0u);
        let vj = get_poly_vert(prev_i);
        let e = vj - vi;
        let wv = p - vi;
        let b = wv - e * clamp(dot(wv, e) / max(dot(e, e), 1e-8), 0.0, 1.0);
        d2 = min(d2, dot(b, b));
        let c0 = p.y >= vi.y;
        let c1 = p.y < vj.y;
        let c2 = e.x * wv.y > e.y * wv.x;
        if ((c0 && c1 && c2) || (!c0 && !c1 && !c2)) {
            s = -s;
        }
    }
    return s * sqrt(d2);
}

@compute @workgroup_size(8, 8, 1)
fn sdf_mask_combine(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sdf_u.dims_flags.x);
    let h = u32(sdf_u.dims_flags.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));

    let shape_kind = u32(sdf_u.dims_flags.z + 0.5);
    let packed_flags = u32(sdf_u.dims_flags.w + 0.5);
    let mode = packed_flags & 7u;
    let is_inv = ((packed_flags >> 4u) & 1u) == 1u;
    let vert_count = (packed_flags >> 8u) & 31u;

    let px = f32(gid.x) + 0.5;
    let py = f32(gid.y) + 0.5;
    let lx = sdf_u.inv_row0.x * px + sdf_u.inv_row0.y * py + sdf_u.inv_row0.z;
    let ly = sdf_u.inv_row1.x * px + sdf_u.inv_row1.y * py + sdf_u.inv_row1.z;
    let p = vec2<f32>(lx, ly);

    var d = 1e6;
    if (shape_kind == 0u) {
        d = sdf_rounded_rect(p - sdf_u.shape_a.zw, sdf_u.shape_a.xy, sdf_u.shape_b);
    } else if (shape_kind == 1u) {
        d = length(p) - max(sdf_u.shape_a.x, 0.0);
    } else if (shape_kind == 2u) {
        d = sdf_ellipse(p, sdf_u.shape_a.x, sdf_u.shape_a.y);
    } else if (shape_kind == 3u) {
        d = sdf_polygon(p, min(vert_count, 16u));
    }

    let sx = length(vec2<f32>(sdf_u.inv_row0.x, sdf_u.inv_row1.x));
    let sy = length(vec2<f32>(sdf_u.inv_row0.y, sdf_u.inv_row1.y));
    let px_scale = max(0.5 * (sx + sy), 1e-4);
    let d_px = d / px_scale;

    let feather_px = max(sdf_u.inv_row0.w, 0.0);
    var cov = 0.0;
    if (feather_px > 0.5) {
        cov = smoothstep(feather_px, -feather_px, d_px);
    } else {
        cov = clamp(0.5 - d_px, 0.0, 1.0);
    }

    var m = clamp(cov * clamp(sdf_u.inv_row1.w, 0.0, 1.0), 0.0, 1.0);
    if (is_inv) {
        m = 1.0 - m;
    }

    let cur = textureLoad(cur_tex, coord, 0).a;
    let out_a = combine_mask_alpha(cur, m, mode);
    textureStore(dst_tex, coord, vec4<f32>(1.0, 1.0, 1.0, out_a));
}
