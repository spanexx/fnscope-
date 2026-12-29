//! Black-box source control domain: the change ledger, graph diffs and Change Blueprints.
//!
//! Callers use the `Store` facade methods and the exported ledger/artifact types.
//! Git is not a dependency: fnscope-native artifacts are first-class change records.

mod annotation_plan_links;
mod artifact_snapshot;
mod artifacts;
mod change_blueprints;
mod graph_changes;
mod graph_diff;
mod graph_write;
mod types;

pub(crate) use artifact_snapshot::*;
pub use artifacts::SourceControlArtifactChange;
pub(crate) use artifacts::*;
pub(crate) use graph_diff::*;
pub use types::{GraphChangeEvent, GraphChangeSummary, GraphFunctionChange};
