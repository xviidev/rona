use rona_core::{
    build_caption_clips_from_words, Bindable, CaptionStyle, Paint, Rona, RonaBody, SpanActiveStyle,
    StrokeSpec, WordTimestamp,
};

use crate::ReelWorkspace;

pub const CAPTION_CLIP_PREFIX: &str = "Subtitle: ";

/// Satu entri subtitle (hasil parse SRT/VTT) sebelum dipecah menjadi timestamp per kata.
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
                wrap_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#000000".to_string()),
                    width: 6.5,
                    ..Default::default()
                }),
                y_offset: y_pos,
            },
            Self::CapCutPill => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 58.0,
                font_weight: 800,
                base_fill: Paint::Solid("#FFFFFF".to_string()),
                active_fill: Paint::Solid("#FFFFFF".to_string()),
                active_highlight: Some(Paint::Solid("#6366F1".to_string())),
                active_scale: 1.08,
                wrap_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#09090B".to_string()),
                    width: 4.0,
                    ..Default::default()
                }),
                y_offset: y_pos,
            },
            Self::NeonGreen => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 62.0,
                font_weight: 800,
                base_fill: Paint::Solid("#FFFFFF".to_string()),
                active_fill: Paint::Solid("#22C55E".to_string()),
                active_highlight: None,
                active_scale: 1.12,
                wrap_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#000000".to_string()),
                    width: 5.5,
                    ..Default::default()
                }),
                y_offset: y_pos,
            },
            Self::MinimalClean => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 50.0,
                font_weight: 700,
                base_fill: Paint::Solid("#F4F4F5".to_string()),
                active_fill: Paint::Solid("#FDE047".to_string()),
                active_highlight: None,
                active_scale: 1.04,
                wrap_width: wrap,
                stroke: Some(StrokeSpec {
                    paint: Paint::Solid("#000000B0".to_string()),
                    width: 3.0,
                    ..Default::default()
                }),
                y_offset: y_pos,
            },
            Self::ClassicSubtitle => CaptionStyle {
                font_family: "Segoe UI".to_string(),
                font_size: 44.0,
                font_weight: 600,
                base_fill: Paint::Solid("#FFFFFF".to_string()),
                active_fill: Paint::Solid("#FFFFFF".to_string()),
                active_highlight: Some(Paint::Solid("#000000B8".to_string())),
                active_scale: 1.0,
                wrap_width: wrap,
                stroke: None,
                y_offset: (canvas_h as f32 * 0.36).clamp(140.0, 780.0),
            },
        }
    }
}

/// Mengurai timestamp SRT (`HH:MM:SS,mmm`) atau WebVTT (`HH:MM:SS.mmm` / `MM:SS.mmm`) menjadi detik.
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

/// Mengurai konten berkas `.srt` atau `.vtt` menjadi daftar `CaptionEntry`.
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
        let text = lines[arrow_idx + 1..]
            .join(" ")
            .split_whitespace()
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

/// Otomatis mendeteksi apakah input berupa SRT/VTT atau naskah biasa, lalu mengembalikan `WordTimestamp`.
pub fn parse_input_to_words(
    input: &str,
    start_sec: f64,
    duration_sec: f64,
) -> Vec<WordTimestamp> {
    if input.contains("-->") {
        let entries = parse_srt_or_vtt(input);
        if !entries.is_empty() {
            return entries_to_word_timestamps(&entries);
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

/// Membangun klip subtitle karaoke dari daftar `WordTimestamp` dan menambahkannya ke Track 0 (Overlay/Teks).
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
        let preview = match &clip.body {
            RonaBody::Text(doc) => {
                let txt = doc.plain_text();
                let short: String = txt.chars().take(24).collect();
                short
            }
            _ => String::new(),
        };
        clip.name = format!("{CAPTION_CLIP_PREFIX}{preview}");
    }
    let count = clips.len();
    if let Some(track0) = workspace.track_mut(0) {
        if replace_existing {
            track0.children.retain(|c| !is_caption_clip(c));
        }
        track0.children.extend(clips);
    }
    workspace.recalculate_duration();
    count
}

/// Menerapkan ulang `CaptionStyle` ke seluruh klip subtitle yang ada di Track 0 tanpa mengubah timing kata.
pub fn restyle_caption_clips(workspace: &mut ReelWorkspace, style: &CaptionStyle) -> usize {
    let mut updated = 0usize;
    if let Some(track0) = workspace.track_mut(0) {
        for clip in &mut track0.children {
            if !is_caption_clip(clip) {
                continue;
            }
            clip.placement.y = style.y_offset;
            if let RonaBody::Text(doc) = &mut clip.body {
                doc.font_family = style.font_family.clone();
                doc.font_size = style.font_size;
                doc.font_weight = style.font_weight;
                doc.fill = style.base_fill.clone();
                doc.stroke = style.stroke.clone();
                doc.wrap_width = style.wrap_width;
                for span in &mut doc.spans {
                    if span.timing.is_some() {
                        span.fill = Some(Bindable::static_val(style.base_fill.clone()));
                        span.active_style = Some(SpanActiveStyle {
                            fill: Some(style.active_fill.clone()),
                            highlight: style.active_highlight.clone(),
                            scale: Some(style.active_scale),
                        });
                    }
                }
            }
            updated += 1;
        }
    }
    updated
}

fn format_srt_time(sec: f64) -> String {
    let total_ms = (sec.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

/// Mengekspor seluruh klip subtitle (atau teks) di Track 0 menjadi string format `.srt`.
pub fn export_captions_to_srt(workspace: &ReelWorkspace) -> String {
    let Some(track0) = workspace.track(0) else {
        return String::new();
    };
    let mut clips: Vec<&Rona> = track0
        .children
        .iter()
        .filter(|c| is_caption_clip(c))
        .collect();
    if clips.is_empty() {
        clips = track0
            .children
            .iter()
            .filter(|c| matches!(c.body, RonaBody::Text(_)))
            .collect();
    }
    clips.sort_by(|a, b| a.timing.start.total_cmp(&b.timing.start));

    let mut out = String::new();
    for (idx, clip) in clips.iter().enumerate() {
        let text = match &clip.body {
            RonaBody::Text(doc) => doc.plain_text(),
            _ => continue,
        };
        if text.trim().is_empty() {
            continue;
        }
        let start = clip.timing.start.max(0.0);
        let end = start + crate::clip_duration(clip).max(0.2);
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_time(start),
            format_srt_time(end),
            text.trim()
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
        assert_eq!(entries[1].text, "Subtitle karaoke");

        let words = entries_to_word_timestamps(&entries);
        assert_eq!(words.len(), 5);
        assert_eq!(words[0].word, "Halo");
        assert!((words[2].end_sec - 2.0).abs() < 1e-6);

        let vtt = "WEBVTT\n\n00:01.000 --> 00:02.500\nCepat dan rapi\n";
        let vtt_entries = parse_srt_or_vtt(vtt);
        assert_eq!(vtt_entries.len(), 1);
        assert!((vtt_entries[0].start_sec - 1.0).abs() < 1e-6);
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
