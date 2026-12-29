//! Server adapter from the existing OpenAI-compatible backend to the pure controller.
//!
//! Providers receive the native tool list from the one registry; prose is final
//! and is never parsed for a fenced action block.

use crate::assistant::{
    AssistantBackend, AssistantMessage, BackendReply, TurnUsage, NATIVE_MESSAGES_UNSUPPORTED,
};
use fnscope_agent::tool_names::{resolve_tool_name, wire_tool_name};
use fnscope_agent::{
    AgentModel, CancelToken, ModelReply, ToolCall, ToolContent, ToolSpec, TranscriptMessage,
};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest rendered transcript kept in the model prompt; oldest text is trimmed first.
const MAX_TRANSCRIPT_CHARS: usize = 240_000;
/// Longest workspace context block kept in the model prompt (shared assembler budget).
const MAX_CONTEXT_CHARS: usize = crate::assistant_context::MAX_INLINE_CONTEXT_CHARS;
/// Explicit marker prepended when the oldest transcript characters are omitted.
const TRANSCRIPT_OMIT_MARKER: &str = "[... earlier transcript omitted ...]\n";
/// Explicit marker appended when the tail of the workspace context is omitted.
const CONTEXT_OMIT_MARKER: &str = "\n[... remainder of workspace context omitted ...]";

/// Builds the next model reply through the existing assistant backend.
pub struct FenceModel {
    backend: Arc<dyn AssistantBackend>,
    system: String,
    history: Vec<AssistantMessage>,
    context: String,
    image: Option<String>,
    last_reasoning: Option<String>,
    mode: String,
    /// Signature of the newest tool observation whose images were delivered.
    last_image_signature: Option<String>,
    /// Model and token usage accumulated across this turn's backend calls.
    usage: Arc<Mutex<TurnUsage>>,
    /// Optional per-step trace sink; `None` keeps tracing off.
    tracer: Option<Arc<crate::agent::trace::Tracer>>,
    /// Cooperative stop flag checked while a streamed model reply is pending.
    cancel: CancelToken,
}

/// One event sent from the model-stream worker to the controller thread.
enum ModelStreamEvent {
    Delta(String),
    Done(Result<BackendReply, String>),
}

impl FenceModel {
    /// Wraps one configured backend with the archived layers.
    pub fn new(
        backend: Arc<dyn AssistantBackend>,
        system: String,
        history: Vec<AssistantMessage>,
        context: String,
        image: Option<String>,
        usage: Arc<Mutex<TurnUsage>>,
    ) -> Self {
        Self {
            backend,
            system,
            history,
            context,
            image,
            last_reasoning: None,
            mode: "build".to_owned(),
            last_image_signature: None,
            usage,
            tracer: None,
            cancel: CancelToken::new(),
        }
    }

    /// Attaches a tracer so every model step records its usage and outcome.
    pub fn with_tracer(mut self, tracer: Arc<crate::agent::trace::Tracer>) -> Self {
        self.tracer = Some(tracer);
        self
    }

    /// Shares the turn's cancel token so an in-flight stream can stop promptly.
    pub fn with_cancel(mut self, cancel: CancelToken) -> Self {
        self.cancel = cancel;
        self
    }

    /// Records one model step: merges observed usage once and traces the outcome.
    ///
    /// The merge happens whether or not a tracer is attached, so tracing never
    /// changes the turn's token totals. A failed call still leaves a trace row
    /// with its error and duration even when the provider reported no usage.
    fn record_step(&self, started: Instant, outcome: &str, error: Option<&str>) {
        // A failed call can leave the previous step's usage in the backend slot;
        // only merge on success so stale counts never double-count the turn.
        let observed = if outcome == "ok" {
            self.backend.last_usage()
        } else {
            None
        };
        let duration_ms = started.elapsed().as_millis() as u64;
        let finish_reason = observed
            .as_ref()
            .and_then(|usage| usage.finish_reason.clone());
        let model = observed.as_ref().and_then(|usage| usage.model.clone());
        let tokens = observed
            .as_ref()
            .map(|usage| usage.usage.clone())
            .unwrap_or_default();
        if let Some(observed) = observed {
            let mut accumulated = self
                .usage
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            accumulated.merge(observed);
        }
        let Some(tracer) = self.tracer.as_ref() else {
            return;
        };
        let error_text = error.map(|error| error.chars().take(300).collect::<String>());
        let error_suffix = error_text
            .as_deref()
            .map(|error| format!(" error={error}"))
            .unwrap_or_default();
        let message = format!(
            "finish_reason={} completion_tokens={} reasoning_tokens={} duration_ms={duration_ms} outcome={outcome}{error_suffix}",
            finish_reason.as_deref().unwrap_or("unknown"),
            tokens.output_tokens + tokens.reasoning_tokens,
            tokens.reasoning_tokens,
        );
        tracer.record(
            "model.step",
            message,
            Some(serde_json::json!({
                "outcome": outcome,
                "model": model,
                "finishReason": finish_reason,
                "inputTokens": tokens.input_tokens,
                "outputTokens": tokens.output_tokens,
                "reasoningTokens": tokens.reasoning_tokens,
                "cachedTokens": tokens.cached_tokens,
                "totalTokens": tokens.total_tokens,
                "durationMs": duration_ms,
                "error": error_text,
            })),
        );
    }
}

