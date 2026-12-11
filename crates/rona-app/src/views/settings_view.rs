use crate::components::button::{
    full_width_button, icon_button, primary_button, secondary_button, subtle_button, ButtonSize,
};
use crate::components::icons::Icon;
use crate::components::input::{
    combo_chevron_icon, compact_number_row, labeled_row, segmented_group, select_row, switch_row,
    UnitPlacement,
};
use crate::components::panel::{
    panel_content, panel_footer, panel_right_closable, panel_section, panel_tab, panel_tabs,
};
use crate::settings::{
    clear_cache_dir, default_base_url_for_provider, dir_size_stats, format_bytes, AppSettings,
    ProviderEntry,
};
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
    pub base_url: String,
    pub models_url: String,
    pub api_key: String,
    pub custom_headers: String,
    pub models_text: String,
    pub show_key: bool,
}

impl ProviderDraft {
    fn new_empty() -> Self {
        Self {
            edit_index: None,
            id: String::new(),
            name: String::new(),
            base_url: String::new(),
            models_url: String::new(),
            api_key: String::new(),
            custom_headers: String::new(),
            models_text: String::new(),
            show_key: false,
        }
    }

    fn from_entry(index: usize, entry: &ProviderEntry) -> Self {
        Self {
            edit_index: Some(index),
            id: entry.id.clone(),
            name: entry.name.clone(),
            base_url: entry.base_url.clone(),
            models_url: entry.models_url.clone(),
            api_key: entry.api_key.clone(),
            custom_headers: entry.custom_headers.clone(),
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
        let def_url = default_base_url_for_provider(preset);
        if !def_url.is_empty() {
            self.base_url = def_url.to_string();
        } else if lower.contains("assembly") {
            self.base_url.clear();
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
        ui.label(
            RichText::new("Akselerasi Encoding")
                .size(11.0)
                .color(theme::MUTED_FOREGROUND),
        );
        ui.add_space(4.0);
        let cur = settings.storage.hardware_accel;
        if let Some(sel) = segmented_group(
            ui,
            "set_media_hw_accel",
            &[
                (
                    None,
                    "Otomatis",
                    cur == rona_media::HardwareAccelPreference::Auto,
                ),
                (
                    None,
                    "GPU",
                    cur == rona_media::HardwareAccelPreference::PreferHardware,
                ),
                (
                    None,
                    "CPU",
                    cur == rona_media::HardwareAccelPreference::SoftwareOnly,
                ),
            ],
        ) {
            let next = match sel {
                0 => rona_media::HardwareAccelPreference::Auto,
                1 => rona_media::HardwareAccelPreference::PreferHardware,
                _ => rona_media::HardwareAccelPreference::SoftwareOnly,
            };
            settings.storage.hardware_accel = next;
            rona_media::set_hardware_accel_preference(next);
        }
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
    // 1. DAFTAR PROVIDER (Cloud)
    // =========================================================================
    let total_providers = settings.providers.len();
    let mut fetch_req: Option<(Option<String>, String, String, String, String)> = None;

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
                            ui.set_width(ui.available_width().max(160.0));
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
                            let sub = format!("{} · {} model", status_txt, prov.models.len());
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
            http_endpoint_editor(
                ui,
                "set_llm_http",
                &mut settings.llm.http,
                &[("OpenAI", rona_ai::HttpEndpointSpec::default_chat)],
                &[
                    ("{{model}}", "Nama model aktif"),
                    ("{{messages}}", "Riwayat percakapan (JSON array)"),
                    ("{{tools}}", "Daftar tool aktif (otomatis di-skip jika kosong)"),
                    ("{{tool_choice}}", "Mode pemilihan tool (auto)"),
                    ("{{api_key}}", "API Key dari provider"),
                ],
                "/chat/completions",
                "{\n  \"model\": \"{{model}}\",\n  \"messages\": \"{{messages}}\",\n  \"temperature\": 0.25\n}",
                "{\n  \"content_path\": \"choices.0.message.content\",\n  \"tool_calls_path\": \"choices.0.message.tool_calls\"\n}",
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
            http_endpoint_editor(
                ui,
                "set_stt_http",
                &mut settings.stt.http,
                &[
                    ("Whisper", rona_ai::HttpEndpointSpec::default_stt_whisper),
                    ("Deepgram", rona_ai::HttpEndpointSpec::default_stt_deepgram),
                    ("AssemblyAI", rona_ai::HttpEndpointSpec::default_stt_assemblyai),
                ],
                &[
                    ("{{audio}}", "File audio (Multipart / Binary)"),
                    ("{{audio_base64}}", "Audio dalam Base64 murni"),
                    ("{{audio_data_uri}}", "Data URI (data:audio/wav;base64,...)"),
                    ("{{audio_mime}}", "MIME type audio (audio/wav)"),
                    ("{{model}}", "Nama model aktif"),
                    ("{{language}}", "Kode bahasa dari panel Subtitle"),
                    ("{{upload_url}}", "Hasil URL dari tahap Pre-Upload"),
                    ("{{job_id}}", "ID job untuk tahap Async Polling"),
                    ("{{api_key}}", "API Key dari provider"),
                ],
                "/audio/transcriptions",
                "{\n  \"audio_url\": \"{{upload_url}}\",\n  \"language_code\": \"{{language}}\"\n}",
                "{\n  \"words_path\": \"words\",\n  \"word_field\": \"word\",\n  \"start_field\": \"start\",\n  \"end_field\": \"end\",\n  \"time_unit\": \"s\"\n}",
            );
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
            http_endpoint_editor(
                ui,
                "set_speech_http",
                &mut settings.speech.http,
                &[
                    ("OpenAI", rona_ai::HttpEndpointSpec::default_speech),
                    ("JSON", rona_ai::HttpEndpointSpec::default_speech_json),
                ],
                &[
                    ("{{model}}", "Nama model aktif"),
                    ("{{input}}", "Teks yang akan dibacakan"),
                    ("{{voice}}", "Nama suara (voice)"),
                    ("{{speed}}", "Kecepatan bicara (angka)"),
                    ("{{api_key}}", "API Key dari provider"),
                ],
                "/audio/speech",
                "{\n  \"model\": \"{{model}}\",\n  \"input\": \"{{input}}\",\n  \"voice\": \"{{voice}}\",\n  \"speed\": \"{{speed}}\"\n}",
                "{\n  \"mode\": \"binary\",\n  \"b64_path\": \"audio_base64\",\n  \"url_path\": \"audio_url\"\n}",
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
            http_endpoint_editor(
                ui,
                "set_image_http",
                &mut settings.image_gen.http,
                &[("OpenAI", rona_ai::HttpEndpointSpec::default_image)],
                &[
                    ("{{model}}", "Nama model aktif"),
                    ("{{prompt}}", "Prompt deskripsi gambar"),
                    ("{{size}}", "Resolusi gambar (mis. 1024x1024)"),
                    ("{{api_key}}", "API Key dari provider"),
                ],
                "/images/generations",
                "{\n  \"model\": \"{{model}}\",\n  \"prompt\": \"{{prompt}}\",\n  \"size\": \"{{size}}\"\n}",
                "{\n  \"b64_path\": \"data.0.b64_json\",\n  \"url_path\": \"data.0.url\"\n}",
            );
        },
    );
}

/// Halaman penuh panel AI untuk menambah atau mengedit Provider Cloud.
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

        text_field(ui, "Base URL", &mut draft.base_url, "https://...");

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

        plain_code_editor_field(
            ui,
            "prov_custom_headers",
            "Custom Header (Opsional)",
            &mut draft.custom_headers,
            4,
            "X-Custom-Header: value",
        );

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

    let entry = ProviderEntry {
        id: id.clone(),
        name: name.clone(),
        base_url: draft.base_url.trim().to_string(),
        models_url: draft.models_url.trim().to_string(),
        api_key: draft.api_key.trim().to_string(),
        custom_headers: draft.custom_headers,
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
                ui.set_width(ui.available_width().max(160.0));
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


fn highlight_json_code(text: &str, wrap_width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let font = egui::FontId::monospace(11.5);
    let col_plain = Color32::from_rgb(0xE2, 0xE6, 0xEE);
    let col_key = Color32::from_rgb(0x56, 0xB6, 0xC2);
    let col_str = Color32::from_rgb(0x98, 0xC3, 0x79);
    let col_num = Color32::from_rgb(0xE5, 0xA8, 0x62);
    let col_kw = Color32::from_rgb(0xC6, 0x78, 0xDD);
    let col_op = Color32::from_rgb(0x9A, 0xA4, 0xB8);

    let push_seg = |job: &mut egui::text::LayoutJob, seg: &str, color: Color32| {
        if seg.is_empty() {
            return;
        }
        job.append(
            seg,
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    };

    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &text[i..];
        let b = bytes[i];
        if b == b'"' {
            let mut j = i + 1;
            while j < bytes.len() {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'"' {
                    j += 1;
                    break;
                }
                j += 1;
            }
            let after = text[j..].trim_start();
            let color = if after.starts_with(':') { col_key } else { col_str };
            push_seg(&mut job, &text[i..j], color);
            i = j;
        } else if b.is_ascii_digit()
            || (b == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let mut j = i + 1;
            while j < bytes.len()
                && (bytes[j].is_ascii_digit()
                    || matches!(bytes[j], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                j += 1;
            }
            push_seg(&mut job, &text[i..j], col_num);
            i = j;
        } else if rest.starts_with("true") && !rest[4..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
            push_seg(&mut job, "true", col_kw);
            i += 4;
        } else if rest.starts_with("false") && !rest[5..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
            push_seg(&mut job, "false", col_kw);
            i += 5;
        } else if rest.starts_with("null") && !rest[4..].starts_with(|c: char| c.is_ascii_alphanumeric()) {
            push_seg(&mut job, "null", col_kw);
            i += 4;
        } else if rest.starts_with("{{") {
            if let Some(end_rel) = rest[2..].find("}}") {
                let end_idx = i + 2 + end_rel + 2;
                push_seg(&mut job, &text[i..end_idx], Color32::from_rgb(0xE5, 0xC0, 0x7B));
                i = end_idx;
            } else {
                push_seg(&mut job, &text[i..i + 2], col_op);
                i += 2;
            }
        } else if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
            push_seg(&mut job, &text[i..i + 1], col_op);
            i += 1;
        } else {
            let ch_len = rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            push_seg(&mut job, &text[i..i + ch_len], col_plain);
            i += ch_len;
        }
    }
    job
}

fn json_code_editor_field(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    value: &mut String,
    rows: usize,
    hint: &str,
) {
    let trimmed = value.trim();
    let has_unquoted_var = contains_unquoted_template_var(trimmed);
    let sanitized = sanitize_json_template_for_validation(trimmed);
    let parse_res: Option<Result<serde_json::Value, String>> = if trimmed.is_empty() {
        None
    } else {
        Some(
            serde_json::from_str::<serde_json::Value>(&sanitized)
                .map_err(|e| format!("JSON tidak valid: {e}"))
                .and_then(|v| {
                    if v.is_object() {
                        Ok(v)
                    } else {
                        Err("Harus berupa JSON Object { ... }".to_string())
                    }
                }),
        )
    };

    labeled_row(ui, label, |ui| {
        if let Some(Ok(ref parsed)) = parse_res {
            if !has_unquoted_var && subtle_button(ui, "Format") {
                if let Ok(pretty) = serde_json::to_string_pretty(parsed) {
                    *value = pretty;
                }
            }
            ui.label(RichText::new("Valid").size(10.5).color(theme::STILL_INK));
        } else if let Some(Err(_)) = parse_res {
            ui.label(
                RichText::new("Error")
                    .size(10.5)
                    .color(Color32::from_rgb(0xf8, 0x71, 0x71)),
            );
        }
    });

    code_editor_box(ui, id_salt, value, rows, hint, true);

    if let Some(Err(err)) = parse_res {
        ui.label(
            RichText::new(err)
                .size(10.0)
                .color(Color32::from_rgb(0xf8, 0x71, 0x71)),
        );
    }
}

fn plain_code_editor_field(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    value: &mut String,
    rows: usize,
    hint: &str,
) {
    ui.label(
        RichText::new(label)
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    code_editor_box(ui, id_salt, value, rows, hint, false);
}

fn code_editor_box(
    ui: &mut egui::Ui,
    id_salt: &str,
    value: &mut String,
    rows: usize,
    hint: &str,
    highlight_json: bool,
) {
    let font = egui::FontId::monospace(11.5);
    let line_h = ui.fonts_mut(|f| f.row_height(&font));
    let box_h = (rows as f32 * line_h + 24.0).max(84.0);
    let avail_w = ui.available_width().max(120.0);
    let inner_w = (avail_w - 2.0).max(118.0);

    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            egui::ScrollArea::both()
                .id_salt(("settings_code_scroll", id_salt))
                .max_width(inner_w)
                .max_height(box_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let gutter_w = 26.0;
                        let actual_lines =
                            value.lines().count().max(1) + usize::from(value.ends_with('\n'));
                        let visible_lines = actual_lines.max(rows);
                        let gutter_h = (visible_lines as f32 * line_h + 12.0).max(box_h);

                        let (gutter_rect, _) =
                            ui.allocate_exact_size(Vec2::new(gutter_w, gutter_h), egui::Sense::hover());
                        let gp = ui.painter_at(gutter_rect);
                        gp.rect_filled(gutter_rect, 0.0, theme::BG);
                        gp.line_segment(
                            [
                                egui::pos2(gutter_rect.max.x - 0.5, gutter_rect.min.y),
                                egui::pos2(gutter_rect.max.x - 0.5, gutter_rect.max.y),
                            ],
                            Stroke::new(1.0, theme::BORDER),
                        );
                        let num_col = theme::SUBTLE_FOREGROUND;
                        for idx in 0..actual_lines {
                            let y = gutter_rect.min.y + 6.0 + idx as f32 * line_h;
                            gp.text(
                                egui::pos2(gutter_rect.max.x - 5.0, y),
                                egui::Align2::RIGHT_TOP,
                                (idx + 1).to_string(),
                                font.clone(),
                                num_col,
                            );
                        }

                        let code_w = (inner_w - gutter_w - 14.0).max(80.0);
                        let mut layouter = |ui: &egui::Ui, string: &dyn egui::TextBuffer, _wrap_width: f32| {
                            if highlight_json {
                                let job = highlight_json_code(string.as_str(), f32::INFINITY);
                                ui.fonts_mut(|f| f.layout_job(job))
                            } else {
                                let mut job = egui::text::LayoutJob::default();
                                job.wrap.max_width = f32::INFINITY;
                                job.append(
                                    string.as_str(),
                                    0.0,
                                    egui::TextFormat {
                                        font_id: font.clone(),
                                        color: Color32::from_rgb(0xE2, 0xE6, 0xEE),
                                        ..Default::default()
                                    },
                                );
                                ui.fonts_mut(|f| f.layout_job(job))
                            }
                        };

                        egui::Frame::NONE
                            .inner_margin(Margin::symmetric(6, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(code_w);
                                ui.add(
                                    egui::TextEdit::multiline(value)
                                        .id(egui::Id::unique(("settings_code_edit", id_salt)))
                                        .code_editor()
                                        .font(font.clone())
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(rows)
                                        .lock_focus(true)
                                        .frame(egui::Frame::NONE)
                                        .layouter(&mut layouter)
                                        .hint_text(
                                            RichText::new(hint)
                                                .monospace()
                                                .size(11.0)
                                                .color(Color32::from_rgb(0x4B, 0x52, 0x63)),
                                        ),
                                );
                            });
                    });
                });
        });
}


