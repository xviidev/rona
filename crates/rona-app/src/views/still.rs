use crate::theme;
use crate::views::forma::show_canvas_placeholder;

pub fn show(ui: &mut egui::Ui) {
    show_canvas_placeholder(
        ui,
        "Still — Ekstraksi Frame Presisi",
        "Ekstraktor Gambar Video Beresolusi Penuh",
        "Scrub video detik demi detik dan simpan still frame beresolusi asli.",
        theme::STILL_INK,
    );
}
