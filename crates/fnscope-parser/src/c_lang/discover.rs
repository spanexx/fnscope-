#![allow(unused_imports, dead_code)]
//! Deterministic discovery of C functions and record types.
//!
//! Only `function_definition` nodes directly under the translation unit become
//! callables. A prototype is a `declaration` wrapping a `function_declarator`,
//! and a nested definition lives inside a `compound_statement`, so neither is
//! visited: one implementation has one entry and no duplicate declarations.
//! `static` functions are ordinary `function_definition` nodes and are included.
//!
//! Wrapper nodes handled (verified in `tree-sitter-c-0.24.2/src/node-types.json`):
//! `pointer_declarator` and `parenthesized_declarator` wrap a
//! `function_declarator`, and `field_declaration_list` wraps struct/union
//! members. This grammar has no `statement_list` wrapper around body
//! statements; `body.rs` still tolerates one defensively.

use std::collections::{BTreeMap, HashMap};

use fnscope_model::{Parameter, ReturnField, ReturnShape};
use tree_sitter::{Node, Parser, Tree};

use crate::resolve::resolve_fields_from_map;
use crate::types::{DiscoveredFn, FnKind};

mod discovery;
mod types;
use discovery::bare_identifier;
pub use discovery::collect_types;
use discovery::declarator_pointer_depth;
pub use discovery::discover;
use discovery::extract_c_parameters;
use discovery::extract_c_returns;
use discovery::find_function_declarator;
use discovery::parse_c_doc;
use discovery::parse_tree;
use discovery::record_c_fn;
use discovery::DocInfo;
use discovery::TypeIndex;
use discovery::DECLARATOR_WRAPPERS;
use types::c_type_lookup_name;
use types::collect_comments;
use types::leading_c_comment;
use types::node_text;
use types::normalize_line;
use types::root_of;
use types::type_prefix;
