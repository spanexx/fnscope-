//! OpenCode v2 config generation for main and watcher sidecars.
//!
//! The emitted document follows the current v2 schema (`mcp.servers`,
//! `providers`, `permissions` rulesets and `automations: false`) so a system
//! `opencode` in `serve --stdio` embedding mode loads the fnscope MCP server,
//! the configured AI provider and the per-turn permission policy.

use serde_json::{json, Value};

use super::opencode_permissions::{opencode_permission_config, opencode_watcher_permission_config};
use super::OpencodeProvider;

/// OpenAI-compatible provider package expected by the v2 config schema.
const OPENAI_COMPATIBLE_PACKAGE: &str = "aisdk:@ai-sdk/openai-compatible";

/// Builds the generated per-scope OpenCode config JSON.
///
/// CLI mode omits `mcp.servers` entirely so no fnscope tool schema is advertised
/// and no MCP server starts; MCP, Both and Code Mode keep the bridge enabled
/// (Code Mode narrows what that endpoint advertises, not whether it exists).
pub(super) fn opencode_config_value(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
) -> Value {
    opencode_config_with(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
        opencode_permission_config(tool_mode),
        None,
    )
}

/// Builds the isolated deny-by-default config for one watcher sidecar.
pub(super) fn opencode_watcher_config_value(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
    allowed_tools: &[String],
    watcher_id: &str,
) -> Value {
    opencode_config_with(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
        opencode_watcher_permission_config(tool_mode, allowed_tools),
        Some(watcher_id),
    )
}

/// Shared builder for main and watcher OpenCode configs.
fn opencode_config_with(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
    permissions: Value,
    watcher_id: Option<&str>,
) -> Value {
    let mut mcp_url = format!(
        "{}/api/scopes/{}/agent/mcp",
        mcp_base_url.trim_end_matches('/'),
        project_scope_id
    );
    if let Some(watcher_id) = watcher_id {
        mcp_url.push_str("?watcher=");
        mcp_url.push_str(watcher_id.trim());
    }
    let mut config = json!({
        "$schema": "https://opencode.ai/config.json",
        "automations": false,
        "permissions": permissions,
    });
    if tool_mode != "cli" {
        config["mcp"] = json!({
            "servers": {
                "fnscope": {
                    "type": "remote",
                    "url": mcp_url,
                    "disabled": false
                }
            }
        });
    }
    if let Some(provider) = provider.filter(|provider| {
        provider.native_model().is_none()
            && !provider.base_url.trim().is_empty()
            && !provider.model.trim().is_empty()
    }) {
        let mut settings = json!({ "baseURL": provider.base_url.trim() });
        if provider
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
        {
            // The key is substituted from child env at load time; it never lands in the temp file.
            settings["apiKey"] = json!("{env:FNSCOPE_OPENCODE_API_KEY}");
        }
        let model = provider.model.trim();
        config["providers"] = json!({
            "fnscope": {
                "name": "fnscope AI settings",
                "package": OPENAI_COMPATIBLE_PACKAGE,
                "settings": settings,
                "models": {
                    model: { "modelID": model, "name": model }
                }
            }
        });
        config["model"] = json!(format!("fnscope/{model}"));
    }
    config
}

/// Serializes the generated per-scope OpenCode config with the fnscope MCP endpoint attached.
pub(super) fn opencode_config_json(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
) -> String {
    serde_json::to_string_pretty(&opencode_config_value(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
    ))
    .unwrap_or_else(|_| "{}".to_owned())
}

/// Serializes the isolated watcher OpenCode config with its scoped MCP URL attached.
pub(super) fn opencode_watcher_config_json(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
    allowed_tools: &[String],
    watcher_id: &str,
) -> String {
    serde_json::to_string_pretty(&opencode_watcher_config_value(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
        allowed_tools,
        watcher_id,
    ))
    .unwrap_or_else(|_| "{}".to_owned())
}

/// Builds the v2 `POST /api/session/{id}/prompt` body.
///
/// The v2 prompt endpoint has no `system` field, so fnscope's shared system
/// guidance is prepended to the user text to keep the same model instructions.
pub(super) fn v2_prompt_body(system: &str, prompt: &str) -> Value {
    let system = system.trim();
    let text = if system.is_empty() {
        prompt.to_owned()
    } else {
        format!("{system}\n\n{prompt}")
    };
    json!({ "text": text })
}
