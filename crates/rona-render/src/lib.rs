pub mod gpu;
pub mod svg;
pub use gpu::validate_wgsl_shader;
pub use gpu::AsyncNv12Ticket;
pub use wgpu;

pub mod text;
pub use text::{
    GpuGlyphRun, TextLayoutMetrics, TextLineMetrics, TextRenderer, TextStyleSpec,
    BUNDLED_FALLBACK_FONT, MAX_LINE_HEIGHT, MIN_LINE_HEIGHT,
};
pub use svg::{
    page_to_svg, render_items_to_svg, render_items_to_svg_with_fonts, render_plan_to_svg,
};

use rona_core::{
    evaluate_rona, evaluate_rona_with_duration, parse_hex_rgba, BlendMode, DropShadow, FillRule,
    FilterEffect, LineCap, LineJoin, MediaFit, Paint, RenderItem, RenderPlan, ResolvedNodeBody,
    ResolvedTextDoc, ResolvedTextSpan, Rona, RonaPackage, StrokeAlign, StrokeSpec, TextAlign,
    TextBackgroundMode, TransitionKind,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;
use vello::kurbo::{self, Affine, BezPath, Cap, Join, Point, Rect, RoundedRect, Shape, Stroke};
use vello::peniko::{self, Blob, Color, Extend, Fill, FontData, Gradient, ImageAlphaType, ImageBrush, ImageData, ImageFormat, Mix};

/// Trait penyedia frame video untuk `rona-render` (diimplementasikan oleh `rona-reel` / `rona-media`).
pub trait FrameProvider {
    fn sample_video_frame(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Vec<u8>>;

    /// Varian zero-copy `Arc<Vec<u8>>` agar kompositor tidak meng-clone buffer 8 MB tiap hit cache.
    fn sample_video_frame_shared(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        self.sample_video_frame(asset_id, media_time, width, height)
            .map(Arc::new)
    }

    /// Varian dengan `MediaFit` eksplisit untuk `Video` (`Contain` / `Cover` / `Fill`).
    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        _fit: MediaFit,
    ) -> Option<Arc<Vec<u8>>> {
        self.sample_video_frame_shared(asset_id, media_time, width, height)
    }

    /// Opsional: menyediakan pasangan frame `(buf_a, buf_b)` ukuran `width x height` untuk node `Transition`.
    fn sample_transition_pair(
        &mut self,
        _target_a: Option<Uuid>,
        _target_b: Option<Uuid>,
        _timeline_time: f64,
        _width: u32,
        _height: u32,
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        None
    }

    /// Varian zero-copy `Arc<Vec<u8>>` untuk pasangan frame `Transition`.
    fn sample_transition_pair_shared(
        &mut self,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(Arc<Vec<u8>>, Arc<Vec<u8>>)> {
        self.sample_transition_pair(target_a, target_b, timeline_time, width, height)
            .map(|(a, b)| (Arc::new(a), Arc::new(b)))
    }
}

/// Memuat indeks font sistem (`rona-text` `FontSystem`) & inisialisasi GPU `WgpuShaderRunner` di background thread.
pub fn warmup_fonts() {
    std::thread::spawn(|| {
        let _ = TextRenderer::shared();
        let _ = gpu::WgpuShaderRunner::shared();
    });
}

fn hash_font_bytes(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.len().hash(&mut h);
    if bytes.len() <= 65536 {
        bytes.hash(&mut h);
    } else {
        bytes[..4096].hash(&mut h);
        bytes[bytes.len() - 4096..].hash(&mut h);
        let step = (bytes.len() / 64).max(1);
        for b in bytes.iter().step_by(step) {
            b.hash(&mut h);
        }
    }
    h.finish()
}

fn ensure_custom_fonts_loaded(custom_fonts: &[&[u8]]) {
    if custom_fonts.is_empty() {
        return;
    }
    static LOADED_FONTS: OnceLock<Mutex<HashSet<u64>>> = OnceLock::new();
    let seen = LOADED_FONTS.get_or_init(|| Mutex::new(HashSet::new()));
    let mut pending: Vec<&[u8]> = Vec::new();
    if let Ok(mut guard) = seen.lock() {
        for &bytes in custom_fonts {
            if bytes.is_empty() {
                continue;
            }
            let h = hash_font_bytes(bytes);
            if guard.insert(h) {
                pending.push(bytes);
            }
        }
    }
    if !pending.is_empty() {
        if let Ok(mut tr) = TextRenderer::shared().lock() {
            for bytes in pending {
                tr.load_font_bytes(bytes);
            }
        }
    }
}

/// Mengukur dimensi eksak teks menggunakan `rona-text` (`cosmic-text`).
pub fn measure_text_layout(spec: &TextStyleSpec<'_>, custom_fonts: &[&[u8]]) -> TextLayoutMetrics {
    ensure_custom_fonts_loaded(custom_fonts);
    let Ok(mut tr) = TextRenderer::shared().lock() else {
        return TextLayoutMetrics::default();
    };
    tr.measure_text(spec)
}

/// Mengukur ukuran bounding box visual `(width, height)` dari `rona_core::TextDoc` memakai
/// mesin layout yang identik dengan `draw_text_doc_into_scene` (termasuk `spans`, `letter_spacing`,
/// `background` padding, dan `stroke`) agar gizmo di monitor presisi 1:1 dengan hasil render.
pub fn measure_text_doc_bounds(doc: &rona_core::TextDoc, custom_fonts: &[&[u8]]) -> (f32, f32) {
    ensure_custom_fonts_loaded(custom_fonts);
    let resolved = ResolvedTextDoc {
        spans: doc
            .spans
            .iter()
            .map(|sp| ResolvedTextSpan {
                text: match &sp.text { rona_core::Bindable::Static(v) | rona_core::Bindable::Input { fallback: v, .. } => v.clone() },
                font_family: sp
                    .font_family
                    .clone()
                    .unwrap_or_else(|| doc.font_family.clone()),
                font_size: sp.font_size.unwrap_or(doc.font_size),
                font_weight: sp.font_weight.unwrap_or(doc.font_weight),
                italic: sp.italic || doc.italic,
                fill: sp
                    .fill
                    .as_ref()
                    .map(|b| match b { rona_core::Bindable::Static(v) | rona_core::Bindable::Input { fallback: v, .. } => v.clone() })
                    .unwrap_or_else(|| doc.fill.clone()),
                stroke: sp.stroke.clone(),
                underline: sp.underline,
                strikethrough: sp.strikethrough,
                highlight: None,
                scale: 1.0,
                active_progress: 0.0,
                ..Default::default()
            })
            .collect(),
        font_family: doc.font_family.clone(),
        font_size: doc.font_size,
        font_weight: doc.font_weight,
        italic: doc.italic,
        fill: doc.fill.clone(),
        stroke: doc.stroke.clone(),
        align: doc.align,
        line_height: doc.line_height,
        letter_spacing: doc.letter_spacing,
        wrap_width: doc.wrap_width,
        ellipsis: doc.ellipsis,
        background: doc.background.clone(),
        text_reveal: 1.0,
    };
    let mut tr_opt: Option<&mut text::TextRenderer> = None;
    let layout = layout_text_doc_lines(&resolved, &mut tr_opt);
    let (vis_top, vis_bot, _) = compute_text_doc_visual_metrics(&layout);
    let vis_h = (vis_bot - vis_top).max(doc.font_size as f64);
    let vis_w = layout.max_line_w.max((doc.font_size * 0.6) as f64);
    let (bg_px, bg_py) = doc
        .background
        .as_ref()
        .map(|bg| ((bg.padding_x * 2.0) as f64, (bg.padding_y * 2.0) as f64))
        .unwrap_or((8.0, 6.0));
    let st_pad = doc
        .stroke
        .as_ref()
        .map(|s| (s.width * 2.0) as f64)
        .unwrap_or(0.0);
    (
        ((vis_w + bg_px + st_pad) as f32).max(48.0),
        ((vis_h + bg_py + st_pad) as f32).max(24.0),
    )
}

/// Merasterisasi teks ke buffer RGBA8 menggunakan `rona-text` (`cosmic-text`).
pub fn render_text_rgba(
    spec: &TextStyleSpec<'_>,
    pad_x: f32,
    pad_y: f32,
    custom_fonts: &[&[u8]],
) -> Option<(u32, u32, Vec<u8>, TextLayoutMetrics)> {
    ensure_custom_fonts_loaded(custom_fonts);
    let mut tr = TextRenderer::shared().lock().ok()?;
    Some(tr.render_text_rgba(spec, pad_x, pad_y))
}

/// Membundel byte font sistem yang dipakai oleh node `Text` (`TextDoc`) ke `pkg.assets` dan `pkg.root.fonts`
/// agar file `.rona` tetap portabel lintas-OS (Windows <-> Android).
pub fn bundle_used_fonts(pkg: &mut RonaPackage) {
    fn push_face(out: &mut Vec<(String, bool, bool)>, fam: &str, bold: bool, italic: bool) {
        let fam = fam.trim();
        if !fam.is_empty()
            && !fam.eq_ignore_ascii_case("Default")
            && !out.iter().any(|(f, b, i)| f == fam && *b == bold && *i == italic)
        {
            out.push((fam.to_string(), bold, italic));
        }
    }

    fn collect_faces(node: &Rona, out: &mut Vec<(String, bool, bool)>) {
        if let rona_core::RonaBody::Text(doc) = &node.body {
            let base_fam = doc.font_family.trim();
            push_face(out, base_fam, doc.font_weight >= 600, doc.italic);
            for sp in &doc.spans {
                let fam = sp.font_family.as_deref().unwrap_or(base_fam);
                let bold = sp.font_weight.unwrap_or(doc.font_weight) >= 600;
                let italic = sp.italic || doc.italic;
                push_face(out, fam, bold, italic);
            }
        }
        for child in &node.children {
            collect_faces(child, out);
        }
    }

    let mut faces = Vec::new();
    collect_faces(&pkg.root, &mut faces);
    for (fam, bold, italic) in faces {
        let slug: String = fam
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let suffix = match (bold, italic) {
            (false, false) => "",
            (true, false) => "_bold",
            (false, true) => "_italic",
            (true, true) => "_bold_italic",
        };
        let rel_path = format!("fonts/{slug}{suffix}.ttf");
        let weight = if bold { 700 } else { 400 };
        if pkg.assets.contains_key(&rel_path) {
            continue;
        }
        if let Some(bytes) = load_font_family_bytes(&fam, bold, italic) {
            pkg.assets.insert(rel_path.clone(), bytes);
            if let Some(existing) = pkg.root.fonts.iter_mut().find(|f| {
                f.family == fam && (f.weight >= 600) == bold && f.italic == italic
            }) {
                if existing.rel_path.is_empty() {
                    existing.rel_path = rel_path;
                }
            } else {
                pkg.root.fonts.push(rona_core::FontSpec {
                    family: fam,
                    rel_path,
                    weight,
                    italic,
                });
            }
        }
    }
}

/// Mengembalikan daftar unik nama keluarga font sistem (Windows, Android, dll.) yang terindeks.
pub fn list_system_font_families() -> &'static [String] {
    static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        TextRenderer::shared()
            .lock()
            .map(|tr| tr.system_font_families())
            .unwrap_or_default()
    })
}

/// Mengambil byte file font dari `TextRenderer` (`cosmic-text::fontdb`) untuk `family` tertentu.
pub fn load_font_family_bytes(family: &str, bold: bool, italic: bool) -> Option<Vec<u8>> {
    let tr = TextRenderer::shared().lock().ok()?;
    tr.load_font_family_bytes(family, bold, italic)
}

/// Mengevaluasi pohon `Rona` pada `time` lewat `evaluate_rona` dan merender ke buffer RGBA8 di GPU.
#[allow(clippy::too_many_arguments)]
pub fn render_rona_rgba(
    root: &Rona,
    time: f64,
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    custom_fonts: &[&[u8]],
) -> Result<Vec<u8>, String> {
    render_rona_rgba_scaled(
        root,
        time,
        width,
        height,
        width,
        height,
        bg_hex,
        elements,
        asset_paths,
        custom_fonts,
    )
}

/// Mengevaluasi pohon `Rona` dan merender dokumen `(doc_w, doc_h)` ke buffer RGBA8 berukuran `(out_w, out_h)` di GPU.
#[allow(clippy::too_many_arguments)]
pub fn render_rona_rgba_scaled(
    root: &Rona,
    time: f64,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    custom_fonts: &[&[u8]],
) -> Result<Vec<u8>, String> {
    let plan = evaluate_rona(root, time, &HashMap::new());
    render_plan_rgba_scaled(
        &plan,
        doc_w,
        doc_h,
        out_w,
        out_h,
        bg_hex,
        elements,
        asset_paths,
        custom_fonts,
    )
}

/// Merender `RenderPlan` hasil `evaluate_rona` menjadi buffer piksel RGBA8 (unpremultiplied) di GPU.
pub fn render_plan_rgba(
    plan: &RenderPlan,
    width: u32,
    height: u32,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    custom_fonts: &[&[u8]],
) -> Result<Vec<u8>, String> {
    render_plan_rgba_scaled(
        plan,
        width,
        height,
        width,
        height,
        bg_hex,
        elements,
        asset_paths,
        custom_fonts,
    )
}

/// Merender `RenderPlan` dokumen `(doc_w, doc_h)` ke buffer piksel RGBA8 berukuran `(out_w, out_h)` di GPU.
#[allow(clippy::too_many_arguments)]
pub fn render_plan_rgba_scaled(
    plan: &RenderPlan,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    custom_fonts: &[&[u8]],
) -> Result<Vec<u8>, String> {
    render_plan_rgba_scaled_with_frames(
        plan,
        doc_w,
        doc_h,
        out_w,
        out_h,
        bg_hex,
        elements,
        asset_paths,
        custom_fonts,
        None,
    )
}

/// Merender `RenderPlan` lengkap dengan `FrameProvider` untuk `ResolvedNodeBody::Video` dan `WgpuShaderRunner` untuk semua node di GPU.
#[allow(clippy::too_many_arguments)]
pub fn render_plan_rgba_scaled_with_frames(
    plan: &RenderPlan,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    custom_fonts: &[&[u8]],
    frames: Option<&mut dyn FrameProvider>,
) -> Result<Vec<u8>, String> {
    let empty_assets = HashMap::new();
    render_plan_rgba_scaled_with_assets(
        plan,
        doc_w,
        doc_h,
        out_w,
        out_h,
        bg_hex,
        elements,
        asset_paths,
        &empty_assets,
        custom_fonts,
        frames,
    )
}

/// Trait ekstensi agar aplikasi dapat merender node `RonaBody::Custom` di backend GPU maupun SVG.
pub trait CustomNodeRenderer {
    fn render_gpu(
        &self,
        _scene: &mut vello::Scene,
        _transform: Affine,
        _item: &RenderItem,
        _kind: &str,
        _data: &HashMap<String, rona_core::serde_json::Value>,
    ) {
    }

    fn render_svg(
        &self,
        _item: &RenderItem,
        _kind: &str,
        _data: &HashMap<String, rona_core::serde_json::Value>,
    ) -> Option<String> {
        None
    }
}

/// Merender `RenderPlan` lengkap dengan `FrameProvider`, `asset_paths`, dan `bundled_assets` (aset tertanam `.rona`)
/// sepenuhnya di GPU menggunakan `vello` + `wgpu` compute shaders.
#[allow(clippy::too_many_arguments)]
pub fn render_plan_rgba_scaled_with_assets(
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
) -> Result<Vec<u8>, String> {
    render_plan_rgba_scaled_with_custom(
        plan,
        doc_w,
        doc_h,
        out_w,
        out_h,
        bg_hex,
        elements,
        asset_paths,
        bundled_assets,
        custom_fonts,
        frames,
        None,
    )
}

/// Kesalahan yang dihasilkan oleh [`RenderContext`].
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("GPU renderer unavailable: {0}")]
    GpuUnavailable(String),
    #[error("GPU render error: {0}")]
    Gpu(String),
}

impl From<String> for RenderError {
    fn from(msg: String) -> Self {
        Self::Gpu(msg)
    }
}

/// Konteks render per-sesi yang memiliki `WgpuShaderRunner` dan `TextRenderer` terisolasi
/// sehingga sesi paralel (misalnya Live Preview dan background Export) tidak saling berebut lock global.
pub struct RenderContext {
    runner: Option<gpu::WgpuShaderRunner>,
    text: text::TextRenderer,
}

impl RenderContext {
    /// Membuat sesi render headless baru dengan `wgpu::Device`, `wgpu::Queue`, `vello::Renderer`,
    /// dan `TextRenderer` terisolasi tanpa menyentuh singleton global.
    pub fn new_headless() -> Result<Self, RenderError> {
        let runner =
            gpu::WgpuShaderRunner::new_headless().map_err(RenderError::GpuUnavailable)?;
        Ok(Self {
            runner: Some(runner),
            text: text::TextRenderer::new(),
        })
    }

