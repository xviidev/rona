use crate::components::button::{icon_button, pill_toggle, ButtonSize};
use crate::components::icons::Icon;
use crate::components::input::{compact_number_row, labeled_row, UnitPlacement};
use crate::state::{ClipMaskParams, MaskShapeKind, ReelActions, ReelUiState};
use crate::theme;
use egui::{CornerRadius, Margin, Pos2, RichText, Stroke, Vec2};
use rona_core::{MaskCombineMode, MaskKind, Rona};
use uuid::Uuid;

pub struct MaskEntry<'a> {
    pub node: &'a Rona,
    pub shape: MaskShapeKind,
    pub mode: MaskCombineMode,
    pub inverted: bool,
    pub feather: f32,
}

pub const MASK_SHAPES: &[(MaskShapeKind, &str)] = &[
    (MaskShapeKind::Linear, "Linear"),
    (MaskShapeKind::Mirror, "Mirror"),
    (MaskShapeKind::Circle, "Lingkaran"),
    (MaskShapeKind::Rect, "Persegi"),
    (MaskShapeKind::Capsule, "Kapsul"),
    (MaskShapeKind::Triangle, "Segitiga"),
    (MaskShapeKind::Star, "Bintang"),
    (MaskShapeKind::Heart, "Hati"),
];

pub fn shape_from_name(name: &str) -> MaskShapeKind {
    match name {
        "__mask_linear" => MaskShapeKind::Linear,
        "__mask_mirror" => MaskShapeKind::Mirror,
        "__mask_circle" => MaskShapeKind::Circle,
        "__mask_rect" => MaskShapeKind::Rect,
        "__mask_capsule" => MaskShapeKind::Capsule,
        "__mask_triangle" => MaskShapeKind::Triangle,
        "__mask_star" => MaskShapeKind::Star,
        "__mask_heart" => MaskShapeKind::Heart,
        _ => MaskShapeKind::None,
    }
}

pub fn shape_label(shape: MaskShapeKind) -> &'static str {
    match shape {
        MaskShapeKind::None => "Tidak Ada",
        MaskShapeKind::Linear => "Linear",
        MaskShapeKind::Mirror => "Mirror",
        MaskShapeKind::Circle => "Lingkaran",
        MaskShapeKind::Rect => "Persegi",
        MaskShapeKind::Capsule => "Kapsul",
        MaskShapeKind::Triangle => "Segitiga",
        MaskShapeKind::Star => "Bintang",
        MaskShapeKind::Heart => "Hati",
    }
}

pub fn mode_label(mode: MaskCombineMode) -> &'static str {
    match mode {
        MaskCombineMode::Add => "Add",
        MaskCombineMode::Subtract => "Subtract",
        MaskCombineMode::Intersect => "Intersect",
    }
}

pub fn collect_clip_masks(clip: &Rona) -> Vec<MaskEntry<'_>> {
    let mut out = Vec::new();
    for child in &clip.children {
        let shape = shape_from_name(child.name.as_str());
        if shape == MaskShapeKind::None {
            continue;
        }
        let spec = clip
            .style
            .masks
            .iter()
            .find(|s| s.mask_node_id == Some(child.id));
        let node_blur = child
            .style
            .filters
            .iter()
            .filter_map(|f| match f {
                rona_core::FilterEffect::Blur { radius } => Some(*radius),
                _ => None,
            })
            .fold(0.0_f32, f32::max);
        let feather = if node_blur > 0.0 {
            node_blur
        } else {
            spec.map_or(0.0, |s| s.feather)
        };
        out.push(MaskEntry {
            node: child,
            shape,
            mode: spec.map_or(MaskCombineMode::Add, |s| s.mode),
            inverted: spec.is_some_and(|s| s.kind == MaskKind::InvertedAlpha),
            feather,
        });
    }
    out
}

