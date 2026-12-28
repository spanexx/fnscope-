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
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
pub use discovery::collect_types;
pub use discovery::discover;
use discovery::extract_returns;
use discovery::extract_rust_parameters;
use discovery::parse_tree;
use discovery::record_rust_fn;
use discovery::strip_rust_generics;
use discovery::strip_rust_type;
use discovery::visit_rust_impl;
use discovery::visit_rust_top_level;
use discovery::DocInfo;
use discovery::TypeIndex;
use types::collect_comments;
use types::collect_rust_doc_comments;
use types::is_async;
use types::leading_comment;
use types::leading_rust_doc;
use types::node_text;
use types::parse_doc;
use types::root_of;
use types::statement_start;
use types::strip_colon;
