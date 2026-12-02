use crate::components::icons::Icon;
use crate::components::panel::panel_content;
use crate::state::FormaActions;
use crate::theme;
use crate::views::forma::panels::parse_hex;
use egui::{CornerRadius, Pos2, Rect, Stroke, Vec2};

struct TextPresetCard {
    name: &'static str,
    sample: &'static str,
    insert_text: &'static str,
    font_size: f32,
    preview_px: f32,
    hex: &'static str,
    weight: u16,
    meta: &'static str,
}

const TEXT_PRESETS: &[TextPresetCard] = &[
    TextPresetCard {
        name: "Judul Besar",
        sample: "JUDUL UTAMA",
        insert_text: "JUDUL UTAMA",
        font_size: 84.0,
        preview_px: 19.0,
        hex: "#ffffff",
        weight: 800,
        meta: "84 px • ExtraBold",
    },
    TextPresetCard {
        name: "Subjudul",
        sample: "Subjudul banner",
        insert_text: "Subjudul banner",
        font_size: 46.0,
        preview_px: 15.0,
        hex: "#e4e4e7",
        weight: 600,
        meta: "46 px • SemiBold",
    },
    TextPresetCard {
        name: "Teks Isi",
        sample: "Tulis deskripsi singkat di sini",
        insert_text: "Tulis deskripsi di sini",
        font_size: 30.0,
        preview_px: 12.5,
        hex: "#a1a1aa",
        weight: 400,
        meta: "30 px • Regular",
    },
    TextPresetCard {
        name: "Promo Tag",
        sample: "DISKON 50%",
        insert_text: "DISKON 50%",
        font_size: 44.0,
        preview_px: 15.5,
        hex: "#fbbf24",
        weight: 700,
        meta: "44 px • Bold",
    },
    TextPresetCard {
        name: "Label Aksen",
        sample: "KOLEKSI BARU",
        insert_text: "KOLEKSI BARU",
        font_size: 28.0,
        preview_px: 12.5,
        hex: "#c084fc",
        weight: 700,
        meta: "28 px • Bold",
    },
    TextPresetCard {
        name: "Kutipan",
        sample: "\"Desain yang baik berbicara sendiri.\"",
        insert_text: "\"Desain yang baik berbicara sendiri.\"",
        font_size: 36.0,
        preview_px: 13.5,
        hex: "#38bdf8",
        weight: 500,
        meta: "36 px • Medium",
    },
];

pub fn show(ui: &mut egui::Ui, actions: &mut FormaActions) {
    panel_content(ui, "forma_text_presets_scroll", |ui, avail_w| {
        let card_w = avail_w.max(160.0);
        let card_h = 62.0;

        for preset in TEXT_PRESETS {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(card_w, card_h), egui::Sense::click());
            let hovered = resp.hovered();
            let hover_t = ui.ctx().animate_bool(resp.id, hovered);
            let bg = theme::lerp_color(theme::CARD, theme::CARD_HOVER, hover_t);
            let border = theme::lerp_color(theme::BORDER, theme::BORDER_HOVER, hover_t);
            let painter = ui.painter_at(rect);

            painter.rect(
                rect,
                CornerRadius::same(theme::RADIUS_MD),
                bg,
                Stroke::new(1.0, border),
                egui::StrokeKind::Inside,
            );

            let text_col = parse_hex(preset.hex);
            let left_x = rect.min.x + 12.0;
            let max_text_w = (rect.width() - 44.0).max(80.0);

            let sample_galley = painter.layout(
                preset.sample.to_string(),
                egui::FontId::proportional(preset.preview_px),
                text_col,
                max_text_w,
            );
            painter.galley(
                Pos2::new(left_x, rect.min.y + 11.0),
                sample_galley,
                text_col,
            );

            painter.text(
                Pos2::new(left_x, rect.max.y - 13.0),
                egui::Align2::LEFT_CENTER,
                format!("{} • {}", preset.name, preset.meta),
                egui::FontId::proportional(10.5),
                theme::MUTED_FOREGROUND,
            );

            let plus_rect = Rect::from_center_size(
                Pos2::new(rect.max.x - 18.0, rect.center().y),
                Vec2::splat(14.0),
            );
            let plus_tint = theme::lerp_color(theme::SUBTLE_FOREGROUND, theme::FORMA_INK, hover_t);
            Icon::Plus.image(14.0, plus_tint).paint_at(ui, plus_rect);

            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                actions.add_text = Some((
                    preset.name.to_string(),
                    preset.insert_text.to_string(),
                    preset.font_size,
                    preset.hex,
                    preset.weight,
                ));
            }
        }
    });
}
