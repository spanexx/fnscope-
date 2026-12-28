#![allow(unused_imports, dead_code)]
//! Deterministic discovery of Java callables and object-shaped types.
//!
//! Only methods and constructors directly inside a top-level class, interface or
//! record become callables. The `class_body`/`interface_body` wrappers are
//! unwrapped explicitly; classes nested inside a method body are never visited,
//! so local classes and their methods cannot leak into the manifest.

use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
pub use discovery::collect_types;
pub use discovery::discover;
use discovery::extract_java_parameters;
use discovery::extract_java_returns;
use discovery::field_declaration_fields;
use discovery::parse_java_doc;
use discovery::parse_tree;
use discovery::record_method;
use discovery::DocInfo;
use discovery::TypeIndex;
use types::collect_line_comments;
use types::leading_line_comment;
use types::node_text;
use types::normalize_line;
use types::root_of;
