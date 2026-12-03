// RGBA8 Texture <-> NV12 (BT.709 / BT.601) GPU conversion shaders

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

// 1. Straight rgba8unorm Texture -> packed NV12 storage buffer
@group(0) @binding(0) var r2n_src_tex: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> r2n_nv12_out: array<u32>;
@group(0) @binding(2) var<uniform> r2n_params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn rgba_to_nv12(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(r2n_params.x);
    let h = u32(r2n_params.y);
    let bt709 = r2n_params.z > 0.5;
    let w4 = w >> 2u;
    let h2 = h >> 1u;
    if (gid.x >= w4 || gid.y >= h2) { return; }

    let x0 = i32(gid.x << 2u);
    let y0_i = i32(gid.y << 1u);
    let y1_i = y0_i + 1;

    let c00 = textureLoad(r2n_src_tex, vec2<i32>(x0, y0_i), 0).rgb;
    let c01 = textureLoad(r2n_src_tex, vec2<i32>(x0 + 1, y0_i), 0).rgb;
    let c02 = textureLoad(r2n_src_tex, vec2<i32>(x0 + 2, y0_i), 0).rgb;
    let c03 = textureLoad(r2n_src_tex, vec2<i32>(x0 + 3, y0_i), 0).rgb;

    let c10 = textureLoad(r2n_src_tex, vec2<i32>(x0, y1_i), 0).rgb;
    let c11 = textureLoad(r2n_src_tex, vec2<i32>(x0 + 1, y1_i), 0).rgb;
    let c12 = textureLoad(r2n_src_tex, vec2<i32>(x0 + 2, y1_i), 0).rgb;
    let c13 = textureLoad(r2n_src_tex, vec2<i32>(x0 + 3, y1_i), 0).rgb;

    let y_top = gid.y << 1u;
    let y00 = rgb_to_y(c00, bt709);
    let y01 = rgb_to_y(c01, bt709);
    let y02 = rgb_to_y(c02, bt709);
    let y03 = rgb_to_y(c03, bt709);
    r2n_nv12_out[y_top * w4 + gid.x] = y00 | (y01 << 8u) | (y02 << 16u) | (y03 << 24u);

    let y10 = rgb_to_y(c10, bt709);
    let y11 = rgb_to_y(c11, bt709);
    let y12 = rgb_to_y(c12, bt709);
    let y13 = rgb_to_y(c13, bt709);
    r2n_nv12_out[(y_top + 1u) * w4 + gid.x] = y10 | (y11 << 8u) | (y12 << 16u) | (y13 << 24u);

    let avg0 = (c00 + c01 + c10 + c11) * 0.25;
    let avg1 = (c02 + c03 + c12 + c13) * 0.25;
    let uv0 = rgb_to_uv(avg0, bt709);
    let uv1 = rgb_to_uv(avg1, bt709);
    let y_words = h * w4;
    r2n_nv12_out[y_words + gid.y * w4 + gid.x] =
        uv0.x | (uv0.y << 8u) | (uv1.x << 16u) | (uv1.y << 24u);
}

// 2. Packed NV12 storage buffer -> straight rgba8unorm storage texture
@group(0) @binding(0) var<storage, read> n2r_nv12_in: array<u32>;
@group(0) @binding(1) var n2r_dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> n2r_params: vec4<f32>;

fn read_u8_n2r(byte_idx: u32) -> u32 {
    let word = n2r_nv12_in[byte_idx >> 2u];
    return (word >> ((byte_idx & 3u) * 8u)) & 255u;
}

