pub mod gpu;
pub mod svg;
pub use gpu::validate_wgsl_shader;
pub use gpu::AsyncNv12Ticket;
pub use wgpu;

mod cache;
mod scene;
mod shapes;
mod text_scene;
pub mod text;
pub use scene::blurred_bg_dims;
use cache::draw_rgba_image_into_scene;
use scene::{draw_item_into_scene, render_canvas_background, AssetLookup, GpuAccumState};
pub(crate) use text_scene::parse_svg_path_cached;
use text_scene::{compute_text_doc_visual_metrics, layout_text_doc_lines};
pub use text::{
    GpuGlyphRun, TextLayoutMetrics, TextLineMetrics, TextRenderer, TextStyleSpec,
    BUNDLED_FALLBACK_FONT, MAX_LINE_HEIGHT, MIN_LINE_HEIGHT,
};
pub use svg::{
    page_to_svg, render_items_to_svg, render_items_to_svg_with_fonts, render_plan_to_svg,
};

use rona_core::{
    evaluate_rona, parse_hex_rgba, BlendMode, FilterEffect, MediaFit, RenderItem, RenderPlan,
    ResolvedNodeBody, ResolvedTextDoc, ResolvedTextSpan, Rona, RonaPackage, TransitionKind,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;
use vello::kurbo::Affine;
use vello::peniko::{Color, Fill};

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

    /// Opsional: menyediakan pasangan input transisi `(input_a, input_b)` yang mendukung
    /// `TransitionInput::Plan` agar klip A/B dengan filter/transformasi/animasi dirender
    /// 100% di GPU (langsung ke `src_a_buf` & `aux_buf` VRAM tanpa readback CPU).
    fn sample_transition_inputs(
        &mut self,
        target_a: Option<Uuid>,
        target_b: Option<Uuid>,
        timeline_time: f64,
        width: u32,
        height: u32,
    ) -> Option<(TransitionInput, TransitionInput)> {
        self.sample_transition_pair_shared(target_a, target_b, timeline_time, width, height)
            .map(|(a, b)| (TransitionInput::RawRgba(a), TransitionInput::RawRgba(b)))
    }
}

/// Input satu sisi transisi (klip A atau klip B): frame RGBA mentah atau sub-`RenderPlan`
/// untuk dirender 100% GPU-resident di VRAM tanpa readback CPU perantara.
#[derive(Clone)]
pub enum TransitionInput {
    RawRgba(Arc<Vec<u8>>),
    Plan(Box<RenderPlan>),
}

/// Memuat indeks font sistem (`rona-text` `FontSystem`) & inisialisasi GPU `WgpuShaderRunner` di background thread.
pub fn warmup_fonts() {
    std::thread::spawn(|| {
        let _ = TextRenderer::shared();
        let _ = gpu::WgpuShaderRunner::shared();
    });
}

/// Melepas seluruh cache CPU (gambar, blob RGBA, font shaping) dan scratch buffer VRAM global.
/// Panggil dari Android `onTrimMemory` atau saat aplikasi berpindah ke background.
pub fn trim_memory() {
    cache::clear_all_caches();
    if let Ok(mut tr) = TextRenderer::shared().lock() {
        tr.clear_caches();
    }
    if let Some(runner) = gpu::WgpuShaderRunner::shared() {
        runner.trim_scratch_buffers();
    }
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

    /// Melepas cache teks, cache gambar statis, serta scratch buffer VRAM pada `RenderContext` ini.
    pub fn trim_memory(&mut self) {
        self.text.clear_caches();
        cache::clear_all_caches();
        if let Some(ref runner) = self.runner {
            runner.trim_scratch_buffers();
        }
    }
}

