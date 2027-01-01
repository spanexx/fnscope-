use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::*;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use fnscope_model::{
    builtin_skill, builtin_skills, default_skill, is_builtin_skill_id, skill_folder_slug,
    skill_slug, Annotation, AnnotationAnchor, AnnotationCounts, AnnotationDetail, AnnotationReply,
    BlueprintSnapshot, CallerRef, ChangeBlueprint, ChangeCounts, ChangePatch, DraftFnInput,
    DraftFnRecord, DraftFnStep, EnrichCache, EnrichEntry, ErrorSpec, FnGraph, FnRecord,
    FnSchemaEdge, FunctionSchemaLink, GoalContext, GoalRecord, GoalRevision, GoalState, Parameter,
    PlanPatch, PlanRecord, ProjectBlueprint, Purity, ReturnField, ReturnShape, ScannedMerge,
    SchemaField, SchemaRecord, SchemaRelation, SkillRecord, Step, StepKind, SymbolBreadcrumb,
    TypeDefinition, DEFAULT_SKILL_ID, GOAL_FILE_PATH,
};
use rusqlite::{params, Connection, OptionalExtension};

/// Canonical project key: absolute, symlink-free, forward slashes.
pub fn canonical_root(path: &Path) -> Result<String> {
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("resolving project root {}", path.display()))?;
    Ok(root_text(&canonical))
}

/// Converts a canonical path to the text stored in SQLite.
pub(crate) fn root_text(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else if let Some(rest) = text.strip_prefix("//?/") {
        rest.to_owned()
    } else {
        text
    }
}

/// Stable registry id for a canonical project root (FNV-1a, 16 hex chars).
///
/// Store-owned rows keyed by scope id (sessions, watcher state, findings) must
/// use the same id the server exposes for the project, including on forget.
pub fn scope_id_for_root(root: &str) -> String {
    let mut hash = 14_695_981_039_346_656_037_u64;
    for byte in root.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    format!("project-{hash:016x}")
}

/// Per-user database path for the current platform.
pub fn default_path() -> PathBuf {
    if let Some(path) = env::var_os("FNSCOPE_DB") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if cfg!(target_os = "windows") {
        let base = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("USERPROFILE")
                    .map(|home| PathBuf::from(home).join("AppData").join("Local"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("fnscope").join(DB_FILE)
    } else if cfg!(target_os = "macos") {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("fnscope")
            .join(DB_FILE)
    } else {
        let base = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
            .or_else(|| {
                env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("fnscope").join(DB_FILE)
    }
}

/// A live workspace server record, written beside the store so clients can find the port and process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveServer {
    /// Loopback port the workspace server is bound to.
    pub port: u16,
    /// Host process id owning the server, used to detect a stale record.
    pub pid: u32,
    /// Canonical database path the server owns, so a client can reject a split store.
    pub db: Option<PathBuf>,
}

/// Path of the active-server file: `server.json` for the default store, a per-database
/// name for an explicit `--db`, so two stores in one directory never overwrite each other.
pub fn active_server_path(db_path: Option<&Path>) -> PathBuf {
    let db = db_path.map(Path::to_path_buf).unwrap_or_else(default_path);
    let parent = db.parent().unwrap_or_else(|| Path::new("."));
    let is_default = db_path.is_none() || same_path(&db, &default_path());
    if is_default {
        parent.join("server.json")
    } else {
        let name = db
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("fnscope.db");
        parent.join(format!("{name}.server.json"))
    }
}

/// Compares two paths without requiring either file to exist.
pub(crate) fn same_path(left: &Path, right: &Path) -> bool {
    fn absolute(path: &Path) -> PathBuf {
        fs::canonicalize(path).unwrap_or_else(|_| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                env::current_dir()
                    .map(|cwd| cwd.join(path))
                    .unwrap_or_else(|_| path.to_path_buf())
            }
        })
    }
    absolute(left) == absolute(right)
}

/// Writes the active-server record atomically, creating the parent directory when missing.
pub fn write_active_server(path: &Path, server: &ActiveServer) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("creating active-server directory {}", parent.display())
            })?;
        }
    }
    let mut value = serde_json::json!({ "port": server.port, "pid": server.pid });
    if let Some(db) = &server.db {
        value["db"] = serde_json::Value::String(db.to_string_lossy().into_owned());
    }
    let temp = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("server.json")
    ));
    fs::write(&temp, value.to_string())
        .with_context(|| format!("writing active-server record {}", temp.display()))?;
    let _ = fs::remove_file(path);
    fs::rename(&temp, path)
        .with_context(|| format!("installing active-server record {}", path.display()))
}

/// Reads the active-server record: `Ok(None)` for a missing file, an error for a malformed one.
pub fn read_active_server(path: &Path) -> Result<Option<ActiveServer>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("reading active-server record {}", path.display()));
        }
    };
    let value: serde_json::Value = serde_json::from_str(&text)
        .with_context(|| format!("parsing active-server record {}", path.display()))?;
    let port = value
        .get("port")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow::anyhow!("active-server record is missing a valid \"port\""))?;
    let pid = value
        .get("pid")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow::anyhow!("active-server record is missing a valid \"pid\""))?;
    let port = u16::try_from(port)
        .map_err(|_| anyhow::anyhow!("active-server port {port} is out of range"))?;
    let pid = u32::try_from(pid)
        .map_err(|_| anyhow::anyhow!("active-server pid {pid} is out of range"))?;
    let db = value.get("db").and_then(|v| v.as_str()).map(PathBuf::from);
    Ok(Some(ActiveServer { port, pid, db }))
}

/// Removes the active-server record, ignoring a missing file.
pub fn remove_active_server(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => {
            Err(err).with_context(|| format!("removing active-server record {}", path.display()))
        }
    }
}
