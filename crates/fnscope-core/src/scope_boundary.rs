//! Five-level scope resolution and boundary projections.
//!
//! A boundary keeps every internal symbol and edge, and collapses everything
//! across the boundary into inbound/outbound groups for the canvas and prompt.

use fnscope_model::FnGraph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Explicit scope granularity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScopeLevel {
    /// One function.
    Function,
    /// A class, struct, trait, impl or interface and its methods.
    Class,
    /// One source file.
    File,
    /// A crate, package or folder boundary.
    Module,
    /// The whole workspace.
    Project,
}

impl ScopeLevel {
    /// Parses the wire name.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "function" => Some(Self::Function),
            "class" => Some(Self::Class),
            "file" => Some(Self::File),
            "module" => Some(Self::Module),
            "project" => Some(Self::Project),
            _ => None,
        }
    }

    /// Wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Class => "class",
            Self::File => "file",
            Self::Module => "module",
            Self::Project => "project",
        }
    }
}

/// One cross-boundary call edge.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryEdge {
    /// Boundary side: `inbound` or `outbound`.
    pub direction: String,
    /// Caller function id when known.
    pub from_id: Option<String>,
    /// Caller display name.
    pub from_name: String,
    /// Callee function id when known.
    pub to_id: Option<String>,
    /// Callee display name.
    pub to_name: String,
    /// Source file of the external side.
    pub file: String,
    /// 1-based call line.
    pub line: usize,
    /// External module/folder used for pin grouping.
    pub external_module: String,
}

/// One grouped pin (`← N external callers`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryGroup {
    /// Module or folder shown on the pin.
    pub module: String,
    /// Number of edges in this group.
    pub count: usize,
    /// Edges in the group.
    pub edges: Vec<BoundaryEdge>,
}

/// A resolved scope with internal detail and collapsed boundary edges.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeBoundary {
    /// Active level.
    pub level: ScopeLevel,
    /// Stable boundary id (fn id, class name, file path, module path or project).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Path shown in the breadcrumb bar.
    pub path: String,
    /// Internal function ids.
    pub functions: Vec<String>,
    /// Internal call edges `(from, to, stepId)`.
    pub internal_edges: Vec<(String, String, String)>,
    /// Cross-boundary callers.
    pub inbound: Vec<BoundaryEdge>,
    /// Cross-boundary callees.
    pub outbound: Vec<BoundaryEdge>,
    /// Inbound pins grouped by external module.
    pub inbound_groups: Vec<BoundaryGroup>,
    /// Outbound pins grouped by external module.
    pub outbound_groups: Vec<BoundaryGroup>,
}

impl ScopeBoundary {
    /// Number of visible internal functions.
    pub fn internal_count(&self) -> usize {
        self.functions.len()
    }

    /// True when external edges exist on either side.
    pub fn has_pins(&self) -> bool {
        !self.inbound_groups.is_empty() || !self.outbound_groups.is_empty()
    }
}

