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
    /// Loads the whole enrichment cache.
    pub fn load_enrich_cache(&self) -> Result<EnrichCache> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT ast_hash, description, step_titles_json, step_details_json, defaults_json, tags_json
             FROM enrich_cache",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut entries = BTreeMap::new();
        for row in rows {
            let (ast_hash, description, step_titles, step_details, defaults, tags) = row?;
            entries.insert(
                ast_hash,
                EnrichEntry {
                    description,
                    step_titles: serde_json::from_str(&step_titles).unwrap_or_default(),
                    step_details: serde_json::from_str(&step_details).unwrap_or_default(),
                    defaults: serde_json::from_str(&defaults).unwrap_or_default(),
                    tags: serde_json::from_str(&tags).unwrap_or_default(),
                },
            );
        }
        Ok(EnrichCache {
            version: 1,
            entries,
        })
    }

    /// Upserts every supplied enrichment entry in one transaction.
    pub fn save_enrich_cache(&self, cache: &EnrichCache) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        for (ast_hash, entry) in &cache.entries {
            transaction.execute(
                "INSERT INTO enrich_cache
                 (ast_hash, description, step_titles_json, step_details_json, defaults_json,
                  tags_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(ast_hash) DO UPDATE SET
                    description = excluded.description,
                    step_titles_json = excluded.step_titles_json,
                    step_details_json = excluded.step_details_json,
                    defaults_json = excluded.defaults_json,
                    tags_json = excluded.tags_json,
                    updated_at = excluded.updated_at",
                params![
                    ast_hash,
                    entry.description,
                    serde_json::to_string(&entry.step_titles)?,
                    serde_json::to_string(&entry.step_details)?,
                    serde_json::to_string(&entry.defaults)?,
                    serde_json::to_string(&entry.tags)?,
                    now,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
}
