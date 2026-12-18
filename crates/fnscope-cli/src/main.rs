//! `fnscope` binary: scan a source tree, optionally enrich it, and serve the UI.

mod active_server;
mod cli;
mod launch;
mod mcp;
mod source;
mod watch;
mod workspace;

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result};
use clap::Parser;
use fnscope_core::ScanOptions;
use fnscope_enrich::{CachedEnricher, EnrichCacheStore, Enricher, FileCache, NoopEnricher};
use fnscope_model::{DraftFnRecord, EnrichCache, ProjectBlueprint, SchemaRecord};
use fnscope_server::ai_settings::{self, AiSettings};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome, Store,
};

use crate::active_server::ActiveServer;
use crate::cli::{
    AnnotationCommands, ChangeCommands, Cli, Commands, DraftCommands, GoalCommands, InvokeKind,
    PlanCommands, SchemaCommands, SkillCommands, TypeCommands,
};
use crate::workspace::WorkspaceSelection;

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
    let ai = load_ai(db.as_deref());
    let enrich = enrich || (ai.enrich_scans && ai.configured());
    let store = open_store(db.clone())?;

    if workspace_request.is_configured() {
        let mut plan = workspace::load_plan(&workspace_request, Path::new("."), bind, invoke_mode)?;
        scan_plan_into_store(&plan, &store, enrich, model.as_deref(), &ai)?;
        plan.db_path = Some(store.path().to_path_buf());

        if !no_watch {
            let scopes = plan
                .scopes
                .iter()
                .map(|scope| watch::StoreWatchScope {
                    id: scope.id.clone(),
                    options: scope.scan_options.clone(),
                    display_root: scope.display_root.clone(),
                    label: scope.label.clone(),
                    note: scope.note.clone(),
                    store: Arc::clone(&store),
                })
                .collect();
            watch::spawn_store_watcher(scopes)?;
        }

        return launch::serve_with_browser(plan.server_config()).await;
    }

    // No target means "browse what is already stored", not "scan the cwd".
    let Some(target_dir) = target_dir else {
        let config = launch::stored_workspace_config(&store, bind, invoke_mode)?;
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
    if !no_watch && !source.remote {
        watch::spawn_store_watcher(vec![watch::StoreWatchScope {
            id: "default".to_owned(),
            options: options.clone(),
            display_root: source.display_root.clone(),
            label: if source.label.is_empty() {
                "Default".to_owned()
            } else {
                source.label.clone()
            },
            note: source.note.clone(),
            store: Arc::clone(&store),
        }])?;
    }

    let config = fnscope_server::WorkspaceConfig::single_store_labeled(
        store.path().to_path_buf(),
        project_root,
        source.scan_dir,
        bind,
        invoke_mode,
        source.label,
        source.display_root,
        source.note,
    );
    launch::serve_with_browser(config).await
}

/// Opens the store named by `--db`, or the per-user default.
fn open_store(db: Option<PathBuf>) -> Result<Arc<Store>> {
    let path = db.unwrap_or_else(fnscope_store::default_path);
    Ok(Arc::new(Store::open(path)?))
}

/// Reads the browser-saved AI settings, falling back to env/defaults on error.
fn load_ai(db: Option<&Path>) -> AiSettings {
    let path = ai_settings::config_path(db);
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
    }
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
            if json {
                println!("{}", serde_json::to_string(&body)?);
            } else {
                println!("{}  revision {}  {}", goal.id, goal.revision, goal.title);
                println!("  intent: {}", goal.intent);
                for revision in &revisions {
                    println!(
                        "  revision {}  {}  by {}",
                        revision.revision, revision.status, revision.author
                    );
                }
                for plan in &plans {
                    println!("  plan {}  {} patch(es)", plan.title, plan.patches.len());
                }
            }
            Ok(())
        }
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

/// Runs one `fnscope skill` subcommand.
pub fn run_skill(command: SkillCommands) -> Result<()> {
    match command {
        SkillCommands::List { path, db, json } => {
            let (_, root) = schema_target(&path)?;
            let store = open_store(db)?;
            let skills = store.list_skills(Path::new(&root))?;
            let state = store.goal_state(Path::new(&root))?;
            let body = serde_json::json!({
                "skills": skills,
                "activeSkillId": state.active_skill_id,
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
                    println!("{}  {}  {}{}", skill.id, kind, skill.name, active);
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
    }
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
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let root = fnscope_store::canonical_root(&absolute)
        .with_context(|| format!("project folder {} is not readable", path.display()))?;
    let scope_id = fnscope_server::scope_id_for_root(&root);
    Ok((scope_id, root))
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
        } => run_mcp(db, scope, port, host).await,
        Commands::Schema { command } => run_schema(command),
        Commands::Draft { command } => run_draft(command),
        Commands::Goal { command } => run_goal(command),
        Commands::Skill { command } => run_skill(command),
        Commands::Plan { command } => run_plan(command),
        Commands::Type { command } => run_type(command),
        Commands::Annotation { command } => run_annotation(command),
        Commands::Change { command } => run_change(command),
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
}
