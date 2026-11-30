use crate::components::button::{icon_button, pill_toggle, IconButtonSize};
use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::components::input::{
    compact_number_row, keyframed_number_row, labeled_row, KeyframeRowAction, KeyframeRowState,
    UnitPlacement,
};
use crate::components::panel::{empty_state, panel_section, panel_tab, panel_tabs, section_card};
use crate::components::slider::stacked_slider_row;
use crate::state::{ReelActions, ReelUiState};
use crate::theme;
use egui::{CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::{
    AnimProp, BlendMode, CanvasBackground, ColorAdjust, CropRect, FilterEffect, MediaFit,
    InputKind, MotionPreset, MotionPresetKind, Paint, Rona, RonaBody, RonaPackage, RonaPlacement,
};
use rona_reel::ReelWorkspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Dasar,
    Mask,
    Parameter,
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
            Self::Parameter => "Parameter",
            Self::Adjust => "Adjust",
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
            InspectorTab::Parameter,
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
            .inner_margin(Margin::symmetric(12, 10))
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
                let avail_w = ui.available_width().max(180.0);
                show_transition_card(ui, avail_w, clip);
            });
        return;
    }

    let tab_state_id = ui.id().with(("inspector_tab", clip.id));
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

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

            egui::ScrollArea::vertical()
                .id_salt(("inspector_scroll", clip.id, active_tab as u8))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail_w = ui.available_width().max(180.0);
                    ui.set_width(avail_w);
                    ui.spacing_mut().item_spacing.y = 10.0;

                    match active_tab {
                        InspectorTab::Dasar => {
                            show_basic_tab(ui, avail_w, t_idx, clip, workspace, ui_state, actions);
                        }
                        InspectorTab::Mask => {
                            super::mask::show_mask_tab(ui, t_idx, clip, workspace, ui_state, actions);
                        }
                        InspectorTab::Parameter => {
                            show_parameter_tab(ui, avail_w, t_idx, clip, &ui_state.elements, actions);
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
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Reset")
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    )
                    .fill(theme::INPUT)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(42.0, 20.0)),
                )
                .clicked()
            {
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
        row("Skala", &mut scale_pct, cur_scale, 10.0..=400.0, 1.0, "%", 0, AnimProp::ScaleX);
        pl.scale_x = (scale_pct / 100.0) * flip_x_sign;
        pl.scale_y = (scale_pct / 100.0) * flip_y_sign;
        let cur_x = pl.x;
        row("Posisi X", &mut pl.x, cur_x, -1080.0..=1080.0, 1.0, "px", 0, AnimProp::X);
        let cur_y = pl.y;
        row("Posisi Y", &mut pl.y, cur_y, -1920.0..=1920.0, 1.0, "px", 0, AnimProp::Y);
        let cur_rot = pl.rotation_deg;
        row("Rotasi", &mut pl.rotation_deg, cur_rot, -180.0..=180.0, 0.5, "°", 1, AnimProp::RotationDeg);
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

            labeled_row(ui, "Mode", |ui| {
                egui::ComboBox::from_id_salt((clip.id, "blend_mode"))
                    .width(134.0)
                    .selected_text(cur_blend_lbl)
                    .show_ui(ui, |ui| {
                        for (bm, lbl) in blend_opts {
                            if ui.selectable_label(blend == bm, lbl).clicked() {
                                blend = bm;
                                style_changed = true;
                            }
                        }
                    });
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

            ui.columns(2, |cols| {
                if pill_toggle(&mut cols[0], "Flip Horizontal", flip_h) {
                    let mut flipped = clip.placement.clone();
                    flipped.scale_x = -flipped.scale_x;
                    actions.set_clip_placement = Some((t_idx, clip.id, flipped));
                }
                if pill_toggle(&mut cols[1], "Flip Vertikal", flip_v) {
                    let mut flipped = clip.placement.clone();
                    flipped.scale_y = -flipped.scale_y;
                    actions.set_clip_placement = Some((t_idx, clip.id, flipped));
                }
            });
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
                labeled_row(ui, "Background", |ui| {
                    egui::ComboBox::from_id_salt((clip.id, "canvas_bg_select"))
                        .width(134.0)
                        .selected_text(bg_kind_lbl)
                        .show_ui(ui, |ui| {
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
                        });
                });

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
            },
        );

        // 4. Section Crop (terpisah sendiri)
        panel_section(
            ui,
            "sec_crop",
            "Crop",
            false,
            |_| {},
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

fn show_parameter_tab(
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
            "Tidak Ada Parameter",
            Some("Elemen .rona ini tidak memiliki parameter kustom."),
        );
        return;
    }

    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new("Parameter Elemen (.rona)")
                .size(11.5)
                .strong()
                .color(theme::FOREGROUND),
        );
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
                        actions.set_clip_param = Some((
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
                        actions.set_clip_param = Some((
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
                        actions.set_clip_param = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::json!(v),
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
                        actions.set_clip_param = Some((
                            t_idx,
                            clip.id,
                            param.key.clone(),
                            serde_json::Value::String(s),
                        ));
                    }
                }
                InputKind::Boolean => {
                    let mut b = cur_val.as_bool().unwrap_or(false);
                    if ui.checkbox(&mut b, &param.label).changed() {
                        actions.set_clip_param = Some((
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
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&param.label)
                                .size(10.5)
                                .color(theme::MUTED_FOREGROUND),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt((clip.id, "param_sel", &param.key))
                                .width(134.0)
                                .selected_text(cur_s)
                                .show_ui(ui, |ui| {
                                    for opt in options {
                                        if ui.selectable_label(cur_s == opt, opt).clicked() {
                                            actions.set_clip_param = Some((
                                                t_idx,
                                                clip.id,
                                                param.key.clone(),
                                                serde_json::Value::String(opt.clone()),
                                            ));
                                        }
                                    }
                                });
                        });
                    });
                }
                _ => {}
            }
        }
    });
}

