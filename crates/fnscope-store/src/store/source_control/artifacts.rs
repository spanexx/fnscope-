//! Artifact change records for fnscope-native state that exists before files do.

use crate::*;
use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};

/// One blueprint, schema, draft, goal, skill or annotation mutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceControlArtifactChange {
    /// Stable `sca_<hex>` identity.
    pub id: String,
    /// Owning project row, rendered as text for the API.
    pub project_id: String,
    /// `blueprint`, `change_blueprint`, `schema`, `draft`, `goal`, `skill` or `annotation`.
    pub kind: String,
    /// Stable id of the mutated artifact.
    pub artifact_id: String,
    /// Human-readable row title, e.g. `Schema Â· Order`.
    pub title: String,
    /// `added`, `modified` or `removed`.
    pub change_kind: String,
    /// Short subtitle shown under the title in the Source Control drawer.
    pub subtitle: String,
    /// Bounded before/after diff.
    pub diff_text: Option<String>,
    /// Trigger that produced the mutation (`user`, `agent`, `scan`).
    pub source: String,
    /// Review instant; `None` until marked reviewed.
    pub reviewed_at: Option<String>,
    /// Creation instant.
    pub created_at: String,
}

/// Writes one artifact change row and keeps the newest 200 rows per project.
pub(crate) fn record_artifact_change_in(
    connection: &Connection,
    project_id: i64,
    kind: &str,
    artifact_id: &str,
    title: &str,
    change_kind: &str,
    before: Option<&str>,
    after: Option<&str>,
    source: &str,
) -> Result<()> {
    let before = before.unwrap_or("");
    let after = after.unwrap_or("");
    if before == after {
        return Ok(());
    }
    let (_, _, diff_text) = line_diff(before, after);
    let subtitle = artifact_subtitle(change_kind, diff_text.as_deref());
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "INSERT INTO source_control_artifacts
         (id, project_id, kind, artifact_id, title, change_kind, subtitle, diff_text,
          source, reviewed_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10)",
        params![
            new_graph_change_id("sca"),
            project_id,
            kind,
            artifact_id,
            title,
            change_kind,
            subtitle,
            diff_text,
            source,
            now,
        ],
    )?;
    connection.execute(
        "DELETE FROM source_control_artifacts
         WHERE project_id = ?1
           AND id NOT IN (
               SELECT id FROM source_control_artifacts
               WHERE project_id = ?1
               ORDER BY created_at DESC, id DESC
               LIMIT 200
           )",
        [project_id],
    )?;
    Ok(())
}

impl Store {
    /// Lists the newest artifact changes for a project, newest first.
    pub fn list_source_control_artifacts(
        &self,
        root: &Path,
        limit: usize,
    ) -> Result<Vec<SourceControlArtifactChange>> {
        let key = canonical_root(root)?;
        let limit = limit.clamp(1, 200) as i64;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            return Ok(Vec::new());
        };
        let mut statement = connection.prepare(
            "SELECT id, project_id, kind, artifact_id, title, change_kind, subtitle,
                    diff_text, source, reviewed_at, created_at
             FROM source_control_artifacts
             WHERE project_id = ?1
             ORDER BY created_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![project_id, limit], |row| {
            Ok(SourceControlArtifactChange {
                id: row.get(0)?,
                project_id: row.get::<_, i64>(1)?.to_string(),
                kind: row.get(2)?,
                artifact_id: row.get(3)?,
                title: row.get(4)?,
                change_kind: row.get(5)?,
                subtitle: row.get(6)?,
                diff_text: row.get(7)?,
                source: row.get(8)?,
                reviewed_at: row.get(9)?,
                created_at: row.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Stamps `reviewed_at` on artifact changes; `None` reviews every row.
    pub fn mark_source_control_artifacts_reviewed(
        &self,
        root: &Path,
        ids: Option<&[String]>,
    ) -> Result<usize> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            return Ok(0);
        };
        let now = Utc::now().to_rfc3339();
        let reviewed = match ids {
            Some(ids) => {
                let mut count = 0;
                {
                    let mut statement = transaction.prepare(
                        "UPDATE source_control_artifacts SET reviewed_at = ?1
                         WHERE project_id = ?2 AND id = ?3 AND reviewed_at IS NULL",
                    )?;
                    for id in ids {
                        count += statement.execute(params![now, project_id, id])?;
                    }
                }
                count
            }
            None => transaction.execute(
                "UPDATE source_control_artifacts SET reviewed_at = ?1
                 WHERE project_id = ?2 AND reviewed_at IS NULL",
                params![now, project_id],
            )?,
        };
        transaction.commit()?;
        Ok(reviewed)
    }
}