pub fn paint_mask_shape_icon(
    painter: &egui::Painter,
    center: Pos2,
    shape: MaskShapeKind,
    color: egui::Color32,
) {
    let stroke = Stroke::new(1.4, color);
    match shape {
        MaskShapeKind::None => {
            painter.circle_stroke(center, 5.8, stroke);
            painter.line_segment(
                [center + Vec2::new(-4.0, 4.0), center + Vec2::new(4.0, -4.0)],
                stroke,
            );
        }
        MaskShapeKind::Linear => {
            painter.line_segment(
                [center + Vec2::new(-7.0, 1.5), center + Vec2::new(7.0, 1.5)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(0.0, -3.5), center + Vec2::new(0.0, 1.5)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(-2.5, -1.5), center + Vec2::new(0.0, -4.0)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(2.5, -1.5), center + Vec2::new(0.0, -4.0)],
                stroke,
            );
        }
        MaskShapeKind::Mirror => {
            painter.line_segment(
                [center + Vec2::new(-7.0, -3.2), center + Vec2::new(7.0, -3.2)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(-7.0, 3.2), center + Vec2::new(7.0, 3.2)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(0.0, -3.2), center + Vec2::new(0.0, 3.2)],
                Stroke::new(1.2, color),
            );
        }
        MaskShapeKind::Circle => {
            painter.circle_stroke(center, 6.2, stroke);
        }
        MaskShapeKind::Rect => {
            painter.rect_stroke(
                egui::Rect::from_center_size(center, Vec2::new(13.0, 10.0)),
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        MaskShapeKind::Capsule => {
            painter.rect_stroke(
                egui::Rect::from_center_size(center, Vec2::new(14.0, 9.0)),
                CornerRadius::same(5),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        MaskShapeKind::Triangle => {
            let pts = vec![
                center + Vec2::new(0.0, -6.0),
                center + Vec2::new(6.2, 5.2),
                center + Vec2::new(-6.2, 5.2),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        MaskShapeKind::Star => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 6.8 } else { 3.0 };
                pts.push(center + Vec2::new(angle.cos() * r, angle.sin() * r));
            }
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        MaskShapeKind::Heart => {
            let pts = vec![
                center + Vec2::new(0.0, 5.8),
                center + Vec2::new(-6.0, 0.2),
                center + Vec2::new(-6.2, -3.5),
                center + Vec2::new(-3.2, -5.5),
                center + Vec2::new(0.0, -3.0),
                center + Vec2::new(3.2, -5.5),
                center + Vec2::new(6.2, -3.5),
                center + Vec2::new(6.0, 0.2),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
    }
}

/// Konten tab khusus Mask di Right Inspector Panel (mendukung multi-mask).
pub fn show_mask_tab(
    ui: &mut egui::Ui,
    t_idx: usize,
    clip: &Rona,
    ui_state: &mut ReelUiState,
    actions: &mut ReelActions,
) {
    let entries = collect_clip_masks(clip);
    let active_mask_id: Option<Uuid> = ui_state
        .selected_mask_id
        .filter(|id| entries.iter().any(|e| e.node.id == *id))
        .or_else(|| entries.first().map(|e| e.node.id));

    // 1. Pemilih Bentuk Mask (klik untuk menambah mask baru)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for &(mk, tip) in MASK_SHAPES {
            let active = active_mask_id
                .and_then(|id| entries.iter().find(|e| e.node.id == id))
                .is_some_and(|e| e.shape == mk);
            let (btn_rect, resp) =
                ui.allocate_exact_size(Vec2::new(34.0, 28.0), egui::Sense::click());
            let bg = if active {
                theme::PRIMARY.linear_multiply(0.18)
            } else if resp.hovered() {
                theme::ACCENT_ACTIVE
            } else {
                theme::CARD
            };
            let border = if active { theme::PRIMARY } else { theme::BORDER };
            let fg = if active {
                theme::PRIMARY
            } else {
                theme::FOREGROUND
            };
            ui.painter().rect(
                btn_rect,
                CornerRadius::same(6),
                bg,
                Stroke::new(if active { 1.3 } else { 1.0 }, border),
                egui::StrokeKind::Inside,
            );
            paint_mask_shape_icon(ui.painter(), btn_rect.center(), mk, fg);
            if resp.on_hover_text(format!("Tambah Mask {tip}")).clicked() {
                actions.add_clip_mask = Some((t_idx, clip.id, mk));
                ui_state.mask_gizmo_active = true;
                ui_state.monitor_gizmo_active = false;
            }
        }
    });

    if entries.is_empty() {
        ui.add_space(6.0);
        ui.label(
            RichText::new("Pilih bentuk di atas untuk menambahkan mask pada klip ini.")
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );
        return;
    }

    // 2. Daftar Mask Aktif (rapi & ringkas untuk multi-mask)
    ui.add_space(4.0);
    for (idx, entry) in entries.iter().enumerate() {
        let is_sel = Some(entry.node.id) == active_mask_id;
        let row_bg = if is_sel {
            theme::PRIMARY.linear_multiply(0.15)
        } else {
            theme::CARD
        };
        let row_border = if is_sel { theme::PRIMARY } else { theme::BORDER };
        let frame_resp = egui::Frame::NONE
            .fill(row_bg)
            .stroke(Stroke::new(1.0, row_border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (icon_r, _) =
                        ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                    paint_mask_shape_icon(
                        ui.painter(),
                        icon_r.center(),
                        entry.shape,
                        if is_sel {
                            theme::PRIMARY
                        } else {
                            theme::FOREGROUND
                        },
                    );
                    let lbl = ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "Mask {} · {}",
                                idx + 1,
                                shape_label(entry.shape)
                            ))
                            .size(11.5)
                            .color(theme::FOREGROUND),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if lbl.clicked() {
                        ui_state.selected_mask_id = Some(entry.node.id);
                        ui_state.mask_gizmo_active = true;
                        ui_state.monitor_gizmo_active = false;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            Icon::Trash,
                            false,
                            ButtonSize::Small,
                            "Hapus mask ini",
                        )
                        .clicked()
                        {
                            actions.remove_clip_mask = Some((t_idx, clip.id, entry.node.id));
                            if ui_state.selected_mask_id == Some(entry.node.id) {
                                ui_state.selected_mask_id = None;
                            }
                        }
                        ui.label(
                            RichText::new(mode_label(entry.mode))
                                .size(10.5)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    });
                });
            });
        if frame_resp.response.interact(egui::Sense::click()).clicked() {
            ui_state.selected_mask_id = Some(entry.node.id);
            ui_state.mask_gizmo_active = true;
            ui_state.monitor_gizmo_active = false;
        }
    }

    // 3. Pengaturan Mask Terpilih
    let Some(sel_entry) = active_mask_id.and_then(|id| entries.iter().find(|e| e.node.id == id))
    else {
        return;
    };

    let cur_shape = sel_entry.shape;
    let mut cur_mode = sel_entry.mode;
    let mut mask_inverted = sel_entry.inverted;
    let mut mask_feather = sel_entry.feather;
    let mut mask_x = sel_entry.node.placement.x;
    let mut mask_y = sel_entry.node.placement.y;
    let mut mask_width_pct = sel_entry.node.placement.scale_x * 100.0;
    let mut mask_height_pct = sel_entry.node.placement.scale_y * 100.0;
    let mut mask_rotation_deg = sel_entry.node.placement.rotation_deg;
    let mut mask_opacity_pct = sel_entry.node.style.opacity * 100.0;
    let mut mask_changed = false;

    ui.add_space(6.0);
    labeled_row(ui, "Mode", |ui| {
        egui::ComboBox::from_id_salt((clip.id, sel_entry.node.id, "mask_mode_select"))
            .width(126.0)
            .selected_text(mode_label(cur_mode))
            .show_ui(ui, |ui| {
                for m in [
                    MaskCombineMode::Add,
                    MaskCombineMode::Subtract,
                    MaskCombineMode::Intersect,
                ] {
                    if ui.selectable_label(cur_mode == m, mode_label(m)).clicked() {
                        cur_mode = m;
                        mask_changed = true;
                    }
                }
            });
    });

    labeled_row(ui, "Invert", |ui| {
        if pill_toggle(
            ui,
            if mask_inverted { "Aktif" } else { "Mati" },
            mask_inverted,
        ) {
            mask_inverted = !mask_inverted;
            mask_changed = true;
        }
    });

    if compact_number_row(
        ui,
        "Posisi X",
        &mut mask_x,
        -1080.0..=1080.0,
        1.0,
        "px",
        UnitPlacement::End,
        0,
    ) {
        mask_changed = true;
    }
    if compact_number_row(
        ui,
        "Posisi Y",
        &mut mask_y,
        -1920.0..=1920.0,
        1.0,
        "px",
        UnitPlacement::End,
        0,
    ) {
        mask_changed = true;
    }
    if compact_number_row(
        ui,
        "Lebar",
        &mut mask_width_pct,
        10.0..=300.0,
        1.0,
        "%",
        UnitPlacement::End,
        0,
    ) {
        mask_changed = true;
    }
    if compact_number_row(
        ui,
        "Tinggi",
        &mut mask_height_pct,
        10.0..=300.0,
        1.0,
        "%",
        UnitPlacement::End,
        0,
    ) {
        mask_changed = true;
    }
    if compact_number_row(
        ui,
        "Rotasi",
        &mut mask_rotation_deg,
        -180.0..=180.0,
        0.5,
        "°",
        UnitPlacement::End,
        1,
    ) {
        mask_changed = true;
    }
    if compact_number_row(
        ui,
        "Feather",
        &mut mask_feather,
        0.0..=200.0,
        0.5,
        "px",
        UnitPlacement::End,
        0,
    ) {
        mask_changed = true;
    }
    if compact_number_row(
        ui,
        "Opasitas",
        &mut mask_opacity_pct,
        0.0..=100.0,
        1.0,
        "%",
        UnitPlacement::End,
        0,
    ) {
        mask_changed = true;
    }

    if mask_changed {
        ui_state.mask_gizmo_active = true;
        ui_state.monitor_gizmo_active = false;
        actions.set_clip_mask = Some(ClipMaskParams {
            track_idx: t_idx,
            clip_id: clip.id,
            mask_id: Some(sel_entry.node.id),
            shape: cur_shape,
            mode: cur_mode,
            inverted: mask_inverted,
            feather: mask_feather,
            x: mask_x,
            y: mask_y,
            width_pct: mask_width_pct,
            height_pct: mask_height_pct,
            rotation_deg: mask_rotation_deg,
            opacity: (mask_opacity_pct / 100.0).clamp(0.0, 1.0),
        });
    }
}
