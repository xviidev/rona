use crate::components::button::{
    full_width_button, icon_button, primary_button, secondary_button, ButtonSize,
};
use crate::components::icons::Icon;
use crate::components::input::{
    compact_number_row, labeled_row, segmented_group, select_row, switch_row, UnitPlacement,
};
use crate::components::panel::{
    panel_content, panel_footer, panel_right_closable, panel_section, panel_tab, panel_tabs,
};
use crate::settings::{
    clear_cache_dir, default_base_url_for_provider, dir_size_stats, format_bytes, AppSettings,
    ProviderEntry, ProviderKind,
};
use rona_ai::OnnxExecutionProvider;
use std::path::Path;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use std::sync::mpsc::{self, Receiver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Storage,
    Ai,
    Mcp,
}

impl SettingsTab {
    const ALL: &'static [Self] = &[Self::Storage, Self::Ai, Self::Mcp];

    fn label(self) -> &'static str {
        match self {
            Self::Storage => "Umum",
            Self::Ai => "AI",
            Self::Mcp => "MCP",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Storage => Icon::Open,
            Self::Ai => Icon::Ai,
            Self::Mcp => Icon::Mcp,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ProviderDraft {
    pub edit_index: Option<usize>,
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub models_url: String,
    pub api_key: String,
    pub custom_headers: String,
    pub model_path: String,
    pub onnx_ep: OnnxExecutionProvider,
    pub runner_path: String,
    pub models_text: String,
    pub show_key: bool,
}

impl ProviderDraft {
    fn new_empty() -> Self {
        Self {
            edit_index: None,
            id: String::new(),
            name: String::new(),
            kind: ProviderKind::Cloud,
            base_url: String::new(),
            models_url: String::new(),
            api_key: String::new(),
            custom_headers: String::new(),
            model_path: String::new(),
            onnx_ep: OnnxExecutionProvider::Auto,
            runner_path: String::new(),
            models_text: String::new(),
            show_key: false,
        }
    }

    fn from_entry(index: usize, entry: &ProviderEntry) -> Self {
        Self {
            edit_index: Some(index),
            id: entry.id.clone(),
            name: entry.name.clone(),
            kind: entry.kind,
            base_url: entry.base_url.clone(),
            models_url: entry.models_url.clone(),
            api_key: entry.api_key.clone(),
            custom_headers: entry.custom_headers.clone(),
            model_path: entry.model_path.clone(),
            onnx_ep: entry.onnx_ep,
            runner_path: entry.runner_path.clone(),
            models_text: entry.models.join("\n"),
            show_key: false,
        }
    }

    fn apply_preset(&mut self, preset: &str) {
        let lower = preset.to_ascii_lowercase();
        if lower == "custom" {
            return;
        }
        self.name = preset.to_string();
        if lower.contains("onnx") || lower == "lokal" {
            self.kind = ProviderKind::Local;
            self.base_url.clear();
        } else {
            self.kind = ProviderKind::Cloud;
            let def_url = default_base_url_for_provider(preset);
            if !def_url.is_empty() {
                self.base_url = def_url.to_string();
            } else if lower.contains("assembly") {
                self.base_url.clear();
            }
        }
    }
}

pub struct SettingsModalState {
    pub open: bool,
    pub active_tab: SettingsTab,
    pub cache_summary: Option<(u64, usize)>,
    pub feedback: Option<(bool, String)>,
    pub testing_llm: bool,
    test_rx: Option<Receiver<Result<String, String>>>,
    pub fetching_provider_id: Option<String>,
    models_rx: Option<Receiver<(Option<String>, Result<Vec<String>, String>)>>,
    pub(crate) editing_provider: Option<ProviderDraft>,
}

impl Default for SettingsModalState {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: SettingsTab::Ai,
            cache_summary: None,
            feedback: None,
            testing_llm: false,
            test_rx: None,
            fetching_provider_id: None,
            models_rx: None,
            editing_provider: None,
        }
    }
}

impl SettingsModalState {
    pub fn open_modal(&mut self, settings: &AppSettings) {
        self.open = true;
        self.feedback = None;
        self.cache_summary = Some(dir_size_stats(&settings.cache_dir_path()));
    }

