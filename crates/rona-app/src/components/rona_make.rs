use crate::components::icons::Icon;
use crate::settings::AppSettings;
use crate::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use rona_ai::LlmMessage;
use rona_core::Rona;
use rona_mcp::{RonaMcpServer, RonaMcpSession};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum ChatRole {
    User,
    Assistant,
    Tool { name: String, ok: bool },
    Error,
}

#[derive(Debug, Clone)]
pub struct ChatEntry {
    pub role: ChatRole,
    pub text: String,
}

pub struct RonaMakeCompleted {
    pub updated_root: Rona,
    pub mutated: bool,
    pub generated_assets: Vec<(String, PathBuf)>,
    #[allow(dead_code)]
    pub summary: String,
}

enum MakeWorkerEvent {
    Status(String),
    ToolExecuted {
        name: String,
        ok: bool,
        preview: String,
    },
    AssistantReply(String),
    Completed(RonaMakeCompleted),
    Error(String),
}

pub struct RonaMakeState {
    pub open: bool,
    pub prompt_input: String,
    pub history: Vec<ChatEntry>,
    pub is_running: bool,
    pub live_status: String,
    rx: Option<Receiver<MakeWorkerEvent>>,
    cancel_flag: Option<Arc<AtomicBool>>,
}

impl Default for RonaMakeState {
    fn default() -> Self {
        Self {
            open: false,
            prompt_input: String::new(),
            history: vec![ChatEntry {
                role: ChatRole::Assistant,
                text: "Halo! Saya Rona Make. Minta saya membuat node, mengatur klip timeline, membuat Auto Subtitle, menghasilkan gambar AI, atau menulis script Rona langsung ke proyekmu.".to_string(),
            }],
            is_running: false,
            live_status: String::new(),
            rx: None,
            cancel_flag: None,
        }
    }
}

pub struct RonaMakeUiOutput {
    pub completed: Option<RonaMakeCompleted>,
    pub open_settings_requested: bool,
}

