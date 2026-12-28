//! Deterministic scanning and manifest I/O for fnscope.
//!
//! [`scan`] builds a validated but un-enriched [`fnscope_model::FnGraph`]; an
//! enrichment pass may run between scanning and [`write_manifest`] without
//! changing any id or content hash.

pub mod blueprint_check;
pub mod blueprint_inspect;
pub mod breadcrumbs;
pub mod codegen;
pub mod manifest;
pub mod normalize;
pub mod scan;
pub mod scope_boundary;

pub use blueprint_check::check_blueprint;
pub use blueprint_inspect::{inspect_blueprint, INSPECT_RULE_COUNT};
pub use breadcrumbs::link_breadcrumbs;
pub use codegen::{apply_generation, plan_generation, safe_join, GenerateInput};
pub use manifest::{read_manifest, write_manifest};
pub use normalize::{ast_hash, make_id, normalize_source};
pub use scan::{scan, walk_source_files, ScanOptions, ScanReport};
pub use scope_boundary::{
    boundary_prompt, resolve_boundary, BoundaryEdge, BoundaryGroup, ScopeBoundary, ScopeLevel,
};
