use rona_core::{RenderPlan, RonaPackage};
use rona_render::{wgpu, FrameProvider, RenderContext};
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

struct GpuTextureSlot {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    tex_id: egui::TextureId,
    width: u32,
    height: u32,
    key: u64,
}

/// Zero-copy GPU preview bridge that renders `RenderPlan` directly into a `wgpu::Texture`
/// on the shared `egui_wgpu` device/queue and registers/updates it as a native egui texture
/// with zero CPU readback.
pub struct ZeroCopyGpuPreview {
    render_state: eframe::egui_wgpu::RenderState,
    render_ctx: RenderContext,
    slots: HashMap<String, GpuTextureSlot>,
}

impl ZeroCopyGpuPreview {
    pub fn new(render_state: eframe::egui_wgpu::RenderState) -> Option<Self> {
        let render_ctx =
            RenderContext::from_wgpu(render_state.device.clone(), render_state.queue.clone())
                .ok()?;
        Some(Self {
            render_state,
            render_ctx,
            slots: HashMap::new(),
        })
    }

    /// Mengembalikan tekstur slot yang sudah ter-cache tanpa perlu mengevaluasi `RenderPlan` ulang.
    pub fn get_cached_slot(
        &self,
        slot_name: &str,
        cache_key: u64,
        out_w: u32,
        out_h: u32,
    ) -> Option<(egui::TextureId, u32, u32)> {
        let w = out_w.max(1);
        let h = out_h.max(1);
        let slot = self.slots.get(slot_name)?;
        if slot.width == w && slot.height == h && slot.key == cache_key {
            Some((slot.tex_id, w, h))
        } else {
            None
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_plan_slot(
        &mut self,
        slot_name: &str,
        cache_key: u64,
        plan: &RenderPlan,
        doc_w: u32,
        doc_h: u32,
        out_w: u32,
        out_h: u32,
        bg_hex: Option<&str>,
        elements: &[RonaPackage],
        asset_paths: &HashMap<Uuid, PathBuf>,
        bundled_assets: &HashMap<String, Vec<u8>>,
        custom_fonts: &[&[u8]],
        frames: Option<&mut dyn FrameProvider>,
    ) -> Option<(egui::TextureId, u32, u32)> {
        let w = out_w.max(1);
        let h = out_h.max(1);

        if let Some(slot) = self.slots.get_mut(slot_name) {
            if slot.width == w && slot.height == h {
                if slot.key == cache_key {
                    return Some((slot.tex_id, w, h));
                }
                // Reuse existing wgpu::Texture + TextureView + egui::TextureId (zero texture allocation!)
                self.render_ctx
                    .render_plan_into_texture_view(
                        plan,
                        doc_w,
                        doc_h,
                        w,
                        h,
                        &slot.view,
                        bg_hex,
                        elements,
                        asset_paths,
                        bundled_assets,
                        custom_fonts,
                        frames,
                        None,
                    )
                    .ok()?;
                slot.key = cache_key;
                return Some((slot.tex_id, w, h));
            }
        }

        let texture = self
            .render_ctx
            .render_plan_to_texture(
                plan,
                doc_w,
                doc_h,
                w,
                h,
                bg_hex,
                elements,
                asset_paths,
                bundled_assets,
                custom_fonts,
                frames,
                None,
            )
            .ok()?;

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let existing_id = self.slots.get(slot_name).map(|s| s.tex_id);
        let tex_id = if let Some(id) = existing_id {
            self.render_state
                .renderer
                .write()
                .update_egui_texture_from_wgpu_texture(
                    &self.render_state.device,
                    &view,
                    wgpu::FilterMode::Linear,
                    id,
                );
            id
        } else {
            self.render_state
                .renderer
                .write()
                .register_native_texture(
                    &self.render_state.device,
                    &view,
                    wgpu::FilterMode::Linear,
                )
        };

        self.slots.insert(
            slot_name.to_string(),
            GpuTextureSlot {
                _texture: texture,
                view,
                tex_id,
                width: w,
                height: h,
                key: cache_key,
            },
        );

        Some((tex_id, w, h))
    }

    pub fn clear_slots(&mut self) {
        let mut renderer = self.render_state.renderer.write();
        for (_, slot) in self.slots.drain() {
            renderer.free_texture(&slot.tex_id);
        }
    }
}

impl Drop for ZeroCopyGpuPreview {
    fn drop(&mut self) {
        self.clear_slots();
    }
}
