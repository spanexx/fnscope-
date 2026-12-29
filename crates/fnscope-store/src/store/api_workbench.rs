//! Local-first persistence for the API workbench: endpoints, scenarios and auth profiles.
//!
//! Every record is keyed by the canonical project root so switching scopes never
//! leaks requests or secrets between projects. Secrets stay server-side; the
//! serialized profile omits the raw value and exposes only `secretSet`.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

static API_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Builds a locally unique id such as `ep_...`, `sc_...` or `auth_...`.
fn next_api_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = API_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{nanos:032x}{counter:04x}")
}

/// Canonical project key for every API workbench table.
fn api_root(root: &Path) -> String {
    canonical_root(root).unwrap_or_else(|_| root_text(root))
}

fn now_text() -> String {
    Utc::now().to_rfc3339()
}

fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).context("encoding api workbench payload")
}

fn decode<T: for<'de> Deserialize<'de>>(text: &str, label: &str) -> Result<T> {
    serde_json::from_str(text).with_context(|| format!("decoding {label}"))
}

fn ensure_root_owner(
    connection: &rusqlite::Connection,
    table: &str,
    id: &str,
    root: &str,
) -> Result<()> {
    let current: Option<String> = connection
        .query_row(
            &format!("SELECT project_root FROM {table} WHERE id = ?1"),
            [id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(owner) = current {
        if owner != root {
            bail!("record {id} belongs to another project");
        }
    }
    Ok(())
}

impl Store {
    /// Lists saved endpoints for one project, newest first.
    pub fn list_api_endpoints(&self, root: &Path) -> Result<Vec<ApiEndpoint>> {
        let key = api_root(root);
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, name, method, path, headers_json, body, auth_profile_id, description,
                    created_at, updated_at
             FROM api_endpoints WHERE project_root = ?1 ORDER BY updated_at DESC, id",
        )?;
        let rows = statement.query_map([&key], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut endpoints = Vec::new();
        for row in rows {
            let (id, name, method, path, headers, body, auth, description, created, updated) = row?;
            let headers: Vec<ApiHeader> = decode(&headers, "endpoint headers")?;
            endpoints.push(ApiEndpoint {
                id,
                name,
                request: ApiRequestSpec {
                    method,
                    path,
                    headers,
                    body,
                    auth_profile_id: auth,
                },
                description,
                created_at: created,
                updated_at: updated,
            });
        }
        Ok(endpoints)
    }

    /// Inserts or updates an endpoint, generating an id and timestamps when absent.
    pub fn save_api_endpoint(&self, root: &Path, endpoint: &ApiEndpoint) -> Result<ApiEndpoint> {
        let key = api_root(root);
        let mut saved = endpoint.clone();
        saved.request = saved.request.clone().normalized();
        if saved.id.trim().is_empty() {
            saved.id = next_api_id("ep");
        }
        let connection = self.lock();
        ensure_root_owner(&connection, "api_endpoints", &saved.id, &key)?;
        let now = now_text();
        if saved.created_at.is_empty() {
            saved.created_at = now.clone();
        }
        saved.updated_at = now;
        let headers = encode(&saved.request.headers)?;
        let auth = saved
            .request
            .auth_profile_id
            .clone()
            .filter(|value| !value.trim().is_empty());
        connection.execute(
            "INSERT INTO api_endpoints
                (id, project_root, name, method, path, headers_json, body, auth_profile_id,
                 description, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, method = excluded.method, path = excluded.path,
                headers_json = excluded.headers_json, body = excluded.body,
                auth_profile_id = excluded.auth_profile_id,
                description = excluded.description, updated_at = excluded.updated_at",
            params![
                saved.id,
                key,
                saved.name,
                saved.request.method,
                saved.request.path,
                headers,
                saved.request.body,
                auth,
                saved.description,
                saved.created_at,
                saved.updated_at,
            ],
        )?;
        Ok(saved)
    }

    /// Deletes one endpoint owned by the project; returns whether a row was removed.
    pub fn delete_api_endpoint(&self, root: &Path, id: &str) -> Result<bool> {
        let key = api_root(root);
        let connection = self.lock();
        let changed = connection.execute(
            "DELETE FROM api_endpoints WHERE id = ?1 AND project_root = ?2",
            params![id, key],
        )?;
        Ok(changed > 0)
    }

    /// Lists saved scenarios for one project, newest first.
    pub fn list_api_scenarios(&self, root: &Path) -> Result<Vec<ApiScenario>> {
        let key = api_root(root);
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, name, description, steps_json, created_at, updated_at
             FROM api_scenarios WHERE project_root = ?1 ORDER BY updated_at DESC, id",
        )?;
        let rows = statement.query_map([&key], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut scenarios = Vec::new();
        for row in rows {
            let (id, name, description, steps, created, updated) = row?;
            scenarios.push(ApiScenario {
                id,
                name,
                description,
                steps: decode(&steps, "scenario steps")?,
                created_at: created,
                updated_at: updated,
            });
        }
        Ok(scenarios)
    }

    /// Inserts or updates a scenario, generating an id and timestamps when absent.
    pub fn save_api_scenario(&self, root: &Path, scenario: &ApiScenario) -> Result<ApiScenario> {
        let key = api_root(root);
        let mut saved = scenario.clone();
        if saved.id.trim().is_empty() {
            saved.id = next_api_id("sc");
        }
        for step in &mut saved.steps {
            if step.id.trim().is_empty() {
                step.id = next_api_id("stp");
            }
            step.request = step.request.clone().normalized();
        }
        let connection = self.lock();
        ensure_root_owner(&connection, "api_scenarios", &saved.id, &key)?;
        let now = now_text();
        if saved.created_at.is_empty() {
            saved.created_at = now.clone();
        }
        saved.updated_at = now;
        let steps = encode(&saved.steps)?;
        connection.execute(
            "INSERT INTO api_scenarios
                (id, project_root, name, description, steps_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, description = excluded.description,
                steps_json = excluded.steps_json, updated_at = excluded.updated_at",
            params![
                saved.id,
                key,
                saved.name,
                saved.description,
                steps,
                saved.created_at,
                saved.updated_at,
            ],
        )?;
        Ok(saved)
    }

    /// Deletes one scenario owned by the project; returns whether a row was removed.
    pub fn delete_api_scenario(&self, root: &Path, id: &str) -> Result<bool> {
        let key = api_root(root);
        let connection = self.lock();
        let changed = connection.execute(
            "DELETE FROM api_scenarios WHERE id = ?1 AND project_root = ?2",
            params![id, key],
        )?;
        Ok(changed > 0)
    }

    /// Lists auth profiles including secrets; HTTP handlers must mask before serializing.
    pub fn list_auth_profiles(&self, root: &Path) -> Result<Vec<AuthProfile>> {
        let key = api_root(root);
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, name, kind, header, query_param, secret, created_at, updated_at
             FROM api_auth_profiles WHERE project_root = ?1 ORDER BY updated_at DESC, id",
        )?;
        let rows = statement.query_map([&key], |row| {
            Ok(AuthProfile {
                id: row.get(0)?,
                name: row.get(1)?,
                kind: row.get(2)?,
                header: row.get(3)?,
                query_param: row.get(4)?,
                secret: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row?);
        }
        Ok(profiles)
    }

    /// Reads one auth profile by id.
    pub fn get_auth_profile(&self, root: &Path, id: &str) -> Result<Option<AuthProfile>> {
        let key = api_root(root);
        let connection = self.lock();
        let profile = connection
            .query_row(
                "SELECT id, name, kind, header, query_param, secret, created_at, updated_at
                 FROM api_auth_profiles WHERE project_root = ?1 AND id = ?2",
                params![key, id],
                |row| {
                    Ok(AuthProfile {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        kind: row.get(2)?,
                        header: row.get(3)?,
                        query_param: row.get(4)?,
                        secret: row.get(5)?,
                        created_at: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            )
            .optional()?;
        Ok(profile)
    }

    /// Inserts or updates an auth profile; an omitted secret keeps the stored one.
    pub fn save_auth_profile(&self, root: &Path, profile: &AuthProfile) -> Result<AuthProfile> {
        let key = api_root(root);
        let mut saved = profile.clone();
        saved.kind = saved.kind.trim().to_owned();
        if saved.kind.is_empty() {
            saved.kind = "bearer".to_owned();
        }
        if saved.kind.eq_ignore_ascii_case("none") {
            saved.secret = None;
        }
        let connection = self.lock();
        let now = now_text();
        if saved.id.trim().is_empty() {
            saved.id = next_api_id("auth");
        } else {
            ensure_root_owner(&connection, "api_auth_profiles", &saved.id, &key)?;
            if saved.secret.is_none() {
                // Query on the same held connection; calling get_auth_profile here would
                // re-lock the store mutex and deadlock.
                let existing: Option<(Option<String>, String)> = connection
                    .query_row(
                        "SELECT secret, created_at FROM api_auth_profiles
                         WHERE project_root = ?1 AND id = ?2",
                        params![key, saved.id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                if let Some((secret, created_at)) = existing {
                    saved.secret = secret;
                    if saved.created_at.is_empty() {
                        saved.created_at = created_at;
                    }
                }
            }
        }
        if saved.created_at.is_empty() {
            saved.created_at = now.clone();
        }
        saved.updated_at = now;
        connection.execute(
            "INSERT INTO api_auth_profiles
                (id, project_root, name, kind, header, query_param, secret, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, kind = excluded.kind, header = excluded.header,
                query_param = excluded.query_param, secret = excluded.secret,
                updated_at = excluded.updated_at",
            params![
                saved.id,
                key,
                saved.name,
                saved.kind,
                saved.header,
                saved.query_param,
                saved.secret,
                saved.created_at,
                saved.updated_at,
            ],
        )?;
        Ok(saved)
    }

    /// Deletes one auth profile; callers must also clear references when desired.
    pub fn delete_auth_profile(&self, root: &Path, id: &str) -> Result<bool> {
        let key = api_root(root);
        let connection = self.lock();
        let changed = connection.execute(
            "DELETE FROM api_auth_profiles WHERE id = ?1 AND project_root = ?2",
            params![id, key],
        )?;
        Ok(changed > 0)
    }
}
