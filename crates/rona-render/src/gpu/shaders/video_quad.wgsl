// 100% GPU-resident Video Quad compute shader:
// Evaluates full 2D affine transform (position/PiP, scale, rotation, skew, anchor),
// crop bounds, and per-corner rounded-rect SDF with analytical anti-aliasing.
// Reads straight RGBA from `src_tex` (from NV12->RGBA or zero-copy GPU texture)
// and writes straight RGBA into `dst_tex` (ready for filters, masks, and all 17 blend modes).

struct VideoQuadUniform {
    dims: vec4<f32>,      // (out_w, out_h, src_w, src_h)
    inv_row0: vec4<f32>,  // (inv_a, inv_c, inv_e, lbw)
    inv_row1: vec4<f32>,  // (inv_b, inv_d, inv_f, lbh)
    crop: vec4<f32>,      // (cl, cr, ct, cb) in [0, 1]
    radii: vec4<f32>,     // (tl, tr, br, bl) in local item units
};

@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_sampler: sampler;
@group(0) @binding(3) var<uniform> u: VideoQuadUniform;

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, radii: vec4<f32>) -> f32 {
    // radii: x=tl, y=tr, z=br, w=bl (screen/local coords: +x right, +y down)
    var r = select(radii.x, radii.y, p.x >= 0.0);
    if (p.y >= 0.0) {
        r = select(radii.w, radii.z, p.x >= 0.0);
    }
    r = clamp(r, 0.0, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ow = u32(u.dims.x);
    let oh = u32(u.dims.y);
    if (gid.x >= ow || gid.y >= oh) {
        return;
    }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let px = f32(gid.x) + 0.5;
    let py = f32(gid.y) + 0.5;

    let lx = u.inv_row0.x * px + u.inv_row0.y * py + u.inv_row0.z;
    let ly = u.inv_row1.x * px + u.inv_row1.y * py + u.inv_row1.z;

    let lbw = max(u.inv_row0.w, 1e-4);
    let lbh = max(u.inv_row1.w, 1e-4);

    let x0 = -0.5 * lbw + u.crop.x * lbw;
    let x1 = -0.5 * lbw + u.crop.y * lbw;
    let y0 = -0.5 * lbh + u.crop.z * lbh;
    let y1 = -0.5 * lbh + u.crop.w * lbh;

    let half_sz = vec2<f32>(max(0.5 * (x1 - x0), 0.0), max(0.5 * (y1 - y0), 0.0));
    if (half_sz.x <= 1e-4 || half_sz.y <= 1e-4) {
        textureStore(dst_tex, coord, vec4<f32>(0.0, 0.0, 0.0, 0.0));
        return;
    }
    let center = vec2<f32>(0.5 * (x0 + x1), 0.5 * (y0 + y1));
    let d = sd_rounded_box(vec2<f32>(lx, ly) - center, half_sz, u.radii);

    let sx = length(vec2<f32>(u.inv_row0.x, u.inv_row1.x));
    let sy = length(vec2<f32>(u.inv_row0.y, u.inv_row1.y));
    let px_scale = max(0.5 * (sx + sy), 1e-4);
    let cov = clamp(0.5 - d / px_scale, 0.0, 1.0);
    if (cov <= 0.0005) {
        textureStore(dst_tex, coord, vec4<f32>(0.0, 0.0, 0.0, 0.0));
        return;
    }

    let u_norm = clamp((lx + 0.5 * lbw) / lbw, 0.0, 1.0);
    let v_norm = clamp((ly + 0.5 * lbh) / lbh, 0.0, 1.0);
    let src_w = max(u.dims.z, 1.0);
    let src_h = max(u.dims.w, 1.0);
    let tex_dims = vec2<f32>(textureDimensions(src_tex, 0));
    let su = clamp(u_norm * src_w, 0.5, max(src_w - 0.5, 0.5)) / max(tex_dims.x, 1.0);
    let sv = clamp(v_norm * src_h, 0.5, max(src_h - 0.5, 0.5)) / max(tex_dims.y, 1.0);
    let col = textureSampleLevel(src_tex, src_sampler, vec2<f32>(su, sv), 0.0);

    textureStore(dst_tex, coord, vec4<f32>(col.rgb, clamp(col.a * cov, 0.0, 1.0)));
}
