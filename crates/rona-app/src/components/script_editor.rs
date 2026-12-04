use crate::components::button::{icon_button, secondary_button, subtle_button, ButtonSize};
use crate::components::icons::Icon;
use crate::theme;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Margin, Modifiers, Order, Pos2, RichText,
    Sense, Stroke, Vec2,
};
use serde_json::Value;
use std::collections::HashMap;

const KEYWORDS: &[&str] = &[
    "var", "fn", "return", "if", "else", "for", "in", "while", "break", "continue", "and", "or",
    "not",
];

const LITERALS: &[&str] = &["true", "false", "null"];

const BUILTINS: &[(&str, &str, &str)] = &[
    ("print", "print(a, ...)", "Cetak nilai ke konsol"),
    ("ease", "ease(t, \"ease_out_back\")", "Semua kurva EasingKind Rona"),
    ("bezier", "bezier(t, x1, y1, x2, y2)", "Kurva Cubic Bezier"),
    ("spring", "spring(t, stiffness?, damping?, mass?)", "Kurva fisika pegas"),
    ("steps", "steps(t, count, jump_start?)", "Kurva langkah diskrit"),
    ("format_num", "format_num(n, dec?, sep?, dec_sep?)", "Format angka fleksibel"),
    ("now", "now()", "Tanggal & jam lokal saat ini"),
    ("format_date", "format_date(val, fmt?, names?)", "Format tanggal (EN / map kustom)"),
    ("format_time", "format_time(detik)", "Format durasi detik ke MM:SS"),
    ("clamp", "clamp(v, lo, hi)", "Batasi nilai di antara lo..hi"),
    ("lerp", "lerp(a, b, t)", "Interpolasi linear"),
    ("remap", "remap(v, i0, i1, o0, o1)", "Petakan rentang nilai"),
    ("sin", "sin(x)", "Sinus"),
    ("cos", "cos(x)", "Kosinus"),
    ("tan", "tan(x)", "Tangen"),
    ("abs", "abs(x)", "Nilai mutlak"),
    ("sqrt", "sqrt(x)", "Akar kuadrat"),
    ("pow", "pow(a, b)", "Pangkat a^b"),
    ("floor", "floor(x)", "Bulatkan ke bawah"),
    ("ceil", "ceil(x)", "Bulatkan ke atas"),
    ("round", "round(x)", "Bulatkan terdekat"),
    ("min", "min(a, b)", "Nilai terkecil"),
    ("max", "max(a, b)", "Nilai terbesar"),
    ("ease_in", "ease_in(t)", "Easing masuk"),
    ("ease_out", "ease_out(t)", "Easing keluar"),
    ("ease_in_out", "ease_in_out(t)", "Easing masuk-keluar"),
    ("pi", "pi()", "Konstanta Pi"),
    ("len", "len(x)", "Panjang string, list, atau map"),
    ("upper", "upper(s)", "HURUF BESAR"),
    ("lower", "lower(s)", "huruf kecil"),
    ("title", "title(s)", "Title Case"),
    ("trim", "trim(s)", "Hapus spasi tepi"),
    ("replace", "replace(s, from, to)", "Ganti teks"),
    ("contains", "contains(col, item)", "Cek isi koleksi"),
    ("join", "join(list, sep)", "Gabungkan list jadi teks"),
    ("push", "push(list, item)", "Tambah elemen ke list"),
    ("keys", "keys(map)", "Daftar key map"),
    ("values", "values(map)", "Daftar value map"),
    ("str", "str(x)", "Konversi ke string"),
    ("num", "num(x)", "Konversi ke number"),
    ("bool", "bool(x)", "Konversi ke boolean"),
    ("type_of", "type_of(x)", "Nama tipe data"),
    ("rgba", "rgba(r, g, b, a)", "Warna hex RGBA"),
    ("mix_color", "mix_color(c1, c2, t)", "Campur dua warna hex"),
];

const RONA_APIS: &[(&str, &str, &str)] = &[
    ("rona.node", "rona.node(\"nama\")", "Baca skema penuh node"),
    ("rona.nodes", "rona.nodes()", "Daftar seluruh node aktif"),
    ("rona.set", "rona.set(\"nama\", { y: 100 })", "Patch properti node (schema-driven)"),
    ("rona.add", "rona.add(\"rect\", { x: 40, y: 40, width: 120, height: 80, fill: \"#3B82F6\" })", "Buat node prosedural"),
    ("rona.remove", "rona.remove(\"nama\")", "Hapus node saat evaluasi"),
    ("rona.inputs", "rona.inputs(\"key\")", "Ambil input proyek"),
    ("rona.media", "rona.media()", "Daftar media proyek"),
    ("rona.doc", "rona.doc()", "Info dokumen & kanvas"),
];

