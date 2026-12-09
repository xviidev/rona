use crate::components::button::{danger_button, icon_button, icon_text_button, ButtonSize};
use crate::components::icons::Icon;
use crate::components::panel::{panel_content, panel_footer, panel_header};
use crate::settings::AppSettings;
use crate::theme;
use egui::{Color32, CornerRadius, CursorIcon, Margin, RichText, Sense, Stroke, Vec2};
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
    Tool {
        name: String,
        ok: bool,
        expanded: bool,
    },
    Error,
}

#[derive(Debug, Clone)]
pub struct ChatEntry {
    pub role: ChatRole,
    pub text: String,
}

pub struct AssistantCompleted {
    pub updated_root: Rona,
    pub mutated: bool,
    pub generated_assets: Vec<(String, PathBuf)>,
    pub updated_conversation: Vec<LlmMessage>,
    #[allow(dead_code)]
    pub summary: String,
}

enum AssistantWorkerEvent {
    Status(String),
    ToolExecuted {
        name: String,
        ok: bool,
        detail: String,
    },
    AssistantReply(String),
    Completed(AssistantCompleted),
    Error(String),
}

pub struct AssistantState {
    pub open: bool,
    pub prompt_input: String,
    pub history: Vec<ChatEntry>,
    /// Memori percakapan multi-turn agar instruksi lanjutan ("perbesar 2x", "ganti warna") nyambung.
    pub conversation: Vec<LlmMessage>,
    pub is_running: bool,
    pub live_status: String,
    rx: Option<Receiver<AssistantWorkerEvent>>,
    cancel_flag: Option<Arc<AtomicBool>>,
    markdown_cache: egui_commonmark::CommonMarkCache,
}

impl Default for AssistantState {
    fn default() -> Self {
        Self {
            open: false,
            prompt_input: String::new(),
            history: Vec::new(),
            conversation: Vec::new(),
            is_running: false,
            live_status: String::new(),
            rx: None,
            cancel_flag: None,
            markdown_cache: egui_commonmark::CommonMarkCache::default(),
        }
    }
}

pub struct AssistantUiOutput {
    pub completed: Option<AssistantCompleted>,
    pub open_settings_requested: bool,
}

impl AssistantState {
    pub fn reset_session(&mut self) {
        self.history.clear();
        self.conversation.clear();
    }

