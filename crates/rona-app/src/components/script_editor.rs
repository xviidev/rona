use crate::components::button::{icon_button, secondary_button, subtle_button, ButtonSize};
use crate::components::icons::Icon;
use crate::theme;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Align2, Color32, CornerRadius, FontId, Margin, Order, RichText, Sense, Stroke, Vec2};

const KEYWORDS: &[&str] = &[
    "var", "fn", "return", "if", "else", "for", "in", "while", "break", "continue", "and", "or",
    "not",
];

const LITERALS: &[&str] = &["true", "false", "null"];

const BUILTINS: &[(&str, &str, &str)] = &[
    ("format_num", "format_num(n, dec?, sep?, dec_sep?)", "Format angka (10.000,0 / 10,000.00 / 10,000,00)"),
    ("sin", "sin(x)", "Sinus (radian)"),
    ("cos", "cos(x)", "Kosinus (radian)"),
    ("tan", "tan(x)", "Tangen (radian)"),
    ("abs", "abs(x)", "Nilai mutlak"),
    ("sqrt", "sqrt(x)", "Akar kuadrat"),
    ("pow", "pow(a, b)", "Pangkat a^b"),
    ("floor", "floor(x)", "Bulatkan ke bawah"),
    ("ceil", "ceil(x)", "Bulatkan ke atas"),
    ("round", "round(x)", "Bulatkan terdekat"),
    ("min", "min(a, b)", "Nilai terkecil"),
    ("max", "max(a, b)", "Nilai terbesar"),
    ("clamp", "clamp(v, lo, hi)", "Batasi nilai di antara lo..hi"),
    ("lerp", "lerp(a, b, t)", "Interpolasi linear dari a ke b"),
    ("remap", "remap(v, i0, i1, o0, o1)", "Petakan rentang nilai"),
    ("ease_in", "ease_in(t)", "Easing masuk kubik (0..1)"),
    ("ease_out", "ease_out(t)", "Easing keluar kubik (0..1)"),
    ("ease_in_out", "ease_in_out(t)", "Easing masuk-keluar kubik (0..1)"),
    ("pi", "pi()", "Konstanta Pi (3.14159...)"),
    ("len", "len(x)", "Panjang string, list, atau map"),
    ("upper", "upper(s)", "Ubah teks ke HURUF BESAR"),
    ("lower", "lower(s)", "Ubah teks ke huruf kecil"),
    ("title", "title(s)", "Ubah teks ke Title Case"),
    ("trim", "trim(s)", "Hapus spasi di awal & akhir"),
    ("replace", "replace(s, from, to)", "Ganti substring dalam teks"),
    ("contains", "contains(col, item)", "Cek isi string, list, atau key map"),
    ("join", "join(list, sep)", "Gabungkan elemen list jadi string"),
    ("push", "push(list, item)", "Tambahkan item ke list"),
    ("keys", "keys(map)", "Daftar key pada map"),
    ("values", "values(map)", "Daftar value pada map"),
    ("str", "str(x)", "Konversi nilai ke string"),
    ("num", "num(x)", "Konversi nilai ke number"),
    ("bool", "bool(x)", "Konversi nilai ke boolean"),
    ("type_of", "type_of(x)", "Nama tipe data nilai"),
    ("rgba", "rgba(r, g, b, a)", "Buat warna hex dari RGBA"),
    ("mix_color", "mix_color(c1, c2, t)", "Campur dua warna hex"),
    ("now", "now()", "Tanggal & waktu lokal saat ini (map: year, month, day, hour, ...)"),
    ("format_date", "format_date(val, fmt?, names?)", "Format tanggal (default EN, opsional map { months, days })"),
    ("format_time", "format_time(detik)", "Format durasi detik ke MM:SS atau HH:MM:SS"),
];

