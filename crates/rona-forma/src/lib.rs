pub use rona_core::rona::{
    new_circle_layer, new_element_layer, new_image_layer, new_page, new_polygon_layer,
    new_rect_layer, new_text_layer, node_bounds as layer_bounds, node_fill_hex as layer_fill_hex,
    node_stroke as layer_stroke, page_spec, page_to_svg, set_node_fill_hex as set_layer_fill_hex,
    set_node_stroke as set_layer_stroke, ColorPaletteSpec, CANVAS_PRESETS, COLOR_PALETTES,
};
use rona_core::rona::{
    load_rnf, save_rnf, CanvasSpec, Paint, Rona, RonaBody, RonaKind, RonaManifest, RonaPackage,
};
use rona_core::RonaError;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn build_forma_template_package(
    name: &str,
    category: &str,
    width: u32,
    height: u32,
    background: &str,
    accent: &str,
) -> RonaPackage {
    let text_col = if background == "#f5f0e8" {
        "#1c1917"
    } else {
        "#ffffff"
    };
    let sub_col = if background == "#f5f0e8" {
        "#57534e"
    } else {
        "#d4d4d8"
    };

    let mut root = Rona::new(RonaKind::Template, name, RonaBody::Empty).with_canvas(CanvasSpec {
        width,
        height,
        fps: 30,
        background: Some(Paint::Solid(background.to_string())),
    });

    let mut badge = new_rect_layer("Badge Aksen", 280.0, 56.0, accent, 28.0);
    badge.placement.y = -(height as f32 * 0.34);
    root.children.push(badge);

    let mut tag = new_text_layer("Kategori", category.to_uppercase(), 26.0, "#18181b", 700);
    tag.placement.y = -(height as f32 * 0.34);
    root.children.push(tag);

    let mut title = new_text_layer("Judul Template", name.to_uppercase(), 86.0, text_col, 800);
    title.placement.y = -(height as f32 * 0.14);
    root.children.push(title);

    let mut card = new_rect_layer(
        "Kartu Konten",
        width as f32 * 0.76,
        height as f32 * 0.36,
        accent,
        32.0,
    );
    card.placement.y = height as f32 * 0.12;
    card.style.opacity = 0.22;
    root.children.push(card);

    let mut sub = new_text_layer(
        "Subjudul",
        "Sesuaikan teks, warna, & foto katalog di sini",
        34.0,
        sub_col,
        500,
    );
    sub.placement.y = height as f32 * 0.36;
    root.children.push(sub);

    let mut manifest = RonaManifest::from_root(&root);
    manifest.category = category.to_string();
    manifest.description = format!("{width}×{height} • {category}");

    RonaPackage {
        manifest,
        root,
        assets: HashMap::new(),
        thumbnail_png: None,
    }
}

/// Kumpulan template desain Forma bawaan sebagai paket `.rnf` (`RonaPackage`).
pub fn builtin_forma_templates() -> Vec<RonaPackage> {
    vec![
        build_forma_template_package("Editorial Look", "Konten", 1080, 1350, "#161616", "#f5b33d"),
        build_forma_template_package("Product Cover", "Produk", 1080, 1080, "#181b3a", "#a5b4fc"),
        build_forma_template_package("Promo & CTA", "Produk", 1080, 1080, "#2f1727", "#f4a6c8"),
        build_forma_template_package("Ranked List", "Konten", 1080, 1350, "#132b24", "#b8d9a0"),
        build_forma_template_package("TikTok / Reel Cover", "Konten", 1080, 1920, "#102a36", "#7dd3fc"),
        build_forma_template_package("Minimalis Kertas", "Produk", 1080, 1080, "#f5f0e8", "#9d6747"),
    ]
}

#[derive(Debug, Clone)]
pub struct FormaWorkspace {
    pub root: Rona,
    pub active_page_idx: usize,
    pub selected_layer_id: Option<Uuid>,
    pub snap_enabled: bool,
    pub undo_stack: Vec<Rona>,
    pub redo_stack: Vec<Rona>,
}

impl Default for FormaWorkspace {
    fn default() -> Self {
        let mut root = Rona::new(RonaKind::Project, "Proyek Forma", RonaBody::Empty);
        let page = new_page("Halaman #1", 1080, 1080, "#18181c");
        root.canvas = page.canvas.clone();
        root.children.push(page);
        Self {
            root,
            active_page_idx: 0,
            selected_layer_id: None,
            snap_enabled: true,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }
}

impl FormaWorkspace {
    pub fn pages(&self) -> &[Rona] {
        &self.root.children
    }

