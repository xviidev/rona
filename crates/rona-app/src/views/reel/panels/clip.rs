use crate::components::button::{icon_button, IconButtonSize};
use crate::components::color_picker::color_picker_field;
use crate::components::icons::Icon;
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::rona::{ParamKind, RonaPackage};
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    workspace: &ReelWorkspace,
    elements: &[RonaPackage],
    actions: &mut ReelActions,
) {
    let found = workspace
        .selected_clip_id
        .and_then(|id| workspace.find_clip(id));

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

            // Header Klip melayang: ikon di dalam card kecil, judul biasa di sebelahnya
            if let Some((t_idx, clip)) = found {
                let is_text = matches!(clip.body, rona_core::rona::RonaBody::Text { .. });
                let (track_icon, track_tip) = match t_idx {
                    0 if is_text => (Icon::Type, "Teks"),
                    0 => (Icon::Shapes, "Elemen"),
                    1 => (Icon::Video, "Video"),
                    _ => (Icon::Music, "Audio"),
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (icon_box, icon_resp) =
                        ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
                    ui.painter().rect(
                        icon_box,
                        CornerRadius::same(6),
                        theme::CARD,
                        Stroke::new(1.0, theme::BORDER),
                        egui::StrokeKind::Inside,
                    );
                    track_icon.image(14.0, theme::MUTED_FOREGROUND).paint_at(
                        ui,
                        egui::Rect::from_center_size(icon_box.center(), Vec2::splat(14.0)),
                    );
                    icon_resp.on_hover_text(track_tip);

                    let header_title = if is_text {
                        "Teks".to_string()
                    } else {
                        clip.name.clone()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(header_title)
                                .size(13.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        )
                        .truncate(),
                    );
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
            }

            egui::ScrollArea::vertical()
                .id_salt("clip_panel_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail_w = ui.available_width().max(180.0);
                    ui.set_width(avail_w);
                    ui.spacing_mut().item_spacing.y = 10.0;

                    let Some((t_idx, clip)) = found else {
                        section_card(ui, avail_w, |ui| {
                            ui.label(
                                RichText::new("Belum Ada Klip Terpilih")
                                    .size(12.0)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            );
                            ui.label(
                                RichText::new("Klik bar klip di timeline atau klik elemen/video di canvas untuk mengedit properti.")
                                    .size(11.0)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                        });
                        return;
                    };

                    let (cur_scale, cur_px, cur_py, cur_op) =
                        rona_reel::eval_clip_transform(clip, workspace.current_time);
                    let mut scale_pct = cur_scale * 100.0;
                    let mut pos_x = cur_px;
                    let mut pos_y = cur_py;
                    let mut opacity_pct = cur_op * 100.0;
                    let mut volume_pct = rona_reel::clip_volume(clip) * 100.0;
                    let mut speed = rona_reel::clip_speed(clip);
                    let is_muted = rona_reel::clip_muted(clip);
                    let is_reversed = rona_reel::clip_reversed(clip);
                    let param_values = rona_reel::clip_param_values(clip);
                    let mut changed = false;

                    // Kartu 1: Transform (Posisi, Skala, Opacity)
                    if t_idx != 2 {
                        section_card(ui, avail_w, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Transform")
                                        .size(11.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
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
                                                .corner_radius(CornerRadius::same(4)),
                                            )
                                            .clicked()
                                        {
                                            scale_pct = 100.0;
                                            pos_x = 0.0;
                                            pos_y = 0.0;
                                            opacity_pct = 100.0;
                                            changed = true;
                                        }
                                    },
                                );
                            });

                            ui.columns(2, |cols| {
                                cols[0].label(
                                    RichText::new("Posisi X")
                                        .size(10.5)
                                        .color(theme::MUTED_FOREGROUND),
                                );
                                if cols[0]
                                    .add_sized(
                                        Vec2::new(cols[0].available_width(), 26.0),
                                        egui::DragValue::new(&mut pos_x)
                                            .speed(2.0)
                                            .range(-1080.0..=1080.0)
                                            .suffix(" px"),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }

                                cols[1].label(
                                    RichText::new("Posisi Y")
                                        .size(10.5)
                                        .color(theme::MUTED_FOREGROUND),
                                );
                                if cols[1]
                                    .add_sized(
                                        Vec2::new(cols[1].available_width(), 26.0),
                                        egui::DragValue::new(&mut pos_y)
                                            .speed(2.0)
                                            .range(-1920.0..=1920.0)
                                            .suffix(" px"),
                                    )
                                    .changed()
                                {
                                    changed = true;
                                }
                            });

                            if stacked_slider_row(
                                ui,
                                "Skala",
                                &mut scale_pct,
                                10.0..=300.0,
                                "%",
                                0,
                            ) {
                                changed = true;
                            }
                            let cur_tf = rona_reel::eval_clip_anim(clip, workspace.current_time);
                            let mut rot_deg = cur_tf.rotation_deg;
                            if stacked_slider_row(
                                ui,
                                "Rotasi",
                                &mut rot_deg,
                                -180.0..=180.0,
                                "°",
                                0,
                            ) {
                                actions.set_clip_rotation = Some((t_idx, clip.id, rot_deg));
                            }
                            if stacked_slider_row(
                                ui,
                                "Opacity",
                                &mut opacity_pct,
                                0.0..=100.0,
                                "%",
                                0,
                            ) {
                                changed = true;
                            }
                        });
                    }

                    // Kartu 2: Parameter Kustom Elemen `.rnf` (jika ada)
                    if t_idx == 0 {
                        if let Some(el) = rona_reel::clip_asset_id(clip)
                            .and_then(|aid| elements.iter().find(|e| e.manifest.id == aid))
                        {
                            if !el.root.params.is_empty() {
                                section_card(ui, avail_w, |ui| {
                                    for param in &el.root.params {
                                        match &param.kind {
                                            ParamKind::Color => {
                                                let default_hex = param
                                                    .default_value
                                                    .as_str()
                                                    .unwrap_or("#ffffff");
                                                let anim_hex = if param.key == "color" {
                                                    rona_reel::eval_clip_color(
                                                        clip,
                                                        workspace.current_time,
                                                    )
                                                    .map(|c| {
                                                        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
                                                    })
                                                } else {
                                                    None
                                                };
                                                let cur_hex = anim_hex.unwrap_or_else(|| {
                                                    param_values
                                                        .get(&param.key)
                                                        .and_then(|v| v.as_str())
                                                        .unwrap_or(default_hex)
                                                        .to_string()
                                                });
                                                if let Some(new_hex) = color_picker_field(
                                                    ui,
                                                    (clip.id, &param.key),
                                                    &param.label,
                                                    &cur_hex,
                                                ) {
                                                    actions.set_clip_param = Some((
                                                        t_idx,
                                                        clip.id,
                                                        param.key.clone(),
                                                        serde_json::Value::String(new_hex),
                                                    ));
                                                }
                                            }
                                            ParamKind::Text | ParamKind::RichText => {
                                                let default = param
                                                    .default_value
                                                    .as_str()
                                                    .unwrap_or("");
                                                let mut text = param_values
                                                    .get(&param.key)
                                                    .and_then(|v| v.as_str())
                                                    .unwrap_or(default)
                                                    .to_string();
                                                ui.label(
                                                    RichText::new(&param.label)
                                                        .size(11.0)
                                                        .color(theme::MUTED_FOREGROUND),
                                                );
                                                if ui
                                                    .add_sized(
                                                        Vec2::new(ui.available_width(), 26.0),
                                                        egui::TextEdit::singleline(&mut text),
                                                    )
                                                    .changed()
                                                {
                                                    actions.set_clip_param = Some((
                                                        t_idx,
                                                        clip.id,
                                                        param.key.clone(),
                                                        serde_json::Value::String(text),
                                                    ));
                                                }
                                            }
                                            ParamKind::Number { min, max, .. } => {
                                                let default = param
                                                    .default_value
                                                    .as_f64()
                                                    .unwrap_or(0.0) as f32;
                                                let mut val = param_values
                                                    .get(&param.key)
                                                    .and_then(|v| v.as_f64())
                                                    .map(|v| v as f32)
                                                    .unwrap_or(default);
                                                if stacked_slider_row(
                                                    ui,
                                                    &param.label,
                                                    &mut val,
                                                    (*min as f32)..=(*max as f32),
                                                    "",
                                                    1,
                                                ) {
                                                    actions.set_clip_param = Some((
                                                        t_idx,
                                                        clip.id,
                                                        param.key.clone(),
                                                        serde_json::json!(val),
                                                    ));
                                                }
                                            }
                                            ParamKind::Boolean => {
                                                let default = param
                                                    .default_value
                                                    .as_bool()
                                                    .unwrap_or(false);
                                                let mut val = param_values
                                                    .get(&param.key)
                                                    .and_then(|v| v.as_bool())
                                                    .unwrap_or(default);
                                                if ui.checkbox(&mut val, &param.label).changed() {
                                                    actions.set_clip_param = Some((
                                                        t_idx,
                                                        clip.id,
                                                        param.key.clone(),
                                                        serde_json::Value::Bool(val),
                                                    ));
                                                }
                                            }
                                            ParamKind::Select { options } => {
                                                let default = param
                                                    .default_value
                                                    .as_str()
                                                    .unwrap_or("");
                                                let mut cur = param_values
                                                    .get(&param.key)
                                                    .and_then(|v| v.as_str())
                                                    .unwrap_or(default)
                                                    .to_string();
                                                egui::ComboBox::from_label(&param.label)
                                                    .selected_text(&cur)
                                                    .show_ui(ui, |ui| {
                                                        for opt in options {
                                                            if ui
                                                                .selectable_value(
                                                                    &mut cur,
                                                                    opt.clone(),
                                                                    opt,
                                                                )
                                                                .clicked()
                                                            {
                                                                actions.set_clip_param = Some((
                                                                    t_idx,
                                                                    clip.id,
                                                                    param.key.clone(),
                                                                    serde_json::Value::String(
                                                                        cur.clone(),
                                                                    ),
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
                        }
                    }

                    // Kartu 3: Audio & Pemutaran (Video & Audio)
                    if t_idx == 1 || t_idx == 2 {
                        section_card(ui, avail_w, |ui| {
                            ui.label(
                                RichText::new("Audio & Pemutaran")
                                    .size(11.5)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            );

                            let cols_n = if t_idx == 1 { 2 } else { 1 };
                            ui.columns(cols_n, |cols| {
                                let mute_btn = egui::Button::new(
                                    RichText::new(if is_muted {
                                        "🔇 Dibisukan"
                                    } else {
                                        "🔊 Mute"
                                    })
                                    .size(11.0)
                                    .color(if is_muted {
                                        Color32::from_rgb(0xf8, 0x71, 0x71)
                                    } else {
                                        theme::FOREGROUND
                                    }),
                                )
                                .fill(if is_muted {
                                    Color32::from_rgba_unmultiplied(248, 113, 113, 28)
                                } else {
                                    theme::INPUT
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if is_muted {
                                        Color32::from_rgb(0xf8, 0x71, 0x71)
                                    } else {
                                        theme::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(5));
                                if cols[0]
                                    .add_sized(Vec2::new(cols[0].available_width(), 28.0), mute_btn)
                                    .clicked()
                                {
                                    actions.toggle_clip_flags =
                                        Some((t_idx, clip.id, !is_muted, is_reversed));
                                }

                                if t_idx == 1 {
                                    let rev_btn = egui::Button::new(
                                        RichText::new(if is_reversed {
                                            "⏪ Reverse ON"
                                        } else {
                                            "⏪ Reverse"
                                        })
                                        .size(11.0)
                                        .color(if is_reversed {
                                            theme::REEL_INK
                                        } else {
                                            theme::FOREGROUND
                                        }),
                                    )
                                    .fill(if is_reversed {
                                        theme::REEL_SURFACE
                                    } else {
                                        theme::INPUT
                                    })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if is_reversed {
                                            theme::REEL_INK
                                        } else {
                                            theme::BORDER
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(5));
                                    if cols[1]
                                        .add_sized(
                                            Vec2::new(cols[1].available_width(), 28.0),
                                            rev_btn,
                                        )
                                        .clicked()
                                    {
                                        actions.toggle_clip_flags =
                                            Some((t_idx, clip.id, is_muted, !is_reversed));
                                    }
                                }
                            });

                            if stacked_slider_row(
                                ui,
                                "Volume",
                                &mut volume_pct,
                                0.0..=200.0,
                                "%",
                                0,
                            ) {
                                changed = true;
                            }
                            if stacked_slider_row(ui, "Speed", &mut speed, 0.25..=4.0, "x", 2) {
                                changed = true;
                            }
                        });
                    }

                    if changed {
                        actions.update_clip_props = Some((
                            t_idx,
                            clip.id,
                            scale_pct / 100.0,
                            pos_x,
                            pos_y,
                            opacity_pct / 100.0,
                            volume_pct / 100.0,
                            speed,
                        ));
                    }

                    // Kartu 4: Keyframe (mendukung Video & Overlay; penambahan/penghapusan dari toolbar timeline)
                    if (t_idx == 0 || t_idx == 1)
                        && !matches!(clip.body, rona_core::rona::RonaBody::Transition { .. })
                    {
                        let in_clip = rona_reel::clip_contains_time(clip, workspace.current_time);
                        let local_t = (workspace.current_time - clip.timing.start).max(0.0);
                        let active_kf = if in_clip {
                            clip.anim
                                .keyframes
                                .iter()
                                .find(|k| (k.time - local_t).abs() <= 0.05)
                        } else {
                            None
                        };

                        section_card(ui, avail_w, |ui| {
                        ui.label(
                            RichText::new(format!("Keyframe ({})", clip.anim.keyframes.len()))
                                .size(11.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        );

                        if let Some(kf) = active_kf {
                            use rona_core::rona::EasingKind;
                            let presets = [
                                (EasingKind::Linear, "Linear"),
                                (EasingKind::EaseIn, "Ease In"),
                                (EasingKind::EaseOut, "Ease Out"),
                                (EasingKind::EaseInOut, "Ease In Out"),
                                (EasingKind::EaseOutCubic, "Smooth Out"),
                                (EasingKind::EaseOutBack, "Overshoot"),
                                (EasingKind::Spring, "Spring"),
                                (EasingKind::Hold, "Hold (Step)"),
                            ];
                            let cur_label = presets
                                .iter()
                                .find(|(e, _)| *e == kf.easing)
                                .map(|(_, l)| *l)
                                .unwrap_or("Custom");
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Easing")
                                        .size(10.5)
                                        .color(theme::MUTED_FOREGROUND),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        egui::ComboBox::from_id_salt((clip.id, "kf_easing"))
                                            .width(126.0)
                                            .selected_text(cur_label)
                                            .show_ui(ui, |ui| {
                                                for (ek, lbl) in &presets {
                                                    if ui
                                                        .selectable_label(kf.easing == *ek, *lbl)
                                                        .clicked()
                                                    {
                                                        actions.set_keyframe_easing = Some((
                                                            t_idx,
                                                            clip.id,
                                                            kf.time,
                                                            ek.clone(),
                                                        ));
                                                    }
                                                }
                                            });
                                    },
                                );
                            });
                        }

                        if clip.anim.keyframes.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Arahkan playhead ke dalam klip video lalu klik tombol Keyframe di toolbar timeline.",
                                )
                                .size(10.5)
                                .color(theme::SUBTLE_FOREGROUND),
                            );
                        } else {
                            for kf in &clip.anim.keyframes {
                                let is_active = (workspace.current_time
                                    - (clip.timing.start + kf.time))
                                    .abs()
                                    <= 0.05;
                                let row_resp = egui::Frame::NONE
                                    .fill(if is_active {
                                        Color32::from_rgba_unmultiplied(251, 191, 36, 22)
                                    } else {
                                        theme::INPUT
                                    })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if is_active {
                                            Color32::from_rgb(0xfb, 0xbf, 0x24)
                                        } else {
                                            theme::BORDER
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width() - 2.0).max(120.0));
                                        ui.horizontal(|ui| {
                                            let (d_rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(12.0),
                                                egui::Sense::hover(),
                                            );
                                            draw_keyframe_diamond(
                                                ui.painter(),
                                                d_rect.center(),
                                                4.5,
                                                is_active,
                                                false,
                                            );
                                            ui.label(
                                                RichText::new(format!("{:.2}s", kf.time))
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(if is_active {
                                                        Color32::from_rgb(0xfb, 0xbf, 0x24)
                                                    } else {
                                                        theme::FOREGROUND
                                                    }),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!(
                                                        "{:.0}% • ({:.0},{:.0})",
                                                        kf.get_f32(&rona_core::rona::AnimProp::ScaleX)
                                                            .unwrap_or(1.0)
                                                            * 100.0,
                                                        kf.get_f32(&rona_core::rona::AnimProp::X)
                                                            .unwrap_or(0.0),
                                                        kf.get_f32(&rona_core::rona::AnimProp::Y)
                                                            .unwrap_or(0.0)
                                                    ))
                                                    .size(10.0)
                                                    .color(theme::MUTED_FOREGROUND),
                                                )
                                                .truncate(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if icon_button(
                                                        ui,
                                                        Icon::Trash,
                                                        false,
                                                        IconButtonSize::Small,
                                                        "Hapus keyframe",
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.seek_to =
                                                            Some(clip.timing.start + kf.time);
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
                });
        });
}

fn section_card(ui: &mut egui::Ui, width: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(theme::CARD)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(11))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(140.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            add_contents(ui);
        });
}

/// Slider penuh selebar kartu: baris atas (label + nilai), baris bawah (slider lebar penuh).
fn stacked_slider_row<Num: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
    suffix: &str,
    max_decimals: usize,
) -> bool {
    let mut changed = false;
    let w = ui.available_width().max(120.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(label)
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut v = *value;
                if ui
                    .add(
                        egui::DragValue::new(&mut v)
                            .range(range.clone())
                            .suffix(suffix)
                            .max_decimals(max_decimals),
                    )
                    .changed()
                {
                    *value = v;
                    changed = true;
                }
            });
        });
        ui.spacing_mut().slider_width = (w - 4.0).max(80.0);
        if ui
            .add(
                egui::Slider::new(value, range)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .changed()
        {
            changed = true;
        }
    });
    changed
}

/// Menggambar ikon keyframe berbentuk ketupat (diamond) ala Adobe After Effects / Premiere.
fn draw_keyframe_diamond(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    active: bool,
    hovered: bool,
) {
    let pts = vec![
        egui::pos2(center.x, center.y - radius),
        egui::pos2(center.x + radius, center.y),
        egui::pos2(center.x, center.y + radius),
        egui::pos2(center.x - radius, center.y),
    ];
    let fill = if active {
        Color32::from_rgb(0xfb, 0xbf, 0x24)
    } else if hovered {
        Color32::from_rgba_unmultiplied(251, 191, 36, 70)
    } else {
        Color32::TRANSPARENT
    };
    let stroke_color = if active || hovered {
        Color32::from_rgb(0xfb, 0xbf, 0x24)
    } else {
        theme::MUTED_FOREGROUND
    };
    painter.add(egui::Shape::convex_polygon(
        pts,
        fill,
        Stroke::new(1.4, stroke_color),
    ));
}