/// Resolves one boundary by level and target (name, id or path).
pub fn resolve_boundary(
    graph: &FnGraph,
    level: ScopeLevel,
    target: &str,
) -> Result<ScopeBoundary, String> {
    let needle = target.trim().replace('\\', "/");
    let lowered = needle.to_ascii_lowercase();
    let mut inside: Vec<&fnscope_model::FnRecord> = Vec::new();
    let (id, name, path) = match level {
        ScopeLevel::Project => {
            inside = graph.functions.iter().collect();
            ("project".to_owned(), "Project".to_owned(), String::new())
        }
        ScopeLevel::Function => {
            let function = graph
                .functions
                .iter()
                .find(|function| {
                    function.id.eq_ignore_ascii_case(&needle)
                        || function.name.eq_ignore_ascii_case(&needle)
                })
                .or_else(|| {
                    graph
                        .functions
                        .iter()
                        .find(|function| function.name.to_ascii_lowercase().contains(&lowered))
                })
                .ok_or_else(|| format!("no function matches \"{target}\""))?;
            inside.push(function);
            (
                function.id.clone(),
                function.name.clone(),
                function.file_path.clone(),
            )
        }
        ScopeLevel::Class => {
            inside = graph
                .functions
                .iter()
                .filter(|function| {
                    function
                        .class_name
                        .as_deref()
                        .is_some_and(|class| class.eq_ignore_ascii_case(&needle))
                })
                .collect();
            if inside.is_empty() {
                inside = graph
                    .functions
                    .iter()
                    .filter(|function| {
                        function
                            .class_name
                            .as_deref()
                            .is_some_and(|class| class.to_ascii_lowercase().contains(&lowered))
                    })
                    .collect();
            }
            if inside.is_empty() {
                return Err(format!("no class matches \"{target}\""));
            }
            let class = inside[0]
                .class_name
                .clone()
                .unwrap_or_else(|| needle.clone());
            (class.clone(), class, inside[0].file_path.clone())
        }
        ScopeLevel::File => {
            inside = graph
                .functions
                .iter()
                .filter(|function| {
                    function.file_path.eq_ignore_ascii_case(&needle)
                        || function
                            .file_path
                            .to_ascii_lowercase()
                            .ends_with(&format!("/{lowered}"))
                        || function.file_path.eq_ignore_ascii_case(&lowered)
                })
                .collect();
            if inside.is_empty() {
                return Err(format!("no file matches \"{target}\""));
            }
            (
                inside[0].file_path.clone(),
                inside[0]
                    .file_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&inside[0].file_path)
                    .to_owned(),
                inside[0].file_path.clone(),
            )
        }
        ScopeLevel::Module => {
            let module_target = needle
                .trim_start_matches("./")
                .trim_end_matches('/')
                .to_owned();
            let module_lower = module_target.to_ascii_lowercase();
            inside = graph
                .functions
                .iter()
                .filter(|function| {
                    let file = function.file_path.to_ascii_lowercase();
                    let module = function.module.to_ascii_lowercase();
                    file.starts_with(&format!("{module_lower}/"))
                        || file.contains(&format!("/{module_lower}/"))
                        || module.starts_with(&module_lower)
                        || module == module_lower
                })
                .collect();
            if inside.is_empty() {
                return Err(format!("no module matches \"{target}\""));
            }
            let canonical = canonical_module(
                &inside
                    .iter()
                    .map(|function| function.file_path.as_str())
                    .collect::<Vec<_>>(),
                &module_target,
            );
            let name = canonical
                .rsplit('/')
                .next()
                .unwrap_or(&canonical)
                .to_owned();
            (canonical.clone(), name, canonical)
        }
    };
    let ids: BTreeSet<String> = inside.iter().map(|function| function.id.clone()).collect();
    let by_id: BTreeMap<&str, &fnscope_model::FnRecord> = graph
        .functions
        .iter()
        .map(|function| (function.id.as_str(), function))
        .collect();

    let mut internal_edges = Vec::new();
    let mut outbound = Vec::new();
    for function in &inside {
        for step in &function.steps {
            let Some(callee_id) = step.calls_fn_id.as_deref() else {
                continue;
            };
            if ids.contains(callee_id) {
                internal_edges.push((function.id.clone(), callee_id.to_owned(), step.id.clone()));
            } else {
                let callee = by_id.get(callee_id);
                outbound.push(BoundaryEdge {
                    direction: "outbound".to_owned(),
                    from_id: Some(function.id.clone()),
                    from_name: function.name.clone(),
                    to_id: Some(callee_id.to_owned()),
                    to_name: callee
                        .map(|callee| callee.name.clone())
                        .unwrap_or_else(|| callee_id.to_owned()),
                    file: callee
                        .map(|callee| callee.file_path.clone())
                        .unwrap_or_default(),
                    line: callee.map(|callee| callee.line).unwrap_or(0),
                    external_module: callee
                        .map(|callee| callee.module.clone())
                        .unwrap_or_else(|| "external".to_owned()),
                });
            }
        }
    }

    let mut inbound = Vec::new();
    for function in &inside {
        for caller in &function.called_by {
            if let Some(caller_id) = caller.fn_id.as_deref() {
                if ids.contains(caller_id) {
                    continue;
                }
            }
            let record = caller
                .fn_id
                .as_deref()
                .and_then(|id| by_id.get(id).copied());
            let (file, line) = split_call_site(&caller.call_site);
            inbound.push(BoundaryEdge {
                direction: "inbound".to_owned(),
                from_id: caller.fn_id.clone(),
                from_name: caller.name.clone(),
                to_id: Some(function.id.clone()),
                to_name: function.name.clone(),
                file: record
                    .map(|record| record.file_path.clone())
                    .unwrap_or(file),
                line: record.map(|record| record.line).unwrap_or(line),
                external_module: record
                    .map(|record| record.module.clone())
                    .unwrap_or_else(|| caller.module.clone()),
            });
        }
    }

    dedup_edges(&mut inbound);
    dedup_edges(&mut outbound);
    Ok(ScopeBoundary {
        level,
        id,
        name,
        path,
        functions: ids.into_iter().collect(),
        internal_edges,
        inbound_groups: group_edges(&inbound),
        outbound_groups: group_edges(&outbound),
        inbound,
        outbound,
    })
}