    pub fn active_page(&self) -> Option<&Rona> {
        self.root.children.get(self.active_page_idx)
    }

    pub fn active_page_mut(&mut self) -> Option<&mut Rona> {
        self.root.children.get_mut(self.active_page_idx)
    }

    pub fn add_page(
        &mut self,
        name: impl Into<String>,
        width: u32,
        height: u32,
        bg_hex: impl Into<String>,
    ) -> Uuid {
        let page = new_page(name, width, height, bg_hex);
        let id = page.id;
        self.root.children.push(page);
        self.active_page_idx = self.root.children.len().saturating_sub(1);
        self.selected_layer_id = None;
        id
    }

    pub fn duplicate_active_page(&mut self) -> Option<Uuid> {
        let page = self.active_page()?.clone();
        let mut dup = page;
        dup.id = Uuid::new_v4();
        dup.name = format!("{} (Salinan)", dup.name);
        for layer in &mut dup.children {
            layer.id = Uuid::new_v4();
        }
        let id = dup.id;
        let insert_idx = (self.active_page_idx + 1).min(self.root.children.len());
        self.root.children.insert(insert_idx, dup);
        self.active_page_idx = insert_idx;
        self.selected_layer_id = None;
        Some(id)
    }

    pub fn delete_page(&mut self, idx: usize) -> bool {
        if self.root.children.len() <= 1 || idx >= self.root.children.len() {
            return false;
        }
        self.root.children.remove(idx);
        if self.active_page_idx >= self.root.children.len() {
            self.active_page_idx = self.root.children.len() - 1;
        }
        self.selected_layer_id = None;
        true
    }

    pub fn set_page_spec(&mut self, width: u32, height: u32, bg_hex: impl Into<String>) {
        let bg = Paint::Solid(bg_hex.into());
        if let Some(page) = self.active_page_mut() {
            page.canvas = Some(CanvasSpec {
                width: width.max(64),
                height: height.max(64),
                fps: 30,
                background: Some(bg.clone()),
            });
        }
        self.root.canvas = Some(CanvasSpec {
            width: width.max(64),
            height: height.max(64),
            fps: 30,
            background: Some(bg),
        });
    }

    pub fn add_layer(&mut self, layer: Rona) -> Option<Uuid> {
        let id = layer.id;
        let page = self.active_page_mut()?;
        page.children.push(layer);
        self.selected_layer_id = Some(id);
        Some(id)
    }

    pub fn selected_layer(&self) -> Option<&Rona> {
        let id = self.selected_layer_id?;
        self.active_page()?.children.iter().find(|l| l.id == id)
    }

    pub fn selected_layer_mut(&mut self) -> Option<&mut Rona> {
        let id = self.selected_layer_id?;
        self.active_page_mut()?
            .children
            .iter_mut()
            .find(|l| l.id == id)
    }

    pub fn duplicate_layer(&mut self, layer_id: Uuid) -> Option<Uuid> {
        let page = self.active_page_mut()?;
        let pos = page.children.iter().position(|l| l.id == layer_id)?;
        let mut dup = page.children[pos].clone();
        dup.id = Uuid::new_v4();
        dup.name = format!("{} (Salinan)", dup.name);
        dup.placement.x += 24.0;
        dup.placement.y += 24.0;
        let new_id = dup.id;
        page.children.insert(pos + 1, dup);
        self.selected_layer_id = Some(new_id);
        Some(new_id)
    }

    pub fn delete_layer(&mut self, layer_id: Uuid) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let before = page.children.len();
        page.children.retain(|l| l.id != layer_id);
        if page.children.len() != before {
            if self.selected_layer_id == Some(layer_id) {
                self.selected_layer_id = None;
            }
            true
        } else {
            false
        }
    }

