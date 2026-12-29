//! Bounded concurrent load simulation: one request per simulated user, a capped
//! worker pool for in-flight concurrency, latency percentiles and a plain verdict
//! describing what the target server did under that pressure.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use fnscope_store::{ApiRequestSpec, AuthProfile};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::engine::{execute_prepared, new_agent, prepare_request};

pub(crate) const MAX_VIRTUAL_USERS: u64 = 5_000_000;
pub(crate) const MAX_CONCURRENCY: u32 = 256;
pub(crate) const MAX_DURATION_MS: u64 = 300_000;

/// Request body of `POST /api/scopes/{id}/api/load`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoadRequest {
    #[serde(default)]
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) variables: HashMap<String, String>,
    pub(crate) request: ApiRequestSpec,
    #[serde(default = "default_users")]
    pub(crate) virtual_users: u64,
    #[serde(default = "default_concurrency")]
    pub(crate) concurrency: u32,
    #[serde(default)]
    pub(crate) duration_ms: u64,
    #[serde(default)]
    pub(crate) ramp_ms: u64,
}

fn default_users() -> u64 {
    1000
}

fn default_concurrency() -> u32 {
    16
}

/// One observed request outcome, kept small so millions fit comfortably in memory.
#[derive(Clone, Copy)]
struct Sample {
    t_ms: f64,
    latency_ms: f64,
    status: Option<u16>,
    failure: bool,
}

/// Time bucket for the response chart.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoadBucket {
    pub(crate) t_ms: u64,
    pub(crate) requests: u64,
    pub(crate) failures: u64,
    pub(crate) avg_ms: f64,
}

/// Machine-readable load report shown by the Load tab.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoadReport {
    pub(crate) ok: bool,
    pub(crate) requested_users: u64,
    pub(crate) simulated_users: u64,
    pub(crate) concurrency: u32,
    pub(crate) duration_ms: f64,
    pub(crate) rps: f64,
    pub(crate) succeeded: u64,
    pub(crate) failed: u64,
    pub(crate) transport_errors: u64,
    pub(crate) status_counts: BTreeMap<String, u64>,
    pub(crate) p50_ms: f64,
    pub(crate) p95_ms: f64,
    pub(crate) p99_ms: f64,
    pub(crate) max_ms: f64,
    pub(crate) verdict: String,
    pub(crate) summary: String,
    pub(crate) advice: String,
    pub(crate) buckets: Vec<LoadBucket>,
    pub(crate) error: Option<String>,
}

