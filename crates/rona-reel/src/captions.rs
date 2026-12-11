use rona_core::{
    build_caption_clips_from_words, Bindable, CaptionStyle, Paint, Rona, RonaBody,
    StrokeSpec, WordTimestamp,
};

use crate::ReelWorkspace;

pub const CAPTION_CLIP_PREFIX: &str = "Subtitle: ";

/// Satu entri subtitle (hasil parse SRT/VTT/ASS) sebelum dipecah menjadi timestamp per kata.
#[derive(Debug, Clone, PartialEq)]
pub struct CaptionEntry {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
}

/// Preset gaya subtitle karaoke ala CapCut / Hormozi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptionPresetKind {
    #[default]
    HormoziPop,
    CapCutPill,
    NeonGreen,
    MinimalClean,
    ClassicSubtitle,
}

impl CaptionPresetKind {
    pub const ALL: [Self; 5] = [
        Self::HormoziPop,
        Self::CapCutPill,
        Self::NeonGreen,
        Self::MinimalClean,
        Self::ClassicSubtitle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::HormoziPop => "Hormozi Pop",
            Self::CapCutPill => "CapCut Pill",
            Self::NeonGreen => "Neon Hijau",
            Self::MinimalClean => "Minimalis",
            Self::ClassicSubtitle => "Klasik Film",
        }
    }

    pub fn style(self, canvas_w: u32, canvas_h: u32) -> CaptionStyle {
        let wrap = Some((canvas_w as f32 * 0.84).max(320.0));
        let y_pos = (canvas_h as f32 * 0.30).clamp(120.0, 720.0);
        match self {
            Self::HormoziPop => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 64.0,
                font_weight: 900,
                base_fill: Paint::Solid("#FFFFFF".to_string()),
                active_fill: Paint::Solid("#FFE600".to_string()),
                active_highlight: None,
                active_scale: 1.15,
                max_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#000000".to_string()),
                    width: 6.5,
                    ..Default::default()
                }),
                y_offset: y_pos,
                ..Default::default()
            },
            Self::CapCutPill => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 58.0,
                font_weight: 800,
                base_fill: Paint::Solid("#FFFFFF".to_string()),
                active_fill: Paint::Solid("#FFFFFF".to_string()),
                active_highlight: Some(Paint::Solid("#6366F1".to_string())),
                active_scale: 1.08,
                max_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#09090B".to_string()),
                    width: 4.0,
                    ..Default::default()
                }),
                y_offset: y_pos,
                ..Default::default()
            },
            Self::NeonGreen => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 62.0,
                font_weight: 800,
                base_fill: Paint::Solid("#FFFFFF".to_string()),
                active_fill: Paint::Solid("#22C55E".to_string()),
                active_highlight: None,
                active_scale: 1.12,
                max_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#000000".to_string()),
                    width: 5.5,
                    ..Default::default()
                }),
                y_offset: y_pos,
                ..Default::default()
            },
            Self::MinimalClean => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 50.0,
                font_weight: 700,
                base_fill: Paint::Solid("#F4F4F5".to_string()),
                active_fill: Paint::Solid("#FDE047".to_string()),
                active_highlight: None,
                active_scale: 1.04,
                max_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#000000B0".to_string()),
                    width: 3.0,
                    ..Default::default()
                }),
                y_offset: y_pos,
                ..Default::default()
            },
            Self::ClassicSubtitle => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 44.0,
                font_weight: 600,
                base_fill: Paint::Solid("#FFFFFF".to_string()),
                active_fill: Paint::Solid("#FFFFFF".to_string()),
                active_highlight: Some(Paint::Solid("#000000B8".to_string())),
                active_scale: 1.0,
                max_width: wrap,
                stroke: None,
                y_offset: (canvas_h as f32 * 0.36).clamp(140.0, 780.0),
                ..Default::default()
            },
        }
    }
}

