pub use rona_core::{
    new_circle_layer, new_element_layer, new_image_layer, new_page, new_polygon_layer,
    new_rect_layer, new_text_layer, node_bounds as layer_bounds, node_fill_hex as layer_fill_hex,
    node_stroke as layer_stroke, page_spec, set_node_fill_hex as set_layer_fill_hex,
    set_node_stroke as set_layer_stroke, ColorPaletteSpec, InputDef, InputKind, TextDoc, TextSpan,
    CANVAS_PRESETS, COLOR_PALETTES,
};
pub use rona_render::page_to_svg;
use rona_core::{
    evaluate_batch, evaluate_rona, load_rona, save_rona, CanvasSpec, Rona, RonaBody, RonaError,
    RonaKind, RonaManifest, RonaPackage, RonaTarget,
};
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
        background: Some(rona_core::CanvasBackground::solid(background)),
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

/// Kumpulan template desain Forma bawaan sebagai paket `.rona` (`RonaPackage`).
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

fn collect_default_inputs(
    root: &Rona,
    active_page_idx: usize,
) -> HashMap<String, serde_json::Value> {
    let mut map = HashMap::new();
    for inp in &root.inputs {
        map.insert(inp.key.clone(), inp.default_value.clone());
    }
    if let Some(page) = root.children.get(active_page_idx) {
        for inp in &page.inputs {
            map.insert(inp.key.clone(), inp.default_value.clone());
        }
    }
    map
}