    pub fn poll_async(&mut self, settings: &mut AppSettings) {
        if let Some(rx) = &self.test_rx {
            if let Ok(res) = rx.try_recv() {
                self.testing_llm = false;
                self.test_rx = None;
                match res {
                    Ok(msg) => self.feedback = Some((true, msg)),
                    Err(err) => self.feedback = Some((false, err)),
                }
            }
        }
        if let Some(rx) = &self.models_rx {
            if let Ok((target_provider_id, res)) = rx.try_recv() {
                self.fetching_provider_id = None;
                self.models_rx = None;
                match res {
                    Ok(list) => {
                        let count = list.len();
                        if let Some(pid) = target_provider_id {
                            if let Some(prov) = settings.providers.iter_mut().find(|p| p.id == pid)
                            {
                                for m in list {
                                    if !prov.models.iter().any(|x| x == &m) {
                                        prov.models.push(m);
                                    }
                                }
                            }
                        } else if let Some(ref mut draft) = self.editing_provider {
                            let mut existing = parse_model_lines(&draft.models_text);
                            for m in list {
                                if !existing.iter().any(|x| x == &m) {
                                    existing.push(m);
                                }
                            }
                            draft.models_text = existing.join("\n");
                        }
                        self.feedback = Some((true, format!("{count} model dimuat")));
                    }
                    Err(err) => self.feedback = Some((false, err)),
                }
            }
        }
    }

    fn start_fetch_models(
        &mut self,
        ctx: &egui::Context,
        target_provider_id: Option<String>,
        base_url: String,
        models_url: String,
        api_key: String,
        custom_headers: String,
    ) {
        if self.fetching_provider_id.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.fetching_provider_id = Some(
            target_provider_id
                .clone()
                .unwrap_or_else(|| "__draft__".to_string()),
        );
        self.models_rx = Some(rx);
        self.feedback = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let models_opt = if models_url.trim().is_empty() {
                None
            } else {
                Some(models_url.trim())
            };
            let hdrs = rona_ai::parse_custom_headers(&custom_headers);
            let res = rona_ai::fetch_models_list(&base_url, models_opt, &api_key, &hdrs)
                .map_err(|e| e.to_string());
            let _ = tx.send((target_provider_id, res));
            ctx.request_repaint();
        });
    }
}

/// Menampilkan panel kanan Pengaturan khusus di Home/Launcher (300px, selaras dengan Forma & Reel).
pub fn show_home_panel(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) -> bool {
    state.poll_async(settings);
    if !state.open {
        return false;
    }

    let mut close = false;
    let mut saved = false;
    panel_right_closable(
        ui,
        "home_settings_panel",
        "Pengaturan",
        300.0,
        &mut close,
        |ui| {
            saved = show_panel_contents(ui, state, settings);
        },
    );
    if close {
        state.open = false;
    }
    saved
}

/// Isi panel Pengaturan menggunakan komponen native Rona (`panel_tabs`, `panel_footer`, `panel_content`, `panel_section`).
pub fn show_panel_contents(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) -> bool {
    state.poll_async(settings);

    let mut saved = false;
    let esc_pressed = !ui.ctx().egui_wants_keyboard_input()
        && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));

    panel_tabs(ui, "rona_settings_tabs", |ui| {
        for &tab in SettingsTab::ALL {
            if panel_tab(ui, Some(tab.icon()), tab.label(), state.active_tab == tab) {
                state.active_tab = tab;
            }
        }
    });

    let editing_ai_provider =
        state.active_tab == SettingsTab::Ai && state.editing_provider.is_some();
    let mut should_close = esc_pressed && !editing_ai_provider;
    let mut cancel_provider_draft = esc_pressed && editing_ai_provider;
    let mut commit_provider_draft = false;

    panel_footer(ui, "rona_settings_footer", |ui| {
        if let Some((ok, ref msg)) = state.feedback {
            let fg = if ok {
                theme::STILL_INK
            } else {
                Color32::from_rgb(0xf8, 0x71, 0x71)
            };
            ui.add(egui::Label::new(RichText::new(msg).size(11.0).color(fg)).truncate());
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            let avail = ui.available_width();
            let save_w = (avail - 70.0).max(120.0);
            if editing_ai_provider {
                ui.allocate_ui_with_layout(
                    Vec2::new(save_w, 28.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if primary_button(ui, "Simpan Provider", ButtonSize::Medium).clicked() {
                            commit_provider_draft = true;
                        }
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if secondary_button(ui, "Batal", ButtonSize::Medium).clicked() {
                        cancel_provider_draft = true;
                    }
                });
            } else {
                ui.allocate_ui_with_layout(
                    Vec2::new(save_w, 28.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if primary_button(ui, "Simpan", ButtonSize::Medium).clicked() {
                            match settings.save() {
                                Ok(_) => {
                                    settings.apply_runtime_preferences();
                                    state.feedback = Some((true, "Tersimpan".to_string()));
                                    saved = true;
                                }
                                Err(e) => {
                                    state.feedback = Some((false, e));
                                }
                            }
                        }
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if secondary_button(ui, "Tutup", ButtonSize::Medium).clicked() {
                        should_close = true;
                    }
                });
            }
        });
    });

    panel_content(
        ui,
        ("rona_settings_body", state.active_tab as u8, editing_ai_provider),
        |ui, _avail_w| match state.active_tab {
            SettingsTab::Storage => show_storage_tab(ui, state, settings),
            SettingsTab::Ai => show_ai_tab(ui, state, settings),
            SettingsTab::Mcp => show_mcp_tab(ui, settings),
        },
    );

    if cancel_provider_draft {
        state.editing_provider = None;
        state.feedback = None;
    } else if commit_provider_draft {
        if let Some(draft) = state.editing_provider.clone() {
            match validate_and_save_provider(settings, draft) {
                Ok(msg) => {
                    state.editing_provider = None;
                    state.feedback = Some((true, msg));
                }
                Err(err) => {
                    state.feedback = Some((false, err));
                }
            }
        }
    }

    if should_close {
        state.open = false;
    }

    saved
}

