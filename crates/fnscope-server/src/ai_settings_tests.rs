use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn temp_path() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    env::temp_dir().join(format!(
        "fnscope-ai-{}-{nanos}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn update(base_url: &str, model: &str, key: Option<&str>) -> AiSettingsUpdate {
    AiSettingsUpdate {
        base_url: base_url.to_owned(),
        model: model.to_owned(),
        thinking: None,
        model_source: None,
        api_key: key.map(str::to_owned),
        clear_api_key: false,
        enrich_scans: false,
        token_ceiling: Some(DEFAULT_TOKEN_CEILING),
        compaction_mode: Some(DEFAULT_COMPACTION_MODE.to_owned()),
        auto_compaction: None,
        compaction_buffer: None,
        compaction_keep_tokens: None,
        agent_runtime: None,
        tool_mode: None,
    }
}

#[test]
fn thinking_round_trips_and_rejects_unsafe_tokens() {
    let path = temp_path();
    let mut first = update("https://api.example.com/v1", "m", None);
    first.thinking = Some(" High ".to_owned());
    let saved = save(&path, first).expect("save thinking");
    assert_eq!(saved.thinking, "high");
    let mut next = update("https://api.example.com/v1", "m2", None);
    next.thinking = None;
    let preserved = save(&path, next).expect("preserve thinking");
    assert_eq!(preserved.thinking, "high");
    let mut bad = update("https://api.example.com/v1", "m", None);
    bad.thinking = Some("bad value!".to_owned());
    assert!(save(&path, bad).is_err());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn omitted_ceiling_and_mode_preserve_the_saved_values() {
    let path = temp_path();
    let mut first = update("https://api.example.com/v1", "m", None);
    first.token_ceiling = Some(200_000);
    first.compaction_mode = Some("llm".to_owned());
    save(&path, first).expect("seed settings");

    let mut omitted = update("https://api.example.com/v1", "m2", None);
    omitted.token_ceiling = None;
    omitted.compaction_mode = None;
    let saved = save(&path, omitted).expect("save without budget fields");
    assert_eq!(saved.model, "m2");
    assert_eq!(saved.token_ceiling, 200_000);
    assert_eq!(saved.compaction_mode, "llm");
    let _ = fs::remove_file(&path);
}

#[test]
fn old_settings_files_load_with_the_documented_defaults() {
    let path = temp_path();
    fs::write(
        &path,
        r#"{"baseUrl":"https://api.example.com/v1","model":"m","apiKey":"sk-old"}"#,
    )
    .expect("old ai.json");
    let saved = load_saved(&path).expect("load").expect("saved");
    assert_eq!(saved.token_ceiling, 200_000);
    assert_eq!(saved.compaction_mode, "deterministic");
    let settings = effective(&path).expect("effective");
    assert_eq!(settings.token_ceiling, 200_000);
    assert_eq!(settings.compaction_mode, "deterministic");
    let view = settings.view(None);
    assert_eq!(view.token_ceiling, 200_000);
    assert_eq!(view.compaction_mode, "deterministic");
    let _ = fs::remove_file(&path);
}

#[test]
fn an_unknown_persisted_budget_or_mode_falls_back_to_defaults() {
    let path = temp_path();
    fs::write(
            &path,
            r#"{"baseUrl":"https://api.example.com/v1","model":"m","tokenCeiling":12345,"compactionMode":"magic"}"#,
        )
        .expect("hand-edited ai.json");
    let settings = effective(&path).expect("effective");
    assert_eq!(settings.token_ceiling, 200_000);
    assert_eq!(settings.compaction_mode, "deterministic");
    let _ = fs::remove_file(&path);
}

#[test]
fn token_ceiling_and_mode_are_validated_and_persisted() {
    let path = temp_path();
    let mut bad_ceiling = update("https://api.example.com/v1", "m", None);
    bad_ceiling.token_ceiling = Some(12_000);
    assert!(save(&path, bad_ceiling).is_err());
    assert!(!path.exists());

    let mut bad_mode = update("https://api.example.com/v1", "m", None);
    bad_mode.compaction_mode = Some("magic".to_owned());
    assert!(save(&path, bad_mode).is_err());

    for ceiling in TOKEN_CEILINGS {
        for mode in COMPACTION_MODES {
            let mut valid = update("https://api.example.com/v1", "m", None);
            valid.token_ceiling = Some(ceiling);
            valid.compaction_mode = Some(mode.to_owned());
            let saved = save(&path, valid).expect("valid settings");
            assert_eq!(saved.token_ceiling, ceiling);
            assert_eq!(saved.compaction_mode, mode);
            let view = saved.view(None);
            assert_eq!(view.token_ceiling, ceiling);
            assert_eq!(view.compaction_mode, mode);
        }
    }
    let _ = fs::remove_file(&path);
}

#[test]
fn saved_settings_win_and_keep_the_key_private() {
    let path = temp_path();
    let saved = save(
        &path,
        update("http://127.0.0.1:4320/v1", "mock", Some("sk-test-1234")),
    )
    .expect("save");
    assert_eq!(saved.source, AiSource::Saved);
    assert!(saved.configured());
    assert_eq!(saved.api_key.as_deref(), Some("sk-test-1234"));
    let view = saved.view(None);
    assert!(view.api_key_set);
    assert_eq!(view.api_key_hint.as_deref(), Some("…1234"));
    assert!(!serde_json::to_string(&view)
        .expect("view")
        .contains("sk-test"));
    let _ = fs::remove_file(&path);
}

#[test]
fn blank_key_preserves_saved_key_and_clear_removes_it() {
    let path = temp_path();
    save(
        &path,
        update("https://example.test/v1", "model", Some("sk-keep")),
    )
    .expect("save");
    let kept = save(&path, update("https://example.test/v1", "model-2", None)).expect("save");
    assert_eq!(kept.api_key.as_deref(), Some("sk-keep"));
    assert_eq!(kept.model, "model-2");
    let mut cleared = update("https://example.test/v1", "model-2", None);
    cleared.clear_api_key = true;
    let cleared = save(&path, cleared).expect("save");
    assert!(cleared.api_key.is_none());
    let _ = fs::remove_file(&path);
}

#[test]
fn tool_mode_defaults_to_mcp_and_round_trips() {
    let path = temp_path();
    let saved = save(&path, update("https://example.test/v1", "m", None)).expect("save");
    assert_eq!(saved.tool_mode, "mcp");
    let mut cli = update("https://example.test/v1", "m", None);
    cli.tool_mode = Some("cli".to_owned());
    assert_eq!(save(&path, cli).expect("save").tool_mode, "cli");
    let mut both = update("https://example.test/v1", "m", None);
    both.tool_mode = Some("both".to_owned());
    assert_eq!(save(&path, both).expect("save").tool_mode, "both");
    let mut code = update("https://example.test/v1", "m", None);
    code.tool_mode = Some("code".to_owned());
    assert_eq!(save(&path, code).expect("save").tool_mode, "code");
    assert_eq!(normalize_tool_mode(" CODE "), "code");
    // An omitted field preserves the saved mode instead of resetting it.
    assert_eq!(
        save(&path, update("https://example.test/v1", "m", None))
            .expect("save")
            .tool_mode,
        "code"
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn legacy_file_without_tool_mode_loads_as_mcp_and_invalid_is_rejected() {
    let path = temp_path();
    fs::write(
        &path,
        r#"{"baseUrl":"https://example.test/v1","model":"m"}"#,
    )
    .expect("write");
    assert_eq!(effective(&path).expect("load").tool_mode, "mcp");
    let mut bad = update("https://example.test/v1", "m", None);
    bad.tool_mode = Some("shell".to_owned());
    assert!(save(&path, bad).expect_err("reject").contains("tool mode"));
    let _ = fs::remove_file(&path);
}

#[test]
fn loopback_is_configured_without_a_key_but_remote_is_not() {
    let local_path = temp_path();
    let local = save(&local_path, update("http://localhost:11434/v1", "m", None)).expect("save");
    assert!(local.configured());
    assert_eq!(local.request_key().as_deref(), Some("local"));
    let remote_path = temp_path();
    let remote = save(
        &remote_path,
        update("https://api.example.com/v1", "m", None),
    )
    .expect("save");
    assert!(!remote.configured());
    assert_eq!(remote.request_key(), None);
    assert!(!is_loopback("https://localhost.example.com/v1"));
    assert!(!is_loopback("https://127.0.0.1.example.com/v1"));
    assert!(is_loopback("http://[::1]:4320/v1"));
    assert!(is_loopback("http://127.0.0.2:4320/v1"));
    let deceptive_path = temp_path();
    let deceptive = save(
        &deceptive_path,
        update("https://localhost.example.com/v1", "m", None),
    )
    .expect("save");
    assert!(!deceptive.configured());
    assert_eq!(deceptive.request_key(), None);
    let _ = fs::remove_file(&local_path);
    let _ = fs::remove_file(&remote_path);
    let _ = fs::remove_file(&deceptive_path);
}

#[test]
fn invalid_url_is_rejected() {
    let path = temp_path();
    let error = save(&path, update("file:///etc/passwd", "m", None)).expect_err("reject");
    assert!(error.contains("http://"));
    assert!(save(&path, update("http://?x", "m", None)).is_err());
    assert!(save(&path, update("http://:4320/v1", "m", None)).is_err());
    assert!(!path.exists());
}

#[test]
fn clearing_restores_environment_or_defaults() {
    let path = temp_path();
    save(&path, update("https://api.example.com/v1", "m", Some("sk"))).expect("save");
    clear(&path).expect("clear");
    assert!(!path.exists());
    let after = effective(&path).expect("resolve");
    assert_ne!(after.source, AiSource::Saved);
}

#[test]
fn agent_runtime_preference_defaults_to_auto_and_round_trips() {
    let path = temp_path();
    let defaults = effective(&path).expect("resolve defaults");
    assert_eq!(defaults.agent_runtime, DEFAULT_AGENT_RUNTIME);
    let mut selected = update("http://localhost:11434/v1", "m", None);
    selected.agent_runtime = Some("opencode".to_owned());
    let saved = save(&path, selected).expect("save");
    assert_eq!(saved.agent_runtime, "opencode");
    let omitted = save(&path, update("http://localhost:11434/v1", "m2", None)).expect("save");
    assert_eq!(omitted.agent_runtime, "opencode");
    let mut builtin = update("http://localhost:11434/v1", "m2", None);
    builtin.agent_runtime = Some("builtin".to_owned());
    let switched = save(&path, builtin).expect("save");
    assert_eq!(switched.agent_runtime, "builtin");
    assert_eq!(normalize_agent_runtime("sidecar"), "opencode");
    assert_eq!(normalize_agent_runtime("codex"), "codex");
    assert_eq!(normalize_agent_runtime("Bad Id!"), "auto");
    let mut external = update("http://localhost:11434/v1", "m2", None);
    external.agent_runtime = Some("claude-code".to_owned());
    let selected_external = save(&path, external).expect("save external preference");
    assert_eq!(selected_external.agent_runtime, "claude-code");
    let mut invalid = update("http://localhost:11434/v1", "m2", None);
    invalid.agent_runtime = Some("Not An Id".to_owned());
    assert!(save(&path, invalid).is_err());
    let _ = fs::remove_file(&path);
}

#[test]
fn model_source_round_trips_preserves_and_rejects_unknown_values() {
    let path = temp_path();
    let defaults = effective(&path).expect("defaults");
    assert_eq!(defaults.model_source, "");
    let mut first = update("http://localhost:11434/v1", "opencode/deepseek-free", None);
    first.model_source = Some("opencode".to_owned());
    let saved = save(&path, first).expect("save opencode source");
    assert_eq!(saved.model_source, "opencode");
    assert_eq!(saved.view(None).model_source, "opencode");
    let preserved = save(&path, update("http://localhost:11434/v1", "m2", None)).expect("save");
    assert_eq!(preserved.model_source, "opencode");
    let mut bad = update("http://localhost:11434/v1", "m", None);
    bad.model_source = Some("magic".to_owned());
    assert!(save(&path, bad).is_err());
    let mut provider = update("http://localhost:11434/v1", "gpt-4o-mini", None);
    provider.model_source = Some("provider".to_owned());
    assert_eq!(
        save(&path, provider).expect("save provider").model_source,
        "provider"
    );
    let _ = fs::remove_file(&path);
}

#[test]
fn vision_is_a_conservative_model_capability() {
    assert!(is_vision_model("gpt-4o-mini"));
    assert!(is_vision_model("gpt-4.1"));
    assert!(is_vision_model("claude-3-5-sonnet"));
    assert!(is_vision_model("qwen2.5-vl-7b"));
    assert!(is_vision_model("deepseek-vl2"));
    assert!(!is_vision_model("gpt-3.5-turbo"));
    assert!(!is_vision_model("deepseek-v4.1-flash"));
    assert!(!is_vision_model("llama-3.1-70b"));
    assert!(!is_vision_model(""));
}

#[test]
fn provider_profiles_round_trip_mask_keys_and_activate() {
    let path = temp_path();
    let (openai, reload_first) = upsert_profile(
        &path,
        None,
        ProviderProfileUpdate {
            name: "OpenAI Work".to_owned(),
            base_url: "https://api.openai.com/v1".to_owned(),
            api_key: Some("sk-secret-1234".to_owned()),
            clear_api_key: false,
            model: "gpt-4o-mini".to_owned(),
            thinking: Some("low".to_owned()),
            models: Some(vec![
                "gpt-4o-mini".to_owned(),
                "gpt-4o".to_owned(),
                "gpt-4o-mini".to_owned(),
            ]),
            context_window: None,
            activate: true,
        },
    )
    .expect("create openai profile");
    assert!(reload_first);
    assert!(openai.active);
    assert!(openai.api_key_set);
    assert_eq!(openai.api_key_hint.as_deref(), Some("…1234"));
    assert_eq!(openai.models, vec!["gpt-4o-mini", "gpt-4o"]);

    let (ollama, reload_second) = upsert_profile(
        &path,
        None,
        ProviderProfileUpdate {
            name: "Local Ollama".to_owned(),
            base_url: "http://127.0.0.1:11434/v1".to_owned(),
            api_key: None,
            clear_api_key: false,
            model: "qwen2.5-coder".to_owned(),
            thinking: None,
            models: Some(vec!["qwen2.5-coder".to_owned(), "llama3.2".to_owned()]),
            context_window: None,
            activate: false,
        },
    )
    .expect("create ollama profile");
    assert!(!reload_second);
    assert!(!ollama.active);
    assert!(ollama.loopback);
    assert!(!ollama.api_key_set);

    // Updating without an API key preserves the stored key.
    let (updated, reloaded) = upsert_profile(
        &path,
        Some(&openai.id),
        ProviderProfileUpdate {
            name: "OpenAI Prod".to_owned(),
            base_url: "https://api.openai.com/v1".to_owned(),
            api_key: Some("   ".to_owned()),
            clear_api_key: false,
            model: "gpt-4o".to_owned(),
            thinking: Some("high".to_owned()),
            models: None,
            context_window: None,
            activate: false,
        },
    )
    .expect("update active profile");
    assert!(reloaded);
    assert!(updated.api_key_set);
    assert_eq!(updated.api_key_hint.as_deref(), Some("…1234"));
    assert_eq!(updated.models, vec!["gpt-4o-mini", "gpt-4o"]);

    // Switching to Ollama updates effective settings without losing OpenAI's key.
    let switched = activate_profile(
        &path,
        &ollama.id,
        ActivateProfileRequest {
            model: Some("llama3.2".to_owned()),
            thinking: None,
        },
    )
    .expect("activate ollama");
    assert_eq!(switched.active_profile_id, ollama.id);
    assert_eq!(switched.base_url, "http://127.0.0.1:11434/v1");
    assert_eq!(switched.model, "llama3.2");
    assert_eq!(switched.api_key, None);
    assert_eq!(switched.profiles.len(), 2);
    let openai_after = switched
        .profiles
        .iter()
        .find(|p| p.id == openai.id)
        .expect("openai still saved");
    assert!(openai_after.api_key_set);
    assert!(!openai_after.active);

    // Deleting a profile removes it from the list.
    let after_delete = delete_profile(&path, &ollama.id).expect("delete ollama");
    assert!(after_delete.active_profile_id.is_empty());
    assert_eq!(after_delete.profiles.len(), 1);

    // Resolving endpoint reuses stored key when omitted.
    let (url, key) = resolve_profile_endpoint(&path, Some(&openai.id), None, None)
        .expect("resolve openai endpoint");
    assert_eq!(url, "https://api.openai.com/v1");
    assert_eq!(key.as_deref(), Some("sk-secret-1234"));

    // Serialized view must never contain the raw key.
    let json = serde_json::to_string(&after_delete.view(None)).expect("serialize view");
    assert!(!json.contains("sk-secret-1234"));
    let _ = fs::remove_file(&path);
}
