use std::collections::HashSet;

use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};
use serde::{Deserialize, Serialize};

use crate::assistant::{self, AssistantBackend, AssistantMessage};

use super::details::*;
use super::helpers::*;
use super::runtime::*;
use super::window::*;

/// Default budget when a session has not chosen one.
pub const DEFAULT_TOKEN_CEILING: usize = 200_000;
/// The fixed system prompt and action/recall contract.
pub const STATIC_TOKEN_CAP: usize = 2_000;
/// Tokens reserved for the session culture index.
pub const CULTURE_TOKEN_CAP: usize = 3_000;
/// Maximum tokens a conversation checkpoint may add to the system prefix.
pub const CHECKPOINT_TOKEN_CAP: usize = 4_000;
/// Newest verbatim turns are included until this many tokens.
pub const HOT_WINDOW_TOKEN_CAP: usize = 20_000;
/// Recalled turns are appended after the hot window up to this many tokens.
pub const RECALL_TOKEN_CAP: usize = 15_000;
/// At most this many Memory Hints are injected per turn.
pub const MAX_HINTS: usize = 5;
/// Cap for any one culture list before the JSON itself is shortened.
pub const MAX_CULTURE_ENTRIES: usize = 80;
/// Hard cap for the serialized culture notes.
pub const MAX_CULTURE_CHARS: usize = 8_000;

/// Longest preview kept from one hinted message.
pub(super) const MAX_HINT_CHARS: usize = 120;
/// Longest one-line summary kept in the culture turn map.
pub(super) const MAX_TURN_SUMMARY_CHARS: usize = 120;
/// Longest directive sentence kept in the culture index.
pub(super) const MAX_DIRECTIVE_CHARS: usize = 160;
/// How many turn-map rows the rendered system prompt prints.
pub(super) const MAX_RENDERED_TURNS: usize = 12;

/// Token budgets for the three prompt layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerBudget {
    /// Total budget for the request.
    pub ceiling: usize,
    /// System prefix budget.
    pub system: usize,
    /// Newest-turn budget.
    pub hot_window: usize,
    /// Recalled-turn budget.
    pub recall: usize,
}

impl LayerBudget {
    /// Builds nominal layer budgets; the builder still enforces the total ceiling.
    pub fn for_ceiling(ceiling: usize) -> Self {
        Self::for_ceiling_with_checkpoint(ceiling, false)
    }

    /// Adds the checkpoint reserve only when a checkpoint is present.
    pub fn for_ceiling_with_checkpoint(ceiling: usize, has_checkpoint: bool) -> Self {
        let ceiling = ceiling.max(1);
        let mut system = STATIC_TOKEN_CAP.saturating_add(CULTURE_TOKEN_CAP);
        if has_checkpoint {
            system = system.saturating_add(CHECKPOINT_TOKEN_CAP);
        }
        Self {
            ceiling,
            system: system.min(ceiling),
            hot_window: HOT_WINDOW_TOKEN_CAP.min(ceiling),
            recall: RECALL_TOKEN_CAP.min(ceiling),
        }
    }
}

/// A completed compaction checkpoint injected into the system prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    /// Highest archived seq replaced by `summary`.
    pub through_seq: i64,
    /// Bounded markdown summary from the compaction runner.
    pub summary: String,
}

/// Token counts and trim flags exposed for tests and the UI contract.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromptStats {
    /// Tokens in the system prefix.
    pub system_tokens: usize,
    /// Tokens in the history layers.
    pub history_tokens: usize,
    /// Tokens in the dynamic tail.
    pub prompt_tokens: usize,
    /// Sum of all three layers.
    pub total_tokens: usize,
    /// Highest archived seq that is outside the hot window.
    pub hot_window_start: i64,
    /// Verbatim turns kept in the hot window.
    pub hot_window_messages: usize,
    /// Recalled turns kept in the recall slot.
    pub recall_messages: usize,
    /// Memory Hints included in the tail.
    pub hint_count: usize,
    /// Hints dropped by the five-hint limit or ceiling pressure.
    pub omitted_hints: usize,
    /// True when the workspace context or terminal digest was shortened.
    pub context_trimmed: bool,
    /// True when the question was shortened to fit.
    pub question_clipped: bool,
    /// True when the culture index did not fit the system budget.
    pub culture_trimmed: bool,
}

