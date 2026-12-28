#![allow(unused_imports, dead_code)]
//! Deterministic discovery of C# callables inside namespace-level types.
//!
//! Only `class_declaration`, `struct_declaration` and `record_declaration`
//! reachable from a namespace or the compilation unit are walked. Their direct
//! `method_declaration` and `constructor_declaration` members, C# 12 primary
//! constructors, and first-level `local_function_statement` nodes become
//! callables. A local function nested inside another local function is skipped,
//! and discovery never invents a module path from `relative_path`.

use std::collections::BTreeMap;

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
pub use discovery::collect_types;
pub use discovery::discover;
use discovery::extract_parameters;
use discovery::parse_tree;
use discovery::primary_constructor;
use discovery::push_function;
use discovery::record_local_function;
use discovery::record_member;
use discovery::record_primary_constructor;
pub(crate) use discovery::type_index;
use discovery::visit_declaration_list;
use discovery::visit_global_statement;
use discovery::visit_type;
use discovery::visit_type_index;
use discovery::visit_typed_declaration_list;
use discovery::TYPE_KINDS;
use types::collect_field_declaration;
use types::collect_property_declaration;
use types::doc_description;
use types::index_one_type;
use types::is_async;
use types::is_nullable_parameter;
use types::leading_slash_comments;
use types::node_text;
use types::strip_xml_tags;
pub(super) use types::value_after_equals;
