pub mod import;
pub use import::svg_to_rona;
pub use rona_core::{
    group_local_bounds, new_circle_layer, new_element_layer, new_image_layer, new_page,
    new_polygon_layer, new_rect_layer, new_text_layer, node_bounds as layer_bounds,
    node_fill_hex as layer_fill_hex,
    node_stroke as layer_stroke, page_spec, set_node_fill_hex as set_layer_fill_hex,
    set_node_stroke as set_layer_stroke, InputDef, InputKind, TextDoc, TextSpan,
};
pub use rona_files::{ColorPaletteSpec, CANVAS_PRESETS, COLOR_PALETTES};
pub use rona_files::forma_presets::{builtin_forma_templates, FORMA_TEMPLATE_CATEGORIES};
pub use rona_render::page_to_svg;
use rona_core::{
    evaluate_batch, load_rona, save_rona, CanvasSpec, Length, Rona, RonaBody, RonaError, RonaPackage, RonaTarget, ShapeGeometry, SizeSpec,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;


fn bundle_media_tree_assets(
    node: &mut Rona,
    asset_paths: &HashMap<Uuid, PathBuf>,
    pkg_assets: &mut HashMap<String, Vec<u8>>,
) {
    let mut bundle_ref = |aid: &mut Option<Uuid>, src: &mut rona_core::Bindable<String>| {
        let src_str = src.fallback().to_string();
        let disk_path: Option<PathBuf> = aid
            .and_then(|id| asset_paths.get(&id).cloned())
            .filter(|p| p.is_file())
            .or_else(|| {
                let p = PathBuf::from(&src_str);
                if p.is_file() { Some(p) } else { None }
            });
        let Some(path) = disk_path else {
            return;
        };
        let id = aid.unwrap_or_else(Uuid::new_v4);
        *aid = Some(id);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| "bin".to_string());
        let rel = format!("assets/{id}.{ext}");
        if !pkg_assets.contains_key(&rel) {
            if let Ok(bytes) = std::fs::read(&path) {
                pkg_assets.insert(rel.clone(), bytes);
            } else {
                return;
            }
        }
        *src = rona_core::Bindable::Static(rel);
    };

    match &mut node.body {
        RonaBody::Image { asset_id, src, .. }
        | RonaBody::Video { asset_id, src, .. }
        | RonaBody::Audio { asset_id, src, .. } => {
            bundle_ref(asset_id, src);
        }
        _ => {}
    }
    if let Some(bg) = node.canvas.as_mut().and_then(|c| c.background.as_mut()) {
        match bg {
            rona_core::CanvasBackground::Image { asset_id, src, .. }
            | rona_core::CanvasBackground::Video { asset_id, src, .. } => {
                bundle_ref(asset_id, src);
            }
            _ => {}
        }
    }
    for inp in &mut node.inputs {
        if matches!(inp.kind, rona_core::InputKind::Asset { .. }) {
            if let Some(s) = inp.default_value.as_str() {
                let mut aid = Uuid::parse_str(s).ok();
                let mut bind = rona_core::Bindable::Static(s.to_string());
                bundle_ref(&mut aid, &mut bind);
                let new_s = bind.fallback().to_string();
                if new_s.starts_with("assets/") {
                    inp.default_value = serde_json::Value::String(new_s);
                }
            }
        }
    }
    for ch in &mut node.children {
        bundle_media_tree_assets(ch, asset_paths, pkg_assets);
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormaExportFormat {
    #[default]
    Png,
    Jpeg,
    Svg,
}

impl FormaExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Svg => "svg",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Svg => "SVG",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormaExportScope {
    #[default]
    ActivePage,
    AllPages,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormaExportSettings {
    pub format: FormaExportFormat,
    pub scale: f32,
    pub jpeg_quality: u8,
    pub scope: FormaExportScope,
}

impl Default for FormaExportSettings {
    fn default() -> Self {
        Self {
            format: FormaExportFormat::Png,
            scale: 1.0,
            jpeg_quality: 90,
            scope: FormaExportScope::ActivePage,
        }
    }
}

const FORMA_MAX_HISTORY: usize = 80;
const FORMA_COALESCE_WINDOW: std::time::Duration = std::time::Duration::from_millis(800);

#[derive(Debug, Clone)]
pub struct FormaWorkspace {
    pub root: Rona,
    pub active_page_idx: usize,
    pub selected_layer_id: Option<Uuid>,
    pub selected_layer_ids: Vec<Uuid>,
    pub snap_enabled: bool,
    pub input_values: HashMap<String, serde_json::Value>,
    pub undo_stack: Vec<Rona>,
    pub redo_stack: Vec<Rona>,
    pub undo_labels: Vec<String>,
    pub redo_labels: Vec<String>,
    last_coalesce: Option<(String, std::time::Instant)>,
}

impl Default for FormaWorkspace {
    fn default() -> Self {
        let mut root = Rona::new("Proyek Forma", RonaBody::Empty);
        let page = new_page("Halaman #1", 1080, 1080, "#18181c");
        root.canvas = page.canvas.clone();
        root.children.push(page);
        let input_values = collect_default_inputs(&root, 0);
        Self {
            root,
            active_page_idx: 0,
            selected_layer_id: None,
            selected_layer_ids: Vec::new(),
            snap_enabled: true,
            input_values,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_labels: Vec::new(),
            redo_labels: Vec::new(),
            last_coalesce: None,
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
        self.selected_layer_ids.clear();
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
        self.selected_layer_ids.clear();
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
        self.selected_layer_ids.clear();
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
        self.selected_layer_ids = vec![id];
        Some(id)
    }

    pub fn selected_layer(&self) -> Option<&Rona> {
        fn find_rec(nodes: &[Rona], id: Uuid) -> Option<&Rona> {
            for n in nodes {
                if n.id == id {
                    return Some(n);
                }
                if let Some(hit) = find_rec(&n.children, id) {
                    return Some(hit);
                }
            }
            None
        }
        let id = self.selected_layer_id?;
        find_rec(&self.active_page()?.children, id)
    }

    pub fn selected_layer_mut(&mut self) -> Option<&mut Rona> {
        fn find_mut_rec(nodes: &mut [Rona], id: Uuid) -> Option<&mut Rona> {
            for n in nodes {
                if n.id == id {
                    return Some(n);
                }
                if let Some(hit) = find_mut_rec(&mut n.children, id) {
                    return Some(hit);
                }
            }
            None
        }
        let id = self.selected_layer_id?;
        find_mut_rec(&mut self.active_page_mut()?.children, id)
    }

    pub fn select_single(&mut self, id: Uuid) {
        self.selected_layer_id = Some(id);
        self.selected_layer_ids = vec![id];
    }

    pub fn toggle_select(&mut self, id: Uuid) {
        if let Some(pos) = self.selected_layer_ids.iter().position(|&x| x == id) {
            self.selected_layer_ids.remove(pos);
            self.selected_layer_id = self.selected_layer_ids.last().copied();
        } else {
            if let Some(primary) = self.selected_layer_id {
                if !self.selected_layer_ids.contains(&primary) {
                    self.selected_layer_ids.push(primary);
                }
            }
            self.selected_layer_ids.push(id);
            self.selected_layer_id = Some(id);
        }
    }

    pub fn select_layers(&mut self, ids: Vec<Uuid>) {
        let mut uniq = Vec::with_capacity(ids.len());
        for id in ids {
            if !uniq.contains(&id) {
                uniq.push(id);
            }
        }
        self.selected_layer_id = uniq.last().copied();
        self.selected_layer_ids = uniq;
    }

    pub fn clear_selection(&mut self) {
        self.selected_layer_id = None;
        self.selected_layer_ids.clear();
    }

    pub fn selected_ids(&self) -> Vec<Uuid> {
        let mut out: Vec<Uuid> = Vec::new();
        if let Some(page) = self.active_page() {
            for &id in &self.selected_layer_ids {
                if page.children.iter().any(|l| l.id == id) && !out.contains(&id) {
                    out.push(id);
                }
            }
            if out.is_empty() {
                if let Some(sid) = self.selected_layer_id {
                    out.push(sid);
                }
            }
        }
        out
    }

    pub fn is_layer_selected(&self, id: Uuid) -> bool {
        self.selected_layer_id == Some(id) || self.selected_layer_ids.contains(&id)
    }

    /// Menggabungkan >= 2 layer tingkat atas terpilih menjadi satu grup (`RonaBody::Empty`).
    pub fn group_layers(&mut self, ids: &[Uuid]) -> Option<Uuid> {
        let page = self.active_page_mut()?;
        let mut indices: Vec<usize> = page
            .children
            .iter()
            .enumerate()
            .filter_map(|(idx, l)| ids.contains(&l.id).then_some(idx))
            .collect();
        if indices.len() < 2 {
            return None;
        }
        indices.sort_unstable();

        // Hitung pusat kotak batas gabungan seluruh layer yang akan digrupkan
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &idx in &indices {
            let l = &page.children[idx];
            let (lcx, lcy, hw, hh) = if matches!(l.body, RonaBody::Empty) && !l.children.is_empty()
            {
                if let Some((c0, c1, c2, c3)) = group_local_bounds(l) {
                    (
                        (c0 + c2) * 0.5,
                        (c1 + c3) * 0.5,
                        (c2 - c0) * 0.5,
                        (c3 - c1) * 0.5,
                    )
                } else {
                    (0.0, 0.0, 50.0, 50.0)
                }
            } else {
                let (bw, bh) = layer_bounds(l);
                (0.0, 0.0, bw * 0.5, bh * 0.5)
            };
            let (sin_r, cos_r) = l.placement.rotation.to_radians().sin_cos();
            for (lx, ly) in [
                (lcx - hw, lcy - hh),
                (lcx + hw, lcy - hh),
                (lcx + hw, lcy + hh),
                (lcx - hw, lcy + hh),
            ] {
                let ex = lx * l.placement.scale.x;
                let ey = ly * l.placement.scale.y;
                let wx = l.placement.x_px() + ex * cos_r - ey * sin_r;
                let wy = l.placement.y_px() + ex * sin_r + ey * cos_r;
                min_x = min_x.min(wx);
                min_y = min_y.min(wy);
                max_x = max_x.max(wx);
                max_y = max_y.max(wy);
            }
        }
        let cx = if min_x.is_finite() && max_x.is_finite() {
            (min_x + max_x) * 0.5
        } else {
            0.0
        };
        let cy = if min_y.is_finite() && max_y.is_finite() {
            (min_y + max_y) * 0.5
        } else {
            0.0
        };

        let insert_pos = *indices.last().unwrap() + 1 - indices.len();
        let mut extracted: Vec<Rona> = Vec::with_capacity(indices.len());
        for &idx in indices.iter().rev() {
            extracted.push(page.children.remove(idx));
        }
        extracted.reverse();

        let grouped_ids: std::collections::HashSet<Uuid> = extracted.iter().map(|l| l.id).collect();
        for ch in &mut extracted {
            ch.placement.set_x_px(ch.placement.x_px() - cx);
            ch.placement.set_y_px(ch.placement.y_px() - cy);
            ch.style.masks.retain(|m| {
                m.mask_node_id
                    .is_some_and(|mid| grouped_ids.contains(&mid))
            });
        }
        for sibling in &mut page.children {
            sibling.style.masks.retain(|m| {
                m.mask_node_id
                    .is_none_or(|mid| !grouped_ids.contains(&mid))
            });
        }

        let mut grp = Rona::new("Grup", RonaBody::Empty);
        grp.placement.x = Length::Px(cx);
        grp.placement.y = Length::Px(cy);
        grp.children = extracted;
        let gid = grp.id;
        let clamped_pos = insert_pos.min(page.children.len());
        page.children.insert(clamped_pos, grp);
        Self::sync_clipping_masks(page);
        self.select_single(gid);
        Some(gid)
    }

    /// Memisahkan grup (`RonaBody::Empty`) menjadi layer-layer terpisah pada halaman aktif.
    pub fn ungroup_layer(&mut self, group_id: Uuid) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let Some(pos) = page.children.iter().position(|l| l.id == group_id) else {
            return false;
        };
        if page.children[pos].children.is_empty() {
            return false;
        }
        let grp = page.children.remove(pos);
        let gx = grp.placement.x_px();
        let gy = grp.placement.y_px();
        let gsx = grp.placement.scale.x;
        let gsy = grp.placement.scale.y;
        let grot = grp.placement.rotation;
        let (sin_r, cos_r) = grot.to_radians().sin_cos();
        let mut restored_ids = Vec::with_capacity(grp.children.len());
        for (offset, mut ch) in grp.children.into_iter().enumerate() {
            let lx = ch.placement.x_px() * gsx;
            let ly = ch.placement.y_px() * gsy;
            ch.placement.x = Length::Px(gx + lx * cos_r - ly * sin_r);
            ch.placement.y = Length::Px(gy + lx * sin_r + ly * cos_r);
            ch.placement.scale.x *= gsx;
            ch.placement.scale.y *= gsy;
            ch.placement.rotation += grot;
            restored_ids.push(ch.id);
            page.children.insert(pos + offset, ch);
        }
        Self::sync_clipping_masks(page);
        self.select_layers(restored_ids);
        true
    }

    pub fn duplicate_layers(&mut self, ids: &[Uuid]) -> Vec<Uuid> {
        let Some(page) = self.active_page_mut() else {
            return Vec::new();
        };
        let mut indices: Vec<usize> = page
            .children
            .iter()
            .enumerate()
            .filter_map(|(i, l)| ids.contains(&l.id).then_some(i))
            .collect();
        if indices.is_empty() {
            return Vec::new();
        }
        indices.sort_unstable();
        let mut insert_at = *indices.last().unwrap() + 1;
        let mut new_ids = Vec::with_capacity(indices.len());
        for &idx in &indices {
            let mut dup = page.children[idx].clone();
            dup.id = Uuid::new_v4();
            dup.name = format!("{} (Salinan)", dup.name);
            dup.placement.set_x_px(dup.placement.x_px() + 24.0);
            dup.placement.set_y_px(dup.placement.y_px() + 24.0);
            let nid = dup.id;
            page.children.insert(insert_at, dup);
            insert_at += 1;
            new_ids.push(nid);
        }
        self.select_layers(new_ids.clone());
        new_ids
    }

    pub fn delete_layers(&mut self, ids: &[Uuid]) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let before = page.children.len();
        page.children.retain(|l| !ids.contains(&l.id));
        if page.children.len() != before {
            for sibling in &mut page.children {
                sibling
                    .style
                    .masks
                    .retain(|m| m.mask_node_id.is_none_or(|mid| !ids.contains(&mid)));
            }
            Self::sync_clipping_masks(page);
            self.selected_layer_ids.retain(|id| !ids.contains(id));
            if self.selected_layer_id.is_some_and(|id| ids.contains(&id)) {
                self.selected_layer_id = self.selected_layer_ids.last().copied();
            }
            true
        } else {
            false
        }
    }

    pub fn sync_active_clipping_masks(&mut self) {
        if let Some(page) = self.active_page_mut() {
            Self::sync_clipping_masks(page);
        }
    }

    pub fn duplicate_layer(&mut self, layer_id: Uuid) -> Option<Uuid> {
        let page = self.active_page_mut()?;
        let pos = page.children.iter().position(|l| l.id == layer_id)?;
        let mut dup = page.children[pos].clone();
        dup.id = Uuid::new_v4();
        dup.name = format!("{} (Salinan)", dup.name);
        dup.placement.set_x_px(dup.placement.x_px() + 24.0);
        dup.placement.set_y_px(dup.placement.y_px() + 24.0);
        let new_id = dup.id;
        page.children.insert(pos + 1, dup);
        self.selected_layer_id = Some(new_id);
        self.selected_layer_ids = vec![new_id];
        Some(new_id)
    }

    pub fn delete_layer(&mut self, layer_id: Uuid) -> bool {
        fn remove_rec(nodes: &mut Vec<Rona>, target_id: Uuid) -> bool {
            let before = nodes.len();
            nodes.retain(|l| l.id != target_id);
            if nodes.len() != before {
                return true;
            }
            for n in nodes.iter_mut() {
                if remove_rec(&mut n.children, target_id) {
                    return true;
                }
            }
            false
        }
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        if remove_rec(&mut page.children, layer_id) {
            for sibling in &mut page.children {
                sibling
                    .style
                    .masks
                    .retain(|m| m.mask_node_id != Some(layer_id));
            }
            Self::sync_clipping_masks(page);
            self.selected_layer_ids.retain(|id| *id != layer_id);
            if self.selected_layer_id == Some(layer_id) {
                self.selected_layer_id = self.selected_layer_ids.last().copied();
            }
            true
        } else {
            false
        }
    }

    /// Menjadikan elemen terbawah dari daftar `ids` (>=2 elemen) sebagai dasar Clipping Mask,
    /// lalu menyusun & mengaitkan seluruh elemen terpilih lainnya tepat di atasnya.
    pub fn mask_selected_layers(&mut self, ids: &[Uuid]) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let mut indices: Vec<usize> = page
            .children
            .iter()
            .enumerate()
            .filter_map(|(idx, l)| ids.contains(&l.id).then_some(idx))
            .collect();
        if indices.len() < 2 {
            return false;
        }
        indices.sort_unstable();
        let base_idx = indices[0];
        if matches!(page.children[base_idx].body, RonaBody::Empty) && !page.children[base_idx].children.is_empty()
            || !page.children[base_idx].children.is_empty()
        {
            return false;
        }
        let base_id = page.children[base_idx].id;
        page.children[base_idx]
            .style
            .masks
            .retain(|m| m.mask_node_id.is_none());

        let mut upper: Vec<Rona> = Vec::with_capacity(indices.len() - 1);
        for &idx in indices[1..].iter().rev() {
            upper.push(page.children.remove(idx));
        }
        upper.reverse();
        let insert_base = page
            .children
            .iter()
            .position(|l| l.id == base_id)
            .unwrap_or(0);
        for (off, mut item) in upper.into_iter().enumerate() {
            item.style.masks = vec![rona_core::MaskSpec {
                mask_node_id: Some(base_id),
                kind: rona_core::MaskKind::Alpha,
                mode: rona_core::MaskCombineMode::Add,
                feather: 0.0,
                keep_mask_visible: false,
            }];
            page.children.insert(insert_base + 1 + off, item);
        }
        Self::sync_clipping_masks(page);
        true
    }

    /// Mengatur dimensi geometri nyata layer (Rect/Image/Ellipse/Circle/Polygon → `body`, Text → `placement`).
    pub fn set_layer_geometry_size(
        &mut self,
        layer_id: Uuid,
        width: Option<f32>,
        height: Option<f32>,
    ) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let Some(layer) = page.children.iter_mut().find(|l| l.id == layer_id) else {
            return false;
        };
        match &mut layer.body {
            RonaBody::Shape(ShapeGeometry::Rect { width: bw, height: bh })
            | RonaBody::Image {
                width: bw,
                height: bh,
                ..
            }
            | RonaBody::Video {
                width: bw,
                height: bh,
                ..
            } => {
                if let Some(w) = width {
                    *bw = w.max(1.0);
                }
                if let Some(h) = height {
                    *bh = h.max(1.0);
                }
                layer.placement.width = SizeSpec::AUTO;
                layer.placement.height = SizeSpec::AUTO;
            }
            RonaBody::Shape(ShapeGeometry::Ellipse { rx, ry }) => {
                if let Some(w) = width {
                    *rx = (w * 0.5).max(0.5);
                }
                if let Some(h) = height {
                    *ry = (h * 0.5).max(0.5);
                }
                layer.placement.width = SizeSpec::AUTO;
                layer.placement.height = SizeSpec::AUTO;
            }
            RonaBody::Shape(ShapeGeometry::Circle { radius })
            | RonaBody::Shape(ShapeGeometry::Polygon { radius, .. }) => {
                let d = match (width, height) {
                    (Some(w), Some(h)) => w.max(h),
                    (Some(w), None) => w,
                    (None, Some(h)) => h,
                    (None, None) => *radius * 2.0,
                };
                *radius = (d * 0.5).max(1.0);
                layer.placement.width = SizeSpec::AUTO;
                layer.placement.height = SizeSpec::AUTO;
            }
            _ => {
                layer.placement.set_width_px(width.map(|w| w.max(1.0)));
                layer.placement.set_height_px(height.map(|h| h.max(1.0)));
            }
        }
        true
    }

    /// Menjaga integritas Clipping Mask ala Photoshop:
    /// - Layer paling bawah (`idx == 0`) TIDAK PERNAH boleh menjadi clipping mask.
    /// - Layer yang di-clip selalu mengacu ke layer dasar (unclipped) terdekat di bawahnya.
    fn sync_clipping_masks(page: &mut Rona) {
        let mut current_base_id: Option<Uuid> = None;
        for (idx, layer) in page.children.iter_mut().enumerate() {
            let has_clip_mask = layer.style.masks.iter().any(|m| m.mask_node_id.is_some());
            if idx == 0 || !has_clip_mask {
                if idx == 0 && has_clip_mask {
                    layer.style.masks.retain(|m| m.mask_node_id.is_none());
                }
                current_base_id = Some(layer.id);
            } else if let Some(base_id) = current_base_id {
                for m in &mut layer.style.masks {
                    if m.mask_node_id.is_some() {
                        m.mask_node_id = Some(base_id);
                    }
                }
            } else {
                layer.style.masks.retain(|m| m.mask_node_id.is_none());
                current_base_id = Some(layer.id);
            }
        }
    }

    /// Toggle Clipping Mask 1-klik:
    /// - Jika `layer_id` sedang menjadi anak ter-clip -> lepas dari mask induknya.
    /// - Jika `layer_id` sedang menjadi induk mask (ada layer yang ter-clip padanya) -> lepas semua anak mask-nya.
    /// - Jika `layer_id` layer biasa dan ada layer di bawahnya -> jadikan `layer_id` sebagai
    ///   induk Clipping Mask bagi layer tepat di bawahnya.
    pub fn toggle_clipping_mask(&mut self, layer_id: Uuid) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let Some(idx) = page.children.iter().position(|l| l.id == layer_id) else {
            return false;
        };
        // 1. Jika layer ini adalah anak ter-clip -> lepas dari mask induknya
        if page.children[idx].style.masks.iter().any(|m| m.mask_node_id.is_some()) {
            page.children[idx].style.masks.retain(|m| m.mask_node_id.is_none());
            Self::sync_clipping_masks(page);
            return true;
        }
        // 2. Jika layer ini sedang menjadi induk mask -> lepas semua anak yang ter-clip padanya
        let has_clipped_children = page.children.iter().any(|l| {
            l.style
                .masks
                .iter()
                .any(|m| m.mask_node_id == Some(layer_id))
        });
        if has_clipped_children {
            for l in &mut page.children {
                l.style
                    .masks
                    .retain(|m| m.mask_node_id != Some(layer_id));
            }
            Self::sync_clipping_masks(page);
            return true;
        }
        // 3. Jadikan `layer_id` sebagai induk Clipping Mask untuk layer tepat di bawahnya (`idx - 1`)
        // Grup tidak diperbolehkan menjadi Clipping Mask.
        if idx == 0
            || (matches!(page.children[idx].body, RonaBody::Empty) && !page.children[idx].children.is_empty())
            || !page.children[idx].children.is_empty()
        {
            return false;
        }
        let target_idx = idx - 1;
        // Tukar posisi agar induk mask berada di bawah target dalam urutan render (bawah->atas),
        // sehingga target tampil ter-clip di atas bentuk mask dan tidak tertutup oleh fill mask.
        page.children.swap(target_idx, idx);
        page.children[idx].style.masks = vec![rona_core::MaskSpec {
            mask_node_id: Some(layer_id),
            kind: rona_core::MaskKind::Alpha,
            mode: rona_core::MaskCombineMode::Add,
            feather: 0.0,
            keep_mask_visible: false,
        }];
        Self::sync_clipping_masks(page);
        true
    }

    fn find_group_mut_with_offset<'a>(
        nodes: &'a mut [Rona],
        group_id: Uuid,
        acc_x: f32,
        acc_y: f32,
    ) -> Option<(&'a mut Rona, f32, f32)> {
        for node in nodes {
            let nx = acc_x + node.placement.x_px();
            let ny = acc_y + node.placement.y_px();
            if node.id == group_id {
                let is_group = !node.children.is_empty();
                return if is_group {
                    Some((node, nx, ny))
                } else {
                    None
                };
            }
            if !node.children.is_empty() {
                if let Some(found) =
                    Self::find_group_mut_with_offset(&mut node.children, group_id, nx, ny)
                {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Memindahkan layer top-level `layer_id` masuk ke dalam grup `group_id` (termasuk grup bersarang).
    pub fn add_layer_to_group(&mut self, layer_id: Uuid, group_id: Uuid) -> bool {
        if layer_id == group_id {
            return false;
        }
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let Some(src_idx) = page.children.iter().position(|l| l.id == layer_id) else {
            return false;
        };
        fn contains_id(node: &Rona, target: Uuid) -> bool {
            node.id == target || node.children.iter().any(|c| contains_id(c, target))
        }
        if contains_id(&page.children[src_idx], group_id) {
            return false;
        }
        if Self::find_group_mut_with_offset(&mut page.children, group_id, 0.0, 0.0).is_none() {
            return false;
        }
        let mut item = page.children.remove(src_idx);
        item.style.masks.retain(|m| m.mask_node_id.is_none());
        let Some((grp, gx, gy)) =
            Self::find_group_mut_with_offset(&mut page.children, group_id, 0.0, 0.0)
        else {
            page.children.insert(src_idx, item);
            return false;
        };
        item.placement.set_x_px(item.placement.x_px() - gx);
        item.placement.set_y_px(item.placement.y_px() - gy);
        grp.children.push(item);
        Self::sync_clipping_masks(page);
        self.select_single(layer_id);
        true
    }

    /// Mengaitkan layer `layer_id` agar masuk sebagai anak Clipping Mask milik `mask_id`.
    pub fn clip_layer_to_mask(&mut self, layer_id: Uuid, mask_id: Uuid) -> bool {
        if layer_id == mask_id {
            return false;
        }
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let Some(src_idx) = page.children.iter().position(|l| l.id == layer_id) else {
            return false;
        };
        let Some(mask_cand) = page.children.iter().find(|l| l.id == mask_id) else {
            return false;
        };
        // Grup tidak diperbolehkan menjadi Clipping Mask
        if !mask_cand.children.is_empty() {
            return false;
        }
        let mut item = page.children.remove(src_idx);
        let Some(base_idx) = page.children.iter().position(|l| l.id == mask_id) else {
            return false;
        };
        page.children[base_idx]
            .style
            .masks
            .retain(|m| m.mask_node_id.is_none());
        let mut insert_idx = base_idx + 1;
        while insert_idx < page.children.len()
            && page.children[insert_idx]
                .style
                .masks
                .iter()
                .any(|m| m.mask_node_id == Some(mask_id))
        {
            insert_idx += 1;
        }
        item.style.masks = vec![rona_core::MaskSpec {
            mask_node_id: Some(mask_id),
            kind: rona_core::MaskKind::Alpha,
            mode: rona_core::MaskCombineMode::Add,
            feather: 0.0,
            keep_mask_visible: false,
        }];
        page.children.insert(insert_idx, item);
        Self::sync_clipping_masks(page);
        self.select_single(layer_id);
        true
    }

    fn move_order_recursive(nodes: &mut Vec<Rona>, layer_id: Uuid, delta: isize) -> bool {
        if let Some(idx) = nodes.iter().position(|l| l.id == layer_id) {
            let target = (idx as isize + delta).clamp(0, nodes.len() as isize - 1) as usize;
            if target == idx {
                return false;
            }
            let item = nodes.remove(idx);
            nodes.insert(target, item);
            return true;
        }
        for node in nodes.iter_mut() {
            if !node.children.is_empty()
                && Self::move_order_recursive(&mut node.children, layer_id, delta)
            {
                return true;
            }
        }
        false
    }

    pub fn move_layer_order(&mut self, layer_id: Uuid, delta: isize) -> bool {
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        let moved = Self::move_order_recursive(&mut page.children, layer_id, delta);
        if moved {
            Self::sync_clipping_masks(page);
        }
        moved
    }

    pub fn toggle_layer_visible(&mut self, layer_id: Uuid) -> bool {
        fn toggle_rec(nodes: &mut [Rona], target_id: Uuid) -> bool {
            for n in nodes.iter_mut() {
                if n.id == target_id {
                    n.visible = !n.visible;
                    return true;
                }
                if toggle_rec(&mut n.children, target_id) {
                    return true;
                }
            }
            false
        }
        let Some(page) = self.active_page_mut() else {
            return false;
        };
        toggle_rec(&mut page.children, layer_id)
    }

    pub fn push_undo_labeled(&mut self, label: impl Into<String>) {
        if self.undo_stack.len() >= FORMA_MAX_HISTORY {
            self.undo_stack.remove(0);
            if !self.undo_labels.is_empty() {
                self.undo_labels.remove(0);
            }
        }
        self.undo_stack.push(self.root.clone());
        self.undo_labels.push(label.into());
        self.redo_stack.clear();
        self.redo_labels.clear();
        self.last_coalesce = None;
    }

    /// Menyimpan snapshot dengan penggabungan (coalescing) ala Reel untuk aksi kontinu
    /// (drag posisi/skala/rotasi, slider inspector, mengetik teks, edit titik path).
    pub fn push_undo_coalesced(&mut self, label: impl Into<String>, coalesce_key: &str) {
        let now = std::time::Instant::now();
        if !self.undo_stack.is_empty() {
            if let Some((last_key, last_at)) = &self.last_coalesce {
                if last_key == coalesce_key
                    && now.saturating_duration_since(*last_at) <= FORMA_COALESCE_WINDOW
                {
                    self.last_coalesce = Some((coalesce_key.to_string(), now));
                    self.redo_stack.clear();
                    self.redo_labels.clear();
                    return;
                }
            }
        }
        if self.undo_stack.len() >= FORMA_MAX_HISTORY {
            self.undo_stack.remove(0);
            if !self.undo_labels.is_empty() {
                self.undo_labels.remove(0);
            }
        }
        self.undo_stack.push(self.root.clone());
        self.undo_labels.push(label.into());
        self.redo_stack.clear();
        self.redo_labels.clear();
        self.last_coalesce = Some((coalesce_key.to_string(), now));
    }

    pub fn push_undo(&mut self) {
        self.push_undo_labeled("Perubahan");
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_labels.last().map(|s| s.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_labels.last().map(|s| s.as_str())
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
        let lbl = self
            .undo_labels
            .pop()
            .unwrap_or_else(|| "Perubahan".to_string());
        self.redo_stack.push(self.root.clone());
        self.redo_labels.push(lbl);
        self.root = prev;
        self.last_coalesce = None;
        if self.active_page_idx >= self.root.children.len() {
            self.active_page_idx = self.root.children.len().saturating_sub(1);
        }
        if let Some(sid) = self.selected_layer_id {
            let exists = self
                .active_page()
                .is_some_and(|p| p.children.iter().any(|l| l.id == sid));
            if !exists {
                self.selected_layer_id = None;
        self.selected_layer_ids.clear();
            }
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let lbl = self
            .redo_labels
            .pop()
            .unwrap_or_else(|| "Perubahan".to_string());
        self.undo_stack.push(self.root.clone());
        self.undo_labels.push(lbl);
        self.root = next;
        self.last_coalesce = None;
        if self.active_page_idx >= self.root.children.len() {
            self.active_page_idx = self.root.children.len().saturating_sub(1);
        }
        if let Some(sid) = self.selected_layer_id {
            let exists = self
                .active_page()
                .is_some_and(|p| p.children.iter().any(|l| l.id == sid));
            if !exists {
                self.selected_layer_id = None;
        self.selected_layer_ids.clear();
            }
        }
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
                    RonaBody::Shape(
                        ShapeGeometry::Rect { .. }
                        | ShapeGeometry::Circle { .. }
                        | ShapeGeometry::Polygon { .. },
                    ) => {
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
        self.selected_layer_ids.clear();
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
        self.save_rona_with_targets(path, vec![RonaTarget::from_static("forma")])
            .map(|_| ())
    }

    pub fn save_rona_with_targets(
        &self,
        path: &Path,
        targets: Vec<RonaTarget>,
    ) -> Result<rona_core::RonaManifest, RonaError> {
        self.save_rona_with_assets(path, targets, &HashMap::new())
    }

    pub fn save_rona_with_assets(
        &self,
        path: &Path,
        targets: Vec<RonaTarget>,
        asset_paths: &HashMap<Uuid, PathBuf>,
    ) -> Result<rona_core::RonaManifest, RonaError> {
        let mut save_root = self.root.clone();
        // Sinkronkan input_values aktif ke default_value agar ikut tersimpan di .rona
        for inp in &mut save_root.inputs {
            if let Some(v) = self.input_values.get(&inp.key) {
                inp.default_value = v.clone();
            }
        }
        for page in &mut save_root.children {
            for inp in &mut page.inputs {
                if let Some(v) = self.input_values.get(&inp.key) {
                    inp.default_value = v.clone();
                }
            }
        }
        let mut pkg = RonaPackage::new(save_root);
        pkg.manifest.targets = targets;
        if let Some(page) = self.active_page() {
            if let Some(ref c) = page.canvas {
                pkg.manifest.canvas = c.clone();
            } else {
                let (pw, ph, _) = page_spec(page);
                pkg.manifest.canvas.width = pw;
                pkg.manifest.canvas.height = ph;
            }
        }
        bundle_media_tree_assets(&mut pkg.root, asset_paths, &mut pkg.assets);
        rona_render::FontRegistry::new().bundle_used_fonts(&mut pkg);
        save_rona(path, &pkg)?;
        Ok(pkg.manifest)
    }

    pub fn load_rona(path: &Path) -> Result<Self, RonaError> {
        let pkg = load_rona(path)?;
        let mut root = pkg.root;
        if root.children.is_empty() {
            let (w, h, bg) = page_spec(&root);
            let page = new_page("Halaman #1", w, h, bg);
            root.children.push(page);
        }
        let _ = rona_core::run_script_init(&mut root);
        for page in &mut root.children {
            let _ = rona_core::run_script_init(page);
        }
        let input_values = collect_default_inputs(&root, 0);
        Ok(Self {
            root,
            active_page_idx: 0,
            selected_layer_id: None,
            selected_layer_ids: Vec::new(),
            snap_enabled: true,
            input_values,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_labels: Vec::new(),
            redo_labels: Vec::new(),
            last_coalesce: None,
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
    let eff_bg = inputs
        .get("background")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| s.starts_with('#'))
        .unwrap_or(bg_hex);
    let plan = rona_core::evaluate_rona_with_context(page, 0.0, &inputs, &workspace.root.inputs, workspace.root.script.as_deref());
    let cfg = rona_render::RenderConfig::new(w, h).with_background(eff_bg);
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

/// Mengekspor satu halaman Forma berdasarkan indeks ke format PNG, JPEG, atau SVG dengan skala resolusi.
pub fn export_page_to_path(
    workspace: &FormaWorkspace,
    page_idx: usize,
    settings: FormaExportSettings,
    asset_paths: &HashMap<Uuid, PathBuf>,
    elements: &[RonaPackage],
    output_path: &Path,
) -> Result<(u32, u32), String> {
    let page = workspace
        .pages()
        .get(page_idx)
        .ok_or_else(|| "Halaman tidak ditemukan".to_string())?;
    let (w, h, bg_hex) = page_spec(page);

    let mut inputs = collect_default_inputs(&workspace.root, page_idx);
    for (k, v) in &workspace.input_values {
        inputs.insert(k.clone(), v.clone());
    }
    let plan = rona_core::evaluate_rona_with_context(page, 0.0, &inputs, &workspace.root.inputs, workspace.root.script.as_deref());

    if settings.format == FormaExportFormat::Svg {
        let svg = rona_render::render_plan_to_svg(w, h, Some(bg_hex), &plan, elements);
        std::fs::write(output_path, svg).map_err(|e| format!("Gagal menyimpan SVG: {e}"))?;
        return Ok((w, h));
    }

    let scale = settings.scale.clamp(0.25, 4.0);
    let out_w = ((w as f32 * scale).round() as u32).max(1);
    let out_h = ((h as f32 * scale).round() as u32).max(1);

    let font_bufs = load_workspace_fonts(workspace);
    let font_refs: Vec<&[u8]> = font_bufs.iter().map(|v| v.as_slice()).collect();

    let eff_bg = inputs
        .get("background")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| s.starts_with('#'))
        .unwrap_or(bg_hex);
    let cfg = rona_render::RenderConfig::scaled(w, h, out_w, out_h).with_background(eff_bg);
    let mut render_ctx = rona_render::RenderContext::new_headless(cfg)
        .map_err(|e| format!("Gagal inisialisasi RenderContext headless: {e}"))?;
    let assets = rona_render::AssetStore::empty()
        .with_elements(elements)
        .with_asset_paths(asset_paths)
        .with_custom_fonts(&font_refs);
    let rgba = render_ctx
        .render_to_rgba(&plan, None, &assets)
        .map_err(|e| e.to_string())?;

    match settings.format {
        FormaExportFormat::Png => {
            image::save_buffer(output_path, &rgba, out_w, out_h, image::ColorType::Rgba8)
                .map_err(|e| format!("Gagal menyimpan PNG: {e}"))?;
        }
        FormaExportFormat::Jpeg => {
            let mut rgb = Vec::with_capacity((out_w as usize) * (out_h as usize) * 3);
            for px in rgba.chunks_exact(4) {
                rgb.extend_from_slice(&px[..3]);
            }
            let file = std::fs::File::create(output_path)
                .map_err(|e| format!("Gagal membuat berkas JPEG: {e}"))?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
                file,
                settings.jpeg_quality.clamp(10, 100),
            );
            enc.encode(&rgb, out_w, out_h, image::ExtendedColorType::Rgb8)
                .map_err(|e| format!("Gagal menyimpan JPEG: {e}"))?;
        }
        FormaExportFormat::Svg => unreachable!(),
    }

    Ok((out_w, out_h))
}

/// Mengekspor seluruh halaman dalam proyek Forma ke direktori tujuan sesuai `FormaExportSettings`.
pub fn export_all_pages_to_dir(
    workspace: &FormaWorkspace,
    settings: FormaExportSettings,
    asset_paths: &HashMap<Uuid, PathBuf>,
    elements: &[RonaPackage],
    out_dir: &Path,
) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("Gagal membuat direktori output: {e}"))?;
    let ext = settings.format.extension();
    let mut outputs = Vec::with_capacity(workspace.pages().len());
    for (idx, page) in workspace.pages().iter().enumerate() {
        let safe_name: String = page
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let stem = if safe_name.trim_matches('_').is_empty() {
            format!("halaman_{:02}", idx + 1)
        } else {
            format!("{:02}_{}", idx + 1, safe_name.trim_matches('_'))
        };
        let out_path = out_dir.join(format!("{stem}.{ext}"));
        export_page_to_path(workspace, idx, settings, asset_paths, elements, &out_path)?;
        outputs.push(out_path);
    }
    Ok(outputs)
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

    #[test]
    fn drag_layer_into_group_and_mask_and_move_order() {
        let mut ws = FormaWorkspace::default();
        let a = ws.add_layer(new_rect_layer("Kotak A", 100.0, 100.0, "#ff0000", 0.0)).unwrap();
        let b = ws.add_layer(new_rect_layer("Kotak B", 120.0, 120.0, "#00ff00", 0.0)).unwrap();
        let c = ws.add_layer(new_rect_layer("Kotak C", 80.0, 80.0, "#0000ff", 0.0)).unwrap();
        let d = ws.add_layer(new_rect_layer("Kotak D", 60.0, 60.0, "#ffff00", 0.0)).unwrap();

        let grp = ws.group_layers(&[a, b]).expect("group_layers should succeed");
        assert!(ws.add_layer_to_group(c, grp), "add_layer_to_group should move layer into group");
        let grp_node = ws.active_page().unwrap().children.iter().find(|n| n.id == grp).unwrap();
        assert_eq!(grp_node.children.len(), 3);
        assert!(grp_node.children.iter().any(|ch| ch.id == c));

        // Move child layer order inside group
        let before_idx = grp_node.children.iter().position(|ch| ch.id == a).unwrap();
        assert!(ws.move_layer_order(a, 1));
        let grp_node2 = ws.active_page().unwrap().children.iter().find(|n| n.id == grp).unwrap();
        let after_idx = grp_node2.children.iter().position(|ch| ch.id == a).unwrap();
        assert_eq!(after_idx, before_idx + 1);

        // Grup tidak boleh dijadikan Clipping Mask
        assert!(!ws.clip_layer_to_mask(d, grp), "Group must NOT be usable as a clipping mask");
        assert!(!ws.toggle_clipping_mask(grp), "Group must NOT toggle into a clipping mask");

        // Toggle clipping mask on top non-group layer `top` makes `top` the mask parent for `below`
        let below = ws.add_layer(new_rect_layer("Target Bawah", 100.0, 100.0, "#111111", 0.0)).unwrap();
        let top = ws.add_layer(new_rect_layer("Mask Atas", 80.0, 80.0, "#ffffff", 0.0)).unwrap();
        assert!(ws.toggle_clipping_mask(top), "toggle_clipping_mask on top should make top mask for below");
        let below_node = ws.active_page().unwrap().children.iter().find(|n| n.id == below).unwrap();
        assert!(below_node.style.masks.iter().any(|m| m.mask_node_id == Some(top) && !m.keep_mask_visible));
        // Dragging another layer `d` onto mask parent `top` clips `d` to `top` too
        assert!(ws.clip_layer_to_mask(d, top));
        // Toggle again on mask parent `top` releases `below`
        assert!(ws.toggle_clipping_mask(top));
        let below_node2 = ws.active_page().unwrap().children.iter().find(|n| n.id == below).unwrap();
        assert!(below_node2.style.masks.is_empty());
    }
}
