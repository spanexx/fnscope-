//! Durability journal payload redaction, terminal compaction and pruning.
//!
//! Recovery checkpoints are explicit-recovery data only. Prompt-only fields are
//! removed defensively at the store boundary too, and terminal turns keep at
//! most one bounded summary row so the append-only journal cannot grow without
//! bound or retain screenshots, terminal tails or hidden context.

use anyhow::Result;
use chrono::{Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::*;

/// Longest string kept in a terminal turn's bounded journal summary.
pub const DURABILITY_TERMINAL_SUMMARY_CHARS: usize = 400;
/// Hours a terminal turn's bounded journal summary is retained before pruning.
pub const DURABILITY_TERMINAL_RETENTION_HOURS: i64 = 24;

/// Keys documented as prompt-only/transient and never safe to archive.
const PROMPT_ONLY_KEYS: &[&str] = &[
    "image",
    "activeContext",
    "active_context",
    "terminalDigest",
    "terminal_digest",
    "screenSnapshot",
    "screen_snapshot",
    "workbenchContext",
    "workbench_context",
    "quotedRanges",
    "quoted_ranges",
    "contextRefs",
    "context_refs",
    "history",
    "focus",
];
const MAX_TERMINAL_ARRAY_ITEMS: usize = 16;

/// True when a turn status is terminal and no longer needs recovery data.
pub(super) fn is_terminal_turn_status(status: &str) -> bool {
    matches!(status, "completed" | "failed" | "cancelled" | "interrupted")
}

/// True when a journal step records terminal completion rather than a step.
pub(super) fn is_terminal_journal_step(kind: &str, status: &str) -> bool {
    is_terminal_turn_status(status)
        && matches!(
            kind,
            "status" | "resume_exhausted" | "completed" | "failed" | "cancelled" | "interrupted"
        )
}

/// Strips prompt-only keys and inline image data URLs from one JSON payload.
pub(super) fn redact_journal_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let keys: Vec<String> = map
                .keys()
                .filter(|key| PROMPT_ONLY_KEYS.contains(&key.as_str()))
                .cloned()
                .collect();
            for key in keys {
                map.remove(&key);
            }
            for child in map.values_mut() {
                redact_journal_value(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_journal_value(item);
            }
        }
        Value::String(text) => {
            if text.contains("data:image/") {
                *text = "[redacted-image]".to_owned();
            }
        }
        _ => {}
    }
}

fn bound_terminal_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for child in map.values_mut() {
                bound_terminal_value(child);
            }
        }
        Value::Array(items) => {
            items.truncate(MAX_TERMINAL_ARRAY_ITEMS);
            for item in items {
                bound_terminal_value(item);
            }
        }
        Value::String(text) => {
            if text.chars().count() > DURABILITY_TERMINAL_SUMMARY_CHARS {
                *text = text
                    .chars()
                    .take(DURABILITY_TERMINAL_SUMMARY_CHARS)
                    .collect();
            }
        }
        _ => {}
    }
}

fn ensure_terminal_summary(value: &mut Value, status: &str) {
    let Value::Object(map) = value else {
        return;
    };
    if map.contains_key("summary") {
        return;
    }
    let summary = map
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|error| !error.is_empty())
        .map(|error| {
            format!(
                "Turn {status}: {}",
                error.chars().take(120).collect::<String>()
            )
        })
        .unwrap_or_else(|| format!("Turn {status}."));
    map.insert("summary".to_owned(), Value::String(summary));
}

/// Redacts and bounds a checkpoint payload that announces a terminal turn.
pub(super) fn bound_terminal_payload(value: &mut Value, status: &str) {
    bound_terminal_value(value);
    ensure_terminal_summary(value, status);
}

/// Replaces any legacy terminal payload with a bounded, prompt-free summary.
fn replace_with_terminal_summary(value: &mut Value, status: &str) {
    let existing_summary = value
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| {
            text.chars()
                .take(DURABILITY_TERMINAL_SUMMARY_CHARS)
                .collect::<String>()
        });
    let summary = existing_summary.unwrap_or_else(|| {
        let error = value
            .get("error")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty());
        match error {
            Some(error) => format!(
                "Turn {status}: {}",
                error.chars().take(120).collect::<String>()
            ),
            None => format!("Turn {status}."),
        }
    });
    let mut clean = serde_json::json!({ "status": status, "summary": summary });
    bound_terminal_value(&mut clean);
    *value = clean;
}