/// Mengurai timestamp SRT (`HH:MM:SS,mmm`), WebVTT (`HH:MM:SS.mmm` / `MM:SS.mmm`),
/// atau ASS (`H:MM:SS.cc`) menjadi detik.
pub fn parse_timestamp_sec(raw: &str) -> Option<f64> {
    let clean = raw
        .trim()
        .split_whitespace()
        .next()?
        .replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.len() {
        3 => {
            let h: f64 = parts[0].parse().ok()?;
            let m: f64 = parts[1].parse().ok()?;
            let s: f64 = parts[2].parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + s)
        }
        2 => {
            let m: f64 = parts[0].parse().ok()?;
            let s: f64 = parts[1].parse().ok()?;
            Some(m * 60.0 + s)
        }
        _ => None,
    }
}

/// Mengurai satu cue SRT/VTT (termasuk tag timestamp inline WebVTT `<HH:MM:SS.mmm>` dan tag `<c>`/`<i>`)
/// menjadi daftar `WordTimestamp`.
fn parse_vtt_cue_words(start_sec: f64, end_sec: f64, raw_text: &str) -> Vec<WordTimestamp> {
    let mut segments: Vec<(f64, String)> = Vec::new();
    let mut cur_start = start_sec;
    let mut cur_buf = String::new();
    let mut has_inline_ts = false;

    let bytes = raw_text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel_end) = raw_text[i + 1..].find('>') {
                let inner = &raw_text[i + 1..i + 1 + rel_end];
                if let Some(ts) = parse_timestamp_sec(inner) {
                    has_inline_ts = true;
                    let trimmed = cur_buf.trim().to_string();
                    if !trimmed.is_empty() {
                        segments.push((cur_start, trimmed));
                    }
                    cur_buf.clear();
                    cur_start = ts.clamp(start_sec, end_sec);
                }
                // Tag markup VTT/SRT lain (<c>, </c>, <i>, <b>, <v ...>) diabaikan bersih
                i = i + 1 + rel_end + 1;
                continue;
            }
        }
        if let Some(ch) = raw_text[i..].chars().next() {
            cur_buf.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    let tail = cur_buf.trim().to_string();
    if !tail.is_empty() {
        segments.push((cur_start, tail));
    }

    if segments.is_empty() {
        return Vec::new();
    }

    if !has_inline_ts {
        let joined = segments
            .into_iter()
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join(" ");
        return entries_to_word_timestamps(&[CaptionEntry {
            start_sec,
            end_sec,
            text: joined,
        }]);
    }

    let mut out = Vec::new();
    for idx in 0..segments.len() {
        let seg_start = segments[idx].0;
        let seg_end = segments
            .get(idx + 1)
            .map(|(next_t, _)| (*next_t).max(seg_start + 0.04))
            .unwrap_or(end_sec)
            .max(seg_start + 0.04);
        let words: Vec<&str> = segments[idx].1.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        if words.len() == 1 {
            out.push(WordTimestamp {
                word: words[0].to_string(),
                start_sec: seg_start,
                end_sec: seg_end,
            });
        } else {
            out.extend(entries_to_word_timestamps(&[CaptionEntry {
                start_sec: seg_start,
                end_sec: seg_end,
                text: words.join(" "),
            }]));
        }
    }
    out
}

/// Mengurai konten berkas `.srt` atau `.vtt` menjadi daftar `CaptionEntry` (teks bersih tanpa tag markup).
pub fn parse_srt_or_vtt(input: &str) -> Vec<CaptionEntry> {
    let normalized = input
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut out = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() || lines[0].starts_with("WEBVTT") || lines[0].starts_with("NOTE") {
            continue;
        }
        let Some(arrow_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let timing_line = lines[arrow_idx];
        let mut halves = timing_line.split("-->");
        let Some(start_raw) = halves.next() else {
            continue;
        };
        let Some(end_raw) = halves.next() else {
            continue;
        };
        let Some(start_sec) = parse_timestamp_sec(start_raw) else {
            continue;
        };
        let Some(end_sec) = parse_timestamp_sec(end_raw) else {
            continue;
        };
        if end_sec <= start_sec {
            continue;
        }
        let raw_text = lines[arrow_idx + 1..].join(" ");
        let words = parse_vtt_cue_words(start_sec, end_sec, &raw_text);
        let text = words
            .into_iter()
            .map(|w| w.word)
            .collect::<Vec<_>>()
            .join(" ");
        if !text.is_empty() {
            out.push(CaptionEntry {
                start_sec,
                end_sec,
                text,
            });
        }
    }
    out
}

