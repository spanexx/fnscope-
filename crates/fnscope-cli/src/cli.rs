//! Command-line surface for `fnscope`.
//!
//! Parsing lives here so the runtime wiring in `main` stays small, and so the
//! command shape can be unit-tested without starting a server or a watcher.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

/// Top-level argument parser: a subcommand, or a bare target that implies `open`.
///
/// The `open` flags are repeated at the top level so `fnscope ./src --port 4311`
/// parses the same way as `fnscope open ./src --port 4311`.
#[derive(Debug, Parser)]
#[command(
    name = "fnscope",
    version,
    about = "Inspect functions in a source tree and serve an explorer UI",
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    /// Explicit subcommand (`scan` or `open`), if any.
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Target directory when no subcommand is given; treated as `open`.
    pub target: Option<PathBuf>,

    /// Port for the `open` server.
    #[arg(long, default_value_t = 4310)]
    pub port: u16,

    /// Host address for the `open` server.
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,

    /// Disable the live file watcher when opening.
    #[arg(long)]
    pub no_watch: bool,

    /// How `/api/invoke` executes functions.
    #[arg(long, value_enum, default_value = "simulate")]
    pub invoke: InvokeKind,

    /// Enrich descriptions and step details via an LLM.
    #[arg(long)]
    pub enrich: bool,

    /// Model name to use together with `--enrich`.
    #[arg(long)]
    pub model: Option<String>,

    /// Workspace file describing several project scopes; omit for single-scope mode.
    #[arg(long, value_name = "FILE")]
    pub workspace: Option<PathBuf>,

    /// Add or override a scope as ID=PATH; repeatable.
    #[arg(long = "scope", value_name = "ID=PATH")]
    pub scope: Vec<String>,

    /// Scope served by the compatibility routes; defaults to the workspace default.
    #[arg(long, value_name = "ID")]
    pub default_scope: Option<String>,

    /// SQLite store path; defaults to the per-user data directory.
    #[arg(long, value_name = "FILE")]
    pub db: Option<PathBuf>,
}

/// Alias matching the name used by the locked API contract.
#[allow(dead_code)]
pub type FnScopeCli = Cli;

