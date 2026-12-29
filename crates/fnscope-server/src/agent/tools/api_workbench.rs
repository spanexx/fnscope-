//! Assistant tools for the API workbench: full CRUD, request sends, scenario runs and load tests.
//!
//! The handlers call the same engine and store methods as the HTTP routes, so an
//! assistant action is indistinguishable from a click in the workbench UI.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use fnscope_agent::{Tool, ToolCall, ToolRegistry, ToolResult, ToolSpec};
use fnscope_store::{ApiEndpoint, ApiRequestSpec, ApiScenario, AuthProfile, Store};
use serde_json::{json, Value};

use crate::{profile_map, run_load, run_scenario, send_request, LoadRequest};

use super::api_workbench_args::{
    auth_from_args, endpoint_from_args, request_from_args, scenario_from_args, string_arg,
    variables,
};
pub(crate) use super::api_workbench_specs::{is_mutating_suffix, specs};

#[derive(Clone, Copy)]
enum Kind {
    List,
    UpsertEndpoint,
    DeleteEndpoint,
    UpsertScenario,
    DeleteScenario,
    UpsertAuth,
    DeleteAuth,
    Send,
    RunScenario,
    RunStep,
    LoadTest,
}

fn spec_for(kind: Kind) -> ToolSpec {
    let index = match kind {
        Kind::List => 0,
        Kind::UpsertEndpoint => 1,
        Kind::DeleteEndpoint => 2,
        Kind::UpsertScenario => 3,
        Kind::DeleteScenario => 4,
        Kind::UpsertAuth => 5,
        Kind::DeleteAuth => 6,
        Kind::Send => 7,
        Kind::RunScenario => 8,
        Kind::RunStep => 9,
        Kind::LoadTest => 10,
    };
    specs().swap_remove(index)
}

struct WorkbenchTool {
    root: PathBuf,
    store: Arc<Store>,
    kind: Kind,
}

impl Tool for WorkbenchTool {
    fn spec(&self) -> ToolSpec {
        spec_for(self.kind)
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        match self.run(call) {
            Ok((summary, data)) => ToolResult::done(summary, data),
            Err(error) => ToolResult::failed(error),
        }
    }
}

impl WorkbenchTool {
    fn profiles(&self) -> Result<HashMap<String, AuthProfile>, String> {
        profile_map(&self.store, &self.root.to_string_lossy())
    }