fn show_storage_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) {
    panel_section(ui, "set_dirs", "Direktori", true, |_| {}, |ui| {
        dir_field(ui, "Proyek", &mut settings.storage.projects_dir);
        dir_field(ui, "Ekspor", &mut settings.storage.exports_dir);
        dir_field(ui, "Cache", &mut settings.storage.cache_dir);
        dir_field(ui, "Paket", &mut settings.storage.packages_dir);
    });

    panel_section(ui, "set_cache", "Cache", true, |_| {}, |ui| {
        let (bytes, count) = state
            .cache_summary
            .unwrap_or_else(|| dir_size_stats(&settings.cache_dir_path()));
        labeled_row(ui, "Ukuran", |ui| {
            ui.label(
                RichText::new(format!("{} ({} file)", format_bytes(bytes), count))
                    .size(11.5)
                    .color(theme::FOREGROUND),
            );
        });
        ui.horizontal(|ui| {
            if secondary_button(ui, "Hitung Ulang", ButtonSize::Small).clicked() {
                state.cache_summary = Some(dir_size_stats(&settings.cache_dir_path()));
            }
            if secondary_button(ui, "Bersihkan", ButtonSize::Small).clicked() {
                match clear_cache_dir(&settings.cache_dir_path()) {
                    Ok(n) => {
                        state.cache_summary = Some(dir_size_stats(&settings.cache_dir_path()));
                        state.feedback = Some((true, format!("{n} file dibersihkan")));
                    }
                    Err(e) => state.feedback = Some((false, e)),
                }
            }
        });
    });

    panel_section(ui, "set_media", "Media", true, |_| {}, |ui| {
        switch_row(
            ui,
            "native_media",
            "Media Native (Tanpa FFmpeg)",
            &mut settings.storage.prefer_native_media_backend,
        );
        text_field(
            ui,
            "Path FFmpeg",
            &mut settings.storage.ffmpeg_path,
            "Opsional",
        );
    });
}

