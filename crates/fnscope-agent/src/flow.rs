//! Universal Flow Runner: ordered tool/function chains with a shared scratchpad.
//!
//! The runner is domain-agnostic. Steps reference any registered tool by name
//! (or a function id through `workspace.invokeFn`), pass values forward with
//! `{{variable}}` / `{{variable.path}}` placeholders, extract scratchpad values
//! from each output, and route with simple conditional branches.

use crate::tool::ToolObservation;
use crate::tools::{ToolCall, ToolResult, ToolSpec};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Registered tool name for the Flow Runner.
pub const FLOW_TOOL_NAME: &str = "flow.run";
/// Maximum number of step definitions accepted in one flow.
pub const MAX_FLOW_STEPS: usize = 64;
/// Default execution guard, including branch jumps and loop protection.
pub const DEFAULT_MAX_EXECUTIONS: usize = 64;
/// Hard cap on executions in one flow run.
pub const MAX_FLOW_EXECUTIONS: usize = 200;
/// Reserved branch/next targets that finish the flow.
const ROUTE_END: &str = "end";
const ROUTE_HALT: &str = "halt";

/// Arguments for `flow.run`.
#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowRunArgs {
    /// Ordered chain of steps. Branch jumps may revisit earlier steps within the guard.
    pub steps: Vec<FlowStep>,
    /// Initial shared scratchpad values available to every step template.
    #[serde(default)]
    pub scratchpad: BTreeMap<String, Value>,
    /// Maximum executed steps (default 64, max 200); protects against branch cycles.
    #[serde(default)]
    pub max_executions: Option<usize>,
}

/// One step in a flow chain.
#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowStep {
    /// Stable step id used by branch targets; defaults to `step-<n>`.
    #[serde(default)]
    pub id: Option<String>,
    /// Optional human-readable label recorded in the trace.
    #[serde(default)]
    pub name: Option<String>,
    /// Any registered tool name, e.g. `workspace.read_file` or `workspace.invokeFn`.
    #[serde(default)]
    pub tool: Option<String>,
    /// Function id shorthand; runs through `workspace.invokeFn` with `args`.
    #[serde(default)]
    pub fn_id: Option<String>,
    /// Arguments object; string leaves support `{{variable}}` and `{{variable.path}}`.
    #[serde(default)]
    pub args: BTreeMap<String, Value>,
    /// Scratchpad updates extracted from the step envelope (`output.id`, `ok`, ...).
    #[serde(default)]
    pub extract: BTreeMap<String, String>,
    /// Conditional routes evaluated in order; first matching condition wins.
    #[serde(default)]
    pub branches: Vec<FlowBranch>,
    /// Optional next step id after success (defaults to the next declared step).
    #[serde(default)]
    pub next: Option<String>,
    /// Optional fallback step id when the step fails and no branch matched.
    #[serde(default)]
    pub on_failure: Option<String>,
}

/// One conditional branch: `when` is a simple comparison expression.
#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FlowBranch {
    /// Expression such as `output.status == "pending"` or `ok == false`.
    pub when: String,
    /// Target step id, or `end` / `halt`.
    pub goto: String,
}

/// Typed schema for `flow.run`.
pub fn flow_run_spec() -> ToolSpec {
    crate::tool::typed_schema::<FlowRunArgs>(
        FLOW_TOOL_NAME,
        "Run an ordered, project-agnostic chain of tool/function steps in one call. Each step sets \
         `tool` (any registered tool) or `fnId` (shorthand for workspace.invokeFn). Arguments resolve \
         `{{name}}` / `{{name.path}}` placeholders from the shared scratchpad; `extract` stores paths \
         from the step envelope (`output.id`, `ok`, `summary`, `error`, `metadata`) for later steps. \
         `branches` route on simple conditions (`ok == false`, `output.status == \"pending\"`, \
         `scratchpad.id != null`); `next` and `onFailure` target a step id, `end` (finish) or \
         `halt` (stop early). Unhandled failures halt the flow. Returns a readable trace with each \
         step's resolvedInputs, extracted, output, and branch decision.",
    )
}

/// Outcome of one flow execution plus its normalized result.
pub struct FlowOutcome {
    /// Tool result for the outer observation.
    pub result: ToolResult,
}

