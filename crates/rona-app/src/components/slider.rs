use crate::theme;
use egui::RichText;

/// Slider penuh selebar kontainer: baris atas (label + DragValue), baris bawah (slider lebar penuh).
pub fn stacked_slider_row<Num: egui::emath::Numeric>(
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
