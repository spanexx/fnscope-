//! Effective skill resolution with global-vs-project precedence and conflicts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use fnscope_model::{builtin_skills, skill_folder_slug, SkillRecord};

use super::global_skills::{EffectiveSkill, EffectiveSkills, SkillConflict};
use super::global_skills_reconcile::global_skill_rows_in;
use crate::*;
impl Store {
    pub fn effective_skills(&self, root: &Path) -> Result<EffectiveSkills> {
        let _ = self.reconcile_skill_files(root)?;
        let _ = self.reconcile_global_skill_files()?;
        let project_root = PathBuf::from(canonical_root(root)?);
        let (project_rows, global_rows) = {
            let connection = self.lock();
            let project_id = Self::project_id_in(&connection, root)?;
            (
                skill_rows_in(&connection, project_id, Some(false))?,
                global_skill_rows_in(&connection)?,
            )
        };
        let mut entries = Vec::new();
        let mut conflicts = Vec::new();
        for builtin in builtin_skills() {
            entries.push(EffectiveSkill {
                skill: builtin,
                source: "builtin".to_owned(),
                shadows: Vec::new(),
                source_project_root: None,
                source_skill_id: None,
            });
        }
        let mut project_by_slug: BTreeMap<String, SkillRecord> = BTreeMap::new();
        for skill in &project_rows {
            project_by_slug.insert(skill_folder_slug(skill), skill.clone());
        }
        let mut shadowed_global: Vec<String> = Vec::new();
        for (skill, source_project_root, source_skill_id) in global_rows {
            let slug = skill_folder_slug(&skill);
            if let Some(project_skill) = project_by_slug.get(&slug) {
                conflicts.push(SkillConflict {
                    slug: slug.clone(),
                    winner_source: "project".to_owned(),
                    winner_id: project_skill.id.clone(),
                    shadowed_source: "global".to_owned(),
                    shadowed_id: skill.id.clone(),
                });
                shadowed_global.push(slug);
                continue;
            }
            entries.push(EffectiveSkill {
                skill,
                source: "global".to_owned(),
                shadows: Vec::new(),
                source_project_root: (!source_project_root.is_empty())
                    .then_some(source_project_root),
                source_skill_id: (!source_skill_id.is_empty()).then_some(source_skill_id),
            });
        }
        for skill in project_rows {
            let slug = skill_folder_slug(&skill);
            let shadows = if shadowed_global.contains(&slug) {
                vec!["global".to_owned()]
            } else {
                Vec::new()
            };
            entries.push(EffectiveSkill {
                skill,
                source: "project".to_owned(),
                shadows,
                source_project_root: None,
                source_skill_id: None,
            });
        }
        let _ = project_root;
        Ok(EffectiveSkills {
            skills: entries,
            conflicts,
        })
    }
}
