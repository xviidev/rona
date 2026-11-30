use crate::components::button::{icon_button, subtle_button, IconButtonSize};
use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::components::input::{
    compact_number_row, keyframe_controls, keyframed_number_row, rich_text_input_editor, segmented_group, select_row,
    switch_row, KeyframeRowAction, KeyframeRowState, UnitPlacement,
};
use crate::components::panel::{empty_state, panel_content, panel_section, panel_tab, panel_tabs};
use crate::components::slider::stacked_slider_row;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{
    AnimProp, BlendMode, CanvasBackground, ColorAdjust, CropRect, EasingKind,
    FilterEffect, InnerShadow, InputKind, MediaFit, MotionPreset, MotionPresetKind, Paint, Rona,
    RonaBody, RonaPackage, RonaPlacement, StrokeAlign, StrokeSpec, TransitionKind,
};
use rona_reel::ReelWorkspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Dasar,
    Mask,
    Input,
    Adjust,
    Suara,
    Animasi,
    Properti,
}

impl InspectorTab {
    fn label(self) -> &'static str {
        match self {
            Self::Dasar => "Dasar",
            Self::Mask => "Mask",
            Self::Input => "Input",
            Self::Adjust => "Sesuaikan",
            Self::Suara => "Suara",
            Self::Animasi => "Animasi",
            Self::Properti => "Properti",
        }
    }
}

pub fn panel_title_for_selection(workspace: &ReelWorkspace) -> &'static str {
    let Some((t_idx, clip)) = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id))
    else {
        return "Properti";
    };

    match &clip.body {
        RonaBody::Transition { .. } => "Transisi",
        RonaBody::Text(_) => "Teks",
        RonaBody::Image { .. } => "Foto",
        RonaBody::Audio { .. } => "Audio",
        RonaBody::Video { .. } => "Video",
        _ => match t_idx {
            0 => "Elemen",
            1 => "Video",
            _ => "Audio",
        },
    }
}

fn tabs_for_clip(t_idx: usize, clip: &Rona) -> &'static [InspectorTab] {
    match &clip.body {
        RonaBody::Video { .. } => &[
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Adjust,
            InspectorTab::Suara,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        RonaBody::Image { .. } => &[
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Adjust,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        RonaBody::Audio { .. } => &[InspectorTab::Suara, InspectorTab::Properti],
        RonaBody::Transition { .. } => &[],
        RonaBody::ComponentRef { .. } => &[
            InspectorTab::Dasar,
            InspectorTab::Mask,
            InspectorTab::Input,
            InspectorTab::Animasi,
            InspectorTab::Properti,
        ],
        _ => match t_idx {
            1 => &[
                InspectorTab::Dasar,
                InspectorTab::Mask,
                InspectorTab::Adjust,
                InspectorTab::Suara,
                InspectorTab::Animasi,
                InspectorTab::Properti,
            ],
            2 => &[InspectorTab::Suara, InspectorTab::Properti],
            _ => &[
                InspectorTab::Dasar,
                InspectorTab::Mask,
                InspectorTab::Animasi,
                InspectorTab::Properti,
            ],
        },
    }
}

pub fn show(
    ui: &mut egui::Ui,
    ui_state: &mut ReelUiState,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let found = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id));

    let Some((t_idx, clip)) = found else {
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                let avail_w = ui.available_width().max(180.0);
                empty_state(
                    ui,
                    avail_w,
                    "Belum Ada Klip Terpilih",
                    Some("Klik bar klip di timeline atau klik elemen/video di canvas untuk mengedit properti."),
                );
            });
        return;
    };

    // Header ringkas nama klip + ikon tipe
    egui::Frame::NONE
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 2,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (track_icon, track_tip) = match &clip.body {
                RonaBody::Transition { .. } => (Icon::Blend, "Transisi"),
                RonaBody::Text(_) => (Icon::Type, "Teks"),
                RonaBody::Image { .. } => (Icon::Scan, "Foto"),
                RonaBody::Audio { .. } => (Icon::Music, "Audio"),
                RonaBody::Video { .. } => (Icon::Video, "Video"),
                _ => match t_idx {
                    0 => (Icon::Shapes, "Elemen"),
                    1 => (Icon::Video, "Video"),
                    _ => (Icon::Music, "Audio"),
                },
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (icon_box, icon_resp) =
                    ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                ui.painter().rect(
                    icon_box,
                    CornerRadius::same(6),
                    theme::CARD,
                    Stroke::new(1.0, theme::BORDER),
                    egui::StrokeKind::Inside,
                );
                track_icon.image(13.0, theme::MUTED_FOREGROUND).paint_at(
                    ui,
                    egui::Rect::from_center_size(icon_box.center(), Vec2::splat(13.0)),
                );
                icon_resp.on_hover_text(track_tip);

                ui.add(
                    egui::Label::new(
                        RichText::new(&clip.name)
                            .size(12.5)
                            .strong()
                            .color(theme::FOREGROUND),
                    )
                    .truncate(),
                );
            });
        });

    let tabs = tabs_for_clip(t_idx, clip);
    if tabs.is_empty() {
        // Transisi: langsung tampilkan kartu transisi tanpa tab
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("transition_inspector_scroll", clip.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        show_transition_card(ui, t_idx, clip, actions);
                    });
            });
        return;
    }

    let tab_state_id = ui.scope_id().with(("inspector_tab", clip.id));
    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<InspectorTab>(tab_state_id))
        .unwrap_or(tabs[0]);
    if !tabs.contains(&active_tab) {
        active_tab = tabs[0];
    }

    panel_tabs(ui, ("inspector_tabs", clip.id), |ui| {
        for &tab in tabs {
            if panel_tab(ui, None, tab.label(), active_tab == tab) {
                active_tab = tab;
                if tab == InspectorTab::Mask {
                    ui_state.mask_gizmo_active = true;
                    ui_state.monitor_gizmo_active = false;
                } else {
                    ui_state.mask_gizmo_active = false;
                }
            }
        }
    });
    ui.ctx()
        .data_mut(|d| d.insert_temp(tab_state_id, active_tab));

    panel_content(ui, ("inspector_scroll", clip.id, active_tab as u8), |ui, avail_w| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        match active_tab {
            InspectorTab::Dasar => {
                show_basic_tab(ui, avail_w, t_idx, clip, workspace, ui_state, actions);
            }
            InspectorTab::Mask => {
                super::mask::show_mask_tab(ui, t_idx, clip, workspace, ui_state, actions);
            }
            InspectorTab::Input => {
                show_input_tab(ui, avail_w, t_idx, clip, &ui_state.elements, actions);
            }
            InspectorTab::Adjust => {
                show_adjust_tab(ui, avail_w, t_idx, clip, actions);
            }
            InspectorTab::Suara => {
                show_audio_tab(ui, avail_w, t_idx, clip, workspace, actions);
            }
            InspectorTab::Animasi => {
                show_animate_tab(ui, avail_w, t_idx, clip, workspace, actions);
            }
            InspectorTab::Properti => {
                show_properties_tab(ui, avail_w, t_idx, clip, actions);
            }
        }
    });
}