impl AgentModel for FenceModel {
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        let started = Instant::now();
        let images = self.take_transcript_images(transcript);
        let tools = advertised
            .iter()
            .map(ToolSpec::to_openai)
            .collect::<Vec<_>>();
        // Native replay is opt-in; a backend without it falls back to the
        // legacy flattened prompt instead of failing the turn.
        let native = if native_messages_enabled() {
            let mut native_images = images.clone();
            if let Some(image) = self.image.as_deref() {
                native_images.insert(0, image.to_owned());
            }
            let messages =
                self.native_messages(transcript, capabilities, advertised, &native_images);
            match self
                .backend
                .answer_with_messages_with_tools(messages, &tools)
            {
                Err(error) if error == NATIVE_MESSAGES_UNSUPPORTED => None,
                result => Some(result),
            }
        } else {
            None
        };
        let result = match native {
            Some(result) => result,
            None => {
                let prompt = self.prompt(transcript, capabilities, advertised);
                self.backend.answer_with_tools_with_images(
                    &self.system,
                    &self.history,
                    &prompt,
                    self.image.as_deref(),
                    &tools,
                    &images,
                )
            }
        };
        match &result {
            Ok(_) => self.record_step(started, "ok", None),
            Err(error) => self.record_step(started, "error", Some(error)),
        }
        self.interpret(canonical_reply(result?, advertised))
    }

    fn complete_streaming(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ModelReply, String> {
        let started = Instant::now();
        let images = self.take_transcript_images(transcript);
        let tools = advertised
            .iter()
            .map(ToolSpec::to_openai)
            .collect::<Vec<_>>();
        let native_messages = if native_messages_enabled() {
            let mut native_images = images.clone();
            if let Some(image) = self.image.as_deref() {
                native_images.insert(0, image.to_owned());
            }
            Some(self.native_messages(transcript, capabilities, advertised, &native_images))
        } else {
            None
        };
        let prompt = self.prompt(transcript, capabilities, advertised);
        let backend = Arc::clone(&self.backend);
        let system = self.system.clone();
        let history = self.history.clone();
        let image = self.image.clone();
        let cancel_for_worker = self.cancel.clone();
        let (sender, receiver) = mpsc::channel::<ModelStreamEvent>();
        // The blocking provider read lives on its own thread so the controller
        // can stop at the next safe boundary while keeping streamed prose. A
        // backend that never emits a delta is still awaited to completion.
        std::thread::spawn(move || {
            let sender_for_delta = sender.clone();
            let mut forward = |text: &str| {
                let _ = sender_for_delta.send(ModelStreamEvent::Delta(text.to_owned()));
            };
            let run_legacy = |backend: &Arc<dyn AssistantBackend>,
                              forward: &mut dyn FnMut(&str)| {
                backend.answer_with_tools_streaming_with_images_cancellable(
                    &system,
                    &history,
                    &prompt,
                    image.as_deref(),
                    &tools,
                    &images,
                    forward,
                    &cancel_for_worker,
                )
            };
            let result = match native_messages {
                Some(messages) => {
                    match backend.answer_with_messages_streaming_cancellable(
                        messages,
                        &tools,
                        &mut forward,
                        &cancel_for_worker,
                    ) {
                        Err(error) if error == NATIVE_MESSAGES_UNSUPPORTED => {
                            run_legacy(&backend, &mut forward)
                        }
                        result => result,
                    }
                }
                None => run_legacy(&backend, &mut forward),
            };
            let _ = sender.send(ModelStreamEvent::Done(result));
        });
        let mut partial = String::new();
        let mut completed: Option<Result<BackendReply, String>> = None;
        loop {
            match receiver.recv_timeout(Duration::from_millis(25)) {
                Ok(ModelStreamEvent::Delta(text)) => {
                    if !text.is_empty() {
                        partial.push_str(&text);
                        on_delta(&text);
                    }
                    if self.cancel.is_cancelled() && !partial.is_empty() {
                        break;
                    }
                }
                Ok(ModelStreamEvent::Done(result)) => {
                    completed = Some(result);
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.cancel.is_cancelled() && !partial.is_empty() {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    completed = Some(Err("assistant stream task stopped unexpectedly".to_owned()));
                    break;
                }
            }
        }
        if self.cancel.is_cancelled() {
            self.record_step(started, "cancelled", None);
            return Ok(ModelReply::Final(partial));
        }
        let result = completed
            .unwrap_or_else(|| Err("assistant stream task stopped unexpectedly".to_owned()));
        match &result {
            Ok(_) => self.record_step(started, "ok", None),
            Err(error) => self.record_step(started, "error", Some(error)),
        }
        self.interpret(canonical_reply(result?, advertised))
    }

    fn set_mode(&mut self, mode: &str) {
        self.mode = crate::agent::mode::normalize_mode(mode);
    }

    fn last_reasoning(&self) -> Option<String> {
        self.last_reasoning.clone()
    }
}

impl FenceModel {
    /// Serializes the newest `ToolContent::Image` attachment as provider data URLs.
    ///
    /// Images are delivered once on the very next model step and are attached to
    /// a user message by the backend, never inside a tool-role content array.
    fn take_transcript_images(&mut self, transcript: &[TranscriptMessage]) -> Vec<String> {
        let Some(message) = transcript.iter().rev().find(|message| {
            message
                .attachments
                .iter()
                .any(|part| matches!(part, ToolContent::Image { .. }))
        }) else {
            return Vec::new();
        };
        let signature = format!("{}::{}", message.role, message.content);
        if self.last_image_signature.as_deref() == Some(signature.as_str()) {
            return Vec::new();
        }
        let images: Vec<String> = message
            .attachments
            .iter()
            .filter_map(|part| match part {
                ToolContent::Image { mime, data } => image_data_url(mime, data),
                _ => None,
            })
            .collect();
        if !images.is_empty() {
            self.last_image_signature = Some(signature);
        }
        images
    }

    /// Renders the context, rules, capability directory and fixed instructions.
    ///
    /// Kept separate so the native message path puts the same text in one
    /// system message while the legacy prompt stays byte-identical. Code Mode
    /// is the one exception to the directory: the model sees only `code.run`,
    /// so a 59-entry menu would be pure overhead.
    fn static_instructions(&self, capabilities: &[ToolSpec], advertised: &[ToolSpec]) -> String {
        let rules = if crate::agent::mode::is_plan_mode(&self.mode) {
            "Mode: plan. Read, list, search, get, listSchemas, discover, todo_write and invoke are \
             allowed. File writes, code generation, blueprint mutations and terminal run/send are \
             denied. Explain the plan instead of mutating."
        } else {
            "Mode: build. File writes, code generation and blueprint mutations are allowed. \
             Destructive terminal commands and blueprint deletes require approval."
        };
        // Code Mode keeps the context and rules but advertises one tool: the
        // SDK and the code.run description, not a schema directory, are how the
        // model discovers the rest.
        if is_code_mode(advertised) {
            return format!(
                "{}\n\n{rules}\n\nCode Mode: this turn exposes only `code.run`. Its description \
                 carries the compact signature index and points to the built-in `fnscope-code` \
                 skill for the cookbook - read it before writing. Write ONE comprehensive \
                 JavaScript script per task or phase: chain \
                 calls with `await`, keep ids in local variables, and `return` one concise JSON \
                 summary (key ids, counts, verified test result); never return raw schema dumps \
                 or full lists. Inside the script `fnscope` is bound: \
                 `fnscope.<namespace>.<tool>(args)` resolves to `data`, \
                 `fnscope.call(name, args)`, `await fnscope.describe(name)` only when a \
                 signature is unclear or validation fails, `await fnscope.list()` -> \
                 `[{{name, mutating, summary}}]`, `await fnscope.index`, `fnscope.log(value)`. \
                 Wrap risky or optional calls in `try {{ ... }} catch (err) {{ ... }}` and read \
                 `err.kind`/`err.hint`/`err.message`. The sandbox is QuickJS: no filesystem, \
                 network, process or import APIs; every effect goes through fnscope and obeys \
                 the same plan/access permission rules. If a call fails mid-script, read the \
                 call log, fix the failing call and continue the remaining steps in the next \
                 script instead of redoing completed work.",
                clip_keep_head(self.context.trim(), MAX_CONTEXT_CHARS)
            );
        }
        let directory = capabilities
            .iter()
            .map(|tool| format!("- {}: {}", tool.name, tool.description))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "{}\n\n{rules}\n\nCapability directory (call `tools.discover` with the names you need; \
             only the loaded tools are callable in this turn):\n{}\n\n\
             For multi-step requests, first call `todo_write` with a short task list, and update it \
             (in_progress then completed) as you work. When the user asks to focus on, isolate or \
             switch to a function, class, file, module or the whole project, call `workspace.setFocus` \
             with the name they said and the matching kind (`function`, `class`, `file`, `module`, \
             `project`); call `workspace.clearFocus` when they ask to leave that focus. When the \
             context lists cross-scope breadcrumbs with external or untrusted-boundary callers, \
             call `workspace.traceSymbol` and read the highest-risk caller before judging \
             loopholes, exploitability or dead code. Use `app.navigate`, `app.focus`, \
             `app.openPanel`, `app.highlight`, `app.selectNode` and `app.setInvokeMode` to move the \
             user's screen when a visual explanation is clearer; read the returned ScreenSnapshot \
             before describing what is now visible. When showing where a function is exposed, pass \
             the external caller's file and line from the breadcrumb to `app.highlight` so the \
             highlighted location is the call site. After any file mutation, a pre-seal impact \
             check runs automatically; if a `Diagnostics` event or tool observation lists external \
             caller or test errors, fix those callers before finishing, because the scope cannot \
             seal clean while they fail. For a stateful class in TypeScript or JavaScript, call \
             `workspace.invokeFn` with `className`, `receiverArgs` and a `calls` array of \
             `{{method,args}}` rows; use `live:true` when the user asks for real execution. Before starting \
             a new phase of a multi-step task, write one short progress sentence for the user (no \
             plan dump), then continue with tools. Before using \
             a tool that is not in the \
             callable list, call `tools.discover` with {{\"tools\":[\"name\"]}}. Use only the \
             native tool-calling interface; never emit a fenced action block. The final answer \
             must be only the answer; do not repeat the plan, numbered steps or internal notes in \
             it. State results only from tool observations.",
            clip_keep_head(self.context.trim(), MAX_CONTEXT_CHARS),
            directory
        )
    }

    /// Renders the bounded prompt for one step; both complete paths share it.
    ///
    /// The `Callable now` line stays last so a `tools.discover` call only changes
    /// the tail, never the cached conversation prefix. Code Mode has one stable
    /// tool, so it drops that line entirely.
    fn prompt(
        &self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
    ) -> String {
        let conversation = render_transcript(transcript);
        let instructions = self.static_instructions(capabilities, advertised);
        if is_code_mode(advertised) {
            return format!(
                "{instructions}\n\n{}",
                clip_keep_tail(&conversation, MAX_TRANSCRIPT_CHARS)
            );
        }
        let active = advertised
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{instructions}\n\n{}\n\nCallable now: {active}",
            clip_keep_tail(&conversation, MAX_TRANSCRIPT_CHARS)
        )
    }

    /// Builds the OpenAI-style message list for opt-in native replay.
    ///
    /// Each transcript message keeps its role and tool metadata so a provider
    /// can pair an assistant `tool_calls` turn with its `tool` results instead
    /// of reading one flattened user transcript.
    fn native_messages(
        &self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
        images: &[String],
    ) -> Vec<serde_json::Value> {
        let instructions = self.static_instructions(capabilities, advertised);
        let system = self.system.trim();
        let content = if system.is_empty() {
            instructions
        } else {
            format!("{system}\n\n{instructions}")
        };
        let mut messages = vec![serde_json::json!({ "role": "system", "content": content })];
        for message in &self.history {
            let role = match message.role.as_str() {
                "assistant" => "assistant",
                _ => "user",
            };
            messages.push(serde_json::json!({ "role": role, "content": message.content }));
        }
        for message in transcript {
            match message.role.as_str() {
                "assistant" => {
                    if message.tool_calls.is_empty() {
                        messages.push(serde_json::json!({
                            "role": "assistant",
                            "content": message.content,
                        }));
                    } else {
                        let calls = message
                            .tool_calls
                            .iter()
                            .map(|call| {
                                serde_json::json!({
                                    "id": call.id,
                                    "type": "function",
                                    "function": {
                                        "name": wire_tool_name(&call.name),
                                        "arguments": serde_json::to_string(&call.args)
                                            .unwrap_or_else(|_| "{}".to_owned()),
                                    },
                                })
                            })
                            .collect::<Vec<_>>();
                        // Empty prose must be null, not "", when calls are present.
                        let content = if message.content.is_empty() {
                            serde_json::Value::Null
                        } else {
                            serde_json::Value::String(message.content.clone())
                        };
                        messages.push(serde_json::json!({
                            "role": "assistant",
                            "content": content,
                            "tool_calls": calls,
                        }));
                    }
                }
                "tool" => {
                    if let Some(call_id) = &message.tool_call_id {
                        messages.push(serde_json::json!({
                            "role": "tool",
                            "tool_call_id": call_id,
                            "content": message.content,
                        }));
                    } else {
                        // Legacy messages carry no call id; keep them readable.
                        let suffix = message
                            .tool_name
                            .as_deref()
                            .map(|name| format!(" ({name})"))
                            .unwrap_or_default();
                        messages.push(serde_json::json!({
                            "role": "user",
                            "content": format!("Tool observation{suffix}: {}", message.content),
                        }));
                    }
                }
                "system" => messages.push(serde_json::json!({
                    "role": "system",
                    "content": message.content,
                })),
                _ => messages.push(serde_json::json!({
                    "role": "user",
                    "content": message.content,
                })),
            }
        }
        if !images.is_empty() {
            let mut content = vec![serde_json::json!({
                "type": "text",
                "text": "Attached image from a tool result.",
            })];
            for url in images {
                content.push(serde_json::json!({
                    "type": "image_url",
                    "image_url": { "url": url },
                }));
            }
            messages.push(serde_json::json!({ "role": "user", "content": content }));
        }
        messages
    }

    /// Turns one provider reply into the controller's final or tool-call shape.
    fn interpret(&mut self, raw: BackendReply) -> Result<ModelReply, String> {
        match raw {
            BackendReply::Text { text, reasoning } => {
                self.last_reasoning = reasoning;
                Ok(ModelReply::Final(text))
            }
            BackendReply::ToolCalls {
                text,
                reasoning,
                calls,
            } => {
                self.last_reasoning = reasoning;
                let calls = calls
                    .into_iter()
                    .map(|call| ToolCall {
                        id: call.id,
                        name: call.name,
                        args: call.arguments,
                    })
                    .collect::<Vec<_>>();
                if calls.is_empty() {
                    Ok(ModelReply::Final(text))
                } else {
                    Ok(ModelReply::ToolCalls { text, calls })
                }
            }
        }
    }
}

