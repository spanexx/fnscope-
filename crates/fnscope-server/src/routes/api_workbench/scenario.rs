//! Ordered scenario execution: variables flow between steps, assertions gate
//! progress, and a failed step skips the remainder instead of hiding the rest.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use fnscope_store::{ApiScenario, AuthProfile};
use serde::Serialize;
use serde_json::Value;

use super::assertions::{capture_value, eval_assertion, AssertionOutcome};
use super::engine::{execute_prepared, prepare_request, HttpOutcome};

/// Per-step result rendered in the scenario report and step cards.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StepReport {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) method: String,
    pub(crate) path: String,
    /// `done`, `failed` or `skipped`.
    pub(crate) state: String,
    pub(crate) status: Option<u16>,
    pub(crate) duration_ms: f64,
    pub(crate) response: Option<Value>,
    pub(crate) captures: BTreeMap<String, String>,
    pub(crate) missing_captures: Vec<String>,
    pub(crate) assertions: Vec<Value>,
    pub(crate) error: Option<String>,
}

/// Whole-scenario report returned by `POST .../scenarios/{id}/run`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScenarioReport {
    pub(crate) scenario_id: String,
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) duration_ms: f64,
    pub(crate) total_steps: usize,
    pub(crate) passed_steps: usize,
    pub(crate) failed_steps: usize,
    pub(crate) skipped_steps: usize,
    pub(crate) assertions_passed: usize,
    pub(crate) assertions_failed: usize,
    pub(crate) variables: BTreeMap<String, String>,
    pub(crate) steps: Vec<StepReport>,
}

/// Runs a saved scenario sequentially against `base_url`.
pub(crate) fn run_scenario(
    scenario: &ApiScenario,
    base_url: &str,
    initial: &HashMap<String, String>,
    profiles: &HashMap<String, AuthProfile>,
    stop_on_failure: bool,
) -> ScenarioReport {
    let started = std::time::Instant::now();
    let mut variables: BTreeMap<String, String> = initial
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if !base_url.trim().is_empty() && !variables.contains_key("baseUrl") {
        variables.insert("baseUrl".to_owned(), base_url.trim().to_owned());
    }
    let client = super::engine::new_agent(Duration::from_secs(15));
    let mut steps = Vec::new();
    let mut halted = false;
    let mut assertions_passed = 0usize;
    let mut assertions_failed = 0usize;

    for step in &scenario.steps {
        let method = if step.request.method.trim().is_empty() {
            "GET".to_owned()
        } else {
            step.request.method.trim().to_ascii_uppercase()
        };
        let path = step.request.path.clone();
        if halted {
            steps.push(StepReport {
                id: step.id.clone(),
                name: step.name.clone(),
                method,
                path,
                state: "skipped".to_owned(),
                status: None,
                duration_ms: 0.0,
                response: None,
                captures: BTreeMap::new(),
                missing_captures: Vec::new(),
                assertions: Vec::new(),
                error: None,
            });
            continue;
        }
        let map: HashMap<String, String> = variables
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let prepared = match prepare_request(&step.request, base_url, &map, profiles) {
            Ok(prepared) => prepared,
            Err(error) => {
                halted = stop_on_failure;
                steps.push(StepReport {
                    id: step.id.clone(),
                    name: step.name.clone(),
                    method,
                    path,
                    state: "failed".to_owned(),
                    status: None,
                    duration_ms: 0.0,
                    response: None,
                    captures: BTreeMap::new(),
                    missing_captures: Vec::new(),
                    assertions: Vec::new(),
                    error: Some(error),
                });
                continue;
            }
        };
        let outcome = execute_prepared(&prepared, Duration::from_secs(15), &client);
        let mut captures = BTreeMap::new();
        if outcome.ok {
            for capture in &step.captures {
                match capture_value(capture, &outcome) {
                    Some(value) => {
                        variables.insert(capture.name.clone(), value.clone());
                        captures.insert(capture.name.clone(), value);
                    }
                    None => {}
                }
            }
        }
        let missing_captures: Vec<String> = step
            .captures
            .iter()
            .filter(|capture| !captures.contains_key(&capture.name))
            .map(|capture| capture.name.clone())
            .collect();
        let assertion_results: Vec<AssertionOutcome> = step
            .assertions
            .iter()
            .map(|assertion| eval_assertion(assertion, &outcome))
            .collect();
        assertions_passed += assertion_results.iter().filter(|item| item.ok).count();
        assertions_failed += assertion_results.iter().filter(|item| !item.ok).count();
        let status_ok = outcome.status.map(|code| code < 400).unwrap_or(false);
        let assertions_ok = assertion_results.iter().all(|item| item.ok);
        let ok = outcome.ok && assertions_ok && (status_ok || !step.assertions.is_empty());
        let error = if !outcome.ok {
            outcome.error.clone()
        } else if !assertions_ok {
            Some(
                assertion_results
                    .iter()
                    .find(|item| !item.ok)
                    .map(|item| item.message.clone())
                    .unwrap_or_else(|| "assertion failed".to_owned()),
            )
        } else if !ok {
            Some(format!(
                "unexpected status {}",
                outcome.status.unwrap_or_default()
            ))
        } else {
            None
        };
        if !ok {
            halted = stop_on_failure;
        }
        steps.push(StepReport {
            id: step.id.clone(),
            name: step.name.clone(),
            method,
            path,
            state: if ok { "done" } else { "failed" }.to_owned(),
            status: outcome.status,
            duration_ms: outcome.duration_ms,
            response: Some(outcome_json(&outcome)),
            captures,
            missing_captures,
            assertions: assertion_results
                .iter()
                .map(AssertionOutcome::to_json)
                .collect(),
            error,
        });
    }

    let passed_steps = steps.iter().filter(|step| step.state == "done").count();
    let failed_steps = steps.iter().filter(|step| step.state == "failed").count();
    let skipped_steps = steps.iter().filter(|step| step.state == "skipped").count();
    ScenarioReport {
        scenario_id: scenario.id.clone(),
        name: scenario.name.clone(),
        ok: failed_steps == 0,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        total_steps: steps.len(),
        passed_steps,
        failed_steps,
        skipped_steps,
        assertions_passed,
        assertions_failed,
        variables,
        steps,
    }
}

fn outcome_json(outcome: &HttpOutcome) -> Value {
    outcome.to_json()
}