@compute @workgroup_size(8, 8, 1)
fn nv12_to_rgba(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(n2r_params.x);
    let h = u32(n2r_params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let y_raw = f32(read_u8_n2r(gid.y * w + gid.x));
    let uv_base = w * h + (gid.y >> 1u) * w + (gid.x & ~1u);
    let u_raw = f32(read_u8_n2r(uv_base));
    let v_raw = f32(read_u8_n2r(uv_base + 1u));

    let tv_range = n2r_params.w > 0.5;
    let y = select(y_raw / 255.0, (y_raw - 16.0) / 219.0, tv_range);
    let u = (u_raw - 128.0) / select(255.0, 224.0, tv_range);
    let v = (v_raw - 128.0) / select(255.0, 224.0, tv_range);

    let bt709 = n2r_params.z > 0.5;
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
    textureStore(n2r_dst_tex, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(cl, 1.0));
}

// 3. 1-Pass Fused NV12 + Cached Straight-RGBA Overlay Texture -> NV12 (fast-skips ~90% transparent 4x2 blocks losslessly!)
@group(0) @binding(0) var<storage, read> ov_nv12_in: array<u32>;
@group(0) @binding(1) var<storage, read_write> ov_nv12_out: array<u32>;
@group(0) @binding(2) var<uniform> ov_params: vec4<f32>;
@group(0) @binding(3) var ov_rgba_tex: texture_2d<f32>;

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

fn composite_over_opaque(bg: vec3<f32>, ov: vec4<f32>) -> vec3<f32> {
    if (ov.a <= 0.001) {
        return bg;
    }
    if (ov.a >= 0.999) {
        return ov.rgb;
    }
    return clamp(ov.rgb * ov.a + bg * (1.0 - ov.a), vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(8, 8, 1)
fn nv12_overlay_nv12(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(ov_params.x);
    let h = u32(ov_params.y);
    let bt709 = ov_params.z > 0.5;
    let w4 = w >> 2u;
    let h2 = h >> 1u;
    if (gid.x >= w4 || gid.y >= h2) { return; }

    let x0 = i32(gid.x << 2u);
    let y0_i = i32(gid.y << 1u);
    let y1_i = y0_i + 1;

    let o00 = textureLoad(ov_rgba_tex, vec2<i32>(x0, y0_i), 0);
    let o01 = textureLoad(ov_rgba_tex, vec2<i32>(x0 + 1, y0_i), 0);
    let o02 = textureLoad(ov_rgba_tex, vec2<i32>(x0 + 2, y0_i), 0);
    let o03 = textureLoad(ov_rgba_tex, vec2<i32>(x0 + 3, y0_i), 0);
    let o10 = textureLoad(ov_rgba_tex, vec2<i32>(x0, y1_i), 0);
    let o11 = textureLoad(ov_rgba_tex, vec2<i32>(x0 + 1, y1_i), 0);
    let o12 = textureLoad(ov_rgba_tex, vec2<i32>(x0 + 2, y1_i), 0);
    let o13 = textureLoad(ov_rgba_tex, vec2<i32>(x0 + 3, y1_i), 0);

    let y_top = gid.y << 1u;
    let y_idx0 = y_top * w4 + gid.x;
    let y_idx1 = (y_top + 1u) * w4 + gid.x;
    let uv_idx = h * w4 + gid.y * w4 + gid.x;

    let max_a = max(
        max(max(o00.a, o01.a), max(o02.a, o03.a)),
        max(max(o10.a, o11.a), max(o12.a, o13.a)),
    );
    if (max_a <= 0.001) {
        ov_nv12_out[y_idx0] = ov_nv12_in[y_idx0];
        ov_nv12_out[y_idx1] = ov_nv12_in[y_idx1];
        ov_nv12_out[uv_idx] = ov_nv12_in[uv_idx];
        return;
    }

    let sy0 = ov_nv12_in[y_idx0];
    let sy1 = ov_nv12_in[y_idx1];
    let suv = ov_nv12_in[uv_idx];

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

    ov_nv12_out[y_idx0] = dy0;
    ov_nv12_out[y_idx1] = dy1;
    ov_nv12_out[uv_idx] = duv0.x | (duv0.y << 8u) | (duv1.x << 16u) | (duv1.y << 24u);
}
