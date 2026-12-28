#![allow(unused_imports, dead_code)]
//! Deterministic discovery of Kotlin functions, class members and types.
//!
//! The `-ng` grammar uses named fields plus wrapper/supertype nodes; helpers
//! below combine both so only payload nodes are filtered on. Only declarations
//! directly under `source_file`, `class_body` or `companion_object` become
//! callables; a `function_declaration` inside a `function_body`/`block` wrapper
//! is a local function and is never visited.

use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::kotlin::kotlin_language;
use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
use discovery::collect_members;
pub use discovery::collect_types;
pub use discovery::discover;
use discovery::extract_parameters;
use discovery::extract_returns;
use discovery::parse_tree;
use discovery::record_constructor;
use discovery::record_fn;
use discovery::visit_class_members;
use discovery::TypeIndex;
use discovery::TYPE_KINDS;
use discovery::WRAPPER_KINDS;
use types::bare_lookup;
use types::children_vec;
use types::clean_default;
use types::collect_comments;
use types::declared_name;
use types::first_kind;
use types::first_kind_text;
use types::is_type_kind;
use types::leading_kotlin_comment;
use types::node_text;
use types::normalize_line;
use types::parse_kotlin_doc;
use types::push_field;
use types::root_of;
use types::type_child_text;
use types::unwrap;
use types::DocInfo;