fn show_ai_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) {
    if state.editing_provider.is_some() {
        show_provider_editor(ui, state, settings);
        return;
    }

    // =========================================================================
    // 1. DAFTAR PROVIDER (Cloud & Lokal ONNX)
    // =========================================================================
    let total_providers = settings.providers.len();
    let mut fetch_req: Option<(Option<String>, String, String, String, String)> = None;
    let mut onnx_scan_idx: Option<usize> = None;

    panel_section(
        ui,
        "set_provider_list",
        "Daftar Provider",
        true,
        |ui| {
            ui.label(
                RichText::new(format!("{total_providers}"))
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
            );
        },
        |ui| {
            if full_width_button(
                ui,
                Some(Icon::Plus),
                "Tambah Provider",
                true,
                ui.available_width(),
                28.0,
            )
            .clicked()
            {
                state.editing_provider = Some(ProviderDraft::new_empty());
                state.feedback = None;
            }

            if settings.providers.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Belum ada provider. Klik + Tambah Provider.")
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
            } else {
                ui.add_space(4.0);
                let mut edit_idx: Option<usize> = None;
                let mut delete_idx: Option<usize> = None;

                for (idx, prov) in settings.providers.iter().enumerate() {
                    let active = prov.is_active();
                    let fetching_this =
                        state.fetching_provider_id.as_deref() == Some(prov.id.as_str());
                    egui::Frame::NONE
                        .fill(theme::INPUT)
                        .stroke(Stroke::new(1.0, theme::BORDER))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 16.0).max(160.0));
                            ui.horizontal(|ui| {
                                let dot = if active {
                                    theme::STILL_INK
                                } else {
                                    theme::SUBTLE_FOREGROUND
                                };
                                let (r, _) = ui
                                    .allocate_exact_size(Vec2::splat(6.0), egui::Sense::hover());
                                ui.painter().circle_filled(r.center(), 3.0, dot);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&prov.name)
                                            .size(11.5)
                                            .strong()
                                            .color(theme::FOREGROUND),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Delete,
                                            false,
                                            ButtonSize::Small,
                                            "Hapus Provider",
                                        )
                                        .clicked()
                                        {
                                            delete_idx = Some(idx);
                                        }
                                        if icon_button(
                                            ui,
                                            Icon::Edit,
                                            false,
                                            ButtonSize::Small,
                                            "Edit Provider",
                                        )
                                        .clicked()
                                        {
                                            edit_idx = Some(idx);
                                        }
                                        if fetching_this {
                                            ui.spinner();
                                        } else if prov.kind == ProviderKind::Local {
                                            if !prov.model_path.trim().is_empty()
                                                && icon_button(
                                                    ui,
                                                    Icon::Refresh,
                                                    false,
                                                    ButtonSize::Small,
                                                    "Pindai model ONNX di folder",
                                                )
                                                .clicked()
                                            {
                                                onnx_scan_idx = Some(idx);
                                            }
                                        } else if !prov.effective_base_url().is_empty()
                                            && icon_button(
                                                ui,
                                                Icon::Refresh,
                                                false,
                                                ButtonSize::Small,
                                                "Muat daftar model (/models)",
                                            )
                                            .clicked()
                                        {
                                            fetch_req = Some((
                                                Some(prov.id.clone()),
                                                prov.effective_base_url(),
                                                prov.models_url.clone(),
                                                prov.api_key.clone(),
                                                prov.custom_headers.clone(),
                                            ));
                                        }
                                    },
                                );
                            });

                            let status_txt = if active { "Aktif" } else { "Nonaktif" };
                            let sub = format!(
                                "{} · {} · {} model",
                                prov.kind.label(),
                                status_txt,
                                prov.models.len()
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(sub)
                                        .size(10.0)
                                        .color(theme::MUTED_FOREGROUND),
                                )
                                .truncate(),
                            );
                        });
                }

                if let Some(i) = edit_idx {
                    if let Some(entry) = settings.providers.get(i) {
                        state.editing_provider = Some(ProviderDraft::from_entry(i, entry));
                        state.feedback = None;
                    }
                }
                if let Some(i) = delete_idx {
                    let removed = settings.providers.remove(i);
                    clear_deleted_provider_refs(settings, &removed.id);
                    state.feedback = Some((true, format!("Provider \"{}\" dihapus", removed.name)));
                }
            }
        },
    );

    if let Some(idx) = onnx_scan_idx {
        if let Some(prov) = settings.providers.get_mut(idx) {
            let found = rona_ai::scan_onnx_models(Path::new(prov.model_path.trim()));
            if found.is_empty() {
                state.feedback = Some((false, "Tidak ditemukan file .onnx di path tersebut".to_string()));
            } else {
                let count = found.len();
                for m in found {
                    if !prov.models.iter().any(|x| x == &m) {
                        prov.models.push(m);
                    }
                }
                state.feedback = Some((true, format!("{count} model ONNX ditemukan")));
            }
        }
    }

    if let Some((pid, base_url, models_url, api_key, headers)) = fetch_req {
        state.start_fetch_models(ui.ctx(), pid, base_url, models_url, api_key, headers);
    }

    // Snapshot daftar provider aktif untuk dropdown fitur
    let active_providers: Vec<(String, String, Vec<String>)> = settings
        .active_providers()
        .into_iter()
        .map(|p| (p.id.clone(), p.name.clone(), p.models.clone()))
        .collect();

    // =========================================================================
    // 2. CHAT
    // =========================================================================
    let chat_active = settings.is_llm_active();
    panel_section(
        ui,
        "set_feat_chat",
        "Chat",
        true,
        |ui| status_badge(ui, chat_active),
        |ui| {
            feature_provider_and_model_select(
                ui,
                "feat_chat",
                &active_providers,
                &mut settings.llm.provider_id,
                &mut settings.llm.model,
            );
            compact_number_row(
                ui,
                "Temperatur",
                &mut settings.llm.temperature,
                0.0..=1.5,
                0.05,
                "",
                UnitPlacement::End,
                2,
            );
            let mut steps = settings.llm.max_steps as u32;
            if compact_number_row(
                ui,
                "Maks Langkah",
                &mut steps,
                1..=25,
                1.0,
                "",
                UnitPlacement::End,
                0,
            ) {
                settings.llm.max_steps = steps as usize;
            }
            multiline_field(
                ui,
                "Instruksi Tambahan",
                &mut settings.llm.system_prompt_extra,
                "Opsional",
            );

            ui.add_space(2.0);
            if state.testing_llm {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Menguji koneksi...")
                            .size(11.5)
                            .color(theme::MUTED_FOREGROUND),
                    );
                });
            } else {
                ui.add_enabled_ui(chat_active, |ui| {
                    if full_width_button(
                        ui,
                        Some(Icon::Refresh),
                        "Tes Koneksi",
                        false,
                        ui.available_width(),
                        28.0,
                    )
                    .clicked()
                    {
                        match settings.build_llm_client() {
                            Ok(client) => {
                                let (tx, rx) = mpsc::channel();
                                state.test_rx = Some(rx);
                                state.testing_llm = true;
                                state.feedback = None;
                                let ctx = ui.ctx().clone();
                                std::thread::spawn(move || {
                                    let res =
                                        client.test_connection().map_err(|e| e.to_string());
                                    let _ = tx.send(res);
                                    ctx.request_repaint();
                                });
                            }
                            Err(e) => state.feedback = Some((false, e)),
                        }
                    }
                });
            }
        },
    );

    // =========================================================================
    // 3. TRANSCRIBER
    // =========================================================================
    let stt_active = settings.is_stt_active();
    panel_section(
        ui,
        "set_feat_transcriber",
        "Transcriber",
        true,
        |ui| status_badge(ui, stt_active),
        |ui| {
            feature_provider_and_model_select(
                ui,
                "feat_stt",
                &active_providers,
                &mut settings.stt.provider_id,
                &mut settings.stt.model,
            );
            text_field(ui, "Bahasa", &mut settings.stt.language, "Kode bahasa (opsional)");
        },
    );

    // =========================================================================
    // 4. SPEECH
    // =========================================================================
    let speech_active = settings.is_speech_active();
    panel_section(
        ui,
        "set_feat_speech",
        "Speech",
        false,
        |ui| status_badge(ui, speech_active),
        |ui| {
            feature_provider_and_model_select(
                ui,
                "feat_speech",
                &active_providers,
                &mut settings.speech.provider_id,
                &mut settings.speech.model,
            );
            text_field(
                ui,
                "Suara (Voice)",
                &mut settings.speech.voice,
                "Opsional",
            );
            compact_number_row(
                ui,
                "Kecepatan",
                &mut settings.speech.speed,
                0.25..=4.0,
                0.05,
                "x",
                UnitPlacement::End,
                2,
            );
        },
    );

    // =========================================================================
    // 5. GAMBAR
    // =========================================================================
    let img_active = settings.is_image_active();
    panel_section(
        ui,
        "set_feat_image",
        "Gambar",
        false,
        |ui| status_badge(ui, img_active),
        |ui| {
            feature_provider_and_model_select(
                ui,
                "feat_image",
                &active_providers,
                &mut settings.image_gen.provider_id,
                &mut settings.image_gen.model,
            );
        },
    );
}