fn show_adjust_tab(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    let mut adj = clip.style.color_adjust().unwrap_or_default();
    let mut changed = false;

    section_card(ui, avail_w, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Penyesuaian Warna")
                    .size(11.5)
                    .strong()
                    .color(theme::FOREGROUND),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Reset")
                                .size(10.5)
                                .color(theme::MUTED_FOREGROUND),
                        )
                        .fill(theme::INPUT)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(42.0, 20.0)),
                    )
                    .clicked()
                {
                    adj = ColorAdjust::default();
                    changed = true;
                }
            });
        });

        if stacked_slider_row(ui, "Exposure", &mut adj.exposure, -2.0..=2.0, " EV", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Brightness", &mut adj.brightness, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Contrast", &mut adj.contrast, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Saturation", &mut adj.saturation, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Vibrance", &mut adj.vibrance, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Temperature", &mut adj.temperature, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Tint", &mut adj.tint, -1.0..=1.0, "", 2) {
            changed = true;
        }
    });

    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new("Tone & Detail")
                .size(11.5)
                .strong()
                .color(theme::FOREGROUND),
        );
        if stacked_slider_row(ui, "Highlights", &mut adj.highlights, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Shadows", &mut adj.shadows, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Whites", &mut adj.whites, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Blacks", &mut adj.blacks, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Fade", &mut adj.fade, 0.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Clarity", &mut adj.clarity, -1.0..=1.0, "", 2) {
            changed = true;
        }
        if stacked_slider_row(ui, "Sharpen", &mut adj.sharpen, 0.0..=1.0, "", 2) {
            changed = true;
        }
    });

    if changed {
        actions.set_clip_color_adjust = Some((t_idx, clip.id, adj));
    }

    // Chroma Key (Green Screen)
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

    section_card(ui, avail_w, |ui| {
        egui::CollapsingHeader::new(
            RichText::new("Chroma Key (Green Screen)")
                .size(11.5)
                .strong()
                .color(theme::FOREGROUND),
        )
        .id_salt((clip.id, "chroma_key_section"))
        .default_open(ck_enabled)
        .show(ui, |ui| {
            if ui
                .checkbox(&mut ck_enabled, "Aktifkan Chroma Key")
                .changed()
            {
                ck_changed = true;
            }
            ui.add_enabled_ui(ck_enabled, |ui| {
                if let Some(new_hex) = color_picker_field(
                    ui,
                    (clip.id, "chroma_key_color"),
                    "Warna Kunci",
                    &ck_color,
                ) {
                    ck_color = new_hex;
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Similarity", &mut ck_sim, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Smoothness", &mut ck_smooth, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
                if stacked_slider_row(ui, "Spill", &mut ck_spill, 0.0..=1.0, "", 2) {
                    ck_changed = true;
                }
            });
        });
    });

    if ck_changed {
        let payload = if ck_enabled {
            Some((ck_color, ck_sim, ck_smooth, ck_spill))
        } else {
            None
        };
        actions.set_clip_chroma_key = Some((t_idx, clip.id, payload));
    }
}

