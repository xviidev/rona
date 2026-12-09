use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo_with_locks;
use crate::components::icons::Icon;
use crate::state::{FormaActions, FormaUiState, MediaItemUi};
use crate::theme;
use crate::views::forma::panels::parse_hex;
use egui::{Color32, CornerRadius, Margin, Pos2, RichText, Stroke, Vec2};
use rona_core::{RonaBody, RonaPackage};
use rona_forma::{group_local_bounds, layer_bounds, page_spec, FormaWorkspace};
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
            // Font sistem sudah terdaftar lengkap (semua weight/variable axis) di FontRegistry bawaan;
            // jangan timpa dengan satu face saja lewat load_font_family_bytes.
            None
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
    fn hash_layer_rec(
        layer: &rona_core::Rona,
        asset_paths: &HashMap<Uuid, PathBuf>,
        hasher: &mut DefaultHasher,
    ) {
        layer.id.hash(hasher);
        layer.visible.hash(hasher);
        layer.placement.x.to_bits().hash(hasher);
        layer.placement.y.to_bits().hash(hasher);
        layer.placement.scale_x.to_bits().hash(hasher);
        layer.placement.scale_y.to_bits().hash(hasher);
        layer.placement.rotation_deg.to_bits().hash(hasher);
        layer.placement.skew_x.to_bits().hash(hasher);
        layer.placement.skew_y.to_bits().hash(hasher);
        layer.placement.anchor_x.to_bits().hash(hasher);
        layer.placement.anchor_y.to_bits().hash(hasher);
        layer.placement.width.map(f32::to_bits).hash(hasher);
        layer.placement.height.map(f32::to_bits).hash(hasher);
        let _ = serde_json::to_writer(FormaHashWriter(hasher), &layer.body);
        let _ = serde_json::to_writer(FormaHashWriter(hasher), &layer.style);
        if let RonaBody::Image {
            asset_id: Some(aid),
            ..
        } = &layer.body
        {
            asset_paths.get(aid).hash(hasher);
        }
        layer.children.len().hash(hasher);
        for ch in &layer.children {
            hash_layer_rec(ch, asset_paths, hasher);
        }
    }
    page.children.len().hash(&mut hasher);
    for layer in &page.children {
        hash_layer_rec(layer, asset_paths, &mut hasher);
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

#[derive(Default, Clone)]
struct FormaDragState {
    layer_id: Option<Uuid>,
    is_multi: bool,
    /// Snapshot awal tiap layer saat multi-drag: `(id, x, y, sx, sy, rot_deg)`
    multi_items: Vec<(Uuid, f32, f32, f32, f32, f32)>,
    /// Pusat union awal dalam koordinat kanvas (px) untuk skala/rotasi multi-seleksi
    multi_center_canvas: [f32; 2],
    /// Setengah lebar & tinggi union awal dalam koordinat kanvas (px)
    multi_half_size_canvas: [f32; 2],
    /// Sedang menarik kotak seleksi marquee di area kosong
    marquee_start: Option<Pos2>,
    marquee_cur: Option<Pos2>,
    is_resize: bool,
    resize_axis: u8,
    /// Arah sisi yang ditarik: `-1.0` (kiri/atas), `+1.0` (kanan/bawah), `0.0` (sudut)
    resize_edge_sign: f32,
    /// Setengah ukuran awal layer pada layar (px) sepanjang sumbu resize
    start_half_screen: f32,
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
                        let sel_ids = workspace.selected_ids();
                        let can_group = sel_ids.len() >= 2;
                        ui.add_enabled_ui(can_group, |ui| {
                            if icon_button(
                                ui,
                                Icon::Group,
                                false,
                                IconButtonSize::Medium,
                                "Grupkan objek terpilih (Ctrl+G)",
                            )
                            .clicked()
                            {
                                actions.group_layers = Some(sel_ids.clone());
                            }
                        });
                        let ungroup_target = workspace
                            .selected_layer()
                            .filter(|l| !l.children.is_empty())
                            .map(|l| l.id);
                        ui.add_enabled_ui(ungroup_target.is_some(), |ui| {
                            if icon_button(
                                ui,
                                Icon::Ungroup,
                                false,
                                IconButtonSize::Medium,
                                "Pisahkan grup (Ctrl+Shift+G)",
                            )
                            .clicked()
                            {
                                actions.ungroup_layer = ungroup_target;
                            }
                        });
                        let (mask_target, mask_active, mask_tip) = workspace
                            .active_page()
                            .and_then(|page| {
                                let sel = workspace.selected_layer()?;
                                let idx = page.children.iter().position(|l| l.id == sel.id)?;
                                let is_group = sel.kind == rona_core::RonaKind::Group
                                    || !sel.children.is_empty();
                                let is_clipped = sel
                                    .style
                                    .masks
                                    .iter()
                                    .any(|m| m.mask_node_id.is_some());
                                let is_mask_parent = page.children.iter().any(|l| {
                                    l.style
                                        .masks
                                        .iter()
                                        .any(|m| m.mask_node_id == Some(sel.id))
                                });
                                if is_clipped {
                                    Some((Some(sel.id), true, "Lepas dari Clipping Mask"))
                                } else if is_mask_parent {
                                    Some((Some(sel.id), true, "Lepas Clipping Mask"))
                                } else if is_group {
                                    Some((None, false, "Grup tidak dapat dijadikan Clipping Mask"))
                                } else if idx > 0 {
                                    Some((
                                        Some(sel.id),
                                        false,
                                        "Jadikan Clipping Mask untuk objek di bawahnya",
                                    ))
                                } else {
                                    Some((None, false, "Pilih objek di atas objek lain untuk Clipping Mask"))
                                }
                            })
                            .unwrap_or((None, false, "Clipping Mask"));
                        ui.add_enabled_ui(mask_target.is_some(), |ui| {
                            if icon_button(
                                ui,
                                Icon::Mask,
                                mask_active,
                                IconButtonSize::Medium,
                                mask_tip,
                            )
                            .clicked()
                            {
                                actions.toggle_clipping_mask = mask_target;
                            }
                        });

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
                            Icon::Grid,
                            ui_state.show_grid,
                            IconButtonSize::Medium,
                            "Tampilkan grid kanvas",
                        )
                        .clicked()
                        {
                            ui_state.show_grid = !ui_state.show_grid;
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(
                                ui,
                                Icon::Canvas,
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
                                    Icon::Delete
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

fn collect_forma_snap_targets(
    pw: f32,
    ph: f32,
    scale_px: f32,
    bboxes: &[(Uuid, egui::Rect, f32, f32, f32, f32, f32)],
    exclude_ids: &[Uuid],
) -> (Vec<f32>, Vec<f32>) {
    let half_pw = pw * 0.5;
    let half_ph = ph * 0.5;
    let mut targets_x = vec![0.0_f32, -half_pw, half_pw];
    let mut targets_y = vec![0.0_f32, -half_ph, half_ph];
    let inv_s = 1.0 / scale_px.max(0.01);
    for &(oid, orect, ox, oy, _, _, _) in bboxes {
        if exclude_ids.contains(&oid) {
            continue;
        }
        let ohw = orect.width() * inv_s * 0.5;
        let ohh = orect.height() * inv_s * 0.5;
        targets_x.extend([ox, ox - ohw, ox + ohw]);
        targets_y.extend([oy, oy - ohh, oy + ohh]);
    }
    (targets_x, targets_y)
}

fn snap_coord_1d(raw: f32, targets: &[f32], threshold: f32) -> Option<f32> {
    let mut best_err = threshold + 1.0;
    let mut best_target = None;
    for &t in targets {
        let err = (raw - t).abs();
        if err < best_err {
            best_err = err;
            best_target = Some(t);
        }
    }
    best_target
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
    if ui.rect_contains_pointer(viewport_rect)
        && (ui.input(|i| i.pointer.middle_down())
            || (space_pan && ui.input(|i| i.pointer.primary_down())))
    {
        ui_state.canvas_pan += ui.input(|i| i.pointer.delta());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if ui.rect_contains_pointer(viewport_rect) && space_pan {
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
        if workspace.root.script.as_deref().is_some_and(|s| !s.trim().is_empty()) || page.script.as_deref().is_some_and(|s| !s.trim().is_empty()) {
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
        if !layer.visible || layer.locked {
            continue;
        }
        let op = layer.style.opacity.clamp(0.0, 1.0);
        if op <= 0.005 {
            continue;
        }
        let mut rx_off = 0.0_f32;
        let mut ry_off = 0.0_f32;
        let (bw, bh) = if matches!(layer.body, RonaBody::Empty) && !layer.children.is_empty() {
            if let Some((min_x, min_y, max_x, max_y)) = group_local_bounds(layer) {
                let lcx = (min_x + max_x) * 0.5 * layer.placement.scale_x;
                let lcy = (min_y + max_y) * 0.5 * layer.placement.scale_y;
                let (sin_r, cos_r) = layer.placement.rotation_deg.to_radians().sin_cos();
                rx_off = lcx * cos_r - lcy * sin_r;
                ry_off = lcx * sin_r + lcy * cos_r;
                ((max_x - min_x).max(16.0), (max_y - min_y).max(16.0))
            } else {
                layer_bounds(layer)
            }
        } else {
            match &layer.body {
            RonaBody::Text(doc) => {
                let font_bufs =
                    font_bufs_opt.get_or_insert_with(|| cached_forma_font_bytes(workspace));
                let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();
                let mut eval_doc = doc.clone();
                eval_doc.spans = doc
                    .spans
                    .iter()
                    .flat_map(|sp| rona_core::expand_text_span_templates(sp, &eff_inputs))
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
            }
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

    let resp = ui.interact(viewport_rect, drag_id, egui::Sense::click_and_drag());

    {
        let sel_ids = workspace.selected_ids();
        let is_multi_sel = sel_ids.len() >= 2;

        if !ui.ctx().egui_wants_keyboard_input()
            && !sel_ids.is_empty()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            actions.deselect_layer = true;
        }

        let mut hud_badge: Option<(Pos2, String)> = None;

        // Helper: hitung union bounding rect (layar) dari daftar layer terpilih
        let compute_union_rect = |ids: &[Uuid]| -> Option<egui::Rect> {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            let mut any = false;
            for &(id, r, _, _, _, _, rot_deg) in &bboxes {
                if !ids.contains(&id) {
                    continue;
                }
                let c = r.center();
                let (sin_r, cos_r) = rot_deg.to_radians().sin_cos();
                for pt in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()] {
                    let dx = pt.x - c.x;
                    let dy = pt.y - c.y;
                    let rx = c.x + dx * cos_r - dy * sin_r;
                    let ry = c.y + dx * sin_r + dy * cos_r;
                    min_x = min_x.min(rx);
                    min_y = min_y.min(ry);
                    max_x = max_x.max(rx);
                    max_y = max_y.max(ry);
                    any = true;
                }
            }
            if any {
                Some(egui::Rect::from_min_max(
                    Pos2::new(min_x, min_y),
                    Pos2::new(max_x, max_y),
                ))
            } else {
                None
            }
        };

        let multi_union_rect = if is_multi_sel {
            compute_union_rect(&sel_ids)
        } else {
            None
        };

        if is_multi_sel {
            // Gambar outline aksen tipis pada setiap layer dalam multi-seleksi
            let sub_stroke = Stroke::new(1.0, theme::FORMA_INK.gamma_multiply(0.75));
            for &(id, r, _, _, _, _, rot_deg) in &bboxes {
                if !sel_ids.contains(&id) {
                    continue;
                }
                let c = r.center();
                let (sin_r, cos_r) = rot_deg.to_radians().sin_cos();
                let rot_c = |pt: Pos2| {
                    let dx = pt.x - c.x;
                    let dy = pt.y - c.y;
                    Pos2::new(c.x + dx * cos_r - dy * sin_r, c.y + dx * sin_r + dy * cos_r)
                };
                let pts = [
                    rot_c(r.left_top()),
                    rot_c(r.right_top()),
                    rot_c(r.right_bottom()),
                    rot_c(r.left_bottom()),
                    rot_c(r.left_top()),
                ];
                for pair in pts.windows(2) {
                    painter.line_segment([pair[0], pair[1]], sub_stroke);
                }
            }

            // Gizmo gabungan untuk Multi-Seleksi
            if let Some(urect) = multi_union_rect {
                let gz = draw_selection_gizmo_with_locks(
                    ui,
                    &painter,
                    urect,
                    0.0,
                    rona_core::ScriptTransformLocks::default(),
                    "forma_gizmo_multi",
                );
                if gz.delete_clicked {
                    actions.delete_layers = Some(sel_ids.clone());
                }
                if gz.duplicate_clicked {
                    actions.duplicate_layers = Some(sel_ids.clone());
                }
                let capture_multi_items = || -> Vec<(Uuid, f32, f32, f32, f32, f32)> {
                    bboxes
                        .iter()
                        .filter(|(id, _, _, _, _, _, _)| sel_ids.contains(id))
                        .map(|&(id, _, px, py, sx, sy, rot)| (id, px, py, sx, sy, rot))
                        .collect()
                };
                let ucenter_canvas = [
                    (urect.center().x - canvas_rect.center().x) / scale_px.max(0.01),
                    (urect.center().y - canvas_rect.center().y) / scale_px.max(0.01),
                ];
                let uhalf_canvas = [
                    urect.width() / scale_px.max(0.01) * 0.5,
                    urect.height() / scale_px.max(0.01) * 0.5,
                ];

                if gz.rotate_resp.drag_started() {
                    if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                        let ang = (pos.y - urect.center().y).atan2(pos.x - urect.center().x);
                        drag = FormaDragState {
                            layer_id: None,
                            is_multi: true,
                            multi_items: capture_multi_items(),
                            multi_center_canvas: ucenter_canvas,
                            multi_half_size_canvas: uhalf_canvas,
                            marquee_start: None,
                            marquee_cur: None,
                            is_resize: false,
                            resize_axis: 0,
                                resize_edge_sign: 0.0,
                                start_half_screen: 0.0,
                            is_rotate: true,
                            start_x: ucenter_canvas[0],
                            start_y: ucenter_canvas[1],
                            start_sx: 1.0,
                            start_sy: 1.0,
                            start_rot: 0.0,
                            start_angle: ang,
                            anchor_center: urect.center(),
                            start_dist: 1.0,
                            snap_x_guide: None,
                            snap_y_guide: None,
                            snap_rot_guide: None,
                        };
                    }
                }
                if gz.rotate_resp.dragged() && drag.is_multi && drag.is_rotate {
                    if let Some(pos) = gz.rotate_resp.interact_pointer_pos() {
                        let ang = (pos.y - drag.anchor_center.y).atan2(pos.x - drag.anchor_center.x);
                        let mut delta_deg = (ang - drag.start_angle).to_degrees();
                        delta_deg = ((delta_deg + 180.0).rem_euclid(360.0)) - 180.0;
                        drag.snap_rot_guide = None;
                        let bypass_snap = ui.input(|i| i.modifiers.alt);
                        if workspace.snap_enabled && !bypass_snap {
                            const SNAP_ANGLES: [f32; 9] =
                                [-180.0, -135.0, -90.0, -45.0, 0.0, 45.0, 90.0, 135.0, 180.0];
                            for &sa in &SNAP_ANGLES {
                                if (delta_deg - sa).abs() <= 4.0 {
                                    delta_deg = sa;
                                    drag.snap_rot_guide = Some(sa);
                                    break;
                                }
                            }
                        }
                        let (sin_d, cos_d) = delta_deg.to_radians().sin_cos();
                        let [cx, cy] = drag.multi_center_canvas;
                        let batch: Vec<(Uuid, f32, f32, f32, f32, f32)> = drag
                            .multi_items
                            .iter()
                            .map(|&(id, ox, oy, osx, osy, orot)| {
                                let dx = ox - cx;
                                let dy = oy - cy;
                                let nx = cx + dx * cos_d - dy * sin_d;
                                let ny = cy + dx * sin_d + dy * cos_d;
                                (id, nx, ny, osx, osy, orot + delta_deg)
                            })
                            .collect();
                        actions.transform_layers_batch = Some(batch);
                        hud_badge = Some((
                            Pos2::new(
                                urect.center().x,
                                (urect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                            ),
                            format!("{:+.1}°", delta_deg),
                        ));
                    }
                }
                if gz.rotate_resp.drag_stopped() {
                    drag = FormaDragState::default();
                }

                if gz.resize_resp.drag_started() {
                    if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                        drag = FormaDragState {
                            layer_id: None,
                            is_multi: true,
                            multi_items: capture_multi_items(),
                            multi_center_canvas: ucenter_canvas,
                            multi_half_size_canvas: uhalf_canvas,
                            marquee_start: None,
                            marquee_cur: None,
                            is_resize: true,
                            resize_axis: 0,
                                resize_edge_sign: 0.0,
                                start_half_screen: 0.0,
                            is_rotate: false,
                            start_x: ucenter_canvas[0],
                            start_y: ucenter_canvas[1],
                            start_sx: 1.0,
                            start_sy: 1.0,
                            start_rot: 0.0,
                            start_angle: 0.0,
                            anchor_center: urect.center(),
                            start_dist: pos.distance(urect.center()).max(8.0),
                            snap_x_guide: None,
                            snap_y_guide: None,
                            snap_rot_guide: None,
                        };
                    }
                }
                if gz.resize_resp.dragged() && drag.is_multi && drag.is_resize && drag.resize_axis == 0 {
                    if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                        let mut ratio = (pos.distance(drag.anchor_center).max(4.0) / drag.start_dist)
                            .clamp(0.1, 8.0);
                        let [cx, cy] = drag.multi_center_canvas;
                        drag.snap_x_guide = None;
                        drag.snap_y_guide = None;
                        let bypass_snap = ui.input(|i| i.modifiers.alt);
                        if workspace.snap_enabled && !bypass_snap {
                            let threshold = (8.0 / scale_px.max(0.25)).clamp(4.0, 14.0);
                            let excl: Vec<Uuid> = drag.multi_items.iter().map(|it| it.0).collect();
                            let (txs, tys) = collect_forma_snap_targets(pw as f32, ph as f32, scale_px, &bboxes, &excl);
                            let [hw0, hh0] = drag.multi_half_size_canvas;
                            let mut best_err = threshold + 1.0;
                            let mut best_ratio = None;
                            let mut best_gx = None;
                            let mut best_gy = None;
                            if hw0 > 1.0 {
                                for sign in [-1.0_f32, 1.0_f32] {
                                    let edge = cx + sign * hw0 * ratio;
                                    if let Some(t) = snap_coord_1d(edge, &txs, threshold) {
                                        let err = (edge - t).abs();
                                        let cand = ((t - cx) * sign / hw0).clamp(0.1, 8.0);
                                        if err < best_err && cand > 0.1 {
                                            best_err = err;
                                            best_ratio = Some(cand);
                                            best_gx = Some(t);
                                            best_gy = None;
                                        }
                                    }
                                }
                            }
                            if hh0 > 1.0 {
                                for sign in [-1.0_f32, 1.0_f32] {
                                    let edge = cy + sign * hh0 * ratio;
                                    if let Some(t) = snap_coord_1d(edge, &tys, threshold) {
                                        let err = (edge - t).abs();
                                        let cand = ((t - cy) * sign / hh0).clamp(0.1, 8.0);
                                        if err < best_err && cand > 0.1 {
                                            best_err = err;
                                            best_ratio = Some(cand);
                                            best_gx = None;
                                            best_gy = Some(t);
                                        }
                                    }
                                }
                            }
                            if let Some(r) = best_ratio {
                                ratio = r;
                                drag.snap_x_guide = best_gx;
                                drag.snap_y_guide = best_gy;
                            }
                        }
                        let batch = drag
                            .multi_items
                            .iter()
                            .map(|&(id, ox, oy, osx, osy, orot)| {
                                (
                                    id,
                                    cx + (ox - cx) * ratio,
                                    cy + (oy - cy) * ratio,
                                    osx * ratio,
                                    osy * ratio,
                                    orot,
                                )
                            })
                            .collect();
                        actions.transform_layers_batch = Some(batch);
                        hud_badge = Some((
                            Pos2::new(
                                urect.center().x,
                                (urect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                            ),
                            format!("{:.0}%", ratio * 100.0),
                        ));
                    }
                }
                if gz.resize_resp.drag_stopped() {
                    drag = FormaDragState::default();
                }

                for (edge_resp, axis, edge_sign) in [
                    (&gz.left_resp, 1_u8, -1.0_f32),
                    (&gz.right_resp, 1_u8, 1.0_f32),
                    (&gz.top_resp, 2_u8, -1.0_f32),
                    (&gz.bottom_resp, 2_u8, 1.0_f32),
                ] {
                    if edge_resp.drag_started() {
                        if let Some(pos) = edge_resp.interact_pointer_pos() {
                            let d = if axis == 1 {
                                (pos.x - urect.center().x).abs().max(8.0)
                            } else {
                                (pos.y - urect.center().y).abs().max(8.0)
                            };
                            drag = FormaDragState {
                                layer_id: None,
                                is_multi: true,
                                multi_items: capture_multi_items(),
                                multi_center_canvas: ucenter_canvas,
                                multi_half_size_canvas: uhalf_canvas,
                                marquee_start: None,
                                marquee_cur: None,
                                is_resize: true,
                                resize_axis: axis,
                                resize_edge_sign: 0.0,
                                start_half_screen: 0.0,
                                is_rotate: false,
                                start_x: ucenter_canvas[0],
                                start_y: ucenter_canvas[1],
                                start_sx: 1.0,
                                start_sy: 1.0,
                                start_rot: 0.0,
                                start_angle: 0.0,
                                anchor_center: urect.center(),
                                start_dist: d,
                                snap_x_guide: None,
                                snap_y_guide: None,
                                snap_rot_guide: None,
                            };
                        }
                    }
                    if edge_resp.dragged() && drag.is_multi && drag.is_resize && drag.resize_axis == axis {
                        if let Some(pos) = edge_resp.interact_pointer_pos() {
                            let cur = if axis == 1 {
                                (pos.x - drag.anchor_center.x).abs().max(4.0)
                            } else {
                                (pos.y - drag.anchor_center.y).abs().max(4.0)
                            };
                            let mut ratio = (cur / drag.start_dist).clamp(0.1, 8.0);
                            let [cx, cy] = drag.multi_center_canvas;
                            drag.snap_x_guide = None;
                            drag.snap_y_guide = None;
                            let bypass_snap = ui.input(|i| i.modifiers.alt);
                            if workspace.snap_enabled && !bypass_snap {
                                let threshold = (8.0 / scale_px.max(0.25)).clamp(4.0, 14.0);
                                let excl: Vec<Uuid> = drag.multi_items.iter().map(|it| it.0).collect();
                                let (txs, tys) = collect_forma_snap_targets(pw as f32, ph as f32, scale_px, &bboxes, &excl);
                                let [hw0, hh0] = drag.multi_half_size_canvas;
                                if axis == 1 && hw0 > 1.0 {
                                    let raw_edge = cx + edge_sign * hw0 * ratio;
                                    if let Some(tx) = snap_coord_1d(raw_edge, &txs, threshold) {
                                        let cand = ((tx - cx) * edge_sign / hw0).clamp(0.1, 8.0);
                                        if cand > 0.1 {
                                            ratio = cand;
                                            drag.snap_x_guide = Some(tx);
                                        }
                                    }
                                } else if axis == 2 && hh0 > 1.0 {
                                    let raw_edge = cy + edge_sign * hh0 * ratio;
                                    if let Some(ty) = snap_coord_1d(raw_edge, &tys, threshold) {
                                        let cand = ((ty - cy) * edge_sign / hh0).clamp(0.1, 8.0);
                                        if cand > 0.1 {
                                            ratio = cand;
                                            drag.snap_y_guide = Some(ty);
                                        }
                                    }
                                }
                            }
                            let (rx, ry) = if axis == 1 { (ratio, 1.0) } else { (1.0, ratio) };
                            let batch = drag
                                .multi_items
                                .iter()
                                .map(|&(id, ox, oy, osx, osy, orot)| {
                                    (
                                        id,
                                        cx + (ox - cx) * rx,
                                        cy + (oy - cy) * ry,
                                        osx * rx,
                                        osy * ry,
                                        orot,
                                    )
                                })
                                .collect();
                            actions.transform_layers_batch = Some(batch);
                            hud_badge = Some((
                                Pos2::new(
                                    urect.center().x,
                                    (urect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                                ),
                                format!("{:.0}%", ratio * 100.0),
                            ));
                        }
                    }
                    if edge_resp.drag_stopped() {
                        drag = FormaDragState::default();
                    }
                }
            }
        } else if let Some(sid) = workspace.selected_layer_id {
            let selected_locked = workspace.selected_layer().is_some_and(|l| l.locked);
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
                                is_multi: false,
                                multi_items: Vec::new(),
                                multi_center_canvas: [0.0, 0.0],
                                multi_half_size_canvas: [0.0, 0.0],
                                marquee_start: None,
                                marquee_cur: None,
                                is_resize: false,
                                resize_axis: 0,
                                resize_edge_sign: 0.0,
                                start_half_screen: 0.0,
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
                    if gz.rotate_resp.dragged() && !drag.is_multi && drag.is_rotate {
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
                                    (srect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                                ),
                                format!("{:.1}°", norm_deg),
                            ));
                        }
                    }
                    if gz.rotate_resp.drag_stopped() {
                        drag = FormaDragState::default();
                    }
                    if gz.resize_resp.drag_started() {
                        if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                            drag = FormaDragState {
                                layer_id: Some(sid),
                                is_multi: false,
                                multi_items: Vec::new(),
                                multi_center_canvas: [0.0, 0.0],
                                multi_half_size_canvas: [
                                    srect.width() / scale_px.max(0.01) * 0.5,
                                    srect.height() / scale_px.max(0.01) * 0.5,
                                ],
                                marquee_start: None,
                                marquee_cur: None,
                                is_resize: true,
                                resize_axis: 0,
                                resize_edge_sign: 0.0,
                                start_half_screen: 0.0,
                                is_rotate: false,
                                start_x: px,
                                start_y: py,
                                start_sx: sx,
                                start_sy: sy,
                                start_rot: cur_rot,
                                start_angle: 0.0,
                                anchor_center: srect.center(),
                                start_dist: pos.distance(srect.center()).max(8.0),
                                snap_x_guide: None,
                                snap_y_guide: None,
                                snap_rot_guide: None,
                            };
                        }
                    }
                    if gz.resize_resp.dragged() && !drag.is_multi && drag.is_resize && drag.resize_axis == 0 {
                        if let Some(pos) = gz.resize_resp.interact_pointer_pos() {
                            let mut ratio = (pos.distance(drag.anchor_center).max(4.0) / drag.start_dist)
                                .clamp(0.1, 8.0);
                            drag.snap_x_guide = None;
                            drag.snap_y_guide = None;
                            let bypass_snap = ui.input(|i| i.modifiers.alt);
                            if workspace.snap_enabled && !bypass_snap && drag.start_rot.abs() < 0.5 {
                                let threshold = (8.0 / scale_px.max(0.25)).clamp(4.0, 14.0);
                                let (txs, tys) = collect_forma_snap_targets(pw as f32, ph as f32, scale_px, &bboxes, &[sid]);
                                let [hw0, hh0] = drag.multi_half_size_canvas;
                                let mut best_err = threshold + 1.0;
                                let mut best_ratio = None;
                                let mut best_gx = None;
                                let mut best_gy = None;
                                if hw0 > 1.0 {
                                    for sign in [-1.0_f32, 1.0_f32] {
                                        let edge = drag.start_x + sign * hw0 * ratio;
                                        if let Some(t) = snap_coord_1d(edge, &txs, threshold) {
                                            let err = (edge - t).abs();
                                            let cand = ((t - drag.start_x) * sign / hw0).clamp(0.1, 8.0);
                                            if err < best_err && cand > 0.1 {
                                                best_err = err;
                                                best_ratio = Some(cand);
                                                best_gx = Some(t);
                                                best_gy = None;
                                            }
                                        }
                                    }
                                }
                                if hh0 > 1.0 {
                                    for sign in [-1.0_f32, 1.0_f32] {
                                        let edge = drag.start_y + sign * hh0 * ratio;
                                        if let Some(t) = snap_coord_1d(edge, &tys, threshold) {
                                            let err = (edge - t).abs();
                                            let cand = ((t - drag.start_y) * sign / hh0).clamp(0.1, 8.0);
                                            if err < best_err && cand > 0.1 {
                                                best_err = err;
                                                best_ratio = Some(cand);
                                                best_gx = None;
                                                best_gy = Some(t);
                                            }
                                        }
                                    }
                                }
                                if let Some(r) = best_ratio {
                                    ratio = r;
                                    drag.snap_x_guide = best_gx;
                                    drag.snap_y_guide = best_gy;
                                }
                            }
                            let nsx = drag.start_sx * ratio;
                            let nsy = drag.start_sy * ratio;
                            actions.resize_layer = Some((sid, nsx, nsy));
                            hud_badge = Some((
                                Pos2::new(
                                    srect.center().x,
                                    (srect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                                ),
                                format!("{:.0}% × {:.0}%", nsx.abs() * 100.0, nsy.abs() * 100.0),
                            ));
                        }
                    }
                    if gz.resize_resp.drag_stopped() {
                        drag = FormaDragState::default();
                    }

                    for (edge_resp, axis, edge_sign) in [
                        (&gz.left_resp, 1_u8, -1.0_f32),
                        (&gz.right_resp, 1_u8, 1.0_f32),
                        (&gz.top_resp, 2_u8, -1.0_f32),
                        (&gz.bottom_resp, 2_u8, 1.0_f32),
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
                                let half_screen = if axis == 1 {
                                    (srect.width() * 0.5).max(8.0)
                                } else {
                                    (srect.height() * 0.5).max(8.0)
                                };
                                drag = FormaDragState {
                                    layer_id: Some(sid),
                                    is_multi: false,
                                    multi_items: Vec::new(),
                                    multi_center_canvas: [0.0, 0.0],
                                    multi_half_size_canvas: [0.0, 0.0],
                                    marquee_start: None,
                                    marquee_cur: None,
                                    is_resize: true,
                                    resize_axis: axis,
                                    resize_edge_sign: edge_sign,
                                    start_half_screen: half_screen,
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
                        if edge_resp.dragged()
                            && !drag.is_multi
                            && drag.is_resize
                            && drag.resize_axis == axis
                            && (drag.resize_edge_sign - edge_sign).abs() < 0.1
                        {
                            if let Some(pos) = edge_resp.interact_pointer_pos() {
                                // Default: sisi berlawanan tetap diam (anchor di sisi lawan).
                                // Tahan Ctrl / Shift untuk menarik simetris dari tengah; Alt untuk bypass snap.
                                let symmetric = ui.input(|i| {
                                    i.modifiers.ctrl
                                        || i.modifiers.command
                                        || i.modifiers.shift
                                });
                                let bypass_snap = ui.input(|i| i.modifiers.alt);
                                drag.snap_x_guide = None;
                                drag.snap_y_guide = None;
                                let rad = drag.start_rot.to_radians();
                                let (cos_r, sin_r) = (rad.cos(), rad.sin());
                                let (ux, uy) = if axis == 1 {
                                    (cos_r, sin_r)
                                } else {
                                    (-sin_r, cos_r)
                                };
                                let mut proj = (pos.x - drag.anchor_center.x) * ux
                                    + (pos.y - drag.anchor_center.y) * uy;
                                if workspace.snap_enabled && !bypass_snap && drag.start_rot.abs() < 0.5 {
                                    let threshold = (8.0 / scale_px.max(0.25)).clamp(4.0, 14.0);
                                    let (txs, tys) = collect_forma_snap_targets(
                                        pw as f32,
                                        ph as f32,
                                        scale_px,
                                        &bboxes,
                                        &[sid],
                                    );
                                    let s_px = scale_px.max(0.01);
                                    if axis == 1 {
                                        let raw_edge_x = drag.start_x + proj / s_px;
                                        if let Some(tx) = snap_coord_1d(raw_edge_x, &txs, threshold) {
                                            proj = (tx - drag.start_x) * s_px;
                                            drag.snap_x_guide = Some(tx);
                                        }
                                    } else {
                                        let raw_edge_y = drag.start_y + proj / s_px;
                                        if let Some(ty) = snap_coord_1d(raw_edge_y, &tys, threshold) {
                                            proj = (ty - drag.start_y) * s_px;
                                            drag.snap_y_guide = Some(ty);
                                        }
                                    }
                                }
                                let half0 = drag.start_half_screen.max(8.0);
                                let full0 = half0 * 2.0;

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
                                    let px_to_geo = (scale_px.max(0.01) * axis_scale).max(1e-4);
                                    let min_screen = 16.0 * px_to_geo;
                                    let raw_screen_dim = if symmetric {
                                        (proj * edge_sign * 2.0).max(min_screen)
                                    } else {
                                        let opp = -edge_sign * half0;
                                        ((proj - opp) * edge_sign).max(min_screen)
                                    };
                                    let new_dim = (raw_screen_dim / px_to_geo).clamp(16.0, 4000.0);
                                    let actual_screen_dim = new_dim * px_to_geo;
                                    let (new_x, new_y) = if symmetric {
                                        (drag.start_x, drag.start_y)
                                    } else {
                                        let delta_screen = actual_screen_dim - full0;
                                        let delta_canvas =
                                            (delta_screen / scale_px.max(0.01)) * 0.5 * edge_sign;
                                        (
                                            drag.start_x + delta_canvas * ux,
                                            drag.start_y + delta_canvas * uy,
                                        )
                                    };
                                    actions.move_layer_pos = Some((sid, new_x, new_y));
                                    let sym_tag = if symmetric { " (simetris)" } else { "" };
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
                                                (srect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                                            ),
                                            format!("W: {:.0} px{sym_tag}", new_dim),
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
                                                (srect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                                            ),
                                            format!("H: {:.0} px{sym_tag}", new_dim),
                                        ));
                                    }
                                } else {
                                    let raw_screen_dim = if symmetric {
                                        (proj * edge_sign * 2.0).max(8.0)
                                    } else {
                                        let opp = -edge_sign * half0;
                                        ((proj - opp) * edge_sign).max(8.0)
                                    };
                                    let ratio = (raw_screen_dim / full0).clamp(0.1, 8.0);
                                    let actual_screen_dim = full0 * ratio;
                                    let (new_x, new_y) = if symmetric {
                                        (drag.start_x, drag.start_y)
                                    } else {
                                        let delta_screen = actual_screen_dim - full0;
                                        let delta_canvas =
                                            (delta_screen / scale_px.max(0.01)) * 0.5 * edge_sign;
                                        (
                                            drag.start_x + delta_canvas * ux,
                                            drag.start_y + delta_canvas * uy,
                                        )
                                    };
                                    actions.move_layer_pos = Some((sid, new_x, new_y));
                                    let (nsx, nsy) = if axis == 1 {
                                        (drag.start_sx * ratio, drag.start_sy)
                                    } else {
                                        (drag.start_sx, drag.start_sy * ratio)
                                    };
                                    actions.resize_layer = Some((sid, nsx, nsy));
                                    let sym_tag = if symmetric { " (simetris)" } else { "" };
                                    hud_badge = Some((
                                        Pos2::new(
                                            srect.center().x,
                                            (srect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                                        ),
                                        format!(
                                            "{:.0}% × {:.0}%{sym_tag}",
                                            nsx.abs() * 100.0,
                                            nsy.abs() * 100.0
                                        ),
                                    ));
                                }
                            }
                        }
                        if edge_resp.drag_stopped() {
                            drag = FormaDragState::default();
                        }
                    }
                }
            }
        }

        let multi_mod = ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl);

        if resp.drag_started() && !space_pan {
            if let Some(pos) = resp.interact_pointer_pos() {
                let hit_multi_box = is_multi_sel
                    && multi_union_rect.is_some_and(|ur| ur.expand(6.0).contains(pos));
                let hit_layer = bboxes.iter().rev().find(|(_, r, _, _, _, _, rot)| {
                    crate::components::gizmo::hit_rotated_rect(*r, *rot, pos)
                });
                let hit_is_in_multi =
                    hit_layer.is_some_and(|(lid, _, _, _, _, _, _)| sel_ids.contains(lid));

                if is_multi_sel && !multi_mod && (hit_multi_box || hit_is_in_multi) {
                    if let Some(ur) = multi_union_rect {
                        let items: Vec<(Uuid, f32, f32, f32, f32, f32)> = bboxes
                            .iter()
                            .filter(|(id, _, _, _, _, _, _)| sel_ids.contains(id))
                            .map(|&(id, _, px, py, sx, sy, rot)| (id, px, py, sx, sy, rot))
                            .collect();
                        let ucx = (ur.center().x - canvas_rect.center().x) / scale_px.max(0.01);
                        let ucy = (ur.center().y - canvas_rect.center().y) / scale_px.max(0.01);
                        let uhw = ur.width() / scale_px.max(0.01) * 0.5;
                        let uhh = ur.height() / scale_px.max(0.01) * 0.5;
                        drag = FormaDragState {
                            layer_id: None,
                            is_multi: true,
                            multi_items: items,
                            multi_center_canvas: [ucx, ucy],
                            multi_half_size_canvas: [uhw, uhh],
                            marquee_start: None,
                            marquee_cur: None,
                            is_resize: false,
                            resize_axis: 0,
                                resize_edge_sign: 0.0,
                                start_half_screen: 0.0,
                            is_rotate: false,
                            start_x: ucx,
                            start_y: ucy,
                            start_sx: 1.0,
                            start_sy: 1.0,
                            start_rot: 0.0,
                            start_angle: 0.0,
                            anchor_center: ur.center(),
                            start_dist: 1.0,
                            snap_x_guide: None,
                            snap_y_guide: None,
                            snap_rot_guide: None,
                        };
                    }
                } else if let Some(&(lid, lrect, px, py, sx, sy, rot_deg)) = hit_layer {
                    actions.select_layer = Some(lid);
                    drag = FormaDragState {
                        layer_id: Some(lid),
                        is_multi: false,
                        multi_items: Vec::new(),
                        multi_center_canvas: [0.0, 0.0],
                        multi_half_size_canvas: [0.0, 0.0],
                        marquee_start: None,
                        marquee_cur: None,
                        is_resize: false,
                        resize_axis: 0,
                                resize_edge_sign: 0.0,
                                start_half_screen: 0.0,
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
                } else {
                    // Mulai seleksi kotak (Marquee) di area kosong
                    drag = FormaDragState {
                        marquee_start: Some(pos),
                        marquee_cur: Some(pos),
                        ..Default::default()
                    };
                }
            }
        } else if resp.clicked() && !space_pan {
            if let Some(pos) = resp.interact_pointer_pos() {
                if let Some(&(lid, _, _, _, _, _, _)) = bboxes
                    .iter()
                    .rev()
                    .find(|(_, r, _, _, _, _, rot)| {
                        crate::components::gizmo::hit_rotated_rect(*r, *rot, pos)
                    })
                {
                    if multi_mod {
                        actions.toggle_select_layer = Some(lid);
                    } else {
                        actions.select_layer = Some(lid);
                    }
                } else if !multi_mod {
                    actions.deselect_layer = true;
                }
            }
        }

        // Context menu klik kanan langsung di kanvas (mendukung Multi-Seleksi, Grup, dan Layer tunggal)
        if is_multi_sel {
            resp.context_menu(|ui| {
                if ui.button("Grupkan Objek (Ctrl+G)").clicked() {
                    actions.group_layers = Some(sel_ids.clone());
                    ui.close();
                }
                if ui.button("Jadikan Clipping Mask (Objek Bawah)").clicked() {
                    actions.mask_layers = Some(sel_ids.clone());
                    ui.close();
                }
                ui.separator();
                if ui.button("Gandakan Semua").clicked() {
                    actions.duplicate_layers = Some(sel_ids.clone());
                    ui.close();
                }
                if ui.button("Hapus Semua").clicked() {
                    actions.delete_layers = Some(sel_ids.clone());
                    ui.close();
                }
            });
        } else if let Some(sid) = workspace.selected_layer_id {
            if let Some(layer) = page.children.iter().find(|l| l.id == sid) {
                let is_clipped = layer.style.masks.iter().any(|m| m.mask_node_id.is_some());
                let layer_idx = page.children.iter().position(|l| l.id == sid).unwrap_or(0);
                let can_clip = layer_idx > 0;
                resp.context_menu(|ui| {
                    if !layer.children.is_empty() {
                        if ui.button("Pisahkan Grup (Ctrl+Shift+G)").clicked() {
                            actions.ungroup_layer = Some(sid);
                            ui.close();
                        }
                        ui.separator();
                    }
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
                    ui.separator();
                    if ui.button("Gandakan").clicked() {
                        actions.duplicate_layer = Some(sid);
                        ui.close();
                    }
                    if ui
                        .button(if layer.locked {
                            "Buka Kunci"
                        } else {
                            "Kunci Objek"
                        })
                        .clicked()
                    {
                        actions.set_layer_meta = Some((
                            sid,
                            layer.name.clone(),
                            layer.visible,
                            !layer.locked,
                        ));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Hapus Objek").clicked() {
                        actions.delete_layer = Some(sid);
                        ui.close();
                    }
                });
            }
        }

        if resp.dragged() {
            if let Some(m_start) = drag.marquee_start {
                if let Some(cur) = resp.interact_pointer_pos() {
                    drag.marquee_cur = Some(cur);
                    let mrect = egui::Rect::from_two_pos(m_start, cur);
                    painter.rect(
                        mrect,
                        CornerRadius::same(2),
                        theme::FORMA_SURFACE.gamma_multiply(0.45),
                        Stroke::new(1.0, theme::FORMA_INK),
                        egui::StrokeKind::Inside,
                    );
                }
            } else if drag.is_multi && !drag.is_resize && !drag.is_rotate {
                if let (Some(origin), Some(cur)) = (
                    ui.input(|i| i.pointer.press_origin()),
                    resp.interact_pointer_pos(),
                ) {
                    let d = (cur - origin) / scale_px.max(0.01);
                    let mut ucx = drag.start_x + d.x;
                    let mut ucy = drag.start_y + d.y;
                    drag.snap_x_guide = None;
                    drag.snap_y_guide = None;

                    let bypass_snap = ui.input(|i| i.modifiers.alt);
                    if workspace.snap_enabled && !bypass_snap {
                        let threshold = (8.0 / scale_px.max(0.25)).clamp(4.0, 14.0);
                        let [hw, hh] = drag.multi_half_size_canvas;
                        let half_pw = pw as f32 * 0.5;
                        let half_ph = ph as f32 * 0.5;
                        let mut targets_x = vec![0.0_f32, -half_pw, half_pw];
                        let mut targets_y = vec![0.0_f32, -half_ph, half_ph];
                        for &(oid, orect, ox, oy, _, _, _) in &bboxes {
                            if drag.multi_items.iter().any(|(id, _, _, _, _, _)| *id == oid) {
                                continue;
                            }
                            let ohw = orect.width() / scale_px.max(0.01) * 0.5;
                            let ohh = orect.height() / scale_px.max(0.01) * 0.5;
                            targets_x.extend([ox, ox - ohw, ox + ohw]);
                            targets_y.extend([oy, oy - ohh, oy + ohh]);
                        }
                        let mut best_dx = threshold + 1.0;
                        let mut snapped_x: Option<(f32, f32)> = None;
                        for tx in targets_x {
                            for anchor_off in [0.0_f32, -hw, hw] {
                                let err = ((ucx + anchor_off) - tx).abs();
                                if err < best_dx {
                                    best_dx = err;
                                    snapped_x = Some((tx - anchor_off, tx));
                                }
                            }
                        }
                        if let Some((nx, gx)) = snapped_x {
                            ucx = nx;
                            drag.snap_x_guide = Some(gx);
                        }
                        let mut best_dy = threshold + 1.0;
                        let mut snapped_y: Option<(f32, f32)> = None;
                        for ty in targets_y {
                            for anchor_off in [0.0_f32, -hh, hh] {
                                let err = ((ucy + anchor_off) - ty).abs();
                                if err < best_dy {
                                    best_dy = err;
                                    snapped_y = Some((ty - anchor_off, ty));
                                }
                            }
                        }
                        if let Some((ny, gy)) = snapped_y {
                            ucy = ny;
                            drag.snap_y_guide = Some(gy);
                        }
                    }

                    let eff_dx = ucx - drag.start_x;
                    let eff_dy = ucy - drag.start_y;
                    let batch: Vec<(Uuid, f32, f32, f32, f32, f32)> = drag
                        .multi_items
                        .iter()
                        .map(|&(id, ox, oy, osx, osy, orot)| (id, ox + eff_dx, oy + eff_dy, osx, osy, orot))
                        .collect();
                    actions.transform_layers_batch = Some(batch);
                    if let Some(ur) = multi_union_rect {
                        hud_badge = Some((
                            Pos2::new(
                                ur.center().x,
                                (ur.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                            ),
                            format!("X: {:.0}  Y: {:.0}", ucx, ucy),
                        ));
                    }
                }
            } else if let Some(lid) = drag.layer_id {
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
                                    (srect.bottom() + 20.0).min(viewport_rect.bottom() - 14.0),
                                ),
                                format!("X: {:.0}  Y: {:.0}", nx, ny),
                            ));
                        }
                    }
                }
            }
        }
        if resp.drag_stopped() {
            if let (Some(m_start), Some(m_end)) = (drag.marquee_start, drag.marquee_cur) {
                let mrect = egui::Rect::from_two_pos(m_start, m_end);
                if mrect.width() > 4.0 || mrect.height() > 4.0 {
                    let hit_ids: Vec<Uuid> = bboxes
                        .iter()
                        .filter(|(_, r, _, _, _, _, _)| mrect.intersects(*r))
                        .map(|(id, _, _, _, _, _, _)| *id)
                        .collect();
                    if !hit_ids.is_empty() {
                        actions.select_layers = Some(hit_ids);
                    } else if !multi_mod {
                        actions.deselect_layer = true;
                    }
                }
            }
            drag = FormaDragState::default();
        }

        // Gambar garis bantu Smart Snap saat menggeser maupun melebarkan layer tunggal & multi-seleksi
        if (drag.layer_id.is_some() || drag.is_multi) && !drag.is_rotate {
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

        // Gambar garis bantu rotasi saat sedang memutar
        if (drag.layer_id.is_some() || drag.is_multi) && drag.is_rotate {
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

        // Gambar pil HUD nilai langsung (posisi / rotasi / skala)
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