/// Mengurai konten `.srt` atau `.vtt` langsung menjadi `WordTimestamp` dengan mempertahankan
/// timestamp per-kata inline WebVTT (`<00:00:01.200>`) bila tersedia.
pub fn parse_srt_or_vtt_words(input: &str) -> Vec<WordTimestamp> {
    let normalized = input
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut out = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() || lines[0].starts_with("WEBVTT") || lines[0].starts_with("NOTE") {
            continue;
        }
        let Some(arrow_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let timing_line = lines[arrow_idx];
        let mut halves = timing_line.split("-->");
        let Some(start_raw) = halves.next() else {
            continue;
        };
        let Some(end_raw) = halves.next() else {
            continue;
        };
        let Some(start_sec) = parse_timestamp_sec(start_raw) else {
            continue;
        };
        let Some(end_sec) = parse_timestamp_sec(end_raw) else {
            continue;
        };
        if end_sec <= start_sec {
            continue;
        }
        let raw_text = lines[arrow_idx + 1..].join(" ");
        out.extend(parse_vtt_cue_words(start_sec, end_sec, &raw_text));
    }
    out
}

/// Ekstrak durasi karaoke (detik) atau offset absolut `\kt` dari blok override ASS `{...}`.
/// Mengembalikan `(karaoke_dur_sec, karaoke_abs_offset_sec)`.
fn parse_ass_override_karaoke(block: &str) -> (Option<f64>, Option<f64>) {
    let mut dur_sec: Option<f64> = None;
    let mut kt_sec: Option<f64> = None;

    for tag in block.split('\\').skip(1) {
        let (kind, rest) = if let Some(r) = tag.strip_prefix("kf") {
            ("dur", r)
        } else if let Some(r) = tag.strip_prefix("ko") {
            ("dur", r)
        } else if let Some(r) = tag.strip_prefix("kt") {
            ("kt", r)
        } else if let Some(r) = tag.strip_prefix('k') {
            ("dur", r)
        } else if let Some(r) = tag.strip_prefix('K') {
            ("dur", r)
        } else {
            continue;
        };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(cs) = digits.parse::<f64>() {
            match kind {
                "dur" => dur_sec = Some(cs * 0.01),
                "kt" => kt_sec = Some(cs * 0.01),
                _ => {}
            }
        }
    }
    (dur_sec, kt_sec)
}

