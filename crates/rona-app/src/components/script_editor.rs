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
// permanen mengatur paket, kanvas, node awal, & skema input.
fn init() {
    rona.package.set({
        name: "Template Promo",
        author: "Rona",
        category: "Social",
        targets: ["forma", "reel"]
    })

    rona.doc.set({
        width: 1080,
        height: 1920,
        fps: 30
    })

    rona.input.add("title", {
        label: "Judul Utama",
        type: "text",
        default: "Halo Rona",
        group: "Konten"
    })
}

// fn render() berjalan otomatis setiap evaluasi / frame secara dinamis.
fn render() {
    var semua = rona.node.list()
    var aset = rona.asset.list()
    print("Node:", len(semua), "| Aset:", len(aset))

    var judul = rona.input("title").value
    if (judul != null) {
        print("Title:", judul)
    }

    // Contoh posisi relatif antar node:
    // var a = rona.node("node_a")
    // if (a != null) {
    //     rona.node("node_b").set({ x: a.x, y: a.y + 80 })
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
        if ch.is_ascii_alphanumeric() || ch == '_' {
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


/// Cek apakah posisi byte `before.len()` berada di dalam komentar `//` atau `/* ... */`.
fn is_inside_comment(before: &str) -> bool {
    let bytes = before.as_bytes();
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut in_block_comment = false;
    let mut in_line_comment = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            i += 1;
            continue;
        }
        i += 1;
    }
    in_line_comment || in_block_comment
}

/// Jika `before` berakhir di dalam string literal yang belum ditutup, kembalikan
/// indeks byte karakter kutip pembukanya (`"` atau `'`).
fn open_string_quote_pos(before: &str) -> Option<usize> {
    let bytes = before.as_bytes();
    let mut i = 0usize;
    let mut in_quote: Option<(u8, usize)> = None;
    let mut in_block_comment = false;
    let mut in_line_comment = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some((q, _)) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some((b, i));
            i += 1;
            continue;
        }
        i += 1;
    }
    in_quote.map(|(_, pos)| pos)
}

/// Deteksi fungsi top-level yang melingkupi kursor (`Some("init")` atau `Some("render")`).
fn detect_enclosing_fn(before: &str) -> Option<&'static str> {
    let bytes = before.as_bytes();
    let mut i = 0usize;
    let mut depth = 0i32;
    let mut current_fn: Option<&'static str> = None;
    let mut in_quote: Option<u8> = None;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'{' {
            if depth == 0 {
                let header = before[..i].trim_end();
                if let Some(paren_pos) = header.rfind('(') {
                    let fn_sig = header[..paren_pos].trim_end();
                    if fn_sig.ends_with("fn init") {
                        current_fn = Some("init");
                    } else if fn_sig.ends_with("fn render") {
                        current_fn = Some("render");
                    } else {
                        current_fn = None;
                    }
                }
            }
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth <= 0 {
                depth = 0;
                current_fn = None;
            }
        }
        i += 1;
    }
    if depth > 0 {
        current_fn
    } else {
        None
    }
}

/// Ekstrak nama token kanonik dari `CompletionItem` untuk deteksi exact-match.
fn canonical_completion_token(item: &CompletionItem) -> &str {
    let base = item
        .label
        .split('(')
        .next()
        .unwrap_or(&item.label)
        .split(' ')
        .next()
        .unwrap_or(&item.label);
    base.rsplit('.').next().unwrap_or(base)
}

/// Auto-hide popup jika user sudah selesai mengetik token yang cocok persis
/// (mis. `rona.input("k").value`, `type: "text"`, `rona.doc.width`), kecuali jika
/// dipicu manual dengan `Ctrl+Space`.
fn finalize_completions(
    items: Vec<CompletionItem>,
    prefix: &str,
    force_show: bool,
) -> Vec<CompletionItem> {
    if force_show || items.is_empty() || prefix.is_empty() {
        return items;
    }
    let last_seg = prefix.rsplit('.').next().unwrap_or(prefix);
    if last_seg.is_empty() {
        return items;
    }
    if items.len() == 1 {
        let tok = canonical_completion_token(&items[0]);
        if tok.eq_ignore_ascii_case(last_seg) || items[0].label.eq_ignore_ascii_case(prefix) {
            return Vec::new();
        }
    }
    items
}

