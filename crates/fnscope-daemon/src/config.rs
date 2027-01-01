//! Filesystem layout and listener configuration for one daemon store.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// All paths and bind settings a daemon runtime needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonConfig {
    /// SQLite store owned by the daemon.
    pub db_path: PathBuf,
    /// Loopback listener address; port 0 lets the OS assign a free port.
    pub bind: SocketAddr,
    /// Atomic discovery record (`daemon.json`).
    pub discovery_path: PathBuf,
    /// User-only bearer token file.
    pub token_path: PathBuf,
    /// Singleton lock file.
    pub lock_path: PathBuf,
    /// Append-only daemon log.
    pub log_path: PathBuf,
}

impl DaemonConfig {
    /// Derives daemon paths beside one store; explicit stores get a prefixed set.
    pub fn for_db(db: Option<&Path>, bind: SocketAddr) -> Self {
        let default_db = fnscope_store::default_path();
        let db_path = db
            .map(Path::to_path_buf)
            .unwrap_or_else(|| default_db.clone());
        let parent = db_path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let is_default = db.is_none() || same_path(&db_path, &default_db);
        let stem = if is_default {
            "daemon".to_owned()
        } else {
            let name = db_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("fnscope.db");
            format!("{name}.daemon")
        };
        Self {
            db_path,
            bind,
            discovery_path: parent.join(format!("{stem}.json")),
            token_path: parent.join(format!("{stem}.token")),
            lock_path: parent.join(format!("{stem}.lock")),
            log_path: parent.join(format!("{stem}.log")),
        }
    }

    /// Default daemon config for the per-user store on a loopback ephemeral port.
    pub fn default_loopback() -> Self {
        Self::for_db(None, SocketAddr::from(([127, 0, 0, 1], 0)))
    }

    /// Creates the parent directories for the store, discovery, token and log files.
    pub fn ensure_dirs(&self) -> anyhow::Result<()> {
        for path in [
            &self.discovery_path,
            &self.token_path,
            &self.lock_path,
            &self.log_path,
            &self.db_path,
        ] {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
        }
        Ok(())
    }

    /// Rotates a log that grew past two megabytes before starting a new run.
    pub fn prepare_log(&self) -> anyhow::Result<()> {
        if let Ok(metadata) = std::fs::metadata(&self.log_path) {
            if metadata.len() > 2 * 1024 * 1024 {
                let rotated = self.log_path.with_extension("log.1");
                let _ = std::fs::remove_file(&rotated);
                let _ = std::fs::rename(&self.log_path, rotated);
            }
        }
        Ok(())
    }
}

/// Compares two paths after making them absolute without requiring existence.
fn same_path(left: &Path, right: &Path) -> bool {
    fn absolute(path: &Path) -> PathBuf {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    }
    absolute(left) == absolute(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_store_paths_are_prefixed_beside_the_database() {
        let config = DaemonConfig::for_db(
            Some(Path::new("/tmp/work/fnscope.db")),
            "127.0.0.1:4311".parse().expect("address"),
        );
        assert_eq!(
            config.discovery_path,
            Path::new("/tmp/work/fnscope.db.daemon.json")
        );
        assert_eq!(
            config.token_path,
            Path::new("/tmp/work/fnscope.db.daemon.token")
        );
        assert_eq!(
            config.lock_path,
            Path::new("/tmp/work/fnscope.db.daemon.lock")
        );
        assert_eq!(
            config.log_path,
            Path::new("/tmp/work/fnscope.db.daemon.log")
        );
    }
}
