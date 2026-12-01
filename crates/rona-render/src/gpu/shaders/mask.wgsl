// 100% GPU-resident mask operations in VRAM (Alpha / Luminance / Inverted / Combine / Apply)
// params: (w, h, op, mode_or_flags)
// op == 0: clear mask_accum to mode_or_flags (0.0 or 1.0)
// op == 1: combine src_mask (in pixel_buf, size sw x sh in extra[0].xy) into mask_accum (w x h)
//          flags in params.w: bit 0..2 = combine mode (0=Add, 1=Sub, 2=Intersect, 3=Exclude),
//                             bit 3 = is_luminance, bit 4 = is_inverted
// op == 2: apply mask_accum alpha onto target_px (modulates target_px.a *= mask_accum.a)
@group(0) @binding(0) var<storage, read_write> dst_buf: array<u32>;
@group(0) @binding(1) var<storage, read> src_buf: array<u32>;
@group(0) @binding(2) var<uniform> params: vec4<f32>;
@group(0) @binding(3) var<uniform> extra: vec4<f32>;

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

fn sample_bilinear(gx: u32, gy: u32, w: u32, h: u32, sw: f32, sh: f32) -> vec4<f32> {
    let sw_u = u32(max(sw, 1.0));
    let sh_u = u32(max(sh, 1.0));
    if (sw_u == w && sh_u == h) {
        return unpack_rgba(src_buf[gy * w + gx]);
    }
    let u = ((f32(gx) + 0.5) / f32(w)) * sw - 0.5;
    let v = ((f32(gy) + 0.5) / f32(h)) * sh - 0.5;
    let x0 = u32(clamp(floor(u), 0.0, sw - 1.0));
    let y0 = u32(clamp(floor(v), 0.0, sh - 1.0));
    let x1 = min(x0 + 1u, sw_u - 1u);
    let y1 = min(y0 + 1u, sh_u - 1u);
    let fx = clamp(u - floor(u), 0.0, 1.0);
    let fy = clamp(v - floor(v), 0.0, 1.0);
    let c00 = unpack_rgba(src_buf[y0 * sw_u + x0]);
    let c10 = unpack_rgba(src_buf[y0 * sw_u + x1]);
    let c01 = unpack_rgba(src_buf[y1 * sw_u + x0]);
    let c11 = unpack_rgba(src_buf[y1 * sw_u + x1]);
    return mix(mix(c00, c10, fx), mix(c01, c11, fx), fy);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let op = u32(params.z + 0.5);

    if (op == 0u) {
        let init_a = clamp(params.w, 0.0, 1.0);
        dst_buf[idx] = pack_rgba(vec4<f32>(1.0, 1.0, 1.0, init_a));
        return;
    }

    if (op == 1u) {
        let flags = u32(params.w + 0.5);
        let mode = flags & 7u;
        let is_lum = ((flags >> 3u) & 1u) == 1u;
        let is_inv = ((flags >> 4u) & 1u) == 1u;
        let sc = sample_bilinear(gid.x, gid.y, w, h, extra.x, extra.y);
        var m = sc.a;
        if (is_lum) {
            m = (0.2126 * sc.r + 0.7152 * sc.g + 0.0722 * sc.b) * sc.a;
        }
        if (is_inv) {
            m = 1.0 - m;
        }
        m = clamp(m, 0.0, 1.0);
        let cur = unpack_rgba(dst_buf[idx]).a;
        var out_a = cur;
        if (mode == 0u) { // Add (Porter-Duff SrcOver alpha)
            out_a = cur + m * (1.0 - cur);
        } else if (mode == 1u) { // Subtract (DestOut)
            out_a = cur * (1.0 - m);
        } else if (mode == 2u) { // Intersect (DestIn)
            out_a = cur * m;
        } else if (mode == 3u) { // Exclude (Xor)
            out_a = cur * (1.0 - m) + m * (1.0 - cur);
        }
        dst_buf[idx] = pack_rgba(vec4<f32>(1.0, 1.0, 1.0, clamp(out_a, 0.0, 1.0)));
        return;
    }

    if (op == 2u) {
        let tgt = unpack_rgba(dst_buf[idx]);
        let m = unpack_rgba(src_buf[idx]).a;
        dst_buf[idx] = pack_rgba(vec4<f32>(tgt.rgb, tgt.a * m));
        return;
    }
}
