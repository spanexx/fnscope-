#![allow(unused_imports, dead_code)]
//! Language-agnostic data-model extraction that runs beside function discovery.
//!
//! The scanner asks one entry point, [`extract_schemas`], for neutral candidates so the
//! graph builder never learns a grammar. TypeScript, Python, Go and Rust reuse the
//! tree-sitter grammars already compiled into this crate; Prisma and SQL use small text
//! scanners because those formats have no grammar here.

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::{Node, Parser};

mod database;
mod extraction;
mod models;
use database::normalize_sql_ident;
use database::split_sql_commas;
use database::sql_candidates;
use database::sql_default;
use database::sql_foreign_key_columns;
use database::sql_reference_target;
use database::sql_table;
use extraction::decorated_text;
pub use extraction::extract_schemas;
use extraction::file_name;
use extraction::has_generated_marker;
use extraction::is_noise_path;
use extraction::node_text;
use extraction::one_line;
use extraction::parse;
use extraction::push_field;
use extraction::push_relation;
use extraction::python_candidates;
use extraction::ts_candidates;
use extraction::ts_class_fields;
use extraction::ts_container_fields;
use extraction::ts_declaration;
use extraction::ts_optional;
pub use extraction::SchemaCandidate;
pub use extraction::SchemaFieldCandidate;
pub use extraction::SchemaRelationCandidate;
use extraction::GENERATED_MARKER;
use models::go_candidates;
use models::go_struct_fields;
use models::has_pub_modifier;
use models::is_exported;
use models::prisma_candidates;
use models::prisma_default;
use models::prisma_relation_label;
use models::python_class;
use models::rust_candidates;
