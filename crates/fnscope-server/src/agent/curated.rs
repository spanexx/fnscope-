//! Curated agent catalog and model/thinking options for the unified settings screen.
//!
//! The catalog is intentionally honest: OpenCode is the one managed engine with
//! a pinned one-click installer; Codex, Claude Code and Kimi are curated external
//! targets whose CLI/adapters must be present before selection. Models are read
//! from the configured OpenAI-compatible `/models` endpoint and OpenCode's cached
//! `/provider` catalog; thinking levels are only shown when advertised.

use super::engine::{EngineCapabilities, EngineRegistry};
use crate::ai_settings::{is_vision_model, AiSettings};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Upper bound for `opencode models --verbose`; catalog requests never hang on it.
const OPENCODE_MODELS_TIMEOUT: Duration = Duration::from_secs(8);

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
    /// `pinned-tarball` (managed one-click) or `external-adapter` (requires wrapper).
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
struct CatalogSpec {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    source: &'static str,
    command: &'static str,
    package: Option<&'static str>,
    install_kind: &'static str,
    install_hint: &'static str,
}

const CURATED: [CatalogSpec; 4] = [
    CatalogSpec {
        id: "opencode",
        name: "OpenCode",
        description: "Detachable coding agent sidecar managed by fnscope, with SSE streaming, approvals and UI tools.",
        source: "opencode",
        command: "opencode",
        package: None,
        install_kind: "pinned-tarball",
        install_hint: "One-click install provisions the pinned OpenCode 1.19.5 binary.",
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
fn external_defaults() -> EngineCapabilities {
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
fn variant_rank(variant: &str) -> usize {
    const ORDER: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
    ORDER
        .iter()
        .position(|candidate| *candidate == variant)
        .unwrap_or(ORDER.len())
}

/// Sorts and dedupes thinking variants into the shared canonical order.
fn sort_variants(variants: &mut Vec<String>) {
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
fn provider_host(base_url: &str) -> String {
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
        options.push(ModelOption {
            id,
            label,
            provider: provider_label(&provider_id),
            source: "opencode".to_owned(),
            free,
            vision,
            thinking,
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
    super::process::hide_console(&mut command);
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

/// Normalizes an optional thinking value to a safe short token or empty.
pub fn normalize_thinking(value: &str) -> String {
    let trimmed = value.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > 32
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        String::new()
    } else {
        trimmed
    }
}

/// Parses provider `/models` JSON or OpenCode `/provider` variant metadata.
fn variants_from(value: Option<&Value>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(object) = value.as_object() {
        for key in object.keys() {
            let normalized = normalize_thinking(key);
            if !normalized.is_empty() && normalized != "default" && !out.contains(&normalized) {
                out.push(normalized);
            }
        }
    } else if let Some(array) = value.as_array() {
        for entry in array {
            let raw = entry
                .as_str()
                .or_else(|| entry.get("id").and_then(Value::as_str))
                .or_else(|| entry.get("name").and_then(Value::as_str))
                .unwrap_or("");
            let normalized = normalize_thinking(raw);
            if !normalized.is_empty() && normalized != "default" && !out.contains(&normalized) {
                out.push(normalized);
            }
        }
    }
    sort_variants(&mut out);
    out
}

/// Parses `{ data: [{ id, variants? }] }` into model ids and variant hints.
fn parse_provider_models(value: &Value) -> Vec<(String, Vec<String>)> {
    let items = value
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| value.get("models").and_then(Value::as_array));
    let Some(items) = items else {
        return Vec::new();
    };
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| item.get("name").and_then(Value::as_str))
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let mut thinking = variants_from(
            item.get("variants")
                .or_else(|| item.get("reasoningEfforts"))
                .or_else(|| item.get("reasoning_efforts"))
                .or_else(|| item.get("supported_reasoning_levels")),
        );
        if thinking.is_empty() {
            thinking = Vec::new();
        }
        if let Some(existing) = out.iter_mut().find(|(seen, _)| seen == id) {
            for variant in thinking {
                if !existing.1.contains(&variant) {
                    existing.1.push(variant);
                }
            }
        } else {
            out.push((id.to_owned(), thinking));
        }
    }
    out
}

/// Extracts thinking variants for one model from an OpenCode `/provider` response.
pub fn opencode_variants(provider_json: Option<&Value>, model: &str) -> Vec<String> {
    let Some(root) = provider_json else {
        return Vec::new();
    };
    let providers = root
        .get("providers")
        .and_then(Value::as_array)
        .or_else(|| root.get("all").and_then(Value::as_array))
        .or_else(|| root.as_array());
    let Some(providers) = providers else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for provider in providers {
        let Some(models) = provider.get("models") else {
            continue;
        };
        let entry = if let Some(object) = models.as_object() {
            object.get(model).or_else(|| {
                object
                    .iter()
                    .find(|(_, entry)| entry.get("id").and_then(Value::as_str) == Some(model))
                    .map(|(_, entry)| entry)
            })
        } else if let Some(array) = models.as_array() {
            array.iter().find(|entry| {
                entry.get("id").and_then(Value::as_str) == Some(model)
                    || entry.get("name").and_then(Value::as_str) == Some(model)
            })
        } else {
            None
        };
        let Some(entry) = entry else {
            continue;
        };
        let variants = variants_from(
            entry
                .get("variants")
                .or_else(|| entry.get("reasoningEfforts"))
                .or_else(|| entry.get("reasoning_efforts")),
        );
        for variant in variants {
            if !out.contains(&variant) {
                out.push(variant);
            }
        }
    }
    sort_variants(&mut out);
    out
}

/// Fetches OpenAI-compatible `/models` entries from one provider endpoint.
pub fn fetch_provider_models(
    base_url: &str,
    api_key: Option<&str>,
    timeout: Duration,
) -> Result<Vec<ModelOption>, String> {
    let trimmed_base = base_url.trim().trim_end_matches('/');
    if trimmed_base.is_empty() {
        return Err("base URL is required".to_owned());
    }
    let url = format!("{trimmed_base}/models");
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut request = agent.get(&url);
    if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
        request = request.header("Authorization", &format!("Bearer {key}"));
    }
    let mut response = request
        .call()
        .map_err(|error| format!("could not reach {url}: {error}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("could not read {url}: {error}"))?;
    if status != 200 {
        let preview: String = text.trim().chars().take(180).collect();
        return Err(if preview.is_empty() {
            format!("{url} returned HTTP {status}")
        } else {
            format!("{url} returned HTTP {status}: {preview}")
        });
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{url} returned invalid JSON: {error}"))?;
    let provider_group = provider_host(trimmed_base);
    let mut models = Vec::new();
    for (id, mut thinking) in parse_provider_models(&value) {
        let id = id.trim();
        if id.is_empty() || models.iter().any(|seen: &ModelOption| seen.id == id) {
            continue;
        }
        sort_variants(&mut thinking);
        models.push(ModelOption {
            id: id.to_owned(),
            label: id.to_owned(),
            provider: provider_group.clone(),
            source: "provider".to_owned(),
            free: false,
            vision: is_vision_model(id),
            thinking,
        });
    }
    models.truncate(200);
    Ok(models)
}

/// Builds model options from OpenCode CLI models, provider `/models` and the saved model.
pub fn model_options(
    base_url: &str,
    api_key: Option<&str>,
    fallback_model: &str,
    opencode_provider: Option<&Value>,
    opencode_cli: &[ModelOption],
    fallback_source: &str,
) -> Vec<ModelOption> {
    let trimmed_base = base_url.trim().trim_end_matches('/');
    let parsed: Vec<(String, Vec<String>)> = if trimmed_base.is_empty() {
        Vec::new()
    } else {
        fetch_provider_models(trimmed_base, api_key, Duration::from_secs(2))
            .unwrap_or_default()
            .into_iter()
            .map(|entry| (entry.id, entry.thinking))
            .collect()
    };
    let provider_group = provider_host(trimmed_base);
    let fallback = fallback_model.trim();
    let mut options: Vec<ModelOption> = Vec::new();
    // OpenCode-native models come first, so the picker opens on the engine's own catalog.
    for option in opencode_cli {
        if options.iter().any(|seen| seen.id == option.id) {
            continue;
        }
        options.push(option.clone());
    }
    if !fallback.is_empty() && fallback_source == "opencode" && fallback.contains('/') {
        let provider = fallback.split_once('/').map(|(head, _)| head).unwrap_or("");
        if !options.iter().any(|option| option.id == fallback) {
            options.push(ModelOption {
                id: fallback.to_owned(),
                label: fallback
                    .split_once('/')
                    .map(|(_, tail)| tail)
                    .unwrap_or(fallback)
                    .to_owned(),
                provider: provider_label(provider),
                source: "opencode".to_owned(),
                free: false,
                vision: is_vision_model(fallback),
                thinking: Vec::new(),
            });
        }
    }
    let mut add_provider = |id: &str, thinking: Vec<String>| {
        let id = id.trim();
        if id.is_empty() || options.iter().any(|option| option.id == id) {
            return;
        }
        let mut combined = thinking;
        for variant in opencode_variants(opencode_provider, id) {
            if !combined.contains(&variant) {
                combined.push(variant);
            }
        }
        sort_variants(&mut combined);
        options.push(ModelOption {
            id: id.to_owned(),
            label: id.to_owned(),
            provider: provider_group.clone(),
            source: "provider".to_owned(),
            free: false,
            vision: is_vision_model(id),
            thinking: combined,
        });
    };
    if !fallback.is_empty() && !(fallback_source == "opencode" && fallback.contains('/')) {
        add_provider(fallback, Vec::new());
    }
    for (id, thinking) in parsed {
        add_provider(&id, thinking);
    }
    if options.is_empty() {
        options.push(ModelOption {
            id: fallback.to_owned(),
            label: fallback.to_owned(),
            provider: provider_group,
            source: "provider".to_owned(),
            free: false,
            vision: is_vision_model(fallback),
            thinking: Vec::new(),
        });
    }
    options.truncate(200);
    options
}

/// Builds the complete catalog response for the settings screen.
pub fn response(
    registry: &EngineRegistry,
    settings: &AiSettings,
    models: Vec<ModelOption>,
) -> AgentCatalogResponse {
    AgentCatalogResponse {
        engines: catalog(registry),
        models,
        current: CatalogCurrent {
            model: settings.model.clone(),
            thinking: settings.thinking.clone(),
            source: if settings.model_source.is_empty() {
                "provider".to_owned()
            } else {
                settings.model_source.clone()
            },
        },
    }
}

/// Exposed for tests and diagnostics: a small status summary of the catalog.
pub fn summary(engines: &[CuratedEngine]) -> Value {
    json!({
        "curated": engines.iter().filter(|engine| engine.curated).count(),
        "custom": engines.iter().filter(|engine| engine.custom).count(),
        "available": engines.iter().filter(|engine| engine.available).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::opencode::OpencodeManager;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fnscope-curated-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temp dir");
        root
    }

    #[test]
    fn catalog_lists_curated_engines_and_custom_adapters() {
        let root = temp_dir("catalog");
        let engines_dir = root.join("engines");
        fs::create_dir_all(&engines_dir).expect("engines");
        fs::write(
            engines_dir.join("mock.json"),
            json!({
                "id": "mock",
                "name": "Mock Adapter",
                "command": "sh",
                "protocol": "fnscope-agent-v1"
            })
            .to_string(),
        )
        .expect("manifest");
        let registry = EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines_dir);
        let engines = catalog(&registry);
        let ids: Vec<&str> = engines.iter().map(|engine| engine.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["opencode", "codex", "claude-code", "kimi", "mock"]
        );
        assert!(engines.iter().filter(|engine| engine.curated).count() == 4);
        assert_eq!(engines[1].install_kind, "external-adapter");
        assert!(engines[1].package.as_deref() == Some("@openai/codex"));
        let mock = engines
            .iter()
            .find(|engine| engine.id == "mock")
            .expect("mock");
        assert!(mock.custom);
        assert!(mock.installed);
        assert_eq!(summary(&engines)["curated"], json!(4));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn provider_models_parse_merge_and_keep_fallback() {
        let payload = json!({
            "data": [
                { "id": "model-a", "variants": ["low", "high"] },
                { "id": "model-b" }
            ]
        });
        let parsed = parse_provider_models(&payload);
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed[0],
            (
                "model-a".to_owned(),
                vec!["low".to_owned(), "high".to_owned()]
            )
        );
        let models = model_options("", None, "fallback-model", None, &[], "");
        assert_eq!(models[0].id, "fallback-model");
        assert_eq!(models[0].source, "provider");
        assert!(models[0].thinking.is_empty());
    }

    #[test]
    fn opencode_cli_models_parse_label_cost_capabilities_and_variants() {
        let text = r#"opencode/deepseek-v4.1-flash-free
{
  "id": "deepseek-v4.1-flash-free",
  "providerID": "opencode",
  "name": "DeepSeek V4.1 Flash 1214 Free",
  "cost": { "input": 0, "output": 0 },
  "capabilities": { "attachment": false, "input": { "image": true } },
  "variants": {
    "max": { "reasoningEffort": "max" },
    "low": { "reasoningEffort": "low" },
    "high": { "reasoningEffort": "high" }
  }
}
anthropic/claude-sonnet
{
  "id": "claude-sonnet",
  "providerID": "anthropic",
  "name": "Claude Sonnet",
  "cost": { "input": 3, "output": 15 },
  "capabilities": { "attachment": true, "input": { "image": false } },
  "variants": {}
}
"#;
        let parsed = parse_opencode_models(text);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "opencode/deepseek-v4.1-flash-free");
        assert_eq!(parsed[0].label, "DeepSeek V4.1 Flash 1214 Free");
        assert_eq!(parsed[0].provider, "OpenCode");
        assert_eq!(parsed[0].source, "opencode");
        assert!(parsed[0].free);
        assert!(parsed[0].vision);
        assert_eq!(
            parsed[0].thinking,
            vec!["low".to_owned(), "high".to_owned(), "max".to_owned()]
        );
        assert_eq!(parsed[1].provider, "Anthropic");
        assert!(!parsed[1].free);
        assert!(parsed[1].vision);
        assert!(parsed[1].thinking.is_empty());
    }

    #[test]
    fn model_options_put_opencode_first_dedupe_and_label_provider_host() {
        let cli = vec![ModelOption {
            id: "opencode/deepseek-v4.1-flash-free".to_owned(),
            label: "DeepSeek V4.1 Flash 1214 Free".to_owned(),
            provider: "OpenCode".to_owned(),
            source: "opencode".to_owned(),
            free: true,
            vision: false,
            thinking: vec!["low".to_owned(), "high".to_owned()],
        }];
        let models = model_options("", None, "deepseek-v4.1-flash-free", None, &cli, "opencode");
        assert_eq!(models[0].id, "opencode/deepseek-v4.1-flash-free");
        assert_eq!(models[0].source, "opencode");
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].id, "deepseek-v4.1-flash-free");
        assert_eq!(models[1].provider, "Provider");
        assert_eq!(models[1].source, "provider");
        assert_eq!(provider_label("openai"), "OpenAI");
        assert_eq!(provider_label("moonshot-ai"), "Moonshot Ai");
    }

    #[test]
    fn opencode_variants_are_extracted_from_provider_catalog() {
        let provider = json!({
            "providers": [{
                "id": "fnscope",
                "models": {
                    "deepseek-v4.1-flash": {
                        "id": "deepseek-v4.1-flash",
                        "variants": {
                            "low": { "reasoningEffort": "low" },
                            "high": { "reasoningEffort": "high" },
                            "max": { "reasoningEffort": "max" }
                        }
                    }
                }
            }]
        });
        assert_eq!(
            opencode_variants(Some(&provider), "deepseek-v4.1-flash"),
            vec!["low".to_owned(), "high".to_owned(), "max".to_owned()]
        );
        let merged = model_options("", None, "deepseek-v4.1-flash", Some(&provider), &[], "");
        assert_eq!(merged[0].id, "deepseek-v4.1-flash");
        assert_eq!(merged[0].thinking, vec!["low", "high", "max"]);
        assert!(opencode_variants(None, "deepseek-v4.1-flash").is_empty());
    }

    #[test]
    fn thinking_values_are_safe_tokens_or_empty() {
        assert_eq!(normalize_thinking(" High "), "high");
        assert_eq!(normalize_thinking("bad value!"), "");
        assert_eq!(normalize_thinking(""), "");
    }
}
