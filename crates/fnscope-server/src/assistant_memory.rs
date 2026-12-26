//! Cache-ordered prompt layers and the deterministic session-memory index.
//!
//! The stable system prefix comes first, then the newest verbatim turns, then the
//! recall slot, and only the volatile workspace tail changes every request. The
//! builder is pure so budgets and trims can be tested without a model or a socket.

use std::collections::HashSet;

use fnscope_store::{AssistantMessage as StoredMessage, AssistantSession};
use serde::{Deserialize, Serialize};

use crate::assistant::{self, AssistantBackend, AssistantMessage};

/// Default budget when a session has not chosen one.
pub const DEFAULT_TOKEN_CEILING: usize = 200_000;
/// The fixed system prompt and action/recall contract.
pub const STATIC_TOKEN_CAP: usize = 2_000;
/// Tokens reserved for the session culture index.
pub const CULTURE_TOKEN_CAP: usize = 3_000;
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
const MAX_HINT_CHARS: usize = 120;
/// Longest one-line summary kept in the culture turn map.
const MAX_TURN_SUMMARY_CHARS: usize = 120;
/// Longest directive sentence kept in the culture index.
const MAX_DIRECTIVE_CHARS: usize = 160;
/// How many turn-map rows the rendered system prompt prints.
const MAX_RENDERED_TURNS: usize = 12;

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
        let ceiling = ceiling.max(1);
        Self {
            ceiling,
            system: STATIC_TOKEN_CAP
                .saturating_add(CULTURE_TOKEN_CAP)
                .min(ceiling),
            hot_window: HOT_WINDOW_TOKEN_CAP.min(ceiling),
            recall: RECALL_TOKEN_CAP.min(ceiling),
        }
    }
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
    let ceiling = if ceiling == 0 {
        session.token_ceiling.max(1) as usize
    } else {
        ceiling
    };
    let budget = LayerBudget::for_ceiling(ceiling);
    let (system, culture_trimmed) = build_system(culture, budget.system);

    let (hot, hot_window_start) =
        select_hot_window(session, messages, current_user_seq, budget.hot_window);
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

/// Builds the stable system prefix and trims culture into its share of the budget.
fn build_system(culture: &str, max_tokens: usize) -> (String, bool) {
    let mut text = String::with_capacity(4_096);
    text.push_str(assistant::system_prompt());

    let remaining = max_tokens.saturating_sub(estimate_tokens(&text));
    let (rendered, culture_trimmed) = render_culture_notes(culture, remaining);
    if !rendered.is_empty() {
        text.push_str("\n\n");
        text.push_str(&rendered);
    }
    (text, culture_trimmed)
}

/// Raw tool syntax persisted by an older bad turn must never be replayed.
fn is_raw_tool_trace(message: &StoredMessage) -> bool {
    message.role == "assistant" && fnscope_agent::looks_like_raw_tool_trace(&message.content)
}