impl RonaMakeState {
    pub fn poll_worker(&mut self) -> Option<RonaMakeCompleted> {
        let mut completed = None;
        let mut done = false;
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    MakeWorkerEvent::Status(s) => {
                        self.live_status = s;
                    }
                    MakeWorkerEvent::ToolExecuted { name, ok, preview } => {
                        self.history.push(ChatEntry {
                            role: ChatRole::Tool { name, ok },
                            text: preview,
                        });
                    }
                    MakeWorkerEvent::AssistantReply(msg) => {
                        self.history.push(ChatEntry {
                            role: ChatRole::Assistant,
                            text: msg,
                        });
                    }
                    MakeWorkerEvent::Completed(res) => {
                        completed = Some(res);
                        done = true;
                    }
                    MakeWorkerEvent::Error(err) => {
                        self.history.push(ChatEntry {
                            role: ChatRole::Error,
                            text: err,
                        });
                        done = true;
                    }
                }
            }
        }
        if done {
            self.is_running = false;
            self.live_status.clear();
            self.rx = None;
            self.cancel_flag = None;
        }
        completed
    }

    pub fn cancel(&mut self) {
        if let Some(flag) = &self.cancel_flag {
            flag.store(true, Ordering::Relaxed);
        }
        self.live_status = "Membatalkan...".to_string();
    }

    pub fn start_prompt(
        &mut self,
        ctx: &egui::Context,
        user_prompt: String,
        active_root: Rona,
        studio_name: &str,
        settings: &AppSettings,
    ) {
        let prompt = user_prompt.trim().to_string();
        if prompt.is_empty() || self.is_running {
            return;
        }

        let client = match settings.build_llm_client() {
            Ok(c) => c,
            Err(err) => {
                self.history.push(ChatEntry {
                    role: ChatRole::Error,
                    text: err,
                });
                return;
            }
        };

        self.history.push(ChatEntry {
            role: ChatRole::User,
            text: prompt.clone(),
        });
        self.is_running = true;
        self.live_status = "Menyiapkan sesi MCP & LLM...".to_string();

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.rx = Some(rx);
        self.cancel_flag = Some(Arc::clone(&cancel));

        let ai_registry = settings.build_ai_registry();
        let asset_dir = settings.generated_assets_dir();
        let preferred_stt = settings.preferred_stt_provider_id().to_string();
        let max_steps = settings.llm.max_steps.clamp(1, 25);
        let extra_sys = settings.llm.system_prompt_extra.clone();
        let allow_destructive = settings.mcp.allow_destructive_tools;
        let studio = studio_name.to_string();
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let mut session = RonaMcpSession::with_ai_registry(active_root, ai_registry);
            session.asset_output_dir = Some(asset_dir);
            session.preferred_stt_provider = Some(preferred_stt);

            let tools = RonaMcpServer::openai_tools();
            let mut sys_prompt = format!(
                "You are Rona Make, the built-in AI agent inside Rona ({studio}). \
                 You are connected to the Rona MCP Server powered by the standard Rona Script API: \
                 1) Call `get_rona_api` when you need the active project structure or exact Rona Script API signatures (`rona.doc`, `rona.node`, `rona.input`, `rona.asset`). \
                 2) Use `run_rona_script` with standard Rona Script syntax to create, update, or remove nodes, configure canvas/styles/text, or write reactive animations (`persist_script: true`) in a single clean call. \
                 3) Use `edit_clip` for timeline clip operations (move/trim/split/delete), `auto_subtitle` for speech-to-text captions, and `generate_image_asset` for AI-generated images. \
                 Always execute requested changes directly via tools rather than only giving advice, and reply concisely in the user's language."
            );
            if !extra_sys.trim().is_empty() {
                sys_prompt.push_str("\n\nAdditional user instructions:\n");
                sys_prompt.push_str(extra_sys.trim());
            }

            let mut messages = vec![
                LlmMessage::system(sys_prompt),
                LlmMessage::user(prompt),
            ];
            let mut mutated = false;
            let mut final_text = String::new();

            for step in 1..=max_steps {
                if cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(MakeWorkerEvent::Error("Dibatalkan oleh pengguna.".to_string()));
                    ctx_clone.request_repaint();
                    return;
                }

                let _ = tx.send(MakeWorkerEvent::Status(format!(
                    "Langkah {step}/{max_steps}: Meminta keputusan LLM..."
                )));
                ctx_clone.request_repaint();

                let turn = match client.chat_with_tools(&messages, &tools) {
                    Ok(t) => t,
                    Err(e) => {
                        let _ = tx.send(MakeWorkerEvent::Error(format!("Gagal menghubungi LLM: {e}")));
                        ctx_clone.request_repaint();
                        return;
                    }
                };

                if turn.tool_calls.is_empty() {
                    final_text = turn.content.unwrap_or_else(|| "Selesai.".to_string());
                    let _ = tx.send(MakeWorkerEvent::AssistantReply(final_text.clone()));
                    break;
                }

                messages.push(LlmMessage::assistant(
                    turn.content.clone(),
                    turn.raw_tool_calls.clone(),
                ));

                for call in turn.tool_calls {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = tx.send(MakeWorkerEvent::Error(
                            "Dibatalkan oleh pengguna.".to_string(),
                        ));
                        ctx_clone.request_repaint();
                        return;
                    }

                    let _ = tx.send(MakeWorkerEvent::Status(format!(
                        "Menjalankan MCP tool: {}...",
                        call.name
                    )));
                    ctx_clone.request_repaint();

                    let is_destructive = call.name == "remove_node"
                        || (call.name == "edit_clip"
                            && call
                                .arguments
                                .get("action")
                                .and_then(|v| v.as_str())
                                == Some("delete"));

                    let tool_result = if is_destructive && !allow_destructive {
                        Err("Tool destruktif dinonaktifkan di Pengaturan -> MCP Server.".to_string())
                    } else {
                        session.execute_tool(&call.name, call.arguments.clone())
                    };

                    let (ok, payload_str) = match tool_result {
                        Ok(val) => {
                            if !matches!(
                                call.name.as_str(),
                                "get_rona_api" | "inspect_project"
                                    | "list_ai_providers"
                                    | "list_assets"
                                    | "get_script"
                            ) {
                                mutated = true;
                            }
                            (true, serde_json::to_string(&val).unwrap_or_else(|_| "{}".into()))
                        }
                        Err(e) => (false, serde_json::json!({ "error": e }).to_string()),
                    };

                    let preview = if payload_str.len() > 140 {
                        format!("{}...", &payload_str[..140])
                    } else {
                        payload_str.clone()
                    };
                    let _ = tx.send(MakeWorkerEvent::ToolExecuted {
                        name: call.name.clone(),
                        ok,
                        preview,
                    });
                    ctx_clone.request_repaint();

                    messages.push(LlmMessage::tool_result(call.id, payload_str));
                }
            }

            if final_text.is_empty() {
                final_text = "Eksekusi Rona Make selesai.".to_string();
                let _ = tx.send(MakeWorkerEvent::AssistantReply(final_text.clone()));
            }

            let _ = tx.send(MakeWorkerEvent::Completed(RonaMakeCompleted {
                updated_root: session.root,
                mutated,
                generated_assets: session.generated_assets,
                summary: final_text,
            }));
            ctx_clone.request_repaint();
        });
    }
}

