use cosmic_text::{
    Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, Style, SwashCache, Weight,
    Wrap,
};
use rona_core::TextAlign;
use std::sync::{Mutex, OnceLock};

/// Metrik satu baris teks hasil shaping `cosmic-text`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextLineMetrics {
    pub width: f32,
    pub height: f32,
    pub line_top: f32,
}

/// Metrik keseluruhan blok teks hasil shaping `cosmic-text`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLayoutMetrics {
    pub width: f32,
    pub height: f32,
    pub lines: Vec<TextLineMetrics>,
    pub line_texts: Vec<String>,
}

/// Spesifikasi gaya teks untuk pengukuran, hit-testing, dan rasterisasi RGBA8.
#[derive(Debug, Clone)]
pub struct TextStyleSpec<'a> {
    pub text: &'a str,
    pub font_family: &'a str,
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub align: TextAlign,
    pub wrap_width: Option<f32>,
    pub color_rgba: [u8; 4],
}

pub struct TextRenderer {
    pub font_system: FontSystem,
    pub swash_cache: SwashCache,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextRenderer {
    pub fn new() -> Self {
        let mut font_system = FontSystem::new();
        #[cfg(target_os = "android")]
        for dir in ["/system/fonts", "/product/fonts", "/data/fonts"] {
            let p = std::path::Path::new(dir);
            if p.is_dir() {
                font_system.db_mut().load_fonts_dir(p);
            }
        }
        Self {
            font_system,
            swash_cache: SwashCache::new(),
        }
    }

    /// Instance global `TextRenderer` bersama untuk `rona-render` dan UI.
    pub fn shared() -> &'static Mutex<Self> {
        static INSTANCE: OnceLock<Mutex<TextRenderer>> = OnceLock::new();
        INSTANCE.get_or_init(|| Mutex::new(Self::new()))
    }

    /// Memuat byte file font kustom (`.ttf` / `.otf`) ke `FontSystem`.
    pub fn load_font_bytes(&mut self, bytes: &[u8]) {
        self.font_system.db_mut().load_font_data(bytes.to_vec());
    }

    fn build_buffer(&mut self, spec: &TextStyleSpec<'_>) -> Buffer {
        let fs = spec.font_size.max(1.0);
        let lh = fs * spec.line_height.clamp(0.7, 3.0);
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(fs, lh));

