#![allow(unused_imports, dead_code)]
//! HTTP routes for user-owned goals, detachable skills and per-patch plans.
//!
//! Every handler resolves the scope through the same store-backed project root as
//! schemas and drafts, so the agent tools and the browser read one truth.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use fnscope_model::{parse_goal_text, PlanRecord};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Arc;

use crate::{error_response, schema_scope, AppState};

#[path = "goals_parts/core.rs"]
mod core;
#[path = "goals_parts/global_skill_routes.rs"]
mod global_skill_routes;
#[path = "goals_parts/helpers.rs"]
mod helpers;
#[path = "goals_parts/host_capability_routes.rs"]
mod host_capability_routes;
#[path = "goals_parts/strategy_routes.rs"]
mod strategy_routes;
#[path = "goals_parts/worker_routes.rs"]
mod worker_routes;

/// Router fragment for strategy, skills and worker registry routes.
pub(crate) fn strategy_router() -> axum::Router<std::sync::Arc<AppState>> {
    strategy_routes::router()
        .merge(global_skill_routes::router())
        .merge(worker_routes::router())
        .merge(host_capability_routes::router())
}
pub(crate) use core::approve_goal;
use core::bad_request;
use core::blocking_error;
pub(crate) use core::create_goal;
pub(crate) use core::create_skill;
pub(crate) use core::delete_goal;
pub(crate) use core::delete_skill;
pub(crate) use core::goal_detail;
use core::goal_import_fields;
pub(crate) use core::list_goals;
pub(crate) use core::list_plans;
pub(crate) use core::list_skills;
use core::parse_constraint_value;
pub(crate) use core::reject_goal;
use core::scope_store;
pub(crate) use core::update_goal;
pub(crate) use core::update_skill;
pub(crate) use helpers::delete_plan;
pub(crate) use helpers::get_goal_state;
pub(crate) use helpers::list_strategies;
pub(crate) use helpers::plan_detail;
pub(crate) use helpers::put_goal_state;
pub(crate) use helpers::save_plan;
