//! `fnscope` binary: scan a source tree, optionally enrich it, and serve the UI.

mod active_server;
mod cli;
mod code;
mod input;
mod launch;
mod mcp;
mod source;
mod tool;
mod workspace;

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use anyhow::{Context, Result};
use clap::Parser;
use fnscope_core::ScanOptions;
use fnscope_enrich::{CachedEnricher, EnrichCacheStore, Enricher, FileCache, NoopEnricher};
use fnscope_model::{DraftFnRecord, EnrichCache, ProjectBlueprint, SchemaRecord};
use fnscope_server::ai_settings::{self, AiSettings};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome,
    ProjectSummary, Store,
};

use crate::active_server::ActiveServer;
use crate::cli::{
    AnnotationCommands, ChangeCommands, Cli, Commands, DraftCommands, GoalCommands, InvokeKind,
    PlanCommands, SchemaCommands, SkillCommands, TypeCommands,
};
use crate::workspace::WorkspaceSelection;

/// Most outline headings printed for a paged goal.
const GOAL_OUTLINE_MAX: usize = 100;

/// Environment-supplied defaults, resolved once before any command runs.
///
/// The sidecar exports these in CLI tool mode so every shell call targets the
/// same store, project and server as the UI; an explicit flag always wins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct EnvDefaults {
    /// `FNSCOPE_DB`: store path used when `--db` is omitted.
    db: Option<PathBuf>,
    /// `FNSCOPE_SCOPE`: project scope used when `--path`/`--scope` is omitted.
    scope: Option<String>,
    /// `FNSCOPE_SERVER_URL`: workspace server used when `--server` is omitted.
    server_url: Option<String>,
    /// `FNSCOPE_TURN_MODE`: plan or build, forwarded with dispatcher calls.
    turn_mode: String,
    /// `FNSCOPE_ACCESS`: full or limited, forwarded with dispatcher calls.
    access: String,
    /// `FNSCOPE_TOOL_MODE`: active tool interface (`mcp`, `cli`, `both` or `code`).
    tool_mode: String,
}

impl EnvDefaults {
    /// Reads the process environment.
    fn from_env() -> Self {
        Self::resolve(|name| std::env::var(name).ok())
    }

    /// Pure resolver so tests never mutate the process environment.
    fn resolve(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let text = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        Self {
            db: text("FNSCOPE_DB").map(PathBuf::from),
            scope: text("FNSCOPE_SCOPE"),
            server_url: text("FNSCOPE_SERVER_URL"),
            turn_mode: text("FNSCOPE_TURN_MODE").unwrap_or_else(|| "build".to_owned()),
            access: text("FNSCOPE_ACCESS").unwrap_or_else(|| "full".to_owned()),
            tool_mode: text("FNSCOPE_TOOL_MODE").unwrap_or_else(|| "mcp".to_owned()),
        }
    }
}

/// Process-wide defaults; `main` initializes them before dispatch.
pub(crate) fn defaults() -> &'static EnvDefaults {
    static DEFAULTS: OnceLock<EnvDefaults> = OnceLock::new();
    DEFAULTS.get_or_init(EnvDefaults::from_env)
}

/// `FNSCOPE_DB`, used as the fallback for every `--db`.
pub(crate) fn env_db() -> Option<PathBuf> {
    defaults().db.clone()
}

/// Explicit flag wins; the environment only fills an omitted value.
fn resolve_db(flag: Option<PathBuf>, env: Option<PathBuf>) -> Option<PathBuf> {
    flag.or(env)
}

/// Applies `FNSCOPE_DB` to one `--db` value.
fn with_env_db(db: Option<PathBuf>) -> Option<PathBuf> {
    resolve_db(db, env_db())
}

/// Scans a tree into the store, or into `--out` when a file was requested.
pub fn run_scan(
    target_dir: PathBuf,
    out: Option<PathBuf>,
    db: Option<PathBuf>,
    enrich: bool,
    model: Option<String>,
    include: Vec<String>,
    excludes: Vec<String>,
) -> Result<()> {
    println!("scanning {} ...", target_dir.display());
    let db = with_env_db(db);
    let source = source::resolve(&target_dir, db.as_deref())?;
    let options = build_options(source.scan_dir.clone(), include, excludes);
    let ai = load_ai(db.as_deref());
    let enrich = enrich || (ai.enrich_scans && ai.configured());
    match out {
        Some(out_dir) => {
            let graph = scan_graph_file(&options, &out_dir, enrich, model.as_deref(), &ai)?;
            let path = fnscope_core::write_manifest(&graph, &out_dir)?;
            println!("wrote {}", path.display());
        }
        None => {
            let store = open_store(db)?;
            scan_into_store(
                &store,
                &options,
                &source.display_root,
                &source.label,
                &source.note,
                enrich,
                model.as_deref(),
                &ai,
            )?;
        }
    }
    Ok(())
}

/// Scans once, starts the optional watcher, then serves the explorer UI.
///
/// Each scope is written to the system store; no manifest directory is created
/// inside the scanned project. `--out` remains available on `scan` for CI.
pub async fn run_open(
    target_dir: Option<PathBuf>,
    port: u16,
    host: String,
    no_watch: bool,
    invoke: InvokeKind,
    enrich: bool,
    model: Option<String>,
    workspace_request: WorkspaceSelection,
    db: Option<PathBuf>,
) -> Result<()> {
    let bind: SocketAddr = format!("{host}:{port}").parse()?;
    let invoke_mode = invoke.into();
    let db = with_env_db(db);
    let ai = load_ai(db.as_deref());
    let enrich = enrich || (ai.enrich_scans && ai.configured());
    let store = open_store(db.clone())?;

    if workspace_request.is_configured() {
        let mut plan = workspace::load_plan(&workspace_request, Path::new("."), bind, invoke_mode)?;
        scan_plan_into_store(&plan, &store, enrich, model.as_deref(), &ai)?;
        plan.db_path = Some(store.path().to_path_buf());

        let mut config = plan.server_config();
        // The server owns watching now; the flag only disables it.
        config.watch = !no_watch;
        return launch::serve_with_browser(config).await;
    }

    // No target means "browse what is already stored", not "scan the cwd".
    let Some(target_dir) = target_dir else {
        let mut config = launch::stored_workspace_config(&store, bind, invoke_mode)?;
        config.watch = !no_watch;
        return launch::serve_with_browser(config).await;
    };

    println!("opening {} ...", target_dir.display());
    let source = source::resolve(&target_dir, db.as_deref())?;
    let options = build_options(source.scan_dir.clone(), Vec::new(), Vec::new());
    scan_into_store(
        &store,
        &options,
        &source.display_root,
        &source.label,
        &source.note,
        enrich,
        model.as_deref(),
        &ai,
    )?;
    let project_root = fnscope_store::canonical_root(&source.scan_dir)?;

    if source.remote && !no_watch {
        println!("GitHub source is a snapshot; rerun to refresh it");
    }

    let mut config = fnscope_server::WorkspaceConfig::single_store_labeled(
        store.path().to_path_buf(),
        project_root,
        source.scan_dir,
        bind,
        invoke_mode,
        source.label,
        source.display_root,
        source.note,
    );
    // Remote snapshots are never watched; local targets honor --no-watch.
    config.watch = !no_watch && !source.remote;
    launch::serve_with_browser(config).await
}

/// Opens the store named by `--db` (or `FNSCOPE_DB`), or the per-user default.
fn open_store(db: Option<PathBuf>) -> Result<Arc<Store>> {
    let path = with_env_db(db).unwrap_or_else(fnscope_store::default_path);
    Ok(Arc::new(Store::open(path)?))
}

/// Reads the browser-saved AI settings, falling back to env/defaults on error.
fn load_ai(db: Option<&Path>) -> AiSettings {
    let db = resolve_db(db.map(Path::to_path_buf), env_db());
    let path = ai_settings::config_path(db.as_deref());
    ai_settings::effective(&path).unwrap_or_else(|error| {
        eprintln!("warning: {error}; using environment/default AI settings");
        ai_settings::defaults()
    })
}

/// Adapter that lets the enricher read and write the SQLite cache.
struct StoreCache(Arc<Store>);

impl EnrichCacheStore for StoreCache {
    fn load(&self) -> Result<EnrichCache> {
        self.0.load_enrich_cache()
    }

    fn save(&self, cache: &EnrichCache) -> Result<()> {
        self.0.save_enrich_cache(cache)
    }
}

/// Scans one tree, optionally enriches it, and returns the graph plus scan artifacts.
fn scan_graph(
    options: &ScanOptions,
    enrich: bool,
    cache: ScanCache<'_>,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<(fnscope_model::FnGraph, fnscope_core::ScanReport)> {
    let (mut graph, scan_report) =
        fnscope_core::scan(options, Path::new("."), chrono::Utc::now().to_rfc3339())?;
    println!(
        "scanned {} functions in {} files",
        scan_report.function_count, scan_report.file_count
    );

    if enrich {
        let enricher = match cache {
            ScanCache::File(out_dir) => build_enricher(out_dir, model, ai)?,
            ScanCache::Store(store) => build_store_enricher(store, model, ai)?,
        };
        println!(
            "enrich: checking {} functions; cache hits need no API call",
            graph.functions.len()
        );
        let report = enricher.enrich_with_progress(&mut graph, &mut |done, total| {
            if done == total || done == 1 || done % 5 == 0 {
                println!("enrich: {done}/{total} functions");
            }
        })?;
        println!(
            "enrich: {} cache hits, {} misses, {} API calls",
            report.cache_hits, report.cache_misses, report.api_calls
        );
    }

    Ok((graph, scan_report))
}