    /// Membuat sesi render terisolasi yang berbagi `wgpu::Device` dan `wgpu::Queue` eksternal
    /// (misalnya dari `egui_wgpu`).
    pub fn from_wgpu(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, RenderError> {
        let runner = gpu::WgpuShaderRunner::from_device_queue(device, queue)
            .map_err(RenderError::GpuUnavailable)?;
        Ok(Self {
            runner: Some(runner),
            text: text::TextRenderer::new(),
        })
    }

    fn ensure_session_fonts(&mut self, custom_fonts: &[&[u8]]) {
        for &bytes in custom_fonts {
            if !bytes.is_empty() {
                self.text.load_font_bytes(bytes);
            }
        }
    }

    /// Merender `RenderPlan` ke buffer piksel RGBA8 menggunakan runner dan text renderer terisolasi milik sesi ini.
    #[allow(clippy::too_many_arguments)]
    pub fn render_plan_rgba_scaled_with_custom(
        &mut self,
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
        custom: Option<&dyn CustomNodeRenderer>,
    ) -> Result<Vec<u8>, RenderError> {
        self.ensure_session_fonts(custom_fonts);
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| RenderError::GpuUnavailable("GPU runner not initialized".to_string()))?;
        let mut text_opt = Some(&mut self.text);
        let w = out_w.max(1);
        let h = out_h.max(1);
        match build_plan_scene(
            plan,
            doc_w,
            doc_h,
            out_w,
            out_h,
            bg_hex,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom,
            runner,
            &mut text_opt,
            true,
        )? {
            BuiltScene::PreRenderedRgba(rgba) => Ok(rgba),
            BuiltScene::GpuAccumulated { width, height } => runner.gpu_accum_finish_rgba(width, height).map_err(RenderError::Gpu),
            BuiltScene::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = Color::from_rgba8(
                    base_color_rgba[0],
                    base_color_rgba[1],
                    base_color_rgba[2],
                    base_color_rgba[3],
                );
                runner
                    .render_vello_scene_rgba(&scene, w, h, base_color, &[])
                    .map_err(RenderError::Gpu)
            }
        }
    }

    /// Merender `RenderPlan` langsung ke buffer NV12 (BT.709 / BT.601 TV-range) di GPU
    /// untuk export video ber-bandwidth rendah (-62.5% vs RGBA8).
    #[allow(clippy::too_many_arguments)]
    pub fn render_plan_nv12_scaled_with_custom(
        &mut self,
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
        custom: Option<&dyn CustomNodeRenderer>,
        bt709: bool,
    ) -> Result<Vec<u8>, RenderError> {
        self.ensure_session_fonts(custom_fonts);
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| RenderError::GpuUnavailable("GPU runner not initialized".to_string()))?;
        let mut text_opt = Some(&mut self.text);
        let w = out_w.max(4);
        let h = out_h.max(2);
        match build_plan_scene(
            plan,
            doc_w,
            doc_h,
            w,
            h,
            bg_hex,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom,
            runner,
            &mut text_opt,
            false,
        )? {
            BuiltScene::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = Color::from_rgba8(
                    base_color_rgba[0],
                    base_color_rgba[1],
                    base_color_rgba[2],
                    base_color_rgba[3],
                );
                runner
                    .render_vello_scene_nv12(&scene, w, h, base_color, &[], bt709)
                    .map_err(RenderError::Gpu)
            }
            BuiltScene::GpuAccumulated { width, height } => {
                let ticket = runner
                    .submit_nv12_async(0, true, None, width, height, bt709)
                    .map_err(RenderError::Gpu)?;
                runner.collect_nv12_async(ticket).map_err(RenderError::Gpu)
            }
            BuiltScene::PreRenderedRgba(_) => {
                Err(RenderError::Gpu("Unexpected RGBA shortcut in NV12 render".to_string()))
            }
        }
    }

    /// Merender `RenderPlan` langsung ke `wgpu::TextureView` yang sudah ada (zero-alloc & zero-copy).
    #[allow(clippy::too_many_arguments)]
    pub fn render_plan_into_texture_view(
        &mut self,
        plan: &RenderPlan,
        doc_w: u32,
        doc_h: u32,
        out_w: u32,
        out_h: u32,
        target_view: &wgpu::TextureView,
        bg_hex: Option<&str>,
        elements: &[RonaPackage],
        asset_paths: &HashMap<Uuid, PathBuf>,
        bundled_assets: &HashMap<String, Vec<u8>>,
        custom_fonts: &[&[u8]],
        frames: Option<&mut dyn FrameProvider>,
        custom: Option<&dyn CustomNodeRenderer>,
    ) -> Result<(), RenderError> {
        self.ensure_session_fonts(custom_fonts);
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| RenderError::GpuUnavailable("GPU runner not initialized".to_string()))?;
        let mut text_opt = Some(&mut self.text);
        let w = out_w.max(1);
        let h = out_h.max(1);
        match build_plan_scene(
            plan,
            doc_w,
            doc_h,
            out_w,
            out_h,
            bg_hex,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom,
            runner,
            &mut text_opt,
            false,
        )? {
            BuiltScene::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = [
                    base_color_rgba[0] as f64 / 255.0,
                    base_color_rgba[1] as f64 / 255.0,
                    base_color_rgba[2] as f64 / 255.0,
                    base_color_rgba[3] as f64 / 255.0,
                ];
                runner
                    .render_vello_scene_into_texture_view(&scene, target_view, w, h, base_color)
                    .map_err(RenderError::Gpu)
            }
            BuiltScene::GpuAccumulated { width, height } => runner
                .gpu_accum_copy_to_texture_view(target_view, width, height)
                .map_err(RenderError::Gpu),
            BuiltScene::PreRenderedRgba(_) => {
                Err(RenderError::Gpu("Unexpected RGBA shortcut in texture render".to_string()))
            }
        }
    }

    /// Merender `RenderPlan` langsung ke `wgpu::Texture` (`Rgba8Unorm`) di GPU tanpa readback CPU (zero-copy).
    #[allow(clippy::too_many_arguments)]
    pub fn render_plan_to_texture(
        &mut self,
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
        custom: Option<&dyn CustomNodeRenderer>,
    ) -> Result<wgpu::Texture, RenderError> {
        self.ensure_session_fonts(custom_fonts);
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| RenderError::GpuUnavailable("GPU runner not initialized".to_string()))?;
        let mut text_opt = Some(&mut self.text);
        let w = out_w.max(1);
        let h = out_h.max(1);
        match build_plan_scene(
            plan,
            doc_w,
            doc_h,
            out_w,
            out_h,
            bg_hex,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom,
            runner,
            &mut text_opt,
            false,
        )? {
            BuiltScene::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = [
                    base_color_rgba[0] as f64 / 255.0,
                    base_color_rgba[1] as f64 / 255.0,
                    base_color_rgba[2] as f64 / 255.0,
                    base_color_rgba[3] as f64 / 255.0,
                ];
                runner
                    .render_vello_scene_to_texture(&scene, w, h, base_color)
                    .map_err(RenderError::Gpu)
            }
            BuiltScene::GpuAccumulated { width, height } => {
                let empty = vello::Scene::new();
                let tex = runner
                    .render_vello_scene_to_texture(&empty, width, height, [0.0; 4])
                    .map_err(RenderError::Gpu)?;
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                runner
                    .gpu_accum_copy_to_texture_view(&view, width, height)
                    .map_err(RenderError::Gpu)?;
                Ok(tex)
            }
            BuiltScene::PreRenderedRgba(_) => {
                Err(RenderError::Gpu("Unexpected RGBA shortcut in texture render".to_string()))
            }
        }
    }

    /// Menjadwalkan render `RenderPlan` ke NV12 secara async pada slot ring buffer `0` atau `1`
    /// untuk double-buffered pipelining export 4K60 tanpa stall per-frame.
    #[allow(clippy::too_many_arguments)]
    pub fn submit_plan_nv12_async(
        &mut self,
        slot: usize,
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
        custom: Option<&dyn CustomNodeRenderer>,
        bt709: bool,
    ) -> Result<AsyncNv12Ticket, RenderError> {
        self.ensure_session_fonts(custom_fonts);
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| RenderError::GpuUnavailable("GPU runner not initialized".to_string()))?;
        let mut text_opt = Some(&mut self.text);
        let w = out_w.max(4);
        let h = out_h.max(2);
        match build_plan_scene(
            plan,
            doc_w,
            doc_h,
            w,
            h,
            bg_hex,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom,
            runner,
            &mut text_opt,
            false,
        )? {
            BuiltScene::Scene {
                scene,
                base_color_rgba,
            } => {
                let base_color = Color::from_rgba8(
                    base_color_rgba[0],
                    base_color_rgba[1],
                    base_color_rgba[2],
                    base_color_rgba[3],
                );
                runner
                    .submit_nv12_async(slot, false, Some((&scene, base_color)), w, h, bt709)
                    .map_err(RenderError::Gpu)
            }
            BuiltScene::GpuAccumulated { width, height } => runner
                .submit_nv12_async(slot, true, None, width, height, bt709)
                .map_err(RenderError::Gpu),
            BuiltScene::PreRenderedRgba(_) => {
                Err(RenderError::Gpu("Unexpected RGBA shortcut in async NV12 render".to_string()))
            }
        }
    }

    /// Mengambil byte NV12 dari tiket async yang sebelumnya disubmit lewat `submit_plan_nv12_async`.
    pub fn collect_nv12_async(&self, ticket: AsyncNv12Ticket) -> Result<Vec<u8>, RenderError> {
        let runner = self
            .runner
            .as_ref()
            .ok_or_else(|| RenderError::GpuUnavailable("GPU runner not initialized".to_string()))?;
        runner.collect_nv12_async(ticket).map_err(RenderError::Gpu)
    }
}

fn with_text_renderer<R>(
    text_renderer: &mut Option<&mut text::TextRenderer>,
    f: impl FnOnce(&mut text::TextRenderer) -> R,
) -> Option<R> {
    if let Some(tr) = text_renderer.as_deref_mut() {
        Some(f(tr))
    } else {
        TextRenderer::shared().lock().ok().map(|mut tr| f(&mut tr))
    }
}

#[allow(dead_code)]
enum BuiltScene {
    Scene {
        scene: vello::Scene,
        base_color_rgba: [u8; 4],
    },
    /// Hasil komposisi GPU-resident di `accum_buf` VRAM (0 mid-frame CPU readback).
    GpuAccumulated {
        width: u32,
        height: u32,
    },
    PreRenderedRgba(Vec<u8>),
}

#[allow(clippy::too_many_arguments)]
fn build_plan_scene(
    plan: &RenderPlan,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: &HashMap<String, Vec<u8>>,
    mut frames: Option<&mut dyn FrameProvider>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
    runner: &gpu::WgpuShaderRunner,
    text_renderer: &mut Option<&mut text::TextRenderer>,
    allow_rgba_shortcut: bool,
) -> Result<BuiltScene, String> {
    let dw = doc_w.max(1);
    let dh = doc_h.max(1);
    let w = out_w.max(1);
    let h = out_h.max(1);
    let sx_scale = w as f32 / dw as f32;
    let sy_scale = h as f32 / dh as f32;

    let mut base_color_rgba = bg_hex.and_then(parse_hex_rgba).unwrap_or([0, 0, 0, 0]);

    let opaque_tr_idx = plan.items.iter().rposition(|it| {
        matches!(it.body, ResolvedNodeBody::Transition { .. })
            && it.opacity >= 0.996
            && it.style.blend_mode == BlendMode::Normal
            && it.filters.is_empty()
    });

    let use_gpu_graph = plan.items.iter().any(|it| {
        it.opacity > 0.004
            && (matches!(it.body, ResolvedNodeBody::ShaderEffect { mix, .. } if mix > 0.004)
                || (matches!(it.body, ResolvedNodeBody::Adjustment) && !it.filters.is_empty())
                || matches!(it.body, ResolvedNodeBody::Transition { .. })
                || (!it.filters.is_empty() && !can_inline_media_filters(it)))
    });
    if use_gpu_graph {
        runner.gpu_accum_begin(w, h, base_color_rgba)?;
        base_color_rgba = [0, 0, 0, 0];
    }

    let mut scene = vello::Scene::new();
    let mut scene_has_content = false;

    if bg_hex.is_none() {
        if let Some(ref bg) = plan.background {
            render_canvas_background(
                &mut scene,
                runner,
                bg,
                plan,
                dw,
                dh,
                w,
                h,
                sx_scale,
                sy_scale,
                elements,
                asset_paths,
                bundled_assets,
                &mut frames,
                custom_renderer,
                text_renderer,
            )?;
            scene_has_content = true;
        }
    }

    for (idx, item) in plan.items.iter().enumerate() {
        let op = item.opacity.clamp(0.0, 1.0);
        if op <= 0.004 || matches!(item.body, ResolvedNodeBody::Empty) {
            continue;
        }
        if let Some(tr_i) = opaque_tr_idx {
            if idx < tr_i
                && matches!(item.body, ResolvedNodeBody::Video { .. })
                && !plan.items[idx + 1..tr_i]
                    .iter()
                    .any(|mid| matches!(mid.body, ResolvedNodeBody::ShaderEffect { .. } | ResolvedNodeBody::Adjustment))
            {
                continue;
            }
        }

        match &item.body {
            ResolvedNodeBody::Adjustment if !item.filters.is_empty() => {
                if scene_has_content {
                    runner.gpu_accum_composite_vello_scene(
                        &scene,
                        w,
                        h,
                        &[],
                        BlendMode::Normal,
                        1.0,
                    )?;
                    scene.reset();
                    scene_has_content = false;
                }
                runner.gpu_accum_apply_adjustment(
                    w,
                    h,
                    &item.filters,
                    item.style.blend_mode,
                    op,
                )?;
            }
            ResolvedNodeBody::Adjustment => {}
            ResolvedNodeBody::ShaderEffect {
                wgsl_inline,
                wgsl_rel_path,
                mix,
                uniforms,
                ..
            } if *mix > 0.004 => {
                let wgsl_src = wgsl_inline.clone().or_else(|| {
                    wgsl_rel_path.as_deref().and_then(|p| {
                        bundled_assets
                            .get(p)
                            .and_then(|b| std::str::from_utf8(b).ok())
                            .map(ToOwned::to_owned)
                            .or_else(|| std::fs::read_to_string(p).ok())
                    })
                });
                if let Some(src) = wgsl_src.as_deref() {
                    let mut extra = [0.0_f32; 16];
                    let mut keys: Vec<&String> = uniforms.keys().collect();
                    keys.sort();
                    let mut eidx = 0usize;
                    for k in keys {
                        if eidx >= 16 {
                            break;
                        }
                        match uniforms.get(k) {
                            Some(rona_core::ShaderUniform::Float(v)) => {
                                extra[eidx] = *v;
                                eidx += 1;
                            }
                            Some(rona_core::ShaderUniform::Vec2(v)) if eidx + 2 <= 16 => {
                                extra[eidx] = v[0];
                                extra[eidx + 1] = v[1];
                                eidx += 2;
                            }
                            Some(rona_core::ShaderUniform::Vec3(v)) if eidx + 3 <= 16 => {
                                extra[eidx..eidx + 3].copy_from_slice(v);
                                eidx += 3;
                            }
                            Some(rona_core::ShaderUniform::Vec4(v)) if eidx + 4 <= 16 => {
                                extra[eidx..eidx + 4].copy_from_slice(v);
                                eidx += 4;
                            }
                            Some(rona_core::ShaderUniform::Color(hex)) if eidx + 4 <= 16 => {
                                if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                                    extra[eidx] = r as f32 / 255.0;
                                    extra[eidx + 1] = g as f32 / 255.0;
                                    extra[eidx + 2] = b as f32 / 255.0;
                                    extra[eidx + 3] = a as f32 / 255.0;
                                    eidx += 4;
                                }
                            }
                            _ => {}
                        }
                    }
                    if scene_has_content {
                        runner.gpu_accum_composite_vello_scene(
                            &scene,
                            w,
                            h,
                            &[],
                            BlendMode::Normal,
                            1.0,
                        )?;
                        scene.reset();
                        scene_has_content = false;
                    }
                    runner.gpu_accum_apply_shader_effect(
                        w,
                        h,
                        src,
                        plan.time as f32,
                        *mix * op,
                        &extra,
                    )?;
                }
            }
            ResolvedNodeBody::Transition {
                kind,
                progress,
                direction_deg,
                target_a,
                target_b,
                custom_wgsl,
                ..
            } => {
                if let Some(fp) = frames.as_deref_mut() {
                    if let Some((buf_a, buf_b)) =
                        fp.sample_transition_pair_shared(*target_a, *target_b, plan.time, w, h)
                    {
                        if scene_has_content {
                            runner.gpu_accum_composite_vello_scene(
                                &scene,
                                w,
                                h,
                                &[],
                                BlendMode::Normal,
                                1.0,
                            )?;
                            scene.reset();
                            scene_has_content = false;
                        }
                        runner.gpu_accum_composite_transition(
                            &buf_a,
                            &buf_b,
                            w,
                            h,
                            *kind,
                            *progress,
                            *direction_deg,
                            custom_wgsl.as_deref(),
                            &item.filters,
                            item.style.blend_mode,
                            op,
                        )?;
                    }
                }
            }
            _ => {
                if !item.filters.is_empty() && !can_inline_media_filters(item) {
                    let mut sub_scene = vello::Scene::new();
                    draw_item_into_scene(
                        &mut sub_scene,
                        item,
                        dw,
                        dh,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        None,
                        elements,
                        asset_paths,
                        bundled_assets,
                        &mut frames,
                        custom_renderer,
                        Some(runner),
                        text_renderer,
                        1.0,
                    );
                    if scene_has_content {
                        runner.gpu_accum_composite_vello_scene(
                            &scene,
                            w,
                            h,
                            &[],
                            BlendMode::Normal,
                            1.0,
                        )?;
                        scene.reset();
                        scene_has_content = false;
                    }
                    runner.gpu_accum_composite_vello_scene(
                        &sub_scene,
                        w,
                        h,
                        &item.filters,
                        item.style.blend_mode,
                        op,
                    )?;
                } else {
                    draw_item_into_scene(
                        &mut scene,
                        item,
                        dw,
                        dh,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        None,
                        elements,
                        asset_paths,
                        bundled_assets,
                        &mut frames,
                        custom_renderer,
                        Some(runner),
                        text_renderer,
                        op,
                    );
                    scene_has_content = true;
                }
            }
        }
    }

    let _ = allow_rgba_shortcut;
    if use_gpu_graph {
        if scene_has_content {
            runner.gpu_accum_composite_vello_scene(
                &scene,
                w,
                h,
                &[],
                BlendMode::Normal,
                1.0,
            )?;
        }
        return Ok(BuiltScene::GpuAccumulated { width: w, height: h });
    }
    Ok(BuiltScene::Scene {
        scene,
        base_color_rgba,
    })
}

/// Sama seperti `render_plan_rgba_scaled_with_assets`, dengan dukungan `CustomNodeRenderer` untuk `ResolvedNodeBody::Custom`.
#[allow(clippy::too_many_arguments)]
pub fn render_plan_rgba_scaled_with_custom(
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
    custom_renderer: Option<&dyn CustomNodeRenderer>,
) -> Result<Vec<u8>, String> {
    let runner = gpu::WgpuShaderRunner::shared()
        .ok_or_else(|| "GPU renderer (wgpu + vello) tidak tersedia pada perangkat ini".to_string())?;

    ensure_custom_fonts_loaded(custom_fonts);

    let mut text_opt: Option<&mut text::TextRenderer> = None;
    let w = out_w.max(1);
    let h = out_h.max(1);
    match build_plan_scene(
        plan,
        doc_w,
        doc_h,
        out_w,
        out_h,
        bg_hex,
        elements,
        asset_paths,
        bundled_assets,
        frames,
        custom_renderer,
        runner,
        &mut text_opt,
        true,
    )? {
        BuiltScene::PreRenderedRgba(rgba) => Ok(rgba),
        BuiltScene::GpuAccumulated { width, height } => runner.gpu_accum_finish_rgba(width, height),
        BuiltScene::Scene {
            scene,
            base_color_rgba,
        } => {
            let base_color = Color::from_rgba8(
                base_color_rgba[0],
                base_color_rgba[1],
                base_color_rgba[2],
                base_color_rgba[3],
            );
            runner.render_vello_scene_rgba(&scene, w, h, base_color, &[])
        }
    }
}

/// Menyimpan buffer straight-RGBA8 ke file PNG.
pub fn save_rgba_png(path: &std::path::Path, rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    image::save_buffer(path, rgba, w, h, image::ColorType::Rgba8)
        .map_err(|e| format!("Gagal menyimpan PNG: {e}"))
}

/// Merasterisasi satu SVG path (`d`) sebagai buffer straight-RGBA putih (`px_w x px_h`) di GPU via Vello.
pub fn rasterize_svg_path_rgba(
    d: &str,
    vb_w: f32,
    vb_h: f32,
    px_w: u32,
    px_h: u32,
) -> Option<Vec<u8>> {
    let w = px_w.max(1);
    let h = px_h.max(1);
    let path = parse_svg_path_cached(d)?;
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
    let runner = gpu::WgpuShaderRunner::shared()?;
    runner
        .render_vello_scene_rgba(&scene, w, h, Color::TRANSPARENT, &[])
        .ok()
}

/// Menerapkan daftar `FilterEffect` pada buffer straight-RGBA8 langsung melalui GPU compute shader (`wgpu`).
pub fn apply_filters_rgba(buf: &mut [u8], width: u32, height: u32, filters: &[FilterEffect]) {
    if filters.is_empty() || width == 0 || height == 0 {
        return;
    }
    if let Some(runner) = gpu::WgpuShaderRunner::shared() {
        let _ = runner.run_filters_rgba(buf, width, height, filters);
    }
}

/// Menggabungkan dua buffer frame RGBA8 (`buf_a` -> `buf_b`) sesuai `TransitionKind` langsung di GPU (`wgpu`).
pub fn apply_transition_rgba(
    buf_a: &[u8],
    buf_b: &[u8],
    width: u32,
    height: u32,
    kind: TransitionKind,
    progress: f32,
    direction_deg: f32,
) -> Vec<u8> {
    apply_transition_rgba_with_custom(
        buf_a,
        buf_b,
        width,
        height,
        kind,
        progress,
        direction_deg,
        None,
    )
}

/// Menggabungkan dua buffer frame RGBA8 (`buf_a` -> `buf_b`) sesuai `TransitionKind` dan opsional `custom_wgsl`.
#[allow(clippy::too_many_arguments)]
pub fn apply_transition_rgba_with_custom(
    buf_a: &[u8],
    buf_b: &[u8],
    width: u32,
    height: u32,
    kind: TransitionKind,
    progress: f32,
    direction_deg: f32,
    custom_wgsl: Option<&str>,
) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    if let Some(runner) = gpu::WgpuShaderRunner::shared() {
        if let Ok(out) = runner.run_transition_rgba(
            buf_a,
            buf_b,
            width,
            height,
            kind,
            progress,
            direction_deg,
            custom_wgsl,
        ) {
            return out;
        }
    }
    vec![0u8; (width as usize) * (height as usize) * 4]
}

