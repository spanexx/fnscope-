use super::super::engine::{EngineCapabilities, EngineRegistry};
use crate::ai_settings::{is_vision_model, AiSettings};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::helpers::*;
use super::runtime::*;

/// Upper bound for `opencode models --verbose`; catalog requests never hang on it.
pub(super) const OPENCODE_MODELS_TIMEOUT: Duration = Duration::from_secs(8);

/// One curated or custom engine shown in the Agent catalog.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CuratedEngine {
    /// Stable catalog id (external manifests reuse the same id).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Short explanation of the engine.
    pub description: String,
    /// `opencode` or `external`.
    pub source: String,
    /// CLI command that must be present for an external adapter or detects a CLI.
    pub command: String,
    /// Optional npm package hint for external CLIs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// `system` (system-installed binary) or `external-adapter` (requires wrapper).
    pub install_kind: String,
    /// Human installation/setup guidance.
    pub install_hint: String,
    /// True for the built-in curated list; false for user custom manifests.
    pub curated: bool,
    /// True for user-provided external manifests.
    pub custom: bool,
    /// True when the engine adapter exists in the registry.
    pub installed: bool,
    /// True when the engine can run a turn now.
    pub available: bool,
    /// True when this engine is the active registry selection.
    pub active: bool,
    /// Declared capabilities from its descriptor or external defaults.
    pub capabilities: EngineCapabilities,
}

/// One selectable model with its advertised thinking variants.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelOption {
    /// Model id sent to the provider/engine (`provider/model` for OpenCode-native models).
    pub id: String,
    /// Display label reported by the engine, falling back to the id.
    pub label: String,
    /// Provider group label shown in the picker (for example `OpenCode`).
    pub provider: String,
    /// Where the model is served: `opencode` or `provider`.
    pub source: String,
    /// True when the engine reports zero input and output cost.
    pub free: bool,
    /// Server-derived vision capability.
    pub vision: bool,
    /// Advertised thinking variants (`low`, `high`, ...); empty means default only.
    pub thinking: Vec<String>,
    /// Model input window in tokens from `limit.input` capped by `limit.context`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<usize>,
}

/// Current unified selection returned with the catalog.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogCurrent {
    /// Saved model id.
    pub model: String,
    /// Saved thinking variant or empty/default sentinel.
    pub thinking: String,
    /// Saved model source: `provider` or `opencode`.
    pub source: String,
}

/// Body of `GET /api/agent/catalog`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCatalogResponse {
    /// Curated engines plus any registered custom external adapters.
    pub engines: Vec<CuratedEngine>,
    /// Models available for the configured provider.
    pub models: Vec<ModelOption>,
    /// Current saved model/thinking.
    pub current: CatalogCurrent,
}

/// One curated engine definition before registry status is applied.
pub(super) struct CatalogSpec {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) description: &'static str,
    pub(super) source: &'static str,
    pub(super) command: &'static str,
    pub(super) package: Option<&'static str>,
    pub(super) install_kind: &'static str,
    pub(super) install_hint: &'static str,
}

pub(super) const CURATED: [CatalogSpec; 4] = [
    CatalogSpec {
        id: "opencode",
        name: "OpenCode",
        description: "System-installed OpenCode sidecar with v2 API streaming, approvals and UI tools.",
        source: "opencode",
        command: "opencode",
        package: None,
        install_kind: "system",
        install_hint: "Install OpenCode with your package manager and ensure `opencode` is on PATH, or set FNSCOPE_OPENCODE_BIN.",
    },
    CatalogSpec {
        id: "codex",
        name: "Codex",
        description: "OpenAI Codex CLI plugged in through a fnscope-agent-v1 external adapter manifest.",
        source: "external",
        command: "codex",
        package: Some("@openai/codex"),
        install_kind: "external-adapter",
        install_hint: "Install `npm install -g @openai/codex`, then add an engines/codex.json adapter manifest.",
    },
    CatalogSpec {
        id: "claude-code",
        name: "Claude Code",
        description: "Anthropic Claude Code CLI plugged in through a fnscope-agent-v1 external adapter manifest.",
        source: "external",
        command: "claude",
        package: Some("@anthropic-ai/claude-code"),
        install_kind: "external-adapter",
        install_hint: "Install `npm install -g @anthropic-ai/claude-code`, then add an engines/claude-code.json adapter manifest.",
    },
    CatalogSpec {
        id: "kimi",
        name: "Kimi",
        description: "Moonshot Kimi Code CLI plugged in through a fnscope-agent-v1 external adapter manifest.",
        source: "external",
        command: "kimi",
        package: None,
        install_kind: "external-adapter",
        install_hint: "Install Kimi Code CLI (`kimi --version` must resolve), then add an engines/kimi.json adapter manifest.",
    },
];

