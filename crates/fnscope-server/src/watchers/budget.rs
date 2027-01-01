//! Watcher cadence and token-budget enforcement over the Wave 1 receipt/counter ledger.

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use fnscope_store::{Store, RECEIPT_LAST_WATCHER_NUDGE};

/// Key recorded on fail-closed budget/cadence blocks.
pub const WATCHER_BUDGET_KEY: &str = "watcher-budget";
/// Cadence counter incremented for each allowed watcher model wake.
pub const WATCHER_RUNS_COUNTER: &str = "watcher.runs";
/// Cadence counter incremented for each watcher wake refused by budget/cadence.
pub const WATCHER_BLOCKED_COUNTER: &str = "watcher.blocked";
/// Default maximum watcher model wakes per project per rolling hour.
pub const DEFAULT_MAX_RUNS_PER_HOUR: i64 = 20;
/// Default minimum seconds between two automatic wakes for one watcher.
pub const DEFAULT_MIN_INTERVAL_SECONDS: i64 = 30;
/// Default maximum watcher model wakes across all projects per rolling hour.
pub const DEFAULT_GLOBAL_MAX_RUNS_PER_HOUR: i64 = 60;

/// Deployment policy for watcher cadence and hourly model-run budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatcherBudgetPolicy {
    /// Maximum automatic watcher wakes per project per rolling hour.
    pub max_runs_per_hour: i64,
    /// Minimum seconds between automatic wakes for one watcher.
    pub min_interval_seconds: i64,
    /// Maximum automatic watcher wakes across all projects per rolling hour.
    pub global_max_runs_per_hour: i64,
}

impl Default for WatcherBudgetPolicy {
    fn default() -> Self {
        Self {
            max_runs_per_hour: DEFAULT_MAX_RUNS_PER_HOUR,
            min_interval_seconds: DEFAULT_MIN_INTERVAL_SECONDS,
            global_max_runs_per_hour: DEFAULT_GLOBAL_MAX_RUNS_PER_HOUR,
        }
    }
}

impl WatcherBudgetPolicy {
    /// Reads policy overrides from the current process environment.
    pub fn from_env() -> Self {
        Self::resolve(|name| std::env::var(name).ok())
    }

    /// Pure resolver used by tests without mutating process environment.
    pub fn resolve(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let mut policy = Self::default();
        if let Some(value) = lookup("FNSCOPE_WATCHER_MAX_RUNS_PER_HOUR")
            .and_then(|text| text.trim().parse::<i64>().ok())
        {
            policy.max_runs_per_hour = value.clamp(1, 10_000);
        }
        if let Some(value) = lookup("FNSCOPE_WATCHER_MIN_INTERVAL_SECS")
            .and_then(|text| text.trim().parse::<i64>().ok())
        {
            policy.min_interval_seconds = value.clamp(0, 86_400);
        }
        if let Some(value) = lookup("FNSCOPE_WATCHER_GLOBAL_MAX_RUNS_PER_HOUR")
            .and_then(|text| text.trim().parse::<i64>().ok())
        {
            policy.global_max_runs_per_hour = value.clamp(1, 100_000);
        }
        policy
    }
}

/// Outcome of checking the watcher budget/cadence before a model wake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherBudgetDecision {
    /// Wake is allowed and should be counted.
    Allowed,
    /// Wake is refused; the caller records a fail-closed blocked finding.
    Denied {
        /// Stable finding key (`watcher-budget`).
        key: &'static str,
        /// Short finding title.
        title: &'static str,
        /// Human-readable reason naming the exceeded limit.
        rationale: String,
    },
}

/// Counts receipts in the rolling hour and newest per-watcher receipt instant.
fn recent_nudges(
    store: &Store,
    scope_key: Option<&str>,
    watcher_id: Option<&str>,
    now: DateTime<Utc>,
) -> Result<(usize, Option<DateTime<Utc>>)> {
    let cutoff = now - Duration::hours(1);
    let actor = watcher_id.map(|id| format!("watcher:{id}"));
    let rows = store.list_work_receipts(scope_key, Some(RECEIPT_LAST_WATCHER_NUDGE), 500)?;
    let mut count = 0usize;
    let mut latest: Option<DateTime<Utc>> = None;
    for row in rows {
        let Ok(stamp) = DateTime::parse_from_rfc3339(&row.created_at) else {
            continue;
        };
        let stamp = stamp.with_timezone(&Utc);
        if stamp < cutoff {
            continue;
        }
        count += 1;
        if actor
            .as_deref()
            .map(|expected| row.actor.as_deref() == Some(expected))
            .unwrap_or(true)
            && latest.map(|current| stamp > current).unwrap_or(true)
        {
            latest = Some(stamp);
        }
    }
    Ok((count, latest))
}

