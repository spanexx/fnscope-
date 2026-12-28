#![allow(unused_imports, dead_code)]
//! Deterministic discovery of Swift callables and object-shaped types.
//!
//! The cached `tree-sitter-swift` 0.7.4 grammar has no `struct_declaration` or
//! `extension_declaration` node: `class`, `struct`, `actor`, `extension` and
//! `enum` all share one `class_declaration` kind, separated by its
//! `declaration_kind` field. Only direct function and initializer children of
//! that type body are callables; functions nested in a body are local and are
//! deliberately skipped.

use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use serde_json::Value;
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
pub use discovery::collect_types;
use discovery::default_after;
use discovery::default_json;
pub use discovery::discover;
use discovery::extract_parameters;
use discovery::extract_returns;
use discovery::is_async;
use discovery::parse_tree;
use discovery::record_fn;
use discovery::strip_arrow;
use discovery::strip_type_markers;
use discovery::unescape_string;
use discovery::visit_top_level;
use discovery::visit_type;
use discovery::TypeIndex;
use types::collect_comments;
use types::leading_swift_doc;
use types::node_text;
use types::parse_doc;
use types::root_of;
use types::stored_properties;
use types::DocInfo;
