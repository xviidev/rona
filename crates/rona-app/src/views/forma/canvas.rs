use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo_with_locks;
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

struct FormaHashWriter<'a>(&'a mut DefaultHasher);
impl std::io::Write for FormaHashWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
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
    script: Option<&str>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    script.hash(&mut hasher);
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
        layer.placement.width.map(f32::to_bits).hash(&mut hasher);
        layer.placement.height.map(f32::to_bits).hash(&mut hasher);
        let _ = serde_json::to_writer(FormaHashWriter(&mut hasher), &layer.body);
        let _ = serde_json::to_writer(FormaHashWriter(&mut hasher), &layer.style);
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
        let _ = serde_json::to_writer(FormaHashWriter(&mut hasher), v);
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
    snap_rot_guide: Option<f32>,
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
    let (pw, ph, base_bg_hex) = page_spec(page);
    let bg_hex = eff_inputs
        .get("background")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| s.starts_with('#'))
        .unwrap_or(base_bg_hex);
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
        workspace.root.script.as_deref(),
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
        let plan = rona_core::evaluate_rona_with_context(page, 0.0, eff_inputs, &workspace.root.inputs, workspace.root.script.as_deref());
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
    let plan = rona_core::evaluate_rona_with_context(page, 0.0, eff_inputs, &workspace.root.inputs, workspace.root.script.as_deref());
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
                                ui_state.pen_closing_drag = false;
                            } else {
                                ui_state.active_tool = FormaCanvasTool::Pen;
                                ui_state.pen_redo_nodes.clear();
                                ui_state.pen_closing_drag = false;
                                ui_state.node_edit_layer_id = None;
                                ui_state.node_edit_nodes.clear();
                                actions.deselect_layer = true;
                            }
                        }
                        if icon_button(
                            ui,
                            Icon::Spline,
                            ui_state.active_tool == FormaCanvasTool::NodeEdit,
                            IconButtonSize::Medium,
                            "Edit Titik & Sudut — Direct Selection (A)",
                        )
                        .clicked()
                        {
                            if ui_state.active_tool == FormaCanvasTool::NodeEdit {
                                ui_state.active_tool = FormaCanvasTool::Select;
                                ui_state.node_edit_layer_id = None;
                                ui_state.node_edit_nodes.clear();
                                ui_state.node_edit_selected.clear();
                            } else if workspace.selected_layer_id.is_some() {
                                ui_state.active_tool = FormaCanvasTool::NodeEdit;
                                ui_state.pen_nodes.clear();
                                ui_state.pen_redo_nodes.clear();
                                ui_state.pen_closing_drag = false;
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
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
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

fn compute_corner_fillets(
    nodes: &[FormaPenNode],
    closed: bool,
) -> Vec<Option<([f32; 2], [f32; 2])>> {
    let n_len = nodes.len();
    let mut corner_fillet: Vec<Option<([f32; 2], [f32; 2])>> = vec![None; n_len];
    if n_len < 3 {
        return corner_fillet;
    }
    for i in 0..n_len {
        let node = &nodes[i];
        if node.corner_radius <= 0.5 || node.handle_in.is_some() || node.handle_out.is_some() {
            continue;
        }
        if !closed && (i == 0 || i + 1 == n_len) {
            continue;
        }
        let prev = &nodes[(i + n_len - 1) % n_len];
        let next = &nodes[(i + 1) % n_len];
        if prev.handle_out.is_some() || next.handle_in.is_some() {
            continue;
        }
        let v_in = [prev.pos[0] - node.pos[0], prev.pos[1] - node.pos[1]];
        let v_out = [next.pos[0] - node.pos[0], next.pos[1] - node.pos[1]];
        let len_in = (v_in[0] * v_in[0] + v_in[1] * v_in[1]).sqrt();
        let len_out = (v_out[0] * v_out[0] + v_out[1] * v_out[1]).sqrt();
        if len_in < 2.0 || len_out < 2.0 {
            continue;
        }
        let max_d = (len_in.min(len_out) * 0.48).max(0.0);
        let dist = node.corner_radius.min(max_d);
        if dist <= 0.5 {
            continue;
        }
        let p_before = [
            node.pos[0] + v_in[0] / len_in * dist,
            node.pos[1] + v_in[1] / len_in * dist,
        ];
        let p_after = [
            node.pos[0] + v_out[0] / len_out * dist,
            node.pos[1] + v_out[1] / len_out * dist,
        ];
        corner_fillet[i] = Some((p_before, p_after));
    }
    corner_fillet
}

fn node_max_corner_radius(nodes: &[FormaPenNode], idx: usize, closed: bool) -> f32 {
    let n_len = nodes.len();
    if n_len < 3 || idx >= n_len || (!closed && (idx == 0 || idx + 1 == n_len)) {
        return 0.0;
    }
    let n = &nodes[idx];
    if n.handle_in.is_some() || n.handle_out.is_some() {
        return 0.0;
    }
    let prev = &nodes[(idx + n_len - 1) % n_len];
    let next = &nodes[(idx + 1) % n_len];
    if prev.handle_out.is_some() || next.handle_in.is_some() {
        return 0.0;
    }
    let l1 = ((prev.pos[0] - n.pos[0]).hypot(prev.pos[1] - n.pos[1])).max(0.0);
    let l2 = ((next.pos[0] - n.pos[0]).hypot(next.pos[1] - n.pos[1])).max(0.0);
    (l1.min(l2) * 0.48).max(0.0)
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

    let n_len = nodes.len();
    let corner_fillet = compute_corner_fillets(nodes, closed);

    let start_pt = corner_fillet[0].map(|(_, pa)| pa).unwrap_or(nodes[0].pos);
    let mut d = format!("M {:.2} {:.2}", start_pt[0] - cx, start_pt[1] - cy);
    let seg_count = if closed { n_len } else { n_len - 1 };
    const KAPPA: f32 = 0.552_284_8;

    for i in 0..seg_count {
        let a = &nodes[i];
        let b_idx = (i + 1) % n_len;
        let b = &nodes[b_idx];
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
        } else if let Some((p_before, p_after)) = corner_fillet[b_idx] {
            d.push_str(&format!(" L {:.2} {:.2}", p_before[0] - cx, p_before[1] - cy));
            let c1 = [
                p_before[0] + (b.pos[0] - p_before[0]) * KAPPA - cx,
                p_before[1] + (b.pos[1] - p_before[1]) * KAPPA - cy,
            ];
            let c2 = [
                p_after[0] + (b.pos[0] - p_after[0]) * KAPPA - cx,
                p_after[1] + (b.pos[1] - p_after[1]) * KAPPA - cy,
            ];
            d.push_str(&format!(
                " C {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                c1[0],
                c1[1],
                c2[0],
                c2[1],
                p_after[0] - cx,
                p_after[1] - cy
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

/// Mengekstrak titik & handle yang bisa diedit ulang dari layer Path, Rect, Polygon, Ellipse, atau Circle.
fn extract_editable_nodes(layer: &rona_core::Rona) -> Option<(Vec<FormaPenNode>, bool)> {
    let cx = layer.placement.x;
    let cy = layer.placement.y;
    let sx = layer.placement.scale_x;
    let sy = layer.placement.scale_y;
    let rot = layer.placement.rotation_deg.to_radians();
    let (sin_r, cos_r) = rot.sin_cos();
    let xf = |lx: f32, ly: f32| -> [f32; 2] {
        let px = lx * sx;
        let py = ly * sy;
        [cx + px * cos_r - py * sin_r, cy + px * sin_r + py * cos_r]
    };
    let xf_vec = |vx: f32, vy: f32| -> [f32; 2] {
        let px = vx * sx;
        let py = vy * sy;
        [px * cos_r - py * sin_r, px * sin_r + py * cos_r]
    };

    match &layer.body {
        RonaBody::Rect {
            width,
            height,
            corner_radius,
            ..
        } => {
            let hw = *width * 0.5;
            let hh = *height * 0.5;
            let nodes = vec![
                FormaPenNode {
                    pos: xf(-hw, -hh),
                    handle_in: None,
                    handle_out: None,
                    corner_radius: corner_radius[0],
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(hw, -hh),
                    handle_in: None,
                    handle_out: None,
                    corner_radius: corner_radius[1],
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(hw, hh),
                    handle_in: None,
                    handle_out: None,
                    corner_radius: corner_radius[2],
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(-hw, hh),
                    handle_in: None,
                    handle_out: None,
                    corner_radius: corner_radius[3],
                    broken_handles: false,
                },
            ];
            Some((nodes, true))
        }
        RonaBody::Polygon { sides, radius, .. } => {
            let n = (*sides).max(3);
            let mut nodes = Vec::with_capacity(n as usize);
            for i in 0..n {
                let ang = (i as f32 / n as f32) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                nodes.push(FormaPenNode {
                    pos: xf(radius * ang.cos(), radius * ang.sin()),
                    handle_in: None,
                    handle_out: None,
                    corner_radius: 0.0,
                    broken_handles: false,
                });
            }
            Some((nodes, true))
        }
        RonaBody::Circle { radius, .. } => {
            let r = *radius;
            let k = r * 0.552_284_8;
            let nodes = vec![
                FormaPenNode {
                    pos: xf(0.0, -r),
                    handle_in: Some(xf_vec(-k, 0.0)),
                    handle_out: Some(xf_vec(k, 0.0)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(r, 0.0),
                    handle_in: Some(xf_vec(0.0, -k)),
                    handle_out: Some(xf_vec(0.0, k)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(0.0, r),
                    handle_in: Some(xf_vec(k, 0.0)),
                    handle_out: Some(xf_vec(-k, 0.0)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(-r, 0.0),
                    handle_in: Some(xf_vec(0.0, k)),
                    handle_out: Some(xf_vec(0.0, -k)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
            ];
            Some((nodes, true))
        }
        RonaBody::Ellipse { rx, ry, .. } => {
            let kx = *rx * 0.552_284_8;
            let ky = *ry * 0.552_284_8;
            let nodes = vec![
                FormaPenNode {
                    pos: xf(0.0, -*ry),
                    handle_in: Some(xf_vec(-kx, 0.0)),
                    handle_out: Some(xf_vec(kx, 0.0)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(*rx, 0.0),
                    handle_in: Some(xf_vec(0.0, -ky)),
                    handle_out: Some(xf_vec(0.0, ky)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(0.0, *ry),
                    handle_in: Some(xf_vec(kx, 0.0)),
                    handle_out: Some(xf_vec(-kx, 0.0)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
                FormaPenNode {
                    pos: xf(-*rx, 0.0),
                    handle_in: Some(xf_vec(0.0, ky)),
                    handle_out: Some(xf_vec(0.0, -ky)),
                    corner_radius: 0.0,
                    broken_handles: false,
                },
            ];
            Some((nodes, true))
        }
        RonaBody::Path { d, .. } => {
            let raw = d.fallback();
            let mut tokens: Vec<&str> = Vec::new();
            for part in raw.split(|c: char| c.is_whitespace() || c == ',') {
                let p = part.trim();
                if !p.is_empty() {
                    tokens.push(p);
                }
            }
            let mut nodes: Vec<FormaPenNode> = Vec::new();
            let mut closed = false;
            let mut i = 0;
            while i < tokens.len() {
                match tokens[i] {
                    "M" | "L" => {
                        if i + 2 < tokens.len() {
                            if let (Ok(x), Ok(y)) =
                                (tokens[i + 1].parse::<f32>(), tokens[i + 2].parse::<f32>())
                            {
                                nodes.push(FormaPenNode {
                                    pos: xf(x, y),
                                    handle_in: None,
                                    handle_out: None,
                                    corner_radius: 0.0,
                                    broken_handles: false,
                                });
                            }
                            i += 3;
                        } else {
                            break;
                        }
                    }
                    "C" => {
                        if i + 6 < tokens.len() {
                            if let (Ok(x1), Ok(y1), Ok(x2), Ok(y2), Ok(x), Ok(y)) = (
                                tokens[i + 1].parse::<f32>(),
                                tokens[i + 2].parse::<f32>(),
                                tokens[i + 3].parse::<f32>(),
                                tokens[i + 4].parse::<f32>(),
                                tokens[i + 5].parse::<f32>(),
                                tokens[i + 6].parse::<f32>(),
                            ) {
                                let c1_abs = xf(x1, y1);
                                let c2_abs = xf(x2, y2);
                                let p_abs = xf(x, y);
                                if let Some(prev) = nodes.last_mut() {
                                    let ho = [c1_abs[0] - prev.pos[0], c1_abs[1] - prev.pos[1]];
                                    if ho[0] * ho[0] + ho[1] * ho[1] > 0.25 {
                                        prev.handle_out = Some(ho);
                                    }
                                }
                                let hi_vec = [c2_abs[0] - p_abs[0], c2_abs[1] - p_abs[1]];
                                let hi = (hi_vec[0] * hi_vec[0] + hi_vec[1] * hi_vec[1] > 0.25)
                                    .then_some(hi_vec);
                                let closes_to_first = nodes.first().is_some_and(|f| {
                                    let dx = f.pos[0] - p_abs[0];
                                    let dy = f.pos[1] - p_abs[1];
                                    dx * dx + dy * dy < 1.0
                                });
                                if closes_to_first {
                                    if let Some(first) = nodes.first_mut() {
                                        first.handle_in = hi;
                                    }
                                } else {
                                    nodes.push(FormaPenNode {
                                        pos: p_abs,
                                        handle_in: hi,
                                        handle_out: None,
                                        corner_radius: 0.0,
                                        broken_handles: false,
                                    });
                                }
                            }
                            i += 7;
                        } else {
                            break;
                        }
                    }
                    "Z" | "z" => {
                        closed = true;
                        i += 1;
                    }
                    _ => {
                        i += 1;
                    }
                }
            }
            if closed && nodes.len() > 2 {
                let first = nodes[0].pos;
                let last = nodes[nodes.len() - 1].pos;
                if (first[0] - last[0]).hypot(first[1] - last[1]) < 1.0 {
                    if let Some(popped) = nodes.pop() {
                        if nodes[0].handle_in.is_none() {
                            nodes[0].handle_in = popped.handle_in;
                        }
                    }
                }
            }
            if nodes.len() >= 2 {
                Some((nodes, closed))
            } else {
                None
            }
        }
        _ => None,
    }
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
        egui::Sense::click_and_drag(),
    );
    if pan_resp.clicked() && workspace.selected_layer_id.is_some() {
        actions.deselect_layer = true;
    }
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
    let (rw, rh) = if drag.layer_id.is_some() {
        let longest = pw.max(ph).max(1) as f32;
        let s = (1280.0 / longest).min(1.0);
        (
            (pw as f32 * s).round().max(1.0) as u32,
            (ph as f32 * s).round().max(1.0) as u32,
        )
    } else {
        preview_render_size(pw, ph)
    };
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
    let bg_hex = eff_inputs
        .get("background")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| s.starts_with('#'))
        .unwrap_or(bg_hex);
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
        workspace.root.script.as_deref(),
    );
    let gpu_preview_opt: Option<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>> = ui
        .ctx()
        .data(|d| {
            d.get_temp::<Arc<Mutex<crate::gpu_preview::ZeroCopyGpuPreview>>>(egui::Id::unique(
                "rona_zero_copy_gpu",
            ))
        });

    let zero_copy_tex_id = gpu_preview_opt.and_then(|gpu| {
        if let Ok(guard) = gpu.lock() {
            if let Some((tex_id, _, _)) = guard.get_cached_slot("forma_page", page_hash, rw, rh) {
                return Some(tex_id);
            }
        }
        let font_bufs = font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
        let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
        let plan = rona_core::evaluate_rona_with_context(page, 0.0, &eff_inputs, &workspace.root.inputs, workspace.root.script.as_deref());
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
            let plan = rona_core::evaluate_rona_with_context(page, 0.0, &eff_inputs, &workspace.root.inputs, workspace.root.script.as_deref());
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

    let (script_page_opt, eff_inputs, script_locks) =
        if workspace.root.script.is_some() || page.script.is_some() {
            rona_core::resolve_rona_script_state(
                page,
                0.0,
                &eff_inputs,
                &workspace.root.inputs,
                workspace.root.script.as_deref(),
            )
        } else {
            (None, eff_inputs, HashMap::new())
        };
    let eval_page = script_page_opt.as_ref().unwrap_or(page);

    let mut bboxes: Vec<(Uuid, egui::Rect, f32, f32, f32, f32, f32)> = Vec::new();
    for layer in &eval_page.children {
        if !layer.timing.visible || layer.timing.locked {
            continue;
        }
        let op = layer.style.opacity.clamp(0.0, 1.0);
        if op <= 0.005 {
            continue;
        }
        let mut rx_off = 0.0_f32;
        let mut ry_off = 0.0_f32;
        let (bw, bh) = match &layer.body {
            RonaBody::Text(doc) => {
                let font_bufs =
                    font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
                let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
                let mut eval_doc = doc.clone();
                let default_rich = rona_core::RichTextFeatures::default();
                eval_doc.spans = doc
                    .spans
                    .iter()
                    .flat_map(|sp| {
                        let raw = sp.text.resolve(&eff_inputs);
                        let resolved_txt = rona_core::interpolate_template(&raw, &eff_inputs);
                        if rona_core::has_rich_text_markup(&resolved_txt) {
                            rona_core::parse_rich_text_markup(&resolved_txt, sp, &default_rich)
                        } else {
                            let mut cloned = sp.clone();
                            cloned.text = rona_core::Bindable::Static(resolved_txt);
                            vec![cloned]
                        }
                    })
                    .collect();
                crate::theme::with_shared_font_registry(|reg| {
                    for &b in &font_refs {
                        reg.load_font_bytes(b);
                    }
                    rona_render::text::layout::measure_text_doc_bounds(
                        &eval_doc,
                        layer.placement.width,
                        layer.placement.height,
                        reg,
                    )
                })
            }
            RonaBody::ComponentRef { target_id, .. } => {
                if let Some(el) = elements.iter().find(|e| e.manifest.id == *target_id) {
                    let cw = el.manifest.canvas.width.max(1) as f32;
                    let ch = el.manifest.canvas.height.max(1) as f32;
                    let (ox, oy) = el.root.placement.resolve_offset_in(pw as f32, ph as f32);
                    rx_off = ox;
                    ry_off = oy;
                    let ratio_scale = el.root.placement.resolve_scale_in(cw, pw as f32);
                    (cw * ratio_scale, ch * ratio_scale)
                } else {
                    layer_bounds(layer)
                }
            }
            _ => layer_bounds(layer),
        };
        let lw = (bw * layer.placement.scale_x.abs() * scale_px).max(16.0);
        let lh = (bh * layer.placement.scale_y.abs() * scale_px).max(16.0);
        let lcenter = Pos2::new(
            canvas_rect.center().x + (layer.placement.x + rx_off) * scale_px,
            canvas_rect.center().y + (layer.placement.y + ry_off) * scale_px,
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
                        // Jangan langsung tutup saat mouse ditekan: izinkan user menarik handle kurva penutup sampai mouse dilepas
                        ui_state.pen_closing_drag = true;
                    } else if cut_last {
                        // Hanya potong handle_out agar kurva masuk sebelumnya tetap lengkung
                        if let Some(last) = ui_state.pen_nodes.last_mut() {
                            last.handle_out = None;
                        }
                    } else {
                        ui_state.pen_closing_drag = false;
                        ui_state.pen_nodes.push(FormaPenNode {
                            pos: to_canvas(pos),
                            handle_in: None,
                            handle_out: None,
                            corner_radius: 0.0,
                            broken_handles: false,
                        });
                        ui_state.pen_redo_nodes.clear();
                    }
                }
            } else if resp.dragged() {
                if ui_state.pen_closing_drag {
                    if let (Some(pos), Some(first)) =
                        (resp.interact_pointer_pos(), ui_state.pen_nodes.first_mut())
                    {
                        let cur = to_canvas(pos);
                        let dx = cur[0] - first.pos[0];
                        let dy = cur[1] - first.pos[1];
                        if dx * dx + dy * dy > 12.0 {
                            first.handle_in = Some([-dx, -dy]);
                            if !alt_sharp {
                                first.handle_out = Some([dx, dy]);
                            }
                        }
                    }
                } else if !force_sharp {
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
                }
            } else if resp.drag_stopped() && ui_state.pen_closing_drag {
                ui_state.pen_closing_drag = false;
                finish_closed = true;
            } else if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let close_hit = ui_state.pen_nodes.len() >= 3
                        && to_screen(ui_state.pen_nodes[0].pos).distance(pos) <= 12.0;
                    let cut_last = ui_state
                        .pen_nodes
                        .last()
                        .is_some_and(|n| n.handle_out.is_some() && to_screen(n.pos).distance(pos) <= 11.0);
                    if close_hit {
                        ui_state.pen_closing_drag = false;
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
                            corner_radius: 0.0,
                            broken_handles: false,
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
                    let closing_preview = hovering_close_target || ui_state.pen_closing_drag;
                    let target_pt = if closing_preview {
                        to_screen(ui_state.pen_nodes[0].pos)
                    } else {
                        ptr
                    };
                    let rb_col = if closing_preview {
                        stroke_col
                    } else {
                        Color32::from_rgba_unmultiplied(192, 132, 252, 145)
                    };
                    let first_hi = closing_preview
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
            ui_state.pen_closing_drag = false;
            commit_pen_path(ui_state, finish_closed, actions);
        }
    }

    // Mode Edit Titik & Live Corner Radius (Direct Selection / shortcut A / double-click Path atau Shape)
    let is_node_edit_mode = ui_state.active_tool == FormaCanvasTool::NodeEdit;
    if is_node_edit_mode {
        let to_canvas = |p: Pos2| -> [f32; 2] {
            [
                (p.x - canvas_rect.center().x) / scale_px.max(0.01),
                (p.y - canvas_rect.center().y) / scale_px.max(0.01),
            ]
        };
        let to_screen = |c: [f32; 2]| -> Pos2 {
            Pos2::new(
                canvas_rect.center().x + c[0] * scale_px,
                canvas_rect.center().y + c[1] * scale_px,
            )
        };

        if let Some(layer) = workspace.selected_layer() {
            if ui_state.node_edit_layer_id != Some(layer.id) || ui_state.node_edit_nodes.is_empty() {
                if let Some((nodes, closed)) = extract_editable_nodes(layer) {
                    ui_state.node_edit_layer_id = Some(layer.id);
                    ui_state.node_edit_nodes = nodes;
                    ui_state.node_edit_closed = closed;
                    ui_state.node_edit_selected.clear();
                } else {
                    ui_state.active_tool = FormaCanvasTool::Select;
                }
            }
        } else {
            ui_state.active_tool = FormaCanvasTool::Select;
            ui_state.node_edit_layer_id = None;
            ui_state.node_edit_nodes.clear();
            ui_state.node_edit_selected.clear();
        }

        if ui_state.active_tool == FormaCanvasTool::NodeEdit && !ui_state.node_edit_nodes.is_empty() {
            let mut nodes_changed = false;
            let mut node_hud: Option<(Pos2, String)> = None;
            let alt_down = ui.input(|i| i.modifiers.alt);
            let shift_down = ui.input(|i| i.modifiers.shift);

            let total_n = ui_state.node_edit_nodes.len();
            ui_state.node_edit_selected.retain(|&i| i < total_n);

            if !ui.ctx().egui_wants_keyboard_input() {
                if ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) {
                    ui_state.active_tool = FormaCanvasTool::Select;
                    ui_state.node_edit_layer_id = None;
                    ui_state.node_edit_nodes.clear();
                    ui_state.node_edit_selected.clear();
                } else if ui.input(|i| (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::A)) {
                    ui_state.node_edit_selected = (0..ui_state.node_edit_nodes.len()).collect();
                } else if ui.input(|i| {
                    i.key_pressed(egui::Key::Backspace) || i.key_pressed(egui::Key::Delete)
                }) {
                    if !ui_state.node_edit_selected.is_empty() {
                        let mut to_del = ui_state.node_edit_selected.clone();
                        to_del.sort_unstable();
                        to_del.dedup();
                        for &del_i in to_del.iter().rev() {
                            if ui_state.node_edit_nodes.len() > 2 && del_i < ui_state.node_edit_nodes.len() {
                                ui_state.node_edit_nodes.remove(del_i);
                                nodes_changed = true;
                            }
                        }
                        ui_state.node_edit_selected.clear();
                    }
                }
            }

            let ne_drag_id = ui.scope_id().with("forma_node_edit_drag");
            let mut active_drag: Option<(usize, u8, [f32; 2])> =
                ui.ctx().data(|d| d.get_temp::<Option<(usize, u8, [f32; 2])>>(ne_drag_id)).flatten();

            let stroke_col = theme::FORMA_INK;
            let handle_col = Color32::from_rgb(0x38, 0xbd, 0xf8);
            let corner_col = Color32::from_rgb(0xf5, 0x9e, 0x0b);
            let n_len = ui_state.node_edit_nodes.len();
            let closed = ui_state.node_edit_closed;

            let fillets = compute_corner_fillets(&ui_state.node_edit_nodes, closed);
            const KAPPA_WF: f32 = 0.552_284_8;
            let seg_count = if closed { n_len } else { n_len.saturating_sub(1) };
            let mut insert_at: Option<(usize, [f32; 2])> = None;
            for i in 0..seg_count {
                let a = ui_state.node_edit_nodes[i];
                let b_idx = (i + 1) % n_len;
                let b = ui_state.node_edit_nodes[b_idx];
                let p0 = to_screen(fillets[i].map(|(_, pa)| pa).unwrap_or(a.pos));
                let p3_end = fillets[b_idx].map(|(pb, _)| pb).unwrap_or(b.pos);
                let p3 = to_screen(p3_end);
                let mid = if a.handle_out.is_some() || b.handle_in.is_some() {
                    let c1 = a
                        .handle_out
                        .map(|h| to_screen([a.pos[0] + h[0], a.pos[1] + h[1]]))
                        .unwrap_or(p0);
                    let c2 = b
                        .handle_in
                        .map(|h| to_screen([b.pos[0] + h[0], b.pos[1] + h[1]]))
                        .unwrap_or(p3);
                    let pts = sample_cubic(p0, c1, c2, p3, 20);
                    let m = pts[pts.len() / 2];
                    painter.add(egui::Shape::line(pts, Stroke::new(1.5, stroke_col)));
                    m
                } else {
                    painter.line_segment([p0, p3], Stroke::new(1.5, stroke_col));
                    if let Some((pb, pa)) = fillets[b_idx] {
                        let c1 = to_screen([
                            pb[0] + (b.pos[0] - pb[0]) * KAPPA_WF,
                            pb[1] + (b.pos[1] - pb[1]) * KAPPA_WF,
                        ]);
                        let c2 = to_screen([
                            pa[0] + (b.pos[0] - pa[0]) * KAPPA_WF,
                            pa[1] + (b.pos[1] - pa[1]) * KAPPA_WF,
                        ]);
                        let fpts = sample_cubic(to_screen(pb), c1, c2, to_screen(pa), 12);
                        painter.add(egui::Shape::line(fpts, Stroke::new(1.6, corner_col)));
                    }
                    Pos2::new((p0.x + p3.x) * 0.5, (p0.y + p3.y) * 0.5)
                };

                let mid_rect = egui::Rect::from_center_size(mid, Vec2::splat(11.0));
                let mid_resp = ui.interact(
                    mid_rect,
                    ui.scope_id().with(("forma_ne_mid", i)),
                    egui::Sense::click(),
                );
                if mid_resp.hovered() {
                    painter.circle(mid, 4.5, stroke_col, Stroke::new(1.2, Color32::WHITE));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                } else {
                    painter.circle_filled(mid, 2.5, stroke_col.linear_multiply(0.55));
                }
                if mid_resp.on_hover_text("Klik untuk menambah titik").clicked() {
                    insert_at = Some((i + 1, to_canvas(mid)));
                }
            }
            if let Some((idx, pos)) = insert_at {
                ui_state.node_edit_nodes.insert(
                    idx,
                    FormaPenNode {
                        pos,
                        handle_in: None,
                        handle_out: None,
                        corner_radius: 0.0,
                        broken_handles: false,
                    },
                );
                ui_state.node_edit_selected = vec![idx];
                nodes_changed = true;
            }

            let cur_len = ui_state.node_edit_nodes.len();
            for idx in 0..cur_len {
                let n = ui_state.node_edit_nodes[idx];
                let sp = to_screen(n.pos);
                let is_sel = ui_state.node_edit_selected.contains(&idx);

                if let Some(hi) = n.handle_in {
                    let hp = to_screen([n.pos[0] + hi[0], n.pos[1] + hi[1]]);
                    painter.line_segment([sp, hp], Stroke::new(1.0, handle_col));
                    painter.circle(hp, 4.0, handle_col, Stroke::new(1.0, Color32::WHITE));
                    let h_resp = ui.interact(
                        egui::Rect::from_center_size(hp, Vec2::splat(16.0)),
                        ui.scope_id().with(("forma_ne_hi", idx)),
                        egui::Sense::drag(),
                    );
                    if h_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if h_resp.drag_started() {
                        let c = h_resp.interact_pointer_pos().map(to_canvas).unwrap_or(n.pos);
                        active_drag = Some((idx, 1, c));
                        if !is_sel {
                            ui_state.node_edit_selected = vec![idx];
                        }
                    }
                    if h_resp.dragged() && matches!(active_drag, Some((d_i, 1, _)) if d_i == idx) {
                        if let Some(p) = h_resp.interact_pointer_pos() {
                            let c = to_canvas(p);
                            let dx = c[0] - ui_state.node_edit_nodes[idx].pos[0];
                            let dy = c[1] - ui_state.node_edit_nodes[idx].pos[1];
                            ui_state.node_edit_nodes[idx].handle_in = Some([dx, dy]);
                            if alt_down {
                                ui_state.node_edit_nodes[idx].broken_handles = true;
                            }
                            if !alt_down && !ui_state.node_edit_nodes[idx].broken_handles {
                                ui_state.node_edit_nodes[idx].handle_out = Some([-dx, -dy]);
                            }
                            nodes_changed = true;
                        }
                    }
                    if h_resp.drag_stopped() {
                        active_drag = None;
                    }
                }

                if let Some(ho) = n.handle_out {
                    let hp = to_screen([n.pos[0] + ho[0], n.pos[1] + ho[1]]);
                    painter.line_segment([sp, hp], Stroke::new(1.0, handle_col));
                    painter.circle(hp, 4.0, handle_col, Stroke::new(1.0, Color32::WHITE));
                    let h_resp = ui.interact(
                        egui::Rect::from_center_size(hp, Vec2::splat(16.0)),
                        ui.scope_id().with(("forma_ne_ho", idx)),
                        egui::Sense::drag(),
                    );
                    if h_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if h_resp.drag_started() {
                        let c = h_resp.interact_pointer_pos().map(to_canvas).unwrap_or(n.pos);
                        active_drag = Some((idx, 2, c));
                        if !is_sel {
                            ui_state.node_edit_selected = vec![idx];
                        }
                    }
                    if h_resp.dragged() && matches!(active_drag, Some((d_i, 2, _)) if d_i == idx) {
                        if let Some(p) = h_resp.interact_pointer_pos() {
                            let c = to_canvas(p);
                            let dx = c[0] - ui_state.node_edit_nodes[idx].pos[0];
                            let dy = c[1] - ui_state.node_edit_nodes[idx].pos[1];
                            ui_state.node_edit_nodes[idx].handle_out = Some([dx, dy]);
                            if alt_down {
                                ui_state.node_edit_nodes[idx].broken_handles = true;
                            }
                            if !alt_down && !ui_state.node_edit_nodes[idx].broken_handles {
                                ui_state.node_edit_nodes[idx].handle_in = Some([-dx, -dy]);
                            }
                            nodes_changed = true;
                        }
                    }
                    if h_resp.drag_stopped() {
                        active_drag = None;
                    }
                }

                let a_resp = ui.interact(
                    egui::Rect::from_center_size(sp, Vec2::splat(15.0)),
                    ui.scope_id().with(("forma_ne_pt", idx)),
                    egui::Sense::click_and_drag(),
                );
                if a_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
                }
                if a_resp.double_clicked() {
                    let targets: Vec<usize> = if ui_state.node_edit_selected.contains(&idx) {
                        ui_state.node_edit_selected.clone()
                    } else {
                        ui_state.node_edit_selected = vec![idx];
                        vec![idx]
                    };
                    for t_i in targets {
                        if t_i >= cur_len {
                            continue;
                        }
                        if ui_state.node_edit_nodes[t_i].handle_in.is_some()
                            || ui_state.node_edit_nodes[t_i].handle_out.is_some()
                        {
                            ui_state.node_edit_nodes[t_i].handle_in = None;
                            ui_state.node_edit_nodes[t_i].handle_out = None;
                            ui_state.node_edit_nodes[t_i].broken_handles = false;
                        } else {
                            let prev = ui_state.node_edit_nodes[(t_i + cur_len - 1) % cur_len].pos;
                            let next = ui_state.node_edit_nodes[(t_i + 1) % cur_len].pos;
                            let tx = (next[0] - prev[0]) * 0.18;
                            let ty = (next[1] - prev[1]) * 0.18;
                            ui_state.node_edit_nodes[t_i].handle_in = Some([-tx, -ty]);
                            ui_state.node_edit_nodes[t_i].handle_out = Some([tx, ty]);
                            ui_state.node_edit_nodes[t_i].corner_radius = 0.0;
                            ui_state.node_edit_nodes[t_i].broken_handles = false;
                        }
                    }
                    nodes_changed = true;
                } else if a_resp.clicked() {
                    if shift_down {
                        if let Some(pos) = ui_state.node_edit_selected.iter().position(|&s| s == idx) {
                            ui_state.node_edit_selected.remove(pos);
                        } else {
                            ui_state.node_edit_selected.push(idx);
                        }
                    } else {
                        ui_state.node_edit_selected = vec![idx];
                    }
                    if alt_down {
                        if ui_state.node_edit_nodes[idx].handle_in.is_some()
                            || ui_state.node_edit_nodes[idx].handle_out.is_some()
                        {
                            ui_state.node_edit_nodes[idx].handle_in = None;
                            ui_state.node_edit_nodes[idx].handle_out = None;
                            ui_state.node_edit_nodes[idx].broken_handles = false;
                        } else {
                            let prev = ui_state.node_edit_nodes[(idx + cur_len - 1) % cur_len].pos;
                            let next = ui_state.node_edit_nodes[(idx + 1) % cur_len].pos;
                            let tx = (next[0] - prev[0]) * 0.18;
                            let ty = (next[1] - prev[1]) * 0.18;
                            ui_state.node_edit_nodes[idx].handle_in = Some([-tx, -ty]);
                            ui_state.node_edit_nodes[idx].handle_out = Some([tx, ty]);
                            ui_state.node_edit_nodes[idx].corner_radius = 0.0;
                            ui_state.node_edit_nodes[idx].broken_handles = false;
                        }
                        nodes_changed = true;
                    }
                }
                if a_resp.drag_started() {
                    let start_c = a_resp.interact_pointer_pos().map(to_canvas).unwrap_or(n.pos);
                    if !ui_state.node_edit_selected.contains(&idx) {
                        if shift_down {
                            ui_state.node_edit_selected.push(idx);
                        } else {
                            ui_state.node_edit_selected = vec![idx];
                        }
                    }
                    active_drag = Some((idx, 0, start_c));
                }
                if a_resp.dragged() {
                    if let Some((d_i, 0, last_c)) = active_drag {
                        if d_i == idx {
                            if let Some(p) = a_resp.interact_pointer_pos() {
                                let cur_c = to_canvas(p);
                                let dx = cur_c[0] - last_c[0];
                                let dy = cur_c[1] - last_c[1];
                                if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
                                    let move_ids = if ui_state.node_edit_selected.contains(&idx) {
                                        ui_state.node_edit_selected.clone()
                                    } else {
                                        vec![idx]
                                    };
                                    for m_i in move_ids {
                                        if m_i < ui_state.node_edit_nodes.len() {
                                            ui_state.node_edit_nodes[m_i].pos[0] += dx;
                                            ui_state.node_edit_nodes[m_i].pos[1] += dy;
                                        }
                                    }
                                    active_drag = Some((idx, 0, cur_c));
                                    let pos = ui_state.node_edit_nodes[idx].pos;
                                    let sel_cnt = ui_state.node_edit_selected.len();
                                    let hud_txt = if sel_cnt > 1 {
                                        format!("{} titik  ({:.0}, {:.0})", sel_cnt, pos[0], pos[1])
                                    } else {
                                        format!("X: {:.0}  Y: {:.0}", pos[0], pos[1])
                                    };
                                    node_hud = Some((sp + Vec2::new(0.0, -20.0), hud_txt));
                                    nodes_changed = true;
                                }
                            }
                        }
                    }
                }
                if a_resp.drag_stopped() {
                    active_drag = None;
                }

                let max_r = node_max_corner_radius(&ui_state.node_edit_nodes, idx, closed);
                if max_r > 1.0 {
                    let prev = ui_state.node_edit_nodes[(idx + cur_len - 1) % cur_len].pos;
                    let next = ui_state.node_edit_nodes[(idx + 1) % cur_len].pos;
                    let v1 = [prev[0] - n.pos[0], prev[1] - n.pos[1]];
                    let v2 = [next[0] - n.pos[0], next[1] - n.pos[1]];
                    let l1 = (v1[0] * v1[0] + v1[1] * v1[1]).sqrt().max(1.0);
                    let l2 = (v2[0] * v2[0] + v2[1] * v2[1]).sqrt().max(1.0);
                    let bx = v1[0] / l1 + v2[0] / l2;
                    let by = v1[1] / l1 + v2[1] / l2;
                    let blen = (bx * bx + by * by).sqrt();
                    if blen > 0.12 {
                        let ux = bx / blen;
                        let uy = by / blen;
                        let base_off = (18.0 / scale_px.max(0.25)).min(max_r * 0.65);
                        let offset_canvas = (base_off + n.corner_radius * 0.75).min(max_r * 1.15);
                        let dot_pos = to_screen([
                            n.pos[0] + ux * offset_canvas,
                            n.pos[1] + uy * offset_canvas,
                        ]);
                        let dot_r = if is_sel || n.corner_radius > 0.5 { 4.5 } else { 3.6 };
                        painter.circle(dot_pos, dot_r, Color32::WHITE, Stroke::new(1.5, corner_col));
                        painter.circle_filled(dot_pos, 1.8, corner_col);
                        let c_resp = ui.interact(
                            egui::Rect::from_center_size(dot_pos, Vec2::splat(16.0)),
                            ui.scope_id().with(("forma_ne_rad", idx)),
                            egui::Sense::drag(),
                        );
                        if c_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                        }
                        if c_resp.drag_started() {
                            let start_c = c_resp.interact_pointer_pos().map(to_canvas).unwrap_or(n.pos);
                            active_drag = Some((idx, 3, start_c));
                            if !ui_state.node_edit_selected.contains(&idx) {
                                ui_state.node_edit_selected = vec![idx];
                            }
                        }
                        if c_resp.dragged() && matches!(active_drag, Some((d_i, 3, _)) if d_i == idx) {
                            if let Some(p) = c_resp.interact_pointer_pos() {
                                let c = to_canvas(p);
                                let proj = (c[0] - n.pos[0]) * ux + (c[1] - n.pos[1]) * uy;
                                let new_r = (proj - base_off * 0.85).clamp(0.0, max_r);
                                let targets: Vec<usize> = if ui_state.node_edit_selected.contains(&idx) {
                                    ui_state.node_edit_selected.clone()
                                } else {
                                    vec![idx]
                                };
                                let mut applied_cnt = 0usize;
                                for t_i in targets {
                                    let t_max = node_max_corner_radius(&ui_state.node_edit_nodes, t_i, closed);
                                    if t_max > 1.0 {
                                        ui_state.node_edit_nodes[t_i].corner_radius = new_r.min(t_max);
                                        applied_cnt += 1;
                                    }
                                }
                                let hud_lbl = if applied_cnt > 1 {
                                    format!("Radius: {:.0}px ({} sudut)", new_r, applied_cnt)
                                } else {
                                    format!("Radius: {:.0}px", new_r)
                                };
                                node_hud = Some((dot_pos + Vec2::new(0.0, -20.0), hud_lbl));
                                nodes_changed = true;
                            }
                        }
                        if c_resp.drag_stopped() {
                            active_drag = None;
                        }
                    }
                }

                let fill_c = if is_sel { stroke_col } else { Color32::WHITE };
                let ring_c = if is_sel { Color32::WHITE } else { stroke_col };
                let hovered_pt = a_resp.hovered();
                if n.handle_in.is_none() && n.handle_out.is_none() {
                    let sz = if is_sel || hovered_pt { 9.5 } else { 8.0 };
                    let sq = egui::Rect::from_center_size(sp, Vec2::splat(sz));
                    painter.rect(
                        sq,
                        CornerRadius::same(1),
                        fill_c,
                        Stroke::new(1.6, ring_c),
                        egui::StrokeKind::Inside,
                    );
                } else {
                    let r_pt = if is_sel || hovered_pt { 5.2 } else { 4.4 };
                    let pt_ring = if n.broken_handles { corner_col } else { ring_c };
                    painter.circle(sp, r_pt, fill_c, Stroke::new(1.6, pt_ring));
                }
            }

            // Floating NodeEdit Toolbar
            let tb_top = Pos2::new(viewport_rect.center().x, viewport_rect.min.y + 14.0);
            egui::Area::new(ui.scope_id().with("forma_node_edit_toolbar"))
                .pivot(egui::Align2::CENTER_TOP)
                .fixed_pos(tb_top)
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(18, 18, 24, 238))
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let sel_count = ui_state.node_edit_selected.len();
                                let sel_lbl = if sel_count == 0 {
                                    "Semua titik aktif (Shift+Klik multi-pilih)".to_string()
                                } else {
                                    format!("{} titik dipilih", sel_count)
                                };
                                ui.label(
                                    RichText::new(sel_lbl)
                                        .size(11.0)
                                        .color(theme::MUTED_FOREGROUND),
                                );

                                let op_targets: Vec<usize> = if ui_state.node_edit_selected.is_empty() {
                                    (0..ui_state.node_edit_nodes.len()).collect()
                                } else {
                                    ui_state.node_edit_selected.clone()
                                };

                                ui.separator();

                                if ui
                                    .add(egui::Button::new(RichText::new("Lancip").size(11.0)).corner_radius(CornerRadius::same(6)))
                                    .on_hover_text("Ubah sudut menjadi lancip (hapus handle kurva)")
                                    .clicked()
                                {
                                    for &t_i in &op_targets {
                                        if let Some(nd) = ui_state.node_edit_nodes.get_mut(t_i) {
                                            nd.handle_in = None;
                                            nd.handle_out = None;
                                            nd.corner_radius = 0.0;
                                            nd.broken_handles = false;
                                        }
                                    }
                                    nodes_changed = true;
                                }

                                if ui
                                    .add(egui::Button::new(RichText::new("Halus").size(11.0)).corner_radius(CornerRadius::same(6)))
                                    .on_hover_text("Ubah sudut menjadi kurva halus simetris")
                                    .clicked()
                                {
                                    let len_now = ui_state.node_edit_nodes.len();
                                    for &t_i in &op_targets {
                                        if t_i < len_now && len_now >= 2 {
                                            let prev = ui_state.node_edit_nodes[(t_i + len_now - 1) % len_now].pos;
                                            let next = ui_state.node_edit_nodes[(t_i + 1) % len_now].pos;
                                            let tx = (next[0] - prev[0]) * 0.18;
                                            let ty = (next[1] - prev[1]) * 0.18;
                                            let nd = &mut ui_state.node_edit_nodes[t_i];
                                            nd.handle_in = Some([-tx, -ty]);
                                            nd.handle_out = Some([tx, ty]);
                                            nd.corner_radius = 0.0;
                                            nd.broken_handles = false;
                                        }
                                    }
                                    nodes_changed = true;
                                }

                                if ui
                                    .add(egui::Button::new(RichText::new("Terpisah").size(11.0)).corner_radius(CornerRadius::same(6)))
                                    .on_hover_text("Pisahkan handle masuk & keluar agar bebas diatur masing-masing")
                                    .clicked()
                                {
                                    let len_now = ui_state.node_edit_nodes.len();
                                    for &t_i in &op_targets {
                                        if t_i < len_now && len_now >= 2 {
                                            let prev = ui_state.node_edit_nodes[(t_i + len_now - 1) % len_now].pos;
                                            let next = ui_state.node_edit_nodes[(t_i + 1) % len_now].pos;
                                            let nd = &mut ui_state.node_edit_nodes[t_i];
                                            if nd.handle_in.is_none() && nd.handle_out.is_none() {
                                                let tx = (next[0] - prev[0]) * 0.18;
                                                let ty = (next[1] - prev[1]) * 0.18;
                                                nd.handle_in = Some([-tx, -ty]);
                                                nd.handle_out = Some([tx, ty]);
                                            }
                                            nd.corner_radius = 0.0;
                                            nd.broken_handles = true;
                                        }
                                    }
                                    nodes_changed = true;
                                }

                                ui.separator();

                                let mut sharp_targets: Vec<(usize, f32)> = Vec::new();
                                for &t_i in &op_targets {
                                    let mr = node_max_corner_radius(&ui_state.node_edit_nodes, t_i, closed);
                                    if mr > 1.0 {
                                        sharp_targets.push((t_i, mr));
                                    }
                                }
                                let max_allowed_r = sharp_targets
                                    .iter()
                                    .map(|(_, mr)| *mr)
                                    .fold(0.0_f32, f32::max);
                                let mut cur_rad = if sharp_targets.is_empty() {
                                    0.0
                                } else {
                                    sharp_targets
                                        .iter()
                                        .map(|(i, _)| ui_state.node_edit_nodes[*i].corner_radius)
                                        .sum::<f32>()
                                        / sharp_targets.len() as f32
                                };
                                ui.add_enabled_ui(!sharp_targets.is_empty(), |ui| {
                                    ui.label(RichText::new("Radius").size(11.0).color(theme::MUTED_FOREGROUND));
                                    let r_resp = ui.add(
                                        egui::DragValue::new(&mut cur_rad)
                                            .range(0.0..=max_allowed_r.max(1.0))
                                            .speed(0.5)
                                            .suffix(" px")
                                            .max_decimals(0),
                                    );
                                    if r_resp.changed() {
                                        for (t_i, mr) in &sharp_targets {
                                            ui_state.node_edit_nodes[*t_i].corner_radius = cur_rad.clamp(0.0, *mr);
                                        }
                                        nodes_changed = true;
                                    }
                                });

                                ui.separator();

                                let can_del = !ui_state.node_edit_selected.is_empty()
                                    && ui_state.node_edit_nodes.len() > 2;
                                ui.add_enabled_ui(can_del, |ui| {
                                    if ui
                                        .add(egui::Button::new(RichText::new("Hapus").size(11.0)).corner_radius(CornerRadius::same(6)))
                                        .clicked()
                                    {
                                        let mut to_del = ui_state.node_edit_selected.clone();
                                        to_del.sort_unstable();
                                        to_del.dedup();
                                        for &del_i in to_del.iter().rev() {
                                            if ui_state.node_edit_nodes.len() > 2 && del_i < ui_state.node_edit_nodes.len() {
                                                ui_state.node_edit_nodes.remove(del_i);
                                                nodes_changed = true;
                                            }
                                        }
                                        ui_state.node_edit_selected.clear();
                                    }
                                });

                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Selesai").size(11.0).strong().color(Color32::WHITE))
                                            .fill(theme::FORMA_INK)
                                            .corner_radius(CornerRadius::same(6)),
                                    )
                                    .clicked()
                                {
                                    ui_state.active_tool = FormaCanvasTool::Select;
                                    ui_state.node_edit_layer_id = None;
                                    ui_state.node_edit_nodes.clear();
                                    ui_state.node_edit_selected.clear();
                                }
                            });
                        });
                });

            if let Some((hud_pos, label)) = node_hud {
                let galley =
                    painter.layout_no_wrap(label, egui::FontId::monospace(10.0), Color32::WHITE);
                let pad = Vec2::new(7.0, 3.0);
                let pill = egui::Rect::from_center_size(hud_pos, galley.size() + pad * 2.0);
                painter.rect_filled(
                    pill,
                    egui::CornerRadius::same(9),
                    Color32::from_rgba_unmultiplied(15, 15, 22, 215),
                );
                painter.galley(pill.min + pad, galley, Color32::WHITE);
            }

            ui.ctx().data_mut(|d| d.insert_temp(ne_drag_id, active_drag));

            if nodes_changed {
                if let (Some(lid), Some((d, cx, cy, w, h))) = (
                    ui_state.node_edit_layer_id,
                    build_svg_path_and_bounds(&ui_state.node_edit_nodes, ui_state.node_edit_closed),
                ) {
                    actions.update_path_layer = Some((lid, d, cx, cy, w, h));
                }
            }
        }
    }

    let selected_locked = workspace
        .selected_layer()
        .is_some_and(|l| l.timing.locked);
    if !is_pen_mode && !is_node_edit_mode {
    if !ui.ctx().egui_wants_keyboard_input()
        && workspace.selected_layer_id.is_some()
        && ui.input(|i| i.key_pressed(egui::Key::Escape))
    {
        actions.deselect_layer = true;
    }

    let mut hud_badge: Option<(Pos2, String)> = None;

    if let Some(sid) = workspace.selected_layer_id {
        if !selected_locked {
        if let Some(&(_, srect, px, py, sx, sy, cur_rot)) =
            bboxes.iter().find(|(id, _, _, _, _, _, _)| *id == sid)
        {
            let sel_locks = script_locks.get(&sid).copied().unwrap_or_default();
            let gz = draw_selection_gizmo_with_locks(
                ui,
                &painter,
                srect,
                cur_rot,
                sel_locks,
                ("forma_gizmo", sid),
            );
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
                        snap_rot_guide: None,
                    };
                }
            }
            if gz.rotate_resp.dragged() && drag.is_rotate {
                if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                    let ang = (pos.y - drag.anchor_center.y).atan2(pos.x - drag.anchor_center.x);
                    let delta_deg = (ang - drag.start_angle).to_degrees();
                    let raw_deg = drag.start_rot + delta_deg;
                    let mut norm_deg = ((raw_deg + 180.0).rem_euclid(360.0)) - 180.0;
                    drag.snap_rot_guide = None;
                    let bypass_snap = ui.input(|i| i.modifiers.alt);
                    if workspace.snap_enabled && !bypass_snap {
                        const SNAP_ANGLES: [f32; 9] =
                            [-180.0, -135.0, -90.0, -45.0, 0.0, 45.0, 90.0, 135.0, 180.0];
                        for &sa in &SNAP_ANGLES {
                            if (norm_deg - sa).abs() <= 4.0 {
                                norm_deg = sa;
                                drag.snap_rot_guide = Some(sa);
                                break;
                            }
                        }
                    }
                    actions.update_layer_style =
                        Some((sid, None, None, Some(norm_deg), None, None));
                    hud_badge = Some((
                        Pos2::new(
                            srect.center().x,
                            (srect.bottom() + 20.0).min(canvas_rect.bottom() - 14.0),
                        ),
                        format!("{:.1}°", norm_deg),
                    ));
                }
            }
            if gz.rotate_resp.drag_stopped() {
                drag.layer_id = None;
                drag.is_rotate = false;
                drag.snap_rot_guide = None;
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
                        snap_rot_guide: None,
                    };
                }
            }
            if gz.resize_resp.dragged() && drag.is_resize && drag.resize_axis == 0 {
                if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                    let ratio = (pos.distance(drag.anchor_center).max(4.0) / drag.start_dist)
                        .clamp(0.1, 8.0);
                    let nsx = drag.start_sx * ratio;
                    let nsy = drag.start_sy * ratio;
                    actions.resize_layer = Some((sid, nsx, nsy));
                    hud_badge = Some((
                        Pos2::new(
                            srect.center().x,
                            (srect.bottom() + 20.0).min(canvas_rect.bottom() - 14.0),
                        ),
                        format!("{:.0}% × {:.0}%", nsx.abs() * 100.0, nsy.abs() * 100.0),
                    ));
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
                            snap_rot_guide: None,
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
                        let sel_layer = page.children.iter().find(|l| l.id == sid);
                        let supports_geom_resize = sel_layer.is_some_and(|l| {
                            matches!(
                                l.body,
                                RonaBody::Rect { .. }
                                    | RonaBody::Image { .. }
                                    | RonaBody::Ellipse { .. }
                                    | RonaBody::Circle { .. }
                                    | RonaBody::Polygon { .. }
                                    | RonaBody::Text(_)
                            )
                        });
                        if supports_geom_resize {
                            let axis_scale = if axis == 1 {
                                drag.start_sx.abs()
                            } else {
                                drag.start_sy.abs()
                            }
                            .max(0.05);
                            let new_dim = ((cur * 2.0) / (scale_px.max(0.01) * axis_scale))
                                .clamp(16.0, 4000.0);
                            if axis == 1 {
                                let cur_h = sel_layer.and_then(|l| l.placement.height);
                                let h_arg = if sel_layer
                                    .is_some_and(|l| matches!(l.body, RonaBody::Text(_)))
                                {
                                    cur_h
                                } else {
                                    None
                                };
                                actions.set_layer_geometry_size =
                                    Some((sid, Some(new_dim), h_arg));
                                hud_badge = Some((
                                    Pos2::new(
                                        srect.center().x,
                                        (srect.bottom() + 20.0).min(canvas_rect.bottom() - 14.0),
                                    ),
                                    format!("W: {:.0} px", new_dim),
                                ));
                            } else {
                                let cur_w = sel_layer.and_then(|l| l.placement.width);
                                let w_arg = if sel_layer
                                    .is_some_and(|l| matches!(l.body, RonaBody::Text(_)))
                                {
                                    cur_w
                                } else {
                                    None
                                };
                                actions.set_layer_geometry_size =
                                    Some((sid, w_arg, Some(new_dim)));
                                hud_badge = Some((
                                    Pos2::new(
                                        srect.center().x,
                                        (srect.bottom() + 20.0).min(canvas_rect.bottom() - 14.0),
                                    ),
                                    format!("H: {:.0} px", new_dim),
                                ));
                            }
                        } else {
                            let ratio = (cur / drag.start_dist).clamp(0.1, 8.0);
                            let (nsx, nsy) = if axis == 1 {
                                (drag.start_sx * ratio, drag.start_sy)
                            } else {
                                (drag.start_sx, drag.start_sy * ratio)
                            };
                            actions.resize_layer = Some((sid, nsx, nsy));
                            hud_badge = Some((
                                Pos2::new(
                                    srect.center().x,
                                    (srect.bottom() + 20.0).min(canvas_rect.bottom() - 14.0),
                                ),
                                format!("{:.0}% × {:.0}%", nsx.abs() * 100.0, nsy.abs() * 100.0),
                            ));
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
                    snap_rot_guide: None,
                };
            }
        }
    } else if resp.double_clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if let Some(&(lid, _, _, _, _, _, _)) = bboxes.iter().rev().find(|(_, r, _, _, _, _, rot)| {
                crate::components::gizmo::hit_rotated_rect(*r, *rot, pos)
            }) {
                actions.select_layer = Some(lid);
                if let Some(layer) = page.children.iter().find(|l| l.id == lid) {
                    if let Some((nodes, closed)) = extract_editable_nodes(layer) {
                        ui_state.active_tool = FormaCanvasTool::NodeEdit;
                        ui_state.node_edit_layer_id = Some(lid);
                        ui_state.node_edit_nodes = nodes;
                        ui_state.node_edit_closed = closed;
                        ui_state.node_edit_selected.clear();
                    }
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

    // Context menu klik kanan langsung di kanvas untuk layer terpilih
    if let Some(sid) = workspace.selected_layer_id {
        if let Some(layer) = page.children.iter().find(|l| l.id == sid) {
            let is_clipped = layer.style.masks.iter().any(|m| m.mask_node_id.is_some());
            let layer_idx = page.children.iter().position(|l| l.id == sid).unwrap_or(0);
            let can_clip = layer_idx > 0;
            resp.context_menu(|ui| {
                if is_clipped {
                    if ui.button("Lepas Clipping Mask").clicked() {
                        actions.toggle_clipping_mask = Some(sid);
                        ui.close();
                    }
                } else if ui
                    .add_enabled(can_clip, egui::Button::new("Jadikan Clipping Mask"))
                    .clicked()
                {
                    actions.toggle_clipping_mask = Some(sid);
                    ui.close();
                }
                if let Some((nodes, closed)) = extract_editable_nodes(layer) {
                    if ui.button("Edit Titik & Sudut (A)").clicked() {
                        ui_state.active_tool = FormaCanvasTool::NodeEdit;
                        ui_state.node_edit_layer_id = Some(sid);
                        ui_state.node_edit_nodes = nodes;
                        ui_state.node_edit_closed = closed;
                        ui_state.node_edit_selected.clear();
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Gandakan").clicked() {
                    actions.duplicate_layer = Some(sid);
                    ui.close();
                }
                if ui
                    .button(if layer.timing.locked {
                        "Buka Kunci"
                    } else {
                        "Kunci Lapisan"
                    })
                    .clicked()
                {
                    actions.set_layer_meta = Some((
                        sid,
                        layer.name.clone(),
                        layer.timing.visible,
                        !layer.timing.locked,
                    ));
                    ui.close();
                }
                ui.separator();
                if ui.button("Hapus Lapisan").clicked() {
                    actions.delete_layer = Some(sid);
                    ui.close();
                }
            });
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
                    let drag_locks = script_locks.get(&lid).copied().unwrap_or_default();
                    if drag_locks.x {
                        nx = drag.start_x;
                        drag.snap_x_guide = None;
                    }
                    if drag_locks.y {
                        ny = drag.start_y;
                        drag.snap_y_guide = None;
                    }
                    if !(drag_locks.x && drag_locks.y) {
                        actions.move_layer_pos = Some((lid, nx, ny));
                    }
                    if let Some((_, srect, _, _, _, _, _)) =
                        bboxes.iter().find(|(id, _, _, _, _, _, _)| *id == lid)
                    {
                        hud_badge = Some((
                            Pos2::new(
                                srect.center().x,
                                (srect.bottom() + 20.0).min(canvas_rect.bottom() - 14.0),
                            ),
                            format!("X: {:.0}  Y: {:.0}", nx, ny),
                        ));
                    }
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
        drag.snap_rot_guide = None;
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

    // Gambar garis bantu rotasi saat sedang memutar layer
    if drag.layer_id.is_some() && drag.is_rotate {
        let guide_stroke = Stroke::new(1.0, theme::FORMA_INK);
        let c = drag.anchor_center;
        let radius = canvas_rect.width().hypot(canvas_rect.height()) * 0.5;
        if let Some(sa) = drag.snap_rot_guide {
            let rad = sa.to_radians();
            let dir = Vec2::new(rad.cos(), rad.sin()) * radius;
            let perp = Vec2::new(-rad.sin(), rad.cos()) * radius;
            painter.line_segment([c - dir, c + dir], guide_stroke);
            painter.line_segment(
                [c - perp, c + perp],
                Stroke::new(1.0, theme::FORMA_INK.linear_multiply(0.45)),
            );
        }
    }

    // Gambar pil HUD nilai langsung (posisi / rotasi / skala) seperti di Reel
    if let Some((hud_pos, label)) = hud_badge {
        let galley = painter.layout_no_wrap(
            label,
            egui::FontId::monospace(10.0),
            Color32::WHITE,
        );
        let pad = Vec2::new(7.0, 3.0);
        let pill = egui::Rect::from_center_size(hud_pos, galley.size() + pad * 2.0);
        painter.rect_filled(
            pill,
            egui::CornerRadius::same(9),
            Color32::from_rgba_unmultiplied(15, 15, 22, 215),
        );
        painter.galley(pill.min + pad, galley, Color32::WHITE);
    }

    ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));
    }
}
