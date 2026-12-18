use crate::theme;
use egui::{Color32, ColorImage, CornerRadius, RichText, TextureHandle, TextureOptions, Vec2};
use rona_core::{FontSpec, TextAlign};
use rona_files::DEFAULT_FONT_FAMILIES;
use rona_render::{FontRegistry, TextStyleSpec};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{mpsc, Mutex, OnceLock};

struct FontPreviewRequest {
    key: String,
    label: String,
    family: String,
    custom_path: Option<String>,
    ctx: egui::Context,
}

struct FontPreviewResult {
    key: String,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

struct FontPreviewManager {
    tx: mpsc::Sender<FontPreviewRequest>,
    rx: mpsc::Receiver<FontPreviewResult>,
    textures: HashMap<String, TextureHandle>,
    in_flight: HashSet<String>,
}

fn preview_cache_dir() -> PathBuf {
    rona_core::default_rona_dir()
        .join("cache")
        .join("font_previews")
}

fn preview_cache_path(key: &str) -> PathBuf {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    preview_cache_dir().join(format!("{:016x}.raw", hasher.finish()))
}

fn read_disk_preview(key: &str) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = std::fs::read(preview_cache_path(key)).ok()?;
    if bytes.len() < 8 {
        return None;
    }
    let w = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    let h = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w == 0 || h == 0 || w > 512 || h > 128 || bytes.len() != 8 + expected {
        return None;
    }
    Some((w, h, bytes[8..].to_vec()))
}

fn write_disk_preview(key: &str, w: u32, h: u32, rgba: &[u8]) {
    let dir = preview_cache_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(rgba);
    let _ = std::fs::write(preview_cache_path(key), out);
}

fn crop_preview_rgba(w: u32, h: u32, rgba: Vec<u8>, max_w: u32, max_h: u32) -> (u32, u32, Vec<u8>) {
    let cw = w.min(max_w).max(1);
    let ch = h.min(max_h).max(1);
    if cw == w && ch == h {
        return (w, h, rgba);
    }
    let mut out = vec![0u8; (cw as usize) * (ch as usize) * 4];
    for y in 0..ch as usize {
        let src_off = y * (w as usize) * 4;
        let dst_off = y * (cw as usize) * 4;
        let len = (cw as usize) * 4;
        out[dst_off..dst_off + len].copy_from_slice(&rgba[src_off..src_off + len]);
    }
    (cw, ch, out)
}

impl FontPreviewManager {
    fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<FontPreviewRequest>();
        let (res_tx, res_rx) = mpsc::channel::<FontPreviewResult>();

        let _ = std::thread::Builder::new()
            .name("rona-font-preview".to_string())
            .spawn(move || {
                let mut registry: Option<FontRegistry> = None;
                let mut loaded_custom: HashSet<String> = HashSet::new();

                while let Ok(req) = req_rx.recv() {
                    if let Some((w, h, rgba)) = read_disk_preview(&req.key) {
                        let _ = res_tx.send(FontPreviewResult {
                            key: req.key,
                            width: w,
                            height: h,
                            rgba,
                        });
                        req.ctx.request_repaint();
                        continue;
                    }

                    let reg = registry.get_or_insert_with(FontRegistry::new);
                    if let Some(path) = &req.custom_path {
                        if loaded_custom.insert(req.key.clone()) {
                            if let Ok(bytes) = std::fs::read(path) {
                                reg.load_font_bytes(&bytes);
                            }
                        }
                    }

                    let spec = TextStyleSpec {
                        text: &req.label,
                        font_family: &req.family,
                        font_size: 24.0,
                        line_height: 1.25,
                        font_weight: 400,
                        italic: false,
                        align: TextAlign::Left,
                        wrap_width: None,
                        color_rgba: [255, 255, 255, 255],
                    };
                    let (rw, rh, rgba, _) = reg.render_text_rgba(&spec, 4.0, 2.0);
                    let (w, h, cropped) = crop_preview_rgba(rw, rh, rgba, 360, 48);
                    if req.custom_path.is_none() {
                        write_disk_preview(&req.key, w, h, &cropped);
                    }
                    let _ = res_tx.send(FontPreviewResult {
                        key: req.key,
                        width: w,
                        height: h,
                        rgba: cropped,
                    });
                    req.ctx.request_repaint();
                }
            });

