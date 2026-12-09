use egui::{ColorImage, TextureHandle, TextureOptions};
use rona_core::{
    Rona, RonaBody, RonaKind, RonaPackage, RonaPlacement, RonaTiming,
};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

enum PreviewJobKind {
    ElementCard {
        pkg: RonaPackage,
        side: u32,
        inner: u32,
        bg_hex: String,
        bg_rgba: [u8; 4],
    },
    TemplateCard {
        pkg: RonaPackage,
        doc_w: u32,
        doc_h: u32,
        out_w: u32,
        out_h: u32,
        sample_t: f64,
        bg_hex: String,
        bg_rgba: [u8; 4],
    },
    SubtitleCard {
        preview_root: Rona,
        thumbnail_png: Option<Vec<u8>>,
        doc_w: u32,
        doc_h: u32,
        out_w: u32,
        out_h: u32,
        sample_t: f64,
        bg_hex: String,
        bg_rgba: [u8; 4],
    },
}

struct PreviewJob {
    key: String,
    ctx: egui::Context,
    kind: PreviewJobKind,
}

struct PreviewResult {
    key: String,
    width: u32,
    height: u32,
    rgba: Option<Vec<u8>>,
}

struct PackagePreviewManager {
    tx: Sender<PreviewJob>,
    rx: Receiver<PreviewResult>,
    textures: HashMap<String, Option<TextureHandle>>,
    in_flight: HashSet<String>,
}

/// Membangun scene pratinjau `ComponentRef` yang terpusat rapi (tanpa offset `x_ratio`/`y_ratio`
/// dokumen induk) sehingga baik elemen SVG `Path` berbasis pojok kiri-atas (logo) maupun elemen
/// berbasis titik tengah (teks/shape/group) tampil utuh dan tidak terpotong.
pub(crate) fn build_element_preview_scene(
    pkg: &RonaPackage,
) -> (RonaPackage, Rona, u32, u32, f64) {
    let mut preview_pkg = pkg.clone();
    // Reset placement milik paket agar x_ratio/y_ratio/width_ratio untuk kanvas proyek tidak
    // menggeser elemen ke pojok kanan-bawah di dalam kanvas pratinjaunya sendiri.
    preview_pkg.root.placement = RonaPlacement::default();
    if preview_pkg.root.style.opacity > 0.0 && preview_pkg.root.style.opacity < 0.95 {
        preview_pkg.root.style.opacity = 1.0;
    }

    let (cw, ch) = preview_pkg
        .root
        .canvas
        .as_ref()
        .map(|c| (c.width.max(1), c.height.max(1)))
        .unwrap_or_else(|| {
            (
                preview_pkg.manifest.canvas.width.max(1),
                preview_pkg.manifest.canvas.height.max(1),
            )
        });
    preview_pkg.manifest.canvas.width = cw;
    preview_pkg.manifest.canvas.height = ch;

    let mut defaults = HashMap::new();
    for inp in &preview_pkg.root.inputs {
        defaults.insert(inp.key.clone(), inp.default_value.clone());
    }

    let dur = preview_pkg.root.timing.duration.unwrap_or(3.5).max(0.1);
    let sample_t = preview_pkg
        .root
        .timing
        .duration
        .map(|d| (d * 0.5).clamp(0.0, 2.0))
        .unwrap_or(1.0);

    let comp_ref = Rona::new(
        RonaKind::Element,
        "__preview_ref",
        RonaBody::ComponentRef {
            target_id: preview_pkg.manifest.id,
            package_rel_path: None,
            input_overrides: defaults,
        },
    )
    .with_placement(RonaPlacement::default())
    .with_timing(RonaTiming {
        start: 0.0,
        duration: Some(dur),
        ..Default::default()
    });

    let wrapper = Rona::new(RonaKind::Project, "__element_preview_doc", RonaBody::Empty)
        .with_canvas(rona_core::CanvasSpec {
            width: cw,
            height: ch,
            fps: 30,
            background: None,
        })
        .with_timing(RonaTiming {
            start: 0.0,
            duration: Some(dur),
            ..Default::default()
        })
        .with_child(comp_ref);

    (preview_pkg, wrapper, cw, ch, sample_t)
}

