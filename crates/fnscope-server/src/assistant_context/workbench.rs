//! Saved API workbench context: endpoints, scenarios and masked auth profiles.

use std::path::Path;
use std::sync::Arc;

use fnscope_store::Store;

/// Renders the saved workbench records as a compact prompt context block.
pub(super) fn saved_summary(store: &Arc<Store>, root: &Path) -> Option<String> {
    let endpoints = store.list_api_endpoints(root).ok()?;
    let scenarios = store.list_api_scenarios(root).ok()?;
    let auth = store.list_auth_profiles(root).unwrap_or_default();
    if endpoints.is_empty() && scenarios.is_empty() && auth.is_empty() {
        return None;
    }
    let mut out = String::from("API workbench saved records (use api.* tools to change or run):\n");
    if !auth.is_empty() {
        out.push_str("Auth profiles:\n");
        for profile in &auth {
            out.push_str(&format!(
                "- {} ({}) id {}\n",
                profile.name, profile.kind, profile.id
            ));
        }
    }
    if !endpoints.is_empty() {
        out.push_str("Endpoints:\n");
        for endpoint in &endpoints {
            let auth_note = endpoint
                .request
                .auth_profile_id
                .as_deref()
                .map(|id| format!(" auth:{id}"))
                .unwrap_or_default();
            out.push_str(&format!(
                "- {} {} ({}) id {}{}\n",
                endpoint.request.method,
                endpoint.request.path,
                endpoint.name,
                endpoint.id,
                auth_note
            ));
        }
    }
    if !scenarios.is_empty() {
        out.push_str("Scenarios:\n");
        for scenario in &scenarios {
            let steps = scenario
                .steps
                .iter()
                .map(|step| {
                    format!(
                        "{} {} {}",
                        step.request.method, step.request.path, step.name
                    )
                })
                .collect::<Vec<_>>()
                .join(" -> ");
            out.push_str(&format!(
                "- {} id {} ({} steps): {}\n",
                scenario.name,
                scenario.id,
                scenario.steps.len(),
                steps
            ));
        }
    }
    Some(out)
}