/// Mengurai satu baris teks `Dialogue:` ASS beserta tag karaoke `\k`/`\kf`/`\ko`/`\K`/`\kt`
/// menjadi daftar `WordTimestamp`.
fn parse_ass_dialogue_words(start_sec: f64, end_sec: f64, raw_text: &str) -> Vec<WordTimestamp> {
    // Ganti newline/non-breaking space ASS dengan spasi biasa
    let cleaned_newlines = raw_text
        .replace("\\N", " ")
        .replace("\\n", " ")
        .replace("\\h", " ");

    // Pecah menjadi token (karaoke_dur, kt_offset, teks_polos)
    struct AssToken {
        dur: Option<f64>,
        kt: Option<f64>,
        text: String,
    }
    let mut tokens: Vec<AssToken> = Vec::new();
    let mut cur_dur: Option<f64> = None;
    let mut cur_kt: Option<f64> = None;
    let mut cur_text = String::new();
    let mut has_karaoke = false;

    let bytes = cleaned_newlines.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(rel_end) = cleaned_newlines[i + 1..].find('}') {
                let inner = &cleaned_newlines[i + 1..i + 1 + rel_end];
                let (k_dur, k_kt) = parse_ass_override_karaoke(inner);
                if k_dur.is_some() || k_kt.is_some() {
                    has_karaoke = true;
                    if !cur_text.is_empty() || cur_dur.is_some() || cur_kt.is_some() {
                        tokens.push(AssToken {
                            dur: cur_dur,
                            kt: cur_kt,
                            text: std::mem::take(&mut cur_text),
                        });
                    }
                    cur_dur = k_dur;
                    cur_kt = k_kt;
                }
                i = i + 1 + rel_end + 1;
                continue;
            }
        }
        if let Some(ch) = cleaned_newlines[i..].chars().next() {
            cur_text.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    if !cur_text.is_empty() || cur_dur.is_some() || cur_kt.is_some() {
        tokens.push(AssToken {
            dur: cur_dur,
            kt: cur_kt,
            text: cur_text,
        });
    }

    if !has_karaoke {
        let plain = tokens
            .into_iter()
            .map(|t| t.text)
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if plain.is_empty() {
            return Vec::new();
        }
        return entries_to_word_timestamps(&[CaptionEntry {
            start_sec,
            end_sec,
            text: plain,
        }]);
    }

    // Gabungkan suku kata yang menyambung dalam satu kata (tanpa spasi di batas token)
    let mut out: Vec<WordTimestamp> = Vec::new();
    let mut cursor = start_sec;
    let mut prev_ended_with_space = true;

    for tok in tokens {
        if let Some(kt) = tok.kt {
            cursor = (start_sec + kt).clamp(start_sec, end_sec);
        }
        let tok_start = cursor;
        let tok_end = match tok.dur {
            Some(d) => (cursor + d).min(end_sec).max(tok_start),
            None => tok_start,
        };
        cursor = tok_end;

        if tok.text.is_empty() {
            continue;
        }

        let starts_with_space = tok.text.chars().next().is_some_and(char::is_whitespace);
        let ends_with_space = tok.text.chars().last().is_some_and(char::is_whitespace);
        let parts: Vec<&str> = tok.text.split_whitespace().collect();
        if parts.is_empty() {
            prev_ended_with_space = true;
            continue;
        }

        let span_end = tok_end.max(tok_start + 0.04);
        if parts.len() == 1 {
            if !prev_ended_with_space && !starts_with_space {
                if let Some(last) = out.last_mut() {
                    last.word.push_str(parts[0]);
                    last.end_sec = last.end_sec.max(span_end);
                    prev_ended_with_space = ends_with_space;
                    continue;
                }
            }
            out.push(WordTimestamp {
                word: parts[0].to_string(),
                start_sec: tok_start,
                end_sec: span_end,
            });
        } else {
            let sub_words = entries_to_word_timestamps(&[CaptionEntry {
                start_sec: tok_start,
                end_sec: span_end,
                text: parts.join(" "),
            }]);
            for (idx, sw) in sub_words.into_iter().enumerate() {
                if idx == 0 && !prev_ended_with_space && !starts_with_space {
                    if let Some(last) = out.last_mut() {
                        last.word.push_str(&sw.word);
                        last.end_sec = last.end_sec.max(sw.end_sec);
                        continue;
                    }
                }
                out.push(sw);
            }
        }
        prev_ended_with_space = ends_with_space;
    }

    out
}

/// Mengurai konten berkas `.ass` / `.ssa` (Advanced SubStation Alpha) menjadi `WordTimestamp`
/// dengan dukungan penuh tag karaoke `\k`, `\kf`, `\ko`, `\K`, dan `\kt`.
pub fn parse_ass_to_words(input: &str) -> Vec<WordTimestamp> {
    let normalized = input
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut in_events = false;
    let mut start_idx: usize = 1;
    let mut end_idx: usize = 2;
    let mut text_idx: usize = 9;
    let mut out = Vec::new();

    for raw_line in normalized.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_events = line.eq_ignore_ascii_case("[Events]");
            continue;
        }
        if in_events {
            if let Some(fmt) = line.strip_prefix("Format:") {
                for (idx, col) in fmt.split(',').enumerate() {
                    match col.trim().to_ascii_lowercase().as_str() {
                        "start" => start_idx = idx,
                        "end" => end_idx = idx,
                        "text" => text_idx = idx,
                        _ => {}
                    }
                }
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("Dialogue:") {
            let fields: Vec<&str> = rest.splitn(text_idx + 1, ',').collect();
            if fields.len() <= text_idx {
                continue;
            }
            let Some(start_sec) = parse_timestamp_sec(fields[start_idx]) else {
                continue;
            };
            let Some(end_sec) = parse_timestamp_sec(fields[end_idx]) else {
                continue;
            };
            if end_sec <= start_sec {
                continue;
            }
            out.extend(parse_ass_dialogue_words(start_sec, end_sec, fields[text_idx]));
        }
    }

    out
}

