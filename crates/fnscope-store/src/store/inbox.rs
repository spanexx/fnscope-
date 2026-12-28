use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::*;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use fnscope_model::{
    builtin_skill, builtin_skills, default_skill, is_builtin_skill_id, skill_folder_slug,
    skill_slug, Annotation, AnnotationAnchor, AnnotationCounts, AnnotationDetail, AnnotationReply,
    BlueprintSnapshot, CallerRef, ChangeBlueprint, ChangeCounts, ChangePatch, DraftFnInput,
    DraftFnRecord, DraftFnStep, EnrichCache, EnrichEntry, ErrorSpec, FnGraph, FnRecord,
    FnSchemaEdge, FunctionSchemaLink, GoalContext, GoalRecord, GoalRevision, GoalState, Parameter,
    PlanPatch, PlanRecord, ProjectBlueprint, Purity, ReturnField, ReturnShape, ScannedMerge,
    SchemaField, SchemaRecord, SchemaRelation, SkillRecord, Step, StepKind, SymbolBreadcrumb,
    TypeDefinition, DEFAULT_SKILL_ID, GOAL_FILE_PATH,
};
use rusqlite::{params, Connection, OptionalExtension};

impl Store {
    /// Admits one durable pending human input into one session's inbox.
    pub fn admit_session_inbox(
        &self,
        assistant_session_id: &str,
        project_scope_id: &str,
        owner_key: &str,
        delivery: &str,
        text: &str,
        request_json: &str,
    ) -> Result<SessionInboxItem> {
        if !matches!(delivery, "queue" | "steer") {
            bail!("unknown session inbox delivery: {delivery}");
        }
        let owner_key = owner_key.trim();
        if owner_key.is_empty() {
            bail!("session inbox owner_key must not be empty");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM session_inbox
             WHERE assistant_session_id = ?1",
            [assistant_session_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("inb");
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO session_inbox
                 (id, assistant_session_id, project_scope_id, owner_key, seq,
                  delivery, text, request_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                &id,
                assistant_session_id,
                project_scope_id,
                owner_key,
                seq,
                delivery,
                text,
                request_json,
                &now
            ],
        )?;
        transaction.execute(
            "UPDATE assistant_sessions SET updated_at = ?2 WHERE id = ?1",
            params![assistant_session_id, &now],
        )?;
        transaction.commit()?;
        Ok(SessionInboxItem {
            id,
            assistant_session_id: assistant_session_id.to_owned(),
            project_scope_id: project_scope_id.to_owned(),
            owner_key: owner_key.to_owned(),
            seq,
            delivery: delivery.to_owned(),
            text: text.to_owned(),
            request_json: request_json.to_owned(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists one session's pending inputs oldest-first.
    pub fn list_session_inbox(&self, assistant_session_id: &str) -> Result<Vec<SessionInboxItem>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                    delivery, text, request_json, created_at, updated_at
             FROM session_inbox WHERE assistant_session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = statement.query_map([assistant_session_id], map_session_inbox_item)?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    /// Reads one pending input by id.
    pub fn get_session_inbox(&self, id: &str) -> Result<Option<SessionInboxItem>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE id = ?1",
                [id],
                map_session_inbox_item,
            )
            .optional()?)
    }

    /// Changes one pending input's delivery mode.
    pub fn update_session_inbox_delivery(
        &self,
        id: &str,
        delivery: &str,
    ) -> Result<Option<SessionInboxItem>> {
        if !matches!(delivery, "queue" | "steer") {
            bail!("unknown session inbox delivery: {delivery}");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let existing = transaction
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE id = ?1",
                [id],
                map_session_inbox_item,
            )
            .optional()?;
        let Some(mut item) = existing else {
            return Ok(None);
        };
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "UPDATE session_inbox SET delivery = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, delivery, &now],
        )?;
        transaction.commit()?;
        item.delivery = delivery.to_owned();
        item.updated_at = now;
        Ok(Some(item))
    }

    /// Removes one pending input without delivering it.
    pub fn cancel_session_inbox(&self, id: &str) -> Result<Option<SessionInboxItem>> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let existing = transaction
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE id = ?1",
                [id],
                map_session_inbox_item,
            )
            .optional()?;
        if existing.is_some() {
            transaction.execute("DELETE FROM session_inbox WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        Ok(existing)
    }

    /// Consumes the next deliverable pending input for a session: steers first, then queue FIFO.
    pub fn promote_session_inbox(
        &self,
        assistant_session_id: &str,
    ) -> Result<Option<SessionInboxItem>> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let next = transaction
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE assistant_session_id = ?1
                 ORDER BY CASE delivery WHEN 'steer' THEN 0 ELSE 1 END, seq ASC
                 LIMIT 1",
                [assistant_session_id],
                map_session_inbox_item,
            )
            .optional()?;
        if let Some(item) = next.as_ref() {
            transaction.execute("DELETE FROM session_inbox WHERE id = ?1", [&item.id])?;
        }
        transaction.commit()?;
        Ok(next)
    }

    /// Sessions that still have durable pending inbox rows, newest activity first.
    pub fn pending_session_inbox_sessions(&self) -> Result<Vec<AssistantSession>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT DISTINCT s.id, s.scope_id, s.owner_key, s.culture_notes,
                    s.compaction_mode, s.token_ceiling, s.focus_seq, s.created_at, s.updated_at
             FROM assistant_sessions s
             JOIN session_inbox i ON i.assistant_session_id = s.id
             ORDER BY s.updated_at DESC, s.id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(AssistantSession {
                id: row.get(0)?,
                scope_id: row.get(1)?,
                owner_key: row.get(2)?,
                culture_notes: row.get(3)?,
                compaction_mode: row.get(4)?,
                token_ceiling: row.get(5)?,
                focus_seq: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }
}
