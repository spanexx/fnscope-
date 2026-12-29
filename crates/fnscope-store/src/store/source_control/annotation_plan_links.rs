//! Annotation-to-Change Blueprint link mutations.

use crate::*;
use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::params;

impl Store {
    /// Links one annotation to a Change Blueprint without changing its status.
    pub fn link_annotation_change(
        &self,
        root: &Path,
        annotation_id: &str,
        change_id: &str,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let before_annotation =
            artifact_snapshot(&transaction, project_id, "annotation", annotation_id)?;
        transaction.execute(
            "UPDATE annotations SET change_id = ?1, updated_at = ?2
             WHERE project_id = ?3 AND id = ?4",
            params![
                change_id,
                Utc::now().to_rfc3339(),
                project_id,
                annotation_id
            ],
        )?;
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "annotation", annotation_id)?
        {
            let before_text = before_annotation.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "annotation",
                annotation_id,
                &title,
                if before_text.is_some() {
                    "modified"
                } else {
                    "added"
                },
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
    /// Links one annotation to a plan/patch, validating both against the stored plan.
    pub fn link_annotation_plan(
        &self,
        root: &Path,
        annotation_id: &str,
        plan_id: Option<&str>,
        patch_id: Option<&str>,
    ) -> Result<()> {
        let plan_id = plan_id.map(str::trim).filter(|value| !value.is_empty());
        let patch_id = patch_id.map(str::trim).filter(|value| !value.is_empty());
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        if let Some(plan_id) = plan_id {
            let Some(plan) = Self::load_plan(&transaction, project_id, plan_id)? else {
                bail!("unknown plan: {plan_id}");
            };
            if let Some(patch_id) = patch_id {
                if !plan.patches.iter().any(|patch| patch.id == patch_id) {
                    bail!("unknown patch {patch_id} in plan {plan_id}");
                }
            }
        } else if patch_id.is_some() {
            bail!("patchId requires planId for annotation linkage");
        }
        let exists: bool = transaction.query_row(
            "SELECT COUNT(*) FROM annotations WHERE project_id = ?1 AND id = ?2",
            params![project_id, annotation_id],
            |row| row.get::<_, i64>(0),
        )? > 0;
        if !exists {
            bail!("unknown annotation: {annotation_id}");
        }
        transaction.execute(
            "UPDATE annotations SET plan_id = ?1, patch_id = ?2, updated_at = ?3
             WHERE project_id = ?4 AND id = ?5",
            params![
                plan_id,
                patch_id,
                Utc::now().to_rfc3339(),
                project_id,
                annotation_id
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }
}
