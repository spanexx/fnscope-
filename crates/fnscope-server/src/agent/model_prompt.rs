//! Bounded transcript rendering and clipping for the built-in model prompt.
//!
//! Tool calls must stay visible to later steps even when native replay is off;
//! otherwise a Code Mode model cannot see its previous script and repeats it.

use fnscope_agent::TranscriptMessage;

/// Longest rendered transcript kept in the model prompt; oldest text is trimmed first.
pub(super) const MAX_TRANSCRIPT_CHARS: usize = 240_000;
/// Explicit marker prepended when the oldest transcript characters are omitted.
pub(super) const TRANSCRIPT_OMIT_MARKER: &str = "[... earlier transcript omitted ...]\n";
/// Explicit marker appended when the tail of the workspace context is omitted.
pub(super) const CONTEXT_OMIT_MARKER: &str = "\n[... remainder of workspace context omitted ...]";
/// Longest JSON argument preview rendered for one prior assistant tool call.
const MAX_TOOL_CALL_PREVIEW_CHARS: usize = 1_200;

/// Flattens the transcript for providers without native message replay.
///
/// Assistant tool calls are rendered beside their prose with a bounded argument
/// preview so the next step sees the previous script/tool call it already made.
pub(super) fn render_transcript(transcript: &[TranscriptMessage]) -> String {
    let mut out = String::new();
    for message in transcript {
        out.push_str(&format!("{}: {}\n", message.role, message.content));
        for call in &message.tool_calls {
            let args = serde_json::to_string(&call.args).unwrap_or_else(|_| "{}".to_owned());
            out.push_str(&format!(
                "[tool call {} {}] {}\n",
                call.id,
                call.name,
                clip_preview(&args, MAX_TOOL_CALL_PREVIEW_CHARS),
            ));
        }
    }
    out
}

/// Keeps the newest tail of the transcript on a character boundary so the
/// latest user prompt and tool observations are never dropped.
pub(super) fn clip_keep_tail(text: &str, limit: usize) -> String {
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
pub(super) fn clip_keep_head(text: &str, limit: usize) -> String {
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

/// Keeps an argument preview within a character budget on a UTF-8 boundary.
fn clip_preview(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    if limit == 0 {
        return String::new();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}
