//! Server adapter from the existing OpenAI-compatible backend to the pure controller.
//!
//! Providers receive the native tool list from the one registry; prose is final
//! and is never parsed for a fenced action block.

use crate::assistant::{AssistantBackend, AssistantMessage, BackendReply, TurnUsage};
use fnscope_agent::{AgentModel, ModelReply, ToolCall, ToolContent, ToolSpec, TranscriptMessage};
use std::sync::{Arc, Mutex};

/// Longest rendered transcript kept in the model prompt; oldest text is trimmed first.
const MAX_TRANSCRIPT_CHARS: usize = 240_000;
/// Longest workspace context block kept in the model prompt.
const MAX_CONTEXT_CHARS: usize = 40_000;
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
        }
    }

    /// Adds the backend's latest model/token report to the turn total.
    fn record_usage(&self) {
        let Some(observed) = self.backend.last_usage() else {
            return;
        };
        let mut accumulated = self
            .usage
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        accumulated.merge(observed);
    }
}

impl AgentModel for FenceModel {
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        let images = self.take_transcript_images(transcript);
        let prompt = self.prompt(transcript, capabilities, advertised);
        let raw = self.backend.answer_with_tools_with_images(
            &self.system,
            &self.history,
            &prompt,
            self.image.as_deref(),
            &advertised
                .iter()
                .map(ToolSpec::to_openai)
                .collect::<Vec<_>>(),
            &images,
        )?;
        self.record_usage();
        self.interpret(raw)
    }

    fn complete_streaming(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ModelReply, String> {
        let images = self.take_transcript_images(transcript);
        let prompt = self.prompt(transcript, capabilities, advertised);
        let raw = self.backend.answer_with_tools_streaming_with_images(
            &self.system,
            &self.history,
            &prompt,
            self.image.as_deref(),
            &advertised
                .iter()
                .map(ToolSpec::to_openai)
                .collect::<Vec<_>>(),
            &images,
            on_delta,
        )?;
        self.record_usage();
        self.interpret(raw)
    }

    fn set_mode(&mut self, mode: &str) {
        self.mode = mode.to_owned();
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

    /// Renders the bounded prompt for one step; both complete paths share it.
    fn prompt(
        &self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
    ) -> String {
        let directory = capabilities
            .iter()
            .map(|tool| format!("- {}: {}", tool.name, tool.description))
            .collect::<Vec<_>>()
            .join("\n");
        let active = advertised
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let conversation = render_transcript(transcript);
        let rules = if self.mode == "plan" {
            "Mode: plan. Read, list, search, get, listSchemas, discover, todo_write and invoke are \
             allowed. File writes, code generation, blueprint mutations and terminal run/send are \
             denied. Explain the plan instead of mutating."
        } else {
            "Mode: build. File writes, code generation and blueprint mutations are allowed. \
             Destructive terminal commands and blueprint deletes require approval."
        };
        format!(
            "{}\n\n{rules}\n\nCapability directory (call `tools.discover` with the names you need; \
             only the loaded tools are callable in this turn):\n{}\n\nCallable now: {}\n\n\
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
             it. State results only from tool observations.\n\n{}",
            clip_keep_head(self.context.trim(), MAX_CONTEXT_CHARS),
            directory,
            active,
            clip_keep_tail(&conversation, MAX_TRANSCRIPT_CHARS)
        )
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

fn render_transcript(transcript: &[TranscriptMessage]) -> String {
    let mut out = String::new();
    for message in transcript {
        out.push_str(&format!("{}: {}\n", message.role, message.content));
    }
    out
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
}
