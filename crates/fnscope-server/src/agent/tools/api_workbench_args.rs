//! Argument parsing and validation for the API workbench assistant tools.
//!
//! Kept apart from handlers so the tool module stays under the modularity cap and
//! malformed captures/assertions fail with actionable messages before persistence.

use std::collections::HashMap;

use fnscope_store::{ApiEndpoint, ApiRequestSpec, ApiScenario, AuthProfile};
use serde_json::Value;

/// Trimmed string argument or empty string.
pub(crate) fn string_arg<'a>(args: &'a Value, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).unwrap_or("").trim()
}

/// Variables object (string map) or empty map.
pub(crate) fn variables(args: &Value) -> Result<HashMap<String, String>, String> {
    match args.get("variables") {
        None | Some(Value::Null) => Ok(HashMap::new()),
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|error| format!("invalid variables: {error}")),
    }
}

/// Parses and normalizes one endpoint payload; path is required.
pub(crate) fn endpoint_from_args(args: &Value) -> Result<ApiEndpoint, String> {
    let raw = args
        .get("endpoint")
        .cloned()
        .ok_or("endpoint object is required")?;
    let mut endpoint: ApiEndpoint =
        serde_json::from_value(raw).map_err(|error| format!("invalid endpoint: {error}"))?;
    endpoint.request = endpoint.request.clone().normalized();
    if endpoint.request.path.trim().is_empty() {
        return Err("endpoint path is required".to_owned());
    }
    if endpoint.name.trim().is_empty() {
        endpoint.name = format!("{} {}", endpoint.request.method, endpoint.request.path);
    }
    Ok(endpoint)
}

/// Parses one scenario payload and validates step captures/assertions.
pub(crate) fn scenario_from_args(args: &Value) -> Result<ApiScenario, String> {
    let raw = args
        .get("scenario")
        .cloned()
        .ok_or("scenario object is required")?;
    let scenario: ApiScenario =
        serde_json::from_value(raw).map_err(|error| format!("invalid scenario: {error}"))?;
    validate_scenario(scenario)
}

/// Shared normalization/validation for scenarios saved via tools or HTTP routes:
/// trims names/captures, requires status assertions to be integer HTTP codes, and
/// validates capture `from` paths so stored variables stay referenceable.
pub(crate) fn validate_scenario(mut scenario: ApiScenario) -> Result<ApiScenario, String> {
    scenario.name = scenario.name.trim().to_owned();
    if scenario.name.is_empty() {
        scenario.name = "Untitled scenario".to_owned();
    }
    for (index, step) in scenario.steps.iter_mut().enumerate() {
        step.request = step.request.clone().normalized();
        if step.request.path.trim().is_empty() {
            return Err("every scenario step needs a path".to_owned());
        }
        if step.name.trim().is_empty() {
            step.name = format!("{} {}", step.request.method, step.request.path);
        } else {
            step.name = step.name.trim().to_owned();
        }
        for capture in &mut step.captures {
            let name = capture.name.trim().to_owned();
            if name.is_empty() {
                return Err(format!("step {} capture name is required", index + 1));
            }
            let from = capture.from.trim().to_owned();
            let body_path = from
                .strip_prefix("body.")
                .is_some_and(|path| !path.trim().is_empty());
            let header_name = from
                .strip_prefix("header.")
                .is_some_and(|name| !name.trim().is_empty());
            if from != "status" && !body_path && !header_name {
                return Err(format!(
                    "step {} capture {name:?} from must be status, body.<dot.path> (e.g. body.id), or header.<Name> (got {from:?})",
                    index + 1
                ));
            }
            capture.name = name;
            capture.from = from;
        }
        for assertion in &step.assertions {
            if assertion.kind.trim() == "status" {
                let valid = matches!(assertion.expected.as_u64(), Some(100..=599));
                if !valid {
                    return Err(format!(
                        "step {} status assertion expected must be an integer HTTP status between 100 and 599 (got {})",
                        index + 1,
                        assertion.expected
                    ));
                }
            }
        }
    }
    Ok(scenario)
}

/// Parses one auth profile payload (secret stays write-only).
pub(crate) fn auth_from_args(args: &Value) -> Result<AuthProfile, String> {
    let raw = args
        .get("profile")
        .cloned()
        .ok_or("profile object is required")?;
    serde_json::from_value(raw).map_err(|error| format!("invalid auth profile: {error}"))
}

/// Resolves an inline request or a saved endpoint id into a request spec.
pub(crate) fn request_from_args(
    args: &Value,
    endpoints: &[ApiEndpoint],
) -> Result<ApiRequestSpec, String> {
    if let Some(request) = args.get("request").filter(|value| !value.is_null()) {
        return serde_json::from_value(request.clone())
            .map_err(|error| format!("invalid request: {error}"));
    }
    if let Some(id) = args
        .get("endpointId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return endpoints
            .iter()
            .find(|endpoint| endpoint.id == id)
            .map(|endpoint| endpoint.request.clone())
            .ok_or_else(|| format!("unknown endpoint {id:?}"));
    }
    serde_json::from_value(args.clone()).map_err(|error| format!("invalid request: {error}"))
}