        Self {
            tx: req_tx,
            rx: res_rx,
            textures: HashMap::new(),
            in_flight: HashSet::new(),
        }
    }

    fn drain_ready(&mut self, ctx: &egui::Context) {
        while let Ok(res) = self.rx.try_recv() {
            self.in_flight.remove(&res.key);
            if res.width > 0 && res.height > 0 {
                let image = ColorImage::from_rgba_unmultiplied(
                    [res.width as usize, res.height as usize],
                    &res.rgba,
                );
                let tex = ctx.load_texture(
                    format!("font_prev_{}", res.key),
                    image,
                    TextureOptions::LINEAR,
                );
                self.textures.insert(res.key, tex);
            }
        }
    }

    fn get_or_request(
        &mut self,
        ctx: &egui::Context,
        label: &str,
        family: &str,
        custom_path: Option<&str>,
    ) -> Option<TextureHandle> {
        let key = if custom_path.is_some() {
            format!("proj:{family}:{label}")
        } else {
            format!("sys:{family}:{label}")
        };
        if let Some(tex) = self.textures.get(&key) {
            return Some(tex.clone());
        }
        if self.in_flight.insert(key.clone()) {
            let _ = self.tx.send(FontPreviewRequest {
                key,
                label: label.to_string(),
                family: family.to_string(),
                custom_path: custom_path.map(|s| s.to_string()),
                ctx: ctx.clone(),
            });
        }
        None
    }
}

fn preview_manager() -> &'static Mutex<FontPreviewManager> {
    static MANAGER: OnceLock<Mutex<FontPreviewManager>> = OnceLock::new();
    MANAGER.get_or_init(|| Mutex::new(FontPreviewManager::new()))
}

struct FontPickerEntry<'a> {
    label: &'a str,
    value: &'a str,
    custom_path: Option<&'a str>,
}

