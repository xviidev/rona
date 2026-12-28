use crate::gpu::GpuEngine;
use crate::pipeline::{execute_render_plan, try_fused_nv12_export, BuiltFrame};
use crate::provider::{AssetStore, FrameProvider};
use crate::registry::EffectRegistry;
use crate::target::{AsyncExportTicket, ExportFormat, RenderOutput, RenderTarget};
use crate::text::fonts::{FontRegistry, TextLayoutMetrics, TextStyleSpec};
use crate::text::layout::{measure_text_doc_bounds, measure_text_doc_for_layout};
use crate::vector::cache::VectorCache;
use rona_core::{RenderPlan, TextDoc};
use vello::kurbo::Affine;
use vello::peniko::{Color, Fill};

/// Configuration for a `RenderContext` session.
#[derive(Debug, Clone)]
pub struct RenderConfig {
    pub doc_width: u32,
    pub doc_height: u32,
    pub out_width: u32,
    pub out_height: u32,
    /// Optional document-space camera crop `[doc_x0, doc_y0, doc_vw, doc_vh]` mapped to `(0..out_w, 0..out_h)`.
    pub view_rect: Option<[f64; 4]>,
    pub background_hex: Option<String>,
    pub bt709: bool,
    pub cache_budget_bytes: usize,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            doc_width: 1920,
            doc_height: 1080,
            out_width: 1920,
            out_height: 1080,
            view_rect: None,
            background_hex: None,
            bt709: true,
            cache_budget_bytes: 512 * 1024 * 1024,
        }
    }
}

impl RenderConfig {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            doc_width: width.max(1),
            doc_height: height.max(1),
            out_width: width.max(1),
            out_height: height.max(1),
            ..Self::default()
        }
    }

    pub fn scaled(doc_w: u32, doc_h: u32, out_w: u32, out_h: u32) -> Self {
        Self {
            doc_width: doc_w.max(1),
            doc_height: doc_h.max(1),
            out_width: out_w.max(1),
            out_height: out_h.max(1),
            ..Self::default()
        }
    }

    pub fn with_background(mut self, bg_hex: impl Into<String>) -> Self {
        self.background_hex = Some(bg_hex.into());
        self
    }

    pub fn with_background_opt(mut self, bg_hex: Option<String>) -> Self {
        self.background_hex = bg_hex;
        self
    }

    pub fn with_bt709(mut self, bt709: bool) -> Self {
        self.bt709 = bt709;
        self
    }

    pub fn with_cache_budget_bytes(mut self, bytes: usize) -> Self {
        self.cache_budget_bytes = bytes;
        self
    }
}

/// Typed error returned by `RenderContext` operations.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("GPU renderer unavailable: {0}")]
    GpuUnavailable(String),
    #[error("GPU render error: {0}")]
    Gpu(String),
    #[error("Invalid render dimensions: {0}x{1}")]
    InvalidDimensions(u32, u32),
    #[error("Invalid WGSL shader: {0}")]
    InvalidShader(String),
    #[error("I/O error: {0}")]
    Io(String),
}

impl From<String> for RenderError {
    fn from(msg: String) -> Self {
        Self::Gpu(msg)
    }
}

/// Isolated per-session rendering context owning its own `GpuEngine`, `FontRegistry`, and `VectorCache`.
/// Zero global `OnceLock` singletons — safe to run preview, export, Forma batch, and MCP concurrently.
pub struct RenderContext {
    engine: GpuEngine,
    registry: EffectRegistry,
    fonts: FontRegistry,
    cache: VectorCache,
    config: RenderConfig,
    export_slot: usize,
}

impl RenderContext {
    /// Creates an isolated headless `RenderContext` (for export, Forma batch, MCP, CI).
    /// On `wasm32` / WebGPU, use [`RenderContext::new_headless_async`] or [`RenderContext::from_wgpu`].
    pub fn new_headless(config: RenderConfig) -> Result<Self, RenderError> {
        let engine = GpuEngine::new_headless().map_err(RenderError::GpuUnavailable)?;
        let cache = VectorCache::new(config.cache_budget_bytes);
        Ok(Self {
            engine,
            registry: EffectRegistry::with_base(),
            fonts: FontRegistry::new(),
            cache,
            config,
            export_slot: 0,
        })
    }

