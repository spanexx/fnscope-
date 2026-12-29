//! Deterministic assertions and response captures for the API workbench.

use fnscope_store::{ApiAssertion, ScenarioCapture};
use serde_json::{json, Value};

use super::engine::HttpOutcome;

/// Resolves a dot path such as `reservation.id` or `items.0.name` into JSON.
pub(crate) fn json_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let path = path
        .trim()
        .trim_start_matches("$.")
        .trim_start_matches('$')
        .trim();
    if path.is_empty() {
        return Some(value);
    }
    let mut current = value;
    for segment in path.split('.') {
        if segment.is_empty() {
            continue;
        }
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

fn find_header<'a>(outcome: &'a HttpOutcome, name: &str) -> Option<&'a str> {
    outcome
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name.trim()))
        .map(|(_, value)| value.as_str())
}

fn values_equal(actual: &Value, expected: &Value) -> bool {
    if actual == expected {
        return true;
    }
    match (actual, expected) {
        (Value::Number(number), Value::String(text))
        | (Value::String(text), Value::Number(number)) => number.to_string() == text.trim(),
        (Value::String(text), Value::Bool(flag)) => text == &flag.to_string(),
        (Value::Bool(flag), Value::String(text)) => &flag.to_string() == text,
        _ => false,
    }
}

fn compare_numbers(actual: &Value, expected: &Value) -> Option<(f64, f64)> {
    let left = actual
        .as_f64()
        .or_else(|| actual.as_str().and_then(|text| text.parse().ok()))?;
    let right = expected
        .as_f64()
        .or_else(|| expected.as_str().and_then(|text| text.parse().ok()))?;
    Some((left, right))
}

/// Outcome of one assertion evaluated against an HTTP response.
#[derive(Clone, Debug)]
pub(crate) struct AssertionOutcome {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) ok: bool,
    pub(crate) expected: Value,
    pub(crate) actual: Value,
    pub(crate) message: String,
}

impl AssertionOutcome {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "ok": self.ok,
            "expected": self.expected,
            "actual": self.actual,
            "message": self.message,
        })
    }
}

/// Evaluates one deterministic assertion against the response.
pub(crate) fn eval_assertion(assertion: &ApiAssertion, outcome: &HttpOutcome) -> AssertionOutcome {
    let kind = assertion.kind.trim().to_ascii_lowercase();
    let op = assertion.op.trim().to_ascii_lowercase();
    let actual = match kind.as_str() {
        "status" => outcome
            .status
            .map(|code| json!(code))
            .unwrap_or(Value::Null),
        "header" => find_header(outcome, &assertion.path)
            .map(|value| json!(value))
            .unwrap_or(Value::Null),
        _ => outcome
            .body_json
            .as_ref()
            .and_then(|body| json_path(body, &assertion.path))
            .cloned()
            .unwrap_or(Value::Null),
    };
    let ok = match op.as_str() {
        "exists" => !actual.is_null(),
        "ne" | "not_equals" => !actual.is_null() && !values_equal(&actual, &assertion.expected),
        "contains" => match (&actual, &assertion.expected) {
            (Value::String(text), Value::String(needle)) => text.contains(needle),
            (Value::Array(items), expected) => {
                items.iter().any(|item| values_equal(item, expected))
            }
            _ => actual.to_string().contains(&assertion.expected.to_string()),
        },
        "gt" | "lt" | "lte" | "gte" => match compare_numbers(&actual, &assertion.expected) {
            Some((left, right)) => match op.as_str() {
                "gt" => left > right,
                "lt" => left < right,
                "lte" => left <= right,
                _ => left >= right,
            },
            None => false,
        },
        _ => values_equal(&actual, &assertion.expected),
    };
    let label = if assertion.label.trim().is_empty() {
        let suffix = if assertion.path.trim().is_empty() {
            String::new()
        } else {
            format!(".{}", assertion.path.trim())
        };
        format!("{kind}{suffix} {op} {}", assertion.expected)
    } else {
        assertion.label.clone()
    };
    let message = if ok {
        String::new()
    } else if actual.is_null() {
        format!("{label} failed: no value at path")
    } else {
        format!("{label} failed: got {actual}")
    };
    AssertionOutcome {
        id: assertion.id.clone(),
        label,
        ok,
        expected: assertion.expected.clone(),
        actual,
        message,
    }
}

/// Extracts one capture value as a string variable.
pub(crate) fn capture_value(capture: &ScenarioCapture, outcome: &HttpOutcome) -> Option<String> {
    let from = capture.from.trim();
    let value = if from == "status" {
        outcome.status.map(|code| Value::String(code.to_string()))
    } else if let Some(header) = from.strip_prefix("header.") {
        find_header(outcome, header).map(|text| Value::String(text.to_owned()))
    } else {
        let path = from.strip_prefix("body.").unwrap_or(from);
        outcome
            .body_json
            .as_ref()
            .and_then(|body| json_path(body, path))
            .cloned()
    }?;
    Some(match value {
        Value::String(text) => text,
        other => other.to_string(),
    })
}
