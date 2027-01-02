//! Worker assignments, scorecards and concurrency leases (schema 41).

use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::*;

/// Snapshot of one skill selected into a worker's skill mix.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkerSkillSnapshot {
    /// Skill id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `builtin | global | project` precedence source.
    pub source: String,
    /// Full instructions injected into the worker context.
    pub instructions: String,
}

/// Durable assignment and lightweight scorecard for one worker session.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkerAssignment {
    /// Worker sub-agent session id.
    pub session_id: String,
    /// Canonical project root owning the worker.
    pub project_scope_id: String,
    /// Selected profile id, or empty for a generic worker.
    pub profile_id: String,
    /// Snapshot of the profile instructions at spawn time.
    pub instructions: String,
    /// Snapshot of the profile's tool allowlist (empty = engine default).
    pub allowed_tools: Vec<String>,
    /// Resolved skill mix snapshot.
    pub skills: Vec<WorkerSkillSnapshot>,
    /// Active lease key, or empty when none.
    pub lease_key: String,
    /// True while the worker is explicitly paused.
    pub paused: bool,
    /// `active | running | idle | paused | completed | failed | closed`.
    pub status: String,
    /// Number of worker turns started.
    pub turns_started: i64,
    /// Number of worker turns completed successfully.
    pub turns_completed: i64,
    /// Number of failed worker turns.
    pub failures: i64,
    /// Last turn error text.
    pub last_error: Option<String>,
    /// Last worker turn instant.
    pub last_run_at: Option<String>,
    /// Creation instant.
    pub created_at: String,
    /// Last update instant.
    pub updated_at: String,
}

/// Active concurrency lease held by one worker session.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLease {
    /// Worker session id.
    pub session_id: String,
    /// Canonical project root.
    pub project_scope_id: String,
    /// Unique lease key.
    pub lease_key: String,
    /// Acquire instant.
    pub acquired_at: String,
    /// Optional expiry instant.
    pub expires_at: Option<String>,
    /// Release instant, when released.
    pub released_at: Option<String>,
}

impl Store {
    /// Creates the assignment row for a spawned worker session.
    pub fn create_worker_assignment(
        &self,
        session_id: &str,
        project_scope_id: &str,
        profile_id: &str,
        instructions: &str,
        allowed_tools: &[String],
        skills: &[WorkerSkillSnapshot],
        lease_key: &str,
    ) -> Result<WorkerAssignment> {
        let now = Utc::now().to_rfc3339();
        let skills_json = serde_json::to_string(skills)?;
        let tools_json = serde_json::to_string(allowed_tools)?;
        let connection = self.lock();
        connection.execute(
            "INSERT INTO worker_assignments
             (session_id, project_scope_id, profile_id, profile_instructions,
              profile_allowed_tools_json, skills_json, lease_key, paused, status,
              turns_started, turns_completed, failures, last_error, last_run_at,
              created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 'active', 0, 0, 0, NULL, NULL, ?8, ?8)",
            params![
                session_id,
                project_scope_id,
                profile_id,
                instructions,
                tools_json,
                skills_json,
                lease_key,
                now
            ],
        )?;
        Ok(get_worker_assignment_in(&connection, session_id)?.expect("inserted worker assignment"))
    }

    /// Reads one worker assignment.
    pub fn get_worker_assignment(&self, session_id: &str) -> Result<Option<WorkerAssignment>> {
        let connection = self.lock();
        get_worker_assignment_in(&connection, session_id)
    }

