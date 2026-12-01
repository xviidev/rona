use rona_core::{FontSpec, DEFAULT_FONT_FAMILIES};
use std::hash::Hash;

/// Pemilih keluarga font (Default, bawaan Rona, font proyek, dan font sistem).
pub fn font_family_picker(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    width: f32,
    current_family: &mut String,
    project_fonts: &[FontSpec],
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id_salt)
        .width(width.max(120.0))
        .selected_text(current_family.as_str())
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(
                    current_family.eq_ignore_ascii_case("Default"),
                    "Default (Bawaan)",
                )
                .clicked()
            {
                *current_family = "Default".to_string();
                changed = true;
            }
            for &fam in DEFAULT_FONT_FAMILIES {
                if ui.selectable_label(current_family == fam, fam).clicked() {
                    *current_family = fam.to_string();
                    changed = true;
                }
            }
            for fs in project_fonts {
                if !DEFAULT_FONT_FAMILIES.contains(&fs.family.as_str())
                    && !fs.family.eq_ignore_ascii_case("Default")
                    && ui
                        .selectable_label(current_family == &fs.family, &fs.family)
                        .clicked()
                {
                    *current_family = fs.family.clone();
                    changed = true;
                }
            }
            static SYS_FAMS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
            let sys_fams = SYS_FAMS.get_or_init(|| {
                crate::theme::with_shared_font_registry(|reg| reg.system_font_families().to_vec())
            });
            for sys_fam in sys_fams {
                if !DEFAULT_FONT_FAMILIES.contains(&sys_fam.as_str())
                    && !project_fonts.iter().any(|f| f.family == *sys_fam)
                    && ui
                        .selectable_label(current_family == sys_fam, sys_fam.as_str())
                        .clicked()
                {
                    *current_family = sys_fam.clone();
                    changed = true;
                }
            }
        });
    changed
}
