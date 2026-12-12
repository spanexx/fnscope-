//! Server adapter from the existing OpenAI-compatible backend to the pure controller.
//!
//! P1 uses the existing fenced-action contract so no provider migration is needed.
//! P2 replaces this with native tool calls behind the same `AgentModel` trait.

use crate::assistant::{
    parse_action_block, AssistantActionEnvelope, AssistantBackend, AssistantMessage, BackendReply,
};
use fnscope_agent::{AgentModel, ModelReply, ToolCall, ToolSpec, TranscriptMessage};
use serde_json::Value;
use std::sync::Arc;

/// Longest rendered transcript before the model prompt is clipped.
const MAX_TRANSCRIPT_CHARS: usize = 60_000;

/// Builds the next model reply through the existing assistant backend.
pub struct FenceModel {
    backend: Arc<dyn AssistantBackend>,
    system: String,
    history: Vec<AssistantMessage>,
    context: String,
    image: Option<String>,
    calls: usize,
}

impl FenceModel {
    /// Wraps one configured backend with the archived layers.
    pub fn new(
        backend: Arc<dyn AssistantBackend>,
        system: String,
        history: Vec<AssistantMessage>,
        context: String,
        image: Option<String>,
    ) -> Self {
        Self {
            backend,
            system,
            history,
            context,
            image,
            calls: 0,
        }
    }
}

impl AgentModel for FenceModel {
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        tools: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        let tool_list = tools
            .iter()
            .map(|tool| format!("- {}: {}", tool.name, tool.description))
            .collect::<Vec<_>>()
            .join("\n");
        let conversation = render_transcript(transcript);
        let prompt = format!(
            "{}\n\nServer tools available:\n{}\n\n\
             Start each turn with a short numbered plan (one line per step), then call the tools. \
             Use exactly one ```fnscope-actions fence for calls. Use `workspace.read_file` or \
             `workspace.list_dir` for those server tools; other actions are deferred to the UI. \
             When you are done, reply without a fence.\n\n{}",
            self.context.trim(),
            tool_list,
            clip(&conversation, MAX_TRANSCRIPT_CHARS)
        );
        let raw = self.backend.answer_with_tools(
            &self.system,
            &self.history,
            &prompt,
            self.image.as_deref(),
            &tools.iter().map(ToolSpec::to_openai).collect::<Vec<_>>(),
        )?;
        let (text, actions) = match raw {
            BackendReply::Text(raw) => parse_action_block(&raw),
            BackendReply::ToolCalls { text, calls } => {
                let actions = calls
                    .into_iter()
                    .map(|call| ToolCall {
                        id: call.id,
                        name: call.name,
                        args: call.arguments,
                    })
                    .collect::<Vec<_>>();
                if actions.is_empty() {
                    return Ok(ModelReply::Final(text));
                }
                return Ok(ModelReply::ToolCalls {
                    text,
                    calls: actions,
                });
            }
        };
        if actions.is_empty() {
            return Ok(ModelReply::Final(text));
        }
        let calls = actions
            .iter()
            .map(|action| self.tool_call(action))
            .collect::<Vec<_>>();
        Ok(ModelReply::ToolCalls { text, calls })
    }
}

impl FenceModel {
    fn tool_call(&mut self, action: &AssistantActionEnvelope) -> ToolCall {
        self.calls += 1;
        ToolCall {
            id: format!("call-{}", self.calls),
            name: format!("{}.{}", action.verb, action.action),
            args: Value::Object(action.args.clone()),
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

fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    text.chars()
        .take(limit.saturating_sub(1))
        .collect::<String>()
        + "…"
}