/// Halaman penuh panel AI untuk menambah atau mengedit Provider (Cloud, Lokal, atau ONNX).
fn show_provider_editor(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    _settings: &mut AppSettings,
) {
    let mut cancel_draft = false;
    let mut fetch_req: Option<(Option<String>, String, String, String, String)> = None;
    let is_fetching_draft = state.fetching_provider_id.as_deref() == Some("__draft__");

    if let Some(ref mut draft) = state.editing_provider {
        let form_title = if draft.edit_index.is_some() {
            "Edit Provider"
        } else {
            "Tambah Provider"
        };

        ui.horizontal(|ui| {
            if icon_button(
                ui,
                Icon::ArrowLeft,
                false,
                ButtonSize::Small,
                "Kembali ke Daftar Provider",
            )
            .clicked()
            {
                cancel_draft = true;
            }
            ui.label(
                RichText::new(form_title)
                    .size(13.0)
                    .strong()
                    .color(theme::FOREGROUND),
            );
        });
        ui.add_space(6.0);

        let presets = [
            "Custom",
            "Lokal (ONNX)",
            "OpenAI",
            "Gemini",
            "Groq",
            "OpenRouter",
            "DeepSeek",
            "AssemblyAI",
        ];
        let cur_preset = if draft.name.trim().is_empty() {
            "Custom".to_string()
        } else {
            draft.name.clone()
        };
        select_row(ui, "prov_preset_sel", "Preset", &cur_preset, |ui| {
            for p in presets {
                if ui.selectable_label(cur_preset == p, p).clicked() {
                    draft.apply_preset(p);
                }
            }
        });

        text_field(ui, "Nama Provider", &mut draft.name, "Nama provider");

        ui.label(
            RichText::new("Tipe Provider")
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );
        let kind_items = [
            (None, "Cloud", draft.kind == ProviderKind::Cloud),
            (None, "Lokal (ONNX)", draft.kind == ProviderKind::Local),
        ];
        if let Some(idx) = segmented_group(ui, "prov_kind_seg", &kind_items) {
            draft.kind = if idx == 0 {
                ProviderKind::Cloud
            } else {
                ProviderKind::Local
            };
        }

        if draft.kind == ProviderKind::Local {
            dir_field(ui, "Folder / File Model (.onnx)", &mut draft.model_path);

            let ep_label = draft.onnx_ep.label();
            select_row(ui, "prov_onnx_ep", "Eksekusi", ep_label, |ui| {
                for ep in [
                    OnnxExecutionProvider::Auto,
                    OnnxExecutionProvider::Cpu,
                    OnnxExecutionProvider::DirectMl,
                ] {
                    if ui
                        .selectable_label(draft.onnx_ep == ep, ep.label())
                        .clicked()
                    {
                        draft.onnx_ep = ep;
                    }
                }
            });

            text_field(
                ui,
                "Path Runner (Opsional)",
                &mut draft.runner_path,
                "Opsional (kosongkan untuk default)",
            );

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Daftar Model (1 per baris)")
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        if icon_button(
                            ui,
                            Icon::Refresh,
                            false,
                            ButtonSize::Small,
                            "Pindai file/folder .onnx",
                        )
                        .clicked()
                        {
                            let found = rona_ai::scan_onnx_models(Path::new(draft.model_path.trim()));
                            if found.is_empty() {
                                state.feedback = Some((
                                    false,
                                    "Tidak ditemukan file .onnx di path tersebut".to_string(),
                                ));
                            } else {
                                let count = found.len();
                                let mut existing = parse_model_lines(&draft.models_text);
                                for m in found {
                                    if !existing.iter().any(|x| x == &m) {
                                        existing.push(m);
                                    }
                                }
                                draft.models_text = existing.join("\n");
                                state.feedback =
                                    Some((true, format!("{count} model ONNX ditemukan")));
                            }
                        }
                    },
                );
            });
            egui::Frame::NONE
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.models_text)
                            .frame(egui::Frame::NONE)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .hint_text(
                                RichText::new("Satu nama model per baris")
                                    .color(theme::SUBTLE_FOREGROUND),
                            ),
                    );
                });
        } else {
            text_field(
                ui,
                "Base URL",
                &mut draft.base_url,
                "https://...",
            );

            secret_field(
                ui,
                "API Key",
                &mut draft.api_key,
                &mut draft.show_key,
                "API Key (kosong = nonaktif)",
            );

            text_field(
                ui,
                "Model Source URL (Opsional)",
                &mut draft.models_url,
                "Opsional (default: <Base URL>/models)",
            );

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Daftar Model (1 per baris)")
                        .size(11.0)
                        .color(theme::MUTED_FOREGROUND),
                );
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        if is_fetching_draft {
                            ui.spinner();
                        } else if icon_button(
                            ui,
                            Icon::Refresh,
                            false,
                            ButtonSize::Small,
                            "Muat model dari endpoint (/models)",
                        )
                        .clicked()
                        {
                            fetch_req = Some((
                                None,
                                if draft.base_url.trim().is_empty() {
                                    default_base_url_for_provider(&draft.name).to_string()
                                } else {
                                    draft.base_url.clone()
                                },
                                draft.models_url.clone(),
                                draft.api_key.clone(),
                                draft.custom_headers.clone(),
                            ));
                        }
                    },
                );
            });
            egui::Frame::NONE
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut draft.models_text)
                            .frame(egui::Frame::NONE)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .hint_text(
                                RichText::new("Satu nama model per baris")
                                    .color(theme::SUBTLE_FOREGROUND),
                            ),
                    );
                });

            multiline_field(
                ui,
                "Custom Header (Opsional)",
                &mut draft.custom_headers,
                "Nama-Header: nilai (1 per baris)",
            );
        }

    }

    if cancel_draft {
        state.editing_provider = None;
        state.feedback = None;
    }

    if let Some((pid, base_url, models_url, api_key, headers)) = fetch_req {
        state.start_fetch_models(ui.ctx(), pid, base_url, models_url, api_key, headers);
    }
}