/// Removes every journal step for one turn.
pub(super) fn delete_turn_journal(connection: &Connection, turn_id: &str) -> Result<usize> {
    Ok(connection.execute(
        "DELETE FROM durability_journal WHERE turn_id = ?1",
        [turn_id],
    )?)
}

/// Writes the single bounded summary retained for a terminal turn.
pub(super) fn write_terminal_turn_summary(
    connection: &Connection,
    turn_id: &str,
    status: &str,
    error: Option<&str>,
) -> Result<()> {
    let row: Option<(String, Option<String>)> = connection
        .query_row(
            "SELECT project_scope_id, assistant_session_id FROM turns WHERE id = ?1",
            [turn_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?;
    let Some((project_scope_id, session_id)) = row else {
        return Ok(());
    };
    let mut value = serde_json::json!({ "status": status, "error": error });
    bound_terminal_payload(&mut value, status);
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "INSERT INTO durability_journal
             (id, project_scope_id, assistant_session_id, turn_id, kind, status,
              checkpoint_json, created_at)
         VALUES (?1, ?2, ?3, ?4, 'status', ?5, ?6, ?7)",
        params![
            new_assistant_id("jrn"),
            &project_scope_id,
            session_id.as_deref(),
            turn_id,
            status,
            value.to_string(),
            &now
        ],
    )?;
    Ok(())
}

impl Store {
    /// Redacts legacy journal payloads, compacts terminal turns and prunes old rows.
    pub fn prune_durability_journal(&self) -> Result<usize> {
        let cutoff =
            (Utc::now() - Duration::hours(DURABILITY_TERMINAL_RETENTION_HOURS)).to_rfc3339();
        self.prune_durability_journal_before(&cutoff)
    }

    /// Deterministic cutoff seam used by startup pruning and regression tests.
    pub fn prune_durability_journal_before(&self, cutoff_rfc3339: &str) -> Result<usize> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let mut affected = 0usize;

        affected += transaction.execute(
            "DELETE FROM durability_journal
             WHERE turn_id NOT IN (SELECT id FROM turns)",
            [],
        )?;

        let rows: Vec<(String, String)> = {
            let mut statement =
                transaction.prepare("SELECT id, checkpoint_json FROM durability_journal")?;
            let mapped = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut rows = Vec::new();
            for row in mapped {
                rows.push(row?);
            }
            rows
        };
        for (id, raw) in rows {
            let Ok(mut value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            redact_journal_value(&mut value);
            let next = value.to_string();
            if next != raw {
                affected += transaction.execute(
                    "UPDATE durability_journal SET checkpoint_json = ?1 WHERE id = ?2",
                    params![next, id.as_str()],
                )?;
            }
        }

        let terminal_turns: Vec<(String, String)> = {
            let mut statement = transaction.prepare(
                "SELECT id, status FROM turns
                 WHERE status IN ('completed', 'failed', 'cancelled', 'interrupted')",
            )?;
            let mapped = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut rows = Vec::new();
            for row in mapped {
                rows.push(row?);
            }
            rows
        };
        for (turn_id, status) in terminal_turns {
            let entries: Vec<(String, String)> = {
                let mut statement = transaction.prepare(
                    "SELECT id, checkpoint_json FROM durability_journal
                     WHERE turn_id = ?1
                     ORDER BY created_at DESC, id DESC",
                )?;
                let mapped = statement.query_map([&turn_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                let mut rows = Vec::new();
                for row in mapped {
                    rows.push(row?);
                }
                rows
            };
            for (id, _) in entries.iter().skip(1) {
                affected += transaction.execute(
                    "DELETE FROM durability_journal WHERE id = ?1",
                    [id.as_str()],
                )?;
            }
            if let Some((id, raw)) = entries.first() {
                let mut value =
                    serde_json::from_str::<Value>(raw).unwrap_or_else(|_| serde_json::json!({}));
                replace_with_terminal_summary(&mut value, &status);
                let next = value.to_string();
                if next.as_str() != raw.as_str() {
                    affected += transaction.execute(
                        "UPDATE durability_journal SET checkpoint_json = ?1 WHERE id = ?2",
                        params![next, id.as_str()],
                    )?;
                }
            }
        }

        affected += transaction.execute(
            "DELETE FROM durability_journal
             WHERE julianday(created_at) < julianday(?1)
               AND turn_id IN (
                   SELECT id FROM turns
                   WHERE status IN ('completed', 'failed', 'cancelled', 'interrupted')
               )",
            [cutoff_rfc3339],
        )?;

        transaction.commit()?;
        Ok(affected)
    }
}
