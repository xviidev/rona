// Hardware RenderPass Premultiplied Affine Quad Blending onto opaque `accum` texture
// (zero pixel_tex write, zero full-canvas compute dispatch, zero accum ping-pong!).
struct HwQuadUniform {
    // NDC positions of the 4 transformed quad corners:
    // p0=(-hw,-hh) uv(0,0), p1=(+hw,-hh) uv(1,0), p2=(+hw,+hh) uv(1,1), p3=(-hw,+hh) uv(0,1)
    p0_p1: vec4<f32>,
    p2_p3: vec4<f32>,
    params: vec4<f32>, // (opacity, 0, 0, 0)
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> u: HwQuadUniform;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_quad(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 4>(
        u.p0_p1.xy,
        u.p0_p1.zw,
        u.p2_p3.xy,
        u.p2_p3.zw,
    );
    var uvs = array<vec2<f32>, 4>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    var indices = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    let idx = indices[vid];
    var out: VsOut;
    out.pos = vec4<f32>(corners[idx], 0.0, 1.0);
    out.uv = uvs[idx];
    return out;
}

@fragment
fn fs_quad(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(src_tex, src_sampler, in.uv);
    let op = clamp(u.params.x, 0.0, 1.0);
    return c * op;
}