    pub fn poll_worker(&mut self) -> Option<AssistantCompleted> {
        let mut completed = None;
        let mut done = false;
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    AssistantWorkerEvent::Status(s) => {
                        self.live_status = s;
                    }
                    AssistantWorkerEvent::ToolExecuted { name, ok, detail } => {
                        self.history.push(ChatEntry {
                            role: ChatRole::Tool {
                                name,
                                ok,
                                expanded: !ok,
                            },
                            text: detail,
                        });
                    }
                    AssistantWorkerEvent::AssistantReply(msg) => {
                        self.history.push(ChatEntry {
                            role: ChatRole::Assistant,
                            text: msg,
                        });
                    }
                    AssistantWorkerEvent::Completed(res) => {
                        self.conversation = res.updated_conversation.clone();
                        completed = Some(res);
                        done = true;
                    }
                    AssistantWorkerEvent::Error(err) => {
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
        let prior_messages = self.conversation.clone();
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let mut session = RonaMcpSession::with_ai_registry(active_root, ai_registry);
            session.asset_output_dir = Some(asset_dir);
            session.preferred_stt_provider = Some(preferred_stt);

            let tools = RonaMcpServer::openai_tools();
            let mut sys_prompt = format!(
                "You are Rona Assistant, the built-in AI agent inside Rona ({studio}). \
                 You edit the active project via the Rona MCP Server (standard Rona Script API).\n\
                 STRICT RONA SCRIPT RULES (do NOT use JavaScript syntax):\n\
                 - Variables: ONLY `var x = 10;` (NEVER `let` or `const`).\n\
                 - Loops: `while (i < n) {{ ... }}` or `for (var item in list) {{ ... }}` (NEVER `for (var i = 0; ...)`).\n\
                 - Math: top-level `sin(x)`, `cos(x)`, `pi`, `sqrt(x)`, `pow(a, b)`, `lerp(a, b, t)` (NEVER `Math.*`).\n\
                 - Adding nodes (`rona.node.add(type, props)`):\n\
                   * Star: `rona.node.add(\"star\", {{ name: \"Star\", x: 540, y: 540, sides: 5, radius: 120, inner_radius: 50, fill: \"#FFD700\", stroke: \"#FFF\", stroke_width: 2 }});`\n\
                   * Polygon: `rona.node.add(\"polygon\", {{ name: \"Hex\", x: 300, y: 300, sides: 6, radius: 100, fill: \"#4F46E5\" }});`\n\
                   * Rect: `rona.node.add(\"rect\", {{ name: \"Card\", x: 100, y: 100, width: 400, height: 200, corner_radius: 16, fill: \"#18181C\" }});`\n\
                   * Circle: `rona.node.add(\"circle\", {{ name: \"Dot\", x: 200, y: 200, radius: 60, fill: \"#38BDF8\" }});`\n\
                   * Ellipse: `rona.node.add(\"ellipse\", {{ name: \"Oval\", x: 200, y: 200, rx: 120, ry: 60, fill: \"#C084FC\" }});`\n\
                   * SVG Path: `rona.node.add(\"path\", {{ name: \"Shape\", x: 200, y: 200, d: \"M 0 0 L 100 50 L 0 100 Z\", fill: \"#4ADE80\" }});`\n\
                   * Text: `rona.node.add(\"text\", {{ name: \"Title\", x: 100, y: 100, text: \"Hello\", font_size: 48, font_weight: 700, fill: \"#FFFFFF\" }});`\n\
                 - Updating/removing: `rona.node(\"Title\").set({{ x: 200, fill: \"#FBBF24\" }});` / `rona.node(\"Title\").remove();`\n\
                 - Canvas/doc: `rona.doc.set({{ width: 1080, height: 1920, fps: 30, background: \"#111114\" }});`\n\
                 - ANIMATION RULES (IMPORTANT):\n\
                   * For standard component animations (fade, slide, pop, zoom, lower thirds, cards, titles), ALWAYS use native declarative `anim` on the node with `persist_script: false` so users can edit them in the Inspector/Timeline:\n\
                     - Presets: `anim: {{ in_presets: [{{ kind: \"slide_in\", duration: 0.45, delay: 0.0, easing: \"ease_out_cubic\", direction_deg: 90 }}], out_presets: [{{ kind: \"fade_out\", duration: 0.3 }}], loop_presets: [{{ kind: \"float\", duration: 2.0 }}] }}` (kinds: `fade_in`, `fade_out`, `pop_in`, `pop_out`, `slide_in`, `slide_out`, `zoom_in`, `zoom_out`, `blur_in`, `blur_out`, `wipe_in`, `wipe_out`, `flip_in`, `flip_out`, `typewriter`, `pulse`, `float`, `shake`, `spin`, `bounce`, `glitch`, `swing`, `jello`).\n\
                     - Keyframes: `anim: {{ keyframes: [{{ time: 0.0, easing: \"ease_out_cubic\", values: {{ opacity: 0.0, y: 140 }} }}, {{ time: 0.5, values: {{ opacity: 1.0, y: 100 }} }}] }}`.\n\
                   * Use persistent `fn init() / fn render()` scripts (`persist_script: true`) ONLY when the user explicitly requests a script or needs procedural/math-driven/reactive animation (e.g. trigonometric orbits, particles, dynamic expressions).\n\
                 - Use `get_rona_api` to inspect existing nodes/canvas, `edit_clip` for timeline clips, `auto_subtitle` for captions, `generate_image_asset` for AI images.\n\
                 Always execute directly via tools and reply concisely in the user's language."
            );
            if !extra_sys.trim().is_empty() {
                sys_prompt.push_str("\n\nAdditional user instructions:\n");
                sys_prompt.push_str(extra_sys.trim());
            }

            let mut messages = if prior_messages.is_empty() {
                vec![LlmMessage::system(sys_prompt)]
            } else {
                let mut m = prior_messages;
                if let Some(first) = m.first_mut() {
                    if first.role == "system" {
                        first.content = Some(sys_prompt);
                    }
                }
                // Jaga konteks tetap ringkas agar hemat token & bebas limit
                if m.len() > 24 {
                    let tail_start = m.len() - 20;
                    let sys = m[0].clone();
                    let mut trimmed = vec![sys];
                    trimmed.extend_from_slice(&m[tail_start..]);
                    m = trimmed;
                }
                m
            };
            messages.push(LlmMessage::user(prompt));

            let mut mutated = false;
            let mut final_text = String::new();

            for step in 1..=max_steps {
                if cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(AssistantWorkerEvent::Error("Dibatalkan oleh pengguna.".to_string()));
                    ctx_clone.request_repaint();
                    return;
                }

                let _ = step;
                let _ = tx.send(AssistantWorkerEvent::Status("Berpikir...".to_string()));
                ctx_clone.request_repaint();

                let turn = match client.chat_with_tools(&messages, &tools) {
                    Ok(t) => t,
                    Err(e) => {
                        let _ = tx.send(AssistantWorkerEvent::Error(format!("Gagal menghubungi LLM: {e}")));
                        ctx_clone.request_repaint();
                        return;
                    }
                };

                if turn.tool_calls.is_empty() {
                    final_text = turn.content.unwrap_or_else(|| "Selesai.".to_string());
                    messages.push(LlmMessage::assistant(Some(final_text.clone()), None));
                    let _ = tx.send(AssistantWorkerEvent::AssistantReply(final_text.clone()));
                    break;
                }

                messages.push(LlmMessage::assistant(
                    turn.content.clone(),
                    turn.raw_tool_calls.clone(),
                ));

                for call in turn.tool_calls {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = tx.send(AssistantWorkerEvent::Error(
                            "Dibatalkan oleh pengguna.".to_string(),
                        ));
                        ctx_clone.request_repaint();
                        return;
                    }

                    let _ = tx.send(AssistantWorkerEvent::Status("Berpikir...".to_string()));
                    ctx_clone.request_repaint();

                    let is_destructive = call.name == "remove_node"
                        || (call.name == "edit_clip"
                            && call
                                .arguments
                                .get("action")
                                .and_then(|v| v.as_str())
                                == Some("delete"));

                    let tool_result = if is_destructive && !allow_destructive {
                        Err("Destructive tools are disabled in Settings -> MCP Server.".to_string())
                    } else {
                        session.execute_tool(&call.name, call.arguments.clone())
                    };

                    let (ok, payload_str) = match tool_result {
                        Ok(val) => {
                            if !matches!(
                                call.name.as_str(),
                                "get_rona_api"
                                    | "inspect_project"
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

                    let detail = if let Some(script_src) =
                        call.arguments.get("script").and_then(|v| v.as_str())
                    {
                        if ok {
                            script_src.trim().to_string()
                        } else {
                            format!("{}\n\nError: {}", script_src.trim(), payload_str)
                        }
                    } else if payload_str.len() > 260 {
                        format!("{}...", &payload_str[..260])
                    } else {
                        payload_str.clone()
                    };

                    let _ = tx.send(AssistantWorkerEvent::ToolExecuted {
                        name: call.name.clone(),
                        ok,
                        detail,
                    });
                    ctx_clone.request_repaint();

                    messages.push(LlmMessage::tool_result(call.id, payload_str));
                }
            }

            if final_text.is_empty() {
                final_text = "Eksekusi Rona Assistant selesai.".to_string();
                let _ = tx.send(AssistantWorkerEvent::AssistantReply(final_text.clone()));
            }

            let _ = tx.send(AssistantWorkerEvent::Completed(AssistantCompleted {
                updated_root: session.root,
                mutated,
                generated_assets: session.generated_assets,
                updated_conversation: messages,
                summary: final_text,
            }));
            ctx_clone.request_repaint();
        });
    }
}