/// The three cache-ordered layers handed to `AssistantBackend::answer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptLayers {
    /// Static prompt, recall contract and session culture.
    pub system: String,
    /// Hot window in chronological order followed by recalled turns.
    pub history: Vec<AssistantMessage>,
    /// Workspace anchor, hints, terminal digest and question.
    pub prompt: String,
    /// Token counts and trim flags.
    pub stats: PromptStats,
}

/// Deterministic index persisted in `assistant_sessions.culture_notes`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CultureNotes {
    /// Backtick, CamelCase and schema/draft/function/file/path identifiers.
    #[serde(default)]
    pub entities: Vec<String>,
    /// Error codes and status phrases mentioned in the turns.
    #[serde(default)]
    pub errors: Vec<String>,
    /// Explicit conventions stated by the user or assistant.
    #[serde(default)]
    pub directives: Vec<String>,
    /// One short summary per archived turn.
    #[serde(default)]
    pub turn_map: Vec<TurnNote>,
    /// Optional short model-written summary when `llm` compaction succeeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// One culture turn-map row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnNote {
    /// Archived message seq.
    pub seq: i64,
    /// First sentence of the turn.
    pub summary: String,
}

/// Deterministic token estimate used by every layer; no provider tokenizer is loaded.
pub fn estimate_tokens(text: &str) -> usize {
    (text.chars().count() + 3) / 4
}

/// Builds the cache-ordered layers for one ask.
///
/// `current_user_seq` is the turn being answered: it is already the tail question
/// and must not be duplicated in the hot window. `recall` is empty until layer 4.
#[allow(clippy::too_many_arguments)]
pub fn build_layers(
    session: &AssistantSession,
    messages: &[StoredMessage],
    culture: &str,
    recall: &[StoredMessage],
    context_anchor: &str,
    hints: &[String],
    terminal_digest: Option<&str>,
    question: &str,
    current_user_seq: i64,
    ceiling: usize,
) -> PromptLayers {
    build_layers_inner(
        session,
        messages,
        culture,
        recall,
        context_anchor,
        hints,
        terminal_digest,
        question,
        current_user_seq,
        ceiling,
        None,
    )
}

