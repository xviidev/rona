// 100% GPU-resident Instanced Glyph Atlas RenderPass shader:
// Draws positioned/rotated glyphs, solid rects, and anti-aliased rounded-rect SDF pills
// in 1 single draw call (0 Vello!). Supports both opaque direct hardware alpha-blending
// and transparent premultiplied accumulation into `pixel_tex` + straight-alpha composite.

struct AtlasUniform {
    viewport: vec4<f32>, // (out_w, out_h, 0, 0)
};

struct GlyphInstance {
    origin_size: vec4<f32>, // (ox, oy, w, h) in output pixels
    x_y_axis: vec4<f32>,    // (x_ax.x, x_ax.y, y_ax.x, y_ax.y) unit 2D basis
    uv_rect: vec4<f32>,     // (u0, v0, u1, v1) in [0, 1] atlas coords
    color: vec4<f32>,       // straight RGBA color with opacity applied
    sdf_params: vec4<f32>,  // (half_w, half_h, corner_radius, mode: 0=atlas, 1=rounded_rect_sdf)
};

@group(0) @binding(0) var atlas_tex: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(0) @binding(2) var<uniform> u: AtlasUniform;
@group(0) @binding(3) var<storage, read> instances: array<GlyphInstance>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) local_pos: vec2<f32>,
    @location(3) sdf_params: vec4<f32>,
};

@vertex
fn vs_glyph(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    let inst = instances[iid];
    // 2 triangles (6 vertices) covering local quad [0..w, 0..h]
    var corner = vec2<f32>(0.0, 0.0);
    if (vid == 1u || vid == 4u) {
        corner = vec2<f32>(1.0, 0.0);
    } else if (vid == 2u || vid == 3u) {
        corner = vec2<f32>(0.0, 1.0);
    } else if (vid == 5u) {
        corner = vec2<f32>(1.0, 1.0);
    }

    let local_px = corner * inst.origin_size.zw;
    let screen_px = inst.origin_size.xy
        + local_px.x * inst.x_y_axis.xy
        + local_px.y * inst.x_y_axis.zw;
    let ndc_x = (screen_px.x / max(u.viewport.x, 1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (screen_px.y / max(u.viewport.y, 1.0)) * 2.0;

    var out: VsOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, corner);
    out.color = inst.color;
    out.local_pos = local_px - 0.5 * inst.origin_size.zw;
    out.sdf_params = inst.sdf_params;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r_in: f32) -> f32 {
    let r = clamp(r_in, 0.0, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

@fragment
fn fs_glyph(in: VsOut) -> @location(0) vec4<f32> {
    var cov = 0.0;
    if (in.sdf_params.w > 0.5) {
        let d = sd_rounded_box(in.local_pos, in.sdf_params.xy, in.sdf_params.z);
        cov = clamp(0.5 - d, 0.0, 1.0);
    } else {
        cov = textureSampleLevel(atlas_tex, atlas_sampler, in.uv, 0.0).r;
    }
    let a = clamp(in.color.a * cov, 0.0, 1.0);
    if (a <= 0.002) {
        discard;
    }
    return vec4<f32>(in.color.rgb, a);
}
