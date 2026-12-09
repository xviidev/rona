use crate::components::icons::Icon;
use crate::settings::{
    clear_cache_dir, dir_size_stats, format_bytes, AppSettings, SttProviderKind,
};
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use std::sync::mpsc::{self, Receiver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Storage,
    Llm,
    Subtitle,
    ImageGen,
    Mcp,
}

impl SettingsTab {
    const ALL: &'static [Self] = &[
        Self::Storage,
        Self::Llm,
        Self::Subtitle,
        Self::ImageGen,
        Self::Mcp,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Storage => "Penyimpanan",
            Self::Llm => "LLM Rona Make",
            Self::Subtitle => "Auto Subtitle",
            Self::ImageGen => "Image Generator",
            Self::Mcp => "MCP Server",
        }
    }
}

pub struct SettingsModalState {
    pub open: bool,
    pub active_tab: SettingsTab,
    pub show_llm_key: bool,
    pub show_aai_key: bool,
    pub show_whisper_key: bool,
    pub show_image_key: bool,
    pub cache_summary: Option<(u64, usize)>,
    pub feedback: Option<(bool, String)>,
    pub testing_llm: bool,
    test_rx: Option<Receiver<Result<String, String>>>,
}

impl Default for SettingsModalState {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: SettingsTab::Storage,
            show_llm_key: false,
            show_aai_key: false,
            show_whisper_key: false,
            show_image_key: false,
            cache_summary: None,
            feedback: None,
            testing_llm: false,
            test_rx: None,
        }
    }
}

impl SettingsModalState {
    pub fn open_modal(&mut self, settings: &AppSettings) {
        self.open = true;
        self.feedback = None;
        self.cache_summary = Some(dir_size_stats(&settings.cache_dir_path()));
    }

    pub fn poll_async(&mut self) {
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
    }
}

/// Menampilkan jendela modal Pengaturan Rona. Mengembalikan `true` jika pengaturan disimpan.
pub fn show(
    ctx: &egui::Context,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) -> bool {
    state.poll_async();
    if !state.open {
        return false;
    }

    let mut saved = false;
    let mut should_close = false;

    egui::Window::new("Pengaturan Rona")
        .id(egui::Id::unique("rona_settings_modal"))
        .title_bar(false)
        .collapsible(false)
        .resizable(true)
        .default_size(Vec2::new(720.0, 520.0))
        .min_size(Vec2::new(620.0, 440.0))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::NONE
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER_HOVER))
                .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            // Header Modal
            ui.horizontal(|ui| {
                ui.add(Icon::Properties.image(18.0, theme::PRIMARY));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Pengaturan Aplikasi & AI")
                        .size(16.0)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Tutup").size(12.0).color(theme::MUTED_FOREGROUND),
                            )
                            .fill(theme::CONTROL_BG)
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                        )
                        .clicked()
                    {
                        should_close = true;
                    }
                });
            });

            ui.add_space(10.0);

            // Tab Strip
            ui.horizontal_wrapped(|ui| {
                for &tab in SettingsTab::ALL {
                    let active = state.active_tab == tab;
                    let fill = if active {
                        theme::PRIMARY
                    } else {
                        theme::SIDEBAR
                    };
                    let fg = if active {
                        theme::PRIMARY_FOREGROUND
                    } else {
                        theme::MUTED_FOREGROUND
                    };
                    if ui
                        .add(
                            egui::Button::new(RichText::new(tab.label()).size(12.0).color(fg))
                                .fill(fill)
                                .stroke(Stroke::new(
                                    1.0,
                                    if active { theme::PRIMARY } else { theme::BORDER },
                                ))
                                .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                        )
                        .clicked()
                    {
                        state.active_tab = tab;
                    }
                }
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            // Konten Tab
            egui::ScrollArea::vertical()
                .max_height(340.0)
                .auto_shrink([false, false])
                .show(ui, |ui| match state.active_tab {
                    SettingsTab::Storage => show_storage_tab(ui, state, settings),
                    SettingsTab::Llm => show_llm_tab(ui, state, settings),
                    SettingsTab::Subtitle => show_subtitle_tab(ui, state, settings),
                    SettingsTab::ImageGen => show_image_tab(ui, state, settings),
                    SettingsTab::Mcp => show_mcp_tab(ui, settings),
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            // Footer: Feedback + Tombol Simpan
            ui.horizontal(|ui| {
                if let Some((ok, ref msg)) = state.feedback {
                    let color = if ok {
                        theme::STILL_INK
                    } else {
                        Color32::from_rgb(0xf8, 0x71, 0x71)
                    };
                    ui.label(RichText::new(msg).size(11.5).color(color));
                } else {
                    ui.label(
                        RichText::new(format!(
                            "File konfigurasi: {}",
                            AppSettings::config_path().display()
                        ))
                        .size(10.5)
                        .color(theme::SUBTLE_FOREGROUND),
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Simpan Pengaturan")
                                    .size(12.5)
                                    .strong()
                                    .color(theme::PRIMARY_FOREGROUND),
                            )
                            .fill(theme::PRIMARY)
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                        )
                        .clicked()
                    {
                        match settings.save() {
                            Ok(_) => {
                                settings.apply_runtime_preferences();
                                state.feedback =
                                    Some((true, "Pengaturan berhasil disimpan.".to_string()));
                                saved = true;
                            }
                            Err(e) => {
                                state.feedback = Some((false, e));
                            }
                        }
                    }
                });
            });
        });

    if should_close {
        state.open = false;
    }

    saved
}

