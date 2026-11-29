pub mod gpu;
pub mod svg;

pub use rona_text::{GpuGlyphRun, TextLayoutMetrics, TextLineMetrics, TextRenderer, TextStyleSpec};
pub use svg::{
    page_to_svg, render_items_to_svg, render_items_to_svg_with_fonts, render_plan_to_svg,
};

use rona_core::{
    evaluate_rona, evaluate_rona_with_duration, parse_hex_rgba, BlendMode, DropShadow, FillRule,
    FilterEffect, LineCap, LineJoin, MediaFit, Paint, RenderItem, RenderPlan, ResolvedNodeBody,
    Rona, RonaPackage, StrokeAlign, StrokeSpec, TextAlign, TextBackgroundMode, TransitionKind,
};
use std::collections::HashMap;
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

/// Mengukur dimensi eksak teks menggunakan `rona-text` (`cosmic-text`).
pub fn measure_text_layout(spec: &TextStyleSpec<'_>, custom_fonts: &[&[u8]]) -> TextLayoutMetrics {
    let Ok(mut tr) = TextRenderer::shared().lock() else {
        return TextLayoutMetrics::default();
    };
    for bytes in custom_fonts {
        tr.load_font_bytes(bytes);
    }
    tr.measure_text(spec)
}

/// Merasterisasi teks ke buffer RGBA8 menggunakan `rona-text` (`cosmic-text`).
pub fn render_text_rgba(
    spec: &TextStyleSpec<'_>,
    pad_x: f32,
    pad_y: f32,
    custom_fonts: &[&[u8]],
) -> Option<(u32, u32, Vec<u8>, TextLayoutMetrics)> {
    let mut tr = TextRenderer::shared().lock().ok()?;
    for bytes in custom_fonts {
        tr.load_font_bytes(bytes);
    }
    Some(tr.render_text_rgba(spec, pad_x, pad_y))
}