/// Mendekode byte PNG tersemat dari `.ronapkg` lalu melakukan aspect-fit terpusat di atas warna
/// latar `bg_rgba` dengan padding `inner_pad`.
pub(crate) fn decode_png_aspect_fit(
    png_bytes: &[u8],
    out_w: u32,
    out_h: u32,
    inner_pad: u32,
    bg_rgba: [u8; 4],
) -> Option<Vec<u8>> {
    if png_bytes.is_empty() || out_w == 0 || out_h == 0 {
        return None;
    }
    let img = image::load_from_memory(png_bytes).ok()?.to_rgba8();
    let (sw, sh) = img.dimensions();
    if sw == 0 || sh == 0 {
        return None;
    }
    let avail_w = out_w.saturating_sub(inner_pad.saturating_mul(2)).max(1);
    let avail_h = out_h.saturating_sub(inner_pad.saturating_mul(2)).max(1);
    let scale = (avail_w as f32 / sw as f32).min(avail_h as f32 / sh as f32);
    let rw = (sw as f32 * scale).round().clamp(1.0, avail_w as f32) as u32;
    let rh = (sh as f32 * scale).round().clamp(1.0, avail_h as f32) as u32;
    let resized = if rw == sw && rh == sh {
        img
    } else {
        image::imageops::resize(&img, rw, rh, image::imageops::FilterType::Triangle)
    };
    Some(composite_centered_rgba(
        resized.as_raw(),
        rw,
        rh,
        out_w,
        out_h,
        bg_rgba,
    ))
}

fn composite_centered_rgba(
    src: &[u8],
    rw: u32,
    rh: u32,
    out_w: u32,
    out_h: u32,
    bg: [u8; 4],
) -> Vec<u8> {
    let ow = out_w as usize;
    let oh = out_h as usize;
    let mut out = vec![0u8; ow * oh * 4];
    for px in out.chunks_exact_mut(4) {
        px.copy_from_slice(&bg);
    }
    let rw_u = rw as usize;
    let rh_u = rh as usize;
    if rw_u == 0 || rh_u == 0 || src.len() < rw_u * rh_u * 4 {
        return out;
    }
    let ox = ow.saturating_sub(rw_u) / 2;
    let oy = oh.saturating_sub(rh_u) / 2;
    for y in 0..rh_u.min(oh.saturating_sub(oy)) {
        for x in 0..rw_u.min(ow.saturating_sub(ox)) {
            let si = (y * rw_u + x) * 4;
            let di = ((oy + y) * ow + (ox + x)) * 4;
            let sa = src[si + 3] as u32;
            if sa == 255 {
                out[di..di + 4].copy_from_slice(&src[si..si + 4]);
            } else if sa > 0 {
                let inv = 255 - sa;
                out[di] = ((src[si] as u32 * sa + bg[0] as u32 * inv) / 255) as u8;
                out[di + 1] = ((src[si + 1] as u32 * sa + bg[1] as u32 * inv) / 255) as u8;
                out[di + 2] = ((src[si + 2] as u32 * sa + bg[2] as u32 * inv) / 255) as u8;
                out[di + 3] = 255;
            }
        }
    }
    out
}

fn render_with_reusable_ctx(
    slot: &mut Option<rona_render::RenderContext>,
    cfg: rona_render::RenderConfig,
    plan: &rona_core::RenderPlan,
    store: &rona_render::AssetStore<'_>,
) -> Option<Vec<u8>> {
    if let Some(rctx) = slot.as_mut() {
        rctx.set_config(cfg);
        return rctx.render_to_rgba(plan, None, store).ok();
    }
    let mut rctx = rona_render::RenderContext::new_headless(cfg).ok()?;
    let res = rctx.render_to_rgba(plan, None, store).ok();
    *slot = Some(rctx);
    res
}