fn dir_picker_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(
        RichText::new(label)
            .size(12.0)
            .strong()
            .color(theme::FOREGROUND),
    );
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(value)
                .desired_width(ui.available_width() - 90.0)
                .hint_text(hint),
        );
        if ui
            .add(
                egui::Button::new(RichText::new("Pilih...").size(11.5))
                    .fill(theme::CONTROL_BG)
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
            )
            .clicked()
        {
            if let Some(dir) = rfd::FileDialog::new().set_title(label).pick_folder() {
                *value = dir.to_string_lossy().to_string();
            }
        }
    });
    ui.add_space(6.0);
}

fn secret_input_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    show_plain: &mut bool,
    hint: &str,
) {
    ui.label(
        RichText::new(label)
            .size(12.0)
            .strong()
            .color(theme::FOREGROUND),
    );
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(value)
                .password(!*show_plain)
                .desired_width(ui.available_width() - 90.0)
                .hint_text(hint),
        );
        let toggle_txt = if *show_plain { "Sembunyi" } else { "Lihat" };
        if ui
            .add(
                egui::Button::new(RichText::new(toggle_txt).size(11.5))
                    .fill(theme::CONTROL_BG)
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
            )
            .clicked()
        {
            *show_plain = !*show_plain;
        }
    });
    ui.add_space(6.0);
}

fn show_storage_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) {
    dir_picker_row(
        ui,
        "Folder Proyek Default (.rona)",
        &mut settings.storage.projects_dir,
        "Folder tempat proyek .rona disimpan",
    );
    dir_picker_row(
        ui,
        "Folder Ekspor Video & Gambar",
        &mut settings.storage.exports_dir,
        "Folder default hasil ekspor",
    );
    dir_picker_row(
        ui,
        "Folder Cache, Proxy & Aset AI",
        &mut settings.storage.cache_dir,
        "Folder cache sementara & aset generate AI",
    );
    dir_picker_row(
        ui,
        "Folder Paket & Template Pengguna",
        &mut settings.storage.packages_dir,
        "Folder paket elemen/template lokal",
    );

    ui.add_space(4.0);
    ui.checkbox(
        &mut settings.storage.prefer_native_media_backend,
        RichText::new(
            "Utamakan Backend Media Native OS (Windows Media Foundation + Pure-Rust Symphonia tanpa FFmpeg)",
        )
        .size(12.0)
        .color(theme::FOREGROUND),
    );
    ui.add_space(6.0);

    ui.label(
        RichText::new("Path FFmpeg Opsional (Fallback saja, kosongkan jika tidak perlu)")
            .size(11.5)
            .color(theme::MUTED_FOREGROUND),
    );
    ui.add(
        egui::TextEdit::singleline(&mut settings.storage.ffmpeg_path)
            .desired_width(ui.available_width() - 16.0)
            .hint_text("Otomatis / tidak wajib digunakan"),
    );

    ui.add_space(10.0);
    let (bytes, files) = state
        .cache_summary
        .unwrap_or_else(|| dir_size_stats(&settings.cache_dir_path()));
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Ukuran Cache: {} ({} file)",
                format_bytes(bytes),
                files
            ))
            .size(12.0)
            .color(theme::MUTED_FOREGROUND),
        );
        if ui
            .add(
                egui::Button::new(RichText::new("Bersihkan Cache").size(11.5))
                    .fill(theme::CONTROL_BG)
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
            )
            .clicked()
        {
            match clear_cache_dir(&settings.cache_dir_path()) {
                Ok(n) => {
                    state.cache_summary = Some(dir_size_stats(&settings.cache_dir_path()));
                    state.feedback = Some((true, format!("Cache dibersihkan ({n} item dihapus).")));
                }
                Err(e) => state.feedback = Some((false, e)),
            }
        }
    });
}