const RONA_APIS: &[(&str, &str, &str)] = &[
    ("rona.media", "rona.media()", "Daftar seluruh media proyek"),
    ("rona.media_img", "rona.media(\"image\")", "Filter media gambar"),
    ("rona.media_vid", "rona.media(\"video\")", "Filter media video"),
    ("rona.doc", "rona.doc()", "Info dokumen (width, height, duration, fps, title)"),
    ("rona.node", "rona.node(\"nama\")", "Baca properti node lain (read-only)"),
    ("rona.inputs", "rona.inputs()", "Salinan map seluruh input dokumen"),
];

const SAMPLE_SCRIPT: &str = r#"// Contoh Rona Mini DSL
fn hitung_diskon(harga, qty) {
    var sub = harga * qty
    if (sub >= 100000) {
        return sub * 0.9
    }
    return sub
}

var media_foto = rona.media("image")
var jumlah_foto = len(media_foto)
var geser_x = 100 + ease_out(progress) * 120
var label_info = "Foto: " + jumlah_foto
"#;

fn highlight_rona_dsl(text: &str, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let font = FontId::monospace(12.0);
    let col_plain = Color32::from_rgb(0xDC, 0xDF, 0xE6);
    let col_kw = Color32::from_rgb(0xC6, 0x78, 0xDD);
    let col_lit = Color32::from_rgb(0xD1, 0x9A, 0x66);
    let col_str = Color32::from_rgb(0x98, 0xC3, 0x79);
    let col_comment = Color32::from_rgb(0x6E, 0x76, 0x87);
    let col_fn = Color32::from_rgb(0x61, 0xAF, 0xEF);
    let col_api = Color32::from_rgb(0x56, 0xB6, 0xC2);
    let col_op = Color32::from_rgb(0x9A, 0xA2, 0xB2);

    let push_seg = |job: &mut LayoutJob, seg: &str, color: Color32, italics: bool| {
        if seg.is_empty() {
            return;
        }
        job.append(
            seg,
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                italics,
                ..Default::default()
            },
        );
    };

    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &text[i..];

        // Line comment //
        if rest.starts_with("//") {
            let end = rest.find('\n').map(|o| i + o).unwrap_or(bytes.len());
            push_seg(&mut job, &text[i..end], col_comment, true);
            i = end;
            continue;
        }

        // Block comment /* ... */
        if rest.starts_with("/*") {
            let end = rest[2..]
                .find("*/")
                .map(|o| i + 2 + o + 2)
                .unwrap_or(bytes.len());
            push_seg(&mut job, &text[i..end], col_comment, true);
            i = end;
            continue;
        }

        // String literal "..." or '...'
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_seg(&mut job, &text[start..i], col_str, false);
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_' || bytes[i] == b'.') {
                if bytes[i] == b'.' && i + 1 < bytes.len() && bytes[i + 1] == b'.' {
                    break;
                }
                i += 1;
            }
            push_seg(&mut job, &text[start..i], col_lit, false);
            continue;
        }

        // Identifier / keyword / builtin / rona API
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &text[start..i];
            let next_is_paren = text[i..].trim_start().starts_with('(');
            let color = if KEYWORDS.contains(&word) {
                col_kw
            } else if LITERALS.contains(&word) {
                col_lit
            } else if word == "rona" || word == "t" || word == "duration" || word == "progress" {
                col_api
            } else if BUILTINS.iter().any(|(n, _, _)| *n == word) || next_is_paren {
                col_fn
            } else {
                col_plain
            };
            push_seg(&mut job, word, color, false);
            continue;
        }

        // Operators & punctuation
        let ch = rest.chars().next().unwrap();
        let ch_len = ch.len_utf8();
        let color = if "+-*/%=!<>|&.,:;()[]{}".contains(ch) {
            col_op
        } else {
            col_plain
        };
        push_seg(&mut job, &text[i..i + ch_len], color, false);
        i += ch_len;
    }

    job
}

#[derive(Clone)]
struct CompletionItem {
    label: String,
    insert: String,
    kind: &'static str,
    desc: String,
}