fn process_preview_job(
    render_ctx: &mut Option<rona_render::RenderContext>,
    kind: PreviewJobKind,
) -> (u32, u32, Option<Vec<u8>>) {
    match kind {
        PreviewJobKind::ElementCard {
            pkg,
            side,
            inner,
            bg_hex,
            bg_rgba,
        } => {
            if let Some(ref png) = pkg.thumbnail_png {
                let pad = side.saturating_sub(inner) / 2;
                if let Some(rgba) = decode_png_aspect_fit(png, side, side, pad, bg_rgba) {
                    return (side, side, Some(rgba));
                }
            }

            let (preview_pkg, wrapper, cw, ch, sample_t) = build_element_preview_scene(&pkg);
            let inner_f = inner.max(16) as f32;
            let scale = (inner_f / cw.max(ch) as f32).min(4.0);
            let rw = (cw as f32 * scale).round().clamp(16.0, inner_f) as u32;
            let rh = (ch as f32 * scale).round().clamp(16.0, inner_f) as u32;

            let plan = rona_core::evaluate_rona(&wrapper, sample_t, &HashMap::new());
            let elements = [preview_pkg];
            let store = rona_render::AssetStore::empty()
                .with_bundled_assets(&elements[0].assets)
                .with_elements(&elements);
            let cfg = rona_render::RenderConfig::scaled(cw, ch, rw, rh).with_background(&bg_hex);

            let rgba = render_with_reusable_ctx(render_ctx, cfg, &plan, &store)
                .filter(|buf| buf.len() == (rw * rh * 4) as usize)
                .map(|buf| composite_centered_rgba(&buf, rw, rh, side, side, bg_rgba));
            (side, side, rgba)
        }
        PreviewJobKind::TemplateCard {
            pkg,
            doc_w,
            doc_h,
            out_w,
            out_h,
            sample_t,
            bg_hex,
            bg_rgba,
        } => {
            if let Some(ref png) = pkg.thumbnail_png {
                if let Some(rgba) = decode_png_aspect_fit(png, out_w, out_h, 0, bg_rgba) {
                    return (out_w, out_h, Some(rgba));
                }
            }
            let mut defaults = HashMap::new();
            for inp in &pkg.root.inputs {
                defaults.insert(inp.key.clone(), inp.default_value.clone());
            }
            let plan = rona_core::evaluate_rona(&pkg.root, sample_t, &defaults);
            let store = rona_render::AssetStore::empty().with_bundled_assets(&pkg.assets);
            let cfg =
                rona_render::RenderConfig::scaled(doc_w, doc_h, out_w, out_h).with_background(&bg_hex);
            let rgba = render_with_reusable_ctx(render_ctx, cfg, &plan, &store)
                .filter(|buf| buf.len() == (out_w * out_h * 4) as usize);
            (out_w, out_h, rgba)
        }
        PreviewJobKind::SubtitleCard {
            preview_root,
            thumbnail_png,
            doc_w,
            doc_h,
            out_w,
            out_h,
            sample_t,
            bg_hex,
            bg_rgba,
        } => {
            if let Some(ref png) = thumbnail_png {
                if let Some(rgba) = decode_png_aspect_fit(png, out_w, out_h, 0, bg_rgba) {
                    return (out_w, out_h, Some(rgba));
                }
            }
            let plan = rona_core::evaluate_rona(&preview_root, sample_t, &HashMap::new());
            let store = rona_render::AssetStore::empty();
            let cfg =
                rona_render::RenderConfig::scaled(doc_w, doc_h, out_w, out_h).with_background(&bg_hex);
            let rgba = render_with_reusable_ctx(render_ctx, cfg, &plan, &store)
                .filter(|buf| buf.len() == (out_w * out_h * 4) as usize);
            (out_w, out_h, rgba)
        }
    }
}

