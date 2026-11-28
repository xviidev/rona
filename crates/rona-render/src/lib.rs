pub mod gpu;
pub mod svg;

pub use rona_text::{TextLayoutMetrics, TextLineMetrics, TextRenderer, TextStyleSpec};
pub use svg::{page_to_svg, render_plan_to_svg};

use rona_core::{
    evaluate_rona, parse_hex_rgba, BlendMode, FilterEffect, MediaFit, RenderPlan,
    ResolvedNodeBody, Rona, RonaPackage, TransitionKind,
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
    mut frames: Option<&mut dyn FrameProvider>,
) -> Result<Vec<u8>, String> {
    use resvg::usvg::{TreeParsing, TreeTextToPath};

    let dw = doc_w.max(1);
    let dh = doc_h.max(1);
    let w = out_w.max(1);
    let h = out_h.max(1);
    let sx_scale = w as f32 / dw as f32;
    let sy_scale = h as f32 / dh as f32;
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    let full_svg = render_plan_to_svg(dw, dh, bg_hex, plan, elements);
    let mut utree = resvg::usvg::Tree::from_str(&full_svg, &resvg::usvg::Options::default())
        .map_err(|e| format!("Gagal parsing SVG Rona: {e}"))?;

    if custom_fonts.is_empty() {
        utree.convert_text(shared_system_fontdb());
    } else {
        let mut db = shared_system_fontdb().clone();
        for bytes in custom_fonts {
            db.load_font_data((*bytes).to_vec());
        }
        utree.convert_text(&db);
    }

    let rtree = resvg::Tree::from_usvg(&utree);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "Gagal alokasi buffer gambar".to_string())?;
    rtree.render(
        resvg::tiny_skia::Transform::from_scale(sx_scale, sy_scale),
        &mut pixmap.as_mut(),
    );

    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }

    for item in &plan.items {
        let op = item.opacity.clamp(0.0, 1.0);
        if op <= 0.004 {
            continue;
        }
        match &item.body {
            ResolvedNodeBody::Image {
                asset_id: Some(aid),
                width: bw,
                height: bh,
                fit,
                corner_radius,
                ..
            } => {
                if let Some(path) = asset_paths.get(aid) {
                    if let Ok(img) = image::open(path) {
                        let tw = (bw * item.scale_x.abs() * sx_scale).round().max(1.0) as u32;
                        let th = (bh * item.scale_y.abs() * sy_scale).round().max(1.0) as u32;
                        let resized = fit_resize_rgba(&img, tw, th, *fit);
                        let mut img_buf = resized.into_raw();
                        if !item.filters.is_empty() {
                            apply_filters_rgba(&mut img_buf, tw, th, &item.filters);
                        }
                        let rad = corner_radius[0] * sx_scale.min(sy_scale);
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

                        for sy in 0..th as i32 {
                            let ny = sy as f32 / th.max(1) as f32;
                            if ny < ct || ny > cb {
                                continue;
                            }
                            for sx_i in 0..tw as i32 {
                                let nx = sx_i as f32 / tw.max(1) as f32;
                                if nx < cl || nx > cr {
                                    continue;
                                }
                                if rad > 0.5 && !inside_rounded_rect(sx_i as f32 - hw + 0.5, sy as f32 - hh + 0.5, hw, hh, rad) {
                                    continue;
                                }
                                let lx = sx_i as f32 - hw;
                                let ly = sy as f32 - hh;
                                let (dx, dy) = if rot_rad.abs() <= 1e-4 {
                                    ((icx + lx).round() as i32, (icy + ly).round() as i32)
                                } else {
                                    (
                                        (icx + lx * cos_r - ly * sin_r).round() as i32,
                                        (icy + lx * sin_r + ly * cos_r).round() as i32,
                                    )
                                };
                                if dx < 0 || dx >= w as i32 || dy < 0 || dy >= h as i32 {
                                    continue;
                                }
                                let s_idx = ((sy as usize) * (tw as usize) + (sx_i as usize)) * 4;
                                let sa = (img_buf[s_idx + 3] as f32 / 255.0) * op;
                                if sa <= 0.004 {
                                    continue;
                                }
                                let d_idx = ((dy as usize) * (w as usize) + (dx as usize)) * 4;
                                blend_rgba_pixel(
                                    &mut rgba[d_idx..d_idx + 4],
                                    [img_buf[s_idx], img_buf[s_idx + 1], img_buf[s_idx + 2]],
                                    sa,
                                    item.blend_mode,
                                );
                            }
                        }
                    }
                }
            }
            ResolvedNodeBody::Video {
                asset_id: Some(aid),
                width: bw,
                height: bh,
                media_time,
                ..
            } => {
                if let Some(fp) = frames.as_deref_mut() {
                    let tw = (bw * item.scale_x.abs() * sx_scale).round().max(1.0) as u32;
                    let th = (bh * item.scale_y.abs() * sy_scale).round().max(1.0) as u32;
                    if let Some(mut vbuf) = fp.sample_video_frame(*aid, *media_time, tw, th) {
                        if !item.filters.is_empty() {
                            apply_filters_rgba(&mut vbuf, tw, th, &item.filters);
                        }
                        let icx = cx + item.world_x * sx_scale;
                        let icy = cy + item.world_y * sy_scale;
                        let hw = tw as f32 * 0.5;
                        let hh = th as f32 * 0.5;
                        for sy in 0..th as i32 {
                            let dy = (icy + sy as f32 - hh).round() as i32;
                            if dy < 0 || dy >= h as i32 {
                                continue;
                            }
                            for sx_i in 0..tw as i32 {
                                let dx = (icx + sx_i as f32 - hw).round() as i32;
                                if dx < 0 || dx >= w as i32 {
                                    continue;
                                }
                                let s_idx = ((sy as usize) * (tw as usize) + (sx_i as usize)) * 4;
                                let sa = (vbuf[s_idx + 3] as f32 / 255.0) * op;
                                if sa <= 0.004 {
                                    continue;
                                }
                                let d_idx = ((dy as usize) * (w as usize) + (dx as usize)) * 4;
                                blend_rgba_pixel(
                                    &mut rgba[d_idx..d_idx + 4],
                                    [vbuf[s_idx], vbuf[s_idx + 1], vbuf[s_idx + 2]],
                                    sa,
                                    item.blend_mode,
                                );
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
                    wgsl_rel_path
                        .as_deref()
                        .and_then(|p| std::fs::read_to_string(p).ok())
                });
                let mut ran_gpu = false;
                if let (Some(src), Some(runner)) = (wgsl_src.as_deref(), gpu::WgpuShaderRunner::shared()) {
                    if runner
                        .run_compute_rgba(&mut rgba, w, h, src, plan.time as f32, *mix * op)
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
            _ => {}
        }
    }

    Ok(rgba)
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

fn blend_rgba_pixel(dst: &mut [u8], src: [u8; 3], alpha: f32, mode: BlendMode) {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    for c in 0..3 {
        let d = dst[c] as f32 / 255.0;
        let s = src[c] as f32 / 255.0;
        let b = match mode {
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
            BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => {
                (d + s) * 0.5
            }
        };
        dst[c] = ((d * inv + b * a).clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    dst[3] = 255;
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
                let r = (*radius).round().clamp(1.0, 16.0) as isize;
                let src = buf.to_vec();
                for y in 0..h as isize {
                    for x in 0..w as isize {
                        let (mut sr, mut sg, mut sb, mut cnt) = (0u32, 0u32, 0u32, 0u32);
                        for dx in -r..=r {
                            let sx = (x + dx).clamp(0, w as isize - 1) as usize;
                            let idx = (y as usize * w + sx) * 4;
                            sr += src[idx] as u32;
                            sg += src[idx + 1] as u32;
                            sb += src[idx + 2] as u32;
                            cnt += 1;
                        }
                        let di = (y as usize * w + x as usize) * 4;
                        buf[di] = (sr / cnt) as u8;
                        buf[di + 1] = (sg / cnt) as u8;
                        buf[di + 2] = (sb / cnt) as u8;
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
            for y in 0..h {
                for x in 0..w {
                    let di = (y * w + x) * 4;
                    let bx = x as isize - shift_b;
                    if bx >= 0 && bx < w as isize {
                        let si = (y * w + bx as usize) * 4;
                        if si + 3 < len {
                            out[di..di + 4].copy_from_slice(&buf_b[si..si + 4]);
                            continue;
                        }
                    }
                    let ax = x as isize - shift_a;
                    if ax >= 0 && ax < w as isize {
                        let si = (y * w + ax as usize) * 4;
                        if si + 3 < len {
                            out[di..di + 4].copy_from_slice(&buf_a[si..si + 4]);
                        }
                    }
                }
            }
        }
        TransitionKind::ZoomIn | TransitionKind::ZoomOut => {
            let scale = if matches!(kind, TransitionKind::ZoomIn) {
                0.6 + 0.4 * p
            } else {
                1.4 - 0.4 * p
            };
            let cx = w as f32 * 0.5;
            let cy = h as f32 * 0.5;
            let inv = 1.0 - p;
            for y in 0..h {
                for x in 0..w {
                    let sx = ((x as f32 - cx) / scale + cx).round() as isize;
                    let sy = ((y as f32 - cy) / scale + cy).round() as isize;
                    let di = (y * w + x) * 4;
                    if sx >= 0 && sx < w as isize && sy >= 0 && sy < h as isize {
                        let si = (sy as usize * w + sx as usize) * 4;
                        for c in 0..3 {
                            out[di + c] =
                                (buf_a[di + c] as f32 * inv + buf_b[si + c] as f32 * p) as u8;
                        }
                    } else if di + 3 < len {
                        out[di..di + 4].copy_from_slice(&buf_a[di..di + 4]);
                    }
                    out[di + 3] = 255;
                }
            }
        }
        TransitionKind::Glitch => {
            let jitter = ((p * 28.0).sin() * 18.0 * (1.0 - p)).round() as isize;
            let inv = 1.0 - p;
            for y in 0..h {
                let row_j = if (y / 12) % 2 == 0 { jitter } else { -jitter };
                for x in 0..w {
                    let sx = (x as isize + row_j).clamp(0, w as isize - 1) as usize;
                    let di = (y * w + x) * 4;
                    let si = (y * w + sx) * 4;
                    if si + 3 < len && di + 3 < len {
                        for c in 0..3 {
                            out[di + c] =
                                (buf_a[di + c] as f32 * inv + buf_b[si + c] as f32 * p) as u8;
                        }
                        out[di + 3] = 255;
                    }
                }
            }
        }
        TransitionKind::Crossfade | TransitionKind::Blur | TransitionKind::CustomWgsl => {
            let inv = 1.0 - p;
            for i in (0..len).step_by(4) {
                for c in 0..3 {
                    out[i + c] = (buf_a[i + c] as f32 * inv + buf_b[i + c] as f32 * p) as u8;
                }
                out[i + 3] = 255;
            }
        }
        TransitionKind::DipToBlack | TransitionKind::DipToWhite => {
            let target = if matches!(kind, TransitionKind::DipToWhite) { 255.0 } else { 0.0 };
            let (src, k) = if p < 0.5 {
                (buf_a, (1.0 - p * 2.0).clamp(0.0, 1.0))
            } else {
                (buf_b, ((p - 0.5) * 2.0).clamp(0.0, 1.0))
            };
            for i in (0..len).step_by(4) {
                for c in 0..3 {
                    out[i + c] = (src[i + c] as f32 * k + target * (1.0 - k)) as u8;
                }
                out[i + 3] = 255;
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