pub(crate) fn with_text_renderer<R>(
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

fn bg_is_plain_black(plan: &RenderPlan, bg_hex: Option<&str>) -> bool {
    match bg_hex {
        Some(hex) => parse_hex_rgba(hex).is_some_and(|c| c[0] == 0 && c[1] == 0 && c[2] == 0),
        None => match &plan.background {
            None => true,
            Some(rona_core::ResolvedCanvasBackground::Paint(rona_core::Paint::Solid(hex))) => {
                parse_hex_rgba(hex).is_some_and(|c| c[0] == 0 && c[1] == 0 && c[2] == 0)
            }
            _ => false,
        },
    }
}

/// Mengecek apakah sebuah `RenderItem` adalah video ukuran penuh tanpa transformasi/clip/mask/stroke/shadow.
/// Jika `allow_filters == true`, item dengan `filters` tetap lolos untuk jalur direct-GPU upload + filter.
fn plain_fullframe_video_params(
    item: &RenderItem,
    dw: u32,
    dh: u32,
    allow_filters: bool,
    require_opaque_normal: bool,
) -> Option<(Uuid, MediaFit, f64)> {
    if (require_opaque_normal && (item.opacity < 0.996 || item.style.blend_mode != BlendMode::Normal))
        || (!allow_filters && !item.filters.is_empty())
        || !item.masks.is_empty()
        || !item.style.strokes.is_empty()
        || !item.style.drop_shadows.is_empty()
        || !item.style.inner_shadows.is_empty()
        || item.style.corner_radius.iter().any(|&r| r > 0.01)
        || item.style.crop.is_some_and(|c| {
            c.left > 0.001 || c.right > 0.001 || c.top > 0.001 || c.bottom > 0.001
        })
        || (item.transform.scale_x - 1.0).abs() > 1e-3
        || (item.transform.scale_y - 1.0).abs() > 1e-3
        || item.transform.x.abs() > 0.5
        || item.transform.y.abs() > 0.5
        || item.transform.rotation_deg.abs() > 0.05
        || item.transform.skew_x.abs() > 0.01
        || item.transform.skew_y.abs() > 0.01
        || (item.transform.anchor_x - 0.5).abs() > 0.01
        || (item.transform.anchor_y - 0.5).abs() > 0.01
    {
        return None;
    }

    let ResolvedNodeBody::Video {
        asset_id: Some(aid),
        width: vw,
        height: vh,
        fit,
        media_time,
        ..
    } = item.body
    else {
        return None;
    };

    if (vw - dw as f32).abs() > 1.0 || (vh - dh as f32).abs() > 1.0 {
        return None;
    }

    Some((aid, fit, media_time))
}

/// Mengecek apakah `RenderPlan` adalah 1 frame video polos ukuran penuh tanpa overlay/efek/transformasi
/// sehingga Vello dapat dilewati sepenuhnya (langsung ke GPU RGBA->NV12 atau buffer RGBA).
fn try_plain_single_video_bypass<'f>(
    plan: &RenderPlan,
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    bg_hex: Option<&str>,
    frames: &mut Option<&mut (dyn FrameProvider + 'f)>,
) -> Option<Arc<Vec<u8>>> {
    if !bg_is_plain_black(plan, bg_hex) {
        return None;
    }

    let mut candidate: Option<&RenderItem> = None;
    for it in &plan.items {
        if it.opacity <= 0.004 || matches!(it.body, ResolvedNodeBody::Empty) {
            continue;
        }
        if candidate.is_some() {
            return None; // Multi-layer: ditangani oleh base video bypass + overlay Vello
        }
        candidate = Some(it);
    }
    let item = candidate?;
    let (aid, fit, media_time) = plain_fullframe_video_params(item, dw, dh, false, true)?;

    let fp = frames.as_deref_mut()?;
    let rgba = fp.sample_video_frame_fit(aid, media_time, w, h, fit)?;
    let expected = (w as usize) * (h as usize) * 4;
    if rgba.len() == expected {
        Some(rgba)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn build_plan_scene<'f>(
    plan: &RenderPlan,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    bg_hex: Option<&str>,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    bundled_assets: &HashMap<String, Vec<u8>>,
    mut frames: Option<&mut (dyn FrameProvider + 'f)>,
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
    let asset_lookup = AssetLookup::new(bundled_assets);

    // Jalur cepat 100% Rona-Native: lewati Vello sepenuhnya untuk frame video polos ukuran penuh
    if let Some(rgba) = try_plain_single_video_bypass(plan, dw, dh, w, h, bg_hex, &mut frames) {
        if allow_rgba_shortcut {
            return Ok(BuiltScene::PreRenderedRgba((*rgba).clone()));
        }
        runner.gpu_accum_upload_rgba(&rgba, w, h)?;
        return Ok(BuiltScene::GpuAccumulated {
            width: w,
            height: h,
        });
    }

    let mut base_color_rgba = bg_hex.and_then(parse_hex_rgba).unwrap_or([0, 0, 0, 0]);

    let opaque_tr_idx = plan.items.iter().rposition(|it| {
        matches!(it.body, ResolvedNodeBody::Transition { .. })
            && it.opacity >= 0.996
            && it.style.blend_mode == BlendMode::Normal
            && it.filters.is_empty()
    });

    // Semua item berfilter (termasuk Video/Image dengan Adjust/ChromaKey/LUT3D/Vignette)
    // langsung diarahkan ke GPU graph (`accum_buf`) agar 0 mid-frame CPU readback.
    let use_gpu_graph = plan.items.iter().any(|it| {
        it.opacity > 0.004
            && (matches!(it.body, ResolvedNodeBody::ShaderEffect { mix, .. } if mix > 0.004)
                || (matches!(it.body, ResolvedNodeBody::Adjustment) && !it.filters.is_empty())
                || matches!(it.body, ResolvedNodeBody::Transition { .. })
                || !it.filters.is_empty())
    });
    let mut gpu_accum_active = use_gpu_graph;
    let mut skipped_base_video_idx: Option<usize> = None;

    // Bypass Vello untuk layer video dasar ukuran penuh meskipun ada overlay teks/elemen di atasnya:
    // unggah video dasar langsung ke `accum_buf` (dan jalankan filter di GPU bila ada),
    // lalu biarkan Vello hanya merender overlay transparan di atasnya.
    if opaque_tr_idx.is_none() && bg_is_plain_black(plan, bg_hex) {
        if let Some((first_idx, first_item)) = plan
            .items
            .iter()
            .enumerate()
            .find(|(_, it)| it.opacity > 0.004 && !matches!(it.body, ResolvedNodeBody::Empty))
        {
            if let Some((aid, fit, media_time)) =
                plain_fullframe_video_params(first_item, dw, dh, true, true)
            {
                if let Some(fp) = frames.as_deref_mut() {
                    if let Some(rgba) = fp.sample_video_frame_fit(aid, media_time, w, h, fit) {
                        if rgba.len() == (w as usize) * (h as usize) * 4 {
                            if first_item.filters.is_empty() {
                                runner.gpu_accum_upload_rgba(&rgba, w, h)?;
                            } else {
                                runner.gpu_accum_begin(w, h, base_color_rgba)?;
                                runner.gpu_accum_upload_filtered_rgba(
                                    &rgba,
                                    w,
                                    h,
                                    &first_item.filters,
                                    false,
                                    first_item.style.blend_mode,
                                    first_item.opacity.clamp(0.0, 1.0),
                                )?;
                            }
                            base_color_rgba = [0, 0, 0, 0];
                            gpu_accum_active = true;
                            skipped_base_video_idx = Some(first_idx);
                        }
                    }
                }
            }
        }
    }

    if gpu_accum_active && skipped_base_video_idx.is_none() {
        runner.gpu_accum_begin(w, h, base_color_rgba)?;
        base_color_rgba = [0, 0, 0, 0];
    }

    let mut scene = vello::Scene::new();
    let mut scene_has_content = false;

    if bg_hex.is_none() && skipped_base_video_idx.is_none() {
        if let Some(ref bg) = plan.background {
            let mut ga = GpuAccumState {
                active: &mut gpu_accum_active,
                base_color_rgba: &mut base_color_rgba,
                scene_has_content: &mut scene_has_content,
            };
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
                asset_lookup,
                &mut frames,
                custom_renderer,
                text_renderer,
                Some(&mut ga),
            )?;
        }
    }

    for (idx, item) in plan.items.iter().enumerate() {
        if skipped_base_video_idx == Some(idx) {
            continue;
        }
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
                if !gpu_accum_active {
                    runner.gpu_accum_begin(w, h, base_color_rgba)?;
                    base_color_rgba = [0, 0, 0, 0];
                    gpu_accum_active = true;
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
                    if !gpu_accum_active {
                        runner.gpu_accum_begin(w, h, base_color_rgba)?;
                        base_color_rgba = [0, 0, 0, 0];
                        gpu_accum_active = true;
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
                let inputs = frames
                    .as_deref_mut()
                    .and_then(|fp| fp.sample_transition_inputs(*target_a, *target_b, plan.time, w, h));
                if let Some((in_a, in_b)) = inputs {
                    if !gpu_accum_active {
                        runner.gpu_accum_begin(w, h, base_color_rgba)?;
                        base_color_rgba = [0, 0, 0, 0];
                        gpu_accum_active = true;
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
                    match (in_a, in_b) {
                        (TransitionInput::RawRgba(buf_a), TransitionInput::RawRgba(buf_b)) => {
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
                        (in_a, in_b) => {
                            // Render klip A & B 100% GPU-resident langsung ke `src_a_buf` & `aux_buf`
                            // di VRAM (0 readback CPU, 0 re-upload PCIe).
                            runner.gpu_accum_save_for_transition(w, h)?;
                            for (is_a, side) in [(true, in_a), (false, in_b)] {
                                match side {
                                    TransitionInput::RawRgba(buf) => {
                                        runner.gpu_transition_upload_slot_rgba(is_a, &buf, w, h)?;
                                    }
                                    TransitionInput::Plan(sub_plan) => {
                                        match build_plan_scene(
                                            &sub_plan,
                                            dw,
                                            dh,
                                            w,
                                            h,
                                            None,
                                            elements,
                                            asset_paths,
                                            bundled_assets,
                                            frames.as_deref_mut(),
                                            custom_renderer,
                                            runner,
                                            text_renderer,
                                            false,
                                        )? {
                                            BuiltScene::GpuAccumulated { width, height } => {
                                                runner.gpu_transition_capture_accum_to_slot(
                                                    is_a, width, height,
                                                )?;
                                            }
                                            BuiltScene::Scene {
                                                scene: sub_scene,
                                                base_color_rgba: bc,
                                            } => {
                                                let base_color =
                                                    Color::from_rgba8(bc[0], bc[1], bc[2], bc[3]);
                                                runner.gpu_transition_render_scene_to_slot(
                                                    is_a,
                                                    &sub_scene,
                                                    w,
                                                    h,
                                                    base_color,
                                                )?;
                                            }
                                            BuiltScene::PreRenderedRgba(rgba) => {
                                                runner.gpu_transition_upload_slot_rgba(
                                                    is_a, &rgba, w, h,
                                                )?;
                                            }
                                        }
                                    }
                                }
                            }
                            runner.gpu_accum_restore_after_transition(w, h)?;
                            runner.gpu_accum_composite_transition_from_vram(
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
            }
            _ => {
                if !item.filters.is_empty() {
                    if !gpu_accum_active {
                        runner.gpu_accum_begin(w, h, base_color_rgba)?;
                        base_color_rgba = [0, 0, 0, 0];
                        gpu_accum_active = true;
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
                    // Jalur cepat direct-GPU untuk video penuh berfilter (0 Vello, 0 CPU readback)
                    let mut uploaded_direct = false;
                    if let Some((aid, fit, media_time)) =
                        plain_fullframe_video_params(item, dw, dh, true, false)
                    {
                        if let Some(fp) = frames.as_deref_mut() {
                            if let Some(rgba) =
                                fp.sample_video_frame_fit(aid, media_time, w, h, fit)
                            {
                                if rgba.len() == (w as usize) * (h as usize) * 4 {
                                    runner.gpu_accum_upload_filtered_rgba(
                                        &rgba,
                                        w,
                                        h,
                                        &item.filters,
                                        false,
                                        item.style.blend_mode,
                                        op,
                                    )?;
                                    uploaded_direct = true;
                                }
                            }
                        }
                    }
                    if !uploaded_direct {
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
                            asset_lookup,
                            &mut frames,
                            custom_renderer,
                            Some(runner),
                            text_renderer,
                            1.0,
                            None,
                        );
                        runner.gpu_accum_composite_vello_scene(
                            &sub_scene,
                            w,
                            h,
                            &item.filters,
                            item.style.blend_mode,
                            op,
                        )?;
                    }
                } else {
                    let is_comp = matches!(item.body, ResolvedNodeBody::ComponentRef { .. });
                    let mut ga = GpuAccumState {
                        active: &mut gpu_accum_active,
                        base_color_rgba: &mut base_color_rgba,
                        scene_has_content: &mut scene_has_content,
                    };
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
                        asset_lookup,
                        &mut frames,
                        custom_renderer,
                        Some(runner),
                        text_renderer,
                        op,
                        Some(&mut ga),
                    );
                    if !is_comp {
                        scene_has_content = true;
                    }
                }
            }
        }
    }

    if gpu_accum_active {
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

    // Lindungi `accum_buf` pada global `WgpuShaderRunner::shared()` agar thread paralel
    // (mis. thumbnail + live preview) tidak saling menimpa frame yang sedang dikomposit.
    static SHARED_FRAME_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _frame_guard = SHARED_FRAME_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());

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
    use crate::cache::LruCache;
    use rona_core::{Paint, TextAlign};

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

    #[test]
    fn plain_single_video_bypass_triggers_only_for_unmodified_full_frame() {
        struct StubFrames {
            rgba: Arc<Vec<u8>>,
        }
        impl FrameProvider for StubFrames {
            fn sample_video_frame(
                &mut self,
                _asset_id: Uuid,
                _media_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<Vec<u8>> {
                Some((*self.rgba).clone())
            }
            fn sample_video_frame_shared(
                &mut self,
                _asset_id: Uuid,
                _media_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<Arc<Vec<u8>>> {
                Some(Arc::clone(&self.rgba))
            }
        }

        let aid = Uuid::new_v4();
        let mut root = rona_core::Rona::new(
            rona_core::RonaKind::Project,
            "Bypass Test",
            rona_core::RonaBody::Empty,
        )
        .with_canvas(rona_core::CanvasSpec {
            width: 16,
            height: 16,
            fps: 30,
            background: None,
        });
        let clip = rona_core::Rona::new(
            rona_core::RonaKind::Clip,
            "Plain Video",
            rona_core::RonaBody::Video {
                asset_id: Some(aid),
                src: rona_core::Bindable::static_val("clip.mp4".to_string()),
                width: 16.0,
                height: 16.0,
                fit: MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        )
        .with_timing(rona_core::RonaTiming {
            start: 0.0,
            duration: Some(2.0),
            ..Default::default()
        });
        root.children.push(clip);

        let plan = evaluate_rona(&root, 0.5, &HashMap::new());
        let mut stub = StubFrames {
            rgba: Arc::new(vec![42u8; 16 * 16 * 4]),
        };
        let mut fp_opt: Option<&mut dyn FrameProvider> = Some(&mut stub);
        let hit = try_plain_single_video_bypass(&plan, 16, 16, 16, 16, Some("#000000"), &mut fp_opt);
        assert!(hit.is_some(), "Plain unmodified full-frame video should bypass Vello");
        assert_eq!(hit.unwrap()[0], 42);

        // Menambah filter harus mematikan bypass dan kembali ke jalur Vello/GPU normal
        root.children[0]
            .style
            .filters
            .push(FilterEffect::Blur { radius: 4.0 });
        let plan_fx = evaluate_rona(&root, 0.5, &HashMap::new());
        let mut fp_opt2: Option<&mut dyn FrameProvider> = Some(&mut stub);
        let hit_fx = try_plain_single_video_bypass(
            &plan_fx,
            16,
            16,
            16,
            16,
            Some("#000000"),
            &mut fp_opt2,
        );
        assert!(hit_fx.is_none(), "Filtered video must NOT bypass Vello/GPU filter graph");
    }

    #[test]
    fn gpu_zero_midframe_readbacks_for_filtered_video_blurred_bg_and_transition_plan() {
        use rona_core::{
            evaluate_rona, Bindable, CanvasBackground, CanvasSpec, FilterEffect, MediaFit, Rona,
            RonaBody, RonaKind, RonaStyle, TransitionKind,
        };

        struct StubProvider {
            rgba_a: Arc<Vec<u8>>,
            rgba_b: Arc<Vec<u8>>,
            plan_a: Option<RenderPlan>,
            plan_b: Option<RenderPlan>,
        }
        impl FrameProvider for StubProvider {
            fn sample_video_frame(
                &mut self,
                asset_id: Uuid,
                media_time: f64,
                width: u32,
                height: u32,
            ) -> Option<Vec<u8>> {
                self.sample_video_frame_shared(asset_id, media_time, width, height)
                    .map(|a| (*a).clone())
            }
            fn sample_video_frame_shared(
                &mut self,
                _asset_id: Uuid,
                _media_time: f64,
                width: u32,
                height: u32,
            ) -> Option<Arc<Vec<u8>>> {
                if (width as usize) * (height as usize) * 4 == self.rgba_a.len() {
                    Some(Arc::clone(&self.rgba_a))
                } else {
                    Some(Arc::new(vec![180u8; (width as usize) * (height as usize) * 4]))
                }
            }
            fn sample_transition_inputs(
                &mut self,
                _target_a: Option<Uuid>,
                _target_b: Option<Uuid>,
                _timeline_time: f64,
                _width: u32,
                _height: u32,
            ) -> Option<(TransitionInput, TransitionInput)> {
                let a = self
                    .plan_a
                    .clone()
                    .map(|p| TransitionInput::Plan(Box::new(p)))
                    .unwrap_or_else(|| TransitionInput::RawRgba(Arc::clone(&self.rgba_a)));
                let b = self
                    .plan_b
                    .clone()
                    .map(|p| TransitionInput::Plan(Box::new(p)))
                    .unwrap_or_else(|| TransitionInput::RawRgba(Arc::clone(&self.rgba_b)));
                Some((a, b))
            }
        }

        let w = 64u32;
        let h = 64u32;
        let mut rgba_a = vec![0u8; (w * h * 4) as usize];
        let mut rgba_b = vec![0u8; (w * h * 4) as usize];
        for px in rgba_a.chunks_exact_mut(4) {
            px.copy_from_slice(&[200, 60, 40, 255]);
        }
        for px in rgba_b.chunks_exact_mut(4) {
            px.copy_from_slice(&[40, 120, 220, 255]);
        }

        // 1. Filtered video clip (no can_inline_media_filters readback!)
        let aid = Uuid::new_v4();
        let mut vstyle = RonaStyle::default();
        vstyle.filters.push(FilterEffect::Brightness { delta: 0.1 });
        vstyle.filters.push(FilterEffect::Vignette {
            intensity: 0.4,
            radius: 0.7,
        });
        let vid_node = Rona::new(
            RonaKind::Clip,
            "FilteredVid",
            RonaBody::Video {
                asset_id: Some(aid),
                src: Bindable::static_val("a.mp4".to_string()),
                width: w as f32,
                height: h as f32,
                fit: MediaFit::Contain,
                in_point: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                reversed: false,
                loop_media: false,
                freeze_frame: None,
            },
        )
        .with_style(vstyle);
        let root_flt = Rona::new(RonaKind::Project, "FltTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: w,
                height: h,
                fps: 30,
                background: None,
            })
            .with_child(vid_node.clone());
        let plan_flt = evaluate_rona(&root_flt, 0.0, &HashMap::new());
        let mut fp = StubProvider {
            rgba_a: Arc::new(rgba_a),
            rgba_b: Arc::new(rgba_b),
            plan_a: Some(plan_flt.clone()),
            plan_b: Some(plan_flt.clone()),
        };
        let before = gpu::WgpuShaderRunner::thread_readback_count();
        let out_flt = render_plan_rgba_scaled_with_assets(
            &plan_flt,
            w,
            h,
            w,
            h,
            Some("#000000ff"),
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &[],
            Some(&mut fp),
        )
        .expect("Filtered video render failed");
        let delta_flt = gpu::WgpuShaderRunner::thread_readback_count() - before;
        assert_eq!(delta_flt, 1, "Filtered video must have 0 mid-frame readbacks, got {delta_flt}");
        let ci = ((h / 2) * w + (w / 2)) as usize * 4;
        assert!(out_flt[ci] > 100 && out_flt[ci + 3] == 255, "center px: {:?}", &out_flt[ci..ci + 4]);

        // 2. BlurredSource background (0 mid-frame readbacks!)
        let root_bg = Rona::new(RonaKind::Project, "BlurBgTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: w,
                height: h,
                fps: 30,
                background: Some(CanvasBackground::BlurredSource {
                    blur: 12.0,
                    opacity: 1.0,
                    tint: None,
                }),
            })
            .with_child(vid_node);
        let plan_bg = evaluate_rona(&root_bg, 0.0, &HashMap::new());
        let before = gpu::WgpuShaderRunner::thread_readback_count();
        let _out_bg = render_plan_rgba_scaled_with_assets(
            &plan_bg,
            w,
            h,
            w,
            h,
            None,
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &[],
            Some(&mut fp),
        )
        .expect("BlurredSource render failed");
        let delta_bg = gpu::WgpuShaderRunner::thread_readback_count() - before;
        assert_eq!(delta_bg, 1, "BlurredSource must have 0 mid-frame readbacks, got {delta_bg}");

        // 3. GPU-resident Transition with TransitionInput::Plan on both sides (0 mid-frame readbacks!)
        let tr_node = Rona::new(
            RonaKind::Clip,
            "Tr",
            RonaBody::Transition {
                kind: TransitionKind::Crossfade,
                duration: 1.0,
                easing: Default::default(),
                direction_deg: 0.0,
                target_a: None,
                target_b: None,
                custom_wgsl: None,
                uniforms: HashMap::new(),
            },
        );
        let root_tr = Rona::new(RonaKind::Project, "TrTest", RonaBody::Empty)
            .with_canvas(CanvasSpec {
                width: w,
                height: h,
                fps: 30,
                background: None,
            })
            .with_child(tr_node);
        let plan_tr = evaluate_rona(&root_tr, 0.25, &HashMap::new());
        let before = gpu::WgpuShaderRunner::thread_readback_count();
        let _out_tr = render_plan_rgba_scaled_with_assets(
            &plan_tr,
            w,
            h,
            w,
            h,
            Some("#000000ff"),
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &[],
            Some(&mut fp),
        )
        .expect("Transition Plan render failed");
        let delta_tr = gpu::WgpuShaderRunner::thread_readback_count() - before;
        assert_eq!(
            delta_tr, 1,
            "GPU-resident TransitionInput::Plan must have 0 mid-frame readbacks, got {delta_tr}"
        );
    }
}