/// Where a scan keeps its enrichment cache.
enum ScanCache<'a> {
    /// Explicit `--out` file workflow.
    File(&'a Path),
    /// The system store.
    Store(&'a Arc<Store>),
}

/// Scans and upserts one project into the store.
fn scan_into_store(
    store: &Arc<Store>,
    options: &ScanOptions,
    display_root: &str,
    label: &str,
    note: &str,
    enrich: bool,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<()> {
    let (graph, report) = scan_graph(options, enrich, ScanCache::Store(store), model, ai)?;
    let summary = store.upsert_graph(&options.target_dir, display_root, label, note, &graph)?;
    let merge =
        store.upsert_scanned_schemas(&options.target_dir, &report.schemas, &report.schema_links)?;
    println!(
        "stored {} functions in {} files in {} ({} schemas, {} links)",
        summary.function_count,
        summary.file_count,
        store.path().display(),
        merge.created + merge.updated + merge.protected,
        merge.links
    );
    Ok(())
}

/// Scans every workspace scope into the store.
fn scan_plan_into_store(
    plan: &workspace::WorkspacePlan,
    store: &Arc<Store>,
    enrich: bool,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<()> {
    for scope in &plan.scopes {
        println!(
            "scope {}: scanning {}",
            scope.id,
            scope.scan_options.target_dir.display()
        );
        scan_into_store(
            store,
            &scope.scan_options,
            &scope.display_root,
            &scope.label,
            &scope.note,
            enrich,
            model,
            ai,
        )?;
    }
    Ok(())
}

/// Builds the enricher backed by the SQLite cache.
fn build_store_enricher(
    store: &Arc<Store>,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<Box<dyn Enricher>> {
    build_cached_enricher(Box::new(StoreCache(Arc::clone(store))), model, ai)
}

/// Scans one file-backed project and returns the graph without writing it.
fn scan_graph_file(
    options: &ScanOptions,
    out_dir: &Path,
    enrich: bool,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<fnscope_model::FnGraph> {
    scan_graph(options, enrich, ScanCache::File(out_dir), model, ai).map(|(graph, _)| graph)
}

/// Lists every project in the system store.
fn run_projects(db: Option<PathBuf>) -> Result<()> {
    let store = open_store(db)?;
    let projects = store.list_projects()?;
    if projects.is_empty() {
        println!(
            "no projects in {} — run fnscope scan first",
            store.path().display()
        );
        return Ok(());
    }
    println!("store: {}", store.path().display());
    for project in projects {
        let label = if project.label.is_empty() {
            project.display_root.clone()
        } else {
            project.label
        };
        println!(
            "{}\t{} fns\t{} files\t{}\t{}",
            label, project.function_count, project.file_count, project.generated_at, project.root
        );
    }
    Ok(())
}

/// Removes one project from the store.
fn run_forget(target_dir: PathBuf, db: Option<PathBuf>) -> Result<()> {
    let store = open_store(db)?;
    if store.forget(&target_dir)? {
        println!("forgot {}", target_dir.display());
    } else {
        println!("no stored project for {}", target_dir.display());
    }
    Ok(())
}

/// Longest intent preview printed by `snapshot`.
const SNAPSHOT_INTENT_CHARS: usize = 400;

/// One compact read of the active goal, skills, schemas, drafts and plans.
fn run_snapshot(path: PathBuf, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (_, root) = schema_target(&path)?;
    let store = open_store(db)?;
    let body = snapshot_body(&store, Path::new(&root))?;
    if json {
        println!("{}", serde_json::to_string(&body)?);
    } else {
        print!("{}", render_snapshot(&body));
    }
    Ok(())
}

/// Collects the starting state once so text and `--json` cannot drift.
fn snapshot_body(store: &Store, root: &Path) -> Result<serde_json::Value> {
    let state = store.goal_state(root)?;
    let goal = match state.active_goal_id.as_deref() {
        Some(id) => store.get_goal(root, id)?,
        None => None,
    };
    let skills = store.list_skills(root)?;
    let active_skill = skills
        .iter()
        .find(|skill| skill.id == state.active_skill_id);
    let schemas = store.list_schemas(root)?;
    let drafts = store.list_drafts(root)?;
    let plans = store.list_plans(root)?;
    let intent = goal
        .as_ref()
        .map(|goal| goal.intent.clone())
        .unwrap_or_default();
    let intent_chars = intent.chars().count();
    Ok(serde_json::json!({
        "goal": goal.as_ref().map(|goal| serde_json::json!({
            "id": goal.id,
            "title": goal.title,
            "revision": goal.revision,
        })),
        "intentPreview": clip_chars(&intent, SNAPSHOT_INTENT_CHARS),
        "intentChars": intent_chars,
        "intentTruncated": intent_chars > SNAPSHOT_INTENT_CHARS,
        "activeSkillId": state.active_skill_id,
        "activeSkillName": active_skill.map(|skill| skill.name.clone()).unwrap_or_default(),
        "schemas": schemas.iter().map(|schema| serde_json::json!({
            "id": schema.id,
            "name": schema.name,
            "fields": schema.fields.len(),
            "relations": schema.relations.len(),
        })).collect::<Vec<_>>(),
        "drafts": drafts.iter().map(|draft| serde_json::json!({
            "id": draft.id,
            "name": draft.name,
            "kind": draft.kind,
            "inputs": draft.inputs.len(),
            "steps": draft.steps.len(),
            "edges": draft.edges.len(),
        })).collect::<Vec<_>>(),
        "plans": plans.iter().map(|plan| serde_json::json!({
            "id": plan.id,
            "title": plan.title,
            "patches": plan.patches.len(),
        })).collect::<Vec<_>>(),
    }))
}

/// Renders the snapshot as terse lines: one header, one line per record id.
fn render_snapshot(body: &serde_json::Value) -> String {
    let text = |value: &serde_json::Value, key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let list = |key: &str| {
        body.get(key)
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut lines = Vec::new();
    match body.get("goal").filter(|goal| !goal.is_null()) {
        Some(goal) => lines.push(format!(
            "goal: {}  rev {}  {}",
            text(goal, "id"),
            goal.get("revision")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            text(goal, "title")
        )),
        None => lines.push("goal: none (import or create one first)".to_owned()),
    }
    let intent = text(body, "intentPreview");
    if !intent.is_empty() {
        lines.push(format!(
            "intent: {}",
            intent.split_whitespace().collect::<Vec<_>>().join(" ")
        ));
    }
    if body
        .get("intentTruncated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        lines.push(format!(
            "... INCOMPLETE: intent is {} chars; run `fnscope goal show` for the full goal and outline.",
            body.get("intentChars")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        ));
    }
    lines.push(format!(
        "skill: {}  {}",
        text(body, "activeSkillId"),
        text(body, "activeSkillName")
    ));

    let schemas = list("schemas");
    if schemas.is_empty() {
        lines.push("schemas (0): none".to_owned());
    } else {
        lines.push(format!("schemas ({}):", schemas.len()));
        for schema in &schemas {
            lines.push(format!(
                "  {}  {}  {} fields, {} relations",
                text(schema, "name"),
                text(schema, "id"),
                schema
                    .get("fields")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
                schema
                    .get("relations")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
            ));
        }
    }

    let drafts = list("drafts");
    if drafts.is_empty() {
        lines.push("drafts (0): none".to_owned());
    } else {
        lines.push(format!("drafts ({}):", drafts.len()));
        for draft in &drafts {
            lines.push(format!(
                "  {}  {}  {}  {} in, {} steps, {} edges",
                text(draft, "name"),
                text(draft, "id"),
                text(draft, "kind"),
                draft
                    .get("inputs")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
                draft
                    .get("steps")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
                draft
                    .get("edges")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
            ));
        }
    }

    let plans = list("plans");
    if plans.is_empty() {
        lines.push("plans (0): none".to_owned());
    } else {
        lines.push(format!("plans ({}):", plans.len()));
        for plan in &plans {
            lines.push(format!(
                "  {}  {}  {} patch(es)",
                text(plan, "title"),
                text(plan, "id"),
                plan.get("patches")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
            ));
        }
    }
    lines.join("\n") + "\n"
}

/// Char-safe clip with an ellipsis; the intent preview stays valid UTF-8.
fn clip_chars(text: &str, max: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max {
        return collapsed;
    }
    let mut out: String = collapsed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Creates a project blueprint, forwarding to a healthy active server when one exists.
///
/// A healthy `server.json` owns the write so a second listener is never started; an
/// older server without the create route falls back to the local store plus a refresh.
pub fn run_create(
    path: PathBuf,
    name: String,
    language: String,
    framework: Option<String>,
    database: Option<String>,
    notes: Option<String>,
    db: Option<PathBuf>,
    json: bool,
) -> Result<()> {
    let blueprint = ProjectBlueprint {
        name,
        language,
        framework,
        database,
        notes,
    }
    .normalized();
    blueprint.validate().map_err(anyhow::Error::msg)?;

    // A forwarded path is resolved by the server, so make it independent of either cwd.
    let path = match std::path::absolute(&path) {
        Ok(absolute) => absolute,
        Err(_) => path,
    };
    let active = active_server::resolve(db.as_deref());

    // Forward to a healthy active server; any failure degrades to the local store so a
    // server that dies mid-create cannot block the project.
    if let Some(server) = &active {
        let payload = create_payload(&path, &blueprint);
        match active_server::create_remote(server.port, &payload) {
            Ok((scope_id, body)) => return print_create(&scope_id, &body, json),
            Err(error) => {
                eprintln!(
                    "forwarding to the active server on port {} failed ({error}); using the local store",
                    server.port
                );
            }
        }
    }

    // No healthy active server (or an older one): write the local store directly.
    let store = open_store(db)?;
    let summary = store.create_project(&path, &blueprint)?;
    let scope_id = fnscope_server::scope_id_for_root(&summary.root);
    let body = serde_json::json!({
        "ok": true,
        "scopeId": scope_id,
        "project": serde_json::to_value(&blueprint)?,
    });

    // After a local write behind an older server, ask it to refresh (best effort).
    if let Some(server) = &active {
        if let Err(error) = active_server::refresh_remote(server.port) {
            eprintln!("warning: could not refresh the active server: {error}");
        }
    }

    print_create(&scope_id, &body, json)
}

/// Builds the flattened wire payload for `POST /api/workspace/create`.
fn create_payload(path: &Path, blueprint: &ProjectBlueprint) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "path": path.to_string_lossy(),
        "name": &blueprint.name,
        "language": &blueprint.language,
    });
    if let Some(value) = &blueprint.framework {
        payload["framework"] = serde_json::json!(value);
    }
    if let Some(value) = &blueprint.database {
        payload["database"] = serde_json::json!(value);
    }
    if let Some(value) = &blueprint.notes {
        payload["notes"] = serde_json::json!(value);
    }
    payload
}

/// Prints a create result as a single JSON object or as labelled human lines.
fn print_create(scope_id: &str, body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let project = &body["project"];
    let text = |key: &str| {
        project
            .get(key)
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_owned()
    };
    println!("created project {} (scopeId: {scope_id})", text("name"));
    println!("  language: {}", text("language"));
    for key in ["framework", "database", "notes"] {
        if let Some(value) = project.get(key).and_then(|value| value.as_str()) {
            println!("  {key}: {value}");
        }
    }
    Ok(())
}

/// Reports which language runtimes are available on PATH.
pub fn run_env(json: bool) -> Result<()> {
    let runtimes = fnscope_server::env_probe::probe();
    if json {
        let runtimes: Vec<serde_json::Value> = runtimes
            .iter()
            .map(|runtime| {
                serde_json::json!({
                    "id": &runtime.id,
                    "label": &runtime.label,
                    "command": &runtime.command,
                    "ready": runtime.ready,
                    "version": &runtime.version,
                })
            })
            .collect();
        let body = serde_json::json!({ "ok": true, "runtimes": runtimes });
        println!("{}", serde_json::to_string(&body)?);
    } else {
        for runtime in &runtimes {
            let version = runtime.version.as_deref().unwrap_or("not found");
            println!(
                "{:<10} {:<12} ready={} {}",
                runtime.id, runtime.label, runtime.ready, version
            );
        }
    }
    Ok(())
}

/// Plans or applies source generation, forwarding to a healthy active server first.
///
/// A forwarded apply is scanned by the server it writes through. A local apply
/// reuses the CLI scan path so the generated function enters the shared store.
pub fn run_generate(
    path: &Path,
    dry_run: bool,
    overwrite: bool,
    db: Option<PathBuf>,
    json: bool,
) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let payload = serde_json::json!({
        "dryRun": dry_run,
        "overwrite": overwrite,
    });
    let active = active_server::resolve(db.as_deref());

    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/generate"),
            Some(&payload),
        ) {
            Ok((200, body)) => return print_generate(&body, json),
            Ok((409, body)) => {
                anyhow::bail!("generation blocked: {}", schema_error(&body));
            }
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("generate returned HTTP {status}: {}", schema_error(&body));
            }
            _ => {}
        }
    }

    let ai = load_ai(db.as_deref());
    let store = open_store(db)?;
    let snapshot = store.blueprint_snapshot(Path::new(&root))?;
    let input = fnscope_core::GenerateInput {
        root: Path::new(&root),
        blueprint: snapshot.blueprint.as_ref(),
        schemas: &snapshot.schemas,
        drafts: &snapshot.drafts,
        overwrite,
    };
    let mut plan = fnscope_core::plan_generation(&input)?;
    if !dry_run {
        let all_blocked = !plan.files.is_empty()
            && plan.created == 0
            && plan.updated == 0
            && plan.blocked == plan.files.len();
        if all_blocked {
            anyhow::bail!(
                "every generated file is blocked; pass --overwrite to replace unowned files"
            );
        }
        fnscope_core::apply_generation(&input, &plan)?;
        plan.applied = true;
        let display_root = Path::new(&root)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(".")
            .to_owned();
        let options = ScanOptions {
            target_dir: PathBuf::from(&root),
            ..Default::default()
        };
        scan_into_store(&store, &options, &display_root, "", "", false, None, &ai)?;
    }
    print_generate(&serde_json::to_value(&plan)?, json)
}

/// Prints a generation plan as JSON or one `action path (bytes)` line plus totals.
fn print_generate(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let files = body
        .get("files")
        .and_then(|files| files.as_array())
        .cloned()
        .unwrap_or_default();
    for file in &files {
        let text = |key: &str| {
            file.get(key)
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_owned()
        };
        let bytes = file
            .get("bytes")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        println!("{}  {}  ({} bytes)", text("action"), text("path"), bytes);
    }
    let links = body
        .get("links")
        .and_then(|links| links.as_array())
        .map(|links| links.len())
        .unwrap_or(0);
    let applied = body
        .get("applied")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    println!("{links} links  applied={applied}");
    Ok(())
}

/// Runs the deterministic blueprint gap-check, forwarding to a healthy active server.
pub fn run_check(path: &Path, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/blueprint/check"),
            None,
        ) {
            Ok((200, body)) => return print_check(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "blueprint check returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    print_check(&local_blueprint_check(&root, db)?, json)
}

/// Runs the same rules over the local store and returns the HTTP response shape.
fn local_blueprint_check(root: &str, db: Option<PathBuf>) -> Result<serde_json::Value> {
    let store = open_store(db)?;
    let snapshot = store.blueprint_snapshot(Path::new(root))?;
    Ok(serde_json::to_value(fnscope_core::check_blueprint(
        &snapshot,
    ))?)
}

/// Prints findings as JSON or one `severity rule kind:id message` line plus a total.
fn print_check(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let findings = body
        .get("findings")
        .and_then(|findings| findings.as_array())
        .cloned()
        .unwrap_or_default();
    for finding in &findings {
        let text = |key: &str| {
            finding
                .get(key)
                .and_then(|value| value.as_str())
                .unwrap_or("")
        };
        println!(
            "{}  {}  {}:{}  {}",
            text("severity"),
            text("rule"),
            text("targetKind"),
            text("targetId"),
            text("message")
        );
    }
    println!("{} findings", findings.len());
    Ok(())
}

/// Runs one `fnscope schema` subcommand.
pub fn run_schema(command: SchemaCommands) -> Result<()> {
    match command {
        SchemaCommands::List { path, db, json } => run_schema_list(&path, db, json),
        SchemaCommands::Create {
            path,
            schema,
            db,
            json,
        } => run_schema_create(&path, &schema, db, json),
        SchemaCommands::Get {
            path,
            schema_id,
            db,
            json,
        } => run_schema_get(&path, &schema_id, db, json),
        SchemaCommands::Update {
            path,
            schema,
            db,
            json,
        } => run_schema_update(&path, &schema, db, json),
        SchemaCommands::Delete {
            path,
            schema_id,
            db,
            json,
        } => run_schema_delete(&path, &schema_id, db, json),
        SchemaCommands::Links { path, db, json } => run_schema_links(&path, db, json),
    }
}

/// Runs one `fnscope draft` subcommand.
pub fn run_draft(command: DraftCommands) -> Result<()> {
    match command {
        DraftCommands::List { path, db, json } => run_draft_list(&path, db, json),
        DraftCommands::Create {
            path,
            draft,
            db,
            json,
        } => run_draft_create(&path, &draft, db, json),
        DraftCommands::Get {
            path,
            fn_id,
            db,
            json,
        } => run_draft_get(&path, &fn_id, db, json),
        DraftCommands::Update {
            path,
            draft,
            db,
            json,
        } => run_draft_update(&path, &draft, db, json),
        DraftCommands::Delete {
            path,
            fn_id,
            db,
            json,
        } => run_draft_delete(&path, &fn_id, db, json),
        DraftCommands::Edge {
            path,
            fn_id,
            target_kind,
            target_id,
            kind,
            label,
            db,
            json,
        } => run_draft_edge(
            &path,
            &fn_id,
            &target_kind,
            &target_id,
            &kind,
            label,
            db,
            json,
        ),
    }
}

/// Wires one draft function to a schema or peer draft, deduplicating the edge.
fn run_draft_edge(
    path: &Path,
    fn_id: &str,
    target_kind: &str,
    target_id: &str,
    kind: &str,
    label: Option<String>,
    db: Option<PathBuf>,
    json: bool,
) -> Result<()> {
    let (_, root) = schema_target(path)?;
    let store = open_store(db)?;
    let root = Path::new(&root);
    let target_kind = target_kind.trim().to_ascii_lowercase();
    if target_kind != "schema" && target_kind != "draft" {
        anyhow::bail!("--target-kind must be schema or draft");
    }
    let kind = kind.trim();
    if kind.is_empty() {
        anyhow::bail!("--kind is required");
    }
    let mut draft = store
        .get_draft(root, fn_id)?
        .ok_or_else(|| anyhow::anyhow!("unknown draft: {fn_id}"))?;
    let target_exists = if target_kind == "draft" {
        store
            .list_drafts(root)?
            .iter()
            .any(|entry| entry.id == target_id)
    } else {
        store
            .list_schemas(root)?
            .iter()
            .any(|entry| entry.id == target_id)
    };
    if !target_exists {
        anyhow::bail!("unknown {target_kind}: {target_id}");
    }
    let existing = draft
        .edges
        .iter()
        .find(|edge| {
            edge.target_kind == target_kind && edge.target_id == target_id && edge.kind == kind
        })
        .map(|edge| edge.id.clone());
    let (edge_id, created) = match existing {
        Some(edge_id) => (edge_id, false),
        None => {
            draft.edges.push(fnscope_model::FnSchemaEdge {
                id: String::new(),
                fn_id: fn_id.to_owned(),
                target_kind: target_kind.clone(),
                target_id: target_id.to_owned(),
                kind: kind.to_owned(),
                label,
            });
            let saved = store.upsert_draft(root, &draft)?;
            let edge_id = saved
                .edges
                .iter()
                .find(|edge| {
                    edge.target_kind == target_kind
                        && edge.target_id == target_id
                        && edge.kind == kind
                })
                .map(|edge| edge.id.clone())
                .unwrap_or_default();
            (edge_id, true)
        }
    };
    let body = serde_json::json!({
        "ok": true,
        "fnId": fn_id,
        "edgeId": edge_id,
        "targetKind": target_kind,
        "targetId": target_id,
        "kind": kind,
        "created": created,
    });
    if json {
        println!("{}", serde_json::to_string(&body)?);
    } else if created {
        println!("linked {fn_id} to {target_kind} {target_id} ({kind}) as {edge_id}");
    } else {
        println!("edge already exists: {edge_id}");
    }
    Ok(())
}

/// Runs one `fnscope goal` subcommand.
pub fn run_goal(command: GoalCommands) -> Result<()> {
    match command {
        GoalCommands::List { path, db, json } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let goals = store.list_goals(Path::new(&root))?;
            let state = store.goal_state(Path::new(&root))?;
            let body = serde_json::json!({ "goals": goals, "state": state });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else if goals.is_empty() {
                println!("no goals");
            } else {
                for goal in &goals {
                    let active = if state.active_goal_id.as_deref() == Some(goal.id.as_str()) {
                        " *"
                    } else {
                        ""
                    };
                    println!(
                        "{}  revision {}  {}{}",
                        goal.id, goal.revision, goal.title, active
                    );
                }
            }
            Ok(())
        }
        GoalCommands::Import {
            path,
            file,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("reading goal file {}", file.display()))?;
            let (title, intent, constraints) = fnscope_model::parse_goal_text(&text);
            let store = open_store(db)?;
            let goal =
                store.create_goal(Path::new(&root), &title, &intent, constraints, "imported")?;
            let state = store.set_goal_state(Path::new(&root), Some(&goal.id), None)?;
            let body = serde_json::json!({ "goal": goal, "state": state });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else {
                println!("imported goal {}: {}", goal.title, goal.id);
            }
            Ok(())
        }
        GoalCommands::Show {
            path,
            goal_id,
            offset,
            limit,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let root = Path::new(&root);
            let goal_id = match goal_id {
                Some(id) => id,
                None => store
                    .goal_state(root)?
                    .active_goal_id
                    .ok_or_else(|| anyhow::anyhow!("no active goal; import one first"))?,
            };
            let goal = store
                .get_goal(root, &goal_id)?
                .ok_or_else(|| anyhow::anyhow!("unknown goal: {goal_id}"))?;
            let revisions = store.goal_revisions(root, &goal_id)?;
            let plans = store.plans_for_goal(root, &goal_id)?;
            let body = serde_json::json!({
                "goal": goal,
                "revisions": revisions,
                "plans": plans,
            });
            // Page the exact text the command already printed, so a 135k goal
            // never floods one shell observation while small goals stay unchanged.
            let full_text = if json {
                serde_json::to_string(&body)?
            } else {
                render_goal_text(&body)
            };
            let page = if json {
                let keys: Vec<&str> = body
                    .as_object()
                    .map(|object| object.keys().map(String::as_str).collect())
                    .unwrap_or_default();
                page_text(&full_text, offset, limit, json_outline(&full_text, &keys))
            } else {
                page_goal_text(&full_text, offset, limit)
            };
            if page.offset == 1 && !page.truncated {
                println!("{full_text}");
                return Ok(());
            }
            if json {
                let goal_id = body
                    .pointer("/goal/id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                println!(
                    "{}",
                    serde_json::to_string(&goal_page_json(&page, goal_id))?
                );
            } else {
                print!("{}", page.content);
                if !page.content.ends_with('\n') {
                    println!();
                }
                if page.truncated {
                    println!(
                        "... truncated: showing {} of {} chars; rerun with --offset {} --limit {}",
                        page.shown,
                        page.total,
                        page.next_offset(),
                        page.limit
                    );
                } else {
                    println!(
                        "... end of goal: showing {} of {} chars from offset {}",
                        page.shown, page.total, page.offset
                    );
                }
                print_goal_outline(&page);
            }
            Ok(())
        }
        GoalCommands::Propose {
            path,
            goal_id,
            file,
            db,
            json,
        } => run_goal_propose(&path, goal_id, &file, db, json),
        GoalCommands::Approve {
            path,
            goal_id,
            revision,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let goal = store
                .approve_goal_edit(Path::new(&root), &goal_id, revision)?
                .ok_or_else(|| anyhow::anyhow!("proposed goal revision not found"))?;
            if json {
                println!("{}", serde_json::to_string(&goal)?);
            } else {
                println!("approved goal revision {revision}: {}", goal.title);
            }
            Ok(())
        }
        GoalCommands::Reject {
            path,
            goal_id,
            revision,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let revision_row = store
                .reject_goal_edit(Path::new(&root), &goal_id, revision)?
                .ok_or_else(|| anyhow::anyhow!("proposed goal revision not found"))?;
            if json {
                println!("{}", serde_json::to_string(&revision_row)?);
            } else {
                println!("rejected goal revision {revision}");
            }
            Ok(())
        }
    }
}