/// Default capabilities for a curated external engine without a manifest.
pub(super) fn external_defaults() -> EngineCapabilities {
    EngineCapabilities {
        streaming: true,
        thoughts: true,
        permissions: false,
        ui_tools: true,
        images: false,
        resume: true,
        subagents: false,
        read_only: false,
    }
}

/// Builds the curated catalog plus custom external adapters from the live registry.
pub fn catalog(registry: &EngineRegistry) -> Vec<CuratedEngine> {
    registry.refresh_manifests();
    let descriptors = registry.descriptors();
    let active = registry.active_id();
    let mut engines = Vec::new();
    for spec in &CURATED {
        let descriptor = descriptors.iter().find(|entry| entry.id == spec.id);
        engines.push(CuratedEngine {
            id: spec.id.to_owned(),
            name: spec.name.to_owned(),
            description: spec.description.to_owned(),
            source: spec.source.to_owned(),
            command: spec.command.to_owned(),
            package: spec.package.map(str::to_owned),
            install_kind: spec.install_kind.to_owned(),
            install_hint: spec.install_hint.to_owned(),
            curated: true,
            custom: false,
            installed: descriptor.is_some(),
            available: descriptor.is_some_and(|entry| entry.available),
            active: active == spec.id,
            capabilities: descriptor
                .map(|entry| entry.capabilities.clone())
                .unwrap_or_else(external_defaults),
        });
    }
    let curated_ids: Vec<&str> = CURATED.iter().map(|spec| spec.id).collect();
    for descriptor in descriptors {
        if descriptor.source != "external" || curated_ids.contains(&descriptor.id.as_str()) {
            continue;
        }
        engines.push(CuratedEngine {
            id: descriptor.id.clone(),
            name: descriptor.name.clone(),
            description: "Custom external engine adapter loaded from engines/*.json.".to_owned(),
            source: "external".to_owned(),
            command: descriptor.binary.clone().unwrap_or_default(),
            package: None,
            install_kind: "external-adapter".to_owned(),
            install_hint: "Custom adapter manifest loaded from the engines directory.".to_owned(),
            curated: false,
            custom: true,
            installed: true,
            available: descriptor.available,
            active: descriptor.active,
            capabilities: descriptor.capabilities.clone(),
        });
    }
    engines
}

/// Canonical display order for reasoning variants; unknown ids follow alphabetically.
pub(super) fn variant_rank(variant: &str) -> usize {
    const ORDER: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
    ORDER
        .iter()
        .position(|candidate| *candidate == variant)
        .unwrap_or(ORDER.len())
}

/// Sorts and dedupes thinking variants into the shared canonical order.
pub(super) fn sort_variants(variants: &mut Vec<String>) {
    variants.sort_by(|left, right| {
        variant_rank(left)
            .cmp(&variant_rank(right))
            .then_with(|| left.cmp(right))
    });
    variants.dedup();
}

