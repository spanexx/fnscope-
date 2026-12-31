//! Local AI provider settings shared by the assistant and scan enrichment.
//!
//! The browser writes one small config file next to the system database. The
//! assistant reads it live; the CLI reads the same file on the next scan. The
//! API key is never returned to the browser, only a short hint.

use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// Default OpenAI-compatible chat-completions endpoint.
pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
/// Default fast model used when the user has not chosen one.
pub const DEFAULT_MODEL: &str = "gpt-4o-mini";
/// Default prompt budget in tokens.
pub const DEFAULT_TOKEN_CEILING: i64 = 200_000;
/// Default culture compaction strategy.
pub const DEFAULT_COMPACTION_MODE: &str = "deterministic";
/// Automatic conversation compaction defaults to on.
pub const DEFAULT_AUTO_COMPACTION: bool = true;
/// Default share of a model window kept free before auto compaction.
pub const DEFAULT_COMPACTION_BUFFER: &str = "15%";
/// Default recent conversation tokens kept verbatim beside a checkpoint.
pub const DEFAULT_COMPACTION_KEEP_TOKENS: i64 = 15_000;
/// Prompt budgets the session builder understands.
pub const TOKEN_CEILINGS: [i64; 3] = [16_000, 50_000, 200_000];
/// Culture compaction modes the session builder understands.
pub const COMPACTION_MODES: [&str; 2] = ["deterministic", "llm"];
/// Runtime preferences the assistant understands.
pub const AGENT_RUNTIMES: [&str; 3] = ["auto", "opencode", "builtin"];
/// Where the saved model comes from: legacy/provider or OpenCode-native.
pub const MODEL_SOURCES: [&str; 3] = ["", "provider", "opencode"];
/// Default runtime preference: use OpenCode when an OpenCode binary is available.
pub const DEFAULT_AGENT_RUNTIME: &str = "auto";

fn default_token_ceiling() -> i64 {
    DEFAULT_TOKEN_CEILING
}

fn default_compaction_mode() -> String {
    DEFAULT_COMPACTION_MODE.to_owned()
}

fn default_auto_compaction() -> bool {
    DEFAULT_AUTO_COMPACTION
}

fn default_compaction_buffer() -> String {
    DEFAULT_COMPACTION_BUFFER.to_owned()
}

fn default_compaction_keep_tokens() -> i64 {
    DEFAULT_COMPACTION_KEEP_TOKENS
}

fn default_agent_runtime() -> String {
    DEFAULT_AGENT_RUNTIME.to_owned()
}

/// Tool interface presented to the assistant: MCP bridge, fnscope CLI, both, or Code Mode.
pub const TOOL_MODES: [&str; 4] = ["mcp", "cli", "both", "code"];
/// MCP stays the default so existing workflows are unchanged until switched.
pub const DEFAULT_TOOL_MODE: &str = "mcp";

fn default_tool_mode() -> String {
    DEFAULT_TOOL_MODE.to_owned()
}

/// File name beside the SQLite database.
const CONFIG_FILE: &str = "ai.json";
/// Optional override for tests and unusual installs.
const CONFIG_ENV: &str = "FNSCOPE_AI_CONFIG";
/// Key variables accepted when no browser config has been saved.
const API_KEY_VARS: [&str; 5] = [
    "FNSCOPE_ASSISTANT_API_KEY",
    "FNSCOPE_LLM_API_KEY",
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "ANTHROPIC_API_KEY",
];

/// Where the effective settings came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AiSource {
    /// The browser-saved file.
    Saved,
    /// Environment variables only.
    Environment,
    /// Built-in defaults with no provider configured.
    Defaults,
}

/// One reusable OpenAI-compatible provider profile persisted in `ai.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProfile {
    /// Stable profile identifier (`prof_<slug>` or suffixed for uniqueness).
    pub id: String,
    /// Human-readable label shown in the settings rail and composer switcher.
    pub name: String,
    /// OpenAI-compatible base URL, without `/chat/completions`.
    #[serde(default)]
    pub base_url: String,
    /// Bearer token for this profile; never returned to the browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Default or last-selected model id for this profile.
    #[serde(default)]
    pub model: String,
    /// Optional reasoning/thinking variant for this profile.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thinking: String,
    /// Saved or discovered model ids associated with this profile.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// Optional provider-declared context window in tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<i64>,
}

impl ProviderProfile {
    /// Browser-safe view; exposes only key presence and a masked tail hint.
    pub fn view(&self, active_id: &str) -> ProviderProfileView {
        let api_key_set = self
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty());
        ProviderProfileView {
            id: self.id.clone(),
            name: self.name.clone(),
            base_url: self.base_url.clone(),
            api_key_set,
            api_key_hint: self.api_key.as_deref().map(key_hint),
            loopback: is_loopback(&self.base_url),
            model: self.model.clone(),
            thinking: self.thinking.clone(),
            models: self.models.clone(),
            context_window: self.context_window,
            active: !active_id.is_empty() && active_id == self.id,
        }
    }
}

/// Masked representation of a saved provider profile returned to the browser.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProfileView {
    /// Stable profile identifier.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// OpenAI-compatible base URL.
    pub base_url: String,
    /// Whether an API key is stored for this profile.
    pub api_key_set: bool,
    /// Short masked hint such as `…1234`.
    pub api_key_hint: Option<String>,
    /// True when the base URL points to a loopback host (key optional).
    pub loopback: bool,
    /// Default or last-selected model id.
    pub model: String,
    /// Optional thinking variant.
    pub thinking: String,
    /// Saved or fetched model ids for this profile.
    pub models: Vec<String>,
    /// Optional provider-declared context window in tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<i64>,
    /// True when this profile is currently active.
    pub active: bool,
}

