use crate::components::button::icon_button;
use crate::components::icons::Icon;
use crate::state::ReelActions;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_core::element::{ElementParamKind, LoadedElement};
use rona_reel::ReelWorkspace;

pub fn show(
    ui: &mut egui::Ui,
    workspace: &ReelWorkspace,
    elements: &[LoadedElement],
    actions: &mut ReelActions,
) {
    let found = workspace.selected_clip_id.and_then(|id| {
        workspace
            .timeline
            .tracks
            .iter()
            .enumerate()
            .find_map(|(t_idx, t)| t.clips.iter().find(|c| c.id == id).map(|c| (t_idx, c)))
    });

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

            egui::ScrollArea::vertical()
                .id_salt("clip_panel_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 10.0;

                    let Some((t_idx, clip)) = found else {
                        ui.label(
                            RichText::new("Properti Klip")
                                .size(12.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        );
                        ui.label(
                            RichText::new("Klik klip di timeline atau canvas untuk mengatur posisi, skala, opacity, warna elemen, audio, dan keyframe.")
                                .size(11.5)
                                .color(theme::MUTED_FOREGROUND),
                        );
                        return;
                    };

                    let track_badge = match t_idx {
                        0 => ("ELEMEN", theme::SPARK_INK),
                        1 => ("VIDEO", theme::REEL_INK),
                        _ => ("AUDIO", theme::STILL_INK),
                    };

                    ui.horizontal(|ui| {
                        egui::Frame::NONE
                            .fill(track_badge.1.gamma_multiply(0.18))
                            .stroke(Stroke::new(1.0, track_badge.1.gamma_multiply(0.6)))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(track_badge.0)
                                        .size(9.5)
                                        .strong()
                                        .color(track_badge.1),
                                );
                            });
                        ui.add(
                            egui::Label::new(
                                RichText::new(&clip.name)
                                    .size(12.0)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            )
                            .truncate(),
                        );
                    });

                    ui.separator();

                    let (cur_scale, cur_px, cur_py, cur_op) =
                        clip.eval_transform(workspace.current_time);
                    let mut scale_pct = cur_scale * 100.0;
                    let mut pos_x = cur_px;
                    let mut pos_y = cur_py;
                    let mut opacity_pct = cur_op * 100.0;
                    let mut volume_pct = clip.volume * 100.0;
                    let mut speed = clip.speed;
                    let mut changed = false;

                    if t_idx != 2 {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Transform")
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
                                        .fill(theme::CARD)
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
                            });
                        });

                        ui.columns(2, |cols| {
                            cols[0].label(
                                RichText::new("Posisi X")
                                    .size(10.5)
                                    .color(theme::MUTED_FOREGROUND),
                            );
                            if cols[0]
                                .add_sized(
                                    Vec2::new(cols[0].available_width(), 24.0),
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
                                    Vec2::new(cols[1].available_width(), 24.0),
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

                        if slider_row(ui, "Skala", &mut scale_pct, 10.0..=300.0, "%", 0) {
                            changed = true;
                        }
                        if slider_row(ui, "Opacity", &mut opacity_pct, 0.0..=100.0, "%", 0) {
                            changed = true;
                        }
                    }

                    // Parameter kustom `.rnef` (Color Picker, Teks, Angka, Toggle, Pilihan)
                    if t_idx == 0 {
                        if let Some(el) = clip
                            .asset_id
                            .and_then(|aid| elements.iter().find(|e| e.manifest.id == aid))
                        {
                            if !el.manifest.params.is_empty() {
                                ui.separator();
                                ui.label(
                                    RichText::new("Parameter Elemen (.rnef)")
                                        .size(11.5)
                                        .strong()
                                        .color(theme::FOREGROUND),
                                );
                                for param in &el.manifest.params {
                                    match &param.kind {
                                        ElementParamKind::Color { default_hex } => {
                                            let cur_hex = clip
                                                .param_values
                                                .get(&param.key)
                                                .and_then(|v| v.as_str())
                                                .unwrap_or(default_hex.as_str());
                                            let mut rgba = parse_hex_color32(cur_hex);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&param.label)
                                                        .size(11.0)
                                                        .color(theme::MUTED_FOREGROUND),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .color_edit_button_srgba(&mut rgba)
                                                            .changed()
                                                        {
                                                            let hex = format!(
                                                                "#{:02x}{:02x}{:02x}",
                                                                rgba.r(),
                                                                rgba.g(),
                                                                rgba.b()
                                                            );
                                                            actions.set_clip_param = Some((
                                                                t_idx,
                                                                clip.id,
                                                                param.key.clone(),
                                                                serde_json::Value::String(hex),
                                                            ));
                                                        }
                                                        ui.label(
                                                            RichText::new(cur_hex)
                                                                .monospace()
                                                                .size(10.5)
                                                                .color(theme::SUBTLE_FOREGROUND),
                                                        );
                                                    },
                                                );
                                            });
                                        }
                                        ElementParamKind::Text { default, .. } => {
                                            let mut text = clip
                                                .param_values
                                                .get(&param.key)
                                                .and_then(|v| v.as_str())
                                                .unwrap_or(default.as_str())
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
                                        ElementParamKind::Number {
                                            default, min, max, ..
                                        } => {
                                            let mut val = clip
                                                .param_values
                                                .get(&param.key)
                                                .and_then(|v| v.as_f64())
                                                .map(|v| v as f32)
                                                .unwrap_or(*default);
                                            if slider_row(ui, &param.label, &mut val, *min..=*max, "", 1) {
                                                actions.set_clip_param = Some((
                                                    t_idx,
                                                    clip.id,
                                                    param.key.clone(),
                                                    serde_json::json!(val),
                                                ));
                                            }
                                        }
                                        ElementParamKind::Boolean { default } => {
                                            let mut val = clip
                                                .param_values
                                                .get(&param.key)
                                                .and_then(|v| v.as_bool())
                                                .unwrap_or(*default);
                                            if ui.checkbox(&mut val, &param.label).changed() {
                                                actions.set_clip_param = Some((
                                                    t_idx,
                                                    clip.id,
                                                    param.key.clone(),
                                                    serde_json::Value::Bool(val),
                                                ));
                                            }
                                        }
                                        ElementParamKind::Select { default, options } => {
                                            let mut cur = clip
                                                .param_values
                                                .get(&param.key)
                                                .and_then(|v| v.as_str())
                                                .unwrap_or(default.as_str())
                                                .to_string();
                                            egui::ComboBox::from_label(&param.label)
                                                .selected_text(&cur)
                                                .show_ui(ui, |ui| {
                                                    for opt in options {
                                                        if ui
                                                            .selectable_value(&mut cur, opt.clone(), opt)
                                                            .clicked()
                                                        {
                                                            actions.set_clip_param = Some((
                                                                t_idx,
                                                                clip.id,
                                                                param.key.clone(),
                                                                serde_json::Value::String(cur.clone()),
                                                            ));
                                                        }
                                                    }
                                                });
                                        }
                                        ElementParamKind::Asset { .. } => {}
                                    }
                                }
                            }
                        }
                    }

                    if t_idx == 1 || t_idx == 2 {
                        ui.separator();
                        ui.label(
                            RichText::new("Audio & Pemutaran")
                                .size(11.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        );

                        ui.horizontal(|ui| {
                            let mute_btn = egui::Button::new(
                                RichText::new(if clip.muted { "🔇 Dibisukan" } else { "🔊 Mute" })
                                    .size(11.0)
                                    .color(if clip.muted {
                                        Color32::from_rgb(0xf8, 0x71, 0x71)
                                    } else {
                                        theme::FOREGROUND
                                    }),
                            )
                            .fill(if clip.muted {
                                Color32::from_rgba_unmultiplied(248, 113, 113, 28)
                            } else {
                                theme::CARD
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if clip.muted {
                                    Color32::from_rgb(0xf8, 0x71, 0x71)
                                } else {
                                    theme::BORDER
                                },
                            ))
                            .corner_radius(CornerRadius::same(4));
                            if ui.add(mute_btn).clicked() {
                                actions.toggle_clip_flags =
                                    Some((t_idx, clip.id, !clip.muted, clip.reversed));
                            }

                            if t_idx == 1 {
                                let rev_btn = egui::Button::new(
                                    RichText::new(if clip.reversed {
                                        "⏪ Reverse ON"
                                    } else {
                                        "⏪ Reverse"
                                    })
                                    .size(11.0)
                                    .color(if clip.reversed {
                                        theme::REEL_INK
                                    } else {
                                        theme::FOREGROUND
                                    }),
                                )
                                .fill(if clip.reversed {
                                    theme::REEL_SURFACE
                                } else {
                                    theme::CARD
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if clip.reversed {
                                        theme::REEL_INK
                                    } else {
                                        theme::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(4));
                                if ui.add(rev_btn).clicked() {
                                    actions.toggle_clip_flags =
                                        Some((t_idx, clip.id, clip.muted, !clip.reversed));
                                }
                            }
                        });

                        if slider_row(ui, "Volume", &mut volume_pct, 0.0..=200.0, "%", 0) {
                            changed = true;
                        }
                        if slider_row(ui, "Speed", &mut speed, 0.25..=4.0, "x", 2) {
                            changed = true;
                        }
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

                    ui.separator();

                    // Bagian Keyframe Klip
                    let in_clip = clip.contains_time(workspace.current_time);
                    let local_t = (workspace.current_time - clip.start_time).max(0.0);
                    let has_kf_here = in_clip && clip.has_keyframe_near(local_t);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Keyframe ({})", clip.keyframes.len()))
                                .size(11.5)
                                .strong()
                                .color(theme::FOREGROUND),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(in_clip, |ui| {
                                let lbl = if has_kf_here { "◆ Hapus" } else { "◆ Tambah" };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(lbl).size(10.5).color(if has_kf_here {
                                                Color32::from_rgb(0xfb, 0xbf, 0x24)
                                            } else {
                                                theme::FOREGROUND
                                            }),
                                        )
                                        .fill(theme::CARD)
                                        .stroke(Stroke::new(1.0, theme::BORDER))
                                        .corner_radius(CornerRadius::same(4)),
                                    )
                                    .clicked()
                                {
                                    actions.toggle_keyframe = true;
                                }
                            });
                        });
                    });

                    if clip.keyframes.is_empty() {
                        ui.label(
                            RichText::new(
                                "Belum ada keyframe. Arahkan playhead ke dalam klip lalu klik ◆ Tambah.",
                            )
                            .size(10.5)
                            .color(theme::SUBTLE_FOREGROUND),
                        );
                    } else {
                        for kf in &clip.keyframes {
                            let is_active =
                                (workspace.current_time - (clip.start_time + kf.time)).abs() <= 0.05;
                            let row_resp = egui::Frame::NONE
                                .fill(if is_active {
                                    Color32::from_rgba_unmultiplied(251, 191, 36, 22)
                                } else {
                                    theme::CARD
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
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(format!("◆ {:.2}s", kf.time))
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(if is_active {
                                                            Color32::from_rgb(0xfb, 0xbf, 0x24)
                                                        } else {
                                                            theme::FOREGROUND
                                                        }),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            actions.seek_to = Some(clip.start_time + kf.time);
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!(
                                                    "{:.0}% • ({:.0},{:.0})",
                                                    kf.scale_x.unwrap_or(1.0) * 100.0,
                                                    kf.x.unwrap_or(0.0),
                                                    kf.y.unwrap_or(0.0)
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
                                                    "Hapus keyframe",
                                                )
                                                .clicked()
                                                {
                                                    actions.seek_to =
                                                        Some(clip.start_time + kf.time);
                                                    actions.toggle_keyframe = true;
                                                }
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if row_resp.clicked() {
                                actions.seek_to = Some(clip.start_time + kf.time);
                            }
                        }
                    }
                });
        });
}

fn slider_row<Num: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Num,
    range: std::ops::RangeInclusive<Num>,
    suffix: &str,
    max_decimals: usize,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let label_w = 58.0_f32;
        ui.add_sized(
            Vec2::new(label_w, 22.0),
            egui::Label::new(RichText::new(label).size(11.0).color(theme::MUTED_FOREGROUND))
                .truncate(),
        );
        let avail = ui.available_width();
        ui.spacing_mut().slider_width = (avail - 64.0).max(60.0);
        if ui
            .add(
                egui::Slider::new(value, range)
                    .suffix(suffix)
                    .max_decimals(max_decimals),
            )
            .changed()
        {
            changed = true;
        }
    });
    changed
}

fn parse_hex_color32(hex: &str) -> Color32 {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255);
        Color32::from_rgb(r, g, b)
    } else {
        Color32::WHITE
    }
}
