//! Multi-turn tool-calling AI Chat Agent loop bridging `rona-ai` (`OpenAiCompatLlmClient`)
//! with `RonaMcpSession` (`rona-mcp` + `rona-script`).

use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{RonaMcpServer, RonaMcpSession};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentToolStep {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    pub output: Value,
    pub ok: bool,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentChatConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    #[serde(default)]
    pub custom_headers: Option<String>,
    #[serde(default)]
    pub http_spec: Option<rona_ai::HttpEndpointSpec>,
    #[serde(default)]
    pub max_steps: Option<usize>,
    #[serde(default)]
    pub playhead_time: f64,
    #[serde(default)]
    pub selected_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentChatOutput {
    pub reply: String,
    pub steps: Vec<AgentToolStep>,
    pub mutated: bool,
    pub model: String,
}

/// Runs a multi-turn ReAct tool-calling loop against `session` using `rona-ai::OpenAiCompatLlmClient`.
pub fn run_chat_agent(
    session: &mut RonaMcpSession,
    messages: &[AgentChatMessage],
    cfg: &AgentChatConfig,
) -> Result<AgentChatOutput, String> {
    let project_summary = session
        .execute_tool("inspect_project", json!({}))
        .unwrap_or_else(|_| json!({}));

    let system_prompt = format!(
        "You are Evetry Studio AI Copilot, an expert motion graphics, video editing, and graphic design assistant.\n\
You have direct tool access to the user's live project scene via function calling.\n\
- Current playhead time: {:.2}s\n\
- Currently selected node IDs: {:?}\n\
- Active project snapshot (JSON): {}\n\n\
Guidelines:\n\
1. Reply in the same language as the user (Indonesian or English), concisely and helpfully.\n\
2. When the user asks to create, edit, style, animate, or reorganize anything in the scene, ALWAYS call tools (`run_rona_script`, `edit_clip`, `list_effects`, etc.) instead of only giving instructions.\n\
3. If you need exact property names or available effects/easings, call `get_rona_api` first.\n\
4. Prefer `run_rona_script` with clean `scene.querySelector(...)`, `scene.createNode(...)`, `node.set(...)`, and `node.anim.*` calls for precise edits.\n\
5. Never expose internal engine names (like Boa, Vello, or WGPU) in user-facing replies.",
        cfg.playhead_time,
        cfg.selected_ids,
        serde_json::to_string(&project_summary).unwrap_or_default()
    );

    let mut llm_messages: Vec<rona_ai::LlmMessage> = Vec::with_capacity(messages.len() + 2);
    llm_messages.push(rona_ai::LlmMessage::system(system_prompt));
    for m in messages {
        let trimmed = m.content.trim();
        if trimmed.is_empty() {
            continue;
        }
        match m.role.as_str() {
            "assistant" => {
                llm_messages.push(rona_ai::LlmMessage::assistant(Some(trimmed.to_string()), None))
            }
            _ => llm_messages.push(rona_ai::LlmMessage::user(trimmed.to_string())),
        }
    }

    let mut tools = RonaMcpServer::openai_tools();
    if let Some(inspect_tool) = RonaMcpServer::list_tools()
        .into_iter()
        .find(|t| t.name == "inspect_project")
    {
        tools.push(json!({
            "type": "function",
            "function": {
                "name": inspect_tool.name,
                "description": inspect_tool.description,
                "parameters": inspect_tool.input_schema,
            }
        }));
    }

    let mut client = rona_ai::OpenAiCompatLlmClient::new(
        cfg.base_url.clone(),
        cfg.api_key.clone(),
        cfg.model.clone(),
        Some(0.2),
    );
    client.custom_headers =
        rona_ai::parse_custom_headers(cfg.custom_headers.as_deref().unwrap_or(""));
    if let Some(ref spec) = cfg.http_spec {
        client = client.with_http_spec(spec);
    }

    let max_turns = cfg.max_steps.unwrap_or(8).clamp(1, 12);
    let mut steps: Vec<AgentToolStep> = Vec::new();
    let mut mutated = false;
    let mut final_reply = String::new();

    for _turn in 0..max_turns {
        let resp = client
            .chat_with_tools(&llm_messages, &tools)
            .map_err(|e| e.to_string())?;

        if resp.tool_calls.is_empty() {
            final_reply = resp.content.unwrap_or_default();
            break;
        }

        llm_messages.push(rona_ai::LlmMessage::assistant(
            resp.content.clone(),
            resp.raw_tool_calls.clone(),
        ));

        for tc in resp.tool_calls {
            let t0 = Instant::now();
            let res = session.execute_tool(&tc.name, tc.arguments.clone());
            let elapsed_ms = t0.elapsed().as_millis() as u64;

            let is_mutating_tool = !matches!(
                tc.name.as_str(),
                "inspect_project" | "get_rona_api" | "list_effects" | "list_ai_providers"
            );

            let (ok, output_val, tool_content) = match res {
                Ok(v) => {
                    if is_mutating_tool {
                        mutated = true;
                    }
                    let s = serde_json::to_string(&v).unwrap_or_else(|_| "{}".to_string());
                    (true, v, s)
                }
                Err(err) => {
                    let v = json!({ "error": err });
                    let s = serde_json::to_string(&v)
                        .unwrap_or_else(|_| "{\"error\":\"tool failed\"}".to_string());
                    (false, v, s)
                }
            };

            steps.push(AgentToolStep {
                id: tc.id.clone(),
                name: tc.name.clone(),
                arguments: tc.arguments,
                output: output_val,
                ok,
                duration_ms: elapsed_ms,
            });

            llm_messages.push(rona_ai::LlmMessage::tool_result(tc.id, tool_content));
        }
    }

    if final_reply.trim().is_empty() {
        if !steps.is_empty() {
            final_reply = format!("Completed {} tool step(s) on the scene.", steps.len());
        } else {
            final_reply = "No response returned from the AI model.".to_string();
        }
    }

    Ok(AgentChatOutput {
        reply: final_reply,
        steps,
        mutated,
        model: cfg.model.clone(),
    })
}
