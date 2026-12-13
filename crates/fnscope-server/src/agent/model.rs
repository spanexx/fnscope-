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
    last_reasoning: Option<String>,
    mode: String,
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
            last_reasoning: None,
            mode: "build".to_owned(),
        }
    }
}

impl AgentModel for FenceModel {
    fn complete(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
    ) -> Result<ModelReply, String> {
        let prompt = self.prompt(transcript, capabilities, advertised);
        let raw = self.backend.answer_with_tools(
            &self.system,
            &self.history,
            &prompt,
            self.image.as_deref(),
            &advertised
                .iter()
                .map(ToolSpec::to_openai)
                .collect::<Vec<_>>(),
        )?;
        self.interpret(raw)
    }

    fn complete_streaming(
        &mut self,
        transcript: &[TranscriptMessage],
        capabilities: &[ToolSpec],
        advertised: &[ToolSpec],
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<ModelReply, String> {
        let prompt = self.prompt(transcript, capabilities, advertised);
        let raw = self.backend.answer_with_tools_streaming(
            &self.system,
            &self.history,
            &prompt,
            self.image.as_deref(),
            &advertised
                .iter()
                .map(ToolSpec::to_openai)
                .collect::<Vec<_>>(),
            on_delta,
        )?;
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
             callable list, call `tools.discover` with {{\"tools\":[\"name\"]}}. Use exactly one \
             ```fnscope-actions fence for calls. The final answer must be only the answer; do not \
             repeat the plan, numbered steps or internal notes in it. State results only from tool \
             observations.\n\n{}",
            self.context.trim(),
            directory,
            active,
            clip(&conversation, MAX_TRANSCRIPT_CHARS)
        )
    }

    /// Turns one provider reply into the controller's final or tool-call shape.
    fn interpret(&mut self, raw: BackendReply) -> Result<ModelReply, String> {
        let (text, actions) = match raw {
            BackendReply::Text { text, reasoning } => {
                self.last_reasoning = reasoning;
                parse_action_block(&text)
            }
            BackendReply::ToolCalls {
                text,
                reasoning,
                calls,
            } => {
                self.last_reasoning = reasoning;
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
