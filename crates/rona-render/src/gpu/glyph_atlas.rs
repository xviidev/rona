use super::pool::TexSurface;
use super::GpuEngine;
use crate::text::fonts::rasterize_glyph_coverage;
use std::collections::HashMap;

pub(crate) const GLYPH_ATLAS_SIZE: u32 = 1024;
const MAX_GLYPH_INSTANCES: usize = 4096;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GlyphInstance {
    pub(crate) dst_rect: [f32; 4], // (x0, y0, x1, y1) in output pixels
    pub(crate) uv_rect: [f32; 4],  // (u0, v0, u1, v1) in [0, 1]
    pub(crate) color: [f32; 4],    // straight RGBA with opacity applied
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AtlasEntry {
    pub(crate) u0: f32,
    pub(crate) v0: f32,
    pub(crate) u1: f32,
    pub(crate) v1: f32,
    pub(crate) offset_x: i32,
    pub(crate) offset_y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphAtlasKey {
    pub(crate) font_ptr: usize,
    pub(crate) face_index: u32,
    pub(crate) glyph_id: u32,
    pub(crate) size_tenths: u32,
}

/// GPU-resident `1024x1024` `R8Unorm` shelf-packed glyph atlas + instanced RenderPass buffer.
/// Rasterizes each unique `(font, glyph_id, size)` once via `skrifa`, uploads once via `write_texture`,
/// and draws all glyphs of a TextDoc / karaoke subtitle in 1 hardware-blended draw call (0 Vello!).
pub(crate) struct GpuGlyphAtlas {
    pub(crate) tex: TexSurface,
    pub(crate) uniform_buf: wgpu::Buffer,
    pub(crate) instance_buf: wgpu::Buffer,
    pub(crate) bind_group: wgpu::BindGroup,
    entries: HashMap<GlyphAtlasKey, Option<AtlasEntry>>,
    cursor_x: u32,
    cursor_y: u32,
    shelf_h: u32,
}

impl GpuGlyphAtlas {
    pub(crate) fn new(
        device: &wgpu::Device,
        pipelines: &super::pipelines::BuiltinPipelines,
    ) -> Self {
        let tex = TexSurface::new_sampled_2d(
            device,
            "rona_glyph_atlas_r8",
            GLYPH_ATLAS_SIZE,
            GLYPH_ATLAS_SIZE,
            wgpu::TextureFormat::R8Unorm,
        );
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_glyph_atlas_uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rona_glyph_atlas_instances"),
            size: (MAX_GLYPH_INSTANCES * std::mem::size_of::<GlyphInstance>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rona_glyph_atlas_bg"),
            layout: &pipelines.glyph_atlas.0,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipelines.linear_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: instance_buf.as_entire_binding(),
                },
            ],
        });
        Self {
            tex,
            uniform_buf,
            instance_buf,
            bind_group,
            entries: HashMap::new(),
            cursor_x: 1,
            cursor_y: 1,
            shelf_h: 0,
        }
    }

    fn reset(&mut self) {
        self.entries.clear();
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.shelf_h = 0;
    }

    pub(crate) fn get_or_upload(
        &mut self,
        queue: &wgpu::Queue,
        font_bytes: &[u8],
        face_index: u32,
        glyph_id: u32,
        font_size: f32,
    ) -> Option<AtlasEntry> {
        let size_tenths = (font_size.clamp(4.0, 256.0) * 10.0).round() as u32;
        let key = GlyphAtlasKey {
            font_ptr: font_bytes.as_ptr() as usize,
            face_index,
            glyph_id,
            size_tenths,
        };
        if let Some(hit) = self.entries.get(&key) {
            return *hit;
        }
        let Some(bm) =
            rasterize_glyph_coverage(font_bytes, face_index, glyph_id, size_tenths as f32 * 0.1)
        else {
            self.entries.insert(key, None);
            return None;
        };
        let pad = 1u32;
        let need_w = bm.width + pad;
        let need_h = bm.height + pad;
        if need_w >= GLYPH_ATLAS_SIZE || need_h >= GLYPH_ATLAS_SIZE {
            return None;
        }
        if self.cursor_x + need_w > GLYPH_ATLAS_SIZE {
            self.cursor_x = 1;
            self.cursor_y += self.shelf_h + pad;
            self.shelf_h = 0;
        }
        if self.cursor_y + need_h > GLYPH_ATLAS_SIZE {
            self.reset();
        }
        let ax = self.cursor_x;
        let ay = self.cursor_y;
        self.cursor_x += need_w;
        self.shelf_h = self.shelf_h.max(bm.height);

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.tex.tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &bm.coverage,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bm.width),
                rows_per_image: Some(bm.height),
            },
            wgpu::Extent3d {
                width: bm.width,
                height: bm.height,
                depth_or_array_layers: 1,
            },
        );
        let inv = 1.0 / GLYPH_ATLAS_SIZE as f32;
        let entry = AtlasEntry {
            u0: ax as f32 * inv,
            v0: ay as f32 * inv,
            u1: (ax + bm.width) as f32 * inv,
            v1: (ay + bm.height) as f32 * inv,
            offset_x: bm.offset_x,
            offset_y: bm.offset_y,
            width: bm.width,
            height: bm.height,
        };
        self.entries.insert(key, Some(entry));
        Some(entry)
    }
}