fn current_prefix_bounds(text: &str, cursor_char_idx: usize) -> (usize, usize, String) {
    let char_indices: Vec<(usize, char)> = text.char_indices().collect();
    let clamped = cursor_char_idx.min(char_indices.len());
    let end_byte = if clamped == char_indices.len() {
        text.len()
    } else {
        char_indices[clamped].0
    };
    let mut start_char = clamped;
    while start_char > 0 {
        let ch = char_indices[start_char - 1].1;
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
            start_char -= 1;
        } else {
            break;
        }
    }
    let start_byte = if start_char == char_indices.len() {
        text.len()
    } else {
        char_indices[start_char].0
    };
    (start_byte, end_byte, text[start_byte..end_byte].to_string())
}

fn collect_completions(prefix: &str, input_keys: &[String]) -> Vec<CompletionItem> {
    if prefix.is_empty() {
        return Vec::new();
    }
    let low = prefix.to_ascii_lowercase();
    let mut out = Vec::new();

    if low.starts_with("rona.") || low == "rona" {
        for (_, sig, desc) in RONA_APIS {
            if sig.to_ascii_lowercase().starts_with(&low) {
                out.push(CompletionItem {
                    label: (*sig).to_string(),
                    insert: (*sig).to_string(),
                    kind: "api",
                    desc: (*desc).to_string(),
                });
            }
        }
        return out;
    }

    for key in input_keys {
        if key.to_ascii_lowercase().starts_with(&low) && key != prefix {
            out.push(CompletionItem {
                label: key.clone(),
                insert: key.clone(),
                kind: "input",
                desc: "Input dokumen".to_string(),
            });
        }
    }

    for &(ctx_var, desc) in &[
        ("t", "Waktu evaluasi (detik)"),
        ("duration", "Durasi dokumen (detik)"),
        ("progress", "Progres animasi (0.0..1.0)"),
        ("rona", "Namespace API Rona (rona.*)"),
    ] {
        if ctx_var.starts_with(&low) && ctx_var != prefix {
            out.push(CompletionItem {
                label: ctx_var.to_string(),
                insert: if ctx_var == "rona" {
                    "rona.".to_string()
                } else {
                    ctx_var.to_string()
                },
                kind: "ctx",
                desc: desc.to_string(),
            });
        }
    }

    for &(name, sig, desc) in BUILTINS {
        if name.starts_with(&low) {
            out.push(CompletionItem {
                label: sig.to_string(),
                insert: format!("{name}()"),
                kind: "fn",
                desc: desc.to_string(),
            });
        }
    }

    for &kw in KEYWORDS.iter().chain(LITERALS.iter()) {
        if kw.starts_with(&low) && kw != prefix {
            let insert = match kw {
                "var" => "var ".to_string(),
                "fn" => "fn nama() {\n    \n}".to_string(),
                "if" => "if () {\n    \n}".to_string(),
                "for" => "for (var item in ) {\n    \n}".to_string(),
                "while" => "while () {\n    \n}".to_string(),
                "return" => "return ".to_string(),
                _ => kw.to_string(),
            };
            out.push(CompletionItem {
                label: kw.to_string(),
                insert,
                kind: "kw",
                desc: "Kata kunci DSL".to_string(),
            });
        }
    }

    out.truncate(6);
    out
}