/// Selects newest completed turns until the hot-window budget is exhausted.
fn select_hot_window<'a>(
    session: &AssistantSession,
    messages: &'a [StoredMessage],
    current_user_seq: i64,
    cap: usize,
) -> (Vec<&'a StoredMessage>, i64) {
    let mut candidates: Vec<&StoredMessage> = messages
        .iter()
        .filter(|message| {
            message.seq > session.focus_seq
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
    (selected, boundary)
}

/// Selects explicitly recalled turns oldest-first up to the recall budget.
///
/// Hot-window duplicates are kept: a recall is an explicit request, and the caller
/// tags the copy so the model can tell why the same text appears twice.
fn select_recall<'a>(recall: &'a [StoredMessage], cap: usize) -> Vec<&'a StoredMessage> {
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

/// Renders one prompt tail in the documented order.
fn compose_prompt(
    context: &str,
    hints: &[String],
    terminal_digest: Option<&str>,
    question: &str,
) -> String {
    let mut out = String::with_capacity(context.len() + 1_024);
    if !context.is_empty() {
        out.push_str(context);
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    if !hints.is_empty() {
        out.push_str("Memory Hints:\n");
        for hint in hints {
            out.push_str(hint);
            out.push('\n');
        }
    }
    if let Some(digest) = terminal_digest.filter(|digest| !digest.is_empty()) {
        out.push_str("Terminal tail:\n");
        out.push_str(digest);
        if !digest.ends_with('\n') {
            out.push('\n');
        }
    }
    out.push_str("Question: ");
    out.push_str(question);
    out.push('\n');
    out
}

/// Sums the history layer without counting role labels or JSON boundaries.
fn history_tokens(history: &[AssistantMessage]) -> usize {
    history
        .iter()
        .map(|message| estimate_tokens(&message.content))
        .sum()
}

/// Clips a string to a character budget with a visible marker.
fn clip_chars(value: &str, limit: usize) -> String {
    let mut out: String = value.chars().take(limit).collect();
    if value.chars().count() > limit {
        out.push('\u{2026}');
    }
    out
}

/// Renders culture JSON into the system prompt, keeping the newest entries.
pub fn render_culture_notes(raw: &str, max_tokens: usize) -> (String, bool) {
    let mut notes: CultureNotes = serde_json::from_str(raw).unwrap_or_default();
    if notes.summary.is_none()
        && notes.entities.is_empty()
        && notes.errors.is_empty()
        && notes.directives.is_empty()
        && notes.turn_map.is_empty()
    {
        return (String::new(), false);
    }
    let mut trimmed = false;
    let mut omitted = 0usize;
    loop {
        let mut text = render_culture(&notes);
        if omitted > 0 {
            text.push_str(&format!(
                "\n- …{omitted} older culture entry/entries omitted"
            ));
        }
        if estimate_tokens(&text) <= max_tokens {
            return (text, trimmed);
        }
        if !notes.turn_map.is_empty() {
            notes.turn_map.remove(0);
        } else if !notes.entities.is_empty() {
            notes.entities.remove(0);
        } else if !notes.errors.is_empty() {
            notes.errors.remove(0);
        } else if !notes.directives.is_empty() {
            notes.directives.remove(0);
        } else if let Some(summary) = notes.summary.take() {
            notes.summary = Some(clip_chars(&summary, max_tokens.saturating_mul(2).max(1)));
        } else {
            return (clip_chars(&text, max_tokens.saturating_mul(4)), true);
        }
        omitted += 1;
        trimmed = true;
    }
}

/// Formats parsed culture notes as compact readable lines.
fn render_culture(notes: &CultureNotes) -> String {
    let mut out = String::from("Session memory:");
    if let Some(summary) = notes
        .summary
        .as_deref()
        .filter(|summary| !summary.is_empty())
    {
        out.push_str("\nSummary: ");
        out.push_str(summary);
    }
    if !notes.entities.is_empty() {
        out.push_str("\nEntities: ");
        out.push_str(&notes.entities.join(", "));
    }
    if !notes.errors.is_empty() {
        out.push_str("\nErrors: ");
        out.push_str(&notes.errors.join(", "));
    }
    if !notes.directives.is_empty() {
        out.push_str("\nDirectives:");
        for directive in &notes.directives {
            out.push_str("\n- ");
            out.push_str(directive);
        }
    }
    if !notes.turn_map.is_empty() {
        out.push_str("\nTurns:");
        for note in notes.turn_map.iter().rev().take(MAX_RENDERED_TURNS) {
            out.push_str(&format!("\n- m{}: {}", note.seq, note.summary));
        }
        let omitted = notes.turn_map.len().saturating_sub(MAX_RENDERED_TURNS);
        if omitted > 0 {
            out.push_str(&format!("\n- …{omitted} older turn(s) omitted"));
        }
    }
    out
}

/// Extracts deterministic culture entries from the supplied turns and merges them.
pub fn update_culture(previous: &str, messages: &[StoredMessage]) -> String {
    let mut notes: CultureNotes = serde_json::from_str(previous).unwrap_or_default();
    let summary = notes.summary.take();
    for message in messages {
        let content = message.content.trim();
        if content.is_empty() {
            continue;
        }
        for entity in extract_identifiers(content) {
            push_unique(&mut notes.entities, entity);
        }
        for error in extract_errors(content) {
            push_unique(&mut notes.errors, error);
        }
        if let Some(directive) = extract_directive(content) {
            push_unique(&mut notes.directives, directive);
        }
        let note = TurnNote {
            seq: message.seq,
            summary: first_sentence(content, MAX_TURN_SUMMARY_CHARS),
        };
        notes
            .turn_map
            .retain(|existing| existing.seq != message.seq);
        notes.turn_map.push(note);
    }
    notes.summary = summary;
    cap_culture(&mut notes);
    serialize_capped(notes)
}

/// Adds one entry unless the same case-insensitive value is already present.
fn push_unique(list: &mut Vec<String>, value: String) {
    if value.trim().is_empty() {
        return;
    }
    if list
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&value))
    {
        return;
    }
    list.push(value);
}

