//! Summary template, cutoff planning and deterministic fallback checkpoints.

use fnscope_store::{AssistantCompaction, AssistantMessage};

use crate::assistant_memory::estimate_tokens;

/// Longest stored checkpoint summary in characters.
pub const MAX_SUMMARY_CHARS: usize = 16_000;
/// Per-message transcript clip sent to the summarizer.
const TRANSCRIPT_MESSAGE_CHARS: usize = 4_000;
/// Total transcript clip sent to the summarizer.
const TRANSCRIPT_TOTAL_CHARS: usize = 64_000;

/// Structured summary headings required from the model.
pub const SUMMARY_TEMPLATE: &str = r#"You MUST use this format for your response (you may omit sections that aren't applicable). Do not include the <template> tags in your response.
<template>
## Objective
- [one or two brief sentences describing what the user is trying to accomplish]

## Requirements
- [constraints, preferences, requirements, and scope boundaries stated by the user, or "(none)"]

## Decisions
- [decisions already made and why, or "(none)"]

## Work State
Break the objective into smaller goals and report which are completed, which are being worked on, and which are blocked.
### Completed
- [goals that have been completed; otherwise "(none)"]

### Active
- [goals currently being worked on; otherwise "(none)"]

### Blocked
- [anything blocking progress, and why; otherwise "(none)"]

## Next Move
1. [ordered list of next actions, or "(none)"]

## Relevant Files
List the files and directories, other than the current working directory, that another agent would need to open to continue this work. Include at most 15, most important first. Do not list every file that was read or changed. Include paths outside the current working directory when relevant. If none, write "(none)".
- `[file or directory path]`: [brief reason it matters]

## Important Context
- [facts the next agent cannot continue without and cannot easily find on its own; or "(none)"]
</template>"#;

/// Rules that keep summaries terse and grounded.
pub const SUMMARY_RULES: &str = r#"Rules:
- Keep each section concise. Use terse, single-line bullets, not prose paragraphs or nested lists.
- Preserve exact file paths, symbols, commands, error strings, URLs, and identifiers.
- Carry forward only user questions or requests that remain unanswered or require further action.
- Preserve consequential workflow state, including whether changes are uncommitted, committed, pushed, under review, or merged.
- Do not mention the summary process or that context was compacted."#;

/// One planned compaction cutoff over older archived messages.
#[derive(Clone, Debug, Default)]
pub struct CutoffPlan<'a> {
    /// Highest seq replaced by the new checkpoint summary.
    pub through_seq: i64,
    /// Older messages summarized into the checkpoint.
    pub compacted: Vec<&'a AssistantMessage>,
    /// Older messages kept verbatim after the checkpoint.
    pub kept: Vec<&'a AssistantMessage>,
    /// Estimated tokens of `compacted`.
    pub tokens_compacted: usize,
    /// Estimated tokens of `kept`.
    pub tokens_kept: usize,
}

/// Chooses the `through_seq` cutoff keeping the newest older messages within budget.
///
/// At least the oldest new message is compacted when any older message exists, so a
/// manual compaction on a short conversation still produces a checkpoint.
pub fn plan_cutoff<'a>(
    messages: &'a [AssistantMessage],
    focus_seq: i64,
    current_user_seq: i64,
    keep_tokens: i64,
    previous: Option<&AssistantCompaction>,
) -> Option<CutoffPlan<'a>> {
    let mut eligible: Vec<&AssistantMessage> = messages
        .iter()
        .filter(|message| {
            crate::assistant_compaction::compactable_message(message, focus_seq, current_user_seq)
        })
        .collect();
    eligible.sort_by_key(|message| message.seq);
    let previous_seq = previous
        .map(|row| row.through_seq)
        .unwrap_or(focus_seq)
        .max(focus_seq);
    let previous_summary = previous
        .map(|row| row.summary.as_str())
        .filter(|summary| !summary.trim().is_empty());
    let baseline = if previous_summary.is_some() {
        previous_seq
    } else {
        focus_seq
    };
    let new_messages: Vec<&AssistantMessage> = eligible
        .into_iter()
        .filter(|message| message.seq > baseline)
        .collect();
    if new_messages.is_empty() {
        if previous_summary.is_some() {
            return Some(CutoffPlan {
                through_seq: previous_seq,
                ..CutoffPlan::default()
            });
        }
        return None;
    }
    let budget = keep_tokens.max(0) as usize;
    let mut kept_start = new_messages.len();
    let mut used = 0usize;
    while kept_start > 0 {
        let cost = estimate_tokens(&new_messages[kept_start - 1].content);
        if used + cost > budget {
            break;
        }
        used += cost;
        kept_start -= 1;
    }
    if kept_start == 0 {
        kept_start = 1;
    }
    let compacted: Vec<&AssistantMessage> = new_messages[..kept_start].to_vec();
    let kept: Vec<&AssistantMessage> = new_messages[kept_start..].to_vec();
    let tokens_compacted = compacted
        .iter()
        .map(|message| estimate_tokens(&message.content))
        .sum();
    let tokens_kept = kept
        .iter()
        .map(|message| estimate_tokens(&message.content))
        .sum();
    let through_seq = compacted
        .last()
        .map(|message| message.seq)
        .unwrap_or(previous_seq)
        .max(previous_seq);
    Some(CutoffPlan {
        through_seq,
        compacted,
        kept,
        tokens_compacted,
        tokens_kept,
    })
}