fn show_llm_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) {
    ui.label(
        RichText::new("Preset Provider OpenAI-Compatible")
            .size(12.0)
            .strong()
            .color(theme::FOREGROUND),
    );
    ui.horizontal_wrapped(|ui| {
        for preset in [
            "OpenAI",
            "OpenRouter",
            "Groq",
            "DeepSeek",
            "Ollama Lokal",
            "LM Studio",
        ] {
            let active = settings.llm.preset == preset;
            if ui
                .add(
                    egui::Button::new(RichText::new(preset).size(11.5).color(if active {
                        theme::PRIMARY_FOREGROUND
                    } else {
                        theme::FOREGROUND
                    }))
                    .fill(if active {
                        theme::PRIMARY
                    } else {
                        theme::CONTROL_BG
                    })
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                )
                .clicked()
            {
                settings.llm.apply_preset(preset);
            }
        }
    });
    ui.add_space(8.0);

    ui.label(RichText::new("Base URL API").size(12.0).strong());
    ui.add(
        egui::TextEdit::singleline(&mut settings.llm.base_url)
            .desired_width(ui.available_width() - 16.0)
            .hint_text("https://api.openai.com/v1"),
    );
    ui.add_space(6.0);

    secret_input_row(
        ui,
        "API Key LLM",
        &mut settings.llm.api_key,
        &mut state.show_llm_key,
        "sk-... (kosongkan untuk Ollama / LM Studio lokal)",
    );

    ui.label(RichText::new("Nama Model").size(12.0).strong());
    ui.add(
        egui::TextEdit::singleline(&mut settings.llm.model)
            .desired_width(ui.available_width() - 16.0)
            .hint_text("gpt-4o-mini / claude / qwen2.5:14b"),
    );
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.label(RichText::new("Temperature:").size(12.0));
        ui.add(egui::Slider::new(&mut settings.llm.temperature, 0.0..=1.2).fixed_decimals(2));
        ui.add_space(16.0);
        ui.label(RichText::new("Maks Langkah Tool:").size(12.0));
        ui.add(egui::DragValue::new(&mut settings.llm.max_steps).range(1..=25));
    });
    ui.add_space(8.0);

    ui.label(
        RichText::new("Instruksi Tambahan Sistem (Opsional)")
            .size(12.0)
            .strong(),
    );
    ui.add(
        egui::TextEdit::multiline(&mut settings.llm.system_prompt_extra)
            .desired_rows(2)
            .desired_width(ui.available_width() - 16.0)
            .hint_text("Contoh: Selalu gunakan gaya desain minimalis warna gelap."),
    );
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        let btn_label = if state.testing_llm {
            "Menguji Koneksi..."
        } else {
            "Tes Koneksi LLM"
        };
        if ui
            .add_enabled(
                !state.testing_llm,
                egui::Button::new(RichText::new(btn_label).size(12.0))
                    .fill(theme::SPARK_SURFACE)
                    .stroke(Stroke::new(1.0, theme::SPARK_INK))
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
            )
            .clicked()
        {
            match settings.build_llm_client() {
                Ok(client) => {
                    let (tx, rx) = mpsc::channel();
                    state.testing_llm = true;
                    state.test_rx = Some(rx);
                    state.feedback = Some((true, "Menghubungi endpoint LLM...".to_string()));
                    let ctx_clone = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let res = client.test_connection().map_err(|e| e.to_string());
                        let _ = tx.send(res);
                        ctx_clone.request_repaint();
                    });
                }
                Err(e) => {
                    state.feedback = Some((false, e));
                }
            }
        }
    });
}

