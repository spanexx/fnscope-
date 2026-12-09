//! Optional local voice proxy for Speech Spark.
//!
//! The browser cannot call Speech Spark directly: the embedded shell's CSP is
//! `connect-src 'self'`. This module keeps every third-party call server-side and
//! returns a capability probe the UI can hide behind.

use std::{env, time::Duration};

use serde::{Deserialize, Serialize};

/// Default Speech Spark origin.
pub const DEFAULT_URL: &str = "http://127.0.0.1:3847";
/// Default installed Piper voice.
pub const DEFAULT_VOICE: &str = "en_US-lessac-medium";
/// Longest text sent to synthesis in one call.
pub const MAX_TTS_CHARS: usize = 600;
/// Largest audio window accepted for one transcription.
pub const MAX_AUDIO_BYTES: usize = 512 * 1024;
/// Most characters accepted in one synthetic session id.
const MAX_SESSION_CHARS: usize = 64;

/// Effective voice configuration, read from the environment at request time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceConfig {
    /// Speech Spark origin without a trailing slash.
    pub base_url: String,
    /// Optional bearer token for a protected local instance.
    pub token: Option<String>,
    /// Piper voice used when a request does not name one.
    pub voice_id: String,
}

/// Capability probe returned to the browser; it never carries a token.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    /// Whether the configured provider answered its health route.
    pub available: bool,
    /// Provider name shown in a tooltip.
    pub provider: String,
    /// Whether text-to-speech is reachable through this proxy.
    pub tts: bool,
    /// Whether speech-to-text is reachable through this proxy.
    pub stt: bool,
}

impl VoiceStatus {
    /// The zero state hides every voice control without an error.
    pub fn unavailable() -> Self {
        Self {
            available: false,
            provider: "speechspark".to_owned(),
            tts: false,
            stt: false,
        }
    }
}

/// Request body for one synthesis call.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTtsRequest {
    /// Text to speak.
    pub text: String,
    /// Optional Piper voice override.
    #[serde(default)]
    pub voice_id: Option<String>,
}

/// Query string for one transcription window.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSttQuery {
    /// Groups windows of one take.
    pub session_id: String,
    /// Monotonic window number.
    pub sequence: u32,
}

impl VoiceConfig {
    /// Reads the optional provider settings; absent values keep the defaults.
    pub fn from_env() -> Self {
        let base_url = env::var("FNSCOPE_SPEECHSPARK_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_URL.to_owned());
        let token = env::var("FNSCOPE_SPEECHSPARK_TOKEN")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let voice_id = env::var("FNSCOPE_SPEECHSPARK_VOICE")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_VOICE.to_owned());
        Self {
            base_url,
            token,
            voice_id,
        }
    }

    /// Health endpoint used only for the capability probe.
    pub fn health_url(&self) -> String {
        format!("{}/api/health", self.base_url)
    }

    /// Synthesis endpoint.
    pub fn tts_url(&self) -> String {
        format!("{}/api/tts/piper/synthesize", self.base_url)
    }

    /// One transcription-window endpoint; the session id is validated first.
    pub fn stt_url(&self, session_id: &str, sequence: u32) -> String {
        format!(
            "{}/api/stt/transcribe?sessionId={session_id}&sequence={sequence}",
            self.base_url
        )
    }