/// Keeps the newest entries in every culture list.
fn cap_culture(notes: &mut CultureNotes) {
    for list in [
        &mut notes.entities,
        &mut notes.errors,
        &mut notes.directives,
    ] {
        if list.len() > MAX_CULTURE_ENTRIES {
            list.drain(0..list.len() - MAX_CULTURE_ENTRIES);
        }
    }
    if notes.turn_map.len() > MAX_CULTURE_ENTRIES {
        notes
            .turn_map
            .drain(0..notes.turn_map.len() - MAX_CULTURE_ENTRIES);
    }
}

/// Serializes culture notes without ever exceeding the documented character cap.
fn serialize_capped(mut notes: CultureNotes) -> String {
    loop {
        let Ok(json) = serde_json::to_string(&notes) else {
            return "{}".to_owned();
        };
        if json.chars().count() <= MAX_CULTURE_CHARS {
            return json;
        }
        if !notes.turn_map.is_empty() {
            notes.turn_map.remove(0);
        } else if !notes.entities.is_empty() {
            notes.entities.remove(0);
        } else if !notes.errors.is_empty() {
            notes.errors.remove(0);
        } else if !notes.directives.is_empty() {
            notes.directives.remove(0);
        } else if let Some(summary) = notes.summary.take() {
            notes.summary = Some(clip_chars(&summary, MAX_CULTURE_CHARS.saturating_sub(128)));
        } else {
            return "{}".to_owned();
        }
    }
}

/// Extracts backtick, CamelCase and schema/draft/function/file/path identifiers.
fn extract_identifiers(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.char_indices();
    while let Some((_, character)) = chars.next() {
        if character != '`' {
            continue;
        }
        let start = chars.clone().next().map(|(index, _)| index);
        let Some(start) = start else {
            break;
        };
        let mut end = None;
        for (index, next) in chars.by_ref() {
            if next == '`' {
                end = Some(index);
                break;
            }
        }
        let Some(end) = end else {
            break;
        };
        let token = text[start..end].trim();
        if !token.is_empty()
            && token.chars().count() <= 80
            && !token.contains('\n')
            && token.chars().any(|character| character.is_alphanumeric())
        {
            push_unique(&mut out, token.to_owned());
        }
    }

    let words: Vec<&str> = text
        .split_whitespace()
        .map(|word| word.trim_matches(|character: char| "`'\"()[]{}.,;:!?".contains(character)))
        .filter(|word| !word.is_empty())
        .collect();
    for word in &words {
        if looks_like_identifier(word) {
            push_unique(&mut out, (*word).to_owned());
        }
    }
    for (index, word) in words.iter().enumerate() {
        let marker = word
            .trim_matches(|character: char| !character.is_alphanumeric())
            .to_ascii_lowercase();
        if !matches!(
            marker.as_str(),
            "schema" | "draft" | "function" | "file" | "path"
        ) {
            continue;
        }
        if let Some(next) = words.get(index + 1) {
            let token = next.trim_matches(|character: char| {
                !character.is_alphanumeric()
                    && character != '_'
                    && character != '/'
                    && character != '.'
            });
            if token.chars().count() >= 2
                && token.chars().any(|character| character.is_alphanumeric())
            {
                push_unique(&mut out, token.to_owned());
            }
        }
    }
    out
}

