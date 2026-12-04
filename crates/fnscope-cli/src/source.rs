//! Turns a public GitHub URL into a local checkout the scanner can read.
//!
//! The scanner stays local-only: a URL is cloned into the app cache with a
//! shallow checkout, then the normal scan pipeline runs on those files. Git is
//! the only external command, and it never runs repository code.

use std::{
    env, fs,
    io::{IsTerminal, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, bail, Context, Result};

const CACHE_ENV: &str = "FNSCOPE_CACHE";
const GIT_TIMEOUT: Duration = Duration::from_secs(180);

/// A parsed `https://github.com/<owner>/<repo>[/tree/<ref>[/<folder>]]` URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GithubSource {
    pub owner: String,
    pub repo: String,
    pub reference: Option<String>,
    pub path: Option<String>,
    pub url: String,
}

impl GithubSource {
    /// Parses a repository or folder URL and rejects ambiguous or unsafe parts.
    pub(crate) fn parse(input: &str) -> Result<Self> {
        let input = input.trim();
        let clean = input
            .split(['?', '#'])
            .next()
            .unwrap_or(input)
            .trim_end_matches('/');
        let rest = clean
            .strip_prefix("https://github.com/")
            .or_else(|| clean.strip_prefix("http://github.com/"))
            .or_else(|| clean.strip_prefix("https://www.github.com/"))
            .or_else(|| clean.strip_prefix("http://www.github.com/"))
            .ok_or_else(|| anyhow!("only https://github.com/<owner>/<repo> URLs are supported"))?;
        let mut parts = rest.split('/').filter(|part| !part.is_empty());
        let owner = parts
            .next()
            .ok_or_else(|| anyhow!("GitHub URL is missing the owner"))?;
        let repo = parts
            .next()
            .ok_or_else(|| anyhow!("GitHub URL is missing the repository"))?;
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        validate_segment("owner", owner)?;
        validate_segment("repository", repo)?;

        let mut reference = None;
        let mut path = None;
        if let Some(kind) = parts.next() {
            match kind {
                "tree" => {
                    let ref_part = parts
                        .next()
                        .ok_or_else(|| anyhow!("GitHub tree URL is missing a branch or tag"))?;
                    validate_ref(ref_part)?;
                    reference = Some(ref_part.to_owned());
                    let folder = parts.collect::<Vec<_>>();
                    if !folder.is_empty() {
                        path = Some(validate_folder(&folder)?);
                    }
                }
                "blob" => {
                    // fnscope scans directories; a file URL maps to its containing folder.
                    let ref_part = parts
                        .next()
                        .ok_or_else(|| anyhow!("GitHub file URL is missing a branch or tag"))?;
                    validate_ref(ref_part)?;
                    reference = Some(ref_part.to_owned());
                    let file = parts.collect::<Vec<_>>();
                    if file.is_empty() {
                        bail!("GitHub file URL is missing a file path");
                    }
                    let folder = validate_folder(&file)?;
                    if let Some(parent) = folder.rsplit_once('/').map(|(parent, _)| parent) {
                        path = Some(parent.to_owned());
                    }
                }
                _ => bail!("unsupported GitHub URL path; use /tree/<ref>/<folder>"),
            }
        }

        Ok(Self {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            reference,
            path,
            url: clean.to_owned(),
        })
    }

    /// Human label and stored relative root.
    fn display(&self) -> String {
        let mut out = format!("{}/{}", self.owner, self.repo);
        if let Some(path) = &self.path {
            out.push('/');
            out.push_str(path);
        }
        out
    }

    /// HTTPS URL Git clones from; `.git` is optional in GitHub URLs.
    fn clone_url(&self) -> String {
        format!("https://github.com/{}/{}.git", self.owner, self.repo)
    }

    /// Stable cache directory name; includes ref/path so different folders do not collide.
    fn cache_key(&self) -> String {
        format!(
            "{}-{}-{}",
            slug(&self.owner),
            slug(&self.repo),
            stable_hash(&format!(
                "{}|{}|{}",
                self.clone_url(),
                self.reference.as_deref().unwrap_or(""),
                self.path.as_deref().unwrap_or("")
            ))
        )
    }
}

