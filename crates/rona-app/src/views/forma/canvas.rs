use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo;
use crate::components::icons::Icon;
use crate::state::{FormaActions, FormaCanvasTool, FormaPenNode, FormaUiState, MediaItemUi};
use crate::theme;
use crate::views::forma::panels::parse_hex;
use egui::{Color32, CornerRadius, Margin, Pos2, RichText, Stroke, Vec2};
use rona_core::{RonaBody, RonaPackage};
use rona_forma::{layer_bounds, page_spec, FormaWorkspace};
use std::collections::{hash_map::DefaultHasher, HashMap};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

#[derive(Default, Clone)]
struct FormaPageTexCache {
    entry: Option<(u64, egui::TextureHandle)>,
}

fn cached_forma_font_bytes(workspace: &FormaWorkspace) -> Vec<Arc<Vec<u8>>> {
    static FONT_CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    workspace
        .root
        .fonts
        .iter()
        .filter_map(|f| {
            if !f.rel_path.is_empty() {
                if let Ok(guard) = cache.lock() {
                    if let Some(bytes) = guard.get(&f.rel_path) {
                        return Some(Arc::clone(bytes));
                    }
                }
                if let Ok(bytes) = std::fs::read(&f.rel_path) {
                    let arc = Arc::new(bytes);
                    if let Ok(mut guard) = cache.lock() {
                        if guard.len() >= 64 {
                            guard.clear();
                        }
                        guard.insert(f.rel_path.clone(), Arc::clone(&arc));
                    }
                    return Some(arc);
                }
            }
            let fam_key = format!("__sys:{}|{}|{}", f.family, f.weight >= 600, f.italic);
            if let Ok(guard) = cache.lock() {
                if let Some(bytes) = guard.get(&fam_key) {
                    return Some(Arc::clone(bytes));
                }
            }
            let bytes = crate::theme::with_shared_font_registry(|reg| reg.load_font_family_bytes(&f.family, f.weight >= 600, f.italic))?;
            let arc = Arc::new(bytes);
            if let Ok(mut guard) = cache.lock() {
                if guard.len() >= 64 {
                    guard.clear();
                }
                guard.insert(fam_key, Arc::clone(&arc));
            }
            Some(arc)
        })
        .collect()
}

