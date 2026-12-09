use crate::components::button::{icon_button, secondary_button, ButtonSize};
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
    ("pi", "pi", "Konstanta matematika Pi (3.14159...)"),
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
    ("bold", "bold(s)", "Format teks tebal (bold)"),
    ("italic", "italic(s)", "Format teks miring (italic)"),
    ("underline", "underline(s)", "Format garis bawah"),
    ("strike", "strike(s)", "Format coret (strikethrough)"),
    ("highlight", "highlight(s)", "Format sorotan teks"),
    ("text_color", "text_color(s, hex)", "Format warna teks rich-text (hex)"),
    ("span", "span(s, { bold, italic, color })", "Format teks multi-gaya"),
];

const SAMPLE_SCRIPT: &str = r#"// fn init() berjalan sekali saat dokumen dibuka:
// permanen mengubah data dokumen & mendaftarkan skema input.
fn init() {
    rona.input("title").define({
        label: "Judul Utama",
        type: "text",
        default: "Halo Rona",
        group: "Konten"
    })
}

// fn render() berjalan otomatis setiap evaluasi / frame secara dinamis.
fn render() {
    var semua = rona.node()
    print("Total node:", len(semua))

    var judul = rona.input("title").value
    if (judul != null) {
        print("Title:", judul)
    }

    // Contoh posisi relatif antar node:
    // var a = rona.node("node_a")
    // if (a != null) {
    //     rona.set("node_b", { placement: { y: a.placement.y + 50 } })
    // }

    var geser = ease(progress, "ease_out_back") * 120
    var waktu = format_time(t)
}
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

/// Syntax highlighter JSON/nilai untuk output `print()` di Konsol Skrip.
fn highlight_console_output(text: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = egui::FontId::monospace(11.0);
    let col_key = Color32::from_rgb(0x61, 0xAF, 0xEF);
    let col_str = Color32::from_rgb(0x98, 0xC3, 0x79);
    let col_num = Color32::from_rgb(0xD1, 0x9A, 0x66);
    let col_kw = Color32::from_rgb(0xC6, 0x78, 0xDD);
    let col_punct = Color32::from_rgb(0x8B, 0x94, 0x9E);
    let col_plain = Color32::from_rgb(0xE2, 0xE6, 0xEE);

    let push = |job: &mut LayoutJob, slice: &str, col: Color32| {
        if !slice.is_empty() {
            job.append(
                slice,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: col,
                    ..Default::default()
                },
            );
        }
    };

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        let b = bytes[i];
        if b == b'"' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            let mut look = i;
            while look < len && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let col = if look < len && bytes[look] == b':' {
                col_key
            } else {
                col_str
            };
            push(&mut job, &text[start..i], col);
        } else if b.is_ascii_digit()
            || (b == b'-' && i + 1 < len && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_digit()
                    || bytes[i] == b'.'
                    || bytes[i] == b'e'
                    || bytes[i] == b'E'
                    || bytes[i] == b'+'
                    || bytes[i] == b'-')
            {
                i += 1;
            }
            push(&mut job, &text[start..i], col_num);
        } else if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &text[start..i];
            let col = if matches!(word, "true" | "false" | "null") {
                col_kw
            } else {
                col_plain
            };
            push(&mut job, word, col);
        } else if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
            push(&mut job, &text[i..i + 1], col_punct);
            i += 1;
        } else {
            let start = i;
            let ch_len = text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            i += ch_len;
            push(&mut job, &text[start..i], col_plain);
        }
    }
    job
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


/// Memindai deklarasi `var <nama>` dan `fn <nama>(...)` lokal di skrip aktif untuk autocomplete.
fn collect_local_symbols(text: &str) -> Vec<(String, &'static str, String)> {
    let mut out: Vec<(String, &'static str, String)> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("var ") {
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() && !out.iter().any(|(n, _, _)| n == &name) {
                out.push((name.clone(), "V", name));
            }
        } else if let Some(rest) = t.strip_prefix("fn ") {
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() && !out.iter().any(|(n, _, _)| n == &name) {
                out.push((name.clone(), "F", format!("{name}()")));
            }
        }
    }
    out
}

fn collect_node_names(node: &rona_core::Rona, out: &mut Vec<String>) {
    if !node.name.is_empty() && !out.contains(&node.name) {
        out.push(node.name.clone());
    }
    for c in &node.children {
        collect_node_names(c, out);
    }
}


/// Mendeteksi apakah kursor sedang berada di posisi key dalam objek literal `{ ... }`
/// milik `rona.set(...)` atau `rona.add(...)`, lalu mengembalikan path skema aktif
/// (`""`, `"style"`, `"placement"`, `"body"`, `"timing"`, `"anim"`).
fn detect_object_literal_path(before: &str) -> Option<String> {
    let trimmed = before.trim_end();
    // Hanya aktif jika berada tepat setelah `{` atau `,` (posisi key, bukan setelah `:`)
    if !(trimmed.ends_with('{') || trimmed.ends_with(',')) {
        return None;
    }
    let bytes = before.as_bytes();
    let mut stack: Vec<String> = Vec::new();
    let mut in_str: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_str = Some(b);
            i += 1;
            continue;
        }
        if b == b'{' {
            // Cek apakah sebelum `{` ada `key:` (nested map) atau argumen langsung dari `rona.set(` / `rona.add(`
            let pre = before[..i].trim_end();
            if let Some(before_colon) = pre.strip_suffix(':') {
                if !stack.is_empty() && !stack.iter().any(|s| s == "__block__") {
                    let key_part = before_colon.trim_end();
                    let k_start = key_part
                        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .map(|p| p + 1)
                        .unwrap_or(0);
                    let key_name = &key_part[k_start..];
                    stack.push(key_name.to_string());
                } else {
                    stack.push("__block__".to_string());
                }
            } else if pre.ends_with(',') || pre.ends_with('(') {
                // Temukan `(` pembuka terdekat untuk argumen ini tanpa melewati `;` atau `}`
                let mut depth = 0i32;
                let mut is_rona_call = false;
                let pre_bytes = pre.as_bytes();
                let mut j = pre_bytes.len();
                while j > 0 {
                    j -= 1;
                    let c = pre_bytes[j];
                    if c == b')' {
                        depth += 1;
                    } else if c == b'(' {
                        if depth == 0 {
                            let callee = pre[..j].trim_end();
                            is_rona_call =
                                callee.ends_with("rona.set") || callee.ends_with("rona.add");
                            break;
                        }
                        depth -= 1;
                    } else if depth == 0 && (c == b';' || c == b'}') {
                        break;
                    }
                }
                if is_rona_call {
                    stack.push(String::new());
                } else {
                    stack.push("__block__".to_string());
                }
            } else {
                stack.push("__block__".to_string());
            }
        } else if b == b'}' {
            stack.pop();
        }
        i += 1;
    }
    if stack.is_empty() || stack.iter().any(|s| s == "__block__") {
        return None;
    }
    let path_parts: Vec<&str> = stack
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    Some(path_parts.join("."))
}