const SAMPLE_SCRIPT: &str = r#"// Layout relatif & desain prosedural Rona
var semua = rona.nodes()
print("Total node:", len(semua))

var judul = rona.inputs("title")
if (judul != null) {
    print("Title:", judul)
}

// Contoh posisi relatif antar node:
// var a = rona.node("node_a")
// if (a != null) {
//     rona.set("node_b", { y: a.y + a.height + 50 })
// }

var geser = ease(progress, "ease_out_back") * 120
var waktu = format_time(t)
"#;

#[derive(Clone, Default)]
struct RunConsoleState {
    ran: bool,
    error: Option<String>,
    logs: Vec<String>,
    vars_preview: Vec<(String, String)>,
    overrides_count: usize,
    added_count: usize,
}

fn highlight_rona_dsl(text: &str, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let font = FontId::monospace(12.0);
    let col_plain = Color32::from_rgb(0xE2, 0xE6, 0xEE);
    let col_kw = Color32::from_rgb(0xC6, 0x78, 0xDD);
    let col_lit = Color32::from_rgb(0xE5, 0xA8, 0x62);
    let col_str = Color32::from_rgb(0x98, 0xC3, 0x79);
    let col_comment = Color32::from_rgb(0x63, 0x6D, 0x83);
    let col_fn = Color32::from_rgb(0x61, 0xAF, 0xEF);
    let col_api = Color32::from_rgb(0x56, 0xB6, 0xC2);
    let col_op = Color32::from_rgb(0x9A, 0xA4, 0xB8);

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

        if rest.starts_with("//") {
            let end = rest.find('\n').map(|o| i + o).unwrap_or(bytes.len());
            push_seg(&mut job, &text[i..end], col_comment, true);
            i = end;
            continue;
        }

        if rest.starts_with("/*") {
            let end = rest[2..]
                .find("*/")
                .map(|o| i + 2 + o + 2)
                .unwrap_or(bytes.len());
            push_seg(&mut job, &text[i..end], col_comment, true);
            i = end;
            continue;
        }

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

        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                if bytes[i] == b'.' && i + 1 < bytes.len() && bytes[i + 1] == b'.' {
                    break;
                }
                i += 1;
            }
            push_seg(&mut job, &text[start..i], col_lit, false);
            continue;
        }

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

fn collect_node_names(node: &rona_core::Rona, out: &mut Vec<String>) {
    if !node.name.is_empty() && !out.contains(&node.name) {
        out.push(node.name.clone());
    }
    for c in &node.children {
        collect_node_names(c, out);
    }
}

