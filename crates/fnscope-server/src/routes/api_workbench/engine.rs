//! Request execution for the API workbench: variable substitution, auth injection,
//! bounded HTTP sends, captures and deterministic assertions.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use fnscope_store::{ApiAssertion, ApiRequestSpec, AuthProfile, ScenarioCapture};
use serde_json::{json, Value};

/// Response bodies are truncated at this byte cap so a huge payload never freezes the UI.
pub(crate) const BODY_LIMIT: usize = 256 * 1024;

/// Result of one HTTP exchange; `ok` means a response arrived, not that the status was 2xx.
#[derive(Clone, Debug)]
pub(crate) struct HttpOutcome {
    pub(crate) ok: bool,
    pub(crate) method: String,
    pub(crate) url: String,
    pub(crate) status: Option<u16>,
    pub(crate) status_text: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
    pub(crate) body_json: Option<Value>,
    pub(crate) duration_ms: f64,
    pub(crate) size_bytes: usize,
    pub(crate) error: Option<String>,
}

/// A request ready for the wire after variables and auth have been applied.
#[derive(Clone, Debug)]
pub(crate) struct PreparedRequest {
    pub(crate) method: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl HttpOutcome {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "ok": self.ok,
            "method": self.method,
            "url": self.url,
            "status": self.status,
            "statusText": self.status_text,
            "headers": self.headers.iter()
                .map(|(k, v)| json!({ "key": k, "value": v }))
                .collect::<Vec<_>>(),
            "body": self.body,
            "bodyJson": self.body_json,
            "durationMs": self.duration_ms,
            "sizeBytes": self.size_bytes,
            "error": self.error,
        })
    }
}

/// Replaces `{{name}}` tokens; any missing variable is reported instead of sent literally.
pub(crate) fn substitute(
    template: &str,
    variables: &HashMap<String, String>,
) -> Result<String, String> {
    let mut output = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            output.push_str(&rest[start..]);
            return Ok(output);
        };
        let name = after[..end].trim();
        let Some(value) = variables.get(name) else {
            return Err(format!("unresolved variable {{{{{name}}}}}"));
        };
        output.push_str(value);
        rest = &after[end + 2..];
    }
    output.push_str(rest);
    Ok(output)
}

/// Builds the final URL from an absolute path or `baseUrl` plus a relative path.
pub(crate) fn resolve_url(
    path: &str,
    variables: &HashMap<String, String>,
) -> Result<String, String> {
    let raw = path.trim();
    if raw.is_empty() {
        return Err("request path is required".to_owned());
    }
    let expanded = substitute(raw, variables)?;
    if expanded.starts_with("http://") || expanded.starts_with("https://") {
        return Ok(expanded);
    }
    let Some(base) = variables.get("baseUrl") else {
        return Err("baseUrl is required for relative paths".to_owned());
    };
    let base = base.trim().trim_end_matches('/');
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err("baseUrl must start with http:// or https://".to_owned());
    }
    let path = expanded.trim_start_matches('/');
    Ok(format!("{base}/{path}"))
}

/// Applies the selected auth profile to resolved headers and URL.
fn apply_auth(
    profile: &AuthProfile,
    url: &mut String,
    headers: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let kind = profile.kind.to_ascii_lowercase();
    if kind.is_empty() || kind == "none" {
        return Ok(());
    }
    let secret = profile
        .secret
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("auth profile {:?} has no secret", profile.name))?;
    match kind.as_str() {
        "bearer" => headers.push(("Authorization".to_owned(), format!("Bearer {secret}"))),
        "basic" => {
            let encoded = base64::engine::general_purpose::STANDARD.encode(secret.as_bytes());
            headers.push(("Authorization".to_owned(), format!("Basic {encoded}")));
        }
        "apikey" | "api_key" => {
            if let Some(param) = profile
                .query_param
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                let encoded = percent_encode(secret);
                let separator = if url.contains('?') { '&' } else { '?' };
                url.push(separator);
                url.push_str(param);
                url.push('=');
                url.push_str(&encoded);
            } else {
                let header = profile
                    .header
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("X-API-Key");
                headers.push((header.to_owned(), secret.to_owned()));
            }
        }
        other => return Err(format!("unsupported auth kind {other:?}")),
    }
    Ok(())
}