/// Mendeteksi otomatis format berkas subtitle (`.ass`/`.ssa`, `.vtt` dengan/tanpa timestamp per kata,
/// atau `.srt`) dan mengembalikannya sebagai `WordTimestamp`.
pub fn parse_subtitle_to_words(input: &str) -> Vec<WordTimestamp> {
    if input.contains("Dialogue:") || input.contains("[Events]") {
        let ass = parse_ass_to_words(input);
        if !ass.is_empty() {
            return ass;
        }
    }
    if input.contains("-->") {
        return parse_srt_or_vtt_words(input);
    }
    Vec::new()
}

/// Memecah daftar `CaptionEntry` menjadi `WordTimestamp` berbobot panjang karakter untuk karaoke.
pub fn entries_to_word_timestamps(entries: &[CaptionEntry]) -> Vec<WordTimestamp> {
    let mut out = Vec::new();
    for entry in entries {
        let words: Vec<&str> = entry.text.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        let total_dur = (entry.end_sec - entry.start_sec).max(0.1);
        let total_weight: f64 = words
            .iter()
            .map(|w| (w.chars().count().max(2)) as f64)
            .sum();
        let mut cursor = entry.start_sec;
        for (i, w) in words.iter().enumerate() {
            let weight = (w.chars().count().max(2)) as f64;
            let end = if i + 1 == words.len() {
                entry.end_sec
            } else {
                cursor + total_dur * (weight / total_weight)
            };
            out.push(WordTimestamp {
                word: (*w).to_string(),
                start_sec: cursor,
                end_sec: end.max(cursor + 0.04),
            });
            cursor = end;
        }
    }
    out
}

/// Mengubah teks naskah biasa menjadi `WordTimestamp` karaoke mulai dari `start_sec` selama `duration_sec`.
pub fn script_to_word_timestamps(
    script: &str,
    start_sec: f64,
    duration_sec: f64,
) -> Vec<WordTimestamp> {
    let words: Vec<&str> = script.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let start = start_sec.max(0.0);
    let dur = duration_sec.max((words.len() as f64) * 0.15);
    entries_to_word_timestamps(&[CaptionEntry {
        start_sec: start,
        end_sec: start + dur,
        text: words.join(" "),
    }])
}

/// Otomatis mendeteksi apakah input berupa ASS, SRT/VTT, atau naskah biasa, lalu mengembalikan `WordTimestamp`.
pub fn parse_input_to_words(
    input: &str,
    start_sec: f64,
    duration_sec: f64,
) -> Vec<WordTimestamp> {
    if input.contains("Dialogue:") || input.contains("[Events]") || input.contains("-->") {
        let sub_words = parse_subtitle_to_words(input);
        if !sub_words.is_empty() {
            return sub_words;
        }
    }
    script_to_word_timestamps(input, start_sec, duration_sec)
}

/// Mengecek apakah sebuah klip merupakan klip subtitle/caption yang dihasilkan generator karaoke.
pub fn is_caption_clip(clip: &Rona) -> bool {
    if clip.name.starts_with(CAPTION_CLIP_PREFIX) || clip.name.starts_with("Caption ") {
        return true;
    }
    matches!(&clip.body, RonaBody::Text(doc) if doc.spans.iter().any(|s| s.timing.is_some()))
}

/// Menambahkan (atau mengganti) klip-klip subtitle karaoke ke Track 0 (Elemen/Teks) pada `ReelWorkspace`.
pub fn apply_caption_clips(
    workspace: &mut ReelWorkspace,
    words: &[WordTimestamp],
    style: &CaptionStyle,
    max_words_per_clip: usize,
    replace_existing: bool,
) -> usize {
    let mut clips = build_caption_clips_from_words(words, style, max_words_per_clip.max(1));
    if clips.is_empty() {
        return 0;
    }
    for clip in &mut clips {
        let preview: String = match &clip.body {
            RonaBody::Text(doc) => doc
                .plain_text()
                .chars()
                .take(26)
                .collect::<String>()
                .trim()
                .to_string(),
            _ => clip.name.clone(),
        };
        clip.name = format!("{CAPTION_CLIP_PREFIX}{preview}");
    }
    let count = clips.len();
    let target_idx = workspace
        .primary_overlay_track_idx()
        .unwrap_or_else(|| workspace.add_track("Overlay", crate::TrackKind::Text));
    if let Some(track0) = workspace.track_mut(target_idx) {
        if replace_existing {
            track0.children.retain(|c| {
                !is_caption_clip(c)
                    && !(crate::is_compound_clip(c)
                        && !c.children.is_empty()
                        && c.children.iter().all(is_caption_clip))
            });
        }
        let min_start = clips
            .iter()
            .map(|c| c.timing.start)
            .fold(f64::INFINITY, f64::min)
            .max(0.0);
        let max_end = clips
            .iter()
            .map(|c| c.timing.start + crate::clip_duration(c))
            .fold(min_start + 0.2, f64::max);
        let mut children = Vec::with_capacity(clips.len());
        for mut c in clips {
            c.timing.start = (c.timing.start - min_start).max(0.0);
            children.push(c);
        }
        let mut comp = Rona::new(rona_core::RonaKind::Group, "Subtitle", RonaBody::Empty)
            .with_timing(rona_core::RonaTiming {
                start: min_start,
                duration: Some((max_end - min_start).max(0.2)),
                ..Default::default()
            });
        comp.children = children;
        track0.children.push(comp);
    }
    workspace.recalculate_duration();
    count
}