// =============================================================================
// Vello Scene Building Helpers
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn render_canvas_background(
    scene: &mut vello::Scene,
    runner: &gpu::WgpuShaderRunner,
    bg: &rona_core::ResolvedCanvasBackground,
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    sx_scale: f32,
    sy_scale: f32,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: &HashMap<String, Vec<u8>>,
    frames: &mut Option<&mut dyn FrameProvider>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> Result<(), String> {
    let full_rect = Rect::new(0.0, 0.0, w as f64, h as f64);
    match bg {
        rona_core::ResolvedCanvasBackground::Paint(paint) => {
            draw_paint_fill(
                scene,
                paint,
                Fill::NonZero,
                Affine::IDENTITY,
                &full_rect,
                full_rect,
                1.0,
            );
        }
        rona_core::ResolvedCanvasBackground::Image {
            asset_id,
            src,
            fit,
            blur,
            opacity,
        } => {
            render_media_bg_item(
                scene,
                runner,
                ResolvedNodeBody::Image {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: *fit,
                    focal_point: [0.5, 0.5],
                    corner_radius: [0.0; 4],
                },
                *blur,
                *opacity,
                None,
                dw,
                dh,
                w,
                h,
                sx_scale,
                sy_scale,
                elements,
                asset_paths,
                bundled_assets,
                frames,
                custom_renderer,
                text_renderer,
            )?;
        }
        rona_core::ResolvedCanvasBackground::Video {
            asset_id,
            src,
            fit,
            media_time,
            blur,
            opacity,
        } => {
            render_media_bg_item(
                scene,
                runner,
                ResolvedNodeBody::Video {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: *fit,
                    media_time: *media_time,
                    speed: 1.0,
                    volume: 0.0,
                    muted: true,
                },
                *blur,
                *opacity,
                None,
                dw,
                dh,
                w,
                h,
                sx_scale,
                sy_scale,
                elements,
                asset_paths,
                bundled_assets,
                frames,
                custom_renderer,
                text_renderer,
            )?;
        }
        rona_core::ResolvedCanvasBackground::BlurredSource {
            blur,
            opacity,
            tint,
        } => {
            let source_body = plan.items.iter().find_map(|it| match &it.body {
                ResolvedNodeBody::Video {
                    asset_id,
                    src,
                    media_time,
                    speed,
                    ..
                } => Some(ResolvedNodeBody::Video {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: rona_core::MediaFit::Cover,
                    media_time: *media_time,
                    speed: *speed,
                    volume: 0.0,
                    muted: true,
                }),
                ResolvedNodeBody::Image { asset_id, src, .. } => Some(ResolvedNodeBody::Image {
                    asset_id: *asset_id,
                    src: src.clone(),
                    width: dw as f32,
                    height: dh as f32,
                    fit: rona_core::MediaFit::Cover,
                    focal_point: [0.5, 0.5],
                    corner_radius: [0.0; 4],
                }),
                _ => None,
            });
            if let Some(body) = source_body {
                render_media_bg_item(
                    scene,
                    runner,
                    body,
                    *blur,
                    *opacity,
                    tint.as_deref(),
                    dw,
                    dh,
                    w,
                    h,
                    sx_scale,
                    sy_scale,
                    elements,
                    asset_paths,
                    bundled_assets,
                    frames,
                    custom_renderer,
                    text_renderer,
                )?;
            } else if let Some(hex) = tint.as_deref() {
                draw_paint_fill(
                    scene,
                    &Paint::Solid(hex.to_string()),
                    Fill::NonZero,
                    Affine::IDENTITY,
                    &full_rect,
                    full_rect,
                    *opacity,
                );
            }
        }
    }
    Ok(())
}

/// Dimensi downsample untuk `CanvasBackground::BlurredSource` agar konsisten antara
/// pre-sampling (`export.rs`) dan kompositor (`render_media_bg_item`).
pub fn blurred_bg_dims(w: u32, h: u32) -> (u32, u32) {
    if w <= 360 && h <= 360 {
        return (w.max(1), h.max(1));
    }
    let bw = ((w as f32 * 0.25).round() as u32).clamp(64, w.max(1));
    let bh = ((h as f32 * 0.25).round() as u32).clamp(64, h.max(1));
    (bw, bh)
}

#[allow(clippy::too_many_arguments)]
fn render_media_bg_item(
    scene: &mut vello::Scene,
    runner: &gpu::WgpuShaderRunner,
    body: ResolvedNodeBody,
    blur: f32,
    opacity: f32,
    tint: Option<&str>,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    sx_scale: f32,
    sy_scale: f32,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: &HashMap<String, Vec<u8>>,
    frames: &mut Option<&mut dyn FrameProvider>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> Result<(), String> {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 {
        return Ok(());
    }
    #[allow(deprecated)]
    let synthetic = RenderItem {
        node_id: Uuid::nil(),
        kind: rona_core::RonaKind::Element,
        name: "__canvas_bg".to_string(),
        local_time: 0.0,
        duration: 0.0,
        z_index: i32::MIN,
        world_x: 0.0,
        world_y: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        rotation_deg: 0.0,
        skew_x: 0.0,
        skew_y: 0.0,
        anchor_x: 0.5,
        anchor_y: 0.5,
        opacity: op,
        filters: Vec::new(),
        transform: rona_core::EvalTransform::default(),
        style: rona_core::RonaStyle::default(),
        masks: Vec::new(),
        body,
    };
    if blur > 0.5 {
        // Downsample 4x (16x lebih sedikit piksel) untuk blur latar belakang yang jauh lebih cepat
        let (bw, bh) = blurred_bg_dims(w, h);
        let bsx = sx_scale * (bw as f32 / w.max(1) as f32);
        let bsy = sy_scale * (bh as f32 / h.max(1) as f32);
        let scaled_blur = (blur * (bw as f32 / w.max(1) as f32)).max(0.5);
        let mut sub_scene = vello::Scene::new();
        draw_item_into_scene(
            &mut sub_scene,
            &synthetic,
            dw,
            dh,
            bw,
            bh,
            bsx,
            bsy,
            None,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom_renderer,
            Some(runner),
            text_renderer,
            1.0,
        );
        let rgba = runner.render_vello_scene_with_filters_rgba(
            &sub_scene,
            bw,
            bh,
            Color::TRANSPARENT,
            &[rona_core::FilterEffect::Blur { radius: scaled_blur }],
        )?;
        let up_tr = Affine::scale_non_uniform(w as f64 / bw as f64, h as f64 / bh as f64);
        draw_rgba_image_into_scene(scene, rgba, bw, bh, up_tr, op);
    } else {
        draw_item_into_scene(
            scene,
            &synthetic,
            dw,
            dh,
            w,
            h,
            sx_scale,
            sy_scale,
            None,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom_renderer,
            Some(runner),
            text_renderer,
            op,
        );
    }
    if let Some(hex) = tint {
        let full_rect = Rect::new(0.0, 0.0, w as f64, h as f64);
        let tint_alpha = if hex.trim().len() <= 7 { 0.45 * op } else { op };
        draw_paint_fill(
            scene,
            &Paint::Solid(hex.to_string()),
            Fill::NonZero,
            Affine::IDENTITY,
            &full_rect,
            full_rect,
            tint_alpha,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_item_into_scene(
    scene: &mut vello::Scene,
    item: &RenderItem,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    parent_tr: Option<Affine>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: &HashMap<String, Vec<u8>>,
    frames: &mut Option<&mut dyn FrameProvider>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
    runner: Option<&gpu::WgpuShaderRunner>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
    opacity: f32,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 {
        return;
    }

    if !item.masks.is_empty() {
        let active_masks = &item.masks;
        let full_clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
        let eff_blend = map_blend_mode(item.style.blend_mode);
        scene.push_layer(Fill::NonZero, eff_blend, op, Affine::IDENTITY, &full_clip);
        let mut unmasked = item.clone();
        unmasked.masks.clear();
        unmasked.style.blend_mode = BlendMode::Normal;
        draw_item_into_scene(
            scene,
            &unmasked,
            doc_w,
            doc_h,
            out_w,
            out_h,
            sx_scale,
            sy_scale,
            parent_tr,
            elements,
            asset_paths,
            bundled_assets,
            frames,
            custom_renderer,
            runner,
            text_renderer,
            1.0,
        );
        scene.push_layer(
            Fill::NonZero,
            vello::peniko::BlendMode::new(Mix::Normal, vello::peniko::Compose::DestIn),
            1.0,
            Affine::IDENTITY,
            &full_clip,
        );

        let first_inverted = matches!(
            active_masks[0].kind,
            rona_core::MaskKind::InvertedAlpha | rona_core::MaskKind::InvertedLuminance
        );
        let first_sub_mode = active_masks[0].mode == rona_core::MaskCombineMode::Subtract;
        // Start mask accumulator with full white when first mask subtracts from canvas or is an inverted mask (unless double-inverted by Subtract).
        let first_needs_white = first_inverted ^ first_sub_mode;
        if first_needs_white {
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::WHITE,
                None,
                &full_clip,
            );
        }

        for (idx, resolved_mask) in active_masks.iter().enumerate() {
            let is_inverted = matches!(
                resolved_mask.kind,
                rona_core::MaskKind::InvertedAlpha | rona_core::MaskKind::InvertedLuminance
            );
            let is_luminance = matches!(
                resolved_mask.kind,
                rona_core::MaskKind::Luminance | rona_core::MaskKind::InvertedLuminance
            );
            let (outer_invert_add, compose_opt) = if idx == 0 {
                if first_needs_white {
                    (false, Some(vello::peniko::Compose::DestOut))
                } else {
                    (false, None)
                }
            } else if is_inverted {
                match resolved_mask.mode {
                    // Add (1 - mask): composite an inverted sub-layer with SrcOver
                    rona_core::MaskCombineMode::Add => (true, Some(vello::peniko::Compose::DestOut)),
                    // Intersect with (1 - mask): dst * (1 - mask) = DestOut
                    rona_core::MaskCombineMode::Intersect => (false, Some(vello::peniko::Compose::DestOut)),
                    // Subtract (1 - mask): dst * mask = DestIn
                    rona_core::MaskCombineMode::Subtract => (false, Some(vello::peniko::Compose::DestIn)),
                    // Exclude (XOR) with inverted mask
                    rona_core::MaskCombineMode::Exclude => (true, Some(vello::peniko::Compose::Xor)),
                }
            } else {
                match resolved_mask.mode {
                    rona_core::MaskCombineMode::Add => (false, None),
                    rona_core::MaskCombineMode::Subtract => (false, Some(vello::peniko::Compose::DestOut)),
                    rona_core::MaskCombineMode::Intersect => (false, Some(vello::peniko::Compose::DestIn)),
                    rona_core::MaskCombineMode::Exclude => (false, Some(vello::peniko::Compose::Xor)),
                }
            };

            if outer_invert_add {
                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, Affine::IDENTITY, &full_clip);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::WHITE,
                    None,
                    &full_clip,
                );
            }
            if let Some(compose) = compose_opt {
                scene.push_layer(
                    Fill::NonZero,
                    vello::peniko::BlendMode::new(Mix::Normal, compose),
                    1.0,
                    Affine::IDENTITY,
                    &full_clip,
                );
            }

            let doc_feather = resolved_mask
                .item
                .filters
                .iter()
                .filter_map(|f| match f {
                    rona_core::FilterEffect::Blur { radius } => Some(radius.max(0.0)),
                    _ => None,
                })
                .fold(resolved_mask.feather.max(0.0), f32::max);
            let blur_scale = ((sx_scale + sy_scale) * 0.5).max(0.01);
            let scaled_feather = doc_feather * blur_scale;

            if is_luminance {
                if let Some(r) = runner {
                    let mw = if scaled_feather > 0.5 {
                        (out_w / 2).max(64).min(out_w)
                    } else {
                        out_w.max(1)
                    };
                    let mh = if scaled_feather > 0.5 {
                        (out_h / 2).max(64).min(out_h)
                    } else {
                        out_h.max(1)
                    };
                    let msx = sx_scale * (mw as f32 / out_w.max(1) as f32);
                    let msy = sy_scale * (mh as f32 / out_h.max(1) as f32);
                    let m_feather = (scaled_feather * (mw as f32 / out_w.max(1) as f32)).max(0.0);
                    let m_parent_tr = parent_tr.map(|ptr| {
                        Affine::scale_non_uniform(
                            mw as f64 / out_w.max(1) as f64,
                            mh as f64 / out_h.max(1) as f64,
                        ) * ptr
                    });
                    let mut mask_scene = vello::Scene::new();
                    draw_item_into_scene(
                        &mut mask_scene,
                        &resolved_mask.item,
                        doc_w,
                        doc_h,
                        mw,
                        mh,
                        msx,
                        msy,
                        m_parent_tr,
                        elements,
                        asset_paths,
                        bundled_assets,
                        frames,
                        custom_renderer,
                        runner,
                        text_renderer,
                        resolved_mask.item.opacity,
                    );
                    let blur_filters: Vec<FilterEffect> = if m_feather > 0.5 {
                        vec![FilterEffect::Blur { radius: m_feather }]
                    } else {
                        Vec::new()
                    };
                    if let Ok(lum_rgba) = r.render_vello_scene_luminance_mask_rgba(
                        &mask_scene,
                        mw,
                        mh,
                        Color::TRANSPARENT,
                        &blur_filters,
                    ) {
                        let up_tr = Affine::scale_non_uniform(
                            out_w as f64 / mw as f64,
                            out_h as f64 / mh as f64,
                        );
                        draw_rgba_image_into_scene(scene, lum_rgba, mw, mh, up_tr, 1.0);
                    }
                } else {
                    draw_item_into_scene(
                        scene,
                        &resolved_mask.item,
                        doc_w,
                        doc_h,
                        out_w,
                        out_h,
                        sx_scale,
                        sy_scale,
                        parent_tr,
                        elements,
                        asset_paths,
                        bundled_assets,
                        frames,
                        custom_renderer,
                        runner,
                        text_renderer,
                        resolved_mask.item.opacity,
                    );
                }
            } else if scaled_feather > 0.5 {
                if let ResolvedNodeBody::Rect {
                    width: rw,
                    height: rh,
                    corner_radius,
                    ..
                } = &resolved_mask.item.body
                {
                    // Zero-readback: gambar feathered rect mask langsung di Vello
                    let mask_tr = if let Some(ptr) = parent_tr {
                        ptr * build_item_affine(
                            &resolved_mask.item,
                            0.0,
                            0.0,
                            1.0,
                            1.0,
                            doc_w,
                            elements,
                            text_renderer,
                        )
                    } else {
                        build_item_affine(
                            &resolved_mask.item,
                            out_w as f64 * 0.5,
                            out_h as f64 * 0.5,
                            sx_scale as f64,
                            sy_scale as f64,
                            doc_w,
                            elements,
                            text_renderer,
                        )
                    };
                    let rect = Rect::new(
                        -*rw as f64 * 0.5,
                        -*rh as f64 * 0.5,
                        *rw as f64 * 0.5,
                        *rh as f64 * 0.5,
                    );
                    let r = (corner_radius[0] as f64).max(resolved_mask.item.style.corner_radius[0] as f64);
                    let alpha = (resolved_mask.item.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                    scene.draw_blurred_rounded_rect(
                        mask_tr,
                        rect,
                        Color::from_rgba8(255, 255, 255, alpha),
                        r,
                        doc_feather as f64,
                    );
                } else if let Some(r) = runner {
                    // Downsample 2x (4x lebih sedikit piksel) untuk non-rect feathered mask
                    let mw = (out_w / 2).max(64).min(out_w);
                    let mh = (out_h / 2).max(64).min(out_h);
                    let msx = sx_scale * (mw as f32 / out_w.max(1) as f32);
                    let msy = sy_scale * (mh as f32 / out_h.max(1) as f32);
                    let m_feather = (scaled_feather * (mw as f32 / out_w.max(1) as f32)).max(0.5);
                    let m_parent_tr = parent_tr.map(|ptr| {
                        Affine::scale_non_uniform(
                            mw as f64 / out_w.max(1) as f64,
                            mh as f64 / out_h.max(1) as f64,
                        ) * ptr
                    });
                    let mut mask_scene = vello::Scene::new();
                    draw_item_into_scene(
                        &mut mask_scene,
                        &resolved_mask.item,
                        doc_w,
                        doc_h,
                        mw,
                        mh,
                        msx,
                        msy,
                        m_parent_tr,
                        elements,
                        asset_paths,
                        bundled_assets,
                        frames,
                        custom_renderer,
                        runner,
                        text_renderer,
                        resolved_mask.item.opacity,
                    );
                    if let Ok(blurred_mask) = r.render_vello_scene_with_filters_rgba(
                        &mask_scene,
                        mw,
                        mh,
                        Color::TRANSPARENT,
                        &[rona_core::FilterEffect::Blur { radius: m_feather }],
                    ) {
                        let up_tr = Affine::scale_non_uniform(
                            out_w as f64 / mw as f64,
                            out_h as f64 / mh as f64,
                        );
                        draw_rgba_image_into_scene(
                            scene,
                            blurred_mask,
                            mw,
                            mh,
                            up_tr,
                            1.0,
                        );
                    }
                }
            } else {
                draw_item_into_scene(
                    scene,
                    &resolved_mask.item,
                    doc_w,
                    doc_h,
                    out_w,
                    out_h,
                    sx_scale,
                    sy_scale,
                    parent_tr,
                    elements,
                    asset_paths,
                    bundled_assets,
                    frames,
                    custom_renderer,
                    runner,
                    text_renderer,
                    resolved_mask.item.opacity,
                );
            }

            if compose_opt.is_some() {
                scene.pop_layer();
            }
            if outer_invert_add {
                scene.pop_layer();
            }
        }
        scene.pop_layer();
        scene.pop_layer();
        return;
    }

    let tr = if let Some(ptr) = parent_tr {
        ptr * build_item_affine(item, 0.0, 0.0, 1.0, 1.0, doc_w, elements, text_renderer)
    } else {
        let cx = out_w as f64 * 0.5;
        let cy = out_h as f64 * 0.5;
        build_item_affine(
            item,
            cx,
            cy,
            sx_scale as f64,
            sy_scale as f64,
            doc_w,
            elements,
            text_renderer,
        )
    };

    let eff_blend = item.style.blend_mode;
    let needs_layer = eff_blend != BlendMode::Normal || op < 0.996;
    if needs_layer {
        let clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
        scene.push_layer(
            Fill::NonZero,
            map_blend_mode(eff_blend),
            op,
            Affine::IDENTITY,
            &clip,
        );
    }

    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let is_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    if is_cropped && (cr - cl <= 1e-4 || cb - ct <= 1e-4) {
        if needs_layer {
            scene.pop_layer();
        }
        return;
    }

    let draw_shape_with_style = |scene: &mut vello::Scene,
                                 shape: &kurbo::BezPath,
                                 fill_rule: Fill,
                                 bounds: Rect,
                                 shadow_radius: f64,
                                 body_fill: Option<&Paint>,
                                 body_stroke: Option<&StrokeSpec>| {
        let bw = bounds.width().max(1.0);
        let bh = bounds.height().max(1.0);
        if is_cropped {
            let clip_rect = Rect::new(
                bounds.x0 + bw * cl,
                bounds.y0 + bh * ct,
                bounds.x0 + bw * cr,
                bounds.y0 + bh * cb,
            );
            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
        }
        draw_drop_shadows_for_shape(
            scene,
            shape,
            tr,
            &item.style.drop_shadows,
            shadow_radius,
            sx_scale,
        );
        for st in body_stroke.into_iter().chain(item.style.strokes.iter()) {
            if st.align == StrokeAlign::Outside && st.width > 0.001 {
                draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bounds, 1.0);
            }
        }
        if let Some(p) = body_fill {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bounds, 1.0);
        }
        for p in &item.style.fills {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bounds, 1.0);
        }
        draw_inner_shadows_for_shape(scene, shape, tr, &item.style.inner_shadows, bw, bh);
        for st in body_stroke.into_iter().chain(item.style.strokes.iter()) {
            if st.width <= 0.001 {
                continue;
            }
            match st.align {
                StrokeAlign::Outside => {}
                StrokeAlign::Center => draw_stroke(scene, st, tr, shape, bounds, 1.0),
                StrokeAlign::Inside => {
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, shape);
                    draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bounds, 1.0);
                    scene.pop_layer();
                }
            }
        }
        if is_cropped {
            scene.pop_layer();
        }
    };

    match &item.body {
        ResolvedNodeBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            stroke,
        } => {
            let bw = *width as f64;
            let bh = *height as f64;
            let effective_cr = if corner_radius.iter().any(|&v| v > 0.01) {
                *corner_radius
            } else {
                item.style.corner_radius
            };
            let shape = build_rounded_rect_path(bw, bh, effective_cr);
            let bounds = Rect::new(-bw * 0.5, -bh * 0.5, bw * 0.5, bh * 0.5);
            let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3]) as f64 * 0.25;
            draw_shape_with_style(
                scene,
                &shape,
                Fill::NonZero,
                bounds,
                avg_r,
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Circle {
            radius,
            fill,
            stroke,
        } => {
            let r = (*radius).max(0.0) as f64;
            let circle = kurbo::Circle::new(Point::ZERO, r).to_path(0.1);
            let bounds = Rect::new(-r, -r, r, r);
            draw_shape_with_style(
                scene,
                &circle,
                Fill::NonZero,
                bounds,
                r,
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Ellipse {
            rx,
            ry,
            fill,
            stroke,
        } => {
            let erx = (*rx).max(0.0) as f64;
            let ery = (*ry).max(0.0) as f64;
            let ellipse = kurbo::Ellipse::new(Point::ZERO, (erx, ery), 0.0).to_path(0.1);
            let bounds = Rect::new(-erx, -ery, erx, ery);
            draw_shape_with_style(
                scene,
                &ellipse,
                Fill::NonZero,
                bounds,
                erx.min(ery),
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Polygon {
            sides,
            radius,
            inner_radius,
            corner_rounding,
            fill,
            stroke,
        } => {
            let count = (*sides).max(3);
            let raw_pts: Vec<[f64; 2]> = if let Some(ir) = inner_radius {
                let total = count * 2;
                (0..total)
                    .map(|i| {
                        let r = if i % 2 == 0 { *radius } else { *ir } as f64;
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / total as f64) * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    })
                    .collect()
            } else {
                (0..count)
                    .map(|i| {
                        let r = *radius as f64;
                        let a = -std::f64::consts::FRAC_PI_2
                            + (i as f64 / count as f64) * std::f64::consts::TAU;
                        [r * a.cos(), r * a.sin()]
                    })
                    .collect()
            };
            let path = build_polygon_path(&raw_pts, *corner_rounding as f64);
            let r = *radius as f64;
            let bounds = Rect::new(-r, -r, r, r);
            draw_shape_with_style(
                scene,
                &path,
                Fill::NonZero,
                bounds,
                0.0,
                fill.as_ref(),
                stroke.as_ref(),
            );
        }
        ResolvedNodeBody::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        } => {
            let line = kurbo::Line::new((*x1 as f64, *y1 as f64), (*x2 as f64, *y2 as f64)).to_path(0.1);
            let bb = line.bounding_box();
            let bounds = Rect::new(
                bb.x0,
                bb.y0,
                bb.x0 + bb.width().max(1.0),
                bb.y0 + bb.height().max(1.0),
            );
            draw_shape_with_style(scene, &line, Fill::NonZero, bounds, 0.0, None, Some(stroke));
        }
        ResolvedNodeBody::Path {
            d,
            fill,
            stroke,
            trim_start,
            trim_end,
            trim_offset,
            fill_rule,
        } => {
            if let Some(path) = parse_svg_path_cached(d) {
                let bbox = path.bounding_box();
                let bw = bbox.width().max(1.0);
                let bh = bbox.height().max(1.0);
                let bounds = Rect::new(bbox.x0, bbox.y0, bbox.x0 + bw, bbox.y0 + bh);
                let vello_rule = match fill_rule {
                    FillRule::EvenOdd => Fill::EvenOdd,
                    FillRule::NonZero => Fill::NonZero,
                };
                if is_cropped {
                    let clip_rect = Rect::new(
                        bbox.x0 + bw * cl,
                        bbox.y0 + bh * ct,
                        bbox.x0 + bw * cr,
                        bbox.y0 + bh * cb,
                    );
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
                }
                draw_drop_shadows_for_shape(scene, path.as_ref(), tr, &item.style.drop_shadows, 0.0, sx_scale);
                if let Some(p) = fill.as_ref() {
                    draw_paint_fill(scene, p, vello_rule, tr, path.as_ref(), bounds, 1.0);
                }
                for p in &item.style.fills {
                    draw_paint_fill(scene, p, vello_rule, tr, path.as_ref(), bounds, 1.0);
                }
                if let Some(st) = stroke.as_ref() {
                    let is_trimmed = *trim_start > 0.001 || *trim_end < 0.999;
                    if is_trimmed {
                        let s = trim_start.clamp(0.0, 1.0) as f64;
                        let e = trim_end.clamp(s as f32, 1.0) as f64;
                        let span = e - s;
                        if span > 1e-4 {
                            let total_len = path.perimeter(0.1).max(1e-3);
                            let dash_len = span * total_len;
                            let gap_len = total_len;
                            let period = dash_len + gap_len;
                            let start_pos = ((s + (*trim_offset as f64)) * total_len).rem_euclid(total_len);
                            // Match SVG negative dashoffset parity (non-negative modulo period).
                            let dash_off = (-start_pos).rem_euclid(period);
                            let mut vstroke = map_stroke_spec(st);
                            vstroke.dash_pattern = vec![dash_len, gap_len].into();
                            vstroke.dash_offset = dash_off;
                            draw_paint_stroke(scene, &st.paint, &vstroke, tr, path.as_ref(), bounds, 1.0);
                        }
                    } else {
                        draw_stroke(scene, st, tr, path.as_ref(), bounds, 1.0);
                    }
                }
                for st in &item.style.strokes {
                    draw_stroke(scene, st, tr, path.as_ref(), bounds, 1.0);
                }
                if is_cropped {
                    scene.pop_layer();
                }
            }
        }
        ResolvedNodeBody::Text(doc) => {
            draw_text_doc_into_scene(
                scene,
                tr,
                item,
                doc,
                runner,
                text_renderer,
                sx_scale,
                sy_scale,
            );
        }
        ResolvedNodeBody::Image {
            asset_id,
            src,
            width: bw,
            height: bh,
            fit,
            focal_point,
            corner_radius,
        } => {
            let cache_id = asset_id.unwrap_or_else(|| {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                src.hash(&mut h);
                Uuid::from_u128(h.finish() as u128)
            });
            let img_opt = asset_id
                .and_then(|aid| asset_paths.get(&aid))
                .and_then(|path| load_image_cached(cache_id, path))
                .or_else(|| {
                    if !src.is_empty() {
                        if let Some(bytes) = bundled_assets.get(src.as_str()) {
                            return load_image_from_bytes_cached(cache_id, bytes);
                        }
                        let p = PathBuf::from(src);
                        if p.exists() {
                            return load_image_cached(cache_id, &p);
                        }
                    }
                    None
                });
            if let Some(img) = img_opt {
                let base_w = (bw * sx_scale).round().max(1.0) as u32;
                let base_h = (bh * sy_scale).round().max(1.0) as u32;
                let resized = fit_resize_rgba_cached(cache_id, &img, base_w, base_h, *fit, *focal_point);
                let lbw = *bw as f64;
                let lbh = *bh as f64;
                let effective_cr = if corner_radius.iter().any(|&v| v > 0.01) {
                    *corner_radius
                } else {
                    item.style.corner_radius
                };
                let clip_shape = if is_cropped {
                    build_rounded_rect_path_from_rect(
                        cropped_local_rect(lbw, lbh, item),
                        effective_cr,
                    )
                } else {
                    build_rounded_rect_path(lbw, lbh, effective_cr)
                };
                let img_bounds = Rect::new(-lbw * 0.5, -lbh * 0.5, lbw * 0.5, lbh * 0.5);
                let avg_r = (effective_cr[0] + effective_cr[1] + effective_cr[2] + effective_cr[3]) as f64 * 0.25;
                draw_drop_shadows_for_shape(scene, &clip_shape, tr, &item.style.drop_shadows, avg_r, sx_scale);
                for st in &item.style.strokes {
                    if st.align == StrokeAlign::Outside && st.width > 0.001 {
                        draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, img_bounds, 1.0);
                    }
                }
                let clip_img = is_cropped
                    || effective_cr.iter().any(|&r| r > 0.01)
                    || !item.style.inner_shadows.is_empty();
                if clip_img {
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                }
                let img_tr = tr
                    * Affine::translate((-lbw * 0.5, -lbh * 0.5))
                    * Affine::scale_non_uniform(lbw / base_w as f64, lbh / base_h as f64);
                if !item.filters.is_empty() && can_inline_media_filters(item) {
                    if let Some(r) = runner {
                        if let Ok(filtered) =
                            r.run_filters_rgba_to_vec(&resized, base_w, base_h, &item.filters)
                        {
                            draw_rgba_image_into_scene(scene, filtered, base_w, base_h, img_tr, 1.0);
                        } else {
                            draw_rgba_arc_into_scene(scene, Arc::clone(&resized), base_w, base_h, img_tr, 1.0);
                        }
                    } else {
                        draw_rgba_arc_into_scene(scene, Arc::clone(&resized), base_w, base_h, img_tr, 1.0);
                    }
                } else {
                    draw_rgba_arc_into_scene(scene, Arc::clone(&resized), base_w, base_h, img_tr, 1.0);
                }
                if !item.style.inner_shadows.is_empty() {
                    draw_inner_shadows_for_shape(scene, &clip_shape, tr, &item.style.inner_shadows, lbw, lbh);
                }
                if clip_img {
                    scene.pop_layer();
                }
                for st in &item.style.strokes {
                    if st.width <= 0.001 {
                        continue;
                    }
                    match st.align {
                        StrokeAlign::Outside => {}
                        StrokeAlign::Center => draw_stroke(scene, st, tr, &clip_shape, img_bounds, 1.0),
                        StrokeAlign::Inside => {
                            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                            draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, img_bounds, 1.0);
                            scene.pop_layer();
                        }
                    }
                }
            }
        }
        ResolvedNodeBody::Video {
            asset_id,
            src,
            width: bw,
            height: bh,
            fit,
            media_time,
            ..
        } => {
            if let Some(fp) = frames.as_deref_mut() {
                let aid = asset_id.unwrap_or_else(|| {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    src.hash(&mut h);
                    Uuid::from_u128(h.finish() as u128)
                });
                let base_w = (bw * sx_scale).round().max(1.0) as u32;
                let base_h = (bh * sy_scale).round().max(1.0) as u32;
                if let Some(vbuf_arc) =
                    fp.sample_video_frame_fit(aid, *media_time, base_w, base_h, *fit)
                {
                    let lbw = *bw as f64;
                    let lbh = *bh as f64;
                    let has_cr = item.style.corner_radius.iter().any(|&v| v > 0.01);
                    let clip_shape = if is_cropped {
                        build_rounded_rect_path_from_rect(
                            cropped_local_rect(lbw, lbh, item),
                            item.style.corner_radius,
                        )
                    } else {
                        build_rounded_rect_path(lbw, lbh, item.style.corner_radius)
                    };
                    let vid_bounds = Rect::new(-lbw * 0.5, -lbh * 0.5, lbw * 0.5, lbh * 0.5);
                    let avg_r = (item.style.corner_radius[0]
                        + item.style.corner_radius[1]
                        + item.style.corner_radius[2]
                        + item.style.corner_radius[3]) as f64
                        * 0.25;
                    draw_drop_shadows_for_shape(scene, &clip_shape, tr, &item.style.drop_shadows, avg_r, sx_scale);
                    for st in &item.style.strokes {
                        if st.align == StrokeAlign::Outside && st.width > 0.001 {
                            draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, vid_bounds, 1.0);
                        }
                    }
                    let clip_vid = is_cropped || has_cr || item.style.clip_content;
                    if clip_vid {
                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                    }
                    let vid_tr = tr
                        * Affine::translate((-lbw * 0.5, -lbh * 0.5))
                        * Affine::scale_non_uniform(lbw / base_w as f64, lbh / base_h as f64);
                    if !item.filters.is_empty() && can_inline_media_filters(item) {
                        if let Some(r) = runner {
                            if let Ok(filtered) =
                                r.run_filters_rgba_to_vec(&vbuf_arc, base_w, base_h, &item.filters)
                            {
                                draw_rgba_image_into_scene(
                                    scene,
                                    filtered,
                                    base_w,
                                    base_h,
                                    vid_tr,
                                    1.0,
                                );
                            } else {
                                draw_rgba_arc_into_scene(
                                    scene,
                                    vbuf_arc,
                                    base_w,
                                    base_h,
                                    vid_tr,
                                    1.0,
                                );
                            }
                        } else {
                            draw_rgba_arc_into_scene(
                                scene,
                                vbuf_arc,
                                base_w,
                                base_h,
                                vid_tr,
                                1.0,
                            );
                        }
                    } else {
                        draw_rgba_arc_into_scene(
                            scene,
                            vbuf_arc,
                            base_w,
                            base_h,
                            vid_tr,
                            1.0,
                        );
                    }
                    draw_inner_shadows_for_shape(scene, &clip_shape, tr, &item.style.inner_shadows, lbw, lbh);
                    if clip_vid {
                        scene.pop_layer();
                    }
                    for st in &item.style.strokes {
                        if st.width <= 0.001 {
                            continue;
                        }
                        match st.align {
                            StrokeAlign::Outside => {}
                            StrokeAlign::Center => draw_stroke(scene, st, tr, &clip_shape, vid_bounds, 1.0),
                            StrokeAlign::Inside => {
                                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                                draw_stroke_with_width(scene, st, st.width * 2.0, tr, &clip_shape, vid_bounds, 1.0);
                                scene.pop_layer();
                            }
                        }
                    }
                }
            }
        }
        ResolvedNodeBody::ComponentRef {
            target_id,
            package_rel_path,
            input_overrides,
        } => {
            let loaded_arc: Option<Arc<RonaPackage>> = if elements.iter().any(|e| e.manifest.id == *target_id) {
                None
            } else if let Some(rel) = package_rel_path {
                load_rona_cached(std::path::Path::new(rel))
            } else {
                None
            };
            let loaded_pkg: Option<&RonaPackage> = elements
                .iter()
                .find(|e| e.manifest.id == *target_id)
                .or(loaded_arc.as_deref());
            if let Some(el) = loaded_pkg {
                let cw = el.manifest.canvas.width.max(1) as f64;
                let ch = el.manifest.canvas.height.max(1) as f64;
                let dw = doc_w.max(1) as f32;
                let dh = doc_h.max(1) as f32;
                let ratio_scale = el.root.placement.resolve_scale_in(cw as f32, dw) as f64;
                let (rx_off, ry_off) = el.root.placement.resolve_offset_in(dw, dh);
                let sub_plan = evaluate_rona_with_duration(
                    &el.root,
                    item.local_time,
                    Some(item.duration),
                    input_overrides,
                );
                let comp_tr = Affine::translate((
                    (rx_off as f64) * (sx_scale as f64),
                    (ry_off as f64) * (sy_scale as f64),
                )) * tr
                    * Affine::scale(ratio_scale)
                    * Affine::translate((-cw * 0.5, -ch * 0.5));
                let all_paths = sub_plan.items.iter().all(|s| match &s.body {
                    ResolvedNodeBody::Empty => true,
                    ResolvedNodeBody::Path {
                        trim_start,
                        trim_end,
                        trim_offset,
                        ..
                    } => {
                        s.style.fills.is_empty()
                            && s.style.strokes.is_empty()
                            && s.style.drop_shadows.is_empty()
                            && s.style.inner_shadows.is_empty()
                            && s.filters.is_empty()
                            && s.masks.is_empty()
                            && *trim_start <= 0.001
                            && *trim_end >= 0.999
                            && trim_offset.abs() <= 0.001
                    }
                    _ => false,
                });
                let comp_clip = item.style.clip_content || el.root.style.clip_content;
                if comp_clip {
                    let comp_clip_rect = Rect::new(0.0, 0.0, cw, ch);
                    let comp_clip_shape = build_rounded_rect_path_from_rect(
                        comp_clip_rect,
                        item.style.corner_radius,
                    );
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, comp_tr, &comp_clip_shape);
                }
                if all_paths {
                    let sub_doc_w = el.manifest.canvas.width.max(1);
                    for sub_item in &sub_plan.items {
                        let sop = (op * sub_item.opacity).clamp(0.0, 1.0);
                        if sop <= 0.004 {
                            continue;
                        }
                        if let ResolvedNodeBody::Path {
                            d,
                            fill,
                            stroke,
                            fill_rule,
                            ..
                        } = &sub_item.body
                        {
                            if let Some(path) = parse_svg_path_cached(d) {
                                let (cl, cr, ct, cb) = effective_crop_bounds(sub_item);
                                if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
                                    continue;
                                }
                                let mut sub_tr = comp_tr
                                    * Affine::translate((
                                        cw * 0.5 + sub_item.world_x as f64,
                                        ch * 0.5 + sub_item.world_y as f64,
                                    ))
                                    * Affine::rotate((sub_item.rotation_deg as f64).to_radians());
                                if sub_item.skew_x.abs() > 0.01 || sub_item.skew_y.abs() > 0.01 {
                                    let kx = (sub_item.skew_x as f64).to_radians().tan();
                                    let ky = (sub_item.skew_y as f64).to_radians().tan();
                                    sub_tr = sub_tr * Affine::new([1.0, ky, kx, 1.0, 0.0, 0.0]);
                                }
                                sub_tr = sub_tr
                                    * Affine::scale_non_uniform(
                                        sub_item.scale_x as f64,
                                        sub_item.scale_y as f64,
                                    );
                                if (sub_item.anchor_x - 0.5).abs() > 0.01
                                    || (sub_item.anchor_y - 0.5).abs() > 0.01
                                {
                                    let (sbw, sbh) =
                                        item_local_bounds_size(sub_item, sub_doc_w, elements, text_renderer);
                                    sub_tr = sub_tr
                                        * Affine::translate((
                                            -(sub_item.anchor_x as f64 - 0.5) * sbw,
                                            -(sub_item.anchor_y as f64 - 0.5) * sbh,
                                        ));
                                }
                                sub_tr = sub_tr * Affine::translate((-cw * 0.5, -ch * 0.5));
                                let sub_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
                                let sub_blend = sub_item.style.blend_mode;
                                let sub_layer =
                                    sub_cropped || sop < 0.996 || sub_blend != BlendMode::Normal;
                                if sub_layer {
                                    let clip_rect = Rect::new(cl * cw, ct * ch, cr * cw, cb * ch);
                                    scene.push_layer(
                                        Fill::NonZero,
                                        map_blend_mode(sub_blend),
                                        sop,
                                        sub_tr,
                                        &clip_rect,
                                    );
                                }
                                let vello_rule = match fill_rule {
                                    FillRule::EvenOdd => Fill::EvenOdd,
                                    FillRule::NonZero => Fill::NonZero,
                                };
                                let path_bb = path.bounding_box();
                                let path_bounds = Rect::new(
                                    path_bb.x0,
                                    path_bb.y0,
                                    path_bb.x0 + path_bb.width().max(1.0),
                                    path_bb.y0 + path_bb.height().max(1.0),
                                );
                                if let Some(p) = fill.as_ref() {
                                    draw_paint_fill(scene, p, vello_rule, sub_tr, path.as_ref(), path_bounds, 1.0);
                                }
                                if let Some(st) = stroke.as_ref() {
                                    draw_stroke(scene, st, sub_tr, path.as_ref(), path_bounds, 1.0);
                                }
                                if sub_layer {
                                    scene.pop_layer();
                                }
                            }
                        }
                    }
                } else {
                    let merged_assets_owned: Option<HashMap<String, Vec<u8>>> =
                        if el.assets.is_empty() {
                            None
                        } else {
                            let mut merged = bundled_assets.clone();
                            for (k, v) in &el.assets {
                                merged.insert(k.clone(), v.clone());
                            }
                            Some(merged)
                        };
                    let sub_assets = merged_assets_owned.as_ref().unwrap_or(bundled_assets);
                    let sub_center_tr = comp_tr * Affine::translate((cw * 0.5, ch * 0.5));
                    let sub_doc_w = el.manifest.canvas.width.max(1);
                    let sub_doc_h = el.manifest.canvas.height.max(1);
                    for sub_item in &sub_plan.items {
                        let sop = (op * sub_item.opacity).clamp(0.0, 1.0);
                        if sop <= 0.004 || matches!(sub_item.body, ResolvedNodeBody::Empty) {
                            continue;
                        }
                        if !sub_item.filters.is_empty() && !can_inline_media_filters(sub_item) {
                            if let Some(r) = runner {
                                let mut sub_scene = vello::Scene::new();
                                draw_item_into_scene(
                                    &mut sub_scene,
                                    sub_item,
                                    sub_doc_w,
                                    sub_doc_h,
                                    out_w,
                                    out_h,
                                    sx_scale,
                                    sy_scale,
                                    Some(sub_center_tr),
                                    elements,
                                    asset_paths,
                                    sub_assets,
                                    frames,
                                    custom_renderer,
                                    runner,
                                    text_renderer,
                                    1.0,
                                );
                                if let Ok(item_rgba) = r.render_vello_scene_with_filters_rgba(
                                    &sub_scene,
                                    out_w,
                                    out_h,
                                    Color::TRANSPARENT,
                                    &sub_item.filters,
                                ) {
                                    let sub_blend = sub_item.style.blend_mode;
                                    if sub_blend != BlendMode::Normal {
                                        let clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
                                        scene.push_layer(
                                            Fill::NonZero,
                                            map_blend_mode(sub_blend),
                                            1.0,
                                            Affine::IDENTITY,
                                            &clip,
                                        );
                                        draw_rgba_image_into_scene(
                                            scene,
                                            item_rgba,
                                            out_w,
                                            out_h,
                                            Affine::IDENTITY,
                                            sop,
                                        );
                                        scene.pop_layer();
                                    } else {
                                        draw_rgba_image_into_scene(
                                            scene,
                                            item_rgba,
                                            out_w,
                                            out_h,
                                            Affine::IDENTITY,
                                            sop,
                                        );
                                    }
                                    continue;
                                }
                            }
                        }
                        draw_item_into_scene(
                            scene,
                            sub_item,
                            sub_doc_w,
                            sub_doc_h,
                            out_w,
                            out_h,
                            sx_scale,
                            sy_scale,
                            Some(sub_center_tr),
                            elements,
                            asset_paths,
                            sub_assets,
                            frames,
                            custom_renderer,
                            runner,
                            text_renderer,
                            sop,
                        );
                    }
                }
                if comp_clip {
                    scene.pop_layer();
                }
            }
        }
        ResolvedNodeBody::Custom { kind, data } => {
            if let Some(cr) = custom_renderer {
                cr.render_gpu(scene, tr, item, kind, data);
            }
        }
        ResolvedNodeBody::Empty
        | ResolvedNodeBody::Transition { .. }
        | ResolvedNodeBody::Adjustment
        | ResolvedNodeBody::ShaderEffect { .. } => {}
    }

    if needs_layer {
        scene.pop_layer();
    }
}