/// One markdown heading located inside the goal text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OutlineEntry {
    heading: String,
    line: usize,
    offset: usize,
}

/// One bounded window of the goal text plus the outline of the whole text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct GoalPage {
    content: String,
    offset: usize,
    limit: usize,
    shown: usize,
    total: usize,
    truncated: bool,
    outline: Vec<OutlineEntry>,
    outline_capped: bool,
}

impl GoalPage {
    /// Offset for the next page; only meaningful when `truncated`.
    fn next_offset(&self) -> usize {
        self.offset + self.shown
    }
}

/// Cuts one character window out of the goal text and outlines markdown headings.
fn page_goal_text(text: &str, offset: usize, limit: usize) -> GoalPage {
    page_text(text, offset, limit, markdown_outline(text))
}

/// Cuts one character window and keeps the pre-computed outline of the whole text.
///
/// Offsets are 1-based: `--offset 1` is the first character. `0` is clamped to `1`
/// so callers that count already-shown characters still start at the beginning.
fn page_text(text: &str, offset: usize, limit: usize, outline: Vec<OutlineEntry>) -> GoalPage {
    let limit = limit.max(1);
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    let offset = offset.max(1);
    let start = offset.saturating_sub(1).min(total);
    let end = start.saturating_add(limit).min(total);
    let content: String = chars[start..end].iter().collect();
    let mut outline = outline;
    let outline_capped = outline.len() > GOAL_OUTLINE_MAX;
    outline.truncate(GOAL_OUTLINE_MAX);
    GoalPage {
        content,
        offset,
        limit,
        shown: end - start,
        total,
        truncated: end < total,
        outline,
        outline_capped,
    }
}

/// Renders the human `goal show` text that paging applies to.
///
/// It mirrors the original one-line-per-item output, so a goal under the
/// budget prints exactly what it printed before paging existed.
fn render_goal_text(body: &serde_json::Value) -> String {
    let text = |value: &serde_json::Value, key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let count = |value: &serde_json::Value, key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
    };
    let goal = &body["goal"];
    let revision = goal
        .get("revision")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let mut lines = vec![
        format!(
            "{}  revision {revision}  {}",
            text(goal, "id"),
            text(goal, "title")
        ),
        format!("  intent: {}", text(goal, "intent")),
    ];
    for revision in body["revisions"].as_array().into_iter().flatten() {
        lines.push(format!(
            "  revision {}  {}  by {}",
            revision
                .get("revision")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            text(revision, "status"),
            text(revision, "author")
        ));
    }
    for plan in body["plans"].as_array().into_iter().flatten() {
        lines.push(format!(
            "  plan {}  {} patch(es)",
            text(plan, "title"),
            count(plan, "patches")
        ));
    }
    lines.join("\n")
}

/// Finds markdown headings at the start of a line with their character offsets.
fn markdown_outline(text: &str) -> Vec<OutlineEntry> {
    let mut entries = Vec::new();
    // 1-based like `--offset`, so an outline offset can be passed straight back.
    let mut offset = 1usize;
    for (index, raw) in text.split('\n').enumerate() {
        let line = raw.trim_end();
        let level = line.chars().take_while(|ch| *ch == '#').count();
        if (1..=6).contains(&level) && line.chars().nth(level) == Some(' ') {
            entries.push(OutlineEntry {
                heading: line.trim().to_owned(),
                line: index + 1,
                offset,
            });
        }
        offset += raw.chars().count() + 1;
    }
    entries
}

/// Outlines the top-level keys of a serialized JSON document.
///
/// A JSON goal serializes to one long line, so markdown headings never match;
/// key positions give the model the same "where to page next" hints.
fn json_outline(text: &str, keys: &[&str]) -> Vec<OutlineEntry> {
    keys.iter()
        .filter_map(|key| {
            let needle = format!("\"{key}\"");
            let byte = text.find(&needle)?;
            Some(OutlineEntry {
                heading: (*key).to_owned(),
                line: text[..byte].matches('\n').count() + 1,
                offset: text[..byte].chars().count() + 1,
            })
        })
        .collect()
}

/// Wire shape of one page for `--json`.
fn goal_page_json(page: &GoalPage, goal_id: &str) -> serde_json::Value {
    let next_offset = page
        .truncated
        .then(|| serde_json::json!(page.next_offset()))
        .unwrap_or(serde_json::Value::Null);
    serde_json::json!({
        "goalId": goal_id,
        "offset": page.offset,
        "limit": page.limit,
        "shown": page.shown,
        "fullChars": page.total,
        "truncated": page.truncated,
        "nextOffset": next_offset,
        "content": page.content,
        "outline": page.outline.iter().map(|entry| serde_json::json!({
            "heading": entry.heading,
            "line": entry.line,
            "offset": entry.offset,
        })).collect::<Vec<_>>(),
        "outlineCapped": page.outline_capped,
    })
}

/// Prints the outline with offsets so the next page can be requested exactly.
fn print_goal_outline(page: &GoalPage) {
    if page.outline.is_empty() {
        return;
    }
    println!("  outline:");
    for entry in &page.outline {
        println!(
            "    {}  @ {} (line {})",
            entry.heading, entry.offset, entry.line
        );
    }
    if page.outline_capped {
        println!("    ... outline capped at {GOAL_OUTLINE_MAX} sections");
    }
}

/// Proposes a goal edit from JSON fields or plain goal text.
fn run_goal_propose(
    path: &Path,
    goal_id: Option<String>,
    file: &Path,
    db: Option<PathBuf>,
    json: bool,
) -> Result<()> {
    let (_, root) = schema_target(path)?;
    let text = input::read_file(file, &mut std::io::stdin())?;
    let (title, intent, constraints) = parse_goal_proposal(&text)?;
    let store = open_store(db)?;
    let root = Path::new(&root);
    let goal_id = match goal_id {
        Some(id) => id,
        None => store
            .goal_state(root)?
            .active_goal_id
            .ok_or_else(|| anyhow::anyhow!("no active goal; pass --goal-id"))?,
    };
    let revision = store
        .propose_goal_edit(
            root,
            &goal_id,
            title.as_deref(),
            intent.as_deref(),
            constraints,
            "proposed from the CLI",
        )?
        .ok_or_else(|| anyhow::anyhow!("unknown goal: {goal_id}"))?;
    if json {
        println!("{}", serde_json::to_string(&revision)?);
    } else {
        println!(
            "proposed goal revision {} for {goal_id}; approve it with `fnscope goal approve --goal-id {goal_id} --revision {}`",
            revision.revision, revision.revision
        );
    }
    Ok(())
}

/// Parses a proposal file: JSON fields when present, else plain goal text.
fn parse_goal_proposal(
    text: &str,
) -> Result<(Option<String>, Option<String>, Option<Vec<String>>)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        anyhow::bail!("goal proposal text is empty");
    }
    if trimmed.starts_with('{') {
        let value: serde_json::Value = serde_json::from_str(trimmed)
            .context("goal proposal must be JSON fields or plain text")?;
        let field = |key: &str| {
            value
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let title = field("title");
        let intent = field("intent");
        let constraints = value
            .get("constraints")
            .and_then(serde_json::Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            });
        if title.is_none() && intent.is_none() && constraints.is_none() {
            anyhow::bail!("goal proposal JSON needs at least one of title, intent or constraints");
        }
        return Ok((title, intent, constraints));
    }
    let (title, intent, constraints) = fnscope_model::parse_goal_text(trimmed);
    Ok((
        Some(title),
        Some(intent),
        (!constraints.is_empty()).then_some(constraints),
    ))
}

/// Runs one `fnscope skill` subcommand.
pub fn run_skill(command: SkillCommands) -> Result<()> {
    match command {
        SkillCommands::List { path, db, json } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let tool_mode = defaults().tool_mode.clone();
            // The mode-specific cookbook is surfaced only for the active interface;
            // custom skills and the default planner always stay.
            let skills: Vec<_> = store
                .list_skills(Path::new(&root))?
                .into_iter()
                .filter(|skill| fnscope_model::builtin_skill_in_mode(&skill.id, &tool_mode))
                .collect();
            let state = store.goal_state(Path::new(&root))?;
            let body = serde_json::json!({
                "skills": skills,
                "activeSkillId": state.active_skill_id,
                "toolMode": tool_mode,
            });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else {
                for skill in &skills {
                    let active = if skill.id == state.active_skill_id {
                        " *"
                    } else {
                        ""
                    };
                    let kind = if skill.builtin { "builtin" } else { "custom" };
                    let read_only = if skill.builtin { "  [read-only]" } else { "" };
                    println!(
                        "{}  {}  {}{}{}",
                        skill.id, kind, skill.name, read_only, active
                    );
                }
            }
            Ok(())
        }
        SkillCommands::Import {
            path,
            file,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("reading skill file {}", file.display()))?;
            let (name, description, instructions) = parse_skill_text(&text);
            let store = open_store(db)?;
            let skill = store.create_skill(Path::new(&root), &name, &description, &instructions)?;
            let state = store.set_goal_state(Path::new(&root), None, Some(&skill.id))?;
            let body = serde_json::json!({ "skill": skill, "state": state });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else {
                println!("imported skill {}: {}", skill.name, skill.id);
            }
            Ok(())
        }
        SkillCommands::Get {
            path,
            skill,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let root = Path::new(&root);
            let found = match store.get_skill(root, &skill)? {
                Some(found) => Some(found),
                // A display name is a friendlier selector than the generated id.
                None => store.list_skills(root)?.into_iter().find(|entry| {
                    entry.id == skill || entry.name.eq_ignore_ascii_case(skill.trim())
                }),
            };
            let found = found.ok_or_else(|| anyhow::anyhow!("unknown skill: {skill}"))?;
            if json {
                println!("{}", serde_json::to_string(&found)?);
            } else {
                let kind = if found.builtin { "builtin" } else { "custom" };
                let read_only = if found.builtin { "  [read-only]" } else { "" };
                println!("{}  {}  {}{}", found.id, kind, found.name, read_only);
                if !found.description.is_empty() {
                    println!("  description: {}", found.description);
                }
                println!("{}", found.instructions);
            }
            Ok(())
        }
    }
}

/// Parses skill import text: JSON `{name,description,instructions}` or plain text
/// whose first non-empty line is the name and the rest is the instructions.
fn parse_skill_text(text: &str) -> (String, String, String) {
    let trimmed = text.trim();
    if trimmed.starts_with('{') {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
            let name = value
                .get("name")
                .and_then(|item| item.as_str())
                .unwrap_or("")
                .to_owned();
            let description = value
                .get("description")
                .and_then(|item| item.as_str())
                .unwrap_or("")
                .to_owned();
            let instructions = value
                .get("instructions")
                .and_then(|item| item.as_str())
                .unwrap_or("")
                .to_owned();
            if !name.trim().is_empty() && !instructions.trim().is_empty() {
                return (name, description, instructions);
            }
        }
    }
    let mut lines = trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    let name = lines.next().unwrap_or("").to_owned();
    let rest = lines.collect::<Vec<_>>().join("\n");
    let instructions = if rest.trim().is_empty() {
        name.clone()
    } else {
        rest
    };
    (name, String::new(), instructions)
}

/// Runs one `fnscope type` read-only subcommand.
pub fn run_type(command: TypeCommands) -> Result<()> {
    match command {
        TypeCommands::List { path, db, json } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let types = store.list_types(Path::new(&root))?;
            let body = serde_json::json!({ "types": types });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else if types.is_empty() {
                println!("no types");
            } else {
                for definition in &types {
                    println!(
                        "{}  {}  {}",
                        definition.id, definition.kind, definition.name
                    );
                }
            }
            Ok(())
        }
        TypeCommands::Show {
            path,
            type_id,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let definition = store
                .get_type(Path::new(&root), &type_id)?
                .ok_or_else(|| anyhow::anyhow!("unknown type: {type_id}"))?;
            if json {
                println!("{}", serde_json::to_string(&definition)?);
            } else {
                println!(
                    "{}  {}  {}",
                    definition.id, definition.kind, definition.name
                );
                if let Some(description) = &definition.description {
                    println!("  description: {description}");
                }
                for field in &definition.fields {
                    let flag = if field.required {
                        "required"
                    } else {
                        "optional"
                    };
                    println!("  {}: {} ({flag})", field.name, field.field_type);
                }
                if !definition.definition.trim().is_empty() {
                    println!("  definition: {}", definition.definition.trim());
                }
            }
            Ok(())
        }
    }
}