/// Runs one flow through the supplied step executor.
///
/// The executor is normally `ToolDispatcher::dispatch`, but tests can inject a
/// pure closure so the flow engine stays independent from the registry.
pub fn run_flow<F>(args: &FlowRunArgs, call_id: &str, execute: &mut F) -> FlowOutcome
where
    F: FnMut(&ToolCall) -> ToolObservation,
{
    let mut scratchpad = args.scratchpad.clone();
    if args.steps.is_empty() {
        return flow_failure("steps must contain at least one step", scratchpad);
    }
    if args.steps.len() > MAX_FLOW_STEPS {
        return flow_failure(
            &format!(
                "flow has {} steps; the maximum is {MAX_FLOW_STEPS}",
                args.steps.len()
            ),
            scratchpad,
        );
    }
    let mut step_ids: Vec<String> = Vec::with_capacity(args.steps.len());
    let mut id_to_index: BTreeMap<String, usize> = BTreeMap::new();
    for (index, step) in args.steps.iter().enumerate() {
        let id = step
            .id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("step-{}", index + 1));
        if id.eq_ignore_ascii_case(ROUTE_END) || id.eq_ignore_ascii_case(ROUTE_HALT) {
            return flow_failure(
                &format!("step id `{id}` is reserved; use `end`/`halt` only as targets"),
                scratchpad,
            );
        }
        if id_to_index.insert(id.clone(), index).is_some() {
            return flow_failure(&format!("duplicate step id `{id}`"), scratchpad);
        }
        step_ids.push(id);
    }
    for (index, step) in args.steps.iter().enumerate() {
        let id = &step_ids[index];
        match (&step.tool, &step.fn_id) {
            (Some(tool), None) if !tool.trim().is_empty() => {}
            (None, Some(fn_id)) if !fn_id.trim().is_empty() => {}
            (Some(_), Some(_)) => {
                return flow_failure(
                    &format!("step `{id}` must set either `tool` or `fnId`, not both"),
                    scratchpad,
                )
            }
            _ => {
                return flow_failure(
                    &format!("step `{id}` must set `tool` or `fnId`"),
                    scratchpad,
                )
            }
        }
        if let Some(tool) = step.tool.as_deref() {
            if tool.trim() == FLOW_TOOL_NAME {
                return flow_failure(
                    &format!("step `{id}` cannot nest `{FLOW_TOOL_NAME}`"),
                    scratchpad,
                );
            }
        }
        for target in step_targets(step) {
            if resolve_route_name(target, &id_to_index).is_none() {
                return flow_failure(
                    &format!("step `{id}` targets unknown step `{target}`"),
                    scratchpad,
                );
            }
        }
        for (branch_index, branch) in step.branches.iter().enumerate() {
            if branch.when.trim().is_empty() {
                return flow_failure(
                    &format!(
                        "step `{id}` branch {} has an empty `when`",
                        branch_index + 1
                    ),
                    scratchpad,
                );
            }
            if resolve_route_name(&branch.goto, &id_to_index).is_none() {
                return flow_failure(
                    &format!(
                        "step `{id}` branch {} targets unknown step `{}`",
                        branch_index + 1,
                        branch.goto
                    ),
                    scratchpad,
                );
            }
        }
    }

    let max_executions = args
        .max_executions
        .unwrap_or(DEFAULT_MAX_EXECUTIONS)
        .clamp(1, MAX_FLOW_EXECUTIONS);
    let mut trace: Vec<Value> = Vec::new();
    let mut index = 0usize;
    let mut executions = 0usize;
    let mut status = "completed";
    let mut flow_error: Option<String> = None;
    let mut final_step: Option<String> = None;

    loop {
        if index >= args.steps.len() {
            break;
        }
        if executions >= max_executions {
            status = "failed";
            flow_error = Some(format!(
                "flow exceeded maxExecutions ({max_executions}) without reaching the end"
            ));
            break;
        }
        executions += 1;
        let step = &args.steps[index];
        let step_id = step_ids[index].clone();
        let (target_tool, target_fn_id) = match (&step.tool, &step.fn_id) {
            (Some(tool), None) => (tool.trim().to_owned(), None),
            (None, Some(fn_id)) => (crate::tool::INVOKE_FN_TOOL.to_owned(), Some(fn_id.clone())),
            _ => unreachable!("validated above"),
        };

        let rendered = match render_step_inputs(step, &target_fn_id, &scratchpad) {
            Ok(value) => value,
            Err(message) => {
                let error = json!({ "kind": "template", "message": message });
                trace.push(json!({
                    "index": executions,
                    "step": step_id,
                    "name": step.name,
                    "tool": target_tool,
                    "fnId": target_fn_id,
                    "resolvedInputs": Value::Null,
                    "ok": false,
                    "summary": message,
                    "output": Value::Null,
                    "error": error,
                    "extracted": {},
                    "branch": { "kind": "halt", "reason": "template resolution failed" },
                    "durationMs": 0,
                }));
                final_step = Some(step_id);
                status = "failed";
                flow_error = Some(message);
                break;
            }
        };

        let nested_call = ToolCall {
            id: format!("{call_id}.{step_id}.{executions}"),
            name: target_tool.clone(),
            args: rendered.clone(),
        };
        let observation = execute(&nested_call);
        let mut effective_ok = observation.ok;
        let mut effective_error = observation
            .error
            .as_ref()
            .map(|error| json!({ "kind": error.kind, "message": error.message }))
            .or_else(|| {
                (!observation.ok)
                    .then(|| json!({ "kind": "execution", "message": observation.summary.clone() }))
            });

        let mut extracted = Map::new();
        let mut extraction_error: Option<String> = None;
        if effective_ok {
            let before = scratchpad.clone();
            let envelope = json!({
                "ok": effective_ok,
                "summary": observation.summary,
                "output": observation.data,
                "error": effective_error,
                "metadata": observation.metadata,
                "durationMs": observation.duration_ms,
            });
            for (name, path) in &step.extract {
                match resolve_extract_path(&envelope, &observation.data, path) {
                    Some(value) => {
                        scratchpad.insert(name.clone(), value.clone());
                        extracted.insert(name.clone(), value);
                    }
                    None => {
                        extraction_error =
                            Some(format!("extract `{name}` path `{path}` matched no value"));
                        break;
                    }
                }
            }
            if let Some(message) = extraction_error.clone() {
                scratchpad = before;
                extracted.clear();
                effective_ok = false;
                effective_error = Some(json!({ "kind": "extract", "message": message }));
            }
        }

        let context = json!({
            "ok": effective_ok,
            "summary": observation.summary,
            "output": observation.data,
            "error": effective_error,
            "scratchpad": scratchpad,
            "metadata": observation.metadata,
        });
        let mut branch_decision: Option<Value> = None;
        let mut branch_error: Option<String> = None;
        for (branch_index, branch) in step.branches.iter().enumerate() {
            match evaluate_condition(&branch.when, &context, &observation.data) {
                Ok(true) => {
                    branch_decision = Some(json!({
                        "kind": "branch",
                        "branch": branch_index + 1,
                        "condition": branch.when,
                        "goto": branch.goto,
                        "reason": format!("branches[{}] matched `{}`", branch_index + 1, branch.when),
                    }));
                    break;
                }
                Ok(false) => {}
                Err(message) => {
                    branch_error = Some(format!(
                        "step `{step_id}` branch {} is invalid: {message}",
                        branch_index + 1
                    ));
                    branch_decision = Some(json!({
                        "kind": "error",
                        "branch": branch_index + 1,
                        "condition": branch.when,
                        "reason": message,
                    }));
                    break;
                }
            }
        }
        if branch_decision.is_none() {
            if !effective_ok {
                if let Some(target) = step.on_failure.as_deref() {
                    branch_decision = Some(json!({
                        "kind": "onFailure",
                        "goto": target,
                        "reason": "step failed and onFailure was configured",
                    }));
                } else {
                    branch_decision = Some(json!({
                        "kind": "halt",
                        "reason": "unhandled step failure",
                    }));
                }
            } else if let Some(target) = step.next.as_deref() {
                branch_decision = Some(json!({
                    "kind": "next",
                    "goto": target,
                    "reason": "explicit next step",
                }));
            } else if index + 1 < args.steps.len() {
                branch_decision = Some(json!({
                    "kind": "next",
                    "goto": step_ids[index + 1],
                    "reason": "default sequential next step",
                }));
            } else {
                branch_decision = Some(json!({
                    "kind": "complete",
                    "reason": "end of steps",
                }));
            }
        }
        let decision = branch_decision.unwrap_or_else(|| json!({ "kind": "halt" }));
        let mut entry = json!({
            "index": executions,
            "step": step_id,
            "name": step.name,
            "tool": target_tool,
            "fnId": target_fn_id,
            "resolvedInputs": rendered,
            "ok": effective_ok,
            "summary": observation.summary,
            "output": observation.data,
            "extracted": Value::Object(extracted),
            "branch": decision,
            "durationMs": observation.duration_ms,
        });
        if let Some(error) = &effective_error {
            entry["error"] = error.clone();
        }
        if let Some(message) = &extraction_error {
            entry["extractionError"] = json!(message);
        }
        if observation.simulated {
            entry["simulated"] = json!(true);
        }
        trace.push(entry);
        final_step = Some(step_id.clone());

        if let Some(message) = branch_error {
            status = "failed";
            flow_error = Some(message);
            break;
        }

        let goto = decision
            .get("goto")
            .and_then(Value::as_str)
            .map(str::to_owned);
        match goto.as_deref() {
            Some(target) => match resolve_route_name(target, &id_to_index) {
                Some(Route::Step(next_index)) => {
                    index = next_index;
                    continue;
                }
                Some(Route::End) => {
                    status = "completed";
                    break;
                }
                Some(Route::Halt) => {
                    status = "halted";
                    break;
                }
                None => {
                    status = "failed";
                    flow_error = Some(format!(
                        "step `{step_id}` routed to unknown target `{target}`"
                    ));
                    break;
                }
            },
            None => {
                if !effective_ok {
                    status = "failed";
                    flow_error = effective_error
                        .as_ref()
                        .and_then(|error| error.get("message"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| Some(observation.summary.clone()));
                } else {
                    status = "completed";
                }
                break;
            }
        }
    }

    let ok = status != "failed";
    let final_output = trace
        .last()
        .and_then(|entry| entry.get("output"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut data = json!({
        "ok": ok,
        "status": status,
        "stepsExecuted": trace.len(),
        "steps": trace,
        "scratchpad": scratchpad,
        "finalStep": final_step,
        "finalOutput": final_output,
    });
    if let Some(error) = &flow_error {
        data["error"] = json!(error);
    }
    let summary = if ok {
        format!("flow {status} ({} step(s))", data["stepsExecuted"])
    } else {
        format!(
            "flow failed after {} step(s): {}",
            data["stepsExecuted"].as_u64().unwrap_or_default(),
            flow_error.unwrap_or_else(|| "unknown error".to_owned())
        )
    };
    let result = if ok {
        ToolResult::done(summary, data)
    } else {
        ToolResult::failed_with(summary, data)
    };
    FlowOutcome { result }
}

fn flow_failure(message: &str, scratchpad: BTreeMap<String, Value>) -> FlowOutcome {
    let data = json!({
        "ok": false,
        "status": "failed",
        "stepsExecuted": 0,
        "steps": [],
        "scratchpad": scratchpad,
        "error": message,
    });
    FlowOutcome {
        result: ToolResult::failed_with(format!("flow failed: {message}"), data),
    }
}

fn step_targets(step: &FlowStep) -> Vec<&str> {
    let mut targets = Vec::new();
    if let Some(next) = step.next.as_deref() {
        targets.push(next);
    }
    if let Some(on_failure) = step.on_failure.as_deref() {
        targets.push(on_failure);
    }
    for branch in &step.branches {
        targets.push(branch.goto.as_str());
    }
    targets
}

enum Route {
    Step(usize),
    End,
    Halt,
}

fn resolve_route_name(target: &str, ids: &BTreeMap<String, usize>) -> Option<Route> {
    let trimmed = target.trim();
    if trimmed.eq_ignore_ascii_case(ROUTE_END) {
        return Some(Route::End);
    }
    if trimmed.eq_ignore_ascii_case(ROUTE_HALT) {
        return Some(Route::Halt);
    }
    ids.get(trimmed).copied().map(Route::Step)
}

fn render_step_inputs(
    step: &FlowStep,
    target_fn_id: &Option<String>,
    scratchpad: &BTreeMap<String, Value>,
) -> Result<Value, String> {
    let args_value = Value::Object(step.args.clone().into_iter().collect());
    let rendered = render_value(args_value, scratchpad)?;
    let Some(fn_id) = target_fn_id else {
        return Ok(rendered);
    };
    let mut object = Map::new();
    object.insert("fnId".to_owned(), Value::String(fn_id.clone()));
    object.insert("args".to_owned(), rendered);
    Ok(Value::Object(object))
}

fn render_value(value: Value, scratchpad: &BTreeMap<String, Value>) -> Result<Value, String> {
    match value {
        Value::String(text) => render_string(&text, scratchpad),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(render_value(item, scratchpad)?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                out.insert(key, render_value(item, scratchpad)?);
            }
            Ok(Value::Object(out))
        }
        other => Ok(other),
    }
}

fn render_string(input: &str, scratchpad: &BTreeMap<String, Value>) -> Result<Value, String> {
    let trimmed = input.trim();
    if let Some(inner) = trimmed
        .strip_prefix("{{")
        .and_then(|rest| rest.strip_suffix("}}"))
    {
        if !inner.contains("{{") && !inner.contains("}}") {
            let path = inner.trim();
            if !path.is_empty() {
                return resolve_scratch_path(scratchpad, path);
            }
        }
    }
    if !input.contains("{{") {
        return Ok(Value::String(input.to_owned()));
    }
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            return Err("unterminated template reference `{{`".to_owned());
        };
        let expression = after[..end].trim();
        if expression.is_empty() {
            return Err("empty template reference `{{}}`".to_owned());
        }
        let value = resolve_scratch_path(scratchpad, expression)?;
        match value {
            Value::String(text) => out.push_str(&text),
            Value::Null => out.push_str("null"),
            other => out.push_str(&other.to_string()),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(Value::String(out))
}

fn resolve_scratch_path(scratchpad: &BTreeMap<String, Value>, path: &str) -> Result<Value, String> {
    let segments = path_segments(path);
    let Some(first) = segments.first() else {
        return Err("empty scratchpad reference".to_owned());
    };
    let Some(root) = scratchpad.get(first) else {
        return Err(format!("unknown scratchpad reference `{path}`"));
    };
    walk_segments(root, &segments[1..])
        .ok_or_else(|| format!("scratchpad reference `{path}` matched no value"))
}

fn resolve_extract_path(envelope: &Value, output: &Value, path: &str) -> Option<Value> {
    let segments = path_segments(path);
    let Some(first) = segments.first() else {
        return None;
    };
    if matches!(
        first.as_str(),
        "ok" | "summary" | "output" | "error" | "metadata" | "durationMs"
    ) {
        return walk_segments(envelope, &segments);
    }
    walk_segments(output, &segments)
}

fn path_segments(path: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = path.trim().chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '.' => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
            }
            '[' => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
                let mut index = String::new();
                for next in chars.by_ref() {
                    if next == ']' {
                        break;
                    }
                    index.push(next);
                }
                let cleaned = index.trim().trim_matches(['"', '\'']).to_owned();
                if !cleaned.is_empty() {
                    segments.push(cleaned);
                }
            }
            _ => current.push(character),
        }
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
}

