#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one C function body.
//!
//! The pass reads only the function located by the discovery record: it orders
//! top-level statements, records calls/guards/transforms/returns, extracts C
//! error idioms and classifies effects. No clock, randomness or map iteration
//! enters the result, so the same input always produces the same `BodyAnalysis`.
//!
//! `compound_statement` holds statements directly in tree-sitter-c 0.24.2; a
//! `statement_list` wrapper is unwrapped defensively if a future grammar adds
//! one, mirroring the Go adapter's handling of that wrapper.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::bare_identifier;
use analysis::build_step;
use analysis::callee_bare_name;
use analysis::collect_calls;
use analysis::fallback_detail;
use analysis::fallback_title;
use analysis::find_function_declarator;
use analysis::find_function_node;
use analysis::function_body;
use analysis::function_name;
use analysis::has_call;
use analysis::is_function_kind;
use analysis::node_range_len;
use analysis::statement_facts;
use analysis::step_kind;
use analysis::truncate;
use analysis::visit_calls;
use analysis::visit_function_nodes;
use analysis::StatementFacts;
use analysis::DECLARATOR_WRAPPERS;
use analysis::NON_INPUT_WORDS;
use effects::collect_all_callees;
use effects::extract_env_keys;
use effects::node_text;
use effects::normalize_line;
use effects::unquote;
use effects::visit_env_keys;
use semantics::branch_condition;
use semantics::build_errors;
use semantics::c_error_call;
use semantics::c_error_return;
use semantics::classify_c_effects;
use semantics::collect_error_sites;
use semantics::collect_inputs;
use semantics::enclosing_condition;
use semantics::fallback_when;
use semantics::first_declaration;
use semantics::infer_c_type;
use semantics::preceding_comments;
use semantics::status_for_code;
use semantics::strip_numbering;
use semantics::visit_error_sites;
use semantics::visit_identifiers;
use semantics::visit_inputs;
use semantics::Declaration;
use semantics::ErrorKind;
use semantics::ErrorSite;
