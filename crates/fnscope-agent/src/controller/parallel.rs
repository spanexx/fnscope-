//! Bounded concurrent execution for independent read-only tool calls.
//!
//! Concurrency here is an optimization, never a semantic change: only calls
//! that are pure backend reads, permission-allowed, executable and valid may
//! share a segment, workers only run the handler, and every event plus every
//! observation stays on the main thread in provider order.

use crate::permission::{Effect, PermissionGate};
use crate::tool::{ToolObservation, ToolOrigin, ToolRegistry};
use crate::tools::{validate_arguments, ToolCall, ToolResult};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Pure backend reads that never mutate the graph, blueprint, files or UI.
///
/// This is deliberately a whitelist: unknown names, MCP tools and every
/// mutating or control tool stay serial even when a handler happens to be
/// read-only, because the controller cannot know that from the name alone.
const PARALLEL_SAFE: &[&str] = &[
    "workspace.read_file",
    "workspace.search_file",
    "workspace.list_dir",
    "workspace.searchFunctions",
    "workspace.getFunction",
    "workspace.traceSymbol",
    "workspace.checkBlueprint",
    "blueprint.listSchemas",
    "blueprint.listDrafts",
    "blueprint.getDraft",
    "blueprint.getSchema",
];

/// True only for the conservative read-only allowlist above.
pub(super) fn is_parallel_safe(name: &str) -> bool {
    PARALLEL_SAFE.contains(&name)
}

/// Whether one call may join a concurrent segment.
///
/// Anything that is not a known backend read with an `Allow` decision and
/// valid arguments falls back to the serial loop, which owns permission
/// prompts, denials and validation feedback.
pub(super) fn can_run_concurrently(
    call: &ToolCall,
    registry: &ToolRegistry,
    gate: &dyn PermissionGate,
) -> bool {
    if !is_parallel_safe(&call.name) {
        return false;
    }
    let backend = registry.origin(&call.name) == Some(ToolOrigin::Backend);
    if !backend || !registry.is_executable(&call.name) {
        return false;
    }
    if gate.check(call) != Effect::Allow {
        return false;
    }
    registry
        .spec(&call.name)
        .is_some_and(|spec| validate_arguments(spec, &call.args).is_ok())
}

/// Worker ceiling for one segment.
///
/// Four workers already hide the store-lock latency of a read batch; more
/// threads would only contend on the same locks.
pub(super) fn worker_cap(calls: usize) -> usize {
    let available = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1);
    calls.max(1).min(available.max(1)).min(4)
}

/// Runs one segment of read-only calls on bounded workers.
///
/// Returns one observation per call in the original order. A spawn failure
/// never aborts the step: the main thread drains the rest inline after the
/// spawned workers finish.
pub(super) fn execute_read_only(
    registry: &ToolRegistry,
    calls: &[ToolCall],
    scope_id: &str,
) -> Vec<ToolObservation> {
    debug_assert!(calls.iter().all(|call| is_parallel_safe(&call.name)));
    let slots: Vec<Mutex<Option<(ToolResult, Duration)>>> =
        calls.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    // The calling thread is one worker too, so spawn one fewer than the cap.
    let helpers = worker_cap(calls.len()).saturating_sub(1);
    std::thread::scope(|scope| {
        for _ in 0..helpers {
            let worker = || drain(&next, &slots, registry, calls);
            if std::thread::Builder::new()
                .name("fnscope-tool".to_owned())
                .spawn_scoped(scope, worker)
                .is_err()
            {
                // No panic on a refused thread: the main thread still drains
                // every index exactly once.
                break;
            }
        }
        drain(&next, &slots, registry, calls);
    });
    calls
        .iter()
        .zip(slots)
        .map(|(call, slot)| {
            let (result, duration) = slot
                .into_inner()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .expect("the scope drains every call before joining");
            ToolObservation::from_result_in_scope(
                call,
                result,
                duration,
                ToolOrigin::Backend,
                scope_id,
            )
        })
        .collect()
}

/// Pulls indices until the segment is drained; each index runs exactly once.
fn drain(
    next: &AtomicUsize,
    slots: &[Mutex<Option<(ToolResult, Duration)>>],
    registry: &ToolRegistry,
    calls: &[ToolCall],
) {
    loop {
        let index = next.fetch_add(1, Ordering::SeqCst);
        if index >= calls.len() {
            return;
        }
        let started = Instant::now();
        let result = registry.execute(&calls[index]);
        let duration = started.elapsed();
        let mut slot = slots[index]
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = Some((result, duration));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_allowlist_is_whitelist_only() {
        for safe in [
            "workspace.read_file",
            "workspace.search_file",
            "workspace.list_dir",
            "workspace.searchFunctions",
            "workspace.getFunction",
            "workspace.traceSymbol",
            "workspace.checkBlueprint",
            "blueprint.listSchemas",
            "blueprint.listDrafts",
            "blueprint.getDraft",
            "blueprint.getSchema",
        ] {
            assert!(is_parallel_safe(safe), "{safe}");
        }
        for unsafe_name in [
            "task",
            "todo_write",
            "tools.discover",
            "flow.run",
            "workspace.invokeFn",
            "workspace.generateCode",
            "workspace.write_file",
            "workspace.patch_file",
            "workspace.scanProject",
            "workspace.setFocus",
            "workspace.clearFocus",
            "workspace.delete_temp_file",
            "terminal.run",
            "terminal.read",
            "blueprint.upsertSchema",
            "blueprint.deleteDraft",
            "ui.switchView",
            "app.navigate",
            "mcp.some_read",
            "unknown.tool",
        ] {
            assert!(!is_parallel_safe(unsafe_name), "{unsafe_name}");
        }
    }

    #[test]
    fn the_worker_cap_is_bounded() {
        assert_eq!(worker_cap(0), 1);
        assert!(worker_cap(2) <= 2);
        assert!(worker_cap(64) <= 4);
    }
}