/// Isi panel Rona Assistant menggunakan komponen native (`panel_header`, `panel_footer`, `panel_content`).
/// Dipakai langsung di dalam slot panel kanan Forma & Reel (300px).
pub fn show_panel_contents(
    ui: &mut egui::Ui,
    state: &mut AssistantState,
    active_root: &Rona,
    studio_name: &str,
    settings: &AppSettings,
) -> AssistantUiOutput {
    let ctx = ui.ctx().clone();
    let completed = state.poll_worker();
    let mut open_settings_requested = false;
    let mut pending_prompt: Option<String> = None;
    let llm_ready = settings.build_llm_client().is_ok();

    // 1. Header ringkas (status model + tombol reset & pengaturan)
    panel_header(ui, |ui| {
        const ROW_H: f32 = 24.0;
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), ROW_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                let (dot_color, pill_text) = if llm_ready {
                    (theme::STILL_INK, settings.active_chat_model_label())
                } else {
                    (theme::RELAY_INK, "Atur API Key".to_string())
                };
                let (dot, _) = ui.allocate_exact_size(Vec2::new(6.0, ROW_H), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, dot_color);

                let max_label_w = (ui.available_width() - 62.0).max(80.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(max_label_w, ROW_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let resp = ui.add(
                            egui::Label::new(
                                RichText::new(pill_text)
                                    .size(11.5)
                                    .color(theme::MUTED_FOREGROUND),
                            )
                            .truncate()
                            .sense(Sense::click()),
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            open_settings_requested = true;
                        }
                    },
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::Settings,
                        false,
                        ButtonSize::Small,
                        "Pengaturan LLM",
                    )
                    .clicked()
                    {
                        open_settings_requested = true;
                    }
                    if !state.is_running && !state.history.is_empty() {
                        if icon_button(
                            ui,
                            Icon::Refresh,
                            false,
                            ButtonSize::Small,
                            "Percakapan baru",
                        )
                        .clicked()
                        {
                            state.reset_session();
                        }
                    }
                });
            },
        );
    });

    // 2. Footer composer sticky (dipanggil sebelum panel_content)
    panel_footer(ui, "rona_assistant_composer", |ui| {
        egui::Frame::NONE
            .fill(theme::INPUT)
            .stroke(Stroke::new(1.0, theme::BORDER))
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                let resp = ui.add(
                    egui::TextEdit::multiline(&mut state.prompt_input)
                        .frame(egui::Frame::NONE)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(
                            RichText::new("Tulis perintah...")
                                .color(theme::SUBTLE_FOREGROUND),
                        ),
                );
                let ctrl_enter = resp.has_focus()
                    && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Ctrl+Enter")
                            .size(10.0)
                            .color(theme::SUBTLE_FOREGROUND),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if state.is_running {
                            if danger_button(ui, "Stop", ButtonSize::Small).clicked() {
                                state.cancel();
                            }
                        } else {
                            let can_send = !state.prompt_input.trim().is_empty();
                            if ui
                                .add_enabled_ui(can_send, |ui| {
                                    icon_text_button(
                                        ui,
                                        Icon::Send,
                                        "Kirim",
                                        true,
                                        ButtonSize::Small,
                                    )
                                })
                                .inner
                                .clicked()
                                || (ctrl_enter && can_send)
                            {
                                let p = std::mem::take(&mut state.prompt_input);
                                pending_prompt = Some(p);
                            }
                        }
                    });
                });
            });
    });

    // 3. Area chat scrollable native
    panel_content(ui, "rona_assistant_chat", |ui, _avail_w| {
        if state.history.is_empty() {
            show_empty_state(ui, studio_name, &mut pending_prompt);
        } else {
            for entry in &mut state.history {
                render_chat_entry(
                    ui,
                    entry,
                    settings.mcp.log_tool_calls,
                    &mut state.markdown_cache,
                );
            }
        }

        if state.is_running && !state.live_status.is_empty() {
            egui::Frame::NONE
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add(
                            egui::Label::new(
                                RichText::new(&state.live_status)
                                    .size(11.0)
                                    .color(theme::SPARK_INK),
                            )
                            .truncate(),
                        );
                    });
                });
        }
    });

    if let Some(prompt) = pending_prompt {
        state.start_prompt(&ctx, prompt, active_root.clone(), studio_name, settings);
    }

    AssistantUiOutput {
        completed,
        open_settings_requested,
    }
}