fn show_audio_tab(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    workspace: &ReelWorkspace,
    actions: &mut ReelActions,
) {
    let (cur_scale, cur_px, cur_py, cur_op) = rona_reel::eval_clip_transform(clip, workspace.current_time);
    let mut volume_pct = rona_reel::clip_volume(clip) * 100.0;
    let mut speed = rona_reel::clip_speed(clip);
    let is_muted = rona_reel::clip_muted(clip);
    let is_reversed = rona_reel::clip_reversed(clip);
    let mut changed = false;

    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new("Pengaturan Suara")
                .size(11.5)
                .strong()
                .color(theme::FOREGROUND),
        );

        ui.columns(2, |cols| {
            let mute_lbl = if is_muted { "🔇 Mute ON" } else { "🔊 Mute" };
            if pill_toggle(&mut cols[0], mute_lbl, is_muted) {
                actions.toggle_clip_flags = Some((t_idx, clip.id, !is_muted, is_reversed));
            }
            if t_idx == 1 {
                let rev_lbl = if is_reversed {
                    "⏪ Reverse ON"
                } else {
                    "⏪ Reverse"
                };
                if pill_toggle(&mut cols[1], rev_lbl, is_reversed) {
                    actions.toggle_clip_flags = Some((t_idx, clip.id, is_muted, !is_reversed));
                }
            }
        });

        if stacked_slider_row(ui, "Volume", &mut volume_pct, 0.0..=200.0, "%", 0) {
            changed = true;
        }
        if stacked_slider_row(ui, "Kecepatan", &mut speed, 0.25..=4.0, "x", 2) {
            changed = true;
        }

        if t_idx == 2 {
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
        }
    });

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

fn show_animate_tab(
    ui: &mut egui::Ui,
    avail_w: f32,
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

    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new("Animasi Masuk / Keluar / Loop")
                .size(11.5)
                .strong()
                .color(theme::FOREGROUND),
        );

        if motion_preset_row(ui, (clip.id, "in_anim"), "Masuk (In)", &mut in_p, &in_opts) {
            motion_changed = true;
        }
        if motion_preset_row(ui, (clip.id, "out_anim"), "Keluar (Out)", &mut out_p, &out_opts) {
            motion_changed = true;
        }
        if motion_preset_row(ui, (clip.id, "loop_anim"), "Loop", &mut loop_p, &loop_opts) {
            motion_changed = true;
        }
    });

    if motion_changed {
        actions.set_clip_motion = Some((t_idx, clip.id, in_p, out_p, loop_p));
    }

    // Daftar Keyframe klip
    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new(format!("Keyframe ({})", clip.anim.keyframes.len()))
                .size(11.5)
                .strong()
                .color(theme::FOREGROUND),
        );
        if clip.anim.keyframes.is_empty() {
            ui.label(
                RichText::new("Gunakan ikon diamond di toolbar timeline untuk menambah keyframe.")
                    .size(10.5)
                    .color(theme::SUBTLE_FOREGROUND),
            );
        } else {
            let local_t = (workspace.current_time - clip.timing.start).max(0.0);
            for (idx, kf) in clip.anim.keyframes.iter().enumerate() {
                let is_here = (kf.time - local_t).abs() <= 0.05;
                let row_resp = egui::Frame::NONE
                    .fill(if is_here {
                        theme::ACCENT_ACTIVE
                    } else {
                        theme::INPUT
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if is_here { theme::PRIMARY } else { theme::BORDER },
                    ))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("#{} · {:.2} dtk", idx + 1, kf.time))
                                    .size(11.0)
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
                    })
                    .response
                    .interact(egui::Sense::click());
                if row_resp.clicked() {
                    actions.seek_to = Some(clip.timing.start + kf.time);
                }
            }
        }
    });
}