/// Maps provider-safe wire tool names back to canonical advertised names.
fn canonical_reply(mut reply: BackendReply, advertised: &[ToolSpec]) -> BackendReply {
    if let BackendReply::ToolCalls { calls, .. } = &mut reply {
        let known: Vec<String> = advertised.iter().map(|spec| spec.name.clone()).collect();
        for call in calls {
            if let Some(name) = resolve_tool_name(&call.name, &known) {
                call.name = name;
            }
        }
    }
    reply
}

/// True when this turn advertises the single Code Mode tool.
fn is_code_mode(advertised: &[ToolSpec]) -> bool {
    advertised.len() == 1 && advertised[0].name == "code.run"
}

fn render_transcript(transcript: &[TranscriptMessage]) -> String {
    let mut out = String::new();
    for message in transcript {
        out.push_str(&format!("{}: {}\n", message.role, message.content));
    }
    out
}

/// True when the opt-in native message replay is enabled for this call.
///
/// Read from the environment at call time, not cached, so one process can
/// exercise both paths and the default stays off.
fn native_messages_enabled() -> bool {
    std::env::var("FNSCOPE_NATIVE_MESSAGES")
        .ok()
        .is_some_and(|value| parse_native_flag(&value))
}

/// Accepts `1`, `true`, `on` and `yes` case-insensitively; everything else is off.
fn parse_native_flag(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes"
    )
}