/// Create/update payload for one provider profile.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProfileUpdate {
    /// Human-readable profile name.
    pub name: String,
    /// OpenAI-compatible base URL.
    pub base_url: String,
    /// Optional new API key; blank preserves the stored key on update.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Explicitly remove the saved key for this profile.
    #[serde(default)]
    pub clear_api_key: bool,
    /// Default or selected model id (may be empty before fetching models).
    #[serde(default)]
    pub model: String,
    /// Optional thinking variant.
    #[serde(default)]
    pub thinking: Option<String>,
    /// Saved/discovered model ids; omitted preserves the existing list.
    #[serde(default)]
    pub models: Option<Vec<String>>,
    /// Optional context window; omitted preserves, `0` clears, positive sets.
    #[serde(default)]
    pub context_window: Option<i64>,
    /// When true, immediately activate this profile after saving.
    #[serde(default)]
    pub activate: bool,
}

/// Optional overrides when activating a saved provider profile.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivateProfileRequest {
    /// Optional model id to select while activating this profile.
    #[serde(default)]
    pub model: Option<String>,
    /// Optional thinking variant to apply while activating this profile.
    #[serde(default)]
    pub thinking: Option<String>,
}

/// Settings serialized to `ai.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAiSettings {
    /// OpenAI-compatible base URL, without `/chat/completions`.
    #[serde(default)]
    pub base_url: String,
    /// Model name sent with each request.
    #[serde(default)]
    pub model: String,
    /// Optional reasoning/thinking variant advertised by the provider/engine.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thinking: String,
    /// Model source: empty/provider for the configured endpoint, `opencode` for native models.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model_source: String,
    /// Bearer token; absent for a keyless loopback endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Whether CLI scans should enrich automatically when `--enrich` is absent.
    #[serde(default)]
    pub enrich_scans: bool,
    /// Prompt budget persisted for the active session.
    #[serde(default = "default_token_ceiling")]
    pub token_ceiling: i64,
    /// Culture compaction strategy persisted for the active session.
    #[serde(default = "default_compaction_mode")]
    pub compaction_mode: String,
    /// Whether automatic conversation compaction runs near the context limit.
    #[serde(default = "default_auto_compaction")]
    pub auto_compaction: bool,
    /// Buffer spec kept free before automatic compaction (`"15%"` or tokens).
    #[serde(default = "default_compaction_buffer")]
    pub compaction_buffer: String,
    /// Recent conversation tokens kept verbatim beside a checkpoint.
    #[serde(default = "default_compaction_keep_tokens")]
    pub compaction_keep_tokens: i64,
    /// Assistant runtime preference: `auto`, `opencode` or `builtin`.
    #[serde(default = "default_agent_runtime")]
    pub agent_runtime: String,
    /// Tool interface: `mcp` (default), `cli`, `both` or `code`.
    #[serde(default = "default_tool_mode")]
    pub tool_mode: String,
    /// Saved provider profiles reusable across models and sessions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<ProviderProfile>,
    /// Id of the currently active provider profile, when one is selected.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub active_profile_id: String,
}

impl Default for SavedAiSettings {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            model: String::new(),
            thinking: String::new(),
            model_source: String::new(),
            api_key: None,
            enrich_scans: false,
            token_ceiling: DEFAULT_TOKEN_CEILING,
            compaction_mode: DEFAULT_COMPACTION_MODE.to_owned(),
            auto_compaction: DEFAULT_AUTO_COMPACTION,
            compaction_buffer: DEFAULT_COMPACTION_BUFFER.to_owned(),
            compaction_keep_tokens: DEFAULT_COMPACTION_KEEP_TOKENS,
            agent_runtime: DEFAULT_AGENT_RUNTIME.to_owned(),
            tool_mode: DEFAULT_TOOL_MODE.to_owned(),
            profiles: Vec::new(),
            active_profile_id: String::new(),
        }
    }
}

/// Effective provider settings after applying saved/environment/default precedence.
#[derive(Clone, Debug, PartialEq)]
pub struct AiSettings {
    /// OpenAI-compatible base URL.
    pub base_url: String,
    /// Model name.
    pub model: String,
    /// Optional reasoning/thinking variant; empty means provider default.
    pub thinking: String,
    /// Model source: empty/provider for the configured endpoint, `opencode` for native models.
    pub model_source: String,
    /// Bearer token, when one is configured.
    pub api_key: Option<String>,
    /// Whether future CLI scans enrich automatically.
    pub enrich_scans: bool,
    /// Prompt budget in tokens.
    pub token_ceiling: i64,
    /// `deterministic` or `llm`.
    pub compaction_mode: String,
    /// Whether automatic conversation compaction runs near the context limit.
    pub auto_compaction: bool,
    /// Buffer spec kept free before automatic compaction.
    pub compaction_buffer: String,
    /// Recent conversation tokens kept verbatim beside a checkpoint.
    pub compaction_keep_tokens: i64,
    /// Saved runtime preference: `auto`, `opencode` or `builtin`.
    pub agent_runtime: String,
    /// Effective tool interface: `mcp`, `cli`, `both` or `code`.
    pub tool_mode: String,
    /// Saved provider profiles loaded from `ai.json`.
    pub profiles: Vec<ProviderProfileView>,
    /// Currently active provider profile id, empty when none is selected.
    pub active_profile_id: String,
    /// Which layer supplied the values.
    pub source: AiSource,
}