fn split_call_site(call_site: &str) -> (String, usize) {
    let mut parts = call_site.rsplitn(2, ':');
    let line = parts
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let file = parts.next().unwrap_or(call_site).to_owned();
    (file, line)
}

/// Turns a bare module token (`fnscope-agent`) into the full path prefix
/// (`crates/fnscope-agent`) so ids and breadcrumbs stay stable.
fn canonical_module(files: &[&str], target: &str) -> String {
    if target.contains('/') {
        return target.trim_end_matches('/').to_owned();
    }
    let needle = format!("/{target}/");
    for file in files {
        let normalized = file.replace('\\', "/");
        if let Some(position) = normalized
            .to_ascii_lowercase()
            .find(&needle.to_ascii_lowercase())
        {
            return normalized[..position + needle.len() - 1].to_owned();
        }
        let prefix = format!("{target}/");
        if normalized
            .to_ascii_lowercase()
            .starts_with(&prefix.to_ascii_lowercase())
        {
            return target.to_owned();
        }
    }
    files
        .first()
        .map(|file| {
            let parts: Vec<&str> = file.split('/').collect();
            match parts.as_slice() {
                ["crates" | "apps", name, ..] => format!("{}/{}", parts[0], name),
                [name, ..] => (*name).to_owned(),
                [] => target.to_owned(),
            }
        })
        .unwrap_or_else(|| target.to_owned())
}

fn dedup_edges(edges: &mut Vec<BoundaryEdge>) {
    edges.sort_by(|left, right| {
        (
            &left.external_module,
            &left.file,
            left.line,
            &left.from_name,
            &left.to_name,
        )
            .cmp(&(
                &right.external_module,
                &right.file,
                right.line,
                &right.from_name,
                &right.to_name,
            ))
    });
    edges.dedup_by(|left, right| {
        left.external_module == right.external_module
            && left.file == right.file
            && left.line == right.line
            && left.from_name == right.from_name
            && left.to_name == right.to_name
    });
}

fn group_edges(edges: &[BoundaryEdge]) -> Vec<BoundaryGroup> {
    let mut groups: BTreeMap<String, Vec<BoundaryEdge>> = BTreeMap::new();
    for edge in edges {
        groups
            .entry(edge.external_module.clone())
            .or_default()
            .push(edge.clone());
    }
    groups
        .into_iter()
        .map(|(module, edges)| BoundaryGroup {
            module,
            count: edges.len(),
            edges,
        })
        .collect()
}