fn show_subtitle_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) {
    ui.label(
        RichText::new("Provider Auto Subtitle (Zero-FFmpeg Pure-Rust Audio Extraction)")
            .size(12.0)
            .strong()
            .color(theme::FOREGROUND),
    );
    ui.label(
        RichText::new(
            "Audio dari klip video/audio diekstrak langsung ke WAV 16 kHz mono oleh symphonia tanpa membutuhkan FFmpeg.",
        )
        .size(11.0)
        .color(theme::MUTED_FOREGROUND),
    );
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.radio_value(
            &mut settings.stt.provider,
            SttProviderKind::AssemblyAi,
            "AssemblyAI API",
        );
        ui.radio_value(
            &mut settings.stt.provider,
            SttProviderKind::OpenAiWhisper,
            "Whisper API (OpenAI / Groq)",
        );
        ui.radio_value(
            &mut settings.stt.provider,
            SttProviderKind::LocalWhisper,
            "Whisper Lokal (CLI)",
        );
    });
    ui.add_space(8.0);

    secret_input_row(
        ui,
        "AssemblyAI API Key",
        &mut settings.stt.assemblyai_api_key,
        &mut state.show_aai_key,
        "API key dari dashboard AssemblyAI",
    );

    ui.label(
        RichText::new("Whisper API Base URL (OpenAI atau Groq)")
            .size(12.0)
            .strong(),
    );
    ui.add(
        egui::TextEdit::singleline(&mut settings.stt.whisper_base_url)
            .desired_width(ui.available_width() - 16.0)
            .hint_text("https://api.openai.com/v1 atau https://api.groq.com/openai/v1"),
    );
    ui.add_space(6.0);

    secret_input_row(
        ui,
        "Whisper API Key",
        &mut settings.stt.whisper_api_key,
        &mut state.show_whisper_key,
        "sk-... atau gsk_...",
    );

    ui.horizontal(|ui| {
        ui.label(RichText::new("Model Whisper:").size(12.0));
        ui.add(
            egui::TextEdit::singleline(&mut settings.stt.whisper_model)
                .desired_width(180.0)
                .hint_text("whisper-1 / whisper-large-v3"),
        );
        ui.add_space(12.0);
        ui.label(RichText::new("Bahasa (ISO):").size(12.0));
        ui.add(
            egui::TextEdit::singleline(&mut settings.stt.language)
                .desired_width(70.0)
                .hint_text("id / en"),
        );
    });
}

fn show_image_tab(
    ui: &mut egui::Ui,
    state: &mut SettingsModalState,
    settings: &mut AppSettings,
) {
    ui.label(
        RichText::new("Konfigurasi AI Image Generator (OpenAI-Compatible /images/generations)")
            .size(12.0)
            .strong(),
    );
    ui.add_space(6.0);

    ui.label(RichText::new("Base URL Image API").size(12.0).strong());
    ui.add(
        egui::TextEdit::singleline(&mut settings.image_gen.base_url)
            .desired_width(ui.available_width() - 16.0)
            .hint_text("https://api.openai.com/v1"),
    );
    ui.add_space(6.0);

    secret_input_row(
        ui,
        "API Key Image Generator (kosongkan untuk memakai API Key LLM)",
        &mut settings.image_gen.api_key,
        &mut state.show_image_key,
        "sk-...",
    );

    ui.horizontal(|ui| {
        ui.label(RichText::new("Model:").size(12.0));
        ui.add(
            egui::TextEdit::singleline(&mut settings.image_gen.model)
                .desired_width(180.0)
                .hint_text("gpt-image-1 / dall-e-3"),
        );
        ui.add_space(12.0);
        ui.label(RichText::new("Ukuran Default:").size(12.0));
        egui::ComboBox::from_id_salt("img_gen_size_combo")
            .selected_text(&settings.image_gen.default_size)
            .show_ui(ui, |ui| {
                for sz in ["1024x1024", "1024x1536", "1536x1024", "512x512"] {
                    ui.selectable_value(&mut settings.image_gen.default_size, sz.to_string(), sz);
                }
            });
    });
}

fn show_mcp_tab(ui: &mut egui::Ui, settings: &mut AppSettings) {
    let tool_count = rona_mcp::RonaMcpServer::standard_tools().len();
    ui.label(
        RichText::new(format!("Rona MCP Server — {tool_count} Tool Standar (Rona Script-First)"))
            .size(13.0)
            .strong()
            .color(theme::FOREGROUND),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Rona dapat dijalankan sebagai server MCP JSON-RPC 2.0 via stdio agar klien eksternal (Claude Desktop, Cursor, Windsurf, dll.) dapat langsung mengedit proyek .rona.",
        )
        .size(11.5)
        .color(theme::MUTED_FOREGROUND),
    );
    ui.add_space(8.0);

    let cmd_preview = "rona-app --mcp-stdio \"path/ke/proyek.rona\"";
    egui::Frame::NONE
        .fill(theme::INPUT)
        .stroke(Stroke::new(1.0, theme::BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(cmd_preview)
                        .monospace()
                        .size(11.5)
                        .color(theme::SPARK_INK),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Salin").size(11.0))
                                .fill(theme::CONTROL_BG),
                        )
                        .clicked()
                    {
                        ui.ctx().copy_text(cmd_preview.to_string());
                    }
                });
            });
        });

    ui.add_space(10.0);
    ui.checkbox(
        &mut settings.mcp.allow_destructive_tools,
        "Izinkan tool destruktif (hapus node / potong klip) dari Rona Make",
    );
    ui.checkbox(
        &mut settings.mcp.auto_attach_generated_assets,
        "Otomatis daftarkan gambar hasil AI ke pustaka aset proyek",
    );
    ui.checkbox(
        &mut settings.mcp.log_tool_calls,
        "Tampilkan riwayat detail setiap pemanggilan tool MCP di panel Rona Make",
    );
}