impl AiSettings {
    /// Reports whether the assistant/enricher can make a request.
    pub fn configured(&self) -> bool {
        self.api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
            || is_loopback(&self.base_url)
    }

    /// Key to send, using `local` for a keyless loopback endpoint.
    pub fn request_key(&self) -> Option<String> {
        self.api_key
            .clone()
            .filter(|key| !key.trim().is_empty())
            .or_else(|| self.configured().then(|| "local".to_owned()))
    }

    /// Browser-safe view; never includes the key itself.
    pub fn view(&self, error: Option<String>) -> AiSettingsView {
        AiSettingsView {
            configured: self.configured(),
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            thinking: self.thinking.clone(),
            model_source: self.model_source.clone(),
            vision: is_vision_model(&self.model),
            api_key_set: self
                .api_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty()),
            api_key_hint: self.api_key.as_deref().map(key_hint),
            enrich_scans: self.enrich_scans,
            token_ceiling: self.token_ceiling,
            compaction_mode: self.compaction_mode.clone(),
            auto_compaction: self.auto_compaction,
            compaction_buffer: self.compaction_buffer.clone(),
            compaction_keep_tokens: self.compaction_keep_tokens,
            context_window: self
                .profiles
                .iter()
                .find(|profile| {
                    !self.active_profile_id.is_empty() && profile.id == self.active_profile_id
                })
                .and_then(|profile| profile.context_window),
            agent_runtime: self.agent_runtime.clone(),
            agent_runtime_preference: self.agent_runtime.clone(),
            tool_mode: self.tool_mode.clone(),
            tool_mode_env_override: false,
            opencode_model_env_override: None,
            cli_available: false,
            cli_binary: String::new(),
            cli_reason: None,
            opencode_available: false,
            opencode_binary: String::new(),
            opencode_reason: None,
            profiles: self.profiles.clone(),
            active_profile_id: self.active_profile_id.clone(),
            source: self.source,
            error,
        }
    }
}

/// Response shape for the browser setup panel.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettingsView {
    /// Whether a request can be made.
    pub configured: bool,
    /// Effective base URL.
    pub base_url: String,
    /// Effective model.
    pub model: String,
    /// Effective thinking variant; empty means provider default.
    pub thinking: String,
    /// Model source: empty/provider or `opencode`.
    pub model_source: String,
    /// Whether the model accepts image content parts.
    pub vision: bool,
    /// Whether a key is stored or inherited.
    pub api_key_set: bool,
    /// Masked key hint such as `…1234`.
    pub api_key_hint: Option<String>,
    /// Whether future scans enrich automatically.
    pub enrich_scans: bool,
    /// Prompt budget in tokens.
    pub token_ceiling: i64,
    /// `deterministic` or `llm`.
    pub compaction_mode: String,
    /// Whether automatic conversation compaction is enabled.
    pub auto_compaction: bool,
    /// Buffer spec kept free before automatic compaction.
    pub compaction_buffer: String,
    /// Recent conversation tokens kept verbatim beside a checkpoint.
    pub compaction_keep_tokens: i64,
    /// Resolved model context window in tokens, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<i64>,
    /// Effective runtime: `opencode` or `builtin`.
    pub agent_runtime: String,
    /// Saved preference: `auto`, `opencode` or `builtin`.
    pub agent_runtime_preference: String,
    /// Effective tool interface: `mcp`, `cli`, `both` or `code`.
    pub tool_mode: String,
    /// True when FNSCOPE_OPENCODE_TOOL_MODE overrides the saved mode.
    pub tool_mode_env_override: bool,
    /// `provider/model` forced by FNSCOPE_OPENCODE_MODEL, when set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_model_env_override: Option<String>,
    /// True when the fnscope CLI used by CLI mode was resolved.
    pub cli_available: bool,
    /// Display path of the resolved fnscope CLI.
    pub cli_binary: String,
    /// Why the fnscope CLI is unavailable, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_reason: Option<String>,
    /// True when an OpenCode binary was discovered.
    pub opencode_available: bool,
    /// Display path of the discovered OpenCode binary.
    pub opencode_binary: String,
    /// Why OpenCode is unavailable, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opencode_reason: Option<String>,
    /// Saved provider profiles (keys masked).
    pub profiles: Vec<ProviderProfileView>,
    /// Active provider profile id, empty when none is selected.
    pub active_profile_id: String,
    /// Saved, environment or defaults.
    pub source: AiSource,
    /// A malformed config file, when one could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Browser update payload. A blank key preserves an existing saved key.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSettingsUpdate {
    /// Provider base URL.
    pub base_url: String,
    /// Model name.
    pub model: String,
    /// New thinking variant; omitted preserves the saved choice.
    #[serde(default)]
    pub thinking: Option<String>,
    /// New model source (`provider` or `opencode`); omitted preserves the saved choice.
    #[serde(default)]
    pub model_source: Option<String>,
    /// New key; blank preserves the saved one.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Explicitly remove the saved key.
    #[serde(default)]
    pub clear_api_key: bool,
    /// Persist automatic enrichment for future CLI scans.
    #[serde(default)]
    pub enrich_scans: bool,
    /// New prompt budget; an older client omits it and preserves the saved value.
    #[serde(default)]
    pub token_ceiling: Option<i64>,
    /// New culture compaction mode; omitted preserves the saved value.
    #[serde(default)]
    pub compaction_mode: Option<String>,
    /// New automatic conversation compaction flag; omitted preserves saved.
    #[serde(default)]
    pub auto_compaction: Option<bool>,
    /// New compaction buffer spec; omitted preserves the saved value.
    #[serde(default)]
    pub compaction_buffer: Option<String>,
    /// New recent-tokens keep budget; omitted preserves the saved value.
    #[serde(default)]
    pub compaction_keep_tokens: Option<i64>,
    /// New assistant runtime preference; omitted preserves the saved value.
    #[serde(default)]
    pub agent_runtime: Option<String>,
    /// New tool interface (`mcp`, `cli`, `both` or `code`); omitted preserves the saved value.
    #[serde(default)]
    pub tool_mode: Option<String>,
}