    pub fn move_layer_order(&mut self, layer_id: Uuid, delta: isize) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let Some(idx) = page.children.iter().position(|l| l.id == layer_id) else {
            return false;
        };
        let target = (idx as isize + delta).clamp(0, page.children.len() as isize - 1) as usize;
        if target == idx {
            return false;
        }
        let item = page.children.remove(idx);
        page.children.insert(target, item);
        true
    }

    pub fn toggle_layer_visible(&mut self, layer_id: Uuid) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        if let Some(layer) = page.children.iter_mut().find(|l| l.id == layer_id) {
            layer.timing.visible = !layer.timing.visible;
            true
        } else {
            false
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= 40 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.root.clone());
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.root.clone());
        self.root = prev;
        if self.active_page_idx >= self.root.children.len() {
            self.active_page_idx = self.root.children.len().saturating_sub(1);
        }
        self.selected_layer_id = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.root.clone());
        self.root = next;
        if self.active_page_idx >= self.root.children.len() {
            self.active_page_idx = self.root.children.len().saturating_sub(1);
        }
        self.selected_layer_id = None;
        true
    }

    pub fn apply_palette(&mut self, palette_id: &str) -> bool {
        let Some(pal) = COLOR_PALETTES.iter().find(|p| p.id == palette_id) else {
            return false;
        };
        self.push_undo();
        let (w, h, _) = self
            .active_page()
            .map(page_spec)
            .unwrap_or((1080, 1080, "#161616"));
        self.set_page_spec(w, h, pal.background);
        if let Some(page) = self.active_page_mut() {
            for layer in &mut page.children {
                match &layer.body {
                    RonaBody::Text { .. } => set_layer_fill_hex(layer, pal.text),
                    RonaBody::Rect { .. } | RonaBody::Circle { .. } | RonaBody::Polygon { .. } => {
                        set_layer_fill_hex(layer, pal.accent)
                    }
                    _ => {}
                }
            }
        }
        true
    }

    pub fn apply_template_package(&mut self, pkg: &RonaPackage) -> bool {
        self.push_undo();
        let (w, h, bg) = page_spec(&pkg.root);
        let mut layers: Vec<Rona> = pkg.root.children.clone();
        for layer in &mut layers {
            layer.id = Uuid::new_v4();
        }
        self.set_page_spec(w, h, bg);
        if let Some(page) = self.active_page_mut() {
            page.name = pkg.root.name.clone();
            page.children = layers;
        }
        for font in &pkg.root.fonts {
            if !self.root.fonts.iter().any(|f| f.family == font.family) {
                self.root.fonts.push(font.clone());
            }
        }
        self.selected_layer_id = None;
        true
    }

    pub fn apply_template(&mut self, template_name_or_id: &str) -> bool {
        let templates = builtin_forma_templates();
        let Some(pkg) = templates.iter().find(|t| {
            t.root.name == template_name_or_id || t.manifest.id.to_string() == template_name_or_id
        }) else {
            return false;
        };
        self.apply_template_package(pkg)
    }

    pub fn save_rnf(&self, path: &Path) -> Result<(), RonaError> {
        let pkg = RonaPackage::new(self.root.clone());
        save_rnf(path, &pkg)
    }

    pub fn load_rnf(path: &Path) -> Result<Self, RonaError> {
        let pkg = load_rnf(path)?;
        let mut root = pkg.root;
        if root.children.is_empty() {
            let (w, h, bg) = page_spec(&root);
            let page = new_page("Halaman #1", w, h, bg);
            root.children.push(page);
        }
        Ok(Self {
            root,
            active_page_idx: 0,
            selected_layer_id: None,
            snap_enabled: true,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        })
    }
}

