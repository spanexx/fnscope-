//! Public retention policy and report shapes for the local store.

use serde::Serialize;

/// Default retention windows and row caps for derived storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// Maximum age of `work_receipts` rows in days.
    pub receipts_max_age_days: i64,
    /// Maximum retained `work_receipts` rows per scope key.
    pub receipts_per_scope_limit: usize,
    /// Maximum age of terminal `watcher_claims` rows in days.
    pub terminal_claims_max_age_days: i64,
    /// Maximum retained terminal `watcher_claims` rows per project scope.
    pub terminal_claims_per_scope_limit: usize,
    /// Maximum age of terminal `session_waits` rows in days.
    pub terminal_waits_max_age_days: i64,
    /// Maximum retained terminal `session_waits` rows per project scope.
    pub terminal_waits_per_scope_limit: usize,
    /// Maximum age of terminal `ask_user_questions` rows in days.
    pub terminal_questions_max_age_days: i64,
    /// Maximum retained terminal `ask_user_questions` rows per project scope.
    pub terminal_questions_per_scope_limit: usize,
    /// Maximum age of delivered/terminal `subagent_messages` rows in days.
    pub delivered_messages_max_age_days: i64,
    /// Maximum retained delivered/terminal `subagent_messages` rows per child session.
    pub delivered_messages_per_session_limit: usize,
    /// Maximum age of closed `agent_sessions` rows in days.
    pub closed_agent_sessions_max_age_days: i64,
    /// Maximum retained closed `agent_sessions` rows per project scope.
    pub closed_agent_sessions_per_project_limit: usize,
    /// Maximum age of terminal `worker_assignments` rows in days.
    pub terminal_worker_assignments_max_age_days: i64,
    /// Maximum retained terminal `worker_assignments` rows per project scope.
    pub terminal_worker_assignments_per_project_limit: usize,
    /// Maximum age of released `worker_leases` rows in days.
    pub released_worker_leases_max_age_days: i64,
    /// Maximum age of `host_capability_audit` rows in days.
    pub host_audit_max_age_days: i64,
    /// Maximum retained `host_capability_audit` rows overall.
    pub host_audit_limit: usize,
    /// Maximum age of `agent_traces` rows in days.
    pub traces_max_age_days: i64,
    /// Maximum retained `agent_traces` rows per `(session, scope)`.
    pub traces_per_scope_limit: usize,
    /// Maximum age of `agent_events` rows in days.
    pub events_max_age_days: i64,
    /// Maximum retained `agent_events` rows per `(session, scope)`.
    pub events_per_scope_limit: usize,
    /// Age after which oversized event payloads are replaced by a marker in days.
    pub event_payload_max_age_days: i64,
    /// Maximum event payload bytes kept once an event is older than the payload age.
    pub event_payload_max_bytes: usize,
    /// Age after which oversized trace payloads are replaced by a marker in days.
    pub trace_payload_max_age_days: i64,
    /// Maximum trace payload bytes kept once a trace is older than the payload age.
    pub trace_payload_max_bytes: usize,
    /// Bounded number of free pages one retention sweep may reclaim.
    pub reclaim_page_limit: u32,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            receipts_max_age_days: 30,
            receipts_per_scope_limit: 500,
            terminal_claims_max_age_days: 7,
            terminal_claims_per_scope_limit: 100,
            terminal_waits_max_age_days: 7,
            terminal_waits_per_scope_limit: 100,
            terminal_questions_max_age_days: 30,
            terminal_questions_per_scope_limit: 200,
            delivered_messages_max_age_days: 7,
            delivered_messages_per_session_limit: 200,
            closed_agent_sessions_max_age_days: 30,
            closed_agent_sessions_per_project_limit: 200,
            terminal_worker_assignments_max_age_days: 30,
            terminal_worker_assignments_per_project_limit: 200,
            released_worker_leases_max_age_days: 1,
            host_audit_max_age_days: 30,
            host_audit_limit: 1000,
            traces_max_age_days: 7,
            traces_per_scope_limit: 500,
            events_max_age_days: 14,
            events_per_scope_limit: 2000,
            event_payload_max_age_days: 1,
            event_payload_max_bytes: 8192,
            trace_payload_max_age_days: 1,
            trace_payload_max_bytes: 8192,
            reclaim_page_limit: 4096,
        }
    }
}

/// Counts of rows trimmed or rewritten by one retention sweep.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionReport {
    /// Deleted `work_receipts` rows.
    pub receipts_deleted: usize,
    /// Deleted terminal `watcher_claims` rows.
    pub watcher_claims_deleted: usize,
    /// Deleted terminal `session_waits` rows.
    pub waits_deleted: usize,
    /// Deleted terminal `ask_user_questions` rows.
    pub questions_deleted: usize,
    /// Deleted delivered/terminal `subagent_messages` rows.
    pub subagent_messages_deleted: usize,
    /// Deleted closed `agent_sessions` rows.
    pub agent_sessions_deleted: usize,
    /// Deleted terminal `worker_assignments` rows.
    pub worker_assignments_deleted: usize,
    /// Deleted released `worker_leases` rows.
    pub worker_leases_deleted: usize,
    /// Deleted `host_capability_audit` rows.
    pub host_audit_deleted: usize,
    /// Deleted stale `enrich_cache` rows.
    pub enrich_cache_deleted: usize,
    /// Deleted old `agent_traces` rows.
    pub agent_traces_deleted: usize,
    /// Deleted old `agent_events` rows.
    pub agent_events_deleted: usize,
    /// Event payloads replaced with a bounded truncation marker.
    pub event_payloads_truncated: usize,
    /// Trace payloads replaced with a bounded truncation marker.
    pub trace_payloads_truncated: usize,
    /// Free SQLite pages removed after the sweep.
    pub pages_reclaimed: usize,
    /// Sum of deleted rows across every table.
    pub total_deleted: usize,
}