fn can_inline_media_filters(item: &RenderItem) -> bool {
    matches!(
        item.body,
        ResolvedNodeBody::Video { .. } | ResolvedNodeBody::Image { .. }
    ) && item.style.drop_shadows.is_empty()
        && item.style.inner_shadows.is_empty()
        && item.style.strokes.is_empty()
        && item.filters.iter().all(|f| {
            !matches!(
                f,
                FilterEffect::Blur { .. }
                    | FilterEffect::MotionBlur { .. }
                    | FilterEffect::Glow { .. }
            )
        })
}

fn item_local_bounds_size(
    item: &RenderItem,
    doc_w: u32,
    elements: &[RonaPackage],
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> (f64, f64) {
    match &item.body {
        ResolvedNodeBody::Rect { width, height, .. }
        | ResolvedNodeBody::Image { width, height, .. }
        | ResolvedNodeBody::Video { width, height, .. } => (*width as f64, *height as f64),
        ResolvedNodeBody::Circle { radius, .. } => (*radius as f64 * 2.0, *radius as f64 * 2.0),
        ResolvedNodeBody::Ellipse { rx, ry, .. } => (*rx as f64 * 2.0, *ry as f64 * 2.0),
        ResolvedNodeBody::Polygon { radius, .. } => (*radius as f64 * 2.0, *radius as f64 * 2.0),
        ResolvedNodeBody::Line { x1, y1, x2, y2, .. } => {
            ((x2 - x1).abs() as f64, (y2 - y1).abs() as f64)
        }
        ResolvedNodeBody::Path { d, .. } => parse_svg_path_cached(d)
            .map(|p| {
                let bb = p.bounding_box();
                (bb.width(), bb.height())
            })
            .unwrap_or((0.0, 0.0)),
        ResolvedNodeBody::Text(doc) => {
            let layout = layout_text_doc_lines(doc, text_renderer);
            (layout.block_w, layout.block_h)
        }
        ResolvedNodeBody::ComponentRef {
            target_id,
            package_rel_path,
            ..
        } => {
            let loaded_arc: Option<Arc<RonaPackage>> = if elements.iter().any(|e| e.manifest.id == *target_id) {
                None
            } else if let Some(rel) = package_rel_path {
                load_rona_cached(std::path::Path::new(rel))
            } else {
                None
            };
            let loaded_pkg: Option<&RonaPackage> = elements
                .iter()
                .find(|e| e.manifest.id == *target_id)
                .or(loaded_arc.as_deref());
            if let Some(el) = loaded_pkg {
                let cw = el.manifest.canvas.width.max(1) as f64;
                let ch = el.manifest.canvas.height.max(1) as f64;
                let ratio_scale = el
                    .root
                    .placement
                    .resolve_scale_in(cw as f32, doc_w.max(1) as f32)
                    as f64;
                (cw * ratio_scale, ch * ratio_scale)
            } else {
                (0.0, 0.0)
            }
        }
        _ => (0.0, 0.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_item_affine(
    item: &RenderItem,
    cx: f64,
    cy: f64,
    sx_scale: f64,
    sy_scale: f64,
    doc_w: u32,
    elements: &[RonaPackage],
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> Affine {
    let lx = cx + (item.world_x as f64) * sx_scale;
    let ly = cy + (item.world_y as f64) * sy_scale;
    let rot = (item.rotation_deg as f64).to_radians();
    // Apply output scaling outside rotation so rotated items never skew when sx_scale != sy_scale.
    let mut tr = Affine::translate((lx, ly))
        * Affine::scale_non_uniform(sx_scale, sy_scale)
        * Affine::rotate(rot);
    if item.skew_x.abs() > 0.01 || item.skew_y.abs() > 0.01 {
        let kx = (item.skew_x as f64).to_radians().tan();
        let ky = (item.skew_y as f64).to_radians().tan();
        tr = tr * Affine::new([1.0, ky, kx, 1.0, 0.0, 0.0]);
    }
    tr = tr * Affine::scale_non_uniform(item.scale_x as f64, item.scale_y as f64);
    if (item.anchor_x - 0.5).abs() > 0.01 || (item.anchor_y - 0.5).abs() > 0.01 {
        let (bw, bh) = item_local_bounds_size(item, doc_w, elements, text_renderer);
        tr = tr * Affine::translate((
            -(item.anchor_x as f64 - 0.5) * bw,
            -(item.anchor_y as f64 - 0.5) * bh,
        ));
    }
    tr
}

fn effective_crop_bounds(item: &RenderItem) -> (f64, f64, f64, f64) {
    let mut cl = item.transform.clip_left.clamp(0.0, 1.0) as f64;
    let mut cr = item.transform.clip_right.clamp(cl as f32, 1.0) as f64;
    let mut ct = item.transform.clip_top.clamp(0.0, 1.0) as f64;
    let mut cb = item.transform.clip_bottom.clamp(ct as f32, 1.0) as f64;
    if let Some(crop) = item.style.crop {
        cl = cl.max(crop.left.clamp(0.0, 1.0) as f64);
        cr = cr.min((1.0 - crop.right.clamp(0.0, 1.0)) as f64).max(cl);
        ct = ct.max(crop.top.clamp(0.0, 1.0) as f64);
        cb = cb.min((1.0 - crop.bottom.clamp(0.0, 1.0)) as f64).max(ct);
    }
    (cl, cr, ct, cb)
}

fn cropped_local_rect(bw: f64, bh: f64, item: &RenderItem) -> Rect {
    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    Rect::new(
        -bw * 0.5 + bw * cl,
        -bh * 0.5 + bh * ct,
        -bw * 0.5 + bw * cr,
        -bh * 0.5 + bh * cb,
    )
}

fn build_rounded_rect_path(w: f64, h: f64, r: [f32; 4]) -> BezPath {
    build_rounded_rect_path_from_rect(Rect::new(-w * 0.5, -h * 0.5, w * 0.5, h * 0.5), r)
}

fn build_rounded_rect_path_from_rect(rect: Rect, r: [f32; 4]) -> BezPath {
    let max_r = (rect.width().min(rect.height()) * 0.5).max(0.0);
    let tl = (r[0] as f64).clamp(0.0, max_r);
    let tr = (r[1] as f64).clamp(0.0, max_r);
    let br = (r[2] as f64).clamp(0.0, max_r);
    let bl = (r[3] as f64).clamp(0.0, max_r);
    if (tl - tr).abs() < 0.05 && (tl - br).abs() < 0.05 && (tl - bl).abs() < 0.05 {
        return RoundedRect::from_rect(rect, tl).to_path(0.1);
    }
    let x0 = rect.x0;
    let y0 = rect.y0;
    let x1 = rect.x1;
    let y1 = rect.y1;
    let mut p = BezPath::new();
    p.move_to((x0 + tl, y0));
    p.line_to((x1 - tr, y0));
    if tr > 0.01 {
        p.quad_to((x1, y0), (x1, y0 + tr));
    }
    p.line_to((x1, y1 - br));
    if br > 0.01 {
        p.quad_to((x1, y1), (x1 - br, y1));
    }
    p.line_to((x0 + bl, y1));
    if bl > 0.01 {
        p.quad_to((x0, y1), (x0, y1 - bl));
    }
    p.line_to((x0, y0 + tl));
    if tl > 0.01 {
        p.quad_to((x0, y0), (x0 + tl, y0));
    }
    p.close_path();
    p
}

fn build_polygon_path(pts: &[[f64; 2]], corner_rounding: f64) -> BezPath {
    let n = pts.len();
    let mut p = BezPath::new();
    if n < 3 {
        return p;
    }
    if corner_rounding <= 0.01 {
        p.move_to((pts[0][0], pts[0][1]));
        for pt in &pts[1..] {
            p.line_to((pt[0], pt[1]));
        }
        p.close_path();
        return p;
    }
    let r = corner_rounding.clamp(0.0, 0.45);
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let curr = pts[i];
        let next = pts[(i + 1) % n];
        let p_in = [curr[0] + (prev[0] - curr[0]) * r, curr[1] + (prev[1] - curr[1]) * r];
        let p_out = [curr[0] + (next[0] - curr[0]) * r, curr[1] + (next[1] - curr[1]) * r];
        if i == 0 {
            p.move_to((p_in[0], p_in[1]));
        } else {
            p.line_to((p_in[0], p_in[1]));
        }
        p.quad_to((curr[0], curr[1]), (p_out[0], p_out[1]));
    }
    p.close_path();
    p
}

fn draw_drop_shadows_for_shape(
    scene: &mut vello::Scene,
    shape: &impl Shape,
    tr: Affine,
    shadows: &[DropShadow],
    corner_radius: f64,
    sx_scale: f32,
) {
    let _ = sx_scale;
    for sh in shadows {
        if let Some([r, g, b, a]) = parse_hex_rgba(&sh.color) {
            let sh_tr = tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
            let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.8).round() as u8);
            let spread = sh.spread as f64;
            if sh.blur > 0.5 {
                let bb = shape.bounding_box().inflate(spread, spread);
                if bb.width() > 0.0 && bb.height() > 0.0 {
                    let max_r = (bb.width().min(bb.height()) * 0.5).max(0.0);
                    let eff_r = (corner_radius + spread).clamp(0.0, max_r);
                    scene.draw_blurred_rounded_rect(sh_tr, bb, color, eff_r, sh.blur as f64);
                }
            } else {
                scene.fill(Fill::NonZero, sh_tr, color, None, shape);
                if spread > 0.01 {
                    let spread_stroke = Stroke::new(spread * 2.0);
                    scene.stroke(&spread_stroke, sh_tr, color, None, shape);
                }
            }
        }
    }
}

fn draw_inner_shadows_for_shape(
    scene: &mut vello::Scene,
    shape: &impl Shape,
    tr: Affine,
    shadows: &[rona_core::InnerShadow],
    bw: f64,
    bh: f64,
) {
    if shadows.is_empty() {
        return;
    }
    let outer_pad = bw.max(bh).max(64.0) * 2.0;
    let outer_rect = Rect::new(-outer_pad, -outer_pad, outer_pad, outer_pad);
    let mut ring = BezPath::new();
    ring.move_to((outer_rect.x0, outer_rect.y0));
    ring.line_to((outer_rect.x1, outer_rect.y0));
    ring.line_to((outer_rect.x1, outer_rect.y1));
    ring.line_to((outer_rect.x0, outer_rect.y1));
    ring.close_path();
    for el in shape.path_elements(0.1) {
        ring.push(el);
    }
    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, shape);
    for sh in shadows {
        if let Some([r, g, b, a]) = parse_hex_rgba(&sh.color) {
            let sh_tr = tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
            let blur = sh.blur.max(0.0);
            let choke = sh.choke.clamp(0.0, 1.0);
            if blur <= 0.5 {
                let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.85).round() as u8);
                scene.fill(Fill::EvenOdd, sh_tr, color, None, &ring);
            } else {
                // Soft inner shadow: base ring (dipertebal sesuai choke) + beberapa lapisan stroke halus
                // di dalam clip shape untuk menghasilkan falloff blur tanpa mid-frame readback.
                let steps: usize = (blur.ceil() as usize).clamp(3, 10);
                let base_alpha = (a as f32 / 255.0) * 0.85;
                if choke > 0.01 {
                    let choke_w = (blur * choke * 2.0).max(1.0) as f64;
                    let choke_col = Color::from_rgba8(r, g, b, (base_alpha * 255.0).round() as u8);
                    scene.fill(Fill::EvenOdd, sh_tr, choke_col, None, &ring);
                    scene.stroke(
                        &Stroke::new(choke_w),
                        sh_tr,
                        choke_col,
                        None,
                        shape,
                    );
                } else {
                    let core_col = Color::from_rgba8(r, g, b, (base_alpha * 0.45 * 255.0).round() as u8);
                    scene.fill(Fill::EvenOdd, sh_tr, core_col, None, &ring);
                }
                let per_step_a = (base_alpha / steps as f32).clamp(0.01, 0.5);
                for s in 1..=steps {
                    let frac = s as f32 / steps as f32;
                    let w = (blur * (choke + (1.0 - choke) * frac) * 2.0).max(1.0) as f64;
                    let falloff = (1.0 - frac * 0.65).max(0.15);
                    let ca = (per_step_a * falloff * 255.0).round().clamp(1.0, 255.0) as u8;
                    scene.stroke(
                        &Stroke::new(w),
                        sh_tr,
                        Color::from_rgba8(r, g, b, ca),
                        None,
                        shape,
                    );
                }
            }
        }
    }
    scene.pop_layer();
}