/// Builds the system and user prompts for one checkpoint summary request.
pub fn build_summary_prompt(
    previous_summary: Option<&str>,
    compacted: &[&AssistantMessage],
) -> (String, String) {
    let system = "You write a concise structured checkpoint of a local coding conversation. \
        Summarize only what the user and assistant said and did. Do not invent facts.";
    let mut prompt = String::new();
    if let Some(previous) = previous_summary.filter(|text| !text.trim().is_empty()) {
        prompt.push_str(
            "Update the existing checkpoint using the newer conversation below. Preserve previous \
             information unless newer history clearly contradicts, supersedes or resolves it.\n\n",
        );
        prompt.push_str("Existing checkpoint:\n");
        prompt.push_str(previous.trim());
        prompt.push_str("\n\nNewer conversation:\n");
    } else {
        prompt.push_str("Summarize the conversation below into a structured checkpoint.\n\n");
        prompt.push_str("Conversation:\n");
    }
    prompt.push_str(&render_transcript(compacted));
    prompt.push_str("\n\n");
    prompt.push_str(SUMMARY_TEMPLATE);
    prompt.push_str("\n\n");
    prompt.push_str(SUMMARY_RULES);
    prompt.push_str(
        "\n\nDo not continue the task or call tools. Return only the structured summary.",
    );
    (system.to_owned(), prompt)
}

/// Renders older messages as bounded `[User]` / `[Assistant]` transcript lines.
pub fn render_transcript(messages: &[&AssistantMessage]) -> String {
    let mut lines: Vec<String> = messages
        .iter()
        .map(|message| {
            let role = if message.role == "assistant" {
                "Assistant"
            } else {
                "User"
            };
            format!(
                "[{role} #m{}]: {}",
                message.seq,
                clip_chars(message.content.trim(), TRANSCRIPT_MESSAGE_CHARS)
            )
        })
        .collect();
    let mut total = 0usize;
    let mut kept: Vec<String> = Vec::new();
    for line in lines.drain(..).rev() {
        let cost = line.chars().count() + 2;
        if !kept.is_empty() && total + cost > TRANSCRIPT_TOTAL_CHARS {
            break;
        }
        total += cost;
        kept.push(line);
    }
    kept.reverse();
    let omitted = messages.len().saturating_sub(kept.len());
    let mut out = String::new();
    if omitted > 0 {
        out.push_str(&format!(
            "[{omitted} older message(s) omitted from transcript]\n"
        ));
    }
    out.push_str(&kept.join("\n\n"));
    out
}

/// Deterministic fallback used whenever the summarizer fails or returns nothing.
pub fn deterministic_summary(
    previous_summary: Option<&str>,
    compacted: &[&AssistantMessage],
    through_seq: i64,
) -> String {
    if let Some(previous) = previous_summary.filter(|text| !text.trim().is_empty()) {
        if compacted.is_empty() {
            return clip_chars(previous.trim(), MAX_SUMMARY_CHARS);
        }
    }
    let first_user = compacted
        .iter()
        .find(|message| message.role == "user")
        .map(|message| flatten_snippet(&message.content, 240))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "(none)".to_owned());
    let mut requirements: Vec<String> = Vec::new();
    for message in compacted.iter().filter(|message| message.role == "user") {
        let lower = message.content.to_ascii_lowercase();
        if ["always", "never", "must", "don't", "dont", "instead"]
            .iter()
            .any(|marker| lower.contains(marker))
        {
            let snippet = flatten_snippet(&message.content, 180);
            if !snippet.is_empty() && !requirements.contains(&snippet) {
                requirements.push(snippet);
            }
            if requirements.len() >= 4 {
                break;
            }
        }
    }
    if requirements.is_empty() {
        requirements.push("(none)".to_owned());
    }
    let first_seq = compacted
        .first()
        .map(|message| message.seq)
        .unwrap_or(through_seq);
    let last_seq = compacted
        .last()
        .map(|message| message.seq)
        .unwrap_or(through_seq);
    let mut files: Vec<String> = Vec::new();
    for message in compacted {
        for token in backtick_tokens(&message.content) {
            if (token.contains('/') || token.contains('.'))
                && !files.contains(&token)
                && files.len() < 8
            {
                files.push(token);
            }
        }
    }
    let mut out = String::new();
    out.push_str("## Objective\n- ");
    out.push_str(&first_user);
    out.push_str("\n\n## Requirements\n");
    for item in requirements {
        out.push_str("- ");
        out.push_str(&item);
        out.push('\n');
    }
    out.push_str("\n## Decisions\n- (none)\n\n## Work State\n### Completed\n");
    out.push_str(&format!(
        "- Deterministic checkpoint covers #m{first_seq} through #m{last_seq} ({} message(s))\n",
        compacted.len()
    ));
    out.push_str("### Active\n- (none)\n\n### Blocked\n- (none)\n\n## Next Move\n");
    out.push_str("1. Continue from the recent conversation kept below.\n\n");
    out.push_str("## Relevant Files\n");
    if files.is_empty() {
        out.push_str("- (none)\n");
    } else {
        for file in files {
            out.push_str(&format!("- `{file}`: referenced in earlier conversation\n"));
        }
    }
    out.push_str("\n## Important Context\n");
    out.push_str(&format!(
        "- Earlier conversation spans #m{first_seq} through #m{last_seq}.\n"
    ));
    clip_chars(out.trim(), MAX_SUMMARY_CHARS)
}

/// Clips a string to a character budget with an ellipsis marker.
pub fn clip_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut out: String = value.chars().take(limit.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

fn flatten_snippet(text: &str, limit: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    clip_chars(&flat, limit)
}

fn backtick_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            break;
        };
        let token = after[..end].trim();
        if !token.is_empty() && token.chars().count() <= 120 && !token.contains('\n') {
            out.push(token.to_owned());
        }
        rest = &after[end + 1..];
    }
    out
}

#[cfg(test)]
#[path = "summary_tests.rs"]
mod tests;