/// Runs one `fnscope annotation` read-only subcommand.
pub fn run_annotation(command: AnnotationCommands) -> Result<()> {
    match command {
        AnnotationCommands::List {
            path,
            status,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let annotations = store.list_annotations(Path::new(&root), Some(&status))?;
            let counts = store.annotation_counts(Path::new(&root))?;
            let body = serde_json::json!({ "annotations": annotations, "counts": counts });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else {
                if matches!(status.as_str(), "active" | "open" | "stale") {
                    println!(
                        "showing {} of {} open, {} stale",
                        annotations.len(),
                        counts.open + counts.stale,
                        counts.stale
                    );
                } else {
                    println!(
                        "{} annotation(s) · {} open · {} stale · {} resolved · {} dismissed",
                        annotations.len(),
                        counts.open,
                        counts.stale,
                        counts.resolved,
                        counts.dismissed
                    );
                }
                for annotation in &annotations {
                    println!(
                        "{}  [{}]  {}  ({}:{})",
                        annotation.id,
                        annotation.status,
                        annotation.title,
                        annotation.target_kind,
                        annotation.target_id
                    );
                }
            }
            Ok(())
        }
        AnnotationCommands::Show {
            path,
            annotation_id,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let detail = store
                .annotation_detail(Path::new(&root), &annotation_id)?
                .ok_or_else(|| anyhow::anyhow!("unknown annotation: {annotation_id}"))?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&serde_json::json!({
                        "annotation": detail.annotation,
                        "replies": detail.replies,
                    }))?
                );
            } else {
                println!(
                    "{}  [{}]  {}  ({}:{})",
                    detail.annotation.id,
                    detail.annotation.status,
                    detail.annotation.title,
                    detail.annotation.target_kind,
                    detail.annotation.target_id
                );
                println!("  {}", detail.annotation.body);
                for reply in &detail.replies {
                    println!("  - {} [{}]: {}", reply.author, reply.status, reply.body);
                }
            }
            Ok(())
        }
        AnnotationCommands::Reply {
            path,
            annotation_id,
            body,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            // The CLI acts as the assistant: agents may only add planned proposals.
            let reply = store.add_annotation_reply(
                Path::new(&root),
                &annotation_id,
                "agent",
                &body,
                "planned",
                None,
            )?;
            if json {
                println!("{}", serde_json::to_string(&reply)?);
            } else {
                println!("replied to {annotation_id}: {}", reply.id);
            }
            Ok(())
        }
        AnnotationCommands::Progress {
            path,
            annotation_id,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let root = Path::new(&root);
            let annotation = store
                .get_annotation(root, &annotation_id)?
                .ok_or_else(|| anyhow::anyhow!("unknown annotation: {annotation_id}"))?;
            if matches!(annotation.status.as_str(), "resolved" | "dismissed") {
                anyhow::bail!("annotation is not active: {annotation_id}");
            }
            let updated = store
                .set_annotation_status(root, &annotation_id, "in_progress", None)?
                .ok_or_else(|| anyhow::anyhow!("unknown annotation: {annotation_id}"))?;
            if json {
                println!("{}", serde_json::to_string(&updated)?);
            } else {
                println!("annotation {annotation_id} is in progress");
            }
            Ok(())
        }
    }
}

/// Runs one `fnscope change` read-only subcommand.
pub fn run_change(command: ChangeCommands) -> Result<()> {
    match command {
        ChangeCommands::List {
            path,
            status,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let blueprints = store.list_change_blueprints(Path::new(&root), Some(&status))?;
            let counts = store.change_blueprint_counts(Path::new(&root))?;
            let body = serde_json::json!({ "changeBlueprints": blueprints, "counts": counts });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else {
                for blueprint in &blueprints {
                    println!(
                        "{}  [{}]  {}  ({} patch(es))",
                        blueprint.id,
                        blueprint.status,
                        blueprint.title,
                        blueprint.patches.len()
                    );
                }
            }
            Ok(())
        }
        ChangeCommands::Show {
            path,
            change_id,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let blueprint = store
                .get_change_blueprint(Path::new(&root), &change_id)?
                .ok_or_else(|| anyhow::anyhow!("unknown change blueprint: {change_id}"))?;
            if json {
                println!("{}", serde_json::to_string(&blueprint)?);
            } else {
                println!(
                    "{}  [{}]  {}",
                    blueprint.id, blueprint.status, blueprint.title
                );
                for patch in &blueprint.patches {
                    println!(
                        "  {}  [{}]  {}  base={}",
                        patch.id, patch.status, patch.file_path, patch.base_hash
                    );
                }
            }
            Ok(())
        }
    }
}

/// Runs one `fnscope plan` subcommand.
pub fn run_plan(command: PlanCommands) -> Result<()> {
    match command {
        PlanCommands::List {
            path,
            goal_id,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let root = Path::new(&root);
            let plans = match goal_id {
                Some(goal_id) => store.plans_for_goal(root, &goal_id)?,
                None => store.list_plans(root)?,
            };
            let body = serde_json::json!({ "plans": plans });
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else if plans.is_empty() {
                println!("no plans");
            } else {
                for plan in &plans {
                    println!(
                        "{}  {} ({} patch(es), skill {})",
                        plan.id,
                        plan.title,
                        plan.patches.len(),
                        plan.skill_id
                    );
                    for (index, patch) in plan.patches.iter().enumerate() {
                        println!(
                            "  {}. [{}] {} — {}",
                            index + 1,
                            patch.status,
                            patch.title,
                            patch.summary
                        );
                    }
                }
            }
            Ok(())
        }
        PlanCommands::Get {
            path,
            plan_id,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let plan = store
                .get_plan(Path::new(&root), &plan_id)?
                .ok_or_else(|| anyhow::anyhow!("unknown plan: {plan_id}"))?;
            print_plan(&plan, json)
        }
        PlanCommands::Upsert {
            path,
            file,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let text = input::read_file(&file, &mut std::io::stdin())?;
            let plan: fnscope_model::PlanRecord =
                serde_json::from_str(&text).context("plan body must be a JSON PlanRecord")?;
            let store = open_store(db)?;
            let saved = store.save_plan(Path::new(&root), &plan)?;
            print_plan(&saved, json)
        }
        PlanCommands::Delete {
            path,
            plan_id,
            db,
            json,
        } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            if !store.delete_plan(Path::new(&root), &plan_id)? {
                anyhow::bail!("unknown plan: {plan_id}");
            }
            if json {
                println!("{}", serde_json::json!({ "ok": true, "deleted": plan_id }));
            } else {
                println!("deleted plan {plan_id}");
            }
            Ok(())
        }
    }
}

/// Prints one plan as JSON or as a patch list.
fn print_plan(plan: &fnscope_model::PlanRecord, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(plan)?);
        return Ok(());
    }
    println!(
        "{}  {}  ({} patch(es))",
        plan.id,
        plan.title,
        plan.patches.len()
    );
    println!(
        "  goal: {}  revision {}  skill {}",
        plan.goal_id, plan.goal_revision, plan.skill_id
    );
    if !plan.summary.is_empty() {
        println!("  summary: {}", plan.summary);
    }
    for (index, patch) in plan.patches.iter().enumerate() {
        println!(
            "  {}. [{}] {} — {}",
            index + 1,
            patch.status,
            patch.title,
            patch.summary
        );
    }
    Ok(())
}

/// Resolves a project folder to its deterministic scope id and canonical root.
fn draft_target(path: &Path) -> Result<(String, String)> {
    schema_target(path)
}

/// Reads a draft body from inline JSON, `@file` or stdin (`-`).
fn read_draft_body(spec: &str) -> Result<DraftFnRecord> {
    let text = if spec == "-" {
        let mut text = String::new();
        use std::io::Read;
        std::io::stdin()
            .read_to_string(&mut text)
            .context("reading the draft body from stdin")?;
        text
    } else if let Some(file) = spec.strip_prefix('@') {
        std::fs::read_to_string(file).with_context(|| format!("reading draft body {file}"))?
    } else {
        spec.to_owned()
    };
    let draft: DraftFnRecord =
        serde_json::from_str(&text).context("draft body must be a JSON DraftFnRecord")?;
    Ok(draft.normalized())
}

/// Lists drafts from the active server, falling back to the local store.
fn run_draft_list(path: &Path, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = draft_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/drafts"),
            None,
        ) {
            Ok((200, body)) => return print_draft_list(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("draft list returned HTTP {status}: {}", schema_error(&body));
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let drafts = store.list_drafts(Path::new(&root))?;
    print_draft_list(&serde_json::json!({ "drafts": drafts }), json)
}

/// Creates a draft through the active server, falling back to the local store.
fn run_draft_create(path: &Path, spec: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = draft_target(path)?;
    let mut draft = read_draft_body(spec)?;
    draft.ensure_ids();
    draft.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&draft)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/drafts"),
            Some(&payload),
        ) {
            Ok((201, body)) | Ok((200, body)) => return print_draft_saved(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "draft create returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let body = match store.create_draft(Path::new(&root), &draft)? {
        CreateDraftOutcome::Created(draft) => serde_json::json!({ "draft": draft }),
        CreateDraftOutcome::Duplicate => {
            anyhow::bail!("draft id {} already exists", draft.id)
        }
    };
    if let Some(server) = &active {
        let _ = active_server::refresh_remote(server.port);
    }
    print_draft_saved(&body, json)
}

/// Reads one draft from the active server, falling back to the local store.
fn run_draft_get(path: &Path, fn_id: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = draft_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/drafts"),
            None,
        ) {
            Ok((200, body)) => {
                let found = body
                    .get("drafts")
                    .and_then(|drafts| drafts.as_array())
                    .and_then(|drafts| {
                        drafts
                            .iter()
                            .find(|draft| draft.get("id").and_then(|id| id.as_str()) == Some(fn_id))
                    })
                    .cloned();
                let Some(draft) = found else {
                    anyhow::bail!("draft not found: {fn_id}")
                };
                return print_draft(&draft, json);
            }
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("draft get returned HTTP {status}: {}", schema_error(&body));
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let Some(draft) = store.get_draft(Path::new(&root), fn_id)? else {
        anyhow::bail!("draft not found: {fn_id}");
    };
    print_draft(&serde_json::to_value(draft)?, json)
}

/// Replaces a draft through the active server, falling back to the local store.
fn run_draft_update(path: &Path, spec: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = draft_target(path)?;
    let mut draft = read_draft_body(spec)?;
    if draft.id.is_empty() {
        anyhow::bail!("draft update body must include its id");
    }
    draft.ensure_ids();
    draft.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&draft)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "PUT",
            &format!("/api/scopes/{scope_id}/drafts/{}", draft.id),
            Some(&payload),
        ) {
            Ok((200, body)) => return print_draft_saved(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "draft update returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    if store.get_draft(Path::new(&root), &draft.id)?.is_none() {
        anyhow::bail!("draft not found: {}", draft.id);
    }
    let updated = store.upsert_draft(Path::new(&root), &draft)?;
    if let Some(server) = &active {
        let _ = active_server::refresh_remote(server.port);
    }
    print_draft_saved(&serde_json::json!({ "draft": updated }), json)
}

/// Deletes one draft through the active server, falling back to the local store.
fn run_draft_delete(path: &Path, fn_id: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = draft_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "DELETE",
            &format!("/api/scopes/{scope_id}/drafts/{fn_id}"),
            None,
        ) {
            Ok((200, body)) => return print_draft_deleted(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "draft delete returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let body = match store.delete_draft(Path::new(&root), fn_id)? {
        DeleteDraftOutcome::Deleted(draft) => {
            serde_json::json!({ "ok": true, "deleted": draft.id })
        }
        DeleteDraftOutcome::NotFound => anyhow::bail!("draft not found: {fn_id}"),
    };
    if let Some(server) = &active {
        let _ = active_server::refresh_remote(server.port);
    }
    print_draft_deleted(&body, json)
}

/// Prints a draft list result as JSON or one labelled row per draft.
fn print_draft_list(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let drafts = body
        .get("drafts")
        .and_then(|drafts| drafts.as_array())
        .cloned()
        .unwrap_or_default();
    if drafts.is_empty() {
        println!("no drafts");
        return Ok(());
    }
    for draft in drafts {
        let text = |key: &str| {
            draft
                .get(key)
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_owned()
        };
        let count = |key: &str| {
            draft
                .get(key)
                .and_then(|value| value.as_array())
                .map(Vec::len)
                .unwrap_or(0)
        };
        println!(
            "{:<20} {:<16} {:<10} {} inputs  {} steps  {} edges",
            text("name"),
            text("id"),
            text("kind"),
            count("inputs"),
            count("steps"),
            count("edges")
        );
    }
    Ok(())
}

/// Prints one draft as JSON or as labelled input, step and edge rows.
fn print_draft(draft: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(draft)?);
        return Ok(());
    }
    let text = |value: &serde_json::Value, key: &str| {
        value
            .get(key)
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_owned()
    };
    println!(
        "draft {} ({}) [{}]",
        text(draft, "name"),
        text(draft, "id"),
        text(draft, "kind")
    );
    if let Some(module) = draft.get("module").and_then(|value| value.as_str()) {
        println!("  module: {module}");
    }
    if let Some(description) = draft.get("description").and_then(|value| value.as_str()) {
        println!("  description: {description}");
    }
    for input in draft
        .get("inputs")
        .and_then(|inputs| inputs.as_array())
        .into_iter()
        .flatten()
    {
        let required = if input.get("required").and_then(|value| value.as_bool()) == Some(true) {
            "required"
        } else {
            "optional"
        };
        println!(
            "  input {:<12} {:<10} {required}",
            text(input, "name"),
            text(input, "fieldType")
        );
    }
    for (index, step) in draft
        .get("steps")
        .and_then(|steps| steps.as_array())
        .into_iter()
        .flatten()
        .enumerate()
    {
        println!("  step {}: {}", index + 1, text(step, "title"));
    }
    let returns = text(draft, "returns");
    if !returns.is_empty() {
        println!("  returns: {returns}");
    }
    for edge in draft
        .get("edges")
        .and_then(|edges| edges.as_array())
        .into_iter()
        .flatten()
    {
        println!(
            "  edge {} -> {}",
            text(edge, "kind"),
            text(edge, "targetSchemaId")
        );
    }
    Ok(())
}

/// Prints a create/update result as JSON or a short confirmation.
fn print_draft_saved(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let draft = &body["draft"];
    let count = |key: &str| {
        draft
            .get(key)
            .and_then(|value| value.as_array())
            .map(Vec::len)
            .unwrap_or(0)
    };
    println!(
        "saved draft {} (fnId: {})",
        draft
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or(""),
        draft
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or("")
    );
    println!(
        "  inputs: {}   steps: {}   edges: {}",
        count("inputs"),
        count("steps"),
        count("edges")
    );
    Ok(())
}

/// Prints a delete result as JSON or a short confirmation.
fn print_draft_deleted(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    println!(
        "deleted draft {}",
        body.get("deleted")
            .and_then(|value| value.as_str())
            .unwrap_or("")
    );
    Ok(())
}

/// Resolves a project folder to its deterministic scope id and canonical root.
fn schema_target(path: &Path) -> Result<(String, String)> {
    let path = scoped_project_path(path)?;
    let absolute = std::path::absolute(&path).unwrap_or_else(|_| path.to_path_buf());
    let root = fnscope_store::canonical_root(&absolute)
        .with_context(|| format!("project folder {} is not readable", path.display()))?;
    let scope_id = fnscope_server::scope_id_for_root(&root);
    Ok((scope_id, root))
}

/// Maps `FNSCOPE_SCOPE`'s value to a project root when it names a scope, not a folder.
///
/// `--path` carries the environment default through clap, so a scope id arrives
/// as a path; the store is the only authority that can translate it back to a
/// directory. An explicit `--path` that differs from the env value is untouched.
fn scoped_project_path(path: &Path) -> Result<PathBuf> {
    if path.is_dir() {
        return Ok(path.to_path_buf());
    }
    let Some(scope) = defaults().scope.as_deref() else {
        return Ok(path.to_path_buf());
    };
    if path != Path::new(scope) {
        return Ok(path.to_path_buf());
    }
    let projects = open_store(None)?.list_projects()?;
    match project_root_for_scope(scope, &projects) {
        Some(root) => Ok(root),
        None => anyhow::bail!(
            "FNSCOPE_SCOPE names unknown scope {scope:?}; pass --path or scan that project first"
        ),
    }
}

