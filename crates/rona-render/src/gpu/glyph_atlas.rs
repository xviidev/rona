use super::pool::{TexSurface, DIRTY_GLYPH_ATLAS, SLOT_COMPOSITE, UNIFORM_STRIDE};
use super::GpuEngine;
use crate::text::fonts::rasterize_glyph_coverage_ext;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// `2048x2048` `R8Unorm` GPU Glyph Atlas (4 MiB VRAM, 4x kapasitas 1024x1024).
pub(crate) const GLYPH_ATLAS_SIZE: u32 = 2048;
/// Batas ukuran font maksimum di atlas; di atas ini otomatis fallback ke vektor Vello agar tetap tajam.
pub(crate) const MAX_ATLAS_FONT_SIZE: f32 = 180.0;
/// Kapasitas instance per satu batch RenderPass (jika lebih besar, otomatis di-flush bertahap tanpa pemotongan).
const MAX_GLYPH_INSTANCES: usize = 4096;
/// Koordinat UV tengah blok texel putih solid `2x2` di `(1..3, 1..3)` untuk menggambar underline/strikethrough/rect.
const WHITE_UV: f32 = 2.0 / GLYPH_ATLAS_SIZE as f32;
/// Baris Y awal shelf setelah area cadangan blok putih `(0..4, 0..4)`.
const FIRST_SHELF_Y: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GlyphInstance {
    pub(crate) origin_size: [f32; 4], // (ox, oy, w, h) in output pixels
    pub(crate) x_y_axis: [f32; 4],    // (x_ax.x, x_ax.y, y_ax.x, y_ax.y) unit 2D basis
    pub(crate) uv_rect: [f32; 4],     // (u0, v0, u1, v1) in [0, 1]
    pub(crate) color: [f32; 4],       // straight RGBA with opacity applied
    pub(crate) sdf_params: [f32; 4],  // (half_w, half_h, corner_radius, mode: 0=atlas, 1=rounded_rect_sdf)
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
    pub(crate) cached_size: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphAtlasKey {
    pub(crate) font_ptr: usize,
    pub(crate) face_index: u32,
    pub(crate) glyph_id: u32,
    pub(crate) size_key: u32,
    pub(crate) coords_hash: u64,
    pub(crate) subpixel_bin: u8,
}

/// Kuantisasi ukuran font yang hemat ruang atlas sambil tetap halus saat animasi scale
/// (selisih skala halus diatasi lewat `actual_fs / cached_size` pada `dst_rect`).
pub(crate) fn quantize_atlas_size(font_size: f32) -> (u32, f32) {
    let clamped = font_size.clamp(4.0, MAX_ATLAS_FONT_SIZE);
    if clamped <= 32.0 {
        let half_px = (clamped * 2.0).round() as u32;
        (half_px, half_px as f32 * 0.5)
    } else if clamped <= 96.0 {
        let px = clamped.round() as u32;
        (px * 2, px as f32)
    } else {
        let two_px = (clamped * 0.5).round().max(1.0) as u32 * 2;
        (two_px * 2, two_px as f32)
    }
}

/// Menghitung posisi dasar X dan bin subpixel horizontal (4 bin untuk `font_size <= 32px`).
pub(crate) fn subpixel_bin(x: f32, font_size: f32) -> (f32, u8, f32) {
    if font_size <= 32.0 {
        let floor_x = x.floor();
        let frac = (x - floor_x).clamp(0.0, 0.9999);
        let bin = ((frac * 4.0).floor() as u8).min(3);
        (floor_x, bin, bin as f32 * 0.25)
    } else {
        (x.round(), 0, 0.0)
    }
}

/// Hash deterministik untuk koordinat sumbu Variable Font (`normalized_coords`).
pub(crate) fn hash_coords(coords: &[i16]) -> u64 {
    if coords.is_empty() {
        return 0;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    coords.hash(&mut h);
    h.finish()
}

/// Shelf packer murni dengan ruang cadangan texel putih di `(0..4, 0..4)`.
#[derive(Debug, Clone)]
pub(crate) struct ShelfPacker {
    size: u32,
    cursor_x: u32,
    cursor_y: u32,
    shelf_h: u32,
}

impl ShelfPacker {
    pub(crate) fn new(size: u32) -> Self {
        Self {
            size,
            cursor_x: 1,
            cursor_y: FIRST_SHELF_Y,
            shelf_h: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.cursor_x = 1;
        self.cursor_y = FIRST_SHELF_Y;
        self.shelf_h = 0;
    }

    /// Mengalokasikan persegi `(w, h)` di atlas. Mengembalikan `None` jika atlas penuh
    /// sehingga pemanggil bisa me-flush batch yang sedang berjalan sebelum `reset()`.
    pub(crate) fn allocate(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w == 0 || h == 0 || w + 2 > self.size || h + FIRST_SHELF_Y + 1 > self.size {
            return None;
        }
        let mut x = self.cursor_x;
        let mut y = self.cursor_y;
        let mut sh = self.shelf_h;
        if x + w > self.size {
            x = 1;
            y += sh + 1;
            sh = 0;
        }
        if y + h > self.size {
            return None;
        }
        self.cursor_x = x + w + 1;
        self.cursor_y = y;
        self.shelf_h = sh.max(h);
        Some((x, y))
    }
}

pub(crate) enum AtlasLookup {
    Hit(Option<AtlasEntry>),
    NeedsFlush,
}

/// GPU-resident `2048x2048` `R8Unorm` shelf-packed glyph atlas + instanced RenderPass buffer.
/// Mendukung Variable Font (`normalized_coords`), 4x horizontal subpixel bins, hinting teks kecil,
/// 1px transparent gutter anti-bleeding, solid white texel untuk underline/strikethrough/rect,
/// dan automatic batch flush sebelum reset agar tidak pernah terjadi korup UV di tengah frame.
pub(crate) struct GpuGlyphAtlas {
    pub(crate) tex: TexSurface,
    pub(crate) uniform_buf: wgpu::Buffer,
    pub(crate) instance_buf: wgpu::Buffer,
    pub(crate) bind_group: wgpu::BindGroup,
    entries: HashMap<GlyphAtlasKey, Option<AtlasEntry>>,
    packer: ShelfPacker,
    white_uploaded: bool,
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
            packer: ShelfPacker::new(GLYPH_ATLAS_SIZE),
            white_uploaded: false,
        }
    }

    fn ensure_white_texel(&mut self, queue: &wgpu::Queue) {
        if self.white_uploaded {
            return;
        }
        // Blok 4x4 di (0,0): border 1px nol + blok 2x2 putih (255) di (1..3, 1..3)
        let block: [u8; 16] = [
            0, 0, 0, 0,
            0, 255, 255, 0,
            0, 255, 255, 0,
            0, 0, 0, 0,
        ];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.tex.tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &block,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(4),
            },
            wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
        );
        self.white_uploaded = true;
    }

    fn reset(&mut self, queue: &wgpu::Queue) {
        self.entries.clear();
        self.packer.reset();
        self.white_uploaded = false;
        self.ensure_white_texel(queue);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_get_or_upload(
        &mut self,
        queue: &wgpu::Queue,
        font_bytes: &[u8],
        face_index: u32,
        glyph_id: u32,
        font_size: f32,
        normalized_coords: &[i16],
        subpixel_bin: u8,
        subpixel_x: f32,
    ) -> AtlasLookup {
        let (size_key, cached_size) = quantize_atlas_size(font_size);
        let key = GlyphAtlasKey {
            font_ptr: font_bytes.as_ptr() as usize,
            face_index,
            glyph_id,
            size_key,
            coords_hash: hash_coords(normalized_coords),
            subpixel_bin,
        };
        if let Some(hit) = self.entries.get(&key) {
            return AtlasLookup::Hit(*hit);
        }
        let Some(bm) = rasterize_glyph_coverage_ext(
            font_bytes,
            face_index,
            glyph_id,
            cached_size,
            normalized_coords,
            subpixel_x,
            cached_size <= 24.0,
        ) else {
            self.entries.insert(key, None);
            return AtlasLookup::Hit(None);
        };
        // Tambahkan 1px gutter transparan di keempat sisi agar linear_sampler tidak bleeding antar glyph
        let upload_w = bm.width + 2;
        let upload_h = bm.height + 2;
        if upload_w + 2 >= GLYPH_ATLAS_SIZE || upload_h + FIRST_SHELF_Y + 2 >= GLYPH_ATLAS_SIZE {
            return AtlasLookup::Hit(None);
        }
        let Some((ax, ay)) = self.packer.allocate(upload_w, upload_h) else {
            return AtlasLookup::NeedsFlush;
        };

        let mut padded = vec![0u8; (upload_w as usize) * (upload_h as usize)];
        for row in 0..bm.height as usize {
            let src_off = row * (bm.width as usize);
            let dst_off = (row + 1) * (upload_w as usize) + 1;
            padded[dst_off..dst_off + bm.width as usize]
                .copy_from_slice(&bm.coverage[src_off..src_off + bm.width as usize]);
        }

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.tex.tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ax, y: ay, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &padded,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(upload_w),
                rows_per_image: Some(upload_h),
            },
            wgpu::Extent3d {
                width: upload_w,
                height: upload_h,
                depth_or_array_layers: 1,
            },
        );
        let inv = 1.0 / GLYPH_ATLAS_SIZE as f32;
        let inner_x = (ax + 1) as f32;
        let inner_y = (ay + 1) as f32;
        let entry = AtlasEntry {
            u0: inner_x * inv,
            v0: inner_y * inv,
            u1: (inner_x + bm.width as f32) * inv,
            v1: (inner_y + bm.height as f32) * inv,
            offset_x: bm.offset_x,
            offset_y: bm.offset_y,
            width: bm.width,
            height: bm.height,
            cached_size,
        };
        self.entries.insert(key, Some(entry));
        AtlasLookup::Hit(Some(entry))
    }
}