fn motion_preset_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    preset: &mut Option<MotionPreset>,
    options: &[(MotionPresetKind, &'static str)],
) -> bool {
    let mut changed = false;
    let cur_kind = preset.as_ref().map(|p| p.kind).unwrap_or(MotionPresetKind::None);
    let cur_lbl = options
        .iter()
        .find(|(k, _)| *k == cur_kind)
        .map(|(_, l)| *l)
        .unwrap_or("Tidak Ada");

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(10.5)
                .color(theme::MUTED_FOREGROUND),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt(id_salt)
                .width(134.0)
                .selected_text(cur_lbl)
                .show_ui(ui, |ui| {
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
        });
    });

    if let Some(p) = preset {
        let mut dur = p.duration as f32;
        if stacked_slider_row(ui, &format!("Durasi {label}"), &mut dur, 0.1..=2.5, " dtk", 2) {
            p.duration = dur as f64;
            changed = true;
        }
    }

    changed
}

fn show_properties_tab(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    let mut name = clip.name.clone();
    let mut visible = clip.timing.visible;
    let mut locked = clip.timing.locked;
    let mut fit_opt = match &clip.body {
        RonaBody::Video { fit, .. } | RonaBody::Image { fit, .. } => Some(*fit),
        _ => None,
    };
    let mut loop_opt = match &clip.body {
        RonaBody::Video { loop_media, .. } => Some(*loop_media),
        _ => None,
    };
    let mut changed = false;

    section_card(ui, avail_w, |ui| {
        ui.label(
            RichText::new("Identitas & Waktu")
                .size(11.5)
                .strong()
                .color(theme::FOREGROUND),
        );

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

        ui.columns(2, |cols| {
            if cols[0].checkbox(&mut visible, "Tampilkan").changed() {
                changed = true;
            }
            if cols[1].checkbox(&mut locked, "Kunci").changed() {
                changed = true;
            }
        });
    });

    if let Some(fit) = fit_opt.as_mut() {
        section_card(ui, avail_w, |ui| {
            ui.label(
                RichText::new("Penyesuaian Kanvas")
                    .size(11.5)
                    .strong()
                    .color(theme::FOREGROUND),
            );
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
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Mode Fit")
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt((clip.id, "media_fit"))
                        .width(134.0)
                        .selected_text(cur_fit_lbl)
                        .show_ui(ui, |ui| {
                            for (mf, lbl) in fit_opts {
                                if ui.selectable_label(*fit == mf, lbl).clicked() {
                                    *fit = mf;
                                    changed = true;
                                }
                            }
                        });
                });
            });

            if let Some(lm) = loop_opt.as_mut() {
                if ui.checkbox(lm, "Ulangi Video (Loop)").changed() {
                    changed = true;
                }
            }
        });
    }

    if changed {
        actions.set_clip_meta = Some((t_idx, clip.id, name, visible, locked, fit_opt, loop_opt));
    }
}

fn show_transition_card(ui: &mut egui::Ui, avail_w: f32, clip: &Rona) {
    if let RonaBody::Transition {
        kind,
        duration,
        direction_deg,
        easing,
        ..
    } = &clip.body
    {
        section_card(ui, avail_w, |ui| {
            ui.label(
                RichText::new("Transisi")
                    .size(11.5)
                    .strong()
                    .color(theme::FOREGROUND),
            );
            ui.label(
                RichText::new(format!("Tipe: {:?}", kind))
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.label(
                RichText::new(format!(
                    "Durasi: {:.2} dtk · Arah: {:.0}°",
                    duration, direction_deg
                ))
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
            );
            ui.label(
                RichText::new(format!("Kurva: {:?}", easing))
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
        });
    }
}
