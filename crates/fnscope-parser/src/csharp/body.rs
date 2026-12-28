#![allow(unused_imports, dead_code)]
//! Deterministic, AST-backed analysis of one C# callable body.
//!
//! The pass reads only the source slice of a discovered function. It orders the
//! top-level statements of a `block`, records calls/guards/transforms/returns,
//! extracts `throw new` error codes and classifies effects. No clock, randomness
//! or map iteration enters the result, so identical input yields identical facts.

use std::collections::BTreeSet;

use fnscope_model::{ErrorSpec, Parameter, Purity, Step, StepKind};
use tree_sitter::{Node, Parser};

use crate::types::{BodyAnalysis, DiscoveredFn};

use super::discover::value_after_equals;

mod analysis;
mod effects;
mod semantics;
pub use analysis::analyze;
use analysis::assignment_left;
use analysis::block_statements;
use analysis::build_step;
use analysis::classify_statement;
use analysis::find_function_node;
use analysis::function_body;
use analysis::node_matches;
use analysis::node_range_len;
use analysis::primary_parameter_list;
use analysis::statement_facts;
use analysis::visit_nodes;
use analysis::StatementFacts;
use analysis::NON_INPUT_WORDS;
use analysis::OPAQUE_KINDS;
use effects::build_errors;
use effects::classify_effects;
use effects::enclosing_condition;
use effects::extract_env_keys;
use effects::node_text;
use effects::normalize_line;
use effects::status_for_code;
use effects::unquote;
use semantics::bare_name;
use semantics::callee_bare_name;
use semantics::collect_calls;
use semantics::collect_inputs;
use semantics::collect_throw_sites;
use semantics::condition_text;
use semantics::declared_type;
use semantics::fallback_detail;
use semantics::fallback_title;
use semantics::first_string;
use semantics::has_call;
use semantics::infer_type;
use semantics::initializer_has_call;
use semantics::parameter_type;
use semantics::preceding_comments;
use semantics::strip_xml_tags;
use semantics::throw_code;
use semantics::truncate;
use semantics::visit_calls;
use semantics::visit_identifiers;
use semantics::visit_inputs;
use semantics::visit_throws;
use semantics::ThrowSite;
