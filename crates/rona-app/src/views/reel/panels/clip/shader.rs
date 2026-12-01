use crate::components::button::{primary_button, subtle_button, symbol_button, ButtonSize};
use crate::components::color_picker::color_picker_field;
use crate::components::input::select_row;
use crate::components::panel::panel_section;
use crate::components::slider::stacked_slider_row;
use crate::reel_command::ReelCommand;
use crate::state::ReelActions;
use crate::theme;
use egui::RichText;
use rona_core::{Rona, RonaBody, ShaderUniform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NewUniformKind {
    Float,
    Color,
    Vec2,
    Vec3,
    Vec4,
}

impl NewUniformKind {
    fn label(self) -> &'static str {
        match self {
            Self::Float => "Float",
            Self::Color => "Warna",
            Self::Vec2 => "Vec2",
            Self::Vec3 => "Vec3",
            Self::Vec4 => "Vec4",
        }
    }

    fn default_value(self) -> ShaderUniform {
        match self {
            Self::Float => ShaderUniform::Float(0.5),
            Self::Color => ShaderUniform::Color("#38bdf8ff".to_string()),
            Self::Vec2 => ShaderUniform::Vec2([0.5, 0.5]),
            Self::Vec3 => ShaderUniform::Vec3([0.5, 0.5, 0.5]),
            Self::Vec4 => ShaderUniform::Vec4([0.5, 0.5, 0.5, 1.0]),
        }
    }
}

