//! Append-only work receipts, cadence counters and the read-only clock snapshot.
//!
//! Wave 1 keeps time as a derived view over durable rows: receipts are written
//! by existing thin hooks, counters are textual scope-keyed totals, and
//! `clock_snapshot_at` performs read-only queries only.

use anyhow::{bail, Result};
use chrono::{DateTime, Local, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::*;

/// Scope key used for cross-project (global) receipts and counters.
pub const GLOBAL_SCOPE_KEY: &str = "";
/// Receipt kind written after a workspace file mutation.
pub const RECEIPT_LAST_EDIT: &str = "last_edit";
/// Receipt kind written after a confirmed passing test command.
pub const RECEIPT_LAST_TEST_PASS: &str = "last_test_pass";
/// Receipt kind written when a watcher produces a nudge or auto-continue verdict.
pub const RECEIPT_LAST_WATCHER_NUDGE: &str = "last_watcher_nudge";
/// Receipt kind written when a human submits a Project Conductor turn.
pub const RECEIPT_LAST_USER_INPUT: &str = "last_user_input";
/// Receipt kind written after a durable worker turn finishes.
pub const RECEIPT_LAST_WORKER_RUN: &str = "last_worker_run";
/// Stable list of accepted receipt kinds in display order.
pub const WORK_RECEIPT_KINDS: [&str; 5] = [
    RECEIPT_LAST_EDIT,
    RECEIPT_LAST_TEST_PASS,
    RECEIPT_LAST_WATCHER_NUDGE,
    RECEIPT_LAST_USER_INPUT,
    RECEIPT_LAST_WORKER_RUN,
];

/// One append-only work receipt row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkReceipt {
    pub id: String,
    pub project_scope_id: String,
    pub kind: String,
    pub actor: Option<String>,
    pub summary: String,
    pub payload_json: String,
    pub created_at: String,
}

/// One per-scope or global cadence/budget counter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CadenceCounter {
    pub scope_key: String,
    pub counter_key: String,
    pub value: i64,
    pub updated_at: String,
}

/// Latest receipt of one kind with its elapsed age at snapshot time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptDelta {
    pub kind: String,
    pub at: String,
    pub age_seconds: i64,
    pub actor: Option<String>,
    pub summary: String,
    pub payload_json: String,
}

/// Read-only clock view returned to prompts and the `clock.get` tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockSnapshot {
    pub now: String,
    pub local_time: String,
    pub timezone_offset: String,
    pub scope_key: String,
    pub receipts: Vec<ReceiptDelta>,
    pub counters: Vec<CadenceCounter>,
    pub global_counters: Vec<CadenceCounter>,
}

fn clip_summary(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= 500 {
        trimmed.to_owned()
    } else {
        trimmed.chars().take(500).collect()
    }
}

fn upsert_counter_in(
    connection: &Connection,
    scope_key: &str,
    counter_key: &str,
    delta: i64,
    now: &str,
) -> Result<i64> {
    connection.execute(
        "INSERT INTO cadence_counters (scope_key, counter_key, value, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(scope_key, counter_key) DO UPDATE SET
             value = value + excluded.value,
             updated_at = excluded.updated_at",
        params![scope_key, counter_key, delta, now],
    )?;
    let value: i64 = connection.query_row(
        "SELECT value FROM cadence_counters WHERE scope_key = ?1 AND counter_key = ?2",
        params![scope_key, counter_key],
        |row| row.get(0),
    )?;
    Ok(value)
}

impl Store {
    /// Appends one work receipt and increments receipt counters for its scope and globally.
    pub fn append_work_receipt(
        &self,
        project_scope_id: &str,
        kind: &str,
        actor: Option<&str>,
        summary: &str,
        payload: &Value,
    ) -> Result<WorkReceipt> {
        if !WORK_RECEIPT_KINDS.contains(&kind) {
            bail!("unknown work receipt kind: {kind}");
        }
        let scope = project_scope_id.trim().to_owned();
        let actor = actor
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let summary = clip_summary(summary);
        let payload_json = payload.to_string();
        let now = Utc::now().to_rfc3339();
        let id = new_assistant_id("rcp");
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO work_receipts
                 (id, project_scope_id, kind, actor, summary, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![&id, &scope, kind, &actor, &summary, &payload_json, &now],
        )?;
        let total_key = "receipts.total";
        let kind_key = format!("receipts.{kind}");
        upsert_counter_in(&transaction, &scope, total_key, 1, &now)?;
        upsert_counter_in(&transaction, &scope, &kind_key, 1, &now)?;
        if !scope.is_empty() {
            upsert_counter_in(&transaction, GLOBAL_SCOPE_KEY, total_key, 1, &now)?;
            upsert_counter_in(&transaction, GLOBAL_SCOPE_KEY, &kind_key, 1, &now)?;
        }
        transaction.commit()?;
        Ok(WorkReceipt {
            id,
            project_scope_id: scope,
            kind: kind.to_owned(),
            actor,
            summary,
            payload_json,
            created_at: now,
        })
    }