/// Ekstrak seluruh key yang dideklarasikan lewat `rona.input("key", ...)` atau `rona.input('key', ...)`
/// langsung dari teks skrip saat ini agar langsung muncul di autocomplete `fn main()`.
fn collect_script_input_keys(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let bytes = text.as_bytes();
    let needle = b"rona.input";
    let mut i = 0usize;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            if j < bytes.len() && bytes[j] == b's' {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'(' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    let start = j;
                    while j < bytes.len() && bytes[j] != quote && bytes[j] != b'\n' {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == quote && j > start {
                        let key = &text[start..j];
                        if !key.trim().is_empty() && !keys.iter().any(|k| k == key) {
                            keys.push(key.to_string());
                        }
                    }
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
    keys
}

/// Cek apakah kursor berada di dalam string argumen pertama `rona.input("...|` atau `rona.input('...|`.
fn is_inside_rona_input_key_arg(before: &str) -> bool {
    let trim = before.trim_end_matches(|c: char| c != '"' && c != '\'');
    if !(before.ends_with('"') || before.ends_with('\'')) {
        return false;
    }
    let without_quote = &trim[..trim.len().saturating_sub(1)];
    let before_paren = without_quote.trim_end();
    if let Some(rest) = before_paren.strip_suffix('(') {
        let fn_name = rest.trim_end();
        return fn_name.ends_with("rona.input") || fn_name.ends_with("rona.inputs");
    }
    false
}

/// Cek apakah kursor berada tepat setelah `rona.input("key").` (untuk menyarankan `.value`, `.define({...})`, dll.).
fn is_after_rona_input_dot(before: &str) -> bool {
    let Some(before_dot) = before.strip_suffix('.') else {
        return false;
    };
    let trimmed = before_dot.trim_end();
    if !trimmed.ends_with(')') {
        return false;
    }
    let Some(pos) = trimmed.rfind("rona.input(") else {
        return false;
    };
    let inside = &trimmed[pos + "rona.input(".len()..trimmed.len() - 1];
    !inside.contains(')') && !inside.trim().is_empty()
}

/// Cek apakah kursor berada di dalam objek spesifikasi `rona.input("key").define({ ... })`
/// atau `rona.input("key", { ... })` dan kembalikan potongan isi objek sebelum kursor.
fn detect_rona_input_spec_body(before: &str) -> Option<&str> {
    let tail = if let Some(def_pos) = before.rfind(".define(") {
        let before_def = &before[..def_pos];
        if before_def.contains("rona.input(") {
            &before[def_pos + ".define(".len()..]
        } else {
            return None;
        }
    } else if let Some(pos) = before.rfind("rona.input(") {
        &before[pos + "rona.input(".len()..]
    } else {
        return None;
    };

    let mut paren_depth: i32 = 1;
    let mut brace_depth: i32 = 0;
    let mut brace_start: Option<usize> = None;
    let mut in_quote: Option<u8> = None;
    let bytes = tail.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
        } else if b == b'(' {
            paren_depth += 1;
        } else if b == b')' {
            paren_depth -= 1;
            if paren_depth <= 0 {
                return None;
            }
        } else if b == b'{' && paren_depth == 1 {
            brace_depth += 1;
            if brace_depth == 1 && brace_start.is_none() {
                brace_start = Some(i + 1);
            }
        } else if b == b'}' && paren_depth == 1 {
            brace_depth -= 1;
        }
        i += 1;
    }
    if paren_depth == 1 && brace_depth == 1 && in_quote.is_none() {
        brace_start.map(|s| &tail[s..])
    } else {
        None
    }
}

fn is_inside_input_type_string(before: &str) -> bool {
    let Some(quote) = before.as_bytes().last().copied() else {
        return false;
    };
    if quote != b'"' && quote != b'\'' {
        return false;
    }
    let before_q = before[..before.len() - 1].trim_end();
    let Some(before_colon) = before_q.strip_suffix(':') else {
        return false;
    };
    let key = before_colon.trim_end();
    key.ends_with("type") || key.ends_with("kind")
}

