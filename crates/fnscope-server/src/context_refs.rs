//! Resolves explicit composer context targets into bounded prompt context.
//!
//! The same block is appended for built-in, OpenCode and external engines.
//! Explicit targets cap at four and share a 12,000-character budget.

use fnscope_model::{
    skill_folder_slug, type_name_key, ContextRef, DraftFnRecord, FnGraph, SchemaRecord,
    SkillRecord, GOAL_FILE_PATH,
};
use fnscope_store::Store;
use std::path::{Component, Path};
use std::sync::Arc;

/// Most explicit targets accepted for one prompt.
pub const MAX_CONTEXT_REFS: usize = 4;
/// Shared character budget for all resolved mention targets.
pub const CONTEXT_REF_BUDGET: usize = 12_000;

const VIEW_IDS: [&str; 5] = ["story", "map", "split", "raw", "node"];

fn clip_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn safe_relative_file(id: &str) -> bool {
    if id.trim().is_empty() {
        return false;
    }
    let path = Path::new(id);
    !path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn schema_block(store: &Store, root: &Path, schema: &SchemaRecord) -> String {
    let mut out = format!(
        "Context target: schema \"{}\" (id {})\n",
        schema.name, schema.id
    );
    if let Some(description) = &schema.description {
        if !description.trim().is_empty() {
            out.push_str(&format!("Description: {}\n", description.trim()));
        }
    }
    if schema.fields.is_empty() {
        out.push_str("Fields: none\n");
    } else {
        out.push_str("Fields:\n");
        for field in &schema.fields {
            out.push_str(&format!(
                "- {}: {} ({})\n",
                field.name,
                field.field_type,
                if field.required {
                    "required"
                } else {
                    "optional"
                }
            ));
        }
    }
    if let Ok(types) = store.list_types(root) {
        let schema_key = type_name_key(&schema.name);
        if let Some(linked) = types
            .iter()
            .find(|entry| type_name_key(&entry.name) == schema_key)
        {
            out.push_str(&format!(
                "Matching type/model: \"{}\" (id {})\n",
                linked.name, linked.id
            ));
        }
    }
    if !schema.relations.is_empty() {
        out.push_str("Relations:\n");
        for relation in &schema.relations {
            out.push_str(&format!(
                "- {} -> {} ({})\n",
                relation.kind, relation.target_schema_id, relation.id
            ));
        }
    }
    if let Ok(drafts) = store.list_drafts(root) {
        let touching: Vec<&DraftFnRecord> = drafts
            .iter()
            .filter(|draft| {
                draft
                    .edges
                    .iter()
                    .any(|edge| edge.targets_schema() && edge.target_id == schema.id)
            })
            .collect();
        if !touching.is_empty() {
            out.push_str("Drafts touching it: ");
            out.push_str(
                &touching
                    .iter()
                    .map(|draft| format!("{} ({})", draft.name, draft.id))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            out.push('\n');
        }
    }
    out
}

fn draft_block(draft: &DraftFnRecord) -> String {
    let mut out = format!(
        "Context target: draft \"{}\" ({}, id {})\n",
        draft.name, draft.kind, draft.id
    );
    if let Some(description) = &draft.description {
        if !description.trim().is_empty() {
            out.push_str(&format!("Description: {}\n", description.trim()));
        }
    }
    if let Some(module) = &draft.module {
        if !module.trim().is_empty() {
            out.push_str(&format!("Module: {module}\n"));
        }
    }
    if draft.inputs.is_empty() {
        out.push_str("Inputs: none\n");
    } else {
        out.push_str("Inputs:\n");
        for input in &draft.inputs {
            out.push_str(&format!(
                "- {}: {} ({})\n",
                input.name,
                input.field_type,
                if input.required {
                    "required"
                } else {
                    "optional"
                }
            ));
        }
    }
    out.push_str(&format!("Returns: {}\n", draft.returns));
    if !draft.steps.is_empty() {
        out.push_str("Steps:\n");
        for (index, step) in draft.steps.iter().enumerate() {
            out.push_str(&format!(
                "{}. {} — {}\n",
                index + 1,
                step.title,
                step.detail.trim()
            ));
        }
    }
    if !draft.edges.is_empty() {
        out.push_str("Edges:\n");
        for edge in &draft.edges {
            out.push_str(&format!(
                "- {} {} -> {}\n",
                edge.kind, edge.target_kind, edge.target_id
            ));
        }
    }
    out
}

fn type_block(store: &Store, root: &Path, definition: &fnscope_model::TypeDefinition) -> String {
    let mut out = format!(
        "Context target: {} \"{}\" (id {})\n",
        definition.kind, definition.name, definition.id
    );
    if let Some(description) = &definition.description {
        if !description.trim().is_empty() {
            out.push_str(&format!("Description: {}\n", description.trim()));
        }
    }
    if !definition.fields.is_empty() {
        out.push_str("Fields:\n");
        for field in &definition.fields {
            out.push_str(&format!(
                "- {}: {} ({})\n",
                field.name,
                field.field_type,
                if field.required {
                    "required"
                } else {
                    "optional"
                }
            ));
        }
    }
    if !definition.definition.trim().is_empty() {
        out.push_str(&format!(
            "Definition:\n{}\n",
            clip_chars(definition.definition.trim(), 2_000)
        ));
    }
    if let Some(source) = &definition.source_file {
        out.push_str(&format!("Source file: `{source}`\n"));
    }
    if let Ok(schemas) = store.list_schemas(root) {
        let type_key = type_name_key(&definition.name);
        if let Some(schema) = schemas
            .iter()
            .find(|entry| type_name_key(&entry.name) == type_key)
        {
            out.push_str(&format!(
                "Matching Blueprint schema: \"{}\" (id {})\n",
                schema.name, schema.id
            ));
        }
    }
    out
}

/// Most annotations rendered in one all-open `@annotation` context block.
pub const ANNOTATION_CONTEXT_LIMIT: usize = 25;

fn annotation_block(store: &Store, root: &Path, id: &str) -> Result<String, String> {
    let policy = "Annotation context (annotation turn policy: read-only for files; reply with planned proposals only; never edit files, run shells, or resolve annotations directly).";
    if id == "all" {
        let counts = store
            .annotation_counts(root)
            .map_err(|error| error.to_string())?;
        let mut active = store
            .list_annotations(root, Some("active"))
            .map_err(|error| error.to_string())?;
        let total = counts.open + counts.stale + counts.in_progress;
        let shown = active.len().min(ANNOTATION_CONTEXT_LIMIT);
        let mut out = String::from(policy);
        out.push('\n');
        if counts.in_progress > 0 {
            out.push_str(&format!(
                "All open annotations — showing {shown} of {total} open, {} stale, {} in progress.\n",
                counts.stale, counts.in_progress
            ));
        } else {
            out.push_str(&format!(
                "All open annotations — showing {shown} of {total} open, {} stale.\n",
                counts.stale
            ));
        }
        if total == 0 {
            return Ok(out.trim_end().to_owned());
        }
        active.truncate(shown);
        let mut groups: std::collections::BTreeMap<String, Vec<&fnscope_model::Annotation>> =
            std::collections::BTreeMap::new();
        for annotation in &active {
            let key = format!(
                "{}\u{1f}{}\u{1f}{}",
                annotation.target_kind,
                annotation.target_id,
                annotation.target_name.as_deref().unwrap_or("")
            );
            groups.entry(key).or_default().push(annotation);
        }
        for (key, items) in groups {
            let mut parts = key.split('\u{1f}');
            let kind = parts.next().unwrap_or("");
            let target_id = parts.next().unwrap_or("");
            let name = parts.next().unwrap_or("");
            let named = if name.is_empty() {
                String::new()
            } else {
                format!("\"{name}\" ")
            };
            out.push_str(&format!("\nTarget {kind} {named}({target_id}):\n"));
            for item in items {
                out.push_str(&format!(
                    "- [{}] {} (id {})\n",
                    item.status, item.title, item.id
                ));
            }
        }
        if shown < total {
            out.push_str(&format!(
                "\n[annotation list truncated; showing {shown} of {total} open, {} stale, {} in progress]\n",
                counts.stale, counts.in_progress
            ));
        }
        Ok(out.trim_end().to_owned())
    } else {
        let detail = store
            .annotation_detail(root, id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("unknown context target: annotation:{id}"))?;
        let annotation = &detail.annotation;
        let mut out = String::from(policy);
        out.push('\n');
        out.push_str(&format!(
            "Annotation [{}] \"{}\" (id {})\nTarget: {} \"{}\" ({})\n",
            annotation.status,
            annotation.title,
            annotation.id,
            annotation.target_kind,
            annotation
                .target_name
                .as_deref()
                .unwrap_or(&annotation.target_id),
            annotation.target_id
        ));
        if let Some(by) = &annotation.resolved_by {
            out.push_str(&format!("Resolved by: {by}\n"));
        }
        out.push_str("Details:\n");
        out.push_str(&clip_chars(annotation.body.trim(), 2_000));
        out.push('\n');
        if !detail.replies.is_empty() {
            out.push_str("Replies and planned proposals:\n");
            for reply in &detail.replies {
                out.push_str(&format!(
                    "- {} [{}]{}: {}\n",
                    reply.author,
                    reply.status,
                    reply
                        .change_id
                        .as_deref()
                        .map(|change| format!(" link {change}"))
                        .unwrap_or_default(),
                    clip_chars(reply.body.trim(), 500)
                ));
            }
        }
        Ok(out.trim_end().to_owned())
    }
}

fn goal_block(store: &Store, root: &Path, id: &str) -> Result<String, String> {
    let goal = if id.trim().is_empty() {
        let state = store.goal_state(root).map_err(|error| error.to_string())?;
        match state.active_goal_id {
            Some(goal_id) => store
                .get_goal(root, &goal_id)
                .map_err(|error| error.to_string())?,
            None => None,
        }
    } else {
        store
            .get_goal(root, id)
            .map_err(|error| error.to_string())?
    }
    .ok_or_else(|| format!("unknown context target: goal:{id}"))?;
    let mut out = format!(
        "Context target: goal \"{}\" (id {}, revision {}, file `{GOAL_FILE_PATH}`)\nIntent:\n{}\n",
        goal.title,
        goal.id,
        goal.revision,
        clip_chars(&goal.intent, 3_000)
    );
    if !goal.constraints.is_empty() {
        out.push_str("Constraints:\n");
        for constraint in &goal.constraints {
            out.push_str(&format!("- {constraint}\n"));
        }
    }
    Ok(out)
}

fn skill_block(store: &Store, root: &Path, id: &str) -> Result<String, String> {
    let skill: SkillRecord = if id.trim().is_empty() {
        let state = store.goal_state(root).map_err(|error| error.to_string())?;
        store
            .get_skill(root, &state.active_skill_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "unknown context target: skill:<active>".to_owned())?
    } else {
        store
            .get_skill(root, id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("unknown context target: skill:{id}"))?
    };
    let slug = skill_folder_slug(&skill);
    Ok(format!(
        "Context target: skill \"{}\" (id {}, file `.agents/skills/{slug}/SKILL.md`)\nDescription: {}\nInstructions:\n{}\n",
        skill.name,
        skill.id,
        skill.description.trim(),
        clip_chars(&skill.instructions, 4_000)
    ))
}

/// Resolves explicit mentions to a bounded prompt block. Errors are user-facing 400 messages.
pub fn resolve_context_refs(
    store: &Arc<Store>,
    root: &Path,
    graph: &FnGraph,
    scope_label: &str,
    refs: &[ContextRef],
) -> Result<String, String> {
    let mut unique: Vec<(String, String)> = Vec::new();
    for item in refs {
        let kind = item.kind.trim().to_ascii_lowercase();
        let kind = if kind == "model" {
            "type".to_owned()
        } else {
            kind
        };
        let id = item.id.trim().to_owned();
        if kind.is_empty() {
            return Err("context target kind is required".to_owned());
        }
        if kind != "project" && kind != "goal" && kind != "skill" && id.is_empty() {
            return Err(format!("context target id is required for {kind}"));
        }
        if !unique.contains(&(kind.clone(), id.clone())) {
            unique.push((kind, id));
        }
    }
    if unique.len() > MAX_CONTEXT_REFS {
        return Err(format!(
            "at most {MAX_CONTEXT_REFS} context targets are allowed per prompt"
        ));
    }
    if unique.is_empty() {
        return Ok(String::new());
    }

    let mut blocks: Vec<String> = Vec::new();
    for (kind, id) in unique {
        let block = match kind.as_str() {
            "project" => {
                let (scope, _) = crate::assistant::build_scope_context(graph, scope_label);
                format!("Context target: project \"{scope_label}\"\n{scope}")
            }
            "view" => {
                if !VIEW_IDS.contains(&id.as_str()) {
                    return Err(format!("unknown context target: view:{id}"));
                }
                format!(
                    "Context target: view `{id}` (the current canvas view; use the screen snapshot for visible selection)."
                )
            }
            "schema" => {
                let schema = store
                    .get_schema(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: schema:{id}"))?;
                schema_block(store, root, &schema)
            }
            "type" => {
                let definition = store
                    .get_type(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: type:{id}"))?;
                type_block(store, root, &definition)
            }
            "draft" => {
                let draft = store
                    .get_draft(root, &id)
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("unknown context target: draft:{id}"))?;
                draft_block(&draft)
            }
            "annotation" => annotation_block(store, root, &id)?,
            "function" => {
                if !graph.functions.iter().any(|function| function.id == id) {
                    return Err(format!("unknown context target: function:{id}"));
                }
                let (text, _) = crate::assistant::build_context(graph, scope_label, &id, &[])?;
                text
            }
            "file" => {
                if !safe_relative_file(&id) {
                    return Err(format!("invalid file context target: {id}"));
                }
                let functions: Vec<_> = graph
                    .functions
                    .iter()
                    .filter(|function| function.file_path == id)
                    .collect();
                let mut out = format!("Context target: file `{id}`\n");
                if functions.is_empty() {
                    out.push_str("No scanned functions in this file.\n");
                } else {
                    out.push_str("Functions in file:\n");
                    for function in functions {
                        out.push_str(&format!(
                            "- {} ({}) line {} id {}\n",
                            function.name, function.module, function.line, function.id
                        ));
                    }
                }
                let path = root.join(&id);
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let total = text.chars().count();
                    if total > 4_000 {
                        out.push_str(&format!(
                            "Source excerpt (first 4000 of {total} characters; not the whole file):\n"
                        ));
                    } else {
                        out.push_str("Source excerpt:\n");
                    }
                    out.push_str(&clip_chars(&text, 4_000));
                    out.push('\n');
                }
                out
            }
            "goal" => goal_block(store, root, &id)?,
            "skill" => skill_block(store, root, &id)?,
            other => return Err(format!("unknown context target kind: {other}")),
        };
        blocks.push(block.trim().to_owned());
    }

    let mut out = String::from(
        "Mentioned context targets:\nTreat these mentioned targets as the subject unless the question says otherwise.\n",
    );
    let mut used = 0usize;
    let mut truncated = false;
    for (index, block) in blocks.iter().enumerate() {
        let remaining = CONTEXT_REF_BUDGET.saturating_sub(used);
        if remaining == 0 {
            truncated = true;
            break;
        }
        let clipped = clip_chars(block, remaining);
        let spent = clipped.chars().count();
        used += spent;
        out.push('\n');
        out.push_str(&clipped);
        out.push('\n');
        if spent < block.chars().count() {
            truncated = true;
            let omitted = blocks.len().saturating_sub(index + 1);
            out.push_str(&format!(
                "[context truncated at {CONTEXT_REF_BUDGET} chars; {omitted} more target(s) omitted]\n"
            ));
            break;
        }
    }
    if truncated && !out.contains("[context truncated") {
        out.push_str(&format!(
            "[context truncated at {CONTEXT_REF_BUDGET} chars]\n"
        ));
    }
    Ok(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{
        Annotation, DraftFnInput, DraftFnStep, FnRecord, ProjectBlueprint, ReturnShape,
        SchemaField, Step, StepKind, TypeDefinition,
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_project() -> (std::path::PathBuf, Arc<Store>, std::path::PathBuf, FnGraph) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("fnscope-context-refs-{stamp}"));
        let root = base.join("project");
        std::fs::create_dir_all(&root).expect("root");
        let store = Arc::new(Store::open(base.join("fnscope.db")).expect("store"));
        let blueprint = ProjectBlueprint {
            name: "Demo".to_owned(),
            language: "TypeScript".to_owned(),
            framework: None,
            database: None,
            notes: None,
        };
        store.create_project(&root, &blueprint).expect("project");
        let schema = store
            .create_schema(
                &root,
                &SchemaRecord {
                    id: String::new(),
                    name: "Wallet".to_owned(),
                    description: Some("Stores guest credit.".to_owned()),
                    fields: vec![SchemaField {
                        id: String::new(),
                        name: "id".to_owned(),
                        field_type: "uuid".to_owned(),
                        required: true,
                        constraints: Default::default(),
                    }],
                    relations: Vec::new(),
                    origin: "authored".to_owned(),
                    source_file: None,
                },
            )
            .expect("schema");
        assert!(matches!(
            schema,
            fnscope_store::CreateSchemaOutcome::Created(_)
        ));
        let draft = store
            .create_draft(
                &root,
                &DraftFnRecord {
                    id: String::new(),
                    kind: "function".to_owned(),
                    name: "topUp".to_owned(),
                    module: None,
                    description: Some("Adds credit.".to_owned()),
                    inputs: vec![DraftFnInput {
                        id: String::new(),
                        name: "walletId".to_owned(),
                        field_type: "uuid".to_owned(),
                        required: true,
                        default: None,
                    }],
                    steps: vec![DraftFnStep {
                        id: String::new(),
                        title: "Load wallet".to_owned(),
                        detail: String::new(),
                        code: String::new(),
                        language: String::new(),
                    }],
                    returns: "Wallet".to_owned(),
                    errors: Vec::new(),
                    edges: Vec::new(),
                },
            )
            .expect("draft");
        assert!(matches!(
            draft,
            fnscope_store::CreateDraftOutcome::Created(_)
        ));
        store
            .create_goal(
                &root,
                "Wallet goal",
                "Let guests top up credit",
                Vec::new(),
                "test",
            )
            .expect("goal");
        store
            .create_skill(
                &root,
                "Domain first",
                "entities first",
                "Plan entities then drafts",
            )
            .expect("skill");
        let function = FnRecord {
            id: "fn_top_up".to_owned(),
            name: "topUp".to_owned(),
            module: "src/wallet.ts".to_owned(),
            file_path: "src/wallet.ts".to_owned(),
            line: 1,
            ast_hash: format!("sha256:{}", "a".repeat(64)),
            steps: vec![Step {
                id: "step-1".to_owned(),
                kind: StepKind::Return,
                title: "Return wallet".to_owned(),
                ..Step::default()
            }],
            returns: ReturnShape {
                type_: "Wallet".to_owned(),
                fields: Vec::new(),
            },
            ..FnRecord::default()
        };
        let graph = FnGraph {
            root_dir: root.to_string_lossy().into_owned(),
            functions: vec![function],
            ..FnGraph::default()
        };
        (base, store, root, graph)
    }

    fn r(kind: &str, id: &str) -> ContextRef {
        ContextRef {
            kind: kind.to_owned(),
            id: id.to_owned(),
        }
    }

    #[test]
    fn resolves_schema_draft_goal_skill_function_and_file_targets() {
        let (base, store, root, graph) = temp_project();
        let goal = store
            .goal_state(&root)
            .expect("state")
            .active_goal_id
            .expect("goal");
        let skill = store
            .list_skills(&root)
            .expect("skills")
            .into_iter()
            .find(|skill| !skill.builtin)
            .expect("custom skill");
        let schema_id = store.list_schemas(&root).expect("schemas")[0].id.clone();
        let draft_id = store.list_drafts(&root).expect("drafts")[0].id.clone();
        let definition = store
            .create_type(
                &root,
                &TypeDefinition {
                    name: "Wallet".to_owned(),
                    kind: "model".to_owned(),
                    description: Some("Wallet domain model".to_owned()),
                    fields: vec![SchemaField {
                        id: String::new(),
                        name: "balance".to_owned(),
                        field_type: "money".to_owned(),
                        required: true,
                        constraints: Default::default(),
                    }],
                    definition: "type Wallet = { id: string; balance: money }".to_owned(),
                    ..TypeDefinition::default()
                },
            )
            .expect("type");

        let missing =
            resolve_context_refs(&store, &root, &graph, "Demo", &[r("schema", "sch_missing")])
                .expect_err("unknown schema must fail");
        assert!(missing.contains("unknown context target: schema:sch_missing"));

        let block = resolve_context_refs(
            &store,
            &root,
            &graph,
            "Demo",
            &[
                r("schema", &schema_id),
                r("draft", &draft_id),
                r("goal", &goal),
                r("skill", &skill.id),
            ],
        )
        .expect("resolved");
        assert!(block.contains("Mentioned context targets"));
        assert!(block.contains("schema \"Wallet\""));
        assert!(block.contains("Fields:\n- id: uuid (required)"));
        assert!(block.contains("Matching type/model: \"Wallet\""));
        assert!(block.contains("draft \"topUp\""));
        assert!(block.contains("Load wallet"));
        assert!(block.contains("goal \"Wallet goal\""));
        assert!(block.contains("skill \"Domain first\""));
        assert!(block.contains(".agents/skills/"));

        let function_block = resolve_context_refs(
            &store,
            &root,
            &graph,
            "Demo",
            &[
                r("function", "fn_top_up"),
                r("view", "node"),
                r("file", "src/wallet.ts"),
                r("project", ""),
            ],
        )
        .expect("function");
        assert!(function_block.contains("topUp"));
        assert!(function_block.contains("view `node`"));
        assert!(function_block.contains("file `src/wallet.ts`"));
        assert!(function_block.contains("Context target: project \"Demo\""));
        let type_block =
            resolve_context_refs(&store, &root, &graph, "Demo", &[r("model", &definition.id)])
                .expect("model alias resolves type");
        assert!(type_block.contains("Context target: model \"Wallet\""));
        assert!(type_block.contains("Wallet domain model"));
        assert!(type_block.contains("- balance: money (required)"));
        assert!(type_block.contains("type Wallet = { id: string; balance: money }"));
        assert!(type_block.contains("Matching Blueprint schema: \"Wallet\""));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn dedupes_duplicate_targets_before_applying_the_four_target_limit() {
        let (base, store, root, graph) = temp_project();
        let deduped = resolve_context_refs(
            &store,
            &root,
            &graph,
            "Demo",
            &[r("view", "node"), r("view", "node"), r("view", "story")],
        )
        .expect("duplicates do not count toward the limit");
        assert!(deduped.contains("view `node`"));
        assert!(deduped.contains("view `story`"));

        let five = resolve_context_refs(
            &store,
            &root,
            &graph,
            "Demo",
            &[
                r("project", ""),
                r("view", "node"),
                r("file", "src/wallet.ts"),
                r("function", "fn_top_up"),
                r("goal", ""),
            ],
        )
        .expect_err("five unique targets must fail");
        assert!(five.contains("at most 4"));

        let invalid_kind = resolve_context_refs(&store, &root, &graph, "Demo", &[r("widget", "x")])
            .expect_err("unknown kind must fail");
        assert!(invalid_kind.contains("unknown context target kind: widget"));

        // Five unique targets even with duplicates are still five unique.
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn rejects_traversal_and_deferred_type_targets() {
        let (base, store, root, graph) = temp_project();
        let traversal =
            resolve_context_refs(&store, &root, &graph, "Demo", &[r("file", "../secret")])
                .expect_err("traversal must fail");
        assert!(traversal.contains("invalid file context target"));
        let unknown_type =
            resolve_context_refs(&store, &root, &graph, "Demo", &[r("type", "missing")])
                .expect_err("unknown type must fail");
        assert!(unknown_type.contains("unknown context target: type:missing"));
        let model = resolve_context_refs(&store, &root, &graph, "Demo", &[r("model", "missing")])
            .expect_err("unknown model alias must report type");
        assert!(model.contains("unknown context target: type:missing"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn clips_resolved_context_to_the_shared_budget() {
        let (base, store, root, graph) = temp_project();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(root.join(name), "x".repeat(6_000)).expect("fixture file");
        }
        let block = resolve_context_refs(
            &store,
            &root,
            &graph,
            "Demo",
            &[r("file", "a.txt"), r("file", "b.txt"), r("file", "c.txt")],
        )
        .expect("resolved");
        assert!(block.contains("[context truncated at 12000 chars"));
        assert!(block.chars().count() <= CONTEXT_REF_BUDGET + 180);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn annotation_context_shows_exact_counts_and_excludes_resolved_and_dismissed() {
        let (base, store, root, graph) = temp_project();
        let schema_id = store.list_schemas(&root).expect("schemas")[0].id.clone();
        let mut created = Vec::new();
        for index in 0..32 {
            let annotation = store
                .create_annotation(
                    &root,
                    &Annotation {
                        target_kind: "schema".to_owned(),
                        target_id: schema_id.clone(),
                        target_name: Some("Wallet".to_owned()),
                        title: format!("Annotation {index}"),
                        body: format!("Body {index}"),
                        ..Annotation::default()
                    },
                )
                .expect("annotation");
            created.push(annotation);
        }
        for annotation in created.iter().skip(25).take(5) {
            store
                .set_annotation_status(&root, &annotation.id, "stale", None)
                .expect("stale");
        }
        let resolved = created[30].clone();
        store
            .set_annotation_status(&root, &resolved.id, "resolved", Some("user"))
            .expect("resolved");
        let dismissed = created[31].clone();
        store
            .set_annotation_status(&root, &dismissed.id, "dismissed", None)
            .expect("dismissed");

        let block = resolve_context_refs(&store, &root, &graph, "Demo", &[r("annotation", "all")])
            .expect("all open annotations");
        assert!(block.contains("annotation turn policy: read-only"));
        assert!(block.contains("showing 25 of 30 open, 5 stale"));
        assert!(block.contains("Target schema \"Wallet\""));
        assert!(!block.contains("Body 0"));
        assert!(!block.contains("Resolved by"));
        assert!(block.contains("Annotation 29"));

        store
            .set_annotation_status(&root, &created[5].id, "in_progress", None)
            .expect("in progress");
        let working =
            resolve_context_refs(&store, &root, &graph, "Demo", &[r("annotation", "all")])
                .expect("all open with working");
        assert!(working.contains("showing 25 of 30 open, 5 stale, 1 in progress"));

        let specific = created[2].clone();
        store
            .add_annotation_reply(
                &root,
                &specific.id,
                "agent",
                "Add an index and keep Room unchanged.",
                "planned",
                None,
            )
            .expect("reply");
        let detail = resolve_context_refs(
            &store,
            &root,
            &graph,
            "Demo",
            &[r("annotation", &specific.id)],
        )
        .expect("specific annotation");
        assert!(detail.contains("Annotation [open] \"Annotation 2\""));
        assert!(detail.contains("Body 2"));
        assert!(detail.contains("agent [planned]: Add an index"));
        assert!(!detail.contains("Body 0"));
        assert!(!detail.contains("Body 29"));
        let _ = std::fs::remove_dir_all(base);
    }
}