/// Dropdown Provider + dropdown/input Model yang otomatis nonaktif bila belum ada provider aktif.
fn feature_provider_and_model_select(
    ui: &mut egui::Ui,
    id_prefix: &str,
    active_providers: &[(String, String, Vec<String>)],
    selected_provider_id: &mut String,
    selected_model: &mut String,
) {
    let has_providers = !active_providers.is_empty();
    let current_prov = active_providers
        .iter()
        .find(|(id, _, _)| id == selected_provider_id);

    let prov_label = if !has_providers {
        "Nonaktif".to_string()
    } else if let Some((_, name, _)) = current_prov {
        name.clone()
    } else {
        "Tidak dipilih".to_string()
    };

    ui.add_enabled_ui(has_providers, |ui| {
        select_row(
            ui,
            &format!("{id_prefix}_prov"),
            "Provider",
            &prov_label,
            |ui| {
                if ui
                    .selectable_label(selected_provider_id.trim().is_empty(), "Tidak dipilih")
                    .clicked()
                {
                    selected_provider_id.clear();
                    selected_model.clear();
                }
                for (id, name, models) in active_providers {
                    if ui.selectable_label(selected_provider_id == id, name).clicked() {
                        *selected_provider_id = id.clone();
                        if !models.is_empty() && !models.iter().any(|m| m == selected_model) {
                            *selected_model = models[0].clone();
                        }
                    }
                }
            },
        );
    });

    let prov_models: &[String] = current_prov
        .map(|(_, _, m)| m.as_slice())
        .unwrap_or(&[]);
    let model_enabled = current_prov.is_some();

    if !prov_models.is_empty() {
        let model_label = if !model_enabled {
            "Nonaktif".to_string()
        } else if selected_model.trim().is_empty() {
            "Pilih model...".to_string()
        } else {
            selected_model.clone()
        };
        ui.add_enabled_ui(model_enabled, |ui| {
            select_row(
                ui,
                &format!("{id_prefix}_model"),
                "Model",
                &model_label,
                |ui| {
                    for m in prov_models {
                        if ui.selectable_label(selected_model == m, m).clicked() {
                            *selected_model = m.clone();
                        }
                    }
                },
            );
        });
    } else {
        ui.add_enabled_ui(model_enabled, |ui| {
            text_field(
                ui,
                "Model",
                selected_model,
                if model_enabled {
                    "Ketik nama model..."
                } else {
                    "Nonaktif"
                },
            );
        });
    }
}

