#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one Go function body.
//!
//! The pass reads only the function located by the discovery record: it orders
//! top-level statements, records calls/guards/transforms/returns, extracts error
//! codes and classifies effects. No clock, randomness or map iteration enters
//! the result, so the same input always produces the same `BodyAnalysis`.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::build_step;
use analysis::callee_bare_name;
use analysis::collect_calls;
use analysis::fallback_detail;
use analysis::fallback_title;
use analysis::find_function_node;
use analysis::function_body;
use analysis::has_call;
use analysis::is_function_kind;
use analysis::node_range_len;
use analysis::statement_facts;
use analysis::step_kind;
use analysis::truncate;
use analysis::visit_calls;
use analysis::visit_function_nodes;
use analysis::Declaration;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use effects::classify_go_effects;
use effects::extract_go_env_keys;
use effects::node_text;
use effects::normalize_line;
use effects::unquote;
use semantics::branch_condition;
use semantics::build_errors;
use semantics::collect_error_sites;
use semantics::collect_inputs;
use semantics::enclosing_condition;
use semantics::first_declaration;
use semantics::first_expression_text;
use semantics::go_error_call;
use semantics::go_error_return;
use semantics::infer_go_type;
use semantics::is_err_expression;
use semantics::parameter_type;
use semantics::preceding_comments;
use semantics::status_for_code;
use semantics::strip_numbering;
use semantics::visit_error_sites;
use semantics::visit_identifiers;
use semantics::visit_inputs;
use semantics::ErrorKind;
use semantics::ErrorSite;