fn show_basic_tab(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    _ui_state: &mut ReelUiState,
    actions: &mut ReelActions,
) {
    // 1. Section Transformasi (evaluasi nilai live di playhead agar input selalu sinkron dengan monitor)
    let local_t = (workspace.current_time - clip.timing.start).max(0.0);
    let tf = rona_reel::eval_clip_anim(clip, workspace.current_time);
    let mut pl = clip.placement.clone();
    pl.x = tf.x;
    pl.y = tf.y;
    pl.scale_x = tf.scale_x;
    pl.scale_y = tf.scale_y;
    pl.rotation_deg = tf.rotation_deg;
    let mut pl_changed = false;
    let mut reset_pl = false;

    panel_section(
        ui,
        "sec_transform",
        "Transformasi",
        true,
        |ui| {
            if subtle_button(ui, "Reset") {
                reset_pl = true;
            }
        },
        |ui| {
        let mut scale_pct = pl.scale_x.abs() * 100.0;
        let flip_x_sign = if pl.scale_x < 0.0 { -1.0 } else { 1.0 };
        let flip_y_sign = if pl.scale_y < 0.0 { -1.0 } else { 1.0 };

        let mut row = |label: &str,
                       val: &mut f32,
                       kf_val: f32,
                       range: std::ops::RangeInclusive<f32>,
                       speed: f64,
                       unit: &str,
                       dec: usize,
                       prop: AnimProp| {
            let (prev_t, active, next_t) = rona_reel::prop_keyframe_nav(clip, local_t, &prop);
            let (ch, act) = keyframed_number_row(
                ui,
                label,
                val,
                range,
                speed,
                unit,
                UnitPlacement::End,
                dec,
                KeyframeRowState {
                    has_prev: prev_t.is_some(),
                    has_active: active,
                    has_next: next_t.is_some(),
                },
            );
            if ch {
                pl_changed = true;
            }
            match act {
                KeyframeRowAction::Prev => {
                    if let Some(pt) = prev_t {
                        actions.seek_to = Some(clip.timing.start + pt);
                    }
                }
                KeyframeRowAction::Next => {
                    if let Some(nt) = next_t {
                        actions.seek_to = Some(clip.timing.start + nt);
                    }
                }
                KeyframeRowAction::Toggle => {
                    actions.toggle_prop_keyframe = Some((t_idx, clip.id, prop, kf_val));
                }
                KeyframeRowAction::None => {}
            }
        };

        let cur_scale = pl.scale_x;
        let prev_scale_pct = scale_pct;
        row("Skala", &mut scale_pct, cur_scale, 10.0..=400.0, 1.0, "%", 0, AnimProp::ScaleX);
        if (scale_pct - prev_scale_pct).abs() > 1e-4 {
            let ratio = if prev_scale_pct.abs() > 1e-4 {
                scale_pct / prev_scale_pct
            } else {
                1.0
            };
            pl.scale_x = (scale_pct / 100.0) * flip_x_sign;
            pl.scale_y = (pl.scale_y.abs() * ratio).clamp(0.1, 4.0) * flip_y_sign;
        }
        let cur_x = pl.x;
        row("Posisi X", &mut pl.x, cur_x, -1080.0..=1080.0, 1.0, "px", 0, AnimProp::X);
        let cur_y = pl.y;
        row("Posisi Y", &mut pl.y, cur_y, -1920.0..=1920.0, 1.0, "px", 0, AnimProp::Y);
        let cur_rot = pl.rotation_deg;
        row("Rotasi", &mut pl.rotation_deg, cur_rot, -180.0..=180.0, 0.5, "°", 1, AnimProp::RotationDeg);
        let cur_sk_x = tf.skew_x;
        pl.skew_x = cur_sk_x;
        row("Skew X", &mut pl.skew_x, cur_sk_x, -60.0..=60.0, 0.5, "°", 1, AnimProp::SkewX);
        let cur_sk_y = tf.skew_y;
        pl.skew_y = cur_sk_y;
        row("Skew Y", &mut pl.skew_y, cur_sk_y, -60.0..=60.0, 0.5, "°", 1, AnimProp::SkewY);
        let cur_ax = tf.anchor_x;
        let mut ax_pct = cur_ax * 100.0;
        let (ax_prev, ax_active, ax_next) = rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::AnchorX);
        let (ax_ch, ax_act) = keyframed_number_row(
            ui,
            "Anchor X",
            &mut ax_pct,
            0.0..=100.0,
            1.0,
            "%",
            UnitPlacement::End,
            0,
            KeyframeRowState {
                has_prev: ax_prev.is_some(),
                has_active: ax_active,
                has_next: ax_next.is_some(),
            },
        );
        if ax_ch {
            pl.anchor_x = (ax_pct / 100.0).clamp(0.0, 1.0);
            pl_changed = true;
        }
        match ax_act {
            KeyframeRowAction::Prev => {
                if let Some(pt) = ax_prev {
                    actions.seek_to = Some(clip.timing.start + pt);
                }
            }
            KeyframeRowAction::Next => {
                if let Some(nt) = ax_next {
                    actions.seek_to = Some(clip.timing.start + nt);
                }
            }
            KeyframeRowAction::Toggle => {
                actions.toggle_prop_keyframe = Some((t_idx, clip.id, AnimProp::AnchorX, cur_ax));
            }
            KeyframeRowAction::None => {}
        }
        let cur_ay = tf.anchor_y;
        let mut ay_pct = cur_ay * 100.0;
        let (ay_prev, ay_active, ay_next) = rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::AnchorY);
        let (ay_ch, ay_act) = keyframed_number_row(
            ui,
            "Anchor Y",
            &mut ay_pct,
            0.0..=100.0,
            1.0,
            "%",
            UnitPlacement::End,
            0,
            KeyframeRowState {
                has_prev: ay_prev.is_some(),
                has_active: ay_active,
                has_next: ay_next.is_some(),
            },
        );
        if ay_ch {
            pl.anchor_y = (ay_pct / 100.0).clamp(0.0, 1.0);
            pl_changed = true;
        }
        match ay_act {
            KeyframeRowAction::Prev => {
                if let Some(pt) = ay_prev {
                    actions.seek_to = Some(clip.timing.start + pt);
                }
            }
            KeyframeRowAction::Next => {
                if let Some(nt) = ay_next {
                    actions.seek_to = Some(clip.timing.start + nt);
                }
            }
            KeyframeRowAction::Toggle => {
                actions.toggle_prop_keyframe = Some((t_idx, clip.id, AnimProp::AnchorY, cur_ay));
            }
            KeyframeRowAction::None => {}
        }
        },
    );

    if reset_pl {
        pl = RonaPlacement::default();
        pl_changed = true;
    }
    if pl_changed {
        actions.set_clip_placement = Some((t_idx, clip.id, pl));
    }

    // 2. Section Blend (Mode, Opasitas, Blur, Flip Horizontal / Vertikal)
    let mut opacity_pct = tf.opacity * 100.0;
    let mut blend = clip.style.blend_mode;
    let mut corner_r = clip.style.corner_radius[0];
    let mut crop = clip.style.crop.unwrap_or_default();
    let mut style_changed = false;
    let mut blur_val = if rona_reel::has_prop_keyframes(clip, &AnimProp::Blur) {
        tf.blur
    } else {
        clip.style
            .filters
            .iter()
            .find_map(|f| match f {
                FilterEffect::Blur { radius } => Some(*radius),
                _ => None,
            })
            .unwrap_or(tf.blur)
    };
    let mut blur_changed = false;
    let flip_h = clip.placement.scale_x < 0.0;
    let flip_v = clip.placement.scale_y < 0.0;

    panel_section(
        ui,
        "sec_blend",
        "Blend",
        true,
        |_| {},
        |ui| {
            let blend_opts = [
                (BlendMode::Normal, "Normal"),
                (BlendMode::Multiply, "Multiply"),
                (BlendMode::Screen, "Screen"),
                (BlendMode::Overlay, "Overlay"),
                (BlendMode::Darken, "Darken"),
                (BlendMode::Lighten, "Lighten"),
                (BlendMode::ColorDodge, "Color Dodge"),
                (BlendMode::ColorBurn, "Color Burn"),
                (BlendMode::HardLight, "Hard Light"),
                (BlendMode::SoftLight, "Soft Light"),
                (BlendMode::Difference, "Difference"),
                (BlendMode::Exclusion, "Exclusion"),
                (BlendMode::Hue, "Hue"),
                (BlendMode::Saturation, "Saturation"),
                (BlendMode::Color, "Color"),
                (BlendMode::Luminosity, "Luminosity"),
                (BlendMode::PlusLighter, "Plus Lighter"),
            ];
            let cur_blend_lbl = blend_opts
                .iter()
                .find(|(b, _)| *b == blend)
                .map(|(_, l)| *l)
                .unwrap_or("Normal");

            select_row(ui, (clip.id, "blend_mode"), "Mode", cur_blend_lbl, |ui| {
                for (bm, lbl) in blend_opts {
                    if ui.selectable_label(blend == bm, lbl).clicked() {
                        blend = bm;
                        style_changed = true;
                    }
                }
            });

            let (op_prev, op_active, op_next) =
                rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::Opacity);
            let cur_op_norm = opacity_pct / 100.0;
            let (op_ch, op_act) = keyframed_number_row(
                ui,
                "Opasitas",
                &mut opacity_pct,
                0.0..=100.0,
                1.0,
                "%",
                UnitPlacement::End,
                0,
                KeyframeRowState {
                    has_prev: op_prev.is_some(),
                    has_active: op_active,
                    has_next: op_next.is_some(),
                },
            );
            if op_ch {
                style_changed = true;
            }
            match op_act {
                KeyframeRowAction::Prev => {
                    if let Some(pt) = op_prev {
                        actions.seek_to = Some(clip.timing.start + pt);
                    }
                }
                KeyframeRowAction::Next => {
                    if let Some(nt) = op_next {
                        actions.seek_to = Some(clip.timing.start + nt);
                    }
                }
                KeyframeRowAction::Toggle => {
                    actions.toggle_prop_keyframe =
                        Some((t_idx, clip.id, AnimProp::Opacity, cur_op_norm));
                }
                KeyframeRowAction::None => {}
            }

            let (bl_prev, bl_active, bl_next) =
                rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::Blur);
            let cur_blur = blur_val;
            let (bl_ch, bl_act) = keyframed_number_row(
                ui,
                "Blur",
                &mut blur_val,
                0.0..=64.0,
                0.5,
                "px",
                UnitPlacement::End,
                1,
                KeyframeRowState {
                    has_prev: bl_prev.is_some(),
                    has_active: bl_active,
                    has_next: bl_next.is_some(),
                },
            );
            if bl_ch {
                blur_changed = true;
            }
            match bl_act {
                KeyframeRowAction::Prev => {
                    if let Some(pt) = bl_prev {
                        actions.seek_to = Some(clip.timing.start + pt);
                    }
                }
                KeyframeRowAction::Next => {
                    if let Some(nt) = bl_next {
                        actions.seek_to = Some(clip.timing.start + nt);
                    }
                }
                KeyframeRowAction::Toggle => {
                    actions.toggle_prop_keyframe = Some((t_idx, clip.id, AnimProp::Blur, cur_blur));
                }
                KeyframeRowAction::None => {}
            }

            if matches!(clip.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
                if compact_number_row(
                    ui,
                    "Radius Sudut",
                    &mut corner_r,
                    0.0..=120.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    style_changed = true;
                }
            }

            if let Some(sel) = segmented_group(
                ui,
                (clip.id, "flip_seg"),
                &[(None, "Flip H", flip_h), (None, "Flip V", flip_v)],
            ) {
                let mut flipped = clip.placement.clone();
                if sel == 0 {
                    flipped.scale_x = -flipped.scale_x;
                } else {
                    flipped.scale_y = -flipped.scale_y;
                }
                actions.set_clip_placement = Some((t_idx, clip.id, flipped));
            }
        },
    );

    if blur_changed {
        actions.set_clip_blur = Some((t_idx, clip.id, blur_val));
    }

    // 3. Section Kanvas (Background Select, Feather/Blur, Radius Sudut)
    if matches!(clip.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
        let cur_bg = workspace
            .root
            .canvas
            .as_ref()
            .and_then(|c| c.background.clone());
        let bg_kind_lbl = match &cur_bg {
            None => "Tidak Ada",
            Some(CanvasBackground::BlurredSource { .. }) => "Blur",
            Some(_) => "Warna Solid",
        };

        panel_section(
            ui,
            "sec_canvas_bg",
            "Kanvas",
            false,
            |_| {},
            |ui| {
                select_row(
                    ui,
                    (clip.id, "canvas_bg_select"),
                    "Background",
                    bg_kind_lbl,
                    |ui| {
                            if ui
                                .selectable_label(cur_bg.is_none(), "Tidak Ada")
                                .clicked()
                            {
                                actions.set_canvas_background = Some(None);
                            }
                            if ui
                                .selectable_label(
                                    matches!(cur_bg, Some(CanvasBackground::Paint(_))),
                                    "Warna Solid",
                                )
                                .clicked()
                            {
                                actions.set_canvas_background =
                                    Some(Some(CanvasBackground::solid("#000000")));
                            }
                            if ui
                                .selectable_label(
                                    matches!(cur_bg, Some(CanvasBackground::BlurredSource { .. })),
                                    "Blur",
                                )
                                .clicked()
                            {
                                actions.set_canvas_background =
                                    Some(Some(CanvasBackground::BlurredSource {
                                        blur: 24.0,
                                        opacity: 1.0,
                                        tint: None,
                                    }));
                            }
                    },
                );

                match cur_bg {
                    Some(CanvasBackground::BlurredSource {
                        mut blur,
                        mut opacity,
                        tint,
                    }) => {
                        let mut bg_changed = false;
                        if compact_number_row(
                            ui,
                            "Feather",
                            &mut blur,
                            0.0..=64.0,
                            0.5,
                            "px",
                            UnitPlacement::End,
                            0,
                        ) {
                            bg_changed = true;
                        }
                        let mut op_pct = opacity * 100.0;
                        if compact_number_row(
                            ui,
                            "Opasitas",
                            &mut op_pct,
                            0.0..=100.0,
                            1.0,
                            "%",
                            UnitPlacement::End,
                            0,
                        ) {
                            opacity = op_pct / 100.0;
                            bg_changed = true;
                        }
                        if bg_changed {
                            actions.set_canvas_background =
                                Some(Some(CanvasBackground::BlurredSource {
                                    blur,
                                    opacity,
                                    tint,
                                }));
                        }
                    }
                    Some(CanvasBackground::Paint(p)) => {
                        let cur_hex = p.primary_hex().to_string();
                        if let Some(new_hex) =
                            color_picker_field(ui, "inspector_canvas_bg", "Warna Latar", &cur_hex)
                        {
                            actions.set_canvas_background =
                                Some(Some(CanvasBackground::Paint(Paint::Solid(new_hex))));
                        }
                    }
                    _ => {}
                }
            },
        );

        // 4. Section Crop (terpisah sendiri)
        let has_crop = crop.left > 0.0 || crop.right > 0.0 || crop.top > 0.0 || crop.bottom > 0.0;
        let mut reset_crop = false;
        panel_section(
            ui,
            (clip.id, "sec_crop"),
            "Crop",
            has_crop,
            |ui| {
                if has_crop && subtle_button(ui, "Reset") {
                    reset_crop = true;
                }
            },
            |ui| {
                let mut cl = crop.left * 100.0;
                let mut cr = crop.right * 100.0;
                let mut ct = crop.top * 100.0;
                let mut cb = crop.bottom * 100.0;
                if compact_number_row(ui, "Kiri", &mut cl, 0.0..=45.0, 0.5, "%", UnitPlacement::End, 0) {
                    crop.left = cl / 100.0;
                    style_changed = true;
                }
                if compact_number_row(ui, "Kanan", &mut cr, 0.0..=45.0, 0.5, "%", UnitPlacement::End, 0) {
                    crop.right = cr / 100.0;
                    style_changed = true;
                }
                if compact_number_row(ui, "Atas", &mut ct, 0.0..=45.0, 0.5, "%", UnitPlacement::End, 0) {
                    crop.top = ct / 100.0;
                    style_changed = true;
                }
                if compact_number_row(ui, "Bawah", &mut cb, 0.0..=45.0, 0.5, "%", UnitPlacement::End, 0) {
                    crop.bottom = cb / 100.0;
                    style_changed = true;
                }
            },
        );
        if reset_crop {
            crop = CropRect::default();
            style_changed = true;
        }
    }

    // 5. Section Bayangan & Garis Tepi (DropShadow, InnerShadow, StrokeSpec)
    let mut ds_enabled = !clip.style.drop_shadows.is_empty();
    let mut ds = clip.style.drop_shadows.first().cloned().unwrap_or_default();
    let mut is_enabled = !clip.style.inner_shadows.is_empty();
    let mut inner_sh = clip.style.inner_shadows.first().cloned().unwrap_or(InnerShadow {
        color: "#00000080".to_string(),
        offset_x: 0.0,
        offset_y: 4.0,
        blur: 10.0,
        choke: 0.0,
    });
    let mut st_enabled = !clip.style.strokes.is_empty();
    let mut st = clip.style.strokes.first().cloned().unwrap_or(StrokeSpec {
        paint: Paint::Solid("#FFFFFF".to_string()),
        width: 8.0,
        align: StrokeAlign::Inside,
        ..Default::default()
    });
    let mut ss_changed = false;
    let mut reset_ss = false;
    let has_ss = ds_enabled || is_enabled || st_enabled;

    panel_section(
        ui,
        (clip.id, "sec_shadows_stroke"),
        "Bayangan & Garis Tepi",
        has_ss,
        |ui| {
            if has_ss && subtle_button(ui, "Reset") {
                reset_ss = true;
            }
        },
        |ui| {
            if switch_row(ui, (clip.id, "ds_sw"), "Bayangan Luar (Drop Shadow)", &mut ds_enabled) {
                ss_changed = true;
            }
            if ds_enabled {
                if let Some(nh) = color_picker_field(ui, (clip.id, "ds_col"), "Warna Bayangan", &ds.color) {
                    ds.color = nh;
                    ss_changed = true;
                }
                if compact_number_row(ui, "Offset X", &mut ds.offset_x, -200.0..=200.0, 1.0, "px", UnitPlacement::End, 0) {
                    ss_changed = true;
                }
                if compact_number_row(ui, "Offset Y", &mut ds.offset_y, -200.0..=200.0, 1.0, "px", UnitPlacement::End, 0) {
                    ss_changed = true;
                }
                if compact_number_row(ui, "Blur", &mut ds.blur, 0.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                    ss_changed = true;
                }
                if compact_number_row(ui, "Spread", &mut ds.spread, -40.0..=80.0, 1.0, "px", UnitPlacement::End, 0) {
                    ss_changed = true;
                }
            }

            ui.add_space(4.0);
            if switch_row(ui, (clip.id, "is_sw"), "Bayangan Dalam (Inner Shadow)", &mut is_enabled) {
                ss_changed = true;
            }
            if is_enabled {
                if let Some(nh) = color_picker_field(ui, (clip.id, "is_col"), "Warna Inner", &inner_sh.color) {
                    inner_sh.color = nh;
                    ss_changed = true;
                }
                if compact_number_row(ui, "Inner X", &mut inner_sh.offset_x, -120.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                    ss_changed = true;
                }
                if compact_number_row(ui, "Inner Y", &mut inner_sh.offset_y, -120.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                    ss_changed = true;
                }
                if compact_number_row(ui, "Inner Blur", &mut inner_sh.blur, 0.0..=80.0, 1.0, "px", UnitPlacement::End, 0) {
                    ss_changed = true;
                }
                if compact_number_row(ui, "Choke", &mut inner_sh.choke, 0.0..=40.0, 0.5, "px", UnitPlacement::End, 1) {
                    ss_changed = true;
                }
            }

            ui.add_space(4.0);
            if switch_row(ui, (clip.id, "st_sw"), "Garis Tepi (Border)", &mut st_enabled) {
                ss_changed = true;
            }
            if st_enabled {
                let st_hex = st.paint.primary_hex().to_string();
                if let Some(nh) = color_picker_field(ui, (clip.id, "st_col"), "Warna Border", &st_hex) {
                    st.paint = Paint::Solid(nh);
                    ss_changed = true;
                }
                if compact_number_row(ui, "Tebal", &mut st.width, 0.5..=64.0, 0.5, "px", UnitPlacement::End, 1) {
                    ss_changed = true;
                }
                let aligns = [StrokeAlign::Center, StrokeAlign::Inside, StrokeAlign::Outside];
                if let Some(sel) = segmented_group(
                    ui,
                    "Posisi",
                    &[
                        (None, "Tengah", st.align == StrokeAlign::Center),
                        (None, "Dalam", st.align == StrokeAlign::Inside),
                        (None, "Luar", st.align == StrokeAlign::Outside),
                    ],
                ) {
                    st.align = aligns[sel];
                    ss_changed = true;
                }
            }
        },
    );

    if reset_ss {
        ds_enabled = false;
        is_enabled = false;
        st_enabled = false;
        ss_changed = true;
    }
    if ss_changed {
        actions.set_clip_shadows_stroke = Some((
            t_idx,
            clip.id,
            if ds_enabled { Some(ds) } else { None },
            if is_enabled { Some(inner_sh) } else { None },
            if st_enabled { Some(st) } else { None },
        ));
    }

    if style_changed {
        let crop_opt = if crop.left > 0.0 || crop.right > 0.0 || crop.top > 0.0 || crop.bottom > 0.0 {
            Some(CropRect {
                left: crop.left,
                right: crop.right,
                top: crop.top,
                bottom: crop.bottom,
            })
        } else {
            None
        };
        actions.set_clip_style_props = Some((
            t_idx,
            clip.id,
            opacity_pct / 100.0,
            blend,
            [corner_r; 4],
            crop_opt,
        ));
    }
}