/// Membundel byte font sistem yang dipakai oleh node `Text`/`RichText` ke `pkg.assets` dan `pkg.root.fonts`
/// agar file `.rona` tetap portabel lintas-OS (Windows <-> Android).
pub fn bundle_used_fonts(pkg: &mut RonaPackage) {
    fn collect_families(node: &Rona, out: &mut Vec<String>) {
        match &node.body {
            rona_core::RonaBody::Text { font_family, .. } => {
                let fam = font_family.fallback().trim();
                if !fam.is_empty()
                    && !fam.eq_ignore_ascii_case("Default")
                    && !out.iter().any(|f| f == fam)
                {
                    out.push(fam.to_string());
                }
            }
            rona_core::RonaBody::RichText {
                font_family, spans, ..
            } => {
                let fam = font_family.trim();
                if !fam.is_empty()
                    && !fam.eq_ignore_ascii_case("Default")
                    && !out.iter().any(|f| f == fam)
                {
                    out.push(fam.to_string());
                }
                for sp in spans {
                    if let Some(sf) = &sp.font_family {
                        let s = sf.trim();
                        if !s.is_empty()
                            && !s.eq_ignore_ascii_case("Default")
                            && !out.iter().any(|f| f == s)
                        {
                            out.push(s.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
        for child in &node.children {
            collect_families(child, out);
        }
    }

    let mut families = Vec::new();
    collect_families(&pkg.root, &mut families);
    for fam in families {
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
        let rel_path = format!("fonts/{slug}.ttf");
        if pkg.assets.contains_key(&rel_path) {
            continue;
        }
        if let Some(bytes) = load_font_family_bytes(&fam, false, false) {
            pkg.assets.insert(rel_path.clone(), bytes);
            if let Some(existing) = pkg.root.fonts.iter_mut().find(|f| f.family == fam) {
                if existing.rel_path.is_empty() {
                    existing.rel_path = rel_path;
                }
            } else {
                pkg.root.fonts.push(rona_core::FontSpec {
                    family: fam,
                    rel_path,
                    weight: 400,
                    italic: false,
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
    mut frames: Option<&mut dyn FrameProvider>,
    custom_renderer: Option<&dyn CustomNodeRenderer>,
) -> Result<Vec<u8>, String> {
    let runner = gpu::WgpuShaderRunner::shared()
        .ok_or_else(|| "GPU renderer (wgpu + vello) tidak tersedia pada perangkat ini".to_string())?;

    if !custom_fonts.is_empty() {
        if let Ok(mut tr) = TextRenderer::shared().lock() {
            for bytes in custom_fonts {
                tr.load_font_bytes(bytes);
            }
        }
    }

    let dw = doc_w.max(1);
    let dh = doc_h.max(1);
    let w = out_w.max(1);
    let h = out_h.max(1);
    let sx_scale = w as f32 / dw as f32;
    let sy_scale = h as f32 / dh as f32;

    let mut base_color = bg_hex
        .and_then(parse_hex_rgba)
        .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
        .unwrap_or(Color::TRANSPARENT);

    let opaque_tr_idx = plan.items.iter().rposition(|it| {
        matches!(it.body, ResolvedNodeBody::Transition { .. })
            && it.opacity >= 0.996
            && it.style.blend_mode == BlendMode::Normal
            && it.filters.is_empty()
    });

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
                    .any(|mid| matches!(mid.body, ResolvedNodeBody::ShaderEffect { .. }))
            {
                continue;
            }
        }

        match &item.body {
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
                    let mut rgba = runner.render_vello_scene_rgba(&scene, w, h, base_color, &[])?;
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
                    runner.run_compute_rgba_with_uniforms(
                        &mut rgba,
                        w,
                        h,
                        src,
                        plan.time as f32,
                        *mix * op,
                        &extra,
                    )?;
                    scene.reset();
                    base_color = Color::TRANSPARENT;
                    draw_rgba_image_into_scene(&mut scene, rgba, w, h, Affine::IDENTITY, 1.0);
                    scene_has_content = true;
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
                        let tr_buf = runner.run_transition_rgba(
                            &buf_a,
                            &buf_b,
                            w,
                            h,
                            *kind,
                            *progress,
                            *direction_deg,
                            custom_wgsl.as_deref(),
                        )?;
                        let tr_buf = if !item.filters.is_empty() {
                            let mut b = tr_buf;
                            runner.run_filters_rgba(&mut b, w, h, &item.filters)?;
                            b
                        } else {
                            tr_buf
                        };
                        if op >= 0.996 && item.style.blend_mode == BlendMode::Normal {
                            let has_following_active = plan.items[idx + 1..]
                                .iter()
                                .any(|next| next.opacity > 0.004 && !matches!(next.body, ResolvedNodeBody::Empty));
                            if !has_following_active {
                                return Ok(tr_buf);
                            }
                            scene.reset();
                            base_color = Color::TRANSPARENT;
                            draw_rgba_image_into_scene(&mut scene, tr_buf, w, h, Affine::IDENTITY, 1.0);
                        } else {
                            let clip = Rect::new(0.0, 0.0, w as f64, h as f64);
                            let blend = map_blend_mode(item.style.blend_mode);
                            scene.push_layer(Fill::NonZero, blend, op, Affine::IDENTITY, &clip);
                            draw_rgba_image_into_scene(&mut scene, tr_buf, w, h, Affine::IDENTITY, 1.0);
                            scene.pop_layer();
                        }
                        scene_has_content = true;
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
                        1.0,
                    );
                    let item_rgba = runner.render_vello_scene_rgba(
                        &sub_scene,
                        w,
                        h,
                        Color::TRANSPARENT,
                        &item.filters,
                    )?;
                    if item.style.blend_mode != BlendMode::Normal {
                        let clip = Rect::new(0.0, 0.0, w as f64, h as f64);
                        scene.push_layer(
                            Fill::NonZero,
                            map_blend_mode(item.style.blend_mode),
                            1.0,
                            Affine::IDENTITY,
                            &clip,
                        );
                        draw_rgba_image_into_scene(&mut scene, item_rgba, w, h, Affine::IDENTITY, op);
                        scene.pop_layer();
                    } else {
                        draw_rgba_image_into_scene(&mut scene, item_rgba, w, h, Affine::IDENTITY, op);
                    }
                    scene_has_content = true;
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
                        op,
                    );
                    scene_has_content = true;
                }
            }
        }
    }

    let _ = scene_has_content;
    runner.render_vello_scene_rgba(&scene, w, h, base_color, &[])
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
        &path,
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
            None,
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
                w as f64,
                h as f64,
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
                )?;
            } else if let Some(hex) = tint.as_deref() {
                draw_paint_fill(
                    scene,
                    &Paint::Solid(hex.to_string()),
                    Fill::NonZero,
                    Affine::IDENTITY,
                    &full_rect,
                    w as f64,
                    h as f64,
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
        blend_mode: BlendMode::Normal,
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
            1.0,
        );
        let rgba = runner.render_vello_scene_rgba(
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
            w as f64,
            h as f64,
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
    opacity: f32,
) {
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.004 {
        return;
    }

    if !item.masks.is_empty() {
        let active_masks = &item.masks;
        let full_clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
        scene.push_layer(Fill::NonZero, Mix::Normal, op, Affine::IDENTITY, &full_clip);
        let mut unmasked = item.clone();
        unmasked.masks.clear();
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
            1.0,
        );
        scene.push_layer(
            Fill::NonZero,
            vello::peniko::BlendMode::new(Mix::Normal, vello::peniko::Compose::DestIn),
            1.0,
            Affine::IDENTITY,
            &full_clip,
        );

        let first_is_sub = active_masks[0].kind == rona_core::MaskKind::InvertedAlpha
            || active_masks[0].mode == rona_core::MaskCombineMode::Subtract;
        if first_is_sub {
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::WHITE,
                None,
                &full_clip,
            );
        }

        for (idx, resolved_mask) in active_masks.iter().enumerate() {
            let is_sub = resolved_mask.kind == rona_core::MaskKind::InvertedAlpha
                || resolved_mask.mode == rona_core::MaskCombineMode::Subtract;
            let compose_opt = if is_sub {
                Some(vello::peniko::Compose::DestOut)
            } else if idx > 0 && resolved_mask.mode == rona_core::MaskCombineMode::Intersect {
                Some(vello::peniko::Compose::DestIn)
            } else {
                None
            };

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

            if scaled_feather > 0.5 {
                if let ResolvedNodeBody::Rect {
                    width: rw,
                    height: rh,
                    corner_radius,
                    ..
                } = &resolved_mask.item.body
                {
                    // Zero-readback: gambar feathered rect mask langsung di Vello
                    let mask_tr = if let Some(ptr) = parent_tr {
                        ptr * build_item_affine(&resolved_mask.item, 0.0, 0.0, 1.0, 1.0)
                    } else {
                        build_item_affine(
                            &resolved_mask.item,
                            out_w as f64 * 0.5,
                            out_h as f64 * 0.5,
                            sx_scale as f64,
                            sy_scale as f64,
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
                        resolved_mask.item.opacity,
                    );
                    if let Ok(blurred_mask) = r.render_vello_scene_rgba(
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
                    resolved_mask.item.opacity,
                );
            }

            if compose_opt.is_some() {
                scene.pop_layer();
            }
        }
        scene.pop_layer();
        scene.pop_layer();
        return;
    }

    let tr = if let Some(ptr) = parent_tr {
        ptr * build_item_affine(item, 0.0, 0.0, 1.0, 1.0)
    } else {
        let cx = out_w as f64 * 0.5;
        let cy = out_h as f64 * 0.5;
        build_item_affine(item, cx, cy, sx_scale as f64, sy_scale as f64)
    };

    let needs_layer = item.style.blend_mode != BlendMode::Normal || op < 0.996;
    if needs_layer {
        let clip = Rect::new(0.0, 0.0, out_w as f64, out_h as f64);
        scene.push_layer(
            Fill::NonZero,
            map_blend_mode(item.style.blend_mode),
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
                                 bw: f64,
                                 bh: f64,
                                 body_fill: Option<&Paint>,
                                 body_stroke: Option<&StrokeSpec>| {
        if is_cropped {
            let clip_rect = Rect::new(
                -bw * 0.5 + bw * cl,
                -bh * 0.5 + bh * ct,
                -bw * 0.5 + bw * cr,
                -bh * 0.5 + bh * cb,
            );
            scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
        }
        draw_drop_shadows_for_shape(scene, shape, tr, &item.style.drop_shadows, sx_scale);
        for st in body_stroke.into_iter().chain(item.style.strokes.iter()) {
            if st.align == StrokeAlign::Outside && st.width > 0.001 {
                draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bw, bh, 1.0);
            }
        }
        if let Some(p) = body_fill {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bw, bh, 1.0);
        }
        for p in &item.style.fills {
            draw_paint_fill(scene, p, fill_rule, tr, shape, bw, bh, 1.0);
        }
        draw_inner_shadows_for_shape(scene, shape, tr, &item.style.inner_shadows, bw, bh);
        for st in body_stroke.into_iter().chain(item.style.strokes.iter()) {
            if st.width <= 0.001 {
                continue;
            }
            match st.align {
                StrokeAlign::Outside => {}
                StrokeAlign::Center => draw_stroke(scene, st, tr, shape, bw, bh, 1.0),
                StrokeAlign::Inside => {
                    scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, shape);
                    draw_stroke_with_width(scene, st, st.width * 2.0, tr, shape, bw, bh, 1.0);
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
            let shape = build_rounded_rect_path(bw, bh, *corner_radius);
            draw_shape_with_style(scene, &shape, Fill::NonZero, bw, bh, fill.as_ref(), stroke.as_ref());
        }
        ResolvedNodeBody::Circle {
            radius,
            fill,
            stroke,
        } => {
            let r = (*radius).max(0.0) as f64;
            let circle = kurbo::Circle::new(Point::ZERO, r).to_path(0.1);
            draw_shape_with_style(scene, &circle, Fill::NonZero, r * 2.0, r * 2.0, fill.as_ref(), stroke.as_ref());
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
            draw_shape_with_style(scene, &ellipse, Fill::NonZero, erx * 2.0, ery * 2.0, fill.as_ref(), stroke.as_ref());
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
            let d = (*radius as f64) * 2.0;
            draw_shape_with_style(scene, &path, Fill::NonZero, d, d, fill.as_ref(), stroke.as_ref());
        }
        ResolvedNodeBody::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        } => {
            let line = kurbo::Line::new((*x1 as f64, *y1 as f64), (*x2 as f64, *y2 as f64)).to_path(0.1);
            let bw = (x2 - x1).abs().max(1.0) as f64;
            let bh = (y2 - y1).abs().max(1.0) as f64;
            draw_shape_with_style(scene, &line, Fill::NonZero, bw, bh, None, Some(stroke));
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
                draw_drop_shadows_for_shape(scene, &path, tr, &item.style.drop_shadows, sx_scale);
                if let Some(p) = fill.as_ref() {
                    draw_paint_fill(scene, p, vello_rule, tr, &path, bw, bh, 1.0);
                }
                for p in &item.style.fills {
                    draw_paint_fill(scene, p, vello_rule, tr, &path, bw, bh, 1.0);
                }
                if let Some(st) = stroke.as_ref() {
                    let is_trimmed = *trim_start > 0.001
                        || *trim_end < 0.999
                        || trim_offset.abs() > 0.001;
                    if is_trimmed {
                        let s = trim_start.clamp(0.0, 1.0) as f64;
                        let e = trim_end.clamp(s as f32, 1.0) as f64;
                        let span = e - s;
                        if span > 1e-4 {
                            let total_len = path.perimeter(0.1).max(1e-3);
                            let dash_len = span * total_len;
                            let gap_len = total_len;
                            let dash_off = ((s + (*trim_offset as f64)) * total_len).rem_euclid(total_len);
                            let mut vstroke = map_stroke_spec(st);
                            vstroke.dash_pattern = vec![dash_len, gap_len].into();
                            vstroke.dash_offset = dash_off;
                            draw_paint_stroke(scene, &st.paint, &vstroke, tr, &path, bw, bh, 1.0);
                        }
                    } else {
                        draw_stroke(scene, st, tr, &path, bw, bh, 1.0);
                    }
                }
                for st in &item.style.strokes {
                    draw_stroke(scene, st, tr, &path, bw, bh, 1.0);
                }
                if is_cropped {
                    scene.pop_layer();
                }
            }
        }
        ResolvedNodeBody::Text {
            text,
            visible_chars,
            font_family,
            font_size,
            font_weight,
            italic,
            underline,
            strikethrough,
            letter_spacing,
            line_height,
            align,
            vertical_align,
            wrap_width,
            ellipsis,
            fill,
            stroke,
            background,
            shadow,
        } => {
            draw_text_node_into_scene(
                scene,
                tr,
                item,
                text,
                *visible_chars,
                font_family,
                *font_size,
                *font_weight,
                *italic,
                *underline,
                *strikethrough,
                *letter_spacing,
                *line_height,
                *align,
                *vertical_align,
                *wrap_width,
                *ellipsis,
                fill,
                stroke.as_ref(),
                background.as_ref(),
                shadow.as_ref(),
            );
        }
        ResolvedNodeBody::RichText {
            spans,
            font_family,
            font_size,
            letter_spacing,
            line_height,
            align,
            vertical_align,
            wrap_width,
        } => {
            draw_richtext_node_into_scene(
                scene,
                tr,
                item,
                spans,
                font_family,
                *font_size,
                *letter_spacing,
                *line_height,
                *align,
                *vertical_align,
                *wrap_width,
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
                draw_drop_shadows_for_shape(scene, &clip_shape, tr, &item.style.drop_shadows, sx_scale);
                scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                let img_tr = tr
                    * Affine::translate((-lbw * 0.5, -lbh * 0.5))
                    * Affine::scale_non_uniform(lbw / base_w as f64, lbh / base_h as f64);
                if !item.filters.is_empty() && can_inline_media_filters(item) {
                    if let Some(r) = runner {
                        let mut filtered = (*resized).clone();
                        let _ = r.run_filters_rgba(&mut filtered, base_w, base_h, &item.filters);
                        draw_rgba_image_into_scene(scene, filtered, base_w, base_h, img_tr, 1.0);
                    } else {
                        draw_rgba_arc_into_scene(scene, Arc::clone(&resized), base_w, base_h, img_tr, 1.0);
                    }
                } else {
                    draw_rgba_arc_into_scene(scene, Arc::clone(&resized), base_w, base_h, img_tr, 1.0);
                }
                draw_inner_shadows_for_shape(scene, &clip_shape, tr, &item.style.inner_shadows, lbw, lbh);
                scene.pop_layer();
                for st in &item.style.strokes {
                    if st.width > 0.001 {
                        draw_stroke(scene, st, tr, &clip_shape, lbw, lbh, 1.0);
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
                    draw_drop_shadows_for_shape(scene, &clip_shape, tr, &item.style.drop_shadows, sx_scale);
                    if is_cropped || has_cr {
                        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_shape);
                    }
                    let vid_tr = tr
                        * Affine::translate((-lbw * 0.5, -lbh * 0.5))
                        * Affine::scale_non_uniform(lbw / base_w as f64, lbh / base_h as f64);
                    if !item.filters.is_empty() && can_inline_media_filters(item) {
                        if let Some(r) = runner {
                            let mut filtered = (*vbuf_arc).clone();
                            let _ = r.run_filters_rgba(&mut filtered, base_w, base_h, &item.filters);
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
                    draw_inner_shadows_for_shape(scene, &clip_shape, tr, &item.style.inner_shadows, lbw, lbh);
                    if is_cropped || has_cr {
                        scene.pop_layer();
                    }
                    for st in &item.style.strokes {
                        if st.width > 0.001 {
                            draw_stroke(scene, st, tr, &clip_shape, lbw, lbh, 1.0);
                        }
                    }
                }
            }
        }
        ResolvedNodeBody::ComponentRef {
            target_id,
            package_rel_path,
            param_overrides,
        } => {
            let loaded_pkg = if let Some(el) = elements.iter().find(|e| e.manifest.id == *target_id) {
                Some(std::borrow::Cow::Borrowed(el))
            } else if let Some(rel) = package_rel_path {
                let p = std::path::Path::new(rel);
                load_rona_cached(p).map(|arc| std::borrow::Cow::Owned((*arc).clone()))
            } else {
                None
            };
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
                    param_overrides,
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
                if all_paths {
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
                                let cl = sub_item.transform.clip_left.clamp(0.0, 1.0) as f64;
                                let cr = sub_item.transform.clip_right.clamp(cl as f32, 1.0) as f64;
                                let ct = sub_item.transform.clip_top.clamp(0.0, 1.0) as f64;
                                let cb = sub_item.transform.clip_bottom.clamp(ct as f32, 1.0) as f64;
                                if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
                                    continue;
                                }
                                let sub_tr = comp_tr
                                    * Affine::translate((cw * 0.5, ch * 0.5))
                                    * Affine::rotate((sub_item.rotation_deg as f64).to_radians())
                                    * Affine::translate((sub_item.world_x as f64, sub_item.world_y as f64))
                                    * Affine::scale_non_uniform(sub_item.scale_x as f64, sub_item.scale_y as f64)
                                    * Affine::translate((-cw * 0.5, -ch * 0.5));
                                let sub_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
                                if sub_cropped || sop < 0.996 {
                                    let clip_rect = Rect::new(cl * cw, ct * ch, cr * cw, cb * ch);
                                    scene.push_layer(Fill::NonZero, Mix::Normal, sop, sub_tr, &clip_rect);
                                }
                                let vello_rule = match fill_rule {
                                    FillRule::EvenOdd => Fill::EvenOdd,
                                    FillRule::NonZero => Fill::NonZero,
                                };
                                if let Some(p) = fill.as_ref() {
                                    draw_paint_fill(scene, p, vello_rule, sub_tr, &path, cw, ch, 1.0);
                                }
                                if let Some(st) = stroke.as_ref() {
                                    draw_stroke(scene, st, sub_tr, &path, cw, ch, 1.0);
                                }
                                if sub_cropped || sop < 0.996 {
                                    scene.pop_layer();
                                }
                            }
                        }
                    }
                } else {
                    let sub_center_tr = comp_tr * Affine::translate((cw * 0.5, ch * 0.5));
                    for sub_item in &sub_plan.items {
                        let sop = (op * sub_item.opacity).clamp(0.0, 1.0);
                        if sop <= 0.004 || matches!(sub_item.body, ResolvedNodeBody::Empty) {
                            continue;
                        }
                        draw_item_into_scene(
                            scene,
                            sub_item,
                            el.manifest.canvas.width.max(1),
                            el.manifest.canvas.height.max(1),
                            out_w,
                            out_h,
                            1.0,
                            1.0,
                            Some(sub_center_tr),
                            elements,
                            asset_paths,
                            bundled_assets,
                            frames,
                            custom_renderer,
                            runner,
                            sop,
                        );
                    }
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
                FilterEffect::Blur { .. } | FilterEffect::MotionBlur { .. }
            )
        })
}

fn item_local_bounds_size(item: &RenderItem) -> (f64, f64) {
    match &item.body {
        ResolvedNodeBody::Rect { width, height, .. }
        | ResolvedNodeBody::Image { width, height, .. }
        | ResolvedNodeBody::Video { width, height, .. } => (*width as f64, *height as f64),
        ResolvedNodeBody::Circle { radius, .. } => (*radius as f64 * 2.0, *radius as f64 * 2.0),
        ResolvedNodeBody::Ellipse { rx, ry, .. } => (*rx as f64 * 2.0, *ry as f64 * 2.0),
        ResolvedNodeBody::Polygon { radius, .. } => (*radius as f64 * 2.0, *radius as f64 * 2.0),
        ResolvedNodeBody::Path { d, .. } => parse_svg_path_cached(d)
            .map(|p| {
                let bb = p.bounding_box();
                (bb.width(), bb.height())
            })
            .unwrap_or((0.0, 0.0)),
        _ => (0.0, 0.0),
    }
}

fn build_item_affine(item: &RenderItem, cx: f64, cy: f64, sx_scale: f64, sy_scale: f64) -> Affine {
    let lx = cx + (item.world_x as f64) * sx_scale;
    let ly = cy + (item.world_y as f64) * sy_scale;
    let rot = (item.rotation_deg as f64).to_radians();
    let mut tr = Affine::translate((lx, ly)) * Affine::rotate(rot);
    if item.skew_x.abs() > 0.01 || item.skew_y.abs() > 0.01 {
        let kx = (item.skew_x as f64).to_radians().tan();
        let ky = (item.skew_y as f64).to_radians().tan();
        tr = tr * Affine::new([1.0, ky, kx, 1.0, 0.0, 0.0]);
    }
    tr = tr * Affine::scale_non_uniform((item.scale_x as f64) * sx_scale, (item.scale_y as f64) * sy_scale);
    if (item.anchor_x - 0.5).abs() > 0.01 || (item.anchor_y - 0.5).abs() > 0.01 {
        let (bw, bh) = item_local_bounds_size(item);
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
    sx_scale: f32,
) {
    let _ = sx_scale;
    for sh in shadows {
        if let Some([r, g, b, a]) = parse_hex_rgba(&sh.color) {
            let sh_tr = tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
            if sh.blur > 0.5 {
                let bb = shape.bounding_box();
                let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.8).round() as u8);
                scene.draw_blurred_rounded_rect(sh_tr, bb, color, 0.0, sh.blur as f64);
            } else {
                let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.8).round() as u8);
                scene.fill(Fill::NonZero, sh_tr, color, None, shape);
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
            let color = Color::from_rgba8(r, g, b, ((a as f32) * 0.75).round() as u8);
            let sh_tr = tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
            scene.fill(Fill::EvenOdd, sh_tr, color, None, &ring);
        }
    }
    scene.pop_layer();
}

