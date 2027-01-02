//! Single-flight rescans shared by every graph-changing trigger.
//!
//! One coordinator per server: a trigger blocks on its scope's lock, compares
//! the filtered file fingerprint with the last completed scan, and runs the
//! full pipeline at most once for a burst of edits.

use crate::symbols;
use crate::workspace::ScopeRegistry;
use fnscope_store::{GraphChangeSummary, Store};
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::broadcast;

/// How many GraphChanged events a slow subscriber may fall behind before lagging.
const CHANGE_CHANNEL_CAPACITY: usize = 64;

/// One committed graph revision announced on the scope event stream.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphChanged {
    /// Monotonic project revision after the rescan.
    pub revision: i64,
    /// Trigger that produced it: agent, tool, shell, watcher or manual.
    pub source: String,
    /// Files whose functions changed.
    pub changed_paths: Vec<String>,
    /// Function ids added by this revision.
    pub added_fn_ids: Vec<String>,
    /// Function ids whose ast hash changed.
    pub modified_fn_ids: Vec<String>,
    /// Function ids removed by this revision.
    pub removed_fn_ids: Vec<String>,
    /// Function ids that moved to another file.
    pub moved_fn_ids: Vec<String>,
    /// Function ids whose formatting changed without an ast change.
    pub formatted_fn_ids: Vec<String>,
}

/// Per-scope scan bookkeeping; held for the whole scan so triggers serialize.
#[derive(Default)]
struct ScopeScanState {
    /// Fingerprint of the tree the last completed scan consumed.
    last_fingerprint: Option<String>,
    /// Summary of that scan, replayed for a no-op trigger.
    last_summary: Option<GraphChangeSummary>,
}

/// Owns the per-scope locks and the GraphChanged broadcasters.
pub(crate) struct RescanCoordinator {
    /// Store the pipeline writes into; absent only in store-less embeds.
    store: Option<Arc<Store>>,
    /// Registry for scope lookup, refresh and breadcrumb roots.
    registry: Arc<ScopeRegistry>,
    /// One lock and last-scan record per canonical scope id.
    scopes: Mutex<HashMap<String, Arc<Mutex<ScopeScanState>>>>,
    /// One lazy broadcast channel per scope id.
    channels: Mutex<HashMap<String, broadcast::Sender<GraphChanged>>>,
}

impl RescanCoordinator {
    /// Builds the coordinator shared by routes, tools, watchers and agent hooks.
    pub(crate) fn new(store: Option<Arc<Store>>, registry: Arc<ScopeRegistry>) -> Arc<Self> {
        Arc::new(Self {
            store,
            registry,
            scopes: Mutex::new(HashMap::new()),
            channels: Mutex::new(HashMap::new()),
        })
    }

    /// Subscribes to one scope's GraphChanged events; the sender is created lazily.
    pub(crate) fn subscribe(&self, scope_id: &str) -> broadcast::Receiver<GraphChanged> {
        let mut channels = self
            .channels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        channels
            .entry(scope_id.to_owned())
            .or_insert_with(|| broadcast::channel(CHANGE_CHANNEL_CAPACITY).0)
            .subscribe()
    }

