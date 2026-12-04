@group(0) @binding(0) var src_rgba_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_f32_tex: texture_2d<f32>;
@group(0) @binding(4) var dst_f32_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var dst_rgba_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(6) var blur_sampler: sampler;

fn ign_dither(coord: vec2<u32>) -> f32 {
    // Interleaved Gradient Noise in [-0.45/255, +0.45/255] to eliminate 8-bit shadow banding
    let n = fract(52.9829189 * fract(dot(vec2<f32>(coord), vec2<f32>(0.06711056, 0.00583715))));
    return (n - 0.5) * (0.9 / 255.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let op = u32(params.z + 0.5);

    if (op == 0u) {
        let c = textureLoad(src_rgba_tex, coord, 0);
        textureStore(dst_f32_tex, coord, vec4<f32>(c.rgb * c.a, c.a));
    } else if (op == 1u || op == 2u) {
        let sigma = max(params.w, 0.35);
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 64.0));
        let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
        let g_step2 = exp(-2.0 * inv_2sigma2);
        var g_step = exp(-inv_2sigma2);
        var wg = 1.0;
        var sum = textureLoad(src_f32_tex, coord, 0);
        var w_sum = 1.0;
        let gx = i32(gid.x);
        let gy = i32(gid.y);
        let max_x = i32(w) - 1;
        let max_y = i32(h) - 1;
        for (var d = 1; d <= r; d = d + 1) {
            wg = wg * g_step;
            g_step = g_step * g_step2;
            if (op == 1u) {
                let sx_pos = clamp(gx + d, 0, max_x);
                let sx_neg = clamp(gx - d, 0, max_x);
                let sp = textureLoad(src_f32_tex, vec2<i32>(sx_pos, gy), 0);
                let sn = textureLoad(src_f32_tex, vec2<i32>(sx_neg, gy), 0);
                sum = sum + (sp + sn) * wg;
            } else {
                let sy_pos = clamp(gy + d, 0, max_y);
                let sy_neg = clamp(gy - d, 0, max_y);
                let sp = textureLoad(src_f32_tex, vec2<i32>(gx, sy_pos), 0);
                let sn = textureLoad(src_f32_tex, vec2<i32>(gx, sy_neg), 0);
                sum = sum + (sp + sn) * wg;
            }
            w_sum = w_sum + wg * 2.0;
        }
        textureStore(dst_f32_tex, coord, sum / max(w_sum, 1e-6));
    } else if (op == 3u) {
        let p = textureLoad(src_f32_tex, coord, 0);
        let a = clamp(p.a, 0.0, 1.0);
        var rgb = vec3<f32>(0.0);
        if (a >= 0.999) {
            rgb = clamp(p.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        } else if (a > 0.002) {
            rgb = clamp(p.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
        }
        textureStore(dst_rgba_tex, coord, vec4<f32>(rgb, a));
    } else if (op == 4u) {
        let orig = textureLoad(src_rgba_tex, coord, 0);
        let halo = textureLoad(src_f32_tex, coord, 0);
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
        textureStore(dst_rgba_tex, coord, vec4<f32>(out_rgb, out_a));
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
            sum = sum + textureLoad(src_f32_tex, vec2<i32>(sx, sy), 0) * wg;
            w_sum = w_sum + wg;
        }
        textureStore(dst_f32_tex, coord, sum / max(w_sum, 1e-6));
    } else if (op == 6u) {
        let c = textureLoad(src_rgba_tex, coord, 0);
        let lum = (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) * c.a;
        textureStore(dst_rgba_tex, coord, vec4<f32>(1.0, 1.0, 1.0, clamp(lum, 0.0, 1.0)));
    } else if (op == 7u) {
        let sigma = max(params.w, 0.35);
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 64.0));
        let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
        let g_step2 = exp(-2.0 * inv_2sigma2);
        var g_step = exp(-inv_2sigma2);
        var wg = 1.0;
        let c0 = textureLoad(src_rgba_tex, coord, 0);
        var sum = vec4<f32>(c0.rgb * c0.a, c0.a);
        var w_sum = 1.0;
        let gx = i32(gid.x);
        let gy = i32(gid.y);
        let max_x = i32(w) - 1;
        for (var d = 1; d <= r; d = d + 1) {
            wg = wg * g_step;
            g_step = g_step * g_step2;
            let cp = textureLoad(src_rgba_tex, vec2<i32>(clamp(gx + d, 0, max_x), gy), 0);
            let cn = textureLoad(src_rgba_tex, vec2<i32>(clamp(gx - d, 0, max_x), gy), 0);
            sum = sum + (vec4<f32>(cp.rgb * cp.a, cp.a) + vec4<f32>(cn.rgb * cn.a, cn.a)) * wg;
            w_sum = w_sum + wg * 2.0;
        }
        textureStore(dst_f32_tex, coord, sum / max(w_sum, 1e-6));
    } else if (op == 8u || op == 9u) {
        // Hardware-bilinear paired Gaussian taps on premultiplied Rgba16Float (2x fewer texture reads!)
        let sigma = max(select(params.w, extra[0].w, op == 9u), 0.35);
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 64.0));
        let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
        let g_step2 = exp(-2.0 * inv_2sigma2);
        var g_step = exp(-inv_2sigma2);
        var wg = 1.0;
        var sum = textureLoad(src_f32_tex, coord, 0);
        var w_sum = 1.0;
        let tex_dims_f = vec2<f32>(textureDimensions(src_f32_tex, 0));
        let inv_tw = 1.0 / max(tex_dims_f.x, 1.0);
        let inv_th = 1.0 / max(tex_dims_f.y, 1.0);
        let u_x = (f32(gid.x) + 0.5) * inv_tw;
        let cy = f32(gid.y) + 0.5;
        let max_y_f = max(f32(h) - 0.5, 0.5);
        var d = 1;
        loop {
            if (d > r) { break; }
            wg = wg * g_step;
            g_step = g_step * g_step2;
            let w1 = wg;
            if (d + 1 <= r) {
                wg = wg * g_step;
                g_step = g_step * g_step2;
                let w2 = wg;
                let w_pair = w1 + w2;
                let off = f32(d) + w2 / max(w_pair, 1e-6);
                let v_pos = clamp(cy + off, 0.5, max_y_f) * inv_th;
                let v_neg = clamp(cy - off, 0.5, max_y_f) * inv_th;
                let sp = textureSampleLevel(src_f32_tex, blur_sampler, vec2<f32>(u_x, v_pos), 0.0);
                let sn = textureSampleLevel(src_f32_tex, blur_sampler, vec2<f32>(u_x, v_neg), 0.0);
                sum = sum + (sp + sn) * w_pair;
                w_sum = w_sum + w_pair * 2.0;
                d = d + 2;
            } else {
                let v_pos = clamp(cy + f32(d), 0.5, max_y_f) * inv_th;
                let v_neg = clamp(cy - f32(d), 0.5, max_y_f) * inv_th;
                let sp = textureSampleLevel(src_f32_tex, blur_sampler, vec2<f32>(u_x, v_pos), 0.0);
                let sn = textureSampleLevel(src_f32_tex, blur_sampler, vec2<f32>(u_x, v_neg), 0.0);
                sum = sum + (sp + sn) * w1;
                w_sum = w_sum + w1 * 2.0;
                d = d + 1;
            }
        }
        let p = sum / max(w_sum, 1e-6);
        if (op == 8u) {
            let raw_a = clamp(p.a, 0.0, 1.0);
            var rgb = vec3<f32>(0.0);
            var out_a = raw_a;
            if (raw_a >= 0.999) {
                rgb = clamp(p.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
            } else if (raw_a > 0.001) {
                let dither = ign_dither(gid.xy);
                rgb = clamp(p.rgb / raw_a + vec3<f32>(dither), vec3<f32>(0.0), vec3<f32>(1.0));
                out_a = clamp(raw_a + dither, 0.0, 1.0);
            }
            textureStore(dst_rgba_tex, coord, vec4<f32>(rgb, out_a));
        } else {
            let orig = textureLoad(src_rgba_tex, coord, 0);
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
            textureStore(dst_rgba_tex, coord, vec4<f32>(out_rgb, out_a));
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
            let c = textureLoad(src_rgba_tex, vec2<i32>(sx, sy), 0);
            sum = sum + vec4<f32>(c.rgb * c.a, c.a) * wg;
            w_sum = w_sum + wg;
        }
        textureStore(dst_f32_tex, coord, sum / max(w_sum, 1e-6));
    } else if (op == 11u) {
        // Premultiplied box downsample from src_rgba_tex (sw x sh in extra[0].xy) -> dst_f32_tex (w x h)
        let sw = i32(max(extra[0].x, 1.0));
        let sh = i32(max(extra[0].y, 1.0));
        let ds = i32(clamp(round(extra[0].z), 2.0, 8.0));
        let step = select(1, 2, ds >= 8);
        let base_x = i32(gid.x) * ds;
        let base_y = i32(gid.y) * ds;
        var sum = vec4<f32>(0.0);
        var cnt = 0.0;
        for (var oy = 0; oy < ds; oy = oy + step) {
            let sy = clamp(base_y + oy, 0, sh - 1);
            for (var ox = 0; ox < ds; ox = ox + step) {
                let sx = clamp(base_x + ox, 0, sw - 1);
                let c = textureLoad(src_rgba_tex, vec2<i32>(sx, sy), 0);
                sum = sum + vec4<f32>(c.rgb * c.a, c.a);
                cnt = cnt + 1.0;
            }
        }
        textureStore(dst_f32_tex, coord, sum / max(cnt, 1.0));
    } else if (op == 12u) {
        // Hardware bilinear upsample from premultiplied Rgba16Float src_f32_tex (dw x dh in extra[0].xy)
        // -> un-premultiply + IGN dithering -> dst_rgba_tex (w x h)
        let tex_dims_f = vec2<f32>(textureDimensions(src_f32_tex, 0));
        let dw_f = max(extra[0].x, 1.0);
        let dh_f = max(extra[0].y, 1.0);
        let u = clamp(((f32(gid.x) + 0.5) / max(f32(w), 1.0)) * dw_f, 0.5, max(dw_f - 0.5, 0.5)) / max(tex_dims_f.x, 1.0);
        let v = clamp(((f32(gid.y) + 0.5) / max(f32(h), 1.0)) * dh_f, 0.5, max(dh_f - 0.5, 0.5)) / max(tex_dims_f.y, 1.0);
        let p = textureSampleLevel(src_f32_tex, blur_sampler, vec2<f32>(u, v), 0.0);
        let raw_a = clamp(p.a, 0.0, 1.0);
        var rgb = vec3<f32>(0.0);
        var out_a = raw_a;
        if (raw_a >= 0.999) {
            rgb = clamp(p.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        } else if (raw_a > 0.001) {
            let dither = ign_dither(gid.xy);
            rgb = clamp(p.rgb / raw_a + vec3<f32>(dither), vec3<f32>(0.0), vec3<f32>(1.0));
            out_a = clamp(raw_a + dither, 0.0, 1.0);
        }
        textureStore(dst_rgba_tex, coord, vec4<f32>(rgb, out_a));
    }
}
