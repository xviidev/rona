// 100% GPU-resident Instanced Glyph Atlas RenderPass shader:
// Draws all positioned glyphs of a TextDoc / karaoke subtitle in 1 single draw call
// directly onto `accum` using hardware alpha-blending (0 Vello, 0 ping-pong!).

struct AtlasUniform {
    viewport: vec4<f32>, // (out_w, out_h, 0, 0)
};

struct GlyphInstance {
    dst_rect: vec4<f32>, // (x0, y0, x1, y1) in output pixels
    uv_rect: vec4<f32>,  // (u0, v0, u1, v1) in [0, 1] atlas coords
    color: vec4<f32>,    // straight RGBA color with opacity applied
};

@group(0) @binding(0) var atlas_tex: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(0) @binding(2) var<uniform> u: AtlasUniform;
@group(0) @binding(3) var<storage, read> instances: array<GlyphInstance>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_glyph(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    let inst = instances[iid];
    // 2 triangles (6 vertices) covering dst_rect
    var corner = vec2<f32>(0.0, 0.0);
    if (vid == 1u || vid == 4u) {
        corner = vec2<f32>(1.0, 0.0);
    } else if (vid == 2u || vid == 3u) {
        corner = vec2<f32>(0.0, 1.0);
    } else if (vid == 5u) {
        corner = vec2<f32>(1.0, 1.0);
    }

    let px = mix(inst.dst_rect.x, inst.dst_rect.z, corner.x);
    let py = mix(inst.dst_rect.y, inst.dst_rect.w, corner.y);
    let ndc_x = (px / max(u.viewport.x, 1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - (py / max(u.viewport.y, 1.0)) * 2.0;

    var out: VsOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, corner);
    out.color = inst.color;
    return out;
}

@fragment
fn fs_glyph(in: VsOut) -> @location(0) vec4<f32> {
    let cov = textureSampleLevel(atlas_tex, atlas_sampler, in.uv, 0.0).r;
    let a = clamp(in.color.a * cov, 0.0, 1.0);
    if (a <= 0.002) {
        discard;
    }
    return vec4<f32>(in.color.rgb, a);
}
