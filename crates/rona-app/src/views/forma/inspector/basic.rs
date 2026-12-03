use crate::components::button::subtle_button;
use crate::components::color_picker::{color_picker_field_rgba, paint_picker_field};
use crate::components::input::{
    compact_number_row, segmented_group, select_row, switch_row, UnitPlacement,
};
use crate::components::panel::panel_section;
use crate::state::FormaActions;
use rona_core::{
    BlendMode, CropRect, FilterEffect, InnerShadow, MaskCombineMode, MaskKind,
    MaskSpec, Paint, Rona, RonaBody, RonaPlacement, StrokeAlign, StrokeSpec,
};
use rona_forma::{layer_bounds, layer_stroke, page_spec, FormaWorkspace};

fn layer_fill_paint(layer: &Rona) -> Option<Paint> {
    match &layer.body {
        RonaBody::Rect { fill, .. }
        | RonaBody::Circle { fill, .. }
        | RonaBody::Ellipse { fill, .. }
        | RonaBody::Polygon { fill, .. } => fill.as_ref().map(|f| f.fallback().clone()),
        RonaBody::Path { fill, .. } => Some(
            fill.as_ref()
                .map(|f| f.fallback().clone())
                .unwrap_or_else(|| Paint::Solid("#00000000".to_string())),
        ),
        _ => None,
    }
}