/// Menampilkan panel editor **Rona Mini DSL** (syntax highlighting, autocomplete, validasi live,
/// dan tombol `?` Dokumentasi) yang dipakai bersama di dock Skrip Reel maupun Forma.
///
/// Mengembalikan `Some(Option<String>)` bila isi skrip berubah dan perlu disimpan ke `root.script`.
pub fn show_script_panel(
    ui: &mut egui::Ui,
    id_salt: &str,
    current_script: Option<&str>,
    input_keys: &[String],
    docs_open: &mut bool,
) -> Option<Option<String>> {
    let buf_id = egui::Id::unique((id_salt, "dsl_script_buffer"));
    let src_hash_id = egui::Id::unique((id_salt, "dsl_script_src_hash"));
    let cur_str = current_script.unwrap_or("");

    let mut text: String = ui.ctx().data_mut(|d| {
        let prev_src = d.get_temp::<String>(src_hash_id);
        if prev_src.as_deref() != Some(cur_str) {
            d.insert_temp(src_hash_id, cur_str.to_string());
            d.insert_temp(buf_id, cur_str.to_string());
            cur_str.to_string()
        } else {
            d.get_temp::<String>(buf_id)
                .unwrap_or_else(|| cur_str.to_string())
        }
    });

    let mut changed_out: Option<Option<String>> = None;
    let avail_w = ui.available_width();

    // Bar toolbar atas: status validasi + tombol Contoh + tombol `?` Dokumentasi
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Rona Mini DSL")
                        .size(11.5)
                        .strong()
                        .color(theme::MUTED_FOREGROUND),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::HelpCircle,
                        *docs_open,
                        ButtonSize::Small,
                        "Dokumentasi Rona Mini DSL",
                    )
                    .clicked()
                    {
                        *docs_open = !*docs_open;
                    }
                    ui.add_space(4.0);
                    if subtle_button(ui, "Contoh") {
                        text = SAMPLE_SCRIPT.to_string();
                        changed_out = Some(Some(text.clone()));
                    }
                    if !text.trim().is_empty() {
                        ui.add_space(4.0);
                        if subtle_button(ui, "Hapus") {
                            text.clear();
                            changed_out = Some(None);
                        }
                    }
                });
            });

            ui.add_space(6.0);

            // Live syntax check badge
            let trimmed = text.trim();
            if trimmed.is_empty() {
                ui.label(
                    RichText::new("Variabel `var` di sini otomatis tersedia untuk binding & {{...}}")
                        .size(10.5)
                        .color(theme::SUBTLE_FOREGROUND),
                );
            } else {
                match rona_core::ScriptProgram::parse(trimmed) {
                    Ok(_) => {
                        ui.label(
                            RichText::new("Sintaks valid")
                                .size(11.0)
                                .strong()
                                .color(Color32::from_rgb(0x4A, 0xDE, 0x80)),
                        );
                    }
                    Err(err) => {
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(0x36, 0x1A, 0x1D))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(0x8E, 0x35, 0x3E)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width((avail_w - 40.0).max(120.0));
                                ui.label(
                                    RichText::new(err.to_string())
                                        .size(10.5)
                                        .color(Color32::from_rgb(0xFF, 0xB4, 0xBC)),
                                );
                            });
                    }
                }
            }
        });

    // Area editor kode dengan syntax highlighting
    let editor_h = (ui.available_height() - 126.0).clamp(180.0, 460.0);
    let mut layouter = |ui: &egui::Ui, string: &dyn egui::TextBuffer, wrap_width: f32| {
        let job = highlight_rona_dsl(string.as_str(), wrap_width);
        ui.fonts_mut(|f| f.layout_job(job))
    };

    let mut cursor_char_opt: Option<usize> = None;
    let mut tab_pressed = false;
    let editor_id = egui::Id::unique((id_salt, "dsl_code_textedit"));

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgb(0x14, 0x16, 0x1C))
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt((id_salt, "dsl_editor_scroll"))
                        .max_height(editor_h)
                        .show(ui, |ui| {
                            let out = egui::TextEdit::multiline(&mut text)
                                .id(editor_id)
                                .code_editor()
                                .font(FontId::monospace(12.0))
                                .desired_width(f32::INFINITY)
                                .desired_rows(12)
                                .lock_focus(true)
                                .frame(egui::Frame::NONE)
                                .layouter(&mut layouter)
                                .hint_text("var total = harga * qty\nvar label = \"Rp \" + format_num(total)")
                                .show(ui);

                            if out.response.changed() {
                                changed_out = Some(if text.trim().is_empty() {
                                    None
                                } else {
                                    Some(text.clone())
                                });
                            }
                            if out.response.has_focus() {
                                if let Some(range) = out.cursor_range {
                                    cursor_char_opt = Some(range.primary.index.into());
                                }
                                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
                                    tab_pressed = true;
                                }
                            }
                        });
                });
        });

    // Panel Autocomplete kontekstual di bawah editor
    if let Some(cursor_idx) = cursor_char_opt {
        let (start_b, end_b, prefix) = current_prefix_bounds(&text, cursor_idx);
        let items = collect_completions(&prefix, input_keys);
        if !items.is_empty() {
            let mut chosen: Option<String> = if tab_pressed {
                Some(items[0].insert.clone())
            } else {
                None
            };

            egui::Frame::NONE
                .inner_margin(Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Saran (klik atau tekan Tab)")
                                    .size(10.0)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                            ui.add_space(4.0);
                            for item in &items {
                                let row_resp = ui
                                    .horizontal(|ui| {
                                        let kind_col = match item.kind {
                                            "api" | "ctx" => Color32::from_rgb(0x56, 0xB6, 0xC2),
                                            "fn" => Color32::from_rgb(0x61, 0xAF, 0xEF),
                                            "input" => Color32::from_rgb(0x98, 0xC3, 0x79),
                                            _ => Color32::from_rgb(0xC6, 0x78, 0xDD),
                                        };
                                        let btn = egui::Button::new(
                                            RichText::new(format!("[{}] {}", item.kind, item.label))
                                                .monospace()
                                                .size(11.0)
                                                .color(kind_col),
                                        )
                                        .frame(false);
                                        if ui.add(btn).on_hover_text(&item.desc).clicked() {
                                            chosen = Some(item.insert.clone());
                                        }
                                    })
                                    .response;
                                let _ = row_resp;
                            }
                        });
                });

            if let Some(ins) = chosen {
                text.replace_range(start_b..end_b, &ins);
                let new_cursor_chars = text[..start_b + ins.len()].chars().count();
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(
                        new_cursor_chars,
                    ))));
                    state.store(ui.ctx(), editor_id);
                }
                changed_out = Some(Some(text.clone()));
            }
        }
    }

    // Simpan buffer terbaru
    ui.ctx().data_mut(|d| {
        d.insert_temp(buf_id, text.clone());
        if let Some(ref updated) = changed_out {
            d.insert_temp(
                src_hash_id,
                updated.clone().unwrap_or_default(),
            );
        }
    });

    // Modal Dokumentasi Rona Mini DSL saat tombol `?` diklik
    if *docs_open {
        let mut insert_sample = false;
        show_dsl_docs_modal(ui.ctx(), docs_open, &mut insert_sample);
        if insert_sample {
            let sample = SAMPLE_SCRIPT.to_string();
            ui.ctx().data_mut(|d| {
                d.insert_temp(buf_id, sample.clone());
                d.insert_temp(src_hash_id, sample.clone());
            });
            changed_out = Some(Some(sample));
        }
    }

    changed_out
}

