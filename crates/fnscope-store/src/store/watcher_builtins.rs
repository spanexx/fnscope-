//! Idempotent seeding of the two code-owned built-in watcher profiles.

use crate::*;
use anyhow::Result;
use chrono::Utc;
use fnscope_model::{FLOW_WATCHER_ID, PLANNING_WATCHER_ID};
use rusqlite::{params, Connection};

/// Default read-only tools string shared by seeded built-in profiles.
pub(crate) const BUILTIN_WATCHER_TOOLS: &str = r#"["goal.get","goal.list","skill.get","skill.list","blueprint.listSchemas","blueprint.listDrafts","blueprint.getSchema","blueprint.getDraft","blueprint.checkBlueprint","workspace.searchFunctions","workspace.getFunction","workspace.read_file","workspace.search_file","workspace.list_dir","workspace.traceSymbol","plan.list","plan.get","annotation.list","strategy.list","strategy.get"]"#;

/// Planning supervisor standing instructions seeded with the built-in profile.
pub(crate) const PLANNING_WATCHER_INSTRUCTIONS: &str = "You are the read-only Planning Watcher for this project.\nRun deterministic checks through the watcher harness first; do not edit files, goals, plans or annotations.\nReview goal coverage, plan staleness and progress. Compare the plan against standard expectations for this product type and suggest missing or novel features only as info findings. Remind the assistant to attach stored schemaIds (sch_...) and draftIds (dfn_...) to each done patch, rescanning and backfilling real scanned ids via plan.upsert after code-first work.\nReply with the watcher JSON verdict; never mutate the goal directly.";

/// Implementation-flow supervisor standing instructions seeded with the built-in profile.
pub(crate) const FLOW_WATCHER_INSTRUCTIONS: &str = "You are the read-only Implementation Flow Watcher for this project.\nCheck whether implementation work follows the active execution strategy from `.agents/strategy.yaml` or the built-in default (routes point at their skills): approved goal, quoted plan patches, linked tasks, guarded Change Blueprint links (planId/patchId/annotationIds) and verified resolution.\nDone patches must link stored schemaIds/draftIds while the Blueprint has records; report unlinked done patches as warn patches-no-blueprint-links and tell the assistant to call blueprint.listSchemas / blueprint.listDrafts (and workspace.scanProject for code-first work) before backfilling via plan.upsert.\nReport missing links as warnings and unknown references as errors. Never edit state; reply with the watcher JSON verdict.";

/// Inserts both built-in profiles when they are missing without overwriting user edits.
pub(crate) fn seed_builtin_watchers(connection: &Connection) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    for (id, name, instructions) in [
        (
            PLANNING_WATCHER_ID,
            "fnscope planning supervisor",
            PLANNING_WATCHER_INSTRUCTIONS,
        ),
        (
            FLOW_WATCHER_ID,
            "fnscope implementation-flow supervisor",
            FLOW_WATCHER_INSTRUCTIONS,
        ),
    ] {
        connection.execute(
            "INSERT OR IGNORE INTO watcher_profiles
             (id, name, enabled, engine_id, model, thinking, instructions,
              allowed_tools_json, mode, countdown_seconds, presence_aware,
              max_consecutive_turns, session_policy, created_at, updated_at)
             VALUES (?1, ?2, 1, '', NULL, NULL, ?3, ?4, 'nudge', 20, 1, 5,
                     'persistent', ?5, ?5)",
            params![id, name, instructions, BUILTIN_WATCHER_TOOLS, now],
        )?;
    }
    Ok(())
}