fn load_workspace_fonts(workspace: &FormaWorkspace) -> Vec<Vec<u8>> {
    workspace
        .root
        .fonts
        .iter()
        .filter_map(|f| {
            if !f.rel_path.is_empty() {
                if let Ok(bytes) = std::fs::read(&f.rel_path) {
                    return Some(bytes);
                }
            }
            rona_render::FontRegistry::new().load_font_family_bytes(&f.family, f.weight >= 600, f.italic)
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct FormaWorkspace {
    pub root: Rona,
    pub active_page_idx: usize,
    pub selected_layer_id: Option<Uuid>,
    pub snap_enabled: bool,
    pub input_values: HashMap<String, serde_json::Value>,
    pub undo_stack: Vec<Rona>,
    pub redo_stack: Vec<Rona>,
}

impl Default for FormaWorkspace {
    fn default() -> Self {
        let mut root = Rona::new(RonaKind::Project, "Proyek Forma", RonaBody::Empty);
        let page = new_page("Halaman #1", 1080, 1080, "#18181c");
        root.canvas = page.canvas.clone();
        root.children.push(page);
        let input_values = collect_default_inputs(&root, 0);
        Self {
            root,
            active_page_idx: 0,
            selected_layer_id: None,
            snap_enabled: true,
            input_values,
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
        let bg = rona_core::CanvasBackground::solid(bg_hex);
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
                    RonaBody::Text(_) => set_layer_fill_hex(layer, pal.text),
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
            page.inputs = pkg.root.inputs.clone();
            page.children = layers;
        }
        for inp in &pkg.root.inputs {
            self.input_values
                .entry(inp.key.clone())
                .or_insert_with(|| inp.default_value.clone());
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

    pub fn save_rona(&self, path: &Path) -> Result<(), RonaError> {
        let mut pkg = RonaPackage::new(self.root.clone());
        pkg.manifest.targets = vec![RonaTarget::Forma];
        rona_render::FontRegistry::new().bundle_used_fonts(&mut pkg);
        save_rona(path, &pkg)
    }

    pub fn load_rona(path: &Path) -> Result<Self, RonaError> {
        let pkg = load_rona(path)?;
        let mut root = pkg.root;
        if root.children.is_empty() {
            let (w, h, bg) = page_spec(&root);
            let page = new_page("Halaman #1", w, h, bg);
            root.children.push(page);
        }
        let input_values = collect_default_inputs(&root, 0);
        Ok(Self {
            root,
            active_page_idx: 0,
            selected_layer_id: None,
            snap_enabled: true,
            input_values,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        })
    }

    /// Menetapkan nilai input template (mis. `nama`, `tanggal`, `warna_aksen`) pada workspace Forma.
    pub fn set_input_value(&mut self, key: impl Into<String>, value: serde_json::Value) {
        self.input_values.insert(key.into(), value);
    }

    /// Menggabungkan nilai default `InputDef` dari `root.inputs` dan halaman aktif dengan override `self.input_values`.
    pub fn effective_inputs(&self) -> HashMap<String, serde_json::Value> {
        let mut merged = collect_default_inputs(&self.root, self.active_page_idx);
        for (k, v) in &self.input_values {
            merged.insert(k.clone(), v.clone());
        }
        merged
    }

    /// Merender halaman aktif secara massal (mis. template sertifikat/kartu dari baris CSV/JSON)
    /// menjadi `N` file PNG menggunakan `rona_core::evaluate_batch` dan `RenderContext::new_headless()`.
    pub fn export_batch_png(
        &self,
        rows: &[HashMap<String, serde_json::Value>],
        out_dir: &Path,
        prefix: &str,
    ) -> Result<Vec<PathBuf>, String> {
        let page = self
            .active_page()
            .ok_or_else(|| "Tidak ada halaman aktif".to_string())?;
        let (w, h, bg_hex) = page_spec(page);

        std::fs::create_dir_all(out_dir)
            .map_err(|e| format!("Gagal membuat direktori output: {e}"))?;

        let base_inputs = self.effective_inputs();
        let merged_rows: Vec<HashMap<String, serde_json::Value>> = rows
            .iter()
            .map(|row| {
                let mut merged = base_inputs.clone();
                for (k, v) in row {
                    merged.insert(k.clone(), v.clone());
                }
                merged
            })
            .collect();

        let plans = evaluate_batch(page, 0.0, &merged_rows);
        let font_bufs = load_workspace_fonts(self);
        let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();

        let cfg = rona_render::RenderConfig::new(w, h).with_background(bg_hex);
        let mut render_ctx = rona_render::RenderContext::new_headless(cfg)
            .map_err(|e| format!("Gagal inisialisasi RenderContext headless: {e}"))?;
        let assets = rona_render::AssetStore::empty().with_custom_fonts(&font_refs);
        let safe_prefix = if prefix.trim().is_empty() {
            "page"
        } else {
            prefix.trim()
        };

        let mut outputs = Vec::with_capacity(plans.len());
        for (idx, plan) in plans.iter().enumerate() {
            let rgba = render_ctx
                .render_to_rgba(plan, None, &assets)
                .map_err(|e| format!("Gagal render batch item #{}: {e}", idx + 1))?;

            let out_path = out_dir.join(format!("{safe_prefix}_{:04}.png", idx + 1));
            image::save_buffer(&out_path, &rgba, w, h, image::ColorType::Rgba8)
                .map_err(|e| format!("Gagal menyimpan PNG batch #{}: {e}", idx + 1))?;
            outputs.push(out_path);
        }

        Ok(outputs)
    }
}

/// Mengekspor halaman aktif Forma ke file PNG melalui `evaluate_rona` + `rona-render`.
pub fn export_active_page_png(
    workspace: &FormaWorkspace,
    asset_paths: &HashMap<Uuid, PathBuf>,
    elements: &[RonaPackage],
    output_path: &Path,
) -> Result<(u32, u32), String> {
    let page = workspace
        .active_page()
        .ok_or_else(|| "Tidak ada halaman aktif".to_string())?;
    let (w, h, bg_hex) = page_spec(page);

    let font_bufs = load_workspace_fonts(workspace);
    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();

    let inputs = workspace.effective_inputs();
    let plan = evaluate_rona(page, 0.0, &inputs);
    let cfg = rona_render::RenderConfig::new(w, h).with_background(bg_hex);
    let mut render_ctx = rona_render::RenderContext::new_headless(cfg)
        .map_err(|e| format!("Gagal inisialisasi RenderContext headless: {e}"))?;
    let assets = rona_render::AssetStore::empty()
        .with_elements(elements)
        .with_asset_paths(asset_paths)
        .with_custom_fonts(&font_refs);
    let rgba = render_ctx
        .render_to_rgba(&plan, None, &assets)
        .map_err(|e| e.to_string())?;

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

        let rona_path = std::env::temp_dir().join(format!("forma_test_{}.rona", Uuid::new_v4()));
        ws.save_rona(&rona_path).expect("save_rona should succeed");
        let loaded = FormaWorkspace::load_rona(&rona_path).expect("load_rona should succeed");
        let _ = std::fs::remove_file(&rona_path);
        assert_eq!(loaded.active_page().unwrap().children.len(), 2);

        let png_path = std::env::temp_dir().join(format!("forma_test_{}.png", Uuid::new_v4()));
        let (w, h) = export_active_page_png(&ws, &HashMap::new(), &[], &png_path)
            .expect("export PNG should succeed");
        assert_eq!((w, h), (1080, 1080));
        assert!(std::fs::metadata(&png_path).unwrap().len() > 1000);
        let _ = std::fs::remove_file(&png_path);
    }

    #[test]
    fn forma_effective_inputs_and_batch_evaluation() {
        let mut ws = FormaWorkspace::default();
        ws.root.inputs.push(InputDef {
            key: "org".to_string(),
            label: "Organisasi".to_string(),
            kind: InputKind::Text,
            default_value: serde_json::json!("Rona Studio"),
            group: None,
            description: None,
        });
        ws.active_page_mut().unwrap().inputs.push(InputDef {
            key: "recipient".to_string(),
            label: "Penerima".to_string(),
            kind: InputKind::Text,
            default_value: serde_json::json!("Peserta"),
            group: None,
            description: None,
        });
        ws.add_layer(new_text_layer(
            "Sertifikat",
            "{{recipient}} - {{org}}",
            48.0,
            "#ffffff",
            700,
        ));

        ws.set_input_value("org", serde_json::json!("Rona Academy"));
        let eff = ws.effective_inputs();
        assert_eq!(eff.get("org").and_then(|v| v.as_str()), Some("Rona Academy"));
        assert_eq!(eff.get("recipient").and_then(|v| v.as_str()), Some("Peserta"));

        let page = ws.active_page().unwrap();
        let rows = vec![
            HashMap::from([
                ("recipient".to_string(), serde_json::json!("Alya")),
                ("org".to_string(), serde_json::json!("Rona Academy")),
            ]),
            HashMap::from([
                ("recipient".to_string(), serde_json::json!("Budi")),
                ("org".to_string(), serde_json::json!("Rona Academy")),
            ]),
        ];
        let plans = evaluate_batch(page, 0.0, &rows);
        assert_eq!(plans.len(), 2);
        fn first_text(plan: &rona_core::RenderPlan) -> Option<&rona_core::ResolvedTextDoc> {
            plan.items.iter().find_map(|item| match &item.body {
                rona_core::ResolvedNodeBody::Text(doc) => Some(doc),
                _ => None,
            })
        }
        let doc0 = first_text(&plans[0]).expect("Expected ResolvedNodeBody::Text");
        assert_eq!(doc0.plain_text(), "Alya - Rona Academy");
        let doc1 = first_text(&plans[1]).expect("Expected ResolvedNodeBody::Text");
        assert_eq!(doc1.plain_text(), "Budi - Rona Academy");
    }
}
