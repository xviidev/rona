@group(0) @binding(0) var<storage, read_write> px_u32: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read_write> src_f32: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> dst_f32: array<vec4<f32>>;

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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let op = u32(params.z + 0.5);

    if (op == 0u) {
        let c = unpack_rgba(px_u32[idx]);
        dst_f32[idx] = vec4<f32>(c.rgb * c.a, c.a);
    } else if (op == 1u || op == 2u) {
        let sigma = max(params.w, 0.35);
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 64.0));
        let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
        let g_step2 = exp(-2.0 * inv_2sigma2);
        var g_step = exp(-inv_2sigma2);
        var wg = 1.0;
        var sum = src_f32[idx];
        var w_sum = 1.0;
        let gx = i32(gid.x);
        let gy = i32(gid.y);
        let max_x = i32(w) - 1;
        let max_y = i32(h) - 1;
        let row_off = gid.y * w;
        for (var d = 1; d <= r; d = d + 1) {
            wg = wg * g_step;
            g_step = g_step * g_step2;
            if (op == 1u) {
                let sx_pos = clamp(gx + d, 0, max_x);
                let sx_neg = clamp(gx - d, 0, max_x);
                sum = sum + (src_f32[row_off + u32(sx_pos)] + src_f32[row_off + u32(sx_neg)]) * wg;
            } else {
                let sy_pos = clamp(gy + d, 0, max_y);
                let sy_neg = clamp(gy - d, 0, max_y);
                sum = sum + (src_f32[u32(sy_pos) * w + gid.x] + src_f32[u32(sy_neg) * w + gid.x]) * wg;
            }
            w_sum = w_sum + wg * 2.0;
        }
        dst_f32[idx] = sum / max(w_sum, 1e-6);
    } else if (op == 3u) {
        let p = src_f32[idx];
        let a = clamp(p.a, 0.0, 1.0);
        var rgb = vec3<f32>(0.0);
        if (a >= 0.999) {
            rgb = p.rgb;
        } else if (a > 0.002) {
            rgb = clamp(p.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        px_u32[idx] = pack_rgba(vec4<f32>(rgb, a));
    } else if (op == 4u) {
        let orig = unpack_rgba(px_u32[idx]);
        let halo = src_f32[idx];
        let glow_rgb = extra[0].rgb;
        let intensity = clamp(params.w, 0.0, 2.0);
        let halo_a = clamp(halo.a, 0.0, 1.0);
        let glow_a = clamp(halo_a * min(intensity, 1.0), 0.0, 1.0);
        let out_a = clamp(orig.a + glow_a * (1.0 - orig.a), 0.0, 1.0);
        let out_pre = orig.rgb * orig.a + glow_rgb * (halo_a * intensity);
        var out_rgb = vec3<f32>(0.0);
        if (out_a >= 0.999) {
            out_rgb = clamp(out_pre, vec3<f32>(0.0), vec3<f32>(1.0));
        } else if (out_a > 0.002) {
            out_rgb = clamp(out_pre / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        px_u32[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
    } else if (op == 5u) {
        let dist = max(params.w, 1.0);
        let ang = extra[0].x;
        let dx = cos(ang);
        let dy = sin(ang);
        let steps = i32(clamp(round(dist), 2.0, 32.0));
        var sum = vec4<f32>(0.0);
        var w_sum = 0.0;
        let half_s = f32(steps - 1) * 0.5;
        for (var i = 0; i < steps; i = i + 1) {
            let t = (f32(i) - half_s) / max(half_s, 1.0);
            let wg = 1.0 - abs(t) * 0.5;
            let sx = clamp(i32(round(f32(gid.x) + dx * t * dist * 0.5)), 0, i32(w) - 1);
            let sy = clamp(i32(round(f32(gid.y) + dy * t * dist * 0.5)), 0, i32(h) - 1);
            sum = sum + src_f32[u32(sy) * w + u32(sx)] * wg;
            w_sum = w_sum + wg;
        }
        dst_f32[idx] = sum / max(w_sum, 1e-6);
    } else if (op == 6u) {
        let c = unpack_rgba(px_u32[idx]);
        let lum = (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) * c.a;
        px_u32[idx] = pack_rgba(vec4<f32>(1.0, 1.0, 1.0, clamp(lum, 0.0, 1.0)));
    } else if (op == 7u) {
        let sigma = max(params.w, 0.35);
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 64.0));
        let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
        let g_step2 = exp(-2.0 * inv_2sigma2);
        var g_step = exp(-inv_2sigma2);
        var wg = 1.0;
        let c0 = unpack_rgba(px_u32[idx]);
        var sum = vec4<f32>(c0.rgb * c0.a, c0.a);
        var w_sum = 1.0;
        let gx = i32(gid.x);
        let max_x = i32(w) - 1;
        let row_off = gid.y * w;
        for (var d = 1; d <= r; d = d + 1) {
            wg = wg * g_step;
            g_step = g_step * g_step2;
            let cp = unpack_rgba(px_u32[row_off + u32(clamp(gx + d, 0, max_x))]);
            let cn = unpack_rgba(px_u32[row_off + u32(clamp(gx - d, 0, max_x))]);
            sum = sum + (vec4<f32>(cp.rgb * cp.a, cp.a) + vec4<f32>(cn.rgb * cn.a, cn.a)) * wg;
            w_sum = w_sum + wg * 2.0;
        }
        dst_f32[idx] = sum / max(w_sum, 1e-6);
    } else if (op == 8u || op == 9u) {
        let sigma = max(select(params.w, extra[0].w, op == 9u), 0.35);
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 64.0));
        let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
        let g_step2 = exp(-2.0 * inv_2sigma2);
        var g_step = exp(-inv_2sigma2);
        var wg = 1.0;
        var sum = src_f32[idx];
        var w_sum = 1.0;
        let gy = i32(gid.y);
        let max_y = i32(h) - 1;
        for (var d = 1; d <= r; d = d + 1) {
            wg = wg * g_step;
            g_step = g_step * g_step2;
            let sy_pos = clamp(gy + d, 0, max_y);
            let sy_neg = clamp(gy - d, 0, max_y);
            sum = sum + (src_f32[u32(sy_pos) * w + gid.x] + src_f32[u32(sy_neg) * w + gid.x]) * wg;
            w_sum = w_sum + wg * 2.0;
        }
        let p = sum / max(w_sum, 1e-6);
        if (op == 8u) {
            let a = clamp(p.a, 0.0, 1.0);
            var rgb = vec3<f32>(0.0);
            if (a >= 0.999) {
                rgb = p.rgb;
            } else if (a > 0.002) {
                rgb = clamp(p.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
            }
            px_u32[idx] = pack_rgba(vec4<f32>(rgb, a));
        } else {
            let orig = unpack_rgba(px_u32[idx]);
            let glow_rgb = extra[0].rgb;
            let intensity = clamp(params.w, 0.0, 2.0);
            let halo_a = clamp(p.a, 0.0, 1.0);
            let glow_a = clamp(halo_a * min(intensity, 1.0), 0.0, 1.0);
            let out_a = clamp(orig.a + glow_a * (1.0 - orig.a), 0.0, 1.0);
            let out_pre = orig.rgb * orig.a + glow_rgb * (halo_a * intensity);
            var out_rgb = vec3<f32>(0.0);
            if (out_a >= 0.999) {
                out_rgb = clamp(out_pre, vec3<f32>(0.0), vec3<f32>(1.0));
            } else if (out_a > 0.002) {
                out_rgb = clamp(out_pre / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
            }
            px_u32[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
        }
    } else if (op == 10u) {
        let dist = max(params.w, 1.0);
        let ang = extra[0].x;
        let dx = cos(ang);
        let dy = sin(ang);
        let steps = i32(clamp(round(dist), 2.0, 32.0));
        var sum = vec4<f32>(0.0);
        var w_sum = 0.0;
        let half_s = f32(steps - 1) * 0.5;
        for (var i = 0; i < steps; i = i + 1) {
            let t = (f32(i) - half_s) / max(half_s, 1.0);
            let wg = 1.0 - abs(t) * 0.5;
            let sx = clamp(i32(round(f32(gid.x) + dx * t * dist * 0.5)), 0, i32(w) - 1);
            let sy = clamp(i32(round(f32(gid.y) + dy * t * dist * 0.5)), 0, i32(h) - 1);
            let c = unpack_rgba(px_u32[u32(sy) * w + u32(sx)]);
            sum = sum + vec4<f32>(c.rgb * c.a, c.a) * wg;
            w_sum = w_sum + wg;
        }
        dst_f32[idx] = sum / max(w_sum, 1e-6);
    }
}
