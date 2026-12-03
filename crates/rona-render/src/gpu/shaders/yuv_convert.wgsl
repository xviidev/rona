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
    let w4 = w >> 2u;
    let h2 = h >> 1u;
    if (gid.x >= w4 || gid.y >= h2) { return; }

    let x0 = gid.x << 2u;
    let y_top = gid.y << 1u;
    let r0 = y_top * w;
    let r1 = (y_top + 1u) * w;

    let c00 = unpack_rgb(px_u32[r0 + x0]);
    let c01 = unpack_rgb(px_u32[r0 + x0 + 1u]);
    let c02 = unpack_rgb(px_u32[r0 + x0 + 2u]);
    let c03 = unpack_rgb(px_u32[r0 + x0 + 3u]);

    let c10 = unpack_rgb(px_u32[r1 + x0]);
    let c11 = unpack_rgb(px_u32[r1 + x0 + 1u]);
    let c12 = unpack_rgb(px_u32[r1 + x0 + 2u]);
    let c13 = unpack_rgb(px_u32[r1 + x0 + 3u]);

    let y00 = rgb_to_y(c00, bt709);
    let y01 = rgb_to_y(c01, bt709);
    let y02 = rgb_to_y(c02, bt709);
    let y03 = rgb_to_y(c03, bt709);
    nv12_u32[y_top * w4 + gid.x] = y00 | (y01 << 8u) | (y02 << 16u) | (y03 << 24u);

    let y10 = rgb_to_y(c10, bt709);
    let y11 = rgb_to_y(c11, bt709);
    let y12 = rgb_to_y(c12, bt709);
    let y13 = rgb_to_y(c13, bt709);
    nv12_u32[(y_top + 1u) * w4 + gid.x] = y10 | (y11 << 8u) | (y12 << 16u) | (y13 << 24u);

    let avg0 = (c00 + c01 + c10 + c11) * 0.25;
    let avg1 = (c02 + c03 + c12 + c13) * 0.25;
    let uv0 = rgb_to_uv(avg0, bt709);
    let uv1 = rgb_to_uv(avg1, bt709);
    let y_words = h * w4;
    nv12_u32[y_words + gid.y * w4 + gid.x] =
        uv0.x | (uv0.y << 8u) | (uv1.x << 16u) | (uv1.y << 24u);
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

// 1-Pass Fused NV12 + Straight-RGBA Overlay -> NV12 (fast-skips ~90% transparent 4x2 blocks with lossless word copy!)
@group(0) @binding(3) var<storage, read> ov_rgba: array<u32>;

fn yuv_to_rgb_tv(y_u8: u32, u_u8: u32, v_u8: u32, bt709: bool) -> vec3<f32> {
    let y = (f32(y_u8) - 16.0) / 219.0;
    let u = (f32(u_u8) - 128.0) / 224.0;
    let v = (f32(v_u8) - 128.0) / 224.0;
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
    return clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn composite_over_opaque(bg: vec3<f32>, ov_word: u32) -> vec3<f32> {
    let a_u8 = (ov_word >> 24u) & 255u;
    if (a_u8 == 0u) {
        return bg;
    }
    let ov_rgb = unpack_rgb(ov_word);
    if (a_u8 == 255u) {
        return ov_rgb;
    }
    let a = f32(a_u8) / 255.0;
    return clamp(ov_rgb * a + bg * (1.0 - a), vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(8, 8, 1)
fn nv12_overlay_nv12(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    let bt709 = params.z > 0.5;
    let w4 = w >> 2u;
    let h2 = h >> 1u;
    if (gid.x >= w4 || gid.y >= h2) { return; }

    let x0 = gid.x << 2u;
    let y_top = gid.y << 1u;
    let r0 = y_top * w + x0;
    let r1 = (y_top + 1u) * w + x0;

    let o00 = ov_rgba[r0];
    let o01 = ov_rgba[r0 + 1u];
    let o02 = ov_rgba[r0 + 2u];
    let o03 = ov_rgba[r0 + 3u];
    let o10 = ov_rgba[r1];
    let o11 = ov_rgba[r1 + 1u];
    let o12 = ov_rgba[r1 + 2u];
    let o13 = ov_rgba[r1 + 3u];

    let y_idx0 = y_top * w4 + gid.x;
    let y_idx1 = (y_top + 1u) * w4 + gid.x;
    let uv_idx = h * w4 + gid.y * w4 + gid.x;

    // Fast-skip: if all 8 overlay pixels in this 4x2 block are fully transparent, copy NV12 words losslessly!
    if (((o00 | o01 | o02 | o03 | o10 | o11 | o12 | o13) & 0xFF000000u) == 0u) {
        nv12_u32[y_idx0] = px_u32[y_idx0];
        nv12_u32[y_idx1] = px_u32[y_idx1];
        nv12_u32[uv_idx] = px_u32[uv_idx];
        return;
    }

    let sy0 = px_u32[y_idx0];
    let sy1 = px_u32[y_idx1];
    let suv = px_u32[uv_idx];

    let u0 = suv & 255u;
    let v0 = (suv >> 8u) & 255u;
    let u1 = (suv >> 16u) & 255u;
    let v1 = (suv >> 24u) & 255u;

    let c00 = composite_over_opaque(yuv_to_rgb_tv(sy0 & 255u, u0, v0, bt709), o00);
    let c01 = composite_over_opaque(yuv_to_rgb_tv((sy0 >> 8u) & 255u, u0, v0, bt709), o01);
    let c02 = composite_over_opaque(yuv_to_rgb_tv((sy0 >> 16u) & 255u, u1, v1, bt709), o02);
    let c03 = composite_over_opaque(yuv_to_rgb_tv((sy0 >> 24u) & 255u, u1, v1, bt709), o03);

    let c10 = composite_over_opaque(yuv_to_rgb_tv(sy1 & 255u, u0, v0, bt709), o10);
    let c11 = composite_over_opaque(yuv_to_rgb_tv((sy1 >> 8u) & 255u, u0, v0, bt709), o11);
    let c12 = composite_over_opaque(yuv_to_rgb_tv((sy1 >> 16u) & 255u, u1, v1, bt709), o12);
    let c13 = composite_over_opaque(yuv_to_rgb_tv((sy1 >> 24u) & 255u, u1, v1, bt709), o13);

    let dy0 = rgb_to_y(c00, bt709)
        | (rgb_to_y(c01, bt709) << 8u)
        | (rgb_to_y(c02, bt709) << 16u)
        | (rgb_to_y(c03, bt709) << 24u);
    let dy1 = rgb_to_y(c10, bt709)
        | (rgb_to_y(c11, bt709) << 8u)
        | (rgb_to_y(c12, bt709) << 16u)
        | (rgb_to_y(c13, bt709) << 24u);

    let avg0 = (c00 + c01 + c10 + c11) * 0.25;
    let avg1 = (c02 + c03 + c12 + c13) * 0.25;
    let duv0 = rgb_to_uv(avg0, bt709);
    let duv1 = rgb_to_uv(avg1, bt709);

    nv12_u32[y_idx0] = dy0;
    nv12_u32[y_idx1] = dy1;
    nv12_u32[uv_idx] = duv0.x | (duv0.y << 8u) | (duv1.x << 16u) | (duv1.y << 24u);
}
