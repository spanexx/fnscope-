use crate::*;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// Builds the current text snapshot of one artifact so mutations can be diffed.
pub(crate) fn artifact_snapshot(
    connection: &Connection,
    project_id: i64,
    kind: &str,
    artifact_id: &str,
) -> Result<Option<(String, String)>> {
    match kind {
        "blueprint" => {
            let row: Option<(String, String, Option<String>, Option<String>, Option<String>)> = connection
                .query_row(
                    "SELECT name, language, framework, database, notes FROM blueprints WHERE project_id = ?1",
                    [project_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
                )
                .optional()?;
            Ok(row.map(|(name, language, framework, database, notes)| {
                let text = format!(
                    "name: {name}\nlanguage: {language}\nframework: {}\ndatabase: {}\nnotes: {}\n",
                    framework.unwrap_or_default(),
                    database.unwrap_or_default(),
                    notes.unwrap_or_default()
                );
                (format!("Blueprint Â· {name}"), text)
            }))
        }
        "change_blueprint" => {
            let row: Option<(String, String, String)> = connection
                .query_row(
                    "SELECT title, summary, status FROM change_blueprints WHERE project_id = ?1 AND id = ?2",
                    params![project_id, artifact_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let Some((title, summary, status)) = row else {
                return Ok(None);
            };
            let mut text = format!("title: {title}\nsummary: {summary}\nstatus: {status}\n");
            let mut statement = connection.prepare(
                "SELECT id, proposed_json, status FROM change_blueprint_patches
                 WHERE project_id = ?1 AND blueprint_id = ?2 ORDER BY position",
            )?;
            let patches = statement.query_map(params![project_id, artifact_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for patch in patches {
                let (id, proposed, status) = patch?;
                let value: serde_json::Value = serde_json::from_str(&proposed).unwrap_or_default();
                let file = value.get("filePath").and_then(|v| v.as_str()).unwrap_or("");
                text.push_str(&format!("patch {id}: {file} ({status})\n"));
            }
            Ok(Some((format!("Change Â· {title}"), text)))
        }
        "schema" => {
            let row: Option<(String, Option<String>)> = connection
                .query_row(
                    "SELECT name, description FROM schemas WHERE project_id = ?1 AND id = ?2",
                    params![project_id, artifact_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((name, description)) = row else {
                return Ok(None);
            };
            let mut text = format!(
                "name: {name}\ndescription: {}\n",
                description.unwrap_or_default()
            );
            let mut statement = connection.prepare(
                "SELECT name, field_type, required, constraints_json FROM schema_fields
                 WHERE project_id = ?1 AND schema_id = ?2 ORDER BY position",
            )?;
            let fields = statement.query_map(params![project_id, artifact_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?;
            for field in fields {
                let (name, field_type, required, constraints) = field?;
                text.push_str(&format!(
                    "field {name}: {field_type}{}{}\n",
                    if required != 0 { " required" } else { "" },
                    if constraints == "{}" {
                        String::new()
                    } else {
                        format!(" constraints {constraints}")
                    }
                ));
            }
            let mut statement = connection.prepare(
                "SELECT kind, target_schema_id, source_field FROM schema_relations
                 WHERE project_id = ?1 AND schema_id = ?2 ORDER BY position",
            )?;
            let relations = statement.query_map(params![project_id, artifact_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?;
            for relation in relations {
                let (kind, target, source_field) = relation?;
                text.push_str(&format!(
                    "relation {kind} -> {target}{}\n",
                    source_field
                        .map(|field| format!(" source {field}"))
                        .unwrap_or_default()
                ));
            }
            Ok(Some((format!("Schema Â· {name}"), text)))
        }
        "draft" => {
            let row: Option<(String, String, Option<String>, Option<String>, String)> = connection
                .query_row(
                    "SELECT name, kind, module, description, returns FROM draft_functions
                     WHERE project_id = ?1 AND id = ?2",
                    params![project_id, artifact_id],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()?;
            let Some((name, kind, module, description, returns)) = row else {
                return Ok(None);
            };
            let mut text = format!(
                "name: {name}\nkind: {kind}\nmodule: {}\ndescription: {}\nreturns: {returns}\n",
                module.unwrap_or_default(),
                description.unwrap_or_default()
            );
            let mut statement = connection.prepare(
                "SELECT name, field_type, required, default_value FROM draft_fn_inputs
                 WHERE project_id = ?1 AND fn_id = ?2 ORDER BY position",
            )?;
            let inputs = statement.query_map(params![project_id, artifact_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?;
            for input in inputs {
                let (name, field_type, required, default_value) = input?;
                text.push_str(&format!(
                    "input {name}: {field_type}{}{}\n",
                    if required != 0 { " required" } else { "" },
                    default_value
                        .map(|value| format!(" default {value}"))
                        .unwrap_or_default()
                ));
            }
            let mut statement = connection.prepare(
                "SELECT title, detail, code, language FROM draft_fn_steps
                 WHERE project_id = ?1 AND fn_id = ?2 ORDER BY position",
            )?;
            let steps = statement.query_map(params![project_id, artifact_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?;
            for step in steps {
                let (title, detail, code, language) = step?;
                text.push_str(&format!(
                    "step {title}: {detail}{}\n",
                    if language.trim().is_empty() {
                        String::new()
                    } else {
                        format!(" [{language}]")
                    }
                ));
                if !code.trim().is_empty() {
                    for line in code.lines() {
                        text.push_str(&format!("  {line}\n"));
                    }
                }
            }
            let mut statement = connection.prepare(
                "SELECT target_kind, target_id, kind, label FROM fn_schema_edges
                 WHERE project_id = ?1 AND fn_id = ?2 ORDER BY position",
            )?;
            let edges = statement.query_map(params![project_id, artifact_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?;
            for edge in edges {
                let (target_kind, target_id, kind, label) = edge?;
                text.push_str(&format!(
                    "edge {kind} {target_kind}:{target_id}{}\n",
                    label.map(|value| format!(" ({value})")).unwrap_or_default()
                ));
            }
            Ok(Some((format!("Draft Â· {name}"), text)))
        }
        "goal" => {
            let row: Option<(String, String, String)> = connection
                .query_row(
                    "SELECT title, intent, constraints_json FROM goals
                     WHERE project_id = ?1 AND id = ?2",
                    params![project_id, artifact_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            Ok(row.map(|(title, intent, constraints)| {
                let text =
                    format!("title: {title}\nintent: {intent}\nconstraints: {constraints}\n");
                (format!("Goal Â· {title}"), text)
            }))
        }
        "skill" => {
            let row: Option<(String, String, String)> = connection
                .query_row(
                    "SELECT name, description, instructions FROM skills
                     WHERE project_id = ?1 AND id = ?2",
                    params![project_id, artifact_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            Ok(row.map(|(name, description, instructions)| {
                let text = format!(
                    "name: {name}\ndescription: {description}\ninstructions:\n{instructions}\n"
                );
                (format!("Skill Â· {name}"), text)
            }))
        }
        "annotation" => {
            let row: Option<(String, String, String)> = connection
                .query_row(
                    "SELECT title, body, status FROM annotations
                     WHERE project_id = ?1 AND id = ?2",
                    params![project_id, artifact_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            Ok(row.map(|(title, body, status)| {
                let text = format!("title: {title}\nbody: {body}\nstatus: {status}\n");
                (format!("Annotation Â· {title}"), text)
            }))
        }
        _ => Ok(None),
    }
}

/// Picks a short subtitle from the first added line of a mutation diff.
pub(crate) fn artifact_subtitle(change_kind: &str, diff: Option<&str>) -> String {
    if change_kind == "added" {
        return "created".to_owned();
    }
    if change_kind == "removed" {
        return "removed".to_owned();
    }
    let Some(diff) = diff else {
        return "updated".to_owned();
    };
    for line in diff.lines() {
        if line.starts_with("+++") {
            continue;
        }
        let Some(text) = line.strip_prefix('+') else {
            continue;
        };
        let text = text.trim();
        if text.starts_with("field ") {
            return "field added".to_owned();
        }
        if text.starts_with("step ") {
            return "step added".to_owned();
        }
        if text.starts_with("relation ") {
            return "relation updated".to_owned();
        }
        if text.starts_with("input ") {
            return "input added".to_owned();
        }
        if text.starts_with("patch ") {
            return "patch added".to_owned();
        }
        if !text.is_empty() {
            return "updated".to_owned();
        }
    }
    "updated".to_owned()
}
