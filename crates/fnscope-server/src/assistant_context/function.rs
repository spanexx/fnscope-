//! Selected-function context: bounded callers, callees, neighbours and source.

use std::collections::{HashMap, HashSet};

use fnscope_model::{FnGraph, FnRecord, Parameter, Step};
use serde::Serialize;

use super::render::render_prompt;
use super::{
    AssistantContextSummary, MAX_CALLEES, MAX_CALLERS, MAX_INCLUDED, MAX_SOURCE_CHARS, MAX_STEPS,
};

/// Longest source slice kept for an included neighbour.
const MAX_INCLUDED_SOURCE_CHARS: usize = 6_000;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AssistantCaller {
    pub(super) fn_id: Option<String>,
    pub(super) name: String,
    pub(super) module: String,
    pub(super) call_site: String,
    pub(super) in_scope: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AssistantCallee {
    pub(super) fn_id: String,
    pub(super) name: String,
    pub(super) module: String,
    pub(super) file_path: String,
    pub(super) line: usize,
    pub(super) resolved: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AssistantRelated {
    pub(super) fn_id: String,
    pub(super) name: String,
    pub(super) module: String,
    pub(super) file_path: String,
    pub(super) line: usize,
    pub(super) source: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AssistantContext {
    pub(super) scope_label: String,
    pub(super) scope_function_count: usize,
    pub(super) scope_file_count: usize,
    pub(super) fn_id: String,
    pub(super) name: String,
    pub(super) module: String,
    pub(super) file_path: String,
    pub(super) line: usize,
    pub(super) signature: String,
    pub(super) description: String,
    pub(super) purity: String,
    pub(super) runtime: String,
    pub(super) parameters: Vec<Parameter>,
    pub(super) returns: fnscope_model::ReturnShape,
    pub(super) errors: Vec<fnscope_model::ErrorSpec>,
    pub(super) steps: Vec<Step>,
    pub(super) steps_truncated: bool,
    pub(super) source: String,
    pub(super) source_truncated: bool,
    pub(super) callers: Vec<AssistantCaller>,
    pub(super) callees: Vec<AssistantCallee>,
    pub(super) related: Vec<AssistantRelated>,
}

/// Builds the bounded context for one selected function.
pub fn build_context(
    graph: &FnGraph,
    scope_label: &str,
    fn_id: &str,
    include: &[String],
) -> Result<(String, AssistantContextSummary), String> {
    let function = graph
        .functions
        .iter()
        .find(|candidate| candidate.id == fn_id)
        .ok_or_else(|| format!("unknown function in this scope: {fn_id}"))?;
    let index: HashMap<&str, &FnRecord> = graph
        .functions
        .iter()
        .map(|candidate| (candidate.id.as_str(), candidate))
        .collect();

    let mut callers = Vec::new();
    for caller in function.called_by.iter().take(MAX_CALLERS) {
        callers.push(AssistantCaller {
            fn_id: caller.fn_id.clone(),
            name: caller.name.clone(),
            module: caller.module.clone(),
            call_site: caller.call_site.clone(),
            in_scope: caller
                .fn_id
                .as_deref()
                .is_some_and(|id| index.contains_key(id)),
        });
    }

    let mut seen_callees = HashSet::new();
    let mut callees = Vec::new();
    for step in &function.steps {
        let Some(callee_id) = step.calls_fn_id.as_deref() else {
            continue;
        };
        if !seen_callees.insert(callee_id.to_owned()) || callees.len() >= MAX_CALLEES {
            continue;
        }
        match index.get(callee_id) {
            Some(callee) => callees.push(AssistantCallee {
                fn_id: callee.id.clone(),
                name: callee.name.clone(),
                module: callee.module.clone(),
                file_path: callee.file_path.clone(),
                line: callee.line,
                resolved: true,
            }),
            None => callees.push(AssistantCallee {
                fn_id: callee_id.to_owned(),
                name: callee_id.to_owned(),
                module: String::new(),
                file_path: String::new(),
                line: 0,
                resolved: false,
            }),
        }
    }

    let callers_len = callers.len();
    let callees_len = callees.len();
    let steps_total = function.steps.len();
    let steps_truncated = steps_total > MAX_STEPS;
    let steps = function
        .steps
        .iter()
        .take(MAX_STEPS)
        .cloned()
        .collect::<Vec<_>>();

    let allowed: HashSet<&str> = callers
        .iter()
        .filter_map(|caller| caller.fn_id.as_deref())
        .chain(callees.iter().map(|callee| callee.fn_id.as_str()))
        .collect();
    let mut related = Vec::new();
    let mut seen_related = HashSet::new();
    for id in include.iter().take(MAX_INCLUDED) {
        if related.len() >= MAX_INCLUDED || !allowed.contains(id.as_str()) {
            continue;
        }
        if !seen_related.insert(id.clone()) {
            continue;
        }
        let Some(record) = index.get(id.as_str()) else {
            continue;
        };
        let (source, _) = trim_source(&record.source_code, MAX_INCLUDED_SOURCE_CHARS);
        related.push(AssistantRelated {
            fn_id: record.id.clone(),
            name: record.name.clone(),
            module: record.module.clone(),
            file_path: record.file_path.clone(),
            line: record.line,
            source,
        });
    }

    let (source, source_truncated) = trim_source(&function.source_code, MAX_SOURCE_CHARS);
    let context = AssistantContext {
        scope_label: scope_label.to_owned(),
        scope_function_count: graph.functions.len(),
        scope_file_count: graph
            .functions
            .iter()
            .map(|candidate| candidate.file_path.as_str())
            .collect::<HashSet<_>>()
            .len(),
        fn_id: function.id.clone(),
        name: function.name.clone(),
        module: function.module.clone(),
        file_path: function.file_path.clone(),
        line: function.line,
        signature: signature(function),
        description: function.description.clone(),
        purity: match function.purity {
            fnscope_model::Purity::Pure => "pure".to_owned(),
            fnscope_model::Purity::SideEffect => "side-effect".to_owned(),
        },
        runtime: function.runtime.clone(),
        parameters: function.parameters.clone(),
        returns: function.returns.clone(),
        errors: function.errors.clone(),
        steps,
        steps_truncated,
        source,
        source_truncated,
        callers,
        callees,
        related,
    };
    let summary = AssistantContextSummary {
        fn_id: context.fn_id.clone(),
        name: context.name.clone(),
        scope_only: false,
        source_included: true,
        source_truncated,
        callers: callers_len,
        callees: callees_len,
        steps: steps_total,
        included: context.related.len(),
    };
    let prompt = render_prompt(&context);
    Ok((prompt, summary))
}

/// Clips one source/step string to a character budget with a marker.
fn trim_source(source: &str, limit: usize) -> (String, bool) {
    let chars: Vec<char> = source.chars().collect();
    if chars.len() <= limit {
        return (source.to_owned(), false);
    }
    let head: String = chars.iter().take(limit * 2 / 3).collect();
    let tail: String = chars
        .iter()
        .skip(chars.len() - limit / 3)
        .collect::<String>();
    (format!("{head}\n…[source trimmed]…\n{tail}"), true)
}

/// Builds a readable signature from the manifest fields.
fn signature(function: &FnRecord) -> String {
    let parameters = function
        .parameters
        .iter()
        .map(|parameter| format!("{}: {}", parameter.name, parameter.type_))
        .collect::<Vec<_>>()
        .join(", ");
    if function.returns.type_ == "void" || function.returns.type_.is_empty() {
        format!("{}({})", function.name, parameters)
    } else {
        format!(
            "{}({}) -> {}",
            function.name, parameters, function.returns.type_
        )
    }
}
