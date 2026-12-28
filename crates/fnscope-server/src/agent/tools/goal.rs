//! Native goal, skill and plan tools shared by every agent engine.
//!
//! Agent code can read the user-owned goal, propose edits that wait for user
//! approval, inspect detachable skills and store ordered per-patch plans.
//! It can never approve a proposal or mutate the goal directly.

use fnscope_agent::{spill, Tool, ToolCall, ToolResult, ToolSpec};
use fnscope_model::{
    Annotation, AnnotationAnchor, AnnotationLineRange, PlanRecord, DEFAULT_SKILL_ID,
};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// One goal/skill/plan tool; `name` is the canonical catalog name.
pub struct GoalTool {
    name: &'static str,
    root: PathBuf,
    store: Arc<Store>,
    /// Effective tool interface (`mcp`, `cli`, `both` or `code`), used to surface
    /// the matching built-in cookbook in `skill.list`.
    tool_mode: String,
}

impl GoalTool {
    /// Builds one tool bound to a project root and store (MCP surface).
    pub fn new(name: &'static str, root: impl Into<PathBuf>, store: Arc<Store>) -> Self {
        Self {
            name,
            root: root.into(),
            store,
            tool_mode: "mcp".to_owned(),
        }
    }

    /// Selects the tool interface whose built-in cookbook should be listed.
    pub fn with_tool_mode(mut self, tool_mode: &str) -> Self {
        self.tool_mode = match tool_mode.trim().to_ascii_lowercase().as_str() {
            "cli" => "cli".to_owned(),
            "both" => "both".to_owned(),
            "code" => "code".to_owned(),
            _ => "mcp".to_owned(),
        };
        self
    }
}

/// Every goal, skill and plan tool to register for one turn.
pub fn goal_tools(
    root: impl Into<PathBuf>,
    store: Arc<Store>,
    tool_mode: &str,
) -> Vec<Box<dyn Tool>> {
    let root = root.into();
    [
        "goal.list",
        "goal.get",
        "goal.proposeEdit",
        "skill.list",
        "skill.get",
        "plan.list",
        "plan.get",
        "plan.upsert",
        "plan.delete",
        "annotation.list",
        "annotation.get",
        "annotation.note",
        "annotation.reply",
        "annotation.setStatus",
        "annotation.markInProgress",
    ]
    .into_iter()
    .map(|name| {
        Box::new(GoalTool::new(name, root.clone(), Arc::clone(&store)).with_tool_mode(tool_mode))
            as Box<dyn Tool>
    })
    .collect()
}