/// Tab Inspector `Shader`: secara otomatis menghasilkan kontrol UI (slider, vektor, color picker)
/// dari seluruh `uniforms` pada `RonaBody::ShaderEffect`, lengkap dengan preset starter dan editor WGSL inline.
pub(super) fn show(
    ui: &mut egui::Ui,
    avail_w: f32,
    t_idx: usize,
    clip: &Rona,
    actions: &mut ReelActions,
) {
    let RonaBody::ShaderEffect {
        name: _,
        wgsl_inline,
        uniforms,
        mix,
        ..
    } = &clip.body
    else {
        return;
    };

    let mut cur_mix_pct = (*mix * 100.0).clamp(0.0, 100.0);
    let mut cur_uniforms = uniforms.clone();
    let mut cur_wgsl = wgsl_inline.clone().unwrap_or_default();
    let mut changed = false;

    panel_section(
        ui,
        (clip.id, "sec_shader_mix"),
        "Kekuatan & Preset Shader",
        true,
        |_| {},
        |ui| {
            if stacked_slider_row(ui, "Mix (Intensitas)", &mut cur_mix_pct, 0.0..=100.0, "%", 0) {
                changed = true;
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new("Ganti Preset WGSL")
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for &preset in rona_reel::ShaderStarterPreset::all() {
                    if subtle_button(ui, preset.label()) {
                        cur_wgsl = preset.wgsl().to_string();
                        cur_uniforms = preset.default_uniforms();
                        changed = true;
                    }
                }
            });
        },
    );

    // Bagian Auto-UI Uniforms (diurutkan abjad agar 1:1 dengan layout extra[0..16] di GPU)
    panel_section(
        ui,
        (clip.id, "sec_shader_uniforms"),
        "Parameter Uniform (Auto-UI)",
        true,
        |_| {},
        |ui| {
            let mut keys: Vec<String> = cur_uniforms.keys().cloned().collect();
            keys.sort();
            let mut to_remove: Option<String> = None;

            if keys.is_empty() {
                ui.label(
                    RichText::new("Belum ada uniform. Tambahkan parameter di bawah.")
                        .size(10.5)
                        .color(theme::MUTED_FOREGROUND),
                );
            }

            for key in &keys {
                let Some(val) = cur_uniforms.get_mut(key) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(key).size(11.0).color(theme::FOREGROUND));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if symbol_button(ui, "×", false, ButtonSize::Small, "Hapus uniform")
                            .clicked()
                        {
                            to_remove = Some(key.clone());
                        }
                    });
                });

                match val {
                    ShaderUniform::Float(f) => {
                        let mut v = *f;
                        if stacked_slider_row(ui, key, &mut v, -10.0..=10.0, "", 2) {
                            *f = v;
                            changed = true;
                        }
                    }
                    ShaderUniform::Color(hex) => {
                        if let Some(new_hex) = color_picker_field(
                            ui,
                            (clip.id, "shader_u_col", key.as_str()),
                            key,
                            hex,
                        ) {
                            *hex = new_hex;
                            changed = true;
                        }
                    }
                    ShaderUniform::Vec2(arr) => {
                        ui.horizontal(|ui| {
                            for (i, lbl) in ["X", "Y"].iter().enumerate() {
                                ui.label(RichText::new(*lbl).size(10.5).color(theme::MUTED_FOREGROUND));
                                if ui
                                    .add(egui::DragValue::new(&mut arr[i]).speed(0.02).range(-100.0..=100.0))
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    }
                    ShaderUniform::Vec3(arr) => {
                        ui.horizontal(|ui| {
                            for (i, lbl) in ["X", "Y", "Z"].iter().enumerate() {
                                ui.label(RichText::new(*lbl).size(10.5).color(theme::MUTED_FOREGROUND));
                                if ui
                                    .add(egui::DragValue::new(&mut arr[i]).speed(0.02).range(-100.0..=100.0))
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    }
                    ShaderUniform::Vec4(arr) => {
                        ui.horizontal(|ui| {
                            for (i, lbl) in ["X", "Y", "Z", "W"].iter().enumerate() {
                                ui.label(RichText::new(*lbl).size(10.5).color(theme::MUTED_FOREGROUND));
                                if ui
                                    .add(egui::DragValue::new(&mut arr[i]).speed(0.02).range(-100.0..=100.0))
                                    .changed()
                                {
                                    changed = true;
                                }
                            }
                        });
                    }
                }
                ui.add_space(4.0);
            }

            if let Some(rm_key) = to_remove {
                cur_uniforms.remove(&rm_key);
                changed = true;
            }

            ui.add_space(6.0);
            let name_id = ui.scope_id().with(("new_uniform_name", clip.id));
            let kind_id = ui.scope_id().with(("new_uniform_kind", clip.id));
            let mut new_name = ui
                .ctx()
                .data(|d| d.get_temp::<String>(name_id).unwrap_or_default());
            let mut new_kind = ui
                .ctx()
                .data(|d| d.get_temp::<NewUniformKind>(kind_id).unwrap_or(NewUniformKind::Float));

            select_row(
                ui,
                (clip.id, "new_uniform_kind_sel"),
                "Tipe Baru",
                new_kind.label(),
                |ui| {
                    for k in [
                        NewUniformKind::Float,
                        NewUniformKind::Color,
                        NewUniformKind::Vec2,
                        NewUniformKind::Vec3,
                        NewUniformKind::Vec4,
                    ] {
                        if ui.selectable_label(new_kind == k, k.label()).clicked() {
                            new_kind = k;
                        }
                    }
                },
            );

            ui.horizontal(|ui| {
                let btn_w = 64.0_f32;
                let input_w = (avail_w - btn_w - 28.0).max(80.0);
                ui.add(
                    egui::TextEdit::singleline(&mut new_name)
                        .desired_width(input_w)
                        .hint_text("nama_uniform..."),
                );
                let can_add = !new_name.trim().is_empty();
                ui.add_enabled_ui(can_add, |ui| {
                    if primary_button(ui, "Tambah", ButtonSize::Small).clicked() {
                        let k = new_name.trim().to_string();
                        cur_uniforms.insert(k, new_kind.default_value());
                        new_name.clear();
                        changed = true;
                    }
                });
            });

            ui.ctx().data_mut(|d| {
                d.insert_temp(name_id, new_name);
                d.insert_temp(kind_id, new_kind);
            });
        },
    );

    panel_section(
        ui,
        (clip.id, "sec_shader_wgsl"),
        "Kode WGSL Inline",
        false,
        |_| {},
        |ui| {
            let edit = ui.add(
                egui::TextEdit::multiline(&mut cur_wgsl)
                    .code_editor()
                    .desired_rows(10)
                    .desired_width(avail_w - 20.0),
            );
            if edit.changed() {
                changed = true;
            }
        },
    );

    if changed {
        actions.push(ReelCommand::UpdateShaderEffect {
            track_idx: t_idx,
            clip_id: clip.id,
            mix: (cur_mix_pct / 100.0).clamp(0.0, 1.0),
            uniforms: cur_uniforms,
            wgsl_inline: Some(cur_wgsl),
        });
    }
}