fn paint_to_peniko_gradient(paint: &Paint, bw: f64, bh: f64, alpha_mul: f32) -> Option<Gradient> {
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
            let sx = (start[0] as f64 - 0.5) * bw;
            let sy = (start[1] as f64 - 0.5) * bh;
            let ex = (end[0] as f64 - 0.5) * bw;
            let ey = (end[1] as f64 - 0.5) * bh;
            let mut grad = Gradient::new_linear((sx, sy), (ex, ey)).with_extend(Extend::Pad);
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::RadialGradient {
            center,
            radius,
            stops,
            ..
        } => {
            let cx = (center[0] as f64 - 0.5) * bw;
            let cy = (center[1] as f64 - 0.5) * bh;
            let r = (bw.max(bh) * 0.5 * (*radius as f64)).max(1.0) as f32;
            let mut grad = Gradient::new_radial((cx, cy), r).with_extend(Extend::Pad);
            push_stops(&mut grad, stops);
            Some(grad)
        }
        Paint::ConicGradient {
            center,
            start_angle_deg,
            stops,
        } => {
            let cx = (center[0] as f64 - 0.5) * bw;
            let cy = (center[1] as f64 - 0.5) * bh;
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
    bw: f64,
    bh: f64,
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
            if let Some(grad) = paint_to_peniko_gradient(paint, bw, bh, alpha_mul) {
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
    bw: f64,
    bh: f64,
    alpha_mul: f32,
) {
    if width_override <= 0.001 {
        return;
    }
    let vstroke = map_stroke_spec_with_width(st, width_override);
    draw_paint_stroke(scene, &st.paint, &vstroke, tr, shape, bw, bh, alpha_mul);
}

fn draw_stroke(
    scene: &mut vello::Scene,
    st: &StrokeSpec,
    tr: Affine,
    shape: &impl Shape,
    bw: f64,
    bh: f64,
    alpha_mul: f32,
) {
    if st.width <= 0.001 {
        return;
    }
    let vstroke = map_stroke_spec(st);
    draw_paint_stroke(scene, &st.paint, &vstroke, tr, shape, bw, bh, alpha_mul);
}

fn draw_paint_stroke(
    scene: &mut vello::Scene,
    paint: &Paint,
    vstroke: &Stroke,
    tr: Affine,
    shape: &impl Shape,
    bw: f64,
    bh: f64,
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
            if let Some(grad) = paint_to_peniko_gradient(paint, bw, bh, alpha_mul) {
                scene.stroke(vstroke, tr, &grad, None, shape);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_node_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    text: &str,
    visible_chars: usize,
    font_family: &str,
    font_size: f32,
    font_weight: u16,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    letter_spacing: f32,
    line_height: f32,
    align: TextAlign,
    vertical_align: rona_core::VerticalAlign,
    wrap_width: Option<f32>,
    ellipsis: bool,
    fill: &Paint,
    stroke: Option<&StrokeSpec>,
    background: Option<&rona_core::TextBackground>,
    shadow: Option<&DropShadow>,
) {
    let mut shown: String = text.chars().take(visible_chars).collect();
    if ellipsis {
        if let Some(max_w) = wrap_width.filter(|w| *w > font_size) {
            let max_chars = ((max_w / (font_size * 0.56)).floor() as usize).max(4);
            if shown.chars().count() > max_chars {
                shown = format!(
                    "{}...",
                    shown.chars().take(max_chars.saturating_sub(3)).collect::<String>()
                );
            }
        }
    }
    if shown.is_empty() {
        return;
    }

    let fam = if font_family.trim().is_empty() {
        "sans-serif"
    } else {
        font_family
    };

    let (metrics, runs) = if let Ok(mut tr_lock) = TextRenderer::shared().lock() {
        tr_lock.shape_for_gpu_with_spacing(
            &TextStyleSpec {
                text: &shown,
                font_family: fam,
                font_size,
                line_height,
                font_weight,
                italic,
                align,
                wrap_width,
                color_rgba: [255, 255, 255, 255],
            },
            letter_spacing,
        )
    } else {
        return;
    };

    let mw = metrics.width.max(1.0) as f64;
    let mh = metrics.height.max(font_size) as f64;
    let layout_w = wrap_width.map(|w| w.max(1.0) as f64).unwrap_or(mw);
    let x_off = match align {
        TextAlign::Left | TextAlign::Justify => 0.0,
        TextAlign::Center => -layout_w * 0.5,
        TextAlign::Right => -layout_w,
    };
    let y_off = match vertical_align {
        rona_core::VerticalAlign::Top => 0.0,
        rona_core::VerticalAlign::Middle => -mh * 0.5,
        rona_core::VerticalAlign::Bottom => -mh,
    };
    let text_tr = tr * Affine::translate((x_off, y_off));
    let cl = item.transform.clip_left.clamp(0.0, 1.0) as f64;
    let cr = item.transform.clip_right.clamp(cl as f32, 1.0) as f64;
    let ct = item.transform.clip_top.clamp(0.0, 1.0) as f64;
    let cb = item.transform.clip_bottom.clamp(ct as f32, 1.0) as f64;
    let text_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    if text_cropped {
        if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
            return;
        }
        let pad = 24.0;
        let clip_rect = Rect::new(
            -pad + (layout_w + pad * 2.0) * cl,
            -pad + (mh + pad * 2.0) * ct,
            -pad + (layout_w + pad * 2.0) * cr,
            -pad + (mh + pad * 2.0) * cb,
        );
        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, text_tr, &clip_rect);
    }

    if let Some(bg) = background {
        let rx = bg.corner_radius.max(0.0) as f64;
        let px = bg.padding_x as f64;
        let py = bg.padding_y as f64;
        match bg.mode {
            TextBackgroundMode::Box => {
                let bx0 = match align {
                    TextAlign::Left | TextAlign::Justify => 0.0,
                    TextAlign::Center => (layout_w - mw) * 0.5,
                    TextAlign::Right => layout_w - mw,
                };
                let rect = Rect::new(bx0 - px, -py, bx0 + mw + px, mh + py);
                let shape = RoundedRect::from_rect(rect, rx);
                draw_paint_fill(scene, &bg.paint, Fill::NonZero, text_tr, &shape, rect.width(), rect.height(), 1.0);
            }
            TextBackgroundMode::PerLine => {
                let line_h = (font_size * line_height.max(0.8)) as f64;
                for (li, lm) in metrics.lines.iter().enumerate() {
                    let lw = lm.width.max(1.0) as f64;
                    let lx = match align {
                        TextAlign::Left | TextAlign::Justify => 0.0,
                        TextAlign::Center => (layout_w - lw) * 0.5,
                        TextAlign::Right => layout_w - lw,
                    };
                    let ly = li as f64 * line_h;
                    let rect = Rect::new(lx - px, ly - py * 0.5, lx + lw + px, ly + line_h + py * 0.5);
                    let shape = RoundedRect::from_rect(rect, rx);
                    draw_paint_fill(scene, &bg.paint, Fill::NonZero, text_tr, &shape, rect.width(), rect.height(), 1.0);
                }
            }
        }
    }

    for sh in shadow.into_iter().chain(item.style.drop_shadows.iter()) {
        if let Some([r, g, b, a]) = parse_hex_rgba(&sh.color) {
            let sh_color = Color::from_rgba8(r, g, b, ((a as f32) * 0.65).round() as u8);
            let sh_tr = text_tr * Affine::translate((sh.offset_x as f64, sh.offset_y as f64));
            draw_gpu_glyph_runs(scene, &runs, sh_tr, sh_color);
        }
    }

    if let Some(st) = stroke {
        if st.width > 0.001 && st.align == StrokeAlign::Outside {
            let vstroke = map_stroke_spec_with_width(st, st.width * 2.0);
            draw_gpu_glyph_runs_paint(scene, &runs, text_tr, &st.paint, mw, mh, Some(&vstroke));
        }
    }
    draw_gpu_glyph_runs_paint(scene, &runs, text_tr, fill, mw, mh, None);
    if let Some(st) = stroke {
        if st.width > 0.001 && st.align != StrokeAlign::Outside {
            let w = if st.align == StrokeAlign::Inside {
                st.width * 0.65
            } else {
                st.width
            };
            let vstroke = map_stroke_spec_with_width(st, w);
            draw_gpu_glyph_runs_paint(scene, &runs, text_tr, &st.paint, mw, mh, Some(&vstroke));
        }
    }

    if underline || strikethrough {
        let deco_color = match fill {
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
        let line_h = (font_size * line_height.max(0.8)) as f64;
        let thick = (font_size as f64 * 0.07).max(1.5);
        for (li, lm) in metrics.lines.iter().enumerate() {
            let lw = lm.width.max(1.0) as f64;
            let lx0 = match align {
                TextAlign::Left | TextAlign::Justify => 0.0,
                TextAlign::Center => (layout_w - lw) * 0.5,
                TextAlign::Right => layout_w - lw,
            };
            let base_y = li as f64 * line_h + font_size as f64 * 0.92;
            if underline {
                let u_rect = Rect::new(lx0, base_y + thick, lx0 + lw, base_y + thick * 2.0);
                scene.fill(Fill::NonZero, text_tr, deco_color, None, &u_rect);
            }
            if strikethrough {
                let sy = base_y - font_size as f64 * 0.32;
                let s_rect = Rect::new(lx0, sy, lx0 + lw, sy + thick);
                scene.fill(Fill::NonZero, text_tr, deco_color, None, &s_rect);
            }
        }
    }
    if text_cropped {
        scene.pop_layer();
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_richtext_node_into_scene(
    scene: &mut vello::Scene,
    tr: Affine,
    item: &RenderItem,
    spans: &[rona_core::TextSpan],
    font_family: &str,
    font_size: f32,
    letter_spacing: f32,
    line_height: f32,
    align: TextAlign,
    vertical_align: rona_core::VerticalAlign,
    wrap_width: Option<f32>,
) {
    let base_fam = if font_family.trim().is_empty() {
        "sans-serif"
    } else {
        font_family
    };
    let line_h = (font_size * line_height.max(0.8)) as f64;
    let mut shaped_spans: Vec<(TextLayoutMetrics, Vec<GpuGlyphRun>, &rona_core::TextSpan, f32)> = Vec::new();
    let mut total_w = 0.0_f64;
    if let Ok(mut tr_lock) = TextRenderer::shared().lock() {
        for span in spans {
            let txt = span.text.fallback();
            if txt.is_empty() {
                continue;
            }
            let s_fam = span.font_family.as_deref().unwrap_or(base_fam);
            let s_size = span.font_size.unwrap_or(font_size);
            let s_wt = span.font_weight.unwrap_or(400);
            let (m, runs) = tr_lock.shape_for_gpu_with_spacing(
                &TextStyleSpec {
                    text: txt,
                    font_family: s_fam,
                    font_size: s_size,
                    line_height,
                    font_weight: s_wt,
                    italic: span.italic,
                    align: TextAlign::Left,
                    wrap_width,
                    color_rgba: [255, 255, 255, 255],
                },
                letter_spacing,
            );
            total_w += m.width as f64;
            shaped_spans.push((m, runs, span, s_size));
        }
    }
    let x0 = match align {
        TextAlign::Left | TextAlign::Justify => 0.0,
        TextAlign::Center => -total_w * 0.5,
        TextAlign::Right => -total_w,
    };
    let y0 = match vertical_align {
        rona_core::VerticalAlign::Top => 0.0,
        rona_core::VerticalAlign::Middle => -line_h * 0.5,
        rona_core::VerticalAlign::Bottom => -line_h,
    };
    let cl = item.transform.clip_left.clamp(0.0, 1.0) as f64;
    let cr = item.transform.clip_right.clamp(cl as f32, 1.0) as f64;
    let ct = item.transform.clip_top.clamp(0.0, 1.0) as f64;
    let cb = item.transform.clip_bottom.clamp(ct as f32, 1.0) as f64;
    let text_cropped = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;
    if text_cropped {
        if cr - cl <= 1e-4 || cb - ct <= 1e-4 {
            return;
        }
        let pad = 24.0;
        let clip_w = total_w.max(1.0);
        let clip_rect = Rect::new(
            x0 - pad + (clip_w + pad * 2.0) * cl,
            y0 - pad + (line_h + pad * 2.0) * ct,
            x0 - pad + (clip_w + pad * 2.0) * cr,
            y0 - pad + (line_h + pad * 2.0) * cb,
        );
        scene.push_layer(Fill::NonZero, Mix::Normal, 1.0, tr, &clip_rect);
    }

    let mut cursor_x = x0;
    for (m, runs, span, s_size) in shaped_spans {
        let span_tr = tr * Affine::translate((cursor_x, y0));
        let sw = m.width.max(1.0) as f64;
        let sh = m.height.max(s_size) as f64;
        if let Some(hl_hex) = span.highlight.as_deref() {
            if let Some([r, g, b, a]) = parse_hex_rgba(hl_hex) {
                let hl_rect = Rect::new(-2.0, 0.0, sw + 2.0, sh);
                scene.fill(Fill::NonZero, span_tr, Color::from_rgba8(r, g, b, a), None, &hl_rect);
            }
        }
        let default_paint = Paint::Solid("#FFFFFFFF".to_string());
        let paint = span.fill.as_ref().map(|f| f.fallback()).unwrap_or(&default_paint);
        draw_gpu_glyph_runs_paint(scene, &runs, span_tr, paint, sw, sh, None);
        if let Some(st) = span.stroke.as_ref() {
            if st.width > 0.001 {
                let vstroke = map_stroke_spec(st);
                draw_gpu_glyph_runs_paint(scene, &runs, span_tr, &st.paint, sw, sh, Some(&vstroke));
            }
        }
        if span.underline || span.strikethrough {
            let deco_color = match paint {
                Paint::Solid(hex) => parse_hex_rgba(hex)
                    .map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
                    .unwrap_or(Color::WHITE),
                _ => Color::WHITE,
            };
            let thick = (s_size as f64 * 0.07).max(1.5);
            let base_y = s_size as f64 * 0.92;
            if span.underline {
                let u_rect = Rect::new(0.0, base_y + thick, sw, base_y + thick * 2.0);
                scene.fill(Fill::NonZero, span_tr, deco_color, None, &u_rect);
            }
            if span.strikethrough {
                let sy = base_y - s_size as f64 * 0.32;
                let s_rect = Rect::new(0.0, sy, sw, sy + thick);
                scene.fill(Fill::NonZero, span_tr, deco_color, None, &s_rect);
            }
        }
        cursor_x += m.width as f64;
    }

    if text_cropped {
        scene.pop_layer();
    }
}

fn cached_font_blob(font_bytes: &Arc<Vec<u8>>) -> Blob<u8> {
    static BLOB_CACHE: OnceLock<Mutex<HashMap<usize, Blob<u8>>>> = OnceLock::new();
    let cache = BLOB_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = Arc::as_ptr(font_bytes) as usize;
    if let Ok(mut map) = cache.lock() {
        return map
            .entry(key)
            .or_insert_with(|| Blob::new(font_bytes.clone()))
            .clone();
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
    bw: f64,
    bh: f64,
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
            if let Some(grad) = paint_to_peniko_gradient(paint, bw, bh, 1.0) {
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

fn parse_svg_path_cached(d: &str) -> Option<BezPath> {
    use std::hash::{Hash, Hasher};
    static CACHE: OnceLock<Mutex<HashMap<u64, BezPath>>> = OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    d.hash(&mut h);
    let key = h.finish();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(p) = guard.get(&key) {
            return Some(p.clone());
        }
    }
    let parsed = BezPath::from_svg(d).ok()?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 512 {
            guard.clear();
        }
        guard.insert(key, parsed.clone());
    }
    Some(parsed)
}

fn load_rona_cached(path: &std::path::Path) -> Option<Arc<RonaPackage>> {
    use std::time::SystemTime;
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (Option<SystemTime>, Arc<RonaPackage>)>>> =
        OnceLock::new();
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some((cached_mtime, pkg)) = guard.get(path) {
            if *cached_mtime == mtime {
                return Some(Arc::clone(pkg));
            }
        }
    }
    if !path.exists() {
        return None;
    }
    let pkg = Arc::new(rona_core::load_rona(path).ok()?);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 128 {
            guard.clear();
        }
        guard.insert(path.to_path_buf(), (mtime, Arc::clone(&pkg)));
    }
    Some(pkg)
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
        data: Blob::new(rgba),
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
    draw_rgba_arc_into_scene(scene, Arc::new(rgba), width, height, tr, alpha);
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
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    path.hash(&mut hasher);
    let key = hasher.finish();

    static IMG_CACHE: OnceLock<Mutex<LruCache<Arc<image::DynamicImage>>>> = OnceLock::new();
    let cache = IMG_CACHE.get_or_init(|| Mutex::new(LruCache::new(32, 128 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return Some(hit);
        }
    }
    let img = image::open(path).ok()?;
    let bytes = (img.width() as usize) * (img.height() as usize) * 4;
    let arc = Arc::new(img);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, bytes, arc.clone());
    }
    Some(arc)
}

fn load_image_from_bytes_cached(asset_id: Uuid, raw: &[u8]) -> Option<Arc<image::DynamicImage>> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    raw.len().hash(&mut hasher);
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
    tw.hash(&mut hasher);
    th.hash(&mut hasher);
    fit_tag.hash(&mut hasher);
    ((fx * 1000.0).round() as i32).hash(&mut hasher);
    ((fy * 1000.0).round() as i32).hash(&mut hasher);
    let key = hasher.finish();

    static RESIZED_CACHE: OnceLock<Mutex<LruCache<Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = RESIZED_CACHE.get_or_init(|| Mutex::new(LruCache::new(32, 96 * 1024 * 1024)));
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return hit;
        }
    }

    let sw = img.width().max(1);
    let sh = img.height().max(1);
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
    let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];
    for y in 0..rh {
        let dy = y as i32 + oy;
        if dy < 0 || dy >= th as i32 {
            continue;
        }
        for x in 0..rw {
            let dx = x as i32 + ox;
            if dx < 0 || dx >= tw as i32 {
                continue;
            }
            let p = resized.get_pixel(x, y);
            let idx = ((dy as u32 * tw + dx as u32) * 4) as usize;
            out[idx..idx + 4].copy_from_slice(&p.0);
        }
    }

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
            blend_mode: BlendMode::Normal,
            filters: Vec::new(),
            transform: rona_core::EvalTransform::default(),
            style: rona_core::RonaStyle::default(),
            masks: Vec::new(),
            body: ResolvedNodeBody::Text {
                text: "HELLO GPU".to_string(),
                visible_chars: 9,
                font_family: "Segoe UI".to_string(),
                font_size: 64.0,
                font_weight: 700,
                italic: false,
                underline: false,
                strikethrough: false,
                letter_spacing: 0.0,
                line_height: 1.2,
                align: TextAlign::Center,
                vertical_align: rona_core::VerticalAlign::Middle,
                wrap_width: None,
                ellipsis: false,
                fill: Paint::Solid("#FFFFFFFF".to_string()),
                stroke: None,
                background: None,
                shadow: None,
            },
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
            blend_mode: BlendMode::Normal,
            filters: Vec::new(),
            transform: rona_core::EvalTransform::default(),
            style: rona_core::RonaStyle::default(),
            masks: Vec::new(),
            body: ResolvedNodeBody::Text {
                text: "HELLO PREVIEW".to_string(),
                visible_chars: 13,
                font_family: "Default".to_string(),
                font_size: 48.0,
                font_weight: 700,
                italic: false,
                underline: false,
                strikethrough: false,
                letter_spacing: 0.0,
                line_height: 1.2,
                align: TextAlign::Center,
                vertical_align: rona_core::VerticalAlign::Middle,
                wrap_width: None,
                ellipsis: false,
                fill: Paint::Solid("#FFFFFFFF".to_string()),
                stroke: None,
                background: None,
                shadow: None,
            },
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