fn page_visual_hash(
    page: &rona_core::Rona,
    pw: u32,
    ph: u32,
    rw: u32,
    rh: u32,
    bg_hex: &str,
    elements_len: usize,
    fonts: &[rona_core::FontSpec],
    asset_paths: &HashMap<Uuid, PathBuf>,
    inputs: &HashMap<String, serde_json::Value>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    page.id.hash(&mut hasher);
    pw.hash(&mut hasher);
    ph.hash(&mut hasher);
    rw.hash(&mut hasher);
    rh.hash(&mut hasher);
    bg_hex.hash(&mut hasher);
    elements_len.hash(&mut hasher);
    fonts.len().hash(&mut hasher);
    for f in fonts {
        f.family.hash(&mut hasher);
        f.rel_path.hash(&mut hasher);
        f.weight.hash(&mut hasher);
        f.italic.hash(&mut hasher);
    }
    page.children.len().hash(&mut hasher);
    for layer in &page.children {
        layer.id.hash(&mut hasher);
        layer.timing.visible.hash(&mut hasher);
        layer.placement.x.to_bits().hash(&mut hasher);
        layer.placement.y.to_bits().hash(&mut hasher);
        layer.placement.scale_x.to_bits().hash(&mut hasher);
        layer.placement.scale_y.to_bits().hash(&mut hasher);
        layer.placement.rotation_deg.to_bits().hash(&mut hasher);
        layer.placement.skew_x.to_bits().hash(&mut hasher);
        layer.placement.skew_y.to_bits().hash(&mut hasher);
        layer.placement.anchor_x.to_bits().hash(&mut hasher);
        layer.placement.anchor_y.to_bits().hash(&mut hasher);
        if let Ok(body_json) = serde_json::to_string(&layer.body) {
            body_json.hash(&mut hasher);
        }
        if let Ok(style_json) = serde_json::to_string(&layer.style) {
            style_json.hash(&mut hasher);
        }
        if let RonaBody::Image {
            asset_id: Some(aid),
            ..
        } = &layer.body
        {
            asset_paths.get(aid).hash(&mut hasher);
        }
    }
    let mut sorted_inputs: Vec<(&String, &serde_json::Value)> = inputs.iter().collect();
    sorted_inputs.sort_by(|a, b| a.0.cmp(b.0));
    sorted_inputs.len().hash(&mut hasher);
    for (k, v) in sorted_inputs {
        k.hash(&mut hasher);
        if let Ok(vj) = serde_json::to_string(v) {
            vj.hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn preview_render_size(pw: u32, ph: u32) -> (u32, u32) {
    let longest = pw.max(ph).max(1) as f32;
    let max_dim = (longest * 1.5).clamp(1920.0, 2560.0);
    let s = (max_dim / longest).min(2.0);
    (
        (pw as f32 * s).round().max(1.0) as u32,
        (ph as f32 * s).round().max(1.0) as u32,
    )
}

#[derive(Default, Clone, Copy)]
struct FormaDragState {
    layer_id: Option<Uuid>,
    is_resize: bool,
    resize_axis: u8,
    is_rotate: bool,
    start_x: f32,
    start_y: f32,
    start_sx: f32,
    start_sy: f32,
    start_rot: f32,
    start_angle: f32,
    anchor_center: Pos2,
    start_dist: f32,
    snap_x_guide: Option<f32>,
    snap_y_guide: Option<f32>,
}

#[derive(Default, Clone)]
struct FormaThumbFallbackCache {
    entries: HashMap<Uuid, (u64, egui::TextureHandle)>,
}

fn page_thumb_render_size(pw: u32, ph: u32) -> (u32, u32) {
    let longest = pw.max(ph).max(1) as f32;
    let scale = (192.0 / longest).min(1.0);
    (
        (pw as f32 * scale).round().max(16.0) as u32,
        (ph as f32 * scale).round().max(16.0) as u32,
    )
}

#[allow(clippy::too_many_arguments)]
fn resolve_page_thumbnail(
    ctx: &egui::Context,
    page: &rona_core::Rona,
    workspace: &FormaWorkspace,
    elements: &[RonaPackage],
    asset_paths: &HashMap<Uuid, PathBuf>,
    eff_inputs: &HashMap<String, serde_json::Value>,
    gpu_preview: Option<&Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>,
    font_bufs_opt: &mut Option<Vec<Arc<Vec<u8>>>>,
    fallback_cache: &mut FormaThumbFallbackCache,
    fallback_dirty: &mut bool,
) -> Option<egui::TextureId> {
    let (pw, ph, bg_hex) = page_spec(page);
    let (tw, th) = page_thumb_render_size(pw, ph);
    let hash = page_visual_hash(
        page,
        pw,
        ph,
        tw,
        th,
        bg_hex,
        elements.len(),
        &workspace.root.fonts,
        asset_paths,
        eff_inputs,
    );

    if let Some(gpu) = gpu_preview {
        let slot_name = format!("forma_page_thumb_{}", page.id);
        if let Ok(guard) = gpu.lock() {
            if let Some((tex_id, _, _)) = guard.get_cached_slot(&slot_name, hash, tw, th) {
                return Some(tex_id);
            }
        }
        let font_bufs = font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
        let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
        let plan = rona_core::evaluate_rona(page, 0.0, eff_inputs);
        let assets_store = rona_render::AssetStore::empty()
            .with_elements(elements)
            .with_asset_paths(asset_paths)
            .with_custom_fonts(&font_refs);
        if let Ok(mut guard) = gpu.lock() {
            if let Some((tex_id, _, _)) = guard.render_plan_slot(
                &slot_name,
                hash,
                &plan,
                pw,
                ph,
                tw,
                th,
                Some(bg_hex),
                &assets_store,
                None,
            ) {
                return Some(tex_id);
            }
        }
    }

    if let Some((cached_h, tex)) = fallback_cache.entries.get(&page.id) {
        if *cached_h == hash {
            return Some(tex.id());
        }
    }

    let font_bufs = font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
    let plan = rona_core::evaluate_rona(page, 0.0, eff_inputs);
    let store = rona_render::AssetStore::empty()
        .with_elements(elements)
        .with_asset_paths(asset_paths)
        .with_custom_fonts(&font_refs);
    let cfg = rona_render::RenderConfig::scaled(pw, ph, tw, th).with_background(bg_hex);
    if let Ok(rgba) = rona_render::RenderContext::new_headless(cfg)
        .and_then(|mut rctx| rctx.render_to_rgba(&plan, None, &store))
    {
        let img = egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &rgba);
        let tex = ctx.load_texture(
            format!("forma_page_thumb_{}", page.id),
            img,
            egui::TextureOptions::LINEAR,
        );
        let id = tex.id();
        fallback_cache.entries.insert(page.id, (hash, tex));
        *fallback_dirty = true;
        return Some(id);
    }

    None
}

fn commit_pen_path(ui_state: &mut FormaUiState, closed: bool, actions: &mut FormaActions) {
    if let Some((d, cx, cy, w, h)) = build_svg_path_and_bounds(&ui_state.pen_nodes, closed) {
        let fill_opt = if closed {
            Some("#6366f140".to_string())
        } else {
            None
        };
        actions.add_path = Some((
            "Path Vektor".to_string(),
            d,
            cx,
            cy,
            w,
            h,
            fill_opt,
            "#ffffff".to_string(),
            4.0,
        ));
    }
    ui_state.pen_nodes.clear();
    ui_state.pen_redo_nodes.clear();
    ui_state.active_tool = FormaCanvasTool::Select;
}

pub fn show_page_strip(
    ui: &mut egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    let page_bar = egui::Panel::bottom("forma_pages_bar")
        .exact_size(164.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::same(0)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let pages_len = workspace.pages().len();

            // 1. Toolbar Kontrol Kanvas & Zoom (tinggi 38px & ukuran tombol IconButtonSize::Medium identik dengan Timeline Reel)
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if icon_button(
                            ui,
                            Icon::MousePointer,
                            ui_state.active_tool == FormaCanvasTool::Select,
                            IconButtonSize::Medium,
                            "Pilih & geser (V)",
                        )
                        .clicked()
                        {
                            ui_state.active_tool = FormaCanvasTool::Select;
                            ui_state.pen_nodes.clear();
                            ui_state.pen_redo_nodes.clear();
                        }
                        if icon_button(
                            ui,
                            Icon::PenTool,
                            ui_state.active_tool == FormaCanvasTool::Pen,
                            IconButtonSize::Medium,
                            "Pen Tool — gambar path vektor (P)",
                        )
                        .clicked()
                        {
                            if ui_state.active_tool == FormaCanvasTool::Pen {
                                ui_state.active_tool = FormaCanvasTool::Select;
                                ui_state.pen_nodes.clear();
                                ui_state.pen_redo_nodes.clear();
                            } else {
                                ui_state.active_tool = FormaCanvasTool::Pen;
                                ui_state.pen_redo_nodes.clear();
                                actions.deselect_layer = true;
                            }
                        }

                        ui.add_space(6.0);

                        if icon_button(
                            ui,
                            Icon::Magnet,
                            workspace.snap_enabled,
                            IconButtonSize::Medium,
                            "Snap ke panduan (tahan Alt untuk abaikan)",
                        )
                        .clicked()
                        {
                            actions.toggle_snap = true;
                        }
                        if icon_button(
                            ui,
                            Icon::Grid3x3,
                            ui_state.show_grid,
                            IconButtonSize::Medium,
                            "Tampilkan grid kanvas",
                        )
                        .clicked()
                        {
                            ui_state.show_grid = !ui_state.show_grid;
                        }

                        if ui_state.active_tool == FormaCanvasTool::Pen {
                            ui.add_space(6.0);
                            if symbol_button(
                                ui,
                                if ui_state.pen_sharp_mode { "Lancip" } else { "Lengkung" },
                                ui_state.pen_sharp_mode,
                                ButtonSize::Small,
                                "Ganti mode sudut Lancip (garis lurus) / Lengkung (Bezier)",
                            )
                            .clicked()
                            {
                                ui_state.pen_sharp_mode = !ui_state.pen_sharp_mode;
                            }
                            ui.label(
                                RichText::new(format!("{} titik", ui_state.pen_nodes.len()))
                                    .size(11.5)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            if ui_state.pen_nodes.len() >= 2
                                && symbol_button(
                                    ui,
                                    "Selesai",
                                    true,
                                    ButtonSize::Small,
                                    "Simpan path terbuka (Enter)",
                                )
                                .clicked()
                            {
                                commit_pen_path(ui_state, false, actions);
                            }
                            if ui_state.pen_nodes.len() >= 3
                                && symbol_button(
                                    ui,
                                    "Tutup",
                                    false,
                                    ButtonSize::Small,
                                    "Tutup & isi path",
                                )
                                .clicked()
                            {
                                commit_pen_path(ui_state, true, actions);
                            }
                            if symbol_button(ui, "Batal", false, ButtonSize::Small, "Batal (Esc)")
                                .clicked()
                            {
                                ui_state.pen_nodes.clear();
                                ui_state.pen_redo_nodes.clear();
                                ui_state.active_tool = FormaCanvasTool::Select;
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(
                                ui,
                                Icon::Maximize,
                                false,
                                IconButtonSize::Medium,
                                "Paskan ke layar (Ctrl+0)",
                            )
                            .clicked()
                            {
                                ui_state.canvas_zoom = 1.0;
                                ui_state.canvas_pan = Vec2::ZERO;
                            }
                            if symbol_button(
                                ui,
                                "+",
                                false,
                                ButtonSize::Small,
                                "Perbesar kanvas (Ctrl++)",
                            )
                            .clicked()
                            {
                                ui_state.canvas_zoom = (ui_state.canvas_zoom + 0.15).min(5.0);
                            }
                            let pct = (ui_state.canvas_zoom * 100.0).round() as u32;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("{}%", pct))
                                            .monospace()
                                            .size(11.0)
                                            .color(theme::MUTED_FOREGROUND),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(40.0, 22.0)),
                                )
                                .on_hover_text("Reset zoom (100%)")
                                .clicked()
                            {
                                ui_state.canvas_zoom = 1.0;
                                ui_state.canvas_pan = Vec2::ZERO;
                            }
                            if symbol_button(
                                ui,
                                "−",
                                false,
                                ButtonSize::Small,
                                "Perkecil kanvas (Ctrl+-)",
                            )
                            .clicked()
                            {
                                ui_state.canvas_zoom = (ui_state.canvas_zoom - 0.15).max(0.25);
                            }
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(format!("{} halaman", pages_len))
                                    .size(11.5)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        });
                    });
                });

            let sep_rect = ui.available_rect_before_wrap();
            ui.painter().line_segment(
                [sep_rect.left_top(), sep_rect.right_top()],
                Stroke::new(1.0, theme::BORDER),
            );

            // 2. Filmstrip Preview Halaman + Kartu Tambah Halaman Besar
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
            let asset_paths: Arc<HashMap<Uuid, PathBuf>> = ui
                .ctx()
                .data(|d| {
                    d.get_temp::<Arc<HashMap<Uuid, PathBuf>>>(egui::Id::unique("rona_asset_paths"))
                })
                .unwrap_or_default();
            let gpu_preview_opt: Option<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>> = ui
                .ctx()
                .data(|d| {
                    d.get_temp::<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>(
                        egui::Id::unique("rona_zero_copy_gpu"),
                    )
                });
            let fb_cache_id = ui.scope_id().with("forma_page_thumb_fb_cache");
            let mut fb_cache = ui
                .ctx()
                .data(|d| d.get_temp::<FormaThumbFallbackCache>(fb_cache_id))
                .unwrap_or_default();
            let mut fb_dirty = false;
            let mut font_bufs_opt: Option<Vec<Arc<Vec<u8>>>> = None;
            let eff_inputs = workspace.effective_inputs();

            ui.spacing_mut().scroll = egui::style::ScrollStyle::floating();
            egui::ScrollArea::horizontal()
                .id_salt("forma_pages_strip_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let card_h = 104.0_f32;

                        for (idx, p) in workspace.pages().iter().enumerate() {
                            let active = idx == workspace.active_page_idx;
                            let (pw, ph, bg_hex) = page_spec(p);
                            let card_w = 108.0_f32;
                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(card_w, card_h),
                                egui::Sense::click(),
                            );
                            let ptr_in = ui.rect_contains_pointer(rect);
                            let hovered = resp.hovered() || ptr_in;
                            let hover_t = ui.ctx().animate_bool(resp.id, hovered);
                            let fill = if active {
                                theme::FORMA_SURFACE
                            } else {
                                theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t)
                            };
                            let border = if active {
                                theme::FORMA_INK
                            } else {
                                theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t)
                            };

                            let painter = ui.painter_at(rect);
                            painter.rect(
                                rect,
                                CornerRadius::same(theme::RADIUS_MD),
                                fill,
                                Stroke::new(if active { 1.5 } else { 1.0 }, border),
                                egui::StrokeKind::Inside,
                            );

                            // Area preview halaman real (proporsional penuh, tidak terpotong)
                            let stage = egui::Rect::from_min_max(
                                Pos2::new(rect.min.x + 6.0, rect.min.y + 6.0),
                                Pos2::new(rect.max.x - 6.0, rect.max.y - 24.0),
                            );
                            let aspect = pw as f32 / ph.max(1) as f32;
                            let (tw, th) = if stage.width() / stage.height().max(1.0) > aspect {
                                (stage.height() * aspect, stage.height())
                            } else {
                                (stage.width(), stage.width() / aspect.max(0.1))
                            };
                            let thumb_rect =
                                egui::Rect::from_center_size(stage.center(), Vec2::new(tw, th));

                            painter.rect_filled(
                                thumb_rect.translate(Vec2::new(0.0, 2.0)),
                                CornerRadius::same(3),
                                Color32::from_black_alpha(95),
                            );
                            painter.rect_filled(
                                thumb_rect,
                                CornerRadius::same(3),
                                parse_hex(bg_hex),
                            );

                            if let Some(tex_id) = resolve_page_thumbnail(
                                ui.ctx(),
                                p,
                                workspace,
                                elements,
                                &asset_paths,
                                &eff_inputs,
                                gpu_preview_opt.as_ref(),
                                &mut font_bufs_opt,
                                &mut fb_cache,
                                &mut fb_dirty,
                            ) {
                                painter.image(
                                    tex_id,
                                    thumb_rect,
                                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }

                            painter.rect_stroke(
                                thumb_rect,
                                CornerRadius::same(3),
                                Stroke::new(1.0, Color32::from_white_alpha(28)),
                                egui::StrokeKind::Inside,
                            );

                            // Badge nomor halaman di sudut kiri atas
                            let badge_rect = egui::Rect::from_min_size(
                                Pos2::new(rect.min.x + 7.0, rect.min.y + 7.0),
                                Vec2::new(18.0, 16.0),
                            );
                            painter.rect_filled(
                                badge_rect,
                                CornerRadius::same(4),
                                if active {
                                    theme::FORMA_INK
                                } else {
                                    Color32::from_rgba_unmultiplied(14, 14, 20, 215)
                                },
                            );
                            painter.text(
                                badge_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                format!("{}", idx + 1),
                                egui::FontId::proportional(9.5),
                                if active {
                                    Color32::from_rgb(0x14, 0x10, 0x1e)
                                } else {
                                    theme::FOREGROUND
                                },
                            );

                            // Nama halaman di bagian bawah kartu
                            painter.text(
                                Pos2::new(rect.center().x, rect.max.y - 12.0),
                                egui::Align2::CENTER_CENTER,
                                &p.name,
                                egui::FontId::proportional(10.5),
                                if active {
                                    theme::FOREGROUND
                                } else {
                                    theme::MUTED_FOREGROUND
                                },
                            );

                            // Aksi cepat (Gandakan & Hapus) melayang di sudut kanan atas saat hover/aktif
                            let mut action_clicked = false;
                            if hovered {
                                let dup_rect = egui::Rect::from_min_size(
                                    Pos2::new(
                                        rect.max.x - if pages_len > 1 { 42.0 } else { 23.0 },
                                        rect.min.y + 6.0,
                                    ),
                                    Vec2::splat(17.0),
                                );
                                let dup_resp = ui.interact(
                                    dup_rect,
                                    ui.scope_id().with(("page_dup", p.id)),
                                    egui::Sense::click(),
                                );
                                ui.painter().rect_filled(
                                    dup_rect,
                                    CornerRadius::same(4),
                                    if dup_resp.hovered() {
                                        theme::CONTROL_BG
                                    } else {
                                        Color32::from_rgba_unmultiplied(14, 14, 20, 220)
                                    },
                                );
                                Icon::Copy
                                    .image(10.5, theme::FOREGROUND)
                                    .paint_at(ui, egui::Rect::from_center_size(dup_rect.center(), Vec2::splat(10.5)));
                                if dup_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if dup_resp.on_hover_text("Gandakan halaman").clicked() {
                                    actions.select_page = Some(idx);
                                    actions.duplicate_page = true;
                                    action_clicked = true;
                                }

                                if pages_len > 1 {
                                    let del_rect = egui::Rect::from_min_size(
                                        Pos2::new(rect.max.x - 23.0, rect.min.y + 6.0),
                                        Vec2::splat(17.0),
                                    );
                                    let del_resp = ui.interact(
                                        del_rect,
                                        ui.scope_id().with(("page_del", p.id)),
                                        egui::Sense::click(),
                                    );
                                    ui.painter().rect_filled(
                                        del_rect,
                                        CornerRadius::same(4),
                                        if del_resp.hovered() {
                                            Color32::from_rgb(0x7f, 0x1d, 0x1d)
                                        } else {
                                            Color32::from_rgba_unmultiplied(14, 14, 20, 220)
                                        },
                                    );
                                    Icon::Trash
                                        .image(10.5, theme::FOREGROUND)
                                        .paint_at(ui, egui::Rect::from_center_size(del_rect.center(), Vec2::splat(10.5)));
                                    if del_resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if del_resp.on_hover_text("Hapus halaman").clicked() {
                                        actions.delete_page = Some(idx);
                                        action_clicked = true;
                                    }
                                }
                            }

                            if resp.hovered() && !action_clicked {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() && !action_clicked {
                                actions.select_page = Some(idx);
                            }
                        }

                        // Kartu BESAR "+ Tambah Halaman" langsung di sebelah kartu halaman terakhir
                        let add_w = 96.0_f32;
                        let (add_rect, add_resp) =
                            ui.allocate_exact_size(Vec2::new(add_w, card_h), egui::Sense::click());
                        let add_hov = add_resp.hovered();
                        let add_t = ui.ctx().animate_bool(add_resp.id, add_hov);
                        let add_bg = theme::lerp_color(theme::INPUT, theme::FORMA_SURFACE, add_t);
                        let add_border = theme::lerp_color(theme::BORDER_HOVER, theme::FORMA_INK, add_t);
                        let add_fg = theme::lerp_color(theme::MUTED_FOREGROUND, theme::FORMA_INK, add_t);

                        let ap = ui.painter_at(add_rect);
                        ap.rect(
                            add_rect,
                            CornerRadius::same(theme::RADIUS_MD),
                            add_bg,
                            Stroke::new(1.2, add_border),
                            egui::StrokeKind::Inside,
                        );
                        let plus_center = Pos2::new(add_rect.center().x, add_rect.center().y - 10.0);
                        Icon::Plus
                            .image(22.0, add_fg)
                            .paint_at(ui, egui::Rect::from_center_size(plus_center, Vec2::splat(22.0)));
                        ap.text(
                            Pos2::new(add_rect.center().x, add_rect.center().y + 18.0),
                            egui::Align2::CENTER_CENTER,
                            "Tambah",
                            egui::FontId::proportional(11.5),
                            add_fg,
                        );
                        if add_hov {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if add_resp.on_hover_text("Tambah halaman baru").clicked() {
                            actions.add_page = true;
                        }
                    });
                });

            if fb_dirty {
                ui.ctx().data_mut(|d| d.insert_temp(fb_cache_id, fb_cache));
            }
                });
        });
    theme::draw_panel_border(ui.ctx(), &page_bar.response, theme::EdgeSide::Top);
}