/// Human group label for a provider id reported by OpenCode.
pub fn provider_label(provider_id: &str) -> String {
    let trimmed = provider_id.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" => "Provider".to_owned(),
        "opencode" => "OpenCode".to_owned(),
        "openai" => "OpenAI".to_owned(),
        "anthropic" => "Anthropic".to_owned(),
        "google" => "Google".to_owned(),
        "openrouter" => "OpenRouter".to_owned(),
        other => other
            .split(['-', '_'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Provider host label for the configured OpenAI-compatible endpoint.
pub(super) fn provider_host(base_url: &str) -> String {
    let rest = base_url
        .trim()
        .strip_prefix("http://")
        .or_else(|| base_url.trim().strip_prefix("https://"))
        .unwrap_or(base_url.trim());
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    if host.is_empty() {
        "Provider".to_owned()
    } else {
        host.to_owned()
    }
}

/// Parses `opencode models --verbose` blocks into catalog options.
///
/// Each block is a `provider/model` header line followed by a pretty JSON object
/// with the model name, cost, capabilities and resolved variants.
pub fn parse_opencode_models(text: &str) -> Vec<ModelOption> {
    let mut options: Vec<ModelOption> = Vec::new();
    let mut header: Option<String> = None;
    let mut json_lines: Vec<&str> = Vec::new();
    let push_block = |header: &str, raw: &str, options: &mut Vec<ModelOption>| {
        let Ok(object) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        let provider_id = object
            .get("providerID")
            .and_then(Value::as_str)
            .or_else(|| header.split_once('/').map(|(provider, _)| provider))
            .unwrap_or("")
            .trim()
            .to_owned();
        let model_id = object
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| header.split_once('/').map(|(_, model)| model))
            .unwrap_or("")
            .trim()
            .to_owned();
        if provider_id.is_empty() || model_id.is_empty() {
            return;
        }
        let id = format!("{provider_id}/{model_id}");
        if options.iter().any(|option| option.id == id) {
            return;
        }
        let label = object
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&model_id)
            .to_owned();
        let cost_input = object
            .get("cost")
            .and_then(|cost| cost.get("input"))
            .and_then(Value::as_f64)
            .unwrap_or(1.0);
        let cost_output = object
            .get("cost")
            .and_then(|cost| cost.get("output"))
            .and_then(Value::as_f64)
            .unwrap_or(1.0);
        let free = cost_input == 0.0 && cost_output == 0.0;
        let capabilities = object.get("capabilities");
        let vision = capabilities
            .and_then(|caps| caps.get("attachment"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || capabilities
                .and_then(|caps| caps.get("input"))
                .and_then(|input| input.get("image"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
        let mut thinking = variants_from(object.get("variants"));
        sort_variants(&mut thinking);
        let context_window = crate::assistant_compaction::context_window_from_limit(&object);
        options.push(ModelOption {
            id,
            label,
            provider: provider_label(&provider_id),
            source: "opencode".to_owned(),
            free,
            vision,
            thinking,
            context_window,
        });
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if json_lines.is_empty() {
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('{') {
                if header.is_some() {
                    json_lines.push(trimmed);
                }
                continue;
            }
            if trimmed.contains('/') && !trimmed.contains(char::is_whitespace) {
                header = Some(trimmed.to_owned());
            }
            continue;
        }
        json_lines.push(trimmed);
        let raw = json_lines.join("\n");
        if let Ok(value) = serde_json::from_str::<Value>(&raw) {
            if value.is_object() {
                if let Some(current) = header.take() {
                    push_block(&current, &raw, &mut options);
                }
                json_lines.clear();
            }
        }
    }
    if let Some(current) = header.as_deref() {
        if !json_lines.is_empty() {
            push_block(current, &json_lines.join("\n"), &mut options);
        }
    }
    options
}

/// Runs `<opencode> models --verbose` with a hard timeout and parses the result.
pub fn run_opencode_models(binary: &Path) -> Vec<ModelOption> {
    let mut command = if cfg!(windows)
        && binary
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("cmd"))
    {
        let mut command = Command::new("cmd");
        command.arg("/C").arg(binary);
        command
    } else {
        Command::new(binary)
    };
    command
        .args(["models", "--verbose"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    super::super::process::hide_console(&mut command);
    let Ok(mut child) = command.spawn() else {
        return Vec::new();
    };
    let stdout = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut buffer = String::new();
        if let Some(mut pipe) = stdout {
            let _ = pipe.read_to_string(&mut buffer);
        }
        buffer
    });
    let deadline = Instant::now() + OPENCODE_MODELS_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let text = reader.join().unwrap_or_default();
    parse_opencode_models(&text)
}
