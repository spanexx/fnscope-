use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Largest file the editor may read or save.
pub(crate) const MAX_EDITABLE_BYTES: usize = 2 * 1024 * 1024;
/// Upper bound on one file-inventory response.
const MAX_LISTED_FILES: usize = 5000;
/// Directories the inventory and editor never traverse.
const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "dist",
    "target",
    ".fnscope",
    "__pycache__",
];
/// Extensions treated as binary even when no NUL byte is seen in the prefix.
const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "pdf", "zip", "gz", "tar", "7z", "rar",
    "exe", "dll", "so", "dylib", "bin", "wasm", "mp3", "mp4", "wav", "ogg", "mov", "avi", "ttf",
    "otf", "woff", "woff2", "db", "sqlite", "sqlite3", "class", "jar", "pyc",
];
/// Guard against pathological directory depth or symlink loops.
const MAX_WALK_DEPTH: usize = 32;

/// One file row in `GET /api/scopes/{id}/files`.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ScopeFileEntry {
    /// Project-relative path with forward slashes.
    pub(crate) path: String,
    /// Byte length of the file on disk.
    pub(crate) size: u64,
    /// Modification time in milliseconds since the Unix epoch.
    pub(crate) mtime_ms: u64,
    /// Display language label inferred from the path.
    pub(crate) language: String,
}

/// Converts file metadata to epoch milliseconds, or 0 when unavailable.
pub(crate) fn mtime_ms(metadata: &std::fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

/// True when a path carries a known binary extension.
pub(crate) fn has_binary_extension(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    BINARY_EXTENSIONS.contains(&ext.as_str())
}

fn extension_is_known_text(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.starts_with(".env") {
        return true;
    }
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "ts" | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "rs"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "cs"
            | "rb"
            | "php"
            | "c"
            | "h"
            | "cpp"
            | "cc"
            | "hpp"
            | "swift"
            | "sh"
            | "json"
            | "md"
            | "markdown"
            | "toml"
            | "yaml"
            | "yml"
            | "css"
            | "html"
            | "htm"
            | "sql"
            | "prisma"
    )
}

fn is_binary(path: &Path) -> bool {
    if has_binary_extension(path) {
        return true;
    }
    // Known source/text extensions skip the 8 KiB content sniff; GET still
    // enforces full UTF-8/NUL validity before editing.
    if extension_is_known_text(path) {
        return false;
    }
    let Ok(mut file) = File::open(path) else {
        return true;
    };
    let mut buffer = [0u8; 8192];
    let Ok(read) = file.read(&mut buffer) else {
        return true;
    };
    let bytes = &buffer[..read];
    bytes.contains(&0) || (read < buffer.len() && std::str::from_utf8(bytes).is_err())
}

fn language_for_path(path: &str) -> &'static str {
    let name = Path::new(path)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.starts_with(".env") {
        return "Env";
    }
    let ext = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "ts" => "TypeScript",
        "tsx" => "TSX",
        "js" | "mjs" | "cjs" => "JavaScript",
        "jsx" => "JSX",
        "rs" => "Rust",
        "py" => "Python",
        "go" => "Go",
        "java" => "Java",
        "kt" => "Kotlin",
        "cs" => "C#",
        "rb" => "Ruby",
        "php" => "PHP",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" => "C++",
        "swift" => "Swift",
        "sh" => "Shell",
        "json" => "JSON",
        "md" | "markdown" => "Markdown",
        "toml" => "TOML",
        "yaml" | "yml" => "YAML",
        "css" => "CSS",
        "html" | "htm" => "HTML",
        "sql" => "SQL",
        "prisma" => "Prisma",
        _ => "Other",
    }
}

fn walk_files(
    dir: &Path,
    root: &Path,
    out: &mut Vec<ScopeFileEntry>,
    truncated: &mut bool,
    depth: usize,
) {
    let Ok(reader) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = reader.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(".fnscope-tmp-") || name.starts_with(".fnscope-bak-") {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            if depth >= MAX_WALK_DEPTH || IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }
            walk_files(&path, root, out, truncated, depth + 1);
            if *truncated {
                return;
            }
            continue;
        }
        if !kind.is_file() {
            continue;
        }
        if is_binary(&path) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if out.len() >= MAX_LISTED_FILES {
            *truncated = true;
            return;
        }
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(ScopeFileEntry {
            language: language_for_path(&relative).to_owned(),
            path: relative,
            size: metadata.len(),
            mtime_ms: mtime_ms(&metadata),
        });
    }
}

/// Walks a project root and returns its bounded, sorted file inventory.
pub(crate) fn list_scope_files_sync(root: &Path) -> (Vec<ScopeFileEntry>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    walk_files(root, root, &mut out, &mut truncated, 0);
    out.sort_by(|left, right| left.path.cmp(&right.path));
    (out, truncated)
}

fn walk_directories(dir: &Path, root: &Path, out: &mut Vec<String>, depth: usize) {
    let Ok(reader) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = reader.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() || !kind.is_dir() || depth >= MAX_WALK_DEPTH {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if IGNORED_DIRS.contains(&name.as_str())
            || name.starts_with(".fnscope-tmp-")
            || name.starts_with(".fnscope-bak-")
        {
            continue;
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(relative);
        if out.len() >= MAX_LISTED_FILES {
            return;
        }
        walk_directories(&path, root, out, depth + 1);
        if out.len() >= MAX_LISTED_FILES {
            return;
        }
    }
}

/// Walks a project root and returns sorted directory paths, including empty folders.
pub(crate) fn list_scope_directories_sync(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    walk_directories(root, root, &mut out, 0);
    out.sort();
    out
}