/// True for identifiers with CamelCase shape rather than ordinary prose words.
fn looks_like_identifier(word: &str) -> bool {
    let length = word.chars().count();
    if !(3..=80).contains(&length) {
        return false;
    }
    if !word.chars().all(|character| {
        character.is_alphanumeric() || matches!(character, '_' | '.' | '/' | '-' | ':')
    }) {
        return false;
    }
    if !word.chars().any(|character| character.is_ascii_lowercase()) {
        return false;
    }
    let uppercase = word
        .chars()
        .filter(|character| character.is_ascii_uppercase())
        .count();
    uppercase >= 2
        || (word
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_lowercase())
            && uppercase == 1)
}

/// Extracts error codes and status phrases from one turn.
fn extract_errors(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    ["panic", "error", "failed", "409", "nil"]
        .into_iter()
        .filter(|marker| lower.contains(marker))
        .map(str::to_owned)
        .collect()
}

/// Extracts one directive sentence when the turn states a convention.
fn extract_directive(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let directive = ["always", "never", "don't", "dont", "must", "instead"]
        .into_iter()
        .any(|marker| lower.contains(marker));
    directive.then(|| first_sentence(text, MAX_DIRECTIVE_CHARS))
}

/// Returns the first sentence (or a bounded prefix) flattened onto one line.
fn first_sentence(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = flat.chars().collect();
    let mut cut = chars.len().min(limit);
    for (index, character) in chars.iter().enumerate() {
        if matches!(character, '.' | '!' | '?')
            && chars.get(index + 1).is_none_or(|next| next.is_whitespace())
        {
            cut = cut.min(index + 1);
            break;
        }
    }
    chars[..cut].iter().collect::<String>().trim().to_owned()
}

/// Scans old turns for the current question, active ids and file paths.
///
/// `hot_window_start` is the highest seq that is *outside* the hot window, so
/// only `seq <= hot_window_start` can produce a hint. Newest matches win.
pub fn scan_memory_hints(
    messages: &[StoredMessage],
    hot_window_start: i64,
    question: &str,
    active_ids: &[String],
    file_paths: &[String],
    max: usize,
) -> Vec<String> {
    if max == 0 {
        return Vec::new();
    }
    let mut tokens: HashSet<String> = HashSet::new();
    for word in question.split(|character: char| !character.is_alphanumeric()) {
        if word.chars().count() >= 4 {
            tokens.insert(word.to_ascii_lowercase());
        }
    }
    let mut active: Vec<String> = Vec::new();
    for id in active_ids {
        let id = id.trim();
        if id.chars().count() >= 2 {
            tokens.insert(id.to_ascii_lowercase());
            active.push(id.to_ascii_lowercase());
        }
    }
    for path in file_paths {
        let lower = path.trim().to_ascii_lowercase();
        if lower.chars().count() >= 4 {
            tokens.insert(lower.clone());
        }
        for component in lower.split(['/', '\\', '.']) {
            if component.chars().count() >= 4 {
                tokens.insert(component.to_owned());
            }
        }
    }
    if tokens.is_empty() && active.is_empty() {
        return Vec::new();
    }

    let mut ordered: Vec<&StoredMessage> = messages
        .iter()
        .filter(|message| message.seq <= hot_window_start && !message.content.trim().is_empty())
        .collect();
    ordered.sort_by_key(|message| std::cmp::Reverse(message.seq));

    let mut seen = HashSet::new();
    let mut hints = Vec::new();
    for message in ordered {
        if !seen.insert(message.seq) {
            continue;
        }
        let lower = message.content.to_ascii_lowercase();
        let matched = tokens.iter().any(|token| lower.contains(token))
            || active.iter().any(|id| lower.contains(id));
        if !matched {
            continue;
        }
        let label = if message.role == "assistant" {
            "assistant"
        } else {
            "user"
        };
        let preview = first_sentence(&message.content, MAX_HINT_CHARS);
        let preview = preview.trim_end_matches('.').trim();
        hints.push(format!(
            "[Memory Hint \u{b7} m{} ({label}): {preview}.]",
            message.seq
        ));
        if hints.len() >= max {
            break;
        }
    }
    hints
}