/// Builds layers with an optional completed compaction checkpoint.
#[allow(clippy::too_many_arguments)]
pub fn build_layers_with_checkpoint(
    session: &AssistantSession,
    messages: &[StoredMessage],
    culture: &str,
    recall: &[StoredMessage],
    context_anchor: &str,
    hints: &[String],
    terminal_digest: Option<&str>,
    question: &str,
    current_user_seq: i64,
    ceiling: usize,
    checkpoint: Option<&Checkpoint>,
) -> PromptLayers {
    build_layers_inner(
        session,
        messages,
        culture,
        recall,
        context_anchor,
        hints,
        terminal_digest,
        question,
        current_user_seq,
        ceiling,
        checkpoint,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_layers_inner(
    session: &AssistantSession,
    messages: &[StoredMessage],
    culture: &str,
    recall: &[StoredMessage],
    context_anchor: &str,
    hints: &[String],
    terminal_digest: Option<&str>,
    question: &str,
    current_user_seq: i64,
    ceiling: usize,
    checkpoint: Option<&Checkpoint>,
) -> PromptLayers {
    let ceiling = if ceiling == 0 {
        session.token_ceiling.max(1) as usize
    } else {
        ceiling
    };
    let budget = LayerBudget::for_ceiling_with_checkpoint(ceiling, checkpoint.is_some());
    let (system, culture_trimmed) =
        build_system_with_checkpoint(culture, checkpoint, budget.system);
    let through_seq = checkpoint.map(|row| row.through_seq).unwrap_or(0);

    let (hot, hot_window_start) = select_hot_window_with_through(
        session,
        messages,
        current_user_seq,
        budget.hot_window,
        through_seq,
    );
    let hot_seqs: HashSet<i64> = hot.iter().map(|message| message.seq).collect();
    let mut history: Vec<AssistantMessage> = hot
        .iter()
        .rev()
        .map(|message| AssistantMessage {
            role: message.role.clone(),
            content: message.content.clone(),
        })
        .collect();
    let hot_count = history.len();

    let selected_recall = select_recall(recall, budget.recall);
    for message in &selected_recall {
        // An explicit recall of a hot-window turn is kept but tagged, so the model
        // knows the text already appeared verbatim above.
        let marker = if hot_seqs.contains(&message.seq) {
            " [inHotWindow]"
        } else {
            ""
        };
        history.push(AssistantMessage {
            role: message.role.clone(),
            content: format!(
                "[m{}]{} {}: {}",
                message.seq, marker, message.role, message.content
            ),
        });
    }

    let requested_hints = hints.len();
    let mut hints: Vec<String> = hints
        .iter()
        .map(|hint| hint.trim().to_owned())
        .filter(|hint| !hint.is_empty())
        .take(MAX_HINTS)
        .collect();
    let mut omitted_hints = requested_hints.saturating_sub(hints.len());
    let mut digest: Option<String> = terminal_digest
        .map(str::trim)
        .filter(|digest| !digest.is_empty())
        .map(str::to_owned);
    let mut context = context_anchor.trim().to_owned();
    let mut context_trimmed = false;
    let mut question = question.trim().to_owned();
    let mut question_clipped = question.chars().count() > assistant::MAX_QUESTION_CHARS;
    if question_clipped {
        question = clip_chars(&question, assistant::MAX_QUESTION_CHARS);
    }

    let mut prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
    let mut total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);

    // 1. Drop hints before touching the workspace anchor or the question.
    while total > budget.ceiling && !hints.is_empty() {
        hints.pop();
        omitted_hints += 1;
        prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
        total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
    }

    // 2. Shrink the workspace anchor until the fixed tail fits.
    if total > budget.ceiling {
        let base = estimate_tokens(&compose_prompt("", &hints, digest.as_deref(), &question));
        let available = budget
            .ceiling
            .saturating_sub(estimate_tokens(&system) + history_tokens(&history) + base);
        let max_chars = available.saturating_mul(4);
        if context.chars().count() > max_chars {
            context = clip_chars(&context, max_chars);
            context_trimmed = true;
            prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
            total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
        }
    }
    if total > budget.ceiling && !context.is_empty() {
        context.clear();
        context_trimmed = true;
        prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
        total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
    }

    // The terminal digest is part of the volatile tail, so it trims before the question.
    if total > budget.ceiling {
        if let Some(current) = digest.clone() {
            let base = estimate_tokens(&compose_prompt(&context, &hints, None, &question));
            let available = budget
                .ceiling
                .saturating_sub(estimate_tokens(&system) + history_tokens(&history) + base);
            let max_chars = available.saturating_mul(4);
            if current.chars().count() > max_chars {
                let trimmed = clip_chars(&current, max_chars);
                digest = (!trimmed.is_empty()).then_some(trimmed);
                context_trimmed = true;
                prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
                total =
                    estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
            }
        }
    }
    if total > budget.ceiling && digest.is_some() {
        digest = None;
        context_trimmed = true;
        prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
        total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
    }

    // 3. Clip the question last, as the contract requires.
    if total > budget.ceiling {
        let base = estimate_tokens(&compose_prompt(&context, &hints, digest.as_deref(), ""));
        let available = budget
            .ceiling
            .saturating_sub(estimate_tokens(&system) + history_tokens(&history) + base);
        let max_chars = available
            .saturating_mul(4)
            .min(assistant::MAX_QUESTION_CHARS);
        if question.chars().count() > max_chars {
            question = clip_chars(&question, max_chars);
            question_clipped = true;
            prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
            total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
        }
    }
    if total > budget.ceiling && !question.is_empty() {
        question.clear();
        question_clipped = true;
        prompt = compose_prompt(&context, &hints, digest.as_deref(), &question);
        total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
    }

    // 4. If the fixed layers still overflow, drop recalled turns, then oldest hot turns.
    while total > budget.ceiling && history.len() > hot_count {
        history.pop();
        total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
    }
    while total > budget.ceiling && !history.is_empty() {
        history.remove(0);
        total = estimate_tokens(&system) + history_tokens(&history) + estimate_tokens(&prompt);
    }

    let recall_messages = history.len().saturating_sub(hot_count);
    let hot_window_messages = history.len().min(hot_count);
    PromptLayers {
        stats: PromptStats {
            system_tokens: estimate_tokens(&system),
            history_tokens: history_tokens(&history),
            prompt_tokens: estimate_tokens(&prompt),
            total_tokens: total,
            hot_window_start,
            hot_window_messages,
            recall_messages,
            hint_count: hints.len(),
            omitted_hints,
            context_trimmed,
            question_clipped,
            culture_trimmed,
        },
        system,
        history,
        prompt,
    }
}