    /// Lists assignments for one project scope.
    pub fn list_worker_assignments(&self, project_scope_id: &str) -> Result<Vec<WorkerAssignment>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT session_id, project_scope_id, profile_id, profile_instructions,
                    profile_allowed_tools_json, skills_json, lease_key, paused, status,
                    turns_started, turns_completed, failures, last_error, last_run_at,
                    created_at, updated_at
             FROM worker_assignments
             WHERE project_scope_id = ?1
             ORDER BY created_at ASC, session_id ASC",
        )?;
        let rows = statement.query_map(params![project_scope_id], map_worker_assignment)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Marks a worker assignment paused or unpaused.
    pub fn set_worker_paused(&self, session_id: &str, paused: bool) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE worker_assignments
             SET paused = ?1, status = CASE WHEN ?1 = 1 THEN 'paused' ELSE 'active' END,
                 updated_at = ?2
             WHERE session_id = ?3",
            params![if paused { 1 } else { 0 }, now, session_id],
        )?;
        Ok(changed > 0)
    }

    /// True when the worker assignment is paused.
    pub fn worker_is_paused(&self, session_id: &str) -> Result<bool> {
        let connection = self.lock();
        let paused: Option<i64> = connection
            .query_row(
                "SELECT paused FROM worker_assignments WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(paused.unwrap_or(0) != 0)
    }

    /// Records the start of one worker turn in the assignment scorecard.
    pub fn begin_worker_turn(&self, session_id: &str) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE worker_assignments
             SET turns_started = turns_started + 1, status = 'running', updated_at = ?1
             WHERE session_id = ?2",
            params![now, session_id],
        )?;
        Ok(changed > 0)
    }

    /// Records the outcome of one worker turn (completed/failed counters and last error).
    pub fn finish_worker_turn(
        &self,
        session_id: &str,
        ok: bool,
        error: Option<&str>,
        status: &str,
    ) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE worker_assignments
             SET turns_completed = turns_completed + CASE WHEN ?1 = 1 THEN 1 ELSE 0 END,
                 failures = failures + CASE WHEN ?1 = 1 THEN 0 ELSE 1 END,
                 last_error = CASE WHEN ?1 = 1 THEN NULL ELSE ?2 END,
                 last_run_at = ?3,
                 status = ?4,
                 updated_at = ?3
             WHERE session_id = ?5",
            params![if ok { 1 } else { 0 }, error, now, status, session_id],
        )?;
        Ok(changed > 0)
    }

    /// Updates assignment status only (e.g. idle when the queue drains).
    pub fn set_worker_assignment_status(&self, session_id: &str, status: &str) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE worker_assignments SET status = ?1, updated_at = ?2 WHERE session_id = ?3",
            params![status, now, session_id],
        )?;
        Ok(changed > 0)
    }

    /// Acquires a concurrency lease for one worker session under `max_concurrent`.
    pub fn acquire_worker_lease(
        &self,
        session_id: &str,
        project_scope_id: &str,
        max_concurrent: i64,
    ) -> Result<WorkerLease> {
        let limit = max_concurrent.clamp(1, 16);
        let now = Utc::now().to_rfc3339();
        let lease_key = new_assistant_id("wlease");
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let active: i64 = tx.query_row(
            "SELECT COUNT(*) FROM worker_leases WHERE released_at IS NULL",
            [],
            |row| row.get(0),
        )?;
        if active >= limit {
            bail!("worker concurrency limit reached ({limit} active)");
        }
        tx.execute(
            "DELETE FROM worker_leases WHERE session_id = ?1 AND released_at IS NOT NULL",
            params![session_id],
        )?;
        tx.execute(
            "INSERT INTO worker_leases
             (session_id, project_scope_id, lease_key, acquired_at, expires_at, released_at)
             VALUES (?1, ?2, ?3, ?4, NULL, NULL)",
            params![session_id, project_scope_id, lease_key, now],
        )?;
        let lease = tx
            .query_row(
                "SELECT session_id, project_scope_id, lease_key, acquired_at, expires_at, released_at
                 FROM worker_leases WHERE session_id = ?1",
                params![session_id],
                map_worker_lease,
            )
            .optional()?
            .expect("inserted worker lease");
        tx.commit()?;
        Ok(lease)
    }

    /// Reads the active lease for one session, if any.
    pub fn active_worker_lease(&self, session_id: &str) -> Result<Option<WorkerLease>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT session_id, project_scope_id, lease_key, acquired_at, expires_at, released_at
                 FROM worker_leases WHERE session_id = ?1 AND released_at IS NULL",
                params![session_id],
                map_worker_lease,
            )
            .optional()?)
    }

    /// Releases one worker's active lease.
    pub fn release_worker_lease(&self, session_id: &str) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE worker_leases SET released_at = ?1
             WHERE session_id = ?2 AND released_at IS NULL",
            params![now, session_id],
        )?;
        Ok(changed > 0)
    }

    /// Releases every active worker lease (startup recovery).
    pub fn release_all_worker_leases(&self) -> Result<usize> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let changed = connection.execute(
            "UPDATE worker_leases SET released_at = ?1 WHERE released_at IS NULL",
            params![now],
        )?;
        Ok(changed)
    }

    /// Counts active worker leases for diagnostics/tests.
    pub fn count_active_worker_leases(&self) -> Result<i64> {
        let connection = self.lock();
        Ok(connection.query_row(
            "SELECT COUNT(*) FROM worker_leases WHERE released_at IS NULL",
            [],
            |row| row.get(0),
        )?)
    }
}

fn get_worker_assignment_in(
    connection: &rusqlite::Connection,
    session_id: &str,
) -> Result<Option<WorkerAssignment>> {
    Ok(connection
        .query_row(
            "SELECT session_id, project_scope_id, profile_id, profile_instructions,
                    profile_allowed_tools_json, skills_json, lease_key, paused, status,
                    turns_started, turns_completed, failures, last_error, last_run_at,
                    created_at, updated_at
             FROM worker_assignments WHERE session_id = ?1",
            params![session_id],
            map_worker_assignment,
        )
        .optional()?)
}

fn map_worker_assignment(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkerAssignment> {
    let tools_json: String = row.get(4)?;
    let skills_json: String = row.get(5)?;
    Ok(WorkerAssignment {
        session_id: row.get(0)?,
        project_scope_id: row.get(1)?,
        profile_id: row.get(2)?,
        instructions: row.get(3)?,
        allowed_tools: serde_json::from_str(&tools_json).unwrap_or_default(),
        skills: serde_json::from_str(&skills_json).unwrap_or_default(),
        lease_key: row.get(6)?,
        paused: row.get::<_, i64>(7)? != 0,
        status: row.get(8)?,
        turns_started: row.get(9)?,
        turns_completed: row.get(10)?,
        failures: row.get(11)?,
        last_error: row.get(12)?,
        last_run_at: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

fn map_worker_lease(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkerLease> {
    Ok(WorkerLease {
        session_id: row.get(0)?,
        project_scope_id: row.get(1)?,
        lease_key: row.get(2)?,
        acquired_at: row.get(3)?,
        expires_at: row.get(4)?,
        released_at: row.get(5)?,
    })
}