/// Path of the local AI config; sits beside the selected SQLite database.
pub fn config_path(db: Option<&Path>) -> PathBuf {
    if let Some(path) = env::var_os(CONFIG_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    let db = db
        .map(Path::to_path_buf)
        .unwrap_or_else(fnscope_store::default_path);
    db.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.join(CONFIG_FILE))
        .unwrap_or_else(|| PathBuf::from(CONFIG_FILE))
}

/// Reads saved settings, treating a missing file as "not configured here".
pub fn load_saved(path: &Path) -> Result<Option<SavedAiSettings>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let raw =
        fs::read_to_string(path).map_err(|error| format!("could not read AI settings: {error}"))?;
    let mut settings: SavedAiSettings =
        serde_json::from_str(&raw).map_err(|_| "AI settings file is not valid JSON".to_owned())?;
    settings.base_url = settings.base_url.trim().to_owned();
    settings.model = settings.model.trim().to_owned();
    settings.thinking = crate::agent::curated::normalize_thinking(&settings.thinking);
    settings.model_source = normalize_model_source(&settings.model_source);
    settings.api_key = settings
        .api_key
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty());
    settings.compaction_mode = normalize_compaction_mode(&settings.compaction_mode);
    settings.token_ceiling = normalize_token_ceiling(settings.token_ceiling);
    settings.compaction_buffer =
        crate::assistant_compaction::normalize_compaction_buffer(&settings.compaction_buffer);
    settings.compaction_keep_tokens = crate::assistant_compaction::normalize_compaction_keep_tokens(
        settings.compaction_keep_tokens,
    );
    settings.agent_runtime = normalize_agent_runtime(&settings.agent_runtime);
    settings.tool_mode = normalize_tool_mode(&settings.tool_mode);
    settings.active_profile_id = settings.active_profile_id.trim().to_owned();
    for profile in &mut settings.profiles {
        profile.id = profile.id.trim().to_owned();
        profile.name = profile.name.trim().to_owned();
        profile.base_url = profile.base_url.trim().to_owned();
        profile.model = profile.model.trim().to_owned();
        profile.thinking = crate::agent::curated::normalize_thinking(&profile.thinking);
        profile.api_key = profile
            .api_key
            .take()
            .map(|key| key.trim().to_owned())
            .filter(|key| !key.is_empty());
        profile.models = normalize_profile_models(profile.models.drain(..));
        profile.context_window = profile.context_window.filter(|window| *window > 0);
    }
    Ok(Some(settings))
}

/// Dedupes and trims saved model ids while keeping the caller's order.
pub fn normalize_profile_models(models: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in models {
        let model = raw.trim();
        if !model.is_empty() && !out.iter().any(|existing: &String| existing == model) {
            out.push(model.to_owned());
        }
    }
    out.truncate(200);
    out
}

/// Treats an unknown tool mode as MCP so old or hand-edited files load unchanged.
pub fn normalize_tool_mode(value: &str) -> String {
    let mode = value.trim().to_ascii_lowercase();
    if TOOL_MODES.contains(&mode.as_str()) {
        mode
    } else {
        DEFAULT_TOOL_MODE.to_owned()
    }
}

/// Normalizes a runtime preference; safe external engine ids pass through.
pub fn normalize_agent_runtime(value: &str) -> String {
    crate::agent::engine::normalize_preference(value)
}

/// Normalizes a saved model source; unknown values fall back to the provider endpoint.
pub fn normalize_model_source(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "opencode" => "opencode".to_owned(),
        "provider" => "provider".to_owned(),
        _ => String::new(),
    }
}

/// Treats an unknown budget as the documented default so old or hand-edited files load.
pub fn normalize_token_ceiling(token_ceiling: i64) -> i64 {
    if TOKEN_CEILINGS.contains(&token_ceiling) {
        token_ceiling
    } else {
        DEFAULT_TOKEN_CEILING
    }
}

/// Treats an unknown mode as deterministic, matching the old file default.
pub fn normalize_compaction_mode(compaction_mode: &str) -> String {
    let mode = compaction_mode.trim();
    if COMPACTION_MODES.contains(&mode) {
        mode.to_owned()
    } else {
        DEFAULT_COMPACTION_MODE.to_owned()
    }
}

