// RGBA8 <-> NV12 (BT.709 / BT.601) GPU conversion shaders
@group(0) @binding(0) var<storage, read> px_u32: array<u32>;
@group(0) @binding(1) var<storage, read_write> nv12_u32: array<u32>;
@group(0) @binding(2) var<uniform> params: vec4<f32>;

fn unpack_rgb(p: u32) -> vec3<f32> {
    return vec3<f32>(
        f32(p & 255u) / 255.0,
        f32((p >> 8u) & 255u) / 255.0,
        f32((p >> 16u) & 255u) / 255.0,
    );
}

fn rgb_to_y(rgb: vec3<f32>, bt709: bool) -> u32 {
    let luma = select(
        0.2990 * rgb.r + 0.5870 * rgb.g + 0.1140 * rgb.b,
        0.2126 * rgb.r + 0.7152 * rgb.g + 0.0722 * rgb.b,
        bt709,
    );
    return u32(clamp(round(16.0 + 219.0 * luma), 16.0, 235.0));
}

fn rgb_to_uv(rgb: vec3<f32>, bt709: bool) -> vec2<u32> {
    let u_f = select(
        -0.168736 * rgb.r - 0.331264 * rgb.g + 0.500000 * rgb.b,
        -0.114572 * rgb.r - 0.385428 * rgb.g + 0.500000 * rgb.b,
        bt709,
    );
    let v_f = select(
        0.500000 * rgb.r - 0.418688 * rgb.g - 0.081312 * rgb.b,
        0.500000 * rgb.r - 0.454153 * rgb.g - 0.045847 * rgb.b,
        bt709,
    );
    let u8_val = u32(clamp(round(128.0 + 224.0 * u_f), 16.0, 240.0));
    let v8_val = u32(clamp(round(128.0 + 224.0 * v_f), 16.0, 240.0));
    return vec2<u32>(u8_val, v8_val);
}

@compute @workgroup_size(8, 8, 1)
fn rgba_to_nv12(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    let bt709 = params.z > 0.5;
    let is_uv = params.w > 0.5;
    let w4 = w >> 2u;

    if (!is_uv) {
        if (gid.x >= w4 || gid.y >= h) { return; }
        let x0 = gid.x << 2u;
        let row = gid.y * w;
        let y0 = rgb_to_y(unpack_rgb(px_u32[row + x0]), bt709);
        let y1 = rgb_to_y(unpack_rgb(px_u32[row + x0 + 1u]), bt709);
        let y2 = rgb_to_y(unpack_rgb(px_u32[row + x0 + 2u]), bt709);
        let y3 = rgb_to_y(unpack_rgb(px_u32[row + x0 + 3u]), bt709);
        nv12_u32[gid.y * w4 + gid.x] = y0 | (y1 << 8u) | (y2 << 16u) | (y3 << 24u);
    } else {
        let h2 = h >> 1u;
        if (gid.x >= w4 || gid.y >= h2) { return; }
        let x0 = gid.x << 2u;
        let y_top = gid.y << 1u;
        let r0 = y_top * w;
        let r1 = (y_top + 1u) * w;

        let avg0 = (
            unpack_rgb(px_u32[r0 + x0])
            + unpack_rgb(px_u32[r0 + x0 + 1u])
            + unpack_rgb(px_u32[r1 + x0])
            + unpack_rgb(px_u32[r1 + x0 + 1u])
        ) * 0.25;
        let avg1 = (
            unpack_rgb(px_u32[r0 + x0 + 2u])
            + unpack_rgb(px_u32[r0 + x0 + 3u])
            + unpack_rgb(px_u32[r1 + x0 + 2u])
            + unpack_rgb(px_u32[r1 + x0 + 3u])
        ) * 0.25;

        let uv0 = rgb_to_uv(avg0, bt709);
        let uv1 = rgb_to_uv(avg1, bt709);
        let y_words = h * w4;
        nv12_u32[y_words + gid.y * w4 + gid.x] =
            uv0.x | (uv0.y << 8u) | (uv1.x << 16u) | (uv1.y << 24u);
    }
}

fn read_u8(byte_idx: u32) -> u32 {
    let word = px_u32[byte_idx >> 2u];
    return (word >> ((byte_idx & 3u) * 8u)) & 255u;
}

@compute @workgroup_size(8, 8, 1)
fn nv12_to_rgba(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let y_raw = f32(read_u8(gid.y * w + gid.x));
    let uv_base = w * h + (gid.y >> 1u) * w + (gid.x & ~1u);
    let u_raw = f32(read_u8(uv_base));
    let v_raw = f32(read_u8(uv_base + 1u));

    let tv_range = params.w > 0.5;
    let y = select(y_raw / 255.0, (y_raw - 16.0) / 219.0, tv_range);
    let u = (u_raw - 128.0) / select(255.0, 224.0, tv_range);
    let v = (v_raw - 128.0) / select(255.0, 224.0, tv_range);

    let bt709 = params.z > 0.5;
    var rgb: vec3<f32>;
    if (bt709) {
        rgb = vec3<f32>(
            y + 1.5748 * v,
            y - 0.187324 * u - 0.468124 * v,
            y + 1.8556 * u,
        );
    } else {
        rgb = vec3<f32>(
            y + 1.402 * v,
            y - 0.344136 * u - 0.714136 * v,
            y + 1.772 * u,
        );
    }
    let cl = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let r = u32(round(cl.r * 255.0));
    let g = u32(round(cl.g * 255.0));
    let b = u32(round(cl.b * 255.0));
    nv12_u32[gid.y * w + gid.x] = r | (g << 8u) | (b << 16u) | (255u << 24u);
}
