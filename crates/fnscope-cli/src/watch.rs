//! Live-reload support: poll a directory fingerprint and rescan when it moves.
//!
//! Keeping this out of `cli` and `main` means argument parsing and serving stay
//! readable, and the pure fingerprint function is easy to unit-test.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use anyhow::Result;
use fnscope_core::ScanOptions;
use fnscope_store::Store;
use sha2::{Digest, Sha256};

/// Hashes the relative paths, modified times and sizes of every file below `dir`.
///
/// Reading failures are returned to the caller so the watcher can warn and keep
/// the previous fingerprint instead of treating an unreadable tree as a change.
pub fn fingerprint(dir: &Path) -> Result<String> {
    let mut entries = Vec::new();
    collect_entries(dir, dir, &mut entries)?;
    entries.sort();
    let joined = entries.join("\n");
    Ok(hex::encode(Sha256::digest(joined.as_bytes())))
}

/// One store-backed scope watched by the shared polling loop.
#[derive(Clone)]
pub struct StoreWatchScope {
    /// Scope id used in log lines.
    pub id: String,
    /// Scanner options for this scope's root.
    pub options: ScanOptions,
    /// Relative root shown by the UI.
    pub display_root: String,
    /// Human label stored with the project.
    pub label: String,
    /// Optional note stored with the project.
    pub note: String,
    /// Shared store connection.
    pub store: Arc<Store>,
}

/// Spawns a detached background thread that rescans store-backed scopes.
pub fn spawn_store_watcher(scopes: Vec<StoreWatchScope>) -> Result<()> {
    std::thread::Builder::new()
        .name("fnscope-store-watch".to_string())
        .spawn(move || watch_store_loop(scopes))?;
    Ok(())
}

/// Recursively appends `relative|modified-nanos|length` triples for regular files.
fn collect_entries(root: &Path, dir: &Path, entries: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();

        if kind.is_dir() {
            collect_entries(root, &path, entries)?;
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let metadata = entry.metadata()?;
            let modified_nanos = metadata
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            entries.push(format!("{relative}|{modified_nanos}|{}", metadata.len()));
        }
    }
    Ok(())
}

/// Polls every store-backed scope; one failure never stops the rest.
fn watch_store_loop(scopes: Vec<StoreWatchScope>) {
    let mut last: Vec<Option<String>> = vec![None; scopes.len()];

    loop {
        std::thread::sleep(Duration::from_millis(500));

        for (index, scope) in scopes.iter().enumerate() {
            match fingerprint(&scope.options.target_dir) {
                Ok(current) => {
                    let changed = last[index]
                        .as_ref()
                        .is_some_and(|previous| *previous != current);
                    last[index] = Some(current);

                    if changed {
                        eprintln!("scope {} changed -> rescanning into store", scope.id);
                        if let Err(error) = scan_and_store(scope) {
                            eprintln!("warning: scope {} rescan failed: {error}", scope.id);
                        }
                    }
                }
                Err(error) => eprintln!(
                    "warning: cannot read {} for scope {} ({error}); treating as no change",
                    scope.options.target_dir.display(),
                    scope.id
                ),
            }
        }
    }
}

/// Rescans one store-backed root and replaces its project rows.
fn scan_and_store(scope: &StoreWatchScope) -> Result<()> {
    let (graph, _) = fnscope_core::scan(
        &scope.options,
        Path::new("."),
        chrono::Utc::now().to_rfc3339(),
    )?;
    scope.store.upsert_graph(
        &scope.options.target_dir,
        &scope.display_root,
        &scope.label,
        &scope.note,
        &graph,
    )?;
    Ok(())
}

/// Lists scope indices whose fingerprint changed since the previous poll.
#[cfg(test)]
fn changed_scope_indices(previous: &[Option<String>], current: &[String]) -> Vec<usize> {
    current
        .iter()
        .enumerate()
        .filter(|(index, fingerprint)| {
            previous
                .get(*index)
                .and_then(|value| value.as_ref())
                .is_some_and(|value| value.as_str() != fingerprint.as_str())
        })
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::Write,
        path::PathBuf,
        time::{Duration, SystemTime},
    };

    /// A uniquely named temp directory that always cleans itself up.
    struct TestDir(PathBuf);

    impl TestDir {
        /// Creates a fresh directory below the platform temp directory.
        fn new(label: &str) -> Self {
            let unique = format!(
                "fnscope-watch-{label}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        /// Borrows the directory path.
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Writes a file and pins its modified time so fingerprints are comparable.
    fn write_file(dir: &TestDir, name: &str, contents: &str, modified: SystemTime) {
        let path = dir.path().join(name);
        let mut file = fs::File::create(path).expect("create file");
        file.write_all(contents.as_bytes()).expect("write file");
        file.set_modified(modified).expect("set modified time");
    }

    #[test]
    fn fingerprint_is_equal_for_identical_dirs_and_changes_after_edit() {
        let first_time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later_time = first_time + Duration::from_secs(5);

        let first = TestDir::new("first");
        let second = TestDir::new("second");

        write_file(&first, "index.ts", "export const x = 1;", first_time);
        write_file(&second, "index.ts", "export const x = 1;", first_time);
        assert_eq!(
            fingerprint(first.path()).unwrap(),
            fingerprint(second.path()).unwrap()
        );

        write_file(&second, "index.ts", "export const x = 12345;", later_time);
        assert_ne!(
            fingerprint(first.path()).unwrap(),
            fingerprint(second.path()).unwrap()
        );
    }

    #[test]
    fn workspace_fingerprints_are_independent_per_scope() {
        let first_time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later_time = first_time + Duration::from_secs(5);
        let alpha = TestDir::new("workspace-alpha");
        let beta = TestDir::new("workspace-beta");

        write_file(&alpha, "main.ts", "export const x = 1;", first_time);
        write_file(&beta, "main.ts", "export const x = 2;", first_time);
        let before = [
            fingerprint(alpha.path()).unwrap(),
            fingerprint(beta.path()).unwrap(),
        ];

        write_file(&alpha, "main.ts", "export const x = 12345;", later_time);
        let after = [
            fingerprint(alpha.path()).unwrap(),
            fingerprint(beta.path()).unwrap(),
        ];

        assert_ne!(before[0], after[0]);
        assert_eq!(before[1], after[1]);
        assert_eq!(
            changed_scope_indices(
                &[Some(before[0].clone()), Some(before[1].clone())],
                &[after[0].clone(), after[1].clone()],
            ),
            vec![0]
        );
    }

    #[test]
    fn first_poll_is_not_reported_as_a_change() {
        let current = vec!["alpha".to_owned(), "beta".to_owned()];
        assert!(changed_scope_indices(&[None, None], &current).is_empty());
        assert_eq!(
            changed_scope_indices(&[Some("old".to_owned()), None], &current),
            vec![0]
        );
    }
}
