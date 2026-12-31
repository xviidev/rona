#![recursion_limit = "512"]

//! `rona-studio` — Satu codebase bersama untuk logika editor **Evetry Studio**
//! (Desktop Tauri v2 & Web Browser WASM).
//!
//! Seluruh mutasi scene, node patching (termasuk rich `text_spans`, stroke, shadow,
//! mask, warp, animasi), manajemen keyframe, timeline/split/group/reorder, serialisasi
//! snapshot, template bawaan, dan AI command lokal hidup di sini tanpa dependensi native.



use rona_base::{default_catalog, PackageCatalog, EffectDomain};
use rona_core::anim::{prop as anim_prop, EasingKind, TrackKeyframe};
use rona_core::{
    Bindable, BlendMode, Color, Content, CornerSpec, Frame, InputDef, InputKind, Length,
    MaskCombineMode, MaskKind, MaskSpec, MediaFit, Node, Paint, ParamValue, Scene, PAGE_ROLE,
    ShaderSource, ShapeGeometry, SizeSpec, StrokeSpec, TextAlign, TransitionSpec, TextDoc,
    TextSpan, TextTransform, VerticalAlign,
};
use rona_viewport::{
    GizmoConfig, InteractionConfig, ViewportConfig, ViewportEvent, ViewportInput, ViewportSession,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

pub const MAX_UNDO_HISTORY: usize = 100;

/// Metadata host (media list, brand kit, recent projects, project path) yang disuntikkan
/// oleh Desktop (Tauri) atau Web (WASM) saat membangun snapshot `StudioState`.
pub struct StudioSnapshotMeta {
    pub media: Vec<Value>,
    pub brand_kit: Value,
    pub recent_projects: Value,
    pub project_path: Option<String>,
}

impl Default for StudioSnapshotMeta {
    fn default() -> Self {
        Self {
            media: Vec::new(),
            brand_kit: json!({
                "brand_name": "Evetry",
                "colors": ["#FAFAFA", "#141418", "#3B82F6", "#10B981"],
                "font_family": "Inter"
            }),
            recent_projects: json!([]),
            project_path: None,
        }
    }
}

/// Inti sesi editor lintas platform (100% pure Rust, jalan identik di Windows Desktop & Web WASM).
// StudioCore is mode-agnostic: track groups, roles, and workflow rules live in the host/frontend.
pub struct StudioCore {
    pub session: ViewportSession,
    pub catalog: PackageCatalog,
    pub undo_stack: Vec<(Scene, Vec<Uuid>)>,
    pub redo_stack: Vec<(Scene, Vec<Uuid>)>,
    pub pre_drag_scene: Option<(Scene, Vec<Uuid>)>,
    pub bg_hex: String,
    pub mode: String,
    pub next_item_counter: usize,
    pub proxy_quality: String,
}

impl StudioCore {
    pub fn new_forma() -> Self {
        let mut core = Self::new_with_scene(build_forma_scene(), "#18181C");
        core.mode = "forma".to_string();
        core
    }

    pub fn new_reel() -> Self {
        let mut core = Self::new_with_scene(build_demo_scene(), "#0E131F");
        core.mode = "reel".to_string();
        core
    }

    pub fn new_demo() -> Self {
        let mut core = Self::new_with_scene(build_demo_scene(), "#0E131F");
        core.mode = "reel".to_string();
        core
    }

    pub fn new_with_scene(scene: Scene, bg_hex: &str) -> Self {
        let mut session = ViewportSession::new(scene, 960, 600);
        session.snap.config.safe_area_ratio = Some(0.05);
        session.set_background_hex(Some(bg_hex.to_string()));
        Self {
            session,
            catalog: default_catalog(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pre_drag_scene: None,
            bg_hex: bg_hex.to_string(),
            mode: String::new(),
            next_item_counter: 1,
            proxy_quality: "off".to_string(),
        }
    }

    /// Menerapkan nilai settings tersimpan ke konfigurasi snap/gizmo/interaction.
    pub fn apply_settings_value(&mut self, val: &Value) {
        if let Some(th) = val.get("snap_threshold_px").and_then(Value::as_f64) {
            self.session.snap.config.threshold_px = (th as f32).clamp(1.0, 32.0);
        }
        if let Some(am) = val.get("angle_magnet_deg").and_then(Value::as_f64) {
            self.session.snap.config.angle_magnet_deg = (am as f32).clamp(0.5, 20.0);
        }
        if let Some(g) = val
            .get("gizmo")
            .and_then(|v| serde_json::from_value::<GizmoConfig>(v.clone()).ok())
        {
            self.session.set_gizmo_config(g);
        }
        if let Some(ic) = val
            .get("interaction")
            .and_then(|v| serde_json::from_value::<InteractionConfig>(v.clone()).ok())
        {
            self.session.set_interaction_config(ic);
        }
    }

    /// Mengganti scene aktif sambil mempertahankan ukuran viewport, konfigurasi, dan renderer GPU.
    pub fn replace_scene(&mut self, scene: Scene, bg_hex: &str, record_in_undo: bool) {
        let vw = self.session.camera.viewport_size.0.max(1);
        let vh = self.session.camera.viewport_size.1.max(1);
        let vp_config = self.session.config();
        let prev_renderer = self.session.take_renderer();
        let prev_script_runtime = self.session.script_runtime.clone();

        let mut session = ViewportSession::new(scene, vw, vh);
        session.script_runtime = prev_script_runtime;
        session.apply_config(vp_config);
        session.set_background_hex(Some(bg_hex.to_string()));
        if let Some(r) = prev_renderer {
            session.attach_renderer(r);
        }
        session
            .camera
            .fit_scene(session.scene.width, session.scene.height, 32.0);

        if record_in_undo {
            self.record_undo();
        } else {
            self.undo_stack.clear();
            self.redo_stack.clear();
            self.pre_drag_scene = None;
            self.next_item_counter = 1;
        }
        self.session = session;
        self.bg_hex = bg_hex.to_string();
        self.session.mark_dirty();
    }

    pub fn reset_demo(&mut self) {
        if self.mode.eq_ignore_ascii_case("forma") {
            self.replace_scene(build_forma_scene(), "#18181C", false);
        } else {
            self.replace_scene(build_demo_scene(), "#0E131F", false);
        }
    }

    pub fn apply_template(&mut self, template_id: &str) -> Result<(), String> {
        let found = self
            .catalog
            .get_template(template_id)
            .or_else(|| self.catalog.get_template(&format!("base:{template_id}")))
            .or_else(|| self.catalog.get_template(&format!("evetry:{template_id}")))
            .cloned();
        let tpl = found.ok_or_else(|| format!("Template '{template_id}' tidak ditemukan"))?;
        let scene = tpl
            .scene
            .ok_or_else(|| format!("Template '{template_id}' tidak memiliki definisi scene"))?;
        self.replace_scene(scene, &tpl.bg_hex, true);
        Ok(())
    }

    /// Ekspor scene penuh (termasuk semua keyframe, rich text_spans, efek, mask, warp) ke JSON portabel.
    pub fn export_scene_json(&self) -> Result<String, String> {
        let mut scene = self.session.scene.clone();
        if scene.has_pages() && !self.bg_hex.trim().is_empty() {
            scene
                .active_page_node_mut()
                .extras
                .insert("bg_hex".to_string(), Value::String(self.bg_hex.clone()));
        }
        let mut payload = json!({
            "version": 1,
            "bg_hex": self.bg_hex,
            "scene": scene,
        });
        if !self.mode.is_empty() {
            payload["mode"] = Value::String(self.mode.clone());
        }
        serde_json::to_string_pretty(&payload).map_err(|e| format!("Gagal serialisasi scene: {e}"))
    }

    /// Impor scene JSON portabel (dipakai oleh Web Save/Open Project maupun pertukaran lintas target).
    pub fn import_scene_json(&mut self, raw: &str) -> Result<(), String> {
        let parsed: Value =
            serde_json::from_str(raw).map_err(|e| format!("JSON proyek tidak valid: {e}"))?;
        if let Some(proj_mode) = parsed.get("mode").and_then(Value::as_str) {
            if !proj_mode.trim().is_empty()
                && !self.mode.trim().is_empty()
                && !rona_core::catalog::package_supports_mode(proj_mode, &self.mode)
            {
                return Err(format!(
                    "Cannot open a '{}' project inside the '{}' editor.",
                    proj_mode.trim(),
                    self.mode.trim()
                ));
            }
        }
        let default_bg = if self.mode.eq_ignore_ascii_case("forma") {
            "#18181C"
        } else {
            "#0E131F"
        };
        let bg = parsed
            .get("bg_hex")
            .and_then(Value::as_str)
            .unwrap_or(default_bg)
            .to_string();
        let scene_val = parsed.get("scene").cloned().unwrap_or(parsed);
        let scene: Scene = serde_json::from_value(scene_val)
            .map_err(|e| format!("Struktur Scene tidak valid: {e}"))?;
        self.replace_scene(scene, &bg, false);
        self.sync_timeline_duration();
        Ok(())
    }

    pub fn set_snap_enabled(&mut self, enabled: bool) {
        self.session.snap.config.enabled = enabled;
    }

    pub fn push_undo_state(&mut self, state: (Scene, Vec<Uuid>)) {
        self.undo_stack.push(state);
        if self.undo_stack.len() > MAX_UNDO_HISTORY {
            let excess = self.undo_stack.len() - MAX_UNDO_HISTORY;
            self.undo_stack.drain(0..excess);
        }
        self.redo_stack.clear();
    }

    pub fn record_undo(&mut self) {
        let snap = (self.session.scene.clone(), self.session.gizmo.selected.clone());
        self.push_undo_state(snap);
    }

    pub fn prune_missing_selection(&mut self) {
        let root = &self.session.scene.root;
        let kept: Vec<Uuid> = self
            .session
            .gizmo
            .selected
            .iter()
            .copied()
            .filter(|id| find_node_exists(root, *id))
            .collect();
        self.session.gizmo.set_selection(kept);
    }

    pub fn sync_timeline_duration(&mut self) {
        fn scan_max_end(nodes: &[Node], max_end: &mut f64) {
            for child in nodes {
                if matches!(child.content, Content::Empty) {
                    scan_max_end(&child.children, max_end);
                } else if let Some(end) = child.effective_duration() {
                    *max_end = (*max_end).max(end);
                }
            }
        }
        let mut max_end = 0.0_f64;
        scan_max_end(&self.session.scene.root.children, &mut max_end);
        let new_dur = if max_end > 0.0 {
            max_end.max(0.1)
        } else {
            self.session.scene.root.timing.duration.unwrap_or(5.0).max(0.5)
        };
        self.session.scene.root.timing.duration = Some(new_dur);
        self.session.clock.duration = Some(new_dur);
        if self.session.clock.time > new_dur {
            self.session.clock.seek(new_dur);
        }
    }

    fn sync_bg_from_active_page(&mut self) {
        if let Some(bg) = self
            .session
            .scene
            .active_page_node()
            .extras
            .get("bg_hex")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty())
        {
            self.bg_hex = bg.clone();
            self.session.set_background_hex(Some(bg));
        }
    }

    pub fn undo(&mut self) -> Result<(), String> {
        let (prev_scene, prev_sel) = self
            .undo_stack
            .pop()
            .ok_or_else(|| "Tidak ada riwayat untuk di-undo".to_string())?;
        let current_sel = self.session.gizmo.selected.clone();
        let current_scene = std::mem::replace(&mut self.session.scene, prev_scene);
        self.redo_stack.push((current_scene, current_sel));
        self.sync_bg_from_active_page();
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(prev_sel);
        self.prune_missing_selection();
        self.session.mark_dirty();
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), String> {
        let (next_scene, next_sel) = self
            .redo_stack
            .pop()
            .ok_or_else(|| "Tidak ada riwayat untuk di-redo".to_string())?;
        let current_sel = self.session.gizmo.selected.clone();
        let current_scene = std::mem::replace(&mut self.session.scene, next_scene);
        self.undo_stack.push((current_scene, current_sel));
        self.sync_bg_from_active_page();
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(next_sel);
        self.prune_missing_selection();
        self.session.mark_dirty();
        Ok(())
    }

    fn activate_page_slot(&mut self, index: usize) {
        if let Ok(bg_opt) = self.session.scene.set_active_page(index) {
            if let Some(bg) = bg_opt.filter(|s| !s.trim().is_empty()) {
                self.bg_hex = bg.clone();
                self.session.set_background_hex(Some(bg));
            }
            let w = self.session.scene.width;
            let h = self.session.scene.height;
            self.session.gizmo.set_selection(Vec::new());
            self.session.camera.fit_scene(w, h, 32.0);
            self.sync_timeline_duration();
            self.session.mark_dirty();
        }
    }

    /// Menambah halaman baru berbasis Group `Node` (`role = "page"`) dan mengaktifkannya.
    pub fn add_page(
        &mut self,
        name: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        duplicate_current: bool,
    ) -> usize {
        self.record_undo();
        self.session.scene.ensure_page_groups(Some(&self.bg_hex));
        if !self.bg_hex.trim().is_empty() {
            self.session
                .scene
                .active_page_node_mut()
                .extras
                .insert("bg_hex".to_string(), Value::String(self.bg_hex.clone()));
        }

        let next_num = self.session.scene.page_nodes().len() + 1;
        let page_name = name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Page {next_num}"));
        let page_w = width.filter(|&w| w > 0).unwrap_or(self.session.scene.width);
        let page_h = height.filter(|&h| h > 0).unwrap_or(self.session.scene.height);
        let mut page_node = if duplicate_current {
            Scene::clone_node_with_new_ids(self.session.scene.active_page_node())
        } else {
            Node::empty(page_name.clone())
        };
        page_node.name = page_name;
        page_node.role = Some(PAGE_ROLE.to_string());
        page_node.frame = Frame::sized(page_w as f32, page_h as f32);
        page_node.style.clip_content = true;
        page_node
            .extras
            .insert("bg_hex".to_string(), Value::String(self.bg_hex.clone()));

        self.session.scene.root.children.push(page_node);
        let new_index = self.session.scene.page_nodes().len() - 1;
        self.activate_page_slot(new_index);
        new_index
    }

    /// Berpindah ke halaman `.page` pada `index`.
    pub fn select_page(&mut self, index: usize) -> Result<(), String> {
        let len = self.session.scene.page_count();
        if index >= len {
            return Err(format!("Indeks halaman {index} di luar batas (0..{len})"));
        }
        if !self.session.scene.has_pages() {
            self.record_undo();
            self.session.scene.ensure_page_groups(Some(&self.bg_hex));
            self.session.mark_dirty();
            return Ok(());
        }
        if index == self.session.scene.active_page_index() {
            return Ok(());
        }
        self.record_undo();
        if !self.bg_hex.trim().is_empty() {
            self.session
                .scene
                .active_page_node_mut()
                .extras
                .insert("bg_hex".to_string(), Value::String(self.bg_hex.clone()));
        }
        self.activate_page_slot(index);
        Ok(())
    }

    /// Menduplikasi halaman `.page` pada `index` dengan UUID baru untuk seluruh node & anaknya.
    pub fn duplicate_page(&mut self, index: usize) -> Result<usize, String> {
        let len = self.session.scene.page_count();
        if index >= len {
            return Err(format!("Indeks halaman {index} di luar batas (0..{len})"));
        }
        self.record_undo();
        self.session.scene.ensure_page_groups(Some(&self.bg_hex));

        let page_positions: Vec<usize> = self
            .session
            .scene
            .root
            .children
            .iter()
            .enumerate()
            .filter(|(_, c)| c.role.as_deref() == Some(PAGE_ROLE))
            .map(|(i, _)| i)
            .collect();
        let src_pos = page_positions[index];
        let src_node = &self.session.scene.root.children[src_pos];
        let dup_name = format!("{} Copy", src_node.name);
        let mut dup_node = Scene::clone_node_with_new_ids(src_node);
        dup_node.name = dup_name;
        dup_node.role = Some(PAGE_ROLE.to_string());
        self.session.scene.root.children.insert(src_pos + 1, dup_node);
        let new_index = index + 1;
        self.activate_page_slot(new_index);
        Ok(new_index)
    }

    /// Menghapus halaman `.page` pada `index`. Mengembalikan error bila hanya tersisa 1 halaman.
    pub fn delete_page(&mut self, index: usize) -> Result<usize, String> {
        let page_positions: Vec<usize> = self
            .session
            .scene
            .root
            .children
            .iter()
            .enumerate()
            .filter(|(_, c)| c.role.as_deref() == Some(PAGE_ROLE))
            .map(|(i, _)| i)
            .collect();
        if page_positions.len() <= 1 {
            return Err("Tidak dapat menghapus halaman terakhir".to_string());
        }
        if index >= page_positions.len() {
            return Err(format!(
                "Indeks halaman {index} di luar batas (0..{})",
                page_positions.len()
            ));
        }
        self.record_undo();
        let old_active = self.session.scene.active_page_index();
        self.session.scene.root.children.remove(page_positions[index]);
        let new_len = page_positions.len() - 1;
        let next_active = if old_active > index {
            old_active - 1
        } else if old_active >= new_len {
            new_len - 1
        } else {
            old_active
        };
        self.activate_page_slot(next_active);
        Ok(next_active)
    }

    /// Mengubah nama halaman `.page` pada `index`.
    pub fn rename_page(&mut self, index: usize, name: String) -> Result<(), String> {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return Err("Nama halaman tidak boleh kosong".to_string());
        }
        let len = self.session.scene.page_count();
        if index >= len {
            return Err(format!("Indeks halaman {index} di luar batas (0..{len})"));
        }
        self.record_undo();
        self.session.scene.ensure_page_groups(Some(&self.bg_hex));
        if let Some(page) = self
            .session
            .scene
            .root
            .children
            .iter_mut()
            .filter(|c| c.role.as_deref() == Some(PAGE_ROLE))
            .nth(index)
        {
            page.name = trimmed;
        }
        self.session.mark_dirty();
        Ok(())
    }

    /// Memindahkan urutan halaman `.page` dari `from` ke `to` (status aktif ikut melekat pada `visible`).
    pub fn move_page(&mut self, from: usize, to: usize) -> Result<(), String> {
        let len = self.session.scene.page_count();
        if from >= len || to >= len {
            return Err(format!(
                "Indeks halaman di luar batas: from={from}, to={to}, len={len}"
            ));
        }
        if from == to {
            return Ok(());
        }
        self.record_undo();
        self.session.scene.ensure_page_groups(Some(&self.bg_hex));

        let page_positions: Vec<usize> = self
            .session
            .scene
            .root
            .children
            .iter()
            .enumerate()
            .filter(|(_, c)| c.role.as_deref() == Some(PAGE_ROLE))
            .map(|(i, _)| i)
            .collect();
        let src_pos = page_positions[from];
        let dst_pos = page_positions[to];
        let moved = self.session.scene.root.children.remove(src_pos);
        self.session
            .scene
            .root
            .children
            .insert(dst_pos.min(self.session.scene.root.children.len()), moved);
        self.session.mark_dirty();
        Ok(())
    }

    /// Merekonstruksi `rona_core::MotionTrack` dari `.track_point` `Node` di dalam scene tree.
    pub fn get_motion_track_spec(&self, track_id: Uuid) -> Option<rona_core::MotionTrack> {
        let mut collected = Vec::new();
        collect_track_point_nodes(
            &self.session.scene.root,
            self.session.scene.root.timing.start,
            &mut collected,
        );
        let sw = self.session.scene.width.max(1) as f32;
        let sh = self.session.scene.height.max(1) as f32;
        collected
            .into_iter()
            .find(|(tp, _, _)| tp.id == track_id)
            .map(|(tp, source_id, parent_abs_start)| {
                track_node_to_motion_track(tp, source_id, parent_abs_start, sw, sh)
            })
    }

    fn tracks_snapshot_json(&self) -> Vec<Value> {
        let t = self.session.clock.time;
        let mut collected = Vec::new();
        collect_track_point_nodes(
            &self.session.scene.root,
            self.session.scene.root.timing.start,
            &mut collected,
        );
        let sw = self.session.scene.width.max(1) as f32;
        let sh = self.session.scene.height.max(1) as f32;
        collected
            .into_iter()
            .map(|(tp, source_id, parent_abs_start)| {
                let tr = track_node_to_motion_track(tp, source_id, parent_abs_start, sw, sh);
                let sample_count = tr.samples.len();
                let avg_confidence = tp
                    .extras
                    .get("avg_confidence")
                    .and_then(Value::as_f64)
                    .map(|v| v as f32)
                    .unwrap_or_else(|| {
                        if sample_count == 0 {
                            0.0
                        } else {
                            tr.samples.iter().map(|s| s.confidence).sum::<f32>() / sample_count as f32
                        }
                    });
                let active_quad = tr
                    .samples
                    .iter()
                    .min_by(|a, b| {
                        (a.time - t)
                            .abs()
                            .partial_cmp(&(b.time - t).abs())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|s| s.quad)
                    .unwrap_or(tr.reference_quad);
                json!({
                    "id": tr.id.to_string(),
                    "name": tr.name,
                    "source_node_id": tr.source_node_id.to_string(),
                    "mode": "point_2d",
                    "reference_time": tr.reference_time,
                    "reference_quad": active_quad,
                    "sample_count": sample_count,
                    "avg_confidence": avg_confidence,
                    "attached_target_ids": tr.attached_target_ids.iter().map(|u| u.to_string()).collect::<Vec<_>>(),
                })
            })
            .collect()
    }

    pub fn create_motion_track(
        &mut self,
        source_node_id: Uuid,
        mode: rona_core::TrackMode,
        name: Option<String>,
    ) -> Result<Uuid, String> {
        let _ = mode;
        if self.session.scene.find_node(source_node_id).is_none() {
            return Err("Source layer not found".to_string());
        }
        let mut existing = Vec::new();
        collect_track_point_nodes(
            &self.session.scene.root,
            self.session.scene.root.timing.start,
            &mut existing,
        );
        let next_num = existing.len() + 1;
        let label = name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Track Point {next_num}"));

        self.record_undo();
        let sw = self.session.scene.width.max(1) as f32;
        let sh = self.session.scene.height.max(1) as f32;
        let ref_quad = rona_core::PlanarQuad::default_centered();
        let ref_center = ref_quad.center();
        let mut tp = Node::new(label, Content::Empty).with_role("track_point");
        tp.frame.x = Length::Px(ref_center[0] * sw);
        tp.frame.y = Length::Px(ref_center[1] * sh);
        tp.frame.width = SizeSpec::px((ref_quad.avg_width() * sw).max(1.0));
        tp.frame.height = SizeSpec::px((ref_quad.avg_height() * sh).max(1.0));
        tp.extras
            .insert("reference_time".to_string(), json!(self.session.clock.time));
        tp.extras.insert("avg_confidence".to_string(), json!(0.0));
        tp.extras.insert("attached_target_ids".to_string(), json!([]));
        let id = tp.id;

        if let Some(parent) = find_node_mut(&mut self.session.scene.root, source_node_id) {
            parent.children.push(tp);
        }
        self.session.mark_dirty();
        Ok(id)
    }

    pub fn rename_motion_track(&mut self, track_id: Uuid, name: String) -> Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Track name cannot be empty".to_string());
        }
        self.record_undo();
        let tp = find_node_mut(&mut self.session.scene.root, track_id)
            .filter(|n| n.role.as_deref() == Some("track_point"))
            .ok_or_else(|| "Track not found".to_string())?;
        tp.name = trimmed.to_string();
        self.session.mark_dirty();
        Ok(())
    }

    pub fn update_motion_track_quad(
        &mut self,
        track_id: Uuid,
        quad: rona_core::PlanarQuad,
        reference_time: Option<f64>,
    ) -> Result<(), String> {
        let mut tr = self
            .get_motion_track_spec(track_id)
            .ok_or_else(|| "Track not found".to_string())?;
        self.record_undo();
        let target_time = reference_time.unwrap_or(self.session.clock.time);
        let frame_tol = (0.5 / self.session.scene.fps.max(1) as f64).max(0.015);
        tr.reference_quad = quad;
        tr.reference_time = target_time;

        if !tr.samples.is_empty() {
            let anchor_quad = tr.samples[0].quad;
            let ref_w = anchor_quad.avg_width().max(1e-6);
            let ref_h = anchor_quad.avg_height().max(1e-6);
            let ref_angle = anchor_quad.top_angle_deg();
            let mut rot = (quad.top_angle_deg() - ref_angle) % 360.0;
            if rot > 180.0 {
                rot -= 360.0;
            } else if rot <= -180.0 {
                rot += 360.0;
            }
            let corrected = rona_core::TrackSample {
                time: target_time,
                quad,
                center: quad.center(),
                scale: [quad.avg_width() / ref_w, quad.avg_height() / ref_h],
                rotation_deg: rot,
                confidence: 1.0,
            };
            if let Some(existing) = tr.samples.iter_mut().min_by(|a, b| {
                (a.time - target_time)
                    .abs()
                    .partial_cmp(&(b.time - target_time).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            }) {
                if (existing.time - target_time).abs() <= frame_tol {
                    let preserved_time = existing.time;
                    *existing = rona_core::TrackSample {
                        time: preserved_time,
                        ..corrected
                    };
                } else {
                    tr.samples.push(corrected);
                    tr.samples.sort_by(|a, b| {
                        a.time
                            .partial_cmp(&b.time)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                }
            }
        }
        let parent_abs_start =
            find_node_abs_start(&self.session.scene.root, tr.source_node_id, 0.0).unwrap_or(0.0);
        let sw = self.session.scene.width.max(1) as f32;
        let sh = self.session.scene.height.max(1) as f32;
        if let Some(tp) = find_node_mut(&mut self.session.scene.root, track_id) {
            write_motion_track_to_node(tp, &tr, parent_abs_start, sw, sh);
        }
        self.session.mark_dirty();
        Ok(())
    }

    pub fn delete_motion_track(&mut self, track_id: Uuid) -> Result<(), String> {
        let is_track = self
            .session
            .scene
            .find_node(track_id)
            .map(|n| n.role.as_deref() == Some("track_point"))
            .unwrap_or(false);
        if !is_track {
            return Err("Track not found".to_string());
        }
        self.record_undo();
        remove_nodes(&mut self.session.scene.root, &[track_id]);
        self.session.gizmo.selected.retain(|s| *s != track_id);
        self.session.mark_dirty();
        Ok(())
    }

    pub fn set_motion_track_samples(
        &mut self,
        track_id: Uuid,
        samples: Vec<rona_core::TrackSample>,
    ) -> Result<(), String> {
        let mut tr = self
            .get_motion_track_spec(track_id)
            .ok_or_else(|| "Track not found".to_string())?;
        self.record_undo();
        if samples.is_empty() {
            tr.samples.clear();
        } else if tr.samples.is_empty() {
            tr.samples = samples;
        } else {
            let mut min_t = f64::INFINITY;
            let mut max_t = f64::NEG_INFINITY;
            for s in &samples {
                if s.time < min_t {
                    min_t = s.time;
                }
                if s.time > max_t {
                    max_t = s.time;
                }
            }
            let eps = 0.005;
            tr.samples.retain(|s| s.time < min_t - eps || s.time > max_t + eps);
            tr.samples.extend(samples);
        }
        tr.samples.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let parent_abs_start =
            find_node_abs_start(&self.session.scene.root, tr.source_node_id, 0.0).unwrap_or(0.0);
        let sw = self.session.scene.width.max(1) as f32;
        let sh = self.session.scene.height.max(1) as f32;
        if let Some(tp) = find_node_mut(&mut self.session.scene.root, track_id) {
            write_motion_track_to_node(tp, &tr, parent_abs_start, sw, sh);
        }
        self.session.mark_dirty();
        Ok(())
    }

    pub fn apply_motion_track(
        &mut self,
        track_id: Uuid,
        target_node_id: Uuid,
        apply_mode: rona_core::TrackApplyMode,
        include_scale: bool,
        include_rotation: bool,
    ) -> Result<(), String> {
        let track = self
            .get_motion_track_spec(track_id)
            .ok_or_else(|| "Track not found".to_string())?;
        let sw = self.session.scene.width as f32;
        let sh = self.session.scene.height as f32;
        self.record_undo();
        {
            let target = self
                .session
                .scene
                .find_node_mut(target_node_id)
                .ok_or_else(|| "Target layer not found".to_string())?;
            rona_core::apply_track_to_node(
                &track,
                target,
                sw,
                sh,
                apply_mode,
                include_scale,
                include_rotation,
            )?;
        }
        if let Some(tp) = find_node_mut(&mut self.session.scene.root, track_id) {
            let mut ids = track.attached_target_ids;
            if !ids.contains(&target_node_id) {
                ids.push(target_node_id);
            }
            tp.extras.insert(
                "attached_target_ids".to_string(),
                json!(ids.iter().map(|u| u.to_string()).collect::<Vec<_>>()),
            );
        }
        self.session.mark_dirty();
        Ok(())
    }

    /// Menangani input viewport (pointer, zoom, pan, seek, tick) termasuk pencatatan undo drag.
    /// Mengembalikan `(events, is_explicit_seek)`.
    pub fn handle_input(&mut self, input: ViewportInput) -> (Vec<ViewportEvent>, bool) {
        if matches!(input, ViewportInput::ApplyMultiShapeBuilder)
            && self.session.shape_builder.is_some()
        {
            self.record_undo();
        }
        let in_crop_before = self.session.crop_edit.is_some();
        let captures_before = if in_crop_before {
            false
        } else {
            matches!(
                input,
                ViewportInput::PointerDown { .. }
                    | ViewportInput::EnterCropEdit { .. }
                    | ViewportInput::DoubleClick { .. }
                    | ViewportInput::DeleteSelectedVertices
                    | ViewportInput::SetSelectedVertexRadius { .. }
                    | ViewportInput::SetSelectedVertexMirroring { .. }
            )
        };
        let is_pointer_up = matches!(input, ViewportInput::PointerUp { .. });
        let is_explicit_seek = matches!(
            input,
            ViewportInput::Seek { .. } | ViewportInput::SyncAudioClock { .. }
        );
        if captures_before {
            self.pre_drag_scene = Some((
                self.session.scene.clone(),
                self.session.gizmo.selected.clone(),
            ));
        }

        let events = self.session.apply_input(input);
        let committed = events.iter().any(|e| {
            matches!(
                e,
                ViewportEvent::TransformCommitted { .. }
                    | ViewportEvent::VectorNetworkCommitted { .. }
                    | ViewportEvent::CropCommitted { .. }
            )
        });
        let exited_crop_without_commit = !committed
            && events
                .iter()
                .any(|e| matches!(e, ViewportEvent::CropEditChanged { node_id: None }));
        if committed {
            if let Some(before) = self.pre_drag_scene.take() {
                self.push_undo_state(before);
            }
        } else if exited_crop_without_commit || (is_pointer_up && self.session.crop_edit.is_none()) {
            self.pre_drag_scene = None;
        }
        (events, is_explicit_seek)
    }

    /// Membangun JSON snapshot `StudioState` lengkap yang identik di Desktop & Web.
    pub fn snapshot_with_meta(&mut self, meta: StudioSnapshotMeta) -> Value {
        let overlay = self.session.overlay();
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let (eval_sizes, script_controlled_nodes) = {
            let plan = self.session.evaluate();
            let sizes: std::collections::HashMap<Uuid, (f32, f32)> = plan
                .items
                .iter()
                .map(|it| (it.node_id, (it.local_bounds.width(), it.local_bounds.height())))
                .collect();
            (sizes, plan.script_controlled_nodes.clone())
        };
        let layers: Vec<Value> = self
            .session
            .scene
            .root
            .children
            .iter()
            .map(|n| serialize_layer_summary(n, scene_dur, &eval_sizes))
            .collect();

        let visual_effects: Vec<Value> = self
            .catalog
            .list_effects()
            .into_iter()
            .filter(|e| e.domain == EffectDomain::Visual)
            .map(|e| {
                json!({
                    "id": e.id,
                    "label": e.label,
                    "category": e.category,
                    "mode": e.mode,
                    "params": e.params,
                })
            })
            .collect();

        let audio_effects: Vec<Value> = self
            .catalog
            .list_effects()
            .into_iter()
            .filter(|e| e.domain == EffectDomain::Audio)
            .map(|e| {
                json!({
                    "id": e.id,
                    "label": e.label,
                    "category": e.category,
                    "mode": e.mode,
                    "params": e.params,
                })
            })
            .collect();

        let transitions: Vec<Value> = self
            .catalog
            .list_transitions()
            .into_iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "label": t.label,
                    "category": t.category,
                    "mode": t.mode,
                    "params": t.params,
                })
            })
            .collect();

        let animations: Vec<Value> = self
            .catalog
            .list_animations()
            .into_iter()
            .map(|a| {
                json!({
                    "id": a.id,
                    "label": a.label,
                    "category": a.category,
                    "mode": a.mode,
                    "phase": a.phase,
                    "default_duration": a.default_duration,
                    "params": a.params,
                })
            })
            .collect();

        let shapes: Vec<Value> = self
            .catalog
            .list_shapes()
            .into_iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "label": s.label,
                    "category": s.category,
                    "mode": s.mode,
                    "meta": s.meta,
                    "width": s.width,
                    "height": s.height,
                    "fill_hex": s.fill_hex,
                    "corners": s.corners,
                    "stroke_width": s.stroke_width,
                    "stroke_hex": s.stroke_hex,
                    "geometry": s.geometry,
                    "preview_svg": s.preview_svg,
                })
            })
            .collect();

        let elements: Vec<Value> = self
            .catalog
            .list_elements()
            .into_iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "label": e.label,
                    "category": e.category,
                    "mode": e.mode,
                    "description": e.description,
                    "width": e.width,
                    "height": e.height,
                    "duration": e.duration,
                })
            })
            .collect();

        let text_presets: Vec<Value> = self
            .catalog
            .list_text_presets()
            .into_iter()
            .filter_map(|t| serde_json::to_value(t).ok())
            .collect();

        let subtitle_presets: Vec<Value> = self
            .catalog
            .list_subtitle_presets()
            .into_iter()
            .filter_map(|s| serde_json::to_value(s).ok())
            .collect();

        let palettes: Vec<Value> = self
            .catalog
            .list_palettes()
            .into_iter()
            .filter_map(|pal| serde_json::to_value(pal).ok())
            .collect();

        let fonts: Vec<Value> = self
            .catalog
            .list_fonts()
            .into_iter()
            .filter_map(|f| serde_json::to_value(f).ok())
            .collect();

        let brands: Vec<Value> = self
            .catalog
            .list_brands()
            .into_iter()
            .filter_map(|b| serde_json::to_value(b).ok())
            .collect();

        let media_count = meta.media.len();

        let all_tpls: Vec<Value> = self
            .catalog
            .list_templates()
            .into_iter()
            .map(|pkg_tpl| {
                let w = pkg_tpl.width.or_else(|| pkg_tpl.scene.as_ref().map(|sc| sc.width)).unwrap_or(1920);
                let h = pkg_tpl.height.or_else(|| pkg_tpl.scene.as_ref().map(|sc| sc.height)).unwrap_or(1080);
                let dur = pkg_tpl
                    .duration
                    .or_else(|| pkg_tpl.scene.as_ref().and_then(|sc| sc.root.timing.duration))
                    .unwrap_or(6.0);
                json!({
                    "id": pkg_tpl.id,
                    "name": pkg_tpl.label,
                    "category": pkg_tpl.category,
                    "description": pkg_tpl.description,
                    "mode": pkg_tpl.mode,
                    "width": w,
                    "height": h,
                    "duration": dur,
                    "thumbnail": pkg_tpl.thumbnail,
                })
            })
            .collect();
        let pages: Vec<Value> = if !self.session.scene.has_pages() {
            vec![json!({
                "id": self.session.scene.root.id,
                "name": "Page 1",
                "width": self.session.scene.width,
                "height": self.session.scene.height,
                "bg_hex": self.bg_hex,
                "layer_count": self.session.scene.root.children.len(),
            })]
        } else {
            let active_idx = self.session.scene.active_page_index();
            let sw = self.session.scene.width as f32;
            let sh = self.session.scene.height as f32;
            self.session
                .scene
                .page_nodes()
                .iter()
                .enumerate()
                .map(|(idx, p)| {
                    let pw = p.frame.width.resolve(sw, sw).round().max(1.0) as u32;
                    let ph = p.frame.height.resolve(sh, sh).round().max(1.0) as u32;
                    let p_bg = if idx == active_idx {
                        Some(self.bg_hex.clone())
                    } else {
                        p.extras
                            .get("bg_hex")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    };
                    json!({
                        "id": p.id,
                        "name": p.name,
                        "width": if idx == active_idx { self.session.scene.width } else { pw },
                        "height": if idx == active_idx { self.session.scene.height } else { ph },
                        "bg_hex": p_bg,
                        "layer_count": p.children.len(),
                    })
                })
                .collect()
        };
        json!({
            "scene": {
                "name": self.session.scene.root.name,
                "width": self.session.scene.width,
                "height": self.session.scene.height,
                "fps": self.session.scene.fps,
                "duration": scene_dur,
                "bg_hex": self.bg_hex,
                "root_script": self.session.scene.root.script,
                "inputs": self.session.scene.inputs,
                "proxy_quality": self.proxy_quality,
            },
            "pages": pages,
            "active_page_index": self.session.scene.active_page_index(),
            "tracks": self.tracks_snapshot_json(),
            "clock": {
                "time": self.session.clock.time,
                "duration": self.session.clock.duration,
                "fps": self.session.clock.fps,
                "is_playing": self.session.clock.is_playing,
            },
            "camera": {
                "pan": self.session.camera.pan,
                "zoom": self.session.camera.zoom,
                "viewport_w": self.session.camera.viewport_size.0,
                "viewport_h": self.session.camera.viewport_size.1,
            },
            "snap_enabled": self.session.snap.config.enabled,
            "snap_threshold_px": self.session.snap.config.threshold_px,
            "angle_magnet_deg": self.session.snap.config.angle_magnet_deg,
            "gizmo_config": self.session.gizmo.config,
            "templates": all_tpls,
            "brand_kit": meta.brand_kit,
            "recent_projects": meta.recent_projects,
            "needs_render": self.session.needs_render(),
            "selected": self.session.gizmo.selected,
            "script_controlled_nodes": script_controlled_nodes,
            "overlay": overlay,
            "layers": layers,
            "media_count": media_count,
            "media": meta.media,
            "can_undo": !self.undo_stack.is_empty(),
            "can_redo": !self.redo_stack.is_empty(),
            "undo_count": self.undo_stack.len(),
            "redo_count": self.redo_stack.len(),
            "project_path": meta.project_path,
            "catalog": visual_effects,
            "audio_effects": audio_effects,
            "transitions": transitions,
            "animations": animations,
            "shapes": shapes,
            "elements": elements,
            "text_presets": text_presets,
            "subtitle_presets": subtitle_presets,
            "palettes": palettes,
            "fonts": fonts,
            "brands": brands,
        })
    }

    /// Mengidentifikasi input interaksi viewport berfrekuensi tinggi (pointer, pan, zoom, resize)
    /// yang tidak pernah mengubah katalog statis (efek, shape, template, font, media, brand kit).
    pub fn is_hot_viewport_input(input: &ViewportInput) -> bool {
        matches!(
            input,
            ViewportInput::PointerMove { .. }
                | ViewportInput::PointerDown { .. }
                | ViewportInput::PointerUp { .. }
                | ViewportInput::ZoomAt { .. }
                | ViewportInput::Pan { .. }
                | ViewportInput::Resize { .. }
        )
    }

    /// Snapshot ringan untuk hot-path interaksi gizmo/viewport (tanpa serialisasi ulang katalog statis).
    /// Frontend melakukan shallow-merge terhadap `StudioState` penuh terakhir saat `"partial": true`.
    pub fn hot_snapshot(&mut self, include_layers: bool) -> Value {
        let overlay = self.session.overlay();
        let needs_render = self.session.needs_render();
        let mut map = serde_json::Map::with_capacity(14);
        map.insert("partial".into(), json!(true));
        map.insert(
            "clock".into(),
            json!({
                "time": self.session.clock.time,
                "duration": self.session.clock.duration,
                "fps": self.session.clock.fps,
                "is_playing": self.session.clock.is_playing,
            }),
        );
        map.insert(
            "camera".into(),
            json!({
                "pan": self.session.camera.pan,
                "zoom": self.session.camera.zoom,
                "viewport_w": self.session.camera.viewport_size.0,
                "viewport_h": self.session.camera.viewport_size.1,
            }),
        );
        map.insert("needs_render".into(), json!(needs_render));
        map.insert("selected".into(), json!(self.session.gizmo.selected));
        map.insert("overlay".into(), json!(overlay));
        if include_layers {
            let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
            let (eval_sizes, script_controlled_nodes) = {
                let plan = self.session.evaluate();
                let sizes: std::collections::HashMap<Uuid, (f32, f32)> = plan
                    .items
                    .iter()
                    .map(|it| (it.node_id, (it.local_bounds.width(), it.local_bounds.height())))
                    .collect();
                (sizes, plan.script_controlled_nodes.clone())
            };
            let layers: Vec<Value> = self
                .session
                .scene
                .root
                .children
                .iter()
                .map(|n| serialize_layer_summary(n, scene_dur, &eval_sizes))
                .collect();
            map.insert("layers".into(), json!(layers));
            map.insert(
                "script_controlled_nodes".into(),
                json!(script_controlled_nodes),
            );
            map.insert("can_undo".into(), json!(!self.undo_stack.is_empty()));
            map.insert("can_redo".into(), json!(!self.redo_stack.is_empty()));
            map.insert("undo_count".into(), json!(self.undo_stack.len()));
            map.insert("redo_count".into(), json!(self.redo_stack.len()));
        }
        Value::Object(map)
    }

    /// Memajukan playback satu tick tanpa menserialisasi seluruh `StudioState`.
    pub fn tick_playback(&mut self, dt_secs: f64) -> Value {
        let _ = self.handle_input(ViewportInput::Tick { dt_secs });
        json!({
            "time": self.session.clock.time,
            "is_playing": self.session.clock.is_playing,
            "duration": self.session.scene.effective_duration().unwrap_or(6.0),
            "needs_render": self.session.needs_render(),
        })
    }

    /// Dispatcher JSON terpadu untuk seluruh command lintas platform (dipakai langsung oleh `rona-wasm`).
    /// Mengembalikan `None` hanya jika command khusus host (mis. `register_media`, `set_active_editor`).
    pub fn dispatch_json(
        &mut self,
        cmd: &str,
        args: &Value,
        meta: StudioSnapshotMeta,
    ) -> Option<Result<Value, String>> {
        match cmd {
            "get_state" => Some(Ok(self.snapshot_with_meta(meta))),
            "tick_playback" => {
                let dt_secs = args
                    .get("dtSecs")
                    .or_else(|| args.get("dt_secs"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                Some(Ok(self.tick_playback(dt_secs)))
            }
            "send_input" => {
                let input_val = args.get("input").cloned().unwrap_or(Value::Null);
                let input: ViewportInput = match serde_json::from_value(input_val) {
                    Ok(v) => v,
                    Err(e) => return Some(Err(format!("Invalid ViewportInput: {e}"))),
                };
                let is_hot = Self::is_hot_viewport_input(&input);
                let is_click_edge = matches!(
                    input,
                    ViewportInput::PointerDown { .. } | ViewportInput::PointerUp { .. }
                );
                let (events, _) = self.handle_input(input);
                let state = if is_hot {
                    let include_layers = is_click_edge
                        || self.session.needs_render()
                        || self.session.is_interactive_dragging();
                    self.hot_snapshot(include_layers)
                } else {
                    self.snapshot_with_meta(meta)
                };
                Some(Ok(json!({ "events": events, "state": state })))
            }
            "add_node" => {
                let kind = args.get("kind").and_then(Value::as_str).unwrap_or("rect");
                let name = args.get("name").and_then(Value::as_str);
                let parent_id = args
                    .get("parentId")
                    .or_else(|| args.get("parent_id"))
                    .and_then(Value::as_str);
                let role = args.get("role").and_then(Value::as_str);
                let select = args.get("select").and_then(Value::as_bool).unwrap_or(true);
                Some(
                    self.add_node_with_options(kind, name, parent_id, role, select)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "compact_children" => {
                let parent_id = args
                    .get("parentId")
                    .or_else(|| args.get("parent_id"))
                    .and_then(Value::as_str);
                self.compact_children(parent_id);
                self.sync_timeline_duration();
                self.session.mark_dirty();
                Some(Ok(self.snapshot_with_meta(meta)))
            }
            "update_node" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .or_else(|| args.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let patch = args.get("patch").unwrap_or(&Value::Null);
                Some(self.update_node(node_id, patch).map(|()| self.snapshot_with_meta(meta)))
            }
            "attach_layer_effect" => {
                let parent_id = args
                    .get("parentId")
                    .or_else(|| args.get("parent_id"))
                    .or_else(|| args.get("targetId"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let effect_id = args
                    .get("effectId")
                    .or_else(|| args.get("effect_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("base:blur");
                let name = args.get("name").and_then(Value::as_str);
                Some(
                    self.attach_layer_effect(parent_id, effect_id, name)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "remove_node_by_id" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                Some(self.remove_node_by_id(node_id).map(|()| self.snapshot_with_meta(meta)))
            }
            "delete_selected" => {
                self.delete_selected();
                Some(Ok(self.snapshot_with_meta(meta)))
            }
            "duplicate_selected" => {
                Some(self.duplicate_selected().map(|()| self.snapshot_with_meta(meta)))
            }
            "group_selected" => {
                Some(self.group_selected().map(|()| self.snapshot_with_meta(meta)))
            }
            "ungroup_selected" => {
                Some(self.ungroup_selected().map(|()| self.snapshot_with_meta(meta)))
            }
            "boolean_op" | "pathfinder_op" => {
                let op_str = args
                    .get("op")
                    .and_then(Value::as_str)
                    .unwrap_or("unite");
                let op = match op_str {
                    "unite" => rona_viewport::boolean::BooleanOp::Unite,
                    "subtract" | "minus_front" => rona_viewport::boolean::BooleanOp::Subtract,
                    "intersect" => rona_viewport::boolean::BooleanOp::Intersect,
                    "exclude" => rona_viewport::boolean::BooleanOp::Exclude,
                    "divide" => rona_viewport::boolean::BooleanOp::Divide,
                    other => {
                        return Some(Err(format!("Operasi boolean tidak dikenal: {other}")));
                    }
                };
                Some(self.boolean_op(op).map(|()| self.snapshot_with_meta(meta)))
            }
            "reorder_node" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let target_index = args
                    .get("targetIndex")
                    .or_else(|| args.get("target_index"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                Some(
                    self.reorder_node(node_id, target_index)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "reorder_video_clip" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let target_index = args
                    .get("targetIndex")
                    .or_else(|| args.get("target_index"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                Some(
                    self.reorder_video_clip(node_id, target_index)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "move_node" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let target_parent_id = args
                    .get("targetParentId")
                    .or_else(|| args.get("target_parent_id"))
                    .and_then(Value::as_str);
                let target_index = args
                    .get("targetIndex")
                    .or_else(|| args.get("target_index"))
                    .and_then(Value::as_u64)
                    .map(|v| v as usize);
                Some(
                    self.move_node(node_id, target_parent_id, target_index)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "apply_animation_preset" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let preset_id = args
                    .get("presetId")
                    .or_else(|| args.get("preset_id"))
                    .and_then(Value::as_str);
                let phase = args.get("phase").and_then(Value::as_str);
                Some(
                    self.apply_animation_preset(node_id, preset_id, phase)
                        .map(|_| self.snapshot_with_meta(meta)),
                )
            }
            "register_package_files" | "load_packages" => {
                let files: Vec<(String, String)> = args
                    .get("files")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| {
                                let path = item.get("path").or_else(|| item.get(0)).and_then(Value::as_str)?;
                                let content = item.get("content").or_else(|| item.get(1)).and_then(Value::as_str)?;
                                Some((path.to_string(), content.to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let _ = self.register_package_files(files);
                Some(Ok(self.snapshot_with_meta(meta)))
            }
            "upsert_transition" => {
                let clip_a_id = args
                    .get("clipAId")
                    .or_else(|| args.get("clip_a_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let clip_b_id = args
                    .get("clipBId")
                    .or_else(|| args.get("clip_b_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let transition_id = args
                    .get("transitionId")
                    .or_else(|| args.get("transition_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("base:crossfade");
                let duration = args.get("duration").and_then(Value::as_f64);
                Some(
                    self.upsert_transition(clip_a_id, clip_b_id, transition_id, duration)
                        .map(|_| self.snapshot_with_meta(meta)),
                )
            }
            "set_node_timing" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let start = args.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                let duration = args.get("duration").and_then(Value::as_f64);
                let in_point = args
                    .get("inPoint")
                    .or_else(|| args.get("in_point"))
                    .and_then(Value::as_f64);
                let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(false);
                Some(
                    self.set_node_timing(node_id, start, duration, in_point, preview)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "toggle_keyframe_at_playhead" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                Some(
                    self.toggle_keyframe_at_playhead(node_id)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "toggle_prop_keyframe" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let prop = args.get("prop").and_then(Value::as_str).unwrap_or("x");
                let value = args.get("value").and_then(Value::as_f64).map(|v| v as f32);
                Some(
                    self.toggle_prop_keyframe(node_id, prop, value)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "move_keyframe" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let from_time = args
                    .get("fromTime")
                    .or_else(|| args.get("from_time"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let to_time = args
                    .get("toTime")
                    .or_else(|| args.get("to_time"))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                Some(
                    self.move_keyframe(node_id, from_time, to_time)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "set_keyframe_easing" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let time = args.get("time").and_then(Value::as_f64).unwrap_or(0.0);
                let easing = args.get("easing").and_then(Value::as_str).unwrap_or("linear");
                Some(
                    self.set_keyframe_easing(node_id, time, easing)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "split_node_at_playhead" => {
                let node_id = args
                    .get("nodeId")
                    .or_else(|| args.get("node_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                Some(
                    self.split_node_at_playhead(node_id)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "update_scene_settings" => {
                let patch = args.get("patch").unwrap_or(&Value::Null);
                Some(
                    self.update_scene_settings(patch)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "set_snap" | "set_snap_enabled" => {
                if let Some(enabled) = args.get("enabled").and_then(Value::as_bool) {
                    self.set_snap_enabled(enabled);
                }
                Some(Ok(self.snapshot_with_meta(meta)))
            }
            "set_snap_config" => {
                let th = args
                    .get("thresholdPx")
                    .or_else(|| args.get("threshold_px"))
                    .and_then(Value::as_f64)
                    .unwrap_or(5.5) as f32;
                let am = args
                    .get("angleMagnetDeg")
                    .or_else(|| args.get("angle_magnet_deg"))
                    .and_then(Value::as_f64)
                    .unwrap_or(3.5) as f32;
                self.set_snap_config(th, am);
                Some(Ok(self.snapshot_with_meta(meta)))
            }
            "set_gizmo_config" => {
                let cfg_val = args.get("config").cloned().unwrap_or(Value::Null);
                match serde_json::from_value::<GizmoConfig>(cfg_val) {
                    Ok(cfg) => {
                        self.set_gizmo_config(cfg);
                        Some(Ok(self.snapshot_with_meta(meta)))
                    }
                    Err(e) => Some(Err(format!("Invalid GizmoConfig: {e}"))),
                }
            }
            "set_interaction_config" => {
                let cfg_val = args.get("config").cloned().unwrap_or(Value::Null);
                match serde_json::from_value::<InteractionConfig>(cfg_val) {
                    Ok(cfg) => {
                        self.set_interaction_config(cfg);
                        Some(Ok(self.snapshot_with_meta(meta)))
                    }
                    Err(e) => Some(Err(format!("Invalid InteractionConfig: {e}"))),
                }
            }
            "set_viewport_config" => {
                let cfg_val = args.get("config").cloned().unwrap_or(Value::Null);
                match serde_json::from_value::<ViewportConfig>(cfg_val) {
                    Ok(cfg) => {
                        self.set_viewport_config(cfg);
                        Some(Ok(self.snapshot_with_meta(meta)))
                    }
                    Err(e) => Some(Err(format!("Invalid ViewportConfig: {e}"))),
                }
            }
            "apply_template" => {
                let tid = args
                    .get("templateId")
                    .or_else(|| args.get("template_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                Some(self.apply_template(tid).map(|()| self.snapshot_with_meta(meta)))
            }
            "reset_demo_scene" => {
                self.reset_demo();
                Some(Ok(self.snapshot_with_meta(meta)))
            }
            "run_ai_command" => {
                let prompt = args.get("prompt").and_then(Value::as_str).unwrap_or("");
                Some(self.run_ai_command(prompt).map(|message| {
                    json!({
                        "message": message,
                        "state": self.snapshot_with_meta(meta),
                    })
                }))
            }
            "undo" => Some(self.undo().map(|()| self.snapshot_with_meta(meta))),
            "redo" => Some(self.redo().map(|()| self.snapshot_with_meta(meta))),
            "add_page" => {
                let name = args.get("name").and_then(Value::as_str).map(String::from);
                let width = args.get("width").and_then(Value::as_u64).map(|v| v as u32);
                let height = args.get("height").and_then(Value::as_u64).map(|v| v as u32);
                let duplicate_current = args
                    .get("duplicateCurrent")
                    .or_else(|| args.get("duplicate_current"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.add_page(name, width, height, duplicate_current);
                Some(Ok(self.snapshot_with_meta(meta)))
            }
            "select_page" => {
                let index = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
                Some(self.select_page(index).map(|()| self.snapshot_with_meta(meta)))
            }
            "duplicate_page" => {
                let index = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(self.session.scene.active_page_index() as u64)
                    as usize;
                Some(
                    self.duplicate_page(index)
                        .map(|_| self.snapshot_with_meta(meta)),
                )
            }
            "delete_page" => {
                let index = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(self.session.scene.active_page_index() as u64)
                    as usize;
                Some(
                    self.delete_page(index)
                        .map(|_| self.snapshot_with_meta(meta)),
                )
            }
            "rename_page" => {
                let index = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(self.session.scene.active_page_index() as u64)
                    as usize;
                let name = args
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                Some(
                    self.rename_page(index, name)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "move_page" => {
                let from = args.get("from").and_then(Value::as_u64).unwrap_or(0) as usize;
                let to = args.get("to").and_then(Value::as_u64).unwrap_or(0) as usize;
                Some(
                    self.move_page(from, to)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "create_motion_track" => {
                let source_str = match args
                    .get("sourceNodeId")
                    .or_else(|| args.get("source_node_id"))
                    .and_then(Value::as_str)
                {
                    Some(v) => v,
                    None => return Some(Err("Missing source_node_id".to_string())),
                };
                let source_id = match Uuid::parse_str(source_str) {
                    Ok(u) => u,
                    Err(e) => return Some(Err(e.to_string())),
                };
                let mode_str = args.get("mode").and_then(Value::as_str).unwrap_or("planar_quad");
                let mode = if mode_str == "point_2d" || mode_str == "point2_d" {
                    rona_core::TrackMode::Point2D
                } else {
                    rona_core::TrackMode::PlanarQuad
                };
                let name = args.get("name").and_then(Value::as_str).map(String::from);
                Some(
                    self.create_motion_track(source_id, mode, name)
                        .map(|_| self.snapshot_with_meta(meta)),
                )
            }
            "rename_motion_track" => {
                let id_str = match args
                    .get("trackId")
                    .or_else(|| args.get("track_id"))
                    .and_then(Value::as_str)
                {
                    Some(v) => v,
                    None => return Some(Err("Missing track_id".to_string())),
                };
                let track_id = match Uuid::parse_str(id_str) {
                    Ok(u) => u,
                    Err(e) => return Some(Err(e.to_string())),
                };
                let name = args.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                Some(
                    self.rename_motion_track(track_id, name)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "update_motion_track_quad" => {
                let id_str = match args
                    .get("trackId")
                    .or_else(|| args.get("track_id"))
                    .and_then(Value::as_str)
                {
                    Some(v) => v,
                    None => return Some(Err("Missing track_id".to_string())),
                };
                let track_id = match Uuid::parse_str(id_str) {
                    Ok(u) => u,
                    Err(e) => return Some(Err(e.to_string())),
                };
                let quad: rona_core::PlanarQuad = match args
                    .get("quad")
                    .cloned()
                    .ok_or_else(|| "Missing quad".to_string())
                    .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
                {
                    Ok(q) => q,
                    Err(e) => return Some(Err(e)),
                };
                let ref_time = args
                    .get("referenceTime")
                    .or_else(|| args.get("reference_time"))
                    .and_then(Value::as_f64);
                Some(
                    self.update_motion_track_quad(track_id, quad, ref_time)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "delete_motion_track" => {
                let id_str = match args
                    .get("trackId")
                    .or_else(|| args.get("track_id"))
                    .and_then(Value::as_str)
                {
                    Some(v) => v,
                    None => return Some(Err("Missing track_id".to_string())),
                };
                let track_id = match Uuid::parse_str(id_str) {
                    Ok(u) => u,
                    Err(e) => return Some(Err(e.to_string())),
                };
                Some(
                    self.delete_motion_track(track_id)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "apply_motion_track" => {
                let id_str = match args
                    .get("trackId")
                    .or_else(|| args.get("track_id"))
                    .and_then(Value::as_str)
                {
                    Some(v) => v,
                    None => return Some(Err("Missing track_id".to_string())),
                };
                let target_str = match args
                    .get("targetNodeId")
                    .or_else(|| args.get("target_node_id"))
                    .and_then(Value::as_str)
                {
                    Some(v) => v,
                    None => return Some(Err("Missing target_node_id".to_string())),
                };
                let track_id = match Uuid::parse_str(id_str) {
                    Ok(u) => u,
                    Err(e) => return Some(Err(e.to_string())),
                };
                let target_id = match Uuid::parse_str(target_str) {
                    Ok(u) => u,
                    Err(e) => return Some(Err(e.to_string())),
                };
                let apply_str = args
                    .get("applyMode")
                    .or_else(|| args.get("apply_mode"))
                    .and_then(Value::as_str)
                    .unwrap_or("transform");
                let apply_mode = if apply_str == "corner_pin" {
                    rona_core::TrackApplyMode::CornerPin
                } else {
                    rona_core::TrackApplyMode::Transform
                };
                let include_scale = args
                    .get("includeScale")
                    .or_else(|| args.get("include_scale"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let include_rotation = args
                    .get("includeRotation")
                    .or_else(|| args.get("include_rotation"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                Some(
                    self.apply_motion_track(track_id, target_id, apply_mode, include_scale, include_rotation)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "export_scene_json" => Some(self.export_scene_json().map(Value::String)),
            "import_scene_json" => {
                let raw = args.get("json").and_then(Value::as_str).unwrap_or("");
                Some(
                    self.import_scene_json(raw)
                        .map(|()| self.snapshot_with_meta(meta)),
                )
            }
            "list_system_fonts" => Some(Ok(json!(self.session.system_font_families()))),
            "list_font_weights" => {
                let family = args
                    .get("family")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                Some(Ok(json!(self.session.available_font_weights(family))))
            }
            "register_font_bytes" => {
                if let Some(arr) = args.get("bytes").and_then(Value::as_array) {
                    let bytes: Vec<u8> = arr
                        .iter()
                        .filter_map(|v| v.as_u64().map(|n| n as u8))
                        .collect();
                    if !bytes.is_empty() {
                        self.session.register_font_bytes(bytes);
                        self.session.mark_dirty();
                    }
                }
                Some(Ok(Value::Null))
            }
            "get_script_catalog" => {
                Some(serde_json::to_value(self.script_catalog()).map_err(|e| e.to_string()))
            }
            "validate_script" => {
                let source = args.get("source").and_then(Value::as_str).unwrap_or("");
                Some(serde_json::to_value(self.validate_script(source)).map_err(|e| e.to_string()))
            }
            "run_script" => {
                let source = args.get("source").and_then(Value::as_str).unwrap_or("");
                let time = args.get("time").and_then(Value::as_f64);
                Some(Ok(self.run_script_eval(source, time)))
            }
            "bake_script" => {
                let source = args.get("source").and_then(Value::as_str).unwrap_or("");
                let time = args.get("time").and_then(Value::as_f64);
                Some(Ok(self.bake_script_eval(source, time)))
            }
            _ => None,
        }
    }

    /// Evaluasi skrip scene (Boa JS) terhadap salinan preview scene pada waktu tertentu
    /// dan mengembalikan log `console.log`, jumlah mutasi, overrides, serta error bila ada.
    /// Single source of truth for the Script API manifest & active package effects (Desktop + Web).
    pub fn script_catalog(&self) -> rona_script::ScriptCatalog {
        rona_script::build_script_catalog(&self.catalog)
    }

    /// Single source of truth for JS syntax validation (Desktop + Web).
    pub fn validate_script(&self, source: &str) -> rona_script::ScriptValidationResult {
        rona_script::validate_script_syntax(source)
    }


    /// Eksekusi skrip sekali pakai (Init / Bake) langsung ke base `self.session.scene`
    /// dengan Undo snapshot — tanpa menyimpannya ke `scene.root.script` sehingga
    /// gizmo tetap bebas dan tidak ada overhead render per-frame.
    pub fn bake_script_eval(&mut self, source: &str, time: Option<f64>) -> Value {
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return json!({
                "ok": true,
                "error": Value::Null,
                "logs": [],
                "overrides": {},
                "mutations_applied": 0,
                "controlled_nodes": {}
            });
        }
        let Some(rt) = self.session.script_runtime.clone() else {
            return json!({
                "ok": false,
                "error": "Script runtime is not initialized in this environment.",
                "logs": [],
                "overrides": {},
                "mutations_applied": 0,
                "controlled_nodes": {}
            });
        };
        let t = time.unwrap_or(self.session.clock.time);
        let dur = self.session.scene.root.timing.duration.unwrap_or(10.0).max(0.05);
        let mut inputs = std::collections::HashMap::new();
        for inp in &self.session.scene.inputs {
            inputs.insert(inp.key.clone(), inp.default_value.clone());
        }
        for (k, v) in &self.session.inputs {
            inputs.insert(k.clone(), v.clone());
        }
        let ctx = rona_core::ScriptEvalContext {
            time: t,
            duration: dur,
            scene_width: self.session.scene.width,
            scene_height: self.session.scene.height,
            fps: self.session.scene.fps,
            inputs,
            assets: Vec::new(),
            current_node_id: None,
            local_time: t,
        };
        let mut candidate = self.session.scene.clone();
        match rt.run_eval(trimmed, &mut candidate, &ctx) {
            Ok(out) => {
                if out.mutations_applied > 0 {
                    self.record_undo();
                    self.session.scene = candidate;
                    self.session.mark_dirty();
                }
                for (k, v) in &out.overrides {
                    self.session.inputs.insert(k.clone(), v.clone());
                }
                json!({
                    "ok": true,
                    "error": Value::Null,
                    "logs": out.logs,
                    "overrides": out.overrides,
                    "mutations_applied": out.mutations_applied,
                    "controlled_nodes": out.controlled_nodes,
                    "engine": rt.engine_name()
                })
            }
            Err(err) => json!({
                "ok": false,
                "error": err,
                "logs": [],
                "overrides": {},
                "mutations_applied": 0,
                "controlled_nodes": {},
                "engine": rt.engine_name()
            }),
        }
    }

    pub fn run_script_eval(&self, source: &str, time: Option<f64>) -> Value {
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return json!({
                "ok": true,
                "error": Value::Null,
                "logs": [],
                "overrides": {},
                "mutations_applied": 0,
                "engine": self.session.script_runtime.as_ref().map(|rt| rt.engine_name()).unwrap_or("boa")
            });
        }
        let Some(rt) = self.session.script_runtime.as_ref() else {
            return json!({
                "ok": false,
                "error": "ECMAScript runtime (Boa JS) is not initialized in this environment.",
                "logs": [],
                "overrides": {},
                "mutations_applied": 0,
                "engine": "none"
            });
        };
        let mut preview_scene = self.session.scene.clone();
        let t = time.unwrap_or(self.session.clock.time);
        let dur = preview_scene.root.timing.duration.unwrap_or(10.0).max(0.05);
        let mut inputs = std::collections::HashMap::new();
        for inp in &preview_scene.inputs {
            inputs.insert(inp.key.clone(), inp.default_value.clone());
        }
        for (k, v) in &self.session.inputs {
            inputs.insert(k.clone(), v.clone());
        }
        let ctx = rona_core::ScriptEvalContext {
            time: t,
            duration: dur,
            scene_width: preview_scene.width,
            scene_height: preview_scene.height,
            fps: preview_scene.fps,
            inputs,
            assets: Vec::new(),
            current_node_id: None,
            local_time: t,
        };
        match rt.run_eval(trimmed, &mut preview_scene, &ctx) {
            Ok(out) => json!({
                "ok": true,
                "error": Value::Null,
                "logs": out.logs,
                "overrides": out.overrides,
                "mutations_applied": out.mutations_applied,
                "controlled_nodes": out.controlled_nodes,
                "engine": rt.engine_name()
            }),
            Err(err) => json!({
                "ok": false,
                "error": err,
                "logs": [],
                "overrides": {},
                "mutations_applied": 0,
                "engine": rt.engine_name()
            }),
        }
    }

    /// Menyisipkan `node` ke dalam `parent_id` tertentu (atau ke `root.children` jika `None`).
    pub fn insert_node_into(&mut self, node: Node, parent_id: Option<&str>) {
        if let Some(pid_str) = parent_id.filter(|s| !s.trim().is_empty()) {
            if let Ok(pid) = Uuid::parse_str(pid_str) {
                if let Some(parent) = self.session.scene.root.find_mut(pid) {
                    parent.children.push(node);
                    return;
                }
            }
        }
        self.session.scene.root.children.push(node);
    }

    /// Merapatkan (ripple-compact) seluruh klip `Video`/`Image` di dalam container `parent_id` (atau root)
    /// agar berurutan rapat mulai dari `0.0`.
    pub fn compact_children(&mut self, parent_id: Option<&str>) {
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let parsed_pid = parent_id
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| Uuid::parse_str(s).ok());
        let target_children = if let Some(pid) = parsed_pid {
            let Some(parent) = self.session.scene.root.find_mut(pid) else {
                return;
            };
            &mut parent.children
        } else {
            &mut self.session.scene.root.children
        };

        let mut videos: Vec<(usize, f64)> = target_children
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                matches!(c.content, Content::Video { .. } | Content::Image { .. })
                    && (parsed_pid.is_some() || c.role.as_deref() != Some("reel_track_overlay"))
            })
            .map(|(idx, c)| (idx, c.timing.start.max(0.0)))
            .collect();
        if videos.is_empty() {
            return;
        }
        videos.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let mut cursor = 0.0_f64;
        for (idx, _) in videos {
            if let Some(node) = target_children.get_mut(idx) {
                let d = node.timing.duration.unwrap_or(scene_dur).max(0.1);
                node.timing.start = cursor;
                node.timing.duration = Some(d);
                cursor += d;
            }
        }
        sync_transitions_in_tree(&mut self.session.scene.root);
    }

    pub fn compact_primary_video_track(&mut self) {
        self.compact_children(None);
    }

    pub fn add_node(&mut self, kind: &str, name: Option<&str>) -> Result<(), String> {
        self.add_node_with_options(kind, name, None, None, true)
    }

    /// API generik menambah node (`group`, `rect`, `ellipse`, `text`, `effect:*`) ke `parent_id` mana saja
    /// dengan opsional `role` dan kontrol seleksi.
    pub fn add_node_with_options(
        &mut self,
        kind: &str,
        name: Option<&str>,
        parent_id: Option<&str>,
        role: Option<&str>,
        select: bool,
    ) -> Result<(), String> {
        let idx = self.next_item_counter;
        self.next_item_counter += 1;

        let offset = ((idx % 6) as f32) * 28.0;
        let base_x = 180.0 + offset;
        let base_y = 140.0 + offset;
        let scene_dur = self.session.scene.effective_duration();
        let sw = self.session.scene.width as f32;
        let sh = self.session.scene.height as f32;

        let target_is_concrete_node = parent_id
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| Uuid::parse_str(s).ok())
            .and_then(|pid| find_node_ref(&self.session.scene.root, pid))
            .is_some_and(|p| !matches!(p.content, Content::Empty));

        let mut node = if let Some(effect_id) = kind.strip_prefix("effect:") {
            let desc = self
                .catalog
                .get_effect(effect_id)
                .ok_or_else(|| format!("Efek '{effect_id}' tidak ditemukan di katalog rona-base"))?;
            let label = name.unwrap_or(&desc.label);
            let mut n = if target_is_concrete_node {
                let mut fx = Node::new(label, Content::Effect(desc.default_spec()))
                    .with_frame(Frame::full());
                fx.timing.start = 0.0;
                fx.timing.duration = None;
                fx
            } else {
                Node::new(label, Content::Effect(desc.default_spec()))
                    .with_frame(Frame::rect(0.0, 0.0, sw, sh))
                    .with_timing(0.0, scene_dur)
            };
            n.style.opacity = 1.0;
            n
        } else {
            match kind {
                "group" => Node::new(name.unwrap_or(&format!("Group {idx}")), Content::Empty)
                    .with_frame(Frame::rect(0.0, 0.0, sw, sh)),
                "text" => {
                    let mut doc = TextDoc::plain(format!("Headline {idx}"));
                    doc.font_size = 52.0;
                    doc.font_weight = 700;
                    doc.align = TextAlign::Center;
                    doc.vertical_align = VerticalAlign::Middle;

                    let mut n = Node::new(
                        name.unwrap_or(&format!("Text {idx}")),
                        Content::Text(doc),
                    )
                    .with_frame(Frame::at(base_x, base_y))
                    .with_timing(0.0, scene_dur);
                    n.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
                    n
                }
                other => {
                    if let Some(desc) = self.catalog.get_shape(other) {
                        let label = name.unwrap_or(&desc.label);
                        let mut n = Node::new(
                            format!("{label} {idx}").trim().to_string(),
                            Content::shape(desc.geometry.clone()),
                        )
                        .with_frame(Frame::rect(base_x, base_y, desc.width, desc.height))
                        .with_timing(0.0, scene_dur);
                        if !desc.fill_hex.is_empty() {
                            n.style.fills =
                                vec![Bindable::Static(Paint::solid(desc.fill_hex.as_str()))];
                        }
                        if desc.corners > 0.0 {
                            n.style.corners = CornerSpec::all(desc.corners);
                        }
                        if desc.stroke_width > 0.0 && !desc.stroke_hex.is_empty() {
                            n.style.strokes = vec![StrokeSpec {
                                paint: Bindable::Static(Paint::solid(desc.stroke_hex.as_str())),
                                width: desc.stroke_width,
                                ..StrokeSpec::default()
                            }];
                        }
                        n
                    } else if let Some(desc) = self.catalog.get_element(other) {
                        let label = name.unwrap_or(&desc.label);
                        let dw = desc.width.max(1) as f32;
                        let dh = desc.height.max(1) as f32;
                        let target_w = (sw * 0.24).clamp(120.0, 420.0);
                        let target_h = (target_w * (dh / dw)).max(1.0);
                        let dur = desc.duration.or(scene_dur);
                        Node::new(
                            format!("{label} {idx}").trim().to_string(),
                            Content::Composition {
                                element_id: Some(desc.id.clone()),
                                scene: desc.scene.clone().map(Box::new),
                                in_point: 0.0,
                                speed: 1.0,
                                loop_media: desc.duration.is_some(),
                                inputs: std::collections::HashMap::new(),
                            },
                        )
                        .with_frame(Frame::rect(base_x, base_y, target_w, target_h))
                        .with_timing(0.0, dur)
                    } else if let Some(desc) = self.catalog.get_text_preset(other).cloned() {
                        let sample = if desc.sample_text.trim().is_empty() {
                            format!("Teks {idx}")
                        } else {
                            desc.sample_text.clone()
                        };
                        let mut doc = TextDoc::plain(sample);
                        doc.font_family = desc.font_family.clone();
                        doc.font_size = desc.font_size;
                        doc.font_weight = desc.font_weight;
                        doc.italic = desc.italic;
                        doc.letter_spacing = desc.letter_spacing;
                        doc.line_height = desc.line_height;
                        doc.align = TextAlign::Center;
                        doc.vertical_align = VerticalAlign::Middle;
                        if desc.uppercase {
                            doc.text_transform = TextTransform::Uppercase;
                        }
                        if let Some(bg_hex) = desc.bg_hex.as_deref().filter(|s| !s.trim().is_empty()) {
                            doc.background = Some(rona_core::TextBackground {
                                paint: Bindable::Static(Paint::solid(bg_hex)),
                                padding: rona_core::Vec2::new(desc.bg_padding_x, desc.bg_padding_y),
                                corner_radius: desc.bg_radius,
                                mode: rona_core::TextBackgroundMode::default(),
                            });
                        }
                        let label = name.unwrap_or(&desc.label);
                        let mut n = Node::new(label, Content::Text(doc))
                            .with_frame(Frame::at(base_x, base_y))
                            .with_timing(0.0, scene_dur);
                        if !desc.fill_hex.is_empty() {
                            n.style.fills = vec![Bindable::Static(Paint::solid(desc.fill_hex.as_str()))];
                        }
                        if let Some(stroke_hex) = desc.stroke_hex.as_deref().filter(|s| !s.trim().is_empty()) {
                            if desc.stroke_width > 0.0 {
                                n.style.strokes = vec![StrokeSpec {
                                    paint: Bindable::Static(Paint::solid(stroke_hex)),
                                    width: desc.stroke_width,
                                    align: rona_core::StrokeAlign::Outside,
                                    ..StrokeSpec::default()
                                }];
                            }
                        }
                        if let Some(shadow_hex) = desc.shadow_hex.as_deref().filter(|s| !s.trim().is_empty()) {
                            n.style.shadows = vec![rona_core::ShadowSpec {
                                inset: false,
                                color: Bindable::Static(Color::hex(shadow_hex)),
                                offset: rona_core::Vec2::new(desc.shadow_offset_x, desc.shadow_offset_y),
                                blur: desc.shadow_blur,
                                spread: 0.0,
                            }];
                        }
                        if let Some(anim_in) = desc.anim_in.as_deref().filter(|s| !s.trim().is_empty()) {
                            if let Some(anim_desc) = self.catalog.get_animation(anim_in) {
                                for (prop_path, track) in &anim_desc.animation.tracks {
                                    n.anim.tracks.insert(prop_path.clone(), track.clone());
                                }
                                n.extras.insert("anim_in".to_string(), json!(anim_desc.id));
                            }
                        }
                        n
                    } else {
                        return Err(format!("Jenis node tidak dikenal: '{other}'"));
                    }
                }
            }
        };

        if let Some(r) = role.filter(|s| !s.trim().is_empty()) {
            node.role = Some(r.to_string());
        }

        let new_id = node.id;
        self.record_undo();
        self.insert_node_into(node, parent_id);
        self.sync_timeline_duration();
        if select {
            self.session.gizmo.set_selection(vec![new_id]);
        }
        self.session.mark_dirty();
        Ok(())
    }

    pub fn update_node(&mut self, node_id: &str, patch: &Value) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let obj = patch
            .as_object()
            .ok_or_else(|| "Patch properti harus berupa objek JSON".to_string())?;

        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        let shape_uid_opt = obj
            .get("text_path_from_shape_id")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw.trim()).ok());
        let touches_text_metrics = obj.contains_key("text")
            || obj.contains_key("text_spans")
            || obj.contains_key("font_size")
            || obj.contains_key("font_family")
            || obj.contains_key("font_weight")
            || obj.contains_key("italic")
            || obj.contains_key("line_height")
            || obj.contains_key("letter_spacing")
            || obj.contains_key("text_transform");
        let explicit_xy = obj.contains_key("x") || obj.contains_key("y");
        let auto_text_uv: Option<(f32, f32)> = if touches_text_metrics && !explicit_xy {
            find_node_ref(&self.session.scene.root, id).and_then(|n| {
                if let Content::Text(ref doc) = n.content {
                    if n.frame.width.is_auto() || n.frame.height.is_auto() {
                        let u = match doc.align {
                            TextAlign::Left | TextAlign::Justify => 0.0_f32,
                            TextAlign::Center => 0.5_f32,
                            TextAlign::Right => 1.0_f32,
                        };
                        let v = match doc.vertical_align {
                            VerticalAlign::Top => 0.0_f32,
                            VerticalAlign::Middle => 0.5_f32,
                            VerticalAlign::Bottom => 1.0_f32,
                        };
                        return Some((u, v));
                    }
                }
                None
            })
        } else {
            None
        };

        #[allow(clippy::type_complexity)]
        let (eval_wh, shape_wh, old_text_anchor): ((f32, f32), (f32, f32), Option<(f32, f32, f32, f32)>) = {
            let plan = self.session.evaluate();
            let cur_item = plan.items.iter().find(|it| it.node_id == id);
            let wh = cur_item
                .map(|it| (it.local_bounds.width().max(24.0), it.local_bounds.height().max(24.0)))
                .unwrap_or((320.0, 80.0));
            let swh = shape_uid_opt
                .and_then(|suid| {
                    plan.items.iter().find(|it| it.node_id == suid).map(|it| {
                        (
                            it.local_bounds.width().max(16.0),
                            it.local_bounds.height().max(16.0),
                        )
                    })
                })
                .unwrap_or((240.0, 240.0));
            let anchor_pin = auto_text_uv.and_then(|(u, v)| {
                let it = cur_item?;
                let lx = it.local_bounds.min_x + it.local_bounds.width() * u;
                let ly = it.local_bounds.min_y + it.local_bounds.height() * v;
                let m = it.world_matrix;
                let wx = m[0] * lx + m[2] * ly + m[4];
                let wy = m[1] * lx + m[3] * ly + m[5];
                Some((u, v, wx, wy))
            });
            (wh, swh, anchor_pin)
        };
        let shape_path_from_scene: Option<String> = shape_uid_opt.and_then(|shape_uid| {
            let src_node = find_node_ref(&self.session.scene.root, shape_uid)?;
            let Content::Shape { geometry: geo, .. } = &src_node.content else {
                return None;
            };
            let cr = src_node.style.corners.radius[0].max(0.0);
            let d = geo.to_svg_path(shape_wh.0, shape_wh.1, cr);
            if d.trim().is_empty() { None } else { Some(d) }
        });
        let abs_start = find_node_abs_start(&self.session.scene.root, id, 0.0).unwrap_or(0.0);
        let scene_w = self.session.scene.width.max(1) as f32;
        let scene_h = self.session.scene.height.max(1) as f32;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let local_t = (self.session.clock.time - abs_start).max(0.0);
        self.record_undo();
        let node = find_node_mut(&mut self.session.scene.root, id)
            .ok_or_else(|| format!("Node '{node_id}' tidak ditemukan"))?;
        let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
        let clamped_t = local_t.clamp(0.0, node_dur);

        if let Some(name) = obj.get("name").and_then(Value::as_str) {
            node.name = name.to_string();
        }
        if let Some(vis) = obj.get("visible").and_then(Value::as_bool) {
            node.visible = vis;
        }
        if let Some(locked) = obj.get("locked").and_then(Value::as_bool) {
            node.locked = locked;
        }
        if let Some(role_val) = obj.get("role") {
            node.role = role_val
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
        }
        if let Some(z_val) = obj.get("z").and_then(Value::as_i64) {
            node.frame.z = z_val.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        }
        if let Some(x) = obj.get("x").and_then(Value::as_f64) {
            let v = x as f32;
            node.frame.x = Length::Px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_X, clamped_t, node_dur, v);
        }
        if let Some(y) = obj.get("y").and_then(Value::as_f64) {
            let v = y as f32;
            node.frame.y = Length::Px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_Y, clamped_t, node_dur, v);
        }
        if let Some(w) = obj.get("w").and_then(Value::as_f64) {
            let v = (w as f32).max(1.0);
            node.frame.width = SizeSpec::px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_WIDTH, clamped_t, node_dur, v);
        }
        if let Some(h) = obj.get("h").and_then(Value::as_f64) {
            let v = (h as f32).max(1.0);
            node.frame.height = SizeSpec::px(v);
            upsert_if_keyframed(node, anim_prop::FRAME_HEIGHT, clamped_t, node_dur, v);
        }
        if let Some(rot) = obj.get("rotation").and_then(Value::as_f64) {
            let v = rot as f32;
            node.transform.rotation = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_ROTATION, clamped_t, node_dur, v);
        }
        if let Some(sx) = obj.get("scale_x").and_then(Value::as_f64) {
            let v = (sx as f32).clamp(-10.0, 10.0);
            node.transform.scale.x = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SCALE_X, clamped_t, node_dur, v);
        }
        if let Some(sy) = obj.get("scale_y").and_then(Value::as_f64) {
            let v = (sy as f32).clamp(-10.0, 10.0);
            node.transform.scale.y = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SCALE_Y, clamped_t, node_dur, v);
        }
        if let Some(skx) = obj.get("skew_x").and_then(Value::as_f64) {
            let v = (skx as f32).clamp(-60.0, 60.0);
            node.transform.skew.x = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SKEW_X, clamped_t, node_dur, v);
        }
        if let Some(sky) = obj.get("skew_y").and_then(Value::as_f64) {
            let v = (sky as f32).clamp(-60.0, 60.0);
            node.transform.skew.y = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_SKEW_Y, clamped_t, node_dur, v);
        }
        if let Some(ax) = obj.get("anchor_x").and_then(Value::as_f64) {
            let v = (ax as f32).clamp(0.0, 1.0);
            node.transform.anchor.x = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_ANCHOR_X, clamped_t, node_dur, v);
        }
        if let Some(ay) = obj.get("anchor_y").and_then(Value::as_f64) {
            let v = (ay as f32).clamp(0.0, 1.0);
            node.transform.anchor.y = v;
            upsert_if_keyframed(node, anim_prop::TRANSFORM_ANCHOR_Y, clamped_t, node_dur, v);
        }
        if let Some(op) = obj.get("opacity").and_then(Value::as_f64) {
            let v = (op as f32).clamp(0.0, 1.0);
            node.style.opacity = v;
            upsert_if_keyframed(node, anim_prop::STYLE_OPACITY, clamped_t, node_dur, v);
        }
        let mut uniform_corner_patch: Option<f32> = None;
        let mut per_corner_patched = false;
        if let Some(radius) = obj.get("corner_radius").and_then(Value::as_f64) {
            let v = (radius as f32).max(0.0);
            node.style.corners.radius = [v; 4];
            uniform_corner_patch = Some(v);
            upsert_if_keyframed(node, anim_prop::STYLE_CORNER_RADIUS, clamped_t, node_dur, v);
        }
        if let Some(sm) = obj.get("corner_smoothing").and_then(Value::as_f64) {
            node.style.corners.smoothing = (sm as f32).clamp(0.0, 1.0);
        }
        if let Some(arr) = obj.get("corner_radii").and_then(Value::as_array) {
            if arr.len() == 4 {
                for (idx, item) in arr.iter().enumerate() {
                    if let Some(v) = item.as_f64() {
                        node.style.corners.radius[idx] = (v as f32).max(0.0);
                        per_corner_patched = true;
                    }
                }
            }
        }
        for (idx, key) in ["corner_tl", "corner_tr", "corner_br", "corner_bl"].iter().enumerate() {
            if let Some(v) = obj.get(*key).and_then(Value::as_f64) {
                node.style.corners.radius[idx] = (v as f32).max(0.0);
                per_corner_patched = true;
            }
        }
        // Sinkronkan perubahan corner radius dari Inspector ke VectorNetwork pada node Path
        // (termasuk Rect yang telah dikonversi via Direct Selection + Warp).
        if uniform_corner_patch.is_some() || per_corner_patched {
            let fw = node.frame.width.value.resolve_or(scene_w, 100.0).max(1.0);
            let fh = node.frame.height.value.resolve_or(scene_h, 100.0).max(1.0);
            let radii = node.style.corners.radius;
            if let Content::Shape { geometry: ShapeGeometry::Path {
                ref mut d,
                view_box,
                network: Some(ref mut net),
                ..
            }, .. } = node.content
            {
                let vb_scale = if let Some([_, _, vw, vh]) = view_box {
                    if vw > 1e-3 && vh > 1e-3 {
                        ((fw / vw) + (fh / vh)) * 0.5
                    } else {
                        1.0
                    }
                } else {
                    1.0
                }
                .max(1e-3);
                if let Some(u) = uniform_corner_patch {
                    let r_vb = (u / vb_scale).max(0.0);
                    for v in &mut net.vertices {
                        v.corner_radius = r_vb;
                    }
                }
                if per_corner_patched {
                    if net.vertices.len() == 4 {
                        for (idx, v) in net.vertices.iter_mut().enumerate() {
                            v.corner_radius = (radii[idx] / vb_scale).max(0.0);
                        }
                    } else {
                        let max_r = radii.iter().copied().fold(0.0_f32, f32::max);
                        let r_vb = (max_r / vb_scale).max(0.0);
                        for v in &mut net.vertices {
                            v.corner_radius = r_vb;
                        }
                    }
                }
                *d = Bindable::static_val(net.to_svg_path());
            }
        }
        let has_fill_patch = obj.contains_key("fill_hex")
            || obj.contains_key("fill_kind")
            || obj.contains_key("fill_hex_2")
            || obj.contains_key("fill_angle");
        if has_fill_patch {
            let cur_paint = node.style.fills.first().map(|f| f.fallback());
            let cur_kind = match cur_paint {
                Some(Paint::LinearGradient { .. }) => "linear",
                Some(Paint::RadialGradient { .. }) => "radial",
                Some(Paint::ConicGradient { .. }) => "conic",
                _ => "solid",
            };
            let cur_c1 = cur_paint
                .map(|p| p.primary_color().to_string())
                .unwrap_or_else(|| "#FFFFFF".to_string());
            let cur_c2 = match cur_paint {
                Some(Paint::LinearGradient { stops, .. })
                | Some(Paint::RadialGradient { stops, .. })
                | Some(Paint::ConicGradient { stops, .. }) => stops
                    .last()
                    .map(|s| s.color.0.clone())
                    .unwrap_or_else(|| "#6366F1".to_string()),
                _ => "#6366F1".to_string(),
            };
            let cur_angle = match cur_paint {
                Some(Paint::LinearGradient { start, end, .. }) => {
                    (end.y - start.y).atan2(end.x - start.x).to_degrees()
                }
                Some(Paint::ConicGradient { start_angle_deg, .. }) => *start_angle_deg,
                _ => 45.0,
            };
            let kind = obj.get("fill_kind").and_then(Value::as_str).unwrap_or(cur_kind);
            let c1 = obj
                .get("fill_hex")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or(cur_c1);
            let c2 = obj
                .get("fill_hex_2")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or(cur_c2);
            let angle = obj
                .get("fill_angle")
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .unwrap_or(cur_angle);
            let stops = vec![
                rona_core::GradientStop { offset: 0.0, color: rona_core::Color::hex(c1.as_str()) },
                rona_core::GradientStop { offset: 1.0, color: rona_core::Color::hex(c2.as_str()) },
            ];
            let paint = match kind {
                "linear" => {
                    let rad = angle.to_radians();
                    let dx = rad.cos() * 0.5;
                    let dy = rad.sin() * 0.5;
                    Paint::LinearGradient {
                        start: rona_core::Vec2::new(0.5 - dx, 0.5 - dy),
                        end: rona_core::Vec2::new(0.5 + dx, 0.5 + dy),
                        stops,
                    }
                }
                "radial" => Paint::RadialGradient {
                    center: rona_core::Vec2::new(0.5, 0.5),
                    radius: 0.7,
                    focal: None,
                    stops,
                },
                "conic" => Paint::ConicGradient {
                    center: rona_core::Vec2::new(0.5, 0.5),
                    start_angle_deg: angle,
                    stops,
                },
                _ => Paint::solid(c1.as_str()),
            };
            node.style.fills = vec![Bindable::Static(paint)];
        }
        // Auto Layout (Flex / Grid)
        let has_layout_patch = obj.contains_key("layout_mode")
            || obj.contains_key("layout_direction")
            || obj.contains_key("layout_gap")
            || obj.contains_key("layout_padding")
            || obj.contains_key("layout_align")
            || obj.contains_key("layout_justify")
            || obj.contains_key("layout_grid_columns");
        if has_layout_patch {
            if let Some("none") = obj.get("layout_mode").and_then(Value::as_str) {
                node.layout = None;
            } else {
                let mut lay = node.layout.clone().unwrap_or_default();
                if let Some(m) = obj.get("layout_mode").and_then(Value::as_str) {
                    lay.mode = match m {
                        "grid" => rona_core::LayoutMode::Grid,
                        _ => rona_core::LayoutMode::Flex,
                    };
                }
                if let Some(d) = obj.get("layout_direction").and_then(Value::as_str) {
                    lay.direction = match d {
                        "column" => rona_core::LayoutDirection::Column,
                        _ => rona_core::LayoutDirection::Row,
                    };
                }
                if let Some(g) = obj.get("layout_gap").and_then(Value::as_f64) {
                    lay.gap = rona_core::Vec2::splat((g as f32).max(0.0));
                }
                if let Some(pad) = obj.get("layout_padding").and_then(Value::as_f64) {
                    let pv = (pad as f32).max(0.0);
                    lay.padding = rona_core::Edges::all(pv);
                }
                if let Some(a) = obj.get("layout_align").and_then(Value::as_str) {
                    lay.align = match a {
                        "center" => rona_core::LayoutAlign::Center,
                        "end" => rona_core::LayoutAlign::End,
                        "stretch" => rona_core::LayoutAlign::Stretch,
                        _ => rona_core::LayoutAlign::Start,
                    };
                }
                if let Some(j) = obj.get("layout_justify").and_then(Value::as_str) {
                    lay.justify = match j {
                        "center" => rona_core::LayoutJustify::Center,
                        "end" => rona_core::LayoutJustify::End,
                        "space_between" => rona_core::LayoutJustify::SpaceBetween,
                        "space_around" => rona_core::LayoutJustify::SpaceAround,
                        "space_evenly" => rona_core::LayoutJustify::SpaceEvenly,
                        _ => rona_core::LayoutJustify::Start,
                    };
                }
                if let Some(cols) = obj.get("layout_grid_columns").and_then(Value::as_u64) {
                    lay.columns = Some((cols as u32).clamp(1, 12));
                }
                node.layout = Some(lay);
            }
        }
        if let Some(bm) = obj.get("blend_mode").and_then(Value::as_str) {
            node.style.blend_mode = parse_blend_mode(bm);
        }
        if let Some(clip) = obj.get("clip_content").and_then(Value::as_bool) {
            node.style.clip_content = clip;
        }
        if obj.contains_key("stroke_width")
            || obj.contains_key("stroke_hex")
            || obj.contains_key("stroke_align")
            || obj.contains_key("stroke_cap")
            || obj.contains_key("stroke_join")
            || obj.contains_key("stroke_dash")
        {
            let existing = node.style.strokes.first().cloned();
            let cur_width = existing.as_ref().map(|s| s.width).unwrap_or(0.0);
            let cur_hex = existing
                .as_ref()
                .and_then(|s| match s.paint.fallback() {
                    Paint::Solid(c) => Some(c.0.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "#FFFFFF".to_string());
            let default_align = if matches!(node.content, Content::Text(_)) {
                rona_core::StrokeAlign::Outside
            } else {
                rona_core::StrokeAlign::Center
            };
            let cur_align = existing
                .as_ref()
                .map(|s| s.align)
                .unwrap_or(default_align);
            let next_w = obj
                .get("stroke_width")
                .and_then(Value::as_f64)
                .map(|v| (v as f32).max(0.0))
                .unwrap_or(cur_width);
            let next_hex = obj
                .get("stroke_hex")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or(cur_hex);
            let next_align = obj
                .get("stroke_align")
                .and_then(Value::as_str)
                .map(|a| match a {
                    "outside" => rona_core::StrokeAlign::Outside,
                    "inside" => rona_core::StrokeAlign::Inside,
                    _ => rona_core::StrokeAlign::Center,
                })
                .unwrap_or(cur_align);
            let mut next_spec = existing.unwrap_or_default();
            next_spec.paint = Bindable::Static(Paint::solid(next_hex));
            next_spec.width = next_w;
            next_spec.align = next_align;
            if let Some(cap) = obj.get("stroke_cap").and_then(Value::as_str) {
                next_spec.line_cap = match cap {
                    "butt" => rona_core::LineCap::Butt,
                    "square" => rona_core::LineCap::Square,
                    _ => rona_core::LineCap::Round,
                };
            }
            if let Some(join) = obj.get("stroke_join").and_then(Value::as_str) {
                next_spec.line_join = match join {
                    "miter" => rona_core::LineJoin::Miter,
                    "bevel" => rona_core::LineJoin::Bevel,
                    _ => rona_core::LineJoin::Round,
                };
            }
            if let Some(dash) = obj.get("stroke_dash").and_then(Value::as_str) {
                let prev_offset = next_spec.dash.as_ref().map(|d| d.offset).unwrap_or(0.0);
                next_spec.dash = match dash {
                    "dashed" => Some(rona_core::DashSpec {
                        pattern: vec![8.0, 6.0],
                        offset: prev_offset,
                    }),
                    "dotted" => Some(rona_core::DashSpec {
                        pattern: vec![2.0, 4.0],
                        offset: prev_offset,
                    }),
                    _ => None,
                };
            }
            if next_w <= 0.01 {
                node.style.strokes.clear();
            } else {
                node.style.strokes = vec![next_spec];
            }
        }
        if obj.contains_key("shadow_enabled")
            || obj.contains_key("shadow_blur")
            || obj.contains_key("shadow_offset_x")
            || obj.contains_key("shadow_offset_y")
            || obj.contains_key("shadow_hex")
        {
            let cur = node.style.shadows.iter().find(|s| !s.inset).cloned();
            let enabled = obj
                .get("shadow_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            node.style.shadows.retain(|s| s.inset);
            if enabled {
                let mut sh = cur.unwrap_or_default();
                sh.inset = false;
                if let Some(b) = obj.get("shadow_blur").and_then(Value::as_f64) {
                    sh.blur = (b as f32).clamp(0.0, 200.0);
                }
                if let Some(ox) = obj.get("shadow_offset_x").and_then(Value::as_f64) {
                    sh.offset.x = ox as f32;
                }
                if let Some(oy) = obj.get("shadow_offset_y").and_then(Value::as_f64) {
                    sh.offset.y = oy as f32;
                }
                if let Some(hx) = obj.get("shadow_hex").and_then(Value::as_str) {
                    if !hx.trim().is_empty() {
                        sh.color = Bindable::Static(Color::hex(hx.trim()));
                    }
                }
                node.style.shadows.insert(0, sh);
            }
        }
        if obj.contains_key("inner_shadow_enabled")
            || obj.contains_key("inner_shadow_blur")
            || obj.contains_key("inner_shadow_spread")
            || obj.contains_key("inner_shadow_offset_x")
            || obj.contains_key("inner_shadow_offset_y")
            || obj.contains_key("inner_shadow_hex")
        {
            let cur = node.style.shadows.iter().find(|s| s.inset).cloned();
            let enabled = obj
                .get("inner_shadow_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            node.style.shadows.retain(|s| !s.inset);
            if enabled {
                let mut sh = cur.unwrap_or_else(|| rona_core::ShadowSpec {
                    inset: true,
                    color: Bindable::Static(Color::hex("#00000099")),
                    offset: rona_core::Vec2::new(0.0, 2.0),
                    blur: 10.0,
                    spread: 0.0,
                });
                sh.inset = true;
                if let Some(b) = obj.get("inner_shadow_blur").and_then(Value::as_f64) {
                    sh.blur = (b as f32).clamp(0.0, 200.0);
                }
                if let Some(sp) = obj.get("inner_shadow_spread").and_then(Value::as_f64) {
                    sh.spread = (sp as f32).clamp(0.0, 1.0);
                }
                if let Some(ox) = obj.get("inner_shadow_offset_x").and_then(Value::as_f64) {
                    sh.offset.x = ox as f32;
                }
                if let Some(oy) = obj.get("inner_shadow_offset_y").and_then(Value::as_f64) {
                    sh.offset.y = oy as f32;
                }
                if let Some(hx) = obj.get("inner_shadow_hex").and_then(Value::as_str) {
                    if !hx.trim().is_empty() {
                        sh.color = Bindable::Static(Color::hex(hx.trim()));
                    }
                }
                node.style.shadows.push(sh);
            }
        }
        if let Some(mask_val) = obj.get("mask") {
            if mask_val.is_null() {
                node.style.masks.clear();
            } else if let Some(mobj) = mask_val.as_object() {
                let mask_id_opt = mobj
                    .get("mask_node_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .and_then(|s| Uuid::parse_str(s.trim()).ok());
                if let Some(mask_uid) = mask_id_opt {
                    let kind = match mobj.get("kind").and_then(Value::as_str).unwrap_or("alpha") {
                        "luminance" => MaskKind::Luminance,
                        "inverted_alpha" => MaskKind::InvertedAlpha,
                        "inverted_luminance" => MaskKind::InvertedLuminance,
                        _ => MaskKind::Alpha,
                    };
                    let feather = mobj
                        .get("feather")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                        .clamp(0.0, 200.0) as f32;
                    let keep_mask_visible = mobj
                        .get("keep_mask_visible")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    node.style.masks = vec![MaskSpec {
                        mask_node_id: Some(mask_uid),
                        kind,
                        mode: MaskCombineMode::Add,
                        feather,
                        keep_mask_visible,
                    }];
                } else {
                    node.style.masks.clear();
                }
            }
        }

        if let Some(fit_str) = obj.get("media_fit").and_then(Value::as_str) {
            let parsed_fit = match fit_str {
                "contain" => Some(MediaFit::Contain),
                "cover" => Some(MediaFit::Cover),
                "fill" => Some(MediaFit::Fill),
                "none" => Some(MediaFit::None),
                _ => None,
            };
            if let Some(f) = parsed_fit {
                match node.content {
                    Content::Image { ref mut fit, .. } | Content::Video { ref mut fit, .. } => {
                        *fit = f;
                    }
                    _ => {}
                }
            }
        }
        if let Content::Image { ref mut focal, .. } = node.content {
            if let Some(fx) = obj.get("focal_x").and_then(Value::as_f64) {
                focal.x = (fx as f32).clamp(0.0, 1.0);
            }
            if let Some(fy) = obj.get("focal_y").and_then(Value::as_f64) {
                focal.y = (fy as f32).clamp(0.0, 1.0);
            }
        }

        if let Content::Text(ref mut doc) = node.content {
            if let Some(arr) = obj.get("text_spans").and_then(Value::as_array) {
                let mut parsed_spans: Vec<TextSpan> = Vec::with_capacity(arr.len().max(1));
                for item in arr {
                    let Some(sp_obj) = item.as_object() else { continue };
                    let txt = sp_obj
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let mut sp = TextSpan::plain(txt);
                    if let Some(w) = sp_obj.get("font_weight").and_then(Value::as_u64) {
                        sp.font_weight = Some((w as u16).clamp(100, 900));
                    }
                    if let Some(it) = sp_obj.get("italic").and_then(Value::as_bool) {
                        sp.italic = it;
                    }
                    if let Some(ul) = sp_obj.get("underline").and_then(Value::as_bool) {
                        sp.underline = ul;
                    }
                    if let Some(strike) = sp_obj.get("strikethrough").and_then(Value::as_bool) {
                        sp.strikethrough = strike;
                    }
                    if let Some(hex) = sp_obj.get("fill_hex").and_then(Value::as_str) {
                        let trimmed = hex.trim();
                        if !trimmed.is_empty() {
                            sp.fill = Some(Bindable::Static(Paint::solid(trimmed)));
                        }
                    }
                    if let Some(fs) = sp_obj.get("font_size").and_then(Value::as_f64) {
                        sp.font_size = Some((fs as f32).clamp(6.0, 400.0));
                    }
                    if let Some(fam) = sp_obj.get("font_family").and_then(Value::as_str) {
                        let trimmed = fam.trim();
                        if !trimmed.is_empty() {
                            sp.font_family = Some(trimmed.to_string());
                        }
                    }
                    if let (Some(st), Some(en)) = (
                        sp_obj.get("start_sec").and_then(Value::as_f64),
                        sp_obj.get("end_sec").and_then(Value::as_f64),
                    ) {
                        sp.timing = Some(rona_core::SpanTiming {
                            start_sec: st.max(0.0),
                            end_sec: en.max(st.max(0.0)),
                        });
                    }
                    let active_fill = sp_obj
                        .get("active_fill_hex")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(Paint::solid);
                    let active_font_family = sp_obj
                        .get("active_font_family")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string);
                    let active_font_weight = sp_obj
                        .get("active_font_weight")
                        .and_then(Value::as_u64)
                        .map(|w| (w as u16).clamp(100, 900));
                    let active_italic = sp_obj.get("active_italic").and_then(Value::as_bool);
                    let active_underline = sp_obj.get("active_underline").and_then(Value::as_bool);
                    let active_strikethrough = sp_obj
                        .get("active_strikethrough")
                        .and_then(Value::as_bool);
                    let active_scale = sp_obj
                        .get("active_scale")
                        .and_then(Value::as_f64)
                        .map(|v| (v as f32).clamp(0.5, 2.5));
                    let active_ox = sp_obj.get("active_offset_x").and_then(Value::as_f64);
                    let active_oy = sp_obj.get("active_offset_y").and_then(Value::as_f64);
                    let active_offset = if active_ox.is_some() || active_oy.is_some() {
                        Some(rona_core::Vec2::new(
                            active_ox.unwrap_or(0.0) as f32,
                            active_oy.unwrap_or(0.0) as f32,
                        ))
                    } else {
                        None
                    };
                    let active_rotation = sp_obj
                        .get("active_rotation")
                        .and_then(Value::as_f64)
                        .map(|v| (v as f32).clamp(-180.0, 180.0));
                    let active_stroke_w = sp_obj
                        .get("active_stroke_width")
                        .and_then(Value::as_f64)
                        .map(|v| (v as f32).clamp(0.0, 80.0));
                    let active_stroke = active_stroke_w.filter(|&w| w > 0.01).map(|w| {
                        let col = sp_obj
                            .get("active_stroke_hex")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("#000000");
                        StrokeSpec {
                            paint: Bindable::Static(Paint::solid(col)),
                            width: w,
                            align: rona_core::StrokeAlign::Outside,
                            ..Default::default()
                        }
                    });
                    let active_shadow_on = sp_obj
                        .get("active_shadow_enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let active_shadow = if active_shadow_on {
                        let col = sp_obj
                            .get("active_shadow_hex")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("#00000099");
                        let blur = sp_obj
                            .get("active_shadow_blur")
                            .and_then(Value::as_f64)
                            .unwrap_or(12.0) as f32;
                        let ox = sp_obj
                            .get("active_shadow_offset_x")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0) as f32;
                        let oy = sp_obj
                            .get("active_shadow_offset_y")
                            .and_then(Value::as_f64)
                            .unwrap_or(4.0) as f32;
                        Some(rona_core::ShadowSpec {
                            inset: false,
                            color: Bindable::Static(Color(col.to_string())),
                            offset: rona_core::Vec2::new(ox, oy),
                            blur: blur.clamp(0.0, 120.0),
                            spread: 0.0,
                        })
                    } else {
                        None
                    };
                    let active_bg_on = sp_obj
                        .get("active_bg_enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let active_bg = if active_bg_on {
                        let col = sp_obj
                            .get("active_bg_hex")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("#FACC15");
                        let radius = sp_obj
                            .get("active_bg_radius")
                            .and_then(Value::as_f64)
                            .unwrap_or(8.0) as f32;
                        let px = sp_obj
                            .get("active_bg_padding_x")
                            .and_then(Value::as_f64)
                            .unwrap_or(10.0) as f32;
                        let py = sp_obj
                            .get("active_bg_padding_y")
                            .and_then(Value::as_f64)
                            .unwrap_or(4.0) as f32;
                        Some(rona_core::TextBackground {
                            paint: Bindable::Static(Paint::solid(col)),
                            padding: rona_core::Vec2::new(px.clamp(0.0, 120.0), py.clamp(0.0, 120.0)),
                            corner_radius: radius.clamp(0.0, 64.0),
                            mode: rona_core::TextBackgroundMode::Box,
                        })
                    } else {
                        None
                    };
                    if active_fill.is_some()
                        || active_font_family.is_some()
                        || active_font_weight.is_some()
                        || active_italic.is_some()
                        || active_underline.is_some()
                        || active_strikethrough.is_some()
                        || active_scale.is_some()
                        || active_offset.is_some()
                        || active_rotation.is_some()
                        || active_stroke.is_some()
                        || active_shadow.is_some()
                        || active_bg.is_some()
                    {
                        sp.active_style = Some(rona_core::SpanActiveStyle {
                            fill: active_fill,
                            background: active_bg,
                            scale: active_scale,
                            offset: active_offset,
                            rotation: active_rotation,
                            font_family: active_font_family,
                            font_weight: active_font_weight,
                            italic: active_italic,
                            underline: active_underline,
                            strikethrough: active_strikethrough,
                            stroke: active_stroke,
                            shadow: active_shadow,
                            ..Default::default()
                        });
                    }
                    parsed_spans.push(sp);
                }
                if parsed_spans.is_empty() {
                    parsed_spans.push(TextSpan::plain(""));
                }
                doc.spans = parsed_spans;
            } else if let Some(text) = obj.get("text").and_then(Value::as_str) {
                if let Some(first) = doc.spans.first_mut() {
                    first.text = Bindable::Static(text.to_string());
                    doc.spans.truncate(1);
                } else {
                    doc.spans.push(TextSpan::plain(text));
                }
            }
            if obj.contains_key("text_bg_enabled")
                || obj.contains_key("text_bg_hex")
                || obj.contains_key("text_bg_mode")
                || obj.contains_key("text_bg_radius")
                || obj.contains_key("text_bg_padding_x")
                || obj.contains_key("text_bg_padding_y")
            {
                let explicit_enabled = obj.get("text_bg_enabled").and_then(Value::as_bool);
                let bg_hex_opt = obj
                    .get("text_bg_hex")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if explicit_enabled == Some(false)
                    || (explicit_enabled.is_none()
                        && obj.contains_key("text_bg_hex")
                        && bg_hex_opt.is_none())
                {
                    doc.background = None;
                } else {
                    let mut bg = doc.background.clone().unwrap_or(rona_core::TextBackground {
                        paint: Bindable::Static(Paint::solid("#FBBF24")),
                        padding: rona_core::Vec2::new(16.0, 8.0),
                        corner_radius: 12.0,
                        mode: rona_core::TextBackgroundMode::Box,
                    });
                    if let Some(hex) = bg_hex_opt {
                        bg.paint = Bindable::Static(Paint::solid(hex));
                    }
                    if let Some(px) = obj.get("text_bg_padding_x").and_then(Value::as_f64) {
                        bg.padding.x = (px as f32).clamp(0.0, 200.0);
                    }
                    if let Some(py) = obj.get("text_bg_padding_y").and_then(Value::as_f64) {
                        bg.padding.y = (py as f32).clamp(0.0, 200.0);
                    }
                    if let Some(rad) = obj.get("text_bg_radius").and_then(Value::as_f64) {
                        bg.corner_radius = (rad as f32).clamp(0.0, 200.0);
                    }
                    if let Some(mode_str) = obj.get("text_bg_mode").and_then(Value::as_str) {
                        bg.mode = match mode_str.to_ascii_lowercase().as_str() {
                            "per_line" | "perline" | "line" => rona_core::TextBackgroundMode::PerLine,
                            _ => rona_core::TextBackgroundMode::Box,
                        };
                    }
                    doc.background = Some(bg);
                }
            }
            if let Some(size) = obj.get("font_size").and_then(Value::as_f64) {
                doc.font_size = (size as f32).clamp(8.0, 400.0);
            }
            if let Some(fam) = obj.get("font_family").and_then(Value::as_str) {
                if !fam.trim().is_empty() {
                    doc.font_family = fam.trim().to_string();
                }
            }
            if let Some(wt) = obj.get("font_weight").and_then(Value::as_u64) {
                doc.font_weight = (wt as u16).clamp(100, 900);
            }
            if let Some(it) = obj.get("italic").and_then(Value::as_bool) {
                doc.italic = it;
            }
            if let Some(lh) = obj.get("line_height").and_then(Value::as_f64) {
                doc.line_height = (lh as f32).clamp(0.6, 4.0);
            }
            if let Some(ls) = obj.get("letter_spacing").and_then(Value::as_f64) {
                doc.letter_spacing = (ls as f32).clamp(-20.0, 80.0);
            }
            if let Some(al) = obj.get("text_align").and_then(Value::as_str) {
                doc.align = match al {
                    "center" => TextAlign::Center,
                    "right" => TextAlign::Right,
                    "justify" => TextAlign::Justify,
                    _ => TextAlign::Left,
                };
            }
            if let Some(va) = obj.get("vertical_align").and_then(Value::as_str) {
                doc.vertical_align = match va {
                    "middle" => VerticalAlign::Middle,
                    "bottom" => VerticalAlign::Bottom,
                    _ => VerticalAlign::Top,
                };
            }
            if let Some(tt) = obj.get("text_transform").and_then(Value::as_str) {
                doc.text_transform = match tt {
                    "uppercase" => TextTransform::Uppercase,
                    "lowercase" => TextTransform::Lowercase,
                    "capitalize" => TextTransform::Capitalize,
                    "title_case" => TextTransform::TitleCase,
                    _ => TextTransform::None,
                };
            }
            if let Some(preset) = obj.get("text_path_preset").and_then(Value::as_str) {
                if preset == "none" || preset.trim().is_empty() {
                    doc.path = None;
                } else {
                    let radius = obj
                        .get("text_path_radius")
                        .and_then(Value::as_f64)
                        .map(|v| v as f32)
                        .unwrap_or(180.0);
                    let amp = obj
                        .get("text_path_amplitude")
                        .and_then(Value::as_f64)
                        .map(|v| v as f32)
                        .unwrap_or(44.0);
                    if let Some(d) = rona_base::presets::text_path::resolve(preset, radius, amp) {
                        let mut spec = doc.path.take().unwrap_or_default();
                        spec.d = d;
                        doc.path = Some(spec);
                        node.frame.width = SizeSpec::AUTO;
                        node.frame.height = SizeSpec::AUTO;
                    }
                }
            }
            if let Some(ref shape_d) = shape_path_from_scene {
                let mut spec = doc.path.take().unwrap_or_default();
                spec.d = shape_d.clone();
                doc.path = Some(spec);
                node.frame.width = SizeSpec::AUTO;
                node.frame.height = SizeSpec::AUTO;
            }
            if let Some(d_str) = obj.get("text_path_d").and_then(Value::as_str) {
                let trimmed = d_str.trim();
                if trimmed.is_empty() {
                    doc.path = None;
                } else {
                    let mut spec = doc.path.take().unwrap_or_default();
                    spec.d = trimmed.to_string();
                    doc.path = Some(spec);
                    node.frame.width = SizeSpec::AUTO;
                    node.frame.height = SizeSpec::AUTO;
                }
            }
            if let Some(off) = obj.get("text_path_offset").and_then(Value::as_f64) {
                if let Some(ref mut spec) = doc.path {
                    spec.start_offset = Bindable::Static((off as f32).clamp(-1.0, 2.0));
                }
            }
            if let Some(base) = obj.get("text_path_baseline").and_then(Value::as_f64) {
                if let Some(ref mut spec) = doc.path {
                    spec.baseline_offset = Bindable::Static((base as f32).clamp(-200.0, 200.0));
                }
            }
            if let Some(al) = obj.get("text_path_align").and_then(Value::as_str) {
                if let Some(ref mut spec) = doc.path {
                    spec.align = match al {
                        "center" => rona_core::TextPathAlign::Center,
                        "ascender" => rona_core::TextPathAlign::Ascender,
                        "descender" => rona_core::TextPathAlign::Descender,
                        _ => rona_core::TextPathAlign::Baseline,
                    };
                }
            }
            if let Some(sd) = obj.get("text_path_side").and_then(Value::as_str) {
                if let Some(ref mut spec) = doc.path {
                    spec.side = match sd {
                        "inside" => rona_core::TextPathSide::Inside,
                        _ => rona_core::TextPathSide::Outside,
                    };
                }
            }
            if let Some(ef) = obj.get("text_path_effect").and_then(Value::as_str) {
                if let Some(ref mut spec) = doc.path {
                    spec.effect = match ef {
                        "stair_step" => rona_core::TextPathEffect::StairStep,
                        "skew" => rona_core::TextPathEffect::Skew,
                        _ => rona_core::TextPathEffect::Rainbow,
                    };
                }
            }
            if let Some(fit) = obj.get("text_path_fit").and_then(Value::as_bool) {
                if let Some(ref mut spec) = doc.path {
                    spec.fit_to_path = fit;
                }
            }
            if let Some(fl) = obj.get("text_path_flip").and_then(Value::as_bool) {
                if let Some(ref mut spec) = doc.path {
                    spec.flip = fl;
                }
            }
        }
        if let Some(raw_crop) = obj.get("crop") {
            if raw_crop.is_null() {
                node.style.crop = None;
            } else if let Some(co) = raw_crop.as_object() {
                let mut cur = node.style.crop.unwrap_or(rona_core::Edges::ZERO);
                if let Some(v) = co.get("top").and_then(Value::as_f64) {
                    cur.top = (v as f32).clamp(0.0, 0.95);
                }
                if let Some(v) = co.get("right").and_then(Value::as_f64) {
                    cur.right = (v as f32).clamp(0.0, 0.95);
                }
                if let Some(v) = co.get("bottom").and_then(Value::as_f64) {
                    cur.bottom = (v as f32).clamp(0.0, 0.95);
                }
                if let Some(v) = co.get("left").and_then(Value::as_f64) {
                    cur.left = (v as f32).clamp(0.0, 0.95);
                }
                if cur.top <= 1e-4 && cur.right <= 1e-4 && cur.bottom <= 1e-4 && cur.left <= 1e-4 {
                    node.style.crop = None;
                } else {
                    node.style.crop = Some(cur);
                }
            }
        }
        if let Some(wp) = obj.get("warp_preset").and_then(Value::as_str) {
            if wp == "none" || wp.trim().is_empty() {
                node.style.warp = None;
                node.extras.remove("warp_preset");
                node.extras.remove("warp_bend");
                node.extras.remove("warp_h_distort");
                node.extras.remove("warp_v_distort");
            } else {
                let bend = obj.get("warp_bend").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(0.5);
                let hd = obj.get("warp_h_distort").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(0.0);
                let vd = obj.get("warp_v_distort").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(0.0);
                let intensity = obj.get("warp_intensity").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(1.0);
                if let Some(mut mesh) = rona_base::presets::warp::resolve(wp, bend, hd, vd) {
                    mesh.intensity = Bindable::Static(intensity.clamp(-2.0, 2.0));
                    node.style.warp = Some(mesh);
                    node.extras.insert("warp_preset".to_string(), json!(wp));
                    node.extras.insert("warp_bend".to_string(), json!(bend));
                    node.extras.insert("warp_h_distort".to_string(), json!(hd));
                    node.extras.insert("warp_v_distort".to_string(), json!(vd));
                }
            }
        }
        if let Some(wi) = obj.get("warp_intensity").and_then(Value::as_f64) {
            let clamped = (wi as f32).clamp(-2.0, 2.0);
            if obj.get("warp_preset").is_none() {
                if let Some(ref mut mesh) = node.style.warp {
                    mesh.intensity = Bindable::Static(clamped);
                }
            }
            upsert_if_keyframed(node, "style.warp.intensity", clamped_t, node_dur, clamped);
        }
        if let Some(raw_mesh) = obj.get("warp_mesh") {
            if raw_mesh.is_null() {
                node.style.warp = None;
            } else if let Ok(mesh) = serde_json::from_value::<rona_core::WarpMesh>(raw_mesh.clone()) {
                if mesh.is_valid() {
                    node.style.warp = Some(mesh);
                }
            }
        }
        if let Some(ts) = obj.get("text_sizing").and_then(Value::as_str) {
            match ts {
                "auto_width" => {
                    node.frame.width = SizeSpec::AUTO;
                    node.frame.height = SizeSpec::AUTO;
                }
                "auto_height" => {
                    if node.frame.width.is_auto() {
                        node.frame.width = SizeSpec::px(eval_wh.0);
                    }
                    node.frame.height = SizeSpec::AUTO;
                }
                "fixed" => {
                    if node.frame.width.is_auto() {
                        node.frame.width = SizeSpec::px(eval_wh.0);
                    }
                    if node.frame.height.is_auto() {
                        node.frame.height = SizeSpec::px(eval_wh.1);
                    }
                }
                _ => {}
            }
        }
        if let Content::Text(ref mut doc) = node.content {
            if let Some(ov) = obj.get("text_overflow").and_then(Value::as_str) {
                doc.overflow = match ov {
                    "ellipsis" => rona_core::TextOverflow::Ellipsis,
                    "shrink_to_fit" => rona_core::TextOverflow::ShrinkToFit,
                    _ => rona_core::TextOverflow::Wrap,
                };
            }
        }
        if let Content::Shape { geometry: ref mut geom, .. } = node.content {
            if let Some(sk) = obj.get("shape_kind").and_then(Value::as_str) {
                match sk {
                    "rect" => *geom = ShapeGeometry::Rect,
                    "ellipse" => *geom = ShapeGeometry::Ellipse,
                    "polygon" => {
                        let cur_sides = match geom {
                            ShapeGeometry::Polygon { sides, .. } => (*sides).max(3),
                            _ => 6,
                        };
                        let cur_round = match geom {
                            ShapeGeometry::Polygon { corner_rounding, .. } => *corner_rounding,
                            _ => 0.0,
                        };
                        *geom = ShapeGeometry::Polygon {
                            sides: cur_sides,
                            inner_radius: None,
                            corner_rounding: cur_round,
                        };
                    }
                    "star" => {
                        let cur_sides = match geom {
                            ShapeGeometry::Polygon { sides, .. } => (*sides).max(3),
                            _ => 5,
                        };
                        let cur_ir = match geom {
                            ShapeGeometry::Polygon { inner_radius: Some(ir), .. } => *ir,
                            _ => 0.45,
                        };
                        let cur_round = match geom {
                            ShapeGeometry::Polygon { corner_rounding, .. } => *corner_rounding,
                            _ => 0.0,
                        };
                        *geom = ShapeGeometry::Polygon {
                            sides: cur_sides,
                            inner_radius: Some(cur_ir),
                            corner_rounding: cur_round,
                        };
                    }
                    "line" => {
                        if !matches!(geom, ShapeGeometry::Line { .. }) {
                            *geom = ShapeGeometry::Line {
                                from: rona_core::Vec2::new(0.0, eval_wh.1 * 0.5),
                                to: rona_core::Vec2::new(eval_wh.0.max(20.0), eval_wh.1 * 0.5),
                            };
                        }
                    }
                    "path" if !matches!(geom, ShapeGeometry::Path { .. }) => {
                        let w = eval_wh.0.max(2.0);
                        let h = eval_wh.1.max(2.0);
                        let net = rona_core::VectorNetwork::from_shape_geometry(
                            geom,
                            w,
                            h,
                            node.style.corners.radius[0],
                        );
                        let d = net.to_svg_path();
                        *geom = ShapeGeometry::Path {
                            d: Bindable::static_val(d),
                            view_box: Some([0.0, 0.0, w, h]),
                            trim_start: 0.0,
                            trim_end: 1.0,
                            trim_offset: 0.0,
                            fill_rule: rona_core::FillRule::NonZero,
                            network: Some(net),
                        };
                    }
                    _ => {}
                }
            }
            if let ShapeGeometry::Polygon {
                ref mut sides,
                ref mut inner_radius,
                ref mut corner_rounding,
            } = geom
            {
                if let Some(s) = obj.get("shape_sides").and_then(Value::as_u64) {
                    *sides = (s as u32).clamp(3, 64);
                }
                if let Some(ir_val) = obj.get("shape_inner_radius") {
                    if let Some(ir) = ir_val.as_f64() {
                        *inner_radius = Some((ir as f32).clamp(0.05, 0.95));
                    } else if ir_val.is_null() {
                        *inner_radius = None;
                    }
                }
                if let Some(cr) = obj.get("shape_corner_rounding").and_then(Value::as_f64) {
                    *corner_rounding = (cr as f32).clamp(0.0, 1.0);
                }
            }
            if let ShapeGeometry::Line {
                ref mut from,
                ref mut to,
            } = geom
            {
                if let Some(v) = obj.get("line_from_x").and_then(Value::as_f64) {
                    from.x = v as f32;
                }
                if let Some(v) = obj.get("line_from_y").and_then(Value::as_f64) {
                    from.y = v as f32;
                }
                if let Some(v) = obj.get("line_to_x").and_then(Value::as_f64) {
                    to.x = v as f32;
                }
                if let Some(v) = obj.get("line_to_y").and_then(Value::as_f64) {
                    to.y = v as f32;
                }
            }
            if let ShapeGeometry::Path {
                ref mut d,
                ref mut trim_start,
                ref mut trim_end,
                ref mut trim_offset,
                ref mut fill_rule,
                ref mut network,
                ..
            } = geom
            {
                if let Some(pd) = obj.get("path_d").and_then(Value::as_str) {
                    *d = Bindable::static_val(pd.to_string());
                    if network.is_some() {
                        *network = Some(rona_core::VectorNetwork::from_svg_path(pd));
                    }
                }
                if let Some(vn_val) = obj.get("vector_network") {
                    if let Ok(vn) = serde_json::from_value::<rona_core::VectorNetwork>(vn_val.clone()) {
                        *d = Bindable::static_val(vn.to_svg_path());
                        *network = Some(vn);
                    }
                }
                if let Some(ts_v) = obj.get("path_trim_start").and_then(Value::as_f64) {
                    *trim_start = (ts_v as f32).clamp(0.0, 1.0);
                }
                if let Some(te_v) = obj.get("path_trim_end").and_then(Value::as_f64) {
                    *trim_end = (te_v as f32).clamp(0.0, 1.0);
                }
                if let Some(to_v) = obj.get("path_trim_offset").and_then(Value::as_f64) {
                    *trim_offset = to_v as f32;
                }
                if let Some(fr) = obj.get("path_fill_rule").and_then(Value::as_str) {
                    *fill_rule = match fr {
                        "even_odd" => rona_core::FillRule::EvenOdd,
                        _ => rona_core::FillRule::NonZero,
                    };
                }
            }
        }

        if let Some(morph_val) = obj.get("shape_morph") {
            if morph_val.is_null() {
                if let Some(slot) = node.content.shape_morph_mut() {
                    *slot = None;
                }
                node.anim.tracks.remove(anim_prop::SHAPE_MORPH_PROGRESS);
            } else if let Ok(m) = serde_json::from_value::<rona_core::ShapeMorph>(morph_val.clone()) {
                let p = m.progress.clamp(0.0, 1.0);
                if let Some(slot) = node.content.shape_morph_mut() {
                    *slot = Some(m);
                }
                upsert_if_keyframed(node, anim_prop::SHAPE_MORPH_PROGRESS, clamped_t, node_dur, p);
            }
        }
        if let Some(mp) = obj.get("shape_morph_progress").and_then(Value::as_f64) {
            let clamped = (mp as f32).clamp(0.0, 1.0);
            if let Some(Some(m)) = node.content.shape_morph_mut() {
                m.progress = clamped;
            }
            upsert_if_keyframed(node, anim_prop::SHAPE_MORPH_PROGRESS, clamped_t, node_dur, clamped);
        }

        if let Content::Effect(ref mut fx) = node.content {
            if let Some(params) = obj.get("effect_params").and_then(Value::as_object) {
                for (k, v) in params {
                    if let Some(num) = v.as_f64() {
                        let is_int = matches!(
                            fx.params.get(k).map(|b| b.fallback()),
                            Some(ParamValue::Int(_))
                        );
                        let pval = if is_int {
                            ParamValue::Int(num.round() as i64)
                        } else {
                            ParamValue::Float(num as f32)
                        };
                        fx.params.insert(k.clone(), Bindable::Static(pval));
                    } else if let Some(b) = v.as_bool() {
                        fx.params
                            .insert(k.clone(), Bindable::Static(ParamValue::Bool(b)));
                    } else if let Some(s) = v.as_str() {
                        if s.starts_with('#') {
                            fx.params.insert(
                                k.clone(),
                                Bindable::Static(ParamValue::Color(Color::hex(s))),
                            );
                        } else {
                            fx.params.insert(
                                k.clone(),
                                Bindable::Static(ParamValue::String(s.to_string())),
                            );
                        }
                    }
                }
            }
        }

        if let Content::Transition(ref mut tr) = node.content {
            if let Some(tid) = obj.get("transition_id").and_then(Value::as_str) {
                tr.id = tid.to_string();
            }
            if let Some(dir) = obj.get("transition_direction").and_then(Value::as_f64) {
                let val = Bindable::Static(ParamValue::Float(dir as f32));
                tr.params.insert("direction_deg".to_string(), val.clone());
                tr.params.insert("direction".to_string(), val);
            }
            if let Some(ease_s) = obj.get("transition_easing").and_then(Value::as_str) {
                tr.easing = parse_easing_kind(ease_s);
            }
            if let Some(code) = obj.get("transition_wgsl").and_then(Value::as_str) {
                tr.shader = if code.trim().is_empty() {
                    None
                } else {
                    Some(ShaderSource::wgsl(code))
                };
            }
            if let Some(dur) = obj.get("transition_duration").and_then(Value::as_f64) {
                let old_dur = node.timing.duration.unwrap_or(0.6);
                let old_mid = node.timing.start + old_dur * 0.5;
                let new_dur = dur.clamp(0.15, 10.0);
                node.timing.duration = Some(new_dur);
                node.timing.start = (old_mid - new_dur * 0.5).max(0.0);
            }
        }

        if let Some(script_val) = obj.get("script") {
            if let Some(s) = script_val.as_str() {
                node.script = if s.trim().is_empty() { None } else { Some(s.to_string()) };
            } else if script_val.is_null() {
                node.script = None;
            }
        }
        if let Some(vol) = obj.get("audio_volume").and_then(Value::as_f64) {
            node.audio.volume = (vol as f32).clamp(0.0, 2.0);
        }
        if let Some(muted) = obj.get("audio_muted").and_then(Value::as_bool) {
            node.audio.muted = muted;
        }
        if let Some(pan) = obj.get("audio_pan").and_then(Value::as_f64) {
            node.audio.pan = (pan as f32).clamp(-1.0, 1.0);
        }
        if let Some(fi) = obj.get("audio_fade_in").and_then(Value::as_f64) {
            node.audio.fade.in_sec = fi.max(0.0);
        }
        if let Some(fo) = obj.get("audio_fade_out").and_then(Value::as_f64) {
            node.audio.fade.out_sec = fo.max(0.0);
        }
        if let Content::Video {
            ref mut in_point,
            ref mut speed,
            ref mut reversed,
            ref mut loop_media,
            ref mut freeze_frame,
            ..
        } = node.content
        {
            if let Some(ip) = obj
                .get("in_point")
                .or_else(|| obj.get("media_in_point"))
                .and_then(Value::as_f64)
            {
                *in_point = ip.max(0.0);
            }
            if let Some(spv) = obj
                .get("video_speed")
                .or_else(|| obj.get("media_speed"))
                .and_then(Value::as_f64)
            {
                *speed = spv.clamp(0.1, 8.0);
            }
            if let Some(rev) = obj.get("video_reversed").and_then(Value::as_bool) {
                *reversed = rev;
            }
            if let Some(lp) = obj
                .get("video_loop")
                .or_else(|| obj.get("media_loop"))
                .and_then(Value::as_bool)
            {
                *loop_media = lp;
            }
            if let Some(ff_val) = obj.get("freeze_frame") {
                if let Some(t) = ff_val.as_f64() {
                    *freeze_frame = Some(t.max(0.0));
                } else if ff_val.is_null() || ff_val.as_bool() == Some(false) {
                    *freeze_frame = None;
                }
            }
        }
        if let Content::Audio {
            ref mut in_point,
            ref mut speed,
            ref mut loop_media,
            ..
        } = node.content
        {
            if let Some(ip) = obj
                .get("in_point")
                .or_else(|| obj.get("media_in_point"))
                .and_then(Value::as_f64)
            {
                *in_point = ip.max(0.0);
            }
            if let Some(sp) = obj
                .get("media_speed")
                .or_else(|| obj.get("audio_speed"))
                .and_then(Value::as_f64)
            {
                *speed = sp.clamp(0.1, 8.0);
            }
            if let Some(lp) = obj
                .get("media_loop")
                .or_else(|| obj.get("audio_loop"))
                .and_then(Value::as_bool)
            {
                *loop_media = lp;
            }
        }
        if let Content::Composition {
            ref mut in_point,
            ref mut speed,
            ref mut loop_media,
            ref mut inputs,
            ..
        } = node.content
        {
            if let Some(ip) = obj
                .get("composition_in_point")
                .or_else(|| obj.get("in_point"))
                .or_else(|| obj.get("media_in_point"))
                .and_then(Value::as_f64)
            {
                *in_point = ip.max(0.0);
            }
            if let Some(sp) = obj
                .get("composition_speed")
                .or_else(|| obj.get("media_speed"))
                .and_then(Value::as_f64)
            {
                *speed = sp.clamp(0.1, 8.0);
            }
            if let Some(lp) = obj
                .get("composition_loop")
                .or_else(|| obj.get("media_loop"))
                .and_then(Value::as_bool)
            {
                *loop_media = lp;
            }
            if let Some(inp_map) = obj.get("composition_inputs").and_then(Value::as_object) {
                for (k, v) in inp_map {
                    inputs.insert(k.clone(), v.clone());
                }
            }
        }
        if let Some(loop_obj) = obj.get("anim_loop_spec").and_then(Value::as_object) {
            let mode = match loop_obj.get("mode").and_then(Value::as_str) {
                Some("repeat") => rona_core::LoopMode::Repeat,
                Some("ping_pong") => rona_core::LoopMode::PingPong,
                _ => rona_core::LoopMode::Clamp,
            };
            let count = loop_obj
                .get("count")
                .and_then(Value::as_u64)
                .and_then(|n| if n == 0 { None } else { Some(n.min(u32::MAX as u64) as u32) });
            let fit_to_duration = loop_obj
                .get("fit_to_duration")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            for track in node.anim.tracks.values_mut() {
                track.looping.mode = mode;
                track.looping.count = count;
                track.looping.fit_to_duration = fit_to_duration;
            }
        }
        if let Some(preset) = obj.get("anim_preset").and_then(Value::as_str) {
            let tx = match node.frame.x { Length::Px(v) => v, _ => 0.0 };
            let ty = match node.frame.y { Length::Px(v) => v, _ => 0.0 };
            node.anim = match preset {
                "pop_in" => rona_base::presets::pop_in(0.6),
                "fade_in" => rona_base::presets::fade_in(0.6),
                "fade_out" => rona_base::presets::fade_out(0.6),
                "slide_up" => rona_base::presets::slide_in(tx, ty, 0.0, 120.0, 0.6),
                "slide_left" => rona_base::presets::slide_in(tx, ty, 160.0, 0.0, 0.6),
                "slide_right" => rona_base::presets::slide_in(tx, ty, -160.0, 0.0, 0.6),
                "slide_down" => rona_base::presets::slide_in(tx, ty, 0.0, -120.0, 0.6),
                _ => rona_core::Animation::default(),
            };
        }

        self.session.mark_dirty();
        if let Some((u, v, old_wx, old_wy)) = old_text_anchor {
            let new_pt = self
                .session
                .evaluate()
                .items
                .iter()
                .find(|it| it.node_id == id)
                .map(|it| {
                    let lx = it.local_bounds.min_x + it.local_bounds.width() * u;
                    let ly = it.local_bounds.min_y + it.local_bounds.height() * v;
                    let m = it.world_matrix;
                    (m[0] * lx + m[2] * ly + m[4], m[1] * lx + m[3] * ly + m[5])
                });
            if let Some((new_wx, new_wy)) = new_pt {
                let dx = old_wx - new_wx;
                let dy = old_wy - new_wy;
                if dx.abs() > 1e-3 || dy.abs() > 1e-3 {
                    if let Some(n) = find_node_mut(&mut self.session.scene.root, id) {
                        if let Length::Px(ref mut x) = n.frame.x {
                            *x += dx;
                        }
                        if let Length::Px(ref mut y) = n.frame.y {
                            *y += dy;
                        }
                    }
                    self.session.mark_dirty();
                }
            }
        }
        Ok(())
    }

    pub fn delete_selected(&mut self) {
        let selected: Vec<Uuid> = self.session.gizmo.selected.clone();
        if !selected.is_empty() {
            self.record_undo();
            remove_nodes(&mut self.session.scene.root, &selected);
            self.sync_timeline_duration();
            self.session.gizmo.clear_selection();
            self.session.mark_dirty();
        }
    }

    /// Menempelkan efek visual sebagai child langsung dari layer target (per-layer effect).
    pub fn attach_layer_effect(
        &mut self,
        parent_id: &str,
        effect_id: &str,
        name: Option<&str>,
    ) -> Result<(), String> {
        let pid = Uuid::parse_str(parent_id).map_err(|e| format!("parent_id tidak valid: {e}"))?;
        let desc = self
            .catalog
            .get_effect(effect_id)
            .ok_or_else(|| format!("Efek '{effect_id}' tidak ditemukan di katalog rona-base"))?;
        let label = name.unwrap_or(&desc.label).to_string();
        let mut fx_node = Node::new(label, Content::Effect(desc.default_spec()))
            .with_frame(Frame::full());
        fx_node.timing.start = 0.0;
        fx_node.timing.duration = None;
        fx_node.style.opacity = 1.0;

        self.record_undo();
        let Some(parent) = self.session.scene.root.find_mut(pid) else {
            return Err(format!("Layer target '{parent_id}' tidak ditemukan"));
        };
        parent.children.push(fx_node);
        self.session.mark_dirty();
        Ok(())
    }

    /// Menghapus node spesifik berdasarkan UUID.
    pub fn remove_node_by_id(&mut self, node_id: &str) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("node_id tidak valid: {e}"))?;
        self.record_undo();
        remove_nodes(&mut self.session.scene.root, &[id]);
        self.session.gizmo.selected.retain(|s| *s != id);
        self.sync_timeline_duration();
        self.session.mark_dirty();
        Ok(())
    }

    /// Mengubah urutan layer (z-order) di dalam parent yang sama.
    pub fn reorder_node(&mut self, node_id: &str, target_index: usize) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let parent_id = find_parent_id(&self.session.scene.root, id);
        let parent_str = parent_id.map(|p| p.to_string());
        self.move_node(node_id, parent_str.as_deref(), Some(target_index))
    }

    /// Memindahkan atau mengubah parent (reparent + reorder) node secara generik di dalam pohon scene.
    pub fn move_node(
        &mut self,
        node_id: &str,
        target_parent_id: Option<&str>,
        target_index: Option<usize>,
    ) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let node_ref = find_node_ref(&self.session.scene.root, id)
            .ok_or_else(|| format!("Layer '{node_id}' tidak ditemukan"))?;

        let target_pid = match target_parent_id {
            Some(s) if !s.trim().is_empty() => {
                let pid = Uuid::parse_str(s).map_err(|e| format!("targetParentId tidak valid: {e}"))?;
                if pid == id || find_node_exists(node_ref, pid) {
                    return Err("Tidak dapat memindahkan layer ke dalam dirinya sendiri".to_string());
                }
                Some(pid)
            }
            _ => None,
        };

        self.record_undo();
        let mut extracted = take_node_by_id(&mut self.session.scene.root, id)
            .ok_or_else(|| format!("Layer '{node_id}' gagal diambil"))?;

        if matches!(extracted.content, Content::Effect(_)) {
            let into_concrete_child = target_pid.is_some_and(|pid| {
                find_node_ref(&self.session.scene.root, pid)
                    .is_some_and(|p| !matches!(p.content, Content::Empty))
            });
            if into_concrete_child {
                extracted.frame = Frame::full();
                extracted.timing.start = 0.0;
                extracted.timing.duration = None;
            } else {
                let sw = self.session.scene.width as f32;
                let sh = self.session.scene.height as f32;
                let sd = self.session.scene.effective_duration();
                extracted.frame = Frame::rect(0.0, 0.0, sw, sh);
                if extracted.timing.duration.is_none() {
                    extracted.timing.duration = sd;
                }
            }
        }

        let container = if let Some(pid) = target_pid {
            self.session
                .scene
                .root
                .find_mut(pid)
                .ok_or_else(|| "Target parent tidak ditemukan".to_string())?
        } else {
            &mut self.session.scene.root
        };
        let insert_at = target_index
            .unwrap_or(container.children.len())
            .min(container.children.len());
        container.children.insert(insert_at, extracted);

        self.sync_timeline_duration();
        self.session.mark_dirty();
        Ok(())
    }

    /// Membuat atau memperbarui klip Transisi pada batas antara dua klip bersebelahan.
    /// Memuat paket eksternal dari daftar file `(relative_path, content)` dan menyinkronkan ke GPU.
    pub fn register_package_files(
        &mut self,
        files: Vec<(String, String)>,
    ) -> rona_base::packages::PackageLoadReport {
        let report = rona_base::packages::load_packages_from_files(&files, &mut self.catalog);
        self.session.sync_catalog(&self.catalog);
        self.session.mark_dirty();
        report
    }

    /// Memuat paket eksternal dari direktori lokal (Desktop) dan menyinkronkan ke GPU.
    pub fn load_packages_from_dir(
        &mut self,
        dir: &std::path::Path,
    ) -> rona_base::packages::PackageLoadReport {
        let report = rona_base::packages::load_packages_from_dir(dir, &mut self.catalog);
        self.session.sync_catalog(&self.catalog);
        self.session.mark_dirty();
        report
    }

    /// Merender real GPU preview (RGBA8) untuk paket transisi, efek visual, atau animasi.
    pub fn render_package_preview(
        &mut self,
        kind: &str,
        id: &str,
        progress: f32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String> {
        self.session
            .render_package_preview(&self.catalog, kind, id, progress, width, height)
            .map_err(|e| e.to_string())
    }

    /// Menerapkan preset animasi dari katalog (`base:*` maupun eksternal) ke node, atau mereset animasi.
    pub fn apply_animation_preset(
        &mut self,
        node_id: &str,
        preset_id: Option<&str>,
        phase: Option<&str>,
    ) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let preset = match preset_id {
            Some(pid) if !pid.is_empty() && pid != "none" => Some(
                self.catalog
                    .get_animation(pid)
                    .cloned()
                    .ok_or_else(|| format!("Preset animasi tidak ditemukan: {pid}"))?,
            ),
            _ => None,
        };
        self.record_undo();
        let node = find_node_mut(&mut self.session.scene.root, id)
            .ok_or_else(|| "Node tidak ditemukan".to_string())?;
        if let Some(desc) = preset {
            for (prop_path, track) in &desc.animation.tracks {
                node.anim.tracks.insert(prop_path.clone(), track.clone());
            }
            let key = match desc.phase {
                rona_base::AnimationPhase::In => "anim_in",
                rona_base::AnimationPhase::Loop => "anim_loop",
                rona_base::AnimationPhase::Out => "anim_out",
            };
            node.extras.insert(key.to_string(), json!(desc.id));
        } else if phase == Some("all") || phase.is_none() {
            node.anim = rona_core::Animation::new();
            node.extras.remove("anim_in");
            node.extras.remove("anim_loop");
            node.extras.remove("anim_out");
        } else if let Some(ph) = phase {
            let key = match ph {
                "in" => "anim_in",
                "loop" => "anim_loop",
                "out" => "anim_out",
                _ => "anim_in",
            };
            if let Some(prev_id) = node.extras.remove(key).and_then(|v| v.as_str().map(ToString::to_string)) {
                if let Some(prev_desc) = self.catalog.get_animation(&prev_id) {
                    for prop_path in prev_desc.animation.tracks.keys() {
                        node.anim.tracks.remove(prop_path);
                    }
                }
            }
        }
        self.session.mark_dirty();
        Ok(())
    }

    pub fn upsert_transition(
        &mut self,
        clip_a_id: &str,
        clip_b_id: &str,
        transition_id: &str,
        duration: Option<f64>,
    ) -> Result<Uuid, String> {
        let aid = Uuid::parse_str(clip_a_id).map_err(|e| format!("clipAId tidak valid: {e}"))?;
        let bid = Uuid::parse_str(clip_b_id).map_err(|e| format!("clipBId tidak valid: {e}"))?;
        let clip_a = find_node_ref(&self.session.scene.root, aid)
            .ok_or_else(|| "Klip kiri untuk transisi tidak ditemukan".to_string())?;
        let clip_b = find_node_ref(&self.session.scene.root, bid)
            .ok_or_else(|| "Klip kanan untuk transisi tidak ditemukan".to_string())?;
        let cut_time = clip_b.timing.start.max(0.0);
        let target_z = clip_a.frame.z.max(clip_b.frame.z);
        let target_role = clip_b.role.clone().or_else(|| clip_a.role.clone());
        let dur = duration.unwrap_or(0.6).clamp(0.15, 4.0);

        let existing_id = find_transition_for_pair(&self.session.scene.root, aid, bid);
        self.record_undo();
        if let Some(tid) = existing_id {
            if let Some(node) = self.session.scene.root.find_mut(tid) {
                if let Content::Transition(ref mut spec) = node.content {
                    spec.id = transition_id.to_string();
                }
                node.frame.z = target_z;
                if node.role.is_none() {
                    node.role = target_role;
                }
                let cd = duration
                    .or(node.timing.duration)
                    .unwrap_or(0.6)
                    .clamp(0.15, 4.0);
                node.timing.duration = Some(cd);
                node.timing.start = (cut_time - cd * 0.5).max(0.0);
            }
            self.session.gizmo.set_selection(vec![tid]);
            self.session.mark_dirty();
            return Ok(tid);
        }

        let mut spec = TransitionSpec::new(transition_id);
        spec.target_a = Some(aid);
        spec.target_b = Some(bid);
        let label = format!(
            "Transisi {}",
            transition_id
                .strip_prefix("base:")
                .or_else(|| transition_id.strip_prefix("vendor:"))
                .unwrap_or(transition_id)
        );
        let mut frame = Frame::full();
        frame.z = target_z;
        let mut node = Node::new(label, Content::Transition(spec))
            .with_frame(frame)
            .with_timing((cut_time - dur * 0.5).max(0.0), Some(dur));
        node.role = target_role;
        let new_id = node.id;
        let parent_id = find_parent_id(&self.session.scene.root, aid).map(|u| u.to_string());
        self.insert_node_into(node, parent_id.as_deref());
        self.session.gizmo.set_selection(vec![new_id]);
        self.session.mark_dirty();
        Ok(new_id)
    }

    /// Menggandakan seluruh node yang sedang dipilih dengan UUID baru dan offset kecil.
    pub fn duplicate_selected(&mut self) -> Result<(), String> {
        let selected = self.session.gizmo.selected.clone();
        if selected.is_empty() {
            return Ok(());
        }
        self.record_undo();
        let mut new_ids = Vec::new();
        for sid in &selected {
            let Some(orig) = find_node_ref(&self.session.scene.root, *sid).cloned() else {
                continue;
            };

            let parent_id = find_parent_id(&self.session.scene.root, *sid);
            let mut dup = clone_node_with_new_ids(&orig);
            dup.name = format!("{} Copy", orig.name);
            if let Length::Px(ref mut x) = dup.frame.x {
                *x += 24.0;
            }
            if let Length::Px(ref mut y) = dup.frame.y {
                *y += 24.0;
            }
            new_ids.push(dup.id);
            if let Some(pid) = parent_id {
                if let Some(parent) = self.session.scene.root.find_mut(pid) {
                    parent.children.push(dup);
                }
            } else {
                self.session.scene.root.children.push(dup);
            }
        }
        if !new_ids.is_empty() {
            self.sync_timeline_duration();
            self.session.gizmo.set_selection(new_ids);
            self.session.mark_dirty();
        }
        Ok(())
    }

    /// Menjalankan operasi boolean **Pathfinder** multi-layer (pure Rust, kurva Bézier tetap mulus)
    /// pada 2 atau lebih layer shape yang sedang dipilih (terurut dari bawah ke atas sesuai render order).
    pub fn boolean_op(&mut self, op: rona_viewport::boolean::BooleanOp) -> Result<(), String> {
        let selected = self.session.gizmo.selected.clone();
        if selected.len() < 2 {
            return Err("Pilih minimal 2 layer shape untuk Pathfinder".to_string());
        }
        // Evaluasi scene untuk mendapatkan world_matrix & local_bounds eksak tiap shape
        let plan = self.session.evaluate().clone();
        // Kumpulkan node shape terpilih sesuai urutan render (back -> front)
        let mut ordered_ids: Vec<Uuid> = plan
            .items
            .iter()
            .filter(|it| selected.contains(&it.node_id))
            .map(|it| it.node_id)
            .collect();
        ordered_ids.dedup();

        let mut operands: Vec<rona_core::vector_network::VectorNetwork> = Vec::new();
        let mut shape_ids: Vec<Uuid> = Vec::new();
        let mut base_style: Option<rona_core::Style> = None;
        let mut base_role: Option<String> = None;
        let mut base_z: i32 = 0;
        let mut base_start: f64 = 0.0;
        let mut base_duration: Option<f64> = None;

        for nid in ordered_ids {
            let Some(item) = plan.items.iter().find(|it| it.node_id == nid) else {
                continue;
            };
            let Some(node) = self.session.scene.root.children.iter().find(|n| n.id == nid) else {
                continue;
            };
            if !matches!(node.content, Content::Shape { .. }) {
                continue;
            }
            let Some(net) = rona_viewport::boolean::render_item_to_world_network(item) else {
                continue;
            };

            if base_style.is_none() {
                base_style = Some(node.style.clone());
                base_role = node.role.clone();
                base_z = node.frame.z;
                base_start = node.timing.start;
                base_duration = node.timing.duration;
            }
            shape_ids.push(nid);
            operands.push(net);
        }

        if operands.len() < 2 {
            return Err("Pathfinder membutuhkan minimal 2 layer Shape/Path di root".to_string());
        }

        let results = rona_viewport::boolean::run_boolean(&operands, op);
        if results.is_empty() {
            return Err("Hasil Pathfinder kosong (area tidak saling beririsan)".to_string());
        }

        self.record_undo();

        let op_label = match op {
            rona_viewport::boolean::BooleanOp::Unite => "Unite",
            rona_viewport::boolean::BooleanOp::Subtract => "Subtract",
            rona_viewport::boolean::BooleanOp::Intersect => "Intersect",
            rona_viewport::boolean::BooleanOp::Exclude => "Exclude",
            rona_viewport::boolean::BooleanOp::Divide => "Divide",
        };
        let fill_rule = rona_viewport::boolean::recommended_fill_rule(op);
        let style_template = base_style.unwrap_or_default();

        // Cari posisi sisip paling bawah dari operand di root.children
        let mut insert_at = self.session.scene.root.children.len();
        let mut remaining = Vec::with_capacity(self.session.scene.root.children.len());
        for (idx, child) in self.session.scene.root.children.drain(..).enumerate() {
            if shape_ids.contains(&child.id) {
                insert_at = insert_at.min(idx);
            } else {
                remaining.push(child);
            }
        }
        insert_at = insert_at.min(remaining.len());

        let mut new_ids = Vec::with_capacity(results.len());
        let mut new_nodes = Vec::with_capacity(results.len());
        let multi = results.len() > 1;
        for (i, mut net) in results.into_iter().enumerate() {
            let Some([min_x, min_y, w, h]) = net.tight_bounding_box() else {
                continue;
            };
            let w = w.max(1.0);
            let h = h.max(1.0);
            net.translate(-min_x, -min_y);
            let d_str = net.to_svg_path();
            let name = if multi {
                format!("{op_label} {}", i + 1)
            } else {
                op_label.to_string()
            };
            let mut node = Node::new(
                name,
                Content::Shape { geometry: ShapeGeometry::Path {
                    d: Bindable::static_val(d_str),
                    view_box: Some([0.0, 0.0, w, h]),
                    trim_start: 0.0,
                    trim_end: 1.0,
                    trim_offset: 0.0,
                    fill_rule,
                    network: Some(net),
                }, morph: None },
            );
            node.frame = Frame::rect(min_x, min_y, w, h);
            node.frame.z = base_z;
            let mut baked_style = style_template.clone();
            // Warp & corner radius sudah terpanggang ke geometri hasil Boolean agar tidak diterapkan dua kali.
            baked_style.warp = None;
            baked_style.corners = rona_core::CornerSpec::ZERO;
            node.style = baked_style;
            node.role = base_role.clone();
            node.timing.start = base_start;
            node.timing.duration = base_duration;
            new_ids.push(node.id);
            new_nodes.push(node);
        }

        for (offset, n) in new_nodes.into_iter().enumerate() {
            remaining.insert(insert_at + offset, n);
        }
        self.session.scene.root.children = remaining;
        self.session.gizmo.set_selection(new_ids);
        self.session.mark_dirty();
        Ok(())
    }

    /// Mengelompokkan node terpilih ke dalam satu node `Content::Group` baru.
    pub fn group_selected(&mut self) -> Result<(), String> {
        let selected = self.session.gizmo.selected.clone();
        if selected.len() < 2 {
            return Err("Pilih minimal 2 layer untuk dijadikan Group".to_string());
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut extracted = Vec::new();
        let mut insert_at = self.session.scene.root.children.len();

        let mut remaining = Vec::new();
        for (idx, child) in self.session.scene.root.children.drain(..).enumerate() {
            if selected.contains(&child.id) {
                insert_at = insert_at.min(idx);
                let x = match child.frame.x { Length::Px(v) => v, _ => 0.0 };
                let y = match child.frame.y { Length::Px(v) => v, _ => 0.0 };
                let w = match child.frame.width.value { Length::Px(v) => v, _ => 100.0 };
                let h = match child.frame.height.value { Length::Px(v) => v, _ => 100.0 };
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + w);
                max_y = max_y.max(y + h);
                extracted.push(child);
            } else {
                remaining.push(child);
            }
        }
        if extracted.is_empty() {
            self.session.scene.root.children = remaining;
            return Err("Layer terpilih tidak ditemukan di tingkat root".to_string());
        }
        self.session.scene.root.children = remaining;
        self.record_undo();

        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let mut min_start = f64::INFINITY;
        let mut max_end = 0.0_f64;
        for c in &extracted {
            let s = c.timing.start.max(0.0);
            let d = c.timing.duration.unwrap_or_else(|| (scene_dur - s).max(0.2));
            min_start = min_start.min(s);
            max_end = max_end.max(s + d);
        }
        if !min_start.is_finite() {
            min_start = 0.0;
        }
        let group_dur = (max_end - min_start).max(0.2);

        let gw = (max_x - min_x).max(1.0);
        let gh = (max_y - min_y).max(1.0);
        for c in &mut extracted {
            if let Length::Px(ref mut x) = c.frame.x {
                *x -= min_x;
            }
            if let Length::Px(ref mut y) = c.frame.y {
                *y -= min_y;
            }
            c.timing.start = (c.timing.start - min_start).max(0.0);
        }
        let mut group = Node::new("Group", Content::Empty).with_role("group")
            .with_frame(Frame::rect(min_x, min_y, gw, gh))
            .with_timing(min_start, Some(group_dur));
        group.children = extracted;
        let gid = group.id;
        let pos = insert_at.min(self.session.scene.root.children.len());
        self.session.scene.root.children.insert(pos, group);
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(vec![gid]);
        self.session.mark_dirty();
        Ok(())
    }

    /// Membongkar `Content::Group` terpilih kembali ke layer root.
    pub fn ungroup_selected(&mut self) -> Result<(), String> {
        let selected = self.session.gizmo.selected.clone();
        if selected.len() != 1 {
            return Err("Pilih tepat 1 Group untuk dibongkar".to_string());
        }
        let gid = selected[0];
        let pos = self
            .session
            .scene
            .root
            .children
            .iter()
            .position(|c| c.id == gid && matches!(c.content, Content::Empty) && !c.children.is_empty())
            .ok_or_else(|| "Layer terpilih bukan Group di tingkat root".to_string())?;
        self.record_undo();
        let group = self.session.scene.root.children.remove(pos);
        let gx = match group.frame.x { Length::Px(v) => v, _ => 0.0 };
        let gy = match group.frame.y { Length::Px(v) => v, _ => 0.0 };
        let mut new_sel = Vec::new();
        let g_start = group.timing.start.max(0.0);
        for (i, mut child) in group.children.into_iter().enumerate() {
            if let Length::Px(ref mut x) = child.frame.x {
                *x += gx;
            }
            if let Length::Px(ref mut y) = child.frame.y {
                *y += gy;
            }
            child.timing.start = (child.timing.start + g_start).max(0.0);
            new_sel.push(child.id);
            self.session.scene.root.children.insert(pos + i, child);
        }
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(new_sel);
        self.session.mark_dirty();
        Ok(())
    }

    /// Mengatur waktu mulai (`start`) dan durasi (`duration`) sebuah klip di timeline.
    /// Jika `preview == true`, perubahan langsung diterapkan ke scene untuk live preview tanpa menumpuk Undo;
    /// saat commit (`preview == false`), snapshot sebelum drag disimpan sebagai 1 langkah Undo.
    pub fn set_node_timing(
        &mut self,
        node_id: &str,
        start: f64,
        duration: Option<f64>,
        in_point: Option<f64>,
        preview: bool,
    ) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        if preview {
            if self.pre_drag_scene.is_none() {
                self.pre_drag_scene = Some((
                    self.session.scene.clone(),
                    self.session.gizmo.selected.clone(),
                ));
            }
        } else if let Some(pre) = self.pre_drag_scene.take() {
            self.push_undo_state(pre);
        } else {
            self.record_undo();
        }
        let mut is_primary_video = false;
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            node.timing.start = start.max(0.0);
            node.timing.duration = duration.map(|d| d.max(0.05));
            if let Some(ip) = in_point {
                match &mut node.content {
                    Content::Video { in_point: ref mut cur, .. }
                    | Content::Audio { in_point: ref mut cur, .. }
                    | Content::Composition { in_point: ref mut cur, .. } => {
                        *cur = ip.max(0.0);
                    }
                    _ => {}
                }
            }
            is_primary_video = matches!(node.content, Content::Video { .. });
        }
        if is_primary_video {
            self.compact_primary_video_track();
        } else {
            sync_transitions_in_tree(&mut self.session.scene.root);
        }
        expand_parent_groups_for_node(&mut self.session.scene.root, id, true);
        self.sync_timeline_duration();
        self.session.mark_dirty();
        Ok(())
    }

    /// Menambah atau menghapus keyframe pada posisi playhead untuk node terpilih (termasuk isi grup).
    pub fn toggle_keyframe_at_playhead(&mut self, node_id: &str) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let abs_start = find_node_abs_start(&self.session.scene.root, id, 0.0)
            .ok_or_else(|| format!("Node '{node_id}' tidak ditemukan"))?;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let local_t = (self.session.clock.time - abs_start).max(0.0);

        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            let clamped_t = local_t.clamp(0.0, node_dur);
            let has_near = node.anim.tracks.values().any(|tr| {
                tr.keyframes
                    .iter()
                    .any(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() <= 0.05)
            });

            if has_near {
                for tr in node.anim.tracks.values_mut() {
                    tr.keyframes
                        .retain(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() > 0.05);
                }
                node.anim.tracks.retain(|_, tr| !tr.keyframes.is_empty());
            } else {
                let x = match node.frame.x { Length::Px(v) => v, _ => 0.0 };
                let y = match node.frame.y { Length::Px(v) => v, _ => 0.0 };
                let rot = node.transform.rotation;
                let op = node.style.opacity;
                let pairs: [(&str, f32); 4] = [
                    (anim_prop::FRAME_X, x),
                    (anim_prop::FRAME_Y, y),
                    (anim_prop::TRANSFORM_ROTATION, rot),
                    (anim_prop::STYLE_OPACITY, op),
                ];
                for (path, val) in pairs {
                    let tr = node.anim.tracks.entry(path.to_string()).or_default();
                    tr.keyframes.push(
                        TrackKeyframe::new(clamped_t, val).with_easing(rona_base::presets::easing::ease_in_out()),
                    );
                    tr.keyframes.sort_by(|a, b| {
                        a.resolved_time(node_dur)
                            .total_cmp(&b.resolved_time(node_dur))
                    });
                }
            }
        }
        self.session.mark_dirty();
        Ok(())
    }

    /// Menambah atau menghapus keyframe HANYA untuk satu properti spesifik (persis `TogglePropKeyframe` egui).
    pub fn toggle_prop_keyframe(
        &mut self,
        node_id: &str,
        prop: &str,
        value: Option<f32>,
    ) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let abs_start = find_node_abs_start(&self.session.scene.root, id, 0.0)
            .ok_or_else(|| format!("Node '{node_id}' tidak ditemukan"))?;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let local_t = (self.session.clock.time - abs_start).max(0.0);

        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            let clamped_t = local_t.clamp(0.0, node_dur);
            if is_color_anim_prop(prop) {
                let color_val = read_node_color_prop_value(node, prop);
                toggle_single_color_prop_kf(node, prop, clamped_t, node_dur, color_val);
            } else {
                let resolved_val = value.unwrap_or_else(|| read_node_prop_value(node, prop));
                toggle_single_prop_kf(node, prop, clamped_t, node_dur, resolved_val);
                // Persis egui (`reel_executor.rs`): ScaleX dan ScaleY berpasangan saat toggle Skala
                if prop == anim_prop::TRANSFORM_SCALE_X {
                    let sy = node.transform.scale.y;
                    toggle_single_prop_kf(node, anim_prop::TRANSFORM_SCALE_Y, clamped_t, node_dur, sy);
                }
            }
        }
        self.session.mark_dirty();
        Ok(())
    }

    /// Menggeser seluruh keyframe yang berada dekat `from_time` ke `to_time` (waktu lokal klip).
    pub fn move_keyframe(&mut self, node_id: &str, from_time: f64, to_time: f64) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            let dest = to_time.clamp(0.0, node_dur);
            for tr in node.anim.tracks.values_mut() {
                for kf in &mut tr.keyframes {
                    if (kf.resolved_time(node_dur) - from_time).abs() <= 0.05 {
                        kf.from_end = false;
                        kf.time = dest;
                    }
                }
                tr.keyframes.sort_by(|a, b| {
                    a.resolved_time(node_dur)
                        .total_cmp(&b.resolved_time(node_dur))
                });
            }
        }
        self.session.mark_dirty();
        Ok(())
    }

    /// Mengatur kurva easing untuk keyframe pada `time` (atau segmen keyframe sebelum `time`).
    pub fn set_keyframe_easing(&mut self, node_id: &str, time: f64, easing: &str) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        if !find_node_exists(&self.session.scene.root, id) {
            return Err(format!("Node '{node_id}' tidak ditemukan"));
        }
        let kind = parse_easing_kind(easing);
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        self.record_undo();
        if let Some(node) = find_node_mut(&mut self.session.scene.root, id) {
            let node_dur = node.timing.duration.unwrap_or(scene_dur).max(0.05);
            for tr in node.anim.tracks.values_mut() {
                let mut matched = false;
                for kf in &mut tr.keyframes {
                    if (kf.resolved_time(node_dur) - time).abs() <= 0.05 {
                        kf.easing = kind.clone();
                        matched = true;
                    }
                }
                if !matched {
                    let prev_idx = tr
                        .keyframes
                        .iter()
                        .enumerate()
                        .filter(|(_, kf)| kf.resolved_time(node_dur) <= time + 0.05)
                        .max_by(|(_, a), (_, b)| {
                            a.resolved_time(node_dur)
                                .total_cmp(&b.resolved_time(node_dur))
                        })
                        .map(|(idx, _)| idx);
                    if let Some(idx) = prev_idx {
                        tr.keyframes[idx].easing = kind.clone();
                    }
                }
            }
        }
        self.session.mark_dirty();
        Ok(())
    }

    /// Menyusun ulang klip video di track video utama secara berurutan (CapCut-style reorder).
    pub fn reorder_video_clip(&mut self, node_id: &str, target_index: usize) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);
        let parent_id = find_parent_id(&self.session.scene.root, id);
        let track_children = parent_id
            .and_then(|pid| find_node_ref(&self.session.scene.root, pid))
            .map(|p| p.children.as_slice())
            .unwrap_or(self.session.scene.root.children.as_slice());
        let mut videos: Vec<(Uuid, f64, usize)> = track_children
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c.content, Content::Video { .. } | Content::Image { .. }))
            .map(|(idx, c)| (c.id, c.timing.start.max(0.0), idx))
            .collect();
        videos.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(&b.2)));

        let cur_pos = videos
            .iter()
            .position(|(vid, _, _)| *vid == id)
            .ok_or_else(|| "Klip video tidak ditemukan di track video utama".to_string())?;
        let dest = target_index.min(videos.len().saturating_sub(1));
        if cur_pos == dest {
            return Ok(());
        }

        let base_start = videos.first().map(|v| v.1).unwrap_or(0.0);
        let moved = videos.remove(cur_pos);
        videos.insert(dest, moved);

        self.record_undo();
        let mut cursor = base_start;
        for (vid, _, _) in videos {
            if let Some(node) = self.session.scene.root.find_mut(vid) {
                let d = node.timing.duration.unwrap_or(scene_dur).max(0.1);
                node.timing.start = cursor;
                node.timing.duration = Some(d);
                cursor += d;
            }
        }
        sync_transitions_in_tree(&mut self.session.scene.root);
        self.sync_timeline_duration();
        self.session.mark_dirty();
        Ok(())
    }

    /// Memperbarui pengaturan canvas scene (resolusi, FPS, durasi, nama, warna latar).
    pub fn update_scene_settings(&mut self, patch: &Value) -> Result<(), String> {
        let obj = patch
            .as_object()
            .ok_or_else(|| "Patch scene harus berupa objek JSON".to_string())?;
        self.record_undo();
        if let Some(name) = obj.get("name").and_then(Value::as_str) {
            if !name.trim().is_empty() {
                self.session.scene.root.name = name.trim().to_string();
            }
        }
        if let Some(w) = obj.get("width").and_then(Value::as_u64) {
            self.session.scene.width = (w as u32).clamp(64, 7680);
        }
        if let Some(h) = obj.get("height").and_then(Value::as_u64) {
            self.session.scene.height = (h as u32).clamp(64, 4320);
        }
        if let Some(fps) = obj.get("fps").and_then(Value::as_u64) {
            let f = (fps as u32).clamp(1, 120);
            self.session.scene.fps = f;
            self.session.clock.fps = f;
        }
        if let Some(dur) = obj.get("duration").and_then(Value::as_f64) {
            let d = dur.max(0.5);
            self.session.scene.root.timing.duration = Some(d);
            self.session.clock.duration = Some(d);
        }
        if let Some(bg) = obj.get("bg_hex").and_then(Value::as_str) {
            if !bg.trim().is_empty() {
                self.bg_hex = bg.trim().to_string();
                self.session.set_background_hex(Some(self.bg_hex.clone()));
            }
        }
        if let Some(sc) = obj.get("root_script").and_then(Value::as_str) {
            let trimmed = sc.trim();
            self.session.scene.root.script = if trimmed.is_empty() {
                None
            } else {
                Some(sc.to_string())
            };
        }
        if let Some(up) = obj.get("upsert_input").and_then(Value::as_object) {
            if let Some(key) = up.get("key").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                let label = up
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(key)
                    .to_string();
                let kind_str = up.get("kind").and_then(Value::as_str).unwrap_or("text");
                let kind = match kind_str {
                    "number" => InputKind::Number {
                        min: up.get("min").and_then(Value::as_f64).unwrap_or(-10000.0),
                        max: up.get("max").and_then(Value::as_f64).unwrap_or(10000.0),
                        step: up.get("step").and_then(Value::as_f64).unwrap_or(1.0),
                    },
                    "color" => InputKind::Color,
                    "boolean" => InputKind::Boolean,
                    _ => InputKind::Text,
                };
                let default_value = up.get("default_value").cloned().unwrap_or_else(|| match kind_str {
                    "number" => json!(0.0),
                    "color" => json!("#6366F1"),
                    "boolean" => json!(false),
                    _ => json!(""),
                });
                let def = InputDef {
                    key: key.to_string(),
                    label,
                    kind,
                    default_value,
                    group: up.get("group").and_then(Value::as_str).map(|s| s.to_string()),
                    description: up.get("description").and_then(Value::as_str).map(|s| s.to_string()),
                };
                if let Some(existing) = self.session.scene.inputs.iter_mut().find(|i| i.key == key) {
                    *existing = def;
                } else {
                    self.session.scene.inputs.push(def);
                }
            }
        }
        if let Some(rm_key) = obj.get("remove_input_key").and_then(Value::as_str) {
            self.session.scene.inputs.retain(|i| i.key != rm_key);
        }
        if let Some(pq) = obj.get("proxy_quality").and_then(Value::as_str) {
            let norm = match pq {
                "half" | "quarter" | "off" => pq,
                _ => "off",
            };
            self.proxy_quality = norm.to_string();
        }
        self.session
            .camera
            .fit_scene(self.session.scene.width, self.session.scene.height, 32.0);
        self.session.mark_dirty();
        Ok(())
    }


    /// Membagi layer terpilih tepat di posisi `playhead` saat ini.
    pub fn split_node_at_playhead(&mut self, node_id: &str) -> Result<(), String> {
        let id = Uuid::parse_str(node_id).map_err(|e| format!("UUID tidak valid: {e}"))?;
        let t = self.session.clock.time;
        let scene_dur = self.session.scene.effective_duration().unwrap_or(6.0);


        let parent_id = find_parent_id(&self.session.scene.root, id);
        let orig = find_node_ref(&self.session.scene.root, id)
            .cloned()
            .ok_or_else(|| "Layer yang akan di-split tidak ditemukan".to_string())?;

        let start = orig.timing.start;
        let end = orig.timing.duration.map_or(scene_dur, |d| start + d);
        if t <= start + 0.05 || t >= end - 0.05 {
            return Err("Playhead harus berada di tengah klip untuk melakukan split".to_string());
        }

        self.record_undo();
        let left_dur = t - start;
        let right_dur = end - t;

        let mut right = clone_node_with_new_ids(&orig);
        right.name = format!("{} (2)", orig.name);
        right.timing.start = t;
        right.timing.duration = Some(right_dur);
        match right.content {
            Content::Video { ref mut in_point, speed, .. } => {
                *in_point += left_dur * speed.max(0.1);
            }
            Content::Audio { ref mut in_point, speed, .. } => {
                *in_point += left_dur * speed.max(0.1);
            }
            Content::Composition { ref mut in_point, speed, .. } => {
                *in_point += left_dur * speed.max(0.1);
            }
            _ => {}
        }

        let right_id = right.id;
        let container = if let Some(pid) = parent_id {
            self.session
                .scene
                .root
                .find_mut(pid)
                .ok_or_else(|| "Parent layer tidak ditemukan".to_string())?
        } else {
            &mut self.session.scene.root
        };
        let pos = container
            .children
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| "Posisi layer tidak ditemukan".to_string())?;
        container.children[pos].timing.duration = Some(left_dur);
        container.children.insert(pos + 1, right);
        self.sync_timeline_duration();
        self.session.gizmo.set_selection(vec![right_id]);
        self.session.mark_dirty();
        Ok(())
    }

    pub fn set_snap_config(&mut self, threshold_px: f32, angle_magnet_deg: f32) {
        self.session.snap.config.threshold_px = threshold_px.clamp(1.0, 32.0);
        self.session.snap.config.angle_magnet_deg = angle_magnet_deg.clamp(0.5, 20.0);
    }

    /// Menerapkan konfigurasi gizmo viewport secara langsung (murni setting, tanpa coupling mode).
    pub fn set_gizmo_config(&mut self, config: GizmoConfig) {
        self.session.set_gizmo_config(config);
    }

    /// Menerapkan aturan izin & perilaku interaksi viewport (multiselect, marquee, read-only, dll.).
    pub fn set_interaction_config(&mut self, config: InteractionConfig) {
        self.session.set_interaction_config(config);
    }

    /// Menerapkan seluruh konfigurasi terpadu `ViewportConfig` sekaligus (termasuk preset).
    pub fn set_viewport_config(&mut self, config: ViewportConfig) {
        self.session.apply_config(config);
    }

    /// Menjalankan perintah teks AI lokal (offline, tanpa API key) untuk mengedit scene langsung.
    pub fn run_ai_command(&mut self, prompt: &str) -> Result<String, String> {
        let p = prompt.trim().to_lowercase();
        if p.is_empty() {
            return Err("Masukkan instruksi terlebih dahulu".to_string());
        }
        let message = if p.contains("group") {
            self.group_selected()?;
            "Layer terpilih berhasil digabungkan menjadi Group."
        } else if p.contains("ungroup") {
            self.ungroup_selected()?;
            "Group berhasil dibongkar."
        } else if p.contains("duplikat") || p.contains("duplicate") || p.contains("copy") {
            self.duplicate_selected()?;
            "Layer terpilih berhasil diduplikat."
        } else if p.contains("hapus") || p.contains("delete") {
            self.delete_selected();
            "Layer terpilih dihapus."
        } else if p.contains("fit") {
            self.session.camera.fit_scene(self.session.scene.width, self.session.scene.height, 32.0);
            "Kamera disesuaikan ke seluruh scene."
        } else if p.contains("teks") || p.contains("text") || p.contains("judul") {
            let label = prompt
                .split('\'')
                .nth(1)
                .or_else(|| prompt.split('"').nth(1))
                .unwrap_or("Headline Baru");
            self.add_node("text", Some(label))?;
            "Layer teks baru ditambahkan."
        } else if p.contains("lingkaran") || p.contains("circle") || p.contains("ellipse") {
            self.add_node("ellipse", Some("AI Circle"))?;
            "Shape ellipse ditambahkan."
        } else if p.contains("kotak") || p.contains("card") || p.contains("rect") {
            self.add_node("rect", Some("AI Card"))?;
            "Shape rect ditambahkan."
        } else if p.contains("undo") || p.contains("batal") {
            self.undo()?;
            "Langkah terakhir di-undo."
        } else if p.contains("redo") {
            self.redo()?;
            "Langkah di-redo."
        } else if let Some(hex_pos) = prompt.find('#') {
            let hex: String = prompt[hex_pos..].chars().take(7).collect();
            if hex.len() == 7 {
                if p.contains("bg") || p.contains("background") || p.contains("latar") {
                    self.update_scene_settings(&json!({ "bg_hex": hex }))?;
                    "Warna latar scene diperbarui."
                } else if let Some(sel) = self.session.gizmo.selected.first().copied() {
                    self.update_node(&sel.to_string(), &json!({ "fill_hex": hex }))?;
                    "Warna layer terpilih diperbarui."
                } else {
                    self.update_scene_settings(&json!({ "bg_hex": hex }))?;
                    "Warna latar scene diperbarui."
                }
            } else {
                return Err("Format warna hex harus #RRGGBB".to_string());
            }
        } else {
            return Err("Perintah belum dikenali. Coba: \"tambah teks 'Promo'\", \"tambah rect\", \"background #111827\", \"group\", \"duplikat\", atau \"fit\".".to_string());
        };
        Ok(message.to_string())
    }
}

pub fn build_forma_scene() -> Scene {
    let mut scene = Scene::new("Desain Forma #1", 1080, 1080, 30);
    scene.root.timing.duration = Some(1.0);

    let mut card = Node::new("Kartu Utama", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(120.0, 120.0, 840.0, 840.0))
        .with_timing(0.0, Some(1.0));
    card.style.fills = vec![Bindable::Static(Paint::solid("#27272A"))];
    card.style.corners = CornerSpec::all(36.0);
    scene.root.children.push(card);

    let mut title = Node::new("Judul", Content::Text(TextDoc::plain("Rona Forma")))
        .with_frame(Frame::at(350.0, 490.0))
        .with_timing(0.0, Some(1.0));
    title.style.fills = vec![Bindable::Static(Paint::solid("#FAFAFA"))];
    if let Content::Text(ref mut doc) = title.content {
        doc.align = TextAlign::Center;
        doc.vertical_align = VerticalAlign::Middle;
        doc.font_size = 64.0;
        doc.font_weight = 700;
    }
    scene.root.children.push(title);
    scene
}

pub fn build_demo_scene() -> Scene {
    let mut scene = Scene::new("Rona v1 Playground", 1280, 720, 30);
    scene.root.timing.duration = Some(6.0);

    // 1. Backdrop card
    let mut backdrop = Node::new("Backdrop", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(48.0, 48.0, 1184.0, 624.0))
        .with_timing(0.0, Some(6.0));
    backdrop.style.fills = vec![Bindable::Static(Paint::solid("#161F33"))];
    backdrop.style.corners = CornerSpec::all(28.0);
    scene.root.children.push(backdrop);

    // 2. Hero Accent Card (dengan animasi bawaan rona-base::presets)
    let mut hero = Node::new("Hero Card", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(112.0, 136.0, 460.0, 448.0))
        .with_timing(0.0, Some(6.0));
    hero.style.fills = vec![Bindable::Static(Paint::solid("#2563EB"))];
    hero.style.corners = CornerSpec::all(24.0);
    hero.anim = rona_base::presets::pop_in(0.8);
    scene.root.children.push(hero);

    // 3. Accent Circle
    let mut badge = Node::new("Accent Orb", Content::shape(ShapeGeometry::Ellipse))
        .with_frame(Frame::rect(620.0, 136.0, 210.0, 210.0))
        .with_timing(0.0, Some(6.0));
    badge.style.fills = vec![Bindable::Static(Paint::solid("#F43F5E"))];
    scene.root.children.push(badge);

    // 4. Secondary Pill
    let mut pill = Node::new("Status Pill", Content::shape(ShapeGeometry::Rect))
        .with_frame(Frame::rect(870.0, 136.0, 298.0, 210.0))
        .with_timing(0.0, Some(6.0));
    pill.style.fills = vec![Bindable::Static(Paint::solid("#10B981"))];
    pill.style.corners = CornerSpec::all(24.0);
    scene.root.children.push(pill);

    // 5. Title Text
    let mut title_doc = TextDoc::plain("RONA STUDIO v1");
    title_doc.font_size = 54.0;
    title_doc.font_weight = 700;
    title_doc.align = TextAlign::Left;
    title_doc.vertical_align = VerticalAlign::Middle;

    let mut title = Node::new("Title", Content::Text(title_doc))
        .with_frame(Frame::rect(620.0, 392.0, 548.0, 88.0))
        .with_timing(0.0, Some(6.0));
    title.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
    scene.root.children.push(title);

    // 6. Subtitle Text
    let mut sub_doc = TextDoc::plain("Drag, Resize, Rotate • Smart Magnet Guides • GPU Preview");
    sub_doc.font_size = 24.0;
    sub_doc.font_weight = 400;
    sub_doc.align = TextAlign::Left;
    sub_doc.vertical_align = VerticalAlign::Middle;

    let mut subtitle = Node::new("Subtitle", Content::Text(sub_doc))
        .with_frame(Frame::rect(620.0, 488.0, 548.0, 64.0))
        .with_timing(0.0, Some(6.0));
    subtitle.style.fills = vec![Bindable::Static(Paint::solid("#94A3B8"))];
    scene.root.children.push(subtitle);

    scene
}



pub fn serialize_layer_summary(node: &Node, parent_dur: f64, eval_sizes: &std::collections::HashMap<Uuid, (f32, f32)>) -> Value {
    let x = match node.frame.x {
        Length::Px(v) => v,
        _ => 0.0,
    };
    let y = match node.frame.y {
        Length::Px(v) => v,
        _ => 0.0,
    };
    let (ew, eh) = eval_sizes.get(&node.id).copied().unwrap_or((0.0, 0.0));
    let w = match node.frame.width.value {
        Length::Px(v) => v,
        _ => ew,
    };
    let h = match node.frame.height.value {
        Length::Px(v) => v,
        _ => eh,
    };

    let (fill_kind, fill_hex, fill_hex_2, fill_angle) = node
        .style
        .fills
        .first()
        .map(|f| match f.fallback() {
            Paint::Solid(c) => ("solid", c.0.clone(), "#6366F1".to_string(), 45.0_f32),
            Paint::LinearGradient { start, end, stops } => (
                "linear",
                stops.first().map(|s| s.color.0.clone()).unwrap_or_else(|| "#FFFFFF".to_string()),
                stops.last().map(|s| s.color.0.clone()).unwrap_or_else(|| "#6366F1".to_string()),
                (end.y - start.y).atan2(end.x - start.x).to_degrees(),
            ),
            Paint::RadialGradient { stops, .. } => (
                "radial",
                stops.first().map(|s| s.color.0.clone()).unwrap_or_else(|| "#FFFFFF".to_string()),
                stops.last().map(|s| s.color.0.clone()).unwrap_or_else(|| "#6366F1".to_string()),
                0.0_f32,
            ),
            Paint::ConicGradient { start_angle_deg, stops, .. } => (
                "conic",
                stops.first().map(|s| s.color.0.clone()).unwrap_or_else(|| "#FFFFFF".to_string()),
                stops.last().map(|s| s.color.0.clone()).unwrap_or_else(|| "#6366F1".to_string()),
                *start_angle_deg,
            ),
        })
        .unwrap_or_else(|| ("solid", "#FFFFFF".to_string(), "#6366F1".to_string(), 45.0));

    let (kind, text, font_size, effect_id, effect_params) = match &node.content {
        Content::Shape { geometry: ShapeGeometry::Ellipse, .. } => ("ellipse", None, None, None, Value::Null),
        Content::Shape { geometry: ShapeGeometry::Polygon { inner_radius: Some(_), .. }, .. } => ("star", None, None, None, Value::Null),
        Content::Shape { geometry: ShapeGeometry::Polygon { inner_radius: None, .. }, .. } => ("polygon", None, None, None, Value::Null),
        Content::Shape { geometry: ShapeGeometry::Line { .. }, .. } => ("line", None, None, None, Value::Null),
        Content::Shape { geometry: ShapeGeometry::Path { .. }, .. } => ("path", None, None, None, Value::Null),
        Content::Shape { geometry: ShapeGeometry::Rect, .. } => ("rect", None, None, None, Value::Null),
        Content::Text(doc) => (
            "text",
            Some(doc.plain_text()),
            Some(doc.font_size),
            None,
            Value::Null,
        ),
        Content::Effect(fx) => {
            let mut map = Map::new();
            for (k, v) in &fx.params {
                let json_val = match v.fallback() {
                    ParamValue::Float(f) => json!(f),
                    ParamValue::Int(i) => json!(i),
                    ParamValue::Bool(b) => json!(b),
                    ParamValue::Color(c) => json!(c.0),
                    ParamValue::String(s) => json!(s),
                    ParamValue::Vec2(v2) => json!(v2),
                    ParamValue::Vec3(v3) => json!(v3),
                    ParamValue::Vec4(v4) => json!(v4),
                    ParamValue::Asset(u) => json!(u),
                };
                map.insert(k.clone(), json_val);
            }
            ("effect", None, None, Some(fx.id.clone()), Value::Object(map))
        }
        Content::Empty => {
            let kind = if node.role.as_deref() == Some("track_point") {
                "track_point"
            } else {
                "group"
            };
            (kind, None, None, None, Value::Null)
        }
        Content::Image { .. } => ("image", None, None, None, Value::Null),
        Content::Video { .. } => ("video", None, None, None, Value::Null),
        Content::Audio { .. } => ("audio", None, None, None, Value::Null),
        Content::Transition(_) => ("transition", None, None, None, Value::Null),
        Content::Composition { .. } => ("composition", None, None, None, Value::Null),
    };

    let mut val = json!({
        "id": node.id,
        "name": node.name,
        "kind": kind,
        "role": node.role,
        "visible": node.visible,
        "locked": node.locked,
        "x": x,
        "y": y,
        "z": node.frame.z,
        "w": w,
        "h": h,
        "rotation": node.transform.rotation,
        "scale_x": node.transform.scale.x,
        "scale_y": node.transform.scale.y,
        "skew_x": node.transform.skew.x,
        "skew_y": node.transform.skew.y,
        "anchor_x": node.transform.anchor.x,
        "anchor_y": node.transform.anchor.y,
        "opacity": node.style.opacity,
        "blend_mode": blend_mode_to_str(node.style.blend_mode),
        "clip_content": node.style.clip_content,
        "corner_radius": node.style.corners.radius[0],
        "corner_smoothing": node.style.corners.smoothing,
        "fill_kind": fill_kind,
        "fill_hex": fill_hex,
        "fill_hex_2": fill_hex_2,
        "fill_angle": fill_angle,
        "layout": node.layout.as_ref().map(|l| json!({
            "mode": match l.mode {
                rona_core::LayoutMode::Flex => "flex",
                rona_core::LayoutMode::Grid => "grid",
            },
            "direction": match l.direction {
                rona_core::LayoutDirection::Row => "row",
                rona_core::LayoutDirection::Column => "column",
            },
            "gap": l.gap.x,
            "padding": l.padding.top,
            "align": match l.align {
                rona_core::LayoutAlign::Start => "start",
                rona_core::LayoutAlign::Center => "center",
                rona_core::LayoutAlign::End => "end",
                rona_core::LayoutAlign::Stretch => "stretch",
            },
            "justify": match l.justify {
                rona_core::LayoutJustify::Start => "start",
                rona_core::LayoutJustify::Center => "center",
                rona_core::LayoutJustify::End => "end",
                rona_core::LayoutJustify::SpaceBetween => "space_between",
                rona_core::LayoutJustify::SpaceAround => "space_around",
                rona_core::LayoutJustify::SpaceEvenly => "space_evenly",
            },
            "grid_columns": l.columns.unwrap_or(2),
        })),
        "stroke_width": node.style.strokes.first().map(|s| s.width).unwrap_or(0.0),
        "stroke_hex": node.style.strokes.first().and_then(|s| match s.paint.fallback() {
            Paint::Solid(c) => Some(c.0.clone()),
            _ => None,
        }).unwrap_or_else(|| "#FFFFFF".to_string()),
        "stroke_align": node.style.strokes.first().map(|s| match s.align {
            rona_core::StrokeAlign::Inside => "inside",
            rona_core::StrokeAlign::Center => "center",
            rona_core::StrokeAlign::Outside => "outside",
        }).unwrap_or(if matches!(node.content, Content::Text(_)) { "outside" } else { "center" }),
        "stroke_cap": node.style.strokes.first().map(|s| match s.line_cap {
            rona_core::LineCap::Butt => "butt",
            rona_core::LineCap::Square => "square",
            rona_core::LineCap::Round => "round",
        }).unwrap_or("round"),
        "stroke_join": node.style.strokes.first().map(|s| match s.line_join {
            rona_core::LineJoin::Miter => "miter",
            rona_core::LineJoin::Bevel => "bevel",
            rona_core::LineJoin::Round => "round",
        }).unwrap_or("round"),
        "stroke_dash": node.style.strokes.first().and_then(|s| s.dash.as_ref()).map(|d| {
            if d.pattern.is_empty() {
                "solid"
            } else if d.pattern[0] <= 3.0 {
                "dotted"
            } else {
                "dashed"
            }
        }).unwrap_or("solid"),
        "shadow_enabled": node.style.shadows.iter().any(|s| !s.inset),
        "shadow_blur": node.style.shadows.iter().find(|s| !s.inset).map(|s| s.blur).unwrap_or(12.0),
        "shadow_offset_x": node.style.shadows.iter().find(|s| !s.inset).map(|s| s.offset.x).unwrap_or(0.0),
        "shadow_offset_y": node.style.shadows.iter().find(|s| !s.inset).map(|s| s.offset.y).unwrap_or(4.0),
        "shadow_hex": node.style.shadows.iter().find(|s| !s.inset).map(|s| s.color.fallback().0.clone()).unwrap_or_else(|| "#00000080".to_string()),
        "font_family": match &node.content { Content::Text(d) => Some(d.font_family.as_str()), _ => None },
        "font_weight": match &node.content { Content::Text(d) => Some(d.font_weight), _ => None },
        "italic": match &node.content { Content::Text(d) => Some(d.italic), _ => None },
        "line_height": match &node.content { Content::Text(d) => Some(d.line_height), _ => None },
        "letter_spacing": match &node.content { Content::Text(d) => Some(d.letter_spacing), _ => None },
        "text_align": match &node.content {
            Content::Text(d) => Some(match d.align {
                TextAlign::Center => "center",
                TextAlign::Right => "right",
                TextAlign::Justify => "justify",
                TextAlign::Left => "left",
            }),
            _ => None,
        },
        "vertical_align": match &node.content {
            Content::Text(d) => Some(match d.vertical_align {
                VerticalAlign::Middle => "middle",
                VerticalAlign::Bottom => "bottom",
                VerticalAlign::Top => "top",
            }),
            _ => None,
        },
        "text_transform": match &node.content {
            Content::Text(d) => Some(match d.text_transform {
                TextTransform::Uppercase => "uppercase",
                TextTransform::Lowercase => "lowercase",
                TextTransform::Capitalize => "capitalize",
                TextTransform::TitleCase => "title_case",
                TextTransform::None => "none",
            }),
            _ => None,
        },
        "audio_pan": node.audio.pan,
        "audio_fade_in": node.audio.fade.in_sec,
        "audio_fade_out": node.audio.fade.out_sec,
        "asset_id": match &node.content {
            Content::Image { asset_id, .. }
            | Content::Video { asset_id, .. }
            | Content::Audio { asset_id, .. } => *asset_id,
            _ => None,
        },
        "in_point": match &node.content {
            Content::Video { in_point, .. }
            | Content::Audio { in_point, .. }
            | Content::Composition { in_point, .. } => Some(*in_point),
            _ => None,
        },
        "media_speed": match &node.content {
            Content::Video { speed, .. }
            | Content::Audio { speed, .. }
            | Content::Composition { speed, .. } => Some(*speed),
            _ => None,
        },
        "media_loop": match &node.content {
            Content::Video { loop_media, .. }
            | Content::Audio { loop_media, .. }
            | Content::Composition { loop_media, .. } => Some(*loop_media),
            _ => None,
        },
        "freeze_frame": match &node.content { Content::Video { freeze_frame, .. } => *freeze_frame, _ => None },
        "focal_x": match &node.content { Content::Image { focal, .. } => Some(focal.x), _ => None },
        "focal_y": match &node.content { Content::Image { focal, .. } => Some(focal.y), _ => None },
        "video_speed": match &node.content { Content::Video { speed, .. } => Some(*speed), _ => None },
        "video_reversed": match &node.content { Content::Video { reversed, .. } => Some(*reversed), _ => None },
        "video_loop": match &node.content { Content::Video { loop_media, .. } => Some(*loop_media), _ => None },
        "composition_element_id": match &node.content { Content::Composition { element_id, .. } => element_id.clone(), _ => None },
        "composition_in_point": match &node.content { Content::Composition { in_point, .. } => Some(*in_point), _ => None },
        "composition_speed": match &node.content { Content::Composition { speed, .. } => Some(*speed), _ => None },
        "composition_loop": match &node.content { Content::Composition { loop_media, .. } => Some(*loop_media), _ => None },
        "composition_inputs": match &node.content { Content::Composition { inputs, .. } => Some(inputs.clone()), _ => None },
        "composition_input_defs": match &node.content {
            Content::Composition { scene: Some(sub), .. } => Some(sub.inputs.clone()),
            _ => None,
        },
        "text": text,
        "text_spans": match &node.content {
            Content::Text(d) => Some(
                d.spans
                    .iter()
                    .map(|sp| {
                        let sp_fill = sp.fill.as_ref().and_then(|b| match b.fallback() {
                            Paint::Solid(c) => Some(c.0.clone()),
                            _ => None,
                        });
                        let act = sp.active_style.as_ref();
                        let active_fill = act.and_then(|a| a.fill.as_ref()).and_then(|b| match b {
                            Paint::Solid(c) => Some(c.0.clone()),
                            _ => None,
                        });
                        let active_stroke = act.and_then(|a| a.stroke.as_ref());
                        let active_stroke_hex = active_stroke.and_then(|st| match st.paint.fallback() {
                            Paint::Solid(c) => Some(c.0.clone()),
                            _ => None,
                        });
                        let active_shadow = act.and_then(|a| a.shadow.as_ref());
                        let active_bg = act.and_then(|a| a.background.as_ref());
                        let active_bg_hex = active_bg.and_then(|bg| match bg.paint.fallback() {
                            Paint::Solid(c) => Some(c.0.clone()),
                            _ => None,
                        });
                        let mut sp_val = json!({
                            "text": sp.text.fallback(),
                            "font_weight": sp.font_weight,
                            "italic": sp.italic,
                            "underline": sp.underline,
                            "strikethrough": sp.strikethrough,
                            "fill_hex": sp_fill,
                            "font_size": sp.font_size,
                            "font_family": sp.font_family,
                            "start_sec": sp.timing.map(|t| t.start_sec),
                            "end_sec": sp.timing.map(|t| t.end_sec),
                            "active_fill_hex": active_fill,
                            "active_scale": act.and_then(|a| a.scale),
                        });
                        if let Value::Object(ref mut m) = sp_val {
                            if let Some(ff) = act.and_then(|a| a.font_family.as_ref()) {
                                m.insert("active_font_family".into(), json!(ff));
                            }
                            if let Some(fw) = act.and_then(|a| a.font_weight) {
                                m.insert("active_font_weight".into(), json!(fw));
                            }
                            if let Some(it) = act.and_then(|a| a.italic) {
                                m.insert("active_italic".into(), json!(it));
                            }
                            if let Some(ul) = act.and_then(|a| a.underline) {
                                m.insert("active_underline".into(), json!(ul));
                            }
                            if let Some(st) = act.and_then(|a| a.strikethrough) {
                                m.insert("active_strikethrough".into(), json!(st));
                            }
                            if let Some(off) = act.and_then(|a| a.offset) {
                                m.insert("active_offset_x".into(), json!(off.x));
                                m.insert("active_offset_y".into(), json!(off.y));
                            }
                            if let Some(rot) = act.and_then(|a| a.rotation) {
                                m.insert("active_rotation".into(), json!(rot));
                            }
                            if let Some(st) = active_stroke {
                                m.insert("active_stroke_width".into(), json!(st.width));
                                if let Some(hex) = active_stroke_hex {
                                    m.insert("active_stroke_hex".into(), json!(hex));
                                }
                            }
                            if let Some(sh) = active_shadow {
                                m.insert("active_shadow_enabled".into(), json!(true));
                                m.insert("active_shadow_hex".into(), json!(sh.color.fallback().0));
                                m.insert("active_shadow_blur".into(), json!(sh.blur));
                                m.insert("active_shadow_offset_x".into(), json!(sh.offset.x));
                                m.insert("active_shadow_offset_y".into(), json!(sh.offset.y));
                            }
                            if let Some(bg) = active_bg {
                                m.insert("active_bg_enabled".into(), json!(true));
                                if let Some(hex) = active_bg_hex {
                                    m.insert("active_bg_hex".into(), json!(hex));
                                }
                                m.insert("active_bg_radius".into(), json!(bg.corner_radius));
                                m.insert("active_bg_padding_x".into(), json!(bg.padding.x));
                                m.insert("active_bg_padding_y".into(), json!(bg.padding.y));
                            }
                        }
                        sp_val
                    })
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        },
        "font_size": font_size,
        "start": node.timing.start,
        "duration": node.timing.duration,
        "child_count": node.children.len(),
        "script": node.script,
        "anim_in": node.extras.get("anim_in").and_then(Value::as_str),
        "anim_loop": node.extras.get("anim_loop").and_then(Value::as_str),
        "anim_out": node.extras.get("anim_out").and_then(Value::as_str),
        "audio_volume": node.audio.volume,
        "audio_muted": node.audio.muted,
        "media_fit": match node.content {
            Content::Image { fit, .. } | Content::Video { fit, .. } => Some(match fit {
                MediaFit::Contain => "contain",
                MediaFit::Cover => "cover",
                MediaFit::Fill => "fill",
                MediaFit::None => "none",
            }),
            _ => None,
        },
        "effect_id": effect_id,
        "effect_params": effect_params,
        "mask": node.style.masks.first().map(|m| json!({
            "mask_node_id": m.mask_node_id,
            "kind": match m.kind {
                MaskKind::Alpha => "alpha",
                MaskKind::Luminance => "luminance",
                MaskKind::InvertedAlpha => "inverted_alpha",
                MaskKind::InvertedLuminance => "inverted_luminance",
            },
            "feather": m.feather,
            "keep_mask_visible": m.keep_mask_visible,
        })),
        "keyframes": collect_keyframe_summaries(node, parent_dur),
        "prop_keyframes": collect_prop_keyframe_times(node, parent_dur),
        "children": node
            .children
            .iter()
            .map(|c| {
                let d = node.timing.duration.unwrap_or(parent_dur).max(0.05);
                serialize_layer_summary(c, d, eval_sizes)
            })
            .collect::<Vec<Value>>(),
    });
    if let Value::Object(ref mut map) = val {
        let anim_loop_spec = node
            .anim
            .tracks
            .values()
            .find(|t| !t.looping.is_default())
            .or_else(|| node.anim.tracks.values().next())
            .map(|t| {
                json!({
                    "mode": match t.looping.mode {
                        rona_core::LoopMode::Clamp => "clamp",
                        rona_core::LoopMode::Repeat => "repeat",
                        rona_core::LoopMode::PingPong => "ping_pong",
                    },
                    "count": t.looping.count,
                    "fit_to_duration": t.looping.fit_to_duration,
                })
            });
        map.insert(
            "anim_loop_spec".to_string(),
            anim_loop_spec.unwrap_or(Value::Null),
        );
        let inner_sh = node.style.shadows.iter().find(|s| s.inset);
        map.insert("inner_shadow_enabled".to_string(), json!(inner_sh.is_some()));
        map.insert("inner_shadow_blur".to_string(), json!(inner_sh.map(|s| s.blur).unwrap_or(10.0)));
        map.insert("inner_shadow_spread".to_string(), json!(inner_sh.map(|s| s.spread).unwrap_or(0.0)));
        map.insert("inner_shadow_offset_x".to_string(), json!(inner_sh.map(|s| s.offset.x).unwrap_or(0.0)));
        map.insert("inner_shadow_offset_y".to_string(), json!(inner_sh.map(|s| s.offset.y).unwrap_or(2.0)));
        map.insert(
            "inner_shadow_hex".to_string(),
            json!(inner_sh.map(|s| s.color.fallback().0.clone()).unwrap_or_else(|| "#00000099".to_string())),
        );
        map.insert(
            "crop".to_string(),
            match node.style.crop {
                Some(c) => json!({
                    "top": c.top,
                    "right": c.right,
                    "bottom": c.bottom,
                    "left": c.left,
                }),
                None => Value::Null,
            },
        );
        let text_sizing = if matches!(node.content, Content::Text(_)) {
            if node.frame.width.is_auto() && node.frame.height.is_auto() {
                Some("auto_width")
            } else if node.frame.height.is_auto() {
                Some("auto_height")
            } else {
                Some("fixed")
            }
        } else {
            None
        };
        map.insert("text_sizing".to_string(), json!(text_sizing));
        map.insert("corner_radii".to_string(), json!(node.style.corners.radius));
        if let Content::Text(doc) = &node.content {
            let ov = match doc.overflow {
                rona_core::TextOverflow::Ellipsis => "ellipsis",
                rona_core::TextOverflow::ShrinkToFit => "shrink_to_fit",
                rona_core::TextOverflow::Wrap => "wrap",
            };
            map.insert("text_overflow".to_string(), json!(ov));
        }
        if let Content::Shape { geometry: geom, morph } = &node.content {
            match geom {
                ShapeGeometry::Polygon {
                    sides,
                    inner_radius,
                    corner_rounding,
                } => {
                    map.insert("shape_sides".to_string(), json!(sides));
                    map.insert("shape_inner_radius".to_string(), json!(inner_radius));
                    map.insert("shape_corner_rounding".to_string(), json!(corner_rounding));
                }
                ShapeGeometry::Line { from, to } => {
                    map.insert("line_from".to_string(), json!({ "x": from.x, "y": from.y }));
                    map.insert("line_to".to_string(), json!({ "x": to.x, "y": to.y }));
                }
                ShapeGeometry::Path {
                    d,
                    trim_start,
                    trim_end,
                    trim_offset,
                    fill_rule,
                    network,
                    ..
                } => {
                    map.insert("path_d".to_string(), json!(d.fallback()));
                    if let Some(ref vn) = network {
                        map.insert("vector_network".to_string(), json!(vn));
                    }
                    map.insert("path_trim_start".to_string(), json!(trim_start));
                    map.insert("path_trim_end".to_string(), json!(trim_end));
                    map.insert("path_trim_offset".to_string(), json!(trim_offset));
                    map.insert(
                        "path_fill_rule".to_string(),
                        json!(match fill_rule {
                            rona_core::FillRule::EvenOdd => "even_odd",
                            rona_core::FillRule::NonZero => "non_zero",
                        }),
                    );
                }
                _ => {}
            }
            if let Some(morph) = morph {
                map.insert("shape_morph".to_string(), json!(morph));
                if let Some(tr) = node.anim.tracks.get(anim_prop::SHAPE_MORPH_PROGRESS) {
                    let dur = node.timing.duration.unwrap_or(parent_dur).max(0.05);
                    let mut kfs: Vec<(f64, f32)> = tr
                        .keyframes
                        .iter()
                        .filter_map(|kf| kf.value.as_f32().map(|v| (kf.resolved_time(dur).max(0.0), v)))
                        .collect();
                    kfs.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let arr: Vec<Value> = kfs
                        .into_iter()
                        .map(|(t, v)| json!({ "time": t, "value": v }))
                        .collect();
                    map.insert("morph_progress_kfs".to_string(), Value::Array(arr));
                }
            }
        }
        if let Content::Text(ref doc) = node.content {
            if let Some(ref bg) = doc.background {
                let bg_hex = match bg.paint.fallback() {
                    Paint::Solid(c) => c.0.clone(),
                    _ => "#FBBF24".to_string(),
                };
                let bg_mode = match bg.mode {
                    rona_core::TextBackgroundMode::PerLine => "per_line",
                    rona_core::TextBackgroundMode::Box => "box",
                };
                map.insert("text_bg_enabled".to_string(), json!(true));
                map.insert("text_bg_hex".to_string(), json!(bg_hex));
                map.insert("text_bg_mode".to_string(), json!(bg_mode));
                map.insert("text_bg_radius".to_string(), json!(bg.corner_radius));
                map.insert("text_bg_padding_x".to_string(), json!(bg.padding.x));
                map.insert("text_bg_padding_y".to_string(), json!(bg.padding.y));
            } else {
                map.insert("text_bg_enabled".to_string(), json!(false));
                map.insert("text_bg_hex".to_string(), json!("#FBBF24"));
                map.insert("text_bg_mode".to_string(), json!("box"));
                map.insert("text_bg_radius".to_string(), json!(12.0));
                map.insert("text_bg_padding_x".to_string(), json!(16.0));
                map.insert("text_bg_padding_y".to_string(), json!(8.0));
            }
        }
        // Efek visual yang menempel langsung pada layer ini (per-layer effects)
        let attached_effects: Vec<Value> = node
            .children
            .iter()
            .filter_map(|child| {
                if let Content::Effect(ref fx) = child.content {
                    let mut pmap = Map::new();
                    for (k, v) in &fx.params {
                        let jv = match v.fallback() {
                            ParamValue::Float(f) => json!(f),
                            ParamValue::Int(i) => json!(i),
                            ParamValue::Bool(b) => json!(b),
                            ParamValue::Color(c) => json!(c.0),
                            ParamValue::String(st) => json!(st),
                            ParamValue::Vec2(v2) => json!(v2),
                            ParamValue::Vec3(v3) => json!(v3),
                            ParamValue::Vec4(v4) => json!(v4),
                            ParamValue::Asset(u) => json!(u),
                        };
                        pmap.insert(k.clone(), jv);
                    }
                    Some(json!({
                        "id": child.id,
                        "name": child.name,
                        "visible": child.visible,
                        "effect_id": fx.id,
                        "effect_params": Value::Object(pmap),
                    }))
                } else {
                    None
                }
            })
            .collect();
        map.insert("attached_effects".to_string(), json!(attached_effects));
        if let Content::Transition(ref tr) = node.content {
            map.insert("transition_id".to_string(), json!(tr.id));
            map.insert("transition_easing".to_string(), json!(easing_to_str(&tr.easing)));
            map.insert("transition_easing_points".to_string(), json!(easing_cubic_points(&tr.easing)));
            let dir = tr
                .params
                .get("direction_deg")
                .or_else(|| tr.params.get("direction"))
                .and_then(|b| b.fallback().as_f32())
                .unwrap_or(0.0);
            map.insert("transition_direction".to_string(), json!(dir));
            let wgsl_code = match tr.shader.as_ref() {
                Some(ShaderSource::Wgsl { code }) => code.as_str(),
                _ => "",
            };
            map.insert("transition_wgsl".to_string(), json!(wgsl_code));
            map.insert("transition_target_a".to_string(), json!(tr.target_a));
            map.insert("transition_target_b".to_string(), json!(tr.target_b));
        }
        if let Content::Text(ref d) = node.content {
            if let Some(ref p) = d.path {
                let off = *p.start_offset.fallback();
                let base = *p.baseline_offset.fallback();
                map.insert("text_path_d".to_string(), json!(p.d));
                map.insert("text_path_offset".to_string(), json!(off));
                map.insert("text_path_baseline".to_string(), json!(base));
                map.insert("text_path_align".to_string(), json!(p.align));
                map.insert("text_path_side".to_string(), json!(p.side));
                map.insert("text_path_effect".to_string(), json!(p.effect));
                map.insert("text_path_fit".to_string(), json!(p.fit_to_path));
                map.insert("text_path_flip".to_string(), json!(p.flip));
            }
        }
        if let Some(ref w) = node.style.warp {
            map.insert("has_warp".to_string(), json!(true));
            map.insert("warp_intensity".to_string(), json!(*w.intensity.fallback()));
            map.insert("warp_cols".to_string(), json!(w.cols));
            map.insert("warp_rows".to_string(), json!(w.rows));
            if let Some(wp) = node.extras.get("warp_preset").and_then(Value::as_str) {
                map.insert("warp_preset".to_string(), json!(wp));
            }
            if let Some(wb) = node.extras.get("warp_bend").and_then(Value::as_f64) {
                map.insert("warp_bend".to_string(), json!(wb));
            }
            if let Some(wh) = node.extras.get("warp_h_distort").and_then(Value::as_f64) {
                map.insert("warp_h_distort".to_string(), json!(wh));
            }
            if let Some(wv) = node.extras.get("warp_v_distort").and_then(Value::as_f64) {
                map.insert("warp_v_distort".to_string(), json!(wv));
            }
        }
    }
    val
}

fn easing_to_str(e: &EasingKind) -> &'static str {
    rona_base::presets::easing::label_key(e)
}

fn parse_easing_kind(s: &str) -> EasingKind {
    let trimmed = s.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("cubic_bezier(")
        .or_else(|| lower.strip_prefix("cubic-bezier("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let nums: Vec<f32> = inner
            .split(',')
            .filter_map(|part| part.trim().parse::<f32>().ok())
            .collect();
        if nums.len() == 4 {
            return EasingKind::CubicBezier([
                nums[0].clamp(0.0, 1.0),
                nums[1].clamp(-1.5, 2.5),
                nums[2].clamp(0.0, 1.0),
                nums[3].clamp(-1.5, 2.5),
            ]);
        }
    }
    rona_base::presets::easing::resolve(trimmed).unwrap_or_else(rona_base::presets::easing::ease_in_out)
}

fn easing_cubic_points(e: &EasingKind) -> Option<[f32; 4]> {
    match e {
        EasingKind::CubicBezier(pts) => Some(*pts),
        EasingKind::Linear => Some([0.0, 0.0, 1.0, 1.0]),
        _ => None,
    }
}

fn is_color_anim_prop(prop: &str) -> bool {
    matches!(
        prop,
        anim_prop::STYLE_FILL | anim_prop::STYLE_STROKE | anim_prop::STYLE_SHADOW_COLOR
    ) || prop.starts_with("style.fills.")
        || (prop.starts_with("style.strokes.") && prop.ends_with(".color"))
}

fn first_paint_color(paint: &Paint) -> Color {
    match paint {
        Paint::Solid(c) => c.clone(),
        Paint::LinearGradient { stops, .. } | Paint::RadialGradient { stops, .. } => stops
            .first()
            .map(|s| s.color.clone())
            .unwrap_or_else(|| Color::hex("#FFFFFF")),
        Paint::ConicGradient { stops, .. } => stops
            .first()
            .map(|s| s.color.clone())
            .unwrap_or_else(|| Color::hex("#FFFFFF")),
    }
}

fn read_node_color_prop_value(node: &Node, prop: &str) -> Color {
    if prop == anim_prop::STYLE_FILL {
        return node
            .style
            .fills
            .first()
            .map(|b| first_paint_color(b.fallback()))
            .unwrap_or_else(|| Color::hex("#FFFFFF"));
    }
    if prop == anim_prop::STYLE_STROKE {
        return node
            .style
            .strokes
            .first()
            .map(|s| first_paint_color(s.paint.fallback()))
            .unwrap_or_else(|| Color::hex("#FFFFFF"));
    }
    if prop == anim_prop::STYLE_SHADOW_COLOR {
        return node
            .style
            .shadows
            .first()
            .map(|s| s.color.fallback().clone())
            .unwrap_or_else(|| Color::hex("#000000"));
    }
    if let Some(rest) = prop.strip_prefix("style.fills.") {
        if let Ok(idx) = rest.parse::<usize>() {
            return node
                .style
                .fills
                .get(idx)
                .map(|b| first_paint_color(b.fallback()))
                .unwrap_or_else(|| Color::hex("#FFFFFF"));
        }
    }
    if let Some(rest) = prop.strip_prefix("style.strokes.") {
        if let Some(idx_s) = rest.strip_suffix(".color") {
            if let Ok(idx) = idx_s.parse::<usize>() {
                return node
                    .style
                    .strokes
                    .get(idx)
                    .map(|s| first_paint_color(s.paint.fallback()))
                    .unwrap_or_else(|| Color::hex("#FFFFFF"));
            }
        }
    }
    Color::hex("#FFFFFF")
}

fn toggle_single_color_prop_kf(
    node: &mut Node,
    prop: &str,
    clamped_t: f64,
    node_dur: f64,
    color: Color,
) {
    let has_near = node
        .anim
        .tracks
        .get(prop)
        .map(|tr| {
            tr.keyframes
                .iter()
                .any(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() <= 0.05)
        })
        .unwrap_or(false);
    if has_near {
        if let Some(tr) = node.anim.tracks.get_mut(prop) {
            tr.keyframes
                .retain(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() > 0.05);
        }
        node.anim.tracks.retain(|_, tr| !tr.keyframes.is_empty());
    } else {
        let tr = node.anim.tracks.entry(prop.to_string()).or_default();
        tr.keyframes.push(
            TrackKeyframe::new(clamped_t, rona_core::anim::AnimValue::Color(color))
                .with_easing(rona_base::presets::easing::ease_in_out()),
        );
        tr.keyframes.sort_by(|a, b| {
            a.resolved_time(node_dur)
                .total_cmp(&b.resolved_time(node_dur))
        });
    }
}

fn read_node_prop_value(node: &Node, prop: &str) -> f32 {
    if let Some(rest) = prop.strip_prefix("style.strokes.") {
        if let Some(idx_s) = rest.strip_suffix(".width") {
            if let Ok(idx) = idx_s.parse::<usize>() {
                return node.style.strokes.get(idx).map(|s| s.width).unwrap_or(0.0);
            }
        } else if let Some(idx_s) = rest.strip_suffix(".dash_offset") {
            if let Ok(idx) = idx_s.parse::<usize>() {
                return node
                    .style
                    .strokes
                    .get(idx)
                    .map(|s| s.dash.as_ref().map(|d| d.offset).unwrap_or(0.0))
                    .unwrap_or(0.0);
            }
        }
    }
    match prop {
        anim_prop::FRAME_X => match node.frame.x { Length::Px(v) => v, _ => 0.0 },
        anim_prop::FRAME_Y => match node.frame.y { Length::Px(v) => v, _ => 0.0 },
        anim_prop::FRAME_WIDTH => match node.frame.width.value { Length::Px(v) => v, _ => 0.0 },
        anim_prop::FRAME_HEIGHT => match node.frame.height.value { Length::Px(v) => v, _ => 0.0 },
        anim_prop::TRANSFORM_SCALE_X => node.transform.scale.x,
        anim_prop::TRANSFORM_SCALE_Y => node.transform.scale.y,
        anim_prop::TRANSFORM_ROTATION => node.transform.rotation,
        anim_prop::TRANSFORM_SKEW_X => node.transform.skew.x,
        anim_prop::TRANSFORM_SKEW_Y => node.transform.skew.y,
        anim_prop::TRANSFORM_ANCHOR_X => node.transform.anchor.x,
        anim_prop::TRANSFORM_ANCHOR_Y => node.transform.anchor.y,
        anim_prop::STYLE_OPACITY => node.style.opacity,
        anim_prop::STYLE_CORNER_RADIUS => node.style.corners.radius[0],
        anim_prop::STYLE_STROKE_WIDTH => node.style.strokes.first().map(|s| s.width).unwrap_or(0.0),
        anim_prop::STYLE_STROKE_DASH_OFFSET => node.style.strokes.first().map(|s| s.dash.as_ref().map(|d| d.offset).unwrap_or(0.0)).unwrap_or(0.0),
        anim_prop::STYLE_SHADOW_BLUR => node.style.shadows.first().map(|s| s.blur).unwrap_or(0.0),
        anim_prop::STYLE_SHADOW_OFFSET_X => node.style.shadows.first().map(|s| s.offset.x).unwrap_or(0.0),
        anim_prop::STYLE_SHADOW_OFFSET_Y => node.style.shadows.first().map(|s| s.offset.y).unwrap_or(0.0),
        anim_prop::STYLE_CROP_LEFT => node.style.crop.map(|c| c.left).unwrap_or(0.0),
        anim_prop::STYLE_CROP_TOP => node.style.crop.map(|c| c.top).unwrap_or(0.0),
        anim_prop::STYLE_CROP_RIGHT => node.style.crop.map(|c| c.right).unwrap_or(0.0),
        anim_prop::STYLE_CROP_BOTTOM => node.style.crop.map(|c| c.bottom).unwrap_or(0.0),
        anim_prop::STYLE_WARP_INTENSITY => node.style.warp.as_ref().map(|w| *w.intensity.fallback()).unwrap_or(0.0),
        anim_prop::LAYOUT_GAP_X => node.layout.as_ref().map(|l| l.gap.x).unwrap_or(0.0),
        anim_prop::LAYOUT_GAP_Y => node.layout.as_ref().map(|l| l.gap.y).unwrap_or(0.0),
        anim_prop::AUDIO_VOLUME => node.audio.volume,
        anim_prop::AUDIO_PAN => node.audio.pan,
        anim_prop::MEDIA_SPEED => match &node.content {
            Content::Video { speed, .. } | Content::Audio { speed, .. } => *speed as f32,
            _ => 1.0,
        },
        anim_prop::PATH_TRIM_START => match &node.content {
            Content::Shape { geometry: ShapeGeometry::Path { trim_start, .. }, .. } => *trim_start,
            _ => 0.0,
        },
        anim_prop::PATH_TRIM_END => match &node.content {
            Content::Shape { geometry: ShapeGeometry::Path { trim_end, .. }, .. } => *trim_end,
            _ => 1.0,
        },
        anim_prop::PATH_TRIM_OFFSET => match &node.content {
            Content::Shape { geometry: ShapeGeometry::Path { trim_offset, .. }, .. } => *trim_offset,
            _ => 0.0,
        },
        anim_prop::SHAPE_MORPH_PROGRESS => node.content.shape_morph().map(|m| m.progress).unwrap_or(0.0),
        anim_prop::POLYGON_INNER_RADIUS => match &node.content {
            Content::Shape { geometry: ShapeGeometry::Polygon { inner_radius, .. }, .. } => inner_radius.unwrap_or(0.5),
            _ => 0.5,
        },
        anim_prop::POLYGON_CORNER_ROUNDING => match &node.content {
            Content::Shape { geometry: ShapeGeometry::Polygon { corner_rounding, .. }, .. } => *corner_rounding,
            _ => 0.0,
        },
        anim_prop::TEXT_FONT_SIZE => match &node.content {
            Content::Text(doc) => doc.font_size,
            _ => 0.0,
        },
        anim_prop::TEXT_LETTER_SPACING => match &node.content {
            Content::Text(doc) => doc.letter_spacing,
            _ => 0.0,
        },
        anim_prop::TEXT_REVEAL => match &node.content {
            Content::Text(_) => 1.0,
            _ => 1.0,
        },
        anim_prop::TEXT_PATH_OFFSET => match &node.content {
            Content::Text(doc) => doc.path.as_ref().map(|p| *p.start_offset.fallback()).unwrap_or(0.0),
            _ => 0.0,
        },
        anim_prop::TEXT_PATH_BASELINE_OFFSET => match &node.content {
            Content::Text(doc) => doc.path.as_ref().map(|p| *p.baseline_offset.fallback()).unwrap_or(0.0),
            _ => 0.0,
        },
        _ => 0.0,
    }
}

fn toggle_single_prop_kf(node: &mut Node, prop: &str, clamped_t: f64, node_dur: f64, val: f32) {
    let has_near = node
        .anim
        .tracks
        .get(prop)
        .map(|tr| {
            tr.keyframes
                .iter()
                .any(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() <= 0.05)
        })
        .unwrap_or(false);
    if has_near {
        if let Some(tr) = node.anim.tracks.get_mut(prop) {
            tr.keyframes
                .retain(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() > 0.05);
        }
        node.anim.tracks.retain(|_, tr| !tr.keyframes.is_empty());
    } else {
        let tr = node.anim.tracks.entry(prop.to_string()).or_default();
        tr.keyframes.push(
            TrackKeyframe::new(clamped_t, val)
                .with_easing(rona_base::presets::easing::ease_in_out()),
        );
        tr.keyframes.sort_by(|a, b| {
            a.resolved_time(node_dur)
                .total_cmp(&b.resolved_time(node_dur))
        });
    }
}

fn upsert_if_keyframed(node: &mut Node, prop: &str, clamped_t: f64, node_dur: f64, val: f32) {
    let Some(tr) = node.anim.tracks.get_mut(prop) else {
        return;
    };
    if tr.keyframes.is_empty() {
        return;
    }
    if let Some(existing) = tr
        .keyframes
        .iter_mut()
        .find(|kf| (kf.resolved_time(node_dur) - clamped_t).abs() <= 0.05)
    {
        existing.value = rona_core::anim::AnimValue::Float(val);
    } else {
        tr.keyframes.push(
            TrackKeyframe::new(clamped_t, val)
                .with_easing(rona_base::presets::easing::ease_in_out()),
        );
        tr.keyframes.sort_by(|a, b| {
            a.resolved_time(node_dur)
                .total_cmp(&b.resolved_time(node_dur))
        });
    }
}

fn collect_prop_keyframe_times(node: &Node, parent_dur: f64) -> Value {
    let dur = node.timing.duration.unwrap_or(parent_dur).max(0.05);
    let mut map = serde_json::Map::new();
    for (path, tr) in &node.anim.tracks {
        if tr.keyframes.is_empty() {
            continue;
        }
        let mut times: Vec<f64> = tr
            .keyframes
            .iter()
            .map(|kf| kf.resolved_time(dur).max(0.0))
            .collect();
        times.sort_by(|a, b| a.total_cmp(b));
        map.insert(path.clone(), json!(times));
    }
    Value::Object(map)
}

fn collect_keyframe_summaries(node: &Node, parent_dur: f64) -> Vec<Value> {
    let dur = node.timing.duration.unwrap_or(parent_dur).max(0.05);
    let mut raw: Vec<(f64, &'static str, Option<[f32; 4]>)> = Vec::new();
    for tr in node.anim.tracks.values() {
        for kf in &tr.keyframes {
            raw.push((
                kf.resolved_time(dur).max(0.0),
                easing_to_str(&kf.easing),
                easing_cubic_points(&kf.easing),
            ));
        }
    }
    raw.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, &'static str, Option<[f32; 4]>)> = Vec::new();
    for (t, ease, pts) in raw {
        if let Some(last) = merged.last() {
            if (last.0 - t).abs() <= 0.02 {
                continue;
            }
        }
        merged.push((t, ease, pts));
    }
    merged
        .into_iter()
        .map(|(t, ease, pts)| json!({ "time": t, "easing": ease, "points": pts }))
        .collect()
}

fn find_node_abs_start(node: &Node, target: Uuid, acc_start: f64) -> Option<f64> {
    for child in &node.children {
        let child_abs = acc_start + child.timing.start.max(0.0);
        if child.id == target {
            return Some(child_abs);
        }
        if let Some(hit) = find_node_abs_start(child, target, child_abs) {
            return Some(hit);
        }
    }
    None
}

/// Jika klip anak di dalam grup diperpanjang/digeser melewati durasi grup induknya,
/// perluas durasi grup induk agar klip anak tidak terpotong saat render.
fn expand_parent_groups_for_node(node: &mut Node, target: Uuid, is_root: bool) -> bool {
    let mut contains_target = false;
    for child in &mut node.children {
        if child.id == target || expand_parent_groups_for_node(child, target, false) {
            contains_target = true;
        }
    }
    if contains_target && !is_root {
        let mut max_child_end = 0.0_f64;
        for child in &node.children {
            if let Some(end) = child.effective_duration() {
                max_child_end = max_child_end.max(end);
            }
        }
        if max_child_end > 0.0 {
            let cur_dur = node.timing.duration.unwrap_or(0.0);
            if max_child_end > cur_dur {
                node.timing.duration = Some(max_child_end.max(0.05));
            }
        }
    }
    contains_target
}

pub fn find_node_mut(node: &mut Node, id: Uuid) -> Option<&mut Node> {
    if node.id == id {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(hit) = find_node_mut(child, id) {
            return Some(hit);
        }
    }
    None
}

pub fn remove_nodes(node: &mut Node, ids: &[Uuid]) {
    node.children.retain(|c| !ids.contains(&c.id));
    for child in &mut node.children {
        remove_nodes(child, ids);
    }
}

pub fn find_node_ref(node: &Node, id: Uuid) -> Option<&Node> {
    if node.id == id {
        return Some(node);
    }
    for ch in &node.children {
        if let Some(found) = find_node_ref(ch, id) {
            return Some(found);
        }
    }
    None
}

pub fn find_node_exists(root: &Node, target: Uuid) -> bool {
    if root.id == target {
        return true;
    }
    root.children.iter().any(|c| find_node_exists(c, target))
}

fn find_parent_id(parent: &Node, target: Uuid) -> Option<Uuid> {
    for ch in &parent.children {
        if ch.id == target {
            return None;
        }
        if let Some(pid) = find_parent_id_inner(ch, target) {
            return Some(pid);
        }
    }
    None
}

fn find_parent_id_inner(node: &Node, target: Uuid) -> Option<Uuid> {
    for ch in &node.children {
        if ch.id == target {
            return Some(node.id);
        }
        if let Some(pid) = find_parent_id_inner(ch, target) {
            return Some(pid);
        }
    }
    None
}


fn take_node_by_id(parent: &mut Node, target: Uuid) -> Option<Node> {
    if let Some(pos) = parent.children.iter().position(|c| c.id == target) {
        return Some(parent.children.remove(pos));
    }
    for ch in &mut parent.children {
        if let Some(found) = take_node_by_id(ch, target) {
            return Some(found);
        }
    }
    None
}

fn find_transition_for_pair(node: &Node, aid: Uuid, bid: Uuid) -> Option<Uuid> {
    if let Content::Transition(ref tr) = node.content {
        if tr.target_a == Some(aid) && tr.target_b == Some(bid) {
            return Some(node.id);
        }
    }
    for ch in &node.children {
        if let Some(found) = find_transition_for_pair(ch, aid, bid) {
            return Some(found);
        }
    }
    None
}

/// Menjaga posisi waktu (`start`) dan `frame.z` setiap node `Content::Transition`
/// tetap terpusat di titik sambungan (`clip_b.timing.start`) serta selevel dengan Z klip targetnya.
fn sync_transitions_in_tree(root: &mut Node) {
    let mut updates: Vec<(Uuid, f64, i32)> = Vec::new();
    collect_transition_updates(root, root, &mut updates);
    for (tr_id, next_start, next_z) in updates {
        if let Some(tr_node) = root.find_mut(tr_id) {
            tr_node.timing.start = next_start;
            tr_node.frame.z = next_z;
        }
    }
}

fn collect_transition_updates(root: &Node, cur: &Node, out: &mut Vec<(Uuid, f64, i32)>) {
    if let Content::Transition(ref spec) = cur.content {
        if let (Some(aid), Some(bid)) = (spec.target_a, spec.target_b) {
            if let (Some(clip_a), Some(clip_b)) = (find_node_ref(root, aid), find_node_ref(root, bid)) {
                let dur = cur.timing.duration.unwrap_or(0.6).max(0.1);
                let cut_time = clip_b.timing.start.max(0.0);
                let next_start = (cut_time - dur * 0.5).max(0.0);
                let next_z = clip_a.frame.z.max(clip_b.frame.z);
                out.push((cur.id, next_start, next_z));
            }
        }
    }
    for ch in &cur.children {
        collect_transition_updates(root, ch, out);
    }
}

pub fn clone_node_with_new_ids(node: &Node) -> Node {
    let mut c = node.clone();
    c.id = Uuid::new_v4();
    c.children = node.children.iter().map(clone_node_with_new_ids).collect();
    c
}


pub fn parse_hex_rgba_srgb(hex: &str) -> [f32; 4] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() >= 6 {
        let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(14) as f32 / 255.0;
        let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(19) as f32 / 255.0;
        let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(31) as f32 / 255.0;
        return [r, g, b, 1.0];
    }
    [14.0 / 255.0, 19.0 / 255.0, 31.0 / 255.0, 1.0]
}


pub fn blend_mode_to_str(bm: BlendMode) -> &'static str {
    match bm {
        BlendMode::Normal => "normal",
        BlendMode::Multiply => "multiply",
        BlendMode::Screen => "screen",
        BlendMode::Overlay => "overlay",
        BlendMode::Darken => "darken",
        BlendMode::Lighten => "lighten",
        BlendMode::ColorDodge => "color_dodge",
        BlendMode::ColorBurn => "color_burn",
        BlendMode::HardLight => "hard_light",
        BlendMode::SoftLight => "soft_light",
        BlendMode::Difference => "difference",
        BlendMode::Exclusion => "exclusion",
        BlendMode::Hue => "hue",
        BlendMode::Saturation => "saturation",
        BlendMode::Color => "color",
        BlendMode::Luminosity => "luminosity",
        BlendMode::PlusLighter => "plus_lighter",
    }
}

pub fn parse_blend_mode(s: &str) -> BlendMode {
    match s.trim().to_ascii_lowercase().as_str() {
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "overlay" => BlendMode::Overlay,
        "darken" => BlendMode::Darken,
        "lighten" => BlendMode::Lighten,
        "color_dodge" => BlendMode::ColorDodge,
        "color_burn" => BlendMode::ColorBurn,
        "hard_light" => BlendMode::HardLight,
        "soft_light" => BlendMode::SoftLight,
        "difference" => BlendMode::Difference,
        "exclusion" => BlendMode::Exclusion,
        "hue" => BlendMode::Hue,
        "saturation" => BlendMode::Saturation,
        "color" => BlendMode::Color,
        "luminosity" => BlendMode::Luminosity,
        "plus_lighter" => BlendMode::PlusLighter,
        _ => BlendMode::Normal,
    }
}

#[cfg(test)]
mod transition_tests {
    use super::*;
    use rona_core::{evaluate_scene, EvalContext, ShapeGeometry};

    #[test]
    fn upsert_transition_inherits_reel_clip_z_and_renders_above_clips() {
        let mut studio = StudioCore::new_reel();
        let mut clip_a = Node::new("ClipA", Content::shape(ShapeGeometry::Rect))
            .with_frame(Frame::full())
            .with_timing(0.0, Some(3.0));
        clip_a.frame.z = 1000;
        clip_a.role = Some("reel_track_video".to_string());
        let aid = clip_a.id;

        let mut clip_b = Node::new("ClipB", Content::shape(ShapeGeometry::Rect))
            .with_frame(Frame::full())
            .with_timing(3.0, Some(3.0));
        clip_b.frame.z = 1000;
        clip_b.role = Some("reel_track_video".to_string());
        let bid = clip_b.id;

        studio.session.scene.root.children.clear();
        studio.session.scene.root.children.push(clip_a);
        studio.session.scene.root.children.push(clip_b);

        let tid = studio
            .upsert_transition(&aid.to_string(), &bid.to_string(), "base:wipe", Some(0.6))
            .expect("upsert_transition harus berhasil");

        let tr_node = studio
            .session
            .scene
            .root
            .find(tid)
            .expect("node transisi harus ada");
        assert_eq!(tr_node.frame.z, 1000);
        assert_eq!(tr_node.role.as_deref(), Some("reel_track_video"));

        // Pastikan pada waktu transisi (3.0s) item Transisi tidak tertimpa di bawah ClipB di RenderPlan.
        let plan = evaluate_scene(&studio.session.scene, 3.0, &EvalContext::default());
        let pos_b = plan.items.iter().position(|it| it.node_id == bid).unwrap();
        let pos_tr = plan.items.iter().position(|it| it.node_id == tid).unwrap();
        assert!(pos_tr > pos_b, "Transisi harus berada setelah/di atas klip target pada RenderPlan");

        // Pastikan patch arah transisi mengisi parameter `direction_deg` sesuai manifest rona-base.
        studio
            .update_node(
                &tid.to_string(),
                &serde_json::json!({ "transition_direction": 90.0 }),
            )
            .expect("update_node transition_direction harus berhasil");
        let tr_after = studio.session.scene.root.find(tid).unwrap();
        if let Content::Transition(ref spec) = tr_after.content {
            assert_eq!(
                spec.params.get("direction_deg").and_then(|b| b.fallback().as_f32()),
                Some(90.0)
            );
        } else {
            panic!("Harus berupa Content::Transition");
        }
    }
}


fn collect_track_point_nodes<'a>(
    node: &'a Node,
    parent_abs_start: f64,
    out: &mut Vec<(&'a Node, Uuid, f64)>,
) {
    let node_abs_start = parent_abs_start + node.timing.start;
    for child in &node.children {
        if child.role.as_deref() == Some("track_point") {
            out.push((child, node.id, node_abs_start));
        } else {
            collect_track_point_nodes(child, node_abs_start, out);
        }
    }
}

fn track_node_to_motion_track(
    tp: &Node,
    source_node_id: Uuid,
    parent_abs_start: f64,
    sw: f32,
    sh: f32,
) -> rona_core::MotionTrack {
    let cx = tp.frame.x.resolve(sw).unwrap_or(0.0) / sw;
    let cy = tp.frame.y.resolve(sh).unwrap_or(0.0) / sh;
    let hw = (tp.frame.width.resolve(sw, sw) / sw).max(0.001) * 0.5;
    let hh = (tp.frame.height.resolve(sh, sh) / sh).max(0.001) * 0.5;
    let reference_quad = rona_core::PlanarQuad {
        tl: [cx - hw, cy - hh],
        tr: [cx + hw, cy - hh],
        br: [cx + hw, cy + hh],
        bl: [cx - hw, cy + hh],
    };
    let reference_time = tp
        .extras
        .get("reference_time")
        .and_then(Value::as_f64)
        .unwrap_or(parent_abs_start);
    let avg_conf = tp
        .extras
        .get("avg_confidence")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(1.0);
    let attached_target_ids: Vec<Uuid> = tp
        .extras
        .get("attached_target_ids")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
                .collect()
        })
        .unwrap_or_default();

    let mut samples = Vec::new();
    if let Some(tx) = tp.anim.tracks.get(anim_prop::FRAME_X) {
        let ty = tp.anim.tracks.get(anim_prop::FRAME_Y);
        let tsx = tp.anim.tracks.get(anim_prop::TRANSFORM_SCALE_X);
        let tsy = tp.anim.tracks.get(anim_prop::TRANSFORM_SCALE_Y);
        let trot = tp.anim.tracks.get(anim_prop::TRANSFORM_ROTATION);
        for (idx, kf) in tx.keyframes.iter().enumerate() {
            let local_t = kf.time;
            let scx = kf.value.as_f32().unwrap_or(cx * sw) / sw;
            let scy = ty
                .and_then(|t| t.keyframes.get(idx))
                .and_then(|k| k.value.as_f32())
                .map(|v| v / sh)
                .unwrap_or(cy);
            let sx = tsx
                .and_then(|t| t.keyframes.get(idx))
                .and_then(|k| k.value.as_f32())
                .unwrap_or(1.0);
            let sy = tsy
                .and_then(|t| t.keyframes.get(idx))
                .and_then(|k| k.value.as_f32())
                .unwrap_or(1.0);
            let rot_deg = trot
                .and_then(|t| t.keyframes.get(idx))
                .and_then(|k| k.value.as_f32())
                .unwrap_or(0.0);
            let shw = hw * sx;
            let shh = hh * sy;
            let rad = rot_deg.to_radians();
            let (sin_r, cos_r) = rad.sin_cos();
            let rot_pt = |dx: f32, dy: f32| -> [f32; 2] {
                [scx + dx * cos_r - dy * sin_r, scy + dx * sin_r + dy * cos_r]
            };
            let quad = rona_core::PlanarQuad {
                tl: rot_pt(-shw, -shh),
                tr: rot_pt(shw, -shh),
                br: rot_pt(shw, shh),
                bl: rot_pt(-shw, shh),
            };
            samples.push(rona_core::TrackSample {
                time: parent_abs_start + local_t,
                quad,
                center: [scx, scy],
                scale: [sx, sy],
                rotation_deg: rot_deg,
                confidence: avg_conf,
            });
        }
    }

    rona_core::MotionTrack {
        id: tp.id,
        name: tp.name.clone(),
        source_node_id,
        mode: rona_core::TrackMode::Point2D,
        reference_time,
        reference_quad,
        samples,
        attached_target_ids,
    }
}

fn write_motion_track_to_node(
    tp: &mut Node,
    track: &rona_core::MotionTrack,
    parent_abs_start: f64,
    sw: f32,
    sh: f32,
) {
    let ref_center = track.reference_quad.center();
    tp.name = track.name.clone();
    tp.role = Some("track_point".to_string());
    tp.frame.x = Length::Px(ref_center[0] * sw);
    tp.frame.y = Length::Px(ref_center[1] * sh);
    tp.frame.width = SizeSpec::px((track.reference_quad.avg_width() * sw).max(1.0));
    tp.frame.height = SizeSpec::px((track.reference_quad.avg_height() * sh).max(1.0));
    tp.extras
        .insert("reference_time".to_string(), json!(track.reference_time));
    let avg_conf = if track.samples.is_empty() {
        0.0
    } else {
        track.samples.iter().map(|s| s.confidence).sum::<f32>() / track.samples.len() as f32
    };
    tp.extras
        .insert("avg_confidence".to_string(), json!(avg_conf));
    tp.extras.insert(
        "attached_target_ids".to_string(),
        json!(track
            .attached_target_ids
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()),
    );

    if !track.samples.is_empty() {
        let mut tx = rona_core::Track::new();
        let mut ty = rona_core::Track::new();
        let mut tsx = rona_core::Track::new();
        let mut tsy = rona_core::Track::new();
        let mut trot = rona_core::Track::new();
        for s in &track.samples {
            let local_t = (s.time - parent_abs_start).max(0.0);
            tx.keyframes.push(TrackKeyframe::new(local_t, s.center[0] * sw));
            ty.keyframes.push(TrackKeyframe::new(local_t, s.center[1] * sh));
            tsx.keyframes.push(TrackKeyframe::new(local_t, s.scale[0]));
            tsy.keyframes.push(TrackKeyframe::new(local_t, s.scale[1]));
            trot.keyframes
                .push(TrackKeyframe::new(local_t, s.rotation_deg));
        }
        tp.anim.tracks.insert(anim_prop::FRAME_X.to_string(), tx);
        tp.anim.tracks.insert(anim_prop::FRAME_Y.to_string(), ty);
        tp.anim
            .tracks
            .insert(anim_prop::TRANSFORM_SCALE_X.to_string(), tsx);
        tp.anim
            .tracks
            .insert(anim_prop::TRANSFORM_SCALE_Y.to_string(), tsy);
        tp.anim
            .tracks
            .insert(anim_prop::TRANSFORM_ROTATION.to_string(), trot);
    } else {
        tp.anim.tracks.remove(anim_prop::FRAME_X);
        tp.anim.tracks.remove(anim_prop::FRAME_Y);
        tp.anim.tracks.remove(anim_prop::TRANSFORM_SCALE_X);
        tp.anim.tracks.remove(anim_prop::TRANSFORM_SCALE_Y);
        tp.anim.tracks.remove(anim_prop::TRANSFORM_ROTATION);
    }
}

#[cfg(test)]
mod multipage_studio_tests {
    use super::*;

    #[test]
    fn multipage_add_switch_duplicate_rename_delete_and_undo() {
        let mut studio = StudioCore::new_forma();
        // Initially synthesized as 1 page in snapshot
        let snap0 = studio.snapshot_with_meta(StudioSnapshotMeta::default());
        assert_eq!(snap0["pages"].as_array().unwrap().len(), 1);
        assert_eq!(snap0["active_page_index"], 0);

        // Cannot delete last page
        assert!(studio.delete_page(0).is_err());

        // Add unique marker layer on Page 1
        let p1_node = Node::empty("P1 Marker");
        let p1_node_id = p1_node.id;
        studio.session.scene.root.children.clear();
        studio.session.scene.root.children.push(p1_node);

        // Add blank Page 2 (1920x1080) -> both pages are Group Nodes with role == "page"
        let idx2 = studio.add_page(Some("Banner".to_string()), Some(1920), Some(1080), false);
        assert_eq!(idx2, 1);
        assert_eq!(studio.session.scene.page_nodes().len(), 2);
        assert_eq!(studio.session.scene.active_page_index(), 1);
        assert_eq!(studio.session.scene.width, 1920);
        assert_eq!(studio.session.scene.height, 1080);
        assert!(studio.session.scene.active_page_node().children.is_empty());

        // Add unique marker layer on Page 2
        let p2_node = Node::empty("P2 Only");
        let p2_node_id = p2_node.id;
        studio
            .session
            .scene
            .active_page_node_mut()
            .children
            .push(p2_node);

        // Switch back to Page 1 -> layers stay isolated inside each page Group Node
        studio.select_page(0).expect("select page 0");
        assert_eq!(studio.session.scene.width, 1080);
        assert_eq!(studio.session.scene.active_page_node().children.len(), 1);
        assert_eq!(studio.session.scene.active_page_node().children[0].id, p1_node_id);

        // Duplicate Page 1 -> independent UUIDs
        let dup_idx = studio.duplicate_page(0).expect("duplicate page 0");
        assert_eq!(dup_idx, 1);
        assert_eq!(studio.session.scene.page_nodes().len(), 3);
        assert_eq!(studio.session.scene.active_page_node().children.len(), 1);
        assert_ne!(studio.session.scene.active_page_node().children[0].id, p1_node_id);

        // Rename duplicated page
        studio
            .rename_page(1, "Cover Alt".to_string())
            .expect("rename page 1");
        assert_eq!(studio.session.scene.page_nodes()[1].name, "Cover Alt");

        // Move Banner (now at index 2) to index 0
        studio.move_page(2, 0).expect("move page 2 -> 0");
        assert_eq!(studio.session.scene.page_nodes()[0].name, "Banner");
        assert_eq!(studio.session.scene.active_page_index(), 2);

        // Export JSON stores pages purely as .page Group Nodes in root.children
        let json_str = studio.export_scene_json().expect("export_scene_json");
        let parsed: Value = serde_json::from_str(&json_str).expect("parse exported json");
        assert!(parsed["scene"].get("pages").is_none());
        let root_children = parsed["scene"]["root"]["children"].as_array().unwrap();
        assert_eq!(root_children.len(), 3);
        assert_eq!(root_children[0]["role"], "page");
        assert_eq!(root_children[0]["children"][0]["id"], p2_node_id.to_string());

        // Delete Banner at index 0
        let next_active = studio.delete_page(0).expect("delete page 0");
        assert_eq!(studio.session.scene.page_nodes().len(), 2);
        assert_eq!(next_active, 1);

        // Undo restores Banner
        studio.undo().expect("undo delete_page");
        assert_eq!(studio.session.scene.page_nodes().len(), 3);
        assert_eq!(studio.session.scene.page_nodes()[0].name, "Banner");

        // Redo deletes Banner again
        studio.redo().expect("redo delete_page");
        assert_eq!(studio.session.scene.page_nodes().len(), 2);
    }

    #[test]
    fn track_point_syncs_dom_child_node_lifecycle() {
        let mut studio = StudioCore::new_forma();
        let mut video = Node::new(
            "Main Clip",
            Content::Video {
                src: Bindable::Static(String::new()),
                asset_id: Some(Uuid::new_v4()),
                in_point: 0.0,
                speed: 1.0,
                reversed: false,
                loop_media: false,
                fit: MediaFit::Cover,
                freeze_frame: None,
            },
        );
        video.timing.start = 1.0;
        let video_id = video.id;
        studio.session.scene.root.children.push(video);

        // 1. Create Track Point -> child node exists under video with role == "track_point"
        let tp_id = studio
            .create_motion_track(video_id, rona_core::TrackMode::Point2D, Some("Eye".into()))
            .expect("create_motion_track");
        let tp_node = studio
            .session
            .scene
            .find_node(tp_id)
            .expect("track point child node should exist in DOM tree");
        assert_eq!(tp_node.name, "Eye");
        assert_eq!(tp_node.role.as_deref(), Some("track_point"));

        // 2. Set samples -> keyframes populated in local time (s.time - parent_start)
        let q0 = rona_core::PlanarQuad::default_centered();
        let mut q1 = q0;
        for pt in [&mut q1.tl, &mut q1.tr, &mut q1.br, &mut q1.bl] { pt[0] += 0.1; pt[1] -= 0.05; }
        studio
            .set_motion_track_samples(
                tp_id,
                vec![
                    rona_core::TrackSample {
                        time: 1.0,
                        quad: q0,
                        center: q0.center(),
                        scale: [1.0, 1.0],
                        rotation_deg: 0.0,
                        confidence: 0.99,
                    },
                    rona_core::TrackSample {
                        time: 2.0,
                        quad: q1,
                        center: q1.center(),
                        scale: [1.0, 1.0],
                        rotation_deg: 0.0,
                        confidence: 0.98,
                    },
                ],
            )
            .expect("set_motion_track_samples");
        let tp_node = studio.session.scene.find_node(tp_id).unwrap();
        let tx = tp_node.anim.tracks.get(anim_prop::FRAME_X).expect("frame.x keyframes");
        assert_eq!(tx.keyframes.len(), 2);
        assert!((tx.keyframes[0].time - 0.0).abs() < 1e-6);
        assert!((tx.keyframes[1].time - 1.0).abs() < 1e-6);

        // 3. Rename via patch_node -> single source of truth on the .track_point Node
        studio
            .update_node(&tp_id.to_string(), &json!({ "name": "LeftEye" }))
            .expect("patch_node rename");
        assert_eq!(studio.get_motion_track_spec(tp_id).unwrap().name, "LeftEye");

        // 4. Delete Track Point -> removes DOM child node (and therefore the track)
        studio.delete_motion_track(tp_id).expect("delete_motion_track");
        assert!(studio.get_motion_track_spec(tp_id).is_none());
        assert!(studio.session.scene.find_node(tp_id).is_none());
    }

    #[test]
    fn toggle_prop_keyframe_supports_extended_float_and_color_props() {
        let mut studio = StudioCore::new_forma();
        let mut rect = Node::new("MorphBox", Content::shape(ShapeGeometry::Rect));
        rect.style.fills.push(Bindable::Static(Paint::solid("#3B82F6")));
        rect.style.strokes.push(StrokeSpec::solid("#FFFFFF", 4.0));
        rect.style.strokes[0].dash = Some(rona_core::DashSpec { pattern: vec![8.0, 4.0], offset: 12.0 });
        let rect_id = rect.id;
        studio.session.scene.root.children.push(rect);

        studio
            .toggle_prop_keyframe(&rect_id.to_string(), anim_prop::STYLE_FILL, None)
            .expect("toggle style.fill");
        studio
            .toggle_prop_keyframe(&rect_id.to_string(), anim_prop::STYLE_STROKE, None)
            .expect("toggle style.stroke");
        studio
            .toggle_prop_keyframe(
                &rect_id.to_string(),
                anim_prop::STYLE_STROKE_DASH_OFFSET,
                None,
            )
            .expect("toggle style.stroke_dash_offset");

        let n = studio.session.scene.find_node(rect_id).unwrap();
        assert!(matches!(
            n.anim.tracks.get(anim_prop::STYLE_FILL).unwrap().keyframes[0].value,
            rona_core::anim::AnimValue::Color(_)
        ));
        assert!(matches!(
            n.anim.tracks.get(anim_prop::STYLE_STROKE).unwrap().keyframes[0].value,
            rona_core::anim::AnimValue::Color(_)
        ));
        assert_eq!(
            n.anim
                .tracks
                .get(anim_prop::STYLE_STROKE_DASH_OFFSET)
                .unwrap()
                .keyframes[0]
                .value
                .as_f32(),
            Some(12.0)
        );
    }
}
