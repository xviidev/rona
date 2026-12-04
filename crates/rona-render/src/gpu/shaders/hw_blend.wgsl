// Hardware RenderPass SrcOver Alpha-Blending onto opaque `accum` texture (zero ping-pong, zero full-screen copy!)
// params = (opacity, is_premultiplied, roi_x, roi_y)
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: vec4<f32>;

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4<f32> {
    // Full-viewport triangle covering NDC [-1, 1] x [-1, 1] without any vertex buffer
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    return vec4<f32>(pos[vid], 0.0, 1.0);
}

@fragment
fn fs_blend(@builtin(position) frag_pos: vec4<f32>) -> @location(0) vec4<f32> {
    let sx = i32(frag_pos.x) - i32(params.z);
    let sy = i32(frag_pos.y) - i32(params.w);
    let c = textureLoad(src_tex, vec2<i32>(sx, sy), 0);
    let raw_a = clamp(c.a, 0.0, 1.0);
    let sa = raw_a * clamp(params.x, 0.0, 1.0);
    if (sa <= 0.0005) {
        discard;
    }
    var rgb = c.rgb;
    if (params.y > 0.5) {
        // Un-premultiply Vello premultiplied rgba8unorm texture
        if (raw_a >= 0.999) {
            rgb = clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        } else if (raw_a > 0.002) {
            rgb = clamp(c.rgb / raw_a, vec3<f32>(0.0), vec3<f32>(1.0));
        } else {
            rgb = vec3<f32>(0.0);
        }
    }
    return vec4<f32>(rgb, sa);
}
