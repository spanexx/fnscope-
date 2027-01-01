//! Durable watcher claim types, row mapping and lease-expiry helpers.

use crate::*;
use anyhow::Result;
use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};

/// One durable auto-continue claim owned by a watcher intent.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherClaim {
    /// Canonical project root that owns the claim.
    pub project_scope_id: String,
    /// Stable `wcl_<hex>` claim id.
    pub claim_id: String,
    /// Canonical intent key used for active-intent dedupe.
    pub intent_key: String,
    /// patch, goal-coverage, plan or freeform.
    pub kind: String,
    /// Target patch/area/plan id.
    pub target_id: String,
    /// Owning plan id when scoped.
    pub plan_id: String,
    /// Action hint for the coalesced prompt.
    pub action: String,
    /// Prompt to dispatch when the claim is fresh.
    pub prompt: String,
    /// Stable hash of the normalized prompt.
    pub prompt_hash: String,
    /// Watcher profile that currently owns the claim.
    pub source_watcher_id: String,
    /// State fingerprint captured at proposal time.
    pub state_fingerprint: String,
    /// Coalescing priority (higher wins).
    pub priority: i32,
    /// proposed, scheduled, dispatching, running or terminal status.
    pub status: String,
    /// Monotonic fencing generation.
    pub generation: i64,
    /// Configured countdown seconds once scheduled.
    pub countdown_seconds: Option<i64>,
    /// Instant the claim was scheduled.
    pub scheduled_at: Option<String>,
    /// Instant the countdown expires.
    pub deadline_at: Option<String>,
    /// Instant dispatch claimed the project lease.
    pub claimed_at: Option<String>,
    /// Last heartbeat instant.
    pub heartbeat_at: Option<String>,
    /// Lease expiry instant.
    pub expires_at: Option<String>,
    /// Bound assistant turn id once running.
    pub turn_id: Option<String>,
    /// Terminal outcome/explanation.
    pub outcome: Option<String>,
    /// Creation instant.
    pub created_at: String,
    /// Last update instant.
    pub updated_at: String,
}

/// Result of proposing one canonical watcher intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherClaimProposal {
    /// No active claim existed; the new claim is returned.
    Proposed(WatcherClaim),
    /// Another active claim already owns this intent key.
    Duplicate(WatcherClaim),
}

pub(crate) const CLAIM_COLUMNS: &str = "project_scope_id, claim_id, intent_key, kind, target_id, plan_id, action, prompt, prompt_hash, source_watcher_id, state_fingerprint, priority, status, generation, countdown_seconds, scheduled_at, deadline_at, claimed_at, heartbeat_at, expires_at, turn_id, outcome, created_at, updated_at";
pub(crate) const ACTIVE: &str = "('proposed','scheduled','dispatching','running')";

pub(crate) fn now_utc() -> DateTime<Utc> {
    Utc::now()
}

pub(crate) fn stamp(at: &DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub(crate) fn parse_stamp(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|value| value.with_timezone(&Utc))
}

pub(crate) fn map_claim(row: &rusqlite::Row<'_>) -> rusqlite::Result<WatcherClaim> {
    Ok(WatcherClaim {
        project_scope_id: row.get(0)?,
        claim_id: row.get(1)?,
        intent_key: row.get(2)?,
        kind: row.get(3)?,
        target_id: row.get(4)?,
        plan_id: row.get(5)?,
        action: row.get(6)?,
        prompt: row.get(7)?,
        prompt_hash: row.get(8)?,
        source_watcher_id: row.get(9)?,
        state_fingerprint: row.get(10)?,
        priority: row.get(11)?,
        status: row.get(12)?,
        generation: row.get(13)?,
        countdown_seconds: row.get(14)?,
        scheduled_at: row.get(15)?,
        deadline_at: row.get(16)?,
        claimed_at: row.get(17)?,
        heartbeat_at: row.get(18)?,
        expires_at: row.get(19)?,
        turn_id: row.get(20)?,
        outcome: row.get(21)?,
        created_at: row.get(22)?,
        updated_at: row.get(23)?,
    })
}

pub(crate) fn load_claim(
    connection: &Connection,
    project_scope_id: &str,
    claim_id: &str,
) -> Result<Option<WatcherClaim>> {
    let sql = format!(
        "SELECT {CLAIM_COLUMNS} FROM watcher_claims WHERE project_scope_id = ?1 AND claim_id = ?2"
    );
    Ok(connection
        .query_row(&sql, params![project_scope_id, claim_id], map_claim)
        .optional()?)
}

pub(crate) fn active_claims(
    connection: &Connection,
    project_scope_id: &str,
) -> Result<Vec<WatcherClaim>> {
    let sql = format!(
        "SELECT {CLAIM_COLUMNS} FROM watcher_claims WHERE project_scope_id = ?1 AND status IN {ACTIVE} ORDER BY created_at ASC, claim_id ASC"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([project_scope_id], map_claim)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub(crate) fn expire_due(
    connection: &Connection,
    project_scope_id: &str,
    now: &DateTime<Utc>,
) -> Result<usize> {
    let mut expired = 0;
    for claim in active_claims(connection, project_scope_id)? {
        let Some(expires_at) = claim.expires_at.as_deref().and_then(parse_stamp) else {
            continue;
        };
        if expires_at > *now {
            continue;
        }
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET status = 'expired', outcome = COALESCE(outcome, 'lease expired'), updated_at = ?3
             WHERE project_scope_id = ?1 AND claim_id = ?2 AND status IN ('proposed','scheduled','dispatching','running')",
            params![project_scope_id, claim.claim_id, stamp(now)],
        )?;
        expired += changed;
    }
    Ok(expired)
}