    /// The lock for one scope, created on first use.
    fn scope_state(&self, scope_id: &str) -> Arc<Mutex<ScopeScanState>> {
        let mut scopes = self
            .scopes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            scopes
                .entry(scope_id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(ScopeScanState::default()))),
        )
    }

    /// Sends one event on a scope's lazy broadcast channel; no receivers is fine.
    fn send(&self, scope_id: &str, event: GraphChanged) {
        let sender = {
            let mut channels = self
                .channels
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            channels
                .entry(scope_id.to_owned())
                .or_insert_with(|| broadcast::channel(CHANGE_CHANNEL_CAPACITY).0)
                .clone()
        };
        let _ = sender.send(event);
    }

    /// Announces one committed revision; no receivers is not an error.
    fn publish(&self, scope_id: &str, summary: &GraphChangeSummary, source: &str) {
        self.publish_saved(scope_id, summary, source, None);
    }

    /// Builds one event, guaranteeing a saved path is named exactly once.
    fn publish_saved(
        &self,
        scope_id: &str,
        summary: &GraphChangeSummary,
        source: &str,
        saved_path: Option<&str>,
    ) {
        let mut event = GraphChanged {
            revision: summary.revision,
            source: source.to_owned(),
            changed_paths: summary.changed_paths.clone(),
            added_fn_ids: summary.added_ids.clone(),
            modified_fn_ids: summary.modified_ids.clone(),
            removed_fn_ids: summary.removed_ids.clone(),
            moved_fn_ids: summary.moved_ids.clone(),
            formatted_fn_ids: summary.formatted_ids.clone(),
        };
        if let Some(path) = saved_path {
            let normalized = path.replace('\\', "/");
            if !event.changed_paths.iter().any(|entry| entry == &normalized) {
                event.changed_paths.push(normalized);
            }
        }
        self.send(scope_id, event);
    }

    /// Runs the full pipeline for one scope unless its tree is unchanged.
    ///
    /// Blocks while another trigger scans the same scope, so callers that must
    /// not race the database (agent tool hooks) can rely on the rows being
    /// current when this returns.
    pub(crate) fn rescan(
        &self,
        scope_id: &str,
        source: &str,
    ) -> Result<GraphChangeSummary, String> {
        self.rescan_scope(scope_id, source, false, None)
    }

    /// Rescans for a saved file and publishes exactly one event naming its path.
    pub(crate) fn rescan_file(
        &self,
        scope_id: &str,
        source: &str,
        path: &str,
    ) -> Result<GraphChangeSummary, String> {
        self.rescan_scope(scope_id, source, true, Some(path))
    }

    /// Code Mode's one final pass: the same pipeline, but always one announcement.
    ///
    /// Nested tools rescan the tree themselves before this call, so the graph is
    /// usually already current and the summary is a no-op; the script still owes
    /// its subscribers exactly one `GraphChanged` for the whole batch.
    pub(crate) fn rescan_code_batch(
        &self,
        scope_id: &str,
        source: &str,
    ) -> Result<GraphChangeSummary, String> {
        self.rescan_scope(scope_id, source, true, None)
    }

    /// Shared pipeline; `announce` forces exactly one publish even on a no-op.
    fn rescan_scope(
        &self,
        scope_id: &str,
        source: &str,
        announce: bool,
        saved_path: Option<&str>,
    ) -> Result<GraphChangeSummary, String> {
        let Some(store) = self.store.as_ref() else {
            return Err("the system store is unavailable".to_owned());
        };
        let scope = self
            .registry
            .scope(scope_id)
            .ok_or_else(|| format!("unknown scope: {scope_id}"))?;
        let state = self.scope_state(&scope.id);
        let mut guard = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let root = scope.scan_root.clone();
        let fingerprint = scan_fingerprint(&root)?;
        if guard.last_fingerprint.as_deref() == Some(fingerprint.as_str()) {
            if let Some(previous) = guard.last_summary.clone() {
                if let Some(path) = saved_path {
                    self.send(
                        &scope.id,
                        GraphChanged {
                            revision: previous.revision,
                            source: source.to_owned(),
                            changed_paths: vec![path.replace('\\', "/")],
                            ..GraphChanged::default()
                        },
                    );
                } else if announce {
                    // A Code Mode batch still announces its one event for a tree
                    // another nested tool already committed.
                    self.publish(&scope.id, &previous, source);
                }
                return Ok(previous);
            }
        }

        let scan_started = Instant::now();
        let options = fnscope_core::ScanOptions {
            target_dir: root.clone(),
            ..Default::default()
        };
        let (graph, report) =
            fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())
                .map_err(|error| error.to_string())?;
        let scan_ms = scan_started.elapsed().as_millis();

        let upsert_started = Instant::now();
        let summary = store
            .upsert_graph_from(
                &root,
                &scope.display_root,
                &scope.label,
                &scope.note,
                &graph,
                source,
            )
            .map_err(|error| error.to_string())?;
        let upsert_ms = upsert_started.elapsed().as_millis();
        store
            .upsert_scanned_schemas(&root, &report.schemas, &report.schema_links)
            .map_err(|error| error.to_string())?;

        // Breadcrumbs span roots, so relink the whole workspace after a scan.
        let roots: Vec<symbols::RootScope> = self
            .registry
            .scopes()
            .into_iter()
            .filter_map(|scope| {
                scope
                    .project_root
                    .map(|root| (scope.id, PathBuf::from(root)))
            })
            .collect();
        if let Err(error) = symbols::relink_roots(&roots, store) {
            eprintln!("[rescan] breadcrumb relink failed: {error}");
        }
        if let Err(error) = self.registry.refresh_from_store() {
            eprintln!("[rescan] registry refresh failed: {error}");
        }

        eprintln!(
            "[rescan] scope={} source={} files={} fns={} scan_ms={} upsert_ms={} +{} ~{} -{} >{} ={}",
            scope.id,
            source,
            summary.file_count,
            summary.function_count,
            scan_ms,
            upsert_ms,
            summary.added,
            summary.modified,
            summary.removed,
            summary.moved,
            summary.formatted
        );
        if !summary.unchanged || announce || saved_path.is_some() {
            self.publish_saved(&scope.id, &summary, source, saved_path);
        }
        guard.last_fingerprint = Some(fingerprint);
        guard.last_summary = Some(summary.clone());
        Ok(summary)
    }

    /// Records the current tree after an out-of-band scan, so the next trigger is a no-op.
    pub(crate) fn note_scan(&self, scope_id: &str) -> Result<(), String> {
        let scope = self
            .registry
            .scope(scope_id)
            .ok_or_else(|| format!("unknown scope: {scope_id}"))?;
        let fingerprint = scan_fingerprint(&scope.scan_root)?;
        let revision = match (self.store.as_ref(), scope.project_root.as_deref()) {
            (Some(store), Some(root)) => store.revision(root).ok().flatten().unwrap_or(0),
            _ => 0,
        };
        let state = self.scope_state(&scope.id);
        let mut guard = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.last_fingerprint = Some(fingerprint);
        guard.last_summary = Some(GraphChangeSummary {
            revision,
            unchanged: true,
            ..GraphChangeSummary::default()
        });
        Ok(())
    }

    /// Drops one scope's scan state and event channel after project removal.
    pub(crate) fn forget_scope(&self, scope_id: &str) {
        self.scopes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(scope_id);
        self.channels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(scope_id);
    }

    /// Rescans every stored scope, used by the manual refresh route.
    pub(crate) fn rescan_all(&self, source: &str) -> Result<usize, String> {
        let mut count = 0;
        for scope in self.registry.scopes() {
            if scope.project_root.is_none() {
                continue;
            }
            self.rescan(&scope.id, source)?;
            count += 1;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceConfig;

    #[test]
    fn forgetting_a_scope_clears_scan_state_and_channels() {
        let registry = Arc::new(ScopeRegistry::new(WorkspaceConfig {
            scopes: Vec::new(),
            default_scope: "default".to_owned(),
            bind: "127.0.0.1:0".parse().expect("bind"),
            invoke_mode: fnscope_model::InvokeMode::Simulate,
            watch: false,
            db_path: None,
        }));
        let coordinator = RescanCoordinator::new(None, registry);
        let _receiver = coordinator.subscribe("alpha");
        let _state = coordinator.scope_state("alpha");
        assert!(coordinator
            .channels
            .lock()
            .expect("channels")
            .contains_key("alpha"));
        assert!(coordinator
            .scopes
            .lock()
            .expect("scopes")
            .contains_key("alpha"));
        coordinator.forget_scope("alpha");
        assert!(!coordinator
            .channels
            .lock()
            .expect("channels")
            .contains_key("alpha"));
        assert!(!coordinator
            .scopes
            .lock()
            .expect("scopes")
            .contains_key("alpha"));
    }
}

/// Metadata fingerprint of the included source tree, shared with the watcher.
///
/// Uses the scanner's own walk so ignored directories and symlinks never enter
/// the hash; mtime nanoseconds plus length catch normal edits.
pub(crate) fn scan_fingerprint(root: &Path) -> Result<String, String> {
    let options = fnscope_core::ScanOptions {
        target_dir: root.to_path_buf(),
        ..Default::default()
    };
    let mut hasher = DefaultHasher::new();
    fnscope_core::walk_source_files(root, &options, &mut |path, metadata| {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        relative.hash(&mut hasher);
        metadata.len().hash(&mut hasher);
        if let Ok(modified) = metadata.modified() {
            if let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH) {
                since.as_nanos().hash(&mut hasher);
            }
        }
    })
    .map_err(|error| error.to_string())?;
    Ok(format!("{:016x}", hasher.finish()))
}
