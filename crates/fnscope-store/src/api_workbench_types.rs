//! Public data shapes for the API workbench: endpoints, scenarios, assertions and auth.
//!
//! Kept separate from persistence so server routes, tests and the store share
//! one serde contract (`camelCase`) without depending on SQLite details.

use serde::{Deserialize, Serialize};
use serde_json::Value;

fn default_true() -> bool {
    true
}

fn default_method() -> String {
    "GET".to_owned()
}

fn default_op() -> String {
    "eq".to_owned()
}

/// One request header row editable in the workbench.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApiHeader {
    pub key: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Method, path, headers, body and auth binding shared by endpoints and steps.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ApiRequestSpec {
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub headers: Vec<ApiHeader>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub auth_profile_id: Option<String>,
}

impl ApiRequestSpec {
    /// Normalizes method casing and strips whitespace around the path.
    pub fn normalized(mut self) -> Self {
        let method = self.method.trim().to_ascii_uppercase();
        self.method = if method.is_empty() {
            "GET".to_owned()
        } else {
            method
        };
        self.path = self.path.trim().to_owned();
        self
    }
}

/// A saved request that appears in the Endpoints tab.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApiEndpoint {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub request: ApiRequestSpec,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

/// One assertion against a response status, body path or header.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApiAssertion {
    #[serde(default)]
    pub id: String,
    /// `status`, `body` or `header`.
    #[serde(default)]
    pub kind: String,
    /// Dot path for body assertions or header name for header assertions.
    #[serde(default)]
    pub path: String,
    /// `eq`, `ne`, `contains`, `exists`, `gt`, `lt` or `lte`.
    #[serde(default = "default_op")]
    pub op: String,
    #[serde(default)]
    pub expected: Value,
    #[serde(default)]
    pub label: String,
}

/// Captures a value from a response into the scenario variable map.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioCapture {
    pub name: String,
    /// `body.<dot.path>`, `header.<name>` or `status`.
    pub from: String,
}

/// One ordered request inside a scenario workflow.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioStep {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(flatten)]
    pub request: ApiRequestSpec,
    #[serde(default)]
    pub captures: Vec<ScenarioCapture>,
    #[serde(default)]
    pub assertions: Vec<ApiAssertion>,
}

/// A saved, re-runnable request workflow.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ApiScenario {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub steps: Vec<ScenarioStep>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

/// Stored auth profile. `secret` never serializes to clients.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AuthProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// `bearer`, `basic` or `apiKey`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub query_param: Option<String>,
    #[serde(default, skip_serializing)]
    pub secret: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

impl AuthProfile {
    /// Client-safe view: reports whether a secret exists without returning it.
    pub fn masked(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "name": self.name,
            "kind": self.kind,
            "header": self.header,
            "queryParam": self.query_param,
            "secretSet": self.secret.as_deref().is_some_and(|value| !value.is_empty()),
            "createdAt": self.created_at,
            "updatedAt": self.updated_at,
        })
    }
}