/// A local directory to scan plus the names the UI should show.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedSource {
    pub scan_dir: PathBuf,
    pub display_root: String,
    pub label: String,
    pub note: String,
    pub remote: bool,
}

/// Resolves a local path or a GitHub URL into a scannable directory.
pub(crate) fn resolve(target: &Path, db: Option<&Path>) -> Result<ResolvedSource> {
    let raw = target.as_os_str().to_string_lossy();
    if !raw.starts_with("http://") && !raw.starts_with("https://") {
        return Ok(local_source(target));
    }
    let source = GithubSource::parse(&raw)?;
    let root = cache_root(db);
    let checkout = ensure_checkout(&source, &root)?;
    let scan_dir = match &source.path {
        Some(path) => checkout.join(path),
        None => checkout,
    };
    if !scan_dir.is_dir() {
        bail!(
            "GitHub folder not found: {} (check the branch and path)",
            source.display()
        );
    }
    Ok(ResolvedSource {
        scan_dir,
        display_root: source.display(),
        label: source.display(),
        note: source.url.clone(),
        remote: true,
    })
}

/// Local sources keep the existing display-root rules.
fn local_source(target: &Path) -> ResolvedSource {
    let display_root = target
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(".")
        .to_owned();
    ResolvedSource {
        scan_dir: target.to_path_buf(),
        display_root,
        label: String::new(),
        note: String::new(),
        remote: false,
    }
}

