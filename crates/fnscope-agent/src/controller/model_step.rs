//! Model-step streaming bridge that projects thoughts and provider retries as live events.

use crate::controller::contract::{AgentModel, EventSink, ModelReply, TranscriptMessage};
use crate::events::{AgentEvent, ProviderRetryUpdate};
use crate::tools::ToolSpec;
use std::cell::RefCell;

/// Runs one streaming model step, forwarding thought deltas and retry status
/// updates through `emit_live`, and returns `(reply, streamed_thought)`.
///
/// One shared sink handle lets both callbacks broadcast without overlapping
/// mutable borrows; callbacks run sequentially on the controller thread.
pub(super) fn complete_streaming<M: AgentModel, S: EventSink>(
    model: &mut M,
    transcript: &[TranscriptMessage],
    capabilities: &[ToolSpec],
    advertised: &[ToolSpec],
    step: usize,
    sink: &mut S,
) -> (Result<ModelReply, String>, String) {
    let sink_cell = RefCell::new(sink);
    let mut streamed_thought = String::new();
    let result = {
        let mut on_delta = |text: &str| {
            if !text.is_empty() {
                streamed_thought.push_str(text);
                sink_cell.borrow_mut().emit_live(AgentEvent::ThoughtDelta {
                    step,
                    text: text.to_owned(),
                });
            }
        };
        let mut on_retry = |update: ProviderRetryUpdate| {
            let event = match update {
                ProviderRetryUpdate::Retrying {
                    attempt,
                    max_attempts,
                    delay_ms,
                    reason,
                } => AgentEvent::ProviderRetrying {
                    attempt,
                    max_attempts,
                    delay_ms,
                    reason,
                },
                ProviderRetryUpdate::Resolved { retries } => {
                    AgentEvent::ProviderRetryResolved { retries }
                }
            };
            sink_cell.borrow_mut().emit_live(event);
        };
        model.complete_streaming(
            transcript,
            capabilities,
            advertised,
            &mut on_delta,
            &mut on_retry,
        )
    };
    (result, streamed_thought)
}
