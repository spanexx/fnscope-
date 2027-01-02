//! Workspace tool adapters exposed to the pure agent controller.

pub mod api_workbench;
pub(crate) mod api_workbench_args;
mod api_workbench_specs;
#[cfg(test)]
mod api_workbench_tests;
pub mod app;
pub mod blueprint;
pub mod change;
mod extra;
pub mod filesystem;
pub mod focus;
pub mod goal;
mod goal_spec;
pub mod graph;
pub mod strategy;
pub mod terminal;
pub mod terminal_close;
pub mod trace;
pub mod workspace;