/// Resolves saved settings first, then environment variables, then defaults.
pub fn effective(path: &Path) -> Result<AiSettings, String> {
    if let Some(saved) = load_saved(path)? {
        let active_profile_id = if saved
            .profiles
            .iter()
            .any(|profile| profile.id == saved.active_profile_id)
        {
            saved.active_profile_id.clone()
        } else {
            String::new()
        };
        let profiles = saved
            .profiles
            .iter()
            .map(|profile| profile.view(&active_profile_id))
            .collect();
        return Ok(AiSettings {
            base_url: if saved.base_url.is_empty() {
                DEFAULT_BASE_URL.to_owned()
            } else {
                saved.base_url
            },
            model: if saved.model.is_empty() {
                DEFAULT_MODEL.to_owned()
            } else {
                saved.model
            },
            thinking: saved.thinking,
            model_source: saved.model_source,
            api_key: saved.api_key,
            enrich_scans: saved.enrich_scans,
            token_ceiling: saved.token_ceiling,
            compaction_mode: saved.compaction_mode,
            auto_compaction: saved.auto_compaction,
            compaction_buffer: saved.compaction_buffer,
            compaction_keep_tokens: saved.compaction_keep_tokens,
            agent_runtime: saved.agent_runtime,
            tool_mode: saved.tool_mode,
            profiles,
            active_profile_id,
            source: AiSource::Saved,
        });
    }

    let env_base = env::var("FNSCOPE_LLM_BASE_URL")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let env_model = env::var("FNSCOPE_LLM_MODEL")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let env_key = API_KEY_VARS.iter().find_map(|name| {
        env::var(name)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    });
    let source = if env_base.is_some() || env_model.is_some() || env_key.is_some() {
        AiSource::Environment
    } else {
        AiSource::Defaults
    };
    Ok(AiSettings {
        base_url: env_base.unwrap_or_else(|| DEFAULT_BASE_URL.to_owned()),
        model: env_model.unwrap_or_else(|| DEFAULT_MODEL.to_owned()),
        thinking: String::new(),
        model_source: String::new(),
        api_key: env_key,
        enrich_scans: false,
        token_ceiling: DEFAULT_TOKEN_CEILING,
        compaction_mode: DEFAULT_COMPACTION_MODE.to_owned(),
        auto_compaction: DEFAULT_AUTO_COMPACTION,
        compaction_buffer: DEFAULT_COMPACTION_BUFFER.to_owned(),
        compaction_keep_tokens: DEFAULT_COMPACTION_KEEP_TOKENS,
        agent_runtime: DEFAULT_AGENT_RUNTIME.to_owned(),
        tool_mode: DEFAULT_TOOL_MODE.to_owned(),
        profiles: Vec::new(),
        active_profile_id: String::new(),
        source,
    })
}

/// Returns safe defaults when a config file could not be loaded at startup.
pub fn defaults() -> AiSettings {
    AiSettings {
        base_url: DEFAULT_BASE_URL.to_owned(),
        model: DEFAULT_MODEL.to_owned(),
        thinking: String::new(),
        model_source: String::new(),
        api_key: None,
        enrich_scans: false,
        token_ceiling: DEFAULT_TOKEN_CEILING,
        compaction_mode: DEFAULT_COMPACTION_MODE.to_owned(),
        auto_compaction: DEFAULT_AUTO_COMPACTION,
        compaction_buffer: DEFAULT_COMPACTION_BUFFER.to_owned(),
        compaction_keep_tokens: DEFAULT_COMPACTION_KEEP_TOKENS,
        agent_runtime: DEFAULT_AGENT_RUNTIME.to_owned(),
        tool_mode: DEFAULT_TOOL_MODE.to_owned(),
        profiles: Vec::new(),
        active_profile_id: String::new(),
        source: AiSource::Defaults,
    }
}

/// Validates browser input before it reaches the filesystem.
pub fn validate_update(update: &AiSettingsUpdate) -> Result<(), String> {
    let base_url = update.base_url.trim();
    if base_url.is_empty() {
        return Err("base URL is required".to_owned());
    }
    let rest = base_url
        .strip_prefix("http://")
        .or_else(|| base_url.strip_prefix("https://"));
    if rest.is_none() {
        return Err("base URL must start with http:// or https://".to_owned());
    }
    if rest.is_some_and(|rest| {
        rest.contains(char::is_whitespace) || host_of(base_url).is_none_or(str::is_empty)
    }) {
        return Err("base URL must name a host".to_owned());
    }
    if update.model.trim().is_empty() {
        return Err("model is required".to_owned());
    }
    if let Some(thinking) = update.thinking.as_deref() {
        let trimmed = thinking.trim();
        if !trimmed.is_empty() && crate::agent::curated::normalize_thinking(trimmed).is_empty() {
            return Err(
                "thinking must be empty or a short token such as low, medium or high".to_owned(),
            );
        }
    }
    if let Some(model_source) = update.model_source.as_deref() {
        if !MODEL_SOURCES.contains(&model_source.trim().to_ascii_lowercase().as_str()) {
            return Err("model source must be provider or opencode".to_owned());
        }
    }
    if let Some(tool_mode) = update.tool_mode.as_deref() {
        if !TOOL_MODES.contains(&tool_mode.trim().to_ascii_lowercase().as_str()) {
            return Err("tool mode must be mcp, cli, both or code".to_owned());
        }
    }
    if let Some(token_ceiling) = update.token_ceiling {
        if !TOKEN_CEILINGS.contains(&token_ceiling) {
            return Err("token ceiling must be 16000, 50000 or 200000".to_owned());
        }
    }
    if let Some(compaction_mode) = update.compaction_mode.as_deref() {
        if !COMPACTION_MODES.contains(&compaction_mode.trim()) {
            return Err("compaction mode must be deterministic or llm".to_owned());
        }
    }
    if let Some(buffer) = update.compaction_buffer.as_deref() {
        crate::assistant_compaction::validate_compaction_buffer(buffer)?;
    }
    if let Some(keep_tokens) = update.compaction_keep_tokens {
        if keep_tokens < 0 {
            return Err("compaction keep tokens must be 0 or more".to_owned());
        }
    }
    if let Some(agent_runtime) = update.agent_runtime.as_deref() {
        let lowered = agent_runtime.trim().to_ascii_lowercase();
        let alias = matches!(
            lowered.as_str(),
            "" | "auto" | "opencode" | "sidecar" | "builtin" | "rust" | "legacy" | "off"
        );
        if !alias && !crate::agent::engine::valid_engine_id(&lowered) {
            return Err(
                "agent runtime must be auto, opencode, builtin or a valid engine id".to_owned(),
            );
        }
    }
    Ok(())
}