fn show_input_tab(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    elements: &[RonaPackage],
    actions: &mut ReelActions,
) {
    let RonaBody::ComponentRef {
        target_id,
        input_overrides,
        ..
    } = &clip.body
    else {
        return;
    };

    let Some(pkg) = elements.iter().find(|e| e.manifest.id == *target_id) else {
        empty_state(
            ui,
            avail_w,
            "Elemen Tidak Ditemukan",
            Some("Paket .rona untuk elemen ini tidak tersedia di folder elemen."),
        );
        return;
    };

    if pkg.root.inputs.is_empty() {
        empty_state(
            ui,
            avail_w,
            "Tidak Ada Input",
            Some("Elemen .rona ini tidak mendefinisikan input kustom."),
        );
        return;
    }

    panel_section(ui, (clip.id, "sec_elem_params"), "Input Elemen (.rona)", true, |_| {}, |ui| {
        for param in &pkg.root.inputs {
            let cur_val = input_overrides
                .get(&param.key)
                .unwrap_or(&param.default_value);
            match &param.kind {
                InputKind::Color => {
                    let hex = cur_val.as_str().unwrap_or("#ffffff");
                    if let Some(new_hex) =
                        color_picker_field(ui, (clip.id, &param.key), &param.label, hex)
                    {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::String(new_hex),
                        ));
                    }
                }
                InputKind::Number { min, max, .. } => {
                    let mut v = cur_val.as_f64().unwrap_or(1.0) as f32;
                    if stacked_slider_row(
                        ui,
                        &param.label,
                        &mut v,
                        (*min as f32)..=(*max as f32),
                        "",
                        2,
                    ) {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::json!(v),
                        ));
                    }
                }
                InputKind::Duration => {
                    let mut v = cur_val.as_f64().unwrap_or(1.0) as f32;
                    if stacked_slider_row(ui, &param.label, &mut v, 0.1..=30.0, " dtk", 2) {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::json!(v),
                        ));
                    }
                }
                InputKind::RichText { features } => {
                    let mut txt = cur_val.as_str().unwrap_or("").to_string();
                    let w = ui.available_width().max(120.0);
                    if rich_text_input_editor(
                        ui,
                        (clip.id, "input_rich", &param.key),
                        &param.label,
                        &mut txt,
                        features,
                        w,
                    ) {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::String(txt),
                        ));
                    }
                }
                InputKind::Text => {
                    let mut s = cur_val.as_str().unwrap_or("").to_string();
                    ui.label(
                        RichText::new(&param.label)
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    if ui.text_edit_singleline(&mut s).changed() {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::String(s),
                        ));
                    }
                }
                InputKind::Boolean => {
                    let mut b = cur_val.as_bool().unwrap_or(false);
                    if switch_row(ui, (clip.id, "input_bool", &param.key), &param.label, &mut b) {
                        actions.set_clip_input = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::Bool(b),
                        ));
                    }
                }
                InputKind::Select { options } => {
                    let cur_s = cur_val
                        .as_str()
                        .unwrap_or_else(|| options.first().map(|s| s.as_str()).unwrap_or(""));
                    select_row(ui, (clip.id, "input_sel", &param.key), &param.label, cur_s, |ui| {
                        for opt in options {
                            if ui.selectable_label(cur_s == opt, opt).clicked() {
                                actions.set_clip_input = Some((
                                    t_idx,
                                    clip.id,
                                    param.key.clone(),
                                    serde_json::Value::String(opt.clone()),
                                ));
                            }
                        }
                    });
                }
                _ => {}
            }
        }
    });
}

