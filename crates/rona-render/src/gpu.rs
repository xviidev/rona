use rona_core::{parse_hex_rgba, FilterEffect, TransitionKind};
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

fn noop_waker() -> Waker {
    unsafe fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    unsafe fn wake(_: *const ()) {}
    unsafe fn wake_by_ref(_: *const ()) {}
    unsafe fn drop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

fn block_on_sync<F: Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    loop {
        match Pin::as_mut(&mut fut).poll(&mut cx) {
            Poll::Ready(val) => return val,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

struct ReusableBuffers {
    capacity: u64,
    pixel_buf: wgpu::Buffer,
    aux_buf: wgpu::Buffer,
    f32_buf_a: wgpu::Buffer,
    f32_buf_b: wgpu::Buffer,
    param_buf: wgpu::Buffer,
    extra_buf: wgpu::Buffer,
    readback: wgpu::Buffer,
}

const UNIFORM_STRIDE: u64 = 256;
const MAX_BATCH_PASSES: usize = 64;

struct VelloTarget {
    width: u32,
    height: u32,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

const TEX_TO_STRAIGHT_WGSL: &str = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> out_pixels: array<u32>;
@group(0) @binding(2) var<uniform> dims: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(dims.x);
    let h = u32(dims.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let c = textureLoad(src_tex, vec2<i32>(i32(gid.x), i32(gid.y)), 0);
    let a = clamp(c.a, 0.0, 1.0);
    var rgb = vec3<f32>(0.0);
    if (a >= 0.999) {
        rgb = c.rgb;
    } else if (a > 0.008) {
        rgb = clamp(c.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let r = u32(round(rgb.r * 255.0));
    let g = u32(round(rgb.g * 255.0));
    let b = u32(round(rgb.b * 255.0));
    let au = u32(round(a * 255.0));
    out_pixels[gid.y * w + gid.x] = r | (g << 8u) | (b << 16u) | (au << 24u);
}
"#;

const GAUSS_BLUR_WGSL: &str = r#"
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
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 128.0));
        let inv_2s2 = -0.5 / (sigma * sigma);
        var sum = vec4<f32>(0.0);
        var w_sum = 0.0;
        for (var d = -r; d <= r; d = d + 1) {
            let wg = exp(f32(d * d) * inv_2s2);
            let sx = select(i32(gid.x), clamp(i32(gid.x) + d, 0, i32(w) - 1), op == 1u);
            let sy = select(i32(gid.y), clamp(i32(gid.y) + d, 0, i32(h) - 1), op == 2u);
            sum = sum + src_f32[u32(sy) * w + u32(sx)] * wg;
            w_sum = w_sum + wg;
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
        let out_rgb = clamp(orig.rgb + glow_rgb * (halo_a * intensity), vec3<f32>(0.0), vec3<f32>(1.0));
        let out_a = max(orig.a, halo_a * min(intensity, 1.0));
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
    }
}
"#;

const FILTER_COMPUTE_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read_write> src_copy: array<u32>;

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
    var c = unpack_rgba(src_copy[idx]);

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
    } else if (kind == 8u || kind == 9u) { // Blur H (8) or Blur V (9)
        let r = i32(clamp(round(v0), 1.0, 120.0));
        var sum = vec4<f32>(0.0);
        let count = f32(r * 2 + 1);
        for (var d = -r; d <= r; d = d + 1) {
            let sx = select(i32(gid.x), clamp(i32(gid.x) + d, 0, i32(w) - 1), kind == 8u);
            let sy = select(i32(gid.y), clamp(i32(gid.y) + d, 0, i32(h) - 1), kind == 9u);
            sum = sum + unpack_rgba(src_copy[u32(sy) * w + u32(sx)]);
        }
        c = sum / count;
    } else if (kind == 10u) { // Sharpen
        let x0 = u32(max(i32(gid.x) - 1, 0));
        let x1 = min(gid.x + 1u, w - 1u);
        let y0 = u32(max(i32(gid.y) - 1, 0));
        let y1 = min(gid.y + 1u, h - 1u);
        let avg = (unpack_rgba(src_copy[y0 * w + gid.x]).rgb
            + unpack_rgba(src_copy[y1 * w + gid.x]).rgb
            + unpack_rgba(src_copy[gid.y * w + x0]).rgb
            + unpack_rgba(src_copy[gid.y * w + x1]).rgb) * 0.25;
        c = vec4<f32>(c.rgb + (c.rgb - avg) * v0, c.a);
    } else if (kind == 11u) { // ChromaticAberration
        let rad = radians(extra[0].x);
        let dx = i32(round(cos(rad) * v0));
        let dy = i32(round(sin(rad) * v0));
        let rx = u32(clamp(i32(gid.x) + dx, 0, i32(w) - 1));
        let ry = u32(clamp(i32(gid.y) + dy, 0, i32(h) - 1));
        let bx = u32(clamp(i32(gid.x) - dx, 0, i32(w) - 1));
        let by = u32(clamp(i32(gid.y) - dy, 0, i32(h) - 1));
        c.r = unpack_rgba(src_copy[ry * w + rx]).r;
        c.b = unpack_rgba(src_copy[by * w + bx]).b;
    } else if (kind == 12u) { // Noise
        var h0 = (gid.x * 374761393u) ^ (gid.y * 668265263u) ^ 0x9e3779b9u;
        h0 = (h0 ^ (h0 >> 13u)) * 1274126177u;
        let n0 = (f32(h0 & 255u) / 255.0 - 0.5) * v0;
        c = vec4<f32>(c.rgb + vec3<f32>(n0), c.a);
    } else if (kind == 13u) { // Glow
        c = vec4<f32>(c.rgb + extra[0].rgb * (v0 * 0.35), c.a);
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

        // Exposure (EV stops) & Brightness
        rgb = rgb * exp2(exp_val) + vec3<f32>(bright);
        // Temperature (warm/cool) & Tint (green/magenta)
        rgb.r = rgb.r + temp * 0.14 + tint_v * 0.06;
        rgb.g = rgb.g - tint_v * 0.10;
        rgb.b = rgb.b - temp * 0.14 + tint_v * 0.06;
        // Tone zones: shadows, highlights, blacks, whites
        let lum = 0.2126 * rgb.r + 0.7152 * rgb.g + 0.0722 * rgb.b;
        let sh_mask = pow(1.0 - clamp(lum, 0.0, 1.0), 2.0);
        let hi_mask = pow(clamp(lum, 0.0, 1.0), 2.0);
        rgb = rgb + vec3<f32>(sh * 0.35 * sh_mask + hi * 0.35 * hi_mask);
        rgb = rgb + vec3<f32>(bl * 0.25 * (1.0 - clamp(lum * 2.0, 0.0, 1.0)));
        rgb = rgb + vec3<f32>(wh * 0.25 * clamp((lum - 0.5) * 2.0, 0.0, 1.0));
        // Contrast & Clarity
        let cf = max(1.0 + cont + clar * 0.35, 0.0);
        rgb = (rgb - vec3<f32>(0.5)) * cf + vec3<f32>(0.5);
        // Fade (lift black point)
        let f_amt = clamp(fade_v, 0.0, 1.0) * 0.25;
        rgb = rgb * (1.0 - f_amt) + vec3<f32>(f_amt);
        // Saturation & Vibrance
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
"#;

const TRANSITION_COMPUTE_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> out_pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read_write> buf_b: array<u32>;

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
    let p = clamp(params.w, 0.0, 1.0);
    let dir_deg = extra[0].x;
    let a_px = unpack_rgba(out_pixels[idx]);
    let b_px = unpack_rgba(buf_b[idx]);
    var res = mix(a_px.rgb, b_px.rgb, p);

    if (kind == 1u || kind == 2u) { // DipToBlack (1) / DipToWhite (2)
        let target_val = select(0.0, 1.0, kind == 2u);
        if (p < 0.5) {
            res = mix(vec3<f32>(target_val), a_px.rgb, clamp(1.0 - p * 2.0, 0.0, 1.0));
        } else {
            res = mix(vec3<f32>(target_val), b_px.rgb, clamp((p - 0.5) * 2.0, 0.0, 1.0));
        }
    } else if (kind == 3u) { // Wipe
        let rad = radians(dir_deg);
        let nx = f32(gid.x) / max(f32(w), 1.0) - 0.5;
        let ny = f32(gid.y) / max(f32(h), 1.0) - 0.5;
        let proj = nx * cos(rad) + ny * sin(rad) + 0.5;
        res = select(a_px.rgb, b_px.rgb, proj <= p);
    } else if (kind == 4u || kind == 5u) { // Slide (4) / Push (5)
        let sign_v = select(-1.0, 1.0, dir_deg > 90.0 && dir_deg < 270.0);
        let shift_b = i32(round(f32(w) * (1.0 - p) * sign_v));
        let shift_a = select(0, i32(round(-f32(w) * p * sign_v)), kind == 5u);
        let bx = i32(gid.x) - shift_b;
        let ax = i32(gid.x) - shift_a;
        if (bx >= 0 && bx < i32(w)) {
            res = unpack_rgba(buf_b[gid.y * w + u32(bx)]).rgb;
        } else if (ax >= 0 && ax < i32(w)) {
            res = unpack_rgba(out_pixels[gid.y * w + u32(ax)]).rgb;
        } else {
            res = vec3<f32>(0.0);
        }
    } else if (kind == 6u || kind == 7u) { // ZoomIn (6) / ZoomOut (7)
        let scale_a = select(1.0 - 0.35 * p, 1.0 + 0.35 * p, kind == 6u);
        let scale_b = select(1.35 - 0.35 * p, 0.65 + 0.35 * p, kind == 6u);
        let cx = f32(w) * 0.5;
        let cy = f32(h) * 0.5;
        let ax = i32(round((f32(gid.x) - cx) / max(scale_a, 0.05) + cx));
        let ay = i32(round((f32(gid.y) - cy) / max(scale_a, 0.05) + cy));
        let bx = i32(round((f32(gid.x) - cx) / max(scale_b, 0.05) + cx));
        let by = i32(round((f32(gid.y) - cy) / max(scale_b, 0.05) + cy));
        var ca = vec3<f32>(0.0);
        var cb = vec3<f32>(0.0);
        if (ax >= 0 && ax < i32(w) && ay >= 0 && ay < i32(h)) {
            ca = unpack_rgba(out_pixels[u32(ay) * w + u32(ax)]).rgb;
        }
        if (bx >= 0 && bx < i32(w) && by >= 0 && by < i32(h)) {
            cb = unpack_rgba(buf_b[u32(by) * w + u32(bx)]).rgb;
        }
        res = mix(ca, cb, p);
    } else if (kind == 8u) { // Glitch
        let jitter = i32(round(sin(p * 28.0) * 18.0 * (1.0 - p)));
        let row_j = select(-jitter, jitter, ((gid.y / 12u) % 2u) == 0u);
        let sx = u32(clamp(i32(gid.x) + row_j, 0, i32(w) - 1));
        res = mix(a_px.rgb, unpack_rgba(buf_b[gid.y * w + sx]).rgb, p);
    }
    out_pixels[idx] = pack_rgba(vec4<f32>(res, 1.0));
}
"#;

thread_local! {
    static THREAD_READBACK_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Konteks GPU `wgpu` + `vello` headless untuk rendering 2D, FilterEffect, Transition, dan ShaderEffect WGSL.
pub struct WgpuShaderRunner {
    device: wgpu::Device,
    queue: wgpu::Queue,
    vello_renderer: Mutex<vello::Renderer>,
    vello_target: Mutex<Option<VelloTarget>>,
    pipeline_cache: Mutex<Vec<(u64, Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>)>>,
    tex_copy_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    gauss_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    scratch_buffers: Mutex<Option<ReusableBuffers>>,
    /// Menyerialkan setiap operasi publik (upload -> dispatch -> readback) karena semuanya
    /// berbagi `pixel_buf`/`aux_buf`; tanpa ini thread paralel bisa saling menimpa frame.
    op_lock: Mutex<()>,
    readback_count: std::sync::atomic::AtomicU64,
}
impl WgpuShaderRunner {
    pub fn shared() -> Option<&'static Self> {
        static RUNNER: OnceLock<Option<WgpuShaderRunner>> = OnceLock::new();
        RUNNER.get_or_init(Self::try_init).as_ref()
    }

    fn try_init() -> Option<Self> {
        let instance = wgpu::Instance::default();
        let adapter = block_on_sync(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .ok()?;
        let features = adapter.features();
        let maybe_features = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        let (device, queue) = block_on_sync(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rona_render_wgpu"),
            required_features: features & maybe_features,
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        }))
        .ok()?;

        let vello_renderer = vello::Renderer::new(
            &device,
            vello::RendererOptions {
                use_cpu: false,
                antialiasing_support: vello::AaSupport::area_only(),
                num_init_threads: None,
                pipeline_cache: None,
            },
        )
        .ok()?;

        let tex_copy_pipe = Self::build_tex_copy_pipeline(&device);
        let gauss_pipe = Self::build_gauss_pipeline(&device);

        Some(Self {
            device,
            queue,
            vello_renderer: Mutex::new(vello_renderer),
            vello_target: Mutex::new(None),
            pipeline_cache: Mutex::new(Vec::new()),
            tex_copy_pipe,
            gauss_pipe,
            scratch_buffers: Mutex::new(None),
            op_lock: Mutex::new(()),
            readback_count: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Jumlah readback GPU->CPU pada thread saat ini (berguna untuk profiling & regresi tes paralel).
    pub fn thread_readback_count() -> u64 {
        THREAD_READBACK_COUNT.with(|c| c.get())
    }

    /// Jumlah total readback GPU->CPU sejak runner diinisialisasi.
    pub fn readback_count(&self) -> u64 {
        self.readback_count
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    fn lock_op(&self) -> std::sync::MutexGuard<'_, ()> {
        self.op_lock.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn build_tex_copy_pipeline(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_tex_to_straight"),
            source: wgpu::ShaderSource::Wgsl(TEX_TO_STRAIGHT_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rona_tex_copy_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rona_tex_copy_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rona_tex_copy_pipe"),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        (bgl, pipeline)
    }

    fn build_gauss_pipeline(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_gauss_blur"),
            source: wgpu::ShaderSource::Wgsl(GAUSS_BLUR_WGSL.into()),
        });
        let storage_rw = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let uniform = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rona_gauss_bgl"),
            entries: &[storage_rw(0), uniform(1), uniform(2), storage_rw(3), storage_rw(4)],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rona_gauss_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rona_gauss_pipe"),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        (bgl, pipeline)
    }

    fn ensure_scratch_buffers(&self, needed: u64) -> Result<(), String> {
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let needs_alloc = guard.as_ref().map(|b| b.capacity < needed).unwrap_or(true);
        if needs_alloc {
            let pixel_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_px_buf"),
                size: needed,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let aux_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_aux_buf"),
                size: needed,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let f32_buf_a = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_f32_a"),
                size: needed * 4,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let f32_buf_b = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_f32_b"),
                size: needed * 4,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            });
            let param_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_param_buf"),
                size: UNIFORM_STRIDE * (MAX_BATCH_PASSES as u64),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let extra_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_extra_buf"),
                size: UNIFORM_STRIDE * (MAX_BATCH_PASSES as u64),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_readback"),
                size: needed,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *guard = Some(ReusableBuffers {
                capacity: needed,
                pixel_buf,
                aux_buf,
                f32_buf_a,
                f32_buf_b,
                param_buf,
                extra_buf,
                readback,
            });
        }
        Ok(())
    }

    fn get_or_compile_pipeline(
        &self,
        wgsl_source: &str,
        has_extra_binding: bool,
        has_aux_binding: bool,
    ) -> Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)> {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        wgsl_source.hash(&mut hasher);
        has_extra_binding.hash(&mut hasher);
        has_aux_binding.hash(&mut hasher);
        let key = hasher.finish();

        if let Ok(guard) = self.pipeline_cache.lock() {
            if let Some((_, entry)) = guard.iter().find(|(k, _)| *k == key) {
                return Arc::clone(entry);
            }
        }

        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("rona_custom_wgsl"),
                source: wgpu::ShaderSource::Wgsl(wgsl_source.into()),
            });

        let mut entries = vec![
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ];
        if has_extra_binding {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            });
        }
        if has_aux_binding {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            });
        }

        let bgl = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("rona_wgsl_bgl"),
                entries: &entries,
            });

        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("rona_wgsl_pl"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });

        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("rona_wgsl_pipe"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });

        let entry = Arc::new((bgl, pipeline));
        if let Ok(mut guard) = self.pipeline_cache.lock() {
            if guard.len() >= 32 {
                guard.remove(0);
            }
            guard.push((key, Arc::clone(&entry)));
        }
        entry
    }

    fn readback_pixel_buf(&self, out: &mut [u8], needed: u64) -> Result<(), String> {
        THREAD_READBACK_COUNT.with(|c| c.set(c.get() + 1));
        self.readback_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_readback_enc"),
            });
        encoder.copy_buffer_to_buffer(&bufs.pixel_buf, 0, &bufs.readback, 0, needed);
        self.queue.submit(Some(encoder.finish()));

        let slice = bufs.readback.slice(..needed);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("wgpu poll error: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("WGSL readback recv error: {e}"))?
            .map_err(|e| format!("WGSL map_async error: {e:?}"))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("WGSL get_mapped_range error: {e:?}"))?;
        out[..needed as usize].copy_from_slice(&data);
        drop(data);
        bufs.readback.unmap();
        Ok(())
    }

    /// Merender `vello::Scene` langsung di GPU dan mengembalikan buffer straight-RGBA8 (`width × height`).
    pub fn render_vello_scene_rgba(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: vello::peniko::Color,
        post_filters: &[FilterEffect],
    ) -> Result<Vec<u8>, String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;

        let mut target_guard = self
            .vello_target
            .lock()
            .map_err(|_| "Vello target lock poisoned".to_string())?;
        let needs_tex = target_guard
            .as_ref()
            .map(|t| t.width != w || t.height != h)
            .unwrap_or(true);
        if needs_tex {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("rona_vello_target"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                format: wgpu::TextureFormat::Rgba8Unorm,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            *target_guard = Some(VelloTarget {
                width: w,
                height: h,
                _texture: texture,
                view,
            });
        }
        let target = target_guard.as_ref().unwrap();

        {
            let mut renderer = self
                .vello_renderer
                .lock()
                .map_err(|_| "Vello renderer lock poisoned".to_string())?;
            renderer
                .render_to_texture(
                    &self.device,
                    &self.queue,
                    scene,
                    &target.view,
                    &vello::RenderParams {
                        base_color,
                        width: w,
                        height: h,
                        antialiasing_method: vello::AaConfig::Area,
                    },
                )
                .map_err(|e| format!("Vello render error: {e}"))?;
        }

        // Unpremultiply + copy texture -> pixel_buf on GPU
        {
            let guard = self
                .scratch_buffers
                .lock()
                .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
            let bufs = guard.as_ref().unwrap();
            let dims: [f32; 4] = [w as f32, h as f32, 0.0, 0.0];
            self.queue
                .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&dims));
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_tex_copy_bg"),
                layout: &self.tex_copy_pipe.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&target.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: bufs.pixel_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: bufs.param_buf.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_tex_copy_enc"),
                });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_tex_copy_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.tex_copy_pipe.1);
                pass.set_bind_group(0, &bg, &[]);
                pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            self.queue.submit(Some(encoder.finish()));
        }
        if !post_filters.is_empty() {
            self.dispatch_filters_in_place(w, h, needed, post_filters)?;
        }

        let mut out = vec![0u8; needed as usize];
        self.readback_pixel_buf(&mut out, needed)?;
        drop(target_guard);
        Ok(out)
    }

    fn dispatch_filters_in_place(
        &self,
        w: u32,
        h: u32,
        needed: u64,
        filters: &[FilterEffect],
    ) -> Result<(), String> {
        enum GpuPass {
            Standard {
                params: [f32; 4],
                extra: [f32; 16],
            },
            Gauss {
                op: f32,
                arg0: f32,
                extra: [f32; 16],
                src_is_a: bool,
            },
        }

        let mut all_passes: Vec<GpuPass> = Vec::new();
        for f in filters {
            match f {
                FilterEffect::Brightness { delta } => {
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 1.0, *delta],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::Contrast { factor } => {
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 2.0, factor.max(0.0)],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::Saturation { factor } => {
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 3.0, factor.max(0.0)],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::ColorTint { color, amount } => {
                    if let Some([r, g, b, _]) = parse_hex_rgba(color) {
                        let mut ex = [0.0_f32; 16];
                        ex[0] = r as f32 / 255.0;
                        ex[1] = g as f32 / 255.0;
                        ex[2] = b as f32 / 255.0;
                        all_passes.push(GpuPass::Standard {
                            params: [w as f32, h as f32, 4.0, amount.clamp(0.0, 1.0)],
                            extra: ex,
                        });
                    }
                }
                FilterEffect::Vignette { intensity, radius } => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = *radius;
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 5.0, intensity.clamp(0.0, 1.0)],
                        extra: ex,
                    });
                }
                FilterEffect::Pixelate { size } if *size > 1.5 => {
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 6.0, *size],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::HueRotate { deg } => {
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 7.0, *deg],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::Blur { radius } if *radius >= 0.3 => {
                    let sigma = (*radius * 0.75).max(0.4);
                    all_passes.push(GpuPass::Gauss { op: 0.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                    all_passes.push(GpuPass::Gauss { op: 1.0, arg0: sigma, extra: [0.0; 16], src_is_a: true });
                    all_passes.push(GpuPass::Gauss { op: 2.0, arg0: sigma, extra: [0.0; 16], src_is_a: false });
                    all_passes.push(GpuPass::Gauss { op: 3.0, arg0: 0.0, extra: [0.0; 16], src_is_a: true });
                }
                FilterEffect::MotionBlur { angle_deg, distance } if *distance >= 0.5 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = angle_deg.to_radians();
                    all_passes.push(GpuPass::Gauss { op: 0.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                    all_passes.push(GpuPass::Gauss { op: 5.0, arg0: *distance, extra: ex, src_is_a: true });
                    all_passes.push(GpuPass::Gauss { op: 3.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                }
                FilterEffect::Sharpen { amount } if *amount > 0.01 => {
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 10.0, amount.clamp(0.0, 2.0)],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::ChromaticAberration { offset, angle_deg } if *offset >= 0.5 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = *angle_deg;
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 11.0, *offset],
                        extra: ex,
                    });
                }
                FilterEffect::Noise { amount, .. } if *amount > 0.005 => {
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 12.0, amount.clamp(0.0, 1.0) * 0.25],
                        extra: [0.0; 16],
                    });
                }
                FilterEffect::Glow {
                    color,
                    radius,
                    intensity,
                } if *intensity > 0.01 => {
                    if let Some([r, g, b, _]) = parse_hex_rgba(color) {
                        let mut ex = [0.0_f32; 16];
                        ex[0] = r as f32 / 255.0;
                        ex[1] = g as f32 / 255.0;
                        ex[2] = b as f32 / 255.0;
                        let sigma = (radius.max(2.0) * 0.5).max(1.0);
                        all_passes.push(GpuPass::Gauss { op: 0.0, arg0: 0.0, extra: [0.0; 16], src_is_a: false });
                        all_passes.push(GpuPass::Gauss { op: 1.0, arg0: sigma, extra: [0.0; 16], src_is_a: true });
                        all_passes.push(GpuPass::Gauss { op: 2.0, arg0: sigma, extra: [0.0; 16], src_is_a: false });
                        all_passes.push(GpuPass::Gauss { op: 4.0, arg0: intensity.clamp(0.0, 2.0), extra: ex, src_is_a: true });
                    }
                }
                FilterEffect::Adjust(adj) if !adj.is_neutral() => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = adj.exposure;
                    ex[1] = adj.brightness;
                    ex[2] = adj.contrast;
                    ex[3] = adj.saturation;
                    ex[4] = adj.vibrance;
                    ex[5] = adj.temperature;
                    ex[6] = adj.tint;
                    ex[7] = adj.fade;
                    ex[8] = adj.highlights;
                    ex[9] = adj.shadows;
                    ex[10] = adj.whites;
                    ex[11] = adj.blacks;
                    ex[12] = adj.clarity;
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 14.0, 1.0],
                        extra: ex,
                    });
                    if adj.sharpen > 0.01 {
                        all_passes.push(GpuPass::Standard {
                            params: [w as f32, h as f32, 10.0, adj.sharpen.clamp(0.0, 2.0)],
                            extra: [0.0; 16],
                        });
                    }
                }
                _ => {}
            }
        }

        if all_passes.is_empty() {
            return Ok(());
        }

        let cached = self.get_or_compile_pipeline(FILTER_COMPUTE_WGSL, true, true);
        let (bgl, pipeline) = (&cached.0, &cached.1);
        let (gauss_bgl, gauss_pipeline) = (&self.gauss_pipe.0, &self.gauss_pipe.1);
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().unwrap();

        let wg_x = (w + 7) / 8;
        let wg_y = (h + 7) / 8;
        let mut src_in_pixel = true;

        for chunk in all_passes.chunks(MAX_BATCH_PASSES) {
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_flt_batch_enc"),
                });
            for (slot, pass_item) in chunk.iter().enumerate() {
                let u_off = (slot as u64) * UNIFORM_STRIDE;
                let param_res = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &bufs.param_buf,
                    offset: u_off,
                    size: std::num::NonZeroU64::new(16),
                });
                let extra_res = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &bufs.extra_buf,
                    offset: u_off,
                    size: std::num::NonZeroU64::new(64),
                });

                match pass_item {
                    GpuPass::Standard { params, extra } => {
                        self.queue
                            .write_buffer(&bufs.param_buf, u_off, bytemuck::cast_slice(params));
                        self.queue
                            .write_buffer(&bufs.extra_buf, u_off, bytemuck::cast_slice(extra));
                        let (src_buf, dst_buf) = if src_in_pixel {
                            (&bufs.pixel_buf, &bufs.aux_buf)
                        } else {
                            (&bufs.aux_buf, &bufs.pixel_buf)
                        };
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("rona_flt_bg"),
                            layout: bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: dst_buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: param_res,
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: extra_res,
                                },
                                wgpu::BindGroupEntry {
                                    binding: 3,
                                    resource: src_buf.as_entire_binding(),
                                },
                            ],
                        });
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_flt_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(pipeline);
                        cpass.set_bind_group(0, &bg, &[]);
                        cpass.dispatch_workgroups(wg_x, wg_y, 1);
                        src_in_pixel = !src_in_pixel;
                    }
                    GpuPass::Gauss {
                        op,
                        arg0,
                        extra,
                        src_is_a,
                    } => {
                        if !src_in_pixel {
                            encoder.copy_buffer_to_buffer(&bufs.aux_buf, 0, &bufs.pixel_buf, 0, needed);
                            src_in_pixel = true;
                        }
                        let params = [w as f32, h as f32, *op, *arg0];
                        self.queue
                            .write_buffer(&bufs.param_buf, u_off, bytemuck::cast_slice(&params));
                        self.queue
                            .write_buffer(&bufs.extra_buf, u_off, bytemuck::cast_slice(extra));
                        let (src_f32, dst_f32) = if *src_is_a {
                            (&bufs.f32_buf_a, &bufs.f32_buf_b)
                        } else {
                            (&bufs.f32_buf_b, &bufs.f32_buf_a)
                        };
                        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("rona_gauss_bg"),
                            layout: gauss_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: bufs.pixel_buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: param_res,
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: extra_res,
                                },
                                wgpu::BindGroupEntry {
                                    binding: 3,
                                    resource: src_f32.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 4,
                                    resource: dst_f32.as_entire_binding(),
                                },
                            ],
                        });
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_gauss_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(gauss_pipeline);
                        cpass.set_bind_group(0, &bg, &[]);
                        cpass.dispatch_workgroups(wg_x, wg_y, 1);
                    }
                }
            }
            if !src_in_pixel {
                encoder.copy_buffer_to_buffer(&bufs.aux_buf, 0, &bufs.pixel_buf, 0, needed);
                src_in_pixel = true;
            }
            self.queue.submit(Some(encoder.finish()));
        }
        Ok(())
    }

    /// Menjalankan daftar `FilterEffect` pada buffer RGBA8 langsung di GPU.
    pub fn run_filters_rgba(
        &self,
        rgba: &mut [u8],
        width: u32,
        height: u32,
        filters: &[FilterEffect],
    ) -> Result<(), String> {
        if filters.is_empty() || width == 0 || height == 0 {
            return Ok(());
        }
        let needed = (width as u64) * (height as u64) * 4;
        if rgba.len() < needed as usize {
            return Err("Buffer RGBA terlalu kecil untuk filter GPU".to_string());
        }
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        {
            let guard = self
                .scratch_buffers
                .lock()
                .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
            let bufs = guard.as_ref().unwrap();
            self.queue
                .write_buffer(&bufs.pixel_buf, 0, &rgba[..needed as usize]);
        }
        self.dispatch_filters_in_place(width, height, needed, filters)?;
        self.readback_pixel_buf(rgba, needed)
    }

    /// Menjalankan `TransitionKind` antara `buf_a` dan `buf_b` langsung di GPU.
    #[allow(clippy::too_many_arguments)]
    pub fn run_transition_rgba(
        &self,
        buf_a: &[u8],
        buf_b: &[u8],
        width: u32,
        height: u32,
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        custom_wgsl: Option<&str>,
    ) -> Result<Vec<u8>, String> {
        let needed = (width as u64) * (height as u64) * 4;
        if width == 0
            || height == 0
            || buf_a.len() < needed as usize
            || buf_b.len() < needed as usize
        {
            return Err("Buffer transisi tidak valid untuk GPU".to_string());
        }
        let op_guard = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let kind_id: f32 = match kind {
            TransitionKind::Crossfade | TransitionKind::Blur | TransitionKind::CustomWgsl => 0.0,
            TransitionKind::DipToBlack => 1.0,
            TransitionKind::DipToWhite => 2.0,
            TransitionKind::Wipe => 3.0,
            TransitionKind::Slide => 4.0,
            TransitionKind::Push => 5.0,
            TransitionKind::ZoomIn => 6.0,
            TransitionKind::ZoomOut => 7.0,
            TransitionKind::Glitch => 8.0,
        };
        let custom_direct = kind == TransitionKind::CustomWgsl
            && custom_wgsl.is_some_and(|s| s.contains("@binding(3)"));
        let shader_src = if custom_direct {
            custom_wgsl.unwrap()
        } else {
            TRANSITION_COMPUTE_WGSL
        };
        let cached = self.get_or_compile_pipeline(shader_src, true, true);
        {
            let guard = self
                .scratch_buffers
                .lock()
                .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
            let bufs = guard.as_ref().unwrap();
            self.queue
                .write_buffer(&bufs.pixel_buf, 0, &buf_a[..needed as usize]);
            self.queue
                .write_buffer(&bufs.aux_buf, 0, &buf_b[..needed as usize]);
            let params: [f32; 4] = [width as f32, height as f32, kind_id, progress.clamp(0.0, 1.0)];
            let mut extra = [0.0_f32; 16];
            extra[0] = direction_deg;
            self.queue
                .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&params));
            self.queue
                .write_buffer(&bufs.extra_buf, 0, bytemuck::cast_slice(&extra));
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_tr_bg"),
                layout: &cached.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: bufs.pixel_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: bufs.param_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: bufs.extra_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: bufs.aux_buf.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_tr_enc"),
                });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_tr_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&cached.1);
                pass.set_bind_group(0, &bg, &[]);
                pass.dispatch_workgroups((width + 7) / 8, (height + 7) / 8, 1);
            }
            self.queue.submit(Some(encoder.finish()));
        }

        if kind == TransitionKind::Blur {
            let peak = 1.0 - (progress.clamp(0.0, 1.0) * 2.0 - 1.0).abs();
            let radius = (peak * 12.0).round();
            if radius >= 1.0 {
                self.dispatch_filters_in_place(
                    width,
                    height,
                    needed,
                    &[FilterEffect::Blur { radius }],
                )?;
            }
        }

        let mut out = vec![0u8; needed as usize];
        self.readback_pixel_buf(&mut out, needed)?;
        drop(op_guard);
        if kind == TransitionKind::CustomWgsl && !custom_direct {
            if let Some(src) = custom_wgsl {
                let _ = self.run_compute_rgba(&mut out, width, height, src, 0.0, progress);
            }
        }
        Ok(out)
    }

    /// Menjalankan compute shader WGSL pada buffer piksel RGBA8 (`width × height`).
    pub fn run_compute_rgba(
        &self,
        rgba: &mut [u8],
        width: u32,
        height: u32,
        wgsl_source: &str,
        time: f32,
        mix: f32,
    ) -> Result<(), String> {
        self.run_compute_rgba_with_uniforms(rgba, width, height, wgsl_source, time, mix, &[0.0; 16])
    }

    pub fn run_compute_rgba_with_uniforms(
        &self,
        rgba: &mut [u8],
        width: u32,
        height: u32,
        wgsl_source: &str,
        time: f32,
        mix: f32,
        extra_uniforms: &[f32; 16],
    ) -> Result<(), String> {
        let expected_len = (width as usize) * (height as usize) * 4;
        if rgba.len() < expected_len || width == 0 || height == 0 {
            return Err("Ukuran buffer tidak valid untuk WGSL".to_string());
        }

        let has_extra = wgsl_source.contains("@binding(2)");
        let cached = self.get_or_compile_pipeline(wgsl_source, has_extra, false);
        let (bgl, pipeline) = (&cached.0, &cached.1);

        let needed = expected_len as u64;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        {
            let guard = self
                .scratch_buffers
                .lock()
                .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
            let bufs = guard.as_ref().unwrap();
            self.queue
                .write_buffer(&bufs.pixel_buf, 0, &rgba[..expected_len]);

            let params: [f32; 4] = [width as f32, height as f32, time, mix];
            self.queue
                .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&params));
            if has_extra {
                self.queue
                    .write_buffer(&bufs.extra_buf, 0, bytemuck::cast_slice(extra_uniforms));
            }

            let mut bg_entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bufs.pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bufs.param_buf.as_entire_binding(),
                },
            ];
            if has_extra {
                bg_entries.push(wgpu::BindGroupEntry {
                    binding: 2,
                    resource: bufs.extra_buf.as_entire_binding(),
                });
            }
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_wgsl_bg"),
                layout: bgl,
                entries: &bg_entries,
            });

            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_wgsl_enc"),
                });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_wgsl_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bg, &[]);
                pass.dispatch_workgroups((width + 7) / 8, (height + 7) / 8, 1);
            }
            self.queue.submit(Some(encoder.finish()));
        }
        self.readback_pixel_buf(rgba, needed)
    }
}
