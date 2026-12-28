#![allow(unused_imports, dead_code)]
//! Deterministic discovery of Go functions, methods and type declarations.
//!
//! Only `function_declaration` and `method_declaration` nodes directly under the
//! source file become callables. A Go function literal (`func_literal`) inside a
//! body is never visited, so nested closures cannot leak into the manifest.

use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
pub use discovery::collect_types;
pub use discovery::discover;
use discovery::extract_go_parameters;
use discovery::extract_go_returns;
use discovery::go_method_signature;
use discovery::parameter_types;
use discovery::parse_tree;
use discovery::receiver_type;
use discovery::record_go_fn;
use discovery::DocInfo;
use discovery::TypeIndex;
use types::bare_go_type;
use types::collect_comments;
use types::go_type_lookup_name;
use types::leading_go_comment;
use types::node_text;
use types::normalize_line;
use types::parse_go_doc;
use types::root_of;