fn show_empty_state(
    ui: &mut egui::Ui,
    _studio_name: &str,
    pending_prompt: &mut Option<String>,
) {
    ui.add_space(6.0);
    let starters = [
        (
            Icon::Shapes,
            theme::RELAY_INK,
            theme::RELAY_SURFACE,
            "Buat Bintang Emas",
            "Buat bintang emas 5 sudut di tengah kanvas (x: 0, y: 0) dengan stroke putih tipis.",
        ),
        (
            Icon::Subtitle,
            theme::STILL_INK,
            theme::STILL_SURFACE,
            "Auto Subtitle",
            "Jalankan auto_subtitle pada klip utama proyek ini dan tambahkan track subtitle.",
        ),
        (
            Icon::Image,
            theme::SPARK_INK,
            theme::SPARK_SURFACE,
            "Generate Gambar AI",
            "Buat gambar latar belakang sinematik gelap 1024x1024 dengan generate_image_asset lalu pasang ke kanvas.",
        ),
        (
            Icon::Text,
            theme::FORMA_INK,
            theme::FORMA_SURFACE,
            "Lower Third Modern",
            "Buat lower third modern di bagian bawah kanvas berisi kartu gelap membulat dan teks judul putih tebal.",
        ),
    ];

    for (icon, ink, surface, title, prompt) in starters {
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
        let hovered = resp.hovered();
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        ui.painter().rect(
            rect,
            CornerRadius::same(theme::RADIUS_SM),
            if hovered { theme::CARD_HOVER } else { theme::CARD },
            Stroke::new(
                1.0,
                if hovered { theme::BORDER_HOVER } else { theme::BORDER },
            ),
            egui::StrokeKind::Inside,
        );
        let badge = egui::Rect::from_min_size(rect.min + Vec2::new(8.0, 6.0), Vec2::splat(24.0));
        ui.painter()
            .rect_filled(badge, CornerRadius::same(theme::RADIUS_SM), surface);
        icon.image(13.0, ink).paint_at(
            ui,
            egui::Rect::from_center_size(badge.center(), Vec2::splat(13.0)),
        );
        ui.painter().text(
            egui::pos2(badge.max.x + 8.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(12.0),
            theme::FOREGROUND,
        );
        if resp.clicked() {
            *pending_prompt = Some(prompt.to_string());
        }
    }
}

fn render_chat_entry(
    ui: &mut egui::Ui,
    entry: &mut ChatEntry,
    show_tools: bool,
    markdown_cache: &mut egui_commonmark::CommonMarkCache,
) {
    let w = ui.available_width();
    match &mut entry.role {
        ChatRole::User => {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                egui::Frame::NONE
                    .fill(theme::PRIMARY)
                    .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_max_width((w * 0.84).max(160.0));
                        ui.label(
                            RichText::new(&entry.text)
                                .size(12.0)
                                .color(theme::PRIMARY_FOREGROUND),
                        );
                    });
            });
        }
        ChatRole::Assistant => {
            egui::Frame::NONE
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_max_width((w * 0.94).max(180.0));
                    ui.visuals_mut().override_text_color = Some(theme::FOREGROUND);
                    egui_commonmark::CommonMarkViewer::new().show(
                        ui,
                        markdown_cache,
                        &entry.text,
                    );
                });
        }
        ChatRole::Tool { name, ok, expanded } => {
            if !show_tools {
                return;
            }
            let (badge_bg, badge_fg, symbol) = if *ok {
                (theme::STILL_SURFACE, theme::STILL_INK, "✓")
            } else {
                (
                    Color32::from_rgb(0x32, 0x18, 0x1c),
                    Color32::from_rgb(0xf8, 0x71, 0x71),
                    "✗",
                )
            };
            egui::Frame::NONE
                .fill(theme::INPUT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                .inner_margin(Margin::symmetric(9, 6))
                .show(ui, |ui| {
                    ui.set_width((w - 18.0).max(160.0));
                    let header = ui.horizontal(|ui| {
                        egui::Frame::NONE
                            .fill(badge_bg)
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(symbol).size(10.5).strong().color(badge_fg),
                                );
                            });
                        ui.add(Icon::Mcp.image(12.0, theme::SPARK_INK));
                        ui.label(
                            RichText::new(name.as_str())
                                .monospace()
                                .size(11.0)
                                .color(theme::SPARK_INK),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(if *expanded { "Sembunyikan" } else { "Detail" })
                                    .size(10.0)
                                    .color(theme::SUBTLE_FOREGROUND),
                            );
                        });
                    });
                    if header.response.interact(Sense::click()).clicked() {
                        *expanded = !*expanded;
                    }
                    if *expanded {
                        ui.add_space(5.0);
                        ui.label(
                            RichText::new(&entry.text)
                                .monospace()
                                .size(10.5)
                                .color(theme::MUTED_FOREGROUND),
                        );
                    }
                });
        }
        ChatRole::Error => {
            egui::Frame::NONE
                .fill(Color32::from_rgb(0x2c, 0x16, 0x1a))
                .stroke(Stroke::new(1.0, Color32::from_rgb(0x7f, 0x1d, 0x1d)))
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_max_width((w * 0.94).max(180.0));
                    ui.label(
                        RichText::new(&entry.text)
                            .size(11.5)
                            .color(Color32::from_rgb(0xfc, 0xa5, 0xa5)),
                    );
                });
        }
    }
}
