//! Native `wgpu::Surface` presenter for zero-readback live viewport rendering.
//!
//! Shared across Desktop (Tauri v2 window HWND/NSView behind transparent WebView)
//! and Web/WASM (`<canvas>` WebGPU/WebGL2 target). Renders `RenderContext` output
//! into a persistent GPU-resident `Rgba8Unorm` storage texture and blits it onto
//! the swapchain at the exact viewport & scene rectangle with zero CPU readback.

use crate::context::{RenderConfig, RenderContext, RenderError};
use bytemuck::{Pod, Zeroable};

/// Parameters controlling where and how the rendered canvas is blitted onto the `wgpu::Surface`.
/// GPU-ready analytical SDF handle descriptor rendered directly in the swapchain fragment pass
/// for silky-smooth, zero-artifact anti-aliasing on circles, pills, rotate icon, and pivot ring.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, Pod, Zeroable)]
pub struct GizmoHandleGpu {
    /// `[center_x_px, center_y_px, rotation_rad, kind]`
    /// kind: `0.0` = corner circle, `1.0` = edge pill, `2.0` = rotate disc+icon, `3.0` = pivot ring,
    /// `4.0` = corner square, `5.0` = corner rounded square.
    pub geom: [f32; 4],
    /// `[half_w_or_r_px, half_h_px, corner_radius_px, stroke_width_px]`
    pub size: [f32; 4],
    /// Fill color (sRGB `0..=1` RGBA).
    pub fill: [f32; 4],
    /// Stroke color (sRGB `0..=1` RGBA).
    pub stroke: [f32; 4],
}

pub const MAX_SDF_GIZMO_HANDLES: usize = 16;

#[derive(Debug, Clone, Copy)]
pub struct PresentParams {
    /// Physical pixel rectangle `[x, y, w, h]` of the viewport pane inside the window.
    /// Everything outside this rectangle is cleared to `stage_bg_rgba` so canvas never
    /// bleeds under surrounding UI panels.
    pub viewport_rect: [f32; 4],
    /// Physical pixel rectangle `[x, y, w, h]` of the document canvas inside the window.
    pub scene_rect: [f32; 4],
    /// Physical pixel rectangle `[x, y, w, h]` covered by `canvas_tex` (defaults to `scene_rect` when empty).
    pub canvas_rect: [f32; 4],
    /// Document background fill color in sRGB `0.0..=1.0` RGBA.
    pub scene_bg_rgba: [f32; 4],
    /// Stage backdrop fill color in sRGB `0.0..=1.0` RGBA (default `#09090b`).
    pub stage_bg_rgba: [f32; 4],
    /// Device pixel ratio (`window.devicePixelRatio`) for crisp 16px CSS dot grid.
    pub dpr: f32,
    /// When `false` (e.g. Launcher view active), clears the entire surface to `stage_bg_rgba`.
    pub show_canvas: bool,
    /// When `true`, composites the GPU-rendered Vello gizmo overlay texture over `viewport_rect`
    /// in the exact same swapchain pass as the scene (0-frame desync).
    pub show_overlay: bool,
    /// Analytical SDF gizmo handles drawn directly in the swapchain pass (silky-smooth AA, zero tile glitch).
    pub handles: [GizmoHandleGpu; MAX_SDF_GIZMO_HANDLES],
    /// Active count in `handles` (`0..=MAX_SDF_GIZMO_HANDLES`).
    pub handle_count: u32,
}