fn show_adjust_tab(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    let mut adj = clip.style.color_adjust().unwrap_or_default();
    let mut changed = false;

    let adj_active = !adj.is_neutral();
    let mut reset_adj = false;
    panel_section(
        ui,
        (clip.id, "sec_color_adjust"),
        "Penyesuaian Warna",
        true,
        |ui| {
            ui.add_enabled_ui(adj_active, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_adj = true;
                }
            });
        },
        |ui| {
            if stacked_slider_row(ui, "Eksposur", &mut adj.exposure, -2.0..=2.0, " EV", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Kecerahan", &mut adj.brightness, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Kontras", &mut adj.contrast, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Saturasi", &mut adj.saturation, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Vibransi", &mut adj.vibrance, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Suhu Warna", &mut adj.temperature, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Corak", &mut adj.tint, -1.0..=1.0, "", 2) {
                changed = true;
            }
        },
    );

    panel_section(
        ui,
        (clip.id, "sec_tone_detail"),
        "Nada & Detail",
        false,
        |_| {},
        |ui| {
            if stacked_slider_row(ui, "Sorotan", &mut adj.highlights, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Bayangan", &mut adj.shadows, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Putih", &mut adj.whites, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Hitam", &mut adj.blacks, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Pudar", &mut adj.fade, 0.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Kejernihan", &mut adj.clarity, -1.0..=1.0, "", 2) {
                changed = true;
            }
            if stacked_slider_row(ui, "Ketajaman", &mut adj.sharpen, 0.0..=1.0, "", 2) {
                changed = true;
            }
        },
    );

    if reset_adj {
        adj = ColorAdjust::default();
        changed = true;
    }
    if changed {
        actions.set_clip_color_adjust = Some((t_idx, clip.id, adj));
    }

    // Kunci Kroma — preset warna kunci + kemiripan, kehalusan, redam pantulan
    let existing_ck = clip.style.filters.iter().find_map(|f| match f {
        FilterEffect::ChromaKey {
            color,
            similarity,
            smoothness,
            spill,
        } => Some((color.clone(), *similarity, *smoothness, *spill)),
        _ => None,
    });
    let mut ck_enabled = existing_ck.is_some();
    let (mut ck_color, mut ck_sim, mut ck_smooth, mut ck_spill) = existing_ck
        .unwrap_or_else(|| ("#00B140".to_string(), 0.30_f32, 0.10_f32, 0.20_f32));
    let mut ck_changed = false;

    let mut reset_ck = false;
    let ck_active = ck_enabled;
    panel_section(
        ui,
        (clip.id, "sec_chroma_key"),
        "Kunci Kroma",
        ck_active,
        |ui| {
            ui.add_enabled_ui(ck_active, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_ck = true;
                }
            });
        },
        |ui| {
            if switch_row(ui, (clip.id, "chroma_key_sw"), "Aktifkan Kunci Kroma", &mut ck_enabled) {
                ck_changed = true;
            }
            ui.add_enabled_ui(ck_enabled, |ui| {
                let ck_presets = ["#00B140", "#0047BB", "#000000"];
                if let Some(sel) = segmented_group(
                    ui,
                    "Preset",
                    &[
                        (None, "Hijau", ck_color.eq_ignore_ascii_case(ck_presets[0])),
                        (None, "Biru", ck_color.eq_ignore_ascii_case(ck_presets[1])),
                        (None, "Hitam", ck_color.eq_ignore_ascii_case(ck_presets[2])),
                    ],
                ) {
                    ck_color = ck_presets[sel].to_string();
                    ck_changed = true;
                }
                if let Some(new_hex) = color_picker_field(
                    ui,
                    (clip.id, "chroma_key_color"),
                    "Warna Kunci",
                    &ck_color,
                ) {
                    ck_color = new_hex;
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Kemiripan", &mut ck_sim, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Kehalusan", &mut ck_smooth, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Redam Pantulan", &mut ck_spill, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
            });
        },
    );

    if reset_ck {
        ck_color = "#00B140".to_string();
        ck_sim = 0.30;
        ck_smooth = 0.10;
        ck_spill = 0.20;
        ck_changed = true;
    }
    if ck_changed {
        let payload = if ck_enabled {
            Some((ck_color, ck_sim, ck_smooth, ck_spill))
        } else {
            None
        };
        actions.set_clip_chroma_key = Some((t_idx, clip.id, payload));
    }

    // Efek GPU Kreatif (didukung penuh oleh FILTER_COMPUTE_WGSL & GAUSS_BLUR_WGSL)
    let mut vignette_int = 0.0_f32;
    let mut vignette_rad = 0.5_f32;
    let mut chroma_ab = 0.0_f32;
    let mut chroma_ab_ang = 0.0_f32;
    let mut glow_rad = 0.0_f32;
    let mut glow_int = 0.8_f32;
    let mut glow_col = "#FFFFFF".to_string();
    let mut motion_blur_dist = 0.0_f32;
    let mut motion_blur_ang = 0.0_f32;
    let mut hue_deg = 0.0_f32;
    let mut pixel_sz = 1.0_f32;
    let mut noise_amt = 0.0_f32;
    let mut noise_mono = true;
    let mut tint_amt = 0.0_f32;
    let mut tint_col = "#FF8844".to_string();

    for f in &clip.style.filters {
        match f {
            FilterEffect::Vignette { intensity, radius } => {
                vignette_int = *intensity;
                vignette_rad = *radius;
            }
            FilterEffect::ChromaticAberration { offset, angle_deg } => {
                chroma_ab = *offset;
                chroma_ab_ang = *angle_deg;
            }
            FilterEffect::Glow { radius, intensity, color } => {
                glow_rad = *radius;
                glow_int = *intensity;
                glow_col = color.clone();
            }
            FilterEffect::MotionBlur { distance, angle_deg } => {
                motion_blur_dist = *distance;
                motion_blur_ang = *angle_deg;
            }
            FilterEffect::HueRotate { deg } => hue_deg = *deg,
            FilterEffect::Pixelate { size } => pixel_sz = *size,
            FilterEffect::Noise { amount, monochrome } => {
                noise_amt = *amount;
                noise_mono = *monochrome;
            }
            FilterEffect::ColorTint { color, amount } => {
                tint_col = color.clone();
                tint_amt = *amount;
            }
            _ => {}
        }
    }

    let has_any_fx = vignette_int > 0.005
        || chroma_ab > 0.05
        || glow_rad > 0.1
        || motion_blur_dist > 0.1
        || hue_deg.abs() > 0.5
        || pixel_sz > 1.5
        || noise_amt > 0.005
        || tint_amt > 0.005;
    let mut fx_changed = false;
    let mut reset_fx = false;

    panel_section(
        ui,
        (clip.id, "sec_gpu_fx"),
        "Efek Visual",
        has_any_fx,
        |ui| {
            ui.add_enabled_ui(has_any_fx, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_fx = true;
                }
            });
        },
        |ui| {
            if stacked_slider_row(ui, "Vignette", &mut vignette_int, 0.0..=1.0, "", 2) {
                fx_changed = true;
            }
            ui.add_enabled_ui(vignette_int > 0.005, |ui| {
                if stacked_slider_row(ui, "Radius Vignette", &mut vignette_rad, 0.05..=1.0, "", 2) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Radius Cahaya", &mut glow_rad, 0.0..=48.0, "px", 1) {
                fx_changed = true;
            }
            ui.add_enabled_ui(glow_rad > 0.1, |ui| {
                if stacked_slider_row(ui, "Intensitas Cahaya", &mut glow_int, 0.0..=2.0, "", 2) {
                    fx_changed = true;
                }
                if let Some(nh) = color_picker_field(ui, (clip.id, "glow_col"), "Warna Cahaya", &glow_col) {
                    glow_col = nh;
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Aberasi Kromatik", &mut chroma_ab, 0.0..=24.0, "px", 1) {
                fx_changed = true;
            }
            ui.add_enabled_ui(chroma_ab > 0.05, |ui| {
                if stacked_slider_row(ui, "Sudut Aberasi", &mut chroma_ab_ang, -180.0..=180.0, "°", 0) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Blur Gerak", &mut motion_blur_dist, 0.0..=32.0, "px", 1) {
                fx_changed = true;
            }
            ui.add_enabled_ui(motion_blur_dist > 0.1, |ui| {
                if stacked_slider_row(ui, "Sudut Blur Gerak", &mut motion_blur_ang, -180.0..=180.0, "°", 0) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Putar Rona", &mut hue_deg, -180.0..=180.0, "°", 0) {
                fx_changed = true;
            }
            if stacked_slider_row(ui, "Pikselasi", &mut pixel_sz, 1.0..=64.0, "px", 0) {
                fx_changed = true;
            }
            if stacked_slider_row(ui, "Butiran Film", &mut noise_amt, 0.0..=1.0, "", 2) {
                fx_changed = true;
            }
            ui.add_enabled_ui(noise_amt > 0.005, |ui| {
                if switch_row(ui, (clip.id, "noise_mono"), "Butiran Monokrom", &mut noise_mono) {
                    fx_changed = true;
                }
            });
            if stacked_slider_row(ui, "Lapisan Warna", &mut tint_amt, 0.0..=1.0, "", 2) {
                fx_changed = true;
            }
            ui.add_enabled_ui(tint_amt > 0.005, |ui| {
                if let Some(nh) = color_picker_field(ui, (clip.id, "tint_col"), "Warna Lapisan", &tint_col) {
                    tint_col = nh;
                    fx_changed = true;
                }
            });
        },
    );

    if reset_fx {
        actions.set_clip_fx_filters = Some((t_idx, clip.id, Vec::new()));
    } else if fx_changed {
        let mut out_fx = Vec::new();
        if vignette_int > 0.005 {
            out_fx.push(FilterEffect::Vignette {
                intensity: vignette_int,
                radius: vignette_rad,
            });
        }
        if glow_rad > 0.1 {
            out_fx.push(FilterEffect::Glow {
                radius: glow_rad,
                intensity: glow_int,
                color: glow_col,
            });
        }
        if chroma_ab > 0.05 {
            out_fx.push(FilterEffect::ChromaticAberration {
                offset: chroma_ab,
                angle_deg: chroma_ab_ang,
            });
        }
        if motion_blur_dist > 0.1 {
            out_fx.push(FilterEffect::MotionBlur {
                distance: motion_blur_dist,
                angle_deg: motion_blur_ang,
            });
        }
        if hue_deg.abs() > 0.5 {
            out_fx.push(FilterEffect::HueRotate { deg: hue_deg });
        }
        if pixel_sz > 1.5 {
            out_fx.push(FilterEffect::Pixelate { size: pixel_sz });
        }
        if noise_amt > 0.005 {
            out_fx.push(FilterEffect::Noise {
                amount: noise_amt,
                monochrome: noise_mono,
            });
        }
        if tint_amt > 0.005 {
            out_fx.push(FilterEffect::ColorTint {
                color: tint_col,
                amount: tint_amt,
            });
        }
        actions.set_clip_fx_filters = Some((t_idx, clip.id, out_fx));
    }
}

fn show_audio_tab(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let (cur_scale, cur_px, cur_py, cur_op) =
        rona_reel::eval_clip_transform(clip, workspace.current_time);
    let local_t = (workspace.current_time - clip.timing.start)
        .clamp(0.0, rona_reel::clip_duration(clip));
    let mut volume_pct = rona_reel::clip_volume(clip) * 100.0;
    let mut speed = rona_reel::clip_speed(clip);
    let mut is_muted = rona_reel::clip_muted(clip);
    let mut is_reversed = rona_reel::clip_reversed(clip);
    let mut changed = false;

    panel_section(
        ui,
        (clip.id, "sec_audio_main"),
        "Pengaturan Suara",
        true,
        |_| {},
        |ui| {
            if switch_row(ui, (clip.id, "audio_mute_sw"), "Bisukan (Mute)", &mut is_muted) {
                actions.toggle_clip_flags = Some((t_idx, clip.id, is_muted, is_reversed));
            }
            if t_idx == 1
                && switch_row(ui, (clip.id, "audio_rev_sw"), "Putar Mundur (Reverse)", &mut is_reversed)
            {
                actions.toggle_clip_flags = Some((t_idx, clip.id, is_muted, is_reversed));
            }

            // Volume + Keyframe controls (AnimProp::Volume)
            let (vol_prev, vol_active, vol_next) =
                rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::Volume);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Keyframe Volume")
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match keyframe_controls(
                        ui,
                        KeyframeRowState {
                            has_prev: vol_prev.is_some(),
                            has_active: vol_active,
                            has_next: vol_next.is_some(),
                        },
                    ) {
                        KeyframeRowAction::Prev => {
                            if let Some(pt) = vol_prev {
                                actions.seek_to = Some(clip.timing.start + pt);
                            }
                        }
                        KeyframeRowAction::Next => {
                            if let Some(nt) = vol_next {
                                actions.seek_to = Some(clip.timing.start + nt);
                            }
                        }
                        KeyframeRowAction::Toggle => {
                            actions.toggle_prop_keyframe =
                                Some((t_idx, clip.id, AnimProp::Volume, volume_pct / 100.0));
                        }
                        KeyframeRowAction::None => {}
                    }
                });
            });

            if stacked_slider_row(ui, "Volume", &mut volume_pct, 0.0..=200.0, "%", 0) {
                changed = true;
            }
            if stacked_slider_row(ui, "Kecepatan", &mut speed, 0.25..=4.0, "x", 2) {
                changed = true;
            }
        },
    );

    if t_idx == 2 {
        panel_section(
            ui,
            (clip.id, "sec_audio_fade"),
            "Fade & Panning",
            true,
            |_| {},
            |ui| {
                let (mut fade_in, mut fade_out, mut pan) = rona_reel::clip_audio_params(clip);
                let mut fi = fade_in as f32;
                let mut fo = fade_out as f32;
                let mut changed_audio = false;
                if stacked_slider_row(ui, "Fade In", &mut fi, 0.0..=5.0, " dtk", 1) {
                    fade_in = fi as f64;
                    changed_audio = true;
                }
                if stacked_slider_row(ui, "Fade Out", &mut fo, 0.0..=5.0, " dtk", 1) {
                    fade_out = fo as f64;
                    changed_audio = true;
                }
                if stacked_slider_row(ui, "Pan (L/R)", &mut pan, -1.0..=1.0, "", 2) {
                    changed_audio = true;
                }
                if changed_audio {
                    actions.set_audio_fade_pan = Some((t_idx, clip.id, fade_in, fade_out, pan));
                }
            },
        );
    }

    if changed {
        actions.update_clip_props = Some((
            t_idx,
            clip.id,
            cur_scale,
            cur_px,
            cur_py,
            cur_op,
            volume_pct / 100.0,
            speed,
        ));
    }
}