fn parse_model_lines(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(|c| c == '\n' || c == ',') {
        let t = part.trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

fn validate_and_save_provider(
    settings: &mut AppSettings,
    draft: ProviderDraft,
) -> Result<String, String> {
    let name = draft.name.trim().to_string();
    if name.is_empty() {
        return Err("Nama provider wajib diisi.".to_string());
    }

    let mut id = draft.id.trim().to_string();
    if id.is_empty() {
        let slug: String = name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        id = slug.trim_matches('-').to_string();
        if id.is_empty() {
            id = "provider".to_string();
        }
        let base_id = id.clone();
        let mut n = 2usize;
        while settings
            .providers
            .iter()
            .enumerate()
            .any(|(i, p)| Some(i) != draft.edit_index && p.id == id)
        {
            id = format!("{base_id}-{n}");
            n += 1;
        }
    }

    if draft.kind == ProviderKind::Local && draft.model_path.trim().is_empty() {
        return Err("Folder atau file model ONNX wajib diisi.".to_string());
    }

    let entry = ProviderEntry {
        id: id.clone(),
        name: name.clone(),
        kind: draft.kind,
        base_url: draft.base_url.trim().to_string(),
        models_url: draft.models_url.trim().to_string(),
        api_key: draft.api_key.trim().to_string(),
        custom_headers: draft.custom_headers,
        model_path: draft.model_path.trim().to_string(),
        onnx_ep: draft.onnx_ep,
        runner_path: draft.runner_path.trim().to_string(),
        models: parse_model_lines(&draft.models_text),
    };

    if let Some(idx) = draft.edit_index {
        if let Some(slot) = settings.providers.get_mut(idx) {
            *slot = entry;
            return Ok(format!("Provider \"{name}\" diperbarui"));
        }
    }

    settings.providers.push(entry);
    Ok(format!("Provider \"{name}\" ditambahkan"))
}

fn clear_deleted_provider_refs(settings: &mut AppSettings, deleted_id: &str) {
    if settings.llm.provider_id == deleted_id {
        settings.llm.provider_id.clear();
        settings.llm.model.clear();
    }
    if settings.stt.provider_id == deleted_id {
        settings.stt.provider_id.clear();
        settings.stt.model.clear();
    }
    if settings.speech.provider_id == deleted_id {
        settings.speech.provider_id.clear();
        settings.speech.model.clear();
    }
    if settings.image_gen.provider_id == deleted_id {
        settings.image_gen.provider_id.clear();
        settings.image_gen.model.clear();
    }
}

fn status_badge(ui: &mut egui::Ui, active: bool) {
    let (dot, text, fg) = if active {
        (theme::STILL_INK, "Aktif", theme::STILL_INK)
    } else {
        (theme::SUBTLE_FOREGROUND, "Nonaktif", theme::SUBTLE_FOREGROUND)
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(6.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.0, dot);
        ui.label(RichText::new(text).size(10.5).color(fg));
    });
}

fn show_mcp_tab(ui: &mut egui::Ui, settings: &mut AppSettings) {
    panel_section(ui, "set_mcp_opt", "Opsi", true, |_| {}, |ui| {
        switch_row(
            ui,
            "mcp_destructive",
            "Izinkan Hapus / Potong",
            &mut settings.mcp.allow_destructive_tools,
        );
        switch_row(
            ui,
            "mcp_attach",
            "Pasang Aset Otomatis",
            &mut settings.mcp.auto_attach_generated_assets,
        );
        switch_row(
            ui,
            "mcp_log",
            "Tampilkan Log Tool",
            &mut settings.mcp.log_tool_calls,
        );
    });

    panel_section(ui, "set_mcp_json", "Klien Eksternal", true, |_| {}, |ui| {
        labeled_row(ui, "Protokol", |ui| {
            ui.label(
                RichText::new("stdio · JSON-RPC 2.0")
                    .size(11.0)
                    .color(theme::MUTED_FOREGROUND),
            );
        });
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().replace('\\', "\\\\"))
            .unwrap_or_else(|_| "rona-app.exe".to_string());
        let snippet = format!(
            "{{\n  \"mcpServers\": {{\n    \"rona\": {{\n      \"command\": \"{exe}\",\n      \"args\": [\"--mcp-stdio\"]\n    }}\n  }}\n}}"
        );
        egui::Frame::NONE
            .fill(theme::INPUT)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_SM))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 16.0).max(160.0));
                ui.label(
                    RichText::new(&snippet)
                        .monospace()
                        .size(10.0)
                        .color(theme::MUTED_FOREGROUND),
                );
            });
        if full_width_button(
            ui,
            Some(Icon::Copy),
            "Salin Konfigurasi JSON",
            false,
            ui.available_width(),
            28.0,
        )
        .clicked()
        {
            ui.ctx().copy_text(snippet);
        }
    });
}