/// Jenis objek literal yang sedang diisi key-nya oleh kursor.
enum ObjectContext<'a> {
    PackageSet(&'a str),
    DocSet(&'a str),
    InputDefine(&'a str),
    SpanStyle(&'a str),
    NodeProps { path: String, body: &'a str },
}

/// Temukan nama callee yang membungkus `(` pembuka terdekat di `pre` (sebelum `{`).
fn find_enclosing_callee(pre: &str) -> Option<&str> {
    let bytes = pre.as_bytes();
    let mut j = bytes.len();
    let mut depth = 0i32;
    let mut in_quote: Option<u8> = None;
    while j > 0 {
        j -= 1;
        let c = bytes[j];
        if let Some(q) = in_quote {
            if c == q && (j == 0 || bytes[j - 1] != b'\\') {
                in_quote = None;
            }
            continue;
        }
        if c == b'"' || c == b'\'' {
            in_quote = Some(c);
            continue;
        }
        if c == b')' {
            depth += 1;
        } else if c == b'(' {
            if depth == 0 {
                return Some(pre[..j].trim_end());
            }
            depth -= 1;
        } else if depth == 0 && (c == b';' || c == b'}') {
            return None;
        }
    }
    None
}

/// Cek apakah `callee` adalah pemanggilan method pada handle node (`rona.node(...).set`,
/// `rona.node.add`, atau rantai `.add` / `.set`).
fn is_node_props_callee(callee: &str) -> bool {
    callee.ends_with("rona.node.add")
        || (callee.ends_with(".set")
            && !callee.ends_with("rona.doc.set")
            && !callee.ends_with("rona.package.set")
            && !callee.contains("rona.input("))
        || (callee.ends_with(".add") && !callee.ends_with("rona.input.add"))
}

/// Deteksi konteks objek literal `{ ... }` yang sedang diedit kursor (posisi key).
fn detect_object_context(before: &str) -> Option<ObjectContext<'_>> {
    // Jangan munculkan saran key jika baru saja mengetik `:` (sedang menunggu value)
    let before_trim = before.trim_end();
    if before_trim.ends_with(':') {
        return None;
    }

    let bytes = before.as_bytes();
    #[derive(Clone)]
    enum Frame {
        Block,
        PackageSet(usize),
        DocSet(usize),
        InputDefine(usize),
        SpanStyle(usize),
        NodeRoot(usize),
        NodeNested(String, usize),
    }

    let mut stack: Vec<Frame> = Vec::new();
    let mut in_str: Option<u8> = None;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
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
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_str = Some(b);
            i += 1;
            continue;
        }
        if b == b'{' {
            let pre = before[..i].trim_end();
            if let Some(before_colon) = pre.strip_suffix(':') {
                let is_node_stack = matches!(
                    stack.last(),
                    Some(Frame::NodeRoot(_) | Frame::NodeNested(_, _))
                );
                if is_node_stack {
                    let key_part = before_colon.trim_end();
                    let k_start = key_part
                        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .map(|p| p + 1)
                        .unwrap_or(0);
                    let key_name = key_part[k_start..].to_string();
                    stack.push(Frame::NodeNested(key_name, i + 1));
                } else {
                    stack.push(Frame::Block);
                }
            } else if pre.ends_with('(') || pre.ends_with(',') {
                if let Some(callee) = find_enclosing_callee(pre) {
                    if callee.ends_with("rona.package.set") {
                        stack.push(Frame::PackageSet(i + 1));
                    } else if callee.ends_with("rona.doc.set") {
                        stack.push(Frame::DocSet(i + 1));
                    } else if callee.ends_with("rona.input.add")
                        || (callee.ends_with(".set") && callee.contains("rona.input("))
                    {
                        stack.push(Frame::InputDefine(i + 1));
                    } else if callee.ends_with("span") {
                        stack.push(Frame::SpanStyle(i + 1));
                    } else if is_node_props_callee(callee) {
                        stack.push(Frame::NodeRoot(i + 1));
                    } else {
                        stack.push(Frame::Block);
                    }
                } else {
                    stack.push(Frame::Block);
                }
            } else {
                stack.push(Frame::Block);
            }
        } else if b == b'}' {
            stack.pop();
        }
        i += 1;
    }

    if in_str.is_some() {
        return None;
    }

    // Pastikan kita berada di posisi key (setelah `{`, `,`, atau baris baru di dalam objek), bukan setelah value tanpa koma
    let body_start = match stack.last()? {
        Frame::Block => return None,
        Frame::PackageSet(s)
        | Frame::DocSet(s)
        | Frame::InputDefine(s)
        | Frame::SpanStyle(s)
        | Frame::NodeRoot(s)
        | Frame::NodeNested(_, s) => *s,
    };
    let body = &before[body_start..];
    let body_trim = body.trim_end();
    let expecting_key = body_trim.is_empty()
        || body_trim.ends_with(',')
        || body.ends_with('\n')
        || body.ends_with("\n    ")
        || body.ends_with("\n        ");
    if !expecting_key {
        return None;
    }

    match stack.last()? {
        Frame::PackageSet(_) => Some(ObjectContext::PackageSet(body)),
        Frame::DocSet(_) => Some(ObjectContext::DocSet(body)),
        Frame::InputDefine(_) => Some(ObjectContext::InputDefine(body)),
        Frame::SpanStyle(_) => Some(ObjectContext::SpanStyle(body)),
        Frame::NodeRoot(_) | Frame::NodeNested(_, _) => {
            let mut parts: Vec<&str> = Vec::new();
            for fr in stack.iter().rev() {
                match fr {
                    Frame::NodeNested(k, _) => parts.push(k.as_str()),
                    Frame::NodeRoot(_) => break,
                    _ => break,
                }
            }
            parts.reverse();
            Some(ObjectContext::NodeProps {
                path: parts.join("."),
                body,
            })
        }
        Frame::Block => None,
    }
}

/// Ekstrak seluruh key yang dideklarasikan lewat `rona.input("key")` di teks skrip.
fn collect_script_input_keys(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let bytes = text.as_bytes();
    let needle = b"rona.input";
    let mut i = 0usize;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            if j + 4 <= bytes.len() && &bytes[j..j + 4] == b".add" {
                j += 4;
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

/// Tipe ekspresi dinamis hasil inferensi statis dari kode skrip Rona DSL.
/// Digunakan sebagai satu pintu tunggal autocomplete akses `.` sehingga tidak pernah
/// memberi saran palsu untuk variabel, handle, map literal, list, atau nilai primitif.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ExprType {
    RonaRoot,
    Package,
    Doc,
    NodeNs,
    InputNs,
    AssetNs,
    NodeHandle,
    NodeSchemaPath(String),
    InputHandle,
    AssetInfo,
    InputListMap,
    ListOf(Box<ExprType>),
    ObjectKeys(Vec<String>),
    Primitive,
    Unknown,
}

/// Ekstrak nama-nama node yang baru dibuat lewat `rona.node.add(..., { name: "..." })`
/// atau `.add(..., { name: "..." })` di dalam teks skrip agar dinamis muncul di `rona.node("...")`.
fn extract_script_created_node_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 5 < bytes.len() {
        if bytes[i..].starts_with(b"name:") || bytes[i..].starts_with(b"name :") {
            let prev_ok = i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if prev_ok {
                let mut j = i + 4;
                while j < bytes.len() && (bytes[j].is_ascii_whitespace() || bytes[j] == b':') {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let q = bytes[j];
                    j += 1;
                    let start = j;
                    while j < bytes.len() && bytes[j] != q {
                        if bytes[j] == b'\\' {
                            j += 1;
                        }
                        j += 1;
                    }
                    if j < bytes.len() {
                        let nm = text[start..j].trim();
                        if !nm.is_empty() && !out.iter().any(|x| x == nm) {
                            out.push(nm.to_string());
                        }
                    }
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Ekstrak key level-atas dari objek literal `{ a: 1, b: "x" }`.
fn extract_object_literal_keys(expr: &str) -> Option<Vec<String>> {
    let t = expr.trim();
    if !(t.starts_with('{') && t.ends_with('}')) {
        return None;
    }
    let inner = &t[1..t.len() - 1];
    let bytes = inner.as_bytes();
    let mut keys = Vec::new();
    let mut depth = 0i32;
    let mut in_str: Option<u8> = None;
    let mut seg_start = 0usize;
    let mut i = 0usize;
    let push_seg = |seg: &str, out: &mut Vec<String>| {
        if let Some((k, _)) = seg.split_once(':') {
            let key = k.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !out.iter().any(|x| x == key)
            {
                out.push(key.to_string());
            }
        }
    };
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' | b'\'' => in_str = Some(c),
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => depth -= 1,
            b',' | b'\n' if depth == 0 => {
                push_seg(&inner[seg_start..i], &mut keys);
                seg_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if seg_start < inner.len() {
        push_seg(&inner[seg_start..], &mut keys);
    }
    Some(keys)
}

/// Memecah rantai ekspresi member/call/index dari kiri ke kanan (menghormati `()`, `[]`, `{}`).
enum ChainStep<'a> {
    Ident(&'a str),
    Call(&'a str),
    Index,
}

fn parse_expr_chain(expr: &str) -> Option<Vec<ChainStep<'_>>> {
    let s = expr.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut steps = Vec::new();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let c = bytes[i];
        if c == b'.' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if start == i {
                return None;
            }
            steps.push(ChainStep::Ident(&s[start..i]));
        } else if c == b'(' || c == b'[' {
            let open = c;
            let close = if c == b'(' { b')' } else { b']' };
            let inner_start = i + 1;
            let mut depth = 1i32;
            let mut in_str: Option<u8> = None;
            i += 1;
            while i < bytes.len() && depth > 0 {
                let ch = bytes[i];
                if let Some(q) = in_str {
                    if ch == b'\\' {
                        i += 2;
                        continue;
                    }
                    if ch == q {
                        in_str = None;
                    }
                    i += 1;
                    continue;
                }
                if ch == b'"' || ch == b'\'' {
                    in_str = Some(ch);
                } else if ch == open {
                    depth += 1;
                } else if ch == close {
                    depth -= 1;
                }
                i += 1;
            }
            if depth != 0 {
                return None;
            }
            if open == b'(' {
                steps.push(ChainStep::Call(s[inner_start..i - 1].trim()));
            } else {
                steps.push(ChainStep::Index);
            }
        } else if steps.is_empty() && (c.is_ascii_alphabetic() || c == b'_') {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            steps.push(ChainStep::Ident(&s[start..i]));
        } else {
            return None;
        }
    }
    if steps.is_empty() {
        None
    } else {
        Some(steps)
    }
}

/// Inferensi tipe ekspresi Rona DSL secara dinamis berdasarkan `env` variabel yang terlihat.
fn infer_expr_type(expr: &str, env: &std::collections::HashMap<String, ExprType>) -> ExprType {
    let t = expr.trim();
    if t.is_empty() {
        return ExprType::Unknown;
    }
    // Literal primitif (string, angka, boolean, null)
    if (t.starts_with('"') && t.ends_with('"'))
        || (t.starts_with('\'') && t.ends_with('\''))
        || t == "true"
        || t == "false"
        || t == "null"
        || t.chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || (c == '-' && t.len() > 1))
    {
        return ExprType::Primitive;
    }
    if let Some(keys) = extract_object_literal_keys(t) {
        return ExprType::ObjectKeys(keys);
    }
    if t.starts_with('[') && t.ends_with(']') {
        return ExprType::ListOf(Box::new(ExprType::Unknown));
    }

    let Some(steps) = parse_expr_chain(t) else {
        return ExprType::Unknown;
    };

    let mut cur = match steps.first() {
        Some(ChainStep::Ident("rona")) => ExprType::RonaRoot,
        Some(ChainStep::Ident(name)) => {
            if let Some(ty) = env.get(*name) {
                ty.clone()
            } else if matches!(*name, "t" | "duration" | "progress" | "pi") {
                ExprType::Primitive
            } else {
                ExprType::Unknown
            }
        }
        _ => return ExprType::Unknown,
    };

    let mut idx = 1usize;
    while idx < steps.len() {
        match &steps[idx] {
            ChainStep::Ident(member) => {
                // Cek apakah member ini langsung dipanggil sebagai method `.member(...)`
                let next_call = match steps.get(idx + 1) {
                    Some(ChainStep::Call(arg)) => Some(*arg),
                    _ => None,
                };
                if let Some(_arg) = next_call {
                    cur = match (&cur, *member) {
                        (ExprType::RonaRoot, "node") => ExprType::NodeHandle,
                        (ExprType::RonaRoot, "input") => ExprType::InputHandle,
                        (ExprType::RonaRoot, "asset") => ExprType::AssetInfo,
                        (ExprType::Package, "set") => ExprType::Package,
                        (ExprType::Doc, "set") => ExprType::Doc,
                        (ExprType::NodeNs, "add") => ExprType::NodeHandle,
                        (ExprType::NodeNs, "list") => ExprType::ListOf(Box::new(ExprType::NodeHandle)),
                        (ExprType::InputNs, "add") => ExprType::InputHandle,
                        (ExprType::InputNs, "list") => ExprType::InputListMap,
                        (ExprType::AssetNs, "list") => ExprType::ListOf(Box::new(ExprType::AssetInfo)),
                        (ExprType::NodeHandle, "set") | (ExprType::NodeHandle, "add") => {
                            ExprType::NodeHandle
                        }
                        (ExprType::NodeHandle, "remove") => ExprType::Primitive,
                        (ExprType::InputHandle, "set") => ExprType::InputHandle,
                        (ExprType::InputHandle, "remove") => ExprType::Primitive,
                        _ => ExprType::Unknown,
                    };
                    idx += 2;
                    continue;
                }
                // Akses properti biasa `.member`
                cur = match (&cur, *member) {
                    (ExprType::RonaRoot, "package") => ExprType::Package,
                    (ExprType::RonaRoot, "doc") => ExprType::Doc,
                    (ExprType::RonaRoot, "node") => ExprType::NodeNs,
                    (ExprType::RonaRoot, "input") => ExprType::InputNs,
                    (ExprType::RonaRoot, "asset") => ExprType::AssetNs,
                    (ExprType::Package, "tags" | "targets") => {
                        ExprType::ListOf(Box::new(ExprType::Primitive))
                    }
                    (ExprType::Package, _)
                    | (ExprType::Doc, _)
                    | (ExprType::InputHandle, _)
                    | (ExprType::AssetInfo, _)
                    | (ExprType::InputListMap, _) => ExprType::Primitive,
                    (ExprType::NodeHandle, "children") => {
                        ExprType::ListOf(Box::new(ExprType::NodeHandle))
                    }
                    (ExprType::NodeHandle, m) => {
                        let sub = rona_core::script_schema_fields_at(m);
                        if !sub.is_empty() {
                            ExprType::NodeSchemaPath((*m).to_string())
                        } else {
                            ExprType::Primitive
                        }
                    }
                    (ExprType::NodeSchemaPath(path), m) => {
                        let next_path = format!("{path}.{m}");
                        let sub = rona_core::script_schema_fields_at(&next_path);
                        if !sub.is_empty() {
                            ExprType::NodeSchemaPath(next_path)
                        } else {
                            ExprType::Primitive
                        }
                    }
                    _ => ExprType::Unknown,
                };
                idx += 1;
            }
            ChainStep::Call(_) => {
                // Pemanggilan fungsi biasa `foo(...)` bukan method
                cur = match cur {
                    ExprType::NodeNs => ExprType::NodeHandle,
                    ExprType::InputNs => ExprType::InputHandle,
                    ExprType::AssetNs => ExprType::AssetInfo,
                    _ => ExprType::Unknown,
                };
                idx += 1;
            }
            ChainStep::Index => {
                cur = match cur {
                    ExprType::ListOf(inner) => *inner,
                    _ => ExprType::Unknown,
                };
                idx += 1;
            }
        }
    }
    cur
}

/// Memindai seluruh variabel lokal (`var x = ...`), loop (`for (var n in ...)`),
/// serta parameter fungsi yang melingkupi posisi kursor untuk inferensi tipe dinamis.
fn infer_script_env(before: &str) -> (std::collections::HashMap<String, ExprType>, Vec<String>) {
    let mut env = std::collections::HashMap::new();
    let mut fn_params = Vec::new();
    let lines: Vec<&str> = before.lines().collect();
    for line in &lines {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("var ") {
            if let Some((lhs, rhs)) = rest.split_once('=') {
                let name = lhs.trim();
                if !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    let ty = infer_expr_type(rhs.trim_end_matches(';').trim(), &env);
                    env.insert(name.to_string(), ty);
                }
            }
        } else if let Some(rest) = t.strip_prefix("for") {
            let r = rest.trim_start();
            if let Some(inner) = r.strip_prefix('(') {
                if let Some((hdr, _)) = inner.split_once(')') {
                    if let Some((var_part, iter_part)) = hdr.split_once(" in ") {
                        let vname = var_part.trim().strip_prefix("var ").unwrap_or(var_part.trim()).trim();
                        if !vname.is_empty()
                            && vname
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                        {
                            let iter_ty = infer_expr_type(iter_part.trim(), &env);
                            let elem_ty = match iter_ty {
                                ExprType::ListOf(inner_ty) => *inner_ty,
                                _ => ExprType::Unknown,
                            };
                            env.insert(vname.to_string(), elem_ty);
                        }
                    }
                }
            }
        }
    }

    // Ekstrak parameter dari fungsi `fn foo(a, b) {` terakhir yang masih terbuka di `before`
    if let Some(fn_pos) = before.rfind("fn ") {
        let after_fn = &before[fn_pos + 3..];
        if let Some(open_p) = after_fn.find('(') {
            if let Some(close_p) = after_fn[open_p + 1..].find(')') {
                let params_str = &after_fn[open_p + 1..open_p + 1 + close_p];
                let after_close = &after_fn[open_p + 1 + close_p + 1..];
                // Pastikan kurung kurawal fungsi masih terbuka (kursor di dalam tubuh fungsi)
                let opens = after_close.bytes().filter(|&b| b == b'{').count();
                let closes = after_close.bytes().filter(|&b| b == b'}').count();
                if opens > closes {
                    for p in params_str.split(',') {
                        let pname = p.trim();
                        if !pname.is_empty()
                            && pname
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                        {
                            fn_params.push(pname.to_string());
                            env.entry(pname.to_string()).or_insert(ExprType::Unknown);
                        }
                    }
                }
            }
        }
    }

    (env, fn_params)
}

/// Mengekstrak teks ekspresi lengkap tepat di sebelah kiri tanda `.` terakhir pada `before`.
/// Mengembalikan `None` jika `before` tidak diakhiri `.` atau jika `.` adalah bagian dari angka desimal (`0.5`).
fn extract_dot_receiver(before: &str) -> Option<&str> {
    let trimmed = before.strip_suffix('.')?;
    let t = trimmed.trim_end();
    if t.is_empty() {
        return None;
    }
    let bytes = t.as_bytes();
    let last = *bytes.last()?;
    // Abaikan angka desimal seperti `0.` atau `12.`
    if last.is_ascii_digit() {
        let mut k = bytes.len();
        while k > 0 && bytes[k - 1].is_ascii_digit() {
            k -= 1;
        }
        if k == 0 || !(bytes[k - 1].is_ascii_alphabetic() || bytes[k - 1] == b'_') {
            return None;
        }
    }
    // Jalan mundur melewati rantai ident / `.` / `(...)` / `[...]`
    let mut i = bytes.len();
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut in_str: Option<u8> = None;
    while i > 0 {
        i -= 1;
        let c = bytes[i];
        if let Some(q) = in_str {
            if c == q && (i == 0 || bytes[i - 1] != b'\\') {
                in_str = None;
            }
            continue;
        }
        if paren_depth > 0 || bracket_depth > 0 {
            if c == b'"' || c == b'\'' {
                in_str = Some(c);
            } else if c == b')' {
                paren_depth += 1;
            } else if c == b'(' {
                paren_depth -= 1;
            } else if c == b']' {
                bracket_depth += 1;
            } else if c == b'[' {
                bracket_depth -= 1;
            }
            continue;
        }
        match c {
            b')' => paren_depth += 1,
            b']' => bracket_depth += 1,
            b'.' | b'_' => {}
            _ if c.is_ascii_alphanumeric() => {}
            _ => {
                i += 1;
                break;
            }
        }
    }
    if paren_depth != 0 || bracket_depth != 0 {
        return None;
    }
    let expr = t[i..].trim();
    if expr.is_empty() {
        None
    } else {
        Some(expr)
    }
}

/// Cek apakah kursor sedang mengetik nama deklarasi baru (`var na|`, `fn my_f|`, atau parameter `fn f(a, b|)`).
fn is_declaration_name_position(before: &str) -> bool {
    let t = before.trim_end();
    if t.ends_with("var")
        && before.ends_with(|c: char| c.is_ascii_whitespace())
        && (t.len() == 3 || !t.as_bytes()[t.len() - 4].is_ascii_alphanumeric())
    {
        return true;
    }
    false
}

/// Menghasilkan daftar completion 100% nyata untuk tipe ekspresi `ty` setelah tanda `.`.
fn completions_for_expr_type(
    ty: &ExprType,
    prefix: &str,
    before: &str,
    text: &str,
    input_keys: &[String],
) -> Vec<CompletionItem> {
    let low = prefix.to_ascii_lowercase();
    let matches_prefix = |lbl: &str| low.is_empty() || lbl.to_ascii_lowercase().starts_with(&low);

    match ty {
        ExprType::RonaRoot => [
            (
                "package",
                "package.",
                "A",
                "Metadata paket/template (.ronapkg): name, author, category, tags, targets, set({...})",
            ),
            (
                "doc",
                "doc.",
                "A",
                "Properti dokumen & kanvas: width, height, fps, duration, title, background, set({...})",
            ),
            (
                "node",
                "node",
                "A",
                "Akses & ubah node: rona.node(\"id\").set({...}), rona.node.add(kind, props), rona.node.list()",
            ),
            (
                "input",
                "input",
                "A",
                "Input dokumen: rona.input.add(\"key\", {...}), rona.input(\"key\").value / .set / .remove, .list()",
            ),
            (
                "asset",
                "asset",
                "A",
                "Aset media proyek (termasuk yang belum jadi node): rona.asset(\"nama\"), rona.asset.list(kind?)",
            ),
        ]
        .iter()
        .filter(|(lbl, _, _, _)| matches_prefix(lbl))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect(),

        ExprType::Package => [
            (
                "set({ ... })",
                "set({\n    name: \"$0\",\n    author: \"\",\n    category: \"\",\n    targets: [\"forma\"]\n})",
                "F",
                "Atur metadata paket .ronapkg (permanen saat fn init()).",
            ),
            ("id", "id", "P", "ID paket saat ini"),
            ("name", "name", "P", "Nama paket/template"),
            ("description", "description", "P", "Deskripsi paket"),
            ("author", "author", "P", "Pembuat / studio paket"),
            ("category", "category", "P", "Kategori paket"),
            ("tags", "tags", "P", "Daftar tag paket"),
            ("targets", "targets", "P", "Target modul (forma, reel, app)"),
            ("kind", "kind", "P", "Jenis paket (template, element, preset)"),
            ("schema_version", "schema_version", "P", "Versi skema Rona"),
        ]
        .iter()
        .filter(|(lbl, _, _, _)| matches_prefix(lbl))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect(),

        ExprType::Doc => [
            (
                "set({ ... })",
                "set({\n    width: $0,\n    height: 1080\n})",
                "F",
                "Ubah ukuran kanvas, fps, durasi, judul, atau warna background.",
            ),
            ("width", "width", "P", "Lebar kanvas dokumen (px)"),
            ("height", "height", "P", "Tinggi kanvas dokumen (px)"),
            ("fps", "fps", "P", "Frame rate dokumen"),
            ("duration", "duration", "P", "Durasi dokumen (detik)"),
            ("title", "title", "P", "Judul dokumen"),
            ("background", "background", "P", "Warna latar belakang kanvas (#RRGGBB)"),
        ]
        .iter()
        .filter(|(lbl, _, _, _)| matches_prefix(lbl))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect(),

        ExprType::NodeNs => [
            (
                "add(kind, props)",
                "add(\"$0\", {\n    name: \"\",\n    x: 0,\n    y: 0\n})",
                "F",
                "Buat node baru di root dokumen dan kembalikan Node Handle (chainable).",
            ),
            (
                "list(kind?)",
                "list($0)",
                "F",
                "Daftar seluruh node dokumen (opsional filter kind, mis. \"text\").",
            ),
        ]
        .iter()
        .filter(|(lbl, _, _, _)| matches_prefix(lbl))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect(),

        ExprType::InputNs => [
            (
                "add(key, spec)",
                "add(\"$0\", {\n    label: \"\",\n    type: \"text\",\n    default: \"\"\n})",
                "F",
                "Tambahkan / daftarkan skema input dokumen di fn init() (simetris dengan rona.node.add).",
            ),
            (
                "list()",
                "list()",
                "F",
                "Daftar seluruh nilai input dokumen saat ini dalam bentuk map { key: value }.",
            ),
        ]
        .iter()
        .filter(|(lbl, _, _, _)| matches_prefix(lbl))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect(),

        ExprType::AssetNs => [(
            "list(kind?)",
            "list($0)",
            "F",
            "Daftar aset media proyek (termasuk yang belum jadi node; opsional filter kind).",
        )]
        .iter()
        .filter(|(lbl, _, _, _)| matches_prefix(lbl))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect(),

        ExprType::InputHandle => {
            let in_init = detect_enclosing_fn(before) == Some("init");
            let mut rows: Vec<(&str, &str, &'static str, &str)> = vec![
                (
                    "value",
                    "value",
                    "P",
                    "Baca nilai aktif input saat ini (atau default jika belum diubah).",
                ),
                (
                    "set({ ... })",
                    "set({\n    label: \"$0\",\n    type: \"text\",\n    default: \"\"\n})",
                    "F",
                    "Ubah spesifikasi/metadata input (label, type, default, group).",
                ),
                (
                    "remove()",
                    "remove()",
                    "F",
                    "Hapus input ini dari daftar skema input dokumen.",
                ),
                ("key", "key", "P", "Key unik input"),
                ("default", "default", "P", "Nilai default input yang didefinisikan."),
                ("label", "label", "P", "Label tampilan input di panel Data."),
                ("type", "type", "P", "Tipe input (text, number, color, boolean, select, ...)."),
            ];
            if in_init {
                rows.swap(0, 1);
            }
            rows.into_iter()
                .filter(|(lbl, _, _, _)| matches_prefix(lbl))
                .map(|(lbl, ins, kind, desc)| CompletionItem {
                    label: lbl.to_string(),
                    insert: ins.to_string(),
                    kind,
                    desc: desc.to_string(),
                })
                .collect()
        }

        ExprType::NodeHandle => {
            // HANYA method nyata + field skema Rona aktual (ZERO properti palsu!)
            let mut out: Vec<CompletionItem> = Vec::new();
            for &(lbl, ins, kind, desc) in &[
                (
                    "set({ ... })",
                    "set({ $0 })",
                    "F",
                    "Ubah properti node (chainable; permanen di fn init(), dinamis di fn render()).",
                ),
                (
                    "add(kind, props)",
                    "add(\"$0\", { })",
                    "F",
                    "Tambahkan node anak langsung ke dalam node ini.",
                ),
                (
                    "remove()",
                    "remove()",
                    "F",
                    "Hapus node ini (permanen di fn init(), sembunyikan di fn render()).",
                ),
            ] {
                if matches_prefix(lbl) {
                    out.push(CompletionItem {
                        label: lbl.to_string(),
                        insert: ins.to_string(),
                        kind,
                        desc: desc.to_string(),
                    });
                }
            }
            let priority_fields = [
                ("placement", "Posisi, skala, rotasi, dan ukuran node (.x, .y, .scale_x, ...)"),
                ("style", "Gaya visual node (.opacity, .fills, .strokes, .corner_radius, ...)"),
                ("body", "Konten node (.text, .width, .height, .fill, .asset_id, ...)"),
                ("timing", "Waktu mulai & durasi node di timeline (.start, .duration)"),
                ("visible", "Visibilitas node (true/false)"),
                ("locked", "Status kunci edit node (true/false)"),
                ("name", "Nama node di dokumen"),
                ("id", "UUID unik node"),
                ("kind", "Jenis node (element, track, page, project, ...)"),
                ("children", "Daftar node anak (List<Node>)"),
                ("audio", "Pengaturan audio node (.muted, .volume, .pan, ...)"),
                ("anim", "Keyframe animasi node"),
            ];
            let schema_fields = rona_core::script_schema_fields_at("");
            for &(fname, desc) in &priority_fields {
                if schema_fields.iter().any(|f| f == fname) && matches_prefix(fname) {
                    out.push(CompletionItem {
                        label: fname.to_string(),
                        insert: fname.to_string(),
                        kind: "P",
                        desc: desc.to_string(),
                    });
                }
            }
            for f in schema_fields {
                if f.starts_with("__") || out.iter().any(|c| c.label == f) {
                    continue;
                }
                if matches_prefix(&f) {
                    out.push(CompletionItem {
                        label: f.clone(),
                        insert: f,
                        kind: "P",
                        desc: "Field skema node Rona".to_string(),
                    });
                }
            }
            out.truncate(20);
            out
        }

        ExprType::NodeSchemaPath(path) => {
            let schema_fields = rona_core::script_schema_fields_at(path);
            let priority: &[&str] = match path.as_str() {
                "placement" => &[
                    "x",
                    "y",
                    "width",
                    "height",
                    "scale_x",
                    "scale_y",
                    "rotation_deg",
                    "z_index",
                    "anchor_x",
                    "anchor_y",
                    "skew_x",
                    "skew_y",
                ],
                "style" => &[
                    "opacity",
                    "fills",
                    "strokes",
                    "corner_radius",
                    "shadows",
                    "blend_mode",
                    "effects",
                ],
                "timing" => &["start", "duration", "trim_in", "trim_out", "speed"],
                "audio" => &["muted", "volume", "pan", "fade_in", "fade_out", "eq"],
                _ => &[],
            };
            let mut out = Vec::new();
            for &pf in priority {
                if schema_fields.iter().any(|f| f == pf) && matches_prefix(pf) {
                    out.push(CompletionItem {
                        label: pf.to_string(),
                        insert: pf.to_string(),
                        kind: "P",
                        desc: format!("Field skema Rona ({path})"),
                    });
                }
            }
            for f in schema_fields {
                if f.starts_with("__") || out.iter().any(|c| c.label == f) {
                    continue;
                }
                if matches_prefix(&f) {
                    out.push(CompletionItem {
                        label: f.clone(),
                        insert: f,
                        kind: "P",
                        desc: format!("Field skema Rona ({path})"),
                    });
                }
            }
            out.truncate(24);
            out
        }

        ExprType::AssetInfo => [
            ("id", "id", "P", "ID unik aset media"),
            ("name", "name", "P", "Nama file / judul aset"),
            ("kind", "kind", "P", "Jenis aset (image, video, audio, font, element)"),
            ("width", "width", "P", "Lebar piksel asli aset"),
            ("height", "height", "P", "Tinggi piksel asli aset"),
            ("duration", "duration", "P", "Durasi aset dalam detik"),
        ]
        .iter()
        .filter(|(lbl, _, _, _)| matches_prefix(lbl))
        .map(|(lbl, ins, kind, desc)| CompletionItem {
            label: (*lbl).to_string(),
            insert: (*ins).to_string(),
            kind,
            desc: (*desc).to_string(),
        })
        .collect(),

        ExprType::InputListMap => {
            let mut all_keys: Vec<String> = input_keys.to_vec();
            for k in collect_script_input_keys(text) {
                if !all_keys.iter().any(|x| x == &k) {
                    all_keys.push(k);
                }
            }
            all_keys
                .into_iter()
                .filter(|k| matches_prefix(k))
                .take(10)
                .map(|k| CompletionItem {
                    label: k.clone(),
                    insert: k,
                    kind: "I",
                    desc: "Nilai input dari rona.input.list()".to_string(),
                })
                .collect()
        }

        ExprType::ObjectKeys(keys) => keys
            .iter()
            .filter(|k| matches_prefix(k))
            .take(10)
            .map(|k| CompletionItem {
                label: k.clone(),
                insert: k.clone(),
                kind: "P",
                desc: "Properti objek lokal".to_string(),
            })
            .collect(),

        // Primitif, List, dan tipe tak dikenal -> ZERO saran palsu!
        ExprType::ListOf(_) | ExprType::Primitive | ExprType::Unknown => Vec::new(),
    }
}

/// Mendeteksi jenis node (argumen string pertama) jika sedang berada di dalam `rona.node.add("rect", { ... })`.
fn detect_add_node_kind(before: &str) -> Option<&str> {
    let open_brace = before.rfind('{')?;
    let pre = before[..open_brace].trim_end();
    let before_comma = pre.strip_suffix(',')?.trim_end();
    let q = *before_comma.as_bytes().last()?;
    if q != b'"' && q != b'\'' {
        return None;
    }
    let body = &before_comma[..before_comma.len() - 1];
    let q_start = body.rfind(q as char)?;
    let kind_str = body[q_start + 1..].trim();
    let before_str = body[..q_start].trim_end();
    if before_str.ends_with("add(") {
        Some(kind_str)
    } else {
        None
    }
}

fn filter_object_keys(
    body: &str,
    specs: &[(&str, &str, &str)],
    prefix: &str,
    limit: usize,
) -> Vec<CompletionItem> {
    let low = prefix.to_ascii_lowercase();
    let has_key = |k: &str| {
        body.contains(&format!("{k}:")) || body.contains(&format!("{k} :"))
    };
    specs
        .iter()
        .filter(|(k, _, _)| !has_key(k) && (low.is_empty() || k.starts_with(&low)))
        .take(limit)
        .map(|(k, ins, desc)| CompletionItem {
            label: (*k).to_string(),
            insert: (*ins).to_string(),
            kind: "P",
            desc: (*desc).to_string(),
        })
        .collect()
}

#[cfg(test)]
fn collect_completions(
    text: &str,
    start_b: usize,
    prefix: &str,
    input_keys: &[String],
    node_names: &[String],
) -> Vec<CompletionItem> {
    collect_completions_with_options(text, start_b, prefix, input_keys, node_names, false)
}

fn collect_completions_with_options(
    text: &str,
    start_b: usize,
    prefix: &str,
    input_keys: &[String],
    node_names: &[String],
    force_show: bool,
) -> Vec<CompletionItem> {
    let before = &text[..start_b];

    // 1. Jangan pernah munculkan autocomplete di dalam komentar `//` atau `/* ... */`
    if is_inside_comment(before) {
        return Vec::new();
    }

    // 2. Jangan munculkan autocomplete saat kursor tepat di depan kata yang sudah ada (mis. indentasi)
    if !force_show && prefix.is_empty() {
        if let Some(next_ch) = text[start_b..].chars().next() {
            if next_ch.is_ascii_alphanumeric() || next_ch == '_' {
                return Vec::new();
            }
        }
    }

    // 2b. Jangan munculkan autocomplete saat mengetik angka literal (`123`, `0.5`) atau nama variabel baru (`var x`)
    if !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit()) {
        return Vec::new();
    }
    if !force_show && is_declaration_name_position(before) {
        return Vec::new();
    }

    let low = prefix.to_ascii_lowercase();

    // 3. Konteks di dalam string literal yang belum ditutup
    if let Some(q_pos) = open_string_quote_pos(before) {
        let before_q = before[..q_pos].trim_end();

        // 3a. `rona.node("...")` -> daftar nama node di dokumen + node yang dibuat di skrip
        if let Some(pre_paren) = before_q.strip_suffix('(') {
            let callee = pre_paren.trim_end();
            if callee.ends_with("rona.node") {
                let mut all_nodes: Vec<String> = node_names.to_vec();
                for sn in extract_script_created_node_names(text) {
                    if !all_nodes.iter().any(|x| x == &sn) {
                        all_nodes.push(sn);
                    }
                }
                let items: Vec<CompletionItem> = all_nodes
                    .into_iter()
                    .filter(|n| low.is_empty() || n.to_ascii_lowercase().starts_with(&low))
                    .take(10)
                    .map(|n| CompletionItem {
                        label: n.clone(),
                        insert: n,
                        kind: "N",
                        desc: "Nama node di dokumen/skrip".to_string(),
                    })
                    .collect();
                return finalize_completions(items, prefix, force_show);
            }

            // 3b. `rona.node.add("...")`, `node_handle.add("...")`, `rona.node.list("...")` -> jenis node
            if callee.ends_with("rona.node.add")
                || callee.ends_with("rona.node.list")
                || (callee.ends_with(".add")
                    && !callee.ends_with("rona.input.add")
                    && {
                        let (env, _) = infer_script_env(before);
                        let recv = callee.strip_suffix(".add").unwrap_or("").trim_end();
                        infer_expr_type(recv, &env) == ExprType::NodeHandle
                    })
            {
                let items: Vec<CompletionItem> = [
                    ("rect", "Bentuk persegi panjang (fill, corner_radius)"),
                    ("circle", "Bentuk lingkaran / elips"),
                    ("text", "Layer teks (text, font_size, fill)"),
                    ("image", "Layer gambar dari aset proyek (asset_id)"),
                    ("video", "Layer video dari aset proyek (asset_id)"),
                    ("audio", "Layer audio dari aset proyek (asset_id)"),
                    ("path", "Bentuk jalur vektor SVG (d, fill, stroke)"),
                    ("group", "Grup kontainer untuk mengelompokkan beberapa node"),
                ]
                .iter()
                .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                .map(|(k, d)| CompletionItem {
                    label: (*k).to_string(),
                    insert: (*k).to_string(),
                    kind: "T",
                    desc: (*d).to_string(),
                })
                .collect();
                return finalize_completions(items, prefix, force_show);
            }

            // 3c. `rona.input("...")` / `rona.input.add("...")` -> daftar input dokumen & deklarasi di skrip
            if callee.ends_with("rona.input") || callee.ends_with("rona.input.add") {
                let mut all_keys: Vec<String> = input_keys.to_vec();
                for sk in collect_script_input_keys(text) {
                    if !all_keys.iter().any(|x| x == &sk) {
                        all_keys.push(sk);
                    }
                }
                let items: Vec<CompletionItem> = all_keys
                    .into_iter()
                    .filter(|k| low.is_empty() || k.to_ascii_lowercase().starts_with(&low))
                    .take(10)
                    .map(|k| CompletionItem {
                        label: k.clone(),
                        insert: k,
                        kind: "I",
                        desc: "Key input dokumen".to_string(),
                    })
                    .collect();
                return finalize_completions(items, prefix, force_show);
            }

            // 3d. `rona.asset("...")` -> daftar aset proyek aktif (termasuk yang belum jadi node)
            if callee.ends_with("rona.asset") {
                let live_assets = rona_core::get_project_assets();
                let items: Vec<CompletionItem> = live_assets
                    .into_iter()
                    .filter(|a| {
                        low.is_empty()
                            || a.name.to_ascii_lowercase().starts_with(&low)
                            || a.id.to_ascii_lowercase().starts_with(&low)
                    })
                    .take(10)
                    .map(|a| {
                        let meta = match (a.width, a.height, a.duration) {
                            (Some(w), Some(h), Some(d)) => format!("{} · {}x{} · {:.1}s", a.kind, w, h, d),
                            (Some(w), Some(h), None) => format!("{} · {}x{}", a.kind, w, h),
                            (_, _, Some(d)) => format!("{} · {:.1}s", a.kind, d),
                            _ => a.kind.clone(),
                        };
                        CompletionItem {
                            label: a.name.clone(),
                            insert: a.name,
                            kind: "N",
                            desc: format!("Aset proyek ({meta})"),
                        }
                    })
                    .collect();
                return finalize_completions(items, prefix, force_show);
            }

            // 3e. `rona.asset.list("...")` -> filter tipe aset
            if callee.ends_with("rona.asset.list") {
                let items: Vec<CompletionItem> = [
                    ("image", "Filter hanya aset gambar"),
                    ("video", "Filter hanya aset video"),
                    ("audio", "Filter hanya aset audio"),
                    ("font", "Filter hanya aset font"),
                    ("element", "Filter hanya aset elemen/komponen"),
                ]
                .iter()
                .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                .map(|(k, d)| CompletionItem {
                    label: (*k).to_string(),
                    insert: (*k).to_string(),
                    kind: "T",
                    desc: (*d).to_string(),
                })
                .collect();
                return finalize_completions(items, prefix, force_show);
            }
        }

        // 3f. `ease(t, "...")` -> daftar kurva EasingKind nyata
        if before_q.ends_with(',') {
            if let Some(open_p) = before_q.rfind('(') {
                let callee = before_q[..open_p].trim_end();
                if callee.ends_with("ease")
                    && (callee.len() == 4
                        || !callee.as_bytes()[callee.len() - 5].is_ascii_alphanumeric())
                {
                    let items: Vec<CompletionItem> = [
                        ("linear", "Kecepatan konstan"),
                        ("ease_in", "Pelan di awal, cepat di akhir"),
                        ("ease_out", "Cepat di awal, pelan di akhir"),
                        ("ease_in_out", "Halus di awal dan akhir"),
                        ("ease_in_cubic", "Kubik masuk"),
                        ("ease_out_cubic", "Kubik keluar (natural)"),
                        ("ease_in_out_cubic", "Kubik masuk-keluar"),
                        ("ease_out_back", "Memantul sedikit melewati target"),
                        ("ease_out_bounce", "Efek pantulan bola"),
                        ("ease_out_elastic", "Efek pegas elastis"),
                    ]
                    .iter()
                    .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                    .map(|(k, d)| CompletionItem {
                        label: (*k).to_string(),
                        insert: (*k).to_string(),
                        kind: "E",
                        desc: (*d).to_string(),
                    })
                    .collect();
                    return finalize_completions(items, prefix, force_show);
                }
            }
        }

        // 3g. `targets: ["..."]` di dalam `rona.package.set({ ... })`
        if before_q.ends_with('[') || before_q.ends_with(',') {
            let pre_arr = before_q
                .rfind('[')
                .map(|p| before_q[..p].trim_end())
                .unwrap_or("");
            if pre_arr.ends_with("targets:") || pre_arr.ends_with("targets :") {
                let items: Vec<CompletionItem> = [
                    ("forma", "Modul desain & presentasi Rona Forma"),
                    ("reel", "Modul editor video Rona Reel"),
                    ("app", "Modul aplikasi / dashboard Rona"),
                ]
                .iter()
                .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                .map(|(k, d)| CompletionItem {
                    label: (*k).to_string(),
                    insert: (*k).to_string(),
                    kind: "T",
                    desc: (*d).to_string(),
                })
                .collect();
                return finalize_completions(items, prefix, force_show);
            }
        }

        // 3h. `type: "..."` / `kind: "..."` di dalam `rona.input` atau `rona.package.set({ ... })`
        if let Some(pre_colon) = before_q.strip_suffix(':') {
            let key_name = pre_colon.trim_end();
            if key_name.ends_with("kind") {
                let in_package = before_q.rfind("rona.package.set(").is_some_and(|p| {
                    let tail = &before_q[p..];
                    tail.bytes().filter(|&b| b == b'{').count()
                        > tail.bytes().filter(|&b| b == b'}').count()
                });
                if in_package {
                    let items: Vec<CompletionItem> = [
                        ("template", "Template proyek lengkap"),
                        ("element", "Elemen / komponen reusable"),
                        ("preset", "Preset gaya / teks / transisi"),
                    ]
                    .iter()
                    .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                    .map(|(k, d)| CompletionItem {
                        label: (*k).to_string(),
                        insert: (*k).to_string(),
                        kind: "T",
                        desc: (*d).to_string(),
                    })
                    .collect();
                    return finalize_completions(items, prefix, force_show);
                }
            } else if key_name.ends_with("type") {
                let items: Vec<CompletionItem> = [
                    ("text", "Input teks satu baris"),
                    ("rich_text", "Input teks dengan gaya bold/italic/warna"),
                    ("number", "Input angka / slider"),
                    ("color", "Input pemilih warna hex (#RRGGBB)"),
                    ("boolean", "Input sakelar true / false"),
                    ("select", "Input dropdown pilihan (pakai options: [...])"),
                    ("duration", "Input durasi waktu (detik)"),
                    ("asset", "Input pemilih semua aset media proyek"),
                    ("image", "Input pemilih aset gambar"),
                    ("video", "Input pemilih aset video"),
                    ("audio", "Input pemilih aset audio"),
                    ("media", "Input pemilih semua aset media proyek"),
                    ("font", "Input pemilih font"),
                    ("vec2", "Input koordinat [x, y]"),
                    ("list", "Input daftar item"),
                ]
                .iter()
                .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                .map(|(k, d)| CompletionItem {
                    label: (*k).to_string(),
                    insert: (*k).to_string(),
                    kind: "T",
                    desc: (*d).to_string(),
                })
                .collect();
                return finalize_completions(items, prefix, force_show);
            } else if key_name.ends_with("kinds") || key_name.ends_with("kind") {
                let items: Vec<CompletionItem> = [
                    ("image", "Hanya aset gambar (PNG, JPG, WebP)"),
                    ("video", "Hanya aset video (MP4, MOV, WebM)"),
                    ("audio", "Hanya aset audio (MP3, WAV, M4A)"),
                    ("font", "Hanya aset font (TTF, OTF)"),
                ]
                .iter()
                .filter(|(k, _)| low.is_empty() || k.starts_with(&low))
                .map(|(k, d)| CompletionItem {
                    label: (*k).to_string(),
                    insert: (*k).to_string(),
                    kind: "T",
                    desc: (*d).to_string(),
                })
                .collect();
                return finalize_completions(items, prefix, force_show);
            }
        }

        // Di dalam string biasa lainnya: jangan tampilkan autocomplete
        return Vec::new();
    }

    // 4. SATU PINTU TUNGGAL untuk semua akses titik (`.`) via inferensi tipe dinamis:
    //    `rona.*`, `rona.input("k").`, `rona.node("a").placement.`, `var_lokal.`, `list[0].`, `obj_lit.`
    //    Jika receiver bertipe Primitive / Unknown / List -> mengembalikan Vec::new() (ZERO saran palsu!).
    if before.ends_with('.') {
        let Some(recv_expr) = extract_dot_receiver(before) else {
            return Vec::new();
        };
        let (env, _) = infer_script_env(before);
        let recv_ty = infer_expr_type(recv_expr, &env);
        let items = completions_for_expr_type(&recv_ty, prefix, before, text, input_keys);
        return finalize_completions(items, prefix, force_show);
    }

    // 5. Autocomplete key di dalam objek literal `{ ... }`
    if let Some(obj_ctx) = detect_object_context(before) {
        let matched = match obj_ctx {
            ObjectContext::PackageSet(body) => filter_object_keys(
                body,
                &[
                    ("name", "name: \"$0\"", "Nama tampilan paket/template (.ronapkg)"),
                    ("description", "description: \"$0\"", "Deskripsi singkat paket"),
                    ("author", "author: \"$0\"", "Nama pembuat / studio"),
                    ("category", "category: \"$0\"", "Kategori paket (mis. Social, Promo, Broadcast)"),
                    ("tags", "tags: [\"$0\"]", "Daftar tag pencarian"),
                    ("targets", "targets: [\"$0\"]", "Target modul Rona (\"forma\", \"reel\", \"app\")"),
                    ("kind", "kind: \"$0\"", "Jenis paket (template, element, preset)"),
                ],
                prefix,
                8,
            ),
            ObjectContext::DocSet(body) => filter_object_keys(
                body,
                &[
                    ("width", "width: $0", "Lebar kanvas dalam piksel"),
                    ("height", "height: $0", "Tinggi kanvas dalam piksel"),
                    ("fps", "fps: $0", "Frame rate dokumen (mis. 30, 60)"),
                    ("duration", "duration: $0", "Durasi dokumen dalam detik"),
                    ("title", "title: \"$0\"", "Judul dokumen"),
                    ("background", "background: \"$0\"", "Warna latar belakang kanvas (#RRGGBB)"),
                ],
                prefix,
                8,
            ),
            ObjectContext::InputDefine(body) => filter_object_keys(
                body,
                &[
                    ("label", "label: \"$0\"", "Label tampilan UI di panel Data"),
                    ("type", "type: \"$0\"", "Tipe input (text, number, color, boolean, select, ...)"),
                    ("default", "default: $0", "Nilai default input"),
                    ("group", "group: \"$0\"", "Nama grup section di panel Data"),
                    ("description", "description: \"$0\"", "Tooltip deskripsi singkat"),
                    ("min", "min: $0", "Batas minimum (untuk type number)"),
                    ("max", "max: $0", "Batas maksimum (untuk type number)"),
                    ("step", "step: $0", "Langkah perubahan slider"),
                    ("options", "options: [\"$0\"]", "Daftar pilihan (untuk type select)"),
                    ("kinds", "kinds: [\"$0\"]", "Filter tipe aset (image, video, audio, font)"),
                ],
                prefix,
                10,
            ),
            ObjectContext::SpanStyle(body) => filter_object_keys(
                body,
                &[
                    ("bold", "bold: $0", "Tebal (true/false)"),
                    ("italic", "italic: $0", "Miring (true/false)"),
                    ("underline", "underline: $0", "Garis bawah (true/false)"),
                    ("strike", "strike: $0", "Coret (true/false)"),
                    ("highlight", "highlight: \"$0\"", "Warna sorotan hex (#RRGGBB)"),
                    ("color", "color: \"$0\"", "Warna teks hex (#RRGGBB)"),
                ],
                prefix,
                8,
            ),
            ObjectContext::NodeProps { path, body } => {
                let has_key = |k: &str| {
                    body.contains(&format!("{k}:")) || body.contains(&format!("{k} :"))
                };
                let mut fields = rona_core::script_schema_fields_at(&path);
                if path.is_empty() {
                    let add_kind = detect_add_node_kind(before);
                    let mut shortcuts: Vec<&str> = vec![
                        "name",
                        "x",
                        "y",
                        "width",
                        "height",
                        "scale_x",
                        "scale_y",
                        "rotation_deg",
                        "opacity",
                        "visible",
                    ];
                    match add_kind {
                        Some("text") => {
                            shortcuts.extend(["text", "fill"]);
                        }
                        Some("image" | "video" | "audio") => {
                            shortcuts.push("asset_id");
                        }
                        Some("rect" | "circle" | "ellipse" | "path") => {
                            shortcuts.push("fill");
                        }
                        Some(_) => {}
                        None => {
                            // Pada `.set({ ... })`, seluruh shortcut datar valid
                            shortcuts.extend(["fill", "text", "asset_id"]);
                        }
                    }
                    for shortcut in shortcuts {
                        if !fields.iter().any(|f| f == shortcut) {
                            fields.push(shortcut.to_string());
                        }
                    }
                    fields.sort();
                }
                fields
                    .into_iter()
                    .filter(|f| {
                        !f.starts_with("__")
                            && !has_key(f)
                            && (low.is_empty() || f.to_ascii_lowercase().starts_with(&low))
                    })
                    .take(9)
                    .map(|f| CompletionItem {
                        label: f.clone(),
                        insert: format!("{f}: "),
                        kind: "P",
                        desc: if path.is_empty() {
                            "Properti node Rona".to_string()
                        } else {
                            format!("Field skema Rona ({path})")
                        },
                    })
                    .collect()
            }
        };
        if !matched.is_empty() {
            return finalize_completions(matched, prefix, force_show);
        }
    }

    if prefix.is_empty() && !force_show {
        return Vec::new();
    }

    let mut out = Vec::new();
    let before_trim = before.trim_end();

    // 6. Autocomplete `init()` / `render()` tepat setelah kata kunci `fn `
    let after_fn_kw =
        before_trim.ends_with("fn") && before.ends_with(|c: char| c.is_ascii_whitespace());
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
            if low.is_empty() || name.starts_with(&low) {
                out.push(CompletionItem {
                    label: name.to_string(),
                    insert: ins.to_string(),
                    kind: "F",
                    desc: desc.to_string(),
                });
            }
        }
        return finalize_completions(out, prefix, force_show);
    }

    // 7. Snippet `fn init()` dan `fn render()` saat mengetik `fn`, `init`, atau `render`
    for &(trigger, label, ins, desc) in &[
        (
            "init",
            "fn init() { ... }",
            "fn init() {\n    $0\n}",
            "Fungsi inisialisasi: jalan sekali saat dokumen dibuka, permanen mengubah data & mendaftarkan rona.input.add(\"key\", {...}).",
        ),
        (
            "render",
            "fn render() { ... }",
            "fn render() {\n    $0\n}",
            "Fungsi render: dipanggil otomatis sistem setiap evaluasi / frame untuk layout relatif & animasi.",
        ),
    ] {
        if !low.is_empty() && ("fn".starts_with(&low) || trigger.starts_with(&low)) {
            out.push(CompletionItem {
                label: label.to_string(),
                insert: ins.to_string(),
                kind: "K",
                desc: desc.to_string(),
            });
        }
    }

    // 8. Parameter fungsi aktif & variabel/fungsi lokal (dengan info tipe hasil inferensi!)
    let (env, fn_params) = infer_script_env(before);
    for p in fn_params {
        if (low.is_empty() || p.to_ascii_lowercase().starts_with(&low))
            && p != prefix
            && !out.iter().any(|c| c.label == p)
        {
            out.push(CompletionItem {
                label: p.clone(),
                insert: p,
                kind: "V",
                desc: "Parameter fungsi aktif".to_string(),
            });
        }
    }

    for (sym, kind, ins) in collect_local_symbols(text) {
        if (low.is_empty() || sym.to_ascii_lowercase().starts_with(&low))
            && sym != prefix
            && !out.iter().any(|c| c.label == sym)
        {
            let desc = if kind == "F" {
                "Fungsi lokal".to_string()
            } else {
                match env.get(&sym) {
                    Some(ExprType::NodeHandle) => "Variabel lokal (Node Handle)".to_string(),
                    Some(ExprType::InputHandle) => "Variabel lokal (Input Handle)".to_string(),
                    Some(ExprType::AssetInfo) => "Variabel lokal (Asset)".to_string(),
                    Some(ExprType::Doc) => "Variabel lokal (Doc)".to_string(),
                    Some(ExprType::Package) => "Variabel lokal (Package)".to_string(),
                    Some(ExprType::ObjectKeys(_)) => "Variabel lokal (Objek)".to_string(),
                    Some(ExprType::ListOf(_)) => "Variabel lokal (List)".to_string(),
                    _ => "Variabel lokal".to_string(),
                }
            };
            out.push(CompletionItem {
                label: sym,
                insert: ins,
                kind,
                desc,
            });
        }
    }

    // 9. Input dokumen & fungsi/global bawaan katalog Rona
    for key in input_keys {
        if (low.is_empty() || key.to_ascii_lowercase().starts_with(&low))
            && key != prefix
            && !out.iter().any(|c| c.label == *key)
        {
            out.push(CompletionItem {
                label: key.clone(),
                insert: key.clone(),
                kind: "I",
                desc: "Input dokumen".to_string(),
            });
        }
    }

    let catalog = rona_core::script_completion_catalog();
    for spec in catalog {
        if spec.kind == "A" {
            continue;
        }
        if (low.is_empty() || spec.name.to_ascii_lowercase().starts_with(&low))
            && spec.name != prefix
        {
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

    out.truncate(9);
    finalize_completions(out, prefix, force_show)
}

/// Hasil interaksi panel editor skrip.
#[derive(Debug, Default)]
pub struct ScriptPanelResult {
    pub updated_script: Option<Option<String>>,
    pub run_init_requested: bool,
}

/// Formatter / beautifier deterministik & struktural untuk Rona Mini DSL.
/// - Memecah properti object literal multi-key (mis. `type: "select", options: [""],`) ke baris terpisah.
/// - Menjaga string literal (`"..."`, `'...'`), komentar baris (`//`), dan komentar blok (`/* ... */`) utuh.
/// - Merapikan spasi operator, `:`, `,`, dan indentasi blok `{ ... }` / `[ ... ]` secara idempoten.
pub fn beautify_rona_script(src: &str) -> String {
    let expanded = expand_structured_lines(&src.replace("\r\n", "\n"));
    let mut out_lines: Vec<String> = Vec::new();
    let mut indent: usize = 0;
    let mut blank_streak: usize = 0;

    for raw_line in expanded.lines() {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BraceScopeKind {
    Block,
    Object { multi_line: bool },
    Array { multi_line: bool },
    Paren,
}

fn analyze_brace_span(chars: &[char], open_idx: usize, close_ch: char) -> (usize, bool, bool, usize, bool) {
    let open_ch = chars[open_idx];
    let mut i = open_idx + 1;
    let mut depth = 1usize;
    let mut in_quote: Option<char> = None;
    let mut top_commas = 0usize;
    let mut has_newline = false;
    let mut has_nested_brace = false;
    let mut has_non_ws = false;

    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_quote {
            if c == '\\' && i + 1 < chars.len() {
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
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            has_newline = true;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    has_newline = true;
                }
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            has_non_ws = true;
            i += 1;
            continue;
        }
        if c == '\n' {
            has_newline = true;
            i += 1;
            continue;
        }
        if !c.is_whitespace() && !(depth == 1 && c == close_ch) {
            has_non_ws = true;
        }
        if c == open_ch || c == '{' || c == '[' || c == '(' {
            if c == '{' {
                has_nested_brace = true;
            }
            depth += 1;
        } else if c == close_ch || c == '}' || c == ']' || c == ')' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return (top_commas, has_newline, has_nested_brace, i - open_idx, !has_non_ws);
            }
        } else if c == ',' && depth == 1 {
            top_commas += 1;
        }
        i += 1;
    }
    (top_commas, has_newline, has_nested_brace, chars.len().saturating_sub(open_idx), !has_non_ws)
}

fn is_object_literal_open(out: &str) -> bool {
    let trimmed = out.trim_end();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(last) = trimmed.chars().last() {
        if matches!(last, '(' | ',' | ':' | '=' | '[' | '{') {
            return true;
        }
    }
    // `return { ... }`
    let last_word: String = trimmed
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    last_word == "return"
}

fn skip_same_line_ws(chars: &[char], mut idx: usize) -> usize {
    while idx < chars.len() && (chars[idx] == ' ' || chars[idx] == '\t') {
        idx += 1;
    }
    idx
}

fn expand_structured_lines(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 64);
    let mut stack: Vec<BraceScopeKind> = Vec::new();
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

        // Line comment: preserve verbatim to end of line
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }

        // Block comment: preserve verbatim
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            out.push('/');
            out.push('*');
            i += 2;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    i += 1;
                    out.push('/');
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }

        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }

        match c {
            '{' => {
                let is_obj = is_object_literal_open(&out);
                let (top_commas, has_nl, has_nested_brace, span_len, is_empty) =
                    analyze_brace_span(&chars, i, '}');
                if is_obj {
                    let multi = !is_empty && (top_commas >= 1 || has_nl || has_nested_brace || span_len > 60);
                    out.push('{');
                    stack.push(BraceScopeKind::Object { multi_line: multi });
                    i += 1;
                    if is_empty {
                        // Collapse `{   }` -> `{}`
                        let next_i = skip_same_line_ws(&chars, i);
                        if next_i < chars.len() && chars[next_i] == '}' {
                            out.push('}');
                            stack.pop();
                            i = next_i + 1;
                        }
                    } else if multi {
                        let next_i = skip_same_line_ws(&chars, i);
                        let trailing_cmt = next_i + 1 < chars.len()
                            && chars[next_i] == '/'
                            && chars[next_i + 1] == '/';
                        if !trailing_cmt && (next_i >= chars.len() || chars[next_i] != '\n') {
                            out.push('\n');
                            i = next_i;
                        }
                    }
                } else {
                    out.push('{');
                    stack.push(BraceScopeKind::Block);
                    i += 1;
                    if !is_empty {
                        let next_i = skip_same_line_ws(&chars, i);
                        let trailing_cmt = next_i + 1 < chars.len()
                            && chars[next_i] == '/'
                            && chars[next_i + 1] == '/';
                        if !trailing_cmt && next_i < chars.len() && chars[next_i] != '\n' {
                            out.push('\n');
                            i = next_i;
                        }
                    }
                }
            }
            '}' => {
                let scope = stack.pop();
                let should_break_before = match scope {
                    Some(BraceScopeKind::Object { multi_line: false }) => false,
                    _ => {
                        let trimmed_tail = out.trim_end_matches([' ', '\t']);
                        !trimmed_tail.ends_with('\n') && !trimmed_tail.ends_with('{') && !trimmed_tail.is_empty()
                    }
                };
                if should_break_before {
                    out.push('\n');
                }
                out.push('}');
                i += 1;
            }
            '[' => {
                let (_, has_nl, has_nested_brace, span_len, is_empty) =
                    analyze_brace_span(&chars, i, ']');
                let multi = !is_empty && (has_nl || has_nested_brace || span_len > 72);
                out.push('[');
                stack.push(BraceScopeKind::Array { multi_line: multi });
                i += 1;
                if multi {
                    let next_i = skip_same_line_ws(&chars, i);
                    let trailing_cmt = next_i + 1 < chars.len()
                        && chars[next_i] == '/'
                        && chars[next_i + 1] == '/';
                    if !trailing_cmt && next_i < chars.len() && chars[next_i] != '\n' {
                        out.push('\n');
                        i = next_i;
                    }
                }
            }
            ']' => {
                let scope = stack.pop();
                if matches!(scope, Some(BraceScopeKind::Array { multi_line: true })) {
                    let trimmed_tail = out.trim_end_matches([' ', '\t']);
                    if !trimmed_tail.ends_with('\n') && !trimmed_tail.ends_with('[') {
                        out.push('\n');
                    }
                }
                out.push(']');
                i += 1;
            }
            '(' => {
                out.push('(');
                stack.push(BraceScopeKind::Paren);
                i += 1;
            }
            ')' => {
                if matches!(stack.last(), Some(BraceScopeKind::Paren)) {
                    stack.pop();
                }
                out.push(')');
                i += 1;
            }
            ',' => {
                out.push(',');
                i += 1;
                let break_after_comma = matches!(
                    stack.last(),
                    Some(BraceScopeKind::Object { multi_line: true })
                        | Some(BraceScopeKind::Array { multi_line: true })
                );
                if break_after_comma {
                    let next_i = skip_same_line_ws(&chars, i);
                    let trailing_cmt = next_i + 1 < chars.len()
                        && chars[next_i] == '/'
                        && chars[next_i + 1] == '/';
                    if !trailing_cmt && next_i < chars.len() && chars[next_i] != '\n' {
                        out.push('\n');
                        i = next_i;
                    }
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }

    out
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
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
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
    let mut out = String::with_capacity(line.len() + 8);
    let mut i = 0usize;
    let mut in_quote: Option<char> = None;

    let trim_trailing_spaces = |buf: &mut String| {
        while buf.ends_with(' ') || buf.ends_with('\t') {
            buf.pop();
        }
    };
    let ensure_single_space = |buf: &mut String| {
        if !buf.is_empty() && !buf.ends_with(' ') && !buf.ends_with('(') && !buf.ends_with('[') && !buf.ends_with('{') {
            buf.push(' ');
        }
    };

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
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            for &rc in &chars[i..] {
                out.push(rc);
            }
            break;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            out.push('/');
            out.push('*');
            i += 2;
            while i < chars.len() {
                out.push(chars[i]);
                if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    i += 1;
                    out.push('/');
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c == ' ' || c == '\t' {
            if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('(') && !out.ends_with('[') {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if c == ',' {
            trim_trailing_spaces(&mut out);
            out.push(',');
            let next_i = skip_same_line_ws(&chars, i + 1);
            if next_i < chars.len() && !matches!(chars[next_i], ')' | ']' | '}') {
                out.push(' ');
            }
            i = next_i;
            continue;
        }
        if c == ':' {
            trim_trailing_spaces(&mut out);
            out.push(':');
            let next_i = skip_same_line_ws(&chars, i + 1);
            if next_i < chars.len() {
                out.push(' ');
            }
            i = next_i;
            continue;
        }
        if c == '{' {
            if let Some(prev) = out.chars().last() {
                if !prev.is_whitespace() && prev != '(' && prev != '[' && prev != '{' {
                    out.push(' ');
                }
            }
            out.push('{');
            let next_i = skip_same_line_ws(&chars, i + 1);
            if next_i < chars.len() && chars[next_i] != '}' {
                // Single-line object `{ key: val }` gets a single inner space
                out.push(' ');
            }
            i = next_i;
            continue;
        }
        if c == '}' {
            let trimmed_out = out.trim_end();
            if trimmed_out.ends_with('{') {
                trim_trailing_spaces(&mut out);
                out.push('}');
            } else if !trimmed_out.is_empty() {
                ensure_single_space(&mut out);
                out.push('}');
            } else {
                out.push('}');
            }
            i += 1;
            continue;
        }
        if c == ')' || c == ']' {
            trim_trailing_spaces(&mut out);
            out.push(c);
            i += 1;
            continue;
        }
        // Range operators `..=` and `..` (tanpa spasi di sekitar titik/sama dengan)
        if c == '.' && i + 1 < chars.len() && chars[i + 1] == '.' {
            trim_trailing_spaces(&mut out);
            out.push_str("..");
            let mut next_idx = skip_same_line_ws(&chars, i + 2);
            if next_idx < chars.len() && chars[next_idx] == '=' {
                out.push('=');
                next_idx = skip_same_line_ws(&chars, next_idx + 1);
            } else {
                next_idx = i + 2;
                while next_idx < chars.len() && (chars[next_idx] == ' ' || chars[next_idx] == '\t') {
                    next_idx += 1;
                }
            }
            i = next_idx;
            continue;
        }
        // Two-char binary operators
        if i + 1 < chars.len() {
            let pair = (c, chars[i + 1]);
            if matches!(
                pair,
                ('=', '=')
                    | ('!', '=')
                    | ('<', '=')
                    | ('>', '=')
                    | ('&', '&')
                    | ('|', '|')
                    | ('+', '=')
                    | ('-', '=')
                    | ('*', '=')
                    | ('/', '=')
            ) {
                trim_trailing_spaces(&mut out);
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push(c);
                out.push(chars[i + 1]);
                let next_i = skip_same_line_ws(&chars, i + 2);
                if next_i < chars.len() {
                    out.push(' ');
                }
                i = next_i;
                continue;
            }
        }
        // Single-char binary operators (`=`, `+`, `*`, `/`, `<`, `>`, and binary `-`)
        if matches!(c, '=' | '+' | '*' | '/' | '<' | '>') {
            trim_trailing_spaces(&mut out);
            if !out.is_empty() {
                out.push(' ');
            }
            out.push(c);
            let next_i = skip_same_line_ws(&chars, i + 1);
            if next_i < chars.len() {
                out.push(' ');
            }
            i = next_i;
            continue;
        }
        if c == '-' {
            let prev_non_ws = out.trim_end().chars().last();
            let is_binary = prev_non_ws.is_some_and(|p| {
                p.is_ascii_alphanumeric() || p == '_' || p == ')' || p == ']' || p == '"' || p == '\''
            });
            if is_binary {
                trim_trailing_spaces(&mut out);
                out.push(' ');
                out.push('-');
                let next_i = skip_same_line_ws(&chars, i + 1);
                if next_i < chars.len() {
                    out.push(' ');
                }
                i = next_i;
                continue;
            }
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

    // 2) Jika fn render() didefinisikan, jalankan juga preview render-nya.
    if prog.has_fn("render") {
        let ep = "render";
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
/// Hitung posisi `(line, col)` berbasis 1-indexed dari indeks karakter kursor.
fn cursor_line_col(text: &str, char_idx: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in text.chars().enumerate() {
        if i >= char_idx {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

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
    let console_h: f32 = ui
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

    // Alokasikan seluruh sisa panel dalam 1 Rect absolut lalu bagi eksak ke 4 zona
    // (editor, splitter, konsol, footer) agar footer menempel mati di dasar panel (0px goyang).
    let body_rect = ui.available_rect_before_wrap();
    let panel_w = body_rect.width().max(120.0);
    let total_avail_h = body_rect.height().floor().max(180.0);
    let locked_body_rect = egui::Rect::from_min_size(body_rect.min, Vec2::new(panel_w, total_avail_h));
    ui.allocate_rect(locked_body_rect, Sense::hover());

    let splitter_h = 1.0_f32;
    let footer_h = 27.0_f32; // 1px hairline + 22px isi + 4px margin vertikal
    let min_console_h = 56.0_f32;
    let max_console_h = (total_avail_h - footer_h - splitter_h - 96.0)
        .floor()
        .max(min_console_h);
    let cur_console_h = console_h.round().clamp(min_console_h, max_console_h);
    let mut next_console_h = cur_console_h;
    let editor_h = (total_avail_h - cur_console_h - splitter_h - footer_h).max(40.0);

    let editor_rect = egui::Rect::from_min_size(locked_body_rect.min, Vec2::new(panel_w, editor_h));
    let split_line_rect = egui::Rect::from_min_size(
        Pos2::new(locked_body_rect.min.x, editor_rect.max.y),
        Vec2::new(panel_w, splitter_h),
    );
    let console_rect = egui::Rect::from_min_size(
        Pos2::new(locked_body_rect.min.x, split_line_rect.max.y),
        Vec2::new(panel_w, cur_console_h),
    );
    let footer_rect = egui::Rect::from_min_max(
        Pos2::new(locked_body_rect.min.x, console_rect.max.y),
        Pos2::new(locked_body_rect.max.x, locked_body_rect.max.y),
    );

    // Konsumsi tombol autocomplete (Ctrl+Space, Up, Down, Enter, Tab, Esc) SEBELUM TextEdit memakannya!
    let mut key_accept = false;
    let mut ac_force_open = false;
    let has_focus_prev = ui.ctx().memory(|m| m.has_focus(editor_id));
    if has_focus_prev {
        ui.ctx().input_mut(|i| {
            if i.consume_key(Modifiers::CTRL, egui::Key::Space) {
                ac_dismissed = false;
                ac_force_open = true;
            }
        });
    }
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
    let mut status_cursor_char: Option<usize> = None;
    let mut status_sel_len: usize = 0;
    let mut popup_anchor: Option<Pos2> = None;

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(editor_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_clip_rect(editor_rect);
            ui.set_min_size(editor_rect.size());
            ui.set_max_size(editor_rect.size());
            egui::Frame::NONE
                .fill(Color32::from_rgb(0x0F, 0x11, 0x17))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(panel_w, editor_h));
                    ui.set_max_size(Vec2::new(panel_w, editor_h));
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
                                    .hint_text("fn init() {\n    rona.input.add(\"title\", { label: \"Judul\", type: \"text\", default: \"Halo\" })\n}\n\nfn render() {\n    var judul = rona.input(\"title\").value\n    rona.node(\"node_a\").set({ text: judul })\n}")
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
                                if let Some(range) = out.cursor_range {
                                    let p_idx: usize = range.primary.index.into();
                                    let s_idx: usize = range.secondary.index.into();
                                    status_cursor_char = Some(p_idx);
                                    status_sel_len = p_idx.abs_diff(s_idx);
                                    if out.response.has_focus() {
                                        cursor_char_opt = Some(p_idx);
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
        },
    );

    // 3. Garis tipis 1px antara Editor & Konsol (drag hanya update next_console_h utk frame berikutnya)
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
        next_console_h = (cur_console_h - split_resp.drag_delta().y).clamp(min_console_h, max_console_h);
        ui.ctx().request_repaint();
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

    // 4. Console Drawer (terklip presisi di console_rect dengan tinggi tetap cur_console_h)
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(console_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_clip_rect(console_rect);
            ui.set_min_size(console_rect.size());
            ui.set_max_size(console_rect.size());
            let inner_h = (cur_console_h - 12.0).max(32.0);
            egui::Frame::NONE
                .fill(Color32::from_rgb(0x0B, 0x0D, 0x12))
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new((panel_w - 20.0).max(40.0), inner_h));
                    ui.set_max_size(Vec2::new((panel_w - 20.0).max(40.0), inner_h));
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
                .max_height((cur_console_h - 36.0).max(24.0))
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
        },
    );

    // 4b. Footer Status Bar: terkunci absolut di footer_rect (dasar panel) sehingga mustahil goyang
    let resolved_cursor_char = status_cursor_char.or_else(|| {
        egui::TextEdit::load_state(ui.ctx(), editor_id)
            .and_then(|st| st.cursor.char_range())
            .map(|r| {
                let p: usize = r.primary.index.into();
                let s: usize = r.secondary.index.into();
                status_sel_len = p.abs_diff(s);
                p
            })
    });
    let (cur_line, cur_col) = resolved_cursor_char
        .map(|idx| cursor_line_col(&text, idx))
        .unwrap_or((1, 1));
    let total_lines = text.lines().count().max(1) + usize::from(text.ends_with('\n'));
    let total_chars = text.chars().count();
    let active_err: Option<&str> = match &parse_res {
        Err(e) => Some(e.message.as_str()),
        Ok(()) => console_state.error.as_deref(),
    };

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(footer_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_clip_rect(footer_rect);
            let ft_line = egui::Rect::from_min_size(footer_rect.min, Vec2::new(panel_w, 1.0));
            ui.painter().rect_filled(ft_line, 0.0, theme::BORDER);
            let bar_rect = egui::Rect::from_min_max(
                Pos2::new(footer_rect.min.x, footer_rect.min.y + 1.0),
                footer_rect.max,
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(bar_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
    egui::Frame::NONE
        .fill(Color32::from_rgb(0x13, 0x16, 0x1E))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            let bar_w = (panel_w - 16.0).max(80.0);
            ui.allocate_ui_with_layout(
                Vec2::new(bar_w, 22.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let mut pos_label = format!("Ln {cur_line}, Col {cur_col}");
                    if status_sel_len > 0 {
                        pos_label.push_str(&format!(" ({status_sel_len} sel)"));
                    }
                    ui.label(
                        RichText::new(pos_label)
                            .monospace()
                            .size(10.5)
                            .color(Color32::from_rgb(0xC8, 0xD0, 0xE0)),
                    )
                    .on_hover_text("Posisi baris & kolom kursor saat ini");

                    ui.label(
                        RichText::new("·")
                            .size(10.5)
                            .color(theme::SUBTLE_FOREGROUND),
                    );
                    ui.label(
                        RichText::new(format!("{total_lines} baris"))
                            .monospace()
                            .size(10.5)
                            .color(theme::MUTED_FOREGROUND),
                    )
                    .on_hover_text(format!("{total_lines} baris · {total_chars} karakter"));

                    if let Some(err_msg) = active_err {
                        ui.label(
                            RichText::new("·")
                                .size(10.5)
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                        ui.label(
                            RichText::new("1 err")
                                .monospace()
                                .size(10.5)
                                .color(Color32::from_rgb(0xF8, 0x71, 0x71)),
                        )
                        .on_hover_text(err_msg);
                    } else if bar_w >= 290.0 {
                        ui.label(
                            RichText::new("·")
                                .size(10.5)
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                        ui.label(
                            RichText::new(format!("{total_chars} kar"))
                                .monospace()
                                .size(10.5)
                                .color(theme::SUBTLE_FOREGROUND),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                                ui.ctx().request_repaint();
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
        });
                },
            );
        },
    );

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
            let items = collect_completions_with_options(&text, start_b, &prefix, input_keys, &node_names, ac_force_open);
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
        d.insert_temp(console_h_id, next_console_h);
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
                                "• `fn init()` berjalan SEKALI saat dokumen dibuka (atau saat tombol Jalankan diklik) — permanen mengatur metadata paket (`rona.package.set`), kanvas (`rona.doc.set`), node (`rona.node`), dan skema input (`rona.input.add(\"key\", {...})`).\n• `fn render()` dipanggil otomatis setiap evaluasi / frame secara dinamis (non-destruktif); baca input via `rona.input(\"key\").value` dan ubah node via `rona.node(\"id\").set({...})`.\n• Tekan `Ctrl+Space` kapan saja untuk memicu autocomplete secara manual.",
                            );

                            doc_heading(ui, "2. API 5 Namespace (rona.*)");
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
        let messy = "fn init(){\nrona.input.add(\"title\", {\nlabel: \"Halo {dunia}\",\ndefault: \"OK\"\n})\n}\n\n\nfn render(){\nvar x = 1\nif (x > 0){\nprint(\"ok\")\n} else {\nprint(\"no\")\n}\n}";
        let expected = "\
fn init() {
    rona.input.add(\"title\", {
        label: \"Halo {dunia}\",
        default: \"OK\"
    })
}

fn render() {
    var x = 1
    if (x > 0) {
        print(\"ok\")
    } else {
        print(\"no\")
    }
}";
        assert_eq!(beautify_rona_script(messy), expected);
        let range_src = "fn render() { for (var item in 1..=total_clip) { print(item) } for (var j in 0 .. 5) { print(j) } }";
        let range_out = beautify_rona_script(range_src);
        assert!(range_out.contains("1..=total_clip"), "inclusive range must not split `..=` with spaces: {range_out}");
        assert!(range_out.contains("0..5"), "exclusive range must stay compact: {range_out}");

        let double_key = r#"rona.input.add("", {
    label: "Test",
    type: "select", options: [""],
    default: ""
})"#;
        let expected_double_key = r#"rona.input.add("", {
    label: "Test",
    type: "select",
    options: [""],
    default: ""
})"#;
        let once = beautify_rona_script(double_key);
        assert_eq!(once, expected_double_key);
        assert_eq!(beautify_rona_script(&once), expected_double_key, "beautifier must be idempotent");

        let inline_obj = r#"fn init(){rona.input.add("k",{label:"Test",type:"select",options:["a","b"],default:"a"})}"#;
        let expected_inline = r#"fn init() {
    rona.input.add("k", {
        label: "Test",
        type: "select",
        options: ["a", "b"],
        default: "a"
    })
}"#;
        assert_eq!(beautify_rona_script(inline_obj), expected_inline);
    }

    #[test]
    fn autocomplete_5ns_exact_match_autohide_comments_and_scope_order() {
        use super::{collect_completions, collect_completions_with_options, current_prefix_bounds};

        let run_at_end = |src: &str, inputs: &[String], nodes: &[String]| {
            let (sb, _, pref) = current_prefix_bounds(src, src.chars().count());
            collect_completions(src, sb, &pref, inputs, nodes)
        };

        // 1. Typing `fn`, `init`, `render` suggests fn init() / fn render() snippets
        let items_fn = run_at_end("fn", &[], &[]);
        assert!(items_fn.iter().any(|i| i.label == "fn init() { ... }"));
        assert!(items_fn.iter().any(|i| i.label == "fn render() { ... }"));

        let items_after_fn = run_at_end("fn re", &[], &[]);
        assert!(items_after_fn.iter().any(|i| i.label == "render()"));

        // 2. Typing `rona.` suggests exactly the 5 clean namespaces
        let items_rona = run_at_end("rona.", &[], &[]);
        let labels: Vec<&str> = items_rona.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, vec!["package", "doc", "node", "input", "asset"]);

        // 3. Scope-aware ordering on `rona.input("title").`:
        let items_init = run_at_end("fn init() {\n    rona.input(\"title\").", &[], &[]);
        assert_eq!(items_init[0].label, "set({ ... })");
        let items_render = run_at_end("fn render() {\n    var x = rona.input(\"title\").", &[], &[]);
        assert_eq!(items_render[0].label, "value");

        // 4. Exact-match auto-hide + Ctrl+Space force_show
        let done_val = "fn render() {\n    var x = rona.input(\"title\").value";
        let (sb_v, _, pref_v) = current_prefix_bounds(done_val, done_val.chars().count());
        assert!(collect_completions(done_val, sb_v, &pref_v, &[], &[]).is_empty());
        assert!(!collect_completions_with_options(done_val, sb_v, &pref_v, &[], &[], true).is_empty());

        let done_type = "fn init() {\n    rona.input.add(\"k\", { type: \"text";
        assert!(run_at_end(done_type, &[], &[]).is_empty());

        // 5. Suppressed inside line & block comments, decimal numbers, and `var ` declarations
        assert!(run_at_end("// rona.input(\"title\").", &[], &[]).is_empty());
        let block_cmt = "/* rona.doc. */";
        assert!(collect_completions(block_cmt, 12, "", &[], &[]).is_empty());
        assert!(run_at_end("var x = 0.", &[], &[]).is_empty(), "decimal 0. must not trigger autocomplete");
        assert!(run_at_end("var x = 123", &[], &[]).is_empty(), "number literal must not trigger autocomplete");
        assert!(run_at_end("var ", &[], &[]).is_empty(), "new var name must not trigger autocomplete");

        // 6. Node Handle ONLY suggests real methods & real Rona schema fields (NO fake top-level x/y/opacity!)
        let items_node = run_at_end("fn render() {\n    rona.node(\"hero\").", &[], &["hero".into()]);
        assert!(items_node.iter().any(|i| i.label == "set({ ... })"));
        assert!(items_node.iter().any(|i| i.label == "placement"));
        assert!(items_node.iter().any(|i| i.label == "style"));
        assert!(!items_node.iter().any(|i| i.label == "x"), "Node handle must not suggest fake top-level .x");
        assert!(!items_node.iter().any(|i| i.label == "opacity"), "Node handle must not suggest fake top-level .opacity");

        // Nested schema path `rona.node("hero").placement.` DOES suggest real `x` & `y`
        let items_place = run_at_end("fn render() {\n    rona.node(\"hero\").placement.", &[], &["hero".into()]);
        assert!(items_place.iter().any(|i| i.label == "x"));
        assert!(items_place.iter().any(|i| i.label == "y"));

        // 7. Dynamic type inference for local variables, loops, list indexing, and object literals!
        let var_inp = "fn render() {\n    var j = rona.input(\"title\")\n    j.";
        let items_var_inp = run_at_end(var_inp, &[], &[]);
        assert!(items_var_inp.iter().any(|i| i.label == "value"));
        assert!(!items_var_inp.iter().any(|i| i.label == "placement"));

        let var_asset = "fn render() {\n    var a = rona.asset(\"clip.mp4\")\n    a.";
        let items_var_asset = run_at_end(var_asset, &[], &[]);
        assert!(items_var_asset.iter().any(|i| i.label == "duration"));
        assert!(!items_var_asset.iter().any(|i| i.label == "placement"));

        let var_prim = "fn render() {\n    var s = rona.input(\"title\").value\n    s.";
        assert!(run_at_end(var_prim, &[], &[]).is_empty(), "primitive var must never suggest Node fields");

        let var_num = "fn render() {\n    var n = 42\n    n.";
        assert!(run_at_end(var_num, &[], &[]).is_empty(), "number var must never suggest Node fields");

        let var_obj = "fn render() {\n    var cfg = { warna: \"#fff\", ukuran: 24 }\n    cfg.";
        let items_obj = run_at_end(var_obj, &[], &[]);
        assert!(items_obj.iter().any(|i| i.label == "warna"));
        assert!(items_obj.iter().any(|i| i.label == "ukuran"));
        assert!(!items_obj.iter().any(|i| i.label == "placement"));

        let for_nodes = "fn render() {\n    var semua = rona.node.list()\n    for (var item in semua) {\n        item.";
        let items_for = run_at_end(for_nodes, &[], &[]);
        assert!(items_for.iter().any(|i| i.label == "set({ ... })"));

        let list_idx = "fn render() {\n    rona.asset.list()[0].";
        let items_idx = run_at_end(list_idx, &[], &[]);
        assert!(items_idx.iter().any(|i| i.label == "duration"));

        // 8. Post-`()` chains: exact return types & zero fake suggestions
        let inp_add_dot = run_at_end("fn init() {\n    rona.input.add(\"title\", {}).", &[], &[]);
        assert!(inp_add_dot.iter().any(|i| i.label == "value"));
        assert!(!inp_add_dot.iter().any(|i| i.label == "placement"));

        let inp_set_dot = run_at_end("fn init() {\n    rona.input(\"title\").set({}).", &[], &[]);
        assert!(inp_set_dot.iter().any(|i| i.label == "value"));
        assert!(!inp_set_dot.iter().any(|i| i.label == "placement"));

        let doc_set_dot = run_at_end("fn init() {\n    rona.doc.set({}).", &[], &[]);
        assert!(doc_set_dot.iter().any(|i| i.label == "width"));
        assert!(!doc_set_dot.iter().any(|i| i.label == "placement"));

        let rem_dot = run_at_end("fn render() {\n    rona.node(\"hero\").remove().", &[], &[]);
        assert!(rem_dot.is_empty(), "remove() returns Bool, not a handle");

        let unknown_fn_dot = run_at_end("fn render() {\n    foo().", &[], &[]);
        assert!(unknown_fn_dot.is_empty(), "unknown foo(). must not suggest Node");

        // 9. Dynamic script-created nodes appear in `rona.node("...")`
        let dyn_node = "fn init() {\n    rona.node.add(\"rect\", { name: \"kartu_promo\" })\n    rona.node(\"kar";
        let items_dyn_node = run_at_end(dyn_node, &[], &[]);
        assert!(items_dyn_node.iter().any(|i| i.label == "kartu_promo"));

        // 10. Live project assets appear in `rona.asset("...")`
        rona_core::set_project_assets(vec![rona_core::ScriptAssetInfo {
            id: "a1".into(),
            name: "logo_rona.png".into(),
            kind: "image".into(),
            width: Some(512),
            height: Some(512),
            duration: None,
        }]);
        let items_asset = run_at_end("fn render() {\n    var a = rona.asset(\"lo", &[], &[]);
        assert!(items_asset.iter().any(|i| i.label == "logo_rona.png"));
        rona_core::set_project_assets(Vec::new());
    }
}
