use rona_core::{RenderPlan, TextDoc};
use rona_render::{
    wgpu, AssetStore, FontRegistry, FrameProvider, RenderConfig, RenderContext, TextLayoutMetrics,
    TextStyleSpec,
};
use std::collections::HashMap;

struct GpuTextureSlot {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    tex_id: egui::TextureId,
    width: u32,
    height: u32,
    key: u64,
}

/// Zero-copy GPU preview bridge that renders `RenderPlan` directly into a `wgpu::Texture`
/// on the shared `egui_wgpu` device/queue via `RenderContext::render_to_texture` and registers
/// it as a native `egui::TextureId` with zero CPU readback.
pub struct ZeroCopyGpuPreview {
    render_state: eframe::egui_wgpu::RenderState,
    render_ctx: RenderContext,
    slots: HashMap<String, GpuTextureSlot>,
}

impl ZeroCopyGpuPreview {
    pub fn new(render_state: eframe::egui_wgpu::RenderState) -> Option<Self> {
        let render_ctx = RenderContext::from_wgpu(
            render_state.device.clone(),
            render_state.queue.clone(),
            RenderConfig::default(),
        )
        .ok()?;
        Some(Self {
            render_state,
            render_ctx,
            slots: HashMap::new(),
        })
    }

    pub fn fonts(&self) -> &FontRegistry {
        self.render_ctx.fonts()
    }

    pub fn fonts_mut(&mut self) -> &mut FontRegistry {
        self.render_ctx.fonts_mut()
    }

    pub fn measure_text(&mut self, spec: &TextStyleSpec<'_>, custom_fonts: &[&[u8]]) -> TextLayoutMetrics {
        for &b in custom_fonts {
            self.render_ctx.fonts_mut().load_font_bytes(b);
        }
        self.render_ctx.measure_text(spec)
    }

    pub fn measure_text_doc_bounds(
        &mut self,
        doc: &TextDoc,
        box_w: Option<f32>,
        box_h: Option<f32>,
        custom_fonts: &[&[u8]],
    ) -> (f32, f32) {
        for &b in custom_fonts {
            self.render_ctx.fonts_mut().load_font_bytes(b);
        }
        self.render_ctx.measure_text_doc_bounds(doc, box_w, box_h)
    }

    /// Returns a cached native `egui::TextureId` without re-evaluating `RenderPlan`.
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
        assets: &AssetStore<'_>,
        frames: Option<&mut dyn FrameProvider>,
    ) -> Option<(egui::TextureId, u32, u32)> {
        let w = out_w.max(1);
        let h = out_h.max(1);
        self.render_ctx.set_config(
            RenderConfig::scaled(doc_w, doc_h, w, h)
                .with_background_opt(bg_hex.map(ToOwned::to_owned)),
        );

        if let Some(slot) = self.slots.get_mut(slot_name) {
            if slot.width == w && slot.height == h {
                if slot.key == cache_key {
                    return Some((slot.tex_id, w, h));
                }
                // Reuse existing wgpu::Texture + TextureView + egui::TextureId (zero alloc, zero readback!)
                self.render_ctx
                    .render_to_texture(plan, frames, assets, &slot.view)
                    .ok()?;
                slot.key = cache_key;
                return Some((slot.tex_id, w, h));
            }
        }

        let texture = self
            .render_ctx
            .render_to_new_texture(plan, frames, assets)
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

        if self.slots.len() >= 32 && slot_name.starts_with("forma_page_thumb_") && !self.slots.contains_key(slot_name) {
            if let Some(evict_key) = self
                .slots
                .keys()
                .find(|k| k.starts_with("forma_page_thumb_") && k.as_str() != slot_name)
                .cloned()
            {
                if let Some(old_slot) = self.slots.remove(&evict_key) {
                    self.render_state.renderer.write().free_texture(&old_slot.tex_id);
                }
            }
        }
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