/// Mengekspor halaman aktif Forma ke file PNG menggunakan `page_to_svg` (`rona-core`) + `resvg` + `image`.
pub fn export_active_page_png(
    workspace: &FormaWorkspace,
    asset_paths: &HashMap<Uuid, PathBuf>,
    elements: &[RonaPackage],
    output_path: &Path,
) -> Result<(u32, u32), String> {
    use resvg::usvg::{TreeParsing, TreeTextToPath};

    let page = workspace
        .active_page()
        .ok_or_else(|| "Tidak ada halaman aktif".to_string())?;
    let (w, h, _) = page_spec(page);
    let cx = w as f32 * 0.5;
    let cy = h as f32 * 0.5;

    let full_svg = page_to_svg(page, elements);
    let mut fontdb = resvg::usvg::fontdb::Database::new();
    fontdb.load_system_fonts();
    let mut utree = resvg::usvg::Tree::from_str(&full_svg, &resvg::usvg::Options::default())
        .map_err(|e| format!("Gagal parsing SVG Forma: {e}"))?;
    utree.convert_text(&fontdb);
    let rtree = resvg::Tree::from_usvg(&utree);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| "Gagal alokasi buffer gambar".to_string())?;
    rtree.render(resvg::tiny_skia::Transform::default(), &mut pixmap.as_mut());

    let mut rgba = pixmap.take();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }

    for layer in &page.children {
        if !layer.timing.visible {
            continue;
        }
        if let RonaBody::Image {
            asset_id: Some(aid),
            ..
        } = &layer.body
        {
            if let Some(path) = asset_paths.get(aid) {
                if let Ok(img) = image::open(path) {
                    let (bw, bh) = layer_bounds(layer);
                    let tw = (bw * layer.placement.scale_x.abs()).round().max(1.0) as u32;
                    let th = (bh * layer.placement.scale_y.abs()).round().max(1.0) as u32;
                    let resized = img
                        .resize_exact(tw, th, image::imageops::FilterType::Triangle)
                        .to_rgba8();
                    let x0 = (cx + layer.placement.x - tw as f32 * 0.5).round() as i32;
                    let y0 = (cy + layer.placement.y - th as f32 * 0.5).round() as i32;
                    let op = layer.style.opacity.clamp(0.0, 1.0);
                    for sy in 0..th as i32 {
                        let dy = y0 + sy;
                        if dy < 0 || dy >= h as i32 {
                            continue;
                        }
                        for sx in 0..tw as i32 {
                            let dx = x0 + sx;
                            if dx < 0 || dx >= w as i32 {
                                continue;
                            }
                            let sp = resized.get_pixel(sx as u32, sy as u32);
                            let sa = (sp[3] as f32 / 255.0) * op;
                            if sa <= 0.004 {
                                continue;
                            }
                            let idx = ((dy as usize) * (w as usize) + (dx as usize)) * 4;
                            let inv = 1.0 - sa;
                            rgba[idx] = (sp[0] as f32 * sa + rgba[idx] as f32 * inv) as u8;
                            rgba[idx + 1] = (sp[1] as f32 * sa + rgba[idx + 1] as f32 * inv) as u8;
                            rgba[idx + 2] = (sp[2] as f32 * sa + rgba[idx + 2] as f32 * inv) as u8;
                            rgba[idx + 3] = 255;
                        }
                    }
                }
            }
        }
    }

    image::save_buffer(output_path, &rgba, w, h, image::ColorType::Rgba8)
        .map_err(|e| format!("Gagal menyimpan PNG: {e}"))?;

    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forma_rona_native_lifecycle_and_png_export() {
        let mut ws = FormaWorkspace::default();
        assert_eq!(ws.pages().len(), 1);

        let rect_id = ws
            .add_layer(new_rect_layer("Kartu", 400.0, 240.0, "#6366f1", 24.0))
            .unwrap();
        let txt_id = ws
            .add_layer(new_text_layer("Judul", "Halo Forma", 64.0, "#ffffff", 700))
            .unwrap();
        assert_eq!(ws.active_page().unwrap().children.len(), 2);

        assert!(ws.move_layer_order(rect_id, 1));
        assert_eq!(ws.active_page().unwrap().children[1].id, rect_id);

        let dup_id = ws.duplicate_layer(txt_id).unwrap();
        assert_eq!(ws.active_page().unwrap().children.len(), 3);
        assert!(ws.delete_layer(dup_id));

        let rnf_path = std::env::temp_dir().join(format!("forma_test_{}.rnf", Uuid::new_v4()));
        ws.save_rnf(&rnf_path).expect("save_rnf should succeed");
        let loaded = FormaWorkspace::load_rnf(&rnf_path).expect("load_rnf should succeed");
        let _ = std::fs::remove_file(&rnf_path);
        assert_eq!(loaded.active_page().unwrap().children.len(), 2);

        let png_path = std::env::temp_dir().join(format!("forma_test_{}.png", Uuid::new_v4()));
        let (w, h) = export_active_page_png(&ws, &HashMap::new(), &[], &png_path)
            .expect("export PNG should succeed");
        assert_eq!((w, h), (1080, 1080));
        assert!(std::fs::metadata(&png_path).unwrap().len() > 1000);
        let _ = std::fs::remove_file(&png_path);
    }
}
