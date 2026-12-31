//! Tests for loop progress: prior tool calls survive into the next prompt step.

use super::*;
use serde_json::json;
use std::sync::Mutex;

/// Captures the flattened prompt on the legacy path, which is the default.
struct PromptCapture {
    prompts: Mutex<Vec<String>>,
}

impl PromptCapture {
    fn new() -> Self {
        Self {
            prompts: Mutex::new(Vec::new()),
        }
    }
}

impl AssistantBackend for PromptCapture {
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
        prompt: &str,
        _image: Option<&str>,
        _tools: &[serde_json::Value],
        _images: &[String],
    ) -> Result<BackendReply, String> {
        self.prompts
            .lock()
            .expect("prompts")
            .push(prompt.to_owned());
        Ok(BackendReply::Text {
            text: "Done.".to_owned(),
            reasoning: None,
        })
    }
}

fn model_with(backend: Arc<dyn AssistantBackend>) -> FenceModel {
    FenceModel::new(
        backend,
        "sys".to_owned(),
        Vec::new(),
        "ctx".to_owned(),
        None,
        Arc::new(Mutex::new(TurnUsage::default())),
    )
}

#[test]
fn step_two_prompt_replays_the_previous_code_run_script_and_call() {
    let capture = Arc::new(PromptCapture::new());
    let mut model = model_with(capture.clone());
    let call = ToolCall {
        id: "call-code-1".to_owned(),
        name: "code.run".to_owned(),
        args: json!({
            "code": "const marker = 'reestablish-state-marker'; return fnscope.state();"
        }),
    };
    let transcript = vec![
        TranscriptMessage::user("Inspect the state"),
        TranscriptMessage::assistant_with_calls(
            "I'll inspect the state first.",
            vec![call.clone()],
        ),
        TranscriptMessage::tool_for(&call, "code.run: ok -> { \"functions\": 3 }"),
    ];
    let code = vec![ToolSpec::object(
        "code.run",
        "Run a script",
        &[("code", "string", true)],
    )];
    let flattened = model.prompt(&transcript, &code, &code);
    assert!(flattened.contains("code.run"), "{flattened}");
    assert!(flattened.contains("call-code-1"), "{flattened}");
    assert!(
        flattened.contains("reestablish-state-marker"),
        "{flattened}"
    );
    let reply = model.complete(&transcript, &code, &code).expect("complete");
    assert_eq!(reply, ModelReply::Final("Done.".to_owned()));
    let prompts = capture.prompts.lock().expect("prompts");
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("reestablish-state-marker"));
    assert!(prompts[0].contains("[tool call call-code-1 code.run]"));
}

#[test]
fn transcript_tool_call_preview_is_bounded_without_splitting_utf8() {
    let call = ToolCall {
        id: "call-big".to_owned(),
        name: "code.run".to_owned(),
        args: json!({ "code": "é".repeat(5_000) }),
    };
    let transcript = vec![TranscriptMessage::assistant_with_calls("", vec![call])];
    let rendered = render_transcript(&transcript);
    assert!(rendered.contains("[tool call call-big code.run]"));
    assert!(rendered.contains('…'));
    assert!(
        rendered.chars().count() < 2_000,
        "preview is {} chars",
        rendered.chars().count()
    );
}

#[test]
fn an_empty_tool_call_reply_is_an_error_not_a_final_answer() {
    struct EmptyCalls;
    impl AssistantBackend for EmptyCalls {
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
            _images: &[String],
        ) -> Result<BackendReply, String> {
            Ok(BackendReply::ToolCalls {
                text: "I'll continue.".to_owned(),
                reasoning: None,
                calls: Vec::new(),
            })
        }
    }
    let mut model = model_with(Arc::new(EmptyCalls));
    let error = model
        .complete(&[TranscriptMessage::user("go")], &[], &[])
        .expect_err("empty tool calls must not become a final answer");
    assert!(error.contains("empty answer"), "{error}");
    assert!(error.contains("tool_calls"), "{error}");
}