/// The two operations `fnscope` can perform.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Scan a source tree into the system store.
    Scan {
        /// Directory to scan.
        target_dir: PathBuf,

        /// Write a manifest directory instead of the default store.
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Enrich the graph using an LLM plus the local cache.
        #[arg(long)]
        enrich: bool,

        /// Model name for enrichment (defaults to the configured low-cost model).
        #[arg(long)]
        model: Option<String>,

        /// Glob pattern of files to include; repeatable.
        #[arg(long)]
        include: Vec<String>,

        /// Glob pattern of files to exclude; repeatable.
        #[arg(long)]
        exclude: Vec<String>,
    },

    /// Scan once, then serve the explorer UI (optionally watching for edits).
    Open {
        /// Directory to scan and serve; defaults to the current directory.
        target_dir: Option<PathBuf>,

        /// Port to listen on.
        #[arg(long, default_value_t = 4310)]
        port: u16,

        /// Host address to bind.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,

        /// Disable the live file watcher.
        #[arg(long)]
        no_watch: bool,

        /// How `/api/invoke` executes functions.
        #[arg(long, value_enum, default_value = "simulate")]
        invoke: InvokeKind,

        /// Enrich the graph using an LLM plus the local cache.
        #[arg(long)]
        enrich: bool,

        /// Model name for enrichment.
        #[arg(long)]
        model: Option<String>,

        /// Workspace file describing several project scopes; omit for single-scope mode.
        #[arg(long, value_name = "FILE")]
        workspace: Option<PathBuf>,

        /// Add or override a scope as ID=PATH; repeatable.
        #[arg(long = "scope", value_name = "ID=PATH")]
        scope: Vec<String>,

        /// Scope served by the compatibility routes; defaults to the workspace default.
        #[arg(long, value_name = "ID")]
        default_scope: Option<String>,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },

    /// List projects in the system store.
    Projects {
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },

    /// Remove one project from the system store.
    Forget {
        /// Project directory that was scanned.
        target_dir: PathBuf,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },

    /// Create a project and record its intended stack before any code exists.
    Create {
        /// Directory to create (an existing directory or a missing leaf).
        #[arg(long, value_name = "PATH")]
        path: PathBuf,

        /// Single-component project name.
        #[arg(long, value_name = "NAME")]
        name: String,

        /// Intended implementation language, freeform and never validated.
        #[arg(long, value_name = "LANG")]
        language: String,

        /// Optional framework choice.
        #[arg(long, value_name = "F")]
        framework: Option<String>,

        /// Optional database choice.
        #[arg(long, value_name = "DB")]
        database: Option<String>,

        /// Optional freeform notes.
        #[arg(long, value_name = "N")]
        notes: Option<String>,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Report which language runtimes are available on PATH.
    Env {
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Audit a project's blueprint, schemas and drafts for deterministic gaps.
    Check {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Plan or write generated source files from the blueprint.
    Generate {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Build the plan only and write nothing.
        #[arg(long)]
        dry_run: bool,

        /// Replace an existing target that lacks the generated marker.
        #[arg(long)]
        overwrite: bool,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Serve the workspace over MCP on stdio.
    Mcp {
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Project scope id to expose native fnscope tools for.
        #[arg(long, value_name = "ID")]
        scope: Option<String>,

        /// Port for the workspace UI server.
        #[arg(long, default_value_t = 4310)]
        port: u16,

        /// Host address to bind.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
    },

    /// Read and edit draft functions and their schema edges.
    Draft {
        /// One draft operation (`list`, `create`, `get`, `update`, `delete`).
        #[command(subcommand)]
        command: DraftCommands,
    },

    /// Read and edit the project's language-neutral data schemas.
    Schema {
        /// One schema operation (`list`, `create`, `get`, `update`, `delete`, `links`).
        #[command(subcommand)]
        command: SchemaCommands,
    },

    /// Import and manage the user-owned project goal and its edit proposals.
    Goal {
        /// One goal operation (`list`, `import`, `show`, `approve`, `reject`).
        #[command(subcommand)]
        command: GoalCommands,
    },

    /// List and import detachable planning skills.
    Skill {
        /// One skill operation (`list`, `import`).
        #[command(subcommand)]
        command: SkillCommands,
    },

    /// List goal-driven per-patch plans.
    Plan {
        /// One plan operation (`list`).
        #[command(subcommand)]
        command: PlanCommands,
    },

    /// List and show project types/models (read-only in CLI v1).
    Type {
        /// One type operation (`list`, `show`).
        #[command(subcommand)]
        command: TypeCommands,
    },

    /// List and show project annotations (read-only in CLI v1).
    Annotation {
        /// One annotation operation (`list`, `show`).
        #[command(subcommand)]
        command: AnnotationCommands,
    },

    /// List and show Change Blueprints (read-only in CLI v1; apply/promote stay API/browser).
    Change {
        /// One change operation (`list`, `show`).
        #[command(subcommand)]
        command: ChangeCommands,
    },
}

/// Goal subcommands; import accepts JSON (`title`, `intent`, `constraints`) or plain text.
#[derive(Debug, Subcommand)]
pub enum GoalCommands {
    /// List every goal in a project and the active goal pointer.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Import a goal file and activate it.
    Import {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Goal file: JSON or plain text (first line title, rest intent).
        #[arg(long, value_name = "FILE")]
        file: PathBuf,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Show one goal with revisions and plans (default: the active goal).
    Show {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Goal id; defaults to the active goal.
        #[arg(long, value_name = "ID")]
        goal_id: Option<String>,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Approve a proposed goal revision.
    Approve {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Goal id.
        #[arg(long, value_name = "ID")]
        goal_id: String,
        /// Proposed revision number.
        #[arg(long)]
        revision: i64,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Reject a proposed goal revision.
    Reject {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Goal id.
        #[arg(long, value_name = "ID")]
        goal_id: String,
        /// Proposed revision number.
        #[arg(long)]
        revision: i64,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Skill subcommands; the builtin default is always listed.
#[derive(Debug, Subcommand)]
pub enum SkillCommands {
    /// List the builtin and custom skills and the active skill.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Import a custom skill from JSON or plain text and select it.
    Import {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Skill file: JSON (`name`, `description`, `instructions`) or plain text.
        #[arg(long, value_name = "FILE")]
        file: PathBuf,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Plan subcommands.
#[derive(Debug, Subcommand)]
pub enum PlanCommands {
    /// List saved plans, optionally for one goal.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Filter plans by goal id; defaults to every plan.
        #[arg(long, value_name = "ID")]
        goal_id: Option<String>,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Type/model subcommands (read-only parity v1).
#[derive(Debug, Subcommand)]
pub enum TypeCommands {
    /// List every type/model definition in a project.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Show one type/model definition by id.
    Show {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Type/model id.
        #[arg(long = "id", value_name = "ID")]
        type_id: String,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Annotation subcommands (read-only parity v1; apply/resolve stay API/browser).
#[derive(Debug, Subcommand)]
pub enum AnnotationCommands {
    /// List annotations with exact status counts; optional status filter.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Status filter: active, open, stale, resolved, dismissed or all.
        #[arg(long, value_name = "STATUS", default_value = "all")]
        status: String,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Show one annotation with replies and planned proposals.
    Show {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Annotation id.
        #[arg(long = "id", value_name = "ID")]
        annotation_id: String,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Change Blueprint subcommands (read-only parity v1).
#[derive(Debug, Subcommand)]
pub enum ChangeCommands {
    /// List Change Blueprints with status counts.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Status filter: all, preview, applied, promoted, rejected or stale.
        #[arg(long, value_name = "STATUS", default_value = "all")]
        status: String,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
    /// Show one Change Blueprint with its targeted patches.
    Show {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,
        /// Change Blueprint id.
        #[arg(long = "id", value_name = "ID")]
        change_id: String,
        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Schema subcommands; the create/update JSON is the same body the HTTP route takes.
#[derive(Debug, Subcommand)]
pub enum SchemaCommands {
    /// List every schema in a project, in creation order.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Create a schema from a JSON body.
    Create {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Schema JSON, `@file`, or `-` for stdin.
        #[arg(long, value_name = "JSON|@FILE|-")]
        schema: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Read one schema by id.
    Get {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Stable schema id.
        schema_id: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Replace a schema's fields and relations from a JSON body.
    Update {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Schema JSON with its `id`, `@file`, or `-` for stdin.
        #[arg(long, value_name = "JSON|@FILE|-")]
        schema: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Delete one schema while no other schema points at it.
    Delete {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Stable schema id.
        schema_id: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// List function-to-schema touchpoints inferred by the last scan.
    Links {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Draft subcommands; the create/update JSON is the same body the HTTP route takes.
#[derive(Debug, Subcommand)]
pub enum DraftCommands {
    /// List every draft in a project, in creation order.
    List {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Create a draft from a JSON body.
    Create {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Draft JSON, `@file`, or `-` for stdin.
        #[arg(long, value_name = "JSON|@FILE|-")]
        draft: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Read one draft by id.
    Get {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Stable draft id (`fn_` prefix).
        fn_id: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Replace a draft's inputs, steps and edges from a JSON body.
    Update {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Draft JSON with its `id`, `@file`, or `-` for stdin.
        #[arg(long, value_name = "JSON|@FILE|-")]
        draft: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },

    /// Delete one draft and its child rows.
    Delete {
        /// Project directory.
        #[arg(long, value_name = "DIR")]
        path: PathBuf,

        /// Stable draft id (`fn_` prefix).
        fn_id: String,

        /// SQLite store path; defaults to the per-user data directory.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,

        /// Print the result as a single JSON object.
        #[arg(long)]
        json: bool,
    },
}

/// Execution backend selected by `--invoke`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum InvokeKind {
    /// Return deterministic simulated traces without running project code.
    Simulate,
    /// Import and call the real function with `node`.
    Node,
    /// Import and call the real function with a Python 3 interpreter.
    Python,
    /// Import and call the real function with `go`.
    Go,
    /// Build and call the real function with `cargo`.
    Rust,
}

impl From<InvokeKind> for fnscope_server::InvokeMode {
    /// Maps the CLI value onto the server crate's invoke mode.
    fn from(kind: InvokeKind) -> Self {
        match kind {
            InvokeKind::Simulate => Self::Simulate,
            InvokeKind::Node => Self::Node,
            InvokeKind::Python => Self::Python,
            InvokeKind::Go => Self::Go,
            InvokeKind::Rust => Self::Rust,
        }
    }
}

impl Cli {
    /// Resolves a bare target (or no arguments at all) into an `Open` command.
    pub fn resolved_command(self) -> Commands {
        match self.command {
            Some(command) => command,
            None => Commands::Open {
                target_dir: self.target,
                port: self.port,
                host: self.host,
                no_watch: self.no_watch,
                invoke: self.invoke,
                enrich: self.enrich,
                model: self.model,
                workspace: self.workspace,
                scope: self.scope,
                default_scope: self.default_scope,
                db: self.db,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_accepts_all_options() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "scan",
            "./src",
            "--out",
            ".fnscope",
            "--enrich",
            "--model",
            "gpt-4o-mini",
            "--include",
            "**/*.ts",
            "--exclude",
            "**/*.test.ts",
        ])
        .expect("scan arguments should parse");

        match cli.command.expect("scan is a subcommand") {
            Commands::Scan {
                target_dir,
                out,
                db,
                enrich,
                model,
                include,
                exclude,
            } => {
                assert_eq!(target_dir, PathBuf::from("./src"));
                assert_eq!(out, Some(PathBuf::from(".fnscope")));
                assert!(db.is_none());
                assert!(enrich);
                assert_eq!(model.as_deref(), Some("gpt-4o-mini"));
                assert_eq!(include, vec!["**/*.ts"]);
                assert_eq!(exclude, vec!["**/*.test.ts"]);
            }
            other => panic!("expected Scan, got {other:?}"),
        }
    }

    #[test]
    fn bare_target_with_open_flags_resolves_to_open() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "./src",
            "--port",
            "4311",
            "--invoke",
            "node",
            "--no-watch",
        ])
        .expect("bare target arguments should parse");

        match cli.resolved_command() {
            Commands::Open {
                target_dir,
                port,
                no_watch,
                invoke,
                ..
            } => {
                assert_eq!(target_dir, Some(PathBuf::from("./src")));
                assert_eq!(port, 4311);
                assert!(no_watch);
                assert_eq!(invoke, InvokeKind::Node);
            }
            other => panic!("expected Open, got {other:?}"),
        }
    }

    #[test]
    fn open_without_target_uses_defaults() {
        let cli = Cli::try_parse_from(["fnscope", "open"]).expect("open should parse");
        let command = cli.resolved_command();

        match &command {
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
                assert_eq!(target_dir, &None);
                assert_eq!(*port, 4310);
                assert_eq!(host, "127.0.0.1");
                assert!(!no_watch);
                assert_eq!(*invoke, InvokeKind::Simulate);
                assert!(!enrich);
                assert!(model.is_none());
                assert!(workspace.is_none());
                assert!(scope.is_empty());
                assert!(default_scope.is_none());
                assert!(db.is_none());
            }
            other => panic!("expected Open, got {other:?}"),
        }
    }

    #[test]
    fn every_live_runner_mode_is_accepted() {
        for mode in ["simulate", "node", "python", "go", "rust"] {
            let cli = Cli::try_parse_from(["fnscope", "open", "--invoke", mode])
                .unwrap_or_else(|err| panic!("{mode} must parse: {err}"));
            match cli.resolved_command() {
                Commands::Open { invoke, .. } => {
                    assert_eq!(invoke.to_possible_value().unwrap().get_name(), mode)
                }
                other => panic!("expected Open, got {other:?}"),
            }
        }
    }

    #[test]
    fn invalid_invoke_mode_is_rejected() {
        assert!(Cli::try_parse_from(["fnscope", "open", "--invoke", "ruby"]).is_err());
        assert!(Cli::try_parse_from(["fnscope", "./src", "--invoke", "ruby"]).is_err());
    }

    #[test]
    fn open_parses_workspace_flags() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "open",
            "--workspace",
            "fnscope.workspace.json",
            "--scope",
            "alpha=alpha",
            "--scope",
            "beta=beta",
            "--default-scope",
            "beta",
        ])
        .expect("workspace flags should parse");

        match cli.command.expect("open is a subcommand") {
            Commands::Open {
                workspace,
                scope,
                default_scope,
                ..
            } => {
                assert_eq!(workspace, Some(PathBuf::from("fnscope.workspace.json")));
                assert_eq!(scope, vec!["alpha=alpha", "beta=beta"]);
                assert_eq!(default_scope.as_deref(), Some("beta"));
            }
            other => panic!("expected Open, got {other:?}"),
        }
    }

    #[test]
    fn bare_target_parses_workspace_flags() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "./src",
            "--workspace",
            "ws.json",
            "--scope",
            "alpha=alpha",
        ])
        .expect("bare workspace flags should parse");

        match cli.resolved_command() {
            Commands::Open {
                target_dir,
                workspace,
                scope,
                ..
            } => {
                assert_eq!(target_dir, Some(PathBuf::from("./src")));
                assert_eq!(workspace, Some(PathBuf::from("ws.json")));
                assert_eq!(scope, vec!["alpha=alpha"]);
            }
            other => panic!("expected Open, got {other:?}"),
        }
    }

    #[test]
    fn store_flags_parse_on_scan_open_projects_and_forget() {
        let scan =
            Cli::try_parse_from(["fnscope", "scan", "./src", "--db", "one.db"]).expect("scan db");
        match scan.command.expect("scan") {
            Commands::Scan { db, out, .. } => {
                assert_eq!(db, Some(PathBuf::from("one.db")));
                assert!(out.is_none());
            }
            other => panic!("expected Scan, got {other:?}"),
        }

        let open = Cli::try_parse_from(["fnscope", "open", "--db", "two.db"]).expect("open db");
        match open.command.expect("open") {
            Commands::Open { db, .. } => assert_eq!(db, Some(PathBuf::from("two.db"))),
            other => panic!("expected Open, got {other:?}"),
        }

        let projects =
            Cli::try_parse_from(["fnscope", "projects", "--db", "three.db"]).expect("projects");
        match projects.command.expect("projects") {
            Commands::Projects { db } => assert_eq!(db, Some(PathBuf::from("three.db"))),
            other => panic!("expected Projects, got {other:?}"),
        }

        let forget =
            Cli::try_parse_from(["fnscope", "forget", "./src", "--db", "four.db"]).expect("forget");
        match forget.command.expect("forget") {
            Commands::Forget { target_dir, db } => {
                assert_eq!(target_dir, PathBuf::from("./src"));
                assert_eq!(db, Some(PathBuf::from("four.db")));
            }
            other => panic!("expected Forget, got {other:?}"),
        }
    }

    #[test]
    fn check_parses_path_db_and_json() {
        let cli = Cli::try_parse_from([
            "fnscope", "check", "--path", "./demo", "--db", "one.db", "--json",
        ])
        .expect("check arguments should parse");

        match cli.command.expect("check is a subcommand") {
            Commands::Check { path, db, json } => {
                assert_eq!(path, PathBuf::from("./demo"));
                assert_eq!(db, Some(PathBuf::from("one.db")));
                assert!(json);
            }
            other => panic!("expected Check, got {other:?}"),
        }

        let human =
            Cli::try_parse_from(["fnscope", "check", "--path", "./demo"]).expect("check defaults");
        match human.command.expect("check") {
            Commands::Check { db, json, .. } => {
                assert!(db.is_none());
                assert!(!json);
            }
            other => panic!("expected Check, got {other:?}"),
        }
    }

    #[test]
    fn create_parses_every_flag() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "create",
            "--path",
            "./demo",
            "--name",
            "demo",
            "--language",
            "TypeScript",
            "--framework",
            "NestJS",
            "--database",
            "PostgreSQL + Prisma",
            "--notes",
            "orders API",
            "--db",
            "one.db",
            "--json",
        ])
        .expect("create arguments should parse");

        match cli.command.expect("create is a subcommand") {
            Commands::Create {
                path,
                name,
                language,
                framework,
                database,
                notes,
                db,
                json,
            } => {
                assert_eq!(path, PathBuf::from("./demo"));
                assert_eq!(name, "demo");
                assert_eq!(language, "TypeScript");
                assert_eq!(framework.as_deref(), Some("NestJS"));
                assert_eq!(database.as_deref(), Some("PostgreSQL + Prisma"));
                assert_eq!(notes.as_deref(), Some("orders API"));
                assert_eq!(db, Some(PathBuf::from("one.db")));
                assert!(json);
            }
            other => panic!("expected Create, got {other:?}"),
        }
    }

    #[test]
    fn create_requires_path_name_language_and_defaults_optionals() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "create",
            "--path",
            "p",
            "--name",
            "n",
            "--language",
            "Rust",
        ])
        .expect("create minimal arguments should parse");

        match cli.command.expect("create is a subcommand") {
            Commands::Create {
                framework,
                database,
                notes,
                db,
                json,
                ..
            } => {
                assert!(framework.is_none());
                assert!(database.is_none());
                assert!(notes.is_none());
                assert!(db.is_none());
                assert!(!json);
            }
            other => panic!("expected Create, got {other:?}"),
        }

        // path/name/language are required.
        assert!(
            Cli::try_parse_from(["fnscope", "create", "--name", "n", "--language", "Rust"])
                .is_err()
        );
    }

    #[test]
    fn env_parses_json_flag() {
        let with_json = Cli::try_parse_from(["fnscope", "env", "--json"]).expect("env --json");
        match with_json.command.expect("env is a subcommand") {
            Commands::Env { json } => assert!(json),
            other => panic!("expected Env, got {other:?}"),
        }

        let plain = Cli::try_parse_from(["fnscope", "env"]).expect("env");
        match plain.command.expect("env is a subcommand") {
            Commands::Env { json } => assert!(!json),
            other => panic!("expected Env, got {other:?}"),
        }
    }

    #[test]
    fn mcp_parses_flags_and_defaults() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "mcp",
            "--db",
            "mcp.db",
            "--scope",
            "project-demo",
            "--port",
            "0",
            "--host",
            "localhost",
        ])
        .expect("mcp arguments should parse");
        match cli.command.expect("mcp is a subcommand") {
            Commands::Mcp {
                db,
                scope,
                port,
                host,
            } => {
                assert_eq!(db, Some(PathBuf::from("mcp.db")));
                assert_eq!(scope.as_deref(), Some("project-demo"));
                assert_eq!(port, 0);
                assert_eq!(host, "localhost");
            }
            other => panic!("expected Mcp, got {other:?}"),
        }

        let defaults = Cli::try_parse_from(["fnscope", "mcp"]).expect("mcp defaults");
        match defaults.command.expect("mcp is a subcommand") {
            Commands::Mcp {
                db,
                scope,
                port,
                host,
            } => {
                assert!(db.is_none());
                assert!(scope.is_none());
                assert_eq!(port, 4310);
                assert_eq!(host, "127.0.0.1");
            }
            other => panic!("expected Mcp, got {other:?}"),
        }
    }

    #[test]
    fn schema_subcommands_parse_paths_ids_and_json_bodies() {
        let create = Cli::try_parse_from([
            "fnscope",
            "schema",
            "create",
            "--path",
            "app",
            "--schema",
            "@user.json",
            "--db",
            "team.db",
            "--json",
        ])
        .expect("schema create parses");
        match create.command.expect("schema is a subcommand") {
            Commands::Schema {
                command:
                    SchemaCommands::Create {
                        path,
                        schema,
                        db,
                        json,
                    },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert_eq!(schema, "@user.json");
                assert_eq!(db, Some(PathBuf::from("team.db")));
                assert!(json);
            }
            other => panic!("expected schema create, got {other:?}"),
        }

        let get = Cli::try_parse_from(["fnscope", "schema", "get", "--path", "app", "sch_user"])
            .expect("schema get parses");
        match get.command.expect("schema is a subcommand") {
            Commands::Schema {
                command:
                    SchemaCommands::Get {
                        path,
                        schema_id,
                        db,
                        json,
                    },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert_eq!(schema_id, "sch_user");
                assert!(db.is_none());
                assert!(!json);
            }
            other => panic!("expected schema get, got {other:?}"),
        }

        let links = Cli::try_parse_from(["fnscope", "schema", "links", "--path", "app", "--json"])
            .expect("schema links parses");
        match links.command.expect("schema is a subcommand") {
            Commands::Schema {
                command: SchemaCommands::Links { path, db, json },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert!(db.is_none());
                assert!(json);
            }
            other => panic!("expected schema links, got {other:?}"),
        }
    }

    #[test]
    fn draft_subcommands_parse_paths_ids_and_json_bodies() {
        let create = Cli::try_parse_from([
            "fnscope",
            "draft",
            "create",
            "--path",
            "app",
            "--draft",
            "@checkout.json",
            "--db",
            "team.db",
            "--json",
        ])
        .expect("draft create parses");
        match create.command.expect("draft is a subcommand") {
            Commands::Draft {
                command:
                    DraftCommands::Create {
                        path,
                        draft,
                        db,
                        json,
                    },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert_eq!(draft, "@checkout.json");
                assert_eq!(db, Some(PathBuf::from("team.db")));
                assert!(json);
            }
            other => panic!("expected draft create, got {other:?}"),
        }

        let get = Cli::try_parse_from(["fnscope", "draft", "get", "--path", "app", "dfn_checkout"])
            .expect("draft get parses");
        match get.command.expect("draft is a subcommand") {
            Commands::Draft {
                command:
                    DraftCommands::Get {
                        path,
                        fn_id,
                        db,
                        json,
                    },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert_eq!(fn_id, "dfn_checkout");
                assert!(db.is_none());
                assert!(!json);
            }
            other => panic!("expected draft get, got {other:?}"),
        }

        let list = Cli::try_parse_from(["fnscope", "draft", "list", "--path", "app"])
            .expect("draft list parses");
        assert!(matches!(
            list.command.expect("draft is a subcommand"),
            Commands::Draft {
                command: DraftCommands::List { .. }
            }
        ));
    }

    #[test]
    fn generate_accepts_path_dry_run_overwrite_db_and_json() {
        let cli = Cli::try_parse_from([
            "fnscope",
            "generate",
            "--path",
            "app",
            "--dry-run",
            "--overwrite",
            "--db",
            "team.db",
            "--json",
        ])
        .expect("generate parses");
        match cli.command.expect("generate is a subcommand") {
            Commands::Generate {
                path,
                dry_run,
                overwrite,
                db,
                json,
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert!(dry_run);
                assert!(overwrite);
                assert_eq!(db, Some(PathBuf::from("team.db")));
                assert!(json);
            }
            other => panic!("expected generate, got {other:?}"),
        }

        let plain = Cli::try_parse_from(["fnscope", "generate", "--path", "app"])
            .expect("plain generate parses");
        match plain.command.expect("generate is a subcommand") {
            Commands::Generate {
                dry_run, overwrite, ..
            } => {
                assert!(!dry_run);
                assert!(!overwrite);
            }
            other => panic!("expected generate, got {other:?}"),
        }
    }

    #[test]
    fn goal_skill_and_plan_subcommands_parse_imports_and_revisions() {
        let import = Cli::try_parse_from([
            "fnscope",
            "goal",
            "import",
            "--path",
            "app",
            "--file",
            "goal.json",
            "--json",
        ])
        .expect("goal import parses");
        match import.command.expect("goal is a subcommand") {
            Commands::Goal {
                command:
                    GoalCommands::Import {
                        path,
                        file,
                        db,
                        json,
                    },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert_eq!(file, PathBuf::from("goal.json"));
                assert!(db.is_none());
                assert!(json);
            }
            other => panic!("expected goal import, got {other:?}"),
        }

        let approve = Cli::try_parse_from([
            "fnscope",
            "goal",
            "approve",
            "--path",
            "app",
            "--goal-id",
            "goal_1",
            "--revision",
            "3",
        ])
        .expect("goal approve parses");
        match approve.command.expect("goal is a subcommand") {
            Commands::Goal {
                command:
                    GoalCommands::Approve {
                        goal_id, revision, ..
                    },
            } => {
                assert_eq!(goal_id, "goal_1");
                assert_eq!(revision, 3);
            }
            other => panic!("expected goal approve, got {other:?}"),
        }

        let skill = Cli::try_parse_from([
            "fnscope",
            "skill",
            "import",
            "--path",
            "app",
            "--file",
            "skill.json",
            "--db",
            "team.db",
        ])
        .expect("skill import parses");
        assert!(matches!(
            skill.command.expect("skill is a subcommand"),
            Commands::Skill {
                command: SkillCommands::Import { .. }
            }
        ));

        let type_show =
            Cli::try_parse_from(["fnscope", "type", "show", "--path", "app", "--id", "type_1"])
                .expect("type show parses");
        match type_show.command.expect("type is a subcommand") {
            Commands::Type {
                command:
                    TypeCommands::Show {
                        path, type_id, db, ..
                    },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert_eq!(type_id, "type_1");
                assert!(db.is_none());
            }
            other => panic!("expected type show, got {other:?}"),
        }

        let annotation_list = Cli::try_parse_from([
            "fnscope",
            "annotation",
            "list",
            "--path",
            "app",
            "--status",
            "active",
            "--json",
        ])
        .expect("annotation list parses");
        assert!(matches!(
            annotation_list.command.expect("annotation subcommand"),
            Commands::Annotation {
                command: AnnotationCommands::List { status, json: true, .. }
            } if status == "active"
        ));
        let change_show = Cli::try_parse_from([
            "fnscope", "change", "show", "--path", "app", "--id", "change_1",
        ])
        .expect("change show parses");
        assert!(matches!(
            change_show.command.expect("change subcommand"),
            Commands::Change {
                command: ChangeCommands::Show { change_id, .. }
            } if change_id == "change_1"
        ));

        let plans = Cli::try_parse_from([
            "fnscope",
            "plan",
            "list",
            "--path",
            "app",
            "--goal-id",
            "goal_1",
            "--json",
        ])
        .expect("plan list parses");
        match plans.command.expect("plan is a subcommand") {
            Commands::Plan {
                command:
                    PlanCommands::List {
                        path,
                        goal_id,
                        json,
                        ..
                    },
            } => {
                assert_eq!(path, PathBuf::from("app"));
                assert_eq!(goal_id.as_deref(), Some("goal_1"));
                assert!(json);
            }
            other => panic!("expected plan list, got {other:?}"),
        }
    }
}
