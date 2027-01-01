//! Durable watcher intent claims: dedupe keys, scheduling leases and fencing.

use super::watcher_claim_types::*;
use crate::*;
use anyhow::{bail, Result};
use chrono::Duration;
use fnscope_model::WatcherIntent;
use rusqlite::{params, OptionalExtension};

pub use super::watcher_claim_types::{WatcherClaim, WatcherClaimProposal};

impl Store {
    /// Proposes one canonical watcher intent, deduping against active claims.
    pub fn propose_watcher_claim(
        &self,
        project_scope_id: &str,
        intent: &WatcherIntent,
    ) -> Result<WatcherClaimProposal> {
        let connection = self.lock();
        let now = now_utc();
        expire_due(&connection, project_scope_id, &now)?;
        let sql = format!(
            "SELECT {CLAIM_COLUMNS} FROM watcher_claims
             WHERE project_scope_id = ?1 AND intent_key = ?2 AND status IN {ACTIVE}
             LIMIT 1"
        );
        let existing: Option<WatcherClaim> = connection
            .query_row(&sql, params![project_scope_id, intent.key], map_claim)
            .optional()?;
        if let Some(existing) = existing {
            return Ok(WatcherClaimProposal::Duplicate(existing));
        }
        let claim_id = new_assistant_id("wcl");
        let created = stamp(&now);
        connection.execute(
            "INSERT INTO watcher_claims
                 (project_scope_id, claim_id, intent_key, kind, target_id, plan_id, action,
                  prompt, prompt_hash, source_watcher_id, state_fingerprint, priority, status,
                  generation, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'proposed', 1, ?13, ?13)",
            params![
                project_scope_id,
                claim_id,
                intent.key,
                intent.kind,
                intent.target_id,
                intent.plan_id,
                intent.action,
                intent.prompt,
                fnscope_model::prompt_hash(&intent.prompt),
                intent.source_watcher_id,
                intent.observed,
                intent.priority,
                created,
            ],
        )?;
        let claim = load_claim(&connection, project_scope_id, &claim_id)?
            .ok_or_else(|| anyhow::anyhow!("inserted watcher claim disappeared"))?;
        Ok(WatcherClaimProposal::Proposed(claim))
    }

