//! Per-worker model/thinking backend retargeting for the OpenAI-compatible provider.

use std::sync::atomic::Ordering;

use super::{new_session_id, OpenAiAssistant};

impl OpenAiAssistant {
    /// Sets the saved reasoning/thinking variant sent as `reasoning_effort`.
    ///
    /// A hand-edited settings file can carry a stale or unsafe token, so it is
    /// normalized with the same rule curated model variants use; an invalid
    /// value becomes empty and is never sent to the provider.
    pub fn with_thinking(mut self, thinking: &str) -> Self {
        self.thinking = crate::agent::curated::normalize_thinking(thinking);
        self
    }

    /// Builds an isolated backend copy with optional worker model/thinking overrides.
    pub(super) fn worker_variant(&self, model: Option<&str>, thinking: Option<&str>) -> Self {
        let model = model
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.model.clone());
        let thinking = match thinking.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => crate::agent::curated::normalize_thinking(value),
            None => self.thinking.clone(),
        };
        Self {
            base_url: self.base_url.clone(),
            api_key: self.api_key.clone(),
            model,
            thinking,
            session_id: new_session_id(),
            agent: self.agent.clone(),
            usage: std::sync::Mutex::new(None),
            max_output_tokens: std::sync::atomic::AtomicU32::new(
                self.max_output_tokens.load(Ordering::Relaxed),
            ),
            use_max_completion_tokens: std::sync::atomic::AtomicBool::new(
                self.use_max_completion_tokens.load(Ordering::Relaxed),
            ),
        }
    }

    /// Applies the saved reasoning effort to one request body.
    ///
    /// Temperature is never sent: OpenCode's `temperature()` is undefined for
    /// this model and the provider's default sampling is the parity target.
    pub(super) fn apply_model_options(&self, body: &mut serde_json::Value) {
        if !self.thinking.is_empty() {
            body["reasoning_effort"] = serde_json::json!(self.thinking);
        }
    }

    /// Writes the current output ceiling into the field this provider accepts.
    pub(super) fn apply_output_limit(&self, body: &mut serde_json::Value) {
        let limit = self.max_output_tokens.load(Ordering::Relaxed);
        if self.use_max_completion_tokens.load(Ordering::Relaxed) {
            if let Some(object) = body.as_object_mut() {
                object.remove("max_tokens");
            }
            body["max_completion_tokens"] = serde_json::json!(limit);
        } else {
            body["max_tokens"] = serde_json::json!(limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_variant_retargets_model_thinking_and_isolates_usage() {
        let base = OpenAiAssistant::from_provider("http://127.0.0.1:9", "base-model", None)
            .expect("backend")
            .with_thinking("low");
        let variant = base.worker_variant(Some("worker-model"), Some("high"));
        assert_eq!(variant.model, "worker-model");
        assert_eq!(variant.thinking, "high");
        assert_ne!(variant.session_id, base.session_id);
        assert_eq!(variant.base_url, base.base_url);
        assert_eq!(variant.api_key, base.api_key);

        let inherited = base.worker_variant(None, None);
        assert_eq!(inherited.model, "base-model");
        assert_eq!(inherited.thinking, "low");
        assert_ne!(inherited.session_id, base.session_id);
        assert!(crate::assistant::AssistantBackend::worker_backend(
            &base,
            Some("review-model"),
            None
        )
        .is_some());
    }
}
