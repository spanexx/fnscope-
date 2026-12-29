//! API workbench routes: saved endpoints, scenarios, auth profiles, send/run/load.
//!
//! Everything lives behind the same scope guard as schemas and drafts, so a
//! scope id resolves to one project root in the store.

mod assertions;
mod crud;
mod engine;
mod load;
mod runner;
mod scenario;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_http;

pub(crate) use assertions::*;
pub(crate) use crud::*;
pub(crate) use engine::*;
pub(crate) use load::*;
pub(crate) use runner::*;
pub(crate) use scenario::*;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::response::Response;
use fnscope_store::{AuthProfile, Store};

use crate::{schema_scope, AppState};

/// Resolves a scope id to its store and canonical project root.
pub(crate) fn workbench_scope(
    state: &AppState,
    id: &str,
) -> Result<(Arc<Store>, String), Response> {
    schema_scope(state, id)
}

/// Loads every auth profile for a project, keyed by id for request resolution.
pub(crate) fn profile_map(
    store: &Store,
    root: &str,
) -> Result<HashMap<String, AuthProfile>, String> {
    store
        .list_auth_profiles(Path::new(root))
        .map_err(|error| format!("could not load auth profiles: {error}"))
        .map(|profiles| {
            profiles
                .into_iter()
                .map(|profile| (profile.id.clone(), profile))
                .collect()
        })
}