/// Request for a single positioned glyph to be drawn via `GpuGlyphAtlas`.
pub(crate) struct GlyphAtlasDrawCmd<'a> {
    pub(crate) font_bytes: &'a [u8],
    pub(crate) face_index: u32,
    pub(crate) glyph_id: u32,
    pub(crate) font_size: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) color: [f32; 4],
}

impl GpuEngine {
    /// Uploads any missing glyphs into `GpuGlyphAtlas` (`R8Unorm`) and draws ALL glyphs
    /// directly onto `accum` in 1 hardware alpha-blended `RenderPass` draw call (0 Vello!).
    pub(crate) fn gpu_accum_draw_glyph_atlas(
        &self,
        width: u32,
        height: u32,
        cmds: &[GlyphAtlasDrawCmd<'_>],
    ) -> Result<(), String> {
        if cmds.is_empty() {
            return Ok(());
        }
        let w = width.max(1);
        let h = height.max(1);
        let _op = self.lock_op();
        self.ensure_pool(w, h)?;
        let mut guard = self
            .pool
            .lock()
            .map_err(|_| "GPU surface pool lock poisoned".to_string())?;
        let pool = guard.as_mut().ok_or("GPU surface pool missing")?;
        pool.ensure_glyph_atlas(&self.device, &self.pipelines);
        let instances: Vec<GlyphInstance> = {
            let atlas = pool.glyph_atlas.as_mut().unwrap();
            let mut insts = Vec::with_capacity(cmds.len().min(MAX_GLYPH_INSTANCES));
            for cmd in cmds.iter().take(MAX_GLYPH_INSTANCES) {
                let Some(e) = atlas.get_or_upload(
                    &self.queue,
                    cmd.font_bytes,
                    cmd.face_index,
                    cmd.glyph_id,
                    cmd.font_size,
                ) else {
                    continue;
                };
                let x0 = cmd.x.round() + e.offset_x as f32;
                let y0 = cmd.y.round() + e.offset_y as f32;
                insts.push(GlyphInstance {
                    dst_rect: [x0, y0, x0 + e.width as f32, y0 + e.height as f32],
                    uv_rect: [e.u0, e.v0, e.u1, e.v1],
                    color: cmd.color,
                });
            }
            if insts.is_empty() {
                return Ok(());
            }
            let vp: [f32; 4] = [w as f32, h as f32, 0.0, 0.0];
            self.queue
                .write_buffer(&atlas.uniform_buf, 0, bytemuck::cast_slice(&vp));
            self.queue
                .write_buffer(&atlas.instance_buf, 0, bytemuck::cast_slice(&insts));
            insts
        };
        let atlas = pool.glyph_atlas.as_ref().unwrap();

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rona_glyph_atlas_enc"),
            });
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rona_glyph_atlas_rpass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &pool.current_accum().view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            rpass.set_pipeline(&self.pipelines.glyph_atlas.1);
            rpass.set_bind_group(0, &atlas.bind_group, &[]);
            rpass.draw(0..6, 0..instances.len() as u32);
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }
}
