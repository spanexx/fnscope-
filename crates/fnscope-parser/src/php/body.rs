#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one PHP function body.
//!
//! Only the direct statements of the declaration's `compound_statement` become
//! steps, in source order. Calls, guards, transforms and returns follow the
//! locked §4 mapping; throws and side-effect markers are collected from the
//! whole function slice. No clock, randomness or map iteration enters a result.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::assignment_left;
use analysis::build_step;
use analysis::classify_statement;
use analysis::declared_type;
use analysis::find_function_node;
use analysis::infer_type;
use analysis::is_call;
use analysis::node_range_len;
use analysis::statement_expression;
use analysis::statement_facts;
use analysis::unwrap_statement;
use analysis::visit_function_nodes;
use analysis::StatementFacts;
use analysis::CALL_KINDS;
use analysis::NON_INPUT_WORDS;
use effects::build_errors;
use effects::classify_php_effects;
use effects::extract_env_keys;
use effects::node_text;
use effects::normalize_line;
use effects::status_for_code;
use effects::strip_outer_parens;
use effects::unquote;
use semantics::callee_bare_name;
use semantics::collect_callee_identifiers;
use semantics::collect_calls;
use semantics::collect_inputs;
use semantics::collect_throw_sites;
use semantics::condition_text;
use semantics::enclosing_condition;
use semantics::fallback_detail;
use semantics::fallback_title;
use semantics::first_expression_text;
use semantics::first_string;
use semantics::has_call;
use semantics::infer_binary_type;
use semantics::infer_cast_type;
use semantics::infer_unary_type;
use semantics::infer_wrapped_type;
use semantics::parameter_type;
use semantics::preceding_slash_comments;
use semantics::right_has_call;
use semantics::strip_numbering;
use semantics::throw_code;
use semantics::truncate;
use semantics::visit_calls;
use semantics::visit_inputs;
use semantics::visit_throws;
use semantics::ThrowSite;