/// Renders the compact boundary block injected into the prompt.
///
/// Internal symbols stay readable; cross-boundary callers and callees collapse
/// into a few module-grouped lines so the model keeps architecture awareness
/// without a whole-repository dump.
pub fn boundary_prompt(boundary: &ScopeBoundary) -> String {
    let mut prompt = format!(
        "Active scope boundary: {} `{}` ({}) with {} internal functions, \
         {} inbound caller edges and {} outbound callee edges.\n",
        boundary.level.as_str(),
        boundary.name,
        if boundary.path.is_empty() {
            "workspace"
        } else {
            boundary.path.as_str()
        },
        boundary.internal_count(),
        boundary.inbound.len(),
        boundary.outbound.len()
    );
    prompt.push_str("Internal symbols:\n");
    for id in boundary.functions.iter().take(40) {
        prompt.push_str(&format!("- {id}\n"));
    }
    if boundary.functions.len() > 40 {
        prompt.push_str("- more internal symbols omitted\n");
    }
    for (label, groups) in [
        ("Inbound callers", &boundary.inbound_groups),
        ("Outbound callees", &boundary.outbound_groups),
    ] {
        if groups.is_empty() {
            continue;
        }
        prompt.push_str(label);
        prompt.push_str(" (external, grouped):\n");
        let mut shown = 0;
        for group in groups.iter().take(6) {
            prompt.push_str(&format!("- {} ({} edges)\n", group.module, group.count));
            for edge in group.edges.iter().take(2) {
                if shown >= 10 {
                    break;
                }
                let location = if edge.file.is_empty() {
                    "unknown".to_owned()
                } else {
                    format!("{}:{}", edge.file, edge.line)
                };
                prompt.push_str(&format!(
                    "  - {} -> {} @ {location}\n",
                    edge.from_name, edge.to_name
                ));
                shown += 1;
            }
        }
        if boundary.inbound.len() + boundary.outbound.len() > shown {
            prompt.push_str("- more cross-boundary edges omitted\n");
        }
    }
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> FnGraph {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-boundary-{stamp}"));
        std::fs::create_dir_all(root.join("crates/agent/src")).expect("agent");
        std::fs::create_dir_all(root.join("crates/server/src")).expect("server");
        std::fs::write(
            root.join("crates/agent/src/lib.rs"),
            "pub struct Validator;\n\nimpl Validator {\n    pub fn validate(&self, value: &str) -> bool {\n        !value.is_empty()\n    }\n}\n\npub fn run(value: &str) -> bool {\n    let validator = Validator;\n    validator.validate(value)\n}\n",
        )
        .expect("agent lib");
        std::fs::write(
            root.join("crates/server/src/handler.rs"),
            "pub fn handler(value: &str) -> bool {\n    validate(value)\n}\n",
        )
        .expect("handler");
        let options = crate::ScanOptions {
            target_dir: root.clone(),
            ..crate::ScanOptions::default()
        };
        let (mut graph, _) = crate::scan(
            &options,
            &root.join(".fnscope"),
            "2026-12-13T00:00:00Z".to_owned(),
        )
        .expect("scan");
        // Add an external caller edge because the server root cannot resolve the
        // agent function by name across roots in this fixture.
        if let Some(handler) = graph.functions.iter_mut().find(|f| f.name == "handler") {
            if let Some(step) = handler
                .steps
                .iter_mut()
                .find(|step| step.title.contains("validate"))
            {
                step.calls_fn_id = Some("validate".to_owned());
            }
        }
        graph
    }

    #[test]
    fn all_five_levels_resolve_and_aggregate_boundary_edges() {
        let graph = graph();
        let function = resolve_boundary(&graph, ScopeLevel::Function, "run").expect("function");
        assert_eq!(function.level, ScopeLevel::Function);
        assert_eq!(function.name, "run");

        let class = resolve_boundary(&graph, ScopeLevel::Class, "Validator").expect("class");
        assert!(class.functions.iter().any(|id| id.contains("validate")));

        let file =
            resolve_boundary(&graph, ScopeLevel::File, "crates/agent/src/lib.rs").expect("file");
        assert!(file.internal_count() >= 2);

        let module = resolve_boundary(&graph, ScopeLevel::Module, "crates/agent").expect("module");
        assert!(module.internal_count() >= 2);
        assert_eq!(module.name, "agent");
        assert_eq!(module.path, "crates/agent");

        let bare = resolve_boundary(&graph, ScopeLevel::Module, "agent").expect("bare module");
        assert_eq!(bare.id, "crates/agent");
        assert_eq!(bare.name, "agent");

        let project = resolve_boundary(&graph, ScopeLevel::Project, "").expect("project");
        assert_eq!(project.level, ScopeLevel::Project);
        assert!(project.internal_count() >= 3);
    }

    #[test]
    fn unknown_targets_are_explicit_errors() {
        let graph = graph();
        assert!(resolve_boundary(&graph, ScopeLevel::Function, "nope").is_err());
        assert!(resolve_boundary(&graph, ScopeLevel::File, "nope.rs").is_err());
        assert!(resolve_boundary(&graph, ScopeLevel::Module, "nope").is_err());
    }

    #[test]
    fn boundary_prompt_lists_inside_symbols_and_grouped_pins() {
        let mut graph = graph();
        let function = graph
            .functions
            .iter_mut()
            .find(|function| function.name == "validate")
            .expect("validate");
        function.called_by.push(fnscope_model::CallerRef {
            fn_id: Some("external-handler".to_owned()),
            name: "handler".to_owned(),
            module: "crates/server".to_owned(),
            call_site: "crates/server/src/handler.rs:3".to_owned(),
        });
        let file =
            resolve_boundary(&graph, ScopeLevel::File, "crates/agent/src/lib.rs").expect("file");
        assert!(file.inbound.len() >= 1);
        assert!(file
            .inbound_groups
            .iter()
            .any(|group| group.module == "crates/server"));
        let prompt = boundary_prompt(&file);
        assert!(prompt.contains("Active scope boundary: file `lib.rs`"));
        assert!(prompt.contains("Internal symbols:"));
        assert!(prompt.contains("Inbound callers (external, grouped):"));
        assert!(prompt.contains("crates/server (1 edges)"));
        assert!(prompt.contains("handler -> validate @ crates/server/src/handler.rs:3"));
    }
}