/// Writes validated settings and returns the new effective values.
pub fn save(path: &Path, update: AiSettingsUpdate) -> Result<AiSettings, String> {
    validate_update(&update)?;
    let existing = load_saved(path)?;
    let saved_token_ceiling = existing
        .as_ref()
        .map(|settings| settings.token_ceiling)
        .unwrap_or(DEFAULT_TOKEN_CEILING);
    let saved_compaction_mode = existing
        .as_ref()
        .map(|settings| settings.compaction_mode.clone())
        .unwrap_or_else(|| DEFAULT_COMPACTION_MODE.to_owned());
    let saved_auto_compaction = existing
        .as_ref()
        .map(|settings| settings.auto_compaction)
        .unwrap_or(DEFAULT_AUTO_COMPACTION);
    let saved_compaction_buffer = existing
        .as_ref()
        .map(|settings| settings.compaction_buffer.clone())
        .unwrap_or_else(|| DEFAULT_COMPACTION_BUFFER.to_owned());
    let saved_compaction_keep_tokens = existing
        .as_ref()
        .map(|settings| settings.compaction_keep_tokens)
        .unwrap_or(DEFAULT_COMPACTION_KEEP_TOKENS);
    let saved_agent_runtime = existing
        .as_ref()
        .map(|settings| settings.agent_runtime.clone())
        .unwrap_or_else(|| DEFAULT_AGENT_RUNTIME.to_owned());
    let saved_tool_mode = existing
        .as_ref()
        .map(|settings| settings.tool_mode.clone())
        .unwrap_or_else(|| DEFAULT_TOOL_MODE.to_owned());
    let saved_thinking = existing
        .as_ref()
        .map(|settings| settings.thinking.clone())
        .unwrap_or_default();
    let saved_model_source = existing
        .as_ref()
        .map(|settings| settings.model_source.clone())
        .unwrap_or_default();
    let api_key = if update.clear_api_key {
        None
    } else {
        update
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                existing
                    .as_ref()
                    .and_then(|settings| settings.api_key.clone())
            })
    };
    let mut profiles = existing
        .as_ref()
        .map(|settings| settings.profiles.clone())
        .unwrap_or_default();
    let active_profile_id = existing
        .as_ref()
        .map(|settings| settings.active_profile_id.clone())
        .unwrap_or_default();
    let next_base_url = update.base_url.trim().to_owned();
    let next_model = update.model.trim().to_owned();
    let next_thinking = update
        .thinking
        .as_deref()
        .map(crate::agent::curated::normalize_thinking)
        .unwrap_or(saved_thinking);
    let next_model_source = update
        .model_source
        .as_deref()
        .map(normalize_model_source)
        .unwrap_or(saved_model_source);
    // Keep the active profile's selected model in step when the composer or
    // settings form saves a change against the same endpoint.
    if !active_profile_id.is_empty() && next_model_source != "opencode" {
        if let Some(profile) = profiles
            .iter_mut()
            .find(|profile| profile.id == active_profile_id)
        {
            if profile.base_url.trim_end_matches('/') == next_base_url.trim_end_matches('/') {
                profile.model = next_model.clone();
                profile.thinking = next_thinking.clone();
                if update.clear_api_key {
                    profile.api_key = None;
                } else if let Some(key) = update
                    .api_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|key| !key.is_empty())
                {
                    profile.api_key = Some(key.to_owned());
                }
            }
        }
    }
    let saved = SavedAiSettings {
        base_url: next_base_url,
        model: next_model,
        thinking: next_thinking,
        model_source: next_model_source,
        api_key,
        enrich_scans: update.enrich_scans,
        token_ceiling: update.token_ceiling.unwrap_or(saved_token_ceiling),
        compaction_mode: update
            .compaction_mode
            .as_deref()
            .map(str::trim)
            .map(str::to_owned)
            .unwrap_or(saved_compaction_mode),
        auto_compaction: update.auto_compaction.unwrap_or(saved_auto_compaction),
        compaction_buffer: update
            .compaction_buffer
            .as_deref()
            .map(crate::assistant_compaction::normalize_compaction_buffer)
            .unwrap_or(saved_compaction_buffer),
        compaction_keep_tokens: update
            .compaction_keep_tokens
            .unwrap_or(saved_compaction_keep_tokens),
        agent_runtime: update
            .agent_runtime
            .as_deref()
            .map(normalize_agent_runtime)
            .unwrap_or(saved_agent_runtime),
        tool_mode: update
            .tool_mode
            .as_deref()
            .map(normalize_tool_mode)
            .unwrap_or(saved_tool_mode),
        profiles,
        active_profile_id,
    };
    write_saved(path, &saved)?;
    effective(path)
}

