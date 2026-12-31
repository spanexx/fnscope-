//! Conversation compaction: settings policy, summary runner and turn hooks.
//!
//! Public entry points are split by responsibility under `assistant_compaction_parts/`
//! so each file stays small and testable without a model socket.

#[path = "assistant_compaction_parts/events.rs"]
mod events;
#[path = "assistant_compaction_parts/policy.rs"]
mod policy;
#[path = "assistant_compaction_parts/runner.rs"]
mod runner;
#[path = "assistant_compaction_parts/summary.rs"]
mod summary;
#[cfg(test)]
#[path = "assistant_compaction_parts/tests.rs"]
mod tests;
#[path = "assistant_compaction_parts/turn.rs"]
mod turn;

pub use policy::{
    auto_threshold, buffer_tokens, compactable_message, context_window_for_state,
    context_window_from_limit, estimate_prompt_tokens, has_new_compactable_messages,
    normalize_compaction_buffer, normalize_compaction_keep_tokens, resolve_context_window,
    threshold_for_window, validate_compaction_buffer, DEFAULT_COMPACTION_BUFFER,
    DEFAULT_COMPACTION_KEEP_TOKENS,
};
pub use runner::{run_compaction, CompactionRunOutcome, CompactionRunRequest};
pub use summary::{
    build_summary_prompt, deterministic_summary, plan_cutoff, CutoffPlan, MAX_SUMMARY_CHARS,
};
pub use turn::{checkpoint_for_session, prepare_checkpoint, run_manual_compaction};

/// Settings and session model details needed for one compaction decision.
#[derive(Clone, Debug)]
pub struct CompactionSettings {
    /// Whether automatic compaction runs before answers.
    pub auto: bool,
    /// Buffer spec (`"15%"` or token count string).
    pub buffer: String,
    /// Tokens of recent conversation kept verbatim.
    pub keep_tokens: i64,
    /// Resolved model context window, when known.
    pub context_window: Option<i64>,
    /// Session model id reported on events.
    pub model: String,
    /// Turn mode (`plan` or `build`) used when creating the event scope.
    pub mode: String,
}

/// True when the request asks for explicit conversation compaction.
pub fn is_compact_command(command: Option<&str>) -> bool {
    command.is_some_and(|command| command.trim().eq_ignore_ascii_case("compact"))
}