fn paint_to_peniko_gradient(paint: &Paint, bounds: Rect, alpha_mul: f32) -> Option<Gradient> {
    let x0 = bounds.x0;
    let y0 = bounds.y0;
    let bw = bounds.width().max(1.0);
    let bh = bounds.height().max(1.0);
    let push_stops = |grad: &mut Gradient, stops: &[rona_core::GradientStop]| {
        for s in stops {
            if let Some([r, g, b, a]) = parse_hex_rgba(&s.color) {
                let fa = ((a as f32) * alpha_mul).round().clamp(0.0, 255.0) as u8;
                grad.stops.push(peniko::ColorStop {
                    offset: s.offset.clamp(0.0, 1.0),
                    color: Color::from_rgba8(r, g, b, fa).into(),
                });
            }
        }
    };
    match paint {
        Paint::LinearGradient { start, end, stops } => {
            let sx = x0 + (start[0] as f64) * bw;
            let sy = y0 + (start[1] as f64) * bh;
            let ex = x0 + (end[0] as f64) * bw;
            let ey = y0 + (end[1] as f64) * bh;
            let mut grad = Gradient::new_linear((sx, sy), (ex, ey)).with_extend(Extend::Pad);
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::RadialGradient {
            center,
            radius,
            focal,
            stops,
        } => {
            let cx = x0 + (center[0] as f64) * bw;
            let cy = y0 + (center[1] as f64) * bh;
            let r = (bw.max(bh) * 0.5 * (*radius as f64)).max(1.0) as f32;
            let mut grad = if let Some(f) = focal {
                let fx = x0 + (f[0] as f64) * bw;
                let fy = y0 + (f[1] as f64) * bh;
                Gradient::new_two_point_radial((fx, fy), 0.0, (cx, cy), r).with_extend(Extend::Pad)
            } else {
                Gradient::new_radial((cx, cy), r).with_extend(Extend::Pad)
            };
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::ConicGradient {
            center,
            start_angle_deg,
            stops,
        } => {
            let cx = x0 + (center[0] as f64) * bw;
            let cy = y0 + (center[1] as f64) * bh;
            let a0 = start_angle_deg.to_radians();
            let a1 = a0 + std::f32::consts::TAU;
            let mut grad = Gradient::new_sweep((cx, cy), a0, a1).with_extend(Extend::Pad);
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::Solid(_) => None,
    }
}

fn draw_paint_fill(
    scene: &mut vello::Scene,
    paint: &Paint,
    fill_rule: Fill,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    match paint {
        Paint::Solid(hex) => {
            if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                let fa = ((a as f32) * alpha_mul).round().clamp(0.0, 255.0) as u8;
                scene.fill(fill_rule, tr, Color::from_rgba8(r, g, b, fa), None, shape);
            }
        }
        _ => {
            if let Some(grad) = paint_to_peniko_gradient(paint, bounds, alpha_mul) {
                scene.fill(fill_rule, tr, &grad, None, shape);
            }
        }
    }
}

fn map_stroke_spec_with_width(st: &StrokeSpec, width_override: f32) -> Stroke {
    let mut stroke = Stroke::new(width_override.max(0.0) as f64);
    stroke.start_cap = match st.line_cap {
        LineCap::Butt => Cap::Butt,
        LineCap::Round => Cap::Round,
        LineCap::Square => Cap::Square,
    };
    stroke.end_cap = stroke.start_cap;
    stroke.join = match st.line_join {
        LineJoin::Miter => Join::Miter,
        LineJoin::Round => Join::Round,
        LineJoin::Bevel => Join::Bevel,
    };
    stroke.miter_limit = st.miter_limit.max(1.0) as f64;
    if !st.dash_array.is_empty() {
        stroke.dash_pattern = st.dash_array.iter().map(|v| *v as f64).collect::<Vec<_>>().into();
        stroke.dash_offset = st.dash_offset as f64;
    }
    stroke
}

fn map_stroke_spec(st: &StrokeSpec) -> Stroke {
    map_stroke_spec_with_width(st, st.width)
}

fn draw_stroke_with_width(
    scene: &mut vello::Scene,
    st: &StrokeSpec,
    width_override: f32,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    if width_override <= 0.001 {
        return;
    }
    let vstroke = map_stroke_spec_with_width(st, width_override);
    draw_paint_stroke(scene, &st.paint, &vstroke, tr, shape, bounds, alpha_mul);
}

fn draw_stroke(
    scene: &mut vello::Scene,
    st: &StrokeSpec,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    if st.width <= 0.001 {
        return;
    }
    let vstroke = map_stroke_spec(st);
    draw_paint_stroke(scene, &st.paint, &vstroke, tr, shape, bounds, alpha_mul);
}

fn draw_paint_stroke(
    scene: &mut vello::Scene,
    paint: &Paint,
    vstroke: &Stroke,
    tr: Affine,
    shape: &impl Shape,
    bounds: Rect,
    alpha_mul: f32,
) {
    match paint {
        Paint::Solid(hex) => {
            if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                let fa = ((a as f32) * alpha_mul).round().clamp(0.0, 255.0) as u8;
                scene.stroke(vstroke, tr, Color::from_rgba8(r, g, b, fa), None, shape);
            }
        }
        _ => {
            if let Some(grad) = paint_to_peniko_gradient(paint, bounds, alpha_mul) {
                scene.stroke(vstroke, tr, &grad, None, shape);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_blurred_glyph_shadow(
    scene: &mut vello::Scene,
    runs: &[GpuGlyphRun],
    local_bounds: Rect,
    text_tr: Affine,
    sh: &DropShadow,
    sh_color: Color,
    runner: Option<&gpu::WgpuShaderRunner>,
    sx_scale: f32,
    sy_scale: f32,
) {
    let sh_tr = text_tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
    if sh.blur > 0.5 {
        if let Some(r) = runner {
            let scale = ((sx_scale + sy_scale) * 0.5).clamp(0.5, 4.0) as f64;
            let pad = (sh.blur as f64 * 2.5).ceil().max(4.0);
            let bx0 = local_bounds.x0 - pad;
            let by0 = local_bounds.y0 - pad;
            let bw = (local_bounds.width() + pad * 2.0).max(1.0);
            let bh = (local_bounds.height() + pad * 2.0).max(1.0);
            let px_w = (bw * scale).ceil().clamp(1.0, 4096.0) as u32;
            let px_h = (bh * scale).ceil().clamp(1.0, 4096.0) as u32;
            let eff_sx = px_w as f64 / bw;
            let eff_sy = px_h as f64 / bh;
            use std::hash::{Hash, Hasher};
            static SHADOW_CACHE: OnceLock<Mutex<LruCache<Arc<Vec<u8>>>>> = OnceLock::new();
            let blur_r = (sh.blur * ((eff_sx + eff_sy) * 0.5) as f32).max(0.5);
            let place_tr = sh_tr
                * Affine::translate((bx0, by0))
                * Affine::scale_non_uniform(1.0 / eff_sx, 1.0 / eff_sy);

            let mut h = std::collections::hash_map::DefaultHasher::new();
            px_w.hash(&mut h);
            px_h.hash(&mut h);
            blur_r.to_bits().hash(&mut h);
            bx0.to_bits().hash(&mut h);
            by0.to_bits().hash(&mut h);
            for c in sh_color.components {
                c.to_bits().hash(&mut h);
            }
            for run in runs {
                (Arc::as_ptr(&run.font_bytes) as usize).hash(&mut h);
                run.face_index.hash(&mut h);
                run.font_size.to_bits().hash(&mut h);
                run.glyphs.len().hash(&mut h);
                for g in &run.glyphs {
                    g.id.hash(&mut h);
                    g.x.to_bits().hash(&mut h);
                    g.y.to_bits().hash(&mut h);
                }
            }
            let key = h.finish();
            let cache = SHADOW_CACHE.get_or_init(|| Mutex::new(LruCache::new(128, 64 * 1024 * 1024)));
            if let Ok(mut guard) = cache.lock() {
                if let Some(hit) = guard.get(key) {
                    draw_rgba_arc_into_scene(scene, hit, px_w, px_h, place_tr, 1.0);
                    return;
                }
            }

            let mut sh_scene = vello::Scene::new();
            let off_tr = Affine::scale_non_uniform(eff_sx, eff_sy) * Affine::translate((-bx0, -by0));
            draw_gpu_glyph_runs(&mut sh_scene, runs, off_tr, sh_color);
            if let Ok(blurred) = r.render_vello_scene_with_filters_rgba(
                &sh_scene,
                px_w,
                px_h,
                Color::TRANSPARENT,
                &[FilterEffect::Blur { radius: blur_r }],
            ) {
                let bytes = blurred.len();
                let arc = Arc::new(blurred);
                if let Ok(mut guard) = cache.lock() {
                    guard.insert(key, bytes, Arc::clone(&arc));
                }
                draw_rgba_arc_into_scene(scene, arc, px_w, px_h, place_tr, 1.0);
                return;
            }
        }
    }
    draw_gpu_glyph_runs(scene, runs, sh_tr, sh_color);
}

struct TextDocSegment<'a> {
    span: &'a ResolvedTextSpan,
    font_size: f32,
    width: f64,
    height: f64,
    runs: Vec<GpuGlyphRun>,
}

struct TextDocLine<'a> {
    segments: Vec<TextDocSegment<'a>>,
    width: f64,
    height: f64,
    max_font_size: f32,
}

struct TextDocLayout<'a> {
    lines: Vec<TextDocLine<'a>>,
    max_line_w: f64,
    block_w: f64,
    block_h: f64,
}

fn layout_text_doc_lines<'a>(
    doc: &'a ResolvedTextDoc,
    text_renderer: &mut Option<&mut text::TextRenderer>,
) -> TextDocLayout<'a> {
    let base_fam = if doc.font_family.trim().is_empty() {
        "sans-serif"
    } else {
        doc.font_family.as_str()
    };
    let base_size = doc.font_size.max(1.0);
    let lh_mul = doc.line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
    let default_line_h = (base_size * lh_mul) as f64;
    let total_chars: usize = doc.spans.iter().map(|s| s.text.chars().count()).sum();
    let mut remaining_chars =
        ((total_chars as f32) * doc.text_reveal.clamp(0.0, 1.0)).round() as usize;
    let max_w = doc.wrap_width.filter(|w| *w > 1.0).map(|w| w as f64);

    let mut lines: Vec<TextDocLine<'a>> = vec![TextDocLine {
        segments: Vec::new(),
        width: 0.0,
        height: default_line_h,
        max_font_size: base_size,
    }];

    let _ = with_text_renderer(text_renderer, |tr_lock| {
        let mut shape_seg = |txt: &str, s_fam: &str, s_size: f32, s_wt: u16, italic: bool| {
            tr_lock.shape_for_gpu_with_spacing(
                &TextStyleSpec {
                    text: txt,
                    font_family: s_fam,
                    font_size: s_size,
                    line_height: doc.line_height,
                    font_weight: s_wt,
                    italic,
                    align: TextAlign::Left,
                    wrap_width: None,
                    color_rgba: [255, 255, 255, 255],
                },
                doc.letter_spacing,
            )
        };

        for span in &doc.spans {
            if remaining_chars == 0 {
                break;
            }
            if span.text.is_empty() {
                continue;
            }
            let shown_span: String = span.text.chars().take(remaining_chars).collect();
            remaining_chars = remaining_chars.saturating_sub(shown_span.chars().count());
            let s_fam = if span.font_family.trim().is_empty() {
                base_fam
            } else {
                span.font_family.as_str()
            };
            let s_size = span.font_size.max(1.0);
            let s_wt = span.font_weight;

            for (part_idx, part) in shown_span.split('\n').enumerate() {
                if part_idx > 0 {
                    lines.push(TextDocLine {
                        segments: Vec::new(),
                        width: 0.0,
                        height: (s_size * lh_mul) as f64,
                        max_font_size: s_size,
                    });
                }
                if part.is_empty() {
                    continue;
                }
                if let Some(limit_w) = max_w {
                    if doc.ellipsis {
                        // Single-line ellipsis truncation when text exceeds wrap_width
                        let cur_line_w = lines.last().unwrap().width;
                        let (m_full, runs_full) =
                            shape_seg(part, s_fam, s_size, s_wt, span.italic);
                        if cur_line_w + (m_full.width as f64) > limit_w {
                            let avail = (limit_w - cur_line_w).max(0.0);
                            let mut truncated = String::new();
                            for ch in part.chars() {
                                let test = format!("{truncated}{ch}...");
                                let (mt, _) = shape_seg(&test, s_fam, s_size, s_wt, span.italic);
                                if (mt.width as f64) > avail {
                                    break;
                                }
                                truncated.push(ch);
                            }
                            let final_txt = if truncated.is_empty() {
                                "...".to_string()
                            } else {
                                format!("{truncated}...")
                            };
                            let (m_tr, runs_tr) =
                                shape_seg(&final_txt, s_fam, s_size, s_wt, span.italic);
                            let line = lines.last_mut().unwrap();
                            line.width += m_tr.width as f64;
                            line.height = line.height.max((s_size * lh_mul) as f64);
                            line.max_font_size = line.max_font_size.max(s_size);
                            line.segments.push(TextDocSegment {
                                span,
                                font_size: s_size,
                                width: m_tr.width as f64,
                                height: m_tr.height.max(s_size) as f64,
                                runs: runs_tr,
                            });
                            remaining_chars = 0;
                            break;
                        } else {
                            let line = lines.last_mut().unwrap();
                            line.width += m_full.width as f64;
                            line.height = line.height.max((s_size * lh_mul) as f64);
                            line.max_font_size = line.max_font_size.max(s_size);
                            line.segments.push(TextDocSegment {
                                span,
                                font_size: s_size,
                                width: m_full.width as f64,
                                height: m_full.height.max(s_size) as f64,
                                runs: runs_full,
                            });
                            continue;
                        }
                    }

                    let mut buf = String::new();
                    for word in part.split_inclusive(' ') {
                        let candidate = if buf.is_empty() {
                            word.to_string()
                        } else {
                            format!("{buf}{word}")
                        };
                        let (m_cand, _) = shape_seg(&candidate, s_fam, s_size, s_wt, span.italic);
                        let cur_line_w = lines.last().unwrap().width;
                        if cur_line_w + (m_cand.width as f64) > limit_w
                            && (!buf.is_empty() || cur_line_w > 0.0)
                        {
                            if !buf.is_empty() {
                                let (m_buf, runs_buf) =
                                    shape_seg(&buf, s_fam, s_size, s_wt, span.italic);
                                let line = lines.last_mut().unwrap();
                                line.width += m_buf.width as f64;
                                line.height = line.height.max((s_size * lh_mul) as f64);
                                line.max_font_size = line.max_font_size.max(s_size);
                                line.segments.push(TextDocSegment {
                                    span,
                                    font_size: s_size,
                                    width: m_buf.width as f64,
                                    height: m_buf.height.max(s_size) as f64,
                                    runs: runs_buf,
                                });
                                buf.clear();
                            }
                            lines.push(TextDocLine {
                                segments: Vec::new(),
                                width: 0.0,
                                height: (s_size * lh_mul) as f64,
                                max_font_size: s_size,
                            });
                            buf.push_str(word.trim_start());
                        } else {
                            buf = candidate;
                        }
                    }
                    if !buf.is_empty() {
                        let (m_buf, runs_buf) = shape_seg(&buf, s_fam, s_size, s_wt, span.italic);
                        let line = lines.last_mut().unwrap();
                        line.width += m_buf.width as f64;
                        line.height = line.height.max((s_size * lh_mul) as f64);
                        line.max_font_size = line.max_font_size.max(s_size);
                        line.segments.push(TextDocSegment {
                            span,
                            font_size: s_size,
                            width: m_buf.width as f64,
                            height: m_buf.height.max(s_size) as f64,
                            runs: runs_buf,
                        });
                    }
                } else {
                    let (m, runs) = shape_seg(part, s_fam, s_size, s_wt, span.italic);
                    let line = lines.last_mut().unwrap();
                    line.width += m.width as f64;
                    line.height = line.height.max((s_size * lh_mul) as f64);
                    line.max_font_size = line.max_font_size.max(s_size);
                    line.segments.push(TextDocSegment {
                        span,
                        font_size: s_size,
                        width: m.width as f64,
                        height: m.height.max(s_size) as f64,
                        runs,
                    });
                }
            }
        }
    });

    let max_line_w = lines.iter().map(|l| l.width).fold(0.0_f64, f64::max);
    let block_w = max_w.unwrap_or(max_line_w).max(1.0);
    let block_h = lines
        .iter()
        .map(|l| l.height)
        .sum::<f64>()
        .max(default_line_h);
    TextDocLayout {
        lines,
        max_line_w,
        block_w,
        block_h,
    }
}

