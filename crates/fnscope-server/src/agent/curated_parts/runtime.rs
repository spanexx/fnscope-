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
use super::helpers::*;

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
    use super::super::*;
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
  "limit": { "context": 1000000, "input": 200000 },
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
        assert_eq!(parsed[0].context_window, Some(200_000));
        assert_eq!(parsed[1].context_window, None);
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
            context_window: None,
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