fn easing_choices() -> &'static [(EasingKind, &'static str)] {
    &[
        (EasingKind::Linear, "Linear"),
        (EasingKind::EaseInCubic, "Ease In"),
        (EasingKind::EaseOutCubic, "Ease Out"),
        (EasingKind::EaseInOutCubic, "Ease In-Out"),
        (EasingKind::EaseOutBack, "Overshoot (Back)"),
        (EasingKind::EaseOutBounce, "Bounce"),
        (EasingKind::EaseOutElastic, "Elastic"),
    ]
}

fn easing_label(e: &EasingKind) -> &'static str {
    easing_choices()
        .iter()
        .find(|(k, _)| k == e)
        .map(|(_, l)| *l)
        .unwrap_or("Kustom")
}

fn show_animate_tab(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let mut in_p = clip.anim.in_presets.first().cloned();
    let mut out_p = clip.anim.out_presets.first().cloned();
    let mut loop_p = clip.anim.loop_presets.first().cloned();
    let mut motion_changed = false;

    let in_opts = [
        (MotionPresetKind::None, "Tidak Ada"),
        (MotionPresetKind::FadeIn, "Fade In"),
        (MotionPresetKind::PopIn, "Pop In"),
        (MotionPresetKind::SlideIn, "Slide In"),
        (MotionPresetKind::ZoomIn, "Zoom In"),
        (MotionPresetKind::BlurIn, "Blur In"),
        (MotionPresetKind::WipeIn, "Wipe In"),
        (MotionPresetKind::FlipIn, "Flip In"),
    ];
    let out_opts = [
        (MotionPresetKind::None, "Tidak Ada"),
        (MotionPresetKind::FadeOut, "Fade Out"),
        (MotionPresetKind::PopOut, "Pop Out"),
        (MotionPresetKind::SlideOut, "Slide Out"),
        (MotionPresetKind::ZoomOut, "Zoom Out"),
        (MotionPresetKind::BlurOut, "Blur Out"),
        (MotionPresetKind::WipeOut, "Wipe Out"),
        (MotionPresetKind::FlipOut, "Flip Out"),
    ];
    let loop_opts = [
        (MotionPresetKind::None, "Tidak Ada"),
        (MotionPresetKind::Pulse, "Pulse"),
        (MotionPresetKind::Float, "Float"),
        (MotionPresetKind::Shake, "Shake"),
        (MotionPresetKind::Spin, "Spin"),
        (MotionPresetKind::Glitch, "Glitch"),
        (MotionPresetKind::Wiggle, "Wiggle"),
        (MotionPresetKind::Bounce, "Bounce"),
        (MotionPresetKind::Blink, "Blink"),
        (MotionPresetKind::Swing, "Swing"),
        (MotionPresetKind::Jello, "Jello"),
    ];

    let has_motion = in_p.is_some() || out_p.is_some() || loop_p.is_some();
    let mut reset_motion = false;
    panel_section(
        ui,
        (clip.id, "sec_motion_presets"),
        "Animasi Masuk / Keluar / Loop",
        true,
        |ui| {
            if has_motion && subtle_button(ui, "Reset") {
                reset_motion = true;
            }
        },
        |ui| {
            if motion_preset_row(ui, (clip.id, "in_anim"), "Masuk (In)", &mut in_p, &in_opts) {
                motion_changed = true;
            }
            if motion_preset_row(ui, (clip.id, "out_anim"), "Keluar (Out)", &mut out_p, &out_opts) {
                motion_changed = true;
            }
            if motion_preset_row(ui, (clip.id, "loop_anim"), "Loop", &mut loop_p, &loop_opts) {
                motion_changed = true;
            }
        },
    );

    if reset_motion {
        in_p = None;
        out_p = None;
        loop_p = None;
        motion_changed = true;
    }
    if motion_changed {
        actions.set_clip_motion = Some((t_idx, clip.id, in_p, out_p, loop_p));
    }

    // Daftar Keyframe klip dengan kontrol Easing per-keyframe
    panel_section(
        ui,
        (clip.id, "sec_keyframes"),
        &format!("Keyframe ({})", clip.anim.keyframes.len()),
        true,
        |_| {},
        |ui| {
            if clip.anim.keyframes.is_empty() {
                ui.label(
                    RichText::new("Gunakan ikon diamond di properti atau toolbar untuk menambah keyframe.")
                        .size(10.5)
                        .color(theme::SUBTLE_FOREGROUND),
                );
            } else {
                let local_t = (workspace.current_time - clip.timing.start).max(0.0);
                for (idx, kf) in clip.anim.keyframes.iter().enumerate() {
                    let is_here = (kf.time - local_t).abs() <= 0.05;
                    let frame = egui::Frame::NONE
                        .fill(if is_here {
                            theme::ACCENT_ACTIVE
                        } else {
                            theme::INPUT
                        })
                        .stroke(Stroke::new(
                            1.0,
                            if is_here { theme::PRIMARY } else { theme::BORDER },
                        ))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 6));
                    let row_resp = frame
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("#{} · {:.2} dtk", idx + 1, kf.time))
                                        .size(11.0)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Trash,
                                            false,
                                            IconButtonSize::Small,
                                            "Hapus keyframe ini",
                                        )
                                        .clicked()
                                        {
                                            actions.seek_to = Some(clip.timing.start + kf.time);
                                            actions.toggle_keyframe = true;
                                        }
                                    },
                                );
                            });
                            select_row(
                                ui,
                                (clip.id, "kf_ease", idx),
                                "Kurva",
                                easing_label(&kf.easing),
                                |ui| {
                                    for (ek, lbl) in easing_choices() {
                                        if ui.selectable_label(kf.easing == *ek, *lbl).clicked() {
                                            actions.set_keyframe_easing =
                                                Some((t_idx, clip.id, kf.time, ek.clone()));
                                        }
                                    }
                                },
                            );
                        })
                        .response
                        .interact(egui::Sense::click());
                    if row_resp.clicked() {
                        actions.seek_to = Some(clip.timing.start + kf.time);
                    }
                }
            }
        },
    );
}

