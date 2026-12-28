#![allow(unused_imports, dead_code)]
//! Deterministic discovery of Ruby methods and their owning scopes.
//!
//! Only module-level `method`/`singleton_method` nodes and the direct method
//! members of a `class`/`module` body are recorded. A helper nested inside a
//! method body is never a second callable, and `attr_*` calls are not functions.
//! Everything is derived from the tree-sitter AST and exact source slices, so
//! discovery is stable across runs and never invents a module path.
//!
//! Wrapper nodes unwrapped here: `body_statement` (the `body` field of `class`
//! and `module`), `method_parameters` (the `parameters` field of a method), and
//! `argument_list` (the `arguments` field of `attr_*` and `Struct.new` calls).
//! The abstract `_`-prefixed node types in `node-types.json` are field
//! descriptors, not concrete tree nodes, so they are never matched directly.

use std::collections::BTreeMap;

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use super::{callee_name, node_text, normalize_line, unquote};
use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
use discovery::bracket_value;
pub use discovery::collect_types;
use discovery::description_from_comments;
pub use discovery::discover;
use discovery::extract_parameters;
use discovery::extract_returns;
use discovery::field_text;
use discovery::index_class;
use discovery::index_scope_children;
use discovery::leading_comments;
use discovery::parse_tree;
use discovery::record_function;
use discovery::type_index;
use discovery::visit_scope;
use discovery::yard_attribute_types;
use discovery::yard_params;
use discovery::yard_return;
use types::argument_words;
use types::index_constant_assignment;