fn show_dsl_docs_modal(ctx: &egui::Context, open: &mut bool, insert_sample: &mut bool) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return;
    }
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("rona_dsl_docs_backdrop"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(150));
            if resp.clicked() {
                *open = false;
            }
        });

    let modal_w = (screen.width() - 48.0).clamp(400.0, 560.0);
    let modal_max_h = (screen.height() - 80.0).clamp(340.0, 560.0);
    let scroll_h = (modal_max_h - 130.0).max(160.0);

    egui::Area::new(egui::Id::unique("rona_dsl_docs_card"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(12))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 2,
                    color: Color32::from_black_alpha(140),
                })
                .inner_margin(Margin::same(18))
                .show(ui, |ui| {
                    ui.set_min_width(modal_w);
                    ui.set_max_width(modal_w);
                    ui.set_max_height(modal_max_h);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);

                    // Header
                    ui.allocate_ui_with_layout(
                        Vec2::new(modal_w, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new("Dokumentasi Rona Mini DSL")
                                    .size(15.0)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, Icon::Close, false, ButtonSize::Small, "Tutup")
                                    .clicked()
                                {
                                    *open = false;
                                }
                            });
                        },
                    );
                    ui.add_space(10.0);

                    egui::ScrollArea::vertical()
                        .id_salt("rona_dsl_docs_scroll")
                        .max_height(scroll_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_min_width(modal_w - 6.0);
                            ui.set_max_width(modal_w - 6.0);
                            ui.spacing_mut().item_spacing.y = 8.0;

                            doc_heading(ui, "1. Sintaks & Tipe Data");
                            doc_body(
                                ui,
                                "Gunakan `var` (dinamis & mutable), `fn nama(a, b) { ... }`, blok `{}`, `if / else`, `for (var item in list)`, `for (var i in 0..5)`, dan `while`. Tipe data: number, string, boolean, null, list [], dan map {}. Operator aritmetika bersifat strict, kecuali `+` dengan string otomatis menggabung (\"Rp \" + 50000).",
                            );

                            doc_heading(ui, "2. Variabel Konteks & Template {{...}}");
                            doc_body(
                                ui,
                                "Variabel bawaan: `t` (detik), `duration`, `progress` (0..1), serta seluruh `inputs` dokumen. Semua `var` top-level otomatis bisa dipakai di `node.bindings` dan teks `{{...}}` (termasuk rich text seperti `[color=#22C55E]Tersedia[/color]`).",
                            );

                            doc_heading(ui, "3. API Rona (Read-Only)");
                            for (_, sig, desc) in RONA_APIS {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(*sig)
                                            .monospace()
                                            .size(11.5)
                                            .color(Color32::from_rgb(0x56, 0xB6, 0xC2)),
                                    );
                                    ui.label(
                                        RichText::new(format!("— {desc}"))
                                            .size(11.5)
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                });
                            }

                            doc_heading(ui, "4. Fungsi Bawaan Populer");
                            for (sig, desc) in [
                                ("format_num(n, dec?, sep?, dec_sep?)", "Format angka fleksibel (10.000,0 / 10,000.00 / 10,000,00)"),
                                ("clamp(v, lo, hi) / lerp(a, b, t)", "Pembatasan & interpolasi linear"),
                                ("ease_in(t) / ease_out(t) / ease_in_out(t)", "Kurva easing animasi (0..1)"),
                                ("sin(x), cos(x), abs(x), floor(x), round(x)", "Matematika dasar"),
                                ("len(x), push(list, v), join(list, sep), contains(col, v)", "Manipulasi teks & koleksi"),
                                ("upper(s), lower(s), title(s), trim(s), replace(s, a, b)", "Format teks"),
                                ("rgba(r, g, b, a) / mix_color(c1, c2, t)", "Helper warna hex"),
                                ("now() / format_date(v, fmt?, names?) / format_time(detik)", "Tanggal (default EN, opsional map kustom) & timer MM:SS"),
                            ] {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(sig)
                                            .monospace()
                                            .size(11.0)
                                            .color(Color32::from_rgb(0x61, 0xAF, 0xEF)),
                                    );
                                    ui.label(
                                        RichText::new(format!("— {desc}"))
                                            .size(11.0)
                                            .color(theme::MUTED_FOREGROUND),
                                    );
                                });
                            }
                        });

                    ui.add_space(12.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(modal_w, 38.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if secondary_button(ui, "Tutup", ButtonSize::Large).clicked() {
                                *open = false;
                            }
                            ui.add_space(10.0);
                            if secondary_button(ui, "Sisipkan Contoh", ButtonSize::Large).clicked() {
                                *insert_sample = true;
                                *open = false;
                            }
                        },
                    );
                });
        });
}

fn doc_heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(title)
            .size(12.5)
            .strong()
            .color(theme::FOREGROUND),
    );
}

fn doc_body(ui: &mut egui::Ui, body: &str) {
    ui.label(
        RichText::new(body)
            .size(11.5)
            .color(theme::MUTED_FOREGROUND),
    );
}