    /// Asynchronously creates an isolated headless `RenderContext` (WebGPU/WASM, async runtimes, Android).
    pub async fn new_headless_async(config: RenderConfig) -> Result<Self, RenderError> {
        let engine = GpuEngine::new_headless_async()
            .await
            .map_err(RenderError::GpuUnavailable)?;
        let cache = VectorCache::new(config.cache_budget_bytes);
        Ok(Self {
            engine,
            registry: EffectRegistry::with_base(),
            fonts: FontRegistry::new(),
            cache,
            config,
            export_slot: 0,
        })
    }

    /// Creates an isolated `RenderContext` sharing an external `wgpu::Device` & `wgpu::Queue`
    /// (zero-copy for live preview in `egui_wgpu` / Android / iOS).
    pub fn from_wgpu(
        device: wgpu::Device,
        queue: wgpu::Queue,
        config: RenderConfig,
    ) -> Result<Self, RenderError> {
        let engine =
            GpuEngine::from_device_queue(device, queue).map_err(RenderError::GpuUnavailable)?;
        let cache = VectorCache::new(config.cache_budget_bytes);
        Ok(Self {
            engine,
            registry: EffectRegistry::with_base(),
            fonts: FontRegistry::new(),
            cache,
            config,
            export_slot: 0,
        })
    }

