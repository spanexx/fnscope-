//! Black-box step-limit watcher: classifier, wait registry and Continue route.
//!
//! Boundary contract:
//! - Input: a pure `StepLimitReport` at a soft boundary plus a scope identity.
//! - Output: `StepLimitDecision` (Continue/AskUser/Stop); AskUser arms exactly
//!   one wait slot that the Continue route signals.
//! - Errors: classifier failures/timeouts/malformed replies fail closed to
//!   AskUser; missing or already-consumed waiters answer 404/409 at the route.
//! - Side effects: one bounded classifier backend call, one trace row, one
//!   cancel-aware Condvar wait; no store mutation beyond tracing.
//! - Non-goals: auto-continuing past the hard cap, cancelling a synchronous
//!   provider call, or resuming a fresh transcript after a pause.
//!
//! The watcher is constructed only for built-in main assistant turns; read-only,
//! annotation, child and delegated sub-agent scopes keep the unchanged loop.

mod classifier;
mod registry;
#[cfg(test)]
mod tests;
mod watcher;

pub use classifier::{build_prompt, classifier_system, CLASSIFIER_SYSTEM};
pub use registry::{SignalledWait, StepLimitRegistry, WaitKey, WaitOutcome, WaitSlot};
pub use watcher::{StepLimitWatcher, DEFAULT_CLASSIFIER_TIMEOUT, DEFAULT_WAIT_TIMEOUT};

/// Builds the watcher only for built-in main assistant turns.
///
/// Read-only, annotation and child/delegated scopes (`sN.k`) keep the legacy
/// bounded loop, so a child cannot pause a parent turn or show a Continue card
/// in a scope the user is not driving.
pub fn watcher_for_turn(
    backend: std::sync::Arc<dyn crate::assistant::AssistantBackend>,
    tracer: Option<std::sync::Arc<crate::agent::trace::Tracer>>,
    project_key: String,
    session_id: String,
    scope_id: String,
    turn_id: Option<String>,
    builtin_main: bool,
) -> Option<StepLimitWatcher> {
    builtin_main
        .then(|| StepLimitWatcher::new(backend, tracer, project_key, session_id, scope_id, turn_id))
}