/// Finds the stored project root for a scope id (or its display label).
fn project_root_for_scope(scope: &str, projects: &[ProjectSummary]) -> Option<PathBuf> {
    projects
        .iter()
        .find(|project| {
            fnscope_server::scope_id_for_root(&project.root) == scope || project.label == scope
        })
        .map(|project| PathBuf::from(&project.root))
}

/// Reads a schema body from inline JSON, `@file` or stdin (`-`).
fn read_schema_body(spec: &str) -> Result<SchemaRecord> {
    let text = if spec == "-" {
        let mut text = String::new();
        use std::io::Read;
        std::io::stdin()
            .read_to_string(&mut text)
            .context("reading the schema body from stdin")?;
        text
    } else if let Some(file) = spec.strip_prefix('@') {
        std::fs::read_to_string(file).with_context(|| format!("reading schema body {file}"))?
    } else {
        spec.to_owned()
    };
    let schema: SchemaRecord =
        serde_json::from_str(&text).context("schema body must be a JSON SchemaRecord")?;
    Ok(schema.normalized())
}

/// Reports whether a failed status means the route is absent on an older server.
///
/// A 404 on a scope the live server lists is an absent route; a 404 on a scope the
/// server does not list is a real unknown-scope answer and must be surfaced.
fn route_missing(server: &ActiveServer, scope_id: &str, status: u16) -> bool {
    match status {
        405 => true,
        404 => active_server::scope_exists(server.port, scope_id) != Some(false),
        _ => false,
    }
}

