#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one Kotlin function body.
//!
//! The pass reads only the function located by the discovery record: it orders
//! top-level statements, records calls/branches/transforms/returns, extracts
//! error codes and classifies effects. No clock, randomness or map iteration
//! enters the result, so the same input always produces the same `BodyAnalysis`.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::kotlin::kotlin_language;
use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::build_step;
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
use analysis::visit_function_nodes;
use analysis::Declaration;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use analysis::WRAPPER_KINDS;
use effects::children_vec;
use effects::classify_kotlin_effects;
use effects::declared_name;
use effects::env_keys;
use effects::first_kind;
use effects::first_kind_text;
use effects::node_text;
use effects::normalize_line;
use effects::unwrap;
use semantics::branch_condition;
use semantics::build_errors;
use semantics::callee_bare_name;
use semantics::collect_calls;
use semantics::collect_error_sites;
use semantics::collect_inputs;
use semantics::enclosing_condition;
use semantics::first_declaration;
use semantics::first_string_literal;
use semantics::guard_call;
use semantics::infer_kotlin_type;
use semantics::preceding_comments;
use semantics::status_for_code;
use semantics::strip_numbering;
use semantics::throw_code;
use semantics::unquote;
use semantics::visit_calls;
use semantics::visit_error_sites;
use semantics::visit_identifiers;
use semantics::visit_inputs;
use semantics::ErrorKind;
use semantics::ErrorSite;