struct LineInkSpan {
    idx: usize,
    top: f64,
    bot: f64,
}

/// Menghitung batas tinta vertikal eksak `(vis_top, vis_bot, per_line_inks)` dari baseline glyph
/// yang sebenarnya, sehingga padding atas/bawah kotak latar & pusat rotasi sejajar dengan huruf.
fn compute_text_doc_visual_metrics(layout: &TextDocLayout<'_>) -> (f64, f64, Vec<LineInkSpan>) {
    let mut inks = Vec::new();
    let mut cur_y = 0.0_f64;
    for (idx, line) in layout.lines.iter().enumerate() {
        if !line.segments.is_empty() {
            let mut l_top = f64::INFINITY;
            let mut l_bot = f64::NEG_INFINITY;
            for seg in &line.segments {
                let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
                let seg_baseline = seg
                    .runs
                    .first()
                    .and_then(|r| r.glyphs.first())
                    .map(|g| g.y as f64)
                    .unwrap_or(seg.font_size as f64 * 0.82);
                let base_y = cur_y + baseline_off + seg_baseline;
                let fs = seg.font_size.max(1.0) as f64;
                l_top = l_top.min(base_y - fs * 0.76);
                l_bot = l_bot.max(base_y + fs * 0.24);
            }
            if l_top.is_finite() && l_bot.is_finite() {
                inks.push(LineInkSpan {
                    idx,
                    top: l_top,
                    bot: l_bot,
                });
            }
        }
        cur_y += line.height;
    }
    if inks.is_empty() {
        (0.0, layout.block_h, inks)
    } else {
        let vis_top = inks.first().unwrap().top;
        let vis_bot = inks.last().unwrap().bot;
        (vis_top, vis_bot, inks)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_doc_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    doc: &ResolvedTextDoc,
    runner: Option<&gpu::WgpuShaderRunner>,
    text_renderer: &mut Option<&mut text::TextRenderer>,
    sx_scale: f32,
    sy_scale: f32,
) {
    let layout = layout_text_doc_lines(doc, text_renderer);
    let has_any_segment = layout.lines.iter().any(|l| !l.segments.is_empty());
    if !has_any_segment {
        return;
    }

    let (vis_top, vis_bot, line_inks) = compute_text_doc_visual_metrics(&layout);
    let vis_h = (vis_bot - vis_top).max(1.0);
    let vis_mid_y = (vis_top + vis_bot) * 0.5;
    let mw = layout.max_line_w.max(1.0);
    // Pusat horizontal & vertikal selalu terkunci di (0, 0) agar poros rotasi & gizmo tidak bergeser saat rata kiri/kanan
    let x0 = -mw * 0.5;
    let y0 = -vis_mid_y;

    let (cl, cr, ct, cb) = effective_crop_bounds(item);
    let text_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    if text_cropped {
        if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
            return;
        }
        let (pad_x, pad_y) = doc
            .background
            .as_ref()
            .map(|b| (b.padding_x as f64, b.padding_y as f64))
            .unwrap_or((0.0, 0.0));
        let full_w = mw + pad_x * 2.0;
        let full_h = vis_h + pad_y * 2.0;
        let clip_rect = Rect::new(
            -full_w * 0.5 + full_w * cl,
            -full_h * 0.5 + full_h * ct,
            -full_w * 0.5 + full_w * cr,
            -full_h * 0.5 + full_h * cb,
        );
        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
    }

    // Text background (Box or PerLine rounded box behind text)
    if let Some(bg) = doc.background.as_ref() {
        let rx = bg.corner_radius.max(0.0) as f64;
        let px = bg.padding_x as f64;
        let py = bg.padding_y as f64;
        match bg.mode {
            TextBackgroundMode::Box => {
                let rect = Rect::new(
                    x0 - px,
                    -vis_h * 0.5 - py,
                    x0 + mw + px,
                    vis_h * 0.5 + py,
                );
                let shape = RoundedRect::from_rect(rect, rx);
                draw_paint_fill(scene, &bg.paint, Fill::NonZero, tr, &shape, rect, 1.0);
            }
            TextBackgroundMode::PerLine => {
                // Kumpulkan kotak tiap baris non-kosong memakai batas tinta eksak + sambungan titik tengah
                struct LineBox {
                    idx: usize,
                    x0: f64,
                    x1: f64,
                    y0: f64,
                    y1: f64,
                }
                let mut boxes: Vec<LineBox> = Vec::with_capacity(line_inks.len());
                for (i, ink) in line_inks.iter().enumerate() {
                    let line = &layout.lines[ink.idx];
                    let lw = line.width.max(1.0);
                    let lx = match doc.align {
                        TextAlign::Left | TextAlign::Justify => x0,
                        TextAlign::Center => x0 + (mw - lw) * 0.5,
                        TextAlign::Right => x0 + (mw - lw),
                    };
                    let has_prev = i > 0 && line_inks[i - 1].idx + 1 == ink.idx;
                    let has_next =
                        i + 1 < line_inks.len() && line_inks[i + 1].idx == ink.idx + 1;
                    let y_top = if has_prev {
                        let prev = &line_inks[i - 1];
                        y0 + (prev.bot + ink.top) * 0.5
                    } else {
                        y0 + ink.top - py
                    };
                    let y_bot = if has_next {
                        let next = &line_inks[i + 1];
                        y0 + (ink.bot + next.top) * 0.5
                    } else {
                        y0 + ink.bot + py
                    };
                    boxes.push(LineBox {
                        idx: ink.idx,
                        x0: lx - px,
                        x1: lx + lw + px,
                        y0: y_top,
                        y1: y_bot,
                    });
                }
                if !boxes.is_empty() {

                    let mut union_rect = Rect::new(
                        boxes[0].x0,
                        boxes[0].y0,
                        boxes[0].x1,
                        boxes[0].y1,
                    );
                    for b in &boxes[1..] {
                        union_rect = union_rect.union(Rect::new(b.x0, b.y0, b.x1, b.y1));
                    }

                    // Untuk warna solid semi-transparan, bungkus dalam 1 layer opacity agar sambungan antar baris tidak menumpuk/gelap
                    let semi_transparent_solid = match &bg.paint {
                        Paint::Solid(hex) => parse_hex_rgba(hex).and_then(|[r, g, b, a]| {
                            if a < 255 {
                                Some((r, g, b, a as f32 / 255.0))
                            } else {
                                None
                            }
                        }),
                        _ => None,
                    };
                    let fill_paint = if let Some((r, g, b, layer_a)) = semi_transparent_solid {
                        scene.push_layer(Fill::NonZero, Mix::Normal, layer_a, tr, &union_rect.inflate(2.0, 2.0));
                        Paint::Solid(format!("#{r:02X}{g:02X}{b:02X}FF"))
                    } else {
                        bg.paint.clone()
                    };

                    const KAPPA: f64 = 0.5522847498;

                    // 1. Gambar tiap baris dengan radius sudut cembung hanya di sudut luar yang menonjol
                    for i in 0..boxes.len() {
                        let b = &boxes[i];
                        let prev = if i > 0 && boxes[i - 1].idx + 1 == b.idx {
                            Some(&boxes[i - 1])
                        } else {
                            None
                        };
                        let next = if i + 1 < boxes.len() && boxes[i + 1].idx == b.idx + 1 {
                            Some(&boxes[i + 1])
                        } else {
                            None
                        };
                        let h = (b.y1 - b.y0).max(1.0);
                        let w = (b.x1 - b.x0).max(1.0);
                        let max_r = rx.min(h * 0.5).min(w * 0.5);

                        let r_tl = match prev {
                            None => max_r,
                            Some(p) if b.x0 < p.x0 - 0.5 => max_r.min((p.x0 - b.x0) * 0.5),
                            _ => 0.0,
                        };
                        let r_tr = match prev {
                            None => max_r,
                            Some(p) if b.x1 > p.x1 + 0.5 => max_r.min((b.x1 - p.x1) * 0.5),
                            _ => 0.0,
                        };
                        let r_bl = match next {
                            None => max_r,
                            Some(n) if b.x0 < n.x0 - 0.5 => max_r.min((n.x0 - b.x0) * 0.5),
                            _ => 0.0,
                        };
                        let r_br = match next {
                            None => max_r,
                            Some(n) if b.x1 > n.x1 + 0.5 => max_r.min((b.x1 - n.x1) * 0.5),
                            _ => 0.0,
                        };

                        // Overlap 0.5px ke baris bawah agar tidak ada garis rambut subpixel
                        let y1_draw = if next.is_some() { b.y1 + 0.5 } else { b.y1 };
                        let rect = Rect::new(b.x0, b.y0, b.x1, y1_draw);
                        let shape = RoundedRect::from_rect(
                            rect,
                            kurbo::RoundedRectRadii::new(r_tl, r_tr, r_br, r_bl),
                        );
                        draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &shape, union_rect, 1.0);
                    }

                    // 2. Gambar fillet cekung (melengkung keluar) di setiap sudut pertemuan dua baris yang beda lebar
                    if rx > 0.5 {
                        for i in 0..boxes.len().saturating_sub(1) {
                            let a = &boxes[i];
                            let b = &boxes[i + 1];
                            if b.idx != a.idx + 1 {
                                continue;
                            }
                            let y_seam = a.y1;
                            let ha = (a.y1 - a.y0).max(1.0);
                            let hb = (b.y1 - b.y0).max(1.0);

                            // Sisi kiri: fillet cekung
                            let dl = (a.x0 - b.x0).abs();
                            if dl > 1.0 {
                                let r = if a.x0 > b.x0 {
                                    // Atas lebih sempit -> lengkungan menghadap kiri-atas di (a.x0, y_seam)
                                    rx.min(dl * 0.5).min(ha * 0.5)
                                } else {
                                    // Bawah lebih sempit -> lengkungan menghadap kiri-bawah di (b.x0, y_seam)
                                    rx.min(dl * 0.5).min(hb * 0.5)
                                };
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x0 > b.x0 {
                                        let cx = a.x0;
                                        p.move_to((cx + 0.5, y_seam + 0.5));
                                        p.line_to((cx + 0.5, y_seam - r));
                                        p.line_to((cx, y_seam - r));
                                        p.curve_to(
                                            (cx, y_seam - c),
                                            (cx - c, y_seam),
                                            (cx - r, y_seam),
                                        );
                                        p.line_to((cx - r, y_seam + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x0;
                                        p.move_to((cx + 0.5, y_seam - 0.5));
                                        p.line_to((cx + 0.5, y_seam + r));
                                        p.line_to((cx, y_seam + r));
                                        p.curve_to(
                                            (cx, y_seam + c),
                                            (cx - c, y_seam),
                                            (cx - r, y_seam),
                                        );
                                        p.line_to((cx - r, y_seam - 0.5));
                                        p.close_path();
                                    }
                                    draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &p, union_rect, 1.0);
                                }
                            }

                            // Sisi kanan: fillet cekung
                            let dr = (a.x1 - b.x1).abs();
                            if dr > 1.0 {
                                let r = if a.x1 < b.x1 {
                                    // Atas lebih sempit -> lengkungan menghadap kanan-atas di (a.x1, y_seam)
                                    rx.min(dr * 0.5).min(ha * 0.5)
                                } else {
                                    // Bawah lebih sempit -> lengkungan menghadap kanan-bawah di (b.x1, y_seam)
                                    rx.min(dr * 0.5).min(hb * 0.5)
                                };
                                if r > 0.5 {
                                    let mut p = BezPath::new();
                                    let c = r * (1.0 - KAPPA);
                                    if a.x1 < b.x1 {
                                        let cx = a.x1;
                                        p.move_to((cx - 0.5, y_seam + 0.5));
                                        p.line_to((cx - 0.5, y_seam - r));
                                        p.line_to((cx, y_seam - r));
                                        p.curve_to(
                                            (cx, y_seam - c),
                                            (cx + c, y_seam),
                                            (cx + r, y_seam),
                                        );
                                        p.line_to((cx + r, y_seam + 0.5));
                                        p.close_path();
                                    } else {
                                        let cx = b.x1;
                                        p.move_to((cx - 0.5, y_seam - 0.5));
                                        p.line_to((cx - 0.5, y_seam + r));
                                        p.line_to((cx, y_seam + r));
                                        p.curve_to(
                                            (cx, y_seam + c),
                                            (cx + c, y_seam),
                                            (cx + r, y_seam),
                                        );
                                        p.line_to((cx + r, y_seam - 0.5));
                                        p.close_path();
                                    }
                                    draw_paint_fill(scene, &fill_paint, Fill::NonZero, tr, &p, union_rect, 1.0);
                                }
                            }
                        }
                    }

                    if semi_transparent_solid.is_some() {
                        scene.pop_layer();
                    }
                }
            }
        }
    }

    let mut cursor_y = y0;
    for line in &layout.lines {
        let line_x0 = match doc.align {
            TextAlign::Left | TextAlign::Justify => x0,
            TextAlign::Center => x0 + (mw - line.width) * 0.5,
            TextAlign::Right => x0 + (mw - line.width),
        };
        let mut cursor_x = line_x0;
        for seg in &line.segments {
            let baseline_off = ((line.max_font_size - seg.font_size) as f64) * 0.80;
            let sw = seg.width.max(1.0);
            let sh = seg.height.max(seg.font_size as f64);
            let seg_baseline = seg
                .runs
                .first()
                .and_then(|r| r.glyphs.first())
                .map(|g| g.y as f64)
                .unwrap_or(seg.font_size as f64 * 0.82);
            let ink_top = seg_baseline - seg.font_size as f64 * 0.76;
            let ink_bot = seg_baseline + seg.font_size as f64 * 0.24;

            let base_span_tr = tr
                * Affine::translate((
                    cursor_x + seg.span.offset_x as f64,
                    cursor_y + baseline_off + seg.span.offset_y as f64,
                ));
            // Per-span karaoke scale pop & rotation around visual ink center
            let pop_scale = seg.span.scale.max(0.1) as f64;
            let rot_rad = (seg.span.rotation_deg as f64).to_radians();
            let span_tr = if (pop_scale - 1.0).abs() > 0.001 || rot_rad.abs() > 1e-4 {
                let cx = sw * 0.5;
                let cy = (ink_top + ink_bot) * 0.5;
                base_span_tr
                    * Affine::translate((cx, cy))
                    * Affine::rotate(rot_rad)
                    * Affine::scale(pop_scale)
                    * Affine::translate((-cx, -cy))
            } else {
                base_span_tr
            };
            let seg_bounds = Rect::new(0.0, 0.0, sw, sh);

            let span_opacity = seg.span.opacity.clamp(0.0, 1.0);
            let pushed_span_layer = span_opacity < 0.999;
            if pushed_span_layer {
                scene.push_layer(
                    Fill::NonZero,
                    Mix::Normal,
                    span_opacity,
                    span_tr,
                    &seg_bounds.inflate(80.0, 80.0),
                );
            }

            // Per-span custom background (padding/radius penuh) atau fallback highlight pill
            if let Some(sp_bg) = seg.span.background.as_ref() {
                let pad_x = sp_bg.padding_x.max(0.0) as f64;
                let pad_y = sp_bg.padding_y.max(0.0) as f64;
                let pill_r = sp_bg.corner_radius.max(0.0) as f64;
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, &sp_bg.paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            } else if let Some(hl_paint) = seg.span.highlight.as_ref() {
                let pad_x = (seg.font_size as f64 * 0.16).clamp(3.0, 10.0);
                let pad_y = (seg.font_size as f64 * 0.08).clamp(1.5, 6.0);
                let pill_r = (seg.font_size as f64 * 0.28).clamp(4.0, 14.0);
                let hl_rect = Rect::new(-pad_x, ink_top - pad_y, sw + pad_x, ink_bot + pad_y);
                let hl_shape = RoundedRect::from_rect(hl_rect, pill_r);
                draw_paint_fill(scene, hl_paint, Fill::NonZero, span_tr, &hl_shape, hl_rect, 1.0);
            }

            // Drop shadows (pakai bayangan khusus kata aktif bila diset, kalau tidak pakai bayangan pasif)
            let active_sh_slice: &[DropShadow] = match seg.span.drop_shadow.as_ref() {
                Some(ash) => std::slice::from_ref(ash),
                None => item.style.drop_shadows.as_slice(),
            };
            for sh_spec in active_sh_slice {
                if let Some([r, g, b, a]) = parse_hex_rgba(&sh_spec.color) {
                    let sh_color = Color::from_rgba8(r, g, b, ((a as f32) * 0.65).round() as u8);
                    draw_blurred_glyph_shadow(
                        scene,
                        &seg.runs,
                        seg_bounds,
                        span_tr,
                        sh_spec,
                        sh_color,
                        runner,
                        sx_scale,
                        sy_scale,
                    );
                }
            }

            let eff_stroke = seg.span.stroke.as_ref().or(doc.stroke.as_ref()).or(item.style.strokes.first());
            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align == StrokeAlign::Outside {
                    let vstroke = map_stroke_spec_with_width(st, st.width * 2.0);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                }
            }

            draw_gpu_glyph_runs_paint(scene, &seg.runs, span_tr, &seg.span.fill, seg_bounds, None);

            if let Some(st) = eff_stroke {
                if st.width > 0.001 && st.align != StrokeAlign::Outside {
                    let w = if st.align == StrokeAlign::Inside {
                        st.width * 0.65
                    } else {
                        st.width
                    };
                    let vstroke = map_stroke_spec_with_width(st, w);
                    draw_gpu_glyph_runs_paint(
                        scene,
                        &seg.runs,
                        span_tr,
                        &st.paint,
                        seg_bounds,
                        Some(&vstroke),
                    );
                }
            }

            if seg.span.underline || seg.span.strikethrough {
                let deco_color = match &seg.span.fill {
                    Paint::Solid(hex) => parse_hex_rgba(hex)
                        .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
                        .unwrap_or(Color::WHITE),
                    Paint::LinearGradient { stops, .. }
                    | Paint::RadialGradient { stops, .. }
                    | Paint::ConicGradient { stops, .. } => stops
                        .first()
                        .and_then(|s| parse_hex_rgba(&s.color))
                        .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
                        .unwrap_or(Color::WHITE),
                };
                let thick = (seg.font_size as f64 * 0.07).max(1.5);
                let base_y = seg.font_size as f64 * 0.92;
                if seg.span.underline {
                    let u_rect = Rect::new(0.0, base_y + thick, sw, base_y + thick * 2.0);
                    scene.fill(Fill::NonZero, span_tr, deco_color, None, &u_rect);
                }
                if seg.span.strikethrough {
                    let sy = base_y - seg.font_size as f64 * 0.32;
                    let s_rect = Rect::new(0.0, sy, sw, sy + thick);
                    scene.fill(Fill::NonZero, span_tr, deco_color, None, &s_rect);
                }
            }
            if pushed_span_layer {
                scene.pop_layer();
            }
            cursor_x += seg.width;
        }
        cursor_y += line.height;
    }

    if text_cropped {
        scene.pop_layer();
    }
}

