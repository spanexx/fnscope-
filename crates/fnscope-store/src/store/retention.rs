//! Automatic retention for derived ledgers and diagnostic history.
//!
//! User-visible assistant conversation history is never pruned here. Retention
//! only bounds hidden/receipt ledgers, terminal work records, stale enrichment
//! cache rows and old diagnostic traces/events.

use crate::Store;
use anyhow::Result;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use rusqlite::{params, Connection};

pub use super::retention_types::{RetentionPolicy, RetentionReport};

const TERMINAL_CLAIM_STATUSES: &str = "('done','failed','cancelled','superseded','expired')";
const TERMINAL_WAIT_STATUSES: &str = "('fired','cancelled','failed','expired')";
const TERMINAL_QUESTION_STATUSES: &str = "('answered','rejected','superseded')";
const TERMINAL_SESSION_STATUSES: &str = "('closed','cancelled','completed','failed')";
const TERMINAL_ASSIGNMENT_STATUSES: &str = "('completed','failed','closed','cancelled')";

fn cutoff_text(now: DateTime<Utc>, days: i64) -> String {
    (now - ChronoDuration::days(days.max(0))).to_rfc3339()
}

fn delete_old(connection: &Connection, sql: &str, cutoff: &str) -> Result<usize> {
    Ok(connection.execute(sql, [cutoff])?)
}

impl Store {
    /// Applies default retention and reclaims a bounded number of free pages.
    pub fn apply_retention(&self) -> Result<RetentionReport> {
        self.apply_retention_at(Utc::now())
    }

    /// Applies default retention at a supplied instant, for deterministic tests.
    pub fn apply_retention_at(&self, now: DateTime<Utc>) -> Result<RetentionReport> {
        self.apply_retention_with(&RetentionPolicy::default(), now)
    }

    /// Applies a caller-supplied retention policy at a supplied instant.
    pub fn apply_retention_with(
        &self,
        policy: &RetentionPolicy,
        now: DateTime<Utc>,
    ) -> Result<RetentionReport> {
        let mut connection = self.lock();
        let mut report = RetentionReport::default();
        {
            let transaction = connection.transaction()?;
            let tx = &transaction;

            let receipts_cutoff = cutoff_text(now, policy.receipts_max_age_days);
            report.receipts_deleted += delete_old(
                tx,
                "DELETE FROM work_receipts WHERE julianday(created_at) < julianday(?1)",
                &receipts_cutoff,
            )?;
            report.receipts_deleted += tx.execute(
                "DELETE FROM work_receipts WHERE id IN (
                    SELECT id FROM (
                        SELECT id, ROW_NUMBER() OVER (
                            PARTITION BY project_scope_id
                            ORDER BY created_at DESC, id DESC
                        ) AS rn FROM work_receipts
                    ) WHERE rn > ?1
                )",
                params![policy.receipts_per_scope_limit as i64],
            )?;

            let claims_cutoff = cutoff_text(now, policy.terminal_claims_max_age_days);
            report.watcher_claims_deleted += delete_old(
                tx,
                &format!(
                    "DELETE FROM watcher_claims
                     WHERE status IN {TERMINAL_CLAIM_STATUSES}
                       AND julianday(updated_at) < julianday(?1)"
                ),
                &claims_cutoff,
            )?;
            report.watcher_claims_deleted += tx.execute(
                &format!(
                    "DELETE FROM watcher_claims WHERE claim_id IN (
                        SELECT claim_id FROM (
                            SELECT claim_id, ROW_NUMBER() OVER (
                                PARTITION BY project_scope_id
                                ORDER BY updated_at DESC, claim_id DESC
                            ) AS rn FROM watcher_claims
                            WHERE status IN {TERMINAL_CLAIM_STATUSES}
                        ) WHERE rn > ?1
                    )"
                ),
                params![policy.terminal_claims_per_scope_limit as i64],
            )?;