/// Optionally asks the configured model for a short culture summary.
///
/// The deterministic index is returned unchanged on any failure, so compaction
/// can never make an answer unavailable.
pub fn compact_culture(backend: &dyn AssistantBackend, mode: &str, deterministic: &str) -> String {
    if mode != "llm" || estimate_tokens(deterministic) <= CULTURE_TOKEN_CAP {
        return deterministic.to_owned();
    }
    let prompt = format!(
        "Summarize these session notes in at most 80 words. Keep names, decisions and errors \
         exact. Return prose only.\n\n{deterministic}"
    );
    match backend.answer(
        "You compress a local coding session's notes without inventing facts.",
        &[],
        &prompt,
        None,
    ) {
        Ok(summary) if !summary.trim().is_empty() => {
            let mut notes: CultureNotes = serde_json::from_str(deterministic).unwrap_or_default();
            notes.summary = Some(clip_chars(summary.trim(), 600));
            serialize_capped(notes)
        }
        _ => deterministic.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(seq: i64, role: &str, content: &str) -> StoredMessage {
        StoredMessage {
            id: format!("am_{seq}"),
            session_id: "as_test".to_owned(),
            seq,
            role: role.to_owned(),
            content: content.to_owned(),
            status: "complete".to_owned(),
            actions_json: None,
            source_msg_id: None,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            reply_to_seq: None,
            reply_snippet: None,
            model: None,
            usage_json: None,
            duration_ms: None,
            origin: None,
        }
    }

    fn session(focus_seq: i64, token_ceiling: i64) -> AssistantSession {
        AssistantSession {
            id: "as_test".to_owned(),
            scope_id: "/projects/demo".to_owned(),
            owner_key: fnscope_store::MAIN_SESSION_OWNER.to_owned(),
            culture_notes: String::new(),
            compaction_mode: "deterministic".to_owned(),
            token_ceiling,
            focus_seq,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn token_estimate_is_ceiling_of_quarter_chars() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_tokens("ééé"), 1);
        assert_eq!(estimate_tokens("ééééé"), 2);
    }

    #[test]
    fn layers_are_in_cache_order_and_actions_json_never_reaches_the_prompt() {
        let session = session(0, 50_000);
        let mut old = stored(1, "user", "earlier discussion about DictationSession");
        old.actions_json = Some(r#"{"secret":"ACTIONS_SENTINEL"}"#.to_owned());
        let mut recent = stored(2, "assistant", "`FnGraph` keeps the graph.");
        recent.actions_json = Some(r#"{"secret":"ACTIONS_SENTINEL"}"#.to_owned());
        let layers = build_layers(
            &session,
            &[old, recent, stored(3, "user", "current question")],
            r#"{"entities":["DictationSession"],"directives":["always test"]}"#,
            &[],
            "Scope: Demo\nSelected function: `target()`",
            &["[Memory Hint \u{b7} m1 (user): earlier discussion".to_owned()],
            Some("error: build failed"),
            "What changed in DictationSession?",
            3,
            50_000,
        );
        assert!(!layers.system.contains("fnscope-actions"));
        assert!(!layers.system.contains("session.recall"));
        let context = layers.prompt.find("Scope: Demo").expect("context");
        let hints = layers.prompt.find("Memory Hints:").expect("hints");
        let digest = layers.prompt.find("Terminal tail:").expect("digest");
        let question = layers.prompt.find("Question:").expect("question");
        assert!(context < hints && hints < digest && digest < question);
        assert_eq!(layers.history.len(), 2);
        assert_eq!(
            layers.history[0].content,
            "earlier discussion about DictationSession"
        );
        assert_eq!(layers.history[1].content, "`FnGraph` keeps the graph.");
        let all = format!(
            "{}\n{}\n{}",
            layers.system,
            layers
                .history
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            layers.prompt
        );
        assert!(!all.contains("ACTIONS_SENTINEL"));
        assert!(!all.contains("actions_json"));
    }

    #[test]
    fn recall_slot_appends_tagged_turns_after_the_hot_window() {
        let session = session(1, 50_000);
        let messages = [
            stored(1, "user", "ancient"),
            stored(2, "assistant", "recent"),
        ];
        let again = [
            stored(1, "user", "ancient"),
            stored(2, "assistant", "recent"),
        ];
        let layers = build_layers(
            &session,
            &messages,
            "",
            &again,
            "anchor",
            &[],
            None,
            "question",
            3,
            50_000,
        );
        assert_eq!(layers.history.len(), 3);
        assert_eq!(layers.history[0].content, "recent", "hot window first");
        assert_eq!(layers.history[1].content, "[m1] user: ancient");
        assert_eq!(
            layers.history[2].content, "[m2] [inHotWindow] assistant: recent",
            "an explicitly recalled hot turn is kept and tagged"
        );
        assert_eq!(layers.stats.recall_messages, 2);
        assert_eq!(layers.stats.hot_window_messages, 1);
    }

    #[test]
    fn hot_window_stops_at_twenty_thousand_tokens_newest_first() {
        let session = session(0, 50_000);
        let mut messages = Vec::new();
        for seq in 1..=60 {
            messages.push(stored(seq, "user", &format!("{seq}:{}", "x".repeat(3_996))));
        }
        let layers = build_layers(
            &session,
            &messages,
            "",
            &[],
            "",
            &[],
            None,
            "question",
            61,
            50_000,
        );
        assert!(layers.stats.history_tokens <= HOT_WINDOW_TOKEN_CAP);
        assert!(layers.stats.hot_window_messages <= 20);
        assert!(layers
            .history
            .last()
            .is_some_and(|message| message.content.starts_with("60:")));
        assert!(layers
            .history
            .first()
            .is_some_and(|message| message.content.starts_with("41:")));
    }

    #[test]
    fn every_ceiling_is_enforced_and_the_question_is_clipped_last() {
        let session = session(0, 50_000);
        let mut messages = Vec::new();
        for seq in 1..=200 {
            messages.push(stored(seq, "user", &"y".repeat(20_000)));
        }
        let hints: Vec<String> = (1..=8)
            .map(|index| format!("[Memory Hint \u{b7} m{index} (user): {}", "h".repeat(400)))
            .collect();
        for ceiling in [16_000, 50_000, 200_000] {
            let layers = build_layers(
                &session,
                &messages,
                "",
                &[],
                &"c".repeat(40_000),
                &hints,
                Some(&"d".repeat(40_000)),
                &"q".repeat(5_000),
                201,
                ceiling,
            );
            assert!(
                layers.stats.total_tokens <= ceiling,
                "ceiling {ceiling} got {}",
                layers.stats.total_tokens
            );
            assert!(layers.prompt.contains("Question:") || layers.stats.question_clipped);
        }
    }

    #[test]
    fn focus_boundary_is_the_first_newest_turn_not_the_current_question() {
        let session = session(2, 50_000);
        let messages = [
            stored(1, "user", "old one"),
            stored(2, "assistant", "old two"),
            stored(3, "user", "new three"),
            stored(4, "user", "current four"),
        ];
        let layers = build_layers(
            &session,
            &messages,
            "",
            &[],
            "anchor",
            &[],
            None,
            "current four",
            4,
            50_000,
        );
        assert_eq!(layers.history.len(), 1);
        assert_eq!(layers.history[0].content, "new three");
        assert_eq!(layers.stats.hot_window_start, 2);
    }

    #[test]
    fn empty_sessions_build_a_valid_tail() {
        let session = session(0, 50_000);
        let layers = build_layers(
            &session,
            &[],
            "",
            &[],
            "Scope: empty",
            &[],
            None,
            "What now?",
            0,
            50_000,
        );
        assert!(layers.history.is_empty());
        assert!(layers.prompt.contains("Question: What now?"));
        assert!(layers.stats.total_tokens > 0);
    }

    #[test]
    fn raw_instrument_tool_trace_is_never_replayed_in_history() {
        let session = session(0, 50_000);
        let messages = [
            stored(1, "user", "earlier"),
            stored(
                2,
                "assistant",
                "instrument: todo_write\n{\"tasks\":[]}\nsystem: All tasks complete.",
            ),
            stored(3, "assistant", "Clean final answer."),
            stored(4, "user", "current"),
        ];
        let layers = build_layers(
            &session,
            &messages,
            "",
            &[],
            "",
            &[],
            None,
            "current",
            4,
            50_000,
        );
        assert_eq!(layers.history.len(), 2);
        assert!(layers
            .history
            .iter()
            .any(|message| message.content == "Clean final answer."));
        assert!(!layers
            .history
            .iter()
            .any(|message| message.content.contains("instrument:")));
    }

    #[test]
    fn culture_extraction_is_deterministic_and_bounded() {
        let messages: Vec<StoredMessage> = (1..=120)
            .map(|seq| {
                stored(
                    seq,
                    if seq % 2 == 0 { "assistant" } else { "user" },
                    &format!(
                        "`DictationSession` FnGraph schema User function target panic 409 \
                         never stub the API. error {seq}"
                    ),
                )
            })
            .collect();
        let json = update_culture("", &messages);
        assert!(json.chars().count() <= MAX_CULTURE_CHARS);
        let notes: CultureNotes = serde_json::from_str(&json).expect("culture JSON");
        assert!(notes
            .entities
            .iter()
            .any(|entity| entity == "DictationSession"));
        assert!(notes.entities.iter().any(|entity| entity == "FnGraph"));
        assert!(notes.entities.iter().any(|entity| entity == "User"));
        assert!(notes.entities.iter().any(|entity| entity == "target"));
        assert!(notes.errors.iter().any(|error| error == "panic"));
        assert!(notes.errors.iter().any(|error| error == "409"));
        assert!(notes
            .directives
            .iter()
            .any(|directive| directive.contains("never")));
        assert!(notes.turn_map.len() <= MAX_CULTURE_ENTRIES);
        assert_eq!(
            json,
            update_culture("", &messages),
            "same turns must produce the same index"
        );
    }

    #[test]
    fn rendered_culture_stays_inside_the_system_budget() {
        let notes = CultureNotes {
            entities: (0..80).map(|index| format!("Entity{index}")).collect(),
            errors: (0..80).map(|index| format!("error{index}")).collect(),
            directives: (0..80)
                .map(|index| format!("never do thing {index}"))
                .collect(),
            turn_map: (1..=80)
                .map(|seq| TurnNote {
                    seq,
                    summary: "a long summary ".repeat(20),
                })
                .collect(),
            summary: Some("summary ".repeat(200)),
        };
        let raw = serde_json::to_string(&notes).expect("culture JSON");
        let (rendered, trimmed) = render_culture_notes(&raw, 500);
        assert!(trimmed);
        assert!(estimate_tokens(&rendered) <= 500);
    }

    #[test]
    fn hints_are_newest_first_deduped_limited_and_never_from_the_hot_window() {
        let messages = [
            stored(1, "user", "DictationSession old decision."),
            stored(2, "assistant", "DictationSession second."),
            stored(3, "user", "DictationSession third."),
            stored(4, "user", "DictationSession fourth."),
            stored(5, "user", "DictationSession fifth."),
            stored(6, "user", "DictationSession sixth."),
            stored(7, "user", "DictationSession seventh."),
            stored(8, "user", "DictationSession in the hot window."),
        ];
        let hints = scan_memory_hints(&messages, 7, "Explain DictationSession", &[], &[], 5);
        assert_eq!(hints.len(), 5);
        assert!(hints[0].contains("m7"));
        assert!(hints[4].contains("m3"));
        assert!(hints.iter().all(|hint| !hint.contains("m8")));
        assert!(hints
            .iter()
            .all(|hint| hint.starts_with("[Memory Hint \u{b7} m")));
        assert!(hints[0].contains("m7 (user)"));
        assert!(!hints[0].contains("session.recall"));

        let limited = scan_memory_hints(&messages, 7, "DictationSession", &[], &[], 0);
        assert!(limited.is_empty());
    }

    #[test]
    fn hints_match_active_ids_and_file_paths_without_duplicate_ids() {
        let mut duplicate = stored(2, "assistant", "target is called here");
        duplicate.id = "am_duplicate".to_owned();
        let messages = [
            stored(1, "user", "DictationSession first"),
            duplicate,
            stored(2, "assistant", "target again"),
            stored(3, "user", "unrelated chatter"),
        ];
        let hints = scan_memory_hints(
            &messages,
            3,
            "anything",
            &["target".to_owned()],
            &["src/dictation.ts".to_owned()],
            5,
        );
        assert_eq!(
            hints.iter().filter(|hint| hint.contains("m2")).count(),
            1,
            "a duplicated seq must produce one hint"
        );
        assert!(hints.iter().any(|hint| hint.contains("m2")));
        assert!(!hints.iter().any(|hint| hint.contains("unrelated")));
    }
}
