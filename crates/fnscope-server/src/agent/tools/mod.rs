//! Workspace tool adapters exposed to the pure agent controller.

pub mod api_workbench;
pub(crate) mod api_workbench_args;
mod api_workbench_specs;
#[cfg(test)]
mod api_workbench_tests;
pub mod app;
pub mod blueprint;
pub mod filesystem;
pub mod focus;
pub mod goal;
pub mod graph;
pub mod terminal;
pub mod trace;
pub mod workspace;