            let waits_cutoff = cutoff_text(now, policy.terminal_waits_max_age_days);
            report.waits_deleted += delete_old(
                tx,
                &format!(
                    "DELETE FROM session_waits
                     WHERE status IN {TERMINAL_WAIT_STATUSES}
                       AND julianday(updated_at) < julianday(?1)"
                ),
                &waits_cutoff,
            )?;
            report.waits_deleted += tx.execute(
                &format!(
                    "DELETE FROM session_waits WHERE id IN (
                        SELECT id FROM (
                            SELECT id, ROW_NUMBER() OVER (
                                PARTITION BY project_scope_id
                                ORDER BY updated_at DESC, id DESC
                            ) AS rn FROM session_waits
                            WHERE status IN {TERMINAL_WAIT_STATUSES}
                        ) WHERE rn > ?1
                    )"
                ),
                params![policy.terminal_waits_per_scope_limit as i64],
            )?;

            let questions_cutoff = cutoff_text(now, policy.terminal_questions_max_age_days);
            report.questions_deleted += delete_old(
                tx,
                &format!(
                    "DELETE FROM ask_user_questions
                     WHERE status IN {TERMINAL_QUESTION_STATUSES}
                       AND julianday(COALESCE(answered_at, created_at)) < julianday(?1)"
                ),
                &questions_cutoff,
            )?;
            report.questions_deleted += tx.execute(
                &format!(
                    "DELETE FROM ask_user_questions WHERE id IN (
                        SELECT id FROM (
                            SELECT id, ROW_NUMBER() OVER (
                                PARTITION BY project_scope_id
                                ORDER BY COALESCE(answered_at, created_at) DESC, id DESC
                            ) AS rn FROM ask_user_questions
                            WHERE status IN {TERMINAL_QUESTION_STATUSES}
                        ) WHERE rn > ?1
                    )"
                ),
                params![policy.terminal_questions_per_scope_limit as i64],
            )?;

            let messages_cutoff = cutoff_text(now, policy.delivered_messages_max_age_days);
            report.subagent_messages_deleted += delete_old(
                tx,
                "DELETE FROM subagent_messages
                 WHERE status NOT IN ('queued')
                   AND julianday(created_at) < julianday(?1)",
                &messages_cutoff,
            )?;
            report.subagent_messages_deleted += tx.execute(
                "DELETE FROM subagent_messages WHERE id IN (
                    SELECT id FROM (
                        SELECT id, ROW_NUMBER() OVER (
                            PARTITION BY child_session_id
                            ORDER BY created_at DESC, id DESC
                        ) AS rn FROM subagent_messages
                        WHERE status NOT IN ('queued')
                    ) WHERE rn > ?1
                )",
                params![policy.delivered_messages_per_session_limit as i64],
            )?;

            let sessions_cutoff = cutoff_text(now, policy.closed_agent_sessions_max_age_days);
            let session_limit = policy.closed_agent_sessions_per_project_limit as i64;
            let terminal_sessions = format!(
                "SELECT id FROM agent_sessions
                 WHERE status IN {TERMINAL_SESSION_STATUSES}
                   AND (julianday(updated_at) < julianday(?1)
                        OR id IN (
                            SELECT id FROM (
                                SELECT id, ROW_NUMBER() OVER (
                                    PARTITION BY project_scope_id
                                    ORDER BY updated_at DESC, id DESC
                                ) AS rn FROM agent_sessions
                                WHERE status IN {TERMINAL_SESSION_STATUSES}
                            ) WHERE rn > ?2
                        ))"
            );
            report.worker_assignments_deleted += tx.execute(
                &format!(
                    "DELETE FROM worker_assignments
                     WHERE session_id IN ({terminal_sessions})"
                ),
                params![&sessions_cutoff, session_limit],
            )?;
            report.worker_leases_deleted += tx.execute(
                &format!("DELETE FROM worker_leases WHERE session_id IN ({terminal_sessions})"),
                params![&sessions_cutoff, session_limit],
            )?;
            report.subagent_messages_deleted += tx.execute(
                &format!(
                    "DELETE FROM subagent_messages
                     WHERE child_session_id IN ({terminal_sessions})
                        OR parent_session_id IN ({terminal_sessions})"
                ),
                params![&sessions_cutoff, session_limit],
            )?;
            report.agent_sessions_deleted += tx.execute(
                &format!("DELETE FROM agent_sessions WHERE id IN ({terminal_sessions})"),
                params![&sessions_cutoff, session_limit],
            )?;

            let assignments_cutoff =
                cutoff_text(now, policy.terminal_worker_assignments_max_age_days);
            report.worker_assignments_deleted += delete_old(
                tx,
                &format!(
                    "DELETE FROM worker_assignments
                     WHERE status IN {TERMINAL_ASSIGNMENT_STATUSES}
                       AND julianday(updated_at) < julianday(?1)"
                ),
                &assignments_cutoff,
            )?;
            report.worker_assignments_deleted += tx.execute(
                &format!(
                    "DELETE FROM worker_assignments WHERE session_id IN (
                        SELECT session_id FROM (
                            SELECT session_id, ROW_NUMBER() OVER (
                                PARTITION BY project_scope_id
                                ORDER BY updated_at DESC, session_id DESC
                            ) AS rn FROM worker_assignments
                            WHERE status IN {TERMINAL_ASSIGNMENT_STATUSES}
                        ) WHERE rn > ?1
                    )"
                ),
                params![policy.terminal_worker_assignments_per_project_limit as i64],
            )?;

            let leases_cutoff = cutoff_text(now, policy.released_worker_leases_max_age_days);
            report.worker_leases_deleted += delete_old(
                tx,
                "DELETE FROM worker_leases
                 WHERE released_at IS NOT NULL
                   AND julianday(released_at) < julianday(?1)",
                &leases_cutoff,
            )?;

            let audit_cutoff = cutoff_text(now, policy.host_audit_max_age_days);
            report.host_audit_deleted += delete_old(
                tx,
                "DELETE FROM host_capability_audit
                 WHERE julianday(created_at) < julianday(?1)",
                &audit_cutoff,
            )?;
            report.host_audit_deleted += tx.execute(
                "DELETE FROM host_capability_audit WHERE id IN (
                    SELECT id FROM (
                        SELECT id, ROW_NUMBER() OVER (
                            ORDER BY created_at DESC, id DESC
                        ) AS rn FROM host_capability_audit
                    ) WHERE rn > ?1
                )",
                params![policy.host_audit_limit as i64],
            )?;

            report.enrich_cache_deleted += tx.execute(
                "DELETE FROM enrich_cache
                 WHERE NOT EXISTS (
                    SELECT 1 FROM functions WHERE functions.ast_hash = enrich_cache.ast_hash
                 )",
                [],
            )?;

            let traces_cutoff = cutoff_text(now, policy.traces_max_age_days);
            report.agent_traces_deleted += delete_old(
                tx,
                "DELETE FROM agent_traces WHERE julianday(created_at) < julianday(?1)",
                &traces_cutoff,
            )?;
            report.agent_traces_deleted += tx.execute(
                "DELETE FROM agent_traces WHERE rowid IN (
                    SELECT rowid FROM (
                        SELECT rowid, ROW_NUMBER() OVER (
                            PARTITION BY session_id, scope_id
                            ORDER BY seq DESC
                        ) AS rn FROM agent_traces
                    ) WHERE rn > ?1
                )",
                params![policy.traces_per_scope_limit as i64],
            )?;
            let trace_payload_cutoff = cutoff_text(now, policy.trace_payload_max_age_days);
            report.trace_payloads_truncated += tx.execute(
                "UPDATE agent_traces
                 SET data_json = '{\"truncated\":true}'
                 WHERE data_json IS NOT NULL
                   AND length(data_json) > ?1
                   AND julianday(created_at) < julianday(?2)",
                params![policy.trace_payload_max_bytes as i64, &trace_payload_cutoff],
            )?;

            let events_cutoff = cutoff_text(now, policy.events_max_age_days);
            report.agent_events_deleted += delete_old(
                tx,
                "DELETE FROM agent_events WHERE julianday(created_at) < julianday(?1)",
                &events_cutoff,
            )?;
            report.agent_events_deleted += tx.execute(
                "DELETE FROM agent_events WHERE id IN (
                    SELECT id FROM (
                        SELECT id, ROW_NUMBER() OVER (
                            PARTITION BY session_id, scope_id
                            ORDER BY seq DESC
                        ) AS rn FROM agent_events
                    ) WHERE rn > ?1
                )",
                params![policy.events_per_scope_limit as i64],
            )?;
            let event_payload_cutoff = cutoff_text(now, policy.event_payload_max_age_days);
            report.event_payloads_truncated += tx.execute(
                "UPDATE agent_events
                 SET payload_json = '{\"truncated\":true,\"bytes\":' || length(payload_json) || '}'
                 WHERE kind <> 'TasksUpdated'
                   AND length(payload_json) > ?1
                   AND julianday(created_at) < julianday(?2)",
                params![policy.event_payload_max_bytes as i64, &event_payload_cutoff],
            )?;

            transaction.commit()?;
        }
        report.pages_reclaimed =
            crate::store::reclaim::reclaim_pages_in(&connection, Some(policy.reclaim_page_limit))?;
        report.total_deleted = report.receipts_deleted
            + report.watcher_claims_deleted
            + report.waits_deleted
            + report.questions_deleted
            + report.subagent_messages_deleted
            + report.agent_sessions_deleted
            + report.worker_assignments_deleted
            + report.worker_leases_deleted
            + report.host_audit_deleted
            + report.enrich_cache_deleted
            + report.agent_traces_deleted
            + report.agent_events_deleted;
        Ok(report)
    }

    /// Alias for `apply_retention`, for callers that name the sweep as storage pruning.
    pub fn prune_storage(&self) -> Result<RetentionReport> {
        self.apply_retention()
    }

    /// Alias for `apply_retention`, for maintenance-loop callers.
    pub fn run_retention(&self) -> Result<RetentionReport> {
        self.apply_retention()
    }

    /// Alias for `apply_retention`, for callers that name the sweep `prune`.
    pub fn prune(&self) -> Result<RetentionReport> {
        self.apply_retention()
    }
}

#[cfg(test)]
#[path = "retention_tests.rs"]
mod tests;