    pub fn config(&self) -> &RenderConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: RenderConfig) {
        self.config = config;
    }

    pub fn resize(&mut self, doc_w: u32, doc_h: u32, out_w: u32, out_h: u32) {
        self.config.doc_width = doc_w.max(1);
        self.config.doc_height = doc_h.max(1);
        self.config.out_width = out_w.max(1);
        self.config.out_height = out_h.max(1);
        self.config.view_rect = None;
    }

    pub fn set_view_rect(&mut self, view_rect: Option<[f64; 4]>) {
        self.config.view_rect = view_rect;
    }

    pub fn set_background_hex(&mut self, bg_hex: Option<String>) {
        self.config.background_hex = bg_hex;
    }

    /// Returns the active `EffectRegistry` (`base:*` and registered `vendor:*` effects/transitions).
    pub fn registry(&self) -> &EffectRegistry {
        &self.registry
    }

    /// Mutable access to register custom `vendor:*` effects/transitions or override `base:*` shaders.
    pub fn registry_mut(&mut self) -> &mut EffectRegistry {
        &mut self.registry
    }

    pub fn fonts(&self) -> &FontRegistry {
        &self.fonts
    }

    pub fn fonts_mut(&mut self) -> &mut FontRegistry {
        &mut self.fonts
    }

    pub fn readback_count(&self) -> u64 {
        self.engine.readback_count()
    }

    pub fn overlay_cache_stats(&self) -> (u64, u64) {
        self.engine.overlay_cache_stats()
    }

    /// Exposes the underlying `wgpu::Device` for zero-copy GPU texture import (e.g. Android `MediaCodec` `AHardwareBuffer`).
    pub fn device(&self) -> &wgpu::Device {
        &self.engine.device
    }

    /// Exposes the underlying `wgpu::Queue` for zero-copy GPU texture upload/submission.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.engine.queue
    }

    fn load_store_fonts(&mut self, assets: &AssetStore<'_>) {
        for &bytes in assets.custom_fonts {
            if !bytes.is_empty() {
                self.fonts.load_font_bytes(bytes);
            }
        }
    }

    /// Renders `plan` directly into an existing `wgpu::TextureView` (zero-copy, zero CPU readback).
    pub fn render_to_texture(
        &mut self,
        plan: &RenderPlan,
        frames: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
        target_view: &wgpu::TextureView,
    ) -> Result<(), RenderError> {
        self.load_store_fonts(assets);
        let dw = self.config.doc_width.max(1);
        let dh = self.config.doc_height.max(1);
        let w = self.config.out_width.max(1);
        let h = self.config.out_height.max(1);
        let bg_hex = self.config.background_hex.as_deref();

        match execute_render_plan(
            plan,
            dw,
            dh,
            w,
            h,
            self.config.view_rect,
            bg_hex,
            assets,
            frames,
            &self.engine,
            &self.registry,
            &mut self.fonts,
            &mut self.cache,
            false,
        )? {
            BuiltFrame::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = [
                    base_color_rgba[0] as f64 / 255.0,
                    base_color_rgba[1] as f64 / 255.0,
                    base_color_rgba[2] as f64 / 255.0,
                    base_color_rgba[3] as f64 / 255.0,
                ];
                self.engine
                    .render_vello_scene_into_texture_view(&scene, target_view, w, h, base_color, vello::AaConfig::Msaa16)
                    .map_err(RenderError::Gpu)
            }
            BuiltFrame::GpuAccumulated { width, height } => self
                .engine
                .gpu_accum_copy_to_texture_view(target_view, width, height)
                .map_err(RenderError::Gpu),
            BuiltFrame::PreRenderedRgba(_) => Err(RenderError::Gpu(
                "Unexpected RGBA shortcut in texture render".to_string(),
            )),
        }
    }

    /// Renders an arbitrary `vello::Scene` directly into a GPU `wgpu::TextureView`
    /// (zero CPU readback), used for atomic 0-frame-desync viewport gizmo overlays.
    pub fn render_vello_scene_to_texture(
        &mut self,
        scene: &vello::Scene,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        base_color: [f64; 4],
    ) -> Result<(), RenderError> {
        self.render_vello_scene_to_texture_with_aa(
            scene,
            target_view,
            width,
            height,
            base_color,
            vello::AaConfig::Msaa16,
        )
    }

    pub fn render_vello_scene_to_texture_with_aa(
        &mut self,
        scene: &vello::Scene,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        base_color: [f64; 4],
        aa_config: vello::AaConfig,
    ) -> Result<(), RenderError> {
        self.engine
            .render_vello_scene_into_texture_view(
                scene,
                target_view,
                width.max(1),
                height.max(1),
                base_color,
                aa_config,
            )
            .map_err(RenderError::Gpu)
    }

    /// Allocates a new `Rgba8Unorm` `wgpu::Texture` sized to `config.out_width x config.out_height`
    /// and renders `plan` directly into it (zero CPU readback).
    pub fn render_to_new_texture(
        &mut self,
        plan: &RenderPlan,
        frames: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
    ) -> Result<wgpu::Texture, RenderError> {
        let w = self.config.out_width.max(1);
        let h = self.config.out_height.max(1);
        let tex = self.engine.create_output_texture(w, h);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.render_to_texture(plan, frames, assets, &view)?;
        Ok(tex)
    }

    /// Renders `plan` into a straight-RGBA8 CPU byte vector (at most 1 final readback).
    pub fn render_to_rgba(
        &mut self,
        plan: &RenderPlan,
        frames: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
    ) -> Result<Vec<u8>, RenderError> {
        self.load_store_fonts(assets);
        let dw = self.config.doc_width.max(1);
        let dh = self.config.doc_height.max(1);
        let w = self.config.out_width.max(1);
        let h = self.config.out_height.max(1);
        let bg_hex = self.config.background_hex.as_deref();

        match execute_render_plan(
            plan,
            dw,
            dh,
            w,
            h,
            self.config.view_rect,
            bg_hex,
            assets,
            frames,
            &self.engine,
            &self.registry,
            &mut self.fonts,
            &mut self.cache,
            true,
        )? {
            BuiltFrame::PreRenderedRgba(rgba) => Ok(rgba),
            BuiltFrame::GpuAccumulated { width, height } => self
                .engine
                .gpu_accum_finish_rgba(width, height)
                .map_err(RenderError::Gpu),
            BuiltFrame::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = Color::from_rgba8(
                    base_color_rgba[0],
                    base_color_rgba[1],
                    base_color_rgba[2],
                    base_color_rgba[3],
                );
                self.engine
                    .render_vello_scene_rgba(&scene, w, h, base_color)
                    .map_err(RenderError::Gpu)
            }
        }
    }

    /// Submits an async double-buffered export frame (`ExportFormat::Nv12` or `ExportFormat::Rgba8`)
    /// without blocking the CPU. Call `collect_export_frame(ticket)` after submitting the next frame
    /// to overlap GPU frame N with CPU frame N-1.
    pub fn submit_export_frame(
        &mut self,
        plan: &RenderPlan,
        frames: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
        format: ExportFormat,
    ) -> Result<AsyncExportTicket, RenderError> {
        let slot = self.export_slot % 3;
        self.export_slot = self.export_slot.wrapping_add(1);
        self.submit_export_frame_in_slot(slot, plan, frames, assets, format)
    }

    fn submit_export_frame_in_slot(
        &mut self,
        slot: usize,
        plan: &RenderPlan,
        frames: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
        format: ExportFormat,
    ) -> Result<AsyncExportTicket, RenderError> {
        self.load_store_fonts(assets);
        let dw = self.config.doc_width.max(1);
        let dh = self.config.doc_height.max(1);
        let (w, h) = match format {
            ExportFormat::Nv12 { .. } => (self.config.out_width.max(4), self.config.out_height.max(2)),
            ExportFormat::Rgba8 => (self.config.out_width.max(1), self.config.out_height.max(1)),
        };
        let bg_hex = self.config.background_hex.as_deref();
        let mut frames_opt = frames;

        if let Some(ticket) = try_fused_nv12_export(
            slot,
            plan,
            dw,
            dh,
            w,
            h,
            bg_hex,
            &mut frames_opt,
            &self.engine,
            format,
        )
        .map_err(RenderError::Gpu)?
        {
            return Ok(ticket);
        }

        match execute_render_plan(
            plan,
            dw,
            dh,
            w,
            h,
            None,
            bg_hex,
            assets,
            frames_opt,
            &self.engine,
            &self.registry,
            &mut self.fonts,
            &mut self.cache,
            false,
        )? {
            BuiltFrame::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = Color::from_rgba8(
                    base_color_rgba[0],
                    base_color_rgba[1],
                    base_color_rgba[2],
                    base_color_rgba[3],
                );
                self.engine
                    .submit_export_async(slot, false, Some((&scene, base_color)), w, h, format)
                    .map_err(RenderError::Gpu)
            }
            BuiltFrame::GpuAccumulated { width, height } => self
                .engine
                .submit_export_async(slot, true, None, width, height, format)
                .map_err(RenderError::Gpu),
            BuiltFrame::PreRenderedRgba(_) => Err(RenderError::Gpu(
                "Unexpected RGBA shortcut in async export render".to_string(),
            )),
        }
    }

    /// Waits for `ticket.submission_index` and collects the exported frame bytes.
    pub fn collect_export_frame(&self, ticket: AsyncExportTicket) -> Result<Vec<u8>, RenderError> {
        self.engine
            .collect_export_async(ticket)
            .map_err(RenderError::Gpu)
    }

    /// Waits for `ticket.submission_index` and writes exported frame bytes into `dst` (reusing its capacity).
    pub fn collect_export_frame_into(
        &self,
        ticket: AsyncExportTicket,
        dst: &mut Vec<u8>,
    ) -> Result<(), RenderError> {
        self.engine
            .collect_export_async_into(ticket, dst)
            .map_err(RenderError::Gpu)
    }

    /// Unified target dispatch across `TextureView`, `RgbaCpu`, `Nv12AsyncRing`, and `Svg`.
    pub fn render_to_target(
        &mut self,
        plan: &RenderPlan,
        frames: Option<&mut dyn FrameProvider>,
        assets: &AssetStore<'_>,
        target: RenderTarget<'_>,
    ) -> Result<RenderOutput, RenderError> {
        match target {
            RenderTarget::TextureView(view) => {
                self.render_to_texture(plan, frames, assets, view)?;
                Ok(RenderOutput::TextureWritten)
            }
            RenderTarget::RgbaCpu => {
                let rgba = self.render_to_rgba(plan, frames, assets)?;
                Ok(RenderOutput::Rgba(rgba))
            }
            RenderTarget::Nv12AsyncRing { slot, bt709 } => {
                let ticket = self.submit_export_frame_in_slot(
                    slot,
                    plan,
                    frames,
                    assets,
                    ExportFormat::Nv12 { bt709 },
                )?;
                Ok(RenderOutput::AsyncExport(ticket))
            }
            #[cfg(feature = "svg")]
            RenderTarget::Svg => {
                self.load_store_fonts(assets);
                let svg = crate::svg::render_plan_to_svg_with_registry(
                    plan,
                    self.config.doc_width.max(1),
                    self.config.doc_height.max(1),
                    self.config.background_hex.as_deref(),
                    assets.elements,
                    &mut self.fonts,
                );
                Ok(RenderOutput::Svg(svg))
            }
        }
    }

    /// Validates WGSL compute shader syntax and compiles it on this context's `wgpu::Device`.
    pub fn validate_wgsl(&self, source: &str) -> Result<(), RenderError> {
        self.engine
            .validate_wgsl(source)
            .map_err(RenderError::InvalidShader)
    }

    /// Structural WGSL validation without needing an active GPU device.
    pub fn validate_wgsl_static(source: &str) -> Result<(), RenderError> {
        GpuEngine::validate_wgsl_static(source).map_err(RenderError::InvalidShader)
    }

    pub fn measure_text(&mut self, spec: &TextStyleSpec<'_>) -> TextLayoutMetrics {
        self.fonts.measure_text(spec)
    }

    pub fn measure_text_doc_bounds(
        &mut self,
        doc: &TextDoc,
        box_w: Option<f32>,
        box_h: Option<f32>,
    ) -> (f32, f32) {
        measure_text_doc_bounds(doc, box_w, box_h, &mut self.fonts)
    }

    pub fn measure_text_doc_for_layout(
        &mut self,
        doc: &TextDoc,
        max_width: Option<f32>,
    ) -> rona_core::Vec2 {
        measure_text_doc_for_layout(doc, max_width, &mut self.fonts)
    }

    /// Rasterizes a single SVG path (`d`) as white straight-RGBA8 on GPU via Vello.
    pub fn rasterize_svg_path(
        &mut self,
        d: &str,
        vb_w: f32,
        vb_h: f32,
        px_w: u32,
        px_h: u32,
    ) -> Result<Vec<u8>, RenderError> {
        let w = px_w.max(1);
        let h = px_h.max(1);
        let path = self
            .cache
            .parse_svg_path(d)
            .ok_or_else(|| RenderError::Gpu("Invalid SVG path data".to_string()))?;
        let sx = w as f64 / vb_w.max(1.0) as f64;
        let sy = h as f64 / vb_h.max(1.0) as f64;
        let mut scene = vello::Scene::new();
        scene.fill(
            Fill::NonZero,
            Affine::scale_non_uniform(sx, sy),
            Color::WHITE,
            None,
            path.as_ref(),
        );
        self.engine
            .render_vello_scene_rgba(&scene, w, h, Color::TRANSPARENT)
            .map_err(RenderError::Gpu)
    }

    /// Releases per-session text caches, static asset caches, and VRAM scratch pools.
    pub fn trim_memory(&mut self) {
        self.fonts.clear_caches();
        self.cache.clear();
        self.engine.trim_scratch_buffers();
    }
}