impl Default for PresentParams {
    fn default() -> Self {
        Self {
            viewport_rect: [0.0, 0.0, 1.0, 1.0],
            scene_rect: [0.0, 0.0, 1.0, 1.0],
            canvas_rect: [0.0, 0.0, 0.0, 0.0],
            scene_bg_rgba: [14.0 / 255.0, 19.0 / 255.0, 31.0 / 255.0, 1.0],
            stage_bg_rgba: [9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0, 1.0],
            dpr: 1.0,
            show_canvas: false,
            show_overlay: false,
            handles: [GizmoHandleGpu::default(); MAX_SDF_GIZMO_HANDLES],
            handle_count: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BlitUniforms {
    viewport_rect: [f32; 4],
    scene_rect: [f32; 4],
    canvas_rect: [f32; 4],
    scene_bg: [f32; 4],
    stage_bg: [f32; 4],
    /// `[dpr, is_srgb_surface (0/1), show_canvas (0/1), has_texture (0/1)]`
    flags: [f32; 4],
    /// `[has_overlay (0/1), handle_count, 0.0, 0.0]`
    overlay_flags: [f32; 4],
    handles: [GizmoHandleGpu; MAX_SDF_GIZMO_HANDLES],
}

const SURFACE_BLIT_WGSL: &str = r#"
struct GizmoHandleGpu {
    geom: vec4<f32>,
    size: vec4<f32>,
    fill: vec4<f32>,
    stroke: vec4<f32>,
};

struct BlitUniforms {
    viewport_rect: vec4<f32>,
    scene_rect: vec4<f32>,
    canvas_rect: vec4<f32>,
    scene_bg: vec4<f32>,
    stage_bg: vec4<f32>,
    flags: vec4<f32>,
    overlay_flags: vec4<f32>,
    handles: array<GizmoHandleGpu, 16>,
};

fn sdf_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn sdf_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

fn sdf_rotate_icon(p: vec2<f32>, dpr: f32) -> f32 {
    let r = 4.8 * dpr;
    let a0 = -2.6703538; // -0.85 * PI
    let a1 = 2.1362830;  //  0.68 * PI
    let ang = atan2(p.y, p.x);
    var d_arc: f32;
    if (ang >= a0 && ang <= a1) {
        d_arc = abs(length(p) - r);
    } else {
        let p0 = vec2<f32>(cos(a0), sin(a0)) * r;
        let p1 = vec2<f32>(cos(a1), sin(a1)) * r;
        d_arc = min(length(p - p0), length(p - p1));
    }
    let d_a = sdf_segment(p, vec2<f32>(-4.5, -5.0) * dpr, vec2<f32>(-4.5, -1.5) * dpr);
    let d_b = sdf_segment(p, vec2<f32>(-4.5, -1.5) * dpr, vec2<f32>(-1.0, -1.5) * dpr);
    return min(d_arc, min(d_a, d_b)) - 0.72 * dpr;
}

fn composite_sdf_handles(base: vec3<f32>, p: vec2<f32>, dpr: f32) -> vec3<f32> {
    var col = base;
    let count = u32(clamp(u.overlay_flags.y, 0.0, 16.0));
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let h = u.handles[i];
        let kind = h.geom.w;
        let center = h.geom.xy;
        let rot = h.geom.z;
        let cs = cos(-rot);
        let sn = sin(-rot);
        let dp = p - center;
        let lp = vec2<f32>(dp.x * cs - dp.y * sn, dp.x * sn + dp.y * cs);
        let sw = max(h.size.w, 0.0);

        var d: f32 = 1e6;
        var d_sh: f32 = 1e6;
        let sp = lp - vec2<f32>(0.0, 1.0 * dpr);
        let dp_sh = dp - vec2<f32>(0.0, 1.0 * dpr);

        if (kind < 0.5) {
            // 0: corner circle
            d = length(dp) - h.size.x;
            d_sh = length(dp_sh) - h.size.x;
        } else if (kind < 1.5) {
            // 1: edge pill
            d = sdf_rounded_box(lp, vec2<f32>(h.size.x, h.size.y), h.size.z);
            d_sh = sdf_rounded_box(sp, vec2<f32>(h.size.x, h.size.y), h.size.z);
        } else if (kind < 2.5) {
            // 2: rotate disc + icon
            d = length(dp) - h.size.x;
            d_sh = length(dp_sh) - h.size.x;
        } else if (kind < 3.5) {
            // 3: pivot ring + center dot
            let outer_r = h.size.x;
            let inner_r = h.size.y;
            let ring_d = abs(length(dp) - outer_r) - sw * 0.5;
            let dot_d = length(dp) - inner_r;
            let ring_sh = abs(length(dp_sh) - outer_r) - (sw * 0.5 + 0.5 * dpr);
            let sh_a = (1.0 - smoothstep(-0.6, 2.2 * dpr, ring_sh)) * 0.42;
            col = mix(col, vec3<f32>(0.0), sh_a);
            let fg_a = (1.0 - smoothstep(-0.65, 0.65, min(ring_d, dot_d))) * h.fill.a;
            col = mix(col, h.fill.rgb, fg_a);
            continue;
        } else {
            // 4/5: square / rounded square
            d = sdf_rounded_box(lp, vec2<f32>(h.size.x, h.size.y), h.size.z);
            d_sh = sdf_rounded_box(sp, vec2<f32>(h.size.x, h.size.y), h.size.z);
        }

        // Soft analytical drop shadow (ring-only shadow when fill is transparent, e.g. Rotate handle)
        if (h.fill.a > 0.01) {
            let sh_a = (1.0 - smoothstep(-0.5, 2.8 * dpr, d_sh)) * 0.34;
            col = mix(col, vec3<f32>(0.0), sh_a);
        } else if (sw > 0.01) {
            let ring_sh = abs(d_sh) - sw * 0.5;
            let sh_a = (1.0 - smoothstep(-0.5, 2.0 * dpr, ring_sh)) * 0.38;
            col = mix(col, vec3<f32>(0.0), sh_a);
        }

        // Fill (smooth sub-pixel AA)
        let fill_a = (1.0 - smoothstep(-0.65, 0.65, d)) * h.fill.a;
        col = mix(col, h.fill.rgb, fill_a);

        // Stroke (smooth sub-pixel AA centered on edge)
        if (sw > 0.01 && h.stroke.a > 0.001) {
            let sd = abs(d) - sw * 0.5;
            let stroke_a = (1.0 - smoothstep(-0.65, 0.65, sd)) * h.stroke.a;
            col = mix(col, h.stroke.rgb, stroke_a);
        }

        // Rotate arrow icon inside rotate ring (subtle shadow halo for readability over bright fills)
        if (kind >= 1.5 && kind < 2.5) {
            let id_sh = sdf_rotate_icon(dp_sh, dpr);
            let icon_sh_a = (1.0 - smoothstep(-0.5, 1.8 * dpr, id_sh)) * 0.42;
            col = mix(col, vec3<f32>(0.0), icon_sh_a);
            let id = sdf_rotate_icon(dp, dpr);
            let icon_a = 1.0 - smoothstep(-0.6, 0.6, id);
            col = mix(col, vec3<f32>(1.0), icon_a);
        }
    }
    return col;
}

@group(0) @binding(0) var canvas_tex: texture_2d<f32>;
@group(0) @binding(1) var canvas_sampler: sampler;
@group(0) @binding(2) var<uniform> u: BlitUniforms;
@group(0) @binding(3) var overlay_tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var out: VsOut;
    let x = f32((vid << 1u) & 2u) * 2.0 - 1.0;
    let y = 1.0 - f32(vid & 2u) * 2.0;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    return out;
}

fn srgb_to_linear_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn maybe_linear(rgb: vec3<f32>, is_srgb: f32) -> vec3<f32> {
    if (is_srgb > 0.5) {
        return vec3<f32>(
            srgb_to_linear_ch(rgb.x),
            srgb_to_linear_ch(rgb.y),
            srgb_to_linear_ch(rgb.z)
        );
    }
    return rgb;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.pos.xy;
    let dpr = max(u.flags.x, 1.0);
    let is_srgb = u.flags.y;
    let show_canvas = u.flags.z > 0.5;
    let has_tex = u.flags.w > 0.5;

    var color = u.stage_bg.rgb;

    if (show_canvas) {
        let vx0 = u.viewport_rect.x;
        let vy0 = u.viewport_rect.y;
        let vx1 = vx0 + max(u.viewport_rect.z, 0.0);
        let vy1 = vy0 + max(u.viewport_rect.w, 0.0);

        if (p.x >= vx0 && p.x <= vx1 && p.y >= vy0 && p.y <= vy1) {
            // Subtle 16px CSS dot grid (#27272a) matching ViewportStage backdrop
            let local = (p - vec2<f32>(vx0, vy0)) / dpr;
            let cell = fract(local / 16.0) * 16.0 - vec2<f32>(8.0, 8.0);
            if (dot(cell, cell) <= 0.85) {
                color = vec3<f32>(39.0 / 255.0, 39.0 / 255.0, 42.0 / 255.0);
            }

            let sx0 = u.scene_rect.x;
            let sy0 = u.scene_rect.y;
            let sw = u.scene_rect.z;
            let sh = u.scene_rect.w;
            if (sw > 0.5 && sh > 0.5 && p.x >= sx0 && p.x <= sx0 + sw && p.y >= sy0 && p.y <= sy0 + sh) {
                color = u.scene_bg.rgb;
                let cx0 = u.canvas_rect.x;
                let cy0 = u.canvas_rect.y;
                let cw = u.canvas_rect.z;
                let ch = u.canvas_rect.w;
                if (has_tex && cw > 0.5 && ch > 0.5 && p.x >= cx0 && p.x <= cx0 + cw && p.y >= cy0 && p.y <= cy0 + ch) {
                    let uv = clamp((p - vec2<f32>(cx0, cy0)) / vec2<f32>(cw, ch), vec2<f32>(0.0), vec2<f32>(1.0));
                    let tex_dims = vec2<f32>(textureDimensions(canvas_tex, 0));
                    let foot_x = tex_dims.x / max(cw, 1.0);
                    let foot_y = tex_dims.y / max(ch, 1.0);
                    var tex = vec4<f32>(0.0);
                    if (foot_x <= 1.25 && foot_y <= 1.25) {
                        tex = textureSampleLevel(canvas_tex, canvas_sampler, uv, 0.0);
                    } else {
                        let nx = select(1, clamp(i32(ceil(foot_x * 0.6)), 2, 4), foot_x > 1.25);
                        let ny = select(1, clamp(i32(ceil(foot_y * 0.6)), 2, 4), foot_y > 1.25);
                        let du = 1.0 / max(cw, 1.0);
                        let dv = 1.0 / max(ch, 1.0);
                        for (var iy: i32 = 0; iy < ny; iy = iy + 1) {
                            let oy = (f32(iy) + 0.5) / f32(ny) - 0.5;
                            for (var ix: i32 = 0; ix < nx; ix = ix + 1) {
                                let ox = (f32(ix) + 0.5) / f32(nx) - 0.5;
                                let suv = clamp(uv + vec2<f32>(ox * du, oy * dv), vec2<f32>(0.0), vec2<f32>(1.0));
                                tex = tex + textureSampleLevel(canvas_tex, canvas_sampler, suv, 0.0);
                            }
                        }
                        tex = tex / f32(nx * ny);
                    }
                    // Vello / render_to_texture outputs premultiplied RGBA8
                    color = clamp(tex.rgb + color * (1.0 - tex.a), vec3<f32>(0.0), vec3<f32>(1.0));
                }
            }

            if (u.overlay_flags.x > 0.5) {
                let vw = max(vx1 - vx0, 1.0);
                let vh = max(vy1 - vy0, 1.0);
                let ov_uv = clamp((p - vec2<f32>(vx0, vy0)) / vec2<f32>(vw, vh), vec2<f32>(0.0), vec2<f32>(1.0));
                let ov = textureSampleLevel(overlay_tex, canvas_sampler, ov_uv, 0.0);
                // Vello `render_to_texture` outputs straight (unpremultiplied) RGBA8 (`rgba_sep`)
                color = clamp(mix(color, ov.rgb, clamp(ov.a, 0.0, 1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
            }

            if (u.overlay_flags.y > 0.5) {
                color = composite_sdf_handles(color, p, dpr);
            }
        }
    }

    return vec4<f32>(maybe_linear(color, is_srgb), 1.0);
}
"#;

struct TexSlot {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

struct CachedRamFrame {
    texture: wgpu::Texture,
    last_used: u64,
    byte_size: usize,
}

/// After Effects-style GPU RAM Preview Cache: stores rendered canvas frames keyed by
/// `(revision, width, height, view_rect)` and frame index with LRU memory eviction.
#[cfg(not(target_arch = "wasm32"))]
struct PendingReadback {
    frame_idx: u64,
    revision: u64,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    buffer: wgpu::Buffer,
    ready: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct RamPreviewCache {
    revision: u64,
    width: u32,
    height: u32,
    view_rect_bits: Option<[u64; 4]>,
    entries: std::collections::BTreeMap<u64, CachedRamFrame>,
    total_bytes: usize,
    max_bytes: usize,
    use_counter: u64,
}

impl RamPreviewCache {
    fn new() -> Self {
        #[cfg(target_arch = "wasm32")]
        let max_bytes = 192 * 1024 * 1024;
        #[cfg(not(target_arch = "wasm32"))]
        let max_bytes = 512 * 1024 * 1024;
        Self {
            revision: 0,
            width: 0,
            height: 0,
            view_rect_bits: None,
            entries: std::collections::BTreeMap::new(),
            total_bytes: 0,
            max_bytes,
            use_counter: 0,
        }
    }

    fn encode_view_rect(rect: Option<[f64; 4]>) -> Option<[u64; 4]> {
        rect.map(|r| [r[0].to_bits(), r[1].to_bits(), r[2].to_bits(), r[3].to_bits()])
    }

    fn matches(&self, revision: u64, width: u32, height: u32, view_rect: Option<[f64; 4]>) -> bool {
        self.revision == revision
            && self.width == width
            && self.height == height
            && self.view_rect_bits == Self::encode_view_rect(view_rect)
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
        self.revision = 0;
        self.width = 0;
        self.height = 0;
        self.view_rect_bits = None;
    }

    fn reset_for(&mut self, revision: u64, width: u32, height: u32, view_rect: Option<[f64; 4]>) {
        self.entries.clear();
        self.total_bytes = 0;
        self.revision = revision;
        self.width = width;
        self.height = height;
        self.view_rect_bits = Self::encode_view_rect(view_rect);
    }

    fn evict_if_needed(&mut self, keep_frame: u64) {
        while self.total_bytes > self.max_bytes && self.entries.len() > 1 {
            let oldest_key = self
                .entries
                .iter()
                .filter(|(&k, _)| k != keep_frame)
                .min_by_key(|(_, v)| v.last_used)
                .map(|(&k, _)| k);
            let Some(k) = oldest_key else { break };
            if let Some(removed) = self.entries.remove(&k) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.byte_size);
            }
        }
    }
}

/// Zero-readback native `wgpu::Surface` presenter that shares its `wgpu::Device` & `wgpu::Queue`
/// with one or more `RenderContext` instances.
pub struct SurfacePresenter {
    _instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    adapter_name: String,
    backend_name: String,
    is_srgb_surface: bool,
    blit_pipeline: wgpu::RenderPipeline,
    blit_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform_buf: wgpu::Buffer,
    canvas_slot: TexSlot,
    overlay_slot: TexSlot,
    blit_bind_group: wgpu::BindGroup,
    has_rendered_frame: bool,
    has_overlay_frame: bool,
    last_canvas_key: Option<(u32, u32, Option<[u64; 4]>)>,
    last_canvas_view_rect: Option<[f64; 4]>,
    ram_cache: RamPreviewCache,
    #[cfg(not(target_arch = "wasm32"))]
    pending_readback: Option<PendingReadback>,
    #[cfg(target_arch = "wasm32")]
    export_surface: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    #[cfg(target_arch = "wasm32")]
    preview_surface: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    #[cfg(target_arch = "wasm32")]
    preview_tex: Option<(TexSlot, wgpu::BindGroup)>,
}

impl SurfacePresenter {
    /// Synchronously creates a `SurfacePresenter` bound to a native window (`tauri::WebviewWindow`, `winit`, etc.).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new_for_window<W>(window: W, width: u32, height: u32) -> Result<Self, RenderError>
    where
        W: Into<wgpu::SurfaceTarget<'static>>,
    {
        crate::gpu::pipelines::block_on_sync(Self::new_for_target_async(window, width, height))
    }

    /// Asynchronously creates a `SurfacePresenter` bound to a native window or web `<canvas>`.
    pub async fn new_for_target_async<W>(
        target: W,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError>
    where
        W: Into<wgpu::SurfaceTarget<'static>>,
    {
        #[allow(unused_mut)]
        let mut instance_desc = wgpu::InstanceDescriptor::new_without_display_handle();
        #[cfg(target_arch = "wasm32")]
        {
            instance_desc.backends = wgpu::Backends::BROWSER_WEBGPU;
        }
        let instance = wgpu::Instance::new(instance_desc);
        let surface = instance
            .create_surface(target)
            .map_err(|e| RenderError::GpuUnavailable(format!("create_surface failed: {e}")))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| {
                RenderError::GpuUnavailable(format!("No surface-compatible wgpu adapter: {e:?}"))
            })?;

        let info = adapter.get_info();
        let adapter_name = info.name.clone();
        let backend_name = format!("{:?}", info.backend);
        tracing::info!(
            "rona-render SurfacePresenter GPU adapter: {} (type={:?}, backend={})",
            adapter_name,
            info.device_type,
            backend_name
        );

        let (device, queue) = match adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("rona_surface_wgpu"),
                required_features: wgpu::Features::empty(),
                required_limits: adapter.limits(),
                memory_hints: Default::default(),
                trace: Default::default(),
                experimental_features: Default::default(),
            })
            .await
        {
            Ok(pair) => pair,
            Err(_) => adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("rona_surface_wgpu_default_limits"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                    trace: Default::default(),
                    experimental_features: Default::default(),
                })
                .await
                .map_err(|e| RenderError::GpuUnavailable(format!("request_device failed: {e}")))?,
        };

        let caps = surface.get_capabilities(&adapter);
        // Prefer non-sRGB BGRA8/RGBA8 so sRGB values from Vello match CSS colors 1:1
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| RenderError::GpuUnavailable("Surface has no supported formats".into()))?;
        let is_srgb_surface = format.is_srgb();

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::Fifo)
        };

        let alpha_mode = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto)
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
            color_space: Default::default(),
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rona_surface_blit_shader"),
            source: wgpu::ShaderSource::Wgsl(SURFACE_BLIT_WGSL.into()),
        });

        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rona_surface_blit_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rona_surface_blit_layout"),
            bind_group_layouts: &[Some(&blit_bgl)],
            immediate_size: 0,
        });

        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rona_surface_blit_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rona_surface_blit_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let init_uniform = BlitUniforms {
            viewport_rect: [0.0, 0.0, width.max(1) as f32, height.max(1) as f32],
            scene_rect: [0.0, 0.0, 0.0, 0.0],
            canvas_rect: [0.0, 0.0, 0.0, 0.0],
            scene_bg: [0.0, 0.0, 0.0, 1.0],
            stage_bg: [9.0 / 255.0, 9.0 / 255.0, 11.0 / 255.0, 1.0],
            flags: [1.0, if is_srgb_surface { 1.0 } else { 0.0 }, 0.0, 0.0],
            overlay_flags: [0.0, 0.0, 0.0, 0.0],
            handles: [GizmoHandleGpu::default(); MAX_SDF_GIZMO_HANDLES],
        };
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_surface_blit_uniforms"),
            size: std::mem::size_of::<BlitUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&init_uniform));

        let canvas_slot = Self::alloc_tex_slot(&device, "rona_surface_canvas_tex", 2, 2);
        let overlay_slot = Self::alloc_tex_slot(&device, "rona_surface_overlay_tex", 2, 2);
        let blit_bind_group = Self::create_blit_bind_group(
            &device,
            &blit_bgl,
            &canvas_slot.view,
            &overlay_slot.view,
            &sampler,
            &uniform_buf,
        );

        Ok(Self {
            _instance: instance,
            surface,
            device,
            queue,
            config,
            adapter_name,
            backend_name,
            is_srgb_surface,
            blit_pipeline,
            blit_bgl,
            sampler,
            uniform_buf,
            canvas_slot,
            overlay_slot,
            blit_bind_group,
            has_rendered_frame: false,
            has_overlay_frame: false,
            last_canvas_key: None,
            last_canvas_view_rect: None,
            ram_cache: RamPreviewCache::new(),
            #[cfg(not(target_arch = "wasm32"))]
            pending_readback: None,
            #[cfg(target_arch = "wasm32")]
            export_surface: None,
            #[cfg(target_arch = "wasm32")]
            preview_surface: None,
            #[cfg(target_arch = "wasm32")]
            preview_tex: None,
        })
    }

    fn alloc_tex_slot(device: &wgpu::Device, label: &str, width: u32, height: u32) -> TexSlot {
        let w = width.max(1);
        let h = height.max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        TexSlot {
            width: w,
            height: h,
            texture,
            view,
        }
    }

    fn create_blit_bind_group(
        device: &wgpu::Device,
        bgl: &wgpu::BindGroupLayout,
        canvas_view: &wgpu::TextureView,
        overlay_view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        uniform_buf: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_surface_blit_bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(canvas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(overlay_view),
                },
            ],
        })
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn backend_name(&self) -> &str {
        &self.backend_name
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Creates a `RenderContext` sharing this presenter's `wgpu::Device` & `wgpu::Queue`
    /// so `render_to_texture` writes directly to `canvas_texture_view` with zero copies.
    pub fn create_render_context(&self, config: RenderConfig) -> Result<RenderContext, RenderError> {
        RenderContext::from_wgpu(self.device.clone(), self.queue.clone(), config)
    }

    /// Resizes the underlying swapchain surface when the host window size changes.
    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.config.width == w && self.config.height == h {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
    }

    /// Ensures the persistent GPU canvas texture matches `(width, height)` and returns its view
    /// ready for `RenderContext::render_to_texture` or `ViewportSession::render_to_texture_scaled`.
    pub fn ensure_canvas_texture(&mut self, width: u32, height: u32) -> &wgpu::TextureView {
        let w = width.max(1);
        let h = height.max(1);
        if self.canvas_slot.width != w || self.canvas_slot.height != h {
            self.canvas_slot = Self::alloc_tex_slot(&self.device, "rona_surface_canvas_tex", w, h);
            self.blit_bind_group = Self::create_blit_bind_group(
                &self.device,
                &self.blit_bgl,
                &self.canvas_slot.view,
                &self.overlay_slot.view,
                &self.sampler,
                &self.uniform_buf,
            );
        }
        self.has_rendered_frame = true;
        &self.canvas_slot.view
    }

    /// Ensures the persistent GPU overlay texture matches `(width, height)` in physical pixels
    /// for atomic Vello gizmo rendering.
    pub fn ensure_overlay_texture(&mut self, width: u32, height: u32) -> &wgpu::TextureView {
        let w = width.max(1);
        let h = height.max(1);
        if self.overlay_slot.width != w || self.overlay_slot.height != h {
            self.overlay_slot =
                Self::alloc_tex_slot(&self.device, "rona_surface_overlay_tex", w, h);
            self.blit_bind_group = Self::create_blit_bind_group(
                &self.device,
                &self.blit_bgl,
                &self.canvas_slot.view,
                &self.overlay_slot.view,
                &self.sampler,
                &self.uniform_buf,
            );
        }
        self.has_overlay_frame = true;
        &self.overlay_slot.view
    }

    /// Explicitly clears `overlay_tex` to transparent `[0,0,0,0]` before Vello writes into it,
    /// eliminating any stale-tile or horizontal streak artifacts during fast drags/zooms.
    pub fn clear_overlay_texture(&self) {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_overlay_clear_encoder"),
            });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rona_overlay_clear_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.overlay_slot.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
        }
        self.queue.submit(Some(encoder.finish()));
    }

    pub fn invalidate_canvas(&mut self) {
        self.has_rendered_frame = false;
        self.last_canvas_key = None;
        self.last_canvas_view_rect = None;
        self.ram_cache.clear();
    }

    pub fn clear_ram_cache(&mut self) {
        self.ram_cache.clear();
    }

    /// Blits a cached GPU RAM Preview frame directly into `canvas_slot` (zero CPU readback).
    /// Returns `true` on cache hit.
    pub fn try_blit_ram_cache(
        &mut self,
        frame_idx: u64,
        revision: u64,
        width: u32,
        height: u32,
        view_rect: Option<[f64; 4]>,
    ) -> bool {
        let w = width.max(1);
        let h = height.max(1);
        if !self.ram_cache.matches(revision, w, h, view_rect) {
            return false;
        }
        if !self.ram_cache.entries.contains_key(&frame_idx) {
            return false;
        }
        let _ = self.ensure_canvas_texture(w, h);
        self.ram_cache.use_counter = self.ram_cache.use_counter.wrapping_add(1);
        let touch = self.ram_cache.use_counter;
        let Some(entry) = self.ram_cache.entries.get_mut(&frame_idx) else {
            return false;
        };
        entry.last_used = touch;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_ram_cache_blit_encoder"),
            });
        encoder.copy_texture_to_texture(
            entry.texture.as_image_copy(),
            self.canvas_slot.texture.as_image_copy(),
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        self.has_rendered_frame = true;
        true
    }

    /// Stores the current `canvas_slot` GPU texture into the RAM Preview Cache for `frame_idx`.
    pub fn store_canvas_in_ram_cache(
        &mut self,
        frame_idx: u64,
        revision: u64,
        width: u32,
        height: u32,
        view_rect: Option<[f64; 4]>,
    ) {
        let w = width.max(1);
        let h = height.max(1);
        if self.canvas_slot.width != w || self.canvas_slot.height != h {
            return;
        }
        let byte_size = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        if byte_size == 0 || byte_size > self.ram_cache.max_bytes / 2 {
            return;
        }
        if !self.ram_cache.matches(revision, w, h, view_rect) {
            self.ram_cache.reset_for(revision, w, h, view_rect);
        }
        self.ram_cache.use_counter = self.ram_cache.use_counter.wrapping_add(1);
        let touch = self.ram_cache.use_counter;

        // Reuse an existing or evicted GPU texture of the same dimensions when possible
        // to avoid per-frame driver VRAM allocation stalls during 60 FPS playback.
        let tex = if let Some(prev) = self.ram_cache.entries.remove(&frame_idx) {
            self.ram_cache.total_bytes = self.ram_cache.total_bytes.saturating_sub(prev.byte_size);
            prev.texture
        } else if self.ram_cache.total_bytes.saturating_add(byte_size) > self.ram_cache.max_bytes
            && !self.ram_cache.entries.is_empty()
        {
            let oldest_key = self
                .ram_cache
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(&k, _)| k);
            if let Some(k) = oldest_key {
                if let Some(recycled) = self.ram_cache.entries.remove(&k) {
                    self.ram_cache.total_bytes =
                        self.ram_cache.total_bytes.saturating_sub(recycled.byte_size);
                    recycled.texture
                } else {
                    self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("rona_ram_preview_frame"),
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    })
                }
            } else {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("rona_ram_preview_frame"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                })
            }
        } else {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("rona_ram_preview_frame"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_ram_cache_store_encoder"),
            });
        encoder.copy_texture_to_texture(
            self.canvas_slot.texture.as_image_copy(),
            tex.as_image_copy(),
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        self.ram_cache.entries.insert(
            frame_idx,
            CachedRamFrame {
                texture: tex,
                last_used: touch,
                byte_size,
            },
        );
        self.ram_cache.total_bytes = self.ram_cache.total_bytes.saturating_add(byte_size);
        self.ram_cache.evict_if_needed(frame_idx);
    }

    /// Returns sorted, coalesced `[start_sec, end_sec]` time intervals cached for `revision`
    /// to power the After Effects-style timeline green bar.
    pub fn ram_cache_ranges(&self, fps: u32, revision: u64) -> Vec<[f64; 2]> {
        if self.ram_cache.revision != revision || self.ram_cache.entries.is_empty() {
            return Vec::new();
        }
        let fps_f = fps.max(1) as f64;
        let mut ranges: Vec<[f64; 2]> = Vec::new();
        let mut run_start: Option<u64> = None;
        let mut run_end: u64 = 0;
        for &idx in self.ram_cache.entries.keys() {
            match run_start {
                None => {
                    run_start = Some(idx);
                    run_end = idx;
                }
                Some(_) if idx <= run_end + 1 => {
                    run_end = idx;
                }
                Some(start) => {
                    ranges.push([start as f64 / fps_f, (run_end + 1) as f64 / fps_f]);
                    run_start = Some(idx);
                    run_end = idx;
                }
            }
        }
        if let Some(start) = run_start {
            ranges.push([start as f64 / fps_f, (run_end + 1) as f64 / fps_f]);
        }
        ranges
    }

    /// Returns `true` if `frame_idx` is already resident in Tier-1 VRAM cache for `(revision, width, height, view_rect)`.
    pub fn has_ram_cache_frame(
        &self,
        frame_idx: u64,
        revision: u64,
        width: u32,
        height: u32,
        view_rect: Option<[f64; 4]>,
    ) -> bool {
        let w = width.max(1);
        let h = height.max(1);
        self.ram_cache.matches(revision, w, h, view_rect)
            && self.ram_cache.entries.contains_key(&frame_idx)
    }

    /// Uploads decompressed RGBA8 bytes (from Tier-2 Compressed RAM or Tier-3 Disk/OPFS cache)
    /// directly into `canvas_slot` and promotes it back into Tier-1 VRAM cache.
    pub fn upload_rgba_to_canvas_and_ram_cache(
        &mut self,
        frame_idx: u64,
        revision: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> bool {
        let w = width.max(1);
        let h = height.max(1);
        let expected = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        if rgba.len() < expected {
            return false;
        }
        let _ = self.ensure_canvas_texture(w, h);
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.canvas_slot.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba[..expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.has_rendered_frame = true;
        self.store_canvas_in_ram_cache(frame_idx, revision, w, h, None);
        true
    }

    /// Schedules a non-blocking GPU -> staging buffer copy of the current `canvas_slot`
    /// so completed frames can be asynchronously compressed into Tier-2 RAM / Tier-3 Disk Cache
    /// without stalling playback.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn schedule_canvas_readback(&mut self, frame_idx: u64, revision: u64) {
        if self.pending_readback.is_some() || !self.has_rendered_frame {
            return;
        }
        let w = self.canvas_slot.width;
        let h = self.canvas_slot.height;
        if w == 0 || h == 0 {
            return;
        }
        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let buf_size = (padded_bpr as u64) * (h as u64);

        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_async_cache_readback_buf"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_async_cache_readback_encoder"),
            });
        encoder.copy_texture_to_buffer(
            self.canvas_slot.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ready_cb = std::sync::Arc::clone(&ready);
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            if res.is_ok() {
                ready_cb.store(true, std::sync::atomic::Ordering::Release);
            }
        });
        self.pending_readback = Some(PendingReadback {
            frame_idx,
            revision,
            width: w,
            height: h,
            padded_bytes_per_row: padded_bpr,
            buffer,
            ready,
        });
    }

    /// Polls any in-flight async staging readback without blocking the GPU.
    /// Returns `(frame_idx, revision, width, height, rgba8)` when ready.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll_completed_readback(&mut self) -> Option<(u64, u64, u32, u32, Vec<u8>)> {
        let _ = self.device.poll(wgpu::PollType::Poll);
        let is_ready = self
            .pending_readback
            .as_ref()
            .is_some_and(|p| p.ready.load(std::sync::atomic::Ordering::Acquire));
        if !is_ready {
            return None;
        }
        let job = self.pending_readback.take()?;
        let Ok(mapped) = job.buffer.slice(..).get_mapped_range() else {
            job.buffer.unmap();
            return None;
        };
        let unpadded_bpr = (job.width * 4) as usize;
        let padded_bpr = job.padded_bytes_per_row as usize;
        let mut rgba = Vec::with_capacity(unpadded_bpr * (job.height as usize));
        for row in 0..(job.height as usize) {
            let start = row * padded_bpr;
            rgba.extend_from_slice(&mapped[start..start + unpadded_bpr]);
        }
        drop(mapped);
        job.buffer.unmap();
        Some((job.frame_idx, job.revision, job.width, job.height, rgba))
    }

    pub fn has_rendered_frame(&self) -> bool {
        self.has_rendered_frame
    }

    pub fn canvas_matches_key(&self, key: (u32, u32, Option<[u64; 4]>)) -> bool {
        self.has_rendered_frame && self.last_canvas_key == Some(key)
    }

    pub fn set_canvas_key(&mut self, key: (u32, u32, Option<[u64; 4]>)) {
        self.last_canvas_key = Some(key);
    }

    pub fn set_canvas_view_rect(&mut self, view_rect: Option<[f64; 4]>) {
        self.last_canvas_view_rect = view_rect;
    }

    /// Returns `true` if the currently cached `canvas_tex` completely covers `target_view_rect`
    /// so deferring re-render during interactive zoom never exposes blank/cut-off borders.
    pub fn cached_covers_view(&self, target_view_rect: Option<[f64; 4]>) -> bool {
        if !self.has_rendered_frame {
            return false;
        }
        match (self.last_canvas_view_rect, target_view_rect) {
            (None, _) => true,
            (Some([cx, cy, cw, ch]), Some([tx, ty, tw, th])) => {
                const EPS: f64 = 1.0;
                tx >= cx - EPS
                    && ty >= cy - EPS
                    && (tx + tw) <= (cx + cw) + EPS
                    && (ty + th) <= (cy + ch) + EPS
            }
            (Some(_), None) => false,
        }
    }

    /// Projects the previously rendered `canvas_tex` onto the current `scene_rect` in screen pixels
    /// so interactive zoom can blit the cached texture at 60-120fps with zero re-render.
    pub fn project_cached_canvas_rect(
        &self,
        scene_rect: [f32; 4],
        doc_w: f32,
        doc_h: f32,
    ) -> [f32; 4] {
        let Some([vx, vy, vw, vh]) = self.last_canvas_view_rect else {
            return scene_rect;
        };
        let dw = (doc_w as f64).max(1.0);
        let dh = (doc_h as f64).max(1.0);
        let sx = scene_rect[0] as f64;
        let sy = scene_rect[1] as f64;
        let sw = scene_rect[2] as f64;
        let sh = scene_rect[3] as f64;
        [
            (sx + (vx / dw) * sw) as f32,
            (sy + (vy / dh) * sh) as f32,
            ((vw / dw) * sw).max(1.0) as f32,
            ((vh / dh) * sh).max(1.0) as f32,
        ]
    }

    pub fn invalidate_overlay(&mut self) {
        self.has_overlay_frame = false;
    }

    /// Attaches a dedicated secondary offscreen `wgpu::Surface` (e.g. an unmounted `<canvas>`)
    /// sharing this presenter's `Device` & `Queue`, so zero-CPU exports never disturb the viewport.
    #[cfg(target_arch = "wasm32")]
    pub fn set_export_target<W>(
        &mut self,
        target: W,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError>
    where
        W: Into<wgpu::SurfaceTarget<'static>>,
    {
        let surface = self._instance.create_surface(target).map_err(|e| {
            RenderError::GpuUnavailable(format!("create export surface failed: {e}"))
        })?;
        let mut cfg = self.config.clone();
        cfg.width = width.max(1);
        cfg.height = height.max(1);
        surface.configure(&self.device, &cfg);
        self.export_surface = Some((surface, cfg));
        Ok(())
    }

    /// Detaches any secondary offscreen export surface.
    #[cfg(target_arch = "wasm32")]
    pub fn clear_export_target(&mut self) {
        self.export_surface = None;
    }

    /// Attaches a tiny dedicated offscreen `wgpu::Surface` for zero-CPU WebGPU package previews
    /// (shape, element, effect, transition, animation, text, subtitle) without disturbing the viewport.
    #[cfg(target_arch = "wasm32")]
    pub fn set_preview_target<W>(
        &mut self,
        target: W,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError>
    where
        W: Into<wgpu::SurfaceTarget<'static>>,
    {
        let surface = self._instance.create_surface(target).map_err(|e| {
            RenderError::GpuUnavailable(format!("create preview surface failed: {e}"))
        })?;
        let mut cfg = self.config.clone();
        cfg.width = width.max(1);
        cfg.height = height.max(1);
        surface.configure(&self.device, &cfg);
        self.preview_surface = Some((surface, cfg));
        Ok(())
    }

    /// Ensures a dedicated tiny offscreen texture for WebGPU package previews and returns its view.
    #[cfg(target_arch = "wasm32")]
    pub fn ensure_preview_texture(&mut self, width: u32, height: u32) -> &wgpu::TextureView {
        let w = width.max(1);
        let h = height.max(1);
        let needs_alloc = match self.preview_tex.as_ref() {
            Some((slot, _)) => slot.width != w || slot.height != h,
            None => true,
        };
        if needs_alloc {
            let slot = Self::alloc_tex_slot(&self.device, "rona_preview_tex", w, h);
            let bg = Self::create_blit_bind_group(
                &self.device,
                &self.blit_bgl,
                &slot.view,
                &self.overlay_slot.view,
                &self.sampler,
                &self.uniform_buf,
            );
            self.preview_tex = Some((slot, bg));
        }
        &self.preview_tex.as_ref().expect("preview_tex allocated").0.view
    }

    /// Blits the dedicated `preview_tex` onto the attached offscreen preview `<canvas>` surface.
    #[cfg(target_arch = "wasm32")]
    pub fn present_preview(&mut self, width: u32, height: u32) -> Result<bool, RenderError> {
        let Some((surface, cfg)) = self.preview_surface.as_mut() else {
            return Ok(false);
        };
        let Some((_, blit_bg)) = self.preview_tex.as_ref() else {
            return Ok(false);
        };
        let w = width.max(1);
        let h = height.max(1);
        if cfg.width != w || cfg.height != h {
            cfg.width = w;
            cfg.height = h;
            surface.configure(&self.device, cfg);
        }
        let params = PresentParams {
            viewport_rect: [0.0, 0.0, w as f32, h as f32],
            scene_rect: [0.0, 0.0, w as f32, h as f32],
            canvas_rect: [0.0, 0.0, w as f32, h as f32],
            scene_bg_rgba: [0.055, 0.055, 0.067, 1.0],
            stage_bg_rgba: [0.055, 0.055, 0.067, 1.0],
            dpr: 1.0,
            show_canvas: true,
            show_overlay: false,
            handles: [GizmoHandleGpu::default(); MAX_SDF_GIZMO_HANDLES],
            handle_count: 0,
        };
        Self::blit_onto_surface(
            surface,
            cfg,
            &self.device,
            &self.queue,
            &self.blit_pipeline,
            blit_bg,
            &self.uniform_buf,
            self.is_srgb_surface,
            true,
            false,
            params,
        )?;
        Ok(true)
    }

    /// Blits the current GPU canvas texture onto the attached offscreen export surface.
    /// Returns `Ok(true)` if an export surface was attached and presented, or `Ok(false)` otherwise.
    #[cfg(target_arch = "wasm32")]
    pub fn present_export(
        &mut self,
        width: u32,
        height: u32,
        params: PresentParams,
    ) -> Result<bool, RenderError> {
        let Some((surface, cfg)) = self.export_surface.as_mut() else {
            return Ok(false);
        };
        let w = width.max(1);
        let h = height.max(1);
        if cfg.width != w || cfg.height != h {
            cfg.width = w;
            cfg.height = h;
            surface.configure(&self.device, cfg);
        }
        Self::blit_onto_surface(
            surface,
            cfg,
            &self.device,
            &self.queue,
            &self.blit_pipeline,
            &self.blit_bind_group,
            &self.uniform_buf,
            self.is_srgb_surface,
            self.has_rendered_frame,
            self.has_overlay_frame,
            params,
        )?;
        Ok(true)
    }

    /// Blits the current GPU canvas texture onto the swapchain surface and presents it.
    pub fn present(&mut self, params: PresentParams) -> Result<(), RenderError> {
        Self::blit_onto_surface(
            &self.surface,
            &self.config,
            &self.device,
            &self.queue,
            &self.blit_pipeline,
            &self.blit_bind_group,
            &self.uniform_buf,
            self.is_srgb_surface,
            self.has_rendered_frame,
            self.has_overlay_frame,
            params,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_onto_surface(
        surface: &wgpu::Surface<'static>,
        config: &wgpu::SurfaceConfiguration,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        blit_pipeline: &wgpu::RenderPipeline,
        blit_bind_group: &wgpu::BindGroup,
        uniform_buf: &wgpu::Buffer,
        is_srgb_surface: bool,
        has_rendered_frame: bool,
        has_overlay_frame: bool,
        params: PresentParams,
    ) -> Result<(), RenderError> {
        let canvas_rect = if params.canvas_rect[2] > 0.5 && params.canvas_rect[3] > 0.5 {
            params.canvas_rect
        } else {
            params.scene_rect
        };
        let uniform = BlitUniforms {
            viewport_rect: params.viewport_rect,
            scene_rect: params.scene_rect,
            canvas_rect,
            scene_bg: params.scene_bg_rgba,
            stage_bg: params.stage_bg_rgba,
            flags: [
                params.dpr.max(1.0),
                if is_srgb_surface { 1.0 } else { 0.0 },
                if params.show_canvas { 1.0 } else { 0.0 },
                if has_rendered_frame { 1.0 } else { 0.0 },
            ],
            overlay_flags: [
                if params.show_overlay && has_overlay_frame {
                    1.0
                } else {
                    0.0
                },
                params.handle_count.min(MAX_SDF_GIZMO_HANDLES as u32) as f32,
                0.0,
                0.0,
            ],
            handles: params.handles,
        };
        queue.write_buffer(uniform_buf, 0, bytemuck::bytes_of(&uniform));

        let output = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex) => tex,
            wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(device, config);
                match surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(tex)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
                    other => {
                        return Err(RenderError::Gpu(format!(
                            "Surface acquire retry failed: {other:?}"
                        )));
                    }
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            other => {
                return Err(RenderError::Gpu(format!(
                    "Surface acquire failed: {other:?}"
                )));
            }
        };

        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rona_surface_blit_encoder"),
        });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rona_surface_blit_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: params.stage_bg_rgba[0] as f64,
                            g: params.stage_bg_rgba[1] as f64,
                            b: params.stage_bg_rgba[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(blit_pipeline);
            rpass.set_bind_group(0, blit_bind_group, &[]);
            rpass.draw(0..3, 0..1);
        }

        queue.submit(std::iter::once(encoder.finish()));
        queue.present(output);
        Ok(())
    }
}