/// Perintah gambar untuk `GpuGlyphAtlas`: glyph teks (opsional rotasi 2D), persegi solid
/// (underline/strikethrough), atau kotak/pill latar belakang rounded-rect SDF.
pub(crate) enum GlyphAtlasDrawCmd<'a> {
    Glyph {
        font_bytes: &'a [u8],
        face_index: u32,
        glyph_id: u32,
        font_size: f32,
        normalized_coords: &'a [i16],
        x: f32,
        y: f32,
        x_axis: [f32; 2],
        y_axis: [f32; 2],
        color: [f32; 4],
    },
    Rect {
        ox: f32,
        oy: f32,
        w: f32,
        h: f32,
        x_axis: [f32; 2],
        y_axis: [f32; 2],
        color: [f32; 4],
    },
    RoundedRect {
        ox: f32,
        oy: f32,
        w: f32,
        h: f32,
        corner_radius: f32,
        x_axis: [f32; 2],
        y_axis: [f32; 2],
        color: [f32; 4],
    },
}

#[allow(clippy::too_many_arguments)]
fn flush_glyph_batch(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &wgpu::RenderPipeline,
    target_view: &wgpu::TextureView,
    atlas: &GpuGlyphAtlas,
    w: u32,
    h: u32,
    clear_target: bool,
    insts: &[GlyphInstance],
    batched_encoder: Option<&mut wgpu::CommandEncoder>,
) {
    if insts.is_empty() {
        return;
    }
    let vp: [f32; 4] = [w as f32, h as f32, 0.0, 0.0];
    queue.write_buffer(&atlas.uniform_buf, 0, bytemuck::cast_slice(&vp));
    queue.write_buffer(&atlas.instance_buf, 0, bytemuck::cast_slice(insts));

    let load_op = if clear_target {
        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
    } else {
        wgpu::LoadOp::Load
    };
    if let Some(encoder) = batched_encoder {
        let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("rona_glyph_atlas_rpass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: load_op,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rpass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
        rpass.set_pipeline(pipeline);
        rpass.set_bind_group(0, &atlas.bind_group, &[]);
        rpass.draw(0..6, 0..insts.len() as u32);
    } else {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rona_glyph_atlas_enc"),
        });
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rona_glyph_atlas_rpass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load_op,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            rpass.set_pipeline(pipeline);
            rpass.set_bind_group(0, &atlas.bind_group, &[]);
            rpass.draw(0..6, 0..insts.len() as u32);
        }
        queue.submit(Some(encoder.finish()));
    }
}