fn contains_unquoted_template_var(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        if !in_str {
            if bytes[i] == b'"' {
                in_str = true;
                i += 1;
            } else if text[i..].starts_with("{{") && text[i + 2..].contains("}}") {
                return true;
            } else {
                i += 1;
            }
        } else if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
        } else if bytes[i] == b'"' {
            in_str = false;
            i += 1;
        } else {
            i += 1;
        }
    }
    false
}

fn sanitize_json_template_for_validation(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        if !in_str {
            if bytes[i] == b'"' {
                in_str = true;
                out.push('"');
                i += 1;
            } else if text[i..].starts_with("{{") {
                if let Some(end_rel) = text[i + 2..].find("}}") {
                    out.push_str("null");
                    i = i + 2 + end_rel + 2;
                    continue;
                }
                out.push('{');
                i += 1;
            } else {
                let ch = text[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        } else if bytes[i] == b'\\' && i + 1 < bytes.len() {
            out.push(bytes[i] as char);
            out.push(bytes[i + 1] as char);
            i += 2;
        } else if bytes[i] == b'"' {
            in_str = false;
            out.push('"');
            i += 1;
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn json_eq_normalized(a: &str, b: &str) -> bool {
    let ta = a.trim();
    let tb = b.trim();
    if ta == tb {
        return true;
    }
    let sa = sanitize_json_template_for_validation(ta);
    let sb = sanitize_json_template_for_validation(tb);
    match (
        serde_json::from_str::<serde_json::Value>(&sa),
        serde_json::from_str::<serde_json::Value>(&sb),
    ) {
        (Ok(va), Ok(vb)) => va == vb && ta.split_whitespace().eq(tb.split_whitespace()),
        _ => false,
    }
}

fn spec_matches_preset(
    cur: &rona_ai::HttpEndpointSpec,
    preset: &rona_ai::HttpEndpointSpec,
) -> bool {
    cur.method.eq_ignore_ascii_case(&preset.method)
        && cur.endpoint_path.trim() == preset.endpoint_path.trim()
        && cur.body_mode == preset.body_mode
        && cur.query_params == preset.query_params
        && cur.headers == preset.headers
        && cur.multipart_fields == preset.multipart_fields
        && cur.raw_body.trim() == preset.raw_body.trim()
        && cur.pre_upload == preset.pre_upload
        && cur.polling == preset.polling
        && json_eq_normalized(&cur.body_json, &preset.body_json)
        && json_eq_normalized(&cur.response_mapping, &preset.response_mapping)
}

fn method_and_path_bar(
    ui: &mut egui::Ui,
    id_salt: &str,
    method: &mut String,
    endpoint_path: &mut String,
    endpoint_hint: &str,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let methods = ["POST", "GET", "PUT", "PATCH"];
        let cur_method = if method.trim().is_empty() {
            "POST".to_string()
        } else {
            method.trim().to_string()
        };
        egui::ComboBox::from_id_salt((id_salt, "method"))
            .width(68.0)
            .icon(combo_chevron_icon)
            .selected_text(RichText::new(&cur_method).size(11.0).strong())
            .show_ui(ui, |ui| {
                for m in methods {
                    if ui.selectable_label(cur_method.eq_ignore_ascii_case(m), m).clicked() {
                        *method = m.to_string();
                    }
                }
            });

        egui::Frame::NONE
            .fill(theme::INPUT)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_SM))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(80.0));
                ui.add(
                    egui::TextEdit::singleline(endpoint_path)
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .hint_text(RichText::new(endpoint_hint).color(theme::SUBTLE_FOREGROUND)),
                );
            });
    });
}