/// Turns a server error body into a readable message, including delete referrers.
fn schema_error(value: &serde_json::Value) -> String {
    let mut text = value
        .get("error")
        .and_then(|error| error.as_str())
        .unwrap_or("schema request failed")
        .to_owned();
    let names: Vec<String> = value
        .get("referrers")
        .and_then(|referrers| referrers.as_array())
        .map(|referrers| {
            referrers
                .iter()
                .filter_map(|referrer| {
                    let name = referrer.get("name").and_then(|name| name.as_str())?;
                    let relations = referrer
                        .get("relationIds")
                        .and_then(|ids| ids.as_array())
                        .map(|ids| {
                            ids.iter()
                                .filter_map(|id| id.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    Some(format!("{name} ({relations})"))
                })
                .collect()
        })
        .unwrap_or_default();
    if !names.is_empty() {
        text.push_str(&format!(" (referenced by {})", names.join(", ")));
    }
    text
}

/// Lists schemas from the active server, falling back to the local store.
fn run_schema_list(path: &Path, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/schemas"),
            None,
        ) {
            Ok((200, body)) => return print_schema_list(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema list returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let schemas = store.list_schemas(Path::new(&root))?;
    print_schema_list(&serde_json::json!({ "ok": true, "schemas": schemas }), json)
}

/// Lists function-to-schema links from the active server, falling back to the local store.
fn run_schema_links(path: &Path, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/schema-links"),
            None,
        ) {
            Ok((200, body)) => return print_schema_links(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema links returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let links = store.schema_links(Path::new(&root))?;
    print_schema_links(&serde_json::json!({ "links": links }), json)
}

/// Prints the link list as JSON or one `fnId -> schemaId (kind)` line per pair.
fn print_schema_links(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let links = body
        .get("links")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    if links.is_empty() {
        println!("no schema links");
        return Ok(());
    }
    for link in &links {
        let fn_id = link
            .get("fnId")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let schema_id = link
            .get("schemaId")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let kind = link
            .get("kind")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        println!("{fn_id} -> {schema_id} ({kind})");
    }
    Ok(())
}

/// Creates a schema through the active server, falling back to the local store.
fn run_schema_create(path: &Path, spec: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let mut schema = read_schema_body(spec)?;
    schema.ensure_ids();
    schema.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&schema)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "POST",
            &format!("/api/scopes/{scope_id}/schemas"),
            Some(&payload),
        ) {
            Ok((200, body)) => return print_schema_created(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema create returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let body = match store.create_schema(Path::new(&root), &schema)? {
        CreateSchemaOutcome::Created(schema) => {
            serde_json::json!({ "ok": true, "schema": schema })
        }
        CreateSchemaOutcome::Duplicate => {
            anyhow::bail!("schema id {} already exists", schema.id)
        }
    };
    if let Some(server) = &active {
        let _ = active_server::refresh_remote(server.port);
    }
    print_schema_created(&body, json)
}

/// Reads one schema from the active server, falling back to the local store.
fn run_schema_get(path: &Path, schema_id: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "GET",
            &format!("/api/scopes/{scope_id}/schemas"),
            None,
        ) {
            Ok((200, body)) => {
                let found = body
                    .get("schemas")
                    .and_then(|schemas| schemas.as_array())
                    .and_then(|schemas| {
                        schemas.iter().find(|schema| {
                            schema.get("id").and_then(|id| id.as_str()) == Some(schema_id)
                        })
                    })
                    .cloned();
                let Some(schema) = found else {
                    anyhow::bail!("schema not found: {schema_id}")
                };
                return print_schema(&schema, json);
            }
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!("schema get returned HTTP {status}: {}", schema_error(&body));
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let Some(schema) = store.get_schema(Path::new(&root), schema_id)? else {
        anyhow::bail!("schema not found: {schema_id}");
    };
    print_schema(&serde_json::to_value(schema)?, json)
}

/// Replaces a schema through the active server, falling back to the local store.
fn run_schema_update(path: &Path, spec: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let mut schema = read_schema_body(spec)?;
    if schema.id.is_empty() {
        anyhow::bail!("schema update body must include its id");
    }
    schema.ensure_ids();
    schema.validate().map_err(anyhow::Error::msg)?;
    let payload = serde_json::to_value(&schema)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "PUT",
            &format!("/api/scopes/{scope_id}/schemas/{}", schema.id),
            Some(&payload),
        ) {
            Ok((200, body)) => return print_schema_created(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema update returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    if store.get_schema(Path::new(&root), &schema.id)?.is_none() {
        anyhow::bail!("schema not found: {}", schema.id);
    }
    let updated = store.upsert_schema(Path::new(&root), &schema)?;
    if let Some(server) = &active {
        let _ = active_server::refresh_remote(server.port);
    }
    print_schema_created(&serde_json::json!({ "ok": true, "schema": updated }), json)
}

/// Deletes one schema through the active server, falling back to the local store.
fn run_schema_delete(path: &Path, schema_id: &str, db: Option<PathBuf>, json: bool) -> Result<()> {
    let (scope_id, root) = schema_target(path)?;
    let active = active_server::resolve(db.as_deref());
    if let Some(server) = &active {
        match active_server::scoped_request(
            server.port,
            "DELETE",
            &format!("/api/scopes/{scope_id}/schemas/{schema_id}"),
            None,
        ) {
            Ok((200, body)) => return print_schema_deleted(&body, json),
            Ok((status, body)) if !route_missing(server, &scope_id, status) => {
                anyhow::bail!(
                    "schema delete returned HTTP {status}: {}",
                    schema_error(&body)
                );
            }
            _ => {}
        }
    }
    let store = open_store(db)?;
    let body = match store.delete_schema(Path::new(&root), schema_id)? {
        DeleteSchemaOutcome::Deleted(schema) => {
            serde_json::json!({ "ok": true, "deleted": schema.id })
        }
        DeleteSchemaOutcome::NotFound => anyhow::bail!("schema not found: {schema_id}"),
        DeleteSchemaOutcome::Referenced { schemas, drafts } => {
            let mut names: Vec<String> = schemas
                .iter()
                .map(|referrer| format!("{} ({})", referrer.name, referrer.relation_ids.join(", ")))
                .collect();
            names.extend(
                drafts.iter().map(|referrer| {
                    format!("{} ({})", referrer.name, referrer.edge_ids.join(", "))
                }),
            );
            anyhow::bail!("schema is referenced by {}", names.join(", "))
        }
    };
    if let Some(server) = &active {
        let _ = active_server::refresh_remote(server.port);
    }
    print_schema_deleted(&body, json)
}

/// Prints a list result as JSON or one labelled row per schema.
fn print_schema_list(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let schemas = body
        .get("schemas")
        .and_then(|schemas| schemas.as_array())
        .cloned()
        .unwrap_or_default();
    if schemas.is_empty() {
        println!("no schemas");
        return Ok(());
    }
    for schema in schemas {
        let text = |key: &str| {
            schema
                .get(key)
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_owned()
        };
        let fields = schema
            .get("fields")
            .and_then(|fields| fields.as_array())
            .map(Vec::len)
            .unwrap_or(0);
        let relations = schema
            .get("relations")
            .and_then(|relations| relations.as_array())
            .map(Vec::len)
            .unwrap_or(0);
        println!(
            "{:<20} {:<16} {fields} fields  {relations} relations",
            text("name"),
            text("id")
        );
    }
    Ok(())
}

/// Prints one schema as JSON or as labelled field and relation rows.
fn print_schema(schema: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(schema)?);
        return Ok(());
    }
    let text = |value: &serde_json::Value, key: &str| {
        value
            .get(key)
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_owned()
    };
    println!("schema {} ({})", text(schema, "name"), text(schema, "id"));
    if let Some(description) = schema.get("description").and_then(|value| value.as_str()) {
        println!("  description: {description}");
    }
    for field in schema
        .get("fields")
        .and_then(|fields| fields.as_array())
        .into_iter()
        .flatten()
    {
        let required = if field.get("required").and_then(|value| value.as_bool()) == Some(true) {
            "required"
        } else {
            "optional"
        };
        println!(
            "  {:<12} {:<10} {required}",
            text(field, "name"),
            text(field, "fieldType")
        );
        if let Some(constraints) = field
            .get("constraints")
            .and_then(|value| value.as_object())
            .filter(|constraints| !constraints.is_empty())
        {
            let encoded = serde_json::to_string(constraints).unwrap_or_default();
            println!("    constraints: {encoded}");
        }
    }
    for relation in schema
        .get("relations")
        .and_then(|relations| relations.as_array())
        .into_iter()
        .flatten()
    {
        println!(
            "  {} -> {}",
            text(relation, "kind"),
            text(relation, "targetSchemaId")
        );
    }
    Ok(())
}

/// Prints a create/update result as JSON or a short confirmation.
fn print_schema_created(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    let schema = &body["schema"];
    let fields = schema
        .get("fields")
        .and_then(|fields| fields.as_array())
        .map(Vec::len)
        .unwrap_or(0);
    let relations = schema
        .get("relations")
        .and_then(|relations| relations.as_array())
        .map(Vec::len)
        .unwrap_or(0);
    println!(
        "saved schema {} (schemaId: {})",
        schema
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or(""),
        schema
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or("")
    );
    println!("  fields: {fields}   relations: {relations}");
    Ok(())
}

/// Prints a delete result as JSON or a short confirmation.
fn print_schema_deleted(body: &serde_json::Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(body)?);
        return Ok(());
    }
    println!(
        "deleted schema {}",
        body.get("deleted")
            .and_then(|value| value.as_str())
            .unwrap_or("")
    );
    Ok(())
}

/// Serves the workspace over MCP on stdio, reusing an active server when one exists.
///
/// When no server is healthy it starts a stored-mode workspace (empty allowed) and
/// shuts it down after the stdio loop ends; stdout carries only protocol frames.
pub async fn run_mcp(
    db: Option<PathBuf>,
    scope: Option<String>,
    port: u16,
    host: String,
) -> Result<()> {
    let bind: SocketAddr = format!("{host}:{port}").parse()?;
    let db = with_env_db(db);
    let active = active_server::resolve(db.as_deref());
    let store = Store::open(db.unwrap_or_else(fnscope_store::default_path))?;

    if let Some(server) = active {
        // Join the running server: never bind a second listener.
        eprintln!("fnscope mcp: joined active server on port {}", server.port);
        let handle = tokio::task::spawn_blocking(move || mcp::serve(store, Some(server), scope));
        handle.await?;
        return Ok(());
    }

    let config = fnscope_server::stored_workspace_config(
        &store,
        bind,
        fnscope_server::InvokeMode::Simulate,
    )?;
    let server = fnscope_server::WorkspaceServer::start(config).await?;
    eprintln!("fnscope mcp UI on http://{}", server.addr());
    // Treat the server we just started as the active one so every tool goes through
    // its routes and a create refreshes the registry the UI reads.
    let started = fnscope_store::ActiveServer {
        port: server.addr().port(),
        pid: std::process::id(),
        db: Some(store.path().to_path_buf()),
    };
    let handle = tokio::task::spawn_blocking(move || mcp::serve(store, Some(started), scope));
    handle.await?;
    server.shutdown().await;
    Ok(())
}

/// File-backed scan helper retained for the workspace plan tests.
#[cfg(test)]
fn scan_plan(
    plan: &workspace::WorkspacePlan,
    out_root: &Path,
    enrich: bool,
    model: Option<&str>,
) -> Result<()> {
    let ai = ai_settings::defaults();
    for scope in &plan.scopes {
        println!(
            "scope {}: scanning {}",
            scope.id,
            scope.scan_options.target_dir.display()
        );
        scan_and_write_using(
            &scope.scan_options,
            &scope.out_dir,
            out_root,
            enrich,
            model,
            &ai,
        )?;
    }
    Ok(())
}

/// Applies non-empty CLI glob overrides on top of the scanner defaults.
fn build_options(target_dir: PathBuf, include: Vec<String>, exclude: Vec<String>) -> ScanOptions {
    let mut options = ScanOptions {
        target_dir,
        ..Default::default()
    };
    if !include.is_empty() {
        options.includes = include;
    }
    if !exclude.is_empty() {
        options.excludes = exclude;
    }
    options
}

/// Writes one manifest while keeping the enrichment cache in `cache_dir`.
#[cfg(test)]
fn scan_and_write_using(
    options: &ScanOptions,
    out_dir: &Path,
    cache_dir: &Path,
    enrich: bool,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<PathBuf> {
    let (mut graph, report) =
        fnscope_core::scan(options, out_dir, chrono::Utc::now().to_rfc3339())?;
    println!(
        "scanned {} functions in {} files",
        report.function_count, report.file_count
    );

    if enrich {
        let enricher = build_enricher(cache_dir, model, ai)?;
        let report = enricher.enrich(&mut graph)?;
        println!(
            "enrich: {} cache hits, {} misses, {} API calls",
            report.cache_hits, report.cache_misses, report.api_calls
        );
    }

    Ok(fnscope_core::write_manifest(&graph, out_dir)?)
}

/// Selects the enricher, forwarding an explicit model or falling back offline.
fn build_enricher(
    out_dir: &Path,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<Box<dyn Enricher>> {
    let cache = Box::new(FileCache::new(out_dir.join("enrich-cache.json")));
    build_cached_enricher(cache, model, ai)
}

/// Builds an enricher from the browser/environment settings and a cache backend.
fn build_cached_enricher(
    cache: Box<dyn EnrichCacheStore>,
    model: Option<&str>,
    ai: &AiSettings,
) -> Result<Box<dyn Enricher>> {
    let model_name = model.map(str::to_owned).unwrap_or_else(|| ai.model.clone());
    if !ai.configured() {
        if model.is_some() {
            return Err(missing_api_key_error(&model_name));
        }
        eprintln!(
            "warning: --enrich needs an AI provider; set one in the browser AI setup \
             or with OPENAI_API_KEY/GEMINI_API_KEY/ANTHROPIC_API_KEY; using deterministic fallbacks"
        );
        return Ok(Box::new(NoopEnricher));
    }
    let api_key = ai
        .request_key()
        .ok_or_else(|| missing_api_key_error(&model_name))?;
    Ok(Box::new(CachedEnricher::with_cache_and_provider(
        cache,
        ai.base_url.clone(),
        model_name,
        api_key,
    )))
}

/// Builds the readable error shown when an explicit model has no provider key.
fn missing_api_key_error(name: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "--model {name} needs an AI provider; set the URL and key in the browser AI setup, \
         or set OPENAI_API_KEY/GEMINI_API_KEY/ANTHROPIC_API_KEY, or drop --model to use \
         deterministic fallbacks"
    )
}

#[tokio::main]
async fn main() -> Result<()> {
    // Resolve FNSCOPE_* once; every command reads the same snapshot afterwards.
    let _ = defaults();
    let cli = Cli::parse();

    let command = cli.resolved_command();

    match command {
        Commands::Scan {
            target_dir,
            out,
            db,
            enrich,
            model,
            include,
            exclude,
        } => run_scan(target_dir, out, db, enrich, model, include, exclude),
        Commands::Open {
            target_dir,
            port,
            host,
            no_watch,
            invoke,
            enrich,
            model,
            workspace,
            scope,
            default_scope,
            db,
        } => {
            let selection = WorkspaceSelection::from_sources(
                workspace,
                scope,
                default_scope,
                std::env::var("FNSCOPE_WORKSPACE").ok(),
                std::env::var("FNSCOPE_SCOPE").ok(),
            )?;
            run_open(
                target_dir, port, host, no_watch, invoke, enrich, model, selection, db,
            )
            .await
        }
        Commands::Projects { db } => run_projects(db),
        Commands::Forget { target_dir, db } => run_forget(target_dir, db),
        Commands::Snapshot { path, db, json } => run_snapshot(path, db, json),
        Commands::Create {
            path,
            name,
            language,
            framework,
            database,
            notes,
            db,
            json,
        } => run_create(path, name, language, framework, database, notes, db, json),
        Commands::Env { json } => run_env(json),
        Commands::Check { path, db, json } => run_check(&path, db, json),
        Commands::Generate {
            path,
            dry_run,
            overwrite,
            db,
            json,
        } => run_generate(&path, dry_run, overwrite, db, json),
        Commands::Mcp {
            db,
            scope,
            port,
            host,
        } => run_mcp(db, scope.or_else(|| defaults().scope.clone()), port, host).await,
        Commands::Schema { command } => run_schema(command),
        Commands::Draft { command } => run_draft(command),
        Commands::Goal { command } => run_goal(command),
        Commands::Skill { command } => run_skill(command),
        Commands::Plan { command } => run_plan(command),
        Commands::Type { command } => run_type(command),
        Commands::Annotation { command } => run_annotation(command),
        Commands::Change { command } => run_change(command),
        Commands::Tool { command } => tool::run(command),
        Commands::Code {
            script,
            json,
            language,
            scope,
            server,
            db,
        } => code::run(script, json, language, scope, server, db),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::BTreeSet,
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use fnscope_server::InvokeMode;
    use fnscope_store::ProjectSummary;

    use crate::launch::{browser_url, project_names, stored_workspace_config};

    /// A uniquely named temp directory that cleans itself up.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "fnscope-cli-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Returns the committed workspace fixture config.
    fn fixture_config() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/workspace/fnscope.workspace.json")
    }

    /// Loads the fixture plan into a temp output root.
    fn fixture_plan(out: &Path) -> workspace::WorkspacePlan {
        workspace::load_plan(
            &WorkspaceSelection {
                config: Some(fixture_config()),
                ..Default::default()
            },
            out,
            "127.0.0.1:4310".parse().expect("valid address"),
            InvokeMode::Simulate,
        )
        .expect("fixture plan")
    }

    #[test]
    fn missing_api_key_error_names_model_and_every_provider_key() {
        let message = format!("{}", missing_api_key_error("gpt-4o-mini"));
        assert!(message.contains("gpt-4o-mini"));
        assert!(message.contains("OPENAI_API_KEY"));
        assert!(message.contains("GEMINI_API_KEY"));
        assert!(message.contains("ANTHROPIC_API_KEY"));
    }

    #[test]
    fn two_scope_fixture_scan_writes_isolated_manifests() {
        let out = TestDir::new("two-scope-scan");
        let plan = fixture_plan(out.path());
        assert_eq!(plan.default_scope, "alpha");
        scan_plan(&plan, out.path(), false, None).expect("both scopes scan");

        let alpha_path = out.path().join("scopes/alpha/fn-graph.json");
        let beta_path = out.path().join("scopes/beta/fn-graph.json");
        assert!(alpha_path.exists(), "alpha manifest must exist");
        assert!(beta_path.exists(), "beta manifest must exist");

        let alpha = fnscope_core::read_manifest(&alpha_path).expect("alpha manifest");
        let beta = fnscope_core::read_manifest(&beta_path).expect("beta manifest");
        let alpha_names: BTreeSet<&str> = alpha
            .functions
            .iter()
            .map(|function| function.name.as_str())
            .collect();
        let beta_names: BTreeSet<&str> = beta
            .functions
            .iter()
            .map(|function| function.name.as_str())
            .collect();

        assert_eq!(
            alpha_names,
            BTreeSet::from(["alphaEntry", "shared"]),
            "alpha must not contain beta functions"
        );
        assert_eq!(
            beta_names,
            BTreeSet::from(["betaEntry", "shared"]),
            "beta must not contain alpha functions"
        );
    }

    #[test]
    fn shared_call_edge_stays_inside_its_scope() {
        let out = TestDir::new("call-edge");
        let plan = fixture_plan(out.path());
        scan_plan(&plan, out.path(), false, None).expect("both scopes scan");

        let alpha = fnscope_core::read_manifest(&out.path().join("scopes/alpha/fn-graph.json"))
            .expect("alpha manifest");
        let beta = fnscope_core::read_manifest(&out.path().join("scopes/beta/fn-graph.json"))
            .expect("beta manifest");

        let alpha_entry = alpha
            .functions
            .iter()
            .find(|function| function.name == "alphaEntry")
            .expect("alpha entry");
        let alpha_shared = alpha
            .functions
            .iter()
            .find(|function| function.name == "shared")
            .expect("alpha shared");
        let beta_entry = beta
            .functions
            .iter()
            .find(|function| function.name == "betaEntry")
            .expect("beta entry");
        let beta_shared = beta
            .functions
            .iter()
            .find(|function| function.name == "shared")
            .expect("beta shared");

        let alpha_call = alpha_entry
            .steps
            .iter()
            .find(|step| step.calls_fn_id.is_some())
            .expect("alpha entry has a call step");
        assert_eq!(
            alpha_call.calls_fn_id.as_deref(),
            Some(alpha_shared.id.as_str()),
            "alpha's entry must resolve to alpha's shared"
        );
        assert!(
            alpha
                .functions
                .iter()
                .any(|function| Some(&function.id) == alpha_call.calls_fn_id.as_ref()),
            "alpha's call target must exist inside alpha's manifest"
        );
        assert!(alpha_shared
            .called_by
            .iter()
            .any(|caller| caller.fn_id.as_deref() == Some(alpha_entry.id.as_str())));

        let beta_call = beta_entry
            .steps
            .iter()
            .find(|step| step.calls_fn_id.is_some())
            .expect("beta entry has a call step");
        assert_eq!(
            beta_call.calls_fn_id.as_deref(),
            Some(beta_shared.id.as_str()),
            "beta's entry must resolve to beta's shared"
        );
        assert!(
            beta.functions
                .iter()
                .any(|function| Some(&function.id) == beta_call.calls_fn_id.as_ref()),
            "beta's call target must exist inside beta's manifest"
        );
        assert!(beta_shared
            .called_by
            .iter()
            .any(|caller| caller.fn_id.as_deref() == Some(beta_entry.id.as_str())));
    }

    #[test]
    fn shared_name_keeps_one_identity_per_scope_and_different_bodies() {
        let out = TestDir::new("shared-identity");
        let plan = fixture_plan(out.path());
        scan_plan(&plan, out.path(), false, None).expect("both scopes scan");

        let alpha = fnscope_core::read_manifest(&out.path().join("scopes/alpha/fn-graph.json"))
            .expect("alpha manifest");
        let beta = fnscope_core::read_manifest(&out.path().join("scopes/beta/fn-graph.json"))
            .expect("beta manifest");

        let alpha_shared = alpha
            .functions
            .iter()
            .find(|function| function.name == "shared")
            .expect("alpha shared");
        let beta_shared = beta
            .functions
            .iter()
            .find(|function| function.name == "shared")
            .expect("beta shared");

        assert_eq!(
            alpha_shared.id, beta_shared.id,
            "same relative path plus name must produce the same id"
        );
        assert_ne!(
            alpha_shared.ast_hash, beta_shared.ast_hash,
            "identical ids must not hide different bodies"
        );
        assert!(alpha_shared.source_code.contains("* 2"));
        assert!(beta_shared.source_code.contains("* 10"));
    }

    #[test]
    fn fixture_server_config_exposes_relative_roots() {
        let out = TestDir::new("server-config");
        let plan = fixture_plan(out.path());
        let config = plan.server_config();

        assert_eq!(config.default_scope, "alpha");
        assert_eq!(config.scopes.len(), 2);
        assert_eq!(config.scopes[0].display_root, "alpha");
        assert_eq!(config.scopes[1].display_root, "beta");
        for scope in &config.scopes {
            assert!(
                !scope.display_root.contains(':') && !scope.display_root.starts_with('/'),
                "display root must stay relative: {}",
                scope.display_root
            );
        }
    }

    #[test]
    fn scan_upserts_the_store_without_creating_project_files() {
        let out = TestDir::new("store-scan");
        let target = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/workspace/alpha")
            .canonicalize()
            .expect("fixture root");
        let db = out.path().join("fnscope.db");
        run_scan(
            target.clone(),
            None,
            Some(db.clone()),
            false,
            None,
            Vec::new(),
            Vec::new(),
        )
        .expect("store scan");

        assert!(
            !target.join(".fnscope").exists(),
            "a store scan must not create .fnscope in the project"
        );
        let store = Store::open(&db).expect("store opens");
        let graph = store
            .load_graph(&target)
            .expect("load graph")
            .expect("stored project");
        assert!(graph
            .functions
            .iter()
            .any(|function| function.name == "alphaEntry"));
        assert_eq!(store.list_projects().expect("list").len(), 1);
    }

    #[test]
    fn scan_out_keeps_the_file_workflow() {
        let out = TestDir::new("file-scan");
        let target =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/workspace/alpha");
        let manifest_dir = out.path().join("manifest");
        run_scan(
            target,
            Some(manifest_dir.clone()),
            Some(out.path().join("unused.db")),
            false,
            None,
            Vec::new(),
            Vec::new(),
        )
        .expect("file scan");

        assert!(manifest_dir.join("fn-graph.json").is_file());
    }

    #[test]
    fn browser_url_maps_wildcard_binds_to_loopback() {
        assert_eq!(
            browser_url("127.0.0.1:4310".parse().expect("addr")),
            "http://127.0.0.1:4310"
        );
        assert_eq!(
            browser_url("0.0.0.0:4310".parse().expect("addr")),
            "http://127.0.0.1:4310"
        );
        assert_eq!(
            browser_url("[::1]:4310".parse().expect("addr")),
            "http://[::1]:4310"
        );
        assert_eq!(
            browser_url("[::]:4310".parse().expect("addr")),
            "http://127.0.0.1:4310"
        );
    }

    #[test]
    fn stored_scope_names_fall_back_to_the_directory_name() {
        let root = format!("base{}fnscope", std::path::MAIN_SEPARATOR);
        let project = ProjectSummary {
            root,
            display_root: ".".to_owned(),
            label: String::new(),
            note: String::new(),
            generated_at: String::new(),
            function_count: 1,
            file_count: 1,
            revision: 1,
            updated_at: String::new(),
        };
        let (label, display_root) = project_names(&project);
        assert_eq!(label, "fnscope");
        assert_eq!(display_root, "fnscope");
    }

    #[test]
    fn stored_scope_names_keep_an_explicit_label_and_real_root() {
        let root = format!("base{}fnscope", std::path::MAIN_SEPARATOR);
        let project = ProjectSummary {
            root,
            display_root: "services/api".to_owned(),
            label: "Core API".to_owned(),
            note: String::new(),
            generated_at: String::new(),
            function_count: 1,
            file_count: 1,
            revision: 1,
            updated_at: String::new(),
        };
        let (label, display_root) = project_names(&project);
        assert_eq!(label, "Core API");
        assert_eq!(display_root, "services/api");
    }

    #[test]
    fn stored_workspace_lists_every_project_without_a_manifest() {
        let out = TestDir::new("stored-workspace");
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/workspace");
        let alpha = root.join("alpha").canonicalize().expect("alpha root");
        let beta = root.join("beta").canonicalize().expect("beta root");
        let db = out.path().join("fnscope.db");
        run_scan(
            alpha,
            None,
            Some(db.clone()),
            false,
            None,
            Vec::new(),
            Vec::new(),
        )
        .expect("alpha scan");
        run_scan(
            beta,
            None,
            Some(db.clone()),
            false,
            None,
            Vec::new(),
            Vec::new(),
        )
        .expect("beta scan");

        let store = Arc::new(Store::open(&db).expect("store opens"));
        let config = stored_workspace_config(
            &store,
            "127.0.0.1:4310".parse().expect("address"),
            InvokeMode::Simulate,
        )
        .expect("stored workspace");
        assert_eq!(config.scopes.len(), 2);
        assert_eq!(config.db_path.as_deref(), Some(store.path()));
        assert_eq!(config.default_scope, config.scopes[0].id);
        assert!(config
            .scopes
            .iter()
            .all(|scope| scope.manifest_path.as_os_str().is_empty()));
        assert!(config
            .scopes
            .iter()
            .all(|scope| scope.project_root.is_some()));
        let mut labels = config
            .scopes
            .iter()
            .map(|scope| scope.label.clone())
            .collect::<Vec<_>>();
        labels.sort();
        assert_eq!(labels, ["alpha", "beta"]);
        let mut ids = config
            .scopes
            .iter()
            .map(|scope| scope.id.clone())
            .collect::<Vec<_>>();
        ids.sort();
        assert_eq!(ids.len(), 2);
        assert!(ids[0].starts_with("project-"));
        assert!(ids[1].starts_with("project-"));
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn stored_workspace_allows_an_empty_store() {
        let out = TestDir::new("stored-empty");
        let store = Arc::new(Store::open(out.path().join("fnscope.db")).expect("store opens"));
        let config = stored_workspace_config(
            &store,
            "127.0.0.1:4310".parse().expect("address"),
            InvokeMode::Simulate,
        )
        .expect("an empty store is a valid workspace");
        assert!(config.scopes.is_empty());
        assert_eq!(config.default_scope, "default");
        assert_eq!(config.db_path.as_deref(), Some(store.path()));
    }

    #[test]
    fn workspace_plan_scans_every_scope_into_the_store() {
        let out = TestDir::new("store-workspace");
        let plan = fixture_plan(out.path());
        let store = Arc::new(Store::open(out.path().join("fnscope.db")).expect("store opens"));
        scan_plan_into_store(&plan, &store, false, None, &ai_settings::defaults())
            .expect("workspace scan");

        for scope in &plan.scopes {
            assert!(
                !scope.scan_options.target_dir.join(".fnscope").exists(),
                "scope {} must not receive a .fnscope directory",
                scope.id
            );
            let graph = store
                .load_graph_by_key(&scope.project_root)
                .expect("load scope")
                .expect("stored scope");
            assert!(!graph.functions.is_empty());
        }
        assert_eq!(store.list_projects().expect("list").len(), 2);
    }

    #[test]
    fn run_create_writes_the_blueprint_and_an_empty_graph() {
        let out = TestDir::new("create-local");
        let target = out.path().join("demo");
        let db = out.path().join("fnscope.db");

        run_create(
            target.clone(),
            "demo".to_owned(),
            "TypeScript".to_owned(),
            Some("NestJS".to_owned()),
            Some("PostgreSQL".to_owned()),
            Some("orders API".to_owned()),
            Some(db.clone()),
            true,
        )
        .expect("create succeeds");

        assert!(target.is_dir(), "the project directory must exist");
        let store = Store::open(&db).expect("store opens");
        let blueprint = store
            .blueprint(&target)
            .expect("blueprint")
            .expect("blueprint present");
        assert_eq!(blueprint.name, "demo");
        assert_eq!(blueprint.language, "TypeScript");
        assert_eq!(blueprint.framework.as_deref(), Some("NestJS"));
        assert_eq!(blueprint.database.as_deref(), Some("PostgreSQL"));
        assert_eq!(blueprint.notes.as_deref(), Some("orders API"));

        let graph = store.load_graph(&target).expect("graph").expect("present");
        assert!(graph.functions.is_empty());
        assert_eq!(graph.tool, "fnscope");
        assert_eq!(graph.schema_version, "1.0.0");
    }

    #[test]
    fn check_command_reports_findings_without_writing() {
        let out = TestDir::new("check-cli");
        let target = out.path().join("demo");
        let db = out.path().join("fnscope.db");
        run_create(
            target.clone(),
            "demo".to_owned(),
            "Rust".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            true,
        )
        .expect("create project");
        run_schema_create(
            &target,
            r#"{"name":"Wallet","fields":[{"name":"balance","fieldType":"float","required":true}]}"#,
            Some(db.clone()),
            true,
        )
        .expect("create wallet");

        let root = fnscope_store::canonical_root(&target).expect("canonical root");
        let first = local_blueprint_check(&root, Some(db.clone())).expect("local check");
        let findings = first["findings"].as_array().expect("findings array");
        let money = findings
            .iter()
            .find(|finding| finding["rule"] == "money_as_float")
            .expect("money float must be found");
        assert_eq!(money["severity"], "warning");
        assert_eq!(money["patch"]["resource"], "schema");
        assert_eq!(
            money["patch"]["body"]["fields"][0]["fieldType"], "integer",
            "the patch must carry the complete repaired schema"
        );
        assert_eq!(first["checked"]["rules"], 9);

        let second = local_blueprint_check(&root, Some(db.clone())).expect("local check");
        assert_eq!(first, second, "the CLI check must be deterministic");

        let before = Store::open(&db)
            .expect("store opens")
            .list_schemas(&target)
            .expect("list before");
        run_check(&target, Some(db.clone()), true).expect("run_check prints findings");
        let after = Store::open(&db)
            .expect("store opens")
            .list_schemas(&target)
            .expect("list after");
        assert_eq!(before, after, "check must never write the store");
    }

    #[test]
    fn generate_command_plans_locally_then_applies_and_scans() {
        let out = TestDir::new("generate-cli");
        let target = out.path().join("demo");
        let db = out.path().join("fnscope.db");
        run_create(
            target.clone(),
            "demo".to_owned(),
            "TypeScript".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            true,
        )
        .expect("create project");
        run_draft_create(
            &target,
            r#"{"kind":"function","name":"createUser","module":"accounts","inputs":[{"name":"email","fieldType":"string","required":true}],"steps":[{"title":"Normalize the email"}],"returns":"string"}"#,
            Some(db.clone()),
            true,
        )
        .expect("create draft");
        let draft_file = target.join("src/accounts/create-user.ts");

        run_generate(&target, true, false, Some(db.clone()), true).expect("dry run");
        assert!(!draft_file.exists(), "dry run writes nothing");

        run_generate(&target, false, false, Some(db.clone()), true).expect("apply");
        assert!(draft_file.exists(), "apply writes the draft file");
        let graph = Store::open(&db)
            .expect("store opens")
            .load_graph(&target)
            .expect("graph reads")
            .expect("graph exists");
        assert!(graph
            .functions
            .iter()
            .any(|function| function.name == "createUser"));

        run_generate(&target, false, false, Some(db), true).expect("second apply is idempotent");
    }

    #[test]
    fn schema_commands_write_read_update_and_delete_the_local_store() {
        let out = TestDir::new("schema-cli");
        let target = out.path().join("demo");
        let db = out.path().join("fnscope.db");
        run_create(
            target.clone(),
            "demo".to_owned(),
            "Rust".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            true,
        )
        .expect("create project");

        run_schema_create(
            &target,
            r#"{"name":"User","fields":[{"name":"email","fieldType":"string","required":true}]}"#,
            Some(db.clone()),
            true,
        )
        .expect("create user");
        let store = Store::open(&db).expect("store opens");
        let user = store
            .list_schemas(&target)
            .expect("list")
            .into_iter()
            .next()
            .expect("user exists");
        assert!(!user.id.is_empty());
        let email_id = user.fields[0].id.clone();

        let wallet_body = serde_json::json!({
            "name": "Wallet",
            "fields": [],
            "relations": [{"kind": "belongsTo", "targetSchemaId": user.id.clone()}]
        })
        .to_string();
        run_schema_create(&target, &wallet_body, Some(db.clone()), true).expect("create wallet");
        let wallet = store
            .list_schemas(&target)
            .expect("list")
            .into_iter()
            .find(|schema| schema.name == "Wallet")
            .expect("wallet exists");

        let update = serde_json::json!({
            "id": user.id.clone(),
            "name": "User",
            "fields": [
                {"id": email_id.clone(), "name": "email", "fieldType": "string", "required": true},
                {"name": "createdAt", "fieldType": "datetime", "required": true}
            ],
            "relations": []
        })
        .to_string();
        run_schema_update(&target, &update, Some(db.clone()), true).expect("update user");
        let updated = store
            .get_schema(&target, &user.id)
            .expect("get")
            .expect("user still exists");
        assert_eq!(updated.fields.len(), 2);
        assert_eq!(updated.fields[0].id, email_id);

        run_schema_get(&target, &user.id, Some(db.clone()), true).expect("get user");
        let blocked = run_schema_delete(&target, &user.id, Some(db.clone()), true)
            .expect_err("a referenced schema must not be deleted");
        assert!(blocked.to_string().contains("referenced"));

        run_schema_delete(&target, &wallet.id, Some(db.clone()), true).expect("delete wallet");
        run_schema_delete(&target, &user.id, Some(db.clone()), true).expect("delete user");
        assert!(store.list_schemas(&target).expect("list").is_empty());
        run_schema_list(&target, Some(db), true).expect("list after delete");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn create_forwards_to_a_healthy_active_server() {
        let out = TestDir::new("create-forward");
        let db = out.path().join("fnscope.db");
        let store = Store::open(&db).expect("store opens");

        let config = fnscope_server::stored_workspace_config(
            &store,
            "127.0.0.1:0".parse().expect("address"),
            InvokeMode::Simulate,
        )
        .expect("empty stored config is valid");
        let server = fnscope_server::WorkspaceServer::start(config)
            .await
            .expect("server starts");
        let port = server.addr().port();

        let target = out.path().join("forwarded");
        run_create(
            target.clone(),
            "forwarded".to_owned(),
            "Go".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            false,
        )
        .expect("forwarded create");

        // The same store backs the server, so the forwarded project must be visible.
        let projects = store.list_projects().expect("list");
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].label, "forwarded");

        // No second server was started: server.json still names the original listener.
        let path = fnscope_store::active_server_path(Some(&db));
        let recorded = fnscope_store::read_active_server(&path)
            .expect("read")
            .expect("present");
        assert_eq!(recorded.port, port);

        server.shutdown().await;
        assert!(!path.exists(), "server.json is removed on shutdown");
    }

    #[test]
    fn stale_server_json_is_ignored_and_removed() {
        let out = TestDir::new("stale-server");
        let db = out.path().join("fnscope.db");
        // Reserve a port, then release it so nothing answers the health check.
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("addr").port()
        };
        let path = fnscope_store::active_server_path(Some(&db));
        fs::write(
            &path,
            serde_json::json!({ "port": port, "pid": 12345 }).to_string(),
        )
        .expect("write server.json");

        assert!(
            active_server::resolve(Some(&db)).is_none(),
            "a stale server must be ignored"
        );
        assert!(!path.exists(), "the stale server.json must be removed");
    }

    #[test]
    fn draft_commands_write_read_update_and_delete_the_local_store() {
        let out = TestDir::new("draft-cli");
        let target = out.path().join("demo");
        let db = out.path().join("fnscope.db");
        run_create(
            target.clone(),
            "demo".to_owned(),
            "Rust".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            true,
        )
        .expect("create project");

        let body = serde_json::json!({
            "kind": "controller",
            "name": "POST /checkout",
            "inputs": [{"name": "amount", "fieldType": "money", "required": true}],
            "steps": [{"title": "Charge the card"}]
        })
        .to_string();
        run_draft_create(&target, &body, Some(db.clone()), true).expect("create draft");
        let store = Store::open(&db).expect("store opens");
        let draft = store
            .list_drafts(&target)
            .expect("list")
            .into_iter()
            .next()
            .expect("draft exists");
        assert!(draft.id.starts_with("dfn_"));
        let input_id = draft.inputs[0].id.clone();

        let update = serde_json::json!({
            "id": draft.id.clone(),
            "kind": "controller",
            "name": "POST /checkout v2",
            "inputs": [
                {"id": input_id.clone(), "name": "amount", "fieldType": "money"},
                {"name": "currency", "fieldType": "string", "required": false}
            ],
            "steps": []
        })
        .to_string();
        run_draft_update(&target, &update, Some(db.clone()), true).expect("update draft");
        let updated = store
            .get_draft(&target, &draft.id)
            .expect("get")
            .expect("draft still exists");
        assert_eq!(updated.name, "POST /checkout v2");
        assert_eq!(updated.inputs[0].id, input_id);
        assert_eq!(updated.inputs.len(), 2);
        assert!(updated.steps.is_empty());

        run_draft_get(&target, &draft.id, Some(db.clone()), true).expect("get draft");
        run_draft_delete(&target, &draft.id, Some(db.clone()), true).expect("delete draft");
        assert!(store.list_drafts(&target).expect("list").is_empty());
        run_draft_list(&target, Some(db), true).expect("list after delete");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn draft_commands_forward_to_a_healthy_active_server() {
        let out = TestDir::new("draft-forward");
        let db = out.path().join("fnscope.db");
        let store = Store::open(&db).expect("store opens");

        let config = fnscope_server::stored_workspace_config(
            &store,
            "127.0.0.1:0".parse().expect("address"),
            InvokeMode::Simulate,
        )
        .expect("empty stored config is valid");
        let server = fnscope_server::WorkspaceServer::start(config)
            .await
            .expect("server starts");

        let target = out.path().join("forwarded");
        run_create(
            target.clone(),
            "forwarded".to_owned(),
            "Go".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            false,
        )
        .expect("create project");

        let body = serde_json::json!({
            "kind": "service",
            "name": "CheckoutService",
            "inputs": [{"name": "amount", "fieldType": "money"}]
        })
        .to_string();
        run_draft_create(&target, &body, Some(db.clone()), true).expect("forwarded create");
        let draft = store
            .list_drafts(&target)
            .expect("list")
            .into_iter()
            .next()
            .expect("forwarded draft is stored");

        let update = serde_json::json!({
            "id": draft.id.clone(),
            "kind": "service",
            "name": "CheckoutService v2",
            "inputs": draft.inputs
        })
        .to_string();
        run_draft_update(&target, &update, Some(db.clone()), true).expect("forwarded update");
        assert_eq!(
            store
                .get_draft(&target, &draft.id)
                .expect("get")
                .expect("present")
                .name,
            "CheckoutService v2"
        );

        run_draft_delete(&target, &draft.id, Some(db.clone()), true).expect("forwarded delete");
        assert!(store.list_drafts(&target).expect("list").is_empty());

        server.shutdown().await;
    }

    #[test]
    fn env_defaults_fill_only_absent_values() {
        let empty = EnvDefaults::resolve(|_| None);
        assert_eq!(
            empty,
            EnvDefaults {
                db: None,
                scope: None,
                server_url: None,
                turn_mode: "build".to_owned(),
                access: "full".to_owned(),
                tool_mode: "mcp".to_owned(),
            }
        );

        let filled = EnvDefaults::resolve(|name| match name {
            "FNSCOPE_DB" => Some(" team.db ".to_owned()),
            "FNSCOPE_SCOPE" => Some("project-demo".to_owned()),
            "FNSCOPE_SERVER_URL" => Some("http://127.0.0.1:4311".to_owned()),
            "FNSCOPE_TURN_MODE" => Some("plan".to_owned()),
            "FNSCOPE_ACCESS" => Some("limited".to_owned()),
            "FNSCOPE_TOOL_MODE" => Some("cli".to_owned()),
            _ => None,
        });
        assert_eq!(filled.db, Some(PathBuf::from("team.db")));
        assert_eq!(filled.scope.as_deref(), Some("project-demo"));
        assert_eq!(filled.server_url.as_deref(), Some("http://127.0.0.1:4311"));
        assert_eq!(filled.turn_mode, "plan");
        assert_eq!(filled.access, "limited");
        assert_eq!(filled.tool_mode, "cli");

        // An explicit --db always outranks FNSCOPE_DB.
        assert_eq!(
            resolve_db(
                Some(PathBuf::from("flag.db")),
                Some(PathBuf::from("env.db"))
            ),
            Some(PathBuf::from("flag.db"))
        );
        assert_eq!(
            resolve_db(None, Some(PathBuf::from("env.db"))),
            Some(PathBuf::from("env.db"))
        );
        assert_eq!(resolve_db(None, None), None);
    }

    #[test]
    fn stored_scope_selectors_resolve_to_project_roots() {
        let root = format!("base{}demo", std::path::MAIN_SEPARATOR);
        let project = || ProjectSummary {
            root: root.clone(),
            display_root: "demo".to_owned(),
            label: "Demo".to_owned(),
            note: String::new(),
            generated_at: String::new(),
            function_count: 1,
            file_count: 1,
            revision: 1,
            updated_at: String::new(),
        };
        let scope_id = fnscope_server::scope_id_for_root(&root);
        assert_eq!(
            project_root_for_scope(&scope_id, &[project()]),
            Some(PathBuf::from(&root))
        );
        assert_eq!(
            project_root_for_scope("Demo", &[project()]),
            Some(PathBuf::from(&root))
        );
        assert_eq!(project_root_for_scope("elsewhere", &[project()]), None);
    }

    #[test]
    fn goal_paging_is_bounded_by_chars_and_lists_headings() {
        let text = format!(
            "# Big goal\n\nintro text\n\n## Section A\n{}\n## Section B\ntail",
            "x".repeat(400)
        );
        let page = page_goal_text(&text, 0, 50);
        assert_eq!(page.total, text.chars().count());
        assert_eq!(page.offset, 1, "offset 0 is treated as the first page");
        assert_eq!(page.shown, 50);
        assert_eq!(page.content.chars().count(), 50);
        assert!(page.truncated);
        assert_eq!(page.next_offset(), 51);
        let headings: Vec<&str> = page
            .outline
            .iter()
            .map(|entry| entry.heading.as_str())
            .collect();
        assert_eq!(headings, vec!["# Big goal", "## Section A", "## Section B"]);
        for entry in &page.outline {
            let at: String = text.chars().skip(entry.offset - 1).collect();
            assert!(
                at.starts_with(&entry.heading),
                "outline offset {} must point at {}",
                entry.offset,
                entry.heading
            );
        }

        let second = page_goal_text(&text, page.next_offset(), 50);
        assert_eq!(second.offset, 51);
        assert_eq!(second.shown, 50);
        assert_eq!(
            second.content.chars().next(),
            text.chars().nth(50),
            "the second page starts exactly after the first"
        );

        let whole = page_goal_text(&text, 1, text.chars().count());
        assert!(!whole.truncated);
        assert_eq!(whole.content, text);

        let past_end = page_goal_text(&text, text.chars().count() + 5, 50);
        assert_eq!(past_end.shown, 0);
        assert!(!past_end.truncated);
        assert!(past_end.content.is_empty());

        let wire = goal_page_json(&page, "goal-123");
        assert_eq!(wire["goalId"], "goal-123");
        assert_eq!(wire["offset"], 1);
        assert_eq!(wire["limit"], 50);
        assert_eq!(wire["shown"], 50);
        assert_eq!(wire["fullChars"], page.total);
        assert_eq!(wire["truncated"], true);
        assert_eq!(wire["nextOffset"], 51);
        assert_eq!(wire["outline"][0]["heading"], "# Big goal");
        assert_eq!(wire["outline"][0]["offset"], 1);
        assert_eq!(wire["outlineCapped"], false);
        let tail = goal_page_json(&whole, "goal-123");
        assert!(tail["nextOffset"].is_null());
        assert_eq!(tail["truncated"], false);
    }

    #[test]
    fn goal_show_first_page_keeps_the_full_id_and_header() {
        let text = format!(
            "goal_000000000000000018f2e6a3df700dac0000  revision 1  Wallet support groundwork\n  intent: {}",
            "x".repeat(500)
        );
        let page = page_goal_text(&text, 1, 100);
        assert!(
            page.content
                .starts_with("goal_000000000000000018f2e6a3df700dac0000"),
            "{}",
            page.content
        );
        assert!(page
            .content
            .contains("  revision 1  Wallet support groundwork"));
        // The default and an explicit 0 both mean the first character.
        assert_eq!(page_goal_text(&text, 0, 100).content, page.content);
        assert_eq!(page_goal_text(&text, 1, 100).content, page.content);
    }

    #[test]
    fn goal_pages_continue_without_gaps_or_repeats() {
        let text: String = (0..200)
            .map(|index| char::from(b'a' + (index % 26) as u8))
            .collect();
        let first = page_goal_text(&text, 1, 40);
        let second = page_goal_text(&text, first.next_offset(), 40);
        let third = page_goal_text(&text, second.next_offset(), 40);
        assert_eq!(second.offset, 41);
        assert_eq!(third.offset, 81);
        let joined = format!("{}{}{}", first.content, second.content, third.content);
        assert_eq!(joined, text.chars().take(120).collect::<String>());
        assert_eq!(second.content.chars().next(), text.chars().nth(40));
    }

    #[test]
    fn goal_paging_is_char_safe_for_multibyte_text() {
        let text = "héllo→世界🎯".repeat(20);
        let first = page_goal_text(&text, 1, 7);
        let second = page_goal_text(&text, first.next_offset(), 7);
        assert_eq!(first.content.chars().count(), 7);
        assert_eq!(second.content.chars().count(), 7);
        assert_eq!(
            format!("{}{}", first.content, second.content),
            text.chars().take(14).collect::<String>()
        );
        // Slicing by chars never panics or splits a multibyte sequence.
        assert!(text.is_char_boundary(text.len()));
    }

    #[test]
    fn goal_proposals_parse_json_fields_and_plain_text() {
        assert_eq!(
            parse_goal_proposal(r#"{"intent":"ship the switch"}"#).expect("json"),
            (None, Some("ship the switch".to_owned()), None)
        );
        assert_eq!(
            parse_goal_proposal(r#"{"title":"T","constraints":["no new deps","keep tests"]}"#)
                .expect("json fields"),
            (
                Some("T".to_owned()),
                None,
                Some(vec!["no new deps".to_owned(), "keep tests".to_owned()])
            )
        );
        let plain = parse_goal_proposal("Fix login\n\nMake it work").expect("plain");
        assert_eq!(plain.0.as_deref(), Some("Fix login"));
        assert_eq!(plain.1.as_deref(), Some("Make it work"));
        assert!(parse_goal_proposal("   ").is_err());
        assert!(parse_goal_proposal("{}").is_err());
    }

    #[test]
    fn native_verb_commands_round_trip_against_the_local_store() {
        let out = TestDir::new("native-verbs");
        let target = out.path().join("demo");
        let db = out.path().join("fnscope.db");
        run_create(
            target.clone(),
            "demo".to_owned(),
            "Rust".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            true,
        )
        .expect("create project");
        let store = Store::open(&db).expect("store opens");
        let root = fnscope_store::canonical_root(&target).expect("canonical root");

        // goal propose records a revision and leaves the live goal alone.
        let goal_file = out.path().join("goal.txt");
        fs::write(&goal_file, "Ship the switch\n\nMake tool mode real.").expect("write goal");
        run_goal(GoalCommands::Import {
            path: target.clone(),
            file: goal_file,
            db: Some(db.clone()),
            json: true,
        })
        .expect("import goal");
        let active = store
            .goal_state(Path::new(&root))
            .expect("state")
            .active_goal_id
            .expect("active goal");
        let proposal_file = out.path().join("proposal.json");
        fs::write(
            &proposal_file,
            r#"{"intent":"Make tool mode real and tested."}"#,
        )
        .expect("write proposal");
        run_goal(GoalCommands::Propose {
            path: target.clone(),
            goal_id: Some(active.clone()),
            file: proposal_file,
            db: Some(db.clone()),
            json: true,
        })
        .expect("propose");
        let proposals = store
            .goal_revisions(Path::new(&root), &active)
            .expect("revisions");
        assert!(proposals
            .iter()
            .any(|revision| revision.status == "proposed" && revision.intent.contains("tested")));

        // plan upsert -> get -> delete.
        let plan_file = out.path().join("plan.json");
        fs::write(
            &plan_file,
            serde_json::json!({
                "title": "First plan",
                "summary": "one patch",
                "patches": [{ "title": "Wire it", "summary": "connect the command" }]
            })
            .to_string(),
        )
        .expect("write plan");
        run_plan(PlanCommands::Upsert {
            path: target.clone(),
            file: plan_file,
            db: Some(db.clone()),
            json: true,
        })
        .expect("upsert plan");
        let plan = store
            .list_plans(Path::new(&root))
            .expect("plans")
            .pop()
            .expect("plan");
        run_plan(PlanCommands::Get {
            path: target.clone(),
            plan_id: plan.id.clone(),
            db: Some(db.clone()),
            json: true,
        })
        .expect("get plan");
        run_plan(PlanCommands::Delete {
            path: target.clone(),
            plan_id: plan.id.clone(),
            db: Some(db.clone()),
            json: true,
        })
        .expect("delete plan");
        assert!(store
            .list_plans(Path::new(&root))
            .expect("plans")
            .is_empty());

        // skill get accepts an id or a display name.
        let skill_file = out.path().join("skill.json");
        fs::write(
            &skill_file,
            r#"{"name":"Reviewer","description":"checks","instructions":"review carefully"}"#,
        )
        .expect("write skill");
        run_skill(SkillCommands::Import {
            path: target.clone(),
            file: skill_file,
            db: Some(db.clone()),
            json: true,
        })
        .expect("import skill");
        run_skill(SkillCommands::Get {
            path: target.clone(),
            skill: "Reviewer".to_owned(),
            db: Some(db.clone()),
            json: true,
        })
        .expect("get skill by name");
        run_skill(SkillCommands::Get {
            path: target.clone(),
            skill: "builtin-default".to_owned(),
            db: Some(db.clone()),
            json: true,
        })
        .expect("get builtin skill");

        // draft edge adds once and deduplicates on retry.
        let draft_body = serde_json::json!({ "kind": "service", "name": "Orders" });
        run_draft_create(&target, &draft_body.to_string(), Some(db.clone()), true)
            .expect("create draft");
        let draft = store
            .list_drafts(&target)
            .expect("drafts")
            .pop()
            .expect("draft");
        run_schema_create(&target, r#"{"name":"Order"}"#, Some(db.clone()), true)
            .expect("create schema");
        let schema = store
            .list_schemas(&target)
            .expect("schemas")
            .pop()
            .expect("schema");
        run_draft_edge(
            &target,
            &draft.id,
            "schema",
            &schema.id,
            "reads",
            Some("loads".to_owned()),
            Some(db.clone()),
            true,
        )
        .expect("edge");
        run_draft_edge(
            &target,
            &draft.id,
            "schema",
            &schema.id,
            "reads",
            None,
            Some(db.clone()),
            true,
        )
        .expect("edge retry");
        let wired = store
            .get_draft(&target, &draft.id)
            .expect("get")
            .expect("draft");
        assert_eq!(
            wired
                .edges
                .iter()
                .filter(|edge| edge.kind == "reads")
                .count(),
            1
        );
        assert!(run_draft_edge(
            &target,
            &draft.id,
            "schema",
            "sch_missing",
            "reads",
            None,
            Some(db.clone()),
            true,
        )
        .is_err());

        // annotation reply then progress.
        let annotation = store
            .create_annotation(
                &target,
                &fnscope_model::Annotation {
                    target_kind: "draft".to_owned(),
                    target_id: draft.id.clone(),
                    title: "Tighten".to_owned(),
                    body: "Please tighten it".to_owned(),
                    ..Default::default()
                },
            )
            .expect("annotation");
        run_annotation(AnnotationCommands::Reply {
            path: target.clone(),
            annotation_id: annotation.id.clone(),
            body: "planned: tighten the steps".to_owned(),
            db: Some(db.clone()),
            json: true,
        })
        .expect("reply");
        run_annotation(AnnotationCommands::Progress {
            path: target.clone(),
            annotation_id: annotation.id.clone(),
            db: Some(db.clone()),
            json: true,
        })
        .expect("progress");
        let detail = store
            .annotation_detail(&target, &annotation.id)
            .expect("detail")
            .expect("annotation");
        assert_eq!(detail.annotation.status, "in_progress");
        assert_eq!(detail.replies.len(), 1);
    }

    #[test]
    fn snapshot_reads_goal_schemas_drafts_and_plans_once() {
        let out = TestDir::new("snapshot");
        let target = out.path().join("demo");
        let db = out.path().join("fnscope.db");
        run_create(
            target.clone(),
            "demo".to_owned(),
            "Rust".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            true,
        )
        .expect("create project");
        let store = Store::open(&db).expect("store opens");
        let root = fnscope_store::canonical_root(&target).expect("canonical root");
        let goal_file = out.path().join("goal.txt");
        fs::write(
            &goal_file,
            format!("Snapshot goal\n\n{}", "long intent ".repeat(60)),
        )
        .expect("write goal");
        run_goal(GoalCommands::Import {
            path: target.clone(),
            file: goal_file,
            db: Some(db.clone()),
            json: true,
        })
        .expect("import goal");
        run_schema_create(&target, r#"{"name":"User"}"#, Some(db.clone()), true)
            .expect("create schema");
        run_draft_create(
            &target,
            r#"{"name":"loadUser","kind":"function"}"#,
            Some(db.clone()),
            true,
        )
        .expect("create draft");
        let plan_file = out.path().join("plan.json");
        fs::write(
            &plan_file,
            r#"{"title":"Snapshot plan","patches":[{"title":"First"}]}"#,
        )
        .expect("plan json");
        run_plan(PlanCommands::Upsert {
            path: target.clone(),
            file: plan_file,
            db: Some(db.clone()),
            json: true,
        })
        .expect("save plan");

        let body = snapshot_body(&store, Path::new(&root)).expect("snapshot");
        assert_eq!(body["schemas"].as_array().expect("schemas").len(), 1);
        assert_eq!(body["schemas"][0]["name"], "User");
        assert_eq!(body["drafts"][0]["name"], "loadUser");
        assert_eq!(body["plans"][0]["title"], "Snapshot plan");
        assert_eq!(body["intentTruncated"], true);
        let text = render_snapshot(&body);
        assert!(text.starts_with("goal: goal_"), "{text}");
        assert!(text.contains("INCOMPLETE"));
        assert!(text.contains("schemas (1):"));
        assert!(text.contains("drafts (1):"));
        assert!(text.contains("plans (1):"));
        assert!(text.contains("skill: builtin-default"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tool_commands_list_and_call_against_a_workspace_server() {
        use crate::cli::ToolCommands;

        let out = TestDir::new("tool-http");
        let db = out.path().join("fnscope.db");
        let target = out.path().join("demo");
        run_create(
            target.clone(),
            "demo".to_owned(),
            "Rust".to_owned(),
            None,
            None,
            None,
            Some(db.clone()),
            true,
        )
        .expect("create project");
        let store = Arc::new(Store::open(&db).expect("store opens"));
        let config = fnscope_server::stored_workspace_config(
            &store,
            "127.0.0.1:0".parse().expect("address"),
            InvokeMode::Simulate,
        )
        .expect("stored config");
        let server = fnscope_server::WorkspaceServer::start(config)
            .await
            .expect("server starts");
        let base = active_server::loopback_url(server.addr().port());
        let root = fnscope_store::canonical_root(&target).expect("canonical root");
        let scope = fnscope_server::scope_id_for_root(&root);

        // The default scope is discoverable from the server itself.
        assert_eq!(
            active_server::default_scope(server.addr().port()).as_deref(),
            Some(scope.as_str())
        );

        tool::run(ToolCommands::List {
            scope: Some(scope.clone()),
            server: Some(base.clone()),
            db: Some(db.clone()),
            json: true,
            group: None,
            search: None,
        })
        .expect("tool list");
        tool::run(ToolCommands::List {
            scope: Some(scope.clone()),
            server: Some(base.clone()),
            db: Some(db.clone()),
            json: false,
            group: Some("goal".to_owned()),
            search: None,
        })
        .expect("tool list --group");
        tool::run(ToolCommands::Call {
            name: "goal.list".to_owned(),
            json: None,
            file: None,
            scope: Some(scope.clone()),
            server: Some(base.clone()),
            db: Some(db.clone()),
        })
        .expect("tool call");
        // One batch binds ids from earlier steps and reuses the same dispatcher.
        let batch = serde_json::json!([
            {"as": "user", "tool": "blueprint.upsertSchema", "args": {"schema": {"name": "BatchUser", "fields": [{"name": "id", "fieldType": "string", "required": true}]}}},
            {"as": "draft", "tool": "blueprint.upsertDraft", "args": {"draft": {"name": "batchLoad", "kind": "function", "steps": []}}},
            {"tool": "blueprint.wireEdge", "args": {"fnId": "$draft.fnId", "kind": "reads", "targetSchemaId": "$user.schemaId"}}
        ])
        .to_string();
        tool::run(ToolCommands::Batch {
            json: Some(batch),
            file: None,
            scope: Some(scope.clone()),
            server: Some(base.clone()),
            db: Some(db.clone()),
        })
        .expect("tool batch");
        assert!(store
            .list_schemas(&target)
            .expect("schemas")
            .iter()
            .any(|schema| schema.name == "BatchUser"));
        let drafted = store
            .list_drafts(&target)
            .expect("drafts")
            .into_iter()
            .find(|draft| draft.name == "batchLoad")
            .expect("batch draft");
        assert_eq!(drafted.edges.len(), 1);
        // The first failure stops the batch.
        assert!(tool::run(ToolCommands::Batch {
            json: Some(
                serde_json::json!([
                    {"tool": "blueprint.upsertSchema", "args": {}},
                    {"tool": "goal.list", "args": {}}
                ])
                .to_string()
            ),
            file: None,
            scope: Some(scope.clone()),
            server: Some(base.clone()),
            db: Some(db.clone()),
        })
        .is_err());
        tool::run(ToolCommands::Describe {
            names: vec![
                "goal.list".to_owned(),
                "fnscope_blueprint_listSchemas".to_owned(),
            ],
            scope: Some(scope),
            server: Some(base),
            db: Some(db),
            json: true,
        })
        .expect("tool describe");

        server.shutdown().await;
    }
}
