use crate::theme;
use crate::views::forma::show_canvas_placeholder;

pub fn show(ui: &mut egui::Ui) {
    show_canvas_placeholder(
        ui,
        "Spark — Prompt Foto & Video AI",
        "Alur Kerja Spark (Mix & Match, Foto Produk, Atribut JSON, Storyboard)",
        "Engine prompt terstruktur dan penyusun deskripsi visual frame-by-frame.",
        theme::SPARK_INK,
    );
}
