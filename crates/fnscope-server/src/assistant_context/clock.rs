//! Read-only clock and work-receipt section for the prompt context.

use std::path::Path;

use fnscope_store::{ClockSnapshot, Store};

/// Resolves the canonical project key used by receipts and counters.
pub(crate) fn project_clock_key(root: &Path) -> String {
    fnscope_store::canonical_root(root).unwrap_or_else(|_| {
        root.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_owned()
    })
}

/// Renders one bounded clock/receipts section for prompts; empty when unavailable.
pub(super) fn clock_section(store: &Store, root: &Path) -> String {
    let key = project_clock_key(root);
    let Ok(snapshot) = store.clock_snapshot(&key) else {
        return String::new();
    };
    render_snapshot(&snapshot)
}

/// Formats a snapshot as plain prompt lines without exposing receipt payloads.
pub(crate) fn render_snapshot(snapshot: &ClockSnapshot) -> String {
    let mut out = String::from("Clock and work receipts (read-only):\n");
    out.push_str(&format!(
        "- now: {} (local {} {})\n",
        snapshot.now, snapshot.local_time, snapshot.timezone_offset
    ));
    if snapshot.receipts.is_empty() {
        out.push_str("- receipts: none recorded yet\n");
    } else {
        for receipt in &snapshot.receipts {
            let actor = receipt
                .actor
                .as_deref()
                .filter(|value| !value.trim().is_empty())
                .map(|value| format!(" by {value}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "- {}: {}s ago{} - {}\n",
                receipt.kind, receipt.age_seconds, actor, receipt.summary
            ));
        }
    }
    let counters = snapshot
        .counters
        .iter()
        .map(|counter| format!("{}={}", counter.counter_key, counter.value))
        .collect::<Vec<_>>()
        .join(", ");
    if !counters.is_empty() {
        out.push_str(&format!("- counters: {counters}\n"));
    }
    let global = snapshot
        .global_counters
        .iter()
        .map(|counter| format!("{}={}", counter.counter_key, counter.value))
        .collect::<Vec<_>>()
        .join(", ");
    if !global.is_empty() && global != counters {
        out.push_str(&format!("- global counters: {global}\n"));
    }
    out.trim_end().to_owned()
}
