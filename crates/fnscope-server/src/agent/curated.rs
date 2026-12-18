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
use std::time::Duration;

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
    /// Model id sent to the provider/engine.
    pub id: String,
    /// Display label (currently the id).
    pub label: String,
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
    out.sort();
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
    out.sort();
    out
}

/// Builds model options from provider `/models`, OpenCode variants and the saved model.
pub fn model_options(
    base_url: &str,
    api_key: Option<&str>,
    fallback_model: &str,
    opencode_provider: Option<&Value>,
) -> Vec<ModelOption> {
    let mut parsed: Vec<(String, Vec<String>)> = Vec::new();
    let trimmed_base = base_url.trim().trim_end_matches('/');
    if !trimmed_base.is_empty() {
        let url = format!("{trimmed_base}/models");
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(2)))
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let mut request = agent.get(&url);
        if let Some(key) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
            request = request.header("Authorization", &format!("Bearer {key}"));
        }
        if let Ok(mut response) = request.call() {
            if response.status().as_u16() == 200 {
                if let Ok(text) = response.body_mut().read_to_string() {
                    if let Ok(value) = serde_json::from_str::<Value>(&text) {
                        parsed = parse_provider_models(&value);
                    }
                }
            }
        }
    }
    let fallback = fallback_model.trim();
    let mut options: Vec<ModelOption> = Vec::new();
    let mut add_model = |id: &str, thinking: Vec<String>| {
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
        combined.sort();
        options.push(ModelOption {
            id: id.to_owned(),
            label: id.to_owned(),
            vision: is_vision_model(id),
            thinking: combined,
        });
    };
    if !fallback.is_empty() {
        add_model(fallback, Vec::new());
    }
    for (id, thinking) in parsed {
        add_model(&id, thinking);
    }
    if options.is_empty() {
        options.push(ModelOption {
            id: fallback.to_owned(),
            label: fallback.to_owned(),
            vision: false,
            thinking: Vec::new(),
        });
    }
    options.truncate(100);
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
                vec!["high".to_owned(), "low".to_owned()]
            )
        );
        let models = model_options("", None, "fallback-model", None);
        assert_eq!(models[0].id, "fallback-model");
        assert!(models[0].thinking.is_empty());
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
            vec!["high".to_owned(), "low".to_owned(), "max".to_owned()]
        );
        let merged = model_options("", None, "deepseek-v4.1-flash", Some(&provider));
        assert_eq!(merged[0].id, "deepseek-v4.1-flash");
        assert_eq!(merged[0].thinking, vec!["high", "low", "max"]);
        assert!(opencode_variants(None, "deepseek-v4.1-flash").is_empty());
    }

    #[test]
    fn thinking_values_are_safe_tokens_or_empty() {
        assert_eq!(normalize_thinking(" High "), "high");
        assert_eq!(normalize_thinking("bad value!"), "");
        assert_eq!(normalize_thinking(""), "");
    }
}
