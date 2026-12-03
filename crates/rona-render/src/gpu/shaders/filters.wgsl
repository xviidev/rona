@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read> src_copy: array<u32>;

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
    let kind = u32(params.z + 0.5);
    let v0 = params.w;
    var c = vec4<f32>(0.0);
    if (kind != 6u) {
        c = unpack_rgba(src_copy[idx]);
    }

    if (kind == 1u) { // Brightness
        c = vec4<f32>(c.rgb + vec3<f32>(v0), c.a);
    } else if (kind == 2u) { // Contrast
        c = vec4<f32>((c.rgb - vec3<f32>(0.5)) * v0 + vec3<f32>(0.5), c.a);
    } else if (kind == 3u) { // Saturation
        let l = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        c = vec4<f32>(mix(vec3<f32>(l), c.rgb, v0), c.a);
    } else if (kind == 4u) { // ColorTint
        let tint = extra[0].rgb;
        c = vec4<f32>(mix(c.rgb, tint, v0), c.a);
    } else if (kind == 5u) { // Vignette
        let nx = (f32(gid.x) / max(f32(w), 1.0)) * 2.0 - 1.0;
        let ny = (f32(gid.y) / max(f32(h), 1.0)) * 2.0 - 1.0;
        let dist = sqrt(nx * nx + ny * ny);
        let rad = clamp(extra[0].x, 0.1, 1.5);
        let vig = clamp(1.0 - max(dist / rad - 0.5, 0.0) * v0, 0.0, 1.0);
        c = vec4<f32>(c.rgb * vig, c.a);
    } else if (kind == 6u) { // Pixelate
        let bs = max(u32(round(v0)), 2u);
        let sx = (gid.x / bs) * bs;
        let sy = (gid.y / bs) * bs;
        c = unpack_rgba(src_copy[sy * w + sx]);
    } else if (kind == 7u) { // HueRotate
        let rad = radians(v0);
        let s = sin(rad);
        let co = cos(rad);
        let nr = c.r * (0.213 + 0.787 * co - 0.213 * s) + c.g * (0.715 - 0.715 * co - 0.715 * s) + c.b * (0.072 - 0.072 * co + 0.928 * s);
        let ng = c.r * (0.213 - 0.213 * co + 0.143 * s) + c.g * (0.715 + 0.285 * co + 0.140 * s) + c.b * (0.072 - 0.072 * co - 0.283 * s);
        let nb = c.r * (0.213 - 0.213 * co - 0.787 * s) + c.g * (0.715 - 0.715 * co + 0.715 * s) + c.b * (0.072 + 0.928 * co + 0.072 * s);
        c = vec4<f32>(nr, ng, nb, c.a);
    } else if (kind == 10u) { // Sharpen (alpha-weighted)
        let x0 = u32(max(i32(gid.x) - 1, 0));
        let x1 = min(gid.x + 1u, w - 1u);
        let y0 = u32(max(i32(gid.y) - 1, 0));
        let y1 = min(gid.y + 1u, h - 1u);
        let n0 = unpack_rgba(src_copy[y0 * w + gid.x]);
        let n1 = unpack_rgba(src_copy[y1 * w + gid.x]);
        let n2 = unpack_rgba(src_copy[gid.y * w + x0]);
        let n3 = unpack_rgba(src_copy[gid.y * w + x1]);
        let w_sum = n0.a + n1.a + n2.a + n3.a;
        if (w_sum > 0.002 && c.a > 0.002) {
            let avg = (n0.rgb * n0.a + n1.rgb * n1.a + n2.rgb * n2.a + n3.rgb * n3.a) / w_sum;
            c = vec4<f32>(c.rgb + (c.rgb - avg) * v0, c.a);
        }
    } else if (kind == 11u) { // ChromaticAberration
        let rad = radians(extra[0].x);
        let dx = i32(round(cos(rad) * v0));
        let dy = i32(round(sin(rad) * v0));
        let rx = u32(clamp(i32(gid.x) + dx, 0, i32(w) - 1));
        let ry = u32(clamp(i32(gid.y) + dy, 0, i32(h) - 1));
        let bx = u32(clamp(i32(gid.x) - dx, 0, i32(w) - 1));
        let by = u32(clamp(i32(gid.y) - dy, 0, i32(h) - 1));
        let sr = unpack_rgba(src_copy[ry * w + rx]);
        let sb = unpack_rgba(src_copy[by * w + bx]);
        let out_a = max(c.a, max(sr.a, sb.a));
        if (out_a > 0.002) {
            let pr = sr.r * sr.a;
            let pg = c.g * c.a;
            let pb = sb.b * sb.a;
            c = vec4<f32>(
                clamp(pr / out_a, 0.0, 1.0),
                clamp(pg / out_a, 0.0, 1.0),
                clamp(pb / out_a, 0.0, 1.0),
                out_a,
            );
        }
    } else if (kind == 12u) { // Noise
        let mono = extra[0].x > 0.5;
        let seed = u32(extra[0].y);
        var h0 = (gid.x * 374761393u) ^ (gid.y * 668265263u) ^ (seed * 2246822519u) ^ 0x9e3779b9u;
        h0 = (h0 ^ (h0 >> 13u)) * 1274126177u;
        let n0 = (f32(h0 & 255u) / 255.0 - 0.5) * v0;
        if (mono) {
            c = vec4<f32>(c.rgb + vec3<f32>(n0), c.a);
        } else {
            var h1 = h0 ^ 0x85ebca6bu;
            h1 = (h1 ^ (h1 >> 13u)) * 1274126177u;
            var h2 = h1 ^ 0xc2b2ae35u;
            h2 = (h2 ^ (h2 >> 13u)) * 1274126177u;
            let n1 = (f32(h1 & 255u) / 255.0 - 0.5) * v0;
            let n2 = (f32(h2 & 255u) / 255.0 - 0.5) * v0;
            c = vec4<f32>(c.rgb + vec3<f32>(n0, n1, n2), c.a);
        }
    } else if (kind == 14u) { // ColorAdjust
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
        c = vec4<f32>(rgb, c.a);
    }
    pixels[idx] = pack_rgba(c);
}
