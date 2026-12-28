#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one Ruby method body.
//!
//! The pass reads only the source slice of a discovered function. It orders the
//! body's statements, records calls/guards/transforms/returns, extracts `raise`
//! error codes, and classifies effects. No clock, randomness or map iteration
//! enters the result, so the same input always produces the same `BodyAnalysis`.
//!
//! Wrapper nodes unwrapped here: `body_statement` (the method body), `then` and
//! `else` (branch consequence bodies walked for nested errors), `elsif`
//! (a branch node with its own condition), `argument_list` (call arguments) and
//! `parenthesized_statements` (a parenthesized expression statement). The
//! abstract `_`-prefixed node types in `node-types.json` are field descriptors,
//! never concrete tree nodes, so they are not matched directly.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use super::{callee_name, node_text, normalize_line, unquote};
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
use analysis::has_call;
use analysis::infer_type;
use analysis::node_range_len;
use analysis::parameter_type;
use analysis::statement_expression;
use analysis::statement_facts;
use analysis::truncate;
use analysis::visit_calls;
use analysis::visit_function_nodes;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use semantics::build_errors;
use semantics::classify_ruby_effects;
use semantics::collect_inputs;
use semantics::collect_raise_sites;
use semantics::contains_word;
use semantics::enclosing_condition;
use semantics::extract_env_keys;
use semantics::first_string;
use semantics::is_ident_byte;
use semantics::preceding_hash_comments;
use semantics::raise_code;
use semantics::status_for_code;
use semantics::strip_numbering;
use semantics::visit_inputs;
use semantics::visit_raises;
use semantics::RaiseSite;
