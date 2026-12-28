#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one Python function body.
//!
//! The pass reads only the source slice of a discovered function. It orders the
//! body's statements, records calls/guards/transforms/returns, extracts `raise`
//! error codes, and classifies effects. No clock, randomness or map iteration
//! enters the result, so the same input always produces the same `BodyAnalysis`.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod semantics;
pub use analysis::analyze;
use analysis::assignment_left;
use analysis::build_step;
use analysis::classify_statement;
use analysis::collect_calls;
use analysis::condition_text;
use analysis::declared_type;
use analysis::fallback_detail;
use analysis::fallback_title;
use analysis::find_function_node;
use analysis::function_body;
use analysis::has_call;
use analysis::infer_type;
use analysis::is_docstring;
use analysis::node_range_len;
use analysis::parameter_type;
use analysis::statement_expression;
use analysis::statement_facts;
use analysis::truncate;
use analysis::visit_function_nodes;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use semantics::build_errors;
use semantics::callee_bare_name;
use semantics::classify_python_effects;
use semantics::collect_inputs;
use semantics::collect_raise_sites;
use semantics::enclosing_condition;
use semantics::extract_env_keys;
use semantics::first_string;
use semantics::node_text;
use semantics::normalize_line;
use semantics::preceding_hash_comments;
use semantics::raise_code;
use semantics::status_for_code;
use semantics::strip_numbering;
use semantics::unquote;
use semantics::visit_calls;
use semantics::visit_identifiers;
use semantics::visit_inputs;
use semantics::visit_raises;
use semantics::RaiseSite;
