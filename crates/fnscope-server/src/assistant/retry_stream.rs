//! Observed streaming orchestration: one retry scope across stream and fallback.

use super::retry::RetryScope;
use super::{build_messages_with_images, AssistantMessage, BackendReply, OpenAiAssistant};
use fnscope_agent::{CancelToken, ProviderRetryUpdate};

impl OpenAiAssistant {
    /// Runs one legacy-prompt stream with cancellable retries and one fallback.
    pub(super) fn observed_tools_stream(
        &self,
        system: &str,
        history: &[AssistantMessage],
        prompt: &str,
        image: Option<&str>,
        tools: &[serde_json::Value],
        images: &[String],
        on_delta: &mut dyn FnMut(&str),
        cancel: &CancelToken,
        on_retry: &mut dyn FnMut(ProviderRetryUpdate),
    ) -> Result<BackendReply, String> {
        let mut scope = RetryScope::new(on_retry);
        let result = {
            // Count streamed fragments: an empty stream may fall back, not re-send.
            let deltas = std::cell::Cell::new(0usize);
            let mut counted = |text: &str| {
                if !text.is_empty() {
                    deltas.set(deltas.get() + 1);
                }
                on_delta(text);
            };
            match self.stream_with_tools(
                system,
                history,
                prompt,
                image,
                tools,
                images,
                &mut counted,
                cancel,
                &mut |update| scope.observe(update),
            ) {
                Ok(reply) => Ok(reply),
                // A gateway that rejects `stream` still answers normally; only
                // fall back when nothing was shown and the turn was not cancelled.
                Err(error)
                    if !cancel.is_cancelled()
                        && deltas.get() == 0
                        && !error.contains("empty answer") =>
                {
                    eprintln!(
                        "assistant stream failed before any output ({error}); retrying without streaming"
                    );
                    let mut all_images: Vec<&str> = image.into_iter().collect();
                    all_images.extend(images.iter().map(String::as_str));
                    let messages = build_messages_with_images(system, history, prompt, &all_images);
                    let reply =
                        self.answer_with_messages_body(messages, tools, cancel, &mut |update| {
                            scope.observe(update)
                        })?;
                    let text = reply_delta_text(&reply);
                    if !text.trim().is_empty() {
                        on_delta(text);
                    }
                    Ok(reply)
                }
                Err(error) => Err(error),
            }
        };
        scope.finish(result.is_ok());
        result
    }

    /// Runs one native-message stream with cancellable retries and one fallback.
    pub(super) fn observed_messages_stream(
        &self,
        messages: Vec<serde_json::Value>,
        tools: &[serde_json::Value],
        on_delta: &mut dyn FnMut(&str),
        cancel: &CancelToken,
        on_retry: &mut dyn FnMut(ProviderRetryUpdate),
    ) -> Result<BackendReply, String> {
        let mut scope = RetryScope::new(on_retry);
        let result = {
            let deltas = std::cell::Cell::new(0usize);
            let mut counted = |text: &str| {
                if !text.is_empty() {
                    deltas.set(deltas.get() + 1);
                }
                on_delta(text);
            };
            match self.stream_with_messages(
                messages.clone(),
                tools,
                &mut counted,
                cancel,
                &mut |update| scope.observe(update),
            ) {
                Ok(reply) => Ok(reply),
                Err(error)
                    if !cancel.is_cancelled()
                        && deltas.get() == 0
                        && !error.contains("empty answer") =>
                {
                    eprintln!(
                        "assistant stream failed before any output ({error}); retrying without streaming"
                    );
                    let reply =
                        self.answer_with_messages_body(messages, tools, cancel, &mut |update| {
                            scope.observe(update)
                        })?;
                    let text = reply_delta_text(&reply);
                    if !text.trim().is_empty() {
                        on_delta(text);
                    }
                    Ok(reply)
                }
                Err(error) => Err(error),
            }
        };
        scope.finish(result.is_ok());
        result
    }
}

/// Reasoning wins over prose when a fallback reply carries both.
fn reply_delta_text(reply: &BackendReply) -> &str {
    match reply {
        BackendReply::Text { text, reasoning } => reasoning.as_deref().unwrap_or(text),
        BackendReply::ToolCalls {
            text, reasoning, ..
        } => reasoning.as_deref().unwrap_or(text),
    }
}
