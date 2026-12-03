// 100% GPU-resident Texture mask operations (Alpha / Luminance / Inverted / Combine / Apply)
// params: (w, h, op, mode_or_flags)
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
        textureStore(dst_tex, coord, vec4<f32>(1.0, 1.0, 1.0, clamp(out_a, 0.0, 1.0)));
        return;
    }

    if (op == 2u) {
        let tgt = textureLoad(cur_tex, coord, 0);
        let m = textureLoad(src_tex, coord, 0).a;
        textureStore(dst_tex, coord, vec4<f32>(tgt.rgb, clamp(tgt.a * m, 0.0, 1.0)));
        return;
    }
}