/// Menampilkan panel sisi kanan Rona Make AI Agent.
pub fn show_drawer(
    ctx: &egui::Context,
    state: &mut RonaMakeState,
    active_root: &Rona,
    studio_name: &str,
    settings: &AppSettings,
) -> RonaMakeUiOutput {
    let completed = state.poll_worker();
    let mut open_settings_requested = false;

    if !state.open {
        return RonaMakeUiOutput {
            completed,
            open_settings_requested,
        };
    }

    let mut pending_prompt: Option<String> = None;

    let vp_h = (ctx.viewport_rect().height() - 64.0).max(400.0);
    egui::Window::new("Rona Make")
        .id(egui::Id::unique("rona_make_drawer"))
        .title_bar(false)
        .collapsible(false)
        .resizable(true)
        .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-10.0, 52.0))
        .default_size(Vec2::new(370.0, vp_h))
        .min_size(Vec2::new(310.0, 360.0))
        .max_size(Vec2::new(540.0, vp_h))
        .frame(
            egui::Frame::NONE
                .fill(theme::SIDEBAR)
                .stroke(Stroke::new(1.0, theme::BORDER_HOVER))
                .corner_radius(CornerRadius::same(theme::RADIUS_LG))
                .inner_margin(Margin::same(12)),
        )
        .show(ctx, |ui| {
            // Header Drawer
            ui.horizontal(|ui| {
                ui.add(Icon::Beautify.image(17.0, theme::FORMA_INK));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Rona Make")
                        .size(14.5)
                        .strong()
                        .color(theme::FOREGROUND),
                );
                egui::Frame::NONE
                    .fill(theme::FORMA_SURFACE)
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("MCP Agent")
                                .size(10.0)
                                .strong()
                                .color(theme::FORMA_INK),
                        );
                    });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("×").size(15.0).color(theme::MUTED_FOREGROUND),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE),
                        )
                        .clicked()
                    {
                        state.open = false;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Atur AI").size(11.0).color(theme::SPARK_INK),
                            )
                            .fill(theme::SPARK_SURFACE)
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                        )
                        .clicked()
                    {
                        open_settings_requested = true;
                    }
                });
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "Model: {}  •  STT: {}",
                    settings.llm.model,
                    settings.preferred_stt_provider_id()
                ))
                .size(10.5)
                .color(theme::SUBTLE_FOREGROUND),
            );
            ui.add_space(6.0);

            // Tombol Aksi Cepat
            ui.horizontal_wrapped(|ui| {
                let quick_actions = [
                    ("Auto Subtitle", "Jalankan auto_subtitle pada klip video/audio utama proyek ini dan tambahkan track subtitle ke timeline."),
                    ("Gambar AI", "Buat satu gambar latar belakang sinematik 1024x1024 dengan generate_image_asset lalu pasang ke kanvas proyek."),
                    ("Inspeksi & API", "Panggil get_rona_api untuk menginspeksi proyek ini dan jelaskan ringkasan layer/klip yang ada."),
                    ("Lower Third", "Gunakan run_rona_script dengan API standar Rona Script untuk menambahkan lower third modern di bagian bawah kanvas."),
                ];
                for (label, prompt) in quick_actions {
                    if ui
                        .add_enabled(
                            !state.is_running,
                            egui::Button::new(
                                RichText::new(label).size(11.0).color(theme::FOREGROUND),
                            )
                            .fill(theme::CARD_HOVER)
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                        )
                        .clicked()
                    {
                        pending_prompt = Some(prompt.to_string());
                    }
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Riwayat Chat & Jejak Tool MCP
            let input_area_h = 110.0;
            let scroll_h = (ui.available_height() - input_area_h).max(120.0);
            egui::ScrollArea::vertical()
                .max_height(scroll_h)
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for entry in &state.history {
                        match &entry.role {
                            ChatRole::User => {
                                egui::Frame::NONE
                                    .fill(theme::PRIMARY)
                                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                                    .inner_margin(Margin::same(9))
                                    .show(ui, |ui| {
                                        ui.set_max_width(ui.available_width() - 8.0);
                                        ui.label(
                                            RichText::new(&entry.text)
                                                .size(12.0)
                                                .color(theme::PRIMARY_FOREGROUND),
                                        );
                                    });
                            }
                            ChatRole::Assistant => {
                                egui::Frame::NONE
                                    .fill(theme::CARD)
                                    .stroke(Stroke::new(1.0, theme::BORDER))
                                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                                    .inner_margin(Margin::same(9))
                                    .show(ui, |ui| {
                                        ui.set_max_width(ui.available_width() - 8.0);
                                        ui.label(
                                            RichText::new(&entry.text)
                                                .size(12.0)
                                                .color(theme::FOREGROUND),
                                        );
                                    });
                            }
                            ChatRole::Tool { name, ok } => {
                                if settings.mcp.log_tool_calls {
                                    let badge_color = if *ok {
                                        theme::STILL_INK
                                    } else {
                                        Color32::from_rgb(0xf8, 0x71, 0x71)
                                    };
                                    egui::Frame::NONE
                                        .fill(theme::INPUT)
                                        .stroke(Stroke::new(1.0, theme::BORDER))
                                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                        .inner_margin(Margin::symmetric(8, 5))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(if *ok { "✓" } else { "✗" })
                                                        .size(11.0)
                                                        .strong()
                                                        .color(badge_color),
                                                );
                                                ui.label(
                                                    RichText::new(name)
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(theme::SPARK_INK),
                                                );
                                            });
                                            ui.label(
                                                RichText::new(&entry.text)
                                                    .size(10.5)
                                                    .color(theme::MUTED_FOREGROUND),
                                            );
                                        });
                                }
                            }
                            ChatRole::Error => {
                                egui::Frame::NONE
                                    .fill(Color32::from_rgb(0x2c, 0x16, 0x1a))
                                    .stroke(Stroke::new(1.0, Color32::from_rgb(0x99, 0x1b, 0x1b)))
                                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(&entry.text)
                                                .size(11.5)
                                                .color(Color32::from_rgb(0xfc, 0xa5, 0xa5)),
                                        );
                                    });
                            }
                        }
                        ui.add_space(6.0);
                    }
                });

            ui.add_space(6.0);
            if state.is_running && !state.live_status.is_empty() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(&state.live_status)
                            .size(11.0)
                            .color(theme::SPARK_INK),
                    );
                });
                ui.add_space(4.0);
            }

            // Input Prompt + Kirim / Batalkan
            let resp = ui.add(
                egui::TextEdit::multiline(&mut state.prompt_input)
                    .desired_rows(2)
                    .desired_width(ui.available_width())
                    .hint_text("Perintahkan Rona Make... (Ctrl+Enter untuk kirim)"),
            );
            let ctrl_enter = resp.has_focus()
                && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !state.is_running,
                        egui::Button::new(RichText::new("Bersihkan").size(11.5))
                            .fill(theme::CONTROL_BG)
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                    )
                    .clicked()
                {
                    state.history.truncate(1);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.is_running {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Batalkan").size(12.0).color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(0xb9, 0x1c, 0x1c))
                                .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                            )
                            .clicked()
                        {
                            state.cancel();
                        }
                    } else if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Jalankan")
                                    .size(12.0)
                                    .strong()
                                    .color(theme::PRIMARY_FOREGROUND),
                            )
                            .fill(theme::PRIMARY)
                            .min_size(Vec2::new(88.0, 28.0))
                            .corner_radius(CornerRadius::same(theme::RADIUS_SM)),
                        )
                        .clicked()
                        || ctrl_enter
                    {
                        let p = std::mem::take(&mut state.prompt_input);
                        if !p.trim().is_empty() {
                            pending_prompt = Some(p);
                        }
                    }
                });
            });
        });

    if let Some(prompt) = pending_prompt {
        state.start_prompt(ctx, prompt, active_root.clone(), studio_name, settings);
    }

    RonaMakeUiOutput {
        completed,
        open_settings_requested,
    }
}