/// App cache: `<data dir>/repos`, or `FNSCOPE_CACHE` when set.
fn cache_root(db: Option<&Path>) -> PathBuf {
    if let Some(path) = env::var_os(CACHE_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    let base = db
        .and_then(Path::parent)
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| {
            fnscope_store::default_path()
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("repos")
}

/// Clones or refreshes the cache checkout for one parsed URL.
fn ensure_checkout(source: &GithubSource, root: &Path) -> Result<PathBuf> {
    fs::create_dir_all(root)
        .with_context(|| format!("could not create GitHub cache at {}", root.display()))?;
    let dest = root.join(source.cache_key());
    let cached = dest.join(".git").is_dir();
    println!(
        "GitHub: {} {} ...",
        if cached { "refreshing" } else { "cloning" },
        source.display()
    );
    if !cached {
        if dest.exists() {
            fs::remove_dir_all(&dest)
                .with_context(|| format!("could not clear cache at {}", dest.display()))?;
        }
        clone_checkout(
            &source.clone_url(),
            source.reference.as_deref(),
            source.path.as_deref(),
            &dest,
        )?;
    } else {
        fetch_checkout(&source.clone_url(), source.reference.as_deref(), &dest)?;
    }
    if let Some(path) = &source.path {
        run_git(&[
            "-C".to_owned(),
            dest.to_string_lossy().into_owned(),
            "sparse-checkout".to_owned(),
            "set".to_owned(),
            path.clone(),
        ])?;
    }
    Ok(dest)
}

/// Initial shallow clone. A folder URL gets a blobless sparse checkout.
fn clone_checkout(
    clone_url: &str,
    reference: Option<&str>,
    path: Option<&str>,
    dest: &Path,
) -> Result<()> {
    let mut args = vec!["clone".to_owned(), "--depth".to_owned(), "1".to_owned()];
    if path.is_some() {
        args.push("--filter=blob:none".to_owned());
        args.push("--sparse".to_owned());
    }
    if let Some(reference) = reference {
        args.push("--branch".to_owned());
        args.push(reference.to_owned());
    }
    args.push(clone_url.to_owned());
    args.push(dest.to_string_lossy().into_owned());
    run_git(&args)
}

/// Refresh an existing cache and detach at the fetched commit.
fn fetch_checkout(clone_url: &str, reference: Option<&str>, dest: &Path) -> Result<()> {
    let dest = dest.to_string_lossy().into_owned();
    let mut fetch = vec![
        "-C".to_owned(),
        dest.clone(),
        "fetch".to_owned(),
        "--depth".to_owned(),
        "1".to_owned(),
        clone_url.to_owned(),
    ];
    if let Some(reference) = reference {
        fetch.push(reference.to_owned());
    }
    run_git(&fetch)?;
    run_git(&[
        "-C".to_owned(),
        dest,
        "checkout".to_owned(),
        "--force".to_owned(),
        "--detach".to_owned(),
        "FETCH_HEAD".to_owned(),
    ])?;
    Ok(())
}

/// Runs Git without a shell, a credential prompt, or an unbounded wait.
fn run_git(args: &[String]) -> Result<()> {
    let mut child = Command::new("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| anyhow!("git is required for GitHub URLs: {error}"))?;
    let started = Instant::now();
    let interactive = std::io::stdout().is_terminal();
    let label = git_label(args);
    let mut shown_seconds = 0_u64;
    let mut spinner_shown = false;
    loop {
        if child
            .try_wait()
            .context("could not check the git process")?
            .is_some()
        {
            let output = child
                .wait_with_output()
                .context("could not read the git result")?;
            if spinner_shown {
                println!();
            }
            if output.status.success() {
                return Ok(());
            }
            let detail = String::from_utf8_lossy(&output.stderr);
            bail!(
                "git {} failed: {}",
                args.first().map(String::as_str).unwrap_or("command"),
                tail(&detail)
            );
        }
        let elapsed = started.elapsed();
        if interactive {
            let seconds = elapsed.as_secs();
            if seconds > shown_seconds {
                print!("\r  {label}... {seconds}s");
                let _ = std::io::stdout().flush();
                shown_seconds = seconds;
                spinner_shown = true;
            }
        }
        if elapsed > GIT_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            if spinner_shown {
                println!();
            }
            bail!("git timed out after {} seconds", GIT_TIMEOUT.as_secs());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Short activity label for the Git spinner.
fn git_label(args: &[String]) -> &'static str {
    if args.iter().any(|arg| arg == "clone") {
        "cloning"
    } else if args.iter().any(|arg| arg == "fetch") {
        "fetching"
    } else if args.iter().any(|arg| arg == "checkout") {
        "checking out"
    } else if args.iter().any(|arg| arg == "sparse-checkout") {
        "selecting folder"
    } else {
        "git"
    }
}

/// Keeps the useful end of a Git error without dumping a whole transcript.
fn tail(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= 600 {
        return trimmed.to_owned();
    }
    trimmed
        .chars()
        .rev()
        .take(600)
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}

/// Rejects empty, traversal and separator characters in owner/repo segments.
fn validate_segment(kind: &str, value: &str) -> Result<()> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value
            .chars()
            .any(|ch| ch == '/' || ch == '\\' || ch == ':' || ch == '\0' || ch.is_whitespace())
    {
        bail!("invalid GitHub {kind}: {value:?}");
    }
    Ok(())
}

/// Basic Git ref guard; branch names with slashes are intentionally out of scope.
fn validate_ref(value: &str) -> Result<()> {
    if value.is_empty()
        || value.starts_with('-')
        || value.starts_with('.')
        || value.contains("..")
        || value
            .chars()
            .any(|ch| matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\') || ch.is_whitespace())
    {
        bail!("invalid GitHub branch: {value:?}");
    }
    Ok(())
}

/// A folder path must stay inside the checkout.
fn validate_folder(parts: &[&str]) -> Result<String> {
    let mut clean = Vec::new();
    for part in parts {
        if part.is_empty()
            || *part == "."
            || *part == ".."
            || part.chars().any(|ch| ch == '\\' || ch == '\0')
        {
            bail!("invalid GitHub folder path");
        }
        clean.push(*part);
    }
    let path = clean.join("/");
    if Path::new(&path)
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        bail!("invalid GitHub folder path");
    }
    Ok(path)
}

/// Lowercase ASCII slug for cache directory readability.
fn slug(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_owned()
}

/// FNV-1a keeps cache keys stable without another dependency.
fn stable_hash(value: &str) -> String {
    let mut hash = 14_695_981_039_346_656_037_u64;
    for byte in value.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_repository_url() {
        let source = GithubSource::parse("https://github.com/owner/repo").expect("repo");
        assert_eq!(source.owner, "owner");
        assert_eq!(source.repo, "repo");
        assert!(source.reference.is_none());
        assert!(source.path.is_none());
        assert_eq!(source.display(), "owner/repo");
    }

    #[test]
    fn parses_a_branch_and_folder_url() {
        let source =
            GithubSource::parse("https://github.com/owner/repo/tree/main/src/lib").expect("tree");
        assert_eq!(source.reference.as_deref(), Some("main"));
        assert_eq!(source.path.as_deref(), Some("src/lib"));
        assert_eq!(source.display(), "owner/repo/src/lib");
    }

    #[test]
    fn accepts_dot_git_and_maps_a_file_to_its_folder() {
        let source = GithubSource::parse("https://github.com/owner/repo.git").expect("repo");
        assert_eq!(source.repo, "repo");
        let file = GithubSource::parse(
            "https://github.com/owner/repo/blob/main/frontend/src/app/shell/shell.component.ts",
        )
        .expect("file URL");
        assert_eq!(file.reference.as_deref(), Some("main"));
        assert_eq!(file.path.as_deref(), Some("frontend/src/app/shell"));
        assert_eq!(file.display(), "owner/repo/frontend/src/app/shell");
    }

    #[test]
    fn rejects_other_hosts_and_traversal() {
        assert!(GithubSource::parse("https://gitlab.com/owner/repo").is_err());
        assert!(GithubSource::parse("https://github.com/owner/repo/tree/main/../etc").is_err());
        assert!(GithubSource::parse("https://github.com/../repo").is_err());
    }

    #[test]
    fn clones_and_refreshes_a_local_remote() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let base = env::temp_dir().join(format!("fnscope-source-{}-{nanos}", std::process::id()));
        let remote = base.join("remote");
        fs::create_dir_all(remote.join("src")).expect("remote tree");
        fs::write(remote.join("src/a.ts"), "one").expect("first file");
        run_git(&["init".to_owned(), remote.to_string_lossy().into_owned()]).expect("git init");
        run_git(&[
            "-C".to_owned(),
            remote.to_string_lossy().into_owned(),
            "add".to_owned(),
            ".".to_owned(),
        ])
        .expect("git add");
        run_git(&[
            "-C".to_owned(),
            remote.to_string_lossy().into_owned(),
            "-c".to_owned(),
            "user.name=fnscope".to_owned(),
            "-c".to_owned(),
            "user.email=fnscope@example.test".to_owned(),
            "commit".to_owned(),
            "-m".to_owned(),
            "one".to_owned(),
        ])
        .expect("git commit");
        let url = remote.to_string_lossy().into_owned();
        let dest = base.join("cache");
        clone_checkout(&url, None, None, &dest).expect("clone");
        assert_eq!(
            fs::read_to_string(dest.join("src/a.ts")).expect("cloned file"),
            "one"
        );
        fs::write(remote.join("src/a.ts"), "two").expect("second file");
        run_git(&[
            "-C".to_owned(),
            remote.to_string_lossy().into_owned(),
            "add".to_owned(),
            ".".to_owned(),
        ])
        .expect("git add two");
        run_git(&[
            "-C".to_owned(),
            remote.to_string_lossy().into_owned(),
            "-c".to_owned(),
            "user.name=fnscope".to_owned(),
            "-c".to_owned(),
            "user.email=fnscope@example.test".to_owned(),
            "commit".to_owned(),
            "-m".to_owned(),
            "two".to_owned(),
        ])
        .expect("git commit two");
        fetch_checkout(&url, None, &dest).expect("fetch");
        assert_eq!(
            fs::read_to_string(dest.join("src/a.ts")).expect("refreshed file"),
            "two"
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn cache_keys_include_the_ref_and_folder() {
        let repo = GithubSource::parse("https://github.com/owner/repo").expect("repo");
        let main = GithubSource::parse("https://github.com/owner/repo/tree/main").expect("main");
        let folder =
            GithubSource::parse("https://github.com/owner/repo/tree/main/src").expect("folder");
        assert_ne!(repo.cache_key(), main.cache_key());
        assert_ne!(main.cache_key(), folder.cache_key());
        assert_eq!(repo.cache_key(), repo.cache_key());
    }
}