fn collect_completions(
    text: &str,
    start_b: usize,
    prefix: &str,
    input_keys: &[String],
    node_names: &[String],
) -> Vec<CompletionItem> {
    let before = &text[..start_b];
    // Jangan memicu autocomplete saat kursor tepat di depan kata yang sudah ada (mis. indentasi `    |contoh`)
    if prefix.is_empty() {
        if let Some(next_ch) = text[start_b..].chars().next() {
            if next_ch.is_ascii_alphanumeric() || next_ch == '_' {
                return Vec::new();
            }
        }
    }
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
    if is_inside_rona_input_key_arg(before) {
        let low = prefix.to_ascii_lowercase();
        let mut merged_keys: Vec<String> = input_keys.to_vec();
        for k in collect_script_input_keys(text) {
            if !merged_keys.iter().any(|existing| existing == &k) {
                merged_keys.push(k);
            }
        }
        return merged_keys
            .into_iter()
            .filter(|k| low.is_empty() || k.to_ascii_lowercase().starts_with(&low))
            .take(10)
            .map(|k| CompletionItem {
                label: k.clone(),
                insert: k,
                kind: "I",
                desc: "Input dokumen / fn init()".to_string(),
            })
            .collect();
    }

    // Autocomplete properti & method pada Input Handle: `rona.input("key").`
    if is_after_rona_input_dot(before) {
        let low = prefix.to_ascii_lowercase();
        return [
            (
                "value",
                "value",
                "P",
                "Baca nilai aktif input saat ini (atau default jika belum diubah).",
            ),
            (
                "define({ ... })",
                "define({\n    label: \"$0\",\n    type: \"text\",\n    default: \"\"\n})",
                "F",
                "Deklarasikan skema input (label, type, default, group) di dalam fn init().",
            ),
            ("default", "default", "P", "Nilai default input yang didefinisikan."),
            ("label", "label", "P", "Label tampilan input di panel Data."),
            ("type", "type", "P", "Tipe input (text, number, color, boolean, select, ...)."),
        ]
        .iter()
        .filter(|(lbl, _, _, _)| low.is_empty() || lbl.to_ascii_lowercase().starts_with(&low))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect();
    }

    // Autocomplete tipe node untuk `rona.add("...")`
    if before.ends_with("rona.add(\"") || before.ends_with("rona.create_node(\"") {
        let low = prefix.to_ascii_lowercase();
        return [
            ("rect", "Persegi / Rectangle"),
            ("circle", "Lingkaran / Circle"),
            ("ellipse", "Elips / Ellipse"),
            ("text", "Teks / TextDoc"),
            ("image", "Gambar / Image"),
            ("path", "Path Vektor SVG"),
            ("polygon", "Poligon / Bintang"),
            ("group", "Grup / Container"),
            ("video", "Video Klip"),
            ("audio", "Audio Klip"),
            ("shader_effect", "Efek Shader WGSL"),
            ("adjustment", "Adjustment Layer"),
            ("component_ref", "Elemen"),
        ]
        .iter()
        .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
        .take(10)
        .map(|(k, desc)| CompletionItem {
            label: (*k).to_string(),
            insert: (*k).to_string(),
            kind: "T",
            desc: (*desc).to_string(),
        })
        .collect();
    }

    // Autocomplete tipe media untuk `rona.media("...")`
    if before.ends_with("rona.media(\"") {
        let low = prefix.to_ascii_lowercase();
        return [
            ("video", "Filter media video"),
            ("image", "Filter media gambar"),
            ("audio", "Filter media audio"),
            ("font", "Filter aset font"),
            ("element", "Filter elemen"),
        ]
        .iter()
        .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
        .map(|(k, desc)| CompletionItem {
            label: (*k).to_string(),
            insert: (*k).to_string(),
            kind: "T",
            desc: (*desc).to_string(),
        })
        .collect();
    }

    // Autocomplete kurva EasingKind untuk `ease(t, "...")`
    if let Some(last_ease) = before.rfind("ease(") {
        let tail = &before[last_ease..];
        if !tail.contains(')') && tail.ends_with('"') && tail.contains(',') {
            let low = prefix.to_ascii_lowercase();
            return [
                ("linear", "Linear konstan"),
                ("ease_in", "Percepat di awal"),
                ("ease_out", "Perlambat di akhir"),
                ("ease_in_out", "Halus awal & akhir"),
                ("ease_in_cubic", "Kubik masuk"),
                ("ease_out_cubic", "Kubik keluar"),
                ("ease_in_out_cubic", "Kubik masuk-keluar"),
                ("ease_in_back", "Tarik mundur di awal"),
                ("ease_out_back", "Overshoot halus di akhir"),
                ("ease_in_out_back", "Overshoot awal & akhir"),
                ("ease_out_bounce", "Memantul di akhir"),
                ("ease_out_elastic", "Elastis memantul"),
                ("spring", "Kurva pegas"),
                ("hold", "Tahan nilai konstan"),
            ]
            .iter()
            .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
            .take(10)
            .map(|(k, desc)| CompletionItem {
                label: (*k).to_string(),
                insert: (*k).to_string(),
                kind: "E",
                desc: (*desc).to_string(),
            })
            .collect();
        }
    }

    // Autocomplete `type: "..."` / `kind: "..."` di dalam spec `rona.input("key", { type: "..." })`
    let before_trim = before.trim_end();
    if is_inside_input_type_string(before) {
        let low = prefix.to_ascii_lowercase();
        return [
            ("text", "Input teks satu/banyak baris"),
            ("rich_text", "Input teks kaya (bold/italic/warna)"),
            ("number", "Slider angka (min, max, step)"),
            ("color", "Pemilih warna hex"),
            ("boolean", "Saklar aktif/nonaktif"),
            ("select", "Dropdown pilihan (options)"),
            ("duration", "Durasi detik"),
            ("asset", "Pemilih aset media"),
            ("font", "Pemilih font"),
            ("vec2", "Pasangan koordinat [x, y]"),
            ("list", "Daftar item dinamis"),
        ]
        .iter()
        .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
        .take(10)
        .map(|(k, desc)| CompletionItem {
            label: (*k).to_string(),
            insert: (*k).to_string(),
            kind: "T",
            desc: (*desc).to_string(),
        })
        .collect();
    }

    // Autocomplete key spec di dalam `rona.input("key", { ... })` (bekerja baik setelah `{`, `,`, maupun baris baru)
    if let Some(spec_body) = detect_rona_input_spec_body(before) {
        let body_trim = spec_body.trim_end();
        let expecting_key = body_trim.is_empty()
            || body_trim.ends_with(',')
            || spec_body.ends_with('\n')
            || spec_body.ends_with("\n    ")
            || (!body_trim.ends_with(':') && !prefix.is_empty());
        if expecting_key {
            let low = prefix.to_ascii_lowercase();
            let has_key = |k: &str| {
                spec_body.contains(&format!("{k}:")) || spec_body.contains(&format!("{k} :"))
            };
            let specs: &[(&str, &str, &str)] = &[
                ("label", "label: \"$0\"", "Label tampilan UI di panel Data"),
                ("type", "type: \"$0\"", "Tipe input (text, number, color, boolean, select, ...)"),
                ("default", "default: $0", "Nilai default input"),
                ("group", "group: \"$0\"", "Nama grup section di panel Data"),
                ("description", "description: \"$0\"", "Tooltip deskripsi singkat"),
                ("min", "min: $0", "Batas minimum (untuk type number)"),
                ("max", "max: $0", "Batas maksimum (untuk type number)"),
                ("step", "step: $0", "Langkah perubahan slider"),
                ("options", "options: [\"$0\"]", "Daftar pilihan (untuk type select)"),
            ];
            let matched: Vec<CompletionItem> = specs
                .iter()
                .filter(|(k, _, _)| !has_key(k) && (low.is_empty() || k.starts_with(&low)))
                .take(9)
                .map(|(k, ins, desc)| CompletionItem {
                    label: (*k).to_string(),
                    insert: (*ins).to_string(),
                    kind: "P",
                    desc: (*desc).to_string(),
                })
                .collect();
            if !matched.is_empty() {
                return matched;
            }
        }
    }

    // Autocomplete key spec di dalam `span(s, { ... })`
    if before_trim.ends_with('{') || before_trim.ends_with(',') {
        let low = prefix.to_ascii_lowercase();
        if let Some(pos) = before.rfind("span(") {
            let tail = &before[pos..];
            if !tail.contains(')') && tail.contains('{') {
                return [
                    ("bold", "Tebal (true/false)"),
                    ("italic", "Miring (true/false)"),
                    ("underline", "Garis bawah (true/false)"),
                    ("strike", "Coret (true/false)"),
                    ("highlight", "Sorotan (true/false)"),
                    ("color", "Warna hex (#RRGGBB)"),
                ]
                .iter()
                .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                .map(|(k, desc)| CompletionItem {
                    label: (*k).to_string(),
                    insert: format!("{k}: "),
                    kind: "P",
                    desc: (*desc).to_string(),
                })
                .collect();
            }
        }
    }

    if let Some(obj_path) = detect_object_literal_path(before) {
        let low = prefix.to_ascii_lowercase();
        let mut fields = rona_core::script_schema_fields_at(&obj_path);
        if obj_path.is_empty() {
            for shortcut in [
                "x", "y", "width", "height", "scale_x", "scale_y", "rotation_deg", "opacity",
                "visible", "fill", "text",
            ] {
                if !fields.iter().any(|f| f == shortcut) {
                    fields.push(shortcut.to_string());
                }
            }
            fields.sort();
        }
        let matched: Vec<CompletionItem> = fields
            .into_iter()
            .filter(|f| low.is_empty() || f.to_ascii_lowercase().starts_with(&low))
            .take(8)
            .map(|f| CompletionItem {
                label: f.clone(),
                insert: format!("{f}: "),
                kind: "P",
                desc: if obj_path.is_empty() {
                    "Properti node Rona".to_string()
                } else {
                    format!("Field skema Rona ({obj_path})")
                },
            })
            .collect();
        if !matched.is_empty() {
            return matched;
        }
    }

    if prefix.is_empty() {
        return Vec::new();
    }
    let low = prefix.to_ascii_lowercase();

    // Dynamic schema field completion untuk akses properti node (mis. `a.` / `a.style.` / `a.placement.`)
    if let Some((lhs, field_prefix)) = prefix.rsplit_once('.') {
        if !lhs.eq_ignore_ascii_case("rona") {
            let schema_path = match lhs.split_once('.') {
                Some((_, rest)) => rest,
                None => "",
            };
            let f_low = field_prefix.to_ascii_lowercase();
            let fields = rona_core::script_schema_fields_at(schema_path);
            let matched: Vec<CompletionItem> = fields
                .into_iter()
                .filter(|f| f_low.is_empty() || f.to_ascii_lowercase().starts_with(&f_low))
                .take(8)
                .map(|f| CompletionItem {
                    label: f.clone(),
                    insert: format!("{lhs}.{f}"),
                    kind: "P",
                    desc: format!("Field skema Rona ({schema_path})"),
                })
                .collect();
            if !matched.is_empty() {
                return matched;
            }
        }
    }

    let mut out = Vec::new();
    let catalog = rona_core::script_completion_catalog();

    if low.starts_with("rona.") || low == "rona" {
        for spec in catalog {
            if spec.kind == "A"
                && (spec.name.to_ascii_lowercase().starts_with(&low)
                    || spec.signature.to_ascii_lowercase().starts_with(&low))
            {
                out.push(CompletionItem {
                    label: spec.name,
                    insert: spec.insert,
                    kind: "A",
                    desc: spec.description,
                });
            }
        }
        return out;
    }

    // Autocomplete `init()` / `render()` tepat setelah kata kunci `fn `
    let after_fn_kw = before_trim.ends_with("fn")
        && before.ends_with(|c: char| c.is_ascii_whitespace());
    if after_fn_kw {
        for &(name, ins, desc) in &[
            (
                "init()",
                "init() {\n    $0\n}",
                "Fungsi inisialisasi (berjalan sekali saat dokumen dibuka untuk mutasi permanen & deklarasi input).",
            ),
            (
                "render()",
                "render() {\n    $0\n}",
                "Fungsi render (berjalan setiap evaluasi / frame secara dinamis & non-destruktif).",
            ),
        ] {
            if name.starts_with(&low) {
                out.push(CompletionItem {
                    label: name.to_string(),
                    insert: ins.to_string(),
                    kind: "F",
                    desc: desc.to_string(),
                });
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    // Snippet `fn init()` dan `fn render()` saat mengetik `fn`, `init`, atau `render`
    for &(trigger, label, ins, desc) in &[
        (
            "init",
            "fn init() { ... }",
            "fn init() {\n    $0\n}",
            "Fungsi inisialisasi: jalan sekali saat dokumen dibuka, permanen mengubah data & mendaftarkan rona.input(\"key\").define({...}).",
        ),
        (
            "render",
            "fn render() { ... }",
            "fn render() {\n    $0\n}",
            "Fungsi render: dipanggil otomatis sistem setiap evaluasi / frame untuk layout relatif & animasi.",
        ),
    ] {
        if "fn".starts_with(&low) || trigger.starts_with(&low) {
            out.push(CompletionItem {
                label: label.to_string(),
                insert: ins.to_string(),
                kind: "K",
                desc: desc.to_string(),
            });
        }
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

    for (sym, kind, ins) in collect_local_symbols(text) {
        if sym.to_ascii_lowercase().starts_with(&low)
            && sym != prefix
            && !out.iter().any(|c| c.label == sym)
        {
            out.push(CompletionItem {
                label: sym,
                insert: ins,
                kind,
                desc: if kind == "F" {
                    "Fungsi lokal".to_string()
                } else {
                    "Variabel lokal".to_string()
                },
            });
        }
    }

    for spec in catalog {
        if spec.kind == "A" {
            continue;
        }
        if spec.name.to_ascii_lowercase().starts_with(&low) && spec.name != prefix {
            let k: &'static str = match spec.kind.as_str() {
                "V" => "V",
                "F" => "F",
                "K" => "K",
                _ => "P",
            };
            out.push(CompletionItem {
                label: spec.signature,
                insert: spec.insert,
                kind: k,
                desc: spec.description,
            });
        }
    }

    out.truncate(8);
    out
}

/// Hasil interaksi panel editor skrip.
#[derive(Debug, Default)]
pub struct ScriptPanelResult {
    pub updated_script: Option<Option<String>>,
    pub run_init_requested: bool,
}

/// Formatter / beautifier deterministik untuk Rona Mini DSL.
/// Menjaga string literal & komentar baris tetap utuh sambil merapikan indentasi blok `{ ... }`.
pub fn beautify_rona_script(src: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    let mut indent: usize = 0;
    let mut blank_streak: usize = 0;

    for raw_line in src.replace("\r\n", "\n").lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !out_lines.is_empty() && blank_streak == 0 {
                out_lines.push(String::new());
            }
            blank_streak += 1;
            continue;
        }
        blank_streak = 0;

        let leading_closes = trimmed
            .chars()
            .take_while(|&c| c == '}' || c == ']')
            .count();
        let line_indent = indent.saturating_sub(leading_closes);

        let formatted_line = normalize_line_spacing(trimmed);
        let pad = "    ".repeat(line_indent);
        out_lines.push(format!("{pad}{formatted_line}"));

        let (opens, closes) = count_brackets_outside_strings(trimmed);
        indent = indent
            .saturating_sub(leading_closes)
            .saturating_add(opens)
            .saturating_sub(closes.saturating_sub(leading_closes));
    }

    while out_lines.last().is_some_and(|l| l.is_empty()) {
        out_lines.pop();
    }
    out_lines.join("\n")
}

fn count_brackets_outside_strings(line: &str) -> (usize, usize) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    let mut in_quote: Option<char> = None;
    let mut opens = 0usize;
    let mut closes = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_quote {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            break;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            i += 1;
            continue;
        }
        match c {
            '{' | '[' => opens += 1,
            '}' | ']' => closes += 1,
            _ => {}
        }
        i += 1;
    }
    (opens, closes)
}