impl GpuEngine {
    /// Uploads any missing glyphs into `GpuGlyphAtlas` (`2048x2048` `R8Unorm`) and draws ALL
    /// glyphs, rounded-rect pill backgrounds, drop shadows, and decorations directly on GPU.
    /// - When `accum` is opaque (`accum_is_opaque == true`): draws directly onto `accum` via
    ///   hardware alpha blending (0 extra passes, 0 ping-pong).
    /// - When `accum` is transparent (e.g. `overlay_cache` capture or transparent export):
    ///   accumulates exact premultiplied SrcOver into cleared `pixel_tex`, then composites
    ///   onto straight-alpha `accum` via `tex_composite` (zero dark halos!).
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

        let direct_opaque = pool.accum_is_opaque;
        if direct_opaque {
            pool.prepare_batched_slots(&self.queue, DIRTY_GLYPH_ATLAS);
        } else {
            pool.flush_pending_encoder(&self.queue);
        }
        let mut flushed_any = false;
        let mut insts: Vec<GlyphInstance> = Vec::with_capacity(cmds.len().min(MAX_GLYPH_INSTANCES));
        let mut batched_enc = if direct_opaque {
            Some(pool.take_batched_encoder_or_create(&self.device, "rona_frame_batched_enc"))
        } else {
            None
        };
        {
            let target_view = if direct_opaque {
                if pool.accum_is_a {
                    &pool.accum_a.view
                } else {
                    &pool.accum_b.view
                }
            } else {
                &pool.pixel_tex.view
            };
            let atlas = pool.glyph_atlas.as_mut().unwrap();
            atlas.ensure_white_texel(&self.queue);

            for cmd in cmds {
                if insts.len() >= MAX_GLYPH_INSTANCES {
                    if let Some(enc) = batched_enc.take() {
                        self.queue.submit(Some(enc.finish()));
                    }
                    flush_glyph_batch(
                        &self.device,
                        &self.queue,
                        &self.pipelines.glyph_atlas.1,
                        target_view,
                        atlas,
                        w,
                        h,
                        !direct_opaque && !flushed_any,
                        &insts,
                        None,
                    );
                    flushed_any = true;
                    insts.clear();
                }

                match *cmd {
                    GlyphAtlasDrawCmd::Rect {
                        ox,
                        oy,
                        w: rw,
                        h: rh,
                        x_axis,
                        y_axis,
                        color,
                    } => {
                        if rw > 0.0 && rh > 0.0 {
                            insts.push(GlyphInstance {
                                origin_size: [ox, oy, rw, rh],
                                x_y_axis: [x_axis[0], x_axis[1], y_axis[0], y_axis[1]],
                                uv_rect: [WHITE_UV, WHITE_UV, WHITE_UV, WHITE_UV],
                                color,
                                sdf_params: [0.0, 0.0, 0.0, 0.0],
                            });
                        }
                    }
                    GlyphAtlasDrawCmd::RoundedRect {
                        ox,
                        oy,
                        w: rw,
                        h: rh,
                        corner_radius,
                        x_axis,
                        y_axis,
                        color,
                    } => {
                        if rw > 0.0 && rh > 0.0 {
                            // Pad quad by 1px on all sides for smooth analytical SDF AA even when rotated
                            let pad = 1.0_f32;
                            let pox = ox - pad * (x_axis[0] + y_axis[0]);
                            let poy = oy - pad * (x_axis[1] + y_axis[1]);
                            insts.push(GlyphInstance {
                                origin_size: [pox, poy, rw + 2.0 * pad, rh + 2.0 * pad],
                                x_y_axis: [x_axis[0], x_axis[1], y_axis[0], y_axis[1]],
                                uv_rect: [WHITE_UV, WHITE_UV, WHITE_UV, WHITE_UV],
                                color,
                                sdf_params: [rw * 0.5, rh * 0.5, corner_radius.max(0.0), 1.0],
                            });
                        }
                    }
                    GlyphAtlasDrawCmd::Glyph {
                        font_bytes,
                        face_index,
                        glyph_id,
                        font_size,
                        normalized_coords,
                        x,
                        y,
                        x_axis,
                        y_axis,
                        color,
                    } => {
                        let is_axis_aligned = (x_axis[0] - 1.0).abs() <= 1e-4
                            && x_axis[1].abs() <= 1e-4
                            && y_axis[0].abs() <= 1e-4
                            && (y_axis[1] - 1.0).abs() <= 1e-4;
                        let (base_x, sp_bin, sp_x) = if is_axis_aligned {
                            subpixel_bin(x, font_size)
                        } else {
                            (x, 0, 0.0)
                        };
                        let entry = match atlas.try_get_or_upload(
                            &self.queue,
                            font_bytes,
                            face_index,
                            glyph_id,
                            font_size,
                            normalized_coords,
                            sp_bin,
                            sp_x,
                        ) {
                            AtlasLookup::Hit(e) => e,
                            AtlasLookup::NeedsFlush => {
                                if let Some(enc) = batched_enc.take() {
                                    self.queue.submit(Some(enc.finish()));
                                }
                                flush_glyph_batch(
                                    &self.device,
                                    &self.queue,
                                    &self.pipelines.glyph_atlas.1,
                                    target_view,
                                    atlas,
                                    w,
                                    h,
                                    !direct_opaque && !flushed_any,
                                    &insts,
                                    None,
                                );
                                flushed_any = true;
                                insts.clear();
                                atlas.reset(&self.queue);
                                match atlas.try_get_or_upload(
                                    &self.queue,
                                    font_bytes,
                                    face_index,
                                    glyph_id,
                                    font_size,
                                    normalized_coords,
                                    sp_bin,
                                    sp_x,
                                ) {
                                    AtlasLookup::Hit(e) => e,
                                    AtlasLookup::NeedsFlush => None,
                                }
                            }
                        };
                        let Some(e) = entry else {
                            continue;
                        };
                        let scale = if e.cached_size > 0.0 {
                            font_size / e.cached_size
                        } else {
                            1.0
                        };
                        let ox_local = e.offset_x as f32 * scale;
                        let oy_local = e.offset_y as f32 * scale;
                        let rw = e.width as f32 * scale;
                        let rh = e.height as f32 * scale;
                        let (ox, oy) = if is_axis_aligned {
                            (base_x + ox_local, y.round() + oy_local)
                        } else {
                            (
                                x + ox_local * x_axis[0] + oy_local * y_axis[0],
                                y + ox_local * x_axis[1] + oy_local * y_axis[1],
                            )
                        };
                        insts.push(GlyphInstance {
                            origin_size: [ox, oy, rw, rh],
                            x_y_axis: [x_axis[0], x_axis[1], y_axis[0], y_axis[1]],
                            uv_rect: [e.u0, e.v0, e.u1, e.v1],
                            color,
                            sdf_params: [0.0, 0.0, 0.0, 0.0],
                        });
                    }
                }
            }

            if !insts.is_empty() {
                flush_glyph_batch(
                    &self.device,
                    &self.queue,
                    &self.pipelines.glyph_atlas.1,
                    target_view,
                    atlas,
                    w,
                    h,
                    !direct_opaque && !flushed_any,
                    &insts,
                    batched_enc.as_mut(),
                );
                flushed_any = true;
            }
        }
        if let Some(enc) = batched_enc {
            pool.pending_encoder = Some(enc);
            pool.pending_dirty_slots |= DIRTY_GLYPH_ATLAS;
        }

