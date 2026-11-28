use crate::components::button::{symbol_button, ButtonSize};
use crate::components::color_picker::color_picker_field;
use crate::components::panel::panel_title;
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::{labeled_slider, section_card};
use egui::{RichText, Stroke, Vec2};
use rona_core::{RonaBody, TextAlign, DEFAULT_FONT_FAMILIES};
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
            if ui
                .add(
                    egui::Button::new(RichText::new(name).size(12.0).color(theme::FOREGROUND))
                        .fill(theme::INPUT)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .min_size(Vec2::new(avail_w - 28.0, 32.0)),
                )
                .clicked()
            {
                actions.add_text = Some((name.to_string(), txt.to_string(), sz, col, wt));
            }
        }
    });

    if let Some(layer) = workspace.selected_layer() {
        let lid = layer.id;
        if let RonaBody::Text {
            text,
            font_family,
            font_size,
            font_weight,
            italic,
            align,
            ..
        } = &layer.body
        {
            section_card(ui, avail_w, |ui| {
                ui.label(
                    RichText::new("Edit Teks Terpilih")
                        .size(12.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                let mut txt = text.fallback().clone();
                let mut ff = font_family.fallback().clone();
                let mut fsize = *font_size;
                let mut fw = *font_weight;
                let mut it = *italic;
                let mut al = *align;

                let t_ch = ui
                    .add(
                        egui::TextEdit::multiline(&mut txt)
                            .desired_rows(2)
                            .desired_width(avail_w - 28.0),
                    )
                    .changed();

                let mut ff_ch = false;
                egui::ComboBox::from_id_salt(("forma_font_family", lid))
                    .width((avail_w - 28.0).max(120.0))
                    .selected_text(&ff)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(ff.eq_ignore_ascii_case("Default"), "Default (Bawaan)")
                            .clicked()
                        {
                            ff = "Default".to_string();
                            ff_ch = true;
                        }
                        for &fam in DEFAULT_FONT_FAMILIES {
                            if ui.selectable_label(ff == fam, fam).clicked() {
                                ff = fam.to_string();
                                ff_ch = true;
                            }
                        }
                        for fs in &workspace.root.fonts {
                            if !DEFAULT_FONT_FAMILIES.contains(&fs.family.as_str())
                                && !fs.family.eq_ignore_ascii_case("Default")
                                && ui.selectable_label(ff == fs.family, &fs.family).clicked()
                            {
                                ff = fs.family.clone();
                                ff_ch = true;
                            }
                        }
                        for sys_fam in rona_render::list_system_font_families() {
                            if !DEFAULT_FONT_FAMILIES.contains(&sys_fam.as_str())
                                && !workspace.root.fonts.iter().any(|f| f.family == *sys_fam)
                                && ui.selectable_label(ff == *sys_fam, sys_fam).clicked()
                            {
                                ff = sys_fam.clone();
                                ff_ch = true;
                            }
                        }
                    });

                let s_ch = labeled_slider(ui, "Ukuran Font", &mut fsize, 12.0..=220.0, "px");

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

                if t_ch || ff_ch || s_ch || style_ch {
                    actions.update_text_layer = Some((lid, txt, ff, fsize, fw, it, al));
                }
            });
        }
    }
}