    /// Lists receipts newest-first, optionally filtered by scope and kind.
    pub fn list_work_receipts(
        &self,
        project_scope_id: Option<&str>,
        kind: Option<&str>,
        limit: usize,
    ) -> Result<Vec<WorkReceipt>> {
        let scope = project_scope_id.map(str::trim);
        let kind = kind.map(str::trim);
        let limit = limit.clamp(1, 500) as i64;
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, kind, actor, summary, payload_json, created_at
             FROM work_receipts
             WHERE (?1 IS NULL OR project_scope_id = ?1)
               AND (?2 IS NULL OR kind = ?2)
             ORDER BY created_at DESC, id DESC
             LIMIT ?3",
        )?;
        let rows = statement.query_map(params![scope, kind, limit], |row| {
            Ok(WorkReceipt {
                id: row.get(0)?,
                project_scope_id: row.get(1)?,
                kind: row.get(2)?,
                actor: row.get(3)?,
                summary: row.get(4)?,
                payload_json: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        let mut receipts = Vec::new();
        for row in rows {
            receipts.push(row?);
        }
        Ok(receipts)
    }

    /// Adds `delta` to one cadence/budget counter for a scope or the global scope.
    pub fn increment_cadence_counter(
        &self,
        scope_key: &str,
        counter_key: &str,
        delta: i64,
    ) -> Result<i64> {
        let counter = counter_key.trim();
        if counter.is_empty() || counter.len() > 128 {
            bail!("cadence counter key must be 1..=128 characters");
        }
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        upsert_counter_in(&connection, scope_key.trim(), counter, delta, &now)
    }

    /// Reads one cadence/budget counter, when present.
    pub fn get_cadence_counter(
        &self,
        scope_key: &str,
        counter_key: &str,
    ) -> Result<Option<CadenceCounter>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT scope_key, counter_key, value, updated_at
                 FROM cadence_counters WHERE scope_key = ?1 AND counter_key = ?2",
                params![scope_key.trim(), counter_key.trim()],
                |row| {
                    Ok(CadenceCounter {
                        scope_key: row.get(0)?,
                        counter_key: row.get(1)?,
                        value: row.get(2)?,
                        updated_at: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    /// Lists every cadence/budget counter for a scope key (empty key means global).
    pub fn list_cadence_counters(&self, scope_key: &str) -> Result<Vec<CadenceCounter>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT scope_key, counter_key, value, updated_at
             FROM cadence_counters WHERE scope_key = ?1 ORDER BY counter_key ASC",
        )?;
        let rows = statement.query_map([scope_key.trim()], |row| {
            Ok(CadenceCounter {
                scope_key: row.get(0)?,
                counter_key: row.get(1)?,
                value: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })?;
        let mut counters = Vec::new();
        for row in rows {
            counters.push(row?);
        }
        Ok(counters)
    }

    /// Builds a read-only clock/delta snapshot at `now` for prompts and tools.
    pub fn clock_snapshot_at(
        &self,
        project_scope_id: &str,
        now: DateTime<Utc>,
    ) -> Result<ClockSnapshot> {
        let scope = project_scope_id.trim();
        let local = now.with_timezone(&Local);
        let connection = self.lock();
        let mut receipts = Vec::new();
        for kind in WORK_RECEIPT_KINDS {
            let latest: Option<WorkReceipt> = connection
                .query_row(
                    "SELECT id, project_scope_id, kind, actor, summary, payload_json, created_at
                     FROM work_receipts
                     WHERE project_scope_id = ?1 AND kind = ?2
                     ORDER BY created_at DESC, id DESC LIMIT 1",
                    params![scope, kind],
                    |row| {
                        Ok(WorkReceipt {
                            id: row.get(0)?,
                            project_scope_id: row.get(1)?,
                            kind: row.get(2)?,
                            actor: row.get(3)?,
                            summary: row.get(4)?,
                            payload_json: row.get(5)?,
                            created_at: row.get(6)?,
                        })
                    },
                )
                .optional()?;
            let Some(receipt) = latest else {
                continue;
            };
            let age_seconds = DateTime::parse_from_rfc3339(&receipt.created_at)
                .map(|stamp| (now - stamp.with_timezone(&Utc)).num_seconds().max(0))
                .unwrap_or(0);
            receipts.push(ReceiptDelta {
                kind: receipt.kind,
                at: receipt.created_at,
                age_seconds,
                actor: receipt.actor,
                summary: receipt.summary,
                payload_json: receipt.payload_json,
            });
        }
        drop(connection);
        let counters = self.list_cadence_counters(scope)?;
        let global_counters = if scope.is_empty() {
            counters.clone()
        } else {
            self.list_cadence_counters(GLOBAL_SCOPE_KEY)?
        };
        Ok(ClockSnapshot {
            now: now.to_rfc3339(),
            local_time: local.to_rfc3339(),
            timezone_offset: local.offset().to_string(),
            scope_key: scope.to_owned(),
            receipts,
            counters,
            global_counters,
        })
    }

    /// Convenience snapshot at the current UTC instant.
    pub fn clock_snapshot(&self, project_scope_id: &str) -> Result<ClockSnapshot> {
        self.clock_snapshot_at(project_scope_id, Utc::now())
    }
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
