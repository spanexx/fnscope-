#![allow(unused_imports, dead_code)]
//! Deterministic discovery of C++ free functions, class members and type aliases.
//!
//! Tree-sitter-cpp 0.23.4 emits no `method_definition` node: a member function is
//! a `function_definition` inside a `field_declaration_list`, a bodyless method is
//! a `field_declaration`, and a constructor declaration is a `declaration`. All
//! three are handled here. The pass never descends into a `compound_statement`,
//! so a nested helper cannot be mistaken for a top-level callable.

use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
pub use discovery::collect_types;
pub(crate) use discovery::declarator_identity;
use discovery::default_value_json;
pub use discovery::discover;
use discovery::extract_parameters;
use discovery::extract_return;
pub(crate) use discovery::find_function_declarator;
pub(crate) use discovery::parse_tree;
use discovery::record_fn;
use discovery::record_top_level;
use discovery::specifier_name;
use discovery::visit_class_body;
use discovery::TypeIndex;
use types::bare_cpp_name;
use types::collect_comments;
pub(crate) use types::cpp_type_lookup_name;
use types::declarator_names;
use types::leading_cpp_comment;
pub(crate) use types::node_text;
pub(crate) use types::normalize_line;
use types::parse_cpp_doc;
use types::root_of;
pub(crate) use types::unquote;
use types::DocInfo;