/// Converts one `ToolContent::Image` into an OpenAI-compatible image data URL.
fn image_data_url(mime: &str, data: &str) -> Option<String> {
    let mime = mime.trim().to_ascii_lowercase();
    let data = data.trim();
    if data.is_empty() || !mime.starts_with("image/") {
        return None;
    }
    if data.starts_with("data:image/") {
        return Some(data.to_owned());
    }
    Some(format!("data:{mime};base64,{data}"))
}

/// Keeps the newest tail of the transcript on a character boundary so the
/// latest user prompt and tool observations are never dropped.
fn clip_keep_tail(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let marker_len = TRANSCRIPT_OMIT_MARKER.chars().count();
    if limit <= marker_len {
        return TRANSCRIPT_OMIT_MARKER.chars().take(limit).collect();
    }
    let keep = limit - marker_len;
    let skip = count - keep;
    let mut out = String::with_capacity(text.len().min(limit.saturating_mul(4)));
    out.push_str(TRANSCRIPT_OMIT_MARKER);
    out.extend(text.chars().skip(skip));
    out
}

/// Keeps the beginning of a huge workspace context and marks the omitted tail.
fn clip_keep_head(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let marker_len = CONTEXT_OMIT_MARKER.chars().count();
    if limit <= marker_len {
        return text.chars().take(limit).collect();
    }
    let keep = limit - marker_len;
    let mut out: String = text.chars().take(keep).collect();
    out.push_str(CONTEXT_OMIT_MARKER);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct CaptureBackend {
        images: Mutex<Vec<Vec<String>>>,
    }

    impl AssistantBackend for CaptureBackend {
        fn answer(
            &self,
            _system: &str,
            _history: &[AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            Err("unused".to_owned())
        }

        fn answer_with_tools_with_images(
            &self,
            _system: &str,
            _history: &[AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
            _tools: &[serde_json::Value],
            images: &[String],
        ) -> Result<BackendReply, String> {
            self.images.lock().expect("images").push(images.to_vec());
            Ok(BackendReply::Text {
                text: "Saw the viewport.".to_owned(),
                reasoning: None,
            })
        }
    }

    #[test]
    fn fence_model_accumulates_backend_usage_across_steps() {
        struct UsageBackend;
        impl AssistantBackend for UsageBackend {
            fn answer(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
            ) -> Result<String, String> {
                Err("unused".to_owned())
            }

            fn answer_with_tools(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
                _tools: &[serde_json::Value],
            ) -> Result<BackendReply, String> {
                Ok(BackendReply::Text {
                    text: "ok".to_owned(),
                    reasoning: None,
                })
            }

            fn last_usage(&self) -> Option<crate::assistant::BackendUsage> {
                Some(crate::assistant::BackendUsage {
                    model: Some("model-x".to_owned()),
                    usage: crate::assistant::AssistantUsage {
                        input_tokens: 10,
                        output_tokens: 5,
                        total_tokens: 15,
                        ..crate::assistant::AssistantUsage::default()
                    },
                    finish_reason: None,
                })
            }
        }

        let usage = Arc::new(Mutex::new(TurnUsage::default()));
        let mut model = FenceModel::new(
            Arc::new(UsageBackend),
            "sys".to_owned(),
            Vec::new(),
            "ctx".to_owned(),
            None,
            Arc::clone(&usage),
        );
        let transcript = vec![TranscriptMessage::user("hi")];
        model.complete(&transcript, &[], &[]).expect("first");
        model.complete(&transcript, &[], &[]).expect("second");
        let total = usage.lock().expect("usage").clone();
        assert_eq!(total.model.as_deref(), Some("model-x"));
        assert_eq!(total.usage.input_tokens, 20);
        assert_eq!(total.usage.output_tokens, 10);
        assert_eq!(total.usage.total_tokens, 30);
    }

    #[test]
    fn fence_model_streaming_cancel_returns_partial_delta_without_waiting_for_provider() {
        struct SlowStreamBackend {
            release: Arc<(Mutex<bool>, std::sync::Condvar)>,
        }
        impl AssistantBackend for SlowStreamBackend {
            fn answer(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
            ) -> Result<String, String> {
                Err("unused".to_owned())
            }

            fn answer_with_tools_streaming_with_images_cancellable(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
                _tools: &[serde_json::Value],
                _images: &[String],
                on_delta: &mut dyn FnMut(&str),
                cancel: &CancelToken,
            ) -> Result<BackendReply, String> {
                on_delta("Partial stream. ");
                let (flag, ready) = &*self.release;
                let mut done = flag.lock().expect("release flag");
                while !*done {
                    done = ready.wait(done).expect("release wait");
                }
                if cancel.is_cancelled() {
                    Err(crate::assistant::STREAM_CANCELLED_ERROR.to_owned())
                } else {
                    Ok(BackendReply::Text {
                        text: "Partial stream. Late final.".to_owned(),
                        reasoning: None,
                    })
                }
            }
        }

        let release = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let cancel = CancelToken::new();
        let cancel_for_thread = cancel.clone();
        let releaser = Arc::clone(&release);
        let mut model = FenceModel::new(
            Arc::new(SlowStreamBackend { release }),
            "sys".to_owned(),
            Vec::new(),
            "ctx".to_owned(),
            None,
            Arc::new(Mutex::new(TurnUsage::default())),
        )
        .with_cancel(cancel);
        let started = Instant::now();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            cancel_for_thread.cancel();
        });
        let mut deltas = Vec::new();
        let reply = model
            .complete_streaming(&[TranscriptMessage::user("hi")], &[], &[], &mut |text| {
                deltas.push(text.to_owned())
            })
            .expect("streaming result");
        let elapsed = started.elapsed();
        canceller.join().expect("canceller");
        assert!(
            elapsed < Duration::from_secs(1),
            "cancel must not wait for a stalled provider, took {elapsed:?}"
        );
        assert_eq!(reply, ModelReply::Final("Partial stream. ".to_owned()));
        assert_eq!(deltas, vec!["Partial stream. ".to_owned()]);
        {
            let (flag, ready) = &*releaser;
            *flag.lock().expect("release flag") = true;
            ready.notify_all();
        }
    }

    #[test]
    fn tool_image_content_reaches_the_next_model_step_once() {
        let capture = Arc::new(CaptureBackend {
            images: Mutex::new(Vec::new()),
        });
        let backend: Arc<dyn AssistantBackend> = capture.clone();
        let mut model = FenceModel::new(
            backend,
            "sys".to_owned(),
            Vec::new(),
            "ctx".to_owned(),
            None,
            Arc::new(Mutex::new(TurnUsage::default())),
        );
        let mut tool = TranscriptMessage::tool("ui.captureViewport: ok -> captured");
        tool.attachments.push(ToolContent::Image {
            mime: "image/jpeg".to_owned(),
            data: "/9j/AAAA".to_owned(),
        });
        let transcript = vec![TranscriptMessage::user("show me"), tool];
        let reply = model.complete(&transcript, &[], &[]).expect("complete");
        assert_eq!(reply, ModelReply::Final("Saw the viewport.".to_owned()));
        let first = capture.images.lock().expect("images")[0].clone();
        assert_eq!(first, vec!["data:image/jpeg;base64,/9j/AAAA".to_owned()]);
        let _ = model.complete(&transcript, &[], &[]).expect("second");
        let calls = capture.images.lock().expect("images").clone();
        assert_eq!(calls.len(), 2);
        assert!(calls[1].is_empty(), "same tool image is not re-sent");
    }

    #[test]
    fn transcript_clipping_keeps_the_newest_tail_and_marks_the_cut() {
        let transcript: String = (0..2000).map(|index| format!("line {index}\n")).collect();
        let clipped = clip_keep_tail(&transcript, 400);
        assert!(clipped.starts_with(TRANSCRIPT_OMIT_MARKER));
        assert!(clipped.chars().count() <= 400);
        assert!(clipped.contains("line 1999"));
        assert!(!clipped.contains("line 0\n"));
        let small = clip_keep_tail("newest", 400);
        assert_eq!(small, "newest");
        let multibyte = "é".repeat(1000);
        let cut = clip_keep_tail(&multibyte, 101);
        assert!(cut.chars().count() <= 101);
        assert!(cut.ends_with('é'));
    }

    #[test]
    fn huge_workspace_context_keeps_its_head_with_a_clear_omission_marker() {
        let context = format!("HEAD-{}", "z".repeat(50_000));
        let clipped = clip_keep_head(&context, MAX_CONTEXT_CHARS);
        assert!(clipped.starts_with("HEAD-"));
        assert!(clipped.ends_with(CONTEXT_OMIT_MARKER));
        assert_eq!(clipped.chars().count(), MAX_CONTEXT_CHARS);
        let small = clip_keep_head("short context", MAX_CONTEXT_CHARS);
        assert_eq!(small, "short context");
    }

    #[test]
    fn prompt_puts_the_callable_line_after_the_conversation() {
        struct UnusedBackend;
        impl AssistantBackend for UnusedBackend {
            fn answer(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
            ) -> Result<String, String> {
                Err("unused".to_owned())
            }
        }
        let model = FenceModel::new(
            Arc::new(UnusedBackend),
            "sys".to_owned(),
            Vec::new(),
            "CONTEXT-HEAD".to_owned(),
            None,
            Arc::new(Mutex::new(TurnUsage::default())),
        );
        let transcript = vec![TranscriptMessage::user("conversation-marker")];
        let capabilities = vec![ToolSpec::object("read_file", "Read a file", &[])];
        let advertised = vec![ToolSpec::object("read_file", "Read a file", &[])];
        let prompt = model.prompt(&transcript, &capabilities, &advertised);
        let context = prompt.find("CONTEXT-HEAD").expect("context");
        let conversation = prompt.find("conversation-marker").expect("conversation");
        let callable = prompt.find("Callable now:").expect("callable line");
        assert!(
            context < conversation,
            "context stays ahead of the conversation"
        );
        assert!(conversation < callable, "callable line is the tail");
        assert!(prompt[callable..].contains("read_file"));
    }

    #[test]
    fn code_mode_prompt_keeps_context_and_drops_the_capability_directory() {
        let model = FenceModel::new(
            Arc::new(NativeUnused),
            "sys".to_owned(),
            Vec::new(),
            "CONTEXT-HEAD".to_owned(),
            None,
            Arc::new(Mutex::new(TurnUsage::default())),
        );
        let transcript = vec![TranscriptMessage::user("conversation-marker")];
        let capabilities = vec![
            ToolSpec::object("workspace.read_file", "Read a file", &[]),
            ToolSpec::object("blueprint.upsertSchema", "Upsert a schema", &[]),
        ];
        let code = vec![ToolSpec::object(
            "code.run",
            "Run a script",
            &[("code", "string", true)],
        )];
        let prompt = model.prompt(&transcript, &capabilities, &code);
        assert!(prompt.contains("CONTEXT-HEAD"));
        assert!(prompt.contains("conversation-marker"));
        assert!(prompt.contains("code.run"));
        assert!(prompt.contains("fnscope"));
        assert!(!prompt.contains("Capability directory"));
        assert!(!prompt.contains("Callable now:"));
        assert!(!prompt.contains("- workspace.read_file:"));
        let native = model.native_messages(&transcript, &capabilities, &code, &[]);
        let system = native[0]["content"].as_str().expect("system text");
        assert!(system.contains("code.run"));
        assert!(!system.contains("Capability directory"));
        // Legacy turns keep both sections byte-for-byte.
        let legacy = model.prompt(&transcript, &capabilities, &capabilities);
        assert!(legacy.contains("Capability directory"));
        assert!(legacy.contains("Callable now:"));
        assert!(legacy.contains("- workspace.read_file: Read a file"));
    }

    #[test]
    fn code_mode_instructions_stay_small_and_reference_the_scale() {
        let model = FenceModel::new(
            Arc::new(NativeUnused),
            "sys".to_owned(),
            Vec::new(),
            "ctx".to_owned(),
            None,
            Arc::new(Mutex::new(TurnUsage::default())),
        );
        let code = vec![ToolSpec::object(
            "code.run",
            "Run a script",
            &[("code", "string", true)],
        )];
        let instructions = model.static_instructions(&[], &code);
        assert!(
            instructions.chars().count() < 2_500,
            "code mode instructions are {} chars",
            instructions.chars().count()
        );
        assert!(!instructions.contains("Capability directory"));
        assert!(!instructions.contains("Callable now:"));
        assert!(instructions.contains("signature index"));
        assert!(instructions.contains("QuickJS"));
        assert!(instructions.contains("[{name, mutating, summary}]"));
        assert!(instructions.contains("ONE comprehensive JavaScript script"));
    }

    #[test]
    fn fence_model_with_tracer_records_each_model_step() {
        struct TraceBackend;
        impl AssistantBackend for TraceBackend {
            fn answer(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
            ) -> Result<String, String> {
                Err("unused".to_owned())
            }

            fn answer_with_tools(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
                _tools: &[serde_json::Value],
            ) -> Result<BackendReply, String> {
                Ok(BackendReply::Text {
                    text: "ok".to_owned(),
                    reasoning: None,
                })
            }

            fn last_usage(&self) -> Option<crate::assistant::BackendUsage> {
                Some(crate::assistant::BackendUsage {
                    model: Some("model-trace".to_owned()),
                    usage: crate::assistant::AssistantUsage {
                        input_tokens: 10,
                        output_tokens: 5,
                        reasoning_tokens: 2,
                        cached_tokens: 3,
                        total_tokens: 20,
                    },
                    finish_reason: Some("tool_calls".to_owned()),
                })
            }
        }
        use fnscope_store::Store;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fnscope-model-trace-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("temp dir");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let tracer = Arc::new(crate::agent::trace::Tracer::new(
            Arc::clone(&store),
            session.id.clone(),
            "s1",
            None,
        ));
        let usage = Arc::new(Mutex::new(TurnUsage::default()));
        let mut model = FenceModel::new(
            Arc::new(TraceBackend),
            "sys".to_owned(),
            Vec::new(),
            "ctx".to_owned(),
            None,
            Arc::clone(&usage),
        )
        .with_tracer(Arc::clone(&tracer));
        let transcript = vec![TranscriptMessage::user("hi")];
        model.complete(&transcript, &[], &[]).expect("complete");
        let rows = store
            .list_agent_traces(&session.id, "s1", 0)
            .expect("traces");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].stage, "model.step");
        assert!(rows[0].message.contains("finish_reason=tool_calls"));
        assert!(rows[0].message.contains("completion_tokens=7"));
        assert!(rows[0].message.contains("outcome=ok"));
        let data: serde_json::Value =
            serde_json::from_str(rows[0].data_json.as_deref().expect("data")).expect("json");
        assert_eq!(data["finishReason"], "tool_calls");
        assert_eq!(data["inputTokens"], 10);
        assert_eq!(data["outputTokens"], 5);
        assert_eq!(data["reasoningTokens"], 2);
        let total = usage.lock().expect("usage").clone();
        assert_eq!(total.usage.input_tokens, 10);
        assert_eq!(total.usage.output_tokens, 5);
        let _ = std::fs::remove_dir_all(root);
    }

    /// Backend stub for the native mapping tests, which never call it.
    struct NativeUnused;

    impl AssistantBackend for NativeUnused {
        fn answer(
            &self,
            _system: &str,
            _history: &[AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            Err("unused".to_owned())
        }
    }

    fn native_model() -> FenceModel {
        FenceModel::new(
            Arc::new(NativeUnused),
            "sys".to_owned(),
            Vec::new(),
            "ctx".to_owned(),
            None,
            Arc::new(Mutex::new(TurnUsage::default())),
        )
    }

    #[test]
    fn native_messages_pair_an_assistant_tool_call_with_its_tool_result() {
        let call = ToolCall {
            id: "call-1".to_owned(),
            name: "read_file".to_owned(),
            args: serde_json::json!({ "path": "a" }),
        };
        let transcript = vec![
            TranscriptMessage::user("read a"),
            TranscriptMessage::assistant_with_calls("Reading.", vec![call.clone()]),
            TranscriptMessage::tool_for(&call, "read_file: ok -> read a"),
        ];
        let capabilities = vec![ToolSpec::object("read_file", "Read a file", &[])];
        let messages =
            native_model().native_messages(&transcript, &capabilities, &capabilities, &[]);
        assert_eq!(messages[0]["role"], "system");
        let system = messages[0]["content"].as_str().expect("system text");
        assert!(system.starts_with("sys\n\n"), "{system}");
        assert!(system.contains("Mode: build"), "{system}");
        assert!(system.contains("- read_file: Read a file"), "{system}");
        assert_eq!(messages[1]["role"], "user");
        assert_eq!(messages[1]["content"], "read a");
        assert_eq!(messages[2]["role"], "assistant");
        assert_eq!(messages[2]["content"], "Reading.");
        assert_eq!(messages[2]["tool_calls"][0]["id"], "call-1");
        assert_eq!(messages[2]["tool_calls"][0]["type"], "function");
        assert_eq!(
            messages[2]["tool_calls"][0]["function"]["name"],
            "read_file"
        );
        let arguments = messages[2]["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .expect("arguments are a JSON string");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(arguments).expect("arguments json"),
            serde_json::json!({ "path": "a" })
        );
        assert_eq!(messages[3]["role"], "tool");
        assert_eq!(messages[3]["tool_call_id"], "call-1");
        assert_eq!(messages[3]["content"], "read_file: ok -> read a");
        let assistants = messages
            .iter()
            .filter(|message| message["role"] == "assistant")
            .count();
        assert_eq!(assistants, 1, "one assistant turn, no duplicate push");
    }

    #[test]
    fn native_messages_replay_dotted_tool_names_in_wire_safe_form() {
        let call = ToolCall {
            id: "call-1".to_owned(),
            name: "code.run".to_owned(),
            args: serde_json::json!({ "code": "return 1" }),
        };
        let transcript = vec![
            TranscriptMessage::user("go"),
            TranscriptMessage::assistant_with_calls("", vec![call.clone()]),
            TranscriptMessage::tool_for(&call, "code.run: ok -> 1"),
        ];
        let advertised = vec![ToolSpec::object("code.run", "Run a script", &[])];
        let messages = native_model().native_messages(&transcript, &advertised, &advertised, &[]);
        assert_eq!(messages[2]["tool_calls"][0]["function"]["name"], "code_run");
    }

    #[test]
    fn provider_tool_names_are_wire_safe_and_map_back_to_canonical() {
        struct WireBackend {
            seen: Arc<Mutex<Vec<serde_json::Value>>>,
        }
        impl AssistantBackend for WireBackend {
            fn answer(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
            ) -> Result<String, String> {
                Err("unused".to_owned())
            }

            fn answer_with_tools(
                &self,
                _system: &str,
                _history: &[AssistantMessage],
                _prompt: &str,
                _image: Option<&str>,
                tools: &[serde_json::Value],
            ) -> Result<BackendReply, String> {
                *self.seen.lock().expect("seen lock") = tools.to_vec();
                Ok(BackendReply::ToolCalls {
                    text: String::new(),
                    reasoning: None,
                    calls: vec![crate::assistant::NativeToolCall {
                        id: "call-1".to_owned(),
                        name: "code_run".to_owned(),
                        arguments: serde_json::json!({ "code": "return 1" }),
                    }],
                })
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut model = FenceModel::new(
            Arc::new(WireBackend {
                seen: Arc::clone(&seen),
            }),
            "sys".to_owned(),
            Vec::new(),
            "ctx".to_owned(),
            None,
            Arc::new(Mutex::new(TurnUsage::default())),
        );
        let advertised = vec![ToolSpec::object("code.run", "Run a script", &[])];
        let reply = model
            .complete(&[TranscriptMessage::user("go")], &advertised, &advertised)
            .expect("reply");
        let tools = seen.lock().expect("seen lock");
        assert_eq!(tools[0]["function"]["name"], "code_run");
        match reply {
            ModelReply::ToolCalls { calls, .. } => {
                assert_eq!(calls[0].name, "code.run");
            }
            other => panic!("expected tool calls, got {other:?}"),
        }
    }

    #[test]
    fn native_messages_use_null_content_for_a_call_only_assistant_turn() {
        let call = ToolCall {
            id: "call-2".to_owned(),
            name: "read_file".to_owned(),
            args: serde_json::json!({}),
        };
        let transcript = vec![TranscriptMessage::assistant_with_calls("", vec![call])];
        let messages = native_model().native_messages(&transcript, &[], &[], &[]);
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], serde_json::Value::Null);
    }

    #[test]
    fn native_messages_keep_legacy_tool_text_and_attach_images_once() {
        let transcript = vec![
            TranscriptMessage::user("show"),
            TranscriptMessage::tool("ui.captureViewport: ok -> captured"),
        ];
        let images = vec!["data:image/jpeg;base64,AAAA".to_owned()];
        let messages = native_model().native_messages(&transcript, &[], &[], &images);
        assert_eq!(messages[2]["role"], "user");
        assert_eq!(
            messages[2]["content"],
            "Tool observation: ui.captureViewport: ok -> captured"
        );
        let last = messages.last().expect("image message");
        assert_eq!(last["role"], "user");
        assert_eq!(last["content"][0]["type"], "text");
        assert_eq!(last["content"][1]["image_url"]["url"], images[0]);
    }

    #[test]
    fn native_flag_accepts_only_the_documented_on_values() {
        for value in ["1", "true", "TRUE", "on", "Yes", " yes "] {
            assert!(parse_native_flag(value), "{value} should enable");
        }
        for value in ["", "0", "false", "off", "no", "enabled"] {
            assert!(!parse_native_flag(value), "{value} should stay off");
        }
    }
}