fn walk_segments(value: &Value, segments: &[String]) -> Option<Value> {
    let mut current = value;
    for segment in segments {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => {
                let index: usize = segment.parse().ok()?;
                items.get(index)?
            }
            _ => return None,
        };
    }
    Some(current.clone())
}

fn resolve_condition_side(path: &str, context: &Value, output: &Value) -> Value {
    let segments = path_segments(path);
    if let Some(first) = segments.first() {
        if matches!(
            first.as_str(),
            "ok" | "summary" | "output" | "error" | "scratchpad" | "metadata"
        ) {
            return walk_segments(context, &segments).unwrap_or(Value::Null);
        }
    }
    walk_segments(output, &segments).unwrap_or(Value::Null)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConditionOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Contains,
}

fn split_condition(when: &str) -> Result<(&str, ConditionOp, &str), String> {
    let chars: Vec<(usize, char)> = when.char_indices().collect();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (position, (index, character)) in chars.iter().enumerate() {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
                continue;
            }
            if *character == '\\' {
                escaped = true;
                continue;
            }
            if *character == active {
                quote = None;
            }
            continue;
        }
        if *character == '"' || *character == '\'' {
            quote = Some(*character);
            continue;
        }
        let rest = &when[*index..];
        let take = |len: usize, op: ConditionOp| {
            let left = when[..*index].trim();
            let right = &rest[len..];
            (left, op, right)
        };
        let found = if rest.starts_with("==") {
            Some(take(2, ConditionOp::Eq))
        } else if rest.starts_with("!=") {
            Some(take(2, ConditionOp::Ne))
        } else if rest.starts_with(">=") {
            Some(take(2, ConditionOp::Ge))
        } else if rest.starts_with("<=") {
            Some(take(2, ConditionOp::Le))
        } else if rest.starts_with('>') {
            Some(take(1, ConditionOp::Gt))
        } else if rest.starts_with('<') {
            Some(take(1, ConditionOp::Lt))
        } else if rest.len() >= 10 && rest[..10].eq_ignore_ascii_case(" contains ") {
            Some(take(10, ConditionOp::Contains))
        } else {
            None
        };
        if let Some((left, op, right)) = found {
            if left.is_empty() || right.trim().is_empty() {
                return Err(format!("incomplete condition `{when}`"));
            }
            let _ = position;
            return Ok((left, op, right));
        }
    }
    Err(format!(
        "condition `{when}` needs one of ==, !=, >, >=, <, <= or `contains`"
    ))
}

