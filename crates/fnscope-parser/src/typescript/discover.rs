#![allow(unused_imports, dead_code)]
//! Deterministic discovery of module-scoped functions and class methods.
//!
//! The pass walks only the shapes that can legally be a callable export or class member. It
//! never descends into a function body, so a nested helper is never mistaken for a top-level
//! function. Everything is derived from source text and the tree-sitter AST — no heuristics
//! that vary between runs.

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use std::collections::{BTreeMap, HashMap};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind, Lang};

mod discovery;
mod types;
pub use discovery::collect_types;
pub use discovery::discover;
use discovery::extract_parameters;
use discovery::extract_returns;
use discovery::infer_literal_type;
use discovery::literal_json;
use discovery::parameter_head;
use discovery::parse_parameter;
use discovery::parse_tree;
use discovery::record;
use discovery::unescape;
use discovery::visit_class;
use discovery::visit_top_level;
use discovery::TypeIndex;
use types::collect_comments;
use types::is_async;
use types::leading_comment;
use types::node_text;
use types::parse_doc;
use types::root_of;
use types::statement_start;
use types::strip_colon;
use types::DocInfo;