        let wrap = if spec.wrap_width.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        };
        buffer.set_wrap(&mut self.font_system, wrap);
        buffer.set_size(&mut self.font_system, spec.wrap_width, None);

        let family = {
            let trimmed = spec.font_family.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Default") {
                Family::SansSerif
            } else {
                Family::Name(trimmed)
            }
        };
        let attrs = Attrs::new()
            .family(family)
            .weight(Weight(spec.font_weight.clamp(100, 900)))
            .style(if spec.italic {
                Style::Italic
            } else {
                Style::Normal
            });

        let align = match spec.align {
            TextAlign::Left => Some(Align::Left),
            TextAlign::Center => Some(Align::Center),
            TextAlign::Right => Some(Align::Right),
            TextAlign::Justify => Some(Align::Justified),
        };

        buffer.set_rich_text(
            &mut self.font_system,
            [(spec.text, attrs)],
            attrs,
            Shaping::Advanced,
        );
        for line in &mut buffer.lines {
            line.set_align(align);
        }
        buffer.shape_until_scroll(&mut self.font_system, true);
        buffer
    }

    fn collect_metrics(buffer: &Buffer, fallback_lh: f32) -> TextLayoutMetrics {
        let mut lines = Vec::new();
        let mut line_texts = Vec::new();
        let mut max_w = 0.0_f32;
        let mut max_h = 0.0_f32;
        for run in buffer.layout_runs() {
            max_w = max_w.max(run.line_w);
            max_h = max_h.max(run.line_top + run.line_height);
            lines.push(TextLineMetrics {
                width: run.line_w,
                height: run.line_height,
                line_top: run.line_top,
            });
            line_texts.push(run.text.to_string());
        }
        if lines.is_empty() {
            max_h = fallback_lh;
        }
        TextLayoutMetrics {
            width: max_w,
            height: max_h,
            lines,
            line_texts,
        }
    }

    /// Mengukur dimensi blok teks dan lebar/tinggi tiap baris secara eksak.
    pub fn measure_text(&mut self, spec: &TextStyleSpec<'_>) -> TextLayoutMetrics {
        let fallback_lh = spec.font_size.max(1.0) * spec.line_height.clamp(0.7, 3.0);
        let buffer = self.build_buffer(spec);
        Self::collect_metrics(&buffer, fallback_lh)
    }

    /// Memetakan posisi lokal `(x, y)` ke byte index karakter untuk inline text editing.
    pub fn hit_test(&mut self, spec: &TextStyleSpec<'_>, x: f32, y: f32) -> Option<usize> {
        let buffer = self.build_buffer(spec);
        buffer.hit(x, y).map(|cursor| cursor.index)
    }

    /// Merasterisasi teks ke buffer RGBA8 berukuran `(out_w, out_h)` dengan padding `(pad_x, pad_y)`.
    pub fn render_text_rgba(
        &mut self,
        spec: &TextStyleSpec<'_>,
        pad_x: f32,
        pad_y: f32,
    ) -> (u32, u32, Vec<u8>, TextLayoutMetrics) {
        let fallback_lh = spec.font_size.max(1.0) * spec.line_height.clamp(0.7, 3.0);
        let mut buffer = self.build_buffer(spec);
        let metrics = Self::collect_metrics(&buffer, fallback_lh);

        let content_w = metrics.width.max(1.0);
        let content_h = metrics.height.max(fallback_lh);
        let out_w = (content_w + pad_x * 2.0).ceil().max(1.0) as u32;
        let out_h = (content_h + pad_y * 2.0).ceil().max(1.0) as u32;

        // Pastikan buffer width cocok agar alignment Center/Right terpusat di dalam `content_w`
        if spec.wrap_width.is_none() {
            buffer.set_size(&mut self.font_system, Some(content_w), None);
            buffer.shape_until_scroll(&mut self.font_system, true);
        }

        let mut rgba = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
        let [cr, cg, cb, ca] = spec.color_rgba;
        let base_color = Color::rgba(cr, cg, cb, ca);
        let ox = pad_x.round() as i32;
        let oy = pad_y.round() as i32;

        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            base_color,
            |gx, gy, gw, gh, color| {
                let a = color.a() as f32 / 255.0;
                if a <= 0.002 {
                    return;
                }
                let (sr, sg, sb) = (color.r() as f32, color.g() as f32, color.b() as f32);
                for dy in 0..gh as i32 {
                    let py = oy + gy + dy;
                    if py < 0 || py >= out_h as i32 {
                        continue;
                    }
                    for dx in 0..gw as i32 {
                        let px = ox + gx + dx;
                        if px < 0 || px >= out_w as i32 {
                            continue;
                        }
                        let idx = ((py as usize) * (out_w as usize) + (px as usize)) * 4;
                        let inv = 1.0 - a;
                        rgba[idx] = (sr * a + rgba[idx] as f32 * inv).round() as u8;
                        rgba[idx + 1] = (sg * a + rgba[idx + 1] as f32 * inv).round() as u8;
                        rgba[idx + 2] = (sb * a + rgba[idx + 2] as f32 * inv).round() as u8;
                        rgba[idx + 3] = (rgba[idx + 3] as f32 + a * 255.0 * (1.0 - rgba[idx + 3] as f32 / 255.0))
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            },
        );

        (out_w, out_h, rgba, metrics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_and_rasterize_text_works() {
        let mut tr = TextRenderer::new();
        let spec = TextStyleSpec {
            text: "AB\nABCDE",
            font_family: "Default",
            font_size: 32.0,
            line_height: 1.2,
            font_weight: 700,
            italic: false,
            align: TextAlign::Center,
            wrap_width: None,
            color_rgba: [255, 255, 255, 255],
        };
        let (w, h, rgba, metrics) = tr.render_text_rgba(&spec, 8.0, 4.0);
        assert_eq!(metrics.lines.len(), 2);
        assert!(metrics.lines[1].width >= metrics.lines[0].width);
        assert!(w > 16 && h > 8);
        assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
    }
}