/// Menerapkan ulang `CaptionStyle` ke seluruh klip subtitle yang ada di Track 0 tanpa mengubah timing kata.
pub fn restyle_caption_clips(workspace: &mut ReelWorkspace, style: &CaptionStyle) -> usize {
    let mut updated = 0usize;
    for track0 in &mut workspace.root.children {
        if crate::track_kind(track0) != crate::TrackKind::Text {
            continue;
        }
        fn apply_style_recursive(nodes: &mut [Rona], style: &CaptionStyle, updated: &mut usize) {
            let resolved_active = style.resolved_active_style();
            for clip in nodes {
                if crate::is_compound_clip(clip) {
                    apply_style_recursive(&mut clip.children, style, updated);
                    continue;
                }
                if !is_caption_clip(clip) {
                    continue;
                }
                clip.placement.y = style.y_offset;
                clip.style.drop_shadows = style.drop_shadows.clone();
                if let RonaBody::Text(doc) = &mut clip.body {
                    doc.font_family = style.font_family.clone();
                    doc.font_size = style.font_size;
                    doc.font_weight = style.font_weight;
                    doc.italic = style.italic;
                    doc.letter_spacing = style.letter_spacing;
                    doc.line_height = style.line_height;
                    doc.align = style.align;
                    doc.text_transform = style.text_transform;
                    doc.fill = style.base_fill.clone();
                    doc.stroke = style.stroke.clone();
                    doc.background = style.background.clone();
                    clip.placement.width = style.max_width;
                    for span in &mut doc.spans {
                        span.fill = Some(Bindable::Static(style.base_fill.clone()));
                        if span.timing.is_some() {
                            span.active_style = Some(resolved_active.clone());
                        } else {
                            span.active_style = None;
                        }
                    }
                    *updated += 1;
                }
            }
        }
        apply_style_recursive(&mut track0.children, style, &mut updated);
    }
    updated
}

