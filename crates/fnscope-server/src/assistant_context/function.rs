//! Selected-function context: full source, steps, callers, callees and neighbours.

use std::collections::{HashMap, HashSet};

use fnscope_model::{FnGraph, FnRecord, Parameter, Step};
use serde::Serialize;

use super::render::{render_prompt, PromptHead};
use super::sections::{claims_for_lines, Claim};
use super::{AssistantContextSummary, MAX_INCLUDED};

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
    pub(super) source: String,
    pub(super) callers: Vec<AssistantCaller>,
    pub(super) callees: Vec<AssistantCallee>,
    pub(super) related: Vec<AssistantRelated>,
}

/// Builds the complete context record for one function (no text clippers).
pub(super) fn build_context_struct(
    graph: &FnGraph,
    scope_label: &str,
    fn_id: &str,
    include: &[String],
) -> Result<AssistantContext, String> {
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

    let callers = function
        .called_by
        .iter()
        .map(|caller| AssistantCaller {
            fn_id: caller.fn_id.clone(),
            name: caller.name.clone(),
            module: caller.module.clone(),
            call_site: caller.call_site.clone(),
            in_scope: caller
                .fn_id
                .as_deref()
                .is_some_and(|id| index.contains_key(id)),
        })
        .collect::<Vec<_>>();

    let mut seen_callees = HashSet::new();
    let mut callees = Vec::new();
    for step in &function.steps {
        let Some(callee_id) = step.calls_fn_id.as_deref() else {
            continue;
        };
        if !seen_callees.insert(callee_id.to_owned()) {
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
        related.push(AssistantRelated {
            fn_id: record.id.clone(),
            name: record.name.clone(),
            module: record.module.clone(),
            file_path: record.file_path.clone(),
            line: record.line,
            source: record.source_code.clone(),
        });
    }

    Ok(AssistantContext {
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
        steps: function.steps.clone(),
        source: function.source_code.clone(),
        callers,
        callees,
        related,
    })
}

/// Line claims for the function source and every included neighbour source.
pub(super) fn claims_for_context(context: &AssistantContext) -> Vec<Claim> {
    let mut claims = claims_for_lines(&context.file_path, context.line, &context.source);
    for related in &context.related {
        claims.extend(claims_for_lines(
            &related.file_path,
            related.line,
            &related.source,
        ));
    }
    claims
}

/// Disclosure summary for a function context.
pub(super) fn summary_for(context: &AssistantContext) -> AssistantContextSummary {
    AssistantContextSummary {
        fn_id: context.fn_id.clone(),
        name: context.name.clone(),
        scope_only: false,
        source_included: true,
        source_truncated: false,
        callers: context.callers.len(),
        callees: context.callees.len(),
        steps: context.steps.len(),
        included: context.related.len(),
        ..AssistantContextSummary::default()
    }
}

/// Builds the complete context for one selected function.
pub fn build_context(
    graph: &FnGraph,
    scope_label: &str,
    fn_id: &str,
    include: &[String],
) -> Result<(String, AssistantContextSummary), String> {
    let context = build_context_struct(graph, scope_label, fn_id, include)?;
    let summary = summary_for(&context);
    let prompt = render_prompt(&context, PromptHead::Selected);
    Ok((prompt, summary))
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
