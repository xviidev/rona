use crate::components::button::subtle_button;
use crate::components::color_picker::{color_picker_field_rgba, paint_picker_field};
use crate::components::input::{
    compact_number_row, keyframed_number_row, segmented_group, select_row, switch_row,
    KeyframeRowAction, KeyframeRowState, UnitPlacement,
};
use crate::components::panel::panel_section;
use crate::state::{ReelActions, ReelUiState};
use rona_core::{
    AnimProp, BlendMode, CanvasBackground, FilterEffect, MediaFit, Paint, Rona, RonaBody,
    RonaPlacement, ShadowSpec, StrokeAlign, StrokeSpec,
};
use rona_reel::ReelWorkspace;

pub(super) fn show(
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
    pl.set_x_px(tf.x);
    pl.set_y_px(tf.y);
    pl.scale = rona_core::Vec2::new(tf.scale_x, tf.scale_y);
    pl.rotation = tf.rotation_deg;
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
        let mut scale_pct = pl.scale.x.abs() * 100.0;
        let flip_x_sign = if pl.scale.x < 0.0 { -1.0 } else { 1.0 };
        let flip_y_sign = if pl.scale.y < 0.0 { -1.0 } else { 1.0 };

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

        let cur_scale = pl.scale.x;
        let prev_scale_pct = scale_pct;
        row("Skala", &mut scale_pct, cur_scale, 10.0..=400.0, 1.0, "%", 0, AnimProp::ScaleX);
        if (scale_pct - prev_scale_pct).abs() > 1e-4 {
            let ratio = if prev_scale_pct.abs() > 1e-4 {
                scale_pct / prev_scale_pct
            } else {
                1.0
            };
            pl.scale.x = (scale_pct / 100.0) * flip_x_sign;
            pl.scale.y = (pl.scale.y.abs() * ratio).clamp(0.1, 4.0) * flip_y_sign;
        }
        let mut cur_x = pl.x_px();
        row("Posisi X", &mut cur_x, tf.x, -1080.0..=1080.0, 1.0, "px", 0, AnimProp::X);
        pl.set_x_px(cur_x);
        let mut cur_y = pl.y_px();
        row("Posisi Y", &mut cur_y, tf.y, -1920.0..=1920.0, 1.0, "px", 0, AnimProp::Y);
        pl.set_y_px(cur_y);
        let cur_rot = pl.rotation;
        row("Rotasi", &mut pl.rotation, cur_rot, -180.0..=180.0, 0.5, "°", 1, AnimProp::RotationDeg);
        let cur_sk_x = tf.skew_x;
        pl.skew.x = cur_sk_x;
        row("Skew X", &mut pl.skew.x, cur_sk_x, -60.0..=60.0, 0.5, "°", 1, AnimProp::SkewX);
        let cur_sk_y = tf.skew_y;
        pl.skew.y = cur_sk_y;
        row("Skew Y", &mut pl.skew.y, cur_sk_y, -60.0..=60.0, 0.5, "°", 1, AnimProp::SkewY);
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
            pl.anchor.x = (ax_pct / 100.0).clamp(0.0, 1.0);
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
            pl.anchor.y = (ay_pct / 100.0).clamp(0.0, 1.0);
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
    let mut corner_r = clip.style.corners.radius[0];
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
    let flip_h = clip.placement.scale.x < 0.0;
    let flip_v = clip.placement.scale.y < 0.0;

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

            if let RonaBody::Video { reversed, .. } = &clip.body {
                let mut rev = *reversed;
                if switch_row(ui, (clip.id, "basic_video_rev_sw"), "Putar Mundur (Reverse)", &mut rev) {
                    actions.toggle_clip_flags = Some((t_idx, clip.id, clip.audio.muted, rev));
                }
            }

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

            if !rona_reel::is_compound_clip(clip) {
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
            }

            if matches!(clip.body, RonaBody::Video { .. } | RonaBody::Image { .. }) {
                let (cr_prev, cr_active, cr_next) =
                    rona_reel::prop_keyframe_nav(clip, local_t, &AnimProp::CornerRadius);
                let cur_cr = corner_r;
                let (cr_ch, cr_act) = keyframed_number_row(
                    ui,
                    "Radius Sudut",
                    &mut corner_r,
                    0.0..=120.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                    KeyframeRowState {
                        has_prev: cr_prev.is_some(),
                        has_active: cr_active,
                        has_next: cr_next.is_some(),
                    },
                );
                if cr_ch {
                    style_changed = true;
                }
                match cr_act {
                    KeyframeRowAction::Prev => {
                        if let Some(pt) = cr_prev {
                            actions.seek_to = Some(clip.timing.start + pt);
                        }
                    }
                    KeyframeRowAction::Next => {
                        if let Some(nt) = cr_next {
                            actions.seek_to = Some(clip.timing.start + nt);
                        }
                    }
                    KeyframeRowAction::Toggle => {
                        actions.toggle_prop_keyframe =
                            Some((t_idx, clip.id, AnimProp::CornerRadius, cur_cr));
                    }
                    KeyframeRowAction::None => {}
                }
            }

            if let Some(sel) = segmented_group(
                ui,
                (clip.id, "flip_seg"),
                &[(None, "Flip H", flip_h), (None, "Flip V", flip_v)],
            ) {
                let mut flipped = clip.placement.clone();
                if sel == 0 {
                    flipped.scale.x = -flipped.scale.x;
                } else {
                    flipped.scale.y = -flipped.scale.y;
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

        let mut fit_opt = match &clip.body {
            RonaBody::Video { fit, .. } | RonaBody::Image { fit, .. } => Some(*fit),
            _ => None,
        };
        let mut loop_opt = match &clip.body {
            RonaBody::Video { loop_media, .. } => Some(*loop_media),
            _ => None,
        };
        let mut meta_changed = false;

        panel_section(
            ui,
            "sec_canvas_bg",
            "Kanvas",
            false,
            |_| {},
            |ui| {
                if let Some(fit) = fit_opt.as_mut() {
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
                                meta_changed = true;
                            }
                        }
                    });
                    if let Some(lm) = loop_opt.as_mut() {
                        if switch_row(ui, (clip.id, "basic_loop_sw"), "Ulangi Video (Loop)", lm) {
                            meta_changed = true;
                        }
                    }
                }
                if meta_changed {
                    actions.set_clip_meta = Some((
                        t_idx,
                        clip.id,
                        clip.name.clone(),
                        clip.visible,
                        clip.locked,
                        false,
                        fit_opt,
                        loop_opt,
                    ));
                }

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

                let is_paint_bg = matches!(cur_bg, Some(CanvasBackground::Paint(_)));
                let is_blur_bg = matches!(cur_bg, Some(CanvasBackground::BlurredSource { .. }));
                let cur_paint = match &cur_bg {
                    Some(CanvasBackground::Paint(p)) => p.clone(),
                    _ => Paint::Solid("#000000".to_string()),
                };
                ui.add_enabled_ui(is_paint_bg, |ui| {
                    if let Some(new_paint) =
                        paint_picker_field(ui, "inspector_canvas_bg", "Warna Latar", &cur_paint)
                    {
                        actions.set_canvas_background =
                            Some(Some(CanvasBackground::Paint(new_paint)));
                    }
                });

                let (mut blur, mut opacity, tint) = match cur_bg {
                    Some(CanvasBackground::BlurredSource { blur, opacity, tint }) => {
                        (blur, opacity, tint)
                    }
                    _ => (24.0, 1.0, None),
                };
                let mut bg_changed = false;
                ui.add_enabled_ui(is_blur_bg, |ui| {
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
                });
                if bg_changed && is_blur_bg {
                    actions.set_canvas_background =
                        Some(Some(CanvasBackground::BlurredSource {
                            blur,
                            opacity,
                            tint,
                        }));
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
                ui.add_enabled_ui(has_crop, |ui| {
                    if subtle_button(ui, "Reset") {
                        reset_crop = true;
                    }
                });
            },
            |ui| {
                let mut crop_row = |label: &str, field: &mut f32, prop: AnimProp| {
                    let mut pct = *field * 100.0;
                    let (prev_t, active, next_t) = rona_reel::prop_keyframe_nav(clip, local_t, &prop);
                    let cur_norm = *field;
                    let (ch, act) = keyframed_number_row(
                        ui,
                        label,
                        &mut pct,
                        0.0..=45.0,
                        0.5,
                        "%",
                        UnitPlacement::End,
                        0,
                        KeyframeRowState {
                            has_prev: prev_t.is_some(),
                            has_active: active,
                            has_next: next_t.is_some(),
                        },
                    );
                    if ch {
                        *field = pct / 100.0;
                        style_changed = true;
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
                            actions.toggle_prop_keyframe = Some((t_idx, clip.id, prop, cur_norm));
                        }
                        KeyframeRowAction::None => {}
                    }
                };
                crop_row("Kiri", &mut crop.left, AnimProp::ClipLeft);
                crop_row("Kanan", &mut crop.right, AnimProp::ClipRight);
                crop_row("Atas", &mut crop.top, AnimProp::ClipTop);
                crop_row("Bawah", &mut crop.bottom, AnimProp::ClipBottom);
            },
        );
        if reset_crop {
            crop = rona_core::Edges::default();
            style_changed = true;
        }
    }

    // 5. Section Bayangan & Garis Tepi (khusus non-Teks/Subtitle; Teks & Subtitle mengaturnya di tab Teks)
    if !matches!(clip.body, RonaBody::Text(_)) && !rona_reel::is_compound_clip(clip) {
        let mut ds_enabled = clip.style.shadows.iter().any(|s| !s.inset);
        let mut ds = clip
            .style
            .shadows
            .iter()
            .find(|s| !s.inset)
            .cloned()
            .unwrap_or_default();
        let mut is_enabled = clip.style.shadows.iter().any(|s| s.inset);
        let mut inner_sh = clip
            .style
            .shadows
            .iter()
            .find(|s| s.inset)
            .cloned()
            .unwrap_or_else(|| {
                ShadowSpec::inner("#00000080", rona_core::Vec2::new(0.0, 4.0), 10.0, 0.0)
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
                ui.add_enabled_ui(has_ss, |ui| {
                    if subtle_button(ui, "Reset") {
                        reset_ss = true;
                    }
                });
            },
            |ui| {
                if switch_row(ui, (clip.id, "ds_sw"), "Bayangan Luar (Drop Shadow)", &mut ds_enabled) {
                    ss_changed = true;
                }
                ui.add_enabled_ui(ds_enabled, |ui| {
                    if let Some(nh) = color_picker_field_rgba(ui, (clip.id, "ds_col"), "Warna Bayangan", &ds.color) {
                        ds.color = nh;
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Offset X", &mut ds.offset.x, -200.0..=200.0, 1.0, "px", UnitPlacement::End, 0) {
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Offset Y", &mut ds.offset.y, -200.0..=200.0, 1.0, "px", UnitPlacement::End, 0) {
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Blur", &mut ds.blur, 0.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Spread", &mut ds.spread, -40.0..=80.0, 1.0, "px", UnitPlacement::End, 0) {
                        ss_changed = true;
                    }
                });

                ui.add_space(4.0);
                if switch_row(ui, (clip.id, "is_sw"), "Bayangan Dalam (Inner Shadow)", &mut is_enabled) {
                    ss_changed = true;
                }
                ui.add_enabled_ui(is_enabled, |ui| {
                    if let Some(nh) = color_picker_field_rgba(ui, (clip.id, "is_col"), "Warna Inner", &inner_sh.color) {
                        inner_sh.color = nh;
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Inner X", &mut inner_sh.offset.x, -120.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Inner Y", &mut inner_sh.offset.y, -120.0..=120.0, 1.0, "px", UnitPlacement::End, 0) {
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Inner Blur", &mut inner_sh.blur, 0.0..=80.0, 1.0, "px", UnitPlacement::End, 0) {
                        ss_changed = true;
                    }
                    if compact_number_row(ui, "Spread", &mut inner_sh.spread, -24.0..=40.0, 0.5, "px", UnitPlacement::End, 1) {
                        ss_changed = true;
                    }
                });

                ui.add_space(4.0);
                if switch_row(ui, (clip.id, "st_sw"), "Garis Tepi (Border)", &mut st_enabled) {
                    ss_changed = true;
                }
                ui.add_enabled_ui(st_enabled, |ui| {
                    if let Some(np) = paint_picker_field(ui, (clip.id, "st_col"), "Warna Border", &st.paint) {
                        st.paint = np;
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
                });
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
    }

    if style_changed {
        let crop_opt = if crop.left > 0.0 || crop.right > 0.0 || crop.top > 0.0 || crop.bottom > 0.0 {
            Some(rona_core::Edges {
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

