//! Watcher profiles, deterministic checks and the bounded read-only LLM wake.
//!
//! The deterministic checks always run first and spend no tokens. When a
//! backend is configured, the same run wakes one plan-mode turn in the
//! watcher's own persistent session and parses its JSON verdict.
//!
//! The implementation is split by responsibility: types/views, deterministic
//! checks, verdict parsing, instructions/tools, persistence, wake/chat, and
//! in-memory countdown presence. Callers keep the same `watchers::*` API.

mod budget;
mod checks;
mod context;
mod coordination;
mod engine;
mod flow_checks;
mod instructions;
mod persistence;
mod planning_checks;
mod presence;
#[cfg(test)]
mod tests;
mod types;
mod util;
mod verdict;
mod views;
mod wake;

#[allow(unused_imports)]
pub use budget::{
    check_watcher_budget, record_watcher_budget, WatcherBudgetDecision, WatcherBudgetPolicy,
    WATCHER_BLOCKED_COUNTER, WATCHER_BUDGET_KEY, WATCHER_RUNS_COUNTER,
};
#[allow(unused_imports)]
pub use checks::{run_checks, verdict_for};
#[allow(unused_imports)]
pub(crate) use coordination::{
    claim_meta, freshness_for_claim, freshness_stop, intent_from_run, watcher_label,
};
#[allow(unused_imports)]
pub use instructions::{
    chat_standing_instructions, resolve_allowed_tools, session_owner, standing_instructions,
};
#[allow(unused_imports)]
pub use persistence::{auto_wake_allowed, record_blocked_wake, store_findings};
#[allow(unused_imports)]
pub use presence::{
    CountdownClaim, CountdownPoll, CountdownView, ReadyClaim, StopView, WatcherPresence,
    COUNTDOWN_POLL_MS, MAX_COUNTDOWN_SECONDS,
};
#[allow(unused_imports)]
pub use types::{
    WatcherEngine, WatcherFinding, WatcherRun, WatcherTrigger, WatcherVerdict, WatcherWakeDeps,
    DEFAULT_WATCHER_TOOLS, DISPATCH_FAILED_KEY, ENGINE_BLOCKED_KEY, MALFORMED_VERDICT_KEY,
    MODEL_UNAVAILABLE_KEY, NO_PROGRESS_KEY, REPEATED_PROMPT_KEY, TURN_FAILED_KEY, TURN_LIMIT_KEY,
};
#[allow(unused_imports)]
pub use verdict::{combine_verdict, merge_findings, parse_verdict};
#[allow(unused_imports)]
pub use views::{profile_view, scope_watcher_view, tools_json, WatcherProfileBody};
#[allow(unused_imports)]
pub use wake::{chat_watcher, wake_watcher};