        if !direct_opaque && flushed_any {
            let comp_off = SLOT_COMPOSITE * UNIFORM_STRIDE;
            let params: [f32; 4] = [w as f32, h as f32, 1.0, 0.0];
            self.queue
                .write_buffer(&pool.param_buf, comp_off, bytemuck::cast_slice(&params));
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rona_glyph_atlas_tex_comp_bg"),
                layout: &self.pipelines.tex_composite.0,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&pool.next_accum().view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&pool.current_accum().view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&pool.pixel_tex.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &pool.param_buf,
                            offset: comp_off,
                            size: std::num::NonZeroU64::new(16),
                        }),
                    },
                ],
            });
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("rona_glyph_atlas_tex_comp_enc"),
                });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rona_glyph_atlas_tex_comp_pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.pipelines.tex_composite.1);
                pass.set_bind_group(0, &bg, &[]);
                pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
            }
            pool.flip_accum();
            self.queue.submit(Some(encoder.finish()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_quantization_tiers_are_monotonic_and_bounded() {
        let (_, s1) = quantize_atlas_size(14.3);
        assert!((s1 - 14.5).abs() < 1e-4);
        let (_, s2) = quantize_atlas_size(48.4);
        assert!((s2 - 48.0).abs() < 1e-4);
        let (_, s3) = quantize_atlas_size(131.2);
        assert!((s3 - 132.0).abs() < 1e-4);
        let (_, s4) = quantize_atlas_size(500.0);
        assert!((s4 - MAX_ATLAS_FONT_SIZE).abs() < 1e-4);
    }

    #[test]
    fn subpixel_bin_splits_small_text_into_four_bins_only() {
        let (bx0, b0, sx0) = subpixel_bin(10.1, 16.0);
        assert_eq!((bx0, b0, sx0), (10.0, 0, 0.0));
        let (bx1, b1, sx1) = subpixel_bin(10.3, 16.0);
        assert_eq!((bx1, b1, sx1), (10.0, 1, 0.25));
        let (bx2, b2, sx2) = subpixel_bin(10.6, 16.0);
        assert_eq!((bx2, b2, sx2), (10.0, 2, 0.50));
        let (bx3, b3, sx3) = subpixel_bin(10.9, 16.0);
        assert_eq!((bx3, b3, sx3), (10.0, 3, 0.75));
        // Large text uses single bin
        let (lbx, lb, lsx) = subpixel_bin(10.6, 48.0);
        assert_eq!((lbx, lb, lsx), (11.0, 0, 0.0));
    }

    #[test]
    fn shelf_packer_reserves_white_texel_and_signals_full_cleanly() {
        let mut packer = ShelfPacker::new(64);
        let first = packer.allocate(20, 20).expect("first alloc");
        assert_eq!(first, (1, FIRST_SHELF_Y));
        let mut count = 1;
        while packer.allocate(20, 20).is_some() {
            count += 1;
        }
        assert!(count >= 4);
        // After reset, allocates cleanly from the top shelf again
        packer.reset();
        assert_eq!(packer.allocate(20, 20), Some((1, FIRST_SHELF_Y)));
    }

    #[test]
    fn variable_font_coords_hash_distinguishes_weights() {
        assert_eq!(hash_coords(&[]), 0);
        assert_ne!(hash_coords(&[0]), hash_coords(&[4096]));
        assert_ne!(hash_coords(&[4096]), hash_coords(&[-4096]));
    }

    #[test]
    fn glyph_instance_is_80_bytes_and_16_byte_aligned() {
        assert_eq!(std::mem::size_of::<GlyphInstance>(), 80);
        assert_eq!(std::mem::size_of::<GlyphInstance>() % 16, 0);
    }
}
