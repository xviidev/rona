//! Definisi skema JSON untuk seluruh tool MCP Rona Schema v1.

use serde_json::json;

use crate::McpTool;

pub(crate) fn all_tools() -> Vec<McpTool> {
    vec![
        McpTool {
            name: "inspect_project".to_string(),
            description: "Inspects the active Rona Schema v1 Scene: dimensions, fps, inputs, assets, and node tree.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "Optional UUID to inspect a specific subtree." },
                    "include_tree": { "type": "boolean", "default": true }
                }
            }),
        },
        McpTool {
            name: "set_doc_settings".to_string(),
            description: "Updates Scene settings: title/name, width, height, fps, duration.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "width": { "type": "integer", "minimum": 64 },
                    "height": { "type": "integer", "minimum": 64 },
                    "fps": { "type": "integer", "minimum": 1 },
                    "duration": { "type": "number", "minimum": 0.0 }
                }
            }),
        },
        McpTool {
            name: "set_input".to_string(),
            description: "Sets a live Scene input value and upserts its InputDef schema.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["key", "value"],
                "properties": {
                    "key": { "type": "string" },
                    "value": {},
                    "label": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "add_node".to_string(),
            description: "Adds a new Schema v1 Node (rect, ellipse, polygon, path, text, image, video, audio, effect, transition, clip, or empty) to the Scene.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "parent_id": { "type": "string" },
                    "name": { "type": "string" },
                    "kind": { "type": "string", "default": "empty" },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "width": { "type": "number" },
                    "height": { "type": "number" },
                    "fill": { "type": "string" },
                    "text": { "type": "string" },
                    "src": { "type": "string" },
                    "timing": {
                        "type": "object",
                        "properties": {
                            "start": { "type": "number" },
                            "duration": { "type": "number" }
                        }
                    }
                }
            }),
        },
        McpTool {
            name: "update_node".to_string(),
            description: "Updates properties (name, frame, style, timing, opacity, visible, locked) of an existing node by node_id or node_name.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string" },
                    "node_name": { "type": "string" },
                    "name": { "type": "string" },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "width": { "type": "number" },
                    "height": { "type": "number" },
                    "rotation": { "type": "number" },
                    "opacity": { "type": "number" },
                    "fill": { "type": "string" },
                    "text": { "type": "string" },
                    "start": { "type": "number" },
                    "duration": { "type": "number" },
                    "visible": { "type": "boolean" },
                    "locked": { "type": "boolean" }
                }
            }),
        },
        McpTool {
            name: "remove_node".to_string(),
            description: "Removes a node by UUID or name from the Scene.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string" },
                    "node_name": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "set_keyframes".to_string(),
            description: "Sets per-property animation track keyframes on a node (numeric or hex color string; e.g. 'frame.x', 'style.opacity', 'style.fill', 'style.fills.0', 'style.stroke', 'style.stroke_width', 'style.stroke_dash_offset', 'style.strokes.0.color', 'style.shadow.color', 'style.shadow.blur', 'style.crop.left', 'style.warp.intensity', 'content.morph_progress', 'content.trim_offset', 'content.polygon.inner_radius', 'content.text_path.start_offset', 'layout.gap.x', 'effect.radius').".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["node_id", "property", "keyframes"],
                "properties": {
                    "node_id": { "type": "string" },
                    "property": { "type": "string" },
                    "keyframes": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["time", "value"],
                            "properties": {
                                "time": { "type": "number" },
                                "value": { "oneOf": [{ "type": "number" }, { "type": "string" }] },
                                "easing": { "type": "string" }
                            }
                        }
                    }
                }
            }),
        },
        McpTool {
            name: "set_mask".to_string(),
            description: "Adds or clears a vector/luma/alpha mask on a target node.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["node_id"],
                "properties": {
                    "node_id": { "type": "string" },
                    "clear": { "type": "boolean", "default": false },
                    "kind": { "type": "string", "default": "alpha" },
                    "mask_node_id": { "type": "string" },
                    "inverted": { "type": "boolean", "default": false },
                    "feather": { "type": "number", "default": 0.0 }
                }
            }),
        },
        McpTool {
            name: "add_caption_track".to_string(),
            description: "Builds a timed caption track of Text nodes from word-level timestamps.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["words"],
                "properties": {
                    "track_name": { "type": "string", "default": "Captions" },
                    "words": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["word", "start_sec", "end_sec"],
                            "properties": {
                                "word": { "type": "string" },
                                "start_sec": { "type": "number" },
                                "end_sec": { "type": "number" }
                            }
                        }
                    },
                    "words_per_caption": { "type": "integer", "default": 4 },
                    "font_size": { "type": "number", "default": 54.0 },
                    "highlight_color": { "type": "string", "default": "#FFE047" }
                }
            }),
        },
        McpTool {
            name: "create_text_or_template".to_string(),
            description: "Creates a styled Text node (supporting {{placeholder}} template inputs) and optionally exports a .rona package.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["text"],
                "properties": {
                    "name": { "type": "string", "default": "Text Layer" },
                    "text": { "type": "string" },
                    "font_family": { "type": "string", "default": "sans-serif" },
                    "font_size": { "type": "number", "default": 64.0 },
                    "fill": { "type": "string", "default": "#FFFFFF" },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "width": { "type": "number" },
                    "height": { "type": "number" },
                    "export_package": { "type": "boolean", "default": false }
                }
            }),
        },
        McpTool {
            name: "list_effects".to_string(),
            description: "Lists all registered visual/audio effects and transitions from the open base:* / vendor:* catalog.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "description": "Optional filter: 'visual', 'audio', or 'transition'." }
                }
            }),
        },
        McpTool {
            name: "apply_effect".to_string(),
            description: "Attaches an open-contract EffectSpec (base:* or vendor:*, e.g. 'base:blur', 'base:chroma_key', 'base:audio/eq') to a node.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["node_id"],
                "properties": {
                    "node_id": { "type": "string" },
                    "effect_id": { "type": "string", "description": "Effect ID such as 'base:blur', 'base:chroma_key', 'base:color_adjust', or 'vendor:*'." },
                    "filter": { "type": "string", "description": "Legacy alias for effect_id (e.g. 'blur', 'chroma_key')." },
                    "params": { "type": "object" },
                    "wgsl_code": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "apply_filter".to_string(),
            description: "Alias for apply_effect using open-contract base:*/vendor:* EffectSpec.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["node_id"],
                "properties": {
                    "node_id": { "type": "string" },
                    "effect_id": { "type": "string" },
                    "filter": { "type": "string" },
                    "params": { "type": "object" }
                }
            }),
        },
        McpTool {
            name: "create_shader_effect".to_string(),
            description: "Validates WGSL shader code and creates a vendor:* Effect node in the Scene (with optional .rona package export).".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["name", "wgsl_code"],
                "properties": {
                    "name": { "type": "string" },
                    "effect_id": { "type": "string" },
                    "wgsl_code": { "type": "string" },
                    "params": { "type": "object" },
                    "uniforms": { "type": "object" },
                    "parent_id": { "type": "string" },
                    "export_package": { "type": "boolean", "default": false }
                }
            }),
        },
        McpTool {
            name: "create_transition".to_string(),
            description: "Creates an open-contract Transition node (base:* or custom WGSL vendor:*) between two target nodes.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "default": "Transition" },
                    "transition_id": { "type": "string", "default": "base:crossfade" },
                    "duration": { "type": "number", "default": 0.6 },
                    "start": { "type": "number", "default": 0.0 },
                    "target_a": { "type": "string" },
                    "target_b": { "type": "string" },
                    "wgsl_code": { "type": "string" },
                    "params": { "type": "object" },
                    "export_package": { "type": "boolean", "default": false }
                }
            }),
        },
        McpTool {
            name: "update_shader_uniforms".to_string(),
            description: "Updates numeric/color/vector parameters on an Effect or Transition node.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["node_id"],
                "properties": {
                    "node_id": { "type": "string" },
                    "params": { "type": "object" },
                    "uniforms": { "type": "object" }
                }
            }),
        },
        McpTool {
            name: "add_track".to_string(),
            description: "Adds a timeline track container node (role = 'track:video' | 'track:audio' | 'track:adjustment').".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "kind": { "type": "string", "default": "video" },
                    "z_index": { "type": "integer", "default": 0 }
                }
            }),
        },
        McpTool {
            name: "set_track_state".to_string(),
            description: "Updates track visibility, lock, mute, solo, or volume state.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["track_id"],
                "properties": {
                    "track_id": { "type": "string" },
                    "visible": { "type": "boolean" },
                    "locked": { "type": "boolean" },
                    "muted": { "type": "boolean" },
                    "solo": { "type": "boolean" },
                    "volume": { "type": "number" },
                    "name": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "add_adjustment_layer".to_string(),
            description: "Adds an adjustment effect node spanning a time range with one or more open-contract EffectSpecs.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "default": "Adjustment Layer" },
                    "start": { "type": "number", "default": 0.0 },
                    "duration": { "type": "number", "default": 5.0 },
                    "effect_id": { "type": "string", "default": "base:color_adjust" },
                    "params": { "type": "object" },
                    "effects": { "type": "array" }
                }
            }),
        },
        McpTool {
            name: "edit_clip".to_string(),
            description: "Performs timeline clip editing: 'trim', 'split', or 'move' on a target node.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": { "type": "string", "enum": ["trim", "split", "move"] },
                    "node_id": { "type": "string" },
                    "node_name": { "type": "string" },
                    "start": { "type": "number" },
                    "duration": { "type": "number" },
                    "at_time": { "type": "number" }
                }
            }),
        },
        McpTool {
            name: "set_speed_ramp".to_string(),
            description: "Configures clip playback speed or a time-remapping speed ramp on a Video/Audio node.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["node_id"],
                "properties": {
                    "node_id": { "type": "string" },
                    "speed": { "type": "number" },
                    "preset": { "type": "string", "description": "'montage', 'hero_time', 'bullet', 'jump_in', 'flash_in', 'flash_out', 'linear'" },
                    "points": { "type": "array" }
                }
            }),
        },
        McpTool {
            name: "create_compound_clip".to_string(),
            description: "Groups multiple sibling clip nodes into a single compound/pre-comp container node.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["clip_ids"],
                "properties": {
                    "clip_ids": { "type": "array", "items": { "type": "string" } },
                    "name": { "type": "string", "default": "Compound Clip" }
                }
            }),
        },
        McpTool {
            name: "ungroup_compound_clip".to_string(),
            description: "Unwraps a compound clip container back into its parent.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["compound_id"],
                "properties": {
                    "compound_id": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "set_track_matte".to_string(),
            description: "Binds or clears a track-matte mask referencing another node (alpha or luma).".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["node_id"],
                "properties": {
                    "node_id": { "type": "string" },
                    "matte_node_id": { "type": "string" },
                    "mode": { "type": "string", "default": "alpha" },
                    "inverted": { "type": "boolean", "default": false },
                    "clear": { "type": "boolean", "default": false }
                }
            }),
        },
        McpTool {
            name: "render_preview_frame".to_string(),
            description: "Renders a headless preview PNG frame at a given timestamp using rona-render.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "time": { "type": "number", "default": 0.0 },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "bg_hex": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "get_rona_api".to_string(),
            description: "Returns a compact reference of the Rona Schema v1 JavaScript scripting API and current Scene summary.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
        },
        McpTool {
            name: "run_rona_script".to_string(),
            description: "Executes a JavaScript Rona Script against the active Scene using the injected stateless ScriptRuntime.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["script"],
                "properties": {
                    "script": { "type": "string" },
                    "time": { "type": "number", "default": 0.0 }
                }
            }),
        },
        McpTool {
            name: "get_script".to_string(),
            description: "Reads the attached JavaScript script on the root or a specific node.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "set_script".to_string(),
            description: "Sets or clears the attached JavaScript script on the root or a specific node.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "node_id": { "type": "string" },
                    "script": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "list_assets".to_string(),
            description: "Lists all image/video/audio asset references present in the active Scene and generated asset list.".to_string(),
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        McpTool {
            name: "list_ai_providers".to_string(),
            description: "Lists all registered AI providers and their capabilities in AiRegistry.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "capability": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "run_ai_task".to_string(),
            description: "Dispatches an AiRequest for any AiCapability through AiRegistry and returns structured AiOutput.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["capability"],
                "properties": {
                    "capability": { "type": "string" },
                    "provider_id": { "type": "string" },
                    "prompt": { "type": "string" },
                    "params": { "type": "object" },
                    "file_path": { "type": "string" }
                }
            }),
        },
        McpTool {
            name: "generate_image_asset".to_string(),
            description: "Generates an image asset via AiRegistry (text_to_image) and optionally adds an Image node to the Scene.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["prompt"],
                "properties": {
                    "prompt": { "type": "string" },
                    "provider_id": { "type": "string" },
                    "name": { "type": "string" },
                    "add_to_scene": { "type": "boolean", "default": true }
                }
            }),
        },
        McpTool {
            name: "auto_subtitle".to_string(),
            description: "Runs speech-to-text via AiRegistry and inserts a timed caption track into the Scene.".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["file_path"],
                "properties": {
                    "file_path": { "type": "string" },
                    "provider_id": { "type": "string" },
                    "track_name": { "type": "string", "default": "Auto Subtitles" },
                    "words_per_caption": { "type": "integer", "default": 4 }
                }
            }),
        },
    ]
}