fn percent_encode(value: &str) -> String {
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(byte as char);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

/// Resolves variables, headers and auth into a wire-ready request.
pub(crate) fn prepare_request(
    spec: &ApiRequestSpec,
    base_url: &str,
    variables: &HashMap<String, String>,
    profiles: &HashMap<String, AuthProfile>,
) -> Result<PreparedRequest, String> {
    let mut vars = variables.clone();
    if !base_url.trim().is_empty() && !vars.contains_key("baseUrl") {
        vars.insert("baseUrl".to_owned(), base_url.trim().to_owned());
    }
    let method = spec.method.trim().to_ascii_uppercase();
    let method = if method.is_empty() {
        "GET".to_owned()
    } else {
        method
    };
    if !matches!(
        method.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
    ) {
        return Err(format!("unsupported HTTP method {method:?}"));
    }
    let mut url = resolve_url(&spec.path, &vars)?;
    let mut headers = Vec::new();
    for header in &spec.headers {
        if !header.enabled || header.key.trim().is_empty() {
            continue;
        }
        headers.push((
            header.key.trim().to_owned(),
            substitute(&header.value, &vars)?,
        ));
    }
    if let Some(profile_id) = spec
        .auth_profile_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        let profile = profiles
            .get(profile_id)
            .ok_or_else(|| format!("unknown auth profile {profile_id:?}"))?;
        apply_auth(profile, &mut url, &mut headers)?;
    }
    let body = if spec.body.trim().is_empty() {
        String::new()
    } else {
        substitute(&spec.body, &vars)?
    };
    if !body.is_empty()
        && !headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case("content-type"))
    {
        headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
    }
    Ok(PreparedRequest {
        method,
        url,
        headers,
        body,
    })
}

pub(crate) fn new_agent(timeout: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(timeout))
        .timeout_per_read(Some(timeout))
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

/// Sends one prepared request and normalizes every outcome into an `HttpOutcome`.
pub(crate) fn execute_prepared(
    prepared: &PreparedRequest,
    timeout: Duration,
    client: &ureq::Agent,
) -> HttpOutcome {
    let started = Instant::now();
    let result = match prepared.method.as_str() {
        "POST" | "PUT" | "PATCH" => {
            let body = prepared.body.as_bytes();
            match prepared.method.as_str() {
                "POST" => {
                    let mut b = client.post(&prepared.url);
                    for (k, v) in &prepared.headers {
                        b = b.header(k, v);
                    }
                    b.header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")))
                        .send(body)
                }
                "PUT" => {
                    let mut b = client.put(&prepared.url);
                    for (k, v) in &prepared.headers {
                        b = b.header(k, v);
                    }
                    b.header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")))
                        .send(body)
                }
                _ => {
                    let mut b = client.patch(&prepared.url);
                    for (k, v) in &prepared.headers {
                        b = b.header(k, v);
                    }
                    b.header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")))
                        .send(body)
                }
            }
        }
        _ => {
            let mut b = match prepared.method.as_str() {
                "GET" => client.get(&prepared.url),
                "DELETE" => client.delete(&prepared.url),
                "HEAD" => client.head(&prepared.url),
                _ => client.options(&prepared.url),
            };
            for (k, v) in &prepared.headers {
                b = b.header(k, v);
            }
            b.header("User-Agent", concat!("fnscope/", env!("CARGO_PKG_VERSION")))
                .call()
        }
    };
    match result {
        Ok(response) => finish_outcome(prepared, started, response),
        Err(error) => transport_outcome(prepared, started, error),
    }
}

fn finish_outcome(
    prepared: &PreparedRequest,
    started: Instant,
    response: ureq::http::Response<ureq::Body>,
) -> HttpOutcome {
    let status = response.status().as_u16();
    let status_text = response
        .status()
        .canonical_reason()
        .unwrap_or("")
        .to_owned();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|text| (name.as_str().to_owned(), text.to_owned()))
        })
        .collect::<Vec<_>>();
    let mut body = response.into_body();
    let text = body
        .with_config()
        .limit(BODY_LIMIT as u64)
        .read_to_string()
        .unwrap_or_default();
    let size_bytes = text.len();
    let body_json = if text.trim().is_empty() {
        None
    } else {
        serde_json::from_str::<Value>(&text).ok()
    };
    HttpOutcome {
        ok: true,
        method: prepared.method.clone(),
        url: prepared.url.clone(),
        status: Some(status),
        status_text,
        headers,
        body: text,
        body_json,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        size_bytes,
        error: None,
    }
}

fn transport_outcome(
    prepared: &PreparedRequest,
    started: Instant,
    error: ureq::Error,
) -> HttpOutcome {
    HttpOutcome {
        ok: false,
        method: prepared.method.clone(),
        url: prepared.url.clone(),
        status: None,
        status_text: String::new(),
        headers: Vec::new(),
        body: String::new(),
        body_json: None,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        size_bytes: 0,
        error: Some(error.to_string()),
    }
}

/// Sends a request spec with fresh variables and auth profiles; runs on a blocking thread.
pub(crate) fn send_request(
    spec: &ApiRequestSpec,
    base_url: &str,
    variables: &HashMap<String, String>,
    profiles: &HashMap<String, AuthProfile>,
    timeout: Duration,
) -> Result<HttpOutcome, String> {
    let prepared = prepare_request(spec, base_url, variables, profiles)?;
    let client = new_agent(timeout);
    Ok(execute_prepared(&prepared, timeout, &client))
}