    fn run(&self, call: &ToolCall) -> Result<(String, Value), String> {
        let args = &call.args;
        match self.kind {
            Kind::List => {
                let endpoint_id = string_arg(args, "endpointId");
                let scenario_id = string_arg(args, "scenarioId");
                let mut endpoints = self
                    .store
                    .list_api_endpoints(&self.root)
                    .map_err(|e| e.to_string())?;
                let mut scenarios = self
                    .store
                    .list_api_scenarios(&self.root)
                    .map_err(|e| e.to_string())?;
                let auth = self
                    .store
                    .list_auth_profiles(&self.root)
                    .map_err(|e| e.to_string())?;
                if !endpoint_id.is_empty() {
                    endpoints.retain(|item| item.id == endpoint_id);
                    if endpoints.is_empty() {
                        return Err(format!("unknown endpoint {endpoint_id:?}"));
                    }
                }
                if !scenario_id.is_empty() {
                    scenarios.retain(|item| item.id == scenario_id || item.name == scenario_id);
                    if scenarios.is_empty() {
                        return Err(format!("unknown scenario {scenario_id:?}"));
                    }
                }
                let masked: Vec<Value> = auth.iter().map(AuthProfile::masked).collect();
                Ok((
                    format!(
                        "{} endpoints, {} scenarios, {} auth profiles",
                        endpoints.len(),
                        scenarios.len(),
                        masked.len()
                    ),
                    json!({
                        "endpoints": endpoints,
                        "scenarios": scenarios,
                        "authProfiles": masked,
                        "limits": {
                            "maxVirtualUsers": crate::MAX_VIRTUAL_USERS,
                            "maxConcurrency": crate::MAX_CONCURRENCY,
                            "methods": ["GET","POST","PUT","PATCH","DELETE","HEAD","OPTIONS"],
                            "authKinds": ["none","bearer","basic","apiKey"]
                        }
                    }),
                ))
            }
            Kind::UpsertEndpoint => {
                let endpoint = endpoint_from_args(args)?;
                if !endpoint.id.trim().is_empty() {
                    let existing = self
                        .store
                        .list_api_endpoints(&self.root)
                        .map_err(|e| e.to_string())?;
                    if !existing.iter().any(|item| item.id == endpoint.id) {
                        return Err(format!(
                            "unknown endpoint id {:?}; omit id to create a new endpoint",
                            endpoint.id
                        ));
                    }
                }
                let saved = self
                    .store
                    .save_api_endpoint(&self.root, &endpoint)
                    .map_err(|e| e.to_string())?;
                Ok((
                    format!(
                        "saved endpoint {} {}",
                        saved.request.method, saved.request.path
                    ),
                    json!(saved),
                ))
            }
            Kind::DeleteEndpoint => {
                let id = string_arg(args, "endpointId");
                if id.is_empty() {
                    return Err("endpointId is required".to_owned());
                }
                let deleted = self
                    .store
                    .delete_api_endpoint(&self.root, id)
                    .map_err(|e| e.to_string())?;
                Ok((
                    format!("deleted endpoint {id}: {deleted}"),
                    json!({"ok": true, "deleted": deleted}),
                ))
            }
            Kind::UpsertScenario => {
                let scenario = scenario_from_args(args)?;
                let existing = self
                    .store
                    .list_api_scenarios(&self.root)
                    .map_err(|e| e.to_string())?;
                if !scenario.id.trim().is_empty() {
                    if !existing.iter().any(|item| item.id == scenario.id) {
                        return Err(format!(
                            "unknown scenario id {:?}; omit id to create a new scenario",
                            scenario.id
                        ));
                    }
                } else if let Some(found) = existing
                    .iter()
                    .find(|item| item.name.trim().eq_ignore_ascii_case(&scenario.name))
                {
                    return Err(format!(
                        "scenario name {:?} already exists (id {}); include that id in scenario.id to update it instead of creating a duplicate",
                        scenario.name,
                        found.id
                    ));
                }
                let saved = self
                    .store
                    .save_api_scenario(&self.root, &scenario)
                    .map_err(|e| e.to_string())?;
                Ok((
                    format!(
                        "saved scenario {} ({} steps)",
                        saved.name,
                        saved.steps.len()
                    ),
                    json!(saved),
                ))
            }
            Kind::DeleteScenario => {
                let id = string_arg(args, "scenarioId");
                if id.is_empty() {
                    return Err("scenarioId is required".to_owned());
                }
                let deleted = self
                    .store
                    .delete_api_scenario(&self.root, id)
                    .map_err(|e| e.to_string())?;
                Ok((
                    format!("deleted scenario {id}: {deleted}"),
                    json!({"ok": true, "deleted": deleted}),
                ))
            }
            Kind::UpsertAuth => {
                let saved = self
                    .store
                    .save_auth_profile(&self.root, &auth_from_args(args)?)
                    .map_err(|e| e.to_string())?;
                Ok((
                    format!("saved auth profile {} ({})", saved.name, saved.kind),
                    saved.masked(),
                ))
            }
            Kind::DeleteAuth => {
                let id = string_arg(args, "profileId");
                if id.is_empty() {
                    return Err("profileId is required".to_owned());
                }
                let deleted = self
                    .store
                    .delete_auth_profile(&self.root, id)
                    .map_err(|e| e.to_string())?;
                Ok((
                    format!("deleted auth profile {id}: {deleted}"),
                    json!({"ok": true, "deleted": deleted}),
                ))
            }
            Kind::Send => {
                let endpoints = self
                    .store
                    .list_api_endpoints(&self.root)
                    .map_err(|e| e.to_string())?;
                let spec = request_from_args(args, &endpoints)?;
                let base_url = string_arg(args, "baseUrl").to_owned();
                let vars = variables(args)?;
                let profiles = self.profiles()?;
                let outcome =
                    send_request(&spec, &base_url, &vars, &profiles, Duration::from_secs(15))?;
                Ok((
                    format!(
                        "{} {} -> {}",
                        outcome.method,
                        outcome.url,
                        outcome
                            .status
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| "error".to_owned())
                    ),
                    outcome.to_json(),
                ))
            }
            Kind::RunScenario => {
                let scenario_id = string_arg(args, "scenarioId");
                if scenario_id.is_empty() {
                    return Err("scenarioId is required".to_owned());
                }
                let scenarios = self
                    .store
                    .list_api_scenarios(&self.root)
                    .map_err(|e| e.to_string())?;
                let scenario = scenarios
                    .into_iter()
                    .find(|item| item.id == scenario_id || item.name == scenario_id)
                    .ok_or_else(|| format!("unknown scenario {scenario_id:?}"))?;
                let profiles = self.profiles()?;
                let vars = variables(args)?;
                let stop = args
                    .get("stopOnFailure")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let report = run_scenario(
                    &scenario,
                    string_arg(args, "baseUrl"),
                    &vars,
                    &profiles,
                    stop,
                );
                let summary = format!(
                    "{} {} {}/{} steps ({} assertions failed)",
                    scenario.name,
                    if report.ok { "PASS" } else { "FAIL" },
                    report.passed_steps,
                    report.total_steps,
                    report.assertions_failed
                );
                let data = serde_json::to_value(&report).map_err(|e| e.to_string())?;
                Ok((summary, data))
            }
            Kind::RunStep => {
                let scenario_id = string_arg(args, "scenarioId");
                if scenario_id.is_empty() {
                    return Err("scenarioId is required".to_owned());
                }
                let scenarios = self
                    .store
                    .list_api_scenarios(&self.root)
                    .map_err(|e| e.to_string())?;
                let scenario = scenarios
                    .into_iter()
                    .find(|item| item.id == scenario_id || item.name == scenario_id)
                    .ok_or_else(|| format!("unknown scenario {scenario_id:?}"))?;
                let step_id = string_arg(args, "stepId");
                let raw_step_index = args.get("stepIndex").filter(|value| !value.is_null());
                if !step_id.is_empty() && raw_step_index.is_some() {
                    return Err("pass either stepId or stepIndex, not both".to_owned());
                }
                let step_index = match raw_step_index {
                    Some(value) => Some(value.as_u64().ok_or_else(|| {
                        format!("stepIndex must be a non-negative integer (got {value})")
                    })? as usize),
                    None => None,
                };
                let index = if !step_id.is_empty() {
                    scenario
                        .steps
                        .iter()
                        .position(|step| step.id == step_id)
                        .ok_or_else(|| {
                            format!("unknown stepId {step_id:?} in scenario {:?}", scenario.name)
                        })?
                } else if let Some(index) = step_index {
                    if index >= scenario.steps.len() {
                        return Err(format!(
                            "stepIndex {index} out of range ({} steps)",
                            scenario.steps.len()
                        ));
                    }
                    index
                } else {
                    return Err("stepId or stepIndex is required".to_owned());
                };
                let step = scenario.steps[index].clone();
                let step_name = step.name.clone();
                let single = ApiScenario {
                    id: scenario.id.clone(),
                    name: format!("{} step {}", scenario.name, index + 1),
                    description: scenario.description.clone(),
                    steps: vec![step],
                    created_at: scenario.created_at.clone(),
                    updated_at: scenario.updated_at.clone(),
                };
                let profiles = self.profiles()?;
                let vars = variables(args)?;
                let report =
                    run_scenario(&single, string_arg(args, "baseUrl"), &vars, &profiles, true);
                let summary = format!(
                    "{} step {} ({}) {} ({} assertions failed)",
                    scenario.name,
                    index + 1,
                    step_name,
                    if report.ok { "PASS" } else { "FAIL" },
                    report.assertions_failed
                );
                Ok((
                    summary,
                    json!({
                        "scenarioId": scenario.id,
                        "stepIndex": index,
                        "stepId": single.steps[0].id,
                        "report": report,
                    }),
                ))
            }
            Kind::LoadTest => {
                let endpoints = self
                    .store
                    .list_api_endpoints(&self.root)
                    .map_err(|e| e.to_string())?;
                let request = request_from_args(args, &endpoints)?;
                let profiles = self.profiles()?;
                let load = LoadRequest {
                    base_url: string_arg(args, "baseUrl").to_owned(),
                    variables: variables(args)?,
                    request,
                    virtual_users: args
                        .get("virtualUsers")
                        .and_then(Value::as_u64)
                        .unwrap_or(1000),
                    concurrency: args
                        .get("concurrency")
                        .and_then(Value::as_u64)
                        .unwrap_or(16) as u32,
                    duration_ms: args.get("durationMs").and_then(Value::as_u64).unwrap_or(0),
                    ramp_ms: args.get("rampMs").and_then(Value::as_u64).unwrap_or(0),
                };
                let report = run_load(load, &profiles)?;
                let summary = format!(
                    "{} simulated users at {:.0} req/s: {} (p99 {:.0} ms, {} failed)",
                    report.simulated_users,
                    report.rps,
                    report.verdict,
                    report.p99_ms,
                    report.failed
                );
                let data = serde_json::to_value(&report).map_err(|e| e.to_string())?;
                Ok((summary, data))
            }
        }
    }
}

/// Attaches every workbench handler to an existing registry (catalog specs stay authoritative).
pub(crate) fn register(registry: &mut ToolRegistry, root: PathBuf, store: Arc<Store>) {
    for kind in [
        Kind::List,
        Kind::UpsertEndpoint,
        Kind::DeleteEndpoint,
        Kind::UpsertScenario,
        Kind::DeleteScenario,
        Kind::UpsertAuth,
        Kind::DeleteAuth,
        Kind::Send,
        Kind::RunScenario,
        Kind::RunStep,
        Kind::LoadTest,
    ] {
        registry.register(Box::new(WorkbenchTool {
            root: root.clone(),
            store: Arc::clone(&store),
            kind,
        }));
    }
}