fn format_srt_time(sec: f64) -> String {
    let total_ms = (sec.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

/// Mengekspor seluruh klip subtitle (atau teks) di Track 0 menjadi string format `.srt`.
pub fn export_captions_to_srt(workspace: &ReelWorkspace) -> String {
    let mut items: Vec<(f64, f64, String)> = Vec::new();
    fn collect_srt(nodes: &[Rona], base_start: f64, out: &mut Vec<(f64, f64, String)>) {
        for c in nodes {
            if crate::is_compound_clip(c) {
                collect_srt(&c.children, base_start + c.timing.start, out);
                continue;
            }
            if !is_caption_clip(c) {
                continue;
            }
            if let RonaBody::Text(doc) = &c.body {
                let text = doc.plain_text().trim().to_string();
                if !text.is_empty() {
                    let start = base_start + c.timing.start;
                    let end = start + crate::clip_duration(c);
                    out.push((start, end, text));
                }
            }
        }
    }
    for tr in workspace
        .tracks()
        .iter()
        .filter(|t| crate::track_kind(t) == crate::TrackKind::Text)
    {
        collect_srt(&tr.children, 0.0, &mut items);
    }
    items.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut out = String::new();
    for (idx, (start, end, text)) in items.into_iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_time(start),
            format_srt_time(end),
            text
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt_and_vtt_into_karaoke_words() {
        let srt = "1\n00:00:00,500 --> 00:00:02,000\nHalo dunia Rona\n\n2\n00:00:02,200 --> 00:00:03,500\nSubtitle karaoke\n";
        let entries = parse_srt_or_vtt(srt);
        assert_eq!(entries.len(), 2);
        assert!((entries[0].start_sec - 0.5).abs() < 1e-6);
        assert!((entries[0].end_sec - 2.0).abs() < 1e-6);
        let words = entries_to_word_timestamps(&entries);
        assert_eq!(words.len(), 5);
        assert_eq!(words[0].word, "Halo");
        assert_eq!(words[4].word, "karaoke");

        let vtt = "WEBVTT\n\n00:01.000 --> 00:02.500\nCepat dan rapi\n";
        let vtt_entries = parse_srt_or_vtt(vtt);
        assert_eq!(vtt_entries.len(), 1);
        assert!((vtt_entries[0].start_sec - 1.0).abs() < 1e-6);
    }

    #[test]
    fn parses_vtt_inline_per_word_timestamps() {
        let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nHalo <00:00:01.400><c>dunia</c> <00:00:02.200><c.yellow>Rona</c>\n";
        let words = parse_subtitle_to_words(vtt);
        assert_eq!(words.len(), 3);
        assert_eq!(words[0].word, "Halo");
        assert!((words[0].start_sec - 1.0).abs() < 1e-6);
        assert!((words[0].end_sec - 1.4).abs() < 1e-6);
        assert_eq!(words[1].word, "dunia");
        assert!((words[1].start_sec - 1.4).abs() < 1e-6);
        assert!((words[1].end_sec - 2.2).abs() < 1e-6);
        assert_eq!(words[2].word, "Rona");
        assert!((words[2].start_sec - 2.2).abs() < 1e-6);
        assert!((words[2].end_sec - 3.0).abs() < 1e-6);
    }

    #[test]
    fn parses_ass_dialogue_with_karaoke_tags_and_plain_fallback() {
        let ass = "\
[Script Info]
Title: Test

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,{\\k50}Ha{\\k30}lo {\\kf70}dunia {\\ko50}Rona
Dialogue: 0,0:00:03.50,0:00:05.00,Default,,0,0,0,,{\\an8}Baris satu\\NBaris, dua
";
        let words = parse_input_to_words(ass, 0.0, 5.0);
        assert_eq!(words.len(), 7);
        // Suku kata Ha + lo digabung menjadi satu kata "Halo" dengan total 0.80 dtk (1.00..1.80)
        assert_eq!(words[0].word, "Halo");
        assert!((words[0].start_sec - 1.0).abs() < 1e-6);
        assert!((words[0].end_sec - 1.8).abs() < 1e-6);
        assert_eq!(words[1].word, "dunia");
        assert!((words[1].start_sec - 1.8).abs() < 1e-6);
        assert!((words[1].end_sec - 2.5).abs() < 1e-6);
        assert_eq!(words[2].word, "Rona");
        assert!((words[2].start_sec - 2.5).abs() < 1e-6);
        assert!((words[2].end_sec - 3.0).abs() < 1e-6);
        // Baris tanpa tag karaoke tetap dibersihkan override-nya & koma di teks terjaga
        assert_eq!(words[3].word, "Baris");
        assert_eq!(words[5].word, "Baris,");
        assert_eq!(words[6].word, "dua");
    }

    #[test]
    fn apply_restyle_and_export_srt_roundtrip() {
        let mut ws = ReelWorkspace::default();
        let words = script_to_word_timestamps("Satu dua tiga empat lima enam", 0.0, 3.0);
        let style = CaptionPresetKind::HormoziPop.style(1080, 1920);
        let count = apply_caption_clips(&mut ws, &words, &style, 3, true);
        assert_eq!(count, 2);

        let pill_style = CaptionPresetKind::CapCutPill.style(1080, 1920);
        let restyled = restyle_caption_clips(&mut ws, &pill_style);
        assert_eq!(restyled, 2);

        let srt = export_captions_to_srt(&ws);
        assert!(srt.contains("-->"));
        assert!(srt.contains("Satu dua tiga"));
        assert!(srt.contains("empat lima enam"));
    }
}
