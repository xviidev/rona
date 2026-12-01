use rona_core::{parse_hex_rgba, FilterEffect, TransitionKind};
use std::collections::HashMap;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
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

/// Tiket async readback NV12 untuk double-buffered pipeline export 4K60.
pub struct AsyncNv12Ticket {
    pub slot: usize,
    nv12_bytes: u64,
    submission_index: wgpu::SubmissionIndex,
    rx: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

struct ReusableBuffers {
    capacity: u64,
    pixel_buf: wgpu::Buffer,
    aux_buf: wgpu::Buffer,
    accum_buf: wgpu::Buffer,
    src_a_buf: wgpu::Buffer,
    tr_save_buf: Option<wgpu::Buffer>,
    f32_buf_a: Option<wgpu::Buffer>,
    f32_buf_b: Option<wgpu::Buffer>,
    param_buf: wgpu::Buffer,
    extra_buf: wgpu::Buffer,
    readback: wgpu::Buffer,
    readback_ring: [wgpu::Buffer; 2],
}

const UNIFORM_STRIDE: u64 = 256;
const MAX_BATCH_PASSES: usize = 64;
const MAX_FILTER_BATCH_PASSES: usize = 60;
const SLOT_TRANSITION: u64 = 60;
const SLOT_CUSTOM_TR: u64 = 61;
const SLOT_COMPOSITE: u64 = 62;
const SLOT_TEX_COPY: u64 = 63;
const VELLO_TARGET_POOL_CAP: usize = 8;
const PIPELINE_CACHE_CAP: usize = 64;

struct VelloTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    last_used: u64,
}

struct VelloTargetPool {
    targets: HashMap<(u32, u32), VelloTarget>,
    tick: u64,
}

impl VelloTargetPool {
    fn new() -> Self {
        Self {
            targets: HashMap::new(),
            tick: 0,
        }
    }

    fn get_or_create(&mut self, device: &wgpu::Device, w: u32, h: u32) -> &wgpu::TextureView {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let key = (w, h);
        if !self.targets.contains_key(&key) {
            if self.targets.len() >= VELLO_TARGET_POOL_CAP {
                if let Some((&oldest_key, _)) =
                    self.targets.iter().min_by_key(|(_, entry)| entry.last_used)
                {
                    self.targets.remove(&oldest_key);
                }
            }
            let texture = device.create_texture(&wgpu::TextureDescriptor {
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
            self.targets.insert(
                key,
                VelloTarget {
                    _texture: texture,
                    view,
                    last_used: tick,
                },
            );
        }
        let entry = self.targets.get_mut(&key).unwrap();
        entry.last_used = tick;
        &entry.view
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineKey {
    source_hash: u64,
    source_len: usize,
    binding_flags: u8,
}

struct PipelineLruCache {
    entries: HashMap<PipelineKey, (u64, Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>)>,
    tick: u64,
}

impl PipelineLruCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            tick: 0,
        }
    }

    fn get(&mut self, key: PipelineKey) -> Option<Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let entry = self.entries.get_mut(&key)?;
        entry.0 = tick;
        Some(Arc::clone(&entry.1))
    }

    fn insert(
        &mut self,
        key: PipelineKey,
        value: Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>,
    ) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        if !self.entries.contains_key(&key) && self.entries.len() >= PIPELINE_CACHE_CAP {
            if let Some((&oldest_key, _)) = self.entries.iter().min_by_key(|(_, (t, _))| *t) {
                self.entries.remove(&oldest_key);
            }
        }
        self.entries.insert(key, (tick, value));
    }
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
    } else if (a > 0.002) {
        rgb = clamp(c.rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let r = u32(round(rgb.r * 255.0));
    let g = u32(round(rgb.g * 255.0));
    let b = u32(round(rgb.b * 255.0));
    let au = u32(round(a * 255.0));
    out_pixels[gid.y * w + gid.x] = r | (g << 8u) | (b << 16u) | (au << 24u);
}
"#;



/// GPU Layer Compositor (Porter-Duff SrcOver + 17 BlendMode) di VRAM:
/// menggabungkan `src_px` (pixel_buf) ke atas `dst_px` (accum_buf) tanpa CPU readback.
/// mode_id == 99 -> isi `dst_px` dengan `clear_col` (init accum_buf).
const COMPOSITE_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> dst_px: array<u32>;
@group(0) @binding(1) var<storage, read> src_px: array<u32>;
@group(0) @binding(2) var<uniform> params: vec4<f32>;
@group(0) @binding(3) var<uniform> clear_col: vec4<f32>;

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

fn blend_channel_overlay(cb: f32, cs: f32) -> f32 {
    if (cb <= 0.5) { return 2.0 * cb * cs; }
    return 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs);
}

fn blend_channel_soft_light(cb: f32, cs: f32) -> f32 {
    if (cs <= 0.5) {
        return cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb);
    }
    var d = sqrt(cb);
    if (cb <= 0.25) {
        d = ((16.0 * cb - 12.0) * cb + 4.0) * cb;
    }
    return cb + (2.0 * cs - 1.0) * (d - cb);
}

fn hsl_lum(c: vec3<f32>) -> f32 {
    return 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
}

fn hsl_clip_color(c_in: vec3<f32>) -> vec3<f32> {
    var c = c_in;
    let l = hsl_lum(c);
    let n = min(c.r, min(c.g, c.b));
    let x = max(c.r, max(c.g, c.b));
    if (n < 0.0) {
        c = vec3<f32>(l) + (c - vec3<f32>(l)) * (l / max(l - n, 1e-5));
    }
    if (x > 1.0) {
        c = vec3<f32>(l) + (c - vec3<f32>(l)) * ((1.0 - l) / max(x - l, 1e-5));
    }
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn hsl_set_lum(c: vec3<f32>, l: f32) -> vec3<f32> {
    let d = l - hsl_lum(c);
    return hsl_clip_color(c + vec3<f32>(d));
}

fn hsl_sat(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
}

fn hsl_set_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let cmin = min(c.r, min(c.g, c.b));
    let cmax = max(c.r, max(c.g, c.b));
    let span = cmax - cmin;
    if (span <= 1e-5) {
        return vec3<f32>(0.0);
    }
    return ((c - vec3<f32>(cmin)) / span) * s;
}