fn normalize_line_spacing(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() + 4);
    let mut i = 0usize;
    let mut in_quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                out.push(chars[i]);
            } else if c == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            for &rc in &chars[i..] {
                out.push(rc);
            }
            break;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c == '{' {
            if let Some(prev) = out.chars().last() {
                if !prev.is_whitespace() && prev != '(' && prev != '[' && prev != '{' {
                    out.push(' ');
                }
            }
            out.push('{');
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out.trim_end().to_string()
}

fn execute_script_preview(
    src: &str,
    eval_root: &rona_core::Rona,
    inputs: &HashMap<String, Value>,
    time: f64,
    duration: f64,
) -> RunConsoleState {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return RunConsoleState::default();
    }
    let prog = match rona_core::ScriptProgram::parse(trimmed) {
        Ok(p) => p,
        Err(err) => {
            return RunConsoleState {
                ran: true,
                error: Some(err.to_string()),
                logs: Vec::new(),
                vars_preview: Vec::new(),
                overrides_count: 0,
                added_count: 0,
            };
        }
    };

    let mut preview_root = eval_root.clone();
    preview_root.script = Some(src.to_string());
    let mut logs: Vec<String> = Vec::new();
    let mut overrides_count = 0usize;
    let added_count = 0usize;

    if prog.has_fn("init") {
        match rona_core::run_script_init_force(&mut preview_root) {
            Ok(init_res) => {
                for l in init_res.logs {
                    logs.push(format!("[init] {l}"));
                }
                if init_res.mutations_applied {
                    overrides_count += 1;
                }
                if init_res.inputs_registered > 0 {
                    logs.push(format!(
                        "[init] {} definisi input terdaftar",
                        init_res.inputs_registered
                    ));
                }
            }
            Err(err) => {
                return RunConsoleState {
                    ran: true,
                    error: Some(format!("init(): {err}")),
                    logs,
                    vars_preview: Vec::new(),
                    overrides_count,
                    added_count,
                };
            }
        }
    }

    let mut env = inputs.clone();
    for def in &preview_root.inputs {
        env.entry(def.key.clone())
            .or_insert_with(|| def.default_value.clone());
    }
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

    let mut vars_map: HashMap<String, Value> = HashMap::new();
    let mut total_overrides = overrides_count;
    let mut total_added = added_count;

    // 1) Jalankan statement top-level di luar fn init()/main() di konsol
    //    (sistem render tidak memanggilnya otomatis, tetapi konsol editor tetap bisa mengeksekusinya).
    let host_top = rona_core::DocumentScriptHost::from_rona(&preview_root, duration, &env, &[]);
    match rona_core::eval_script_with_host(src, &env, &host_top, rona_core::ScriptLimits::default()) {
        Ok(top_out) => {
            logs.extend(top_out.logs);
            total_overrides += top_out.node_overrides.len();
            total_added += top_out.added_nodes.len();
            for (k, v) in top_out.vars {
                vars_map.insert(k, v);
            }
        }
        Err(err) => {
            return RunConsoleState {
                ran: true,
                error: Some(err.to_string()),
                logs,
                vars_preview: Vec::new(),
                overrides_count: total_overrides,
                added_count: total_added,
            };
        }
    }

    // 2) Jika fn render() (atau legacy fn main()) didefinisikan, jalankan juga preview render-nya.
    let render_entry = if prog.has_fn("render") {
        Some("render")
    } else if prog.has_fn("main") {
        Some("main")
    } else {
        None
    };
    if let Some(ep) = render_entry {
        let host = rona_core::DocumentScriptHost::from_rona(&preview_root, duration, &env, &[]);
        match rona_core::eval_script_entry_with_host(
            src,
            ep,
            &env,
            &host,
            rona_core::ScriptLimits::default(),
        ) {
            Ok(out) => {
                logs.extend(out.logs);
                total_overrides += out.node_overrides.len();
                total_added += out.added_nodes.len();
                for (k, v) in out.vars {
                    vars_map.insert(k, v);
                }
            }
            Err(err) => {
                return RunConsoleState {
                    ran: true,
                    error: Some(format!("{ep}(): {err}")),
                    logs,
                    vars_preview: Vec::new(),
                    overrides_count: total_overrides,
                    added_count: total_added,
                };
            }
        }
    }

    let mut vars_preview: Vec<(String, String)> = vars_map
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
        logs,
        vars_preview,
        overrides_count: total_overrides,
        added_count: total_added,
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
) -> ScriptPanelResult {
    let buf_id = egui::Id::unique((id_salt, "dsl_script_buffer"));
    let wrap_id = egui::Id::unique((id_salt, "dsl_word_wrap"));
    let src_hash_id = egui::Id::unique((id_salt, "dsl_script_src_hash"));
    let console_id = egui::Id::unique((id_salt, "dsl_console_state"));
    let console_h_id = egui::Id::unique((id_salt, "dsl_console_height"));
    let console_adv_id = egui::Id::unique((id_salt, "dsl_console_advanced"));
    let ac_sel_id = egui::Id::unique((id_salt, "dsl_ac_selected"));
    let ac_open_id = egui::Id::unique((id_salt, "dsl_ac_was_open"));
    let ac_len_id = egui::Id::unique((id_salt, "dsl_ac_prev_len"));
    let ac_dismiss_id = egui::Id::unique((id_salt, "dsl_ac_dismissed"));
    let ac_cursor_id = egui::Id::unique((id_salt, "dsl_ac_last_cursor"));
    let ac_anchor_id = egui::Id::unique((id_salt, "dsl_ac_last_anchor"));
    let ac_rect_id = egui::Id::unique((id_salt, "dsl_ac_last_rect"));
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
    let mut console_adv: bool = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(console_adv_id))
        .unwrap_or(false);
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
    let mut word_wrap: bool = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(wrap_id))
        .unwrap_or(true);

    let mut changed_out: Option<Option<String>> = None;
    let mut run_init_requested = false;
    let parse_res = if text.trim().is_empty() {
        Ok(())
    } else {
        rona_core::ScriptProgram::parse(text.trim()).map(|_| ())
    };

    ui.spacing_mut().item_spacing = Vec2::ZERO;

    // 1. Minimal Top Bar: status dot sejajar vertikal di tengah + ikon putih Play & ?
    egui::Frame::NONE
        .fill(Color32::from_rgb(0x13, 0x16, 0x1E))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            let bar_w = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(bar_w, 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let dot_col = if text.trim().is_empty() {
                        theme::SUBTLE_FOREGROUND
                    } else if parse_res.is_ok() {
                        Color32::from_rgb(0x4A, 0xDE, 0x80)
                    } else {
                        Color32::from_rgb(0xF8, 0x71, 0x71)
                    };
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 24.0), Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 3.5, dot_col);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if icon_button(
                        ui,
                        Icon::Help,
                        *docs_open,
                        ButtonSize::Small,
                        "Dokumentasi Rona Mini DSL",
                    )
                    .clicked()
                    {
                        *docs_open = !*docs_open;
                    }
                    if icon_button(
                        ui,
                        Icon::Play,
                        false,
                        ButtonSize::Small,
                        "Jalankan skrip (konsol top-level, fn init(), & fn render())",
                    )
                    .clicked()
                    {
                        console_state =
                            execute_script_preview(&text, eval_root, live_inputs, time, duration);
                        changed_out = Some(if text.trim().is_empty() {
                            None
                        } else {
                            Some(text.clone())
                        });
                        run_init_requested = true;
                    }
                    });
                },
            );
        });

    // 1px hairline under toolbar
    let (tb_line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(tb_line, 0.0, theme::BORDER);

    // Hitung tinggi editor & konsol yang tersambung rapat
    let total_avail_h = ui.available_height().max(180.0);
    let splitter_h = 1.0;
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
    let wrap_enabled = word_wrap;
    let mut layouter = |ui: &egui::Ui, string: &dyn egui::TextBuffer, wrap_width: f32| {
        let effective_wrap = if wrap_enabled {
            wrap_width
        } else {
            f32::INFINITY
        };
        let job = highlight_rona_dsl(string.as_str(), effective_wrap);
        ui.fonts_mut(|f| f.layout_job(job))
    };

    let mut cursor_char_opt: Option<usize> = None;
    let mut popup_anchor: Option<Pos2> = None;
    let panel_w = ui.available_width();

    let editor_frame_resp = egui::Frame::NONE
        .fill(Color32::from_rgb(0x0F, 0x11, 0x17))
        .corner_radius(CornerRadius::ZERO)
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new(panel_w, editor_h));
            ui.set_max_width(panel_w);
            ui.set_max_height(editor_h);
            let scroll = if word_wrap {
                egui::ScrollArea::vertical()
            } else {
                egui::ScrollArea::both()
            };
            scroll
                .id_salt((id_salt, "dsl_editor_scroll"))
                .max_width(panel_w)
                .max_height(editor_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let gutter_w = 36.0;
                        let actual_lines =
                            text.lines().count().max(1) + usize::from(text.ends_with('\n'));
                        let line_h = ui.fonts_mut(|f| f.row_height(&FontId::monospace(12.0)));
                        let min_visible_lines = (editor_h / line_h).ceil() as usize;
                        let line_count = actual_lines.max(min_visible_lines).max(16);
                        let gutter_h = (line_count as f32 * line_h + 24.0).max(editor_h);

                        // Gutter nomor baris mepet kanan & rata kanan, garis pemisah penuh tanpa putus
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
                        for idx in 0..actual_lines {
                            let y = gutter_rect.min.y + 6.0 + idx as f32 * line_h;
                            gp.text(
                                Pos2::new(gutter_rect.max.x - 6.0, y),
                                Align2::RIGHT_TOP,
                                (idx + 1).to_string(),
                                font.clone(),
                                num_col,
                            );
                        }

                        // Area TextEdit sejajar dengan nomor baris (lebar & tinggi eksplisit agar fokus/ketik stabil di Reel & Forma)
                        let code_w = (panel_w - gutter_w - 16.0).max(120.0);
                        let target_code_w = if word_wrap {
                            code_w
                        } else {
                            let max_cols = text
                                .lines()
                                .map(|l| l.chars().count())
                                .max()
                                .unwrap_or(0);
                            let char_w = ui
                                .fonts_mut(|f| f.glyph_width(&FontId::monospace(12.0), 'M'))
                                .max(7.2);
                            (max_cols as f32 * char_w + 48.0).max(code_w)
                        };
                        let code_h = (gutter_h - 12.0).max(editor_h - 12.0).max(120.0);
                        let frame_out = egui::Frame::NONE
                            .inner_margin(Margin {
                                left: 8,
                                right: 8,
                                top: 6,
                                bottom: 6,
                            })
                            .show(ui, |ui| {
                                ui.set_min_size(Vec2::new(target_code_w, code_h));
                                if word_wrap {
                                    ui.set_max_width(code_w);
                                }
                                let prev_text_len_chars = text.chars().count();
                                let out = egui::TextEdit::multiline(&mut text)
                                    .id(editor_id)
                                    .code_editor()
                                    .font(FontId::monospace(12.0))
                                    .desired_width(target_code_w)
                                    .min_size(Vec2::new(target_code_w, code_h))
                                    .desired_rows(16)
                                    .lock_focus(true)
                                    .frame(egui::Frame::NONE)
                                    .layouter(&mut layouter)
                                    .hint_text("fn init() {\n    rona.input(\"title\").define({ label: \"Judul\", type: \"text\", default: \"Halo\" })\n}\n\nfn render() {\n    var judul = rona.input(\"title\").value\n    rona.set(\"node_a\", { text: judul })\n}")
                                    .show(ui);

                                if out.response.changed() {
                                    // Auto-close pasangan kurung & kutip ({}, (), [], "", '') + skip-over
                                    if let Some(range) = out.cursor_range {
                                        let cur_idx: usize = range.primary.index.into();
                                        let prev_chars = prev_text_len_chars;
                                        let now_chars = text.chars().count();
                                        if now_chars == prev_chars + 1 && cur_idx > 0 {
                                            let chars_vec: Vec<char> = text.chars().collect();
                                            let typed = chars_vec[cur_idx - 1];
                                            let next_ch = chars_vec.get(cur_idx).copied();
                                            let pair = match typed {
                                                '{' => Some('}'),
                                                '(' => Some(')'),
                                                '[' => Some(']'),
                                                '"' => Some('"'),
                                                '\'' => Some('\''),
                                                _ => None,
                                            };
                                            if let Some(close_ch) = pair {
                                                // Skip-over jika mengetik kutip penutup tepat di depan kutip yg sama
                                                if (typed == '"' || typed == '\'') && next_ch == Some(typed) {
                                                    let byte_pos = text
                                                        .char_indices()
                                                        .nth(cur_idx)
                                                        .map(|(b, _)| b)
                                                        .unwrap_or(text.len());
                                                    text.remove(byte_pos);
                                                } else {
                                                    let byte_pos = text
                                                        .char_indices()
                                                        .nth(cur_idx)
                                                        .map(|(b, _)| b)
                                                        .unwrap_or(text.len());
                                                    text.insert(byte_pos, close_ch);
                                                    if let Some(mut st) =
                                                        egui::TextEdit::load_state(ui.ctx(), editor_id)
                                                    {
                                                        st.cursor.set_char_range(Some(
                                                            CCursorRange::one(CCursor::new(cur_idx)),
                                                        ));
                                                        st.store(ui.ctx(), editor_id);
                                                    }
                                                }
                                            } else if matches!(typed, '}' | ')' | ']')
                                                && next_ch == Some(typed)
                                            {
                                                let byte_pos = text
                                                    .char_indices()
                                                    .nth(cur_idx)
                                                    .map(|(b, _)| b)
                                                    .unwrap_or(text.len());
                                                text.remove(byte_pos);
                                            }
                                        }
                                    }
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
                        if frame_out.response.clicked() {
                            ui.ctx().memory_mut(|m| m.request_focus(editor_id));
                        }
                    });
                });
        });

    // Tombol melayang di sudut kanan bawah editor: Word Wrap & Beautifier
    let editor_rect = editor_frame_resp.response.rect;
    let fab_size = Vec2::new(62.0, 30.0);
    let fab_rect = egui::Rect::from_min_size(
        Pos2::new(
            (editor_rect.max.x - fab_size.x - 10.0).max(editor_rect.min.x + 4.0),
            (editor_rect.max.y - fab_size.y - 10.0).max(editor_rect.min.y + 4.0),
        ),
        fab_size,
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(fab_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(0x18, 0x1B, 0x24, 238))
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::symmetric(4, 3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if icon_button(
                        ui,
                        Icon::Beautify,
                        false,
                        ButtonSize::Small,
                        "Rapikan kode (Beautifier)",
                    )
                    .clicked()
                    {
                        let formatted = beautify_rona_script(&text);
                        if formatted != text {
                            text = formatted;
                            changed_out = Some(if text.trim().is_empty() {
                                None
                            } else {
                                Some(text.clone())
                            });
                        }
                    }
                    if icon_button(
                        ui,
                        Icon::WrapText,
                        word_wrap,
                        ButtonSize::Small,
                        if word_wrap {
                            "Word Wrap: Aktif (klik untuk scroll horizontal)"
                        } else {
                            "Word Wrap: Nonaktif (klik untuk bungkus baris)"
                        },
                    )
                    .clicked()
                    {
                        word_wrap = !word_wrap;
                    }
                });
        },
    );

    // 3. Garis tipis 1px antara Editor & Konsol (tetap bisa di-drag naik/turun)
    let (split_line_rect, _) =
        ui.allocate_exact_size(Vec2::new(panel_w, 1.0), Sense::hover());
    let hit_rect = split_line_rect.expand2(Vec2::new(0.0, 3.0));
    let split_resp = ui.interact(
        hit_rect,
        egui::Id::unique((id_salt, "dsl_console_splitter")),
        Sense::drag(),
    );
    if split_resp.hovered() || split_resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
    }
    if split_resp.dragged() {
        console_h = (console_h - split_resp.drag_delta().y).clamp(48.0, max_console_h);
    }
    let split_col = if split_resp.dragged() || split_resp.hovered() {
        theme::PRIMARY
    } else {
        theme::BORDER
    };
    ui.painter().line_segment(
        [
            Pos2::new(split_line_rect.min.x, split_line_rect.center().y),
            Pos2::new(split_line_rect.max.x, split_line_rect.center().y),
        ],
        Stroke::new(1.0, split_col),
    );

    // 4. Console Drawer (tersambung langsung, 0 radius; default hanya Error + print() pretty-print)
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
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if console_state.ran {
                        if icon_button(
                            ui,
                            Icon::Delete,
                            false,
                            ButtonSize::Small,
                            "Bersihkan konsol",
                        )
                        .clicked()
                        {
                            console_state = RunConsoleState::default();
                        }
                    }
                    if icon_button(
                        ui,
                        Icon::Properties,
                        console_adv,
                        ButtonSize::Small,
                        "Log lanjutan (variabel & status node)",
                    )
                    .clicked()
                    {
                        console_adv = !console_adv;
                    }
                });
            });
            ui.add_space(4.0);
            egui::ScrollArea::both()
                .id_salt((id_salt, "dsl_console_scroll"))
                .max_height((console_h - 36.0).max(24.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if let Err(ref err) = parse_res {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Error: {err}"))
                                    .monospace()
                                    .size(11.0)
                                    .color(Color32::from_rgb(0xF8, 0x71, 0x71)),
                            )
                            .selectable(true),
                        );
                    } else if let Some(ref err) = console_state.error {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("Error: {err}"))
                                    .monospace()
                                    .size(11.0)
                                    .color(Color32::from_rgb(0xF8, 0x71, 0x71)),
                            )
                            .selectable(true),
                        );
                    } else if console_state.ran {
                        for line in &console_state.logs {
                            ui.add(egui::Label::new(highlight_console_output(line)).selectable(true));
                        }
                        if console_adv {
                            let status_txt = format!(
                                "OK · {} node diubah · {} node baru",
                                console_state.overrides_count, console_state.added_count
                            );
                            ui.label(
                                RichText::new(status_txt)
                                    .monospace()
                                    .size(10.5)
                                    .color(Color32::from_rgb(0x56, 0xB6, 0xC2)),
                            );
                            for (k, v) in &console_state.vars_preview {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{k} = {v}"))
                                            .monospace()
                                            .size(10.5)
                                            .color(Color32::from_rgb(0x7C, 0x86, 0x9B)),
                                    )
                                    .selectable(true),
                                );
                            }
                        }
                    }
                });
        });

    // 5. Floating Autocomplete Popup (sudut lancip, simpel ala VS Code/Zed, klik & keyboard langsung bekerja)
    let prev_ac_rect: Option<egui::Rect> = ui.ctx().data(|d| d.get_temp::<Option<egui::Rect>>(ac_rect_id)).flatten();
    let pointer_over_popup = prev_ac_rect.is_some_and(|r| {
        ui.ctx().input(|i| {
            i.pointer
                .interact_pos()
                .or_else(|| i.pointer.hover_pos())
                .is_some_and(|p| r.expand(2.0).contains(p))
        })
    });
    let eff_cursor = cursor_char_opt.or_else(|| {
        if ac_was_open && pointer_over_popup {
            ui.ctx().data(|d| d.get_temp::<usize>(ac_cursor_id))
        } else {
            None
        }
    });
    let eff_anchor = popup_anchor.or_else(|| {
        if ac_was_open && pointer_over_popup {
            ui.ctx().data(|d| d.get_temp::<Pos2>(ac_anchor_id))
        } else {
            None
        }
    });

    let mut ac_is_open_now = false;
    let mut ac_len_now = 0usize;
    let mut ac_rect_now: Option<egui::Rect> = None;
    if let (Some(cursor_idx), Some(anchor)) = (eff_cursor, eff_anchor) {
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
                let popup_w = 256.0_f32;
                let row_h = 20.0_f32;
                let doc_bar_est_h = 54.0_f32;
                let popup_h = items.len() as f32 * row_h + doc_bar_est_h + 4.0;
                let px = anchor
                    .x
                    .clamp(screen.min.x + 4.0, (screen.max.x - popup_w - 4.0).max(screen.min.x + 4.0));
                let py = if anchor.y + popup_h > screen.max.y - 4.0 {
                    (anchor.y - popup_h - 18.0).max(screen.min.y + 4.0)
                } else {
                    anchor.y
                };
                ac_rect_now = Some(egui::Rect::from_min_size(
                    Pos2::new(px, py),
                    Vec2::new(popup_w + 2.0, popup_h),
                ));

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
                                let pointer_moved =
                                    ui.ctx().input(|i| i.pointer.delta().length_sq() > 0.25);
                                for (idx, item) in items.iter().enumerate() {
                                    let is_sel = idx == ac_selected;
                                    let (row_rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(popup_w, row_h),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        if pointer_moved {
                                            ac_selected = idx;
                                        }
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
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
                                    let clicked_now = resp.is_pointer_button_down_on() || resp.clicked();
                                    if clicked_now {
                                        chosen = Some(item.insert.clone());
                                    }
                                }

                                // Inline Doc bar untuk item yang sedang disorot
                                if let Some(sel_item) = items.get(ac_selected) {
                                    let (sep_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(popup_w, 1.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        sep_rect,
                                        0.0,
                                        Color32::from_rgb(0x2A, 0x30, 0x40),
                                    );
                                    egui::Frame::NONE
                                        .fill(Color32::from_rgb(0x13, 0x16, 0x1D))
                                        .inner_margin(Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            ui.set_min_width(popup_w - 16.0);
                                            ui.set_max_width(popup_w - 16.0);
                                            ui.style_mut().wrap_mode =
                                                Some(egui::TextWrapMode::Wrap);
                                            ui.spacing_mut().item_spacing.y = 3.0;
                                            let kind_badge = match sel_item.kind {
                                                "A" => "API",
                                                "F" => "Fungsi",
                                                "V" => "Variabel",
                                                "I" => "Input",
                                                "N" => "Node",
                                                "P" => "Properti",
                                                "T" => "Tipe",
                                                "E" => "Easing",
                                                _ => "Kata Kunci",
                                            };
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                ui.label(
                                                    RichText::new(kind_badge)
                                                        .size(9.5)
                                                        .strong()
                                                        .color(Color32::from_rgb(0x56, 0xB6, 0xC2)),
                                                );
                                                ui.label(
                                                    RichText::new(&sel_item.label)
                                                        .monospace()
                                                        .size(10.5)
                                                        .color(Color32::from_rgb(0xE8, 0xEC, 0xF4)),
                                                );
                                            });
                                            ui.label(
                                                RichText::new(&sel_item.desc)
                                                    .size(10.5)
                                                    .color(Color32::from_rgb(0x9A, 0xA4, 0xB8)),
                                            );
                                        });
                                }
                            });
                    });

                if let Some(ins) = chosen {
                    let (clean_ins, cursor_byte_offset) = if let Some(marker_pos) = ins.find("$0") {
                        let mut s = String::with_capacity(ins.len() - 2);
                        s.push_str(&ins[..marker_pos]);
                        s.push_str(&ins[marker_pos + 2..]);
                        (s, marker_pos)
                    } else {
                        let len = ins.len();
                        (ins, len)
                    };
                    text.replace_range(start_b..end_b, &clean_ins);
                    let new_cursor_chars = text[..start_b + cursor_byte_offset].chars().count();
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
                    ac_rect_now = None;
                    changed_out = Some(Some(text.clone()));
                }
            }
        }
    }

    // Simpan state terbaru
    ui.ctx().data_mut(|d| {
        d.insert_temp(buf_id, text.clone());
        d.insert_temp(wrap_id, word_wrap);
        d.insert_temp(console_id, console_state);
        d.insert_temp(console_h_id, console_h);
        d.insert_temp(console_adv_id, console_adv);
        d.insert_temp(ac_sel_id, ac_selected);
        d.insert_temp(ac_open_id, ac_is_open_now);
        d.insert_temp(ac_len_id, ac_len_now);
        d.insert_temp(ac_dismiss_id, ac_dismissed);
        if let Some(c) = eff_cursor {
            d.insert_temp(ac_cursor_id, c);
        }
        if let Some(a) = eff_anchor {
            d.insert_temp(ac_anchor_id, a);
        }
        d.insert_temp(ac_rect_id, ac_rect_now);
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

    ScriptPanelResult {
        updated_script: changed_out,
        run_init_requested,
    }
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

                            doc_heading(ui, "1. Siklus Hidup Skrip: fn init() & fn render()");
                            doc_body(
                                ui,
                                "• `fn init()` berjalan SEKALI saat dokumen dibuka (atau saat tombol Jalankan diklik) — permanen mengubah data dokumen dan mendaftarkan input via `rona.input(\"key\").define({ label, type, default, group })`.\n• `fn render()` dipanggil otomatis oleh sistem setiap evaluasi / frame secara dinamis (non-destruktif); baca nilai input dengan `rona.input(\"key\").value`.\n• Kode top-level di luar `init`/`render` tidak dipanggil saat render, tetapi tetap bisa dijalankan langsung di konsol editor untuk uji coba cepat.",
                            );

                            doc_heading(ui, "2. API Proyek (rona.*)");
                            for spec in rona_core::script_completion_catalog()
                                .into_iter()
                                .filter(|c| c.kind == "A")
                            {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&spec.signature)
                                            .monospace()
                                            .size(11.5)
                                            .color(Color32::from_rgb(0x56, 0xB6, 0xC2)),
                                    );
                                    ui.label(
                                        RichText::new(format!("— {}", spec.description))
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
                                ("bold(s) / italic(s) / text_color(s, hex) / span(s, {...})", "Format Rich Text (juga bisa dipakai di {{...}})"),
                                ("pi / t / duration / progress", "Konstanta Pi & variabel konteks render"),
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

#[cfg(test)]
mod tests {
    use super::beautify_rona_script;

    #[test]
    fn beautify_indents_nested_blocks_and_preserves_strings() {
        let messy = "fn init(){\nrona.input(\"title\", {\nlabel: \"Halo {dunia}\",\ndefault: \"OK\"\n})\n}\n\n\nfn main(){\nvar x = 1\nif (x > 0){\nprint(\"ok\")\n} else {\nprint(\"no\")\n}\n}";
        let expected = "\
fn init() {
    rona.input(\"title\", {
        label: \"Halo {dunia}\",
        default: \"OK\"
    })
}

fn main() {
    var x = 1
    if (x > 0) {
        print(\"ok\")
    } else {
        print(\"no\")
    }
}";
        assert_eq!(beautify_rona_script(messy), expected);
    }

    #[test]
    fn autocomplete_suggests_init_render_and_rona_input_handle_smartly() {
        use super::collect_completions;

        // 1. Typing `fn`, `init`, `render` suggests fn init() / fn render() snippets
        let items_fn = collect_completions("fn", 0, "fn", &[], &[]);
        assert!(items_fn.iter().any(|i| i.label == "fn init() { ... }"));
        assert!(items_fn.iter().any(|i| i.label == "fn render() { ... }"));

        let items_after_fn = collect_completions("fn re", 3, "re", &[], &[]);
        assert!(items_after_fn.iter().any(|i| i.label == "render()"));

        // 2. Typing `rona.input("title").` suggests `.value` and `.define({ ... })`
        let dot_src = "fn render() {\n    var x = rona.input(\"title\").";
        let items_dot = collect_completions(dot_src, dot_src.len(), "", &[], &[]);
        assert!(items_dot.iter().any(|i| i.label == "value"));
        assert!(items_dot.iter().any(|i| i.label.starts_with("define")));

        // 3. Keys declared via rona.input("...").define(...) in fn init() autocomplete in fn render()
        let script = "fn init() {\n    rona.input(\"judul_promo\").define({ label: \"Judul\", type: \"text\" })\n}\nfn render() {\n    var x = rona.input(\"ju";
        let start_b = script.len() - 2;
        let items_key = collect_completions(script, start_b, "ju", &[], &[]);
        assert!(items_key.iter().any(|i| i.label == "judul_promo"));

        // 4. Inside rona.input("k").define({ ... }) suggests remaining spec fields & omits existing ones
        let spec_src = "fn init() {\n    rona.input(\"k\").define({\n        label: \"Judul\",\n        ";
        let items_spec = collect_completions(spec_src, spec_src.len(), "", &[], &[]);
        assert!(!items_spec.iter().any(|i| i.label == "label"));
        assert!(items_spec.iter().any(|i| i.label == "type"));
        assert!(items_spec.iter().any(|i| i.label == "group"));

        // 5. Inside type: "..." suggests all input types
        let type_src = "fn init() {\n    rona.input(\"k\").define({ type: \"ri";
        let items_type = collect_completions(type_src, type_src.len() - 2, "ri", &[], &[]);
        assert!(items_type.iter().any(|i| i.label == "rich_text"));
    }
}
