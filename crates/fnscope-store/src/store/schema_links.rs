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
    /// Touchpoints inferred by the last scan, for One Hop / Split / Node badges.
    pub fn schema_links(&self, root: &Path) -> Result<Vec<FunctionSchemaLink>> {
        let key = canonical_root(root)?;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            bail!("project is not registered: {key}");
        };
        let mut statement = connection.prepare(
            "SELECT fn_id, schema_id, kind FROM function_schema_links
             WHERE project_id = ?1 ORDER BY fn_id, schema_id, kind",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok(FunctionSchemaLink {
                fn_id: row.get(0)?,
                schema_id: row.get(1)?,
                kind: row.get(2)?,
            })
        })?;
        let mut links = Vec::new();
        for row in rows {
            links.push(row?);
        }
        Ok(links)
    }

    /// Deletes a schema unless another schema still points at it.
    pub fn delete_schema(&self, root: &Path, schema_id: &str) -> Result<DeleteSchemaOutcome> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            return Ok(DeleteSchemaOutcome::NotFound);
        };
        let existing: Option<(String, Option<String>, String, Option<String>)> = transaction
            .query_row(
                "SELECT name, description, origin, source_file FROM schemas
                 WHERE project_id = ?1 AND id = ?2",
                params![project_id, schema_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((name, description, origin, source_file)) = existing else {
            return Ok(DeleteSchemaOutcome::NotFound);
        };
        let before_schema = artifact_snapshot(&transaction, project_id, "schema", schema_id)?;
        let fields = load_schema_fields(&transaction, project_id, schema_id)?;
        let relations = load_schema_relations(&transaction, project_id, schema_id)?;

        let mut referrers: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        {
            let mut statement = transaction.prepare(
                "SELECT s.id, s.name, r.id
                 FROM schema_relations r
                 JOIN schemas s ON s.project_id = r.project_id AND s.id = r.schema_id
                 WHERE r.project_id = ?1 AND r.target_schema_id = ?2 AND r.schema_id <> ?2
                 ORDER BY s.position, s.id, r.position",
            )?;
            let rows = statement.query_map(params![project_id, schema_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (referrer_id, referrer_name, relation_id) = row?;
                referrers
                    .entry(referrer_id)
                    .or_insert_with(|| (referrer_name, Vec::new()))
                    .1
                    .push(relation_id);
            }
        }
        let mut draft_referrers: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        {
            let mut statement = transaction.prepare(
                "SELECT d.id, d.name, e.id
                 FROM fn_schema_edges e
                 JOIN draft_functions d ON d.project_id = e.project_id AND d.id = e.fn_id
                 WHERE e.project_id = ?1 AND e.target_kind = 'schema' AND e.target_id = ?2
                 ORDER BY d.position, d.id, e.position",
            )?;
            let rows = statement.query_map(params![project_id, schema_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (referrer_id, referrer_name, edge_id) = row?;
                draft_referrers
                    .entry(referrer_id)
                    .or_insert_with(|| (referrer_name, Vec::new()))
                    .1
                    .push(edge_id);
            }
        }
        if !referrers.is_empty() || !draft_referrers.is_empty() {
            return Ok(DeleteSchemaOutcome::Referenced {
                schemas: referrers
                    .into_iter()
                    .map(|(schema_id, (name, relation_ids))| SchemaReferrer {
                        schema_id,
                        name,
                        relation_ids,
                    })
                    .collect(),
                drafts: draft_referrers
                    .into_iter()
                    .map(|(fn_id, (name, edge_ids))| DraftSchemaReferrer {
                        fn_id,
                        name,
                        edge_ids,
                    })
                    .collect(),
            });
        }

        transaction.execute(
            "DELETE FROM schema_relations WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema_id],
        )?;
        transaction.execute(
            "DELETE FROM schema_fields WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema_id],
        )?;
        transaction.execute(
            "DELETE FROM schemas WHERE project_id = ?1 AND id = ?2",
            params![project_id, schema_id],
        )?;
        transaction.execute(
            "DELETE FROM function_schema_links WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema_id],
        )?;
        if let Some((title, before_text)) = before_schema {
            record_artifact_change_in(
                &transaction,
                project_id,
                "schema",
                schema_id,
                &title,
                "removed",
                Some(&before_text),
                None,
                "user",
            )?;
        }
        transaction.commit()?;
        Ok(DeleteSchemaOutcome::Deleted(SchemaRecord {
            id: schema_id.to_owned(),
            name,
            description,
            fields,
            relations,
            origin,
            source_file,
        }))
    }
}
