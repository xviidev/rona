pub mod gpu;
pub mod svg;

pub use rona_text::{TextLayoutMetrics, TextLineMetrics, TextRenderer, TextStyleSpec};
pub use svg::{
    page_to_svg, render_items_to_svg, render_items_to_svg_with_fonts, render_plan_to_svg,
};

use rona_core::{
    evaluate_rona, evaluate_rona_with_duration, parse_hex_rgba, BlendMode, FilterEffect, MediaFit,
    RenderItem, RenderPlan, ResolvedNodeBody, Rona, RonaPackage, TransitionKind,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use uuid::Uuid;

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
    ) -> Option<std::sync::Arc<Vec<u8>>> {
        self.sample_video_frame(asset_id, media_time, width, height)
            .map(std::sync::Arc::new)
    }

    /// Varian dengan `MediaFit` eksplisit untuk `Video` (`Contain` / `Cover` / `Fill`).
    fn sample_video_frame_fit(
        &mut self,
        asset_id: Uuid,
        media_time: f64,
        width: u32,
        height: u32,
        _fit: MediaFit,
    ) -> Option<std::sync::Arc<Vec<u8>>> {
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
    ) -> Option<(std::sync::Arc<Vec<u8>>, std::sync::Arc<Vec<u8>>)> {
        self.sample_transition_pair(target_a, target_b, timeline_time, width, height)
            .map(|(a, b)| (std::sync::Arc::new(a), std::sync::Arc::new(b)))
    }
}

fn shared_system_fontdb() -> &'static resvg::usvg::fontdb::Database {
    static FONTDB: OnceLock<resvg::usvg::fontdb::Database> = OnceLock::new();
    FONTDB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        #[cfg(target_os = "android")]
        for dir in ["/system/fonts", "/product/fonts", "/data/fonts"] {
            let p = std::path::Path::new(dir);
            if p.is_dir() {
                db.load_fonts_dir(p);
            }
        }
        db
    })
}

fn get_or_build_font_db(
    custom_fonts: &[&[u8]],
) -> (u64, std::sync::Arc<resvg::usvg::fontdb::Database>) {
    use std::hash::{Hash, Hasher};
    use std::sync::{Arc, Mutex};

    let sys = shared_system_fontdb();
    if custom_fonts.is_empty() {
        static SYS_ARC: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
        let arc = SYS_ARC.get_or_init(|| Arc::new(sys.clone()));
        return (0, Arc::clone(arc));
    }

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    custom_fonts.len().hash(&mut hasher);
    for bytes in custom_fonts {
        bytes.len().hash(&mut hasher);
        bytes.hash(&mut hasher);
    }
    let key = hasher.finish();

    static CUSTOM_FONTDB_CACHE: OnceLock<Mutex<Vec<(u64, Arc<resvg::usvg::fontdb::Database>)>>> =
        OnceLock::new();
    let cache = CUSTOM_FONTDB_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(guard) = cache.lock() {
        if let Some((_, db)) = guard.iter().find(|(k, _)| *k == key) {
            return (key, Arc::clone(db));
        }
    }

    let mut db = sys.clone();
    for bytes in custom_fonts {
        db.load_font_data((*bytes).to_vec());
    }
    let arc = Arc::new(db);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 8 {
            guard.remove(0);
        }
        guard.push((key, Arc::clone(&arc)));
    }
    (key, arc)
}