/// Reads an optional trimmed string argument.
fn text_arg(call: &ToolCall, key: &str) -> Option<String> {
    call.args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Reads an optional annotation sub-anchor (`afterStep`, `field`, `lineRange`).
///
/// Accepts the nested `anchor` object and the flat top-level keys so older
/// callers and concise payloads both work. Invalid ranges are ignored rather
/// than failing the note, because the store validates again on insert.
fn anchor_arg(call: &ToolCall) -> Option<AnnotationAnchor> {
    let nested = call.args.get("anchor").filter(|value| value.is_object());
    let read = |key: &str| -> Option<String> {
        nested
            .and_then(|anchor| anchor.get(key))
            .or_else(|| call.args.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let after_step = read("afterStep");
    let field = read("field");
    let range = nested
        .and_then(|anchor| anchor.get("lineRange"))
        .or_else(|| call.args.get("lineRange"));
    let line_range = range.and_then(|value| {
        let start = value.get("start").and_then(Value::as_u64)? as usize;
        let end = value.get("end").and_then(Value::as_u64)? as usize;
        if start == 0 || end == 0 || end < start {
            return None;
        }
        Some(AnnotationLineRange { start, end })
    });
    let anchor = AnnotationAnchor {
        after_step,
        field,
        line_range,
    };
    (!anchor.is_empty()).then_some(anchor)
}

/// Accepts constraints as a JSON string array or newline-separated text.
fn constraints_arg(call: &ToolCall) -> Option<Vec<String>> {
    let value = call.args.get("constraints")?;
    Some(match value {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::String(text) => text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    })
}

/// Characters of a spilled goal payload kept inline as the opening preview.
const GOAL_PREVIEW_CHARS: usize = 2_000;
/// Most outline entries returned for one spilled goal.
const MAX_GOAL_OUTLINE: usize = 40;
/// Longest heading text kept in one outline entry.
const MAX_OUTLINE_HEADING_CHARS: usize = 120;
/// Most "sections not shown" names spelled out in the warning.
const MAX_MISSING_NAMES: usize = 10;

/// One addressable section of the serialized goal payload.
#[derive(Clone, Debug, PartialEq, Eq)]
struct GoalSection {
    heading: String,
    level: usize,
    line: usize,
    char_offset: usize,
    char_length: usize,
}

impl GoalSection {
    /// Wire shape consumed by the model when it pages the spill file.
    fn to_json(&self) -> Value {
        json!({
            "heading": self.heading,
            "level": self.level,
            "line": self.line,
            "charOffset": self.char_offset,
            "charLength": self.char_length,
        })
    }
}

/// Keeps a heading readable without letting one line dominate the observation.
fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut out: String = value.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// 1-based line containing one char offset.
fn line_at(chars: &[char], offset: usize) -> usize {
    1 + chars[..offset.min(chars.len())]
        .iter()
        .filter(|character| **character == '\n')
        .count()
}

/// Finds `needle` in `haystack` at or after `from`.
fn find_chars(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (from..=haystack.len() - needle.len())
        .find(|start| haystack[*start..*start + needle.len()] == needle[..])
}

/// Markdown headings embedded in the serialized JSON strings.
///
/// The payload is JSON, so a heading in the goal intent arrives as either a
/// literal newline (pretty printing) or the two characters `\n`; both count as
/// a line start so offsets always index the exact spilled text.
fn markdown_sections(text: &str) -> Vec<GoalSection> {
    let chars: Vec<char> = text.chars().collect();
    let mut starts: Vec<(usize, usize, String)> = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] != '#' {
            index += 1;
            continue;
        }
        let at_line_start = index == 0
            || chars[index - 1] == '\n'
            || chars[index - 1] == '"'
            || (index >= 2 && chars[index - 1] == 'n' && chars[index - 2] == '\\');
        if !at_line_start {
            index += 1;
            continue;
        }
        let mut level = 0usize;
        while level < 6 && index + level < chars.len() && chars[index + level] == '#' {
            level += 1;
        }
        let after = index + level;
        if level == 0 || after >= chars.len() || chars[after] != ' ' {
            index += 1;
            continue;
        }
        let text_start = after + 1;
        let mut end = text_start;
        while end < chars.len() {
            match chars[end] {
                '\n' | '"' => break,
                '\\' if end + 1 < chars.len() && chars[end + 1] == 'n' => break,
                '\\' if end + 1 < chars.len() => end += 2,
                _ => end += 1,
            }
        }
        let raw: String = chars[text_start..end].iter().collect();
        let heading = serde_json::from_str::<String>(&format!("\"{raw}\"")).unwrap_or(raw);
        starts.push((index, level, heading));
        index = end;
    }
    let total = chars.len();
    starts
        .iter()
        .enumerate()
        .map(|(position, (start, level, heading))| {
            let end = starts.get(position + 1).map(|next| next.0).unwrap_or(total);
            GoalSection {
                heading: truncate_chars(heading, MAX_OUTLINE_HEADING_CHARS),
                level: *level,
                line: line_at(&chars, *start),
                char_offset: *start,
                char_length: end.saturating_sub(*start),
            }
        })
        .collect()
}

/// One section per top-level payload key, used when the goal has no headings.
fn key_sections(text: &str, payload: &Value) -> Vec<GoalSection> {
    let chars: Vec<char> = text.chars().collect();
    let Some(object) = payload.as_object() else {
        return Vec::new();
    };
    let mut starts: Vec<(usize, String)> = Vec::new();
    let mut cursor = 0usize;
    for key in object.keys() {
        let needle: Vec<char> = format!("\"{key}\":").chars().collect();
        if let Some(found) = find_chars(&chars, &needle, cursor) {
            starts.push((found, key.clone()));
            cursor = found + needle.len();
        }
    }
    let total = chars.len();
    starts
        .iter()
        .enumerate()
        .map(|(position, (start, heading))| GoalSection {
            heading: heading.clone(),
            level: 1,
            line: line_at(&chars, *start),
            char_offset: *start,
            char_length: starts
                .get(position + 1)
                .map(|next| next.0)
                .unwrap_or(total)
                .saturating_sub(*start),
        })
        .collect()
}

/// Outline for a spilled goal: markdown headings when present, else JSON keys.
///
/// Returns the capped entries and whether more sections were dropped.
fn goal_outline(text: &str, payload: &Value) -> (Vec<GoalSection>, bool) {
    let mut sections = markdown_sections(text);
    if sections.is_empty() {
        sections = key_sections(text, payload);
    }
    let capped = sections.len() > MAX_GOAL_OUTLINE;
    sections.truncate(MAX_GOAL_OUTLINE);
    (sections, capped)
}

impl Tool for GoalTool {
    fn spec(&self) -> ToolSpec {
        let description = match self.name {
            "goal.list" => "List every project goal and the active goal/skill pointers.",
            "goal.get" => "Read one goal (default: the active goal) with revisions and plans.",
            "goal.proposeEdit" => {
                "Propose an edit to the user-owned goal. This only records a proposed revision; the user must approve it."
            }
            "skill.list" => {
                "List the builtin and custom planning skills and the active skill."
            }
            "skill.get" => {
                "Read one planning skill (default: the active skill) with its instructions."
            }
            "plan.list" => "List saved plans, optionally filtered by goalId.",
            "plan.get" => "Read one plan with its ordered patches.",
            "plan.upsert" => {
                "Create or replace a goal-driven plan. Patches are ordered; schemaIds and draftIds must exist in the project blueprint; dependsOn lists earlier patch ids."
            }
            "plan.delete" => "Delete one saved plan.",
            "annotation.list" => {
                "List project annotations with exact counts; optional status filter open, stale, in_progress, resolved, dismissed, active or all."
            }
            "annotation.get" => "Read one annotation with its replies and planned proposals.",
            "annotation.reply" => {
                "Add a planned proposal reply to an active annotation. Agents can never resolve, dismiss or edit annotations."
            }
            "annotation.note" => {
                "Create a new open annotation note authored by the assistant for follow-up work."
            }
            "annotation.setStatus" => {
                "Set one of your own agent-authored annotation notes to open or in_progress. Agents cannot change user annotations or resolve/dismiss notes."
            }
            "annotation.markInProgress" => {
                "Mark an agent-authored annotation note you own as in_progress. Agents may only move their own notes between open and in_progress."
            }
            _ => "Goal workspace tool.",
        };
        let parameters = match self.name {
            "goal.proposeEdit" => json!({
                "type": "object",
                "properties": {
                    "goalId": { "type": "string" },
                    "title": { "type": "string" },
                    "intent": { "type": "string" },
                    "constraints": {
                        "anyOf": [
                            { "type": "array", "items": { "type": "string" } },
                            { "type": "string" }
                        ]
                    },
                    "note": { "type": "string" }
                },
                "additionalProperties": false
            }),
            "goal.get" | "plan.list" => json!({
                "type": "object",
                "properties": { "goalId": { "type": "string" } },
                "additionalProperties": false
            }),
            "skill.get" => json!({
                "type": "object",
                "properties": { "skillId": { "type": "string" } },
                "additionalProperties": false
            }),
            "plan.get" | "plan.delete" => json!({
                "type": "object",
                "properties": { "planId": { "type": "string" } },
                "required": ["planId"],
                "additionalProperties": false
            }),
            "plan.upsert" => json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "goalId": { "type": "string" },
                    "skillId": { "type": "string" },
                    "title": { "type": "string" },
                    "summary": { "type": "string" },
                    "goalRevision": { "type": "integer" },
                    "patches": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "title": { "type": "string" },
                                "summary": { "type": "string" },
                                "status": { "type": "string", "enum": ["planned", "in_progress", "done"] },
                                "schemaIds": { "type": "array", "items": { "type": "string" } },
                                "draftIds": { "type": "array", "items": { "type": "string" } },
                                "dependsOn": { "type": "array", "items": { "type": "string" } }
                            },
                            "required": ["title"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["title", "patches"],
                "additionalProperties": false
            }),
            "annotation.list" => json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["open", "stale", "resolved", "dismissed", "active", "all"] }
                },
                "additionalProperties": false
            }),
            "annotation.get" => json!({
                "type": "object",
                "properties": { "annotationId": { "type": "string" } },
                "required": ["annotationId"],
                "additionalProperties": false
            }),
            "annotation.reply" => json!({
                "type": "object",
                "properties": {
                    "annotationId": { "type": "string" },
                    "body": { "type": "string" },
                    "changeId": { "type": "string" }
                },
                "required": ["annotationId", "body"],
                "additionalProperties": false
            }),
            "annotation.note" => json!({
                "type": "object",
                "properties": {
                    "targetKind": { "type": "string", "enum": ["schema", "draft", "function", "type", "project"] },
                    "targetId": { "type": "string" },
                    "targetName": { "type": "string" },
                    "title": { "type": "string" },
                    "body": { "type": "string" },
                    "anchor": {
                        "type": "object",
                        "properties": {
                            "afterStep": { "type": "string" },
                            "field": { "type": "string" },
                            "lineRange": {
                                "type": "object",
                                "properties": {
                                    "start": { "type": "integer", "minimum": 1 },
                                    "end": { "type": "integer", "minimum": 1 }
                                },
                                "required": ["start", "end"],
                                "additionalProperties": false
                            }
                        },
                        "additionalProperties": false
                    }
                },
                "required": ["targetKind", "targetId", "title", "body"],
                "additionalProperties": false
            }),
            "annotation.setStatus" => json!({
                "type": "object",
                "properties": {
                    "annotationId": { "type": "string" },
                    "status": { "type": "string", "enum": ["open", "in_progress"] }
                },
                "required": ["annotationId", "status"],
                "additionalProperties": false
            }),
            "annotation.markInProgress" => json!({
                "type": "object",
                "properties": { "annotationId": { "type": "string" } },
                "required": ["annotationId"],
                "additionalProperties": false
            }),
            _ => json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        };
        ToolSpec {
            name: self.name.to_owned(),
            description: description.to_owned(),
            parameters,
        }
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let root = self.root.as_path();
        match self.name {
            "goal.list" => match (self.store.list_goals(root), self.store.goal_state(root)) {
                (Ok(goals), Ok(state)) => ToolResult::done(
                    format!("{} goal(s)", goals.len()),
                    json!({ "goals": goals, "state": state }),
                ),
                (Err(error), _) | (_, Err(error)) => {
                    ToolResult::failed(format!("could not read goals: {error}"))
                }
            },
            "goal.get" => {
                let explicit = text_arg(call, "goalId");
                let goal_id = if let Some(id) = explicit {
                    Some(id)
                } else {
                    match self.store.goal_state(root) {
                        Ok(state) => state.active_goal_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    }
                };
                let Some(goal_id) = goal_id else {
                    return ToolResult::failed("no active goal yet; import or create a goal first");
                };
                match self.store.get_goal(root, &goal_id) {
                    Ok(Some(goal)) => {
                        let revisions = self
                            .store
                            .goal_revisions(root, &goal_id)
                            .unwrap_or_default();
                        let plans = self
                            .store
                            .plans_for_goal(root, &goal_id)
                            .unwrap_or_default();
                        let payload =
                            json!({ "goal": goal, "revisions": revisions, "plans": plans });
                        let full_text = match serde_json::to_string_pretty(&payload) {
                            Ok(text) => text,
                            Err(_) => {
                                return ToolResult::done(
                                    format!("goal {} at revision {}", goal.title, goal.revision),
                                    payload,
                                )
                            }
                        };
                        let full_chars = full_text.chars().count();
                        if full_chars <= fnscope_agent::tool::MAX_OBSERVATION_CHARS {
                            return ToolResult::done(
                                format!("goal {} at revision {}", goal.title, goal.revision),
                                payload,
                            );
                        }
                        // ToolCall carries no execution scope. The goal id is a stable
                        // folder component for this payload; the stale sweep removes it.
                        let scope = if goal.id.trim().is_empty() {
                            "goal"
                        } else {
                            goal.id.as_str()
                        };
                        let spill_path =
                            match spill::write_file(scope, "mcp-goal.get.json", &full_text) {
                                Ok(path) => path.to_string_lossy().into_owned(),
                                // Without a readable file the generic spill still bounds it.
                                Err(_) => {
                                    return ToolResult::done(
                                        format!(
                                            "goal {} at revision {}",
                                            goal.title, goal.revision
                                        ),
                                        payload,
                                    )
                                }
                            };
                        let (outline, capped) = goal_outline(&full_text, &payload);
                        let preview = spill::head_preview(&full_text, GOAL_PREVIEW_CHARS);
                        let shown = preview.chars().count();
                        let not_shown: Vec<String> = outline
                            .iter()
                            .filter(|section| section.char_offset >= GOAL_PREVIEW_CHARS)
                            .map(|section| section.heading.clone())
                            .collect();
                        let names = if not_shown.is_empty() {
                            "none listed in the outline".to_owned()
                        } else {
                            let mut names: Vec<String> =
                                not_shown.iter().take(MAX_MISSING_NAMES).cloned().collect();
                            if not_shown.len() > MAX_MISSING_NAMES {
                                names.push(format!(
                                    "and {} more",
                                    not_shown.len() - MAX_MISSING_NAMES
                                ));
                            }
                            names.join(", ")
                        };
                        let mut incomplete = format!(
                            "INCOMPLETE: showing {shown} of {full_chars} chars. Sections not shown: {names}. Read the remaining sections before creating plans or claiming you read the full goal."
                        );
                        if capped {
                            incomplete.push_str(&format!(
                                " Outline capped at {MAX_GOAL_OUTLINE} sections."
                            ));
                        }
                        // read_file pages by line, so the recipe uses the outline's line,
                        // while charOffset marks the exact section start in the file.
                        let paging = format!(
                            "workspace.read_file {{ path: {spill_path}, offset: <outline.line>, limit: 2000 }} for each outline entry (charOffset is the exact section start), or workspace.search_file for a heading."
                        );
                        ToolResult::done(
                            format!(
                                "goal {} at revision {} (truncated: {shown} of {full_chars} chars)",
                                goal.title, goal.revision
                            ),
                            json!({
                                "goalId": goal.id,
                                "title": goal.title,
                                "revision": goal.revision,
                                "fullChars": full_chars,
                                "totalLines": spill::total_lines(&full_text),
                                "truncated": true,
                                "outline": outline
                                    .iter()
                                    .map(GoalSection::to_json)
                                    .collect::<Vec<_>>(),
                                "preview": preview,
                                "incomplete": incomplete,
                                "paging": paging,
                                "spillPath": spill_path,
                            }),
                        )
                    }
                    Ok(None) => ToolResult::failed(format!("unknown goal: {goal_id}")),
                    Err(error) => ToolResult::failed(format!("could not read goal: {error}")),
                }
            }
            "goal.proposeEdit" => {
                let explicit = text_arg(call, "goalId");
                let goal_id = if let Some(id) = explicit {
                    Some(id)
                } else {
                    match self.store.goal_state(root) {
                        Ok(state) => state.active_goal_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    }
                };
                let Some(goal_id) = goal_id else {
                    return ToolResult::failed("no active goal yet; import or create a goal first");
                };
                let title = text_arg(call, "title");
                let intent = text_arg(call, "intent");
                if title.is_none() && intent.is_none() && constraints_arg(call).is_none() {
                    return ToolResult::failed(
                        "provide at least one of title, intent or constraints",
                    );
                }
                let note = text_arg(call, "note").unwrap_or_default();
                match self.store.propose_goal_edit(
                    root,
                    &goal_id,
                    title.as_deref(),
                    intent.as_deref(),
                    constraints_arg(call),
                    &note,
                ) {
                    Ok(Some(revision)) => ToolResult::done(
                        format!(
                            "proposed goal revision {} for user approval",
                            revision.revision
                        ),
                        json!({ "revision": revision }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown goal: {goal_id}")),
                    Err(error) => {
                        ToolResult::failed(format!("could not propose goal edit: {error}"))
                    }
                }
            }
            "skill.list" => match (self.store.list_skills(root), self.store.goal_state(root)) {
                (Ok(skills), Ok(state)) => {
                    // Only the cookbook for this interface is surfaced; custom and
                    // default skills always stay visible.
                    let skills: Vec<_> = skills
                        .into_iter()
                        .filter(|skill| {
                            fnscope_model::builtin_skill_in_mode(&skill.id, &self.tool_mode)
                        })
                        .collect();
                    ToolResult::done(
                        format!("{} skill(s)", skills.len()),
                        json!({ "skills": skills, "activeSkillId": state.active_skill_id }),
                    )
                }
                (Err(error), _) | (_, Err(error)) => {
                    ToolResult::failed(format!("could not read skills: {error}"))
                }
            },
            "skill.get" => {
                let skill_id = if let Some(id) = text_arg(call, "skillId") {
                    id
                } else {
                    match self.store.goal_state(root) {
                        Ok(state) => state.active_skill_id,
                        Err(error) => {
                            return ToolResult::failed(format!(
                                "could not read goal state: {error}"
                            ))
                        }
                    }
                };
                let skill_id = if skill_id.trim().is_empty() {
                    DEFAULT_SKILL_ID.to_owned()
                } else {
                    skill_id
                };
                match self.store.get_skill(root, &skill_id) {
                    Ok(Some(skill)) => {
                        let summary = format!("skill {}", skill.name);
                        // Report whether this exact payload exceeds the inline observation
                        // budget; `fnscope-code` fits whole and is never spilled.
                        let mut data = json!({ "skill": skill, "truncated": false });
                        let truncated = data.to_string().chars().count()
                            > fnscope_agent::tool::MAX_OBSERVATION_CHARS;
                        data["truncated"] = json!(truncated);
                        ToolResult::done(summary, data)
                    }
                    Ok(None) => ToolResult::failed(format!("unknown skill: {skill_id}")),
                    Err(error) => ToolResult::failed(format!("could not read skill: {error}")),
                }
            }
            "plan.list" => {
                let listed = match text_arg(call, "goalId") {
                    Some(goal_id) => self.store.plans_for_goal(root, &goal_id),
                    None => self.store.list_plans(root),
                };
                match listed {
                    Ok(plans) => ToolResult::done(
                        format!("{} plan(s)", plans.len()),
                        json!({ "plans": plans }),
                    ),
                    Err(error) => ToolResult::failed(format!("could not list plans: {error}")),
                }
            }
            "plan.get" => {
                let Some(plan_id) = text_arg(call, "planId") else {
                    return ToolResult::failed("planId is required");
                };
                match self.store.get_plan(root, &plan_id) {
                    Ok(Some(plan)) => {
                        let count = plan.patches.len();
                        ToolResult::done(
                            format!("plan {} with {count} patch(es)", plan.title),
                            json!({ "plan": plan }),
                        )
                    }
                    Ok(None) => ToolResult::failed(format!("unknown plan: {plan_id}")),
                    Err(error) => ToolResult::failed(format!("could not read plan: {error}")),
                }
            }
            "plan.upsert" => {
                let plan: PlanRecord = match serde_json::from_value(call.args.clone()) {
                    Ok(plan) => plan,
                    Err(error) => return ToolResult::failed(format!("invalid plan: {error}")),
                };
                match self.store.save_plan(root, &plan) {
                    Ok(saved) => {
                        let id = saved.id.clone();
                        let patches = saved.patches.len();
                        ToolResult::done(
                            format!("saved plan {} with {patches} patch(es)", saved.title),
                            json!({ "planId": id, "title": saved.title, "patchCount": patches }),
                        )
                    }
                    Err(error) => ToolResult::failed(format!("could not save plan: {error}")),
                }
            }
            "plan.delete" => {
                let Some(plan_id) = text_arg(call, "planId") else {
                    return ToolResult::failed("planId is required");
                };
                match self.store.delete_plan(root, &plan_id) {
                    Ok(true) => ToolResult::done(
                        format!("deleted plan {plan_id}"),
                        json!({ "planId": plan_id }),
                    ),
                    Ok(false) => ToolResult::failed(format!("unknown plan: {plan_id}")),
                    Err(error) => ToolResult::failed(format!("could not delete plan: {error}")),
                }
            }
            "annotation.list" => {
                let status = text_arg(call, "status");
                match (
                    self.store.list_annotations(root, status.as_deref()),
                    self.store.annotation_counts(root),
                ) {
                    (Ok(annotations), Ok(counts)) => ToolResult::done(
                        format!("{} annotation(s)", annotations.len()),
                        json!({ "annotations": annotations, "counts": counts }),
                    ),
                    (Err(error), _) | (_, Err(error)) => {
                        ToolResult::failed(format!("could not list annotations: {error}"))
                    }
                }
            }
            "annotation.get" => {
                let Some(annotation_id) = text_arg(call, "annotationId") else {
                    return ToolResult::failed("annotationId is required");
                };
                match self.store.annotation_detail(root, &annotation_id) {
                    Ok(Some(detail)) => ToolResult::done(
                        format!(
                            "annotation {} with {} reply(ies)",
                            detail.annotation.title,
                            detail.replies.len()
                        ),
                        json!({ "annotation": detail.annotation, "replies": detail.replies }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown annotation: {annotation_id}")),
                    Err(error) => ToolResult::failed(format!("could not read annotation: {error}")),
                }
            }
            "annotation.note" => {
                let Some(target_kind) = text_arg(call, "targetKind") else {
                    return ToolResult::failed("targetKind is required");
                };
                let Some(target_id) = text_arg(call, "targetId") else {
                    return ToolResult::failed("targetId is required");
                };
                let Some(title) = text_arg(call, "title") else {
                    return ToolResult::failed("title is required");
                };
                let Some(body) = text_arg(call, "body") else {
                    return ToolResult::failed("body is required");
                };
                let note = Annotation {
                    target_kind,
                    target_id,
                    target_name: text_arg(call, "targetName"),
                    title,
                    body,
                    anchor: anchor_arg(call),
                    ..Annotation::default()
                };
                match self.store.create_annotation_note(root, &note) {
                    Ok(created) => ToolResult::done(
                        format!("created agent annotation note {}", created.id),
                        json!({ "annotation": created }),
                    ),
                    Err(error) => {
                        ToolResult::failed(format!("could not create annotation note: {error}"))
                    }
                }
            }
            "annotation.reply" => {
                let Some(annotation_id) = text_arg(call, "annotationId") else {
                    return ToolResult::failed("annotationId is required");
                };
                let Some(body) = text_arg(call, "body") else {
                    return ToolResult::failed("body is required");
                };
                let change_id = text_arg(call, "changeId");
                match self.store.add_annotation_reply(
                    root,
                    &annotation_id,
                    "agent",
                    &body,
                    "planned",
                    change_id.as_deref(),
                ) {
                    Ok(reply) => ToolResult::done(
                        format!("added planned proposal to annotation {annotation_id}"),
                        json!({ "reply": reply }),
                    ),
                    Err(error) => {
                        ToolResult::failed(format!("could not reply to annotation: {error}"))
                    }
                }
            }
            "annotation.setStatus" => {
                let Some(annotation_id) = text_arg(call, "annotationId") else {
                    return ToolResult::failed("annotationId is required");
                };
                let Some(status) = text_arg(call, "status") else {
                    return ToolResult::failed("status is required");
                };
                match self
                    .store
                    .set_annotation_status_by_agent(root, &annotation_id, &status)
                {
                    Ok(Some(updated)) => ToolResult::done(
                        format!("annotation {annotation_id} is {}", updated.status),
                        json!({ "annotation": updated }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown annotation: {annotation_id}")),
                    Err(error) => ToolResult::failed(format!(
                        "could not set agent annotation status: {error}"
                    )),
                }
            }
            "annotation.markInProgress" => {
                let Some(annotation_id) = text_arg(call, "annotationId") else {
                    return ToolResult::failed("annotationId is required");
                };
                match self
                    .store
                    .set_annotation_status_by_agent(root, &annotation_id, "in_progress")
                {
                    Ok(Some(updated)) => ToolResult::done(
                        format!("annotation {annotation_id} is in progress"),
                        json!({ "annotation": updated }),
                    ),
                    Ok(None) => ToolResult::failed(format!("unknown annotation: {annotation_id}")),
                    Err(error) => ToolResult::failed(format!(
                        "could not mark annotation in progress: {error}"
                    )),
                }
            }
            other => ToolResult::failed(format!("unknown goal tool: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_model::{Annotation, PlanPatch, ProjectBlueprint, SchemaRecord};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_project() -> (PathBuf, Arc<Store>) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fnscope-goal-tool-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("project dir");
        let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
        let blueprint = ProjectBlueprint {
            name: "demo".to_owned(),
            language: "Rust".to_owned(),
            framework: None,
            database: None,
            notes: None,
        };
        store.create_project(&dir, &blueprint).expect("project");
        (dir, store)
    }

    fn call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            id: "call".to_owned(),
            name: name.to_owned(),
            args,
        }
    }

    #[test]
    fn proposals_never_change_the_goal_until_the_user_approves() {
        let (root, store) = temp_project();
        let goal = store
            .create_goal(
                &root,
                "Book rooms",
                "Let guests reserve rooms",
                Vec::new(),
                "test",
            )
            .expect("goal");
        let tool = GoalTool::new("goal.proposeEdit", &root, Arc::clone(&store));
        let result = tool.execute(&call(
            "goal.proposeEdit",
            json!({ "intent": "Let guests reserve rooms and see availability", "note": "adds availability" }),
        ));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(
            store.get_goal(&root, &goal.id).unwrap().unwrap().intent,
            "Let guests reserve rooms"
        );
        let revision = result.data["revision"]["revision"].as_i64().unwrap();
        assert_eq!(revision, 2);
        let approved = store
            .approve_goal_edit(&root, &goal.id, revision)
            .unwrap()
            .unwrap();
        assert_eq!(
            approved.intent,
            "Let guests reserve rooms and see availability"
        );
    }

    #[test]
    fn skill_and_plan_tools_work_through_the_registry_names() {
        let (root, store) = temp_project();
        store
            .create_goal(
                &root,
                "Book rooms",
                "Let guests reserve rooms",
                Vec::new(),
                "test",
            )
            .expect("goal");
        let schema = store
            .create_schema(
                &root,
                &SchemaRecord {
                    id: String::new(),
                    name: "reservation".to_owned(),
                    description: None,
                    fields: Vec::new(),
                    relations: Vec::new(),
                    origin: "authored".to_owned(),
                    source_file: None,
                },
            )
            .expect("schema");
        let schema_id = match schema {
            fnscope_store::CreateSchemaOutcome::Created(schema) => schema.id,
            fnscope_store::CreateSchemaOutcome::Duplicate => panic!("duplicate"),
        };
        let skills = GoalTool::new("skill.list", &root, Arc::clone(&store))
            .execute(&call("skill.list", json!({})));
        assert!(skills.ok);
        assert_eq!(skills.data["skills"][0]["id"], DEFAULT_SKILL_ID);
        assert_eq!(skills.data["skills"][0]["builtin"], true);

        let plan = GoalTool::new("plan.upsert", &root, Arc::clone(&store));
        let result = plan.execute(&call(
            "plan.upsert",
            json!({
                "title": "Reservations",
                "summary": "Schema then flow",
                "patches": [
                    { "id": "patch_schema", "title": "Add reservation schema", "schemaIds": [schema_id] },
                    { "id": "patch_flow", "title": "Draft create reservation", "dependsOn": ["patch_schema"] }
                ]
            }),
        ));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["title"], "Reservations");
        assert_eq!(result.data["patchCount"], 2);
        assert!(!result.data["planId"]
            .as_str()
            .unwrap_or_default()
            .is_empty());
        assert!(result.data.get("plan").is_none());
    }

    #[test]
    fn skill_list_surfaces_only_the_cookbook_for_the_tool_mode() {
        let (root, store) = temp_project();
        let ids = |mode: &str| {
            let listed = GoalTool::new("skill.list", &root, Arc::clone(&store))
                .with_tool_mode(mode)
                .execute(&call("skill.list", json!({})));
            assert!(listed.ok, "{}", listed.summary);
            listed.data["skills"]
                .as_array()
                .expect("skills")
                .iter()
                .filter_map(|skill| skill["id"].as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        let mcp = ids("mcp");
        assert!(mcp.contains(&DEFAULT_SKILL_ID.to_owned()));
        assert!(mcp.contains(&fnscope_model::MCP_SKILL_ID.to_owned()));
        assert!(!mcp.contains(&fnscope_model::CLI_SKILL_ID.to_owned()));
        assert!(!mcp.contains(&fnscope_model::CODE_SKILL_ID.to_owned()));
        let cli = ids("cli");
        assert!(cli.contains(&fnscope_model::CLI_SKILL_ID.to_owned()));
        assert!(!cli.contains(&fnscope_model::MCP_SKILL_ID.to_owned()));
        assert!(!cli.contains(&fnscope_model::CODE_SKILL_ID.to_owned()));
        let both = ids("both");
        assert!(both.contains(&fnscope_model::CLI_SKILL_ID.to_owned()));
        assert!(both.contains(&fnscope_model::MCP_SKILL_ID.to_owned()));
        assert!(!both.contains(&fnscope_model::CODE_SKILL_ID.to_owned()));
        let code = ids("code");
        assert!(code.contains(&DEFAULT_SKILL_ID.to_owned()));
        assert!(code.contains(&fnscope_model::CODE_SKILL_ID.to_owned()));
        assert!(!code.contains(&fnscope_model::CLI_SKILL_ID.to_owned()));
        assert!(!code.contains(&fnscope_model::MCP_SKILL_ID.to_owned()));

        // skill.get serves the cookbook in every mode; fnscope-code is whole, not spilled.
        for mode in ["mcp", "cli", "both"] {
            let read = GoalTool::new("skill.get", &root, Arc::clone(&store))
                .with_tool_mode(mode)
                .execute(&call(
                    "skill.get",
                    json!({ "skillId": fnscope_model::CLI_SKILL_ID }),
                ));
            assert!(read.ok, "{}", read.summary);
            assert_eq!(read.data["skill"]["id"], fnscope_model::CLI_SKILL_ID);
            assert_eq!(read.data["skill"]["builtin"], true);
            assert_eq!(read.data["truncated"], false);
        }
        let read_code = GoalTool::new("skill.get", &root, Arc::clone(&store))
            .with_tool_mode("code")
            .execute(&call(
                "skill.get",
                json!({ "skillId": fnscope_model::CODE_SKILL_ID }),
            ));
        assert!(read_code.ok, "{}", read_code.summary);
        assert_eq!(read_code.data["skill"]["id"], fnscope_model::CODE_SKILL_ID);
        assert_eq!(read_code.data["skill"]["builtin"], true);
        assert_eq!(read_code.data["truncated"], false);
        let instructions = read_code.data["skill"]["instructions"]
            .as_str()
            .expect("instructions");
        assert!(instructions.chars().count() <= 4_500);
        assert!(instructions.contains("workspace.read_file"));
        // The skill API parameter is skillId; an unknown id fails cleanly.
        let missing = GoalTool::new("skill.get", &root, Arc::clone(&store))
            .with_tool_mode("code")
            .execute(&call("skill.get", json!({ "skillId": "fnscope-nope" })));
        assert!(!missing.ok);
    }

    #[test]
    fn small_goal_get_returns_the_unchanged_payload_without_a_spill() {
        let (root, store) = temp_project();
        let goal = store
            .create_goal(&root, "Small goal", "One sentence.", Vec::new(), "test")
            .expect("goal");
        let tool = GoalTool::new("goal.get", &root, Arc::clone(&store));
        let result = tool.execute(&call("goal.get", json!({ "goalId": goal.id })));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(
            result.summary,
            format!("goal Small goal at revision {}", goal.revision)
        );
        assert_eq!(result.data["goal"]["id"], goal.id);
        assert!(result.data["revisions"].is_array());
        assert!(result.data["plans"].is_array());
        assert!(result.data.get("truncated").is_none());
        assert!(result.data.get("spillPath").is_none());
    }

    #[test]
    fn oversized_goal_get_spills_with_an_outline_warning_and_paging_recipe() {
        let (root, store) = temp_project();
        let mut intent = String::from("# Background\n");
        intent.push_str(&"detail ".repeat(4_000));
        intent.push_str("\n## Constraints\n- keep it local\n");
        let goal = store
            .create_goal(
                &root,
                "Huge goal",
                &intent,
                vec!["local only".to_owned()],
                "test",
            )
            .expect("goal");
        let tool = GoalTool::new("goal.get", &root, Arc::clone(&store));
        let result = tool.execute(&call("goal.get", json!({ "goalId": goal.id })));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["truncated"], true);
        assert!(
            result.data["fullChars"].as_u64().unwrap_or(0)
                > fnscope_agent::tool::MAX_OBSERVATION_CHARS as u64
        );
        let outline = result.data["outline"].as_array().expect("outline");
        assert!(!outline.is_empty());
        assert_eq!(outline[0]["heading"], "Background");
        assert!(outline[0]["line"].as_u64().unwrap_or(0) >= 1);
        assert!(outline[0]["charOffset"].as_u64().is_some());
        let incomplete = result.data["incomplete"].as_str().unwrap_or_default();
        assert!(incomplete.starts_with("INCOMPLETE:"), "{incomplete}");
        let spill_path = result.data["spillPath"].as_str().expect("spill path");
        assert!(result.data["paging"]
            .as_str()
            .unwrap_or_default()
            .contains(spill_path));
        assert!(PathBuf::from(spill_path).is_file());
        let spilled = std::fs::read_to_string(spill_path).expect("spill file");
        assert!(spilled.chars().count() > fnscope_agent::tool::MAX_OBSERVATION_CHARS);
        assert!(spilled.contains("\"intent\""));
        let _ = fnscope_agent::spill::remove_scope_dir(&goal.id);
    }

    #[test]
    fn plan_upsert_rejects_unknown_schema_but_accepts_real_patch_fields() {
        let (root, store) = temp_project();
        store
            .create_goal(
                &root,
                "Book rooms",
                "Let guests reserve rooms",
                Vec::new(),
                "test",
            )
            .expect("goal");
        let tool = GoalTool::new("plan.upsert", &root, Arc::clone(&store));
        let bad = tool.execute(&call(
            "plan.upsert",
            json!({ "title": "Bad", "patches": [{ "title": "Ghost", "schemaIds": ["missing"] }] }),
        ));
        assert!(!bad.ok);
        let saved = store
            .save_plan(
                &root,
                &PlanRecord {
                    title: "Good".to_owned(),
                    patches: vec![PlanPatch {
                        title: "First".to_owned(),
                        summary: "detail".to_owned(),
                        ..PlanPatch::default()
                    }],
                    ..PlanRecord::default()
                },
            )
            .expect("plan");
        assert_eq!(
            store.get_plan(&root, &saved.id).unwrap().unwrap().patches[0].status,
            "planned"
        );
    }

    #[test]
    fn annotation_tools_reply_only_with_planned_proposals_and_never_resolve() {
        let (root, store) = temp_project();
        let annotation = store
            .create_annotation(
                &root,
                &Annotation {
                    target_kind: "schema".to_owned(),
                    target_id: "schema_1".to_owned(),
                    title: "Add status fields".to_owned(),
                    body: "Expose status on the schema.".to_owned(),
                    ..Annotation::default()
                },
            )
            .expect("annotation");
        let reply = GoalTool::new("annotation.reply", &root, Arc::clone(&store));
        let result = reply.execute(&call(
            "annotation.reply",
            json!({
                "annotationId": annotation.id,
                "body": "Add status and updatedAt fields.",
                "status": "resolved",
                "resolve": true
            }),
        ));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["reply"]["status"], "planned");
        assert_eq!(result.data["reply"]["author"], "agent");
        let detail = store
            .annotation_detail(&root, &annotation.id)
            .expect("detail")
            .expect("found");
        assert_eq!(detail.annotation.status, "open");
        assert_eq!(detail.replies.len(), 1);
        assert_eq!(detail.replies[0].status, "planned");
        // There is no resolve tool in the goal/annotation tool set.
        let tools = goal_tools(&root, Arc::clone(&store), "mcp");
        let names: Vec<String> = tools.iter().map(|tool| tool.spec().name).collect();
        assert!(names.iter().any(|name| name == "annotation.reply"));
        assert!(names.iter().any(|name| name == "annotation.note"));
        assert!(names.iter().any(|name| name == "annotation.setStatus"));
        assert!(!names.iter().any(|name| name.contains("resolve")));
        let list = GoalTool::new("annotation.list", &root, Arc::clone(&store));
        let listed = list.execute(&call("annotation.list", json!({ "status": "active" })));
        assert!(listed.ok);
        assert_eq!(listed.data["counts"]["open"], 1);
        assert_eq!(listed.data["annotations"][0]["status"], "open");
        // Agents cannot move human-authored annotations to in_progress.
        let mark_user = GoalTool::new("annotation.markInProgress", &root, Arc::clone(&store));
        let rejected = mark_user.execute(&call(
            "annotation.markInProgress",
            json!({ "annotationId": annotation.id }),
        ));
        assert!(!rejected.ok, "user annotation status is human-owned");
        assert_eq!(
            store
                .get_annotation(&root, &annotation.id)
                .expect("annotation")
                .expect("found")
                .status,
            "open"
        );

        let note_tool = GoalTool::new("annotation.note", &root, Arc::clone(&store));
        let created = note_tool.execute(&call(
            "annotation.note",
            json!({
                "targetKind": "function",
                "targetId": "fn_checkout",
                "targetName": "checkout",
                "title": "Wire retry budget",
                "body": "Finish the retry budget after the schema change.",
                "author": "user"
            }),
        ));
        assert!(created.ok, "{}", created.summary);
        assert_eq!(created.data["annotation"]["author"], "agent");
        assert_eq!(created.data["annotation"]["status"], "open");
        let note_id = created.data["annotation"]["id"]
            .as_str()
            .expect("note id")
            .to_owned();

        let set_status = GoalTool::new("annotation.setStatus", &root, Arc::clone(&store));
        let working = set_status.execute(&call(
            "annotation.setStatus",
            json!({ "annotationId": note_id, "status": "in_progress" }),
        ));
        assert!(working.ok, "{}", working.summary);
        assert_eq!(working.data["annotation"]["status"], "in_progress");
        let reopened = set_status.execute(&call(
            "annotation.setStatus",
            json!({ "annotationId": note_id, "status": "open" }),
        ));
        assert!(reopened.ok, "{}", reopened.summary);
        assert_eq!(reopened.data["annotation"]["status"], "open");
        let resolved = set_status.execute(&call(
            "annotation.setStatus",
            json!({ "annotationId": note_id, "status": "resolved" }),
        ));
        assert!(!resolved.ok, "agents cannot resolve their own note");
        let mark = GoalTool::new("annotation.markInProgress", &root, Arc::clone(&store));
        let marked = mark.execute(&call(
            "annotation.markInProgress",
            json!({ "annotationId": note_id }),
        ));
        assert!(marked.ok, "{}", marked.summary);
        assert_eq!(marked.data["annotation"]["status"], "in_progress");
        let after = store
            .annotation_detail(&root, &note_id)
            .expect("detail")
            .expect("found");
        assert_eq!(after.annotation.status, "in_progress");
        assert_eq!(after.annotation.author, "agent");
        assert_eq!(after.annotation.resolved_by, None);
        let denied_user_note = mark.execute(&call(
            "annotation.markInProgress",
            json!({ "annotationId": annotation.id }),
        ));
        assert!(!denied_user_note.ok);
    }
}