fn collect_completions(
    text: &str,
    start_b: usize,
    prefix: &str,
    input_keys: &[String],
    node_names: &[String],
) -> Vec<CompletionItem> {
    let before = &text[..start_b];
    if before.ends_with("rona.node(\"")
        || before.ends_with("rona.set(\"")
        || before.ends_with("rona.remove(\"")
    {
        let low = prefix.to_ascii_lowercase();
        return node_names
            .iter()
            .filter(|n| low.is_empty() || n.to_ascii_lowercase().starts_with(&low))
            .take(8)
            .map(|n| CompletionItem {
                label: n.clone(),
                insert: n.clone(),
                kind: "N",
                desc: "Node".to_string(),
            })
            .collect();
    }
    if before.ends_with("rona.inputs(\"") || before.ends_with("rona.input(\"") {
        let low = prefix.to_ascii_lowercase();
        return input_keys
            .iter()
            .filter(|k| low.is_empty() || k.to_ascii_lowercase().starts_with(&low))
            .take(8)
            .map(|k| CompletionItem {
                label: k.clone(),
                insert: k.clone(),
                kind: "I",
                desc: "Input".to_string(),
            })
            .collect();
    }

    if prefix.is_empty() {
        return Vec::new();
    }
    let low = prefix.to_ascii_lowercase();
    let mut out = Vec::new();

    if low.starts_with("rona.") || low == "rona" {
        for (name, sig, desc) in RONA_APIS {
            if name.to_ascii_lowercase().starts_with(&low)
                || sig.to_ascii_lowercase().starts_with(&low)
            {
                out.push(CompletionItem {
                    label: (*name).to_string(),
                    insert: (*sig).to_string(),
                    kind: "A",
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
                kind: "I",
                desc: "Input".to_string(),
            });
        }
    }

    for &(ctx_var, desc) in &[
        ("t", "Waktu (detik)"),
        ("duration", "Durasi (detik)"),
        ("progress", "Progres (0..1)"),
        ("rona", "API Rona"),
    ] {
        if ctx_var.starts_with(&low) && ctx_var != prefix {
            out.push(CompletionItem {
                label: ctx_var.to_string(),
                insert: if ctx_var == "rona" {
                    "rona.".to_string()
                } else {
                    ctx_var.to_string()
                },
                kind: "V",
                desc: desc.to_string(),
            });
        }
    }

    for &(name, sig, desc) in BUILTINS {
        if name.starts_with(&low) {
            out.push(CompletionItem {
                label: sig.to_string(),
                insert: format!("{name}()"),
                kind: "F",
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
                kind: "K",
                desc: "Keyword".to_string(),
            });
        }
    }

    out.truncate(8);
    out
}

fn execute_script_preview(
    src: &str,
    eval_root: &rona_core::Rona,
    inputs: &HashMap<String, Value>,
    time: f64,
    duration: f64,
) -> RunConsoleState {
    let mut env = inputs.clone();
    let progress = if duration > 0.0 {
        (time / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    env.entry("t".to_string()).or_insert_with(|| Value::from(time));
    env.entry("duration".to_string())
        .or_insert_with(|| Value::from(duration));
    env.entry("progress".to_string())
        .or_insert_with(|| Value::from(progress));

    let host = rona_core::DocumentScriptHost::from_rona(eval_root, duration, &env, &[]);
    match rona_core::eval_script_with_host(src, &env, &host, rona_core::ScriptLimits::default()) {
        Ok(out) => {
            let mut vars_preview: Vec<(String, String)> = out
                .vars
                .iter()
                .filter(|(k, _)| {
                    !inputs.contains_key(*k)
                        && k.as_str() != "t"
                        && k.as_str() != "duration"
                        && k.as_str() != "progress"
                })
                .map(|(k, v)| (k.clone(), rona_core::ScriptValue::from_json(v).to_display_string()))
                .collect();
            vars_preview.sort_by(|a, b| a.0.cmp(&b.0));
            RunConsoleState {
                ran: true,
                error: None,
                logs: out.logs,
                vars_preview,
                overrides_count: out.node_overrides.len(),
                added_count: out.added_nodes.len(),
            }
        }
        Err(err) => RunConsoleState {
            ran: true,
            error: Some(err.to_string()),
            logs: Vec::new(),
            vars_preview: Vec::new(),
            overrides_count: 0,
            added_count: 0,
        },
    }
}

/// Editor **Rona Mini DSL** bergaya code editor (VS Code / Zed):
/// - Gutter nomor baris rata kanan + syntax highlighting
/// - Floating autocomplete bersudut lancip dengan navigasi Up/Down/Enter/Tab/Esc yang berfungsi penuh
/// - Editor & konsol tersambung tanpa radius dengan handle drag untuk mengubah tinggi konsol
/// - Tombol **Jalankan** + konsol output `print()` & tombol `?` Dokumentasi
#[allow(clippy::too_many_arguments)]
pub fn show_script_panel(
    ui: &mut egui::Ui,
    id_salt: &str,
    current_script: Option<&str>,
    eval_root: &rona_core::Rona,
    live_inputs: &HashMap<String, Value>,
    input_keys: &[String],
    time: f64,
    duration: f64,
    docs_open: &mut bool,
) -> Option<Option<String>> {
    let buf_id = egui::Id::unique((id_salt, "dsl_script_buffer"));
    let src_hash_id = egui::Id::unique((id_salt, "dsl_script_src_hash"));
    let console_id = egui::Id::unique((id_salt, "dsl_console_state"));
    let console_h_id = egui::Id::unique((id_salt, "dsl_console_height"));
    let ac_sel_id = egui::Id::unique((id_salt, "dsl_ac_selected"));
    let ac_open_id = egui::Id::unique((id_salt, "dsl_ac_was_open"));
    let ac_len_id = egui::Id::unique((id_salt, "dsl_ac_prev_len"));
    let ac_dismiss_id = egui::Id::unique((id_salt, "dsl_ac_dismissed"));
    let editor_id = egui::Id::unique((id_salt, "dsl_code_textedit"));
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

    let mut console_state: RunConsoleState = ui
        .ctx()
        .data(|d| d.get_temp::<RunConsoleState>(console_id))
        .unwrap_or_default();
    let mut console_h: f32 = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(console_h_id))
        .unwrap_or(120.0);
    let mut ac_selected: usize = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(ac_sel_id))
        .unwrap_or(0);
    let ac_was_open: bool = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(ac_open_id))
        .unwrap_or(false);
    let ac_prev_len: usize = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(ac_len_id))
        .unwrap_or(0);
    let mut ac_dismissed: bool = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(ac_dismiss_id))
        .unwrap_or(false);

    let mut changed_out: Option<Option<String>> = None;
    let parse_res = if text.trim().is_empty() {
        Ok(())
    } else {
        rona_core::ScriptProgram::parse(text.trim()).map(|_| ())
    };

    ui.spacing_mut().item_spacing = Vec2::ZERO;

    // 1. Top Toolbar (flush, tanpa radius)
    egui::Frame::NONE
        .fill(Color32::from_rgb(0x16, 0x19, 0x22))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let dot_col = if text.trim().is_empty() {
                    theme::SUBTLE_FOREGROUND
                } else if parse_res.is_ok() {
                    Color32::from_rgb(0x4A, 0xDE, 0x80)
                } else {
                    Color32::from_rgb(0xF8, 0x71, 0x71)
                };
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 3.5, dot_col);
                ui.label(
                    RichText::new("script.rona")
                        .monospace()
                        .size(11.5)
                        .color(theme::FOREGROUND),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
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
                    if subtle_button(ui, "Contoh") {
                        text = SAMPLE_SCRIPT.to_string();
                        changed_out = Some(Some(text.clone()));
                        console_state =
                            execute_script_preview(&text, eval_root, live_inputs, time, duration);
                    }
                    let run_btn = egui::Button::image_and_text(
                        Icon::Play.image(11.0, Color32::from_rgb(0x0E, 0x1A, 0x12)),
                        RichText::new("Jalankan")
                            .size(11.0)
                            .strong()
                            .color(Color32::from_rgb(0x0E, 0x1A, 0x12)),
                    )
                    .fill(Color32::from_rgb(0x4A, 0xDE, 0x80))
                    .corner_radius(CornerRadius::same(4))
                    .min_size(Vec2::new(0.0, 22.0));
                    if ui.add(run_btn).clicked() {
                        console_state =
                            execute_script_preview(&text, eval_root, live_inputs, time, duration);
                        changed_out = Some(if text.trim().is_empty() {
                            None
                        } else {
                            Some(text.clone())
                        });
                    }
                });
            });
        });

    // 1px hairline under toolbar
    let (tb_line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(tb_line, 0.0, theme::BORDER);

    // Hitung tinggi editor & konsol yang tersambung rapat
    let total_avail_h = ui.available_height().max(180.0);
    let splitter_h = 5.0;
    let max_console_h = (total_avail_h - 100.0).max(56.0);
    console_h = console_h.clamp(48.0, max_console_h);
    let editor_h = (total_avail_h - console_h - splitter_h).max(80.0);

    // Konsumsi tombol autocomplete (Up, Down, Enter, Tab, Esc) SEBELUM TextEdit memakannya!
    let mut key_accept = false;
    let has_focus_prev = ui.ctx().memory(|m| m.has_focus(editor_id));
    if has_focus_prev && ac_was_open && ac_prev_len > 0 && !ac_dismissed {
        ui.ctx().input_mut(|i| {
            if i.consume_key(Modifiers::NONE, egui::Key::ArrowDown) {
                ac_selected = (ac_selected + 1) % ac_prev_len;
            }
            if i.consume_key(Modifiers::NONE, egui::Key::ArrowUp) {
                ac_selected = (ac_selected + ac_prev_len - 1) % ac_prev_len;
            }
            if i.consume_key(Modifiers::NONE, egui::Key::Enter)
                || i.consume_key(Modifiers::NONE, egui::Key::Tab)
            {
                key_accept = true;
            }
            if i.consume_key(Modifiers::NONE, egui::Key::Escape) {
                ac_dismissed = true;
            }
        });
    }

    // 2. Area Editor Kode (flush, 0 radius, gutter nomor baris rata kanan)
    let mut layouter = |ui: &egui::Ui, string: &dyn egui::TextBuffer, wrap_width: f32| {
        let job = highlight_rona_dsl(string.as_str(), wrap_width);
        ui.fonts_mut(|f| f.layout_job(job))
    };

    let mut cursor_char_opt: Option<usize> = None;
    let mut popup_anchor: Option<Pos2> = None;
    let panel_w = ui.available_width();

    egui::Frame::NONE
        .fill(Color32::from_rgb(0x0F, 0x11, 0x17))
        .corner_radius(CornerRadius::ZERO)
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(panel_w, editor_h));
            ui.set_max_height(editor_h);
            egui::ScrollArea::vertical()
                .id_salt((id_salt, "dsl_editor_scroll"))
                .max_height(editor_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let gutter_w = 34.0;
                        let line_count =
                            (text.lines().count().max(1) + usize::from(text.ends_with('\n')))
                                .max(16);
                        let line_h = ui.fonts_mut(|f| f.row_height(&FontId::monospace(12.0)));
                        let gutter_h = (line_count as f32 * line_h + 12.0).max(editor_h);

                        // Gutter nomor baris rata kanan
                        let (gutter_rect, _) =
                            ui.allocate_exact_size(Vec2::new(gutter_w, gutter_h), Sense::hover());
                        let gp = ui.painter_at(gutter_rect);
                        gp.rect_filled(gutter_rect, 0.0, Color32::from_rgb(0x0C, 0x0E, 0x14));
                        gp.line_segment(
                            [
                                Pos2::new(gutter_rect.max.x - 0.5, gutter_rect.min.y),
                                Pos2::new(gutter_rect.max.x - 0.5, gutter_rect.max.y),
                            ],
                            Stroke::new(1.0, Color32::from_rgb(0x1E, 0x22, 0x2E)),
                        );
                        let font = FontId::monospace(12.0);
                        let num_col = Color32::from_rgb(0x4B, 0x52, 0x63);
                        for idx in 0..line_count {
                            let y = gutter_rect.min.y + 6.0 + idx as f32 * line_h;
                            gp.text(
                                Pos2::new(gutter_rect.max.x - 8.0, y),
                                Align2::RIGHT_TOP,
                                (idx + 1).to_string(),
                                font.clone(),
                                num_col,
                            );
                        }

                        // Area TextEdit sejajar dengan nomor baris
                        egui::Frame::NONE
                            .inner_margin(Margin {
                                left: 8,
                                right: 8,
                                top: 6,
                                bottom: 6,
                            })
                            .show(ui, |ui| {
                                let out = egui::TextEdit::multiline(&mut text)
                                    .id(editor_id)
                                    .code_editor()
                                    .font(FontId::monospace(12.0))
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(16)
                                    .lock_focus(true)
                                    .frame(egui::Frame::NONE)
                                    .layouter(&mut layouter)
                                    .hint_text("var a = rona.node(\"node_a\")\nrona.set(\"node_b\", { y: 50 + a.height })")
                                    .show(ui);

                                if out.response.changed() {
                                    ac_dismissed = false;
                                    ac_selected = 0;
                                    changed_out = Some(if text.trim().is_empty() {
                                        None
                                    } else {
                                        Some(text.clone())
                                    });
                                }
                                if out.response.has_focus() {
                                    if let Some(range) = out.cursor_range {
                                        let idx: usize = range.primary.index.into();
                                        cursor_char_opt = Some(idx);
                                        let pos_in_galley = out.galley.pos_from_cursor(range.primary);
                                        popup_anchor = Some(
                                            out.galley_pos
                                                + Vec2::new(pos_in_galley.min.x, pos_in_galley.max.y + 2.0),
                                        );
                                    }
                                }
                            });
                    });
                });
        });

    // 3. Draggable Horizontal Splitter (geser konsol naik/turun)
    let (split_rect, split_resp) =
        ui.allocate_exact_size(Vec2::new(panel_w, splitter_h), Sense::drag());
    if split_resp.hovered() || split_resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if split_resp.dragged() {
        console_h = (console_h - split_resp.drag_delta().y).clamp(48.0, max_console_h);
    }
    let split_bg = if split_resp.dragged() || split_resp.hovered() {
        theme::PRIMARY
    } else {
        theme::BORDER
    };
    ui.painter().rect_filled(split_rect, 0.0, Color32::from_rgb(0x13, 0x16, 0x1F));
    ui.painter().line_segment(
        [
            Pos2::new(split_rect.min.x, split_rect.center().y),
            Pos2::new(split_rect.max.x, split_rect.center().y),
        ],
        Stroke::new(if split_resp.hovered() || split_resp.dragged() { 2.0 } else { 1.0 }, split_bg),
    );

    // 4. Console Drawer (tersambung langsung, 0 radius)
    egui::Frame::NONE
        .fill(Color32::from_rgb(0x0B, 0x0D, 0x12))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(panel_w - 20.0, (console_h - 12.0).max(32.0)));
            ui.set_max_height((console_h - 12.0).max(32.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new("KONSOL")
                        .size(10.0)
                        .strong()
                        .color(theme::SUBTLE_FOREGROUND),
                );
                if console_state.overrides_count > 0 || console_state.added_count > 0 {
                    ui.label(
                        RichText::new(format!(
                            "· {} ubah · {} baru",
                            console_state.overrides_count, console_state.added_count
                        ))
                        .size(10.0)
                        .color(Color32::from_rgb(0x56, 0xB6, 0xC2)),
                    );
                }
                if console_state.ran {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if subtle_button(ui, "Bersihkan") {
                            console_state = RunConsoleState::default();
                        }
                    });
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt((id_salt, "dsl_console_scroll"))
                .max_height((console_h - 36.0).max(24.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if let Err(ref err) = parse_res {
                        ui.label(
                            RichText::new(format!("✖ {err}"))
                                .monospace()
                                .size(11.0)
                                .color(Color32::from_rgb(0xF8, 0x71, 0x71)),
                        );
                    } else if let Some(ref err) = console_state.error {
                        ui.label(
                            RichText::new(format!("✖ {err}"))
                                .monospace()
                                .size(11.0)
                                .color(Color32::from_rgb(0xF8, 0x71, 0x71)),
                        );
                    } else if console_state.ran {
                        if console_state.logs.is_empty() && console_state.vars_preview.is_empty() {
                            ui.label(
                                RichText::new("✓ OK")
                                    .monospace()
                                    .size(11.0)
                                    .color(Color32::from_rgb(0x4A, 0xDE, 0x80)),
                            );
                        }
                        for line in &console_state.logs {
                            ui.label(
                                RichText::new(format!("> {line}"))
                                    .monospace()
                                    .size(11.0)
                                    .color(Color32::from_rgb(0xE2, 0xE6, 0xEE)),
                            );
                        }
                        if !console_state.vars_preview.is_empty() {
                            let summary = console_state
                                .vars_preview
                                .iter()
                                .take(6)
                                .map(|(k, v)| format!("{k}={v}"))
                                .collect::<Vec<_>>()
                                .join("  ");
                            ui.label(
                                RichText::new(summary)
                                    .monospace()
                                    .size(10.5)
                                    .color(Color32::from_rgb(0x7C, 0x86, 0x9B)),
                            );
                        }
                    }
                });
        });

    // 5. Floating Autocomplete Popup (sudut lancip, simpel ala VS Code/Zed, tanpa teks petunjuk)
    let mut ac_is_open_now = false;
    let mut ac_len_now = 0usize;
    if let (Some(cursor_idx), Some(anchor)) = (cursor_char_opt, popup_anchor) {
        if !ac_dismissed {
            let mut node_names = Vec::new();
            collect_node_names(eval_root, &mut node_names);
            let (start_b, end_b, prefix) = current_prefix_bounds(&text, cursor_idx);
            let items = collect_completions(&text, start_b, &prefix, input_keys, &node_names);
            if !items.is_empty() {
                ac_is_open_now = true;
                ac_len_now = items.len();
                ac_selected = ac_selected.min(items.len() - 1);

                let mut chosen: Option<String> = if key_accept {
                    Some(items[ac_selected].insert.clone())
                } else {
                    None
                };

                let screen = ui.ctx().content_rect();
                let popup_w = 248.0_f32;
                let row_h = 20.0_f32;
                let popup_h = items.len() as f32 * row_h + 2.0;
                let px = anchor
                    .x
                    .clamp(screen.min.x + 4.0, (screen.max.x - popup_w - 4.0).max(screen.min.x + 4.0));
                let py = if anchor.y + popup_h > screen.max.y - 4.0 {
                    (anchor.y - popup_h - 18.0).max(screen.min.y + 4.0)
                } else {
                    anchor.y
                };

                egui::Area::new(egui::Id::unique((id_salt, "dsl_ac_popup")))
                    .order(Order::Foreground)
                    .fixed_pos(Pos2::new(px, py))
                    .show(ui.ctx(), |ui| {
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(0x18, 0x1B, 0x23))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(0x2F, 0x35, 0x45)))
                            .corner_radius(CornerRadius::ZERO)
                            .inner_margin(Margin::same(1))
                            .show(ui, |ui| {
                                ui.set_min_width(popup_w);
                                ui.set_max_width(popup_w);
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                for (idx, item) in items.iter().enumerate() {
                                    let is_sel = idx == ac_selected;
                                    let (row_rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(popup_w, row_h),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ac_selected = idx;
                                    }
                                    if is_sel {
                                        ui.painter().rect_filled(
                                            row_rect,
                                            0.0,
                                            Color32::from_rgb(0x26, 0x35, 0x52),
                                        );
                                    }
                                    let kind_col = match item.kind {
                                        "A" | "V" => Color32::from_rgb(0x56, 0xB6, 0xC2),
                                        "F" => Color32::from_rgb(0x61, 0xAF, 0xEF),
                                        "I" | "N" => Color32::from_rgb(0x98, 0xC3, 0x79),
                                        _ => Color32::from_rgb(0xC6, 0x78, 0xDD),
                                    };
                                    ui.painter().text(
                                        Pos2::new(row_rect.min.x + 7.0, row_rect.center().y),
                                        Align2::LEFT_CENTER,
                                        item.kind,
                                        FontId::monospace(10.0),
                                        kind_col,
                                    );
                                    ui.painter().text(
                                        Pos2::new(row_rect.min.x + 22.0, row_rect.center().y),
                                        Align2::LEFT_CENTER,
                                        &item.label,
                                        FontId::monospace(11.0),
                                        Color32::from_rgb(0xE8, 0xEC, 0xF4),
                                    );
                                    if resp.on_hover_text(&item.desc).clicked() {
                                        chosen = Some(item.insert.clone());
                                    }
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
                    ui.ctx().memory_mut(|m| m.request_focus(editor_id));
                    ac_is_open_now = false;
                    ac_len_now = 0;
                    ac_selected = 0;
                    changed_out = Some(Some(text.clone()));
                }
            }
        }
    }

    // Simpan state terbaru
    ui.ctx().data_mut(|d| {
        d.insert_temp(buf_id, text.clone());
        d.insert_temp(console_id, console_state);
        d.insert_temp(console_h_id, console_h);
        d.insert_temp(ac_sel_id, ac_selected);
        d.insert_temp(ac_open_id, ac_is_open_now);
        d.insert_temp(ac_len_id, ac_len_now);
        d.insert_temp(ac_dismiss_id, ac_dismissed);
        if let Some(ref updated) = changed_out {
            d.insert_temp(src_hash_id, updated.clone().unwrap_or_default());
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

    let modal_w = (screen.width() - 48.0).clamp(400.0, 580.0);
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

                            doc_heading(ui, "1. Sintaks & Desain Prosedural");
                            doc_body(
                                ui,
                                "Gunakan `var`, `fn`, blok `{}`, `if / else`, `for (var n in rona.nodes())`, dan `print(...)`. Semua properti skema `rona-core` (style, filters, drop_shadows, anim, body, layout) bisa dibaca lewat `rona.node()` dan diubah via `rona.set()`.",
                            );

                            doc_heading(ui, "2. API Proyek (rona.*)");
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

                            doc_heading(ui, "3. Easing & Fungsi Bawaan");
                            for (sig, desc) in [
                                ("ease(t, \"ease_out_back\") / ease(t, { cubic_bezier: [...] })", "Seluruh varian EasingKind Rona"),
                                ("bezier(t, x1, y1, x2, y2) / spring(t, ...) / steps(t, n)", "Kurva animasi bebas"),
                                ("print(a, b, ...)", "Cetak nilai ke konsol"),
                                ("format_num(n, dec?, sep?, dec_sep?)", "Format angka (10.000,0 / 10,000.00)"),
                                ("now() / format_date(v, fmt?, names?) / format_time(s)", "Tanggal (default EN + map kustom) & timer MM:SS"),
                                ("rgba(r, g, b, a) / mix_color(c1, c2, t)", "Helper warna hex"),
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