/// Validates a provider profile payload before writing it to `ai.json`.
pub fn validate_profile_update(update: &ProviderProfileUpdate) -> Result<(), String> {
    if update.name.trim().is_empty() {
        return Err("profile name is required".to_owned());
    }
    let base_url = update.base_url.trim();
    if base_url.is_empty() {
        return Err("base URL is required".to_owned());
    }
    let rest = base_url
        .strip_prefix("http://")
        .or_else(|| base_url.strip_prefix("https://"));
    if rest.is_none() {
        return Err("base URL must start with http:// or https://".to_owned());
    }
    if rest.is_some_and(|rest| {
        rest.contains(char::is_whitespace) || host_of(base_url).is_none_or(str::is_empty)
    }) {
        return Err("base URL must name a host".to_owned());
    }
    if let Some(thinking) = update.thinking.as_deref() {
        let trimmed = thinking.trim();
        if !trimmed.is_empty() && crate::agent::curated::normalize_thinking(trimmed).is_empty() {
            return Err(
                "thinking must be empty or a short token such as low, medium or high".to_owned(),
            );
        }
    }
    if let Some(context_window) = update.context_window {
        if context_window < 0 {
            return Err("context window must be 0 (clear) or a positive token count".to_owned());
        }
    }
    Ok(())
}

/// Builds a unique slugged id (`prof_<slug>`) for a newly created profile.
fn make_profile_id(name: &str, existing: &[ProviderProfile]) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    let base = if slug.is_empty() {
        "prof_provider".to_owned()
    } else {
        format!("prof_{}", &slug[..slug.len().min(32)])
    };
    if !existing.iter().any(|profile| profile.id == base) {
        return base;
    }
    let mut counter = 2usize;
    loop {
        let candidate = format!("{base}-{counter}");
        if !existing.iter().any(|profile| profile.id == candidate) {
            return candidate;
        }
        counter += 1;
    }
}

/// Serializes and atomically persists `SavedAiSettings`.
fn write_saved(path: &Path, saved: &SavedAiSettings) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(saved)
        .map_err(|error| format!("could not encode AI settings: {error}"))?;
    write_private(path, &bytes)
}

/// Creates or updates one saved provider profile and optionally activates it.
pub fn upsert_profile(
    path: &Path,
    id: Option<&str>,
    update: ProviderProfileUpdate,
) -> Result<(ProviderProfileView, bool), String> {
    validate_profile_update(&update)?;
    let mut saved = load_saved(path)?.unwrap_or_default();
    let requested_key = update
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned);
    let mut should_reload = false;
    let profile_id = if let Some(target_id) = id.map(str::trim).filter(|id| !id.is_empty()) {
        let Some(profile) = saved
            .profiles
            .iter_mut()
            .find(|entry| entry.id == target_id)
        else {
            return Err(format!("unknown provider profile: {target_id}"));
        };
        profile.name = update.name.trim().to_owned();
        profile.base_url = update.base_url.trim().to_owned();
        profile.model = update.model.trim().to_owned();
        if let Some(thinking) = update.thinking.as_deref() {
            profile.thinking = crate::agent::curated::normalize_thinking(thinking);
        }
        if update.clear_api_key {
            profile.api_key = None;
        } else if requested_key.is_some() {
            profile.api_key = requested_key;
        }
        if let Some(models) = update.models {
            profile.models = normalize_profile_models(models);
        }
        if let Some(context_window) = update.context_window {
            profile.context_window = (context_window > 0).then_some(context_window);
        }
        target_id.to_owned()
    } else {
        let new_id = make_profile_id(&update.name, &saved.profiles);
        let models = update
            .models
            .map(normalize_profile_models)
            .unwrap_or_default();
        saved.profiles.push(ProviderProfile {
            id: new_id.clone(),
            name: update.name.trim().to_owned(),
            base_url: update.base_url.trim().to_owned(),
            api_key: if update.clear_api_key {
                None
            } else {
                requested_key
            },
            model: update.model.trim().to_owned(),
            thinking: update
                .thinking
                .as_deref()
                .map(crate::agent::curated::normalize_thinking)
                .unwrap_or_default(),
            models,
            context_window: update.context_window.filter(|window| *window > 0),
        });
        new_id
    };

    if update.activate || saved.active_profile_id == profile_id {
        if let Some(profile) = saved.profiles.iter().find(|entry| entry.id == profile_id) {
            saved.active_profile_id = profile.id.clone();
            saved.base_url = profile.base_url.clone();
            saved.api_key = profile.api_key.clone();
            if !profile.model.is_empty() {
                saved.model = profile.model.clone();
            }
            saved.thinking = profile.thinking.clone();
            saved.model_source = "provider".to_owned();
            should_reload = true;
        }
    }
    write_saved(path, &saved)?;
    let view = saved
        .profiles
        .iter()
        .find(|entry| entry.id == profile_id)
        .map(|entry| entry.view(&saved.active_profile_id))
        .ok_or_else(|| "saved provider profile missing".to_owned())?;
    Ok((view, should_reload))
}

/// Deletes a saved provider profile without erasing the active fallback config.
pub fn delete_profile(path: &Path, id: &str) -> Result<AiSettings, String> {
    let target = id.trim();
    let mut saved =
        load_saved(path)?.ok_or_else(|| format!("unknown provider profile: {target}"))?;
    let before = saved.profiles.len();
    saved.profiles.retain(|profile| profile.id != target);
    if saved.profiles.len() == before {
        return Err(format!("unknown provider profile: {target}"));
    }
    if saved.active_profile_id == target {
        saved.active_profile_id.clear();
    }
    write_saved(path, &saved)?;
    effective(path)
}

