use crate::components::button::{icon_button, symbol_button, ButtonSize, IconButtonSize};
use crate::components::gizmo::draw_selection_gizmo;
use crate::components::icons::Icon;
use crate::state::{FormaActions, FormaUiState, MediaItemUi};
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
}

pub fn show_page_strip(
    ui: &mut egui::Ui,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    let page_bar = egui::Panel::bottom("forma_pages_bar")
        .exact_size(44.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .inner_margin(Margin::symmetric(12, 6)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (idx, p) in workspace.pages().iter().enumerate() {
                    let active = idx == workspace.active_page_idx;
                    let fill = if active {
                        theme::FORMA_SURFACE
                    } else {
                        theme::CARD
                    };
                    let fg = if active {
                        theme::FORMA_INK
                    } else {
                        theme::MUTED_FOREGROUND
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(&p.name).size(11.5).color(fg))
                                .fill(fill)
                                .stroke(Stroke::new(
                                    1.0,
                                    if active {
                                        theme::FORMA_INK
                                    } else {
                                        theme::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                .min_size(Vec2::new(72.0, 28.0)),
                        )
                        .clicked()
                    {
                        actions.select_page = Some(idx);
                    }
                }
                if symbol_button(ui, "+", false, ButtonSize::Small, "Tambah halaman baru").clicked()
                {
                    actions.add_page = true;
                }
                if icon_button(
                    ui,
                    Icon::Copy,
                    false,
                    IconButtonSize::Small,
                    "Gandakan halaman aktif",
                )
                .clicked()
                {
                    actions.duplicate_page = true;
                }
                if workspace.pages().len() > 1
                    && icon_button(
                        ui,
                        Icon::Trash,
                        false,
                        IconButtonSize::Small,
                        "Hapus halaman aktif",
                    )
                    .clicked()
                {
                    actions.delete_page = Some(workspace.active_page_idx);
                }
            });
        });
    theme::draw_panel_border(ui.ctx(), &page_bar.response, theme::EdgeSide::Top);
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

    let pan_resp = ui.interact(
        viewport_rect,
        ui.scope_id().with("forma_canvas_pan"),
        egui::Sense::drag(),
    );
    if pan_resp.dragged() {
        ui_state.canvas_pan += pan_resp.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if ui.rect_contains_pointer(viewport_rect)
        && ui.input(|i| i.pointer.middle_down())
        && ui_state.canvas_zoom > 1.0
    {
        ui_state.canvas_pan += ui.input(|i| i.pointer.delta());
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if pan_resp.hovered() && ui_state.canvas_zoom > 1.0 {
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

    if zoom <= 1.0 {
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

    let resp = ui.interact(canvas_rect, drag_id, egui::Sense::click_and_drag());

    if let Some(sid) = workspace.selected_layer_id {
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

    if resp.drag_started() {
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
                };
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
                    if workspace.snap_enabled {
                        if nx.abs() < 12.0 {
                            nx = 0.0;
                        }
                        if ny.abs() < 12.0 {
                            ny = 0.0;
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
    }
    ui.ctx().data_mut(|d| d.insert_temp(drag_id, drag));

    let zoom_bar = egui::Rect::from_center_size(
        Pos2::new(viewport_rect.max.x - 84.0, viewport_rect.max.y - 24.0),
        Vec2::new(136.0, 30.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(zoom_bar), |ui| {
        egui::Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(18, 18, 25, 225))
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if symbol_button(ui, "−", false, ButtonSize::Small, "Perkecil kanvas")
                        .clicked()
                    {
                        ui_state.canvas_zoom = (ui_state.canvas_zoom - 0.15).max(0.25);
                    }
                    let pct = (ui_state.canvas_zoom * 100.0).round() as u32;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{}%", pct))
                                    .monospace()
                                    .size(11.0)
                                    .color(theme::FOREGROUND),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(40.0, 22.0)),
                        )
                        .clicked()
                    {
                        ui_state.canvas_zoom = 1.0;
                        ui_state.canvas_pan = Vec2::ZERO;
                    }
                    if symbol_button(ui, "+", false, ButtonSize::Small, "Perbesar kanvas")
                        .clicked()
                    {
                        ui_state.canvas_zoom = (ui_state.canvas_zoom + 0.15).min(4.0);
                    }
                });
            });
    });
}
