#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one C++ function body.
//!
//! The pass reads only the function located by the discovery record: it orders
//! top-level statements, records calls/guards/transforms/returns, extracts throw
//! codes and classifies effects. No clock, randomness or map iteration enters
//! the result, so the same input always produces the same `BodyAnalysis`.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::Node;

use super::discover::{
    declarator_identity, find_function_declarator, node_text, normalize_line, parse_tree, unquote,
};
use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::build_step;
use analysis::callee_name;
use analysis::collect_calls;
use analysis::fallback_detail;
use analysis::fallback_title;
use analysis::find_function_node;
use analysis::function_body;
use analysis::is_function_kind;
use analysis::node_range_len;
use analysis::step_kind;
use analysis::top_statements;
use analysis::truncate;
use analysis::visit_calls;
use analysis::visit_function_nodes;
use analysis::Declaration;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use effects::extract_env_keys;
use semantics::branch_condition;
use semantics::build_errors;
use semantics::classify_cpp_effects;
use semantics::collect_error_sites;
use semantics::collect_inputs;
use semantics::cpp_throw_site;
use semantics::enclosing_condition;
use semantics::find_first_call;
use semantics::first_declaration;
use semantics::infer_cpp_type;
use semantics::last_identifier;
use semantics::parameter_type;
use semantics::preceding_comments;
use semantics::status_for_code;
use semantics::stream_callee;
use semantics::strip_numbering;
use semantics::visit_error_sites;
use semantics::visit_inputs;
use semantics::ErrorSite;
