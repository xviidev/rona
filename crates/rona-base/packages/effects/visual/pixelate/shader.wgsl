@group(0) @binding(0) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(1) var<uniform> sys: vec4<f32>;
@group(0) @binding(2) var<uniform> extra: array<vec4<f32>, 4>;
@group(0) @binding(3) var src_tex: texture_2d<f32>;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(sys.x); let h = u32(sys.y);
    if (gid.x >= w || gid.y >= h) { return; }
    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let sz = extra[0].x;
    if (sz <= 1.5) {
        textureStore(dst_tex, coord, textureLoad(src_tex, coord, 0));
        return;
    }
    let bs = max(u32(round(sz)), 2u);
    let sx = (gid.x / bs) * bs;
    let sy = (gid.y / bs) * bs;
    let c = textureLoad(src_tex, vec2<i32>(i32(sx), i32(sy)), 0);
    textureStore(dst_tex, coord, c);
}
