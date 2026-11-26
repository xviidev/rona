use crate::theme;
use crate::views::forma::show_canvas_placeholder;

pub fn show(ui: &mut egui::Ui) {
    show_canvas_placeholder(
        ui,
        "Relay — Sinkronisasi Teks & Klien",
        "Transfer Teks Instan Antarperangkat",
        "Berbagi tautan, catatan produksi, dan prompt antar perangkat.",
        theme::RELAY_INK,
    );
}