impl PackagePreviewManager {
    fn new() -> Self {
        let (tx, rx_jobs) = mpsc::channel::<PreviewJob>();
        let (tx_res, rx) = mpsc::channel::<PreviewResult>();

        let _ = std::thread::Builder::new()
            .name("rona-pkg-preview".to_string())
            .spawn(move || {
                let mut render_ctx: Option<rona_render::RenderContext> = None;
                while let Ok(job) = rx_jobs.recv() {
                    let (w, h, rgba) = process_preview_job(&mut render_ctx, job.kind);
                    let _ = tx_res.send(PreviewResult {
                        key: job.key,
                        width: w,
                        height: h,
                        rgba,
                    });
                    job.ctx.request_repaint();
                }
            });

        Self {
            tx,
            rx,
            textures: HashMap::new(),
            in_flight: HashSet::new(),
        }
    }

    fn drain_ready(&mut self, ctx: &egui::Context) {
        while let Ok(res) = self.rx.try_recv() {
            self.in_flight.remove(&res.key);
            let handle_opt = res.rgba.and_then(|rgba| {
                if res.width > 0
                    && res.height > 0
                    && rgba.len() == (res.width as usize) * (res.height as usize) * 4
                {
                    let img = ColorImage::from_rgba_unmultiplied(
                        [res.width as usize, res.height as usize],
                        &rgba,
                    );
                    Some(ctx.load_texture(
                        format!("rona_pkg_prev_{}", res.key),
                        img,
                        TextureOptions::LINEAR,
                    ))
                } else {
                    None
                }
            });
            self.textures.insert(res.key, handle_opt);
        }
    }
}

fn preview_manager() -> &'static Mutex<PackagePreviewManager> {
    static MANAGER: OnceLock<Mutex<PackagePreviewManager>> = OnceLock::new();
    MANAGER.get_or_init(|| Mutex::new(PackagePreviewManager::new()))
}

/// Mengambil pratinjau `108x108` secara asinkron (non-blocking) untuk elemen/logo `.ronapkg`.
/// Memprioritaskan `pkg.thumbnail_png` jika tersedia, lalu fallback merender elemen Rona via
/// `ComponentRef` terpusat di background thread agar pembukaan panel tetap instan.
pub fn request_element_preview_texture(
    ctx: &egui::Context,
    pkg: &RonaPackage,
) -> Option<TextureHandle> {
    let key = format!("el_{}", pkg.manifest.id);
    let Ok(mut mgr) = preview_manager().lock() else {
        return None;
    };
    mgr.drain_ready(ctx);
    if let Some(existing) = mgr.textures.get(&key) {
        return existing.clone();
    }
    if mgr.in_flight.insert(key.clone()) {
        let _ = mgr.tx.send(PreviewJob {
            key,
            ctx: ctx.clone(),
            kind: PreviewJobKind::ElementCard {
                pkg: pkg.clone(),
                side: 108,
                inner: 90,
                bg_hex: "#1c1c22".to_string(),
                bg_rgba: [0x1c, 0x1c, 0x22, 0xff],
            },
        });
    }
    None
}

/// Mengambil pratinjau template `.ronapkg` (Forma/Reel) secara asinkron tanpa memblokir UI.
/// Memprioritaskan `pkg.thumbnail_png` jika ada, dan fallback merender di background thread.
#[allow(clippy::too_many_arguments)]
pub fn request_template_preview_texture(
    ctx: &egui::Context,
    scope: &str,
    pkg: &RonaPackage,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sample_t: f64,
    bg_hex: &str,
) -> Option<TextureHandle> {
    let key = format!("tpl_{}_{}_{}x{}", scope, pkg.manifest.id, out_w, out_h);
    let Ok(mut mgr) = preview_manager().lock() else {
        return None;
    };
    mgr.drain_ready(ctx);
    if let Some(existing) = mgr.textures.get(&key) {
        return existing.clone();
    }
    let bg_c = crate::components::color_picker::parse_hex_color32(bg_hex);
    let bg_rgba = [bg_c.r(), bg_c.g(), bg_c.b(), 255];
    if mgr.in_flight.insert(key.clone()) {
        let _ = mgr.tx.send(PreviewJob {
            key,
            ctx: ctx.clone(),
            kind: PreviewJobKind::TemplateCard {
                pkg: pkg.clone(),
                doc_w,
                doc_h,
                out_w,
                out_h,
                sample_t,
                bg_hex: bg_hex.to_string(),
                bg_rgba,
            },
        });
    }
    None
}