fn motion_preset_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + Copy + std::fmt::Debug,
    label: &str,
    preset: &mut Option<MotionPreset>,
    options: &[(MotionPresetKind, &'static str)],
) -> bool {
    let mut changed = false;
    let cur_kind = preset
        .as_ref()
        .map(|p| p.kind)
        .unwrap_or(MotionPresetKind::None);
    let cur_lbl = options
        .iter()
        .find(|(k, _)| *k == cur_kind)
        .map(|(_, l)| *l)
        .unwrap_or("Tidak Ada");

    select_row(ui, (id_salt, "kind"), label, cur_lbl, |ui| {
        for &(kind, lbl) in options {
            if ui.selectable_label(cur_kind == kind, lbl).clicked() {
                if kind == MotionPresetKind::None {
                    *preset = None;
                } else {
                    let dur = preset.as_ref().map(|p| p.duration).unwrap_or(0.4);
                    *preset = Some(MotionPreset::new(kind).with_duration(dur));
                }
                changed = true;
            }
        }
    });

    if let Some(p) = preset {
        let mut dur = p.duration as f32;
        if stacked_slider_row(ui, &format!("Durasi {label}"), &mut dur, 0.1..=3.0, " dtk", 2) {
            p.duration = dur as f64;
            changed = true;
        }
        let mut delay = p.delay as f32;
        if stacked_slider_row(ui, &format!("Delay {label}"), &mut delay, 0.0..=5.0, " dtk", 2) {
            p.delay = delay as f64;
            changed = true;
        }
        if stacked_slider_row(ui, "Intensitas", &mut p.intensity, 0.1..=2.5, "x", 2) {
            changed = true;
        }
        if matches!(
            p.kind,
            MotionPresetKind::SlideIn
                | MotionPresetKind::SlideOut
                | MotionPresetKind::WipeIn
                | MotionPresetKind::WipeOut
        ) && stacked_slider_row(ui, "Arah", &mut p.direction_deg, -180.0..=180.0, "°", 0)
        {
            changed = true;
        }
        select_row(ui, (id_salt, "easing"), "Kurva", easing_label(&p.easing), |ui| {
            for (ek, lbl) in easing_choices() {
                if ui.selectable_label(p.easing == *ek, *lbl).clicked() {
                    p.easing = ek.clone();
                    changed = true;
                }
            }
        });
    }

    changed
}

fn show_properties_tab(
    ui: &mut egui::Ui,
    _avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    let mut name = clip.name.clone();
    let mut visible = clip.timing.visible;
    let mut locked = clip.timing.locked;
    let mut solo = clip.timing.solo;
    let mut fit_opt = match &clip.body {
        RonaBody::Video { fit, .. } | RonaBody::Image { fit, .. } => Some(*fit),
        _ => None,
    };
    let mut loop_opt = match &clip.body {
        RonaBody::Video { loop_media, .. } => Some(*loop_media),
        _ => None,
    };
    let mut changed = false;

    panel_section(
        ui,
        (clip.id, "sec_prop_identity"),
        "Identitas & Status",
        true,
        |_| {},
        |ui| {
            ui.label(
                RichText::new("Nama Klip")
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
            );
            if ui
                .add_sized(
                    Vec2::new(ui.available_width(), 26.0),
                    egui::TextEdit::singleline(&mut name),
                )
                .changed()
            {
                changed = true;
            }

            let dur = rona_reel::clip_duration(clip);
            let in_pt = rona_reel::clip_in_point(clip);
            ui.label(
                RichText::new(format!(
                    "Mulai: {:.2} dtk · Durasi: {:.2} dtk",
                    clip.timing.start, dur
                ))
                .size(10.5)
                .color(theme::MUTED_FOREGROUND),
            );
            if in_pt > 0.0 {
                ui.label(
                    RichText::new(format!("In Point: {:.2} dtk", in_pt))
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }

            if switch_row(ui, (clip.id, "prop_vis_sw"), "Tampilkan", &mut visible) {
                changed = true;
            }
            if switch_row(ui, (clip.id, "prop_lock_sw"), "Kunci Klip", &mut locked) {
                changed = true;
            }
            if switch_row(ui, (clip.id, "prop_solo_sw"), "Solo", &mut solo) {
                changed = true;
            }
        },
    );

    if let Some(fit) = fit_opt.as_mut() {
        panel_section(
            ui,
            (clip.id, "sec_prop_canvas"),
            "Penyesuaian Kanvas",
            true,
            |_| {},
            |ui| {
                let fit_opts = [
                    (MediaFit::Contain, "Contain"),
                    (MediaFit::Cover, "Cover"),
                    (MediaFit::Fill, "Fill"),
                    (MediaFit::None, "None (Asli)"),
                ];
                let cur_fit_lbl = fit_opts
                    .iter()
                    .find(|(f, _)| *f == *fit)
                    .map(|(_, l)| *l)
                    .unwrap_or("Contain");
                select_row(ui, (clip.id, "media_fit"), "Mode Fit", cur_fit_lbl, |ui| {
                    for (mf, lbl) in fit_opts {
                        if ui.selectable_label(*fit == mf, lbl).clicked() {
                            *fit = mf;
                            changed = true;
                        }
                    }
                });

                if let Some(lm) = loop_opt.as_mut() {
                    if switch_row(ui, (clip.id, "prop_loop_sw"), "Ulangi Video (Loop)", lm) {
                        changed = true;
                    }
                }
            },
        );
    }

    if changed {
        actions.set_clip_meta = Some((t_idx, clip.id, name, visible, locked, solo, fit_opt, loop_opt));
    }
}

fn show_transition_card(
    ui: &mut egui::Ui,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    if let RonaBody::Transition {
        kind,
        duration,
        direction_deg,
        easing,
        custom_wgsl,
        ..
    } = &clip.body
    {
        let mut cur_kind = *kind;
        let mut cur_dur = *duration as f32;
        let mut cur_dir = *direction_deg;
        let mut cur_easing = easing.clone();
        let mut cur_wgsl = custom_wgsl.clone().unwrap_or_default();
        let mut changed = false;

        let kind_opts = [
            (TransitionKind::Crossfade, "Crossfade"),
            (TransitionKind::DipToBlack, "Dip to Black"),
            (TransitionKind::DipToWhite, "Dip to White"),
            (TransitionKind::Wipe, "Wipe"),
            (TransitionKind::Slide, "Slide"),
            (TransitionKind::Push, "Push"),
            (TransitionKind::ZoomIn, "Zoom In"),
            (TransitionKind::ZoomOut, "Zoom Out"),
            (TransitionKind::Blur, "Blur"),
            (TransitionKind::Glitch, "Glitch"),
            (TransitionKind::CustomWgsl, "Custom WGSL"),
        ];
        let cur_kind_lbl = kind_opts
            .iter()
            .find(|(k, _)| *k == cur_kind)
            .map(|(_, l)| *l)
            .unwrap_or("Crossfade");

        panel_section(
            ui,
            (clip.id, "sec_transition_edit"),
            "Pengaturan Transisi",
            true,
            |_| {},
            |ui| {
                select_row(ui, (clip.id, "tr_kind"), "Jenis", cur_kind_lbl, |ui| {
                    for (tk, lbl) in kind_opts {
                        if ui.selectable_label(cur_kind == tk, lbl).clicked() {
                            cur_kind = tk;
                            changed = true;
                        }
                    }
                });

                if stacked_slider_row(ui, "Durasi", &mut cur_dur, 0.15..=4.0, " dtk", 2) {
                    changed = true;
                }

                if matches!(
                    cur_kind,
                    TransitionKind::Wipe | TransitionKind::Slide | TransitionKind::Push
                ) && stacked_slider_row(ui, "Arah", &mut cur_dir, 0.0..=360.0, "°", 0)
                {
                    changed = true;
                }

                select_row(
                    ui,
                    (clip.id, "tr_easing"),
                    "Kurva",
                    easing_label(&cur_easing),
                    |ui| {
                        for (ek, lbl) in easing_choices() {
                            if ui.selectable_label(cur_easing == *ek, *lbl).clicked() {
                                cur_easing = ek.clone();
                                changed = true;
                            }
                        }
                    },
                );

                if cur_kind == TransitionKind::CustomWgsl {
                    ui.label(
                        RichText::new("Shader WGSL Kustom")
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut cur_wgsl)
                                .code_editor()
                                .desired_rows(6)
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                }
            },
        );

        if changed {
            let wgsl_opt = if cur_kind == TransitionKind::CustomWgsl && !cur_wgsl.trim().is_empty() {
                Some(cur_wgsl)
            } else {
                None
            };
            actions.update_transition_clip = Some((
                t_idx,
                clip.id,
                cur_kind,
                cur_dur as f64,
                cur_dir,
                cur_easing,
                wgsl_opt,
            ));
        }
    }
}
