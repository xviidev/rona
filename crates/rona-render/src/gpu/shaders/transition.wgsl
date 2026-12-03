@group(0) @binding(0) var<storage, read_write> out_pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read> buf_b: array<u32>;
@group(0) @binding(4) var<storage, read> buf_a: array<u32>;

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

fn mix_straight_rgba(a: vec4<f32>, b: vec4<f32>, t: f32) -> vec4<f32> {
    let pa = vec4<f32>(a.rgb * a.a, a.a);
    let pb = vec4<f32>(b.rgb * b.a, b.a);
    let pm = mix(pa, pb, t);
    let out_a = clamp(pm.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (out_a >= 0.999) {
        rgb = pm.rgb;
    } else if (out_a > 0.002) {
        rgb = clamp(pm.rgb / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec4<f32>(rgb, out_a);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let kind = u32(params.z + 0.5);
    let p = clamp(params.w, 0.0, 1.0);
    let dir_deg = extra[0].x;
    var res = vec4<f32>(0.0);

    if (kind == 0u) {
        let a_px = unpack_rgba(buf_a[idx]);
        let b_px = unpack_rgba(buf_b[idx]);
        res = mix_straight_rgba(a_px, b_px, p);
    } else if (kind == 1u || kind == 2u) {
        let target_val = select(0.0, 1.0, kind == 2u);
        let dip_col = vec4<f32>(vec3<f32>(target_val), 1.0);
        if (p < 0.5) {
            let a_px = unpack_rgba(buf_a[idx]);
            res = mix_straight_rgba(dip_col, a_px, clamp(1.0 - p * 2.0, 0.0, 1.0));
        } else {
            let b_px = unpack_rgba(buf_b[idx]);
            res = mix_straight_rgba(dip_col, b_px, clamp((p - 0.5) * 2.0, 0.0, 1.0));
        }
    } else if (kind == 3u) {
        let rad = radians(dir_deg);
        let cd = cos(rad);
        let sd = sin(rad);
        let nx = f32(gid.x) / max(f32(w), 1.0) - 0.5;
        let ny = f32(gid.y) / max(f32(h), 1.0) - 0.5;
        let max_proj = max(abs(cd) + abs(sd), 1e-4);
        let proj = (nx * cd + ny * sd) / max_proj + 0.5;
        if (proj <= p) {
            res = unpack_rgba(buf_b[idx]);
        } else {
            res = unpack_rgba(buf_a[idx]);
        }
    } else if (kind == 4u || kind == 5u) {
        let rad = radians(dir_deg);
        let dx = cos(rad);
        let dy = sin(rad);
        let shift_bx = i32(round(-f32(w) * (1.0 - p) * dx));
        let shift_by = i32(round(-f32(h) * (1.0 - p) * dy));
        let shift_ax = select(0, i32(round(f32(w) * p * dx)), kind == 5u);
        let shift_ay = select(0, i32(round(f32(h) * p * dy)), kind == 5u);
        let bx = i32(gid.x) - shift_bx;
        let by = i32(gid.y) - shift_by;
        let ax = i32(gid.x) - shift_ax;
        let ay = i32(gid.y) - shift_ay;
        if (bx >= 0 && bx < i32(w) && by >= 0 && by < i32(h)) {
            res = unpack_rgba(buf_b[u32(by) * w + u32(bx)]);
        } else if (ax >= 0 && ax < i32(w) && ay >= 0 && ay < i32(h)) {
            res = unpack_rgba(buf_a[u32(ay) * w + u32(ax)]);
        } else {
            res = vec4<f32>(0.0);
        }
    } else if (kind == 6u || kind == 7u) {
        let scale_a = select(1.0 - 0.35 * p, 1.0 + 0.35 * p, kind == 6u);
        let scale_b = select(1.35 - 0.35 * p, 0.65 + 0.35 * p, kind == 6u);
        let cx = f32(w) * 0.5;
        let cy = f32(h) * 0.5;
        let ax = i32(round((f32(gid.x) - cx) / max(scale_a, 0.05) + cx));
        let ay = i32(round((f32(gid.y) - cy) / max(scale_a, 0.05) + cy));
        let bx = i32(round((f32(gid.x) - cx) / max(scale_b, 0.05) + cx));
        let by = i32(round((f32(gid.y) - cy) / max(scale_b, 0.05) + cy));
        var ca = vec4<f32>(0.0);
        var cb = vec4<f32>(0.0);
        if (ax >= 0 && ax < i32(w) && ay >= 0 && ay < i32(h)) {
            ca = unpack_rgba(buf_a[u32(ay) * w + u32(ax)]);
        }
        if (bx >= 0 && bx < i32(w) && by >= 0 && by < i32(h)) {
            cb = unpack_rgba(buf_b[u32(by) * w + u32(bx)]);
        }
        res = mix_straight_rgba(ca, cb, p);
    } else if (kind == 8u) {
        let a_px = unpack_rgba(buf_a[idx]);
        let jitter = i32(round(sin(p * 28.0) * 18.0 * (1.0 - p)));
        let row_j = select(-jitter, jitter, ((gid.y / 12u) % 2u) == 0u);
        let sx = u32(clamp(i32(gid.x) + row_j, 0, i32(w) - 1));
        res = mix_straight_rgba(a_px, unpack_rgba(buf_b[gid.y * w + sx]), p);
    } else {
        let a_px = unpack_rgba(buf_a[idx]);
        let b_px = unpack_rgba(buf_b[idx]);
        res = mix_straight_rgba(a_px, b_px, p);
    }
    out_pixels[idx] = pack_rgba(res);
}