#[derive(Clone)]
struct WorkerContext {
    spec: ApiRequestSpec,
    base_url: String,
    variables: HashMap<String, String>,
    profiles: HashMap<String, AuthProfile>,
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() as f64 - 1.0) * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// Runs the requested number of simulated users through a bounded worker pool.
pub(crate) fn run_load(
    request: LoadRequest,
    profiles: &HashMap<String, AuthProfile>,
) -> Result<LoadReport, String> {
    if request.virtual_users == 0 {
        return Err("virtualUsers must be at least 1".to_owned());
    }
    if request.virtual_users > MAX_VIRTUAL_USERS {
        return Err(format!(
            "virtualUsers is capped at {MAX_VIRTUAL_USERS} per run"
        ));
    }
    if request.concurrency == 0 || request.concurrency > MAX_CONCURRENCY {
        return Err(format!(
            "concurrency must be between 1 and {MAX_CONCURRENCY}"
        ));
    }
    if request.duration_ms > MAX_DURATION_MS {
        return Err(format!("durationMs is capped at {MAX_DURATION_MS}"));
    }
    if request.ramp_ms > 60_000 {
        return Err("rampMs is capped at 60000".to_owned());
    }
    let spec = request.request.clone().normalized();
    // Fail early for a bad spec instead of burning every simulated user on it.
    let mut probe_vars = request.variables.clone();
    if !request.base_url.trim().is_empty() && !probe_vars.contains_key("baseUrl") {
        probe_vars.insert("baseUrl".to_owned(), request.base_url.trim().to_owned());
    }
    probe_vars.insert("vuId".to_owned(), "1".to_owned());
    prepare_request(&spec, &request.base_url, &probe_vars, profiles)?;

    let context = WorkerContext {
        spec,
        base_url: request.base_url.clone(),
        variables: request.variables.clone(),
        profiles: profiles.clone(),
    };
    let started = Instant::now();
    let next_index = AtomicU64::new(0);
    let (sender, receiver) = mpsc::channel::<Sample>();
    let users = request.virtual_users;
    let concurrency = request.concurrency;
    let duration = Duration::from_millis(request.duration_ms);
    let ramp_ms = request.ramp_ms;

    let mut samples: Vec<Sample> = Vec::with_capacity(users.min(200_000) as usize);
    std::thread::scope(|scope| {
        for worker_index in 0..concurrency {
            let sender = sender.clone();
            let context = context.clone();
            let next_index = &next_index;
            let started = started;
            scope.spawn(move || {
                if ramp_ms > 0 {
                    let delay = ramp_ms as f64 * worker_index as f64 / concurrency as f64;
                    std::thread::sleep(Duration::from_secs_f64(delay / 1000.0));
                }
                let client = new_agent(Duration::from_secs(10));
                let timeout = Duration::from_secs(10);
                loop {
                    let index = next_index.fetch_add(1, Ordering::Relaxed);
                    if index >= users {
                        break;
                    }
                    if !duration.is_zero() && started.elapsed() >= duration {
                        break;
                    }
                    let mut variables = context.variables.clone();
                    if !context.base_url.trim().is_empty() && !variables.contains_key("baseUrl") {
                        variables.insert("baseUrl".to_owned(), context.base_url.trim().to_owned());
                    }
                    let vu = (index + 1).to_string();
                    variables.insert("vuId".to_owned(), vu.clone());
                    variables.insert("iteration".to_owned(), index.to_string());
                    let t_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let sample = match prepare_request(
                        &context.spec,
                        &context.base_url,
                        &variables,
                        &context.profiles,
                    ) {
                        Ok(prepared) => {
                            let outcome = execute_prepared(&prepared, timeout, &client);
                            let failure = !outcome.ok
                                || outcome.status.map(|code| code >= 400).unwrap_or(true);
                            Sample {
                                t_ms,
                                latency_ms: outcome.duration_ms,
                                status: outcome.status,
                                failure,
                            }
                        }
                        Err(_) => Sample {
                            t_ms,
                            latency_ms: 0.0,
                            status: None,
                            failure: true,
                        },
                    };
                    if sender.send(sample).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for sample in receiver {
            samples.push(sample);
        }
    });

    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut latencies: Vec<f64> = samples.iter().map(|sample| sample.latency_ms).collect();
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut status_counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut transport_errors = 0u64;
    let mut failed = 0u64;
    for sample in &samples {
        if let Some(code) = sample.status {
            *status_counts.entry(code.to_string()).or_default() += 1;
        } else {
            transport_errors += 1;
        }
        if sample.failure {
            failed += 1;
        }
    }
    let simulated_users = samples.len() as u64;
    let succeeded = simulated_users.saturating_sub(failed);
    let seconds = (total_ms / 1000.0).max(0.001);
    let rps = simulated_users as f64 / seconds;
    let p50 = percentile(&latencies, 0.50);
    let p95 = percentile(&latencies, 0.95);
    let p99 = percentile(&latencies, 0.99);
    let max = latencies.last().copied().unwrap_or(0.0);
    let buckets = build_buckets(&samples, total_ms);
    let failure_rate = if simulated_users == 0 {
        0.0
    } else {
        failed as f64 / simulated_users as f64
    };
    let (verdict, summary, advice) = judge(
        simulated_users,
        failed,
        transport_errors,
        failure_rate,
        rps,
        p50,
        p95,
        p99,
        concurrency,
        users,
    );
    Ok(LoadReport {
        ok: failed == 0 && simulated_users > 0,
        requested_users: users,
        simulated_users,
        concurrency,
        duration_ms: total_ms,
        rps,
        succeeded,
        failed,
        transport_errors,
        status_counts,
        p50_ms: p50,
        p95_ms: p95,
        p99_ms: p99,
        max_ms: max,
        verdict: verdict.to_owned(),
        summary,
        advice,
        buckets,
        error: if failed > 0 {
            Some(format!(
                "{failed} of {simulated_users} simulated users failed"
            ))
        } else {
            None
        },
    })
}

fn build_buckets(samples: &[Sample], total_ms: f64) -> Vec<LoadBucket> {
    let count = 24usize;
    let width = (total_ms / count as f64).max(1.0);
    let mut buckets = vec![
        LoadBucket {
            t_ms: 0,
            requests: 0,
            failures: 0,
            avg_ms: 0.0,
        };
        count
    ];
    let mut latency_sums = vec![0.0f64; count];
    for sample in samples {
        let index = ((sample.t_ms / width).floor() as usize).min(count - 1);
        buckets[index].requests += 1;
        if sample.failure {
            buckets[index].failures += 1;
        }
        latency_sums[index] += sample.latency_ms;
    }
    for (index, bucket) in buckets.iter_mut().enumerate() {
        bucket.t_ms = (index as f64 * width).round() as u64;
        if bucket.requests > 0 {
            bucket.avg_ms = latency_sums[index] / bucket.requests as f64;
        }
    }
    buckets
}

#[allow(clippy::too_many_arguments)]
fn judge(
    simulated: u64,
    failed: u64,
    transport_errors: u64,
    failure_rate: f64,
    rps: f64,
    p50: f64,
    p95: f64,
    p99: f64,
    concurrency: u32,
    requested: u64,
) -> (&'static str, String, String) {
    let summary = format!(
        "{simulated} of {requested} simulated users completed at {:.0} req/s with {concurrency} in-flight workers; \
         latency p50 {:.1}ms, p95 {:.1}ms, p99 {:.1}ms; {failed} failed ({:.1}%).",
        rps,
        p50,
        p95,
        p99,
        failure_rate * 100.0
    );
    if simulated == 0 {
        return (
            "unstable",
            summary,
            "No request completed: check baseUrl, the target server and the request path."
                .to_owned(),
        );
    }
    if transport_errors > 0 {
        return (
            "unstable",
            summary,
            "The target refused or timed out connections: raise the server's listen backlog, \
             database connection pool or process limit before increasing virtual users."
                .to_owned(),
        );
    }
    if failure_rate > 0.02 {
        return (
            "unhealthy",
            summary,
            "More than 2% of requests failed: inspect status counts for 5xx/4xx spikes and \
             add connection pooling, rate limiting or retries where the application needs them."
                .to_owned(),
        );
    }
    if p99 > 1000.0 || p95 > 400.0 {
        return (
            "degraded",
            summary,
            "Latency rises under load: profile the slowest handler step, add caching or a \
             pooled datastore, and set a request timeout before raising concurrency."
                .to_owned(),
        );
    }
    let verdict = "healthy";
    let advice = format!(
        "Held at {:.0} req/s with p99 {:.0}ms at {concurrency} in-flight workers. \
         Increase concurrency or virtualUsers to find the saturation point.",
        rps, p99
    );
    (verdict, summary, advice)
}