/// Daftar variabel terstruktur di tab `Vars` dengan tombol Copy di sebelah kanan.
fn vars_list_view(ui: &mut egui::Ui, vars: &[(&str, &str)]) {
    let total_w = ui.available_width().max(160.0);
    let mut divider_ys: Vec<f32> = Vec::new();

    let frame_resp = egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(0))
        .show(ui, |ui| {
            ui.set_min_width(total_w);
            ui.set_max_width(total_w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            for (idx, &(var_name, desc)) in vars.iter().enumerate() {
                let row_resp = ui.allocate_ui_with_layout(
                    Vec2::new(total_w, 34.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new((total_w - 46.0).max(80.0), 34.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(var_name)
                                        .monospace()
                                        .size(11.0)
                                        .color(Color32::from_rgb(0xE5, 0xC0, 0x7B)),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(desc)
                                            .size(9.5)
                                            .color(theme::MUTED_FOREGROUND),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.add_space(6.0);
                                if icon_button(
                                    ui,
                                    Icon::Copy,
                                    false,
                                    ButtonSize::Small,
                                    "Salin variabel",
                                )
                                .clicked()
                                {
                                    ui.ctx().copy_text(var_name.to_string());
                                }
                            },
                        );
                    },
                );
                if idx + 1 < vars.len() {
                    divider_ys.push(row_resp.response.rect.max.y);
                }
            }
        });

    let outer = frame_resp.response.rect;
    for y in divider_ys {
        ui.painter().line_segment(
            [egui::pos2(outer.min.x, y), egui::pos2(outer.max.x, y)],
            Stroke::new(1.0, theme::BORDER),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn body_mode_editor(
    ui: &mut egui::Ui,
    id_prefix: &str,
    body_mode: &mut rona_ai::HttpBodyMode,
    multipart_fields: &mut Vec<rona_ai::HttpKeyValue>,
    raw_body: &mut String,
    body_json: &mut String,
    body_hint: &str,
    json_rows: usize,
) {
    let all_modes = [
        rona_ai::HttpBodyMode::Multipart,
        rona_ai::HttpBodyMode::Binary,
        rona_ai::HttpBodyMode::Json,
        rona_ai::HttpBodyMode::None,
    ];
    select_row(
        ui,
        &format!("{id_prefix}_body_mode"),
        "Mode Body",
        body_mode.label(),
        |ui| {
            for m in all_modes {
                if ui.selectable_label(*body_mode == m, m.label()).clicked() {
                    *body_mode = m;
                }
            }
        },
    );

    match *body_mode {
        rona_ai::HttpBodyMode::Multipart => {
            name_value_table_editor(ui, id_prefix, "multipart", multipart_fields);
        }
        rona_ai::HttpBodyMode::Binary => {
            text_field(ui, "Raw / Binary Payload", raw_body, "{{audio}}");
        }
        rona_ai::HttpBodyMode::Json => {
            json_code_editor_field(
                ui,
                &format!("{id_prefix}_body_json"),
                "JSON Body",
                body_json,
                json_rows,
                body_hint,
            );
        }
        rona_ai::HttpBodyMode::None => {
            ui.label(
                RichText::new("Request dikirim tanpa body.")
                    .size(10.5)
                    .color(theme::MUTED_FOREGROUND),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn http_request_block(
    ui: &mut egui::Ui,
    id_prefix: &str,
    method: &mut String,
    endpoint_path: &mut String,
    query_params: &mut Vec<rona_ai::HttpKeyValue>,
    headers: &mut Vec<rona_ai::HttpKeyValue>,
    body_mode: &mut rona_ai::HttpBodyMode,
    multipart_fields: &mut Vec<rona_ai::HttpKeyValue>,
    raw_body: &mut String,
    body_json: &mut String,
    response_mapping: &mut String,
    available_vars: &[(&str, &str)],
    endpoint_hint: &str,
    body_hint: &str,
    mapping_label: &str,
    mapping_hint: &str,
    default_tab: usize,
) {
    method_and_path_bar(ui, id_prefix, method, endpoint_path, endpoint_hint);

    let tab_id = egui::Id::unique((id_prefix, "http_tab"));
    let mut active_tab = ui
        .data_mut(|d| *d.get_temp_mut_or::<usize>(tab_id, default_tab))
        .min(4);

    ui.add_space(2.0);
    if let Some(next_tab) = segmented_group(
        ui,
        &format!("{id_prefix}_tabs"),
        &[
            (None, "Params", active_tab == 0),
            (None, "Body", active_tab == 1),
            (None, "Headers", active_tab == 2),
            (None, "Mapping", active_tab == 3),
            (None, "Vars", active_tab == 4),
        ],
    ) {
        active_tab = next_tab;
        ui.data_mut(|d| d.insert_temp(tab_id, active_tab));
    }

    match active_tab {
        0 => {
            name_value_table_editor(ui, id_prefix, "params", query_params);
        }
        1 => {
            body_mode_editor(
                ui,
                id_prefix,
                body_mode,
                multipart_fields,
                raw_body,
                body_json,
                body_hint,
                6,
            );
        }
        2 => {
            name_value_table_editor(ui, id_prefix, "headers", headers);
        }
        3 => {
            json_code_editor_field(
                ui,
                &format!("{id_prefix}_resp_mapping"),
                mapping_label,
                response_mapping,
                6,
                mapping_hint,
            );
        }
        _ => {
            vars_list_view(ui, available_vars);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn http_endpoint_editor(
    ui: &mut egui::Ui,
    id_prefix: &str,
    spec: &mut rona_ai::HttpEndpointSpec,
    presets: &[(&str, fn() -> rona_ai::HttpEndpointSpec)],
    available_vars: &[(&str, &str)],
    endpoint_hint: &str,
    body_hint: &str,
    mapping_hint: &str,
) {
    // 1. Preset selector (simpel tanpa tanda kurung + Custom)
    let matched_preset = presets
        .iter()
        .find(|(_, make)| spec_matches_preset(spec, &make()))
        .map(|(name, _)| *name)
        .unwrap_or("Custom");

    select_row(
        ui,
        &format!("{id_prefix}_preset"),
        "Preset",
        matched_preset,
        |ui| {
            for (name, make) in presets {
                if ui.selectable_label(matched_preset == *name, *name).clicked() {
                    *spec = make();
                }
            }
            let _ = ui.selectable_label(matched_preset == "Custom", "Custom");
        },
    );

    // 2. Request Utama (komponen universal: Method + Path + Params | Body | Headers | Mapping | Vars)
    ui.label(
        RichText::new("Request")
            .size(11.0)
            .color(theme::MUTED_FOREGROUND),
    );
    http_request_block(
        ui,
        id_prefix,
        &mut spec.method,
        &mut spec.endpoint_path,
        &mut spec.query_params,
        &mut spec.headers,
        &mut spec.body_mode,
        &mut spec.multipart_fields,
        &mut spec.raw_body,
        &mut spec.body_json,
        &mut spec.response_mapping,
        available_vars,
        endpoint_hint,
        body_hint,
        "Response Mapping (JSON)",
        mapping_hint,
        1,
    );

    // 3. Flow di luar Request Utama — memakai komponen UI Request universal yang sama tanpa wrapper kotak
    ui.add_space(4.0);
    switch_row(
        ui,
        &format!("{id_prefix}_pre_upload_en"),
        "Pre-Upload Request",
        &mut spec.pre_upload.enabled,
    );
    if spec.pre_upload.enabled {
        let pre_id = format!("{id_prefix}_pre");
        http_request_block(
            ui,
            &pre_id,
            &mut spec.pre_upload.method,
            &mut spec.pre_upload.endpoint_path,
            &mut spec.pre_upload.query_params,
            &mut spec.pre_upload.headers,
            &mut spec.pre_upload.body_mode,
            &mut spec.pre_upload.multipart_fields,
            &mut spec.pre_upload.raw_body,
            &mut spec.pre_upload.body_json,
            &mut spec.pre_upload.response_mapping,
            available_vars,
            "/upload",
            "{}",
            "Output Variable Mapping (JSON)",
            "{\n  \"upload_url\": \"upload_url\"\n}",
            1,
        );
    }

    ui.add_space(2.0);
    switch_row(
        ui,
        &format!("{id_prefix}_poll_en"),
        "Async Polling",
        &mut spec.polling.enabled,
    );
    if spec.polling.enabled {
        let poll_id = format!("{id_prefix}_poll");
        http_request_block(
            ui,
            &poll_id,
            &mut spec.polling.method,
            &mut spec.polling.endpoint_path,
            &mut spec.polling.query_params,
            &mut spec.polling.headers,
            &mut spec.polling.body_mode,
            &mut spec.polling.multipart_fields,
            &mut spec.polling.raw_body,
            &mut spec.polling.body_json,
            &mut spec.polling.response_mapping,
            available_vars,
            "/transcript/{{job_id}}",
            "{}",
            "Polling Mapping (JSON)",
            "{\n  \"job_id_path\": \"id\",\n  \"status_path\": \"status\",\n  \"done_value\": \"completed\",\n  \"error_value\": \"error\",\n  \"interval_ms\": 1500\n}",
            3,
        );
    }
}

/// Tabel input minimal `Name | Value` dengan garis grid 1px penuh dan kolom lurus sempurna.
fn name_value_table_editor(
    ui: &mut egui::Ui,
    id_prefix: &str,
    kind: &str,
    rows: &mut Vec<rona_ai::HttpKeyValue>,
) {
    let mut remove_idx: Option<usize> = None;
    let draft_k_id = egui::Id::unique((id_prefix, kind, "draft_k"));
    let draft_v_id = egui::Id::unique((id_prefix, kind, "draft_v"));
    let mut draft_k = ui.data_mut(|d| d.get_temp::<String>(draft_k_id).unwrap_or_default());
    let mut draft_v = ui.data_mut(|d| d.get_temp::<String>(draft_v_id).unwrap_or_default());

    let row_h = 28.0;
    let total_w = ui.available_width().max(160.0);
    let split_x = (total_w * 0.42).round();
    let left_w = split_x;
    let right_w = (total_w - split_x).max(60.0);
    let mut divider_ys: Vec<f32> = Vec::new();

    let frame_resp = egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(0))
        .show(ui, |ui| {
            ui.set_min_width(total_w);
            ui.set_max_width(total_w);
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Header row: Name | Value (exact fixed cell width agar lurus presisi dengan input di bawah)
            let hdr_resp = ui.allocate_ui_with_layout(
                Vec2::new(total_w, row_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_size(Vec2::new(total_w, row_h));
                    ui.set_max_size(Vec2::new(total_w, row_h));
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_size(Vec2::new(left_w, row_h));
                            ui.set_max_size(Vec2::new(left_w, row_h));
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Name")
                                    .size(11.5)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            );
                        },
                    );
                    ui.allocate_ui_with_layout(
                        Vec2::new(right_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_size(Vec2::new(right_w, row_h));
                            ui.set_max_size(Vec2::new(right_w, row_h));
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Value")
                                    .size(11.5)
                                    .strong()
                                    .color(theme::FOREGROUND),
                            );
                        },
                    );
                },
            );
            divider_ys.push(hdr_resp.response.rect.max.y);

            // Committed rows
            for (idx, row) in rows.iter_mut().enumerate() {
                ui.push_id((id_prefix, kind, idx), |ui| {
                    let row_resp = ui.allocate_ui_with_layout(
                        Vec2::new(total_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_size(Vec2::new(total_w, row_h));
                            ui.set_max_size(Vec2::new(total_w, row_h));
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, row_h),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_size(Vec2::new(left_w, row_h));
                                    ui.set_max_size(Vec2::new(left_w, row_h));
                                    ui.add_space(10.0);
                                    ui.add(
                                        egui::TextEdit::singleline(&mut row.key)
                                            .frame(egui::Frame::NONE)
                                            .margin(Margin::same(0))
                                            .desired_width((left_w - 16.0).max(32.0))
                                            .hint_text(
                                                RichText::new("Name")
                                                    .size(11.5)
                                                    .color(theme::SUBTLE_FOREGROUND),
                                            ),
                                    );
                                },
                            );
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, row_h),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_min_size(Vec2::new(right_w, row_h));
                                    ui.set_max_size(Vec2::new(right_w, row_h));
                                    ui.add_space(10.0);
                                    ui.add(
                                        egui::TextEdit::singleline(&mut row.value)
                                            .frame(egui::Frame::NONE)
                                            .margin(Margin::same(0))
                                            .desired_width((right_w - 36.0).max(32.0))
                                            .hint_text(
                                                RichText::new("Value")
                                                    .size(11.5)
                                                    .color(theme::SUBTLE_FOREGROUND),
                                            ),
                                    );
                                    if icon_button(
                                        ui,
                                        Icon::Close,
                                        false,
                                        ButtonSize::Small,
                                        "Hapus baris",
                                    )
                                    .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                },
                            );
                        },
                    );
                    divider_ys.push(row_resp.response.rect.max.y);
                });
            }

            // Trailing blank row (auto-commit saat user mulai mengetik)
            ui.push_id((id_prefix, kind, "trailing_blank"), |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(total_w, row_h),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_size(Vec2::new(total_w, row_h));
                        ui.set_max_size(Vec2::new(total_w, row_h));
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_ui_with_layout(
                            Vec2::new(left_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_size(Vec2::new(left_w, row_h));
                                ui.set_max_size(Vec2::new(left_w, row_h));
                                ui.add_space(10.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft_k)
                                        .frame(egui::Frame::NONE)
                                        .margin(Margin::same(0))
                                        .desired_width((left_w - 16.0).max(32.0))
                                        .hint_text(
                                            RichText::new("Name")
                                                .size(11.5)
                                                .color(theme::SUBTLE_FOREGROUND),
                                        ),
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_size(Vec2::new(right_w, row_h));
                                ui.set_max_size(Vec2::new(right_w, row_h));
                                ui.add_space(10.0);
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft_v)
                                        .frame(egui::Frame::NONE)
                                        .margin(Margin::same(0))
                                        .desired_width((right_w - 16.0).max(32.0))
                                        .hint_text(
                                            RichText::new("Value")
                                                .size(11.5)
                                                .color(theme::SUBTLE_FOREGROUND),
                                        ),
                                );
                            },
                        );
                    },
                );
            });
        });

    // Gambar semua garis grid 1px di painter luar (tidak terpotong clip rect baris)
    let outer = frame_resp.response.rect;
    let vx = outer.min.x + split_x;
    ui.painter().line_segment(
        [egui::pos2(vx, outer.min.y), egui::pos2(vx, outer.max.y)],
        Stroke::new(1.0, theme::BORDER),
    );
    for y in divider_ys {
        ui.painter().line_segment(
            [egui::pos2(outer.min.x, y), egui::pos2(outer.max.x, y)],
            Stroke::new(1.0, theme::BORDER),
        );
    }

    if let Some(idx) = remove_idx {
        rows.remove(idx);
    }

    if !draft_k.is_empty() || !draft_v.is_empty() {
        rows.push(rona_ai::HttpKeyValue {
            enabled: true,
            key: std::mem::take(&mut draft_k),
            value: std::mem::take(&mut draft_v),
        });
    }
    ui.data_mut(|d| {
        d.insert_temp(draft_k_id, draft_k);
        d.insert_temp(draft_v_id, draft_v);
    });
}
