#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one Swift function body.
//!
//! The pass reads only the source slice of a discovered function: it orders the
//! top-level statements, records calls/guards/transforms/returns, extracts thrown
//! error codes, and classifies effects. No randomness, clock or map iteration
//! enters the result, so the same input always produces the same `BodyAnalysis`.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::assigned_name;
use analysis::build_step;
use analysis::declared_type;
use analysis::find_function_node;
use analysis::function_body;
use analysis::infer_type;
use analysis::is_function_kind;
use analysis::node_range_len;
use analysis::statement_facts;
use analysis::visit_function_nodes;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use effects::classify_swift_effects;
use effects::extract_environment_keys;
use effects::node_text;
use effects::normalize_line;
use semantics::build_errors;
use semantics::callee_bare_name;
use semantics::collect_calls;
use semantics::collect_inputs;
use semantics::collect_throw_sites;
use semantics::enclosing_condition;
use semantics::fallback_detail;
use semantics::fallback_title;
use semantics::first_string_or_identifier;
use semantics::has_call;
use semantics::labeled_code;
use semantics::preceding_comments;
use semantics::status_for_code;
use semantics::strip_numbering;
use semantics::throw_code;
use semantics::truncate;
use semantics::unquote;
use semantics::visit_calls;
use semantics::visit_identifiers;
use semantics::visit_inputs;
use semantics::visit_throws;
use semantics::ThrowSite;