fn blend_rgb(cb: vec3<f32>, cs: vec3<f32>, mode: u32) -> vec3<f32> {
    if (mode == 1u) { return cb * cs; }
    if (mode == 2u) { return 1.0 - (1.0 - cb) * (1.0 - cs); }
    if (mode == 3u) {
        return vec3<f32>(
            blend_channel_overlay(cb.r, cs.r),
            blend_channel_overlay(cb.g, cs.g),
            blend_channel_overlay(cb.b, cs.b),
        );
    }
    if (mode == 4u) { return min(cb, cs); }
    if (mode == 5u) { return max(cb, cs); }
    if (mode == 6u) {
        return clamp(cb / max(1.0 - cs, vec3<f32>(0.001)), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (mode == 7u) {
        return 1.0 - clamp((1.0 - cb) / max(cs, vec3<f32>(0.001)), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (mode == 8u) {
        return vec3<f32>(
            blend_channel_overlay(cs.r, cb.r),
            blend_channel_overlay(cs.g, cb.g),
            blend_channel_overlay(cs.b, cb.b),
        );
    }
    if (mode == 9u) {
        return vec3<f32>(
            blend_channel_soft_light(cb.r, cs.r),
            blend_channel_soft_light(cb.g, cs.g),
            blend_channel_soft_light(cb.b, cs.b),
        );
    }
    if (mode == 10u) { return abs(cb - cs); }
    if (mode == 11u) { return cb + cs - 2.0 * cb * cs; }
    if (mode == 12u) { return hsl_set_lum(hsl_set_sat(cs, hsl_sat(cb)), hsl_lum(cb)); }
    if (mode == 13u) { return hsl_set_lum(hsl_set_sat(cb, hsl_sat(cs)), hsl_lum(cb)); }
    if (mode == 14u) { return hsl_set_lum(cs, hsl_lum(cb)); }
    if (mode == 15u) { return hsl_set_lum(cb, hsl_lum(cs)); }
    return cs;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let idx = gid.y * w + gid.x;
    let mode = u32(params.w + 0.5);

    if (mode == 99u) {
        dst_px[idx] = pack_rgba(clear_col);
        return;
    }

    if (mode == 98u) {
        // Bilinear upsample dari src_px (sw x sh) ke dst_px (w x h) dengan opacity = params.z (0 readback)
        let sw = max(clear_col.x, 1.0);
        let sh = max(clear_col.y, 1.0);
        let sw_u = u32(sw);
        let sh_u = u32(sh);
        let u = ((f32(gid.x) + 0.5) / f32(w)) * sw - 0.5;
        let v = ((f32(gid.y) + 0.5) / f32(h)) * sh - 0.5;
        let x0 = u32(clamp(floor(u), 0.0, sw - 1.0));
        let y0 = u32(clamp(floor(v), 0.0, sh - 1.0));
        let x1 = min(x0 + 1u, sw_u - 1u);
        let y1 = min(y0 + 1u, sh_u - 1u);
        let fx = clamp(u - floor(u), 0.0, 1.0);
        let fy = clamp(v - floor(v), 0.0, 1.0);
        let c00 = unpack_rgba(src_px[y0 * sw_u + x0]);
        let c10 = unpack_rgba(src_px[y0 * sw_u + x1]);
        let c01 = unpack_rgba(src_px[y1 * sw_u + x0]);
        let c11 = unpack_rgba(src_px[y1 * sw_u + x1]);
        let top = mix(c00, c10, fx);
        let bot = mix(c01, c11, fx);
        let s_raw = mix(top, bot, fy);
        let opacity = clamp(params.z, 0.0, 1.0);
        let sa = s_raw.a * opacity;
        if (sa <= 0.0005) { return; }
        let d = unpack_rgba(dst_px[idx]);
        let da = d.a;
        let out_a = sa + da * (1.0 - sa);
        if (out_a <= 0.0005) {
            dst_px[idx] = 0u;
            return;
        }
        let out_rgb = clamp((s_raw.rgb * sa + d.rgb * da * (1.0 - sa)) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
        dst_px[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
        return;
    }

    let opacity = clamp(params.z, 0.0, 1.0);
    let s_raw = unpack_rgba(src_px[idx]);
    let sa = s_raw.a * opacity;
    if (sa <= 0.0005) { return; }

    let d = unpack_rgba(dst_px[idx]);
    let da = d.a;

    if (mode == 16u) {
        // PlusLighter (additive)
        let out_a = clamp(da + sa, 0.0, 1.0);
        let pre = d.rgb * da + s_raw.rgb * sa;
        let out_rgb = select(vec3<f32>(0.0), clamp(pre / max(out_a, 1e-5), vec3<f32>(0.0), vec3<f32>(1.0)), out_a > 0.001);
        dst_px[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
        return;
    }

    let out_a = sa + da * (1.0 - sa);
    if (out_a <= 0.0005) {
        dst_px[idx] = 0u;
        return;
    }
    let blended = select(blend_rgb(d.rgb, s_raw.rgb, mode), s_raw.rgb, mode == 0u);
    let src_term = sa * ((1.0 - da) * s_raw.rgb + da * blended);
    let dst_term = da * (1.0 - sa) * d.rgb;
    let out_rgb = clamp((src_term + dst_term) / out_a, vec3<f32>(0.0), vec3<f32>(1.0));
    dst_px[idx] = pack_rgba(vec4<f32>(out_rgb, out_a));
}
"#;

/// Menyalin straight RGBA8 dari storage buffer (`accum_buf`) langsung ke `wgpu::Texture` (`rgba8unorm`, premultiplied)
/// untuk zero-copy preview (egui_wgpu / Android ANativeWindow / iOS CAMetalLayer) tanpa CPU readback.
const BUF_TO_TEX_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read> src_px: array<u32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> params: vec4<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(params.x);
    let h = u32(params.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let p = src_px[gid.y * w + gid.x];
    let r = f32(p & 255u) / 255.0;
    let g = f32((p >> 8u) & 255u) / 255.0;
    let b = f32((p >> 16u) & 255u) / 255.0;
    let a = f32((p >> 24u) & 255u) / 255.0;
    textureStore(dst_tex, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(r * a, g * a, b * a, a));
}
"#;

/// Compute shader konversi straight RGBA8 -> NV12 (BT.709 / BT.601 limited TV range) langsung di GPU.
/// Memangkas bandwidth GPU->CPU readback dan FFmpeg pipe sebesar 62.5% (1.5 byte/px vs 4 byte/px).
/// Syarat: `w % 4 == 0 && h % 2 == 0`.
/// params = (w, h, is_bt709, pass_kind: 0.0 = Y plane, 1.0 = UV plane)
const RGBA_TO_NV12_WGSL: &str = r#"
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
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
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
        let r = i32(clamp(ceil(sigma * 2.5), 1.0, 64.0));
        let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
        // Incremental Gaussian recurrence: wg(d) = exp(-d^2 / 2s^2) tanpa exp() di dalam loop.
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
        // Konversi Luminance Mask (RGB * alpha -> alpha putih) langsung di GPU.
        let c = unpack_rgba(px_u32[idx]);
        let lum = (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) * c.a;
        px_u32[idx] = pack_rgba(vec4<f32>(1.0, 1.0, 1.0, clamp(lum, 0.0, 1.0)));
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
    } else if (kind == 11u) { // ChromaticAberration (alpha-weighted)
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
    } else if (kind == 12u) { // Noise (mono & RGB with seed)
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
    } else if (kind == 15u) { // ChromaKey (YCbCr chroma distance + smoothstep + spill suppression)
        let key_rgb = extra[0].rgb;
        let sim = clamp(v0, 0.0, 1.0);
        let smooth_v = max(extra[0].w, 0.001);
        let spill = clamp(extra[1].x, 0.0, 1.0);
        let px_y = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
        let px_cb = -0.168736 * c.r - 0.331264 * c.g + 0.5 * c.b;
        let px_cr = 0.5 * c.r - 0.418688 * c.g - 0.081312 * c.b;
        let key_cb = -0.168736 * key_rgb.r - 0.331264 * key_rgb.g + 0.5 * key_rgb.b;
        let key_cr = 0.5 * key_rgb.r - 0.418688 * key_rgb.g - 0.081312 * key_rgb.b;
        let d = distance(vec2<f32>(px_cb, px_cr), vec2<f32>(key_cb, key_cr));
        let key_alpha = smoothstep(sim, sim + smooth_v, d);
        let spill_zone = 1.0 - smoothstep(sim, sim + smooth_v * 2.5 + 0.15, d);
        let desat_rgb = mix(c.rgb, vec3<f32>(px_y), spill * spill_zone);
        c = vec4<f32>(desat_rgb, c.a * key_alpha);
    } else if (kind == 16u) { // Lut3D (filmic 3D-LUT intensity color-grading pass)
        let intensity = clamp(v0, 0.0, 1.0);
        let warm = extra[0].x;
        let film_contrast = extra[0].y;
        let shadow_teal = extra[0].z;
        let sat_boost = extra[0].w;
        let x = max(c.rgb, vec3<f32>(0.0));
        let filmic = clamp(
            (x * (2.51 * x + vec3<f32>(0.03))) / (x * (2.43 * x + vec3<f32>(0.59)) + vec3<f32>(0.14)),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
        let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let sh_w = pow(1.0 - clamp(lum, 0.0, 1.0), 1.6);
        let hi_w = pow(clamp(lum, 0.0, 1.0), 1.4);
        var graded = mix(c.rgb, filmic, film_contrast);
        graded = graded + vec3<f32>(-shadow_teal * 0.06, shadow_teal * 0.02, shadow_teal * 0.07) * sh_w;
        graded = graded + vec3<f32>(warm * 0.08, warm * 0.03, -warm * 0.05) * hi_w;
        let gl = 0.2126 * graded.r + 0.7152 * graded.g + 0.0722 * graded.b;
        graded = mix(vec3<f32>(gl), graded, sat_boost);
        c = vec4<f32>(mix(c.rgb, clamp(graded, vec3<f32>(0.0), vec3<f32>(1.0)), intensity), c.a);
    }
    pixels[idx] = pack_rgba(c);
}
"#;


/// Mengonversi frame NV12 (Y plane w*h + interleaved UV plane w*h/2) langsung ke straight-RGBA8 di GPU.
/// Dipakai oleh decoder hardware Android (`MediaCodec`) dan Windows (`MediaFoundation`) tanpa konversi CPU.
const NV12_TO_RGBA_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read> nv12_in: array<u32>;
@group(0) @binding(1) var<storage, read_write> rgba_out: array<u32>;
@group(0) @binding(2) var<uniform> params: vec4<f32>; // (w, h, bt709, tv_range)

fn read_u8(byte_idx: u32) -> u32 {
    let word = nv12_in[byte_idx >> 2u];
    return (word >> ((byte_idx & 3u) * 8u)) & 255u;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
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
    rgba_out[gid.y * w + gid.x] = r | (g << 8u) | (b << 16u) | (255u << 24u);
}
"#;

const TRANSITION_COMPUTE_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> out_pixels: array<u32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var<storage, read_write> buf_b: array<u32>;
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
    let a_px = unpack_rgba(buf_a[idx]);
    let b_px = unpack_rgba(buf_b[idx]);
    var res = mix_straight_rgba(a_px, b_px, p);

    if (kind == 1u || kind == 2u) { // DipToBlack (1) / DipToWhite (2)
        let target_val = select(0.0, 1.0, kind == 2u);
        let dip_col = vec4<f32>(vec3<f32>(target_val), 1.0);
        if (p < 0.5) {
            res = mix_straight_rgba(dip_col, a_px, clamp(1.0 - p * 2.0, 0.0, 1.0));
        } else {
            res = mix_straight_rgba(dip_col, b_px, clamp((p - 0.5) * 2.0, 0.0, 1.0));
        }
    } else if (kind == 3u) { // Wipe (arbitrary direction_deg)
        let rad = radians(dir_deg);
        let cd = cos(rad);
        let sd = sin(rad);
        let nx = f32(gid.x) / max(f32(w), 1.0) - 0.5;
        let ny = f32(gid.y) / max(f32(h), 1.0) - 0.5;
        let max_proj = max(abs(cd) + abs(sd), 1e-4);
        let proj = (nx * cd + ny * sd) / max_proj + 0.5;
        res = select(a_px, b_px, proj <= p);
    } else if (kind == 4u || kind == 5u) { // Slide (4) / Push (5) with arbitrary direction_deg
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
    } else if (kind == 6u || kind == 7u) { // ZoomIn (6) / ZoomOut (7)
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
    } else if (kind == 8u) { // Glitch
        let jitter = i32(round(sin(p * 28.0) * 18.0 * (1.0 - p)));
        let row_j = select(-jitter, jitter, ((gid.y / 12u) % 2u) == 0u);
        let sx = u32(clamp(i32(gid.x) + row_j, 0, i32(w) - 1));
        res = mix_straight_rgba(a_px, unpack_rgba(buf_b[gid.y * w + sx]), p);
    }
    out_pixels[idx] = pack_rgba(res);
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
    vello_targets: Mutex<VelloTargetPool>,
    pipeline_cache: Mutex<PipelineLruCache>,
    tex_copy_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    gauss_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    nv12_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    nv12_to_rgba_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    composite_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    buf_to_tex_pipe: (wgpu::BindGroupLayout, wgpu::ComputePipeline),
    scratch_buffers: Mutex<Option<ReusableBuffers>>,
    /// Menyerialkan setiap operasi publik (upload -> dispatch -> readback) karena semuanya
    /// berbagi `pixel_buf`/`aux_buf`; tanpa ini thread paralel bisa saling menimpa frame.
    op_lock: Mutex<()>,
    readback_count: AtomicU64,
    noise_seed: AtomicU32,
}
impl WgpuShaderRunner {
    pub fn shared() -> Option<&'static Self> {
        static RUNNER: OnceLock<Option<WgpuShaderRunner>> = OnceLock::new();
        RUNNER.get_or_init(Self::try_init).as_ref()
    }

    /// Backwards-compatible alias for [`Self::shared`].
    pub fn global() -> Option<&'static Self> {
        Self::shared()
    }

    /// Creates a fresh isolated headless `WgpuShaderRunner` with its own `wgpu::Device`,
    /// `wgpu::Queue`, `vello::Renderer`, `VelloTargetPool`, `PipelineLruCache`, and
    /// `ReusableBuffers` without touching the global `OnceLock` singleton.
    pub fn new_headless() -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = block_on_sync(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("Failed to request wgpu adapter: {e:?}"))?;
        let features = adapter.features();
        let maybe_features = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        let limits = adapter.limits();
        let (device, queue) = block_on_sync(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rona_render_wgpu"),
            required_features: features & maybe_features,
            required_limits: limits,
            ..Default::default()
        }))
        .map_err(|e| format!("Failed to request wgpu device: {e:?}"))?;
        Self::from_device_queue(device, queue)
    }

    /// Creates an isolated `WgpuShaderRunner` sharing an existing `wgpu::Device` and `wgpu::Queue`
    /// (e.g. from `egui_wgpu`).
    pub fn from_device_queue(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, String> {
        let vello_renderer = vello::Renderer::new(
            &device,
            vello::RendererOptions {
                use_cpu: false,
                antialiasing_support: vello::AaSupport::area_only(),
                num_init_threads: None,
                pipeline_cache: None,
            },
        )
        .map_err(|e| format!("Failed to initialize Vello renderer: {e}"))?;

        let tex_copy_pipe = Self::build_tex_copy_pipeline(&device);
        let gauss_pipe = Self::build_gauss_pipeline(&device);
        let nv12_pipe = Self::build_nv12_pipeline(&device);
        let nv12_to_rgba_pipe = Self::build_nv12_to_rgba_pipeline(&device);
        let composite_pipe = Self::build_composite_pipeline(&device);
        let buf_to_tex_pipe = Self::build_buf_to_tex_pipeline(&device);

        Ok(Self {
            device,
            queue,
            vello_renderer: Mutex::new(vello_renderer),
            vello_targets: Mutex::new(VelloTargetPool::new()),
            pipeline_cache: Mutex::new(PipelineLruCache::new()),
            tex_copy_pipe,
            gauss_pipe,
            nv12_pipe,
            nv12_to_rgba_pipe,
            composite_pipe,
            buf_to_tex_pipe,
            scratch_buffers: Mutex::new(None),
            op_lock: Mutex::new(()),
            readback_count: AtomicU64::new(0),
            noise_seed: AtomicU32::new(1),
        })
    }

    fn try_init() -> Option<Self> {
        Self::new_headless().ok()
    }

    /// Jumlah readback GPU->CPU pada thread saat ini (berguna untuk profiling & regresi tes paralel).
    pub fn thread_readback_count() -> u64 {
        THREAD_READBACK_COUNT.with(|c| c.get())
    }

    /// Jumlah total readback GPU->CPU sejak runner diinisialisasi.
    pub fn readback_count(&self) -> u64 {
        self.readback_count.load(Ordering::Relaxed)
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Melepas scratch buffer VRAM, target tekstur Vello, dan cache pipeline saat OS
    /// meminta pengurangan memori (mis. `onTrimMemory` di Android atau backgrounding).
    pub fn trim_scratch_buffers(&self) {
        let _op = self.lock_op();
        if let Ok(mut guard) = self.scratch_buffers.lock() {
            *guard = None;
        }
        if let Ok(mut pool) = self.vello_targets.lock() {
            pool.targets.clear();
        }
        if let Ok(mut pcache) = self.pipeline_cache.lock() {
            pcache.entries.clear();
        }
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

    fn build_composite_pipeline(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_gpu_composite"),
            source: wgpu::ShaderSource::Wgsl(COMPOSITE_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rona_composite_bgl"),
            entries: &[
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
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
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
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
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
            label: Some("rona_composite_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rona_composite_pipe"),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        (bgl, pipeline)
    }

    fn build_buf_to_tex_pipeline(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_buf_to_tex"),
            source: wgpu::ShaderSource::Wgsl(BUF_TO_TEX_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rona_buf_to_tex_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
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
            label: Some("rona_buf_to_tex_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rona_buf_to_tex_pipe"),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        (bgl, pipeline)
    }

    fn build_nv12_to_rgba_pipeline(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_nv12_to_rgba"),
            source: wgpu::ShaderSource::Wgsl(NV12_TO_RGBA_WGSL.into()),
        });
        let storage_ro = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let storage_rw = wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let uniform = wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rona_nv12_to_rgba_bgl"),
            entries: &[storage_ro, storage_rw, uniform],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rona_nv12_to_rgba_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rona_nv12_to_rgba_pipe"),
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        (bgl, pipeline)
    }

    fn build_nv12_pipeline(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::ComputePipeline) {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_rgba_to_nv12"),
            source: wgpu::ShaderSource::Wgsl(RGBA_TO_NV12_WGSL.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rona_nv12_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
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
            label: Some("rona_nv12_pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("rona_nv12_pipe"),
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
                has_dynamic_offset: true,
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
            let src_a_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_src_a_buf"),
                size: needed,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            // Alokasikan f32_buf_a/b secara lazy hanya saat efek Blur/MotionBlur/Glow aktif
            // agar menghemat ~265 MB VRAM pada 4K dan aman terhadap batas storage buffer Android (128 MB).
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
            let accum_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_accum_buf"),
                size: needed,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_readback"),
                size: needed,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let make_ring = |label: &'static str| {
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: needed,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            };
            let readback_ring = [make_ring("rona_rb_ring_0"), make_ring("rona_rb_ring_1")];
            *guard = Some(ReusableBuffers {
                capacity: needed,
                pixel_buf,
                aux_buf,
                accum_buf,
                src_a_buf,
                tr_save_buf: None,
                f32_buf_a: None,
                f32_buf_b: None,
                param_buf,
                extra_buf,
                readback,
                readback_ring,
            });
        }
        Ok(())
    }

    fn ensure_f32_buffers(&self, bufs: &mut ReusableBuffers) {
        let f32_size = bufs.capacity * 4;
        if bufs.f32_buf_a.is_none() {
            bufs.f32_buf_a = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_f32_a"),
                size: f32_size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
        }
        if bufs.f32_buf_b.is_none() {
            bufs.f32_buf_b = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_f32_b"),
                size: f32_size,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
        }
    }

    fn get_or_compile_pipeline(
        &self,
        wgsl_source: &str,
        has_extra_binding: bool,
        has_aux_binding: bool,
        has_src_a_binding: bool,
    ) -> Arc<(wgpu::BindGroupLayout, wgpu::ComputePipeline)> {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        wgsl_source.hash(&mut hasher);
        let binding_flags = (u8::from(has_extra_binding))
            | (u8::from(has_aux_binding) << 1)
            | (u8::from(has_src_a_binding) << 2);
        let key = PipelineKey {
            source_hash: hasher.finish(),
            source_len: wgsl_source.len(),
            binding_flags,
        };

        if let Ok(mut guard) = self.pipeline_cache.lock() {
            if let Some(entry) = guard.get(key) {
                return entry;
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
        if has_src_a_binding {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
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
            guard.insert(key, Arc::clone(&entry));
        }
        entry
    }

    fn readback_pixel_buf(&self, out: &mut [u8], needed: u64) -> Result<(), String> {
        THREAD_READBACK_COUNT.with(|c| c.set(c.get() + 1));
        self.readback_count.fetch_add(1, Ordering::Relaxed);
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

    /// Merender `vello::Scene` ke tekstur Vello lalu merekam pass unpremultiply->`pixel_buf`
    /// langsung ke `encoder` yang sama (menggunakan `SLOT_TEX_COPY` agar bisa di-batch dalam 1 `queue.submit`).
    fn encode_vello_into_pixel_buf(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        bufs: &ReusableBuffers,
        scene: &vello::Scene,
        w: u32,
        h: u32,
        base_color: vello::peniko::Color,
    ) -> Result<(), String> {
        let mut target_pool = self
            .vello_targets
            .lock()
            .map_err(|_| "Vello target pool lock poisoned".to_string())?;
        let target_view = target_pool.get_or_create(&self.device, w, h);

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
                    target_view,
                    &vello::RenderParams {
                        base_color,
                        width: w,
                        height: h,
                        antialiasing_method: vello::AaConfig::Area,
                    },
                )
                .map_err(|e| format!("Vello render error: {e}"))?;
        }

        let u_off = SLOT_TEX_COPY * UNIFORM_STRIDE;
        let dims: [f32; 4] = [w as f32, h as f32, 0.0, 0.0];
        self.queue
            .write_buffer(&bufs.param_buf, u_off, bytemuck::cast_slice(&dims));
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_tex_copy_bg"),
            layout: &self.tex_copy_pipe.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(target_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bufs.pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &bufs.param_buf,
                        offset: u_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rona_tex_copy_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.tex_copy_pipe.1);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        Ok(())
    }

    fn render_vello_into_pixel_buf(
        &self,
        scene: &vello::Scene,
        w: u32,
        h: u32,
        base_color: vello::peniko::Color,
    ) -> Result<(), String> {
        let mut target_pool = self
            .vello_targets
            .lock()
            .map_err(|_| "Vello target pool lock poisoned".to_string())?;
        let target_view = target_pool.get_or_create(&self.device, w, h);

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
                    target_view,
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
                        resource: wgpu::BindingResource::TextureView(target_view),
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
        self.render_vello_into_pixel_buf(scene, w, h, base_color)?;
        if !post_filters.is_empty() {
            self.dispatch_filters_in_place(w, h, needed, post_filters)?;
        }

        let mut out = vec![0u8; needed as usize];
        self.readback_pixel_buf(&mut out, needed)?;
        Ok(out)
    }

    /// Merender `vello::Scene` langsung di GPU lalu mengonversi ke NV12 (BT.709 / BT.601 TV-range)
    /// di GPU sebelum readback (`w * h * 3 / 2` byte — 62.5% lebih kecil dari RGBA8).
    /// Mensyaratkan `width % 4 == 0 && height % 2 == 0`.
    pub fn render_vello_scene_nv12(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: vello::peniko::Color,
        post_filters: &[FilterEffect],
        bt709: bool,
    ) -> Result<Vec<u8>, String> {
        let w = width.max(4);
        let h = height.max(2);
        if w % 4 != 0 || h % 2 != 0 {
            return Err(format!("NV12 requires width % 4 == 0 and height % 2 == 0, got {w}x{h}"));
        }
        let rgba_bytes = (w as u64) * (h as u64) * 4;
        let nv12_bytes = (w as u64) * (h as u64) * 3 / 2;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(rgba_bytes)?;
        self.render_vello_into_pixel_buf(scene, w, h, base_color)?;
        if !post_filters.is_empty() {
            self.dispatch_filters_in_place(w, h, rgba_bytes, post_filters)?;
        }

        // Dispatch 2 pass (Y plane & UV plane) dalam satu CommandEncoder ke aux_buf, lalu readback nv12_bytes saja.
        THREAD_READBACK_COUNT.with(|c| c.set(c.get() + 1));
        self.readback_count.fetch_add(1, Ordering::Relaxed);
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;

        let bt_flag = if bt709 { 1.0_f32 } else { 0.0_f32 };
        let y_params: [f32; 4] = [w as f32, h as f32, bt_flag, 0.0];
        let uv_params: [f32; 4] = [w as f32, h as f32, bt_flag, 1.0];
        self.queue
            .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&y_params));
        self.queue
            .write_buffer(&bufs.param_buf, UNIFORM_STRIDE, bytemuck::cast_slice(&uv_params));

        let make_bg = |offset: u64| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_nv12_bg"),
                layout: &self.nv12_pipe.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: bufs.pixel_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: bufs.aux_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &bufs.param_buf,
                            offset,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            })
        };
        let bg_y = make_bg(0);
        let bg_uv = make_bg(UNIFORM_STRIDE);

        let w4 = w / 4;
        let h2 = h / 2;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_nv12_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_y_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.nv12_pipe.1);
            pass.set_bind_group(0, &bg_y, &[]);
            pass.dispatch_workgroups((w4 + 7) / 8, (h + 7) / 8, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_uv_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.nv12_pipe.1);
            pass.set_bind_group(0, &bg_uv, &[]);
            pass.dispatch_workgroups((w4 + 7) / 8, (h2 + 7) / 8, 1);
        }
        encoder.copy_buffer_to_buffer(&bufs.aux_buf, 0, &bufs.readback, 0, nv12_bytes);
        self.queue.submit(Some(encoder.finish()));

        let slice = bufs.readback.slice(..nv12_bytes);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("wgpu poll error: {e:?}"))?;
        rx.recv()
            .map_err(|e| format!("WGSL nv12 readback recv error: {e}"))?
            .map_err(|e| format!("WGSL nv12 map_async error: {e:?}"))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("WGSL nv12 get_mapped_range error: {e:?}"))?;
        let out = data.to_vec();
        drop(data);
        bufs.readback.unmap();
        Ok(out)
    }

    // =========================================================================
    // GPU Layer Accumulator (0 Mid-Frame Readback Render-Graph) & Async NV12
    // =========================================================================

    fn blend_mode_to_u32(mode: rona_core::BlendMode) -> u32 {
        match mode {
            rona_core::BlendMode::Normal => 0,
            rona_core::BlendMode::Multiply => 1,
            rona_core::BlendMode::Screen => 2,
            rona_core::BlendMode::Overlay => 3,
            rona_core::BlendMode::Darken => 4,
            rona_core::BlendMode::Lighten => 5,
            rona_core::BlendMode::ColorDodge => 6,
            rona_core::BlendMode::ColorBurn => 7,
            rona_core::BlendMode::HardLight => 8,
            rona_core::BlendMode::SoftLight => 9,
            rona_core::BlendMode::Difference => 10,
            rona_core::BlendMode::Exclusion => 11,
            rona_core::BlendMode::Hue => 12,
            rona_core::BlendMode::Saturation => 13,
            rona_core::BlendMode::Color => 14,
            rona_core::BlendMode::Luminosity => 15,
            rona_core::BlendMode::PlusLighter => 16,
        }
    }

    /// Merekam pass komposit `pixel_buf` -> `accum_buf` ke `encoder` yang sudah ada
    /// menggunakan `SLOT_COMPOSITE` (memungkinkan 1 `queue.submit()` per langkah render).
    fn encode_composite_pixel_over_accum(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        bufs: &ReusableBuffers,
        w: u32,
        h: u32,
        opacity: f32,
        mode_id: u32,
        clear_rgba: [f32; 4],
    ) {
        let u_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
        let params: [f32; 4] = [w as f32, h as f32, opacity, mode_id as f32];
        self.queue
            .write_buffer(&bufs.param_buf, u_off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&bufs.extra_buf, u_off, bytemuck::cast_slice(&clear_rgba));
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_comp_bg"),
            layout: &self.composite_pipe.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bufs.accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bufs.pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &bufs.param_buf,
                        offset: u_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &bufs.extra_buf,
                        offset: u_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("rona_comp_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.composite_pipe.1);
        pass.set_bind_group(0, &bg, &[]);
        pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
    }

    fn dispatch_composite_pixel_over_accum(
        &self,
        w: u32,
        h: u32,
        opacity: f32,
        mode_id: u32,
        clear_rgba: [f32; 4],
    ) -> Result<(), String> {
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_comp_enc"),
            });
        self.encode_composite_pixel_over_accum(&mut encoder, bufs, w, h, opacity, mode_id, clear_rgba);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Mengunggah frame RGBA8 langsung ke `accum_buf` di VRAM (bypass Vello 100% untuk frame video polos).
    pub fn gpu_accum_upload_rgba(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        if (rgba.len() as u64) < needed {
            return Err("RGBA buffer too small for gpu_accum_upload_rgba".to_string());
        }
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        self.queue
            .write_buffer(&bufs.accum_buf, 0, &rgba[..needed as usize]);
        Ok(())
    }

    /// Mengunggah frame NV12 langsung dari decoder hardware (Android `MediaCodec` / Windows `MediaFoundation`)
    /// lalu mengonversinya ke straight-RGBA8 di `accum_buf` lewat GPU compute shader (0 konversi CPU).
    pub fn gpu_accum_upload_nv12(
        &self,
        nv12: &[u8],
        width: u32,
        height: u32,
        bt709: bool,
        tv_range: bool,
    ) -> Result<(), String> {
        let w = width.max(2) & !1;
        let h = height.max(2) & !1;
        let rgba_bytes = (w as u64) * (h as u64) * 4;
        let nv12_bytes = (w as u64) * (h as u64) * 3 / 2;
        if (nv12.len() as u64) < nv12_bytes {
            return Err("NV12 buffer too small for gpu_accum_upload_nv12".to_string());
        }
        let _op = self.lock_op();
        self.ensure_scratch_buffers(rgba_bytes)?;
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;

        // Pad ke kelipatan 4 byte agar array<u32> aman di akhir buffer
        let aligned_len = ((nv12_bytes as usize) + 3) & !3;
        if nv12.len() >= aligned_len {
            self.queue.write_buffer(&bufs.aux_buf, 0, &nv12[..aligned_len]);
        } else {
            self.queue.write_buffer(&bufs.aux_buf, 0, &nv12[..nv12_bytes as usize]);
        }
        let params: [f32; 4] = [
            w as f32,
            h as f32,
            if bt709 { 1.0 } else { 0.0 },
            if tv_range { 1.0 } else { 0.0 },
        ];
        self.queue
            .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&params));
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_nv12_to_rgba_bg"),
            layout: &self.nv12_to_rgba_pipe.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bufs.aux_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bufs.accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &bufs.param_buf,
                        offset: 0,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_nv12_to_rgba_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_to_rgba_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.nv12_to_rgba_pipe.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Mengunggah frame RGBA8 langsung ke GPU (bypass Vello), menerapkan `filters` in-place bila ada,
    /// lalu menimpa `accum_buf` (`replace_accum = true`) atau mengkompositkannya ke `accum_buf` (0 readback).
    #[allow(clippy::too_many_arguments)]
    pub fn gpu_accum_upload_filtered_rgba(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
        filters: &[FilterEffect],
        replace_accum: bool,
        blend_mode: rona_core::BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        if (rgba.len() as u64) < needed {
            return Err("RGBA buffer too small for gpu_accum_upload_filtered_rgba".to_string());
        }
        if replace_accum && filters.is_empty() {
            return self.gpu_accum_upload_rgba(rgba, w, h);
        }
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_mut().ok_or("Scratch buffers missing")?;
        self.queue
            .write_buffer(&bufs.pixel_buf, 0, &rgba[..needed as usize]);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_upload_filtered_enc"),
            });
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, bufs, w, h, needed, filters);
        }
        if replace_accum {
            encoder.copy_buffer_to_buffer(&bufs.pixel_buf, 0, &bufs.accum_buf, 0, needed);
        } else {
            self.encode_composite_pixel_over_accum(
                &mut encoder,
                bufs,
                w,
                h,
                opacity,
                Self::blend_mode_to_u32(blend_mode),
                [0.0; 4],
            );
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Menyimpan isi `accum_buf` saat ini ke buffer cadangan VRAM (`tr_save_buf`) sebelum merender sub-plan transisi.
    pub fn gpu_accum_save_for_transition(&self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_mut().ok_or("Scratch buffers missing")?;
        if bufs.tr_save_buf.is_none() {
            bufs.tr_save_buf = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rona_tr_save_buf"),
                size: bufs.capacity,
                usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let save_buf = bufs.tr_save_buf.as_ref().unwrap();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_save_accum_enc"),
            });
        encoder.copy_buffer_to_buffer(&bufs.accum_buf, 0, save_buf, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Mengembalikan isi `accum_buf` dari `tr_save_buf` di VRAM setelah kedua sisi transisi selesai dirender.
    pub fn gpu_accum_restore_after_transition(&self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let save_buf = bufs
            .tr_save_buf
            .as_ref()
            .ok_or("Transition save buffer missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_restore_accum_enc"),
            });
        encoder.copy_buffer_to_buffer(save_buf, 0, &bufs.accum_buf, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Mengunggah frame RGBA mentah langsung ke slot transisi VRAM (`src_a_buf` untuk A, `aux_buf` untuk B).
    pub fn gpu_transition_upload_slot_rgba(
        &self,
        is_a: bool,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        if (rgba.len() as u64) < needed {
            return Err("Transition slot RGBA buffer too small".to_string());
        }
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let dst = if is_a { &bufs.src_a_buf } else { &bufs.aux_buf };
        self.queue.write_buffer(dst, 0, &rgba[..needed as usize]);
        Ok(())
    }

    /// Menyalin hasil komposisi sub-plan di `accum_buf` langsung ke slot transisi VRAM (`src_a_buf` atau `aux_buf`), 0 readback.
    pub fn gpu_transition_capture_accum_to_slot(
        &self,
        is_a: bool,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let dst = if is_a { &bufs.src_a_buf } else { &bufs.aux_buf };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_capture_accum_enc"),
            });
        encoder.copy_buffer_to_buffer(&bufs.accum_buf, 0, dst, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Merender `vello::Scene` sub-klip transisi langsung ke slot VRAM (`src_a_buf` atau `aux_buf`), 0 readback.
    pub fn gpu_transition_render_scene_to_slot(
        &self,
        is_a: bool,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: vello::peniko::Color,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        self.render_vello_into_pixel_buf(scene, w, h, base_color)?;
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let dst = if is_a { &bufs.src_a_buf } else { &bufs.aux_buf };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_tr_capture_scene_enc"),
            });
        encoder.copy_buffer_to_buffer(&bufs.pixel_buf, 0, dst, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Menginisialisasi `accum_buf` di VRAM dengan `base_color_rgba` (0 CPU readback).
    pub fn gpu_accum_begin(&self, width: u32, height: u32, base_color_rgba: [u8; 4]) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let clear = [
            base_color_rgba[0] as f32 / 255.0,
            base_color_rgba[1] as f32 / 255.0,
            base_color_rgba[2] as f32 / 255.0,
            base_color_rgba[3] as f32 / 255.0,
        ];
        self.dispatch_composite_pixel_over_accum(w, h, 1.0, 99, clear)
    }

    /// Merender `vello::Scene` (dan opsional `filters`) lalu mengkompositkannya ke atas `accum_buf`
    /// dalam 1 `CommandEncoder` / `queue.submit()` (0 readback).
    #[allow(clippy::too_many_arguments)]
    pub fn gpu_accum_composite_vello_scene(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        filters: &[FilterEffect],
        blend_mode: rona_core::BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_mut().ok_or("Scratch buffers missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_vello_enc"),
            });
        self.encode_vello_into_pixel_buf(
            &mut encoder,
            bufs,
            scene,
            w,
            h,
            vello::peniko::Color::TRANSPARENT,
        )?;
        if !filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, bufs, w, h, needed, filters);
        }
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            bufs,
            w,
            h,
            opacity,
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Merender latar belakang blur (`BlurredSource` / `Image`/`Video` blur) di resolusi downsample
    /// `bw x bh`, menerapkan Gaussian Blur di GPU, lalu melakukan bilinear upsample + komposit
    /// langsung ke `accum_buf` (`out_w x out_h`) dalam 1 `CommandEncoder` (0 CPU readback!).
    #[allow(clippy::too_many_arguments)]
    pub fn gpu_accum_composite_blurred_bg(
        &self,
        scene: &vello::Scene,
        bw: u32,
        bh: u32,
        out_w: u32,
        out_h: u32,
        blur_radius: f32,
        opacity: f32,
    ) -> Result<(), String> {
        let bw = bw.max(1);
        let bh = bh.max(1);
        let ow = out_w.max(1);
        let oh = out_h.max(1);
        let out_bytes = (ow as u64) * (oh as u64) * 4;
        let bg_bytes = (bw as u64) * (bh as u64) * 4;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(out_bytes.max(bg_bytes))?;
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_mut().ok_or("Scratch buffers missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_blurred_bg_enc"),
            });
        self.encode_vello_into_pixel_buf(
            &mut encoder,
            bufs,
            scene,
            bw,
            bh,
            vello::peniko::Color::TRANSPARENT,
        )?;
        let blur_filter = [FilterEffect::Blur {
            radius: blur_radius,
        }];
        self.encode_filters_in_place(&mut encoder, bufs, bw, bh, bg_bytes, &blur_filter);
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            bufs,
            ow,
            oh,
            opacity.clamp(0.0, 1.0),
            98,
            [bw as f32, bh as f32, 0.0, 0.0],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Menerapkan `filters` Adjustment Layer langsung pada `accum_buf` di VRAM dalam 1 `CommandEncoder` (0 readback),
    /// lalu menggabungkannya kembali ke `accum_buf` sesuai `opacity` dan `blend_mode`.
    #[allow(clippy::too_many_arguments)]
    pub fn gpu_accum_apply_adjustment(
        &self,
        width: u32,
        height: u32,
        filters: &[FilterEffect],
        blend_mode: rona_core::BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        if filters.is_empty() || opacity <= 0.004 {
            return Ok(());
        }
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_mut().ok_or("Scratch buffers missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_adj_enc"),
            });
        encoder.copy_buffer_to_buffer(&bufs.accum_buf, 0, &bufs.pixel_buf, 0, needed);
        self.encode_filters_in_place(&mut encoder, bufs, w, h, needed, filters);
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            bufs,
            w,
            h,
            opacity.clamp(0.0, 1.0),
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Menjalankan compute shader WGSL `ShaderEffect` langsung pada `accum_buf` di VRAM (0 readback).
    #[allow(clippy::too_many_arguments)]
    pub fn gpu_accum_apply_shader_effect(
        &self,
        width: u32,
        height: u32,
        wgsl_source: &str,
        time: f32,
        mix: f32,
        extra: &[f32; 16],
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let has_extra = wgsl_source.contains("@binding(2)");
        let has_aux = wgsl_source.contains("@binding(3)");
        let pipe = self.get_or_compile_pipeline(wgsl_source, has_extra, has_aux, false);
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;

        let params: [f32; 4] = [w as f32, h as f32, time, mix];
        self.queue
            .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&params));
        if has_extra {
            self.queue
                .write_buffer(&bufs.extra_buf, 0, bytemuck::cast_slice(extra));
        }

        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: bufs.pixel_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &bufs.param_buf,
                    offset: 0,
                    size: std::num::NonZeroU64::new(16),
                }),
            },
        ];
        if has_extra {
            entries.push(wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &bufs.extra_buf,
                    offset: 0,
                    size: std::num::NonZeroU64::new(64),
                }),
            });
        }
        if has_aux {
            entries.push(wgpu::BindGroupEntry {
                binding: 3,
                resource: bufs.aux_buf.as_entire_binding(),
            });
        }
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_accum_shader_bg"),
            layout: &pipe.0,
            entries: &entries,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_shader_enc"),
            });
        // Copy accum_buf -> pixel_buf (dan aux_buf bila shader membaca binding(3))
        encoder.copy_buffer_to_buffer(&bufs.accum_buf, 0, &bufs.pixel_buf, 0, needed);
        if has_aux {
            encoder.copy_buffer_to_buffer(&bufs.accum_buf, 0, &bufs.aux_buf, 0, needed);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_accum_shader_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipe.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        encoder.copy_buffer_to_buffer(&bufs.pixel_buf, 0, &bufs.accum_buf, 0, needed);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Menjalankan shader transisi + opsional filter di GPU lalu mengkompositkannya ke `accum_buf` di VRAM (0 readback).
    #[allow(clippy::too_many_arguments)]
    pub fn gpu_accum_composite_transition(
        &self,
        buf_a: &[u8],
        buf_b: &[u8],
        width: u32,
        height: u32,
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        custom_wgsl: Option<&str>,
        post_filters: &[FilterEffect],
        blend_mode: rona_core::BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        if buf_a.len() < needed as usize || buf_b.len() < needed as usize {
            return Err("Transition buffer too small".to_string());
        }
        self.gpu_transition_upload_slot_rgba(true, buf_a, w, h)?;
        self.gpu_transition_upload_slot_rgba(false, buf_b, w, h)?;
        self.gpu_accum_composite_transition_from_vram(
            w,
            h,
            kind,
            progress,
            direction_deg,
            custom_wgsl,
            post_filters,
            blend_mode,
            opacity,
        )
    }

    /// Menjalankan shader transisi langsung dari `src_a_buf` (klip A) dan `aux_buf` (klip B) yang sudah
    /// berada di VRAM, menerapkan `post_filters`, lalu mengkompositkannya ke `accum_buf` (0 readback).
    #[allow(clippy::too_many_arguments)]
    pub fn gpu_accum_composite_transition_from_vram(
        &self,
        width: u32,
        height: u32,
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        custom_wgsl: Option<&str>,
        post_filters: &[FilterEffect],
        blend_mode: rona_core::BlendMode,
        opacity: f32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let custom_direct = kind == TransitionKind::CustomWgsl
            && custom_wgsl.is_some_and(|s| s.contains("@binding(3)"));
        let wgsl = if custom_direct {
            custom_wgsl.unwrap()
        } else {
            TRANSITION_COMPUTE_WGSL
        };
        let has_src_a = !custom_direct || wgsl.contains("@binding(4)");
        let pipe = self.get_or_compile_pipeline(wgsl, true, true, has_src_a);
        let custom_1buf = if kind == TransitionKind::CustomWgsl && !custom_direct {
            custom_wgsl.filter(|s| !s.trim().is_empty()).map(|custom_src| {
                let has_extra = custom_src.contains("@binding(2)");
                (has_extra, self.get_or_compile_pipeline(custom_src, has_extra, false, false))
            })
        } else {
            None
        };
        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_mut().ok_or("Scratch buffers missing")?;

        let tr_off = SLOT_TRANSITION * UNIFORM_STRIDE;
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
        let params: [f32; 4] = [w as f32, h as f32, kind_id, progress.clamp(0.0, 1.0)];
        let mut extra = [0.0_f32; 16];
        extra[0] = direction_deg;
        self.queue
            .write_buffer(&bufs.param_buf, tr_off, bytemuck::cast_slice(&params));
        self.queue
            .write_buffer(&bufs.extra_buf, tr_off, bytemuck::cast_slice(&extra));
        let bg_entries_5 = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: bufs.pixel_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &bufs.param_buf,
                    offset: tr_off,
                    size: std::num::NonZeroU64::new(16),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &bufs.extra_buf,
                    offset: tr_off,
                    size: std::num::NonZeroU64::new(64),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: bufs.aux_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: bufs.src_a_buf.as_entire_binding(),
            },
        ];
        let entries_slice: &[wgpu::BindGroupEntry<'_>] = if has_src_a {
            &bg_entries_5
        } else {
            &bg_entries_5[..4]
        };
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_accum_tr_bg"),
            layout: &pipe.0,
            entries: entries_slice,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_tr_enc"),
            });
        if !has_src_a {
            encoder.copy_buffer_to_buffer(&bufs.src_a_buf, 0, &bufs.pixel_buf, 0, needed);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_accum_tr_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipe.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        if let Some((has_extra, custom_pipe)) = custom_1buf {
            let c_off = SLOT_CUSTOM_TR * UNIFORM_STRIDE;
            let c_params: [f32; 4] = [w as f32, h as f32, 0.0, progress.clamp(0.0, 1.0)];
            self.queue
                .write_buffer(&bufs.param_buf, c_off, bytemuck::cast_slice(&c_params));
            let mut bg_entries = vec![
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bufs.pixel_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &bufs.param_buf,
                        offset: c_off,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ];
            if has_extra {
                bg_entries.push(wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &bufs.extra_buf,
                        offset: tr_off,
                        size: std::num::NonZeroU64::new(64),
                    }),
                });
            }
            let c_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_accum_tr_custom_1buf_bg"),
                layout: &custom_pipe.0,
                entries: &bg_entries,
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_accum_tr_custom_1buf_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&custom_pipe.1);
            pass.set_bind_group(0, &c_bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        if !post_filters.is_empty() {
            self.encode_filters_in_place(&mut encoder, bufs, w, h, needed, post_filters);
        }
        self.encode_composite_pixel_over_accum(
            &mut encoder,
            bufs,
            w,
            h,
            opacity,
            Self::blend_mode_to_u32(blend_mode),
            [0.0; 4],
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Menulis `accum_buf` langsung ke `wgpu::TextureView` (`rgba8unorm` premultiplied) — 0 total CPU readback!
    pub fn gpu_accum_copy_to_texture_view(
        &self,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let params: [f32; 4] = [w as f32, h as f32, 1.0, 0.0];
        self.queue
            .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&params));
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_buf_to_tex_bg"),
            layout: &self.buf_to_tex_pipe.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: bufs.accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(target_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &bufs.param_buf,
                        offset: 0,
                        size: std::num::NonZeroU64::new(16),
                    }),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_buf_to_tex_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_buf_to_tex_pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.buf_to_tex_pipe.1);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Membaca hasil akhir `accum_buf` sebagai RGBA8 (1 readback tunggal di akhir frame).
    pub fn gpu_accum_finish_rgba(&self, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let _op = self.lock_op();
        THREAD_READBACK_COUNT.with(|c| c.set(c.get() + 1));
        self.readback_count.fetch_add(1, Ordering::Relaxed);
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_accum_rb_enc"),
            });
        encoder.copy_buffer_to_buffer(&bufs.accum_buf, 0, &bufs.readback, 0, needed);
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
            .map_err(|e| format!("WGSL accum readback recv error: {e}"))?
            .map_err(|e| format!("WGSL accum map_async error: {e:?}"))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("WGSL accum get_mapped_range error: {e:?}"))?;
        let out = data.to_vec();
        drop(data);
        bufs.readback.unmap();
        Ok(out)
    }

    /// Menjadwalkan konversi NV12 + async copy ke `readback_ring[slot]` TANPA memblokir `device.poll(Wait)`.
    /// Panggil `collect_nv12_async(ticket)` setelah frame berikutnya disubmit untuk overlap GPU-CPU.
    pub fn submit_nv12_async(
        &self,
        slot: usize,
        from_accum: bool,
        scene_opt: Option<(&vello::Scene, vello::peniko::Color)>,
        width: u32,
        height: u32,
        bt709: bool,
    ) -> Result<AsyncNv12Ticket, String> {
        let slot_idx = slot & 1;
        let w = width.max(4);
        let h = height.max(2);
        if w % 4 != 0 || h % 2 != 0 {
            return Err(format!("NV12 requires width % 4 == 0 and height % 2 == 0, got {w}x{h}"));
        }
        let rgba_bytes = (w as u64) * (h as u64) * 4;
        let nv12_bytes = (w as u64) * (h as u64) * 3 / 2;
        let _op = self.lock_op();
        self.ensure_scratch_buffers(rgba_bytes)?;
        if let Some((scene, base_color)) = scene_opt {
            self.render_vello_into_pixel_buf(scene, w, h, base_color)?;
        }

        THREAD_READBACK_COUNT.with(|c| c.set(c.get() + 1));
        self.readback_count.fetch_add(1, Ordering::Relaxed);
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;

        let src_buf = if from_accum { &bufs.accum_buf } else { &bufs.pixel_buf };
        let bt_flag = if bt709 { 1.0_f32 } else { 0.0_f32 };
        let y_params: [f32; 4] = [w as f32, h as f32, bt_flag, 0.0];
        let uv_params: [f32; 4] = [w as f32, h as f32, bt_flag, 1.0];
        self.queue
            .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&y_params));
        self.queue
            .write_buffer(&bufs.param_buf, UNIFORM_STRIDE, bytemuck::cast_slice(&uv_params));

        let make_bg = |offset: u64| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_nv12_async_bg"),
                layout: &self.nv12_pipe.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: src_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: bufs.aux_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &bufs.param_buf,
                            offset,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            })
        };
        let bg_y = make_bg(0);
        let bg_uv = make_bg(UNIFORM_STRIDE);

        let w4 = w / 4;
        let h2 = h / 2;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_nv12_async_enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_async_y"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.nv12_pipe.1);
            pass.set_bind_group(0, &bg_y, &[]);
            pass.dispatch_workgroups((w4 + 7) / 8, (h + 7) / 8, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("rona_nv12_async_uv"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.nv12_pipe.1);
            pass.set_bind_group(0, &bg_uv, &[]);
            pass.dispatch_workgroups((w4 + 7) / 8, (h2 + 7) / 8, 1);
        }
        encoder.copy_buffer_to_buffer(
            &bufs.aux_buf,
            0,
            &bufs.readback_ring[slot_idx],
            0,
            nv12_bytes,
        );
        let submission_index = self.queue.submit(Some(encoder.finish()));

        let slice = bufs.readback_ring[slot_idx].slice(..nv12_bytes);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::Poll);
        Ok(AsyncNv12Ticket {
            slot: slot_idx,
            nv12_bytes,
            submission_index,
            rx,
        })
    }

    /// Mengambil hasil byte NV12 dari tiket async yang sudah disubmit sebelumnya.
    pub fn collect_nv12_async(&self, ticket: AsyncNv12Ticket) -> Result<Vec<u8>, String> {
        let guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_ref().ok_or("Scratch buffers missing")?;
        let rb = &bufs.readback_ring[ticket.slot & 1];
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(ticket.submission_index),
                timeout: None,
            })
            .map_err(|e| format!("wgpu async poll error: {e:?}"))?;
        ticket
            .rx
            .recv()
            .map_err(|e| format!("WGSL async nv12 recv error: {e}"))?
            .map_err(|e| format!("WGSL async nv12 map_async error: {e:?}"))?;
        let slice = rb.slice(..ticket.nv12_bytes);
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("WGSL async nv12 mapped_range error: {e:?}"))?;
        let out = data.to_vec();
        drop(data);
        rb.unmap();
        Ok(out)
    }

    /// Merender `vello::Scene` langsung ke `wgpu::TextureView` yang sudah ada (zero-alloc & zero-copy).
    pub fn render_vello_scene_into_texture_view(
        &self,
        scene: &vello::Scene,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        base_color: [f64; 4],
    ) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        let to_u8 = |c: f64| -> u8 { (c.clamp(0.0, 1.0) * 255.0).round() as u8 };
        let color = vello::peniko::Color::from_rgba8(
            to_u8(base_color[0]),
            to_u8(base_color[1]),
            to_u8(base_color[2]),
            to_u8(base_color[3]),
        );

        let _op = self.lock_op();
        let mut renderer = self
            .vello_renderer
            .lock()
            .map_err(|_| "Vello renderer lock poisoned".to_string())?;
        renderer
            .render_to_texture(
                &self.device,
                &self.queue,
                scene,
                target_view,
                &vello::RenderParams {
                    base_color: color,
                    width: w,
                    height: h,
                    antialiasing_method: vello::AaConfig::Area,
                },
            )
            .map_err(|e| format!("Vello render error: {e}"))?;

        Ok(())
    }

    /// Merender `vello::Scene` langsung ke `wgpu::Texture` (`Rgba8Unorm`) baru di GPU tanpa readback CPU (zero-copy).
    pub fn render_vello_scene_to_texture(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: [f64; 4],
    ) -> Result<wgpu::Texture, String> {
        let w = width.max(1);
        let h = height.max(1);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rona_vello_output_texture"),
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
        self.render_vello_scene_into_texture_view(scene, &view, w, h, base_color)?;
        Ok(texture)
    }

    /// Merender luminance mask (Vello + optional blur + RGB->Alpha luminance pass) seluruhnya di GPU.
    pub fn render_vello_scene_luminance_mask_rgba(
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
        self.render_vello_into_pixel_buf(scene, w, h, base_color)?;
        if !post_filters.is_empty() {
            self.dispatch_filters_in_place(w, h, needed, post_filters)?;
        }
        // Dispatch GPU op == 6u (Luminance-to-Alpha) pada pixel_buf
        {
            let guard = self
                .scratch_buffers
                .lock()
                .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
            let bufs = guard.as_ref().unwrap();
            let params: [f32; 4] = [w as f32, h as f32, 6.0, 0.0];
            let extra = [0.0_f32; 16];
            self.queue
                .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&params));
            self.queue
                .write_buffer(&bufs.extra_buf, 0, bytemuck::cast_slice(&extra));
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_lum_mask_bg"),
                layout: &self.gauss_pipe.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: bufs.pixel_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &bufs.param_buf,
                            offset: 0,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &bufs.extra_buf,
                            offset: 0,
                            size: std::num::NonZeroU64::new(64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: bufs.f32_buf_a.as_ref().unwrap().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: bufs.f32_buf_b.as_ref().unwrap().as_entire_binding(),
                    },
                ],
            });
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_lum_mask_enc"),
                });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_lum_mask_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.gauss_pipe.1);
                pass.set_bind_group(0, &bg, &[0, 0]);
                pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            self.queue.submit(Some(encoder.finish()));
        }
        let mut out = vec![0u8; needed as usize];
        self.readback_pixel_buf(&mut out, needed)?;
        Ok(out)
    }

    /// Merender `vello::Scene` dan langsung menjalankan `post_filters` pada GPU tanpa readback CPU perantara.
    pub fn render_vello_scene_with_filters_rgba(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: vello::peniko::Color,
        post_filters: &[FilterEffect],
    ) -> Result<Vec<u8>, String> {
        self.render_vello_scene_rgba(scene, width, height, base_color, post_filters)
    }

    /// Merender `vello::Scene` lalu langsung menjalankan compute shader WGSL kustom di GPU tanpa readback perantara.
    #[allow(clippy::too_many_arguments)]
    pub fn render_vello_scene_with_compute_rgba(
        &self,
        scene: &vello::Scene,
        width: u32,
        height: u32,
        base_color: vello::peniko::Color,
        wgsl_source: &str,
        time: f32,
        mix: f32,
        extra_uniforms: &[f32; 16],
    ) -> Result<Vec<u8>, String> {
        let w = width.max(1);
        let h = height.max(1);
        let needed = (w as u64) * (h as u64) * 4;
        let has_extra = wgsl_source.contains("@binding(2)");
        let cached = self.get_or_compile_pipeline(wgsl_source, has_extra, false, false);
        let (bgl, pipeline) = (&cached.0, &cached.1);

        let _op = self.lock_op();
        self.ensure_scratch_buffers(needed)?;
        self.render_vello_into_pixel_buf(scene, w, h, base_color)?;
        {
            let guard = self
                .scratch_buffers
                .lock()
                .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
            let bufs = guard.as_ref().unwrap();

            let params: [f32; 4] = [w as f32, h as f32, time, mix];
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
                label: Some("rona_wgsl_chain_bg"),
                layout: bgl,
                entries: &bg_entries,
            });

            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_wgsl_chain_enc"),
                });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_wgsl_chain_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &bg, &[]);
                pass.dispatch_workgroups((w + 7) / 8, (h + 7) / 8, 1);
            }
            self.queue.submit(Some(encoder.finish()));
        }

        let mut out = vec![0u8; needed as usize];
        self.readback_pixel_buf(&mut out, needed)?;
        Ok(out)
    }

    fn dispatch_filters_in_place(
        &self,
        w: u32,
        h: u32,
        needed: u64,
        filters: &[FilterEffect],
    ) -> Result<(), String> {
        let mut guard = self
            .scratch_buffers
            .lock()
            .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
        let bufs = guard.as_mut().ok_or("Scratch buffers missing")?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_flt_batch_enc"),
            });
        self.encode_filters_in_place(&mut encoder, bufs, w, h, needed, filters);
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Merekam seluruh pass `FilterEffect` pada `pixel_buf` ke dalam `encoder` yang sudah ada
    /// (menggunakan slot uniform `0..MAX_FILTER_BATCH_PASSES`). Jika melebihi kapasitas batch,
    /// otomatis melakukan flush chunk tengah dan melanjutkan di `encoder` pemanggil.
    fn encode_filters_in_place(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        bufs: &mut ReusableBuffers,
        w: u32,
        h: u32,
        needed: u64,
        filters: &[FilterEffect],
    ) {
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
                FilterEffect::Noise { amount, monochrome } if *amount > 0.005 => {
                    let mut ex = [0.0_f32; 16];
                    ex[0] = if *monochrome { 1.0 } else { 0.0 };
                    ex[1] = (self.noise_seed.fetch_add(1, Ordering::Relaxed) & 0x00FF_FFFF) as f32;
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 12.0, amount.clamp(0.0, 1.0) * 0.25],
                        extra: ex,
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
                FilterEffect::ChromaKey {
                    color,
                    similarity,
                    smoothness,
                    spill,
                } => {
                    if let Some([r, g, b, _]) = parse_hex_rgba(color) {
                        let mut ex = [0.0_f32; 16];
                        ex[0] = r as f32 / 255.0;
                        ex[1] = g as f32 / 255.0;
                        ex[2] = b as f32 / 255.0;
                        ex[3] = smoothness.max(0.001);
                        ex[4] = spill.clamp(0.0, 1.0);
                        all_passes.push(GpuPass::Standard {
                            params: [w as f32, h as f32, 15.0, similarity.clamp(0.0, 1.0)],
                            extra: ex,
                        });
                    }
                }
                FilterEffect::Lut3D {
                    asset_rel_path,
                    intensity,
                } if *intensity > 0.005 => {
                    let mut ex = [0.0_f32; 16];
                    let lower = asset_rel_path.to_ascii_lowercase();
                    if lower.contains("cool") || lower.contains("cyber") || lower.contains("blue") {
                        ex[0] = -0.35;
                        ex[1] = 0.65;
                        ex[2] = 0.90;
                        ex[3] = 1.12;
                    } else if lower.contains("warm")
                        || lower.contains("vintage")
                        || lower.contains("golden")
                    {
                        ex[0] = 0.85;
                        ex[1] = 0.55;
                        ex[2] = 0.35;
                        ex[3] = 1.08;
                    } else {
                        ex[0] = 0.55;
                        ex[1] = 0.60;
                        ex[2] = 0.65;
                        ex[3] = 1.10;
                    }
                    all_passes.push(GpuPass::Standard {
                        params: [w as f32, h as f32, 16.0, intensity.clamp(0.0, 1.0)],
                        extra: ex,
                    });
                }
                _ => {}
            }
        }

        if all_passes.is_empty() {
            return;
        }

        let cached = self.get_or_compile_pipeline(FILTER_COMPUTE_WGSL, true, true, false);
        let (bgl, pipeline) = (&cached.0, &cached.1);
        let (gauss_bgl, gauss_pipeline) = (&self.gauss_pipe.0, &self.gauss_pipe.1);
        let wg_x = (w + 7) / 8;
        let wg_y = (h + 7) / 8;
        let mut src_in_pixel = true;

        if all_passes.iter().any(|p| matches!(p, GpuPass::Gauss { .. })) {
            self.ensure_f32_buffers(bufs);
        }
        let chunks: Vec<&[GpuPass]> = all_passes.chunks(MAX_FILTER_BATCH_PASSES).collect();
        let last_chunk_idx = chunks.len().saturating_sub(1);
        for (ci, chunk) in chunks.into_iter().enumerate() {
            let mut gauss_bg_a_to_b: Option<wgpu::BindGroup> = None;
            let mut gauss_bg_b_to_a: Option<wgpu::BindGroup> = None;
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
                        let bg = if *src_is_a {
                            gauss_bg_a_to_b.get_or_insert_with(|| {
                                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("rona_gauss_bg_ab"),
                                    layout: gauss_bgl,
                                    entries: &[
                                        wgpu::BindGroupEntry {
                                            binding: 0,
                                            resource: bufs.pixel_buf.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 1,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &bufs.param_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(16),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 2,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &bufs.extra_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(64),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 3,
                                            resource: bufs.f32_buf_a.as_ref().unwrap().as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 4,
                                            resource: bufs.f32_buf_b.as_ref().unwrap().as_entire_binding(),
                                        },
                                    ],
                                })
                            })
                        } else {
                            gauss_bg_b_to_a.get_or_insert_with(|| {
                                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("rona_gauss_bg_ba"),
                                    layout: gauss_bgl,
                                    entries: &[
                                        wgpu::BindGroupEntry {
                                            binding: 0,
                                            resource: bufs.pixel_buf.as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 1,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &bufs.param_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(16),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 2,
                                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                                buffer: &bufs.extra_buf,
                                                offset: 0,
                                                size: std::num::NonZeroU64::new(64),
                                            }),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 3,
                                            resource: bufs.f32_buf_b.as_ref().unwrap().as_entire_binding(),
                                        },
                                        wgpu::BindGroupEntry {
                                            binding: 4,
                                            resource: bufs.f32_buf_a.as_ref().unwrap().as_entire_binding(),
                                        },
                                    ],
                                })
                            })
                        };
                        let dyn_off = u_off as u32;
                        let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("rona_gauss_pass"),
                            timestamp_writes: None,
                        });
                        cpass.set_pipeline(gauss_pipeline);
                        cpass.set_bind_group(0, &*bg, &[dyn_off, dyn_off]);
                        cpass.dispatch_workgroups(wg_x, wg_y, 1);
                    }
                }
            }
            if !src_in_pixel {
                encoder.copy_buffer_to_buffer(&bufs.aux_buf, 0, &bufs.pixel_buf, 0, needed);
                src_in_pixel = true;
            }
            if ci < last_chunk_idx {
                let finished = std::mem::replace(
                    encoder,
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("rona_flt_batch_cont_enc"),
                        }),
                );
                self.queue.submit(Some(finished.finish()));
            }
        }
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

    /// Menjalankan daftar `FilterEffect` pada slice RGBA8 read-only di GPU tanpa `.clone()` CPU perantara.
    pub fn run_filters_rgba_to_vec(
        &self,
        src_rgba: &[u8],
        width: u32,
        height: u32,
        filters: &[FilterEffect],
    ) -> Result<Vec<u8>, String> {
        let needed = (width as u64) * (height as u64) * 4;
        if width == 0 || height == 0 || src_rgba.len() < needed as usize {
            return Err("Buffer RGBA terlalu kecil untuk filter GPU".to_string());
        }
        if filters.is_empty() {
            return Ok(src_rgba[..needed as usize].to_vec());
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
                .write_buffer(&bufs.pixel_buf, 0, &src_rgba[..needed as usize]);
        }
        self.dispatch_filters_in_place(width, height, needed, filters)?;
        let mut out = vec![0u8; needed as usize];
        self.readback_pixel_buf(&mut out, needed)?;
        Ok(out)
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
        self.run_transition_with_filters_rgba(
            buf_a,
            buf_b,
            width,
            height,
            kind,
            progress,
            direction_deg,
            custom_wgsl,
            &[],
        )
    }

    /// Menjalankan `TransitionKind` dan `post_filters` secara berantai di GPU tanpa readback perantara.
    #[allow(clippy::too_many_arguments)]
    pub fn run_transition_with_filters_rgba(
        &self,
        buf_a: &[u8],
        buf_b: &[u8],
        width: u32,
        height: u32,
        kind: TransitionKind,
        progress: f32,
        direction_deg: f32,
        custom_wgsl: Option<&str>,
        post_filters: &[FilterEffect],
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
        let has_src_a = !custom_direct || shader_src.contains("@binding(4)");
        let cached = self.get_or_compile_pipeline(shader_src, true, true, has_src_a);
        {
            let guard = self
                .scratch_buffers
                .lock()
                .map_err(|_| "WGSL scratch lock poisoned".to_string())?;
            let bufs = guard.as_ref().unwrap();
            if has_src_a {
                self.queue
                    .write_buffer(&bufs.src_a_buf, 0, &buf_a[..needed as usize]);
            } else {
                self.queue
                    .write_buffer(&bufs.pixel_buf, 0, &buf_a[..needed as usize]);
            }
            self.queue
                .write_buffer(&bufs.aux_buf, 0, &buf_b[..needed as usize]);
            let params: [f32; 4] = [width as f32, height as f32, kind_id, progress.clamp(0.0, 1.0)];
            let mut extra = [0.0_f32; 16];
            extra[0] = direction_deg;
            self.queue
                .write_buffer(&bufs.param_buf, 0, bytemuck::cast_slice(&params));
            self.queue
                .write_buffer(&bufs.extra_buf, 0, bytemuck::cast_slice(&extra));
            let mut bg_entries = vec![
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
            ];
            if has_src_a {
                bg_entries.push(wgpu::BindGroupEntry {
                    binding: 4,
                    resource: bufs.src_a_buf.as_entire_binding(),
                });
            }
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_tr_bg"),
                layout: &cached.0,
                entries: &bg_entries,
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
        if !post_filters.is_empty() {
            self.dispatch_filters_in_place(width, height, needed, post_filters)?;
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
        let cached = self.get_or_compile_pipeline(wgsl_source, has_extra, false, false);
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

/// Validates a WGSL compute shader's basic structure (`@compute`, `@workgroup_size`, `fn main`,
/// balanced delimiters) and, when a GPU device is available, compiles it via
/// `wgpu::Device::create_shader_module` inside a validation error scope.
pub fn validate_wgsl_shader(source: &str) -> Result<(), String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("WGSL shader source is empty".to_string());
    }
    if !trimmed.contains("@compute") {
        return Err("WGSL compute shader must declare a @compute entry point".to_string());
    }
    if !trimmed.contains("@workgroup_size") {
        return Err("WGSL compute shader must specify @workgroup_size(...)".to_string());
    }
    if !trimmed.contains("fn main") {
        return Err("WGSL compute shader must define a `fn main` entry point".to_string());
    }

    // Check balanced braces/parentheses/brackets while ignoring WGSL comments.
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut depth_brace = 0i32;
    let mut depth_paren = 0i32;
    let mut depth_bracket = 0i32;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err("WGSL shader contains an unterminated block comment".to_string());
            }
            continue;
        }
        match bytes[i] {
            b'{' => depth_brace += 1,
            b'}' => {
                depth_brace -= 1;
                if depth_brace < 0 {
                    return Err("WGSL shader has an unmatched closing '}'".to_string());
                }
            }
            b'(' => depth_paren += 1,
            b')' => {
                depth_paren -= 1;
                if depth_paren < 0 {
                    return Err("WGSL shader has an unmatched closing ')'".to_string());
                }
            }
            b'[' => depth_bracket += 1,
            b']' => {
                depth_bracket -= 1;
                if depth_bracket < 0 {
                    return Err("WGSL shader has an unmatched closing ']'".to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    if depth_brace != 0 || depth_paren != 0 || depth_bracket != 0 {
        return Err(format!(
            "WGSL shader has unbalanced delimiters (braces={depth_brace}, parens={depth_paren}, brackets={depth_bracket})"
        ));
    }

    if let Some(runner) = WgpuShaderRunner::shared() {
        let scope = runner.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _module = runner
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("rona_wgsl_validate"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        if let Some(err) = block_on_sync(scope.pop()) {
            return Err(format!("WGSL compilation error: {err}"));
        }
    }

    Ok(())
}
