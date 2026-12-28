#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one function body.
//!
//! The pass reads only the source slice of a discovered function: it orders the
//! top-level statements, records calls/guards/transforms/returns, extracts thrown
//! error codes, and classifies effects. No randomness, clock or map iteration
//! enters the result, so the same input always produces the same `BodyAnalysis`.

use std::collections::BTreeSet;

use fnscope_model::{step_code_hash, ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Language, Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::build_step;
use analysis::collect_calls;
use analysis::fallback_detail;
use analysis::fallback_title;
use analysis::find_function_node;
use analysis::function_body;
use analysis::function_name;
use analysis::has_call;
use analysis::is_function_kind;
use analysis::node_range_len;
use analysis::statement_expression;
use analysis::statement_facts;
use analysis::truncate;
use analysis::visit_function_nodes;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use analysis::NUMBER_OPERATORS;
use effects::classify_effects;
use effects::extract_env_keys;
use effects::node_text;
use effects::normalize_line;
use effects::status_for_code;
use semantics::build_errors;
use semantics::callee_bare_name;
use semantics::collect_inputs;
use semantics::collect_throw_sites;
use semantics::declared_type;
use semantics::enclosing_condition;
use semantics::first_declarator;
use semantics::first_string;
use semantics::infer_type;
use semantics::member_root;
use semantics::parameter_type;
use semantics::preceding_comments;
use semantics::strip_numbering;
use semantics::throw_code;
use semantics::unquote;
use semantics::visit_calls;
use semantics::visit_identifiers;
use semantics::visit_inputs;
use semantics::visit_throws;
use semantics::ThrowSite;