    fn agent(&self, seconds: u64) -> ureq::Agent {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(seconds)))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(config)
    }

    /// Probes the provider health route; any failure is simply unavailable.
    pub fn status(&self) -> VoiceStatus {
        let mut request = self.agent(2).get(&self.health_url());
        if let Some(token) = self.token.as_deref() {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        match request.call() {
            Ok(response) if response.status().is_success() => VoiceStatus {
                available: true,
                provider: "speechspark".to_owned(),
                tts: true,
                stt: true,
            },
            _ => VoiceStatus::unavailable(),
        }
    }

    /// Synthesizes up to 600 characters and returns the provider's WAV bytes.
    pub fn synthesize(&self, request: &VoiceTtsRequest) -> Result<Vec<u8>, String> {
        let text = validate_tts_text(&request.text)?;
        let voice = request
            .voice_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(&self.voice_id);
        let mut request = self
            .agent(60)
            .post(&self.tts_url())
            .header("Content-Type", "application/json");
        if let Some(token) = self.token.as_deref() {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        let response = request.send_json(serde_json::json!({ "text": text, "voiceID": voice }));
        let response = response.map_err(|error| format!("voice provider unreachable: {error}"))?;
        let status = response.status();
        let bytes = response
            .into_body()
            .read_to_vec()
            .map_err(|error| format!("could not read voice audio: {error}"))?;
        if !status.is_success() {
            return Err(format!("voice provider returned HTTP {}", status.as_u16()));
        }
        if bytes.is_empty() {
            return Err("voice provider returned no audio".to_owned());
        }
        Ok(bytes)
    }

    /// Transcribes one raw audio window and returns the provider JSON.
    pub fn transcribe(
        &self,
        query: &VoiceSttQuery,
        audio: &[u8],
        content_type: &str,
    ) -> Result<serde_json::Value, String> {
        validate_session_id(&query.session_id)?;
        if audio.is_empty() {
            return Err("audio window is empty".to_owned());
        }
        if audio.len() > MAX_AUDIO_BYTES {
            return Err(format!(
                "audio window is larger than {MAX_AUDIO_BYTES} bytes"
            ));
        }
        let mut request = self
            .agent(90)
            .post(&self.stt_url(&query.session_id, query.sequence))
            .header("Content-Type", content_type);
        if let Some(token) = self.token.as_deref() {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        let response = request.send(audio);
        let response = response.map_err(|error| format!("voice provider unreachable: {error}"))?;
        let status = response.status();
        let text = response
            .into_body()
            .read_to_string()
            .map_err(|error| format!("could not read the transcript: {error}"))?;
        if !status.is_success() {
            return Err(format!("voice provider returned HTTP {}", status.as_u16()));
        }
        serde_json::from_str(&text)
            .map_err(|_| "voice provider returned a non-JSON transcript".to_owned())
    }
}

/// Trims and caps one synthesis request.
fn validate_tts_text(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("text must not be empty".to_owned());
    }
    if text.chars().count() > MAX_TTS_CHARS {
        return Err(format!("text is longer than {MAX_TTS_CHARS} characters"));
    }
    Ok(text.to_owned())
}

/// Session ids travel in a query string, so only an unambiguous alphabet is accepted.
pub fn validate_session_id(session_id: &str) -> Result<(), String> {
    let valid = !session_id.is_empty()
        && session_id.chars().count() <= MAX_SESSION_CHARS
        && session_id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        });
    if valid {
        Ok(())
    } else {
        Err("sessionId must be 1-64 letters, digits, dashes or underscores".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn config(base: &str) -> VoiceConfig {
        VoiceConfig {
            base_url: base.trim_end_matches('/').to_owned(),
            token: None,
            voice_id: DEFAULT_VOICE.to_owned(),
        }
    }

    #[test]
    fn urls_are_composed_without_double_slashes() {
        let config = config(DEFAULT_URL);
        assert_eq!(config.health_url(), "http://127.0.0.1:3847/api/health");
        assert_eq!(
            config.tts_url(),
            "http://127.0.0.1:3847/api/tts/piper/synthesize"
        );
        assert_eq!(
            config.stt_url("s-1", 3),
            "http://127.0.0.1:3847/api/stt/transcribe?sessionId=s-1&sequence=3"
        );
    }

    #[test]
    fn tts_text_is_trimmed_and_capped() {
        assert_eq!(validate_tts_text("  hi  "), Ok("hi".to_owned()));
        assert!(validate_tts_text("   ").is_err());
        assert!(validate_tts_text(&"x".repeat(MAX_TTS_CHARS + 1)).is_err());
    }

    #[test]
    fn session_ids_are_restrained() {
        assert!(validate_session_id("spark-abc_123").is_ok());
        assert!(validate_session_id("").is_err());
        assert!(validate_session_id("a b").is_err());
        assert!(validate_session_id("a&sequence=9").is_err());
        assert!(validate_session_id(&"x".repeat(MAX_SESSION_CHARS + 1)).is_err());
    }

    #[test]
    fn audio_is_capped_before_the_provider_call() {
        let config = config(DEFAULT_URL);
        let query = VoiceSttQuery {
            session_id: "s1".to_owned(),
            sequence: 0,
        };
        assert!(config.transcribe(&query, &[], "audio/wav").is_err());
        assert!(config
            .transcribe(&query, &vec![0u8; MAX_AUDIO_BYTES + 1], "audio/wav")
            .is_err());
    }

    #[test]
    fn status_is_unavailable_when_nothing_listens() {
        let probe = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = probe.local_addr().expect("addr").port();
        drop(probe);
        let status = config(&format!("http://127.0.0.1:{port}")).status();
        assert!(!status.available);
        assert!(!status.tts);
        assert!(!status.stt);
        assert_eq!(status.provider, "speechspark");
    }

    #[test]
    fn status_does_not_carry_the_token() {
        let status = VoiceStatus::unavailable();
        let json = serde_json::to_string(&status).expect("serialize");
        assert!(!json.contains("token"));
        assert!(!json.contains("Bearer"));
    }
}