fn layer_corner_radius(layer: &Rona) -> Option<f32> {
    match &layer.body {
        RonaBody::Rect { corner_radius, .. } => Some(corner_radius[0]),
        RonaBody::Image { corner_radius, .. } => {
            if corner_radius[0] > 0.0 {
                Some(corner_radius[0])
            } else {
                Some(layer.style.corner_radius[0])
            }
        }
        _ => None,
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    _avail_w: f32,
    layer: &Rona,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    let lid = layer.id;
    let (pw, ph) = workspace
        .active_page()
        .map(|p| {
            let (w, h, _) = page_spec(p);
            (w as f32, h as f32)
        })
        .unwrap_or((1080.0, 1080.0));

    // 1. Section Transformasi & Perataan Cepat ke Kanvas
    let mut pl = layer.placement.clone();
    let mut pl_changed = false;
    let mut reset_pl = false;

    panel_section(
        ui,
        (lid, "forma_sec_transform"),
        "Transformasi",
        true,
        |ui| {
            if subtle_button(ui, "Reset") {
                reset_pl = true;
            }
        },
        |ui| {
            let (bw, bh) = layer_bounds(layer);
            let hw = (bw * pl.scale_x.abs()) * 0.5;
            let hh = (bh * pl.scale_y.abs()) * 0.5;

            if let Some(sel) = segmented_group(
                ui,
                (lid, "forma_align_h"),
                &[
                    (None, "Kiri", false),
                    (None, "Tengah H", false),
                    (None, "Kanan", false),
                ],
            ) {
                pl.x = match sel {
                    0 => -pw * 0.5 + hw,
                    1 => 0.0,
                    _ => pw * 0.5 - hw,
                };
                pl_changed = true;
            }

            if let Some(sel) = segmented_group(
                ui,
                (lid, "forma_align_v"),
                &[
                    (None, "Atas", false),
                    (None, "Tengah V", false),
                    (None, "Bawah", false),
                ],
            ) {
                pl.y = match sel {
                    0 => -ph * 0.5 + hh,
                    1 => 0.0,
                    _ => ph * 0.5 - hh,
                };
                pl_changed = true;
            }

            let lock_id = ui.scope_id().with(("forma_lock_scale", lid));
            let mut lock_scale = ui.ctx().data(|d| d.get_temp::<bool>(lock_id).unwrap_or(true));
            if switch_row(ui, (lid, "forma_lock_scale_sw"), "Kunci Rasio", &mut lock_scale) {
                ui.ctx().data_mut(|d| d.insert_temp(lock_id, lock_scale));
            }

            if matches!(layer.body, RonaBody::Text(_)) {
                let mut has_w = pl.width.is_some();
                let mut w_val = pl.width.unwrap_or_else(|| bw.clamp(40.0, 2400.0));
                if switch_row(ui, (lid, "forma_pl_w_sw"), "Lebar Tetap", &mut has_w) {
                    pl.width = has_w.then_some(w_val);
                    pl_changed = true;
                }
                ui.add_enabled_ui(has_w, |ui| {
                    if compact_number_row(
                        ui,
                        "Lebar (W)",
                        &mut w_val,
                        40.0..=2400.0,
                        4.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        pl.width = Some(w_val);
                        pl_changed = true;
                    }
                });

                let mut has_h = pl.height.is_some();
                let mut h_val = pl.height.unwrap_or_else(|| bh.clamp(20.0, 2400.0));
                if switch_row(ui, (lid, "forma_pl_h_sw"), "Tinggi Tetap", &mut has_h) {
                    pl.height = has_h.then_some(h_val);
                    pl_changed = true;
                }
                ui.add_enabled_ui(has_h, |ui| {
                    if compact_number_row(
                        ui,
                        "Tinggi (H)",
                        &mut h_val,
                        20.0..=2400.0,
                        4.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        pl.height = Some(h_val);
                        pl_changed = true;
                    }
                });
            } else {
                let mut w_val = bw.max(1.0);
                let mut h_val = bh.max(1.0);
                let prev_w = w_val;
                let prev_h = h_val;
                if compact_number_row(
                    ui,
                    "Lebar (W)",
                    &mut w_val,
                    1.0..=4000.0,
                    2.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    if (w_val - prev_w).abs() > 1e-4 {
                        let new_h = if lock_scale && prev_w > 1e-4 {
                            Some((prev_h * (w_val / prev_w)).clamp(1.0, 4000.0))
                        } else {
                            None
                        };
                        actions.set_layer_geometry_size = Some((lid, Some(w_val), new_h));
                    }
                }
                if compact_number_row(
                    ui,
                    "Tinggi (H)",
                    &mut h_val,
                    1.0..=4000.0,
                    2.0,
                    "px",
                    UnitPlacement::End,
                    0,
                ) {
                    if (h_val - prev_h).abs() > 1e-4 {
                        let new_w = if lock_scale && prev_h > 1e-4 {
                            Some((prev_w * (h_val / prev_h)).clamp(1.0, 4000.0))
                        } else {
                            None
                        };
                        actions.set_layer_geometry_size = Some((lid, new_w, Some(h_val)));
                    }
                }
            }

            let flip_x_sign = if pl.scale_x < 0.0 { -1.0 } else { 1.0 };
            let flip_y_sign = if pl.scale_y < 0.0 { -1.0 } else { 1.0 };
            let mut sx_pct = pl.scale_x.abs() * 100.0;
            let mut sy_pct = pl.scale_y.abs() * 100.0;
            let prev_sx = sx_pct;
            let prev_sy = sy_pct;

            if compact_number_row(
                ui,
                "Skala X",
                &mut sx_pct,
                5.0..=500.0,
                1.0,
                "%",
                UnitPlacement::End,
                0,
            ) {
                if (sx_pct - prev_sx).abs() > 1e-4 {
                    pl.scale_x = (sx_pct / 100.0) * flip_x_sign;
                    if lock_scale && prev_sx > 1e-4 {
                        let ratio = sx_pct / prev_sx;
                        pl.scale_y = ((prev_sy * ratio).clamp(5.0, 500.0) / 100.0) * flip_y_sign;
                    }
                    pl_changed = true;
                }
            }
            if compact_number_row(
                ui,
                "Skala Y",
                &mut sy_pct,
                5.0..=500.0,
                1.0,
                "%",
                UnitPlacement::End,
                0,
            ) {
                if (sy_pct - prev_sy).abs() > 1e-4 {
                    pl.scale_y = (sy_pct / 100.0) * flip_y_sign;
                    if lock_scale && prev_sy > 1e-4 {
                        let ratio = sy_pct / prev_sy;
                        pl.scale_x = ((prev_sx * ratio).clamp(5.0, 500.0) / 100.0) * flip_x_sign;
                    }
                    pl_changed = true;
                }
            }

            if compact_number_row(
                ui,
                "Posisi X",
                &mut pl.x,
                -2400.0..=2400.0,
                1.0,
                "px",
                UnitPlacement::End,
                0,
            ) {
                pl_changed = true;
            }
            if compact_number_row(
                ui,
                "Posisi Y",
                &mut pl.y,
                -2400.0..=2400.0,
                1.0,
                "px",
                UnitPlacement::End,
                0,
            ) {
                pl_changed = true;
            }
            if compact_number_row(
                ui,
                "Rotasi",
                &mut pl.rotation_deg,
                -180.0..=180.0,
                0.5,
                "°",
                UnitPlacement::End,
                1,
            ) {
                pl_changed = true;
            }
            if compact_number_row(
                ui,
                "Skew X",
                &mut pl.skew_x,
                -60.0..=60.0,
                0.5,
                "°",
                UnitPlacement::End,
                1,
            ) {
                pl_changed = true;
            }
            if compact_number_row(
                ui,
                "Skew Y",
                &mut pl.skew_y,
                -60.0..=60.0,
                0.5,
                "°",
                UnitPlacement::End,
                1,
            ) {
                pl_changed = true;
            }

            let mut ax_pct = pl.anchor_x * 100.0;
            if compact_number_row(
                ui,
                "Anchor X",
                &mut ax_pct,
                0.0..=100.0,
                1.0,
                "%",
                UnitPlacement::End,
                0,
            ) {
                pl.anchor_x = (ax_pct / 100.0).clamp(0.0, 1.0);
                pl_changed = true;
            }
            let mut ay_pct = pl.anchor_y * 100.0;
            if compact_number_row(
                ui,
                "Anchor Y",
                &mut ay_pct,
                0.0..=100.0,
                1.0,
                "%",
                UnitPlacement::End,
                0,
            ) {
                pl.anchor_y = (ay_pct / 100.0).clamp(0.0, 1.0);
                pl_changed = true;
            }

            let flip_h = pl.scale_x < 0.0;
            let flip_v = pl.scale_y < 0.0;
            if let Some(sel) = segmented_group(
                ui,
                (lid, "forma_flip_seg"),
                &[(None, "Flip H", flip_h), (None, "Flip V", flip_v)],
            ) {
                if sel == 0 {
                    pl.scale_x = -pl.scale_x;
                } else {
                    pl.scale_y = -pl.scale_y;
                }
                pl_changed = true;
            }
        },
    );

    if reset_pl {
        pl = RonaPlacement {
            width: layer.placement.width,
            height: layer.placement.height,
            ..Default::default()
        };
        pl_changed = true;
    }
    if pl_changed {
        actions.set_layer_placement = Some((lid, pl));
    }

    // 2. Section Tampilan & Blend (Warna Isi, Blend Mode, Opasitas, Blur, Radius Sudut)
    let mut new_fill: Option<Paint> = None;
    let mut opacity_pct = layer.style.opacity * 100.0;
    let mut blend = layer.style.blend_mode;
    let mut corner_r = layer_corner_radius(layer).unwrap_or(layer.style.corner_radius[0]);
    let mut crop = layer.style.crop.unwrap_or_default();
    let mut appearance_changed = false;

    let mut blur_val = layer
        .style
        .filters
        .iter()
        .find_map(|f| match f {
            FilterEffect::Blur { radius } => Some(*radius),
            _ => None,
        })
        .unwrap_or(0.0);
    let mut blur_changed = false;

    panel_section(
        ui,
        (lid, "forma_sec_blend"),
        "Tampilan & Blend",
        true,
        |_| {},
        |ui| {
            if let Some(cur_paint) = layer_fill_paint(layer) {
                if let Some(picked) =
                    paint_picker_field(ui, (lid, "forma_fill_paint"), "Warna Isi", &cur_paint)
                {
                    new_fill = Some(picked);
                    appearance_changed = true;
                }
            }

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

            select_row(ui, (lid, "forma_blend_mode"), "Mode", cur_blend_lbl, |ui| {
                for (bm, lbl) in blend_opts {
                    if ui.selectable_label(blend == bm, lbl).clicked() {
                        blend = bm;
                        appearance_changed = true;
                    }
                }
            });

            if compact_number_row(
                ui,
                "Opasitas",
                &mut opacity_pct,
                0.0..=100.0,
                1.0,
                "%",
                UnitPlacement::End,
                0,
            ) {
                appearance_changed = true;
            }

            if compact_number_row(
                ui,
                "Blur",
                &mut blur_val,
                0.0..=64.0,
                0.5,
                "px",
                UnitPlacement::End,
                1,
            ) {
                blur_changed = true;
            }

            if layer_corner_radius(layer).is_some()
                && compact_number_row(
                    ui,
                    "Radius Sudut",
                    &mut corner_r,
                    0.0..=200.0,
                    1.0,
                    "px",
                    UnitPlacement::End,
                    0,
                )
            {
                appearance_changed = true;
            }
        },
    );

    if blur_changed {
        actions.set_layer_blur = Some((lid, blur_val));
    }

    // 3. Section Crop (khusus Gambar)
    if matches!(layer.body, RonaBody::Image { .. }) {
        let has_crop =
            crop.left > 0.0 || crop.right > 0.0 || crop.top > 0.0 || crop.bottom > 0.0;
        let mut reset_crop = false;
        panel_section(
            ui,
            (lid, "forma_sec_crop"),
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
                let mut crop_field = |label: &str, val: &mut f32| {
                    let mut pct = *val * 100.0;
                    if compact_number_row(
                        ui,
                        label,
                        &mut pct,
                        0.0..=45.0,
                        0.5,
                        "%",
                        UnitPlacement::End,
                        0,
                    ) {
                        *val = pct / 100.0;
                        appearance_changed = true;
                    }
                };
                crop_field("Kiri", &mut crop.left);
                crop_field("Kanan", &mut crop.right);
                crop_field("Atas", &mut crop.top);
                crop_field("Bawah", &mut crop.bottom);
            },
        );
        if reset_crop {
            crop = CropRect::default();
            appearance_changed = true;
        }
    }

    if appearance_changed {
        let crop_opt = if crop.left > 0.001
            || crop.right > 0.001
            || crop.top > 0.001
            || crop.bottom > 0.001
        {
            Some(crop)
        } else {
            None
        };
        actions.set_layer_appearance = Some((
            lid,
            new_fill,
            (opacity_pct / 100.0).clamp(0.0, 1.0),
            blend,
            [corner_r; 4],
            crop_opt,
        ));
    }

    // 4. Section Bayangan & Garis Tepi (khusus non-Teks; Teks mengaturnya di tab Teks)
    if !matches!(layer.body, RonaBody::Text(_)) {
        let mut ds_enabled = !layer.style.drop_shadows.is_empty();
        let mut ds = layer.style.drop_shadows.first().cloned().unwrap_or_default();
        let mut is_enabled = !layer.style.inner_shadows.is_empty();
        let mut inner_sh = layer
            .style
            .inner_shadows
            .first()
            .cloned()
            .unwrap_or(InnerShadow {
                color: "#00000080".to_string(),
                offset_x: 0.0,
                offset_y: 4.0,
                blur: 10.0,
                choke: 0.0,
            });
        let existing_stroke = layer_stroke(layer).or_else(|| layer.style.strokes.first());
        let mut st_enabled = existing_stroke.is_some();
        let mut st = existing_stroke.cloned().unwrap_or(StrokeSpec {
            paint: Paint::Solid("#FFFFFF".to_string()),
            width: 4.0,
            align: StrokeAlign::Inside,
            ..Default::default()
        });
        let mut ss_changed = false;
        let mut reset_ss = false;
        let has_ss = ds_enabled || is_enabled || st_enabled;

        panel_section(
            ui,
            (lid, "forma_sec_shadows_stroke"),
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
                if switch_row(
                    ui,
                    (lid, "forma_ds_sw"),
                    "Bayangan Luar (Drop Shadow)",
                    &mut ds_enabled,
                ) {
                    ss_changed = true;
                }
                ui.add_enabled_ui(ds_enabled, |ui| {
                    if let Some(nh) = color_picker_field_rgba(
                        ui,
                        (lid, "forma_ds_col"),
                        "Warna Bayangan",
                        &ds.color,
                    ) {
                        ds.color = nh;
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Offset X",
                        &mut ds.offset_x,
                        -200.0..=200.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Offset Y",
                        &mut ds.offset_y,
                        -200.0..=200.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Blur",
                        &mut ds.blur,
                        0.0..=120.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Spread",
                        &mut ds.spread,
                        -40.0..=80.0,
                        0.5,
                        "px",
                        UnitPlacement::End,
                        1,
                    ) {
                        ss_changed = true;
                    }
                });

                ui.add_space(4.0);
                if switch_row(
                    ui,
                    (lid, "forma_is_sw"),
                    "Bayangan Dalam (Inner Shadow)",
                    &mut is_enabled,
                ) {
                    ss_changed = true;
                }
                ui.add_enabled_ui(is_enabled, |ui| {
                    if let Some(nh) = color_picker_field_rgba(
                        ui,
                        (lid, "forma_is_col"),
                        "Warna Inner",
                        &inner_sh.color,
                    ) {
                        inner_sh.color = nh;
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Inner X",
                        &mut inner_sh.offset_x,
                        -120.0..=120.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Inner Y",
                        &mut inner_sh.offset_y,
                        -120.0..=120.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Inner Blur",
                        &mut inner_sh.blur,
                        0.0..=120.0,
                        1.0,
                        "px",
                        UnitPlacement::End,
                        0,
                    ) {
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Choke",
                        &mut inner_sh.choke,
                        0.0..=1.0,
                        0.02,
                        "",
                        UnitPlacement::End,
                        2,
                    ) {
                        ss_changed = true;
                    }
                });

                ui.add_space(4.0);
                if switch_row(ui, (lid, "forma_st_sw"), "Garis Tepi (Stroke)", &mut st_enabled) {
                    ss_changed = true;
                }
                ui.add_enabled_ui(st_enabled, |ui| {
                    if let Some(np) =
                        paint_picker_field(ui, (lid, "forma_st_col"), "Warna Garis", &st.paint)
                    {
                        st.paint = np;
                        ss_changed = true;
                    }
                    if compact_number_row(
                        ui,
                        "Tebal Garis",
                        &mut st.width,
                        0.5..=64.0,
                        0.5,
                        "px",
                        UnitPlacement::End,
                        1,
                    ) {
                        ss_changed = true;
                    }
                    if let Some(sel) = segmented_group(
                        ui,
                        (lid, "forma_st_align"),
                        &[
                            (None, "Tengah", st.align == StrokeAlign::Center),
                            (None, "Dalam", st.align == StrokeAlign::Inside),
                            (None, "Luar", st.align == StrokeAlign::Outside),
                        ],
                    ) {
                        st.align = match sel {
                            0 => StrokeAlign::Center,
                            1 => StrokeAlign::Inside,
                            _ => StrokeAlign::Outside,
                        };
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
            actions.set_layer_shadows_stroke = Some((
                lid,
                ds_enabled.then_some(ds),
                is_enabled.then_some(inner_sh),
                st_enabled.then_some(st),
            ));
        }
    }

    // 5. Section Mask & Clipping
    let mut clip_content = layer.style.clip_content;
    let mut masks = layer.style.masks.clone();
    let mut mask_changed = false;
    let mut reset_mask = false;
    let has_mask = clip_content || !masks.is_empty();

    let candidate_layers: Vec<(uuid::Uuid, String)> = workspace
        .active_page()
        .map(|p| {
            p.children
                .iter()
                .filter(|l| l.id != lid)
                .map(|l| (l.id, l.name.clone()))
                .collect()
        })
        .unwrap_or_default();

    panel_section(
        ui,
        (lid, "forma_sec_mask"),
        "Mask & Clipping",
        has_mask,
        |ui| {
            ui.add_enabled_ui(has_mask, |ui| {
                if subtle_button(ui, "Reset") {
                    reset_mask = true;
                }
            });
        },
        |ui| {
            if switch_row(
                ui,
                (lid, "forma_clip_content_sw"),
                "Potong Isi (Clip)",
                &mut clip_content,
            ) {
                mask_changed = true;
            }

            let cur_mask_id = masks.first().and_then(|m| m.mask_node_id);
            let cur_mask_lbl = cur_mask_id
                .and_then(|mid| {
                    candidate_layers
                        .iter()
                        .find(|(id, _)| *id == mid)
                        .map(|(_, n)| n.as_str())
                })
                .unwrap_or("Tidak Ada");

            let cur_layer_pos = workspace
                .active_page()
                .and_then(|p| p.children.iter().position(|l| l.id == lid))
                .unwrap_or(0);
            let valid_below_ids: std::collections::HashSet<uuid::Uuid> = workspace
                .active_page()
                .map(|p| {
                    p.children
                        .iter()
                        .take(cur_layer_pos)
                        .filter(|l| !l.style.masks.iter().any(|m| m.mask_node_id.is_some()))
                        .map(|l| l.id)
                        .collect()
                })
                .unwrap_or_default();
            ui.add_enabled_ui(cur_layer_pos > 0, |ui| {
                select_row(
                    ui,
                    (lid, "forma_mask_node_sel"),
                    "Clipping Mask",
                    if cur_layer_pos == 0 { "Layer Terbawah" } else { cur_mask_lbl },
                    |ui| {
                        if ui.selectable_label(cur_mask_id.is_none(), "Tidak Ada").clicked() {
                            masks.clear();
                            mask_changed = true;
                        }
                        for (cid, cname) in &candidate_layers {
                            if !valid_below_ids.contains(cid) {
                                continue;
                            }
                            if ui
                                .selectable_label(cur_mask_id == Some(*cid), cname.as_str())
                                .clicked()
                            {
                                if let Some(first) = masks.first_mut() {
                                    first.mask_node_id = Some(*cid);
                                } else {
                                    masks.push(MaskSpec {
                                        mask_node_id: Some(*cid),
                                        kind: MaskKind::Alpha,
                                        mode: MaskCombineMode::Add,
                                        feather: 0.0,
                                    });
                                }
                                mask_changed = true;
                            }
                        }
                    },
                );
            });

            if let Some(first) = masks.first_mut() {
                let kind_opts = [
                    (MaskKind::Alpha, "Alpha"),
                    (MaskKind::Luminance, "Luminance"),
                    (MaskKind::InvertedAlpha, "Alpha Terbalik"),
                    (MaskKind::InvertedLuminance, "Luminance Terbalik"),
                ];
                let cur_kind_lbl = kind_opts
                    .iter()
                    .find(|(k, _)| *k == first.kind)
                    .map(|(_, l)| *l)
                    .unwrap_or("Alpha");
                select_row(ui, (lid, "forma_mask_kind_sel"), "Jenis", cur_kind_lbl, |ui| {
                    for (k, lbl) in kind_opts {
                        if ui.selectable_label(first.kind == k, lbl).clicked() {
                            first.kind = k;
                            mask_changed = true;
                        }
                    }
                });

                let mode_opts = [
                    (MaskCombineMode::Add, "Tambah"),
                    (MaskCombineMode::Subtract, "Kurang"),
                    (MaskCombineMode::Intersect, "Irisan"),
                    (MaskCombineMode::Exclude, "Kecuali"),
                ];
                let cur_mode_lbl = mode_opts
                    .iter()
                    .find(|(m, _)| *m == first.mode)
                    .map(|(_, l)| *l)
                    .unwrap_or("Tambah");
                select_row(ui, (lid, "forma_mask_mode_sel"), "Mode", cur_mode_lbl, |ui| {
                    for (m, lbl) in mode_opts {
                        if ui.selectable_label(first.mode == m, lbl).clicked() {
                            first.mode = m;
                            mask_changed = true;
                        }
                    }
                });

                if compact_number_row(
                    ui,
                    "Feather",
                    &mut first.feather,
                    0.0..=100.0,
                    0.5,
                    "px",
                    UnitPlacement::End,
                    1,
                ) {
                    mask_changed = true;
                }
            }
        },
    );

    if reset_mask {
        clip_content = false;
        masks.clear();
        mask_changed = true;
    }
    if mask_changed {
        actions.set_layer_masks = Some((lid, clip_content, masks));
    }
}