    /// Moves one proposed claim into a timed countdown with an expiry lease.
    pub fn schedule_watcher_claim(
        &self,
        project_scope_id: &str,
        claim_id: &str,
        countdown_seconds: i64,
    ) -> Result<WatcherClaim> {
        let connection = self.lock();
        let now = now_utc();
        expire_due(&connection, project_scope_id, &now)?;
        let total = countdown_seconds.clamp(0, 3600);
        let deadline = now + Duration::seconds(total);
        let expires = deadline + Duration::seconds(120);
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET status = 'scheduled', countdown_seconds = ?3, scheduled_at = ?4,
                 deadline_at = ?5, expires_at = ?6, updated_at = ?4
             WHERE project_scope_id = ?1 AND claim_id = ?2 AND status = 'proposed'",
            params![
                project_scope_id,
                claim_id,
                total,
                stamp(&now),
                stamp(&deadline),
                stamp(&expires),
            ],
        )?;
        if changed == 0 {
            bail!("watcher claim is not proposed or was already scheduled: {claim_id}");
        }
        load_claim(&connection, project_scope_id, claim_id)?
            .ok_or_else(|| anyhow::anyhow!("scheduled watcher claim disappeared"))
    }

    /// Atomically claims the single project execution lease for one scheduled claim.
    pub fn claim_watcher_dispatch(
        &self,
        project_scope_id: &str,
        claim_id: &str,
        generation: i64,
    ) -> Result<Option<WatcherClaim>> {
        let connection = self.lock();
        let now = now_utc();
        expire_due(&connection, project_scope_id, &now)?;
        let Some(claim) = load_claim(&connection, project_scope_id, claim_id)? else {
            return Ok(None);
        };
        if claim.status != "scheduled" || claim.generation != generation {
            return Ok(None);
        }
        let busy: Option<String> = connection
            .query_row(
                "SELECT claim_id FROM watcher_claims
                 WHERE project_scope_id = ?1 AND claim_id <> ?2
                   AND status IN ('dispatching','running') LIMIT 1",
                params![project_scope_id, claim_id],
                |row| row.get(0),
            )
            .optional()?;
        if busy.is_some() {
            return Ok(None);
        }
        let expires = now + Duration::seconds(30);
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET status = 'dispatching', claimed_at = ?3, heartbeat_at = ?3,
                 expires_at = ?4, updated_at = ?3, outcome = NULL
             WHERE project_scope_id = ?1 AND claim_id = ?2
               AND status = 'scheduled' AND generation = ?5",
            params![
                project_scope_id,
                claim_id,
                stamp(&now),
                stamp(&expires),
                generation,
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        load_claim(&connection, project_scope_id, claim_id)
    }

    /// Marks a dispatching claim running and optionally binds the assistant turn id.
    pub fn mark_watcher_claim_running(
        &self,
        project_scope_id: &str,
        claim_id: &str,
        generation: i64,
        turn_id: Option<&str>,
    ) -> Result<bool> {
        let connection = self.lock();
        let now = now_utc();
        let expires = now + Duration::seconds(30);
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET status = 'running', turn_id = COALESCE(?4, turn_id),
                 heartbeat_at = ?3, expires_at = ?5, updated_at = ?3
             WHERE project_scope_id = ?1 AND claim_id = ?2
               AND generation = ?6 AND status = 'dispatching'",
            params![
                project_scope_id,
                claim_id,
                stamp(&now),
                turn_id,
                stamp(&expires),
                generation,
            ],
        )?;
        Ok(changed > 0)
    }

    /// Renews a running claim lease while its assistant turn is still active.
    pub fn heartbeat_watcher_claim(
        &self,
        project_scope_id: &str,
        claim_id: &str,
        generation: i64,
        ttl_seconds: i64,
    ) -> Result<bool> {
        let connection = self.lock();
        let now = now_utc();
        let expires = now + Duration::seconds(ttl_seconds.clamp(5, 300));
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET heartbeat_at = ?3, expires_at = ?4, updated_at = ?3
             WHERE project_scope_id = ?1 AND claim_id = ?2
               AND generation = ?5 AND status = 'running'",
            params![
                project_scope_id,
                claim_id,
                stamp(&now),
                stamp(&expires),
                generation,
            ],
        )?;
        Ok(changed > 0)
    }

    /// Completes a dispatching/running claim with a fenced terminal status.
    pub fn complete_watcher_claim(
        &self,
        project_scope_id: &str,
        claim_id: &str,
        generation: i64,
        status: &str,
        outcome: &str,
    ) -> Result<bool> {
        if !matches!(
            status,
            "done" | "failed" | "cancelled" | "superseded" | "expired"
        ) {
            bail!("invalid terminal watcher claim status: {status}");
        }
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET status = ?4, outcome = ?5, expires_at = NULL, updated_at = ?3
             WHERE project_scope_id = ?1 AND claim_id = ?2
               AND generation = ?6 AND status IN ('dispatching','running')",
            params![
                project_scope_id,
                claim_id,
                stamp(&now_utc()),
                status,
                outcome,
                generation,
            ],
        )?;
        Ok(changed > 0)
    }

    /// Terminalizes one active claim without a generation fence (human cancel/halt).
    pub fn finish_watcher_claim(
        &self,
        project_scope_id: &str,
        claim_id: &str,
        status: &str,
        outcome: &str,
    ) -> Result<bool> {
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET status = ?3, outcome = ?4, expires_at = NULL, updated_at = ?5
             WHERE project_scope_id = ?1 AND claim_id = ?2 AND status IN ('proposed','scheduled','dispatching','running')",
            params![project_scope_id, claim_id, status, outcome, stamp(&now_utc())],
        )?;
        Ok(changed > 0)
    }

    /// Terminalizes active claims owned by one watcher in a project.
    pub fn finish_watcher_claims_for_source(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        status: &str,
        outcome: &str,
    ) -> Result<usize> {
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE watcher_claims
             SET status = ?3, outcome = ?4, expires_at = NULL, updated_at = ?5
             WHERE project_scope_id = ?1 AND source_watcher_id = ?2
               AND status IN ('proposed','scheduled','dispatching','running')",
            params![
                project_scope_id,
                watcher_id,
                status,
                outcome,
                stamp(&now_utc())
            ],
        )?;
        Ok(changed)
    }

    /// Terminalizes every active claim in a project and returns the affected rows.
    pub fn finish_active_watcher_claims(
        &self,
        project_scope_id: &str,
        status: &str,
        outcome: &str,
    ) -> Result<Vec<WatcherClaim>> {
        let connection = self.lock();
        let rows = active_claims(&connection, project_scope_id)?;
        let now = stamp(&now_utc());
        for claim in &rows {
            connection.execute(
                "UPDATE watcher_claims
                 SET status = ?2, outcome = ?3, expires_at = NULL, updated_at = ?4
                 WHERE project_scope_id = ?5 AND claim_id = ?1
                   AND status IN ('proposed','scheduled','dispatching','running')",
                params![claim.claim_id, status, outcome, now, project_scope_id],
            )?;
        }
        Ok(rows)
    }

    /// Expires ets every active claim on server restart and returns them visibly.
    pub fn expire_all_active_watcher_claims(&self, outcome: &str) -> Result<Vec<WatcherClaim>> {
        let connection = self.lock();
        let sql = format!(
            "SELECT {CLAIM_COLUMNS} FROM watcher_claims WHERE status IN {ACTIVE} ORDER BY created_at ASC"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = statement
            .query_map([], map_claim)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let now = stamp(&now_utc());
        for claim in &rows {
            connection.execute(
                "UPDATE watcher_claims
                 SET status = 'expired', outcome = ?2, expires_at = NULL, updated_at = ?3
                 WHERE claim_id = ?1 AND status IN ('proposed','scheduled','dispatching','running')",
                params![claim.claim_id, outcome, now],
            )?;
        }
        Ok(rows)
    }

    /// Counts active claims across every project for daemon status.
    pub fn count_active_watcher_claims(&self) -> Result<usize> {
        let connection = self.lock();
        let sql = format!("SELECT COUNT(*) FROM watcher_claims WHERE status IN {ACTIVE}");
        let count: i64 = connection.query_row(&sql, [], |row| row.get(0))?;
        Ok(count.max(0) as usize)
    }

    /// Lists recent claims for one project, expiring overdue leases first.
    pub fn list_watcher_claims(
        &self,
        project_scope_id: &str,
        limit: usize,
    ) -> Result<Vec<WatcherClaim>> {
        let connection = self.lock();
        expire_due(&connection, project_scope_id, &now_utc())?;
        let limit = limit.clamp(1, 200) as i64;
        let sql = format!(
            "SELECT {CLAIM_COLUMNS} FROM watcher_claims
             WHERE project_scope_id = ?1 ORDER BY created_at DESC, claim_id DESC LIMIT ?2"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(params![project_scope_id, limit], map_claim)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Reads the active claim currently owned by one watcher, if any.
    pub fn active_watcher_claim_for_source(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
    ) -> Result<Option<WatcherClaim>> {
        let connection = self.lock();
        expire_due(&connection, project_scope_id, &now_utc())?;
        let sql = format!(
            "SELECT {CLAIM_COLUMNS} FROM watcher_claims
             WHERE project_scope_id = ?1 AND source_watcher_id = ?2
               AND status IN {ACTIVE} LIMIT 1"
        );
        Ok(connection
            .query_row(&sql, params![project_scope_id, watcher_id], map_claim)
            .optional()?)
    }
}
