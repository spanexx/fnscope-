//! Watcher standing instructions, owner keys and fail-closed tool allowlists.

use super::types::{DEFAULT_WATCHER_TOOLS, NO_TOOLS_SENTINEL};
use fnscope_store::WatcherProfile;

/// Ambient system block carrying the watcher role, standing instructions and output contract.
pub fn standing_instructions(profile: &WatcherProfile) -> String {
    let name = if profile.name.trim().is_empty() {
        "Watcher"
    } else {
        profile.name.trim()
    };
    let body = if profile.instructions.trim().is_empty() {
        "No extra standing instructions were configured."
    } else {
        profile.instructions.trim()
    };
    format!(
        "## Watch supervisor role\n\n\
         You are the read-only watcher `{name}`. You run between Project Conductor turns, after the \
         main session sealed cleanly. Inspect the project with your allowed read-only tools and \
         judge whether the work should continue, be nudged, halt or is complete. You cannot edit \
         files, schemas, drafts, goals, plans or annotations; never claim to have changed anything.\n\n\
         Standing instructions:\n{body}\n\n\
         ## Verdict response contract\n\n\
         End your turn with exactly one JSON object and no extra prose:\n\
         {{\"verdict\":\"continue|nudge|halt|complete\",\"rationale\":\"one concise reason\",\
         \"nextPrompt\":\"only when the Project Conductor should act next; omit for complete or audit-only\",\
         \"findings\":[{{\"key\":\"stable-short-key\",\"severity\":\"error|warn|info\",\
         \"title\":\"short headline\",\"detail\":\"what to fix\"}}]}}\n\
         Use `continue` when the goal still needs work and the Project Conductor should keep going, \
         `nudge` when the human should review and stage a prompt, `halt` when something blocks \
         progress, and `complete` when the goal is satisfied. Repeat still-open findings so they \
         stay open; omit findings that are fixed. A malformed answer halts automatically."
    )
}

/// Ambient system block for direct human chat: same read-only watcher identity, no verdict.
pub fn chat_standing_instructions(profile: &WatcherProfile) -> String {
    let name = if profile.name.trim().is_empty() {
        "Watcher"
    } else {
        profile.name.trim()
    };
    let body = if profile.instructions.trim().is_empty() {
        "No extra standing instructions were configured."
    } else {
        profile.instructions.trim()
    };
    format!(
        "## Watcher chat role\n\n\
         You are the read-only watcher `{name}`. The human is messaging you directly in your \
         own persistent watcher session. Answer their question helpfully; use your allowed \
         read-only tools when you need to inspect the project. You cannot edit files, schemas, \
         drafts, goals, plans or annotations; never claim to have changed anything.\n\n\
         Do not return a JSON verdict unless the human explicitly asks for one; reply in prose.\n\n\
         Standing instructions:\n{body}"
    )
}

/// Profile tool names with fail-closed defaults: bad JSON falls back to the read-only set,
/// and an explicitly empty list denies every tool instead of admitting the whole catalog.
pub fn resolve_allowed_tools(profile: &WatcherProfile) -> Vec<String> {
    match serde_json::from_str::<Vec<String>>(profile.allowed_tools_json.trim()) {
        Ok(list) => {
            let mut out: Vec<String> = Vec::new();
            for entry in list {
                let name = entry.trim();
                if name.is_empty() || out.iter().any(|existing| existing == name) {
                    continue;
                }
                out.push(name.to_owned());
            }
            if out.is_empty() {
                vec![NO_TOOLS_SENTINEL.to_owned()]
            } else {
                out
            }
        }
        Err(_) => DEFAULT_WATCHER_TOOLS
            .iter()
            .map(|tool| (*tool).to_owned())
            .collect(),
    }
}

/// Owner key of one watcher's persistent assistant session in a project.
pub fn session_owner(watcher_id: &str) -> String {
    format!("watcher:{}", watcher_id.trim())
}