/// Checks rolling-hour project/global budgets and per-watcher cadence cooldown.
pub fn check_watcher_budget(
    store: &Store,
    scope_key: &str,
    watcher_id: &str,
    policy: &WatcherBudgetPolicy,
    now: DateTime<Utc>,
) -> Result<WatcherBudgetDecision> {
    let (project_runs, latest) = recent_nudges(store, Some(scope_key), Some(watcher_id), now)?;
    if project_runs as i64 >= policy.max_runs_per_hour {
        return Ok(WatcherBudgetDecision::Denied {
            key: WATCHER_BUDGET_KEY,
            title: "Watcher hourly budget exhausted",
            rationale: format!(
                "Project watcher budget reached {} run(s) in the last hour (limit {}); automatic wakes are paused until the rolling window frees capacity.",
                project_runs, policy.max_runs_per_hour
            ),
        });
    }
    let (global_runs, _) = recent_nudges(store, None, None, now)?;
    if global_runs as i64 >= policy.global_max_runs_per_hour {
        return Ok(WatcherBudgetDecision::Denied {
            key: WATCHER_BUDGET_KEY,
            title: "Global watcher hourly budget exhausted",
            rationale: format!(
                "Global watcher budget reached {} run(s) in the last hour (limit {}); automatic wakes are paused until the rolling window frees capacity.",
                global_runs, policy.global_max_runs_per_hour
            ),
        });
    }
    if let Some(last) = latest {
        let elapsed = (now - last).num_seconds().max(0);
        if elapsed < policy.min_interval_seconds {
            return Ok(WatcherBudgetDecision::Denied {
                key: WATCHER_BUDGET_KEY,
                title: "Watcher cadence cooldown active",
                rationale: format!(
                    "Watcher `{watcher_id}` ran {elapsed}s ago; cadence requires at least {}s between automatic wakes.",
                    policy.min_interval_seconds
                ),
            });
        }
    }
    Ok(WatcherBudgetDecision::Allowed)
}

/// Updates cadence counters for one allowed or blocked watcher wake.
pub fn record_watcher_budget(store: &Store, scope_key: &str, allowed: bool) -> Result<()> {
    let counter = if allowed {
        WATCHER_RUNS_COUNTER
    } else {
        WATCHER_BLOCKED_COUNTER
    };
    store.increment_cadence_counter(scope_key, counter, 1)?;
    store.increment_cadence_counter("", counter, 1)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_store(label: &str) -> (PathBuf, Store) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fnscope-watcher-budget-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = Store::open(dir.join("fnscope.db")).expect("store");
        (dir, store)
    }

    #[test]
    fn policy_resolves_env_overrides_with_bounds() {
        let policy = WatcherBudgetPolicy::resolve(|name| match name {
            "FNSCOPE_WATCHER_MAX_RUNS_PER_HOUR" => Some("0".to_owned()),
            "FNSCOPE_WATCHER_MIN_INTERVAL_SECS" => Some("999999".to_owned()),
            "FNSCOPE_WATCHER_GLOBAL_MAX_RUNS_PER_HOUR" => Some("bad".to_owned()),
            _ => None,
        });
        assert_eq!(policy.max_runs_per_hour, 1);
        assert_eq!(policy.min_interval_seconds, 86_400);
        assert_eq!(
            policy.global_max_runs_per_hour,
            DEFAULT_GLOBAL_MAX_RUNS_PER_HOUR
        );
    }

    #[test]
    fn hourly_budget_and_cadence_cooldown_deny_with_reasons_and_counters() {
        let (dir, store) = temp_store("limits");
        let now = Utc::now();
        store
            .append_work_receipt(
                "/project",
                RECEIPT_LAST_WATCHER_NUDGE,
                Some("watcher:wat_1"),
                "nudge",
                &serde_json::json!({ "watcherId": "wat_1" }),
            )
            .expect("receipt");
        let project_policy = WatcherBudgetPolicy {
            max_runs_per_hour: 1,
            min_interval_seconds: 0,
            global_max_runs_per_hour: 10,
        };
        let denied =
            check_watcher_budget(&store, "/project", "wat_1", &project_policy, now).expect("check");
        match denied {
            WatcherBudgetDecision::Denied { key, rationale, .. } => {
                assert_eq!(key, WATCHER_BUDGET_KEY);
                assert!(rationale.contains("limit 1"));
            }
            other => panic!("expected budget denial: {other:?}"),
        }
        let cadence_policy = WatcherBudgetPolicy {
            max_runs_per_hour: 10,
            min_interval_seconds: 60,
            global_max_runs_per_hour: 10,
        };
        match check_watcher_budget(&store, "/project", "wat_1", &cadence_policy, now)
            .expect("check")
        {
            WatcherBudgetDecision::Denied { rationale, .. } => {
                assert!(rationale.contains("cadence requires at least 60s"));
            }
            other => panic!("expected cadence denial: {other:?}"),
        }
        let global_policy = WatcherBudgetPolicy {
            max_runs_per_hour: 10,
            min_interval_seconds: 0,
            global_max_runs_per_hour: 1,
        };
        assert!(matches!(
            check_watcher_budget(&store, "/other", "wat_2", &global_policy, now).expect("check"),
            WatcherBudgetDecision::Denied { .. }
        ));
        record_watcher_budget(&store, "/project", true).expect("count allowed");
        record_watcher_budget(&store, "/project", false).expect("count blocked");
        assert_eq!(
            store
                .get_cadence_counter("/project", WATCHER_RUNS_COUNTER)
                .expect("counter")
                .map(|counter| counter.value),
            Some(1)
        );
        assert_eq!(
            store
                .get_cadence_counter("", WATCHER_BLOCKED_COUNTER)
                .expect("counter")
                .map(|counter| counter.value),
            Some(1)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn fresh_scope_is_allowed() {
        let (dir, store) = temp_store("allow");
        let decision = check_watcher_budget(
            &store,
            "/fresh",
            "wat_1",
            &WatcherBudgetPolicy::default(),
            Utc::now(),
        )
        .expect("check");
        assert_eq!(decision, WatcherBudgetDecision::Allowed);
        let _ = std::fs::remove_dir_all(dir);
    }
}