/// Memuat indeks font sistem (`fontdb` + `rona-text` `FontSystem`) di background thread.
pub fn warmup_fonts() {
    std::thread::spawn(|| {
        let _ = shared_system_fontdb();
        let _ = TextRenderer::shared();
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
/// agar file `.rnf` tetap portabel lintas-OS (Windows ↔ Android).
pub fn bundle_used_fonts(pkg: &mut RonaPackage) {
    fn collect_families(node: &Rona, out: &mut Vec<String>) {
        match &node.body {
            rona_core::RonaBody::Text { font_family, .. } => {
                let fam = font_family.fallback().trim();
                if !fam.is_empty() && !fam.eq_ignore_ascii_case("Default") {
                    if !out.iter().any(|f| f == fam) {
                        out.push(fam.to_string());
                    }
                }
            }
            rona_core::RonaBody::RichText { font_family, spans, .. } => {
                let fam = font_family.trim();
                if !fam.is_empty() && !fam.eq_ignore_ascii_case("Default") && !out.iter().any(|f| f == fam) {
                    out.push(fam.to_string());
                }
                for sp in spans {
                    if let Some(sf) = &sp.font_family {
                        let s = sf.trim();
                        if !s.is_empty() && !s.eq_ignore_ascii_case("Default") && !out.iter().any(|f| f == s) {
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
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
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
        let db = shared_system_fontdb();
        let mut set = std::collections::BTreeMap::<String, String>::new();
        for face in db.faces() {
            if let Some((fam, _)) = face.families.first() {
                if !fam.trim().is_empty() && !fam.starts_with('.') {
                    set.entry(fam.to_ascii_lowercase())
                        .or_insert_with(|| fam.clone());
                }
            }
        }
        set.into_values().collect()
    })
}

/// Mengambil byte file font dari `fontdb` untuk `family` tertentu (lintas Windows/Android).
pub fn load_font_family_bytes(family: &str, bold: bool, italic: bool) -> Option<Vec<u8>> {
    use resvg::usvg::fontdb::{Family, Query, Style, Weight};

    let db = shared_system_fontdb();
    let query_weight = if bold { Weight::BOLD } else { Weight::NORMAL };
    let query_style = if italic { Style::Italic } else { Style::Normal };
    let id = db
        .query(&Query {
            families: &[Family::Name(family)],
            weight: query_weight,
            style: query_style,
            ..Default::default()
        })
        .or_else(|| {
            db.query(&Query {
                families: &[Family::Name(family)],
                weight: Weight::NORMAL,
                style: Style::Normal,
                ..Default::default()
            })
        })?;
    db.with_face_data(id, |data, _| data.to_vec())
}

/// Mengevaluasi pohon `Rona` pada `time` lewat `evaluate_rona` dan merender ke buffer RGBA8.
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

/// Mengevaluasi pohon `Rona` dan merender dokumen `(doc_w, doc_h)` ke buffer RGBA8 berukuran `(out_w, out_h)`.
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

/// Merender `RenderPlan` hasil `evaluate_rona` menjadi buffer piksel RGBA8 (unpremultiplied).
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

/// Merender `RenderPlan` dokumen `(doc_w, doc_h)` ke buffer piksel RGBA8 berukuran `(out_w, out_h)`.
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

/// Merender `RenderPlan` lengkap dengan `FrameProvider` untuk `ResolvedNodeBody::Video` dan `WgpuShaderRunner` untuk `ShaderEffect`.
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

/// Merender `RenderPlan` lengkap dengan `FrameProvider`, `asset_paths`, dan `bundled_assets` (aset tertanam `.rnf`).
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
    mut frames: Option<&mut dyn FrameProvider>,
) -> Result<Vec<u8>, String> {
    let dw = doc_w.max(1);
    let dh = doc_h.max(1);
    let w = out_w.max(1);
    let h = out_h.max(1);
    let sx_scale = w as f32 / dw as f32;
    let sy_scale = h as f32 / dh as f32;
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    let (font_key, font_db) = get_or_build_font_db(custom_fonts);

    let has_non_svg = plan.items.iter().any(|item| {
        item.opacity > 0.004
            && matches!(
                item.body,
                ResolvedNodeBody::Image { .. }
                    | ResolvedNodeBody::Video { .. }
                    | ResolvedNodeBody::ShaderEffect { .. }
                    | ResolvedNodeBody::Transition { .. }
                    | ResolvedNodeBody::ComponentRef { .. }
                    | ResolvedNodeBody::Text { .. }
                    | ResolvedNodeBody::RichText { .. }
                    | ResolvedNodeBody::Rect { .. }
                    | ResolvedNodeBody::Circle { .. }
                    | ResolvedNodeBody::Ellipse { .. }
                    | ResolvedNodeBody::Polygon { .. }
            )
    });
    if !has_non_svg && bg_hex.is_none() {
        let active_items: Vec<RenderItem> = plan
            .items
            .iter()
            .filter(|i| i.opacity > 0.004 && !matches!(i.body, ResolvedNodeBody::Empty))
            .cloned()
            .collect();
        if active_items.is_empty() {
            return Ok(vec![0u8; (w as usize) * (h as usize) * 4]);
        }
        let arc_buf = rasterize_svg_batch(
            dw,
            dh,
            w,
            h,
            sx_scale,
            sy_scale,
            &active_items,
            elements,
            font_key,
            font_db.as_ref(),
        )?;
        return Ok((*arc_buf).clone());
    }

    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    if let Some(bg) = bg_hex.and_then(parse_hex_rgba) {
        if bg == [0, 0, 0, 0] {
            // already zeroed
        } else if bg[0] == bg[1] && bg[1] == bg[2] && bg[2] == bg[3] {
            rgba.fill(bg[0]);
        } else {
            for px in rgba.chunks_exact_mut(4) {
                px.copy_from_slice(&bg);
            }
        }
    }

    let opaque_tr_idx = plan.items.iter().rposition(|it| {
        matches!(it.body, ResolvedNodeBody::Transition { .. })
            && it.opacity >= 0.996
            && it.style.blend_mode == BlendMode::Normal
            && it.filters.is_empty()
    });
    let mut svg_batch: Vec<RenderItem> = Vec::new();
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
        let is_uncropped = item.transform.clip_left <= 0.001
            && item.transform.clip_right >= 0.999
            && item.transform.clip_top <= 0.001
            && item.transform.clip_bottom >= 0.999;
        let is_cached_vector = item.filters.is_empty()
            && item.style.blend_mode == BlendMode::Normal
            && item.style.drop_shadows.is_empty()
            && is_uncropped
            && item.skew_x.abs() <= 0.01
            && item.skew_y.abs() <= 0.01
            && matches!(
                item.body,
                ResolvedNodeBody::Text { .. }
                    | ResolvedNodeBody::RichText { .. }
                    | ResolvedNodeBody::Rect { .. }
                    | ResolvedNodeBody::Circle { .. }
                    | ResolvedNodeBody::Ellipse { .. }
                    | ResolvedNodeBody::Polygon { .. }
            );
        let has_cpu_filters = item.filters.iter().any(|f| {
            !matches!(
                f,
                FilterEffect::Blur { .. } | FilterEffect::Glow { .. }
            )
        });
        let is_raster_or_fx = is_cached_vector
            || has_cpu_filters
            || matches!(
                item.body,
                ResolvedNodeBody::Image { .. }
                    | ResolvedNodeBody::Video { .. }
                    | ResolvedNodeBody::ShaderEffect { .. }
                    | ResolvedNodeBody::Transition { .. }
                    | ResolvedNodeBody::ComponentRef { .. }
            );
        if !is_raster_or_fx {
            svg_batch.push(item.clone());
            continue;
        }
        if !svg_batch.is_empty() {
            flush_svg_batch(
                &mut rgba,
                dw,
                dh,
                w,
                h,
                sx_scale,
                sy_scale,
                &svg_batch,
                elements,
                font_key,
                font_db.as_ref(),
            )?;
            svg_batch.clear();
        }
        match &item.body {
            _ if is_cached_vector => {
                composite_svg_item_cached(
                    &mut rgba,
                    w,
                    h,
                    cx,
                    cy,
                    sx_scale,
                    sy_scale,
                    item,
                    elements,
                    custom_fonts,
                    font_key,
                    font_db.as_ref(),
                )?;
            }
            ResolvedNodeBody::ComponentRef { target_id, .. } => {
                if let Some(el) = elements.iter().find(|e| e.manifest.id == *target_id) {
                    composite_component_ref_fast(
                        &mut rgba,
                        dw as f32,
                        dh as f32,
                        w,
                        h,
                        sx_scale,
                        sy_scale,
                        item,
                        el,
                        elements,
                        font_key,
                        font_db.as_ref(),
                    );
                }
            }
            ResolvedNodeBody::Image {
                asset_id,
                src,
                width: bw,
                height: bh,
                fit,
                corner_radius,
                ..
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
                    let tw = (bw * item.scale_x.abs() * sx_scale).round() as u32;
                    let th = (bh * item.scale_y.abs() * sy_scale).round() as u32;
                    if tw > 0 && th > 0 {
                        let rad = corner_radius[0] * sx_scale.min(sy_scale);
                        composite_drop_shadows_for_rect(
                            &mut rgba, w, h, cx, cy, sx_scale, sy_scale, tw, th, rad, item,
                        );
                        let resized = fit_resize_rgba_cached(cache_id, &img, base_w, base_h, *fit);
                        if item.filters.is_empty() {
                            composite_rgba_item_scaled(
                                &mut rgba, w, h, cx, cy, sx_scale, sy_scale, &resized, base_w,
                                base_h, tw, th, rad, item,
                            );
                        } else {
                            let mut img_buf = (*resized).clone();
                            apply_filters_rgba(&mut img_buf, base_w, base_h, &item.filters);
                            composite_rgba_item_scaled(
                                &mut rgba, w, h, cx, cy, sx_scale, sy_scale, &img_buf, base_w,
                                base_h, tw, th, rad, item,
                            );
                        }
                    }
                }
            }
            ResolvedNodeBody::Video {
                asset_id: Some(aid),
                width: bw,
                height: bh,
                fit,
                media_time,
                ..
            } => {
                if let Some(fp) = frames.as_deref_mut() {
                    let base_w = (bw * sx_scale).round().max(1.0) as u32;
                    let base_h = (bh * sy_scale).round().max(1.0) as u32;
                    let tw = (bw * item.scale_x.abs() * sx_scale).round() as u32;
                    let th = (bh * item.scale_y.abs() * sy_scale).round() as u32;
                    if tw > 0 && th > 0 {
                        composite_drop_shadows_for_rect(
                            &mut rgba, w, h, cx, cy, sx_scale, sy_scale, tw, th, 0.0, item,
                        );
                        if let Some(vbuf_arc) =
                            fp.sample_video_frame_fit(*aid, *media_time, base_w, base_h, *fit)
                        {
                            if item.filters.is_empty() {
                                composite_rgba_item_scaled(
                                    &mut rgba, w, h, cx, cy, sx_scale, sy_scale, &vbuf_arc, base_w,
                                    base_h, tw, th, 0.0, item,
                                );
                            } else {
                                let mut vbuf = (*vbuf_arc).clone();
                                apply_filters_rgba(&mut vbuf, base_w, base_h, &item.filters);
                                composite_rgba_item_scaled(
                                    &mut rgba, w, h, cx, cy, sx_scale, sy_scale, &vbuf, base_w,
                                    base_h, tw, th, 0.0, item,
                                );
                            }
                        }
                    }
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
                        let mut tr_buf = apply_transition_rgba(
                            &buf_a,
                            &buf_b,
                            w,
                            h,
                            *kind,
                            *progress,
                            *direction_deg,
                        );
                        if *kind == TransitionKind::CustomWgsl {
                            if let (Some(src), Some(runner)) =
                                (custom_wgsl.as_deref(), gpu::WgpuShaderRunner::shared())
                            {
                                let _ = runner.run_compute_rgba(
                                    &mut tr_buf,
                                    w,
                                    h,
                                    src,
                                    plan.time as f32,
                                    *progress,
                                );
                            }
                        }
                        let n = rgba.len().min(tr_buf.len());
                        if item.blend_mode == BlendMode::Normal {
                            let op_u32 = (op * 256.0).round() as u32;
                            if op_u32 >= 255 {
                                rgba[..n].copy_from_slice(&tr_buf[..n]);
                            } else {
                                let inv = 256 - op_u32;
                                for (dst, src) in rgba[..n]
                                    .chunks_exact_mut(4)
                                    .zip(tr_buf[..n].chunks_exact(4))
                                {
                                    dst[0] = ((src[0] as u32 * op_u32 + dst[0] as u32 * inv) >> 8) as u8;
                                    dst[1] = ((src[1] as u32 * op_u32 + dst[1] as u32 * inv) >> 8) as u8;
                                    dst[2] = ((src[2] as u32 * op_u32 + dst[2] as u32 * inv) >> 8) as u8;
                                    dst[3] = 255;
                                }
                            }
                        } else {
                            for (dst, src) in rgba[..n].chunks_exact_mut(4).zip(tr_buf[..n].chunks_exact(4)) {
                                let sa = (src[3] as f32 / 255.0) * op;
                                if sa > 0.004 {
                                    blend_rgba_pixel(dst, [src[0], src[1], src[2]], sa, item.blend_mode);
                                }
                            }
                        }
                    }
                }
            }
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
                let mut ran_gpu = false;
                if let (Some(src), Some(runner)) = (wgsl_src.as_deref(), gpu::WgpuShaderRunner::shared()) {
                    let mut extra = [0.0_f32; 16];
                    let mut keys: Vec<&String> = uniforms.keys().collect();
                    keys.sort();
                    let mut idx = 0usize;
                    for k in keys {
                        if idx >= 16 {
                            break;
                        }
                        match uniforms.get(k) {
                            Some(rona_core::ShaderUniform::Float(v)) => {
                                extra[idx] = *v;
                                idx += 1;
                            }
                            Some(rona_core::ShaderUniform::Vec2(v)) if idx + 2 <= 16 => {
                                extra[idx] = v[0];
                                extra[idx + 1] = v[1];
                                idx += 2;
                            }
                            Some(rona_core::ShaderUniform::Vec3(v)) if idx + 3 <= 16 => {
                                extra[idx..idx + 3].copy_from_slice(v);
                                idx += 3;
                            }
                            Some(rona_core::ShaderUniform::Vec4(v)) if idx + 4 <= 16 => {
                                extra[idx..idx + 4].copy_from_slice(v);
                                idx += 4;
                            }
                            Some(rona_core::ShaderUniform::Color(hex)) if idx + 4 <= 16 => {
                                if let Some([r, g, b, a]) = parse_hex_rgba(hex) {
                                    extra[idx] = r as f32 / 255.0;
                                    extra[idx + 1] = g as f32 / 255.0;
                                    extra[idx + 2] = b as f32 / 255.0;
                                    extra[idx + 3] = a as f32 / 255.0;
                                    idx += 4;
                                }
                            }
                            _ => {}
                        }
                    }
                    if runner
                        .run_compute_rgba_with_uniforms(
                            &mut rgba,
                            w,
                            h,
                            src,
                            plan.time as f32,
                            *mix * op,
                            &extra,
                        )
                        .is_ok()
                    {
                        ran_gpu = true;
                    }
                }
                if !ran_gpu {
                    if let Some(rona_core::ShaderUniform::Color(hex)) = uniforms.get("color") {
                        if let Some([tr, tg, tb, _]) = parse_hex_rgba(hex) {
                            let m = mix.clamp(0.0, 1.0) * op;
                            for px in rgba.chunks_exact_mut(4) {
                                px[0] = (px[0] as f32 * (1.0 - m) + tr as f32 * m).round() as u8;
                                px[1] = (px[1] as f32 * (1.0 - m) + tg as f32 * m).round() as u8;
                                px[2] = (px[2] as f32 * (1.0 - m) + tb as f32 * m).round() as u8;
                            }
                        }
                    }
                }
            }
            _ if has_cpu_filters => {
                let mut item_buf = vec![0u8; (w as usize) * (h as usize) * 4];
                let mut single = item.clone();
                single.filters.retain(|f| {
                    matches!(f, FilterEffect::Blur { .. } | FilterEffect::Glow { .. })
                });
                let _ = flush_svg_batch(
                    &mut item_buf,
                    dw,
                    dh,
                    w,
                    h,
                    sx_scale,
                    sy_scale,
                    &[single],
                    elements,
                    font_key,
                    font_db.as_ref(),
                );
                let cpu_filters: Vec<FilterEffect> = item
                    .filters
                    .iter()
                    .filter(|f| !matches!(f, FilterEffect::Blur { .. } | FilterEffect::Glow { .. }))
                    .cloned()
                    .collect();
                apply_filters_rgba(&mut item_buf, w, h, &cpu_filters);
                for (dst, src) in rgba.chunks_exact_mut(4).zip(item_buf.chunks_exact(4)) {
                    let sa = src[3] as f32 / 255.0;
                    if sa > 0.004 {
                        if item.blend_mode == BlendMode::Normal {
                            let a = src[3] as u32;
                            let inv = 255 - a;
                            dst[0] = ((src[0] as u32 * a + dst[0] as u32 * inv) / 255) as u8;
                            dst[1] = ((src[1] as u32 * a + dst[1] as u32 * inv) / 255) as u8;
                            dst[2] = ((src[2] as u32 * a + dst[2] as u32 * inv) / 255) as u8;
                            dst[3] = (a + (dst[3] as u32 * inv) / 255).min(255) as u8;
                        } else {
                            blend_rgba_pixel(dst, [src[0], src[1], src[2]], sa, item.blend_mode);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !svg_batch.is_empty() {
        flush_svg_batch(
            &mut rgba,
            dw,
            dh,
            w,
            h,
            sx_scale,
            sy_scale,
            &svg_batch,
            elements,
            font_key,
            font_db.as_ref(),
        )?;
    }

    Ok(rgba)
}

/// Menyimpan buffer straight-RGBA8 ke file PNG.
pub fn save_rgba_png(path: &std::path::Path, rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    image::save_buffer(path, rgba, w, h, image::ColorType::Rgba8)
        .map_err(|e| format!("Gagal menyimpan PNG: {e}"))
}

/// Merasterisasi satu SVG path (`d`) sebagai buffer straight-RGBA putih (`px_w x px_h`) untuk preview GPU cepat.
pub fn rasterize_svg_path_rgba(
    d: &str,
    vb_w: f32,
    vb_h: f32,
    px_w: u32,
    px_h: u32,
) -> Option<Vec<u8>> {
    use resvg::usvg::TreeParsing;
    let w = px_w.max(1);
    let h = px_h.max(1);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {:.2} {:.2}\"><path fill=\"#ffffff\" d=\"{}\"/></svg>",
        w, h, vb_w.max(1.0), vb_h.max(1.0), d
    );
    let utree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let rtree = resvg::Tree::from_usvg(&utree);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    rtree.render(resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    Some(rgba)
}

#[derive(Clone)]
struct SurfaceBuffer {
    width: u32,
    height: u32,
    rgba: std::sync::Arc<Vec<u8>>,
}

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

fn shared_surface_cache() -> &'static std::sync::Mutex<LruCache<SurfaceBuffer>> {
    static SURFACE_CACHE: OnceLock<std::sync::Mutex<LruCache<SurfaceBuffer>>> = OnceLock::new();
    SURFACE_CACHE.get_or_init(|| std::sync::Mutex::new(LruCache::new(128, 128 * 1024 * 1024)))
}

fn shared_batch_cache() -> &'static std::sync::Mutex<LruCache<SurfaceBuffer>> {
    static BATCH_CACHE: OnceLock<std::sync::Mutex<LruCache<SurfaceBuffer>>> = OnceLock::new();
    BATCH_CACHE.get_or_init(|| std::sync::Mutex::new(LruCache::new(16, 64 * 1024 * 1024)))
}

fn fit_resize_rgba_cached(
    asset_id: Uuid,
    img: &image::DynamicImage,
    tw: u32,
    th: u32,
    fit: MediaFit,
) -> std::sync::Arc<Vec<u8>> {
    use std::hash::{Hash, Hasher};
    use std::sync::{Arc, Mutex};

    let fit_tag: u8 = match fit {
        MediaFit::Contain => 0,
        MediaFit::Cover => 1,
        MediaFit::Fill => 2,
        MediaFit::None => 3,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    tw.hash(&mut hasher);
    th.hash(&mut hasher);
    fit_tag.hash(&mut hasher);
    let key = hasher.finish();

    static RESIZED_CACHE: OnceLock<Mutex<LruCache<Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = RESIZED_CACHE.get_or_init(|| Mutex::new(LruCache::new(32, 96 * 1024 * 1024)));
    if let Ok(mut g) = cache.lock() {
        if let Some(hit) = g.get(key) {
            return hit;
        }
    }
    let buf = Arc::new(fit_resize_rgba(img, tw, th, fit).into_raw());
    if let Ok(mut g) = cache.lock() {
        let bytes = buf.len();
        g.insert(key, bytes, Arc::clone(&buf));
    }
    buf
}

fn rasterize_svg_to_surface(
    svg: &str,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    font_db: &resvg::usvg::fontdb::Database,
) -> Result<SurfaceBuffer, String> {
    use resvg::usvg::{TreeParsing, TreeTextToPath};

    let mut utree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default())
        .map_err(|e| format!("Gagal parsing SVG Rona: {e}"))?;
    if svg.contains("<text") {
        utree.convert_text(font_db);
    }

    let rtree = resvg::Tree::from_usvg(&utree);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(out_w, out_h)
        .ok_or_else(|| "Gagal alokasi buffer surface".to_string())?;
    rtree.render(
        resvg::tiny_skia::Transform::from_scale(sx_scale, sy_scale),
        &mut pixmap.as_mut(),
    );

    let mut straight = pixmap.take();
    for px in straight.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    Ok(SurfaceBuffer {
        width: out_w,
        height: out_h,
        rgba: std::sync::Arc::new(straight),
    })
}

#[allow(clippy::too_many_arguments)]
fn rasterize_svg_batch(
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    sx_scale: f32,
    sy_scale: f32,
    items: &[RenderItem],
    elements: &[RonaPackage],
    font_key: u64,
    font_db: &resvg::usvg::fontdb::Database,
) -> Result<std::sync::Arc<Vec<u8>>, String> {
    use std::hash::{Hash, Hasher};

    let svg = render_items_to_svg(dw, dh, None, items, elements);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    0u8.hash(&mut hasher);
    svg.hash(&mut hasher);
    w.hash(&mut hasher);
    h.hash(&mut hasher);
    font_key.hash(&mut hasher);
    let cache_key = hasher.finish();

    let cache = shared_batch_cache();
    if let Ok(mut guard) = cache.lock() {
        if let Some(hit) = guard.get(cache_key) {
            return Ok(hit.rgba);
        }
    }

    let surface = rasterize_svg_to_surface(&svg, w, h, sx_scale, sy_scale, font_db)?;
    let rgba = std::sync::Arc::clone(&surface.rgba);
    if let Ok(mut guard) = cache.lock() {
        let bytes = surface.rgba.len();
        guard.insert(cache_key, bytes, surface);
    }
    Ok(rgba)
}

fn load_image_from_bytes_cached(
    asset_id: Uuid,
    bytes: &[u8],
) -> Option<std::sync::Arc<image::DynamicImage>> {
    use std::hash::{Hash, Hasher};
    use std::sync::{Arc, Mutex};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    1u8.hash(&mut hasher);
    asset_id.hash(&mut hasher);
    bytes.len().hash(&mut hasher);
    let key = hasher.finish();

    static MEM_IMAGE_CACHE: OnceLock<Mutex<LruCache<Arc<image::DynamicImage>>>> = OnceLock::new();
    let cache = MEM_IMAGE_CACHE.get_or_init(|| Mutex::new(LruCache::new(16, 64 * 1024 * 1024)));
    if let Ok(mut g) = cache.lock() {
        if let Some(img) = g.get(key) {
            return Some(img);
        }
    }
    let decoded = Arc::new(image::load_from_memory(bytes).ok()?);
    let img_bytes = decoded.width() as usize * decoded.height() as usize * 4;
    if let Ok(mut g) = cache.lock() {
        g.insert(key, img_bytes, Arc::clone(&decoded));
    }
    Some(decoded)
}

#[allow(clippy::too_many_arguments)]
fn composite_drop_shadows_for_rect(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    sx_scale: f32,
    sy_scale: f32,
    tw: u32,
    th: u32,
    rad: f32,
    item: &RenderItem,
) {
    if item.style.drop_shadows.is_empty() {
        return;
    }
    let op = item.opacity.clamp(0.0, 1.0);
    if op <= 0.004 || tw == 0 || th == 0 {
        return;
    }
    for sh in &item.style.drop_shadows {
        let Some([sr, sg, sb, sa]) = parse_hex_rgba(&sh.color) else {
            continue;
        };
        let eff_a = (sa as f32 / 255.0) * op;
        if eff_a <= 0.004 {
            continue;
        }
        let mut sh_item = item.clone();
        sh_item.world_x += sh.offset_x;
        sh_item.world_y += sh.offset_y;
        sh_item.opacity = eff_a;
        sh_item.blend_mode = BlendMode::Normal;
        let sw = (tw as f32 + sh.spread * 2.0 * sx_scale).round().max(1.0) as u32;
        let sh_h = (th as f32 + sh.spread * 2.0 * sy_scale).round().max(1.0) as u32;
        let mut solid = vec![0u8; 4 * 4];
        for px in solid.chunks_exact_mut(4) {
            px.copy_from_slice(&[sr, sg, sb, 255]);
        }
        composite_rgba_item_scaled(
            rgba, w, h, cx, cy, sx_scale, sy_scale, &solid, 2, 2, sw, sh_h, rad, &sh_item,
        );
    }
}

fn load_image_cached(
    asset_id: Uuid,
    path: &std::path::Path,
) -> Option<std::sync::Arc<image::DynamicImage>> {
    use std::hash::{Hash, Hasher};
    use std::sync::{Arc, Mutex};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    asset_id.hash(&mut hasher);
    path.hash(&mut hasher);
    let key = hasher.finish();

    static ASSET_IMAGE_CACHE: OnceLock<Mutex<LruCache<Arc<image::DynamicImage>>>> = OnceLock::new();
    let cache =
        ASSET_IMAGE_CACHE.get_or_init(|| Mutex::new(LruCache::new(24, 128 * 1024 * 1024)));
    if let Ok(mut g) = cache.lock() {
        if let Some(img) = g.get(key) {
            return Some(img);
        }
    }
    let decoded = Arc::new(image::open(path).ok()?);
    let bytes = decoded.width() as usize * decoded.height() as usize * 4;
    if let Ok(mut g) = cache.lock() {
        g.insert(key, bytes, Arc::clone(&decoded));
    }
    Some(decoded)
}

fn hash_paint<H: std::hash::Hasher>(paint: &rona_core::Paint, h: &mut H) {
    use std::hash::Hash;
    match paint {
        rona_core::Paint::Solid(hex) => {
            0u8.hash(h);
            hex.hash(h);
        }
        rona_core::Paint::LinearGradient { start, end, stops } => {
            1u8.hash(h);
            start[0].to_bits().hash(h);
            start[1].to_bits().hash(h);
            end[0].to_bits().hash(h);
            end[1].to_bits().hash(h);
            stops.len().hash(h);
            for st in stops {
                st.offset.to_bits().hash(h);
                st.color.hash(h);
            }
        }
        rona_core::Paint::RadialGradient {
            center,
            radius,
            focal,
            stops,
        } => {
            2u8.hash(h);
            center[0].to_bits().hash(h);
            center[1].to_bits().hash(h);
            radius.to_bits().hash(h);
            if let Some(f) = focal {
                1u8.hash(h);
                f[0].to_bits().hash(h);
                f[1].to_bits().hash(h);
            } else {
                0u8.hash(h);
            }
            stops.len().hash(h);
            for st in stops {
                st.offset.to_bits().hash(h);
                st.color.hash(h);
            }
        }
        rona_core::Paint::ConicGradient {
            center,
            start_angle_deg,
            stops,
        } => {
            3u8.hash(h);
            center[0].to_bits().hash(h);
            center[1].to_bits().hash(h);
            start_angle_deg.to_bits().hash(h);
            stops.len().hash(h);
            for st in stops {
                st.offset.to_bits().hash(h);
                st.color.hash(h);
            }
        }
    }
}

fn hash_stroke<H: std::hash::Hasher>(stroke: Option<&rona_core::StrokeSpec>, h: &mut H) {
    use std::hash::Hash;
    let Some(s) = stroke else {
        0u8.hash(h);
        return;
    };
    1u8.hash(h);
    hash_paint(&s.paint, h);
    s.width.to_bits().hash(h);
    (s.line_cap as u8).hash(h);
    (s.line_join as u8).hash(h);
    s.miter_limit.to_bits().hash(h);
    s.dash_array.len().hash(h);
    for d in &s.dash_array {
        d.to_bits().hash(h);
    }
    s.dash_offset.to_bits().hash(h);
}

#[allow(clippy::too_many_arguments)]
fn composite_svg_item_cached(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    sx_scale: f32,
    sy_scale: f32,
    item: &RenderItem,
    elements: &[RonaPackage],
    custom_fonts: &[&[u8]],
    font_key: u64,
    font_db: &resvg::usvg::fontdb::Database,
) -> Result<(), String> {
    use std::hash::{Hash, Hasher};

    if item.scale_x.abs() <= 1e-4 || item.scale_y.abs() <= 1e-4 {
        return Ok(());
    }

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    1u8.hash(&mut hasher);
    sx_scale.to_bits().hash(&mut hasher);
    sy_scale.to_bits().hash(&mut hasher);
    font_key.hash(&mut hasher);

    match &item.body {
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
            if *visible_chars == 0 || text.is_empty() {
                return Ok(());
            }
            0u8.hash(&mut hasher);
            text.hash(&mut hasher);
            visible_chars.hash(&mut hasher);
            font_family.hash(&mut hasher);
            font_size.to_bits().hash(&mut hasher);
            font_weight.hash(&mut hasher);
            italic.hash(&mut hasher);
            underline.hash(&mut hasher);
            strikethrough.hash(&mut hasher);
            letter_spacing.to_bits().hash(&mut hasher);
            line_height.to_bits().hash(&mut hasher);
            (*align as u8).hash(&mut hasher);
            (*vertical_align as u8).hash(&mut hasher);
            wrap_width.map(f32::to_bits).hash(&mut hasher);
            ellipsis.hash(&mut hasher);
            hash_paint(fill, &mut hasher);
            hash_stroke(stroke.as_ref(), &mut hasher);
            if let Some(bg) = background {
                1u8.hash(&mut hasher);
                hash_paint(&bg.paint, &mut hasher);
                bg.padding_x.to_bits().hash(&mut hasher);
                bg.padding_y.to_bits().hash(&mut hasher);
                bg.corner_radius.to_bits().hash(&mut hasher);
                (bg.mode as u8).hash(&mut hasher);
            } else {
                0u8.hash(&mut hasher);
            }
            if let Some(sh) = shadow {
                1u8.hash(&mut hasher);
                sh.color.hash(&mut hasher);
                sh.offset_x.to_bits().hash(&mut hasher);
                sh.offset_y.to_bits().hash(&mut hasher);
                sh.blur.to_bits().hash(&mut hasher);
            } else {
                0u8.hash(&mut hasher);
            }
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
            1u8.hash(&mut hasher);
            font_family.hash(&mut hasher);
            font_size.to_bits().hash(&mut hasher);
            letter_spacing.to_bits().hash(&mut hasher);
            line_height.to_bits().hash(&mut hasher);
            (*align as u8).hash(&mut hasher);
            (*vertical_align as u8).hash(&mut hasher);
            wrap_width.map(f32::to_bits).hash(&mut hasher);
            spans.len().hash(&mut hasher);
            for sp in spans {
                sp.text.fallback().hash(&mut hasher);
                sp.font_family.hash(&mut hasher);
                sp.font_size.map(f32::to_bits).hash(&mut hasher);
                sp.font_weight.hash(&mut hasher);
                sp.italic.hash(&mut hasher);
                sp.underline.hash(&mut hasher);
                sp.strikethrough.hash(&mut hasher);
                if let Some(f) = &sp.fill {
                    hash_paint(f.fallback(), &mut hasher);
                }
                hash_stroke(sp.stroke.as_ref(), &mut hasher);
            }
        }
        ResolvedNodeBody::Rect {
            width,
            height,
            corner_radius,
            fill,
            stroke,
        } => {
            2u8.hash(&mut hasher);
            width.to_bits().hash(&mut hasher);
            height.to_bits().hash(&mut hasher);
            for r in corner_radius {
                r.to_bits().hash(&mut hasher);
            }
            if let Some(f) = fill {
                hash_paint(f, &mut hasher);
            }
            hash_stroke(stroke.as_ref(), &mut hasher);
        }
        ResolvedNodeBody::Circle {
            radius,
            fill,
            stroke,
        } => {
            3u8.hash(&mut hasher);
            radius.to_bits().hash(&mut hasher);
            if let Some(f) = fill {
                hash_paint(f, &mut hasher);
            }
            hash_stroke(stroke.as_ref(), &mut hasher);
        }
        ResolvedNodeBody::Ellipse {
            rx,
            ry,
            fill,
            stroke,
        } => {
            4u8.hash(&mut hasher);
            rx.to_bits().hash(&mut hasher);
            ry.to_bits().hash(&mut hasher);
            if let Some(f) = fill {
                hash_paint(f, &mut hasher);
            }
            hash_stroke(stroke.as_ref(), &mut hasher);
        }
        ResolvedNodeBody::Polygon {
            sides,
            radius,
            inner_radius,
            corner_rounding,
            fill,
            stroke,
        } => {
            5u8.hash(&mut hasher);
            sides.hash(&mut hasher);
            radius.to_bits().hash(&mut hasher);
            inner_radius.map(f32::to_bits).hash(&mut hasher);
            corner_rounding.to_bits().hash(&mut hasher);
            if let Some(f) = fill {
                hash_paint(f, &mut hasher);
            }
            hash_stroke(stroke.as_ref(), &mut hasher);
        }
        _ => return Ok(()),
    }

    let cache_key = hasher.finish();
    let cache = shared_surface_cache();
    let hit = cache.lock().ok().and_then(|mut g| g.get(cache_key));

    let surface = if let Some(s) = hit {
        s
    } else {
        let (tight_dw, tight_dh) = match &item.body {
            ResolvedNodeBody::Text {
                text,
                visible_chars,
                font_family,
                font_size,
                font_weight,
                italic,
                line_height,
                align,
                wrap_width,
                stroke,
                background,
                shadow,
                ..
            } => {
                let shown: String = text.chars().take(*visible_chars).collect();
                let spec = TextStyleSpec {
                    text: &shown,
                    font_family,
                    font_size: *font_size,
                    line_height: *line_height,
                    font_weight: *font_weight,
                    italic: *italic,
                    align: *align,
                    wrap_width: *wrap_width,
                    color_rgba: [255, 255, 255, 255],
                };
                let m = measure_text_layout(&spec, custom_fonts);
                let pad = 64.0
                    + stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0)
                    + background
                        .as_ref()
                        .map(|b| b.padding_x.max(b.padding_y) * 2.0)
                        .unwrap_or(0.0)
                    + shadow
                        .as_ref()
                        .map(|s| s.blur * 2.0 + s.offset_x.abs().max(s.offset_y.abs()))
                        .unwrap_or(0.0);
                let content_w = m.width.max(font_size * 2.0);
                let span_w = if matches!(align, rona_core::TextAlign::Center) {
                    content_w + pad
                } else {
                    content_w * 2.0 + pad
                };
                let tw = span_w.ceil().max(64.0) as u32;
                let th = (m.height.max(font_size * 1.5) + pad).ceil().max(48.0) as u32;
                (tw, th)
            }
            ResolvedNodeBody::RichText {
                spans,
                font_size,
                line_height,
                wrap_width,
                ..
            } => {
                let full_text: String = spans.iter().map(|s| s.text.fallback().as_str()).collect();
                let lines = full_text.lines().count().max(1) as f32;
                let max_w = wrap_width.unwrap_or(950.0);
                let chars = full_text.lines().map(|l| l.chars().count()).max().unwrap_or(4) as f32;
                let tw = (chars * font_size * 0.8 + 80.0)
                    .clamp(160.0, max_w + 80.0)
                    .ceil() as u32;
                let th = (lines * font_size * line_height * 1.6 + 80.0)
                    .max(font_size * 2.5)
                    .ceil() as u32;
                (tw, th)
            }
            ResolvedNodeBody::Rect {
                width,
                height,
                stroke,
                ..
            } => {
                let sw = stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0) + 16.0;
                (
                    (width + sw).ceil().max(8.0) as u32,
                    (height + sw).ceil().max(8.0) as u32,
                )
            }
            ResolvedNodeBody::Circle { radius, stroke, .. } => {
                let sw = stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0) + 16.0;
                let d = (radius * 2.0 + sw).ceil().max(8.0) as u32;
                (d, d)
            }
            ResolvedNodeBody::Ellipse { rx, ry, stroke, .. } => {
                let sw = stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0) + 16.0;
                (
                    (rx * 2.0 + sw).ceil().max(8.0) as u32,
                    (ry * 2.0 + sw).ceil().max(8.0) as u32,
                )
            }
            ResolvedNodeBody::Polygon { radius, stroke, .. } => {
                let sw = stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0) + 16.0;
                let d = (radius * 2.0 + sw).ceil().max(8.0) as u32;
                (d, d)
            }
            _ => return Ok(()),
        };

        let base_w = (tight_dw as f32 * sx_scale).round().max(1.0) as u32;
        let base_h = (tight_dh as f32 * sy_scale).round().max(1.0) as u32;

        let mut static_item = item.clone();
        static_item.world_x = 0.0;
        static_item.world_y = 0.0;
        static_item.scale_x = 1.0;
        static_item.scale_y = 1.0;
        static_item.rotation_deg = 0.0;
        static_item.skew_x = 0.0;
        static_item.skew_y = 0.0;
        static_item.opacity = 1.0;
        static_item.anchor_x = 0.5;
        static_item.anchor_y = 0.5;

        let svg =
            render_items_to_svg_with_fonts(tight_dw, tight_dh, None, &[static_item], elements, custom_fonts);
        let s = rasterize_svg_to_surface(
            &svg,
            base_w,
            base_h,
            base_w as f32 / tight_dw as f32,
            base_h as f32 / tight_dh as f32,
            font_db,
        )?;
        if let Ok(mut g) = cache.lock() {
            let bytes = s.rgba.len();
            g.insert(cache_key, bytes, s.clone());
        }
        s
    };

    let dst_w = (surface.width as f32 * item.scale_x.abs()).round() as u32;
    let dst_h = (surface.height as f32 * item.scale_y.abs()).round() as u32;
    if dst_w == 0 || dst_h == 0 {
        return Ok(());
    }

    composite_rgba_item_scaled(
        rgba,
        w,
        h,
        cx,
        cy,
        sx_scale,
        sy_scale,
        &surface.rgba,
        surface.width,
        surface.height,
        dst_w,
        dst_h,
        0.0,
        item,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn flush_svg_batch(
    rgba: &mut [u8],
    dw: u32,
    dh: u32,
    w: u32,
    h: u32,
    sx_scale: f32,
    sy_scale: f32,
    items: &[RenderItem],
    elements: &[RonaPackage],
    font_key: u64,
    font_db: &resvg::usvg::fontdb::Database,
) -> Result<(), String> {
    let buf =
        rasterize_svg_batch(dw, dh, w, h, sx_scale, sy_scale, items, elements, font_key, font_db)?;
    for (dst, src) in rgba.chunks_exact_mut(4).zip(buf.chunks_exact(4)) {
        let a = src[3] as u32;
        if a == 0 {
            continue;
        }
        if a == 255 {
            dst.copy_from_slice(src);
        } else {
            let inv = 255 - a;
            dst[0] = ((src[0] as u32 * a + dst[0] as u32 * inv) / 255) as u8;
            dst[1] = ((src[1] as u32 * a + dst[1] as u32 * inv) / 255) as u8;
            dst[2] = ((src[2] as u32 * a + dst[2] as u32 * inv) / 255) as u8;
            dst[3] = (a + (dst[3] as u32 * inv) / 255).min(255) as u8;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn composite_component_ref_fast(
    rgba: &mut [u8],
    doc_w: f32,
    doc_h: f32,
    out_w: u32,
    out_h: u32,
    sx_scale: f32,
    sy_scale: f32,
    item: &RenderItem,
    el: &RonaPackage,
    elements: &[RonaPackage],
    font_key: u64,
    font_db: &resvg::usvg::fontdb::Database,
) {
    use std::hash::{Hash, Hasher};

    let ResolvedNodeBody::ComponentRef { param_overrides, .. } = &item.body else {
        return;
    };

    if item.scale_x.abs() <= 1e-4 || item.scale_y.abs() <= 1e-4 {
        return;
    }

    let sub_plan = evaluate_rona_with_duration(
        &el.root,
        item.local_time,
        Some(item.duration),
        param_overrides,
    );

    let can_fast_path = item.filters.is_empty()
        && item.style.drop_shadows.is_empty()
        && item.blend_mode == BlendMode::Normal
        && item.skew_x.abs() <= 0.01
        && item.skew_y.abs() <= 0.01
        && sub_plan.items.iter().all(|s| {
            matches!(s.body, ResolvedNodeBody::Empty)
                || (s.filters.is_empty()
                    && s.style.drop_shadows.is_empty()
                    && s.blend_mode == BlendMode::Normal
                    && s.skew_x.abs() <= 0.01
                    && s.skew_y.abs() <= 0.01
                    && matches!(
                        &s.body,
                        ResolvedNodeBody::Path {
                            fill: Some(rona_core::Paint::Solid(_)) | None,
                            stroke: None,
                            trim_start,
                            trim_end,
                            trim_offset,
                            fill_rule: rona_core::FillRule::NonZero,
                            ..
                        } if *trim_start <= 0.001 && *trim_end >= 0.999 && trim_offset.abs() <= 0.001
                    ))
        });

    if !can_fast_path {
        let _ = flush_svg_batch(
            rgba,
            doc_w.round().max(1.0) as u32,
            doc_h.round().max(1.0) as u32,
            out_w,
            out_h,
            sx_scale,
            sy_scale,
            std::slice::from_ref(item),
            elements,
            font_key,
            font_db,
        );
        return;
    }

    let cw = el.manifest.canvas.width.max(1) as f32;
    let ch = el.manifest.canvas.height.max(1) as f32;
    let ratio_scale = el.root.placement.resolve_scale_in(cw, doc_w);
    let (rx_off, ry_off) = el.root.placement.resolve_offset_in(doc_w, doc_h);

    let target_w = cw * ratio_scale * item.scale_x * sx_scale;
    let target_h = ch * ratio_scale * item.scale_y * sy_scale;
    if target_w.abs() <= 0.5 || target_h.abs() <= 0.5 {
        return;
    }
    let px_per_unit_x = target_w / cw;
    let px_per_unit_y = target_h / ch;

    let base_cx = out_w as f32 * 0.5 + (rx_off + item.world_x) * sx_scale;
    let base_cy = out_h as f32 * 0.5 + (ry_off + item.world_y) * sy_scale;

    let cache = shared_surface_cache();

    for sub_item in &sub_plan.items {
        let alpha = (item.opacity * sub_item.opacity).clamp(0.0, 1.0);
        if alpha <= 0.005 {
            continue;
        }
        let ResolvedNodeBody::Path { d, fill, .. } = &sub_item.body else {
            continue;
        };
        let u0 = sub_item.transform.clip_left.clamp(0.0, 1.0);
        let u1 = sub_item.transform.clip_right.clamp(u0, 1.0);
        let v0 = sub_item.transform.clip_top.clamp(0.0, 1.0);
        let v1 = sub_item.transform.clip_bottom.clamp(v0, 1.0);
        if u1 - u0 <= 0.002 || v1 - v0 <= 0.002 {
            continue;
        }

        let rast_w = ((target_w.abs() * 2.0).round() as u32).clamp(128, 512);
        let rast_h = ((rast_w as f32 * (ch / cw)).round() as u32).max(1);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        2u8.hash(&mut hasher);
        d.hash(&mut hasher);
        rast_w.hash(&mut hasher);
        rast_h.hash(&mut hasher);
        let pkey = hasher.finish();

        let cached_entry = cache.lock().ok().and_then(|mut g| g.get(pkey));

        let surface = if let Some(hit) = cached_entry {
            hit
        } else {
            let Some(buf) = rasterize_svg_path_rgba(d, cw, ch, rast_w, rast_h) else {
                continue;
            };
            let s = SurfaceBuffer {
                width: rast_w,
                height: rast_h,
                rgba: std::sync::Arc::new(buf),
            };
            if let Ok(mut g) = cache.lock() {
                let bytes = s.rgba.len();
                g.insert(pkey, bytes, s.clone());
            }
            s
        };
        let (sw, sh, src_rgba) = (surface.width, surface.height, &surface.rgba);

        let hex = fill.as_ref().map(|p| p.primary_hex()).unwrap_or("#ffffff");
        let [tr, tg, tb, ta] = parse_hex_rgba(hex).unwrap_or([255, 255, 255, 255]);
        let eff_alpha = alpha * (ta as f32 / 255.0);

        let seg_cx = base_cx
            + (((u0 + u1) * 0.5 - 0.5) * target_w * sub_item.scale_x)
            + sub_item.world_x * px_per_unit_x;
        let seg_cy = base_cy
            + (((v0 + v1) * 0.5 - 0.5) * target_h * sub_item.scale_y)
            + sub_item.world_y * px_per_unit_y;
        let signed_w = (u1 - u0) * target_w * sub_item.scale_x;
        let signed_h = (v1 - v0) * target_h * sub_item.scale_y;
        let seg_w = signed_w.abs();
        let seg_h = signed_h.abs();
        if seg_w <= 0.5 || seg_h <= 0.5 {
            continue;
        }
        let flip_x = signed_w < 0.0;
        let flip_y = signed_h < 0.0;

        let rot_rad = (item.rotation_deg + sub_item.rotation_deg).to_radians();
        let (sin_r, cos_r) = rot_rad.sin_cos();
        let is_rot = rot_rad.abs() > 1e-4;
        let half_sw = seg_w * 0.5;
        let half_sh = seg_h * 0.5;
        let ext_x = half_sw * cos_r.abs() + half_sh * sin_r.abs() + 2.0;
        let ext_y = half_sw * sin_r.abs() + half_sh * cos_r.abs() + 2.0;

        // Rotasi di sekitar `base_cx, base_cy`
        let r_dx = seg_cx - base_cx;
        let r_dy = seg_cy - base_cy;
        let rot_seg_cx = if is_rot {
            base_cx + r_dx * cos_r - r_dy * sin_r
        } else {
            seg_cx
        };
        let rot_seg_cy = if is_rot {
            base_cy + r_dx * sin_r + r_dy * cos_r
        } else {
            seg_cy
        };

        let dx0 = ((rot_seg_cx - ext_x).floor() as i32).max(0);
        let dx1 = ((rot_seg_cx + ext_x).ceil() as i32).min(out_w as i32 - 1);
        let dy0 = ((rot_seg_cy - ext_y).floor() as i32).max(0);
        let dy1 = ((rot_seg_cy + ext_y).ceil() as i32).min(out_h as i32 - 1);
        if dx0 > dx1 || dy0 > dy1 {
            continue;
        }

        let max_sx = sw.saturating_sub(1) as i32;
        let max_sy = sh.saturating_sub(1) as i32;
        for dy in dy0..=dy1 {
            let oy = dy as f32 + 0.5 - base_cy;
            for dx in dx0..=dx1 {
                let ox = dx as f32 + 0.5 - base_cx;
                let (px, py) = if is_rot {
                    (base_cx + ox * cos_r + oy * sin_r, base_cy - ox * sin_r + oy * cos_r)
                } else {
                    (dx as f32 + 0.5, dy as f32 + 0.5)
                };
                let mut nx = (px - (seg_cx - half_sw)) / seg_w;
                let mut ny = (py - (seg_cy - half_sh)) / seg_h;
                if nx < 0.0 || nx > 1.0 || ny < 0.0 || ny > 1.0 {
                    continue;
                }
                if flip_x {
                    nx = 1.0 - nx;
                }
                if flip_y {
                    ny = 1.0 - ny;
                }
                let sxf = (u0 + (u1 - u0) * nx) * max_sx as f32;
                let syf = (v0 + (v1 - v0) * ny) * max_sy as f32;
                let sx0 = (sxf.floor() as i32).clamp(0, max_sx);
                let sx1 = (sx0 + 1).min(max_sx);
                let sy0 = (syf.floor() as i32).clamp(0, max_sy);
                let sy1 = (sy0 + 1).min(max_sy);
                let fx = sxf - sx0 as f32;
                let fy = syf - sy0 as f32;

                let i00 = ((sy0 as u32 * sw + sx0 as u32) * 4 + 3) as usize;
                let i10 = ((sy0 as u32 * sw + sx1 as u32) * 4 + 3) as usize;
                let i01 = ((sy1 as u32 * sw + sx0 as u32) * 4 + 3) as usize;
                let i11 = ((sy1 as u32 * sw + sx1 as u32) * 4 + 3) as usize;
                let a0 = src_rgba[i00] as f32 + (src_rgba[i10] as f32 - src_rgba[i00] as f32) * fx;
                let a1 = src_rgba[i01] as f32 + (src_rgba[i11] as f32 - src_rgba[i01] as f32) * fx;
                let sa = ((a0 + (a1 - a0) * fy) / 255.0 * eff_alpha).clamp(0.0, 1.0);
                let a_u32 = (sa * 255.0).round() as u32;
                if a_u32 == 0 {
                    continue;
                }
                let d_idx = ((dy as usize) * (out_w as usize) + (dx as usize)) * 4;
                let inv = 255 - a_u32;
                rgba[d_idx] = ((tr as u32 * a_u32 + rgba[d_idx] as u32 * inv) / 255) as u8;
                rgba[d_idx + 1] = ((tg as u32 * a_u32 + rgba[d_idx + 1] as u32 * inv) / 255) as u8;
                rgba[d_idx + 2] = ((tb as u32 * a_u32 + rgba[d_idx + 2] as u32 * inv) / 255) as u8;
                rgba[d_idx + 3] = (a_u32 + (rgba[d_idx + 3] as u32 * inv) / 255).min(255) as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn composite_rgba_item_scaled(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    sx_scale: f32,
    sy_scale: f32,
    src_buf: &[u8],
    src_w: u32,
    src_h: u32,
    tw: u32,
    th: u32,
    rad: f32,
    item: &RenderItem,
) {
    let op = item.opacity.clamp(0.0, 1.0);
    if op <= 0.004 || src_w == 0 || src_h == 0 || tw == 0 || th == 0 {
        return;
    }
    let rot_rad = item.rotation_deg.to_radians();
    let (sin_r, cos_r) = rot_rad.sin_cos();
    let icx = cx + item.world_x * sx_scale;
    let icy = cy + item.world_y * sy_scale;
    let hw = tw as f32 * 0.5;
    let hh = th as f32 * 0.5;
    let cl = item.transform.clip_left.clamp(0.0, 1.0);
    let cr = item.transform.clip_right.clamp(cl, 1.0);
    let ct = item.transform.clip_top.clamp(0.0, 1.0);
    let cb = item.transform.clip_bottom.clamp(ct, 1.0);
    let flip_x = item.scale_x < 0.0;
    let flip_y = item.scale_y < 0.0;

    // Jalur cepat tanpa rotasi/skala/flip/corner/crop ketika full-canvas normal blend
    if src_w == tw
        && src_h == th
        && !flip_x
        && !flip_y
        && rot_rad.abs() <= 1e-4
        && rad <= 0.5
        && cl <= 0.001
        && cr >= 0.999
        && ct <= 0.001
        && cb >= 0.999
        && item.blend_mode == BlendMode::Normal
    {
        let ox = (icx - hw).round() as i32;
        let oy = (icy - hh).round() as i32;
        if op >= 0.996 && ox == 0 && oy == 0 && tw == w && th == h {
            let n = rgba.len().min(src_buf.len());
            rgba[..n].copy_from_slice(&src_buf[..n]);
            return;
        }
        let sx0 = (-ox).max(0) as u32;
        let sy0 = (-oy).max(0) as u32;
        let dx0 = ox.max(0) as u32;
        let dy0 = oy.max(0) as u32;
        let copy_w = tw.saturating_sub(sx0).min(w.saturating_sub(dx0));
        let copy_h = th.saturating_sub(sy0).min(h.saturating_sub(dy0));
        if copy_w == 0 || copy_h == 0 {
            return;
        }
        let op_u32 = (op * 256.0).round() as u32;
        for row in 0..copy_h {
            let s_row = ((sy0 + row) as usize * tw as usize + sx0 as usize) * 4;
            let d_row = ((dy0 + row) as usize * w as usize + dx0 as usize) * 4;
            let row_bytes = copy_w as usize * 4;
            if op_u32 >= 255 {
                let src_slice = &src_buf[s_row..s_row + row_bytes];
                let dst_slice = &mut rgba[d_row..d_row + row_bytes];
                for (d, s) in dst_slice.chunks_exact_mut(4).zip(src_slice.chunks_exact(4)) {
                    let a = s[3] as u32;
                    if a == 255 {
                        d.copy_from_slice(s);
                    } else if a > 0 {
                        let inv = 255 - a;
                        d[0] = ((s[0] as u32 * a + d[0] as u32 * inv) / 255) as u8;
                        d[1] = ((s[1] as u32 * a + d[1] as u32 * inv) / 255) as u8;
                        d[2] = ((s[2] as u32 * a + d[2] as u32 * inv) / 255) as u8;
                        d[3] = (a + (d[3] as u32 * inv) / 255).min(255) as u8;
                    }
                }
            } else {
                for (d, s) in rgba[d_row..d_row + row_bytes]
                    .chunks_exact_mut(4)
                    .zip(src_buf[s_row..s_row + row_bytes].chunks_exact(4))
                {
                    let a = ((s[3] as u32 * op_u32) >> 8).min(255);
                    if a > 0 {
                        let inv = 255 - a;
                        d[0] = ((s[0] as u32 * a + d[0] as u32 * inv) / 255) as u8;
                        d[1] = ((s[1] as u32 * a + d[1] as u32 * inv) / 255) as u8;
                        d[2] = ((s[2] as u32 * a + d[2] as u32 * inv) / 255) as u8;
                        d[3] = (a + (d[3] as u32 * inv) / 255).min(255) as u8;
                    }
                }
            }
        }
        return;
    }

    // AABB culling + inverse-mapping bilinear (tajam untuk rotasi & skala apa pun)
    let ext_x = hw * cos_r.abs() + hh * sin_r.abs() + 1.0;
    let ext_y = hw * sin_r.abs() + hh * cos_r.abs() + 1.0;
    let dx0 = ((icx - ext_x).floor() as i32).max(0);
    let dx1 = ((icx + ext_x).ceil() as i32).min(w as i32 - 1);
    let dy0 = ((icy - ext_y).floor() as i32).max(0);
    let dy1 = ((icy + ext_y).ceil() as i32).min(h as i32 - 1);
    if dx0 > dx1 || dy0 > dy1 {
        return;
    }

    let is_rot = rot_rad.abs() > 1e-4;
    let tw_f = tw as f32;
    let th_f = th as f32;
    let max_sx = src_w.saturating_sub(1) as i32;
    let max_sy = src_h.saturating_sub(1) as i32;
    let u_scale = max_sx as f32 / tw_f;
    let v_scale = max_sy as f32 / th_f;
    let normal_blend = item.blend_mode == BlendMode::Normal;
    let op_q8 = (op * 256.0).round() as u32;

    // Jalur cepat axis-aligned integer fixed-point bilinear (mis. video/image/sprite dengan scale/pos keyframe)
    if !is_rot
        && rad <= 0.5
        && cl <= 0.001
        && cr >= 0.999
        && ct <= 0.001
        && cb >= 0.999
        && normal_blend
    {
        let left = icx - hw;
        let top = icy - hh;
        let vx0 = (left.ceil() as i32).max(0);
        let vx1 = ((left + tw_f - 0.001).floor() as i32).min(w as i32 - 1);
        let vy0 = (top.ceil() as i32).max(0);
        let vy1 = ((top + th_f - 0.001).floor() as i32).min(h as i32 - 1);
        if vx0 > vx1 || vy0 > vy1 {
            return;
        }
        let cols: Vec<(usize, usize, u32)> = (vx0..=vx1)
            .map(|dx| {
                let mut sx_dst = (dx as f32 + 0.5) - left;
                if flip_x {
                    sx_dst = tw_f - sx_dst;
                }
                let sxf = (sx_dst * u_scale).clamp(0.0, max_sx as f32);
                let sx0 = (sxf.floor() as i32).clamp(0, max_sx);
                let sx1 = (sx0 + 1).min(max_sx);
                let fx = ((sxf - sx0 as f32) * 256.0).round().clamp(0.0, 256.0) as u32;
                (sx0 as usize * 4, sx1 as usize * 4, fx)
            })
            .collect();
        let src_stride = src_w as usize * 4;
        let dst_stride = w as usize * 4;
        let x_start_byte = vx0 as usize * 4;
        let opaque_item = op_q8 >= 255;

        let process_rows = |y_start: i32, dst_chunk: &mut [u8]| {
            for (row_offset, drow_full) in dst_chunk.chunks_exact_mut(dst_stride).enumerate() {
                let dy = y_start + row_offset as i32;
                let mut sy_dst = (dy as f32 + 0.5) - top;
                if flip_y {
                    sy_dst = th_f - sy_dst;
                }
                let syf = (sy_dst * v_scale).clamp(0.0, max_sy as f32);
                let sy0 = (syf.floor() as i32).clamp(0, max_sy) as usize;
                let sy1 = (sy0 + 1).min(max_sy as usize);
                let fy = ((syf - sy0 as f32) * 256.0).round().clamp(0.0, 256.0) as u32;
                let inv_fy = 256 - fy;
                let r0 = &src_buf[sy0 * src_stride..];
                let r1 = &src_buf[sy1 * src_stride..];
                let drow = &mut drow_full[x_start_byte..];

                for (ci, &(i0, i1, fx)) in cols.iter().enumerate() {
                    let inv_fx = 256 - fx;
                    let w00 = inv_fx * inv_fy;
                    let w10 = fx * inv_fy;
                    let w01 = inv_fx * fy;
                    let w11 = fx * fy;
                    let a00 = r0[i0 + 3] as u32;
                    let a10 = r0[i1 + 3] as u32;
                    let a01 = r1[i0 + 3] as u32;
                    let a11 = r1[i1 + 3] as u32;
                    let pa00 = w00 * a00;
                    let pa10 = w10 * a10;
                    let pa01 = w01 * a01;
                    let pa11 = w11 * a11;
                    let a_sum = pa00 + pa10 + pa01 + pa11;
                    let a = a_sum >> 16;
                    let a_eff = if opaque_item { a } else { (a * op_q8) >> 8 };
                    if a_eff == 0 || a_sum == 0 {
                        continue;
                    }
                    let sr = (r0[i0] as u32 * pa00
                        + r0[i1] as u32 * pa10
                        + r1[i0] as u32 * pa01
                        + r1[i1] as u32 * pa11)
                        / a_sum;
                    let sg = (r0[i0 + 1] as u32 * pa00
                        + r0[i1 + 1] as u32 * pa10
                        + r1[i0 + 1] as u32 * pa01
                        + r1[i1 + 1] as u32 * pa11)
                        / a_sum;
                    let sb = (r0[i0 + 2] as u32 * pa00
                        + r0[i1 + 2] as u32 * pa10
                        + r1[i0 + 2] as u32 * pa01
                        + r1[i1 + 2] as u32 * pa11)
                        / a_sum;

                    let di = ci * 4;
                    if a_eff >= 255 {
                        drow[di] = sr as u8;
                        drow[di + 1] = sg as u8;
                        drow[di + 2] = sb as u8;
                        drow[di + 3] = 255;
                    } else {
                        let inv = 255 - a_eff;
                        drow[di] = ((sr * a_eff + drow[di] as u32 * inv) / 255) as u8;
                        drow[di + 1] = ((sg * a_eff + drow[di + 1] as u32 * inv) / 255) as u8;
                        drow[di + 2] = ((sb * a_eff + drow[di + 2] as u32 * inv) / 255) as u8;
                        drow[di + 3] = (a_eff + (drow[di + 3] as u32 * inv) / 255).min(255) as u8;
                    }
                }
            }
        };

        let row_count = (vy1 - vy0 + 1) as usize;
        let area = row_count * cols.len();
        let active_slice =
            &mut rgba[vy0 as usize * dst_stride..(vy1 as usize + 1) * dst_stride];
        if row_count >= 256 && area >= 250_000 {
            let n_threads = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(2, 8);
            let rows_per_chunk = row_count.div_ceil(n_threads).max(1);
            let chunk_bytes = rows_per_chunk * dst_stride;
            let cols_ref = &cols;
            let _ = cols_ref;
            std::thread::scope(|s| {
                for (t_idx, chunk) in active_slice.chunks_mut(chunk_bytes).enumerate() {
                    let chunk_y0 = vy0 + (t_idx * rows_per_chunk) as i32;
                    s.spawn(move || process_rows(chunk_y0, chunk));
                }
            });
        } else {
            process_rows(vy0, active_slice);
        }
        return;
    }

    let inv_tw = 1.0 / tw_f;
    let inv_th = 1.0 / th_f;
    let has_crop = cl > 0.001 || cr < 0.999 || ct > 0.001 || cb < 0.999;

    for dy in dy0..=dy1 {
        let off_y = (dy as f32 + 0.5) - icy;
        let off_x0 = (dx0 as f32 + 0.5) - icx;
        let mut lx = if is_rot {
            off_x0 * cos_r + off_y * sin_r
        } else {
            off_x0
        };
        let mut ly = if is_rot {
            -off_x0 * sin_r + off_y * cos_r
        } else {
            off_y
        };
        for dx in dx0..=dx1 {
            let mut sx_dst = lx + hw;
            let mut sy_dst = ly + hh;
            if sx_dst >= 0.0 && sx_dst < tw_f && sy_dst >= 0.0 && sy_dst < th_f {
                if flip_x {
                    sx_dst = tw_f - sx_dst;
                }
                if flip_y {
                    sy_dst = th_f - sy_dst;
                }
                let inside_crop = if has_crop {
                    let nx = sx_dst * inv_tw;
                    let ny = sy_dst * inv_th;
                    nx >= cl && nx <= cr && ny >= ct && ny <= cb
                } else {
                    true
                };
                if inside_crop && (rad <= 0.5 || inside_rounded_rect(lx, ly, hw, hh, rad)) {
                    let sxf = (sx_dst * u_scale).clamp(0.0, max_sx as f32);
                    let syf = (sy_dst * v_scale).clamp(0.0, max_sy as f32);
                    let sx0 = (sxf as i32).clamp(0, max_sx);
                    let sx1 = (sx0 + 1).min(max_sx);
                    let sy0 = (syf as i32).clamp(0, max_sy);
                    let sy1 = (sy0 + 1).min(max_sy);
                    let fx = ((sxf - sx0 as f32) * 256.0) as u32;
                    let fy = ((syf - sy0 as f32) * 256.0) as u32;
                    let inv_fx = 256 - fx;
                    let inv_fy = 256 - fy;
                    let w00 = inv_fx * inv_fy;
                    let w10 = fx * inv_fy;
                    let w01 = inv_fx * fy;
                    let w11 = fx * fy;

                    let i00 = ((sy0 as u32 * src_w + sx0 as u32) * 4) as usize;
                    let i10 = ((sy0 as u32 * src_w + sx1 as u32) * 4) as usize;
                    let i01 = ((sy1 as u32 * src_w + sx0 as u32) * 4) as usize;
                    let i11 = ((sy1 as u32 * src_w + sx1 as u32) * 4) as usize;

                    let pa00 = w00 * src_buf[i00 + 3] as u32;
                    let pa10 = w10 * src_buf[i10 + 3] as u32;
                    let pa01 = w01 * src_buf[i01 + 3] as u32;
                    let pa11 = w11 * src_buf[i11 + 3] as u32;
                    let a_sum = pa00 + pa10 + pa01 + pa11;
                    let a = a_sum >> 16;
                    let a_eff = if op_q8 >= 255 { a } else { (a * op_q8) >> 8 };
                    if a_eff > 0 && a_sum > 0 {
                        let sr = ((src_buf[i00] as u32 * pa00
                            + src_buf[i10] as u32 * pa10
                            + src_buf[i01] as u32 * pa01
                            + src_buf[i11] as u32 * pa11)
                            / a_sum) as u8;
                        let sg = ((src_buf[i00 + 1] as u32 * pa00
                            + src_buf[i10 + 1] as u32 * pa10
                            + src_buf[i01 + 1] as u32 * pa01
                            + src_buf[i11 + 1] as u32 * pa11)
                            / a_sum) as u8;
                        let sb = ((src_buf[i00 + 2] as u32 * pa00
                            + src_buf[i10 + 2] as u32 * pa10
                            + src_buf[i01 + 2] as u32 * pa01
                            + src_buf[i11 + 2] as u32 * pa11)
                            / a_sum) as u8;

                        let d_idx = ((dy as usize) * (w as usize) + (dx as usize)) * 4;
                        if normal_blend {
                            if a_eff >= 255 {
                                rgba[d_idx] = sr;
                                rgba[d_idx + 1] = sg;
                                rgba[d_idx + 2] = sb;
                                rgba[d_idx + 3] = 255;
                            } else {
                                let inv = 255 - a_eff;
                                rgba[d_idx] =
                                    ((sr as u32 * a_eff + rgba[d_idx] as u32 * inv) / 255) as u8;
                                rgba[d_idx + 1] =
                                    ((sg as u32 * a_eff + rgba[d_idx + 1] as u32 * inv) / 255) as u8;
                                rgba[d_idx + 2] =
                                    ((sb as u32 * a_eff + rgba[d_idx + 2] as u32 * inv) / 255) as u8;
                                rgba[d_idx + 3] =
                                    (a_eff + (rgba[d_idx + 3] as u32 * inv) / 255).min(255) as u8;
                            }
                        } else {
                            blend_rgba_pixel(
                                &mut rgba[d_idx..d_idx + 4],
                                [sr, sg, sb],
                                a_eff as f32 / 255.0,
                                item.blend_mode,
                            );
                        }
                    }
                }
            }
            if is_rot {
                lx += cos_r;
                ly -= sin_r;
            } else {
                lx += 1.0;
            }
        }
    }
}

fn fit_resize_rgba(img: &image::DynamicImage, tw: u32, th: u32, fit: MediaFit) -> image::RgbaImage {
    match fit {
        MediaFit::Fill | MediaFit::None => img
            .resize_exact(tw, th, image::imageops::FilterType::Triangle)
            .to_rgba8(),
        MediaFit::Cover => img
            .resize_to_fill(tw, th, image::imageops::FilterType::Triangle)
            .to_rgba8(),
        MediaFit::Contain => {
            let scaled = img.resize(tw, th, image::imageops::FilterType::Triangle).to_rgba8();
            let mut canvas = image::RgbaImage::new(tw, th);
            let ox = (tw.saturating_sub(scaled.width())) / 2;
            let oy = (th.saturating_sub(scaled.height())) / 2;
            image::imageops::overlay(&mut canvas, &scaled, ox as i64, oy as i64);
            canvas
        }
    }
}

fn inside_rounded_rect(x: f32, y: f32, hw: f32, hh: f32, r: f32) -> bool {
    let r = r.min(hw).min(hh);
    let ax = x.abs();
    let ay = y.abs();
    if ax <= hw - r || ay <= hh - r {
        return true;
    }
    let dx = ax - (hw - r);
    let dy = ay - (hh - r);
    dx * dx + dy * dy <= r * r
}

fn rgb_lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(mut c: [f32; 3]) -> [f32; 3] {
    let l = rgb_lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    if n < 0.0 {
        for ch in &mut c {
            *ch = l + (((*ch - l) * l) / (l - n).max(1e-5));
        }
    }
    if x > 1.0 {
        for ch in &mut c {
            *ch = l + (((*ch - l) * (1.0 - l)) / (x - l).max(1e-5));
        }
    }
    c
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - rgb_lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn rgb_sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (min_i, mid_i, max_i) = (idx[0], idx[1], idx[2]);
    let mut out = [0.0_f32; 3];
    if c[max_i] > c[min_i] {
        out[mid_i] = ((c[mid_i] - c[min_i]) * s) / (c[max_i] - c[min_i]);
        out[max_i] = s;
    }
    out
}

fn blend_rgba_pixel(dst: &mut [u8], src: [u8; 3], alpha: f32, mode: BlendMode) {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let d_rgb = [
        dst[0] as f32 / 255.0,
        dst[1] as f32 / 255.0,
        dst[2] as f32 / 255.0,
    ];
    let s_rgb = [
        src[0] as f32 / 255.0,
        src[1] as f32 / 255.0,
        src[2] as f32 / 255.0,
    ];
    let b_rgb = match mode {
        BlendMode::Hue => set_lum(set_sat(s_rgb, rgb_sat(d_rgb)), rgb_lum(d_rgb)),
        BlendMode::Saturation => set_lum(set_sat(d_rgb, rgb_sat(s_rgb)), rgb_lum(d_rgb)),
        BlendMode::Color => set_lum(s_rgb, rgb_lum(d_rgb)),
        BlendMode::Luminosity => set_lum(d_rgb, rgb_lum(s_rgb)),
        _ => {
            let mut out = [0.0_f32; 3];
            for c in 0..3 {
                let d = d_rgb[c];
                let s = s_rgb[c];
                out[c] = match mode {
                    BlendMode::Normal => s,
                    BlendMode::Multiply => d * s,
                    BlendMode::Screen => 1.0 - (1.0 - d) * (1.0 - s),
                    BlendMode::Overlay => {
                        if d < 0.5 { 2.0 * d * s } else { 1.0 - 2.0 * (1.0 - d) * (1.0 - s) }
                    }
                    BlendMode::Darken => d.min(s),
                    BlendMode::Lighten => d.max(s),
                    BlendMode::ColorDodge => (d / (1.0 - s).max(0.001)).min(1.0),
                    BlendMode::ColorBurn => (1.0 - (1.0 - d) / s.max(0.001)).max(0.0),
                    BlendMode::HardLight => {
                        if s < 0.5 { 2.0 * d * s } else { 1.0 - 2.0 * (1.0 - d) * (1.0 - s) }
                    }
                    BlendMode::SoftLight => (1.0 - 2.0 * s) * d * d + 2.0 * s * d,
                    BlendMode::Difference => (d - s).abs(),
                    BlendMode::Exclusion => d + s - 2.0 * d * s,
                    BlendMode::PlusLighter => (d + s).min(1.0),
                    _ => s,
                };
            }
            out
        }
    };
    for c in 0..3 {
        dst[c] = ((d_rgb[c] * inv + b_rgb[c] * a).clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    let da = dst[3] as f32 / 255.0;
    dst[3] = ((a + da * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
}

/// Menerapkan daftar `FilterEffect` pada buffer RGBA8.
pub fn apply_filters_rgba(buf: &mut [u8], width: u32, height: u32, filters: &[FilterEffect]) {
    let w = width as usize;
    let h = height as usize;
    for f in filters {
        match f {
            FilterEffect::Brightness { delta } => {
                let off = delta * 255.0;
                for px in buf.chunks_exact_mut(4) {
                    for c in 0..3 {
                        px[c] = (px[c] as f32 + off).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            FilterEffect::Contrast { factor } => {
                let k = factor.max(0.0);
                for px in buf.chunks_exact_mut(4) {
                    for c in 0..3 {
                        px[c] = ((px[c] as f32 - 128.0) * k + 128.0).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            FilterEffect::Saturation { factor } => {
                let s = factor.max(0.0);
                for px in buf.chunks_exact_mut(4) {
                    let l = 0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32;
                    for c in 0..3 {
                        px[c] = (l + (px[c] as f32 - l) * s).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            FilterEffect::ColorTint { color, amount } => {
                if let Some([tr, tg, tb, _]) = parse_hex_rgba(color) {
                    let a = amount.clamp(0.0, 1.0);
                    for px in buf.chunks_exact_mut(4) {
                        px[0] = (px[0] as f32 * (1.0 - a) + tr as f32 * a).clamp(0.0, 255.0) as u8;
                        px[1] = (px[1] as f32 * (1.0 - a) + tg as f32 * a).clamp(0.0, 255.0) as u8;
                        px[2] = (px[2] as f32 * (1.0 - a) + tb as f32 * a).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            FilterEffect::Vignette { intensity, radius } => {
                let inten = intensity.clamp(0.0, 1.0);
                let rad = radius.clamp(0.1, 1.5);
                for y in 0..h {
                    let ny = (y as f32 / h.max(1) as f32) * 2.0 - 1.0;
                    for x in 0..w {
                        let nx = (x as f32 / w.max(1) as f32) * 2.0 - 1.0;
                        let dist = (nx * nx + ny * ny).sqrt();
                        let vig = (1.0 - ((dist / rad - 0.5).max(0.0) * inten)).clamp(0.0, 1.0);
                        let i = (y * w + x) * 4;
                        buf[i] = (buf[i] as f32 * vig) as u8;
                        buf[i + 1] = (buf[i + 1] as f32 * vig) as u8;
                        buf[i + 2] = (buf[i + 2] as f32 * vig) as u8;
                    }
                }
            }
            FilterEffect::Pixelate { size } if *size > 1.5 => {
                let bs = (*size).round().max(2.0) as usize;
                for by in (0..h).step_by(bs) {
                    for bx in (0..w).step_by(bs) {
                        let si = (by * w + bx) * 4;
                        let sample = [buf[si], buf[si + 1], buf[si + 2], buf[si + 3]];
                        for y in by..(by + bs).min(h) {
                            for x in bx..(bx + bs).min(w) {
                                let di = (y * w + x) * 4;
                                buf[di..di + 4].copy_from_slice(&sample);
                            }
                        }
                    }
                }
            }
            FilterEffect::HueRotate { deg } => {
                let rad = deg.to_radians();
                let (sin_a, cos_a) = rad.sin_cos();
                for px in buf.chunks_exact_mut(4) {
                    let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
                    let nr = r * (0.213 + 0.787 * cos_a - 0.213 * sin_a)
                        + g * (0.715 - 0.715 * cos_a - 0.715 * sin_a)
                        + b * (0.072 - 0.072 * cos_a + 0.928 * sin_a);
                    let ng = r * (0.213 - 0.213 * cos_a + 0.143 * sin_a)
                        + g * (0.715 + 0.285 * cos_a + 0.140 * sin_a)
                        + b * (0.072 - 0.072 * cos_a - 0.283 * sin_a);
                    let nb = r * (0.213 - 0.213 * cos_a - 0.787 * sin_a)
                        + g * (0.715 - 0.715 * cos_a + 0.715 * sin_a)
                        + b * (0.072 + 0.928 * cos_a + 0.072 * sin_a);
                    px[0] = nr.clamp(0.0, 255.0) as u8;
                    px[1] = ng.clamp(0.0, 255.0) as u8;
                    px[2] = nb.clamp(0.0, 255.0) as u8;
                }
            }
            FilterEffect::Blur { radius } if *radius >= 1.0 => {
                let r = (*radius).round().clamp(1.0, 24.0) as isize;
                let win = (r * 2 + 1) as u32;
                let mut tmp = buf.to_vec();
                // Pass 1: Horizontal sliding window O(w * h)
                for y in 0..h {
                    let row = y * w;
                    let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
                    for dx in -r..=r {
                        let sx = dx.clamp(0, w as isize - 1) as usize;
                        let i = (row + sx) * 4;
                        sr += buf[i] as u32;
                        sg += buf[i + 1] as u32;
                        sb += buf[i + 2] as u32;
                    }
                    for x in 0..w {
                        let di = (row + x) * 4;
                        tmp[di] = (sr / win) as u8;
                        tmp[di + 1] = (sg / win) as u8;
                        tmp[di + 2] = (sb / win) as u8;
                        let sub_x = (x as isize - r).clamp(0, w as isize - 1) as usize;
                        let add_x = (x as isize + r + 1).clamp(0, w as isize - 1) as usize;
                        let si = (row + sub_x) * 4;
                        let ai = (row + add_x) * 4;
                        sr = sr + buf[ai] as u32 - buf[si] as u32;
                        sg = sg + buf[ai + 1] as u32 - buf[si + 1] as u32;
                        sb = sb + buf[ai + 2] as u32 - buf[si + 2] as u32;
                    }
                }
                // Pass 2: Vertical sliding window O(w * h)
                for x in 0..w {
                    let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
                    for dy in -r..=r {
                        let sy = dy.clamp(0, h as isize - 1) as usize;
                        let i = (sy * w + x) * 4;
                        sr += tmp[i] as u32;
                        sg += tmp[i + 1] as u32;
                        sb += tmp[i + 2] as u32;
                    }
                    for y in 0..h {
                        let di = (y * w + x) * 4;
                        buf[di] = (sr / win) as u8;
                        buf[di + 1] = (sg / win) as u8;
                        buf[di + 2] = (sb / win) as u8;
                        let sub_y = (y as isize - r).clamp(0, h as isize - 1) as usize;
                        let add_y = (y as isize + r + 1).clamp(0, h as isize - 1) as usize;
                        let si = (sub_y * w + x) * 4;
                        let ai = (add_y * w + x) * 4;
                        sr = sr + tmp[ai] as u32 - tmp[si] as u32;
                        sg = sg + tmp[ai + 1] as u32 - tmp[si + 1] as u32;
                        sb = sb + tmp[ai + 2] as u32 - tmp[si + 2] as u32;
                    }
                }
            }
            FilterEffect::Sharpen { amount } if *amount > 0.01 => {
                let k = amount.clamp(0.0, 2.0);
                let src = buf.to_vec();
                for y in 1..h.saturating_sub(1) {
                    for x in 1..w.saturating_sub(1) {
                        let c = (y * w + x) * 4;
                        for ch in 0..3 {
                            let center = src[c + ch] as f32;
                            let avg = (src[((y - 1) * w + x) * 4 + ch] as f32
                                + src[((y + 1) * w + x) * 4 + ch] as f32
                                + src[(y * w + x - 1) * 4 + ch] as f32
                                + src[(y * w + x + 1) * 4 + ch] as f32)
                                * 0.25;
                            buf[c + ch] = (center + (center - avg) * k).clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
            FilterEffect::ChromaticAberration { offset, angle_deg } if *offset >= 0.5 => {
                let rad = angle_deg.to_radians();
                let dx = (rad.cos() * *offset).round() as isize;
                let dy = (rad.sin() * *offset).round() as isize;
                let src = buf.to_vec();
                for y in 0..h as isize {
                    for x in 0..w as isize {
                        let rx = (x + dx).clamp(0, w as isize - 1) as usize;
                        let ry = (y + dy).clamp(0, h as isize - 1) as usize;
                        let bx = (x - dx).clamp(0, w as isize - 1) as usize;
                        let by = (y - dy).clamp(0, h as isize - 1) as usize;
                        let di = (y as usize * w + x as usize) * 4;
                        buf[di] = src[(ry * w + rx) * 4];
                        buf[di + 2] = src[(by * w + bx) * 4 + 2];
                    }
                }
            }
            FilterEffect::Noise { amount, monochrome } if *amount > 0.005 => {
                let amp = amount.clamp(0.0, 1.0) * 64.0;
                let mut seed = 0x9e37_79b9_u32;
                for px in buf.chunks_exact_mut(4) {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let n0 = ((seed >> 24) as f32 / 255.0 - 0.5) * amp;
                    if *monochrome {
                        for c in 0..3 {
                            px[c] = (px[c] as f32 + n0).clamp(0.0, 255.0) as u8;
                        }
                    } else {
                        for c in 0..3 {
                            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                            let nc = ((seed >> 24) as f32 / 255.0 - 0.5) * amp;
                            px[c] = (px[c] as f32 + nc).clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
            FilterEffect::Glow {
                color,
                intensity,
                ..
            } if *intensity > 0.01 => {
                if let Some([gr, gg, gb, _]) = parse_hex_rgba(color) {
                    let k = intensity.clamp(0.0, 1.0) * 0.35;
                    for px in buf.chunks_exact_mut(4) {
                        px[0] = (px[0] as f32 + gr as f32 * k).min(255.0) as u8;
                        px[1] = (px[1] as f32 + gg as f32 * k).min(255.0) as u8;
                        px[2] = (px[2] as f32 + gb as f32 * k).min(255.0) as u8;
                    }
                }
            }
            _ => {}
        }
    }
}

/// Menggabungkan dua buffer frame RGBA8 (`buf_a` -> `buf_b`) sesuai `TransitionKind`.
pub fn apply_transition_rgba(
    buf_a: &[u8],
    buf_b: &[u8],
    width: u32,
    height: u32,
    kind: TransitionKind,
    progress: f32,
    direction_deg: f32,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let p = progress.clamp(0.0, 1.0);
    let mut out = vec![0u8; w * h * 4];
    let len = out.len().min(buf_a.len()).min(buf_b.len());

    match kind {
        TransitionKind::Slide | TransitionKind::Push => {
            let sign = if direction_deg > 90.0 && direction_deg < 270.0 {
                1.0_f32
            } else {
                -1.0_f32
            };
            let shift_b = (w as f32 * (1.0 - p) * sign).round() as isize;
            let shift_a = if matches!(kind, TransitionKind::Push) {
                (-(w as f32) * p * sign).round() as isize
            } else {
                0
            };
            let b_x0 = shift_b.clamp(0, w as isize) as usize;
            let b_x1 = (w as isize + shift_b).clamp(0, w as isize) as usize;
            let row_stride = w * 4;
            for y in 0..h {
                let row_off = y * row_stride;
                if row_off + row_stride > len {
                    break;
                }
                if shift_a == 0 {
                    out[row_off..row_off + row_stride]
                        .copy_from_slice(&buf_a[row_off..row_off + row_stride]);
                } else {
                    let a_x0 = shift_a.clamp(0, w as isize) as usize;
                    let a_x1 = (w as isize + shift_a).clamp(0, w as isize) as usize;
                    if a_x1 > a_x0 {
                        let s_x0 = (a_x0 as isize - shift_a) as usize;
                        let span = (a_x1 - a_x0) * 4;
                        out[row_off + a_x0 * 4..row_off + a_x0 * 4 + span]
                            .copy_from_slice(&buf_a[row_off + s_x0 * 4..row_off + s_x0 * 4 + span]);
                    }
                }
                if b_x1 > b_x0 {
                    let s_x0 = (b_x0 as isize - shift_b) as usize;
                    let span = (b_x1 - b_x0) * 4;
                    out[row_off + b_x0 * 4..row_off + b_x0 * 4 + span]
                        .copy_from_slice(&buf_b[row_off + s_x0 * 4..row_off + s_x0 * 4 + span]);
                }
            }
        }
        TransitionKind::ZoomIn | TransitionKind::ZoomOut => {
            let (scale_a, scale_b) = if matches!(kind, TransitionKind::ZoomIn) {
                (1.0 + 0.35 * p, 0.65 + 0.35 * p)
            } else {
                (1.0 - 0.35 * p, 1.35 - 0.35 * p)
            };
            let cx = w as f32 * 0.5;
            let cy = h as f32 * 0.5;
            let inv_a = 1.0 / scale_a.max(0.05);
            let inv_b = 1.0 / scale_b.max(0.05);
            let p_u = (p * 256.0).round() as u32;
            let inv_u = 256 - p_u;
            let ax_map: Vec<isize> = (0..w)
                .map(|x| ((x as f32 - cx) * inv_a + cx).round() as isize)
                .collect();
            let bx_map: Vec<isize> = (0..w)
                .map(|x| ((x as f32 - cx) * inv_b + cx).round() as isize)
                .collect();
            for y in 0..h {
                let ay = ((y as f32 - cy) * inv_a + cy).round() as isize;
                let by = ((y as f32 - cy) * inv_b + cy).round() as isize;
                let d_row = y * w * 4;
                let a_valid_y = ay >= 0 && ay < h as isize;
                let b_valid_y = by >= 0 && by < h as isize;
                let a_row = if a_valid_y { ay as usize * w * 4 } else { 0 };
                let b_row = if b_valid_y { by as usize * w * 4 } else { 0 };
                for x in 0..w {
                    let di = d_row + x * 4;
                    let ax = ax_map[x];
                    let bx = bx_map[x];
                    let (ar, ag, ab) = if a_valid_y && ax >= 0 && ax < w as isize {
                        let ai = a_row + ax as usize * 4;
                        (buf_a[ai], buf_a[ai + 1], buf_a[ai + 2])
                    } else {
                        (0, 0, 0)
                    };
                    let (br, bg, bb) = if b_valid_y && bx >= 0 && bx < w as isize {
                        let bi = b_row + bx as usize * 4;
                        (buf_b[bi], buf_b[bi + 1], buf_b[bi + 2])
                    } else {
                        (0, 0, 0)
                    };
                    out[di] = ((ar as u32 * inv_u + br as u32 * p_u) >> 8) as u8;
                    out[di + 1] = ((ag as u32 * inv_u + bg as u32 * p_u) >> 8) as u8;
                    out[di + 2] = ((ab as u32 * inv_u + bb as u32 * p_u) >> 8) as u8;
                    out[di + 3] = 255;
                }
            }
        }
        TransitionKind::Glitch => {
            let jitter = ((p * 28.0).sin() * 18.0 * (1.0 - p)).round() as isize;
            let p_u = (p * 256.0).round() as u32;
            let inv_u = 256 - p_u;
            for y in 0..h {
                let row_j = if (y / 12) % 2 == 0 { jitter } else { -jitter };
                let row_off = y * w * 4;
                for x in 0..w {
                    let sx = (x as isize + row_j).clamp(0, w as isize - 1) as usize;
                    let di = row_off + x * 4;
                    let si = row_off + sx * 4;
                    out[di] = ((buf_a[di] as u32 * inv_u + buf_b[si] as u32 * p_u) >> 8) as u8;
                    out[di + 1] =
                        ((buf_a[di + 1] as u32 * inv_u + buf_b[si + 1] as u32 * p_u) >> 8) as u8;
                    out[di + 2] =
                        ((buf_a[di + 2] as u32 * inv_u + buf_b[si + 2] as u32 * p_u) >> 8) as u8;
                    out[di + 3] = 255;
                }
            }
        }
        TransitionKind::Blur => {
            let p_u = (p * 256.0).round() as u32;
            let inv_u = 256 - p_u;
            for ((o, a), b) in out[..len]
                .chunks_exact_mut(4)
                .zip(buf_a[..len].chunks_exact(4))
                .zip(buf_b[..len].chunks_exact(4))
            {
                o[0] = ((a[0] as u32 * inv_u + b[0] as u32 * p_u) >> 8) as u8;
                o[1] = ((a[1] as u32 * inv_u + b[1] as u32 * p_u) >> 8) as u8;
                o[2] = ((a[2] as u32 * inv_u + b[2] as u32 * p_u) >> 8) as u8;
                o[3] = 255;
            }
            let peak = 1.0 - (p * 2.0 - 1.0).abs();
            let radius = (peak * 12.0).round();
            if radius >= 1.0 {
                apply_filters_rgba(&mut out, width, height, &[FilterEffect::Blur { radius }]);
            }
        }
        TransitionKind::Crossfade | TransitionKind::CustomWgsl => {
            let p_u = (p * 256.0).round() as u32;
            let inv_u = 256 - p_u;
            for ((o, a), b) in out[..len]
                .chunks_exact_mut(4)
                .zip(buf_a[..len].chunks_exact(4))
                .zip(buf_b[..len].chunks_exact(4))
            {
                o[0] = ((a[0] as u32 * inv_u + b[0] as u32 * p_u) >> 8) as u8;
                o[1] = ((a[1] as u32 * inv_u + b[1] as u32 * p_u) >> 8) as u8;
                o[2] = ((a[2] as u32 * inv_u + b[2] as u32 * p_u) >> 8) as u8;
                o[3] = 255;
            }
        }
        TransitionKind::DipToBlack | TransitionKind::DipToWhite => {
            let target = if matches!(kind, TransitionKind::DipToWhite) { 255u32 } else { 0u32 };
            let (src, k) = if p < 0.5 {
                (buf_a, (1.0 - p * 2.0).clamp(0.0, 1.0))
            } else {
                (buf_b, ((p - 0.5) * 2.0).clamp(0.0, 1.0))
            };
            let k_u = (k * 256.0).round() as u32;
            let t_term = target * (256 - k_u);
            for (o, s) in out[..len].chunks_exact_mut(4).zip(src[..len].chunks_exact(4)) {
                o[0] = ((s[0] as u32 * k_u + t_term) >> 8) as u8;
                o[1] = ((s[1] as u32 * k_u + t_term) >> 8) as u8;
                o[2] = ((s[2] as u32 * k_u + t_term) >> 8) as u8;
                o[3] = 255;
            }
        }
        TransitionKind::Wipe => {
            let rad = direction_deg.to_radians();
            let (dx, dy) = (rad.cos(), rad.sin());
            for y in 0..h {
                let ny = y as f32 / h.max(1) as f32 - 0.5;
                for x in 0..w {
                    let nx = x as f32 / w.max(1) as f32 - 0.5;
                    let proj = nx * dx + ny * dy + 0.5;
                    let i = (y * w + x) * 4;
                    if i + 3 < len {
                        let src = if proj <= p { &buf_b[i..i + 4] } else { &buf_a[i..i + 4] };
                        out[i..i + 4].copy_from_slice(src);
                    }
                }
            }
        }
    }
    out
}

pub struct RenderEngine {
    pub width: u32,
    pub height: u32,
}

impl RenderEngine {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Merender pohon `Rona` pada waktu `timestamp` ke buffer RGBA8 menggunakan `evaluate_rona`.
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

    /// Menggambar frame video/foto sumber ke atas kanvas dengan aspect ratio contain dan penskalaan
    pub fn blit_source_frame(
        &self,
        target_buf: &mut [u8],
        src_buf: &[u8],
        src_w: u32,
        src_h: u32,
        scale: f32,
        opacity: f32,
    ) {
        if src_w == 0 || src_h == 0 {
            return;
        }

        // Hitung skala aspect ratio fit/contain
        let fit_scale = ((self.width as f32 / src_w as f32).min(self.height as f32 / src_h as f32)) * scale.max(0.01);
        let dst_w = ((src_w as f32 * fit_scale).round() as u32).min(self.width * 2);
        let dst_h = ((src_h as f32 * fit_scale).round() as u32).min(self.height * 2);

        // Posisi tengah kanvas
        let offset_x = (self.width as i32 - dst_w as i32) / 2;
        let offset_y = (self.height as i32 - dst_h as i32) / 2;

        let alpha_factor = opacity.clamp(0.0, 1.0);

        for target_y in 0..self.height {
            let src_coord_y = (target_y as i32) - offset_y;
            if src_coord_y < 0 || src_coord_y >= dst_h as i32 {
                continue;
            }

            let sample_y = ((src_coord_y as f32 / dst_h as f32) * src_h as f32).min(src_h as f32 - 1.0) as u32;
            let target_row = (target_y * self.width * 4) as usize;
            let src_row = (sample_y * src_w * 4) as usize;

            for target_x in 0..self.width {
                let src_coord_x = (target_x as i32) - offset_x;
                if src_coord_x < 0 || src_coord_x >= dst_w as i32 {
                    continue;
                }

                let sample_x = ((src_coord_x as f32 / dst_w as f32) * src_w as f32).min(src_w as f32 - 1.0) as u32;
                let target_idx = target_row + (target_x * 4) as usize;
                let src_idx = src_row + (sample_x * 4) as usize;

                if src_idx + 3 < src_buf.len() && target_idx + 3 < target_buf.len() {
                    let s_r = src_buf[src_idx];
                    let s_g = src_buf[src_idx + 1];
                    let s_b = src_buf[src_idx + 2];
                    let s_a = (src_buf[src_idx + 3] as f32 / 255.0) * alpha_factor;

                    if s_a >= 0.999 {
                        target_buf[target_idx] = s_r;
                        target_buf[target_idx + 1] = s_g;
                        target_buf[target_idx + 2] = s_b;
                        target_buf[target_idx + 3] = 255;
                    } else if s_a > 0.001 {
                        let inv_a = 1.0 - s_a;
                        let d_r = target_buf[target_idx] as f32;
                        let d_g = target_buf[target_idx + 1] as f32;
                        let d_b = target_buf[target_idx + 2] as f32;

                        target_buf[target_idx] = (s_r as f32 * s_a + d_r * inv_a).round() as u8;
                        target_buf[target_idx + 1] = (s_g as f32 * s_a + d_g * inv_a).round() as u8;
                        target_buf[target_idx + 2] = (s_b as f32 * s_a + d_b * inv_a).round() as u8;
                        target_buf[target_idx + 3] = 255;
                    }
                }
            }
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
}