fn sample_cubic(p0: Pos2, c1: Pos2, c2: Pos2, p3: Pos2, steps: usize) -> Vec<Pos2> {
    let mut out = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0.x
            + 3.0 * u * u * t * c1.x
            + 3.0 * u * t * t * c2.x
            + t * t * t * p3.x;
        let y = u * u * u * p0.y
            + 3.0 * u * u * t * c1.y
            + 3.0 * u * t * t * c2.y
            + t * t * t * p3.y;
        out.push(Pos2::new(x, y));
    }
    out
}

fn build_svg_path_and_bounds(
    nodes: &[FormaPenNode],
    closed: bool,
) -> Option<(String, f32, f32, f32, f32)> {
    if nodes.len() < 2 {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    let mut include_pt = |x: f32, y: f32| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };

    for n in nodes {
        include_pt(n.pos[0], n.pos[1]);
        if let Some(hi) = n.handle_in {
            include_pt(n.pos[0] + hi[0], n.pos[1] + hi[1]);
        }
        if let Some(ho) = n.handle_out {
            include_pt(n.pos[0] + ho[0], n.pos[1] + ho[1]);
        }
    }

    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let w = (max_x - min_x).max(16.0);
    let h = (max_y - min_y).max(16.0);

    let mut d = format!("M {:.2} {:.2}", nodes[0].pos[0] - cx, nodes[0].pos[1] - cy);
    let seg_count = if closed { nodes.len() } else { nodes.len() - 1 };

    for i in 0..seg_count {
        let a = &nodes[i];
        let b = &nodes[(i + 1) % nodes.len()];
        let has_curve = a.handle_out.is_some() || b.handle_in.is_some();
        if has_curve {
            let c1 = a
                .handle_out
                .map(|ho| [a.pos[0] + ho[0] - cx, a.pos[1] + ho[1] - cy])
                .unwrap_or([a.pos[0] - cx, a.pos[1] - cy]);
            let c2 = b
                .handle_in
                .map(|hi| [b.pos[0] + hi[0] - cx, b.pos[1] + hi[1] - cy])
                .unwrap_or([b.pos[0] - cx, b.pos[1] - cy]);
            d.push_str(&format!(
                " C {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                c1[0],
                c1[1],
                c2[0],
                c2[1],
                b.pos[0] - cx,
                b.pos[1] - cy
            ));
        } else {
            d.push_str(&format!(" L {:.2} {:.2}", b.pos[0] - cx, b.pos[1] - cy));
        }
    }
    if closed {
        d.push_str(" Z");
    }

    Some((d, cx, cy, w, h))
}

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut FormaUiState,
    workspace: &FormaWorkspace,
    media_items: &[MediaItemUi],
    elements: &[RonaPackage],
    actions: &mut FormaActions,
) {
    let avail = ui.available_size();
    let (viewport_rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());

    let Some(page) = workspace.active_page() else {
        return;
    };
    let (pw, ph, bg_hex) = page_spec(page);

    // Zoom & Pan (mouse wheel, pinch, drag latar)
    let mut zoom_req: Option<(f32, Pos2)> = None;
    if let Some(mt) = ui.input(|i| i.multi_touch()) {
        if viewport_rect.contains(mt.center_pos) {
            if mt.translation_delta.length_sq() > 0.01 && ui_state.canvas_zoom > 1.0 {
                ui_state.canvas_pan += mt.translation_delta;
            }
            if (mt.zoom_delta - 1.0).abs() > 0.001 {
                zoom_req = Some((mt.zoom_delta, mt.center_pos));
            }
        }
    }
    if zoom_req.is_none() && ui.rect_contains_pointer(viewport_rect) {
        let z_delta = ui.input(|i| i.zoom_delta());
        if (z_delta - 1.0).abs() > 0.001 {
            let anchor = ui
                .ctx()
                .pointer_latest_pos()
                .unwrap_or_else(|| viewport_rect.center());
            zoom_req = Some((z_delta, anchor));
        } else {
            let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel_y.abs() > 0.01 {
                let factor = (1.0 + wheel_y * 0.003).clamp(0.75, 1.35);
                let anchor = ui
                    .ctx()
                    .pointer_latest_pos()
                    .unwrap_or_else(|| viewport_rect.center());
                zoom_req = Some((factor, anchor));
                ui.input_mut(|i| {
                    i.smooth_scroll_delta.y = 0.0;
                });
            }
        }
    }
    if let Some((factor, anchor)) = zoom_req {
        let old_zoom = ui_state.canvas_zoom.clamp(0.25, 5.0);
        let new_zoom = (old_zoom * factor).clamp(0.25, 5.0);
        if (new_zoom - old_zoom).abs() > 0.001 {
            let ratio = new_zoom / old_zoom;
            let offset = anchor - viewport_rect.center();
            ui_state.canvas_pan = offset - (offset - ui_state.canvas_pan) * ratio;
            ui_state.canvas_zoom = new_zoom;
        }
    }

    let space_pan = !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| i.key_down(egui::Key::Space));
    let pan_resp = ui.interact(
        viewport_rect,
        ui.scope_id().with("forma_canvas_pan"),
        egui::Sense::drag(),
    );
    if pan_resp.dragged() {
        ui_state.canvas_pan += pan_resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if ui.rect_contains_pointer(viewport_rect)
        && (ui.input(|i| i.pointer.middle_down())
            || (space_pan && ui.input(|i| i.pointer.primary_down())))
    {
        ui_state.canvas_pan += ui.input(|i| i.pointer.delta());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if (pan_resp.hovered() && ui_state.canvas_zoom > 1.0)
        || (ui.rect_contains_pointer(viewport_rect) && space_pan)
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    let zoom = ui_state.canvas_zoom.clamp(0.25, 5.0);
    let aspect = pw as f32 / ph.max(1) as f32;
    let max_w = (viewport_rect.width() - 48.0).max(120.0);
    let max_h = (viewport_rect.height() - 64.0).max(120.0);
    let (fit_w, fit_h) = if max_w / max_h > aspect {
        (max_h * aspect, max_h)
    } else {
        (max_w, max_w / aspect)
    };
    let canvas_w = fit_w * zoom;
    let canvas_h = fit_h * zoom;
    let scale_px = canvas_w / pw as f32;

    if zoom < 1.0 && !space_pan {
        ui_state.canvas_pan = Vec2::ZERO;
    } else {
        let max_x = (canvas_w - viewport_rect.width()).max(0.0) * 0.5 + viewport_rect.width() * 0.25;
        let max_y = (canvas_h - viewport_rect.height()).max(0.0) * 0.5 + viewport_rect.height() * 0.25;
        ui_state.canvas_pan.x = ui_state.canvas_pan.x.clamp(-max_x, max_x);
        ui_state.canvas_pan.y = ui_state.canvas_pan.y.clamp(-max_y, max_y);
    }

    let canvas_rect = egui::Rect::from_center_size(
        viewport_rect.center() + ui_state.canvas_pan,
        Vec2::new(canvas_w, canvas_h),
    );
    let painter = ui.painter_at(viewport_rect);

    painter.rect_filled(
        canvas_rect.translate(Vec2::new(0.0, 6.0)),
        CornerRadius::same(4),
        Color32::from_black_alpha(120),
    );
    painter.rect(
        canvas_rect,
        CornerRadius::same(2),
        parse_hex(bg_hex),
        Stroke::new(1.0, theme::BORDER),
        egui::StrokeKind::Inside,
    );

    let cp = painter.with_clip_rect(canvas_rect);

    let drag_id = ui.scope_id().with("forma_canvas_drag");
    let mut drag = ui
        .ctx()
        .data(|d| d.get_temp::<FormaDragState>(drag_id))
        .unwrap_or_default();

    let _ = media_items;
    let (rw, rh) = preview_render_size(pw, ph);
    let asset_paths: Arc<HashMap<Uuid, PathBuf>> = ui
        .ctx()
        .data(|d| d.get_temp::<Arc<HashMap<Uuid, PathBuf>>>(egui::Id::unique("rona_asset_paths")))
        .unwrap_or_default();

    let cache_id = ui.scope_id().with("forma_page_tex_cache");
    let mut cache = ui
        .ctx()
        .data(|d| d.get_temp::<FormaPageTexCache>(cache_id))
        .unwrap_or_default();
    let mut font_bufs_opt: Option<Vec<Arc<Vec<u8>>>> = None;

    // Render seluruh halaman aktif sebagai satu komposit GPU terpadu via rona-render
    // (identik 100% dengan export_active_page_png: resolusi penuh, rotasi, flip, fit, corner_radius, crop, stroke, shadow, filter, & blend mode)
    let eff_inputs = workspace.effective_inputs();
    let page_hash = page_visual_hash(
        page,
        pw,
        ph,
        rw,
        rh,
        bg_hex,
        elements.len(),
        &workspace.root.fonts,
        &asset_paths,
        &eff_inputs,
    );
    let gpu_preview_opt: Option<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>(egui::Id::unique(
                "rona_zero_copy_gpu",
            ))
        });

    let zero_copy_tex_id = gpu_preview_opt.and_then(|gpu| {
        let font_bufs = font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
        let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
        let plan = rona_core::evaluate_rona(page, 0.0, &eff_inputs);
        let assets_store = rona_render::AssetStore::empty()
            .with_elements(elements)
            .with_asset_paths(&asset_paths)
            .with_custom_fonts(&font_refs);
        let mut guard = gpu.lock().ok()?;
        guard
            .render_plan_slot(
                "forma_page",
                page_hash,
                &plan,
                pw,
                ph,
                rw,
                rh,
                Some(bg_hex),
                &assets_store,
                None,
            )
            .map(|(tex_id, _, _)| tex_id)
    });

    if let Some(tex_id) = zero_copy_tex_id {
        cp.image(
            tex_id,
            canvas_rect,
            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let needs_render = cache
            .entry
            .as_ref()
            .map(|(h, _)| *h != page_hash)
            .unwrap_or(true);
        if needs_render {
            let font_bufs = font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
            let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
            let plan = rona_core::evaluate_rona(page, 0.0, &eff_inputs);
            let store = rona_render::AssetStore::empty()
                .with_elements(elements)
                .with_asset_paths(&asset_paths)
                .with_custom_fonts(&font_refs);
            let cfg = rona_render::RenderConfig::scaled(pw, ph, rw, rh).with_background(bg_hex);
            if let Ok(rgba) = rona_render::RenderContext::new_headless(cfg)
                .and_then(|mut ctx| ctx.render_to_rgba(&plan, None, &store))
            {
                let img =
                    egui::ColorImage::from_rgba_unmultiplied([rw as usize, rh as usize], &rgba);
                let tex = ui.ctx().load_texture(
                    format!("forma_page_{}", page.id),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                cache.entry = Some((page_hash, tex));
                ui.ctx().data_mut(|d| d.insert_temp(cache_id, cache.clone()));
            }
        }

        if let Some((_, ref tex)) = cache.entry {
            cp.image(
                tex.id(),
                canvas_rect,
                egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }

    if ui_state.show_grid {
        let grid_col = Color32::from_white_alpha(28);
        let center_col = Color32::from_rgba_unmultiplied(
            theme::FORMA_INK.r(),
            theme::FORMA_INK.g(),
            theme::FORMA_INK.b(),
            68,
        );
        for frac in [1.0_f32 / 3.0, 2.0_f32 / 3.0] {
            let gx = canvas_rect.min.x + canvas_rect.width() * frac;
            let gy = canvas_rect.min.y + canvas_rect.height() * frac;
            cp.line_segment(
                [Pos2::new(gx, canvas_rect.min.y), Pos2::new(gx, canvas_rect.max.y)],
                Stroke::new(1.0, grid_col),
            );
            cp.line_segment(
                [Pos2::new(canvas_rect.min.x, gy), Pos2::new(canvas_rect.max.x, gy)],
                Stroke::new(1.0, grid_col),
            );
        }
        cp.line_segment(
            [
                Pos2::new(canvas_rect.center().x, canvas_rect.min.y),
                Pos2::new(canvas_rect.center().x, canvas_rect.max.y),
            ],
            Stroke::new(1.0, center_col),
        );
        cp.line_segment(
            [
                Pos2::new(canvas_rect.min.x, canvas_rect.center().y),
                Pos2::new(canvas_rect.max.x, canvas_rect.center().y),
            ],
            Stroke::new(1.0, center_col),
        );
    }

    let mut bboxes: Vec<(Uuid, egui::Rect, f32, f32, f32, f32, f32)> = Vec::new();
    for layer in &page.children {
        if !layer.timing.visible {
            continue;
        }
        let op = layer.style.opacity.clamp(0.0, 1.0);
        if op <= 0.005 {
            continue;
        }
        let (bw, bh) = if let RonaBody::Text(doc) = &layer.body {
            let font_bufs = font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
            let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
            let shown = rona_core::interpolate_template(&doc.plain_text(), &eff_inputs);
            let spec = rona_render::TextStyleSpec {
                text: &shown,
                font_family: &doc.font_family,
                font_size: doc.font_size.max(1.0),
                line_height: doc.line_height.clamp(0.7, 2.5),
                font_weight: doc.font_weight,
                italic: doc.italic,
                align: doc.align,
                wrap_width: doc.wrap_width,
                color_rgba: [255, 255, 255, 255],
            };
            let m = crate::theme::with_shared_font_registry(|reg| {
                for &b in &font_refs {
                    reg.load_font_bytes(b);
                }
                reg.measure_text(&spec)
            });
            if m.width > 1.0 && m.height > 1.0 {
                let (bg_px, bg_py) = doc
                    .background
                    .as_ref()
                    .map(|bg| (bg.padding_x * 2.0, bg.padding_y * 2.0))
                    .unwrap_or((16.0, 12.0));
                let st_pad = doc.stroke.as_ref().map(|s| s.width * 2.0).unwrap_or(0.0);
                (m.width + bg_px + st_pad, m.height + bg_py + st_pad)
            } else {
                layer_bounds(layer)
            }
        } else {
            layer_bounds(layer)
        };
        let lw = bw * layer.placement.scale_x.abs() * scale_px;
        let lh = bh * layer.placement.scale_y.abs() * scale_px;
        let lcenter = Pos2::new(
            canvas_rect.center().x + layer.placement.x * scale_px,
            canvas_rect.center().y + layer.placement.y * scale_px,
        );
        let lrect = egui::Rect::from_center_size(lcenter, Vec2::new(lw, lh));

        bboxes.push((
            layer.id,
            lrect,
            layer.placement.x,
            layer.placement.y,
            layer.placement.scale_x,
            layer.placement.scale_y,
            layer.placement.rotation_deg,
        ));
    }

    let is_pen_mode = ui_state.active_tool == FormaCanvasTool::Pen;
    let resp = ui.interact(canvas_rect, drag_id, egui::Sense::click_and_drag());

    if is_pen_mode {
        if resp.hovered() && !space_pan {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        let to_screen = |pt: [f32; 2]| -> Pos2 {
            Pos2::new(
                canvas_rect.center().x + pt[0] * scale_px,
                canvas_rect.center().y + pt[1] * scale_px,
            )
        };
        let to_canvas = |sp: Pos2| -> [f32; 2] {
            [
                (sp.x - canvas_rect.center().x) / scale_px.max(0.01),
                (sp.y - canvas_rect.center().y) / scale_px.max(0.01),
            ]
        };

        let mut finish_open = false;
        let mut finish_closed = false;

        let alt_sharp = ui.input(|i| i.modifiers.alt);
        let force_sharp = ui_state.pen_sharp_mode || alt_sharp;

        if !ui.ctx().egui_wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) && ui_state.pen_nodes.len() >= 2 {
                finish_open = true;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete)) {
                if let Some(node) = ui_state.pen_nodes.pop() {
                    ui_state.pen_redo_nodes.push(node);
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                if ui_state.pen_nodes.is_empty() {
                    ui_state.pen_redo_nodes.clear();
                    ui_state.active_tool = FormaCanvasTool::Select;
                } else {
                    ui_state.pen_nodes.clear();
                    ui_state.pen_redo_nodes.clear();
                }
            }
        }

        let ptr_latest = ui.ctx().pointer_latest_pos();
        let hovering_close_target = ui_state.pen_nodes.len() >= 3
            && ptr_latest.is_some_and(|p| to_screen(ui_state.pen_nodes[0].pos).distance(p) <= 12.0);

        if !space_pan {
            if resp.double_clicked() && ui_state.pen_nodes.len() >= 2 {
                finish_open = true;
            } else if resp.drag_started() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let close_hit = ui_state.pen_nodes.len() >= 3
                        && to_screen(ui_state.pen_nodes[0].pos).distance(pos) <= 12.0;
                    let cut_last = ui_state
                        .pen_nodes
                        .last()
                        .is_some_and(|n| n.handle_out.is_some() && to_screen(n.pos).distance(pos) <= 11.0);
                    if close_hit {
                        finish_closed = true;
                    } else if cut_last {
                        // Hanya potong handle_out agar kurva masuk sebelumnya tetap lengkung
                        if let Some(last) = ui_state.pen_nodes.last_mut() {
                            last.handle_out = None;
                        }
                    } else {
                        ui_state.pen_nodes.push(FormaPenNode {
                            pos: to_canvas(pos),
                            handle_in: None,
                            handle_out: None,
                        });
                        ui_state.pen_redo_nodes.clear();
                    }
                }
            } else if resp.dragged() && !force_sharp {
                if let (Some(pos), Some(last)) =
                    (resp.interact_pointer_pos(), ui_state.pen_nodes.last_mut())
                {
                    let cur = to_canvas(pos);
                    let dx = cur[0] - last.pos[0];
                    let dy = cur[1] - last.pos[1];
                    if dx * dx + dy * dy > 16.0 {
                        last.handle_out = Some([dx, dy]);
                        last.handle_in = Some([-dx, -dy]);
                    }
                }
            } else if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let close_hit = ui_state.pen_nodes.len() >= 3
                        && to_screen(ui_state.pen_nodes[0].pos).distance(pos) <= 12.0;
                    let cut_last = ui_state
                        .pen_nodes
                        .last()
                        .is_some_and(|n| n.handle_out.is_some() && to_screen(n.pos).distance(pos) <= 11.0);
                    if close_hit {
                        finish_closed = true;
                    } else if cut_last {
                        if let Some(last) = ui_state.pen_nodes.last_mut() {
                            last.handle_out = None;
                        }
                    } else {
                        ui_state.pen_nodes.push(FormaPenNode {
                            pos: to_canvas(pos),
                            handle_in: None,
                            handle_out: None,
                        });
                        ui_state.pen_redo_nodes.clear();
                    }
                }
            }
        }

        // Gambar pratinjau live kurva Bezier, rubber-band, handle independen, dan titik jangkar
        if !ui_state.pen_nodes.is_empty() {
            let stroke_col = theme::FORMA_INK;
            let handle_col = Color32::from_rgb(0x38, 0xbd, 0xf8);

            for i in 0..ui_state.pen_nodes.len().saturating_sub(1) {
                let a = &ui_state.pen_nodes[i];
                let b = &ui_state.pen_nodes[i + 1];
                let p0 = to_screen(a.pos);
                let p3 = to_screen(b.pos);
                if a.handle_out.is_some() || b.handle_in.is_some() {
                    let c1 = a
                        .handle_out
                        .map(|h| to_screen([a.pos[0] + h[0], a.pos[1] + h[1]]))
                        .unwrap_or(p0);
                    let c2 = b
                        .handle_in
                        .map(|h| to_screen([b.pos[0] + h[0], b.pos[1] + h[1]]))
                        .unwrap_or(p3);
                    let pts = sample_cubic(p0, c1, c2, p3, 24);
                    painter.add(egui::Shape::line(pts, Stroke::new(2.0, stroke_col)));
                } else {
                    painter.line_segment([p0, p3], Stroke::new(2.0, stroke_col));
                }
            }

            if let (Some(last), Some(ptr)) = (ui_state.pen_nodes.last(), ptr_latest) {
                if viewport_rect.contains(ptr) {
                    let p0 = to_screen(last.pos);
                    let target_pt = if hovering_close_target {
                        to_screen(ui_state.pen_nodes[0].pos)
                    } else {
                        ptr
                    };
                    let rb_col = if hovering_close_target {
                        stroke_col
                    } else {
                        Color32::from_rgba_unmultiplied(192, 132, 252, 145)
                    };
                    let first_hi = hovering_close_target
                        .then_some(ui_state.pen_nodes[0].handle_in)
                        .flatten();
                    if last.handle_out.is_some() || first_hi.is_some() {
                        let c1 = last
                            .handle_out
                            .map(|h| to_screen([last.pos[0] + h[0], last.pos[1] + h[1]]))
                            .unwrap_or(p0);
                        let c2 = first_hi
                            .map(|hi| {
                                let fp = ui_state.pen_nodes[0].pos;
                                to_screen([fp[0] + hi[0], fp[1] + hi[1]])
                            })
                            .unwrap_or(target_pt);
                        let pts = sample_cubic(p0, c1, c2, target_pt, 18);
                        painter.add(egui::Shape::line(pts, Stroke::new(1.5, rb_col)));
                    } else {
                        painter.line_segment([p0, target_pt], Stroke::new(1.5, rb_col));
                    }
                }
            }

            for (idx, n) in ui_state.pen_nodes.iter().enumerate() {
                let sp = to_screen(n.pos);
                if let Some(hi) = n.handle_in {
                    let hp_in = to_screen([n.pos[0] + hi[0], n.pos[1] + hi[1]]);
                    painter.line_segment([sp, hp_in], Stroke::new(1.0, handle_col));
                    painter.circle_filled(hp_in, 3.0, handle_col);
                }
                if let Some(ho) = n.handle_out {
                    let hp_out = to_screen([n.pos[0] + ho[0], n.pos[1] + ho[1]]);
                    painter.line_segment([sp, hp_out], Stroke::new(1.0, handle_col));
                    painter.circle_filled(hp_out, 3.0, handle_col);
                }
                let is_first = idx == 0;
                if is_first && hovering_close_target {
                    // Cincin tipis elegan saat siap menutup path (ala Figma)
                    painter.circle_stroke(sp, 7.0, Stroke::new(1.5, Color32::WHITE));
                    painter.circle(sp, 4.5, stroke_col, Stroke::new(1.5, Color32::WHITE));
                } else if n.handle_out.is_none() && n.handle_in.is_none() {
                    let r = if is_first { 4.5 } else { 3.5 };
                    let sq = egui::Rect::from_center_size(sp, Vec2::splat(r * 2.0));
                    painter.rect(
                        sq,
                        CornerRadius::same(1),
                        if is_first { stroke_col } else { Color32::WHITE },
                        Stroke::new(1.5, stroke_col),
                        egui::StrokeKind::Inside,
                    );
                } else {
                    painter.circle(
                        sp,
                        if is_first { 4.5 } else { 4.0 },
                        if is_first { stroke_col } else { Color32::WHITE },
                        Stroke::new(1.5, stroke_col),
                    );
                }
            }
        }

        if finish_closed || finish_open {
            commit_pen_path(ui_state, finish_closed, actions);
        }
    }

    let selected_locked = workspace
        .selected_layer()
        .is_some_and(|l| l.timing.locked);
    if !is_pen_mode {
    if let Some(sid) = workspace.selected_layer_id {
        if !selected_locked {
        if let Some(&(_, srect, px, py, sx, sy, cur_rot)) =
            bboxes.iter().find(|(id, _, _, _, _, _, _)| *id == sid)
        {
            let gz = draw_selection_gizmo(ui, &painter, srect, cur_rot, ("forma_gizmo", sid));
            if gz.delete_clicked {
                actions.delete_layer = Some(sid);
            }
            if gz.duplicate_clicked {
                actions.duplicate_layer = Some(sid);
            }
            if gz.rotate_resp.drag_started() {
                if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                    let cur_rot = workspace
                        .selected_layer()
                        .map(|l| l.placement.rotation_deg)
                        .unwrap_or(0.0);
                    let ang = (pos.y - srect.center().y).atan2(pos.x - srect.center().x);
                    drag = FormaDragState {
                        layer_id: Some(sid),
                        is_resize: false,
                        resize_axis: 0,
                        is_rotate: true,
                        start_x: px,
                        start_y: py,
                        start_sx: sx,
                        start_sy: sy,
                        start_rot: cur_rot,
                        start_angle: ang,
                        anchor_center: srect.center(),
                        start_dist: 1.0,
                        snap_x_guide: None,
                        snap_y_guide: None,
                    };
                }
            }
            if gz.rotate_resp.dragged() && drag.is_rotate {
                if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                    let ang = (pos.y - drag.anchor_center.y).atan2(pos.x - drag.anchor_center.x);
                    let delta_deg = (ang - drag.start_angle).to_degrees();
                    actions.update_layer_style =
                        Some((sid, None, None, Some(drag.start_rot + delta_deg), None, None));
                }
            }
            if gz.rotate_resp.drag_stopped() {
                drag.layer_id = None;
                drag.is_rotate = false;
            }
            if gz.resize_resp.drag_started() {
                if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                    drag = FormaDragState {
                        layer_id: Some(sid),
                        is_resize: true,
                        resize_axis: 0,
                        is_rotate: false,
                        start_x: px,
                        start_y: py,
                        start_sx: sx,
                        start_sy: sy,
                        start_rot: 0.0,
                        start_angle: 0.0,
                        anchor_center: srect.center(),
                        start_dist: pos.distance(srect.center()).max(8.0),
                        snap_x_guide: None,
                        snap_y_guide: None,
                    };
                }
            }
            if gz.resize_resp.dragged() && drag.is_resize && drag.resize_axis == 0 {
                if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                    let ratio = (pos.distance(drag.anchor_center).max(4.0) / drag.start_dist)
                        .clamp(0.1, 8.0);
                    actions.resize_layer = Some((sid, drag.start_sx * ratio, drag.start_sy * ratio));
                }
            }
            if gz.resize_resp.drag_stopped() {
                drag.layer_id = None;
                drag.is_resize = false;
            }

            for (edge_resp, axis) in [
                (&gz.left_resp, 1_u8),
                (&gz.right_resp, 1_u8),
                (&gz.top_resp, 2_u8),
                (&gz.bottom_resp, 2_u8),
            ] {
                if edge_resp.drag_started() {
                    if let Some(pos) = edge_resp.interact_pointer_pos() {
                        let d = crate::components::gizmo::rotated_axis_dist(
                            pos,
                            srect.center(),
                            cur_rot,
                            axis == 1,
                        )
                        .max(8.0);
                        drag = FormaDragState {
                            layer_id: Some(sid),
                            is_resize: true,
                            resize_axis: axis,
                            is_rotate: false,
                            start_x: px,
                            start_y: py,
                            start_sx: sx,
                            start_sy: sy,
                            start_rot: cur_rot,
                            start_angle: 0.0,
                            anchor_center: srect.center(),
                            start_dist: d,
                            snap_x_guide: None,
                            snap_y_guide: None,
                        };
                    }
                }
                if edge_resp.dragged() && drag.is_resize && drag.resize_axis == axis {
                    if let Some(pos) = edge_resp.interact_pointer_pos() {
                        let cur = crate::components::gizmo::rotated_axis_dist(
                            pos,
                            drag.anchor_center,
                            drag.start_rot,
                            axis == 1,
                        )
                        .max(4.0);
                        let ratio = (cur / drag.start_dist).clamp(0.1, 8.0);
                        if axis == 1 {
                            actions.resize_layer = Some((sid, drag.start_sx * ratio, drag.start_sy));
                        } else {
                            actions.resize_layer = Some((sid, drag.start_sx, drag.start_sy * ratio));
                        }
                    }
                }
                if edge_resp.drag_stopped() {
                    drag.layer_id = None;
                    drag.is_resize = false;
                    drag.resize_axis = 0;
                }
            }
        }
        }
    }

    if resp.drag_started() && !space_pan {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(&(lid, lrect, px, py, sx, sy, rot_deg)) = bboxes
                .iter()
                .rev()
                .find(|(_, r, _, _, _, _, rot)| {
                    crate::components::gizmo::hit_rotated_rect(*r, *rot, pos)
                })
            {
                actions.select_layer = Some(lid);
                let is_locked = page
                    .children
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.timing.locked);
                if !is_locked {
                drag = FormaDragState {
                    layer_id: Some(lid),
                    is_resize: false,
                    resize_axis: 0,
                    is_rotate: false,
                    start_x: px,
                    start_y: py,
                    start_sx: sx,
                    start_sy: sy,
                    start_rot: rot_deg,
                    start_angle: 0.0,
                    anchor_center: lrect.center(),
                    start_dist: 1.0,
                    snap_x_guide: None,
                    snap_y_guide: None,
                };
                }
            }
        }
    } else if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(&(lid, _, _, _, _, _, _)) = bboxes.iter().rev().find(|(_, r, _, _, _, _, rot)| {
                crate::components::gizmo::hit_rotated_rect(*r, *rot, pos)
            }) {
                actions.select_layer = Some(lid);
            } else {
                actions.deselect_layer = true;
            }
        }
    }

    if resp.dragged() {
        if let Some(lid) = drag.layer_id {
            if !drag.is_resize && !drag.is_rotate {
                if let (Some(origin), Some(cur)) = (
                    ui.input(|i| i.pointer.press_origin()),
                    resp.interact_pointer_pos(),
                ) {
                    let d = (cur - origin) / scale_px.max(0.01);
                    let mut nx = drag.start_x + d.x;
                    let mut ny = drag.start_y + d.y;
                    drag.snap_x_guide = None;
                    drag.snap_y_guide = None;

                    let bypass_snap = ui.input(|i| i.modifiers.alt);
                    if workspace.snap_enabled && !bypass_snap {
                        let threshold = (8.0 / scale_px.max(0.25)).clamp(4.0, 14.0);
                        let (hw, hh) = bboxes
                            .iter()
                            .find(|(id, _, _, _, _, _, _)| *id == lid)
                            .map(|(_, r, _, _, _, _, _)| {
                                (
                                    r.width() / scale_px.max(0.01) * 0.5,
                                    r.height() / scale_px.max(0.01) * 0.5,
                                )
                            })
                            .unwrap_or((0.0, 0.0));

                        let half_pw = pw as f32 * 0.5;
                        let half_ph = ph as f32 * 0.5;
                        let mut targets_x = vec![0.0_f32, -half_pw, half_pw];
                        let mut targets_y = vec![0.0_f32, -half_ph, half_ph];

                        for &(oid, orect, ox, oy, _, _, _) in &bboxes {
                            if oid == lid {
                                continue;
                            }
                            let ohw = orect.width() / scale_px.max(0.01) * 0.5;
                            let ohh = orect.height() / scale_px.max(0.01) * 0.5;
                            targets_x.push(ox);
                            targets_x.push(ox - ohw);
                            targets_x.push(ox + ohw);
                            targets_y.push(oy);
                            targets_y.push(oy - ohh);
                            targets_y.push(oy + ohh);
                        }

                        // Cari snap terbaik di sumbu X (pusat, kiri, kanan)
                        let mut best_dx = threshold + 1.0;
                        let mut snapped_x: Option<(f32, f32)> = None;
                        for tx in targets_x {
                            for anchor_off in [0.0_f32, -hw, hw] {
                                let err = ((nx + anchor_off) - tx).abs();
                                if err < best_dx {
                                    best_dx = err;
                                    snapped_x = Some((tx - anchor_off, tx));
                                }
                            }
                        }
                        if let Some((new_x, guide_x)) = snapped_x {
                            nx = new_x;
                            drag.snap_x_guide = Some(guide_x);
                        }

                        // Cari snap terbaik di sumbu Y (pusat, atas, bawah)
                        let mut best_dy = threshold + 1.0;
                        let mut snapped_y: Option<(f32, f32)> = None;
                        for ty in targets_y {
                            for anchor_off in [0.0_f32, -hh, hh] {
                                let err = ((ny + anchor_off) - ty).abs();
                                if err < best_dy {
                                    best_dy = err;
                                    snapped_y = Some((ty - anchor_off, ty));
                                }
                            }
                        }
                        if let Some((new_y, guide_y)) = snapped_y {
                            ny = new_y;
                            drag.snap_y_guide = Some(guide_y);
                        }
                    }
                    actions.move_layer_pos = Some((lid, nx, ny));
                }
            }
        }
    }
    if resp.drag_stopped() {
        drag.layer_id = None;
        drag.is_resize = false;
        drag.is_rotate = false;
        drag.snap_x_guide = None;
        drag.snap_y_guide = None;
    }

    // Gambar garis bantu Smart Snap saat sedang menggeser layer
    if drag.layer_id.is_some() && !drag.is_resize && !drag.is_rotate {
        let guide_stroke = Stroke::new(1.0, theme::FORMA_INK);
        if let Some(gx) = drag.snap_x_guide {
            let sx = canvas_rect.center().x + gx * scale_px;
            painter.line_segment(
                [Pos2::new(sx, canvas_rect.min.y), Pos2::new(sx, canvas_rect.max.y)],
                guide_stroke,
            );
        }
        if let Some(gy) = drag.snap_y_guide {
            let sy = canvas_rect.center().y + gy * scale_px;
            painter.line_segment(
                [Pos2::new(canvas_rect.min.x, sy), Pos2::new(canvas_rect.max.x, sy)],
                guide_stroke,
            );
        }
    }

    ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));
    }
}