/// Pemilih keluarga font dengan pencarian, virtual scroll, dan preview font lokal di background.
pub fn font_family_picker(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    width: f32,
    current_family: &mut String,
    project_fonts: &[FontSpec],
) -> bool {
    let mut changed = false;
    let search_id = ui.make_persistent_id((&id_salt, "font_search"));

    static SYS_FAMS: OnceLock<Vec<String>> = OnceLock::new();
    let sys_fams = SYS_FAMS.get_or_init(|| {
        theme::with_shared_font_registry(|reg| reg.system_font_families().to_vec())
    });

    egui::ComboBox::from_id_salt(id_salt)
        .width(width.max(140.0))
        .height(320.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(current_family.as_str())
        .show_ui(ui, |ui| {
            let mut query = ui
                .ctx()
                .data_mut(|d| d.get_temp::<String>(search_id).unwrap_or_default());
            ui.add(
                egui::TextEdit::singleline(&mut query)
                    .hint_text("Cari font...")
                    .desired_width(ui.available_width().max(130.0)),
            );
            ui.ctx()
                .data_mut(|d| d.insert_temp(search_id, query.clone()));
            ui.add_space(4.0);

            let q_lower = query.trim().to_lowercase();
            let mut entries: Vec<FontPickerEntry<'_>> = Vec::with_capacity(
                1 + DEFAULT_FONT_FAMILIES.len() + project_fonts.len() + sys_fams.len(),
            );
            entries.push(FontPickerEntry {
                label: "Default (Bawaan)",
                value: "Default",
                custom_path: None,
            });
            for &fam in DEFAULT_FONT_FAMILIES {
                entries.push(FontPickerEntry {
                    label: fam,
                    value: fam,
                    custom_path: None,
                });
            }
            for fs in project_fonts {
                if !DEFAULT_FONT_FAMILIES.contains(&fs.family.as_str())
                    && !fs.family.eq_ignore_ascii_case("Default")
                {
                    entries.push(FontPickerEntry {
                        label: fs.family.as_str(),
                        value: fs.family.as_str(),
                        custom_path: (!fs.rel_path.is_empty()).then_some(fs.rel_path.as_str()),
                    });
                }
            }
            for sys_fam in sys_fams {
                if !DEFAULT_FONT_FAMILIES.contains(&sys_fam.as_str())
                    && !project_fonts.iter().any(|f| f.family == *sys_fam)
                {
                    entries.push(FontPickerEntry {
                        label: sys_fam.as_str(),
                        value: sys_fam.as_str(),
                        custom_path: None,
                    });
                }
            }

            let filtered: Vec<FontPickerEntry<'_>> = if q_lower.is_empty() {
                entries
            } else {
                entries
                    .into_iter()
                    .filter(|e| {
                        e.label.to_lowercase().contains(&q_lower)
                            || e.value.to_lowercase().contains(&q_lower)
                    })
                    .collect()
            };

            if filtered.is_empty() {
                ui.label(
                    RichText::new("Font tidak ditemukan")
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
                return;
            }

            let mut mgr = preview_manager()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            mgr.drain_ready(ui.ctx());

            let row_h = 26.0_f32;
            let row_w = ui.available_width().max(150.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .auto_shrink([false, true])
                .show_rows(ui, row_h, filtered.len(), |ui, row_range| {
                    for idx in row_range {
                        let entry = &filtered[idx];
                        let is_selected = current_family.eq_ignore_ascii_case(entry.value);
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(row_w, row_h),
                            egui::Sense::click(),
                        );
                        let bg = if is_selected {
                            theme::PRIMARY.linear_multiply(0.22)
                        } else if resp.hovered() {
                            Color32::from_rgb(0x27, 0x27, 0x33)
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(rect, CornerRadius::same(4), bg);

                        let tint = if is_selected {
                            Color32::WHITE
                        } else {
                            theme::FOREGROUND
                        };
                        let preview_tex = mgr.get_or_request(
                            ui.ctx(),
                            entry.label,
                            entry.value,
                            entry.custom_path,
                        );
                        if let Some(tex) = preview_tex {
                            let tex_size = tex.size_vec2();
                            let max_h = 18.0_f32;
                            let max_w = (rect.width() - 12.0).max(24.0);
                            let scale = (max_h / tex_size.y.max(1.0))
                                .min(max_w / tex_size.x.max(1.0))
                                .min(0.62);
                            let draw_size = tex_size * scale;
                            let img_rect = egui::Rect::from_min_size(
                                egui::pos2(
                                    rect.min.x + 6.0,
                                    rect.center().y - draw_size.y * 0.5,
                                ),
                                draw_size,
                            );
                            egui::Image::new((tex.id(), draw_size))
                                .tint(tint)
                                .paint_at(ui, img_rect);
                        } else {
                            ui.painter().text(
                                egui::pos2(rect.min.x + 6.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                entry.label,
                                egui::FontId::proportional(11.5),
                                tint,
                            );
                        }

                        let resp = resp.on_hover_text(entry.label);
                        if resp.clicked() {
                            *current_family = entry.value.to_string();
                            changed = true;
                            ui.close();
                        }
                    }
                });
        });

    changed
}

/// Label manusiawi untuk nilai ketebalan font CSS/OpenType (`100..=900`).
pub fn weight_label(weight: u16) -> &'static str {
    match ((weight + 50) / 100 * 100).clamp(100, 900) {
        100 => "Thin (100)",
        200 => "ExtraLight (200)",
        300 => "Light (300)",
        400 => "Regular (400)",
        500 => "Medium (500)",
        600 => "SemiBold (600)",
        700 => "Bold (700)",
        800 => "ExtraBold (800)",
        _ => "Black (900)",
    }
}

/// Mengembalikan daftar ketebalan yang didukung font `family` (di-cache agar 0 overhead per frame).
pub fn available_font_weights(family: &str) -> Vec<u16> {
    static WEIGHT_CACHE: OnceLock<Mutex<HashMap<String, Vec<u16>>>> = OnceLock::new();
    let cache = WEIGHT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = family.trim().to_lowercase();
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return hit.clone();
    }
    let weights = theme::with_shared_font_registry(|reg| reg.available_weights(family));
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, weights.clone());
    weights
}

/// Menyesuaikan ketebalan `weight` ke opsi terdekat yang tersedia pada font `family`.
pub fn snap_weight_for_family(family: &str, weight: u16) -> u16 {
    let weights = available_font_weights(family);
    weights
        .into_iter()
        .min_by_key(|&w| (w as i32 - weight as i32).abs())
        .unwrap_or(400)
}