fn text_field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(
        RichText::new(label)
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(value)
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .hint_text(RichText::new(hint).color(theme::SUBTLE_FOREGROUND)),
            );
        });
}

fn secret_field(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    reveal: &mut bool,
    hint: &str,
) {
    ui.label(
        RichText::new(label)
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let edit_w = (ui.available_width() - 52.0).max(80.0);
                ui.add(
                    egui::TextEdit::singleline(value)
                        .password(!*reveal)
                        .frame(egui::Frame::NONE)
                        .desired_width(edit_w)
                        .hint_text(RichText::new(hint).color(theme::SUBTLE_FOREGROUND)),
                );
                let icon = if *reveal { Icon::EyeOff } else { Icon::Eye };
                if icon_button(ui, icon, false, ButtonSize::Small, "Tampilkan / Sembunyikan")
                    .clicked()
                {
                    *reveal = !*reveal;
                }
                if icon_button(ui, Icon::Copy, false, ButtonSize::Small, "Salin API Key")
                    .clicked()
                {
                    ui.ctx().copy_text(value.clone());
                }
            });
        });
}

fn dir_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.label(
        RichText::new(label)
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    ui.horizontal(|ui| {
        let edit_w = (ui.available_width() - 32.0).max(120.0);
        egui::Frame::NONE
            .fill(theme::INPUT)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_SM))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(edit_w - 16.0);
                ui.add(
                    egui::TextEdit::singleline(value)
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY),
                );
            });
        if icon_button(ui, Icon::Open, false, ButtonSize::Small, "Pilih Folder").clicked() {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                *value = folder.to_string_lossy().to_string();
            }
        }
    });
}

fn multiline_field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(
        RichText::new(label)
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(value)
                    .frame(egui::Frame::NONE)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text(RichText::new(hint).color(theme::SUBTLE_FOREGROUND)),
            );
        });
}