/// Activates a saved provider profile, copying its endpoint, key and model live.
pub fn activate_profile(
    path: &Path,
    id: &str,
    request: ActivateProfileRequest,
) -> Result<AiSettings, String> {
    let target = id.trim();
    let mut saved =
        load_saved(path)?.ok_or_else(|| format!("unknown provider profile: {target}"))?;
    let Some(profile) = saved.profiles.iter_mut().find(|entry| entry.id == target) else {
        return Err(format!("unknown provider profile: {target}"));
    };
    if let Some(model) = request
        .model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        profile.model = model.to_owned();
    }
    if let Some(thinking) = request.thinking.as_deref() {
        let trimmed = thinking.trim();
        if !trimmed.is_empty() && crate::agent::curated::normalize_thinking(trimmed).is_empty() {
            return Err(
                "thinking must be empty or a short token such as low, medium or high".to_owned(),
            );
        }
        profile.thinking = crate::agent::curated::normalize_thinking(trimmed);
    }
    saved.active_profile_id = profile.id.clone();
    saved.base_url = profile.base_url.clone();
    saved.api_key = profile.api_key.clone();
    if !profile.model.is_empty() {
        saved.model = profile.model.clone();
    } else if saved.model.is_empty() {
        saved.model = DEFAULT_MODEL.to_owned();
    }
    saved.thinking = profile.thinking.clone();
    saved.model_source = "provider".to_owned();
    write_saved(path, &saved)?;
    effective(path)
}

/// Persists the fetched model list on a saved profile when it exists.
pub fn save_profile_models(
    path: &Path,
    id: &str,
    models: Vec<String>,
) -> Result<Option<ProviderProfileView>, String> {
    let target = id.trim();
    let Some(mut saved) = load_saved(path)? else {
        return Ok(None);
    };
    let Some(profile) = saved.profiles.iter_mut().find(|entry| entry.id == target) else {
        return Ok(None);
    };
    profile.models = normalize_profile_models(models);
    write_saved(path, &saved)?;
    Ok(saved
        .profiles
        .iter()
        .find(|entry| entry.id == target)
        .map(|entry| entry.view(&saved.active_profile_id)))
}

/// Resolves the URL and key for a model-fetch request without leaking stored keys.
pub fn resolve_profile_endpoint(
    path: &Path,
    profile_id: Option<&str>,
    base_url: Option<&str>,
    api_key: Option<&str>,
) -> Result<(String, Option<String>), String> {
    let saved = load_saved(path)?.unwrap_or_default();
    let stored = profile_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .and_then(|id| saved.profiles.iter().find(|entry| entry.id == id));
    let resolved_url = base_url
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .or_else(|| stored.map(|profile| profile.base_url.clone()))
        .ok_or_else(|| "base URL is required".to_owned())?;
    let rest = resolved_url
        .strip_prefix("http://")
        .or_else(|| resolved_url.strip_prefix("https://"));
    if rest.is_none()
        || rest.is_some_and(|rest| {
            rest.contains(char::is_whitespace) || host_of(&resolved_url).is_none_or(str::is_empty)
        })
    {
        return Err("base URL must start with http:// or https:// and name a host".to_owned());
    }
    let resolved_key = api_key
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
        .or_else(|| stored.and_then(|profile| profile.api_key.clone()));
    Ok((resolved_url, resolved_key))
}

/// Removes the browser-saved file so environment/defaults apply again.
pub fn clear(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("could not remove AI settings: {error}")),
    }
}

/// Extracts the host from an HTTP(S) base URL without trusting a substring match.
fn host_of(base_url: &str) -> Option<&str> {
    let rest = base_url
        .strip_prefix("http://")
        .or_else(|| base_url.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    Some(host)
}

/// True for a loopback host, which may use a keyless local model.
pub fn is_loopback(base_url: &str) -> bool {
    let Some(host) = host_of(base_url) else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

/// Distinguishes concurrent writes whose clocks land on the same nanosecond.
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Writes a private temp file and renames it, keeping the key off shared files.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("could not create AI settings directory: {error}"))?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_file_name(format!(".ai-{}-{nanos}-{sequence}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp)
        .map_err(|error| format!("could not create AI settings: {error}"))?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&temp);
        return Err(format!("could not write AI settings: {error}"));
    }
    drop(file);
    if fs::rename(&temp, path).is_err() {
        // Windows cannot replace an existing file through rename; remove first.
        let _ = fs::remove_file(path);
        fs::rename(&temp, path).map_err(|error| {
            let _ = fs::remove_file(&temp);
            format!("could not replace AI settings: {error}")
        })?;
    }
    Ok(())
}

/// Shows only the last four key characters.
/// Model families that accept OpenAI-style image content parts.
///
/// This is deliberately conservative: an unknown model is text-only, because
/// sending an image to a model that cannot read it fails the whole turn.
const VISION_MARKERS: &[&str] = &[
    "gpt-4o",
    "gpt-4.1",
    "gpt-4-turbo",
    "gpt-5",
    "o3",
    "o4",
    "claude-3",
    "claude-4",
    "gemini",
    "llava",
    "llama-3.2-vision",
    "qwen-vl",
    "qwen2.5-vl",
    "qwen3-vl",
    "deepseek-vl",
    "glm-4v",
    "pixtral",
    "internvl",
    "minicpm-v",
    "vision",
];

/// Reports whether the configured model name belongs to a vision-capable family.
pub fn is_vision_model(model: &str) -> bool {
    let model = model.trim().to_ascii_lowercase();
    if model.is_empty() {
        return false;
    }
    VISION_MARKERS.iter().any(|marker| model.contains(marker))
}

fn key_hint(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let start = chars.len().saturating_sub(4);
    let tail: String = chars[start..].iter().collect();
    format!("…{tail}")
}

#[cfg(test)]
#[path = "ai_settings_tests.rs"]
mod tests;
