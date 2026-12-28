#![allow(unused_imports, dead_code)]
//! Deterministic discovery of top-level PHP functions and class methods.
//!
//! Only `function_definition` nodes at program/namespace scope and direct
//! `method_declaration` members of a `class_declaration` are recorded. A helper
//! nested in a body is never a second callable. Every filter starts from a
//! named field or an explicitly unwrapped wrapper listed in
//! `docs/contract/adapters/php.md`, so no grammar kind is guessed by text.

use std::collections::BTreeMap;

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
use discovery::bare_variable_name;
use discovery::class_shape;
pub use discovery::collect_types;
use discovery::const_element_name;
pub use discovery::discover;
use discovery::extract_parameters;
use discovery::extract_returns;
use discovery::first_expression_text;
use discovery::index_classes;
use discovery::infer_literal_type;
use discovery::infer_operator_type;
use discovery::parse_tree;
use discovery::record_function;
pub(super) use discovery::type_index;
use discovery::unwrap_statement;
use discovery::visit_class;
use discovery::visit_scope_children;
use discovery::visit_scope_item;
use types::leading_doc_comment;
use types::node_text;
use types::normalize_line;
use types::strip_doc_line;
