use crate::components::button::{full_width_button, symbol_button, ButtonSize};
use crate::components::color_picker::color_picker_field;
use crate::components::panel::{panel_title, section_card};
use crate::components::slider::stacked_slider_row;
use crate::components::typography::{available_font_weights, font_family_picker, snap_weight_for_family, weight_label};
use crate::state::FormaActions;
use crate::theme;
use egui::RichText;
use rona_core::{RonaBody, TextAlign};
use rona_forma::{layer_fill_hex, FormaWorkspace};

pub fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    workspace: &FormaWorkspace,
    actions: &mut FormaActions,
) {
    section_card(ui, avail_w, |ui| {
        panel_title(ui, "Tambah Tipografi");
        let presets = [
            ("Judul Besar", "JUDUL UTAMA", 84.0_f32, "#ffffff", 700_u16),
            ("Subjudul", "Subjudul banner", 46.0_f32, "#e4e4e7", 600_u16),
            (
                "Teks Isi",
                "Tulis deskripsi di sini",
                30.0_f32,
                "#a1a1aa",
                400_u16,
            ),
            ("Promo Tag", "DISKON 50%", 40.0_f32, "#fbbf24", 700_u16),
        ];
        for (name, txt, sz, col, wt) in presets {
            if full_width_button(ui, None, name, false, avail_w - 28.0, 32.0).clicked() {
                actions.add_text = Some((name.to_string(), txt.to_string(), sz, col, wt));
            }
        }
    });

    if let Some(layer) = workspace.selected_layer() {
        let lid = layer.id;
        if let RonaBody::Text(doc) = &layer.body {
            section_card(ui, avail_w, |ui| {
                ui.label(
                    RichText::new("Edit Teks Terpilih")
                        .size(12.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                let mut txt = doc.plain_text();
                let mut ff = doc.font_family.clone();
                let mut fsize = doc.font_size;
                let mut fw = doc.font_weight;
                let mut it = doc.italic;
                let mut al = doc.align;

                let t_ch = ui
                    .add(
                        egui::TextEdit::multiline(&mut txt)
                            .desired_rows(2)
                            .desired_width(avail_w - 28.0),
                    )
                    .changed();

                let ff_ch = font_family_picker(
                    ui,
                    ("forma_font_family", lid),
                    avail_w - 28.0,
                    &mut ff,
                    &workspace.root.fonts,
                );
                if ff_ch {
                    fw = snap_weight_for_family(&ff, fw);
                }

                let mut fw_ch = false;
                let avail_weights = available_font_weights(&ff);
                let snapped_fw = snap_weight_for_family(&ff, fw);
                egui::ComboBox::from_id_salt(("forma_font_weight", lid))
                    .width((avail_w - 28.0).max(120.0))
                    .selected_text(weight_label(snapped_fw))
                    .show_ui(ui, |ui| {
                        for w in &avail_weights {
                            if ui
                                .selectable_label(snapped_fw == *w, weight_label(*w))
                                .clicked()
                            {
                                fw = *w;
                                fw_ch = true;
                            }
                        }
                    });

                let s_ch = stacked_slider_row(ui, "Ukuran Font", &mut fsize, 12.0..=220.0, " px", 0);

                if let Some(cur_hex) = layer_fill_hex(layer) {
                    if let Some(picked) =
                        color_picker_field(ui, ("forma_text_fill", lid), "Warna Teks", cur_hex)
                    {
                        actions.update_layer_style =
                            Some((lid, Some(picked), None, None, None, None));
                    }
                }

                let mut style_ch = false;
                ui.horizontal(|ui| {
                    let is_bold = fw >= 700;
                    if symbol_button(ui, "B", is_bold, ButtonSize::Small, "Tebal").clicked() {
                        fw = if is_bold { 400 } else { 700 };
                        style_ch = true;
                    }
                    if symbol_button(ui, "I", it, ButtonSize::Small, "Miring").clicked() {
                        it = !it;
                        style_ch = true;
                    }
                    ui.separator();
                    for (lbl, target) in [
                        ("L", TextAlign::Left),
                        ("C", TextAlign::Center),
                        ("R", TextAlign::Right),
                    ] {
                        if symbol_button(ui, lbl, al == target, ButtonSize::Small, "Perataan")
                            .clicked()
                        {
                            al = target;
                            style_ch = true;
                        }
                    }
                });

                if t_ch || ff_ch || fw_ch || s_ch || style_ch {
                    actions.update_text_layer = Some((lid, txt, ff, fsize, fw, it, al));
                }
            });
        }
    }
}