fn cached_font_blob(font_bytes: &Arc<Vec<u8>>) -> Blob<u8> {
    static BLOB_CACHE: OnceLock<Mutex<LruCache<Blob<u8>>>> = OnceLock::new();
    let cache = BLOB_CACHE.get_or_init(|| Mutex::new(LruCache::new(128, 128 * 1024 * 1024)));
    let key = Arc::as_ptr(font_bytes) as u64;
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return hit;
        }
        let blob = Blob::new(font_bytes.clone());
        guard.insert(key, font_bytes.len(), blob.clone());
        return blob;
    }
    Blob::new(font_bytes.clone())
}

fn draw_gpu_glyph_runs(
    scene: &mut vello::Scene,
    runs: &[GpuGlyphRun],
    tr: Affine,
    color: Color,
) {
    for run in runs {
        let blob = cached_font_blob(&run.font_bytes);
        let font = FontData::new(blob, run.face_index);
        let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
            id: g.id,
            x: g.x,
            y: g.y,
        });
        scene
            .draw_glyphs(&font)
            .font_size(run.font_size)
            .brush(color)
            .transform(tr)
            .draw(Fill::NonZero, glyphs);
    }
}

fn draw_gpu_glyph_runs_paint(
    scene: &mut vello::Scene,
    runs: &[GpuGlyphRun],
    tr: Affine,
    paint: &Paint,
    bounds: Rect,
    stroke: Option<&Stroke>,
) {
    match paint {
        Paint::Solid(hex) => {
            if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                let color = Color::from_rgba8(r, g, b, a);
                for run in runs {
                    let blob = cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
                        .brush(color)
                        .transform(tr);
                    if let Some(st) = stroke {
                        builder.draw(st, glyphs);
                    } else {
                        builder.draw(Fill::NonZero, glyphs);
                    }
                }
            }
        }
        _ => {
            if let Some(grad) = paint_to_peniko_gradient(paint, bounds, 1.0) {
                for run in runs {
                    let blob = cached_font_blob(&run.font_bytes);
                    let font = FontData::new(blob, run.face_index);
                    let glyphs = run.glyphs.iter().map(|g| vello::Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    });
                    let builder = scene
                        .draw_glyphs(&font)
                        .font_size(run.font_size)
                        .brush(&grad)
                        .transform(tr);
                    if let Some(st) = stroke {
                        builder.draw(st, glyphs);
                    } else {
                        builder.draw(Fill::NonZero, glyphs);
                    }
                }
            }
        }
    }
}

pub(crate) fn parse_svg_path_cached(d: &str) -> Option<Arc<BezPath>> {
    use std::hash::{Hash, Hasher};
    static CACHE: OnceLock<Mutex<LruCache<Arc<BezPath>>>> = OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    d.hash(&mut h);
    d.len().hash(&mut h);
    let key = h.finish();
    let cache = CACHE.get_or_init(|| Mutex::new(LruCache::new(512, 16 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(p) = guard.get(key) {
            return Some(p);
        }
    }
    let parsed = Arc::new(BezPath::from_svg(d).ok()?);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, d.len().max(64), Arc::clone(&parsed));
    }
    Some(parsed)
}

fn load_rona_cached(path: &std::path::Path) -> Option<Arc<RonaPackage>> {
    use std::hash::{Hash, Hasher};
    use std::time::{Duration, Instant, SystemTime};
    static CACHE: OnceLock<Mutex<LruCache<(Instant, Option<SystemTime>, Arc<RonaPackage>)>>> =
        OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    let key = h.finish();
    let now = Instant::now();
    let cache = CACHE.get_or_init(|| Mutex::new(LruCache::new(64, 256 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some((checked_at, cached_mtime, pkg)) = guard.get(key) {
            if now.duration_since(checked_at) < Duration::from_secs(2) {
                return Some(pkg);
            }
            let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
            if cached_mtime == mtime {
                let bytes = pkg.assets.values().map(|v| v.len()).sum::<usize>().saturating_add(4096);
                guard.insert(key, bytes, (now, cached_mtime, Arc::clone(&pkg)));
                return Some(pkg);
            }
        }
    }
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    if !path.exists() {
        return None;
    }
    let pkg = Arc::new(rona_core::load_rona(path).ok()?);
    let bytes = pkg.assets.values().map(|v| v.len()).sum::<usize>().saturating_add(4096);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, (now, mtime, Arc::clone(&pkg)));
    }
    Some(pkg)
}

fn cached_rgba_blob(rgba: Arc<Vec<u8>>) -> Blob<u8> {
    use std::hash::{Hash, Hasher};
    // Because Blob<u8> retains an Arc reference to `rgba` while in the LRU cache,
    // its pointer cannot be freed/reused until evicted, preventing ABA collisions.
    static RGBA_BLOB_CACHE: OnceLock<Mutex<LruCache<Blob<u8>>>> = OnceLock::new();
    let cache = RGBA_BLOB_CACHE.get_or_init(|| Mutex::new(LruCache::new(64, 512 * 1024 * 1024)));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (Arc::as_ptr(&rgba) as usize).hash(&mut h);
    rgba.len().hash(&mut h);
    let key = h.finish();
    let bytes = rgba.len();
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return hit;
        }
        let blob = Blob::new(rgba);
        guard.insert(key, bytes, blob.clone());
        return blob;
    }
    Blob::new(rgba)
}

fn draw_rgba_arc_into_scene(
    scene: &mut vello::Scene,
    rgba: Arc<Vec<u8>>,
    width: u32,
    height: u32,
    tr: Affine,
    alpha: f32,
) {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return;
    }
    let img_data = ImageData {
        data: cached_rgba_blob(rgba),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    let brush = ImageBrush::new(img_data).with_alpha(alpha.clamp(0.0, 1.0));
    scene.draw_image(&brush, tr);
}

fn draw_rgba_image_into_scene(
    scene: &mut vello::Scene,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    tr: Affine,
    alpha: f32,
) {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return;
    }
    // Buffer `Vec<u8>` bersifat transien (hasil readback filter/transisi/mask/shadow),
    // sehingga tidak dimasukkan ke `RGBA_BLOB_CACHE` agar tidak menggusur aset statis.
    let img_data = ImageData {
        data: Blob::new(Arc::new(rgba)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    };
    let brush = ImageBrush::new(img_data).with_alpha(alpha.clamp(0.0, 1.0));
    scene.draw_image(&brush, tr);
}

fn map_blend_mode(mode: BlendMode) -> vello::peniko::BlendMode {
    match mode {
        BlendMode::Normal => Mix::Normal.into(),
        BlendMode::Multiply => Mix::Multiply.into(),
        BlendMode::Screen => Mix::Screen.into(),
        BlendMode::Overlay => Mix::Overlay.into(),
        BlendMode::Darken => Mix::Darken.into(),
        BlendMode::Lighten => Mix::Lighten.into(),
        BlendMode::ColorDodge => Mix::ColorDodge.into(),
        BlendMode::ColorBurn => Mix::ColorBurn.into(),
        BlendMode::HardLight => Mix::HardLight.into(),
        BlendMode::SoftLight => Mix::SoftLight.into(),
        BlendMode::Difference => Mix::Difference.into(),
        BlendMode::Exclusion => Mix::Exclusion.into(),
        BlendMode::Hue => Mix::Hue.into(),
        BlendMode::Saturation => Mix::Saturation.into(),
        BlendMode::Color => Mix::Color.into(),
        BlendMode::Luminosity => Mix::Luminosity.into(),
        BlendMode::PlusLighter => vello::peniko::BlendMode::new(Mix::Normal, vello::peniko::Compose::Plus),
    }
}

// =============================================================================
// Asset & Image LRU Caches
// =============================================================================

struct LruCache<V> {
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
    entries: Vec<(u64, usize, V)>,
}

impl<V: Clone> LruCache<V> {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes,
            total_bytes: 0,
            entries: Vec::new(),
        }
    }

    fn get(&mut self, key: u64) -> Option<V> {
        let pos = self.entries.iter().position(|(k, _, _)| *k == key)?;
        if pos + 1 < self.entries.len() {
            let entry = self.entries.remove(pos);
            self.entries.push(entry);
        }
        self.entries.last().map(|(_, _, v)| v.clone())
    }

    fn insert(&mut self, key: u64, bytes: usize, value: V) {
        if let Some(pos) = self.entries.iter().position(|(k, _, _)| *k == key) {
            let (_, old_bytes, _) = self.entries.remove(pos);
            self.total_bytes = self.total_bytes.saturating_sub(old_bytes);
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries
                || (self.max_bytes > 0 && self.total_bytes + bytes > self.max_bytes))
        {
            let (_, evicted_bytes, _) = self.entries.remove(0);
            self.total_bytes = self.total_bytes.saturating_sub(evicted_bytes);
        }
        self.total_bytes += bytes;
        self.entries.push((key, bytes, value));
    }
}

fn load_image_cached(asset_id: Uuid, path: &std::path::Path) -> Option<Arc<image::DynamicImage>> {
    use std::hash::{Hash, Hasher};
    use std::time::{Duration, Instant, SystemTime};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    path.hash(&mut hasher);
    let key = hasher.finish();
    let now = Instant::now();

    static IMG_CACHE: OnceLock<Mutex<LruCache<(Instant, u64, Option<SystemTime>, Arc<image::DynamicImage>)>>> =
        OnceLock::new();
    let cache = IMG_CACHE.get_or_init(|| Mutex::new(LruCache::new(32, 128 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some((checked_at, cached_len, cached_mtime, hit)) = guard.get(key) {
            if now.duration_since(checked_at) < Duration::from_secs(2) {
                return Some(hit);
            }
            let meta = std::fs::metadata(path).ok();
            let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = meta.and_then(|m| m.modified().ok());
            if cached_len == file_len && cached_mtime == mtime {
                let bytes = (hit.width() as usize) * (hit.height() as usize) * 4;
                guard.insert(key, bytes, (now, cached_len, cached_mtime, Arc::clone(&hit)));
                return Some(hit);
            }
        }
    }
    let meta = std::fs::metadata(path).ok();
    let file_len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta.and_then(|m| m.modified().ok());
    let img = image::open(path).ok()?;
    let bytes = (img.width() as usize) * (img.height() as usize) * 4;
    let arc = Arc::new(img);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, (now, file_len, mtime, arc.clone()));
    }
    Some(arc)
}

fn load_image_from_bytes_cached(asset_id: Uuid, raw: &[u8]) -> Option<Arc<image::DynamicImage>> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    raw.len().hash(&mut hasher);
    // O(1) content fingerprint (head/mid/tail 64 bytes) alih-alih hash seluruh megabyte tiap frame.
    let n = raw.len();
    raw[..n.min(64)].hash(&mut hasher);
    if n > 128 {
        let mid = n / 2;
        raw[mid..n.min(mid + 64)].hash(&mut hasher);
    }
    if n > 64 {
        raw[n - 64..].hash(&mut hasher);
    }
    let key = hasher.finish();

    static BYTES_IMG_CACHE: OnceLock<Mutex<LruCache<Arc<image::DynamicImage>>>> = OnceLock::new();
    let cache = BYTES_IMG_CACHE.get_or_init(|| Mutex::new(LruCache::new(32, 128 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return Some(hit);
        }
    }
    let img = image::load_from_memory(raw).ok()?;
    let bytes = (img.width() as usize) * (img.height() as usize) * 4;
    let arc = Arc::new(img);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, arc.clone());
    }
    Some(arc)
}

fn fit_resize_rgba_cached(
    asset_id: Uuid,
    img: &image::DynamicImage,
    tw: u32,
    th: u32,
    fit: MediaFit,
    focal_point: [f32; 2],
) -> Arc<Vec<u8>> {
    use std::hash::{Hash, Hasher};

    let sw = img.width().max(1);
    let sh = img.height().max(1);
    let fit_tag: u8 = match fit {
        MediaFit::Contain => 0,
        MediaFit::Cover => 1,
        MediaFit::Fill => 2,
        MediaFit::None => 3,
    };
    let fx = focal_point[0].clamp(0.0, 1.0);
    let fy = focal_point[1].clamp(0.0, 1.0);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    sw.hash(&mut hasher);
    sh.hash(&mut hasher);
    tw.hash(&mut hasher);
    th.hash(&mut hasher);
    fit_tag.hash(&mut hasher);
    ((fx * 1000.0).round() as i32).hash(&mut hasher);
    ((fy * 1000.0).round() as i32).hash(&mut hasher);
    let key = hasher.finish();

    static RESIZED_CACHE: OnceLock<Mutex<LruCache<Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = RESIZED_CACHE.get_or_init(|| Mutex::new(LruCache::new(48, 256 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return hit;
        }
    }

    let (rw, rh, ox, oy) = match fit {
        MediaFit::Fill => (tw, th, 0i32, 0i32),
        MediaFit::Contain => {
            let s = (tw as f32 / sw as f32).min(th as f32 / sh as f32);
            let rw = ((sw as f32 * s).round() as u32).max(1);
            let rh = ((sh as f32 * s).round() as u32).max(1);
            (rw, rh, (tw as i32 - rw as i32) / 2, (th as i32 - rh as i32) / 2)
        }
        MediaFit::Cover => {
            let s = (tw as f32 / sw as f32).max(th as f32 / sh as f32);
            let rw = ((sw as f32 * s).round() as u32).max(1);
            let rh = ((sh as f32 * s).round() as u32).max(1);
            let ox = ((tw as f32 - rw as f32) * fx).round() as i32;
            let oy = ((th as f32 - rh as f32) * fy).round() as i32;
            (rw, rh, ox, oy)
        }
        MediaFit::None => (sw, sh, (tw as i32 - sw as i32) / 2, (th as i32 - sh as i32) / 2),
    };

    let resized = if rw == sw && rh == sh {
        img.to_rgba8()
    } else {
        image::imageops::resize(img, rw, rh, image::imageops::FilterType::Triangle)
    };
    let out = if rw == tw && rh == th && ox == 0 && oy == 0 {
        resized.into_raw()
    } else {
        let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];
        let src_raw = resized.as_raw();
        let x_start = (-ox).max(0) as u32;
        let x_end = (tw as i32 - ox).min(rw as i32).max(0) as u32;
        let y_start = (-oy).max(0) as u32;
        let y_end = (th as i32 - oy).min(rh as i32).max(0) as u32;
        if x_start < x_end && y_start < y_end {
            let copy_bytes = (x_end - x_start) as usize * 4;
            let dst_x = (x_start as i32 + ox) as usize;
            let src_x = x_start as usize;
            for y in y_start..y_end {
                let dy = (y as i32 + oy) as usize;
                let src_off = (y as usize * rw as usize + src_x) * 4;
                let dst_off = (dy * tw as usize + dst_x) * 4;
                out[dst_off..dst_off + copy_bytes]
                    .copy_from_slice(&src_raw[src_off..src_off + copy_bytes]);
            }
        }
        out
    };

    let bytes = out.len();
    let arc = Arc::new(out);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, arc.clone());
    }
    arc
}

