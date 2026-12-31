use super::super::engine::{EngineCapabilities, EngineRegistry};
use crate::ai_settings::{is_vision_model, AiSettings};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::core::*;
use super::runtime::*;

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
pub(super) fn variants_from(value: Option<&Value>) -> Vec<String> {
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
pub(super) fn parse_provider_models(value: &Value) -> Vec<(String, Vec<String>)> {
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
            context_window: None,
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
                context_window: None,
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
            context_window: None,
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
            context_window: None,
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
