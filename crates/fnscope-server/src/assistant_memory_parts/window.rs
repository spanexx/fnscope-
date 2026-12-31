//! System rendering and history window selection helpers for prompt assembly.

use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};

use crate::assistant;

use super::core::*;
use super::helpers::*;

/// Builds the stable system prefix and trims culture into its share of the budget.
pub(super) fn build_system(culture: &str, max_tokens: usize) -> (String, bool) {
    build_system_with_checkpoint(culture, None, max_tokens)
}

/// Builds the system prefix plus an optional bounded conversation checkpoint.
pub(super) fn build_system_with_checkpoint(
    culture: &str,
    checkpoint: Option<&Checkpoint>,
    max_tokens: usize,
) -> (String, bool) {
    let mut text = String::with_capacity(4_096);
    text.push_str(assistant::system_prompt());
    let total_remaining = max_tokens.saturating_sub(estimate_tokens(&text));
    let checkpoint_text = checkpoint
        .map(|checkpoint| {
            render_checkpoint(
                &checkpoint.summary,
                total_remaining.min(CHECKPOINT_TOKEN_CAP),
            )
        })
        .unwrap_or_default();
    let checkpoint_cost = if checkpoint_text.is_empty() {
        0
    } else {
        estimate_tokens(&checkpoint_text).saturating_add(2)
    };
    let remaining = total_remaining.saturating_sub(checkpoint_cost);
    let (rendered, culture_trimmed) = render_culture_notes(culture, remaining);
    if !rendered.is_empty() {
        text.push_str("\n\n");
        text.push_str(&rendered);
    }
    if !checkpoint_text.is_empty() {
        text.push_str("\n\n");
        text.push_str(&checkpoint_text);
    }
    (text, culture_trimmed)
}

/// Renders a bounded markdown checkpoint section inside `max_tokens`.
pub(super) fn render_checkpoint(summary: &str, max_tokens: usize) -> String {
    let summary = summary.trim();
    if summary.is_empty() || max_tokens < 6 {
        return String::new();
    }
    let header = "Conversation checkpoint:\n";
    let body_tokens = max_tokens.saturating_sub(estimate_tokens(header));
    if body_tokens == 0 {
        return String::new();
    }
    let body = clip_chars(summary, body_tokens.saturating_mul(4));
    if body.is_empty() {
        return String::new();
    }
    format!("{header}{body}")
}

/// Raw tool syntax persisted by an older bad turn must never be replayed.
pub(super) fn is_raw_tool_trace(message: &StoredMessage) -> bool {
    message.role == "assistant" && fnscope_agent::looks_like_raw_tool_trace(&message.content)
}

/// Selects newest completed turns until the hot-window budget is exhausted.
pub(super) fn select_hot_window<'a>(
    session: &AssistantSession,
    messages: &'a [StoredMessage],
    current_user_seq: i64,
    cap: usize,
) -> (Vec<&'a StoredMessage>, i64) {
    select_hot_window_with_through(session, messages, current_user_seq, cap, 0)
}

/// Hot-window selection that also skips messages covered by a checkpoint.
pub(super) fn select_hot_window_with_through<'a>(
    session: &AssistantSession,
    messages: &'a [StoredMessage],
    current_user_seq: i64,
    cap: usize,
    through_seq: i64,
) -> (Vec<&'a StoredMessage>, i64) {
    let mut candidates: Vec<&StoredMessage> = messages
        .iter()
        .filter(|message| {
            message.seq > session.focus_seq
                && (through_seq <= 0 || message.seq > through_seq)
                && message.seq != current_user_seq
                && !message.content.trim().is_empty()
                && message.status != "streaming"
                && message.status != "interrupted"
                && !is_raw_tool_trace(message)
        })
        .collect();
    candidates.sort_by_key(|message| message.seq);

    let mut selected = Vec::new();
    let mut used = 0;
    for message in candidates.iter().rev() {
        let cost = estimate_tokens(&message.content);
        if !selected.is_empty() && used + cost > cap {
            break;
        }
        selected.push(*message);
        used += cost;
    }

    let boundary = match selected.iter().map(|message| message.seq).min() {
        Some(first) => (first - 1).max(session.focus_seq),
        None => session.focus_seq,
    };
    (selected, boundary.max(through_seq.max(0)))
}

/// Selects explicitly recalled turns oldest-first up to the recall budget.
///
/// Hot-window duplicates are kept: a recall is an explicit request, and the caller
/// tags the copy so the model can tell why the same text appears twice.
pub(super) fn select_recall<'a>(recall: &'a [StoredMessage], cap: usize) -> Vec<&'a StoredMessage> {
    let mut ordered: Vec<&StoredMessage> = recall
        .iter()
        .filter(|message| !message.content.trim().is_empty() && !is_raw_tool_trace(message))
        .collect();
    ordered.sort_by_key(|message| message.seq);
    let mut selected = Vec::new();
    let mut used = 0;
    for message in ordered {
        let cost = estimate_tokens(&message.content);
        if !selected.is_empty() && used + cost > cap {
            break;
        }
        selected.push(message);
        used += cost;
    }
    selected
}