fn parse_condition_value(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        let inner = &trimmed[1..trimmed.len() - 1];
        if trimmed.starts_with('\'') {
            return Value::String(inner.to_owned());
        }
        if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
            return value;
        }
        return Value::String(inner.to_owned());
    }
    serde_json::from_str::<Value>(trimmed).unwrap_or_else(|_| Value::String(trimmed.to_owned()))
}

fn values_equal(left: &Value, right: &Value) -> bool {
    if let (Some(a), Some(b)) = (left.as_f64(), right.as_f64()) {
        return a == b;
    }
    left == right
}

fn evaluate_condition(when: &str, context: &Value, output: &Value) -> Result<bool, String> {
    let (left_path, op, right_raw) = split_condition(when)?;
    let left = resolve_condition_side(left_path, context, output);
    let right = parse_condition_value(right_raw);
    Ok(match op {
        ConditionOp::Eq => values_equal(&left, &right),
        ConditionOp::Ne => !values_equal(&left, &right),
        ConditionOp::Gt | ConditionOp::Ge | ConditionOp::Lt | ConditionOp::Le => {
            let ordering = match (left.as_f64(), right.as_f64()) {
                (Some(a), Some(b)) => a.partial_cmp(&b),
                _ => match (left.as_str(), right.as_str()) {
                    (Some(a), Some(b)) => Some(a.cmp(b)),
                    _ => None,
                },
            };
            match (op, ordering) {
                (ConditionOp::Gt, Some(std::cmp::Ordering::Greater)) => true,
                (
                    ConditionOp::Ge,
                    Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal),
                ) => true,
                (ConditionOp::Lt, Some(std::cmp::Ordering::Less)) => true,
                (ConditionOp::Le, Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)) => {
                    true
                }
                _ => false,
            }
        }
        ConditionOp::Contains => match &left {
            Value::String(text) => right
                .as_str()
                .map(|needle| text.contains(needle))
                .unwrap_or_else(|| text.contains(&right.to_string())),
            Value::Array(items) => items.iter().any(|item| values_equal(item, &right)),
            Value::Object(map) => right
                .as_str()
                .map(|key| map.contains_key(key))
                .unwrap_or(false),
            _ => false,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{ToolError, ToolOrigin};

    fn observation(ok: bool, summary: &str, data: Value) -> ToolObservation {
        ToolObservation {
            call_id: "nested".to_owned(),
            tool: "test".to_owned(),
            ok,
            summary: summary.to_owned(),
            data,
            content: Vec::new(),
            metadata: json!({ "simulated": false }),
            source: ToolOrigin::Backend,
            duration_ms: 1,
            error: (!ok).then(|| ToolError::new("execution", summary)),
            simulated: false,
        }
    }

    fn args(value: Value) -> FlowRunArgs {
        serde_json::from_value(value).expect("flow args")
    }

    #[test]
    fn scratchpad_paths_and_typed_templates_resolve_for_later_steps() {
        let mut scratchpad = BTreeMap::new();
        scratchpad.insert(
            "record".to_owned(),
            json!({ "id": "rec-1", "tags": ["a", "b"], "count": 3 }),
        );
        assert_eq!(
            render_string("{{record.id}}", &scratchpad).expect("typed string"),
            json!("rec-1")
        );
        assert_eq!(
            render_string("{{record}}", &scratchpad).expect("typed object"),
            json!({ "id": "rec-1", "tags": ["a", "b"], "count": 3 })
        );
        assert_eq!(
            render_string("{{record.tags[1]}}", &scratchpad).expect("indexed"),
            json!("b")
        );
        assert_eq!(
            render_string("Record {{record.id}} x{{record.count}}", &scratchpad).expect("embedded"),
            json!("Record rec-1 x3")
        );
        assert!(render_string("{{missing}}", &scratchpad).is_err());
    }

    #[test]
    fn conditions_compare_output_scratchpad_and_errors() {
        let output = json!({ "status": "pending", "amount": 12, "tags": ["new", "vip"] });
        let context = json!({
            "ok": false,
            "summary": "failed",
            "output": output,
            "error": { "kind": "validation", "message": "bad" },
            "scratchpad": { "id": "rec-1" },
        });
        assert!(evaluate_condition("output.status == 'pending'", &context, &output).unwrap());
        assert!(evaluate_condition("status != \"done\"", &context, &output).unwrap());
        assert!(evaluate_condition("output.amount >= 12", &context, &output).unwrap());
        assert!(evaluate_condition("output.tags contains 'vip'", &context, &output).unwrap());
        assert!(evaluate_condition("ok == false", &context, &output).unwrap());
        assert!(evaluate_condition("error.kind == 'validation'", &context, &output).unwrap());
        assert!(evaluate_condition("scratchpad.id == 'rec-1'", &context, &output).unwrap());
        assert!(!evaluate_condition("output.status == 'done'", &context, &output).unwrap());
        assert!(evaluate_condition("status", &context, &output).is_err());
    }

    #[test]
    fn flow_chains_dependent_steps_uses_scratchpad_and_routes_on_status() {
        let flow = args(json!({
            "scratchpad": { "tenant": "acme" },
            "steps": [
                {
                    "id": "create",
                    "tool": "records.create",
                    "args": { "tenant": "{{tenant}}", "name": "Ada" },
                    "extract": { "recordId": "output.id", "status": "output.status" },
                    "branches": [
                        { "when": "output.status == 'pending'", "goto": "approve" }
                    ]
                },
                {
                    "id": "reject",
                    "tool": "records.reject",
                    "args": { "id": "{{recordId}}" }
                },
                {
                    "id": "approve",
                    "tool": "records.approve",
                    "args": { "id": "{{recordId}}" },
                    "extract": { "approvedStatus": "output.status" }
                },
                {
                    "id": "audit",
                    "tool": "records.audit",
                    "args": { "id": "{{recordId}}", "status": "{{approvedStatus}}" }
                }
            ]
        }));
        let mut seen: Vec<ToolCall> = Vec::new();
        let mut executor = |call: &ToolCall| -> ToolObservation {
            seen.push(call.clone());
            match call.name.as_str() {
                "records.create" => observation(
                    true,
                    "created",
                    json!({ "id": "rec-1", "status": "pending", "tenant": call.args["tenant"] }),
                ),
                "records.approve" => observation(
                    true,
                    "approved",
                    json!({ "id": call.args["id"], "status": "approved" }),
                ),
                "records.audit" => observation(
                    true,
                    "audited",
                    json!({ "id": call.args["id"], "status": call.args["status"] }),
                ),
                other => observation(false, &format!("unexpected {other}"), Value::Null),
            }
        };
        let outcome = run_flow(&flow, "call-flow", &mut executor);
        assert!(outcome.result.ok, "{}", outcome.result.summary);
        let data = outcome.result.data;
        assert_eq!(data["status"], "completed");
        assert_eq!(data["stepsExecuted"], 3);
        assert_eq!(data["steps"][0]["step"], "create");
        assert_eq!(data["steps"][1]["step"], "approve");
        assert_eq!(data["steps"][2]["step"], "audit");
        assert_eq!(data["steps"][0]["extracted"]["recordId"], "rec-1");
        assert_eq!(data["steps"][1]["resolvedInputs"]["id"], "rec-1");
        assert_eq!(data["steps"][1]["extracted"]["approvedStatus"], "approved");
        assert_eq!(data["steps"][2]["resolvedInputs"]["id"], "rec-1");
        assert_eq!(data["steps"][2]["resolvedInputs"]["status"], "approved");
        assert_eq!(data["steps"][0]["branch"]["kind"], "branch");
        assert_eq!(data["steps"][0]["branch"]["goto"], "approve");
        assert_eq!(data["scratchpad"]["recordId"], "rec-1");
        assert_eq!(data["scratchpad"]["approvedStatus"], "approved");
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0].args["tenant"], "acme");
        assert!(seen.iter().all(|call| call.name != "records.reject"));
    }

    #[test]
    fn unhandled_failure_halts_but_on_failure_and_error_branch_can_recover() {
        let failed = args(json!({
            "steps": [
                { "id": "first", "tool": "records.create", "args": {} },
                { "id": "after", "tool": "records.audit", "args": {} }
            ]
        }));
        let mut executor = |_call: &ToolCall| observation(false, "boom", Value::Null);
        let outcome = run_flow(&failed, "call-fail", &mut executor);
        assert!(!outcome.result.ok);
        assert_eq!(outcome.result.data["status"], "failed");
        assert_eq!(outcome.result.data["stepsExecuted"], 1);
        assert_eq!(outcome.result.data["steps"][0]["branch"]["kind"], "halt");

        let recovered = args(json!({
            "steps": [
                {
                    "id": "first",
                    "tool": "records.create",
                    "args": {},
                    "branches": [{ "when": "error.kind == 'execution'", "goto": "fallback" }]
                },
                { "id": "after", "tool": "records.audit", "args": {} },
                {
                    "id": "fallback",
                    "tool": "records.fallback",
                    "args": { "reason": "{{missing}}" },
                    "onFailure": "halt"
                }
            ]
        }));
        let mut seen = Vec::new();
        let mut executor = |call: &ToolCall| -> ToolObservation {
            seen.push(call.name.clone());
            if call.name == "records.create" {
                observation(false, "boom", Value::Null)
            } else {
                observation(true, "ok", json!({ "ok": true }))
            }
        };
        let outcome = run_flow(&recovered, "call-recover", &mut executor);
        // The fallback template fails because `missing` was never extracted; that
        // failure routes to `onFailure: halt` which still reports the failed trace.
        assert!(!outcome.result.ok);
        assert_eq!(seen, vec!["records.create"]);

        let fallback_ok = args(json!({
            "steps": [
                { "id": "first", "tool": "records.create", "args": {}, "onFailure": "fallback" },
                { "id": "after", "tool": "records.audit", "args": {} },
                { "id": "fallback", "tool": "records.fallback", "args": { "reason": "boom" } }
            ]
        }));
        let mut seen = Vec::new();
        let mut executor = |call: &ToolCall| -> ToolObservation {
            seen.push(call.name.clone());
            if call.name == "records.create" {
                observation(false, "boom", Value::Null)
            } else {
                observation(true, "recovered", json!({ "recovered": true }))
            }
        };
        let outcome = run_flow(&fallback_ok, "call-fallback", &mut executor);
        assert!(outcome.result.ok, "{}", outcome.result.summary);
        assert_eq!(outcome.result.data["status"], "completed");
        assert_eq!(seen, vec!["records.create", "records.fallback"]);
        assert_eq!(
            outcome.result.data["steps"][0]["branch"]["kind"],
            "onFailure"
        );
    }

    #[test]
    fn fn_id_shorthand_wraps_workspace_invoke_and_cycles_are_bounded() {
        let flow = args(json!({
            "maxExecutions": 2,
            "steps": [
                {
                    "id": "loop",
                    "fnId": "createRecord",
                    "args": { "name": "Ada" },
                    "next": "loop"
                }
            ]
        }));
        let mut seen = Vec::new();
        let mut executor = |call: &ToolCall| -> ToolObservation {
            seen.push(call.clone());
            observation(true, "created", json!({ "id": "rec-1" }))
        };
        let outcome = run_flow(&flow, "call-loop", &mut executor);
        assert!(!outcome.result.ok);
        assert_eq!(outcome.result.data["status"], "failed");
        assert_eq!(outcome.result.data["stepsExecuted"], 2);
        assert!(outcome.result.summary.contains("maxExecutions"));
        assert_eq!(seen[0].name, crate::tool::INVOKE_FN_TOOL);
        assert_eq!(seen[0].args["fnId"], "createRecord");
        assert_eq!(seen[0].args["args"]["name"], "Ada");
    }

    #[test]
    fn invalid_definitions_return_readable_failures_without_running_steps() {
        let mut executor = |_call: &ToolCall| -> ToolObservation {
            panic!("no step should run for an invalid definition")
        };
        let duplicate = args(json!({
            "steps": [
                { "id": "same", "tool": "a", "args": {} },
                { "id": "same", "tool": "b", "args": {} }
            ]
        }));
        let outcome = run_flow(&duplicate, "call-invalid", &mut executor);
        assert!(!outcome.result.ok);
        assert!(outcome.result.summary.contains("duplicate step id"));

        let bad_target = args(json!({
            "steps": [
                { "id": "one", "tool": "a", "args": {}, "next": "missing" }
            ]
        }));
        let outcome = run_flow(&bad_target, "call-target", &mut executor);
        assert!(!outcome.result.ok);
        assert!(outcome.result.summary.contains("unknown step"));
    }

    #[test]
    fn extraction_failure_rolls_back_partial_scratchpad_updates() {
        let flow = args(json!({
            "scratchpad": { "existing": "keep" },
            "steps": [
                {
                    "id": "create",
                    "tool": "records.create",
                    "args": {},
                    "extract": { "id": "output.id", "missing": "output.nope" }
                }
            ]
        }));
        let mut executor =
            |_call: &ToolCall| observation(true, "created", json!({ "id": "rec-1" }));
        let outcome = run_flow(&flow, "call-extract", &mut executor);
        assert!(!outcome.result.ok);
        assert_eq!(outcome.result.data["status"], "failed");
        assert_eq!(outcome.result.data["steps"][0]["error"]["kind"], "extract");
        assert_eq!(
            outcome.result.data["scratchpad"],
            json!({ "existing": "keep" })
        );
        assert_eq!(outcome.result.data["steps"][0]["extracted"], json!({}));
    }
}