// =============================================================================
// RenderEngine
// =============================================================================

pub struct RenderEngine {
    pub width: u32,
    pub height: u32,
}

impl RenderEngine {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Merender pohon `Rona` pada waktu `timestamp` ke buffer RGBA8 menggunakan `evaluate_rona` di GPU.
    #[allow(clippy::too_many_arguments)]
    pub fn render_rona(
        &self,
        root: &Rona,
        timestamp: f64,
        bg_hex: Option<&str>,
        elements: &[RonaPackage],
        asset_paths: &HashMap<Uuid, PathBuf>,
        custom_fonts: &[&[u8]],
        frames: Option<&mut dyn FrameProvider>,
    ) -> Result<Vec<u8>, String> {
        let plan = evaluate_rona(root, timestamp, &HashMap::new());
        render_plan_rgba_scaled_with_frames(
            &plan,
            self.width,
            self.height,
            self.width,
            self.height,
            bg_hex,
            elements,
            asset_paths,
            custom_fonts,
            frames,
        )
    }

    pub fn clear_canvas(&self, buffer: &mut [u8], r: u8, g: u8, b: u8, a: u8) {
        for chunk in buffer.chunks_exact_mut(4) {
            chunk[0] = r;
            chunk[1] = g;
            chunk[2] = b;
            chunk[3] = a;
        }
    }

    /// Menggambar frame video/foto sumber ke atas kanvas dengan aspect ratio contain melalui Vello GPU.
    pub fn blit_source_frame(
        &self,
        target_buf: &mut [u8],
        src_buf: &[u8],
        src_w: u32,
        src_h: u32,
        scale: f32,
        opacity: f32,
    ) {
        if src_w == 0 || src_h == 0 || self.width == 0 || self.height == 0 {
            return;
        }
        let Some(runner) = gpu::WgpuShaderRunner::shared() else {
            return;
        };
        let fit_scale = ((self.width as f32 / src_w as f32).min(self.height as f32 / src_h as f32))
            * scale.max(0.01);
        let dst_w = (src_w as f64) * (fit_scale as f64);
        let dst_h = (src_h as f64) * (fit_scale as f64);
        let offset_x = (self.width as f64 - dst_w) * 0.5;
        let offset_y = (self.height as f64 - dst_h) * 0.5;

        let mut scene = vello::Scene::new();
        draw_rgba_image_into_scene(
            &mut scene,
            target_buf.to_vec(),
            self.width,
            self.height,
            Affine::IDENTITY,
            1.0,
        );
        let tr = Affine::translate((offset_x, offset_y))
            * Affine::scale_non_uniform(fit_scale as f64, fit_scale as f64);
        draw_rgba_image_into_scene(
            &mut scene,
            src_buf.to_vec(),
            src_w,
            src_h,
            tr,
            opacity.clamp(0.0, 1.0),
        );
        if let Ok(out) =
            runner.render_vello_scene_rgba(&scene, self.width, self.height, Color::TRANSPARENT, &[])
        {
            let n = target_buf.len().min(out.len());
            target_buf[..n].copy_from_slice(&out[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_cache_promotes_hits_and_respects_byte_budget() {
        let mut cache = LruCache::new(4, 100);
        cache.insert(1, 40, "one");
        cache.insert(2, 40, "two");
        // Promote key 1 so key 2 becomes LRU.
        assert_eq!(cache.get(1), Some("one"));
        // Inserting key 3 (40 bytes) exceeds 100 bytes (40+40+40=120), evicting key 2, keeping 1.
        cache.insert(3, 40, "three");
        assert_eq!(cache.get(2), None);
        assert_eq!(cache.get(1), Some("one"));
        assert_eq!(cache.get(3), Some("three"));
        assert_eq!(cache.total_bytes, 80);
    }

    #[test]
    fn gpu_text_renders_nonzero_pixels() {
        let item = RenderItem {
            node_id: Uuid::new_v4(),
            kind: rona_core::RonaKind::Text,
            name: "Hello".to_string(),
            local_time: 1.0,
            duration: 5.0,
            z_index: 0,
            world_x: 0.0,
            world_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            opacity: 1.0,
            filters: Vec::new(),
            transform: rona_core::EvalTransform::default(),
            style: rona_core::RonaStyle::default(),
            masks: Vec::new(),
            body: ResolvedNodeBody::Text(ResolvedTextDoc {
                spans: vec![ResolvedTextSpan {
                    text: "HELLO GPU".to_string(),
                    fill: Paint::Solid("#FFFFFFFF".to_string()),
                    font_family: "Segoe UI".to_string(),
                    font_size: 64.0,
                    font_weight: 700,
                    italic: false,
                    underline: false,
                    strikethrough: false,
                    highlight: None,
                    stroke: None,
                    scale: 1.0,
                    active_progress: 0.0,
                    ..Default::default()
                }],
                font_family: "Segoe UI".to_string(),
                font_size: 64.0,
                font_weight: 700,
                italic: false,
                fill: Paint::Solid("#FFFFFFFF".to_string()),
                stroke: None,
                align: TextAlign::Center,
                line_height: 1.2,
                letter_spacing: 0.0,
                wrap_width: None,
                ellipsis: false,
                background: None,
                text_reveal: 1.0,
            }),
        };
        let plan = RenderPlan {
            time: 1.0,
            background: None,
            items: vec![item],
            audio_items: Vec::new(),
        };
        let rgba = render_plan_rgba(
            &plan,
            640,
            240,
            Some("#000000FF"),
            &[],
            &HashMap::new(),
            &[],
        )
        .expect("GPU render text failed");
        let bright = rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 20 || px[1] > 20 || px[2] > 20)
            .count();
        println!("gpu_text_renders_nonzero_pixels: bright_pixels={bright}");
        assert!(bright > 50, "Expected visible white text pixels, got {bright}");
    }

    #[test]
    fn gpu_text_transparent_scaled_renders_nonzero_pixels() {
        let item = RenderItem {
            node_id: Uuid::new_v4(),
            kind: rona_core::RonaKind::Text,
            name: "PreviewText".to_string(),
            local_time: 0.0,
            duration: 5.0,
            z_index: 0,
            world_x: 0.0,
            world_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            opacity: 1.0,
            filters: Vec::new(),
            transform: rona_core::EvalTransform::default(),
            style: rona_core::RonaStyle::default(),
            masks: Vec::new(),
            body: ResolvedNodeBody::Text(ResolvedTextDoc {
                spans: vec![ResolvedTextSpan {
                    text: "HELLO PREVIEW".to_string(),
                    fill: Paint::Solid("#FFFFFFFF".to_string()),
                    font_family: "Default".to_string(),
                    font_size: 48.0,
                    font_weight: 700,
                    italic: false,
                    underline: false,
                    strikethrough: false,
                    highlight: None,
                    stroke: None,
                    scale: 1.0,
                    active_progress: 0.0,
                    ..Default::default()
                }],
                font_family: "Default".to_string(),
                font_size: 48.0,
                font_weight: 700,
                italic: false,
                fill: Paint::Solid("#FFFFFFFF".to_string()),
                stroke: None,
                align: TextAlign::Center,
                line_height: 1.2,
                letter_spacing: 0.0,
                wrap_width: None,
                ellipsis: false,
                background: None,
                text_reveal: 1.0,
            }),
        };
        let plan = RenderPlan {
            time: 0.0,
            background: None,
            items: vec![item],
            audio_items: Vec::new(),
        };
        let rgba = render_plan_rgba_scaled_with_frames(
            &plan,
            380,
            120,
            570,
            180,
            None,
            &[],
            &HashMap::new(),
            &[],
            None,
        )
        .expect("GPU transparent scaled text failed");
        let opaque = rgba.chunks_exact(4).filter(|px| px[3] > 20).count();
        println!("gpu_text_transparent_scaled_renders_nonzero_pixels: opaque={opaque}");
        assert!(opaque > 50, "Expected visible text pixels on transparent canvas, got {opaque}");
    }

    #[test]
    fn gpu_multi_mask_clips_target_pixels() {
        use rona_core::{evaluate_rona, Bindable, CanvasSpec, MaskCombineMode, MaskKind, MaskSpec, Paint, Rona, RonaBody, RonaKind, RonaPlacement, RonaStyle};

        let mask1 = Rona::new(
            RonaKind::Element,
            "__mask_rect",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".to_string()))),
                stroke: None,
            },
        );
        let mask1_id = mask1.id;

        let mask2 = Rona::new(
            RonaKind::Element,
            "__mask_sub",
            RonaBody::Rect {
                width: 40.0,
                height: 40.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".to_string()))),
                stroke: None,
            },
        )
        .with_placement(RonaPlacement {
            x: 0.0,
            y: 0.0,
            ..Default::default()
        });
        let mask2_id = mask2.id;

        let mut target_style = RonaStyle::default();
        target_style.masks = vec![
            MaskSpec {
                mask_node_id: Some(mask1_id),
                kind: MaskKind::Alpha,
                mode: MaskCombineMode::Add,
                feather: 0.0,
            },
            MaskSpec {
                mask_node_id: Some(mask2_id),
                kind: MaskKind::Alpha,
                mode: MaskCombineMode::Subtract,
                feather: 0.0,
            },
        ];

        let target = Rona::new(
            RonaKind::Element,
            "TargetRect",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".to_string()))),
                stroke: None,
            },
        )
        .with_style(target_style)
        .with_child(mask1)
        .with_child(mask2);

        let root = Rona::new(RonaKind::Project, "MaskRenderTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 200,
                height: 200,
                fps: 30,
                background: None,
            })
            .with_child(target);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let target_item = plan
            .items
            .iter()
            .find(|i| i.name == "TargetRect")
            .expect("TargetRect should be in plan");
        assert_eq!(target_item.masks.len(), 2);

        let rgba = render_plan_rgba_scaled_with_frames(
            &plan,
            200,
            200,
            200,
            200,
            None,
            &[],
            &HashMap::new(),
            &[],
            None,
        )
        .expect("GPU multi-mask render failed");

        let alpha_at = |x: u32, y: u32| -> u8 {
            let idx = ((y * 200 + x) * 4 + 3) as usize;
            rgba[idx]
        };

        // Outside mask1 (corner 10,10): should be transparent
        assert!(alpha_at(10, 10) < 10, "Corner outside mask1 should be transparent, got {}", alpha_at(10, 10));
        // Inside mask1 but outside mask2 (65, 65): should be opaque
        assert!(alpha_at(65, 65) > 200, "Inside mask1 ring should be opaque, got {}", alpha_at(65, 65));
        // Inside mask2 subtract hole (100, 100): should be transparent
        assert!(alpha_at(100, 100) < 10, "Center inside subtract mask2 should be transparent, got {}", alpha_at(100, 100));
    }

    #[test]
    fn gpu_mask_feather_blurs_alpha_edge() {
        use rona_core::{evaluate_rona, Bindable, CanvasSpec, FilterEffect, MaskCombineMode, MaskKind, MaskSpec, Paint, Rona, RonaBody, RonaKind, RonaStyle};

        let mut mask_style = RonaStyle::default();
        mask_style.filters.push(FilterEffect::Blur { radius: 16.0 });

        let mask = Rona::new(
            RonaKind::Element,
            "__mask_rect",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ffffffff".to_string()))),
                stroke: None,
            },
        )
        .with_style(mask_style);
        let mask_id = mask.id;

        let mut target_style = RonaStyle::default();
        target_style.masks.push(MaskSpec {
            mask_node_id: Some(mask_id),
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 0.0,
        });

        let target = Rona::new(
            RonaKind::Element,
            "TargetRect",
            RonaBody::Rect {
                width: 200.0,
                height: 200.0,
                corner_radius: [0.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#ff0055ff".to_string()))),
                stroke: None,
            },
        )
        .with_style(target_style)
        .with_child(mask);

        let root = Rona::new(RonaKind::Project, "FeatherTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 200,
                height: 200,
                fps: 30,
                background: None,
            })
            .with_child(target);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let rgba = render_plan_rgba_scaled_with_frames(
            &plan,
            200,
            200,
            200,
            200,
            None,
            &[],
            &HashMap::new(),
            &[],
            None,
        )
        .expect("GPU feather mask render failed");

        let alpha_at = |x: u32, y: u32| -> u8 {
            let idx = ((y * 200 + x) * 4 + 3) as usize;
            rgba[idx]
        };

        // Center (100, 100) should be opaque
        assert!(alpha_at(100, 100) > 220, "Center should be opaque, got {}", alpha_at(100, 100));
        // Just outside the 100x100 boundary (x=44, y=100) should be semi-transparent due to feather blur
        let edge_alpha = alpha_at(44, 100);
        assert!(
            edge_alpha > 10 && edge_alpha < 245,
            "Feathered edge at (44, 100) should be semi-transparent, got {edge_alpha}"
        );
        // Far outside (10, 10) should be transparent
        assert!(alpha_at(10, 10) < 10, "Far corner should be transparent, got {}", alpha_at(10, 10));
    }

    #[test]
    fn gpu_blurred_source_background_and_video_corner_radius() {
        use rona_core::{
            evaluate_rona, CanvasBackground, CanvasSpec, MediaFit, Rona, RonaBody, RonaKind,
            RonaStyle, RonaTiming,
        };

        struct DummyVidProvider {
            aid: Uuid,
        }
        impl FrameProvider for DummyVidProvider {
            fn sample_video_frame(
                &mut self,
                _asset_id: Uuid,
                _media_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<Vec<u8>> {
                None
            }
            fn sample_video_frame_fit(
                &mut self,
                asset_id: Uuid,
                _media_time: f64,
                width: u32,
                height: u32,
                fit: MediaFit,
            ) -> Option<Arc<Vec<u8>>> {
                if asset_id != self.aid {
                    return None;
                }
                let w = width as usize;
                let h = height as usize;
                let mut buf = vec![0u8; w * h * 4];
                for y in 0..h {
                    for x in 0..w {
                        // Contain has transparent letterbox bars at top/bottom; Cover fills entire frame
                        let in_band = fit == MediaFit::Cover || (y >= h / 4 && y < (h * 3) / 4);
                        if in_band {
                            let i = (y * w + x) * 4;
                            buf[i] = 220;
                            buf[i + 1] = 80;
                            buf[i + 2] = 40;
                            buf[i + 3] = 255;
                        }
                    }
                }
                Some(Arc::new(buf))
            }
        }

        let aid = Uuid::new_v4();
        let mut vstyle = RonaStyle::default();
        vstyle.corner_radius = [24.0; 4];
        let vid = Rona::new(
            RonaKind::Element,
            "Vid",
            RonaBody::Video {
                asset_id: Some(aid),
                src: rona_core::Bindable::Static(String::new()),
                width: 120.0,
                height: 120.0,
                fit: MediaFit::Contain,
                in_point: 0.0,
                freeze_frame: None,
                speed: 1.0,
                volume: 0.0,
                muted: true,
                loop_media: false,
                reversed: false,
            },
        )
        .with_style(vstyle)
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(1.0),
            ..Default::default()
        });

        let root = Rona::new(RonaKind::Project, "BgBlurTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 120,
                height: 120,
                fps: 30,
                background: Some(CanvasBackground::BlurredSource {
                    blur: 12.0,
                    opacity: 1.0,
                    tint: None,
                }),
            })
            .with_child(vid);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let mut fp = DummyVidProvider { aid };
        let rgba = render_plan_rgba_scaled_with_frames(
            &plan,
            120,
            120,
            120,
            120,
            None,
            &[],
            &HashMap::new(),
            &[],
            Some(&mut fp),
        )
        .expect("BlurredSource render failed");

        // Top-left corner (5, 5) is outside Contain band, so it must show blurred orange background
        let corner_i = (5 * 120 + 5) * 4;
        assert!(
            rgba[corner_i] > 100 && rgba[corner_i + 3] > 200,
            "Top-left corner should show blurred source bg, got {:?}",
            &rgba[corner_i..corner_i + 4]
        );
    }

    #[test]
    fn gpu_rect_feathered_mask_uses_zero_extra_readbacks() {
        use rona_core::{
            evaluate_rona, Bindable, CanvasSpec, MaskCombineMode, MaskKind, MaskSpec, Paint, Rona,
            RonaBody, RonaKind, RonaStyle,
        };

        let mut root = Rona::new(RonaKind::Project, "MaskReadbackTest", RonaBody::Empty);
        root.canvas = Some(CanvasSpec {
            width: 120,
            height: 120,
            ..Default::default()
        });
        let mask_node = Rona::new(
            RonaKind::Layer,
            "RectMask",
            RonaBody::Rect {
                width: 60.0,
                height: 60.0,
                fill: Some(Bindable::static_val(Paint::Solid("#ffffffff".to_string()))),
                stroke: None,
                corner_radius: [0.0; 4],
            },
        );
        let mask_id = mask_node.id;
        let mut target_style = RonaStyle::default();
        target_style.masks.push(MaskSpec {
            kind: MaskKind::Alpha,
            mode: MaskCombineMode::Add,
            feather: 8.0,
            mask_node_id: Some(mask_id),
        });
        let mut target = Rona::new(
            RonaKind::Layer,
            "Target",
            RonaBody::Rect {
                width: 100.0,
                height: 100.0,
                fill: Some(Bindable::static_val(Paint::Solid("#ff0000ff".to_string()))),
                stroke: None,
                corner_radius: [0.0; 4],
            },
        );
        target.style = target_style;
        root.children.push(mask_node);
        root.children.push(target);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let before = gpu::WgpuShaderRunner::thread_readback_count();
        let _rgba = render_plan_rgba_scaled_with_assets(
            &plan,
            120,
            120,
            120,
            120,
            Some("#000000ff"),
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &[],
            None,
        )
        .expect("Rect feathered mask render failed");
        let delta = gpu::WgpuShaderRunner::thread_readback_count() - before;
        assert_eq!(
            delta, 1,
            "Rect feathered mask should use 0 extra readbacks (only 1 final readback), got {delta}"
        );
    }

    #[test]
    fn gpu_motion_blur_and_inner_shadow_render() {
        use rona_core::{
            evaluate_rona, Bindable, CanvasSpec, FilterEffect, InnerShadow, Paint, Rona,
            RonaBody, RonaKind, RonaStyle,
        };

        let mut st = RonaStyle::default();
        st.inner_shadows.push(InnerShadow {
            color: "#000000cc".to_string(),
            offset_x: 4.0,
            offset_y: 4.0,
            blur: 0.0,
            choke: 0.0,
        });
        st.filters.push(FilterEffect::MotionBlur {
            angle_deg: 0.0,
            distance: 6.0,
        });
        st.filters.push(FilterEffect::Glow {
            color: "#ffffff".to_string(),
            radius: 4.0,
            intensity: 0.5,
        });

        let rect = Rona::new(
            RonaKind::Element,
            "Box",
            RonaBody::Rect {
                width: 60.0,
                height: 60.0,
                corner_radius: [8.0; 4],
                fill: Some(Bindable::Static(Paint::Solid("#3388ffff".to_string()))),
                stroke: None,
            },
        )
        .with_style(st);

        let root = Rona::new(RonaKind::Project, "FxTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: 100,
                height: 100,
                fps: 30,
                background: None,
            })
            .with_child(rect);

        let plan = evaluate_rona(&root, 0.0, &HashMap::new());
        let rgba = render_plan_rgba_scaled_with_frames(
            &plan,
            100,
            100,
            100,
            100,
            None,
            &[],
            &HashMap::new(),
            &[],
            None,
        )
        .expect("MotionBlur/Glow/InnerShadow render failed");

        let center_i = (50 * 100 + 50) * 4;
        assert!(rgba[center_i + 3] > 200, "Center should be opaque");
    }
}