/// Mengambil pratinjau template subtitle secara asinkron tanpa memblokir UI.
#[allow(clippy::too_many_arguments)]
pub fn request_subtitle_preview_texture(
    ctx: &egui::Context,
    pkg_id: uuid::Uuid,
    word_idx: usize,
    thumbnail_png: Option<&[u8]>,
    build_root: impl FnOnce() -> Rona,
    doc_w: u32,
    doc_h: u32,
    out_w: u32,
    out_h: u32,
    sample_t: f64,
    bg_hex: &str,
) -> Option<TextureHandle> {
    let key = format!("sub_{}_{}", pkg_id, word_idx);
    let Ok(mut mgr) = preview_manager().lock() else {
        return None;
    };
    mgr.drain_ready(ctx);
    if let Some(existing) = mgr.textures.get(&key) {
        return existing.clone();
    }
    let bg_c = crate::components::color_picker::parse_hex_color32(bg_hex);
    let bg_rgba = [bg_c.r(), bg_c.g(), bg_c.b(), 255];
    if mgr.in_flight.insert(key.clone()) {
        let preview_root = build_root();
        let _ = mgr.tx.send(PreviewJob {
            key,
            ctx: ctx.clone(),
            kind: PreviewJobKind::SubtitleCard {
                preview_root,
                thumbnail_png: thumbnail_png.map(|b| b.to_vec()),
                doc_w,
                doc_h,
                out_w,
                out_h,
                sample_t,
                bg_hex: bg_hex.to_string(),
                bg_rgba,
            },
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_preview_scene_clears_host_placement_and_wraps_component_ref() {
        let caseflip = rona_files::load_all_elements()
            .into_iter()
            .find(|p| p.manifest.name == "Logo Caseflip")
            .expect("Logo Caseflip builtin must exist");
        // Verify original package has host placement ratios that caused bottom-right shift
        assert!(caseflip.root.placement.x_ratio.is_some());
        assert!(caseflip.root.placement.y_ratio.is_some());

        let (preview_pkg, wrapper, cw, ch, sample_t) = build_element_preview_scene(&caseflip);
        assert_eq!(cw, 75);
        assert_eq!(ch, 24);
        assert!(sample_t > 0.0);
        assert!(preview_pkg.root.placement.x_ratio.is_none());
        assert!(preview_pkg.root.placement.y_ratio.is_none());
        assert!(preview_pkg.root.placement.width_ratio.is_none());
        assert_eq!(preview_pkg.root.placement.x, 0.0);
        assert_eq!(preview_pkg.root.placement.y, 0.0);
        assert_eq!(wrapper.children.len(), 1);
        assert!(matches!(
            wrapper.children[0].body,
            RonaBody::ComponentRef { target_id, .. } if target_id == preview_pkg.manifest.id
        ));
    }

    #[test]
    fn decode_png_aspect_fit_centers_embedded_thumbnail() {
        let mut src = image::RgbaImage::new(20, 10);
        for p in src.pixels_mut() {
            *p = image::Rgba([255, 0, 0, 255]);
        }
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(src)
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("encode png");

        let out = decode_png_aspect_fit(&png_bytes, 108, 108, 9, [0x1c, 0x1c, 0x22, 0xff])
            .expect("decode aspect fit");
        assert_eq!(out.len(), 108 * 108 * 4);
        // Center pixel (54, 54) must be red from the embedded thumbnail
        let center_idx = (54 * 108 + 54) * 4;
        assert_eq!(out[center_idx], 255);
        assert_eq!(out[center_idx + 1], 0);
        // Top-left padding corner (2, 2) must be background color
        let corner_idx = (2 * 108 + 2) * 4;
        assert_eq!(&out[corner_idx..corner_idx + 4], &[0x1c, 0x1c, 0x22, 0xff]);
    }
}
