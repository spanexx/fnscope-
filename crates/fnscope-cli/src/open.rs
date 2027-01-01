//! `fnscope open`: scan into the store, then attach the daemon or serve embedded.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::Result;
use fnscope_daemon::{AttachedDaemon, DaemonClient};

use crate::cli::InvokeKind;
use crate::launch;
use crate::workspace::WorkspaceSelection;

/// Scans once, then attaches to the persistent daemon (or serves embedded with `--foreground`).
pub async fn run(
    target_dir: Option<PathBuf>,
    port: u16,
    host: String,
    no_watch: bool,
    foreground: bool,
    invoke: InvokeKind,
    enrich: bool,
    model: Option<String>,
    workspace_request: WorkspaceSelection,
    db: Option<PathBuf>,
) -> Result<()> {
    let bind: SocketAddr = format!("{host}:{port}").parse()?;
    let invoke_mode = invoke.into();
    let db = crate::with_env_db(db);
    let ai = crate::load_ai(db.as_deref());
    let enrich = enrich || (ai.enrich_scans && ai.configured());
    let store = crate::open_store(db.clone())?;
    let embedded = foreground || std::env::var_os("FNSCOPE_EMBEDDED").is_some();

    if workspace_request.is_configured() {
        let mut plan =
            crate::workspace::load_plan(&workspace_request, Path::new("."), bind, invoke_mode)?;
        crate::scan_plan_into_store(&plan, &store, enrich, model.as_deref(), &ai)?;
        plan.db_path = Some(store.path().to_path_buf());
        if !embedded {
            drop(store);
            return attach_and_open(db, bind);
        }
        let mut config = plan.server_config();
        // The server owns watching now; the flag only disables it.
        config.watch = !no_watch;
        return launch::serve_with_browser(config).await;
    }

    // No target means "browse what is already stored", not "scan the cwd".
    let Some(target_dir) = target_dir else {
        if !embedded {
            drop(store);
            return attach_and_open(db, bind);
        }
        let mut config = launch::stored_workspace_config(&store, bind, invoke_mode)?;
        config.watch = !no_watch;
        return launch::serve_with_browser(config).await;
    };

    println!("opening {} ...", target_dir.display());
    let source = crate::source::resolve(&target_dir, db.as_deref())?;
    let options = crate::build_options(source.scan_dir.clone(), Vec::new(), Vec::new());
    crate::scan_into_store(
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
    if !embedded {
        drop(store);
        let attached = attach_daemon(db, bind)?;
        let _ = attached.refresh_workspace();
        launch::open_browser_url(&attached.browser_url());
        println!("fnscope daemon UI on {}", attached.base_url());
        return Ok(());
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

/// Ensures the daemon is healthy, refreshes its scope registry and opens the tokenized UI.
fn attach_and_open(db: Option<PathBuf>, bind: SocketAddr) -> Result<()> {
    let attached = attach_daemon(db, bind)?;
    let _ = attached.refresh_workspace();
    launch::open_browser_url(&attached.browser_url());
    println!("fnscope daemon UI on {}", attached.base_url());
    Ok(())
}

/// Attaches to a live daemon or starts one through the resolved service spec.
fn attach_daemon(db: Option<PathBuf>, bind: SocketAddr) -> Result<AttachedDaemon> {
    let spec = crate::daemon_cli::service_spec_for_db(db, bind);
    let program = spec.program.clone();
    let args = spec.command_args();
    let client = DaemonClient::new(spec.config);
    client.ensure(&program, &args)
}
