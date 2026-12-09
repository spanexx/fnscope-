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
/// File name kept beside the SQLite database.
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

/// Settings serialized to `ai.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedAiSettings {
    /// OpenAI-compatible base URL, without `/chat/completions`.
    #[serde(default)]
    pub base_url: String,
    /// Model name sent with each request.
    #[serde(default)]
    pub model: String,
    /// Bearer token; absent for a keyless loopback endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Whether CLI scans should enrich automatically when `--enrich` is absent.
    #[serde(default)]
    pub enrich_scans: bool,
}

/// Effective provider settings after applying saved/environment/default precedence.
#[derive(Clone, Debug, PartialEq)]
pub struct AiSettings {
    /// OpenAI-compatible base URL.
    pub base_url: String,
    /// Model name.
    pub model: String,
    /// Bearer token, when one is configured.
    pub api_key: Option<String>,
    /// Whether future CLI scans enrich automatically.
    pub enrich_scans: bool,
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
            vision: is_vision_model(&self.model),
            api_key_set: self
                .api_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty()),
            api_key_hint: self.api_key.as_deref().map(key_hint),
            enrich_scans: self.enrich_scans,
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
    /// Whether the model accepts image content parts.
    pub vision: bool,
    /// Whether a key is stored or inherited.
    pub api_key_set: bool,
    /// Masked key hint such as `…1234`.
    pub api_key_hint: Option<String>,
    /// Whether future scans enrich automatically.
    pub enrich_scans: bool,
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
    /// New key; blank preserves the saved one.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Explicitly remove the saved key.
    #[serde(default)]
    pub clear_api_key: bool,
    /// Persist automatic enrichment for future CLI scans.
    #[serde(default)]
    pub enrich_scans: bool,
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
    settings.api_key = settings
        .api_key
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty());
    Ok(Some(settings))
}

/// Resolves saved settings first, then environment variables, then defaults.
pub fn effective(path: &Path) -> Result<AiSettings, String> {
    if let Some(saved) = load_saved(path)? {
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
            api_key: saved.api_key,
            enrich_scans: saved.enrich_scans,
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
        api_key: env_key,
        enrich_scans: false,
        source,
    })
}

/// Returns safe defaults when a config file could not be loaded at startup.
pub fn defaults() -> AiSettings {
    AiSettings {
        base_url: DEFAULT_BASE_URL.to_owned(),
        model: DEFAULT_MODEL.to_owned(),
        api_key: None,
        enrich_scans: false,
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
    Ok(())
}

/// Writes validated settings and returns the new effective values.
pub fn save(path: &Path, update: AiSettingsUpdate) -> Result<AiSettings, String> {
    validate_update(&update)?;
    let existing = load_saved(path)?;
    let api_key = if update.clear_api_key {
        None
    } else {
        update
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_owned)
            .or_else(|| existing.and_then(|settings| settings.api_key))
    };
    let saved = SavedAiSettings {
        base_url: update.base_url.trim().to_owned(),
        model: update.model.trim().to_owned(),
        api_key,
        enrich_scans: update.enrich_scans,
    };
    let bytes = serde_json::to_vec_pretty(&saved)
        .map_err(|error| format!("could not encode AI settings: {error}"))?;
    write_private(path, &bytes)?;
    effective(path)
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
mod tests {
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
            api_key: key.map(str::to_owned),
            clear_api_key: false,
            enrich_scans: false,
        }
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
    fn loopback_is_configured_without_a_key_but_remote_is_not() {
        let local_path = temp_path();
        let local =
            save(&local_path, update("http://localhost:11434/v1", "m", None)).expect("save");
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
}
