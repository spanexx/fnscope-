//! Deterministic scanner orchestration over a source tree.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use fnscope_model::{
    CallerRef, FnGraph, FnRecord, FunctionSchemaLink, Parameter, Purity, ReturnShape, SchemaField,
    SchemaRecord, SchemaRelation, Step,
};
use fnscope_parser::{
    registry, BodyAnalysis, DiscoveredFn, LanguageAdapter, Registry, SchemaCandidate,
};
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};

use crate::{ast_hash, make_id};

/// Which files a scan reads and what output path it advertises.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScanOptions {
    /// Directory walked recursively; paths in the graph are relative to it.
    pub target_dir: PathBuf,
    /// Glob patterns that admit a file when any one matches.
    pub includes: Vec<String>,
    /// Glob patterns that reject a file when any one matches.
    pub excludes: Vec<String>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            target_dir: PathBuf::from("."),
            includes: vec![
                "**/*.ts",
                "**/*.tsx",
                "**/*.js",
                "**/*.jsx",
                "**/*.rs",
                "**/*.py",
                "**/*.go",
                "**/*.java",
                "**/*.c",
                "**/*.cpp",
                "**/*.cc",
                "**/*.cs",
                "**/*.kt",
                "**/*.php",
                "**/*.rb",
                "**/*.swift",
                // Schema-only formats: read for models, never for functions.
                "**/*.prisma",
                "**/*.sql",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            excludes: vec![
                "**/node_modules/**",
                "**/dist/**",
                // Cargo's build directory holds generated sources, not authored code.
                "**/target/**",
                "**/.fnscope/**",
                // Python's bytecode cache holds generated modules, not authored code.
                "**/__pycache__/**",
                "**/*.test.ts",
                "**/*.test.tsx",
                "**/*.spec.ts",
                "**/*.spec.tsx",
                "**/.*/**",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        }
    }
}

/// Counts and non-fatal problems produced by a scan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScanReport {
    /// Path where [`crate::write_manifest`] will place the graph.
    pub manifest_path: PathBuf,
    /// Number of functions written into the graph.
    pub function_count: usize,
    /// Number of source files that were read successfully.
    pub file_count: usize,
    /// Human-readable notes for skipped files and directories.
    pub warnings: Vec<String>,
    /// Schema candidates extracted beside the function graph (additive).
    pub schemas: Vec<SchemaRecord>,
    /// Inferred function-to-schema touchpoints (additive).
    pub schema_links: Vec<FunctionSchemaLink>,
}

/// One parsed file before ids and body analysis are assigned.
///
/// The adapter is the only language-specific value that crosses into core.
struct ScannedFile<'a> {
    relative: String,
    module: String,
    adapter: &'a dyn LanguageAdapter,
    source: String,
    found: Vec<DiscoveredFn>,
    ids: Vec<String>,
}

/// One function with its resolved body and the context needed to emit a record.
struct AnalyzedFn {
    id: String,
    relative: String,
    module: String,
    found: DiscoveredFn,
    body: BodyAnalysis,
}

/// Compiles user-supplied glob patterns into a deterministic matcher.
fn build_glob_set(patterns: &[String], label: &str) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let glob =
            Glob::new(pattern).with_context(|| format!("invalid {label} glob {pattern:?}"))?;
        builder.add(glob);
    }
    builder.build().context("building glob set")
}

/// Returns a POSIX-style path relative to the scan root for diagnostics.
fn display_relative(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Directory names whose contents are never authored source. Pruning them
/// before `read_dir` keeps a full-repository scan fast instead of walking
/// `target` and `node_modules` only to reject every file inside.
const PRUNED_DIRS: [&str; 11] = [
    "target",
    "node_modules",
    ".git",
    ".fnscope",
    ".venv",
    "venv",
    "__pycache__",
    "dist",
    "build",
    ".next",
    ".turbo",
];

/// True for a directory name the scanner must not descend into.
fn is_pruned_dir(name: &str) -> bool {
    PRUNED_DIRS.contains(&name)
}

/// Visits every included source file under `root` with the scanner's own
/// pruning, exclude globs and symlink rules.
///
/// The watcher and any future live-sync poll must share this walk with the
/// scanner; a separate walk would drift and hash `target` or follow links.
pub fn walk_source_files(
    root: &Path,
    options: &ScanOptions,
    visit: &mut dyn FnMut(&Path, &std::fs::Metadata),
) -> Result<()> {
    let includes = build_glob_set(&options.includes, "include")?;
    let excludes = build_glob_set(&options.excludes, "exclude")?;
    let mut warnings = Vec::new();
    walk_source_dir(root, root, &includes, &excludes, visit, &mut warnings);
    Ok(())
}

/// Shared recursive walk; `visit` receives every included regular file.
fn walk_source_dir(
    dir: &Path,
    root: &Path,
    includes: &GlobSet,
    excludes: &GlobSet,
    visit: &mut dyn FnMut(&Path, &std::fs::Metadata),
    warnings: &mut Vec<String>,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            warnings.push(format!(
                "skipping unreadable directory {}: {err}",
                display_relative(dir, root)
            ));
            return;
        }
    };

    let mut paths = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => paths.push(entry.path()),
            Err(err) => warnings.push(format!(
                "skipping unreadable entry in {}: {err}",
                display_relative(dir, root)
            )),
        }
    }
    paths.sort();

    for path in paths {
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            if is_pruned_dir(name) {
                continue;
            }
            if let Ok(stripped) = path.strip_prefix(root) {
                let relative = stripped.to_string_lossy().replace('\\', "/");
                if excludes.is_match(&relative) || excludes.is_match(format!("{relative}/")) {
                    continue;
                }
            }
            walk_source_dir(&path, root, includes, excludes, visit, warnings);
        } else if metadata.is_file() {
            let Ok(stripped) = path.strip_prefix(root) else {
                continue;
            };
            let relative = stripped.to_string_lossy().replace('\\', "/");
            if excludes.is_match(&relative) || !includes.is_match(&relative) {
                continue;
            }
            visit(&path, &metadata);
        }
    }
}

/// Recursively collects readable, matching files in sorted order.
fn collect_files(
    dir: &Path,
    root: &Path,
    includes: &GlobSet,
    excludes: &GlobSet,
    out: &mut BTreeSet<String>,
    warnings: &mut Vec<String>,
) {
    walk_source_dir(
        dir,
        root,
        includes,
        excludes,
        &mut |path, _| {
            if let Ok(stripped) = path.strip_prefix(root) {
                out.insert(stripped.to_string_lossy().replace('\\', "/"));
            }
        },
        warnings,
    );
}

/// Returns the slash-separated parent directory, or the stem for root files.
fn module_for_relative(relative: &str) -> String {
    match relative.rsplit_once('/') {
        Some((parent, _)) => parent.to_owned(),
        None => relative
            .rsplit_once('.')
            .map(|(stem, _)| stem.to_owned())
            .unwrap_or_else(|| relative.to_owned()),
    }
}

/// Slug of the owning directory, used to disambiguate colliding function ids.
fn parent_slug(relative: &str) -> String {
    let parent = relative
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("");
    let slug = make_id("", parent);
    if slug.is_empty() {
        "module".to_owned()
    } else {
        slug
    }
}

/// Finds the source line of a call snippet inside the caller's own source slice.
fn call_line(source: &str, code: &str, fallback: usize) -> usize {
    if code.is_empty() {
        return fallback.max(1);
    }
    match source.find(code) {
        Some(index) => {
            let offset = source[..index]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count();
            fallback + offset
        }
        None => fallback.max(1),
    }
}

/// Builds a validated, un-enriched function graph with the built-in adapters.
pub fn scan(
    options: &ScanOptions,
    out_dir: &Path,
    generated_at: String,
) -> Result<(FnGraph, ScanReport)> {
    let registry = registry();
    scan_with_registry(options, out_dir, generated_at, &registry)
}

/// Builds a graph with an injected registry, so a new language needs no core edit.
///
/// This is the single language-dispatch seam in the scanner: one extension
/// lookup per file, with no per-language branch anywhere in the graph builder.
pub fn scan_with_registry(
    options: &ScanOptions,
    out_dir: &Path,
    generated_at: String,
    registry: &Registry,
) -> Result<(FnGraph, ScanReport)> {
    let includes = build_glob_set(&options.includes, "include")?;
    let excludes = build_glob_set(&options.excludes, "exclude")?;

    let mut warnings = Vec::new();
    let mut paths = BTreeSet::new();
    collect_files(
        &options.target_dir,
        &options.target_dir,
        &includes,
        &excludes,
        &mut paths,
        &mut warnings,
    );

    let mut scanned = Vec::new();
    let mut types: BTreeMap<String, ReturnShape> = BTreeMap::new();
    let mut schema_candidates: Vec<SchemaCandidate> = Vec::new();
    for relative in paths {
        let absolute = options.target_dir.join(Path::new(&relative));
        let source = match std::fs::read_to_string(&absolute) {
            Ok(source) => source,
            Err(err) => {
                warnings.push(format!("skipping unreadable file {relative}: {err}"));
                continue;
            }
        };
        let extension = relative
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or_default();
        let adapter = registry.for_extension(extension);
        let language_id = adapter
            .map(|adapter| adapter.id())
            .unwrap_or(extension)
            .to_ascii_lowercase();
        // Schema extraction runs for every readable file, including `.prisma` and `.sql`
        // files that have no function adapter.
        schema_candidates.extend(fnscope_parser::extract_schemas(
            &relative,
            &language_id,
            &source,
        ));
        let Some(adapter) = adapter else {
            continue;
        };
        // Files are visited in sorted path order, so a later file wins when two
        // files declare the same type name; `extend` makes that deterministic.
        types.extend(adapter.collect_types(&source));
        let found = adapter.discover(&source, &relative);
        let module = module_for_relative(&relative);
        scanned.push(ScannedFile {
            relative,
            module,
            adapter,
            source,
            found,
            ids: Vec::new(),
        });
    }
    let file_count = scanned.len();

    // Pass one: assign stable ids and index every bare and qualified name.
    let mut used_ids: BTreeSet<String> = BTreeSet::new();
    let mut name_to_id: BTreeMap<String, String> = BTreeMap::new();
    for file in &mut scanned {
        for found in &file.found {
            let base = make_id(&file.relative, &found.qualified_name);
            let mut id = base.clone();
            if used_ids.contains(&id) {
                let parent = parent_slug(&file.relative);
                id = format!("{base}-{parent}");
                let mut suffix = 2;
                while used_ids.contains(&id) {
                    id = format!("{base}-{parent}-{suffix}");
                    suffix += 1;
                }
            }
            used_ids.insert(id.clone());
            file.ids.push(id.clone());

            if !name_to_id.contains_key(&found.name) {
                name_to_id.insert(found.name.clone(), id.clone());
            }
            name_to_id.insert(found.qualified_name.clone(), id);
        }
    }
    let known_names: Vec<String> = name_to_id.keys().cloned().collect();

    // Pass two: analyze bodies, resolve callee names and collect both edge directions.
    let mut analyzed: Vec<AnalyzedFn> = Vec::new();
    let mut reverse: BTreeMap<String, Vec<CallerRef>> = BTreeMap::new();
    let mut outgoing: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for file in scanned {
        let adapter = file.adapter;
        for (found, id) in file.found.into_iter().zip(file.ids) {
            // Resolve through the complete project-wide index: a type may be
            // declared in a file visited after the function that returns it.
            let mut found = found;
            adapter.resolve_return_fields(&mut found, &types);
            let mut body = adapter.analyze(&found, &file.source, &known_names);
            let mut callees = BTreeSet::new();

            for step in &mut body.steps {
                let resolved = step
                    .calls_fn_id
                    .as_ref()
                    .and_then(|name| name_to_id.get(name))
                    .cloned();
                step.calls_fn_id = resolved.clone();
                let Some(callee) = resolved else {
                    continue;
                };

                callees.insert(callee.clone());
                let line = call_line(&found.source_code, &step.code, found.line.max(1));
                let caller = CallerRef {
                    fn_id: Some(id.clone()),
                    name: found.name.clone(),
                    module: format!("{}:{}", file.relative, line),
                    call_site: step.code.clone(),
                };
                reverse.entry(callee).or_default().push(caller);
            }

            outgoing.insert(id.clone(), callees.into_iter().collect());
            analyzed.push(AnalyzedFn {
                id,
                relative: file.relative.clone(),
                module: file.module.clone(),
                found,
                body,
            });
        }
    }

    // Pass three: add external entrypoints only where no caller was discovered.
    for item in &analyzed {
        let has_internal_caller = reverse
            .get(&item.id)
            .is_some_and(|callers| callers.iter().any(|caller| caller.fn_id.is_some()));
        if has_internal_caller {
            continue;
        }
        let name = item.found.name.to_ascii_lowercase();
        let looks_like_entry = ["handler", "route", "main", "run", "entry"]
            .iter()
            .any(|fragment| name.contains(fragment))
            || item
                .found
                .tags
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case("entrypoint"));
        if !looks_like_entry {
            continue;
        }

        let first_source_line = item
            .found
            .source_code
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned();
        reverse.entry(item.id.clone()).or_default().push(CallerRef {
            fn_id: None,
            name: "entrypoint".to_owned(),
            module: format!("{}:{}", item.relative, item.found.line.max(1)),
            call_site: first_source_line,
        });
    }

    // Pass four: propagate side effects and capabilities from callees to callers.
    let mut states: BTreeMap<String, (Purity, BTreeSet<String>)> = analyzed
        .iter()
        .map(|item| {
            (
                item.id.clone(),
                (
                    item.body.purity,
                    item.body.permissions.iter().cloned().collect(),
                ),
            )
        })
        .collect();
    for _ in 0..10 {
        let snapshot = states.clone();
        let mut changed = false;
        for (id, (purity, permissions)) in &snapshot {
            let mut next_purity = *purity;
            let mut next_permissions = permissions.clone();
            for callee in outgoing.get(id).into_iter().flatten() {
                if let Some((callee_purity, callee_permissions)) = snapshot.get(callee) {
                    if *callee_purity == Purity::SideEffect {
                        next_purity = Purity::SideEffect;
                    }
                    next_permissions.extend(callee_permissions.iter().cloned());
                }
            }
            if next_purity != *purity || next_permissions != *permissions {
                states.insert(id.clone(), (next_purity, next_permissions));
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Pass five: fill the public records and sort by id for byte-stable output.
    let mut functions: Vec<FnRecord> = analyzed
        .iter()
        .map(|item| {
            let (purity, permissions) = states.get(&item.id).cloned().unwrap_or_else(|| {
                (
                    item.body.purity,
                    item.body.permissions.iter().cloned().collect(),
                )
            });
            let purity_tag = if purity == Purity::Pure {
                "pure"
            } else {
                "side-effect"
            };
            let purity_tag_owned = purity_tag.to_owned();
            let mut tags: Vec<String> = Vec::new();
            for tag in item
                .found
                .tags
                .iter()
                .chain(std::iter::once(&purity_tag_owned))
            {
                if !tags.contains(tag) {
                    tags.push(tag.clone());
                }
            }
            let description = item
                .found
                .doc_description
                .as_ref()
                .filter(|text| !text.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| {
                    format!(
                        "Executes {} ordered steps and returns {}.",
                        item.body.steps.len(),
                        item.found.returns.type_
                    )
                });

            let mut parameters = item.found.parameters.clone();
            let mut steps = item.body.steps.clone();
            assign_stable_ids(&item.id, &mut parameters, &mut steps);

            FnRecord {
                id: item.id.clone(),
                name: item.found.name.clone(),
                module: item.module.clone(),
                class_name: item.found.class_name.clone(),
                file_path: item.relative.clone(),
                line: item.found.line.max(1),
                ast_hash: ast_hash(&item.found.source_code),
                version: "1.0.0".to_owned(),
                runtime: if item.body.runtime.is_empty() {
                    "universal".to_owned()
                } else {
                    item.body.runtime.clone()
                },
                purity,
                timeout_ms: item.body.timeout_ms,
                permissions: permissions.into_iter().collect(),
                description,
                tags,
                called_by: reverse.get(&item.id).cloned().unwrap_or_default(),
                parameters,
                steps,
                returns: item.found.returns.clone(),
                errors: item.body.errors.clone(),
                source_code: item.found.source_code.clone(),
            }
        })
        .collect();
    functions.sort_by(|left, right| left.id.cmp(&right.id));

    // Schema artifacts travel beside the graph; `FnGraph` itself stays function-only.
    let (schemas, schema_links) = build_schema_artifacts(&schema_candidates, &functions);

    let graph = FnGraph {
        tool: "fnscope".to_owned(),
        schema_version: "1.0.0".to_owned(),
        generated_at,
        root_dir: options.target_dir.to_string_lossy().replace('\\', "/"),
        functions,
    };
    if let Err(message) = graph.validate() {
        bail!("{message}");
    }

    let report = ScanReport {
        manifest_path: out_dir.join("fn-graph.json"),
        function_count: graph.functions.len(),
        file_count,
        warnings,
        schemas,
        schema_links,
    };
    Ok((graph, report))
}

/// Turns neutral candidates into records with ids and resolves relation targets by name.
fn build_schema_artifacts(
    candidates: &[SchemaCandidate],
    functions: &[FnRecord],
) -> (Vec<SchemaRecord>, Vec<FunctionSchemaLink>) {
    let mut schemas: Vec<SchemaRecord> = Vec::new();
    let mut origins: Vec<&SchemaCandidate> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for candidate in candidates {
        let key = (
            candidate.source_file.to_ascii_lowercase(),
            candidate.name.to_ascii_lowercase(),
        );
        if candidate.name.trim().is_empty() || !seen.insert(key) {
            continue;
        }
        let fields = candidate
            .fields
            .iter()
            .map(|field| SchemaField {
                id: String::new(),
                name: field.name.clone(),
                field_type: field.field_type.clone(),
                required: field.required,
                constraints: field.constraints.clone(),
            })
            .collect();
        let mut record = SchemaRecord {
            id: String::new(),
            name: candidate.name.clone(),
            description: None,
            fields,
            relations: Vec::new(),
            origin: candidate.origin.clone(),
            source_file: Some(candidate.source_file.clone()),
        };
        record.ensure_ids();
        schemas.push(record);
        origins.push(candidate);
    }

    let mut name_to_id: BTreeMap<String, String> = BTreeMap::new();
    for schema in &schemas {
        name_to_id.insert(schema.name.to_ascii_lowercase(), schema.id.clone());
    }
    for (schema, candidate) in schemas.iter_mut().zip(origins) {
        let mut relations = Vec::new();
        for relation in &candidate.relations {
            let target = resolve_schema_target(&relation.target_name, &name_to_id);
            let Some(target_schema_id) = target else {
                continue;
            };
            relations.push(SchemaRelation {
                id: String::new(),
                kind: relation.kind.clone(),
                target_schema_id,
                source_field: None,
                label: relation.label.clone(),
            });
        }
        schema.relations = relations;
        schema.ensure_ids();
    }

    let mut links: BTreeMap<(String, String), (usize, &'static str)> = BTreeMap::new();
    for function in functions {
        let haystack = function_touchpoint_text(function);
        let kind = function_link_kind(function);
        let rank = kind_rank(kind);
        for schema in &schemas {
            if schema.name.len() < 3 {
                continue;
            }
            if !schema_name_matches(&haystack, &schema.name) {
                continue;
            }
            let key = (function.id.clone(), schema.id.clone());
            match links.get(&key) {
                Some((current, _)) if *current >= rank => {}
                _ => {
                    links.insert(key, (rank, kind));
                }
            }
        }
    }
    let schema_links = links
        .into_iter()
        .map(|((fn_id, schema_id), (_, kind))| FunctionSchemaLink {
            fn_id,
            schema_id,
            kind: kind.to_owned(),
        })
        .collect();
    (schemas, schema_links)
}

/// Resolves a relation target name to a collected schema id, tolerating a naive plural.
fn resolve_schema_target(target: &str, name_to_id: &BTreeMap<String, String>) -> Option<String> {
    for variant in name_variants(target) {
        if let Some(id) = name_to_id.get(&variant) {
            return Some(id.clone());
        }
    }
    None
}

/// Builds the text a schema name must appear in to count as a touchpoint.
fn function_touchpoint_text(function: &FnRecord) -> String {
    let mut text = String::new();
    for part in [
        function.name.as_str(),
        function.module.as_str(),
        function.file_path.as_str(),
        function.returns.type_.as_str(),
    ] {
        text.push_str(part);
        text.push(' ');
    }
    for parameter in &function.parameters {
        text.push_str(&parameter.name);
        text.push(' ');
        text.push_str(&parameter.type_);
        text.push(' ');
    }
    for field in &function.returns.fields {
        text.push_str(&field.name);
        text.push(' ');
        text.push_str(&field.type_);
        text.push(' ');
    }
    text.push_str(&function.source_code);
    text
}

/// Picks the strongest verb found in the function name and body.
fn function_link_kind(function: &FnRecord) -> &'static str {
    let text = format!("{} {}", function.name, function.source_code).to_ascii_lowercase();
    if ["delete", "remove"].iter().any(|verb| text.contains(verb)) {
        "deletes"
    } else if ["create", "insert"].iter().any(|verb| text.contains(verb)) {
        "creates"
    } else if ["update", "save", "write", "mutate"]
        .iter()
        .any(|verb| text.contains(verb))
    {
        "writes"
    } else {
        "reads"
    }
}

/// Numeric precedence: deletes > creates > writes > reads.
fn kind_rank(kind: &str) -> usize {
    match kind {
        "deletes" => 4,
        "creates" => 3,
        "writes" => 2,
        _ => 1,
    }
}

/// True when any singular/plural form of `name` appears on a word boundary.
fn schema_name_matches(haystack: &str, name: &str) -> bool {
    name_variants(name)
        .iter()
        .any(|variant| contains_word(haystack, variant))
}

/// Lower-cased name plus a naive singular/plural pair.
fn name_variants(name: &str) -> Vec<String> {
    let lower = name.trim().to_ascii_lowercase();
    let mut variants = vec![lower.clone()];
    if lower.ends_with("ies") && lower.len() > 3 {
        variants.push(format!("{}y", &lower[..lower.len() - 3]));
    } else if lower.ends_with('s') && lower.len() > 3 {
        variants.push(lower[..lower.len() - 1].to_owned());
    } else if lower.ends_with('y') && lower.len() > 2 {
        variants.push(format!("{}ies", &lower[..lower.len() - 1]));
    } else {
        variants.push(format!("{lower}s"));
    }
    variants.sort();
    variants.dedup();
    variants
}

/// Case-insensitive substring search where both ends are non-alphanumeric.
fn contains_word(haystack: &str, needle: &str) -> bool {
    if needle.len() < 3 {
        return false;
    }
    let haystack = haystack.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(offset) = haystack[start..].find(&needle) {
        let absolute = start + offset;
        let before = absolute.checked_sub(1).and_then(|index| bytes.get(index));
        let after = bytes.get(absolute + needle.len());
        let boundary = |value: Option<&u8>| value.is_none_or(|byte| !byte.is_ascii_alphanumeric());
        if boundary(before) && boundary(after) {
            return true;
        }
        start = absolute + needle.len().max(1);
    }
    false
}

/// Give every parameter a stable input id and link each step's input names to them.
///
/// The adapters stay language-focused and leave these fields empty; the scanner
/// owns identity because it knows the final function id and parameter order.
fn assign_stable_ids(fn_id: &str, parameters: &mut [Parameter], steps: &mut [Step]) {
    let mut seen = std::collections::BTreeSet::new();
    for (index, parameter) in parameters.iter_mut().enumerate() {
        if parameter.input_id.trim().is_empty() {
            let stem = if parameter.name.trim().is_empty() {
                format!("input-{}", index + 1)
            } else {
                parameter.name.trim().to_owned()
            };
            let mut candidate = format!("{fn_id}:input:{stem}");
            let mut suffix = index + 1;
            while !seen.insert(candidate.clone()) {
                candidate = format!("{fn_id}:input:{stem}:{suffix}");
                suffix += 1;
            }
            parameter.input_id = candidate;
        } else {
            seen.insert(parameter.input_id.clone());
        }
    }

    for (index, step) in steps.iter_mut().enumerate() {
        if step.id.trim().is_empty() {
            step.id = format!("step-{}", index + 1);
        }
        let mut ids = Vec::new();
        for input in &step.inputs {
            let root = input.split('.').next().unwrap_or(input).trim();
            if let Some(parameter) = parameters.iter().find(|parameter| parameter.name == root) {
                if !ids.contains(&parameter.input_id) {
                    ids.push(parameter.input_id.clone());
                }
            }
        }
        step.input_ids = ids;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_ids_link_parameters_and_step_inputs() {
        let mut parameters = vec![
            Parameter {
                name: "input".to_owned(),
                ..Default::default()
            },
            Parameter {
                name: "other".to_owned(),
                ..Default::default()
            },
        ];
        let mut steps = vec![Step {
            id: "step-1".to_owned(),
            inputs: vec![
                "input.value".to_owned(),
                "other".to_owned(),
                "Math.min".to_owned(),
            ],
            ..Default::default()
        }];

        assign_stable_ids("demo-fn", &mut parameters, &mut steps);

        assert_eq!(parameters[0].input_id, "demo-fn:input:input");
        assert_eq!(parameters[1].input_id, "demo-fn:input:other");
        assert_eq!(
            steps[0].input_ids,
            vec![
                "demo-fn:input:input".to_owned(),
                "demo-fn:input:other".to_owned()
            ]
        );
    }

    #[test]
    fn default_options_match_the_contract() {
        let options = ScanOptions::default();
        assert_eq!(options.target_dir, PathBuf::from("."));
        assert_eq!(
            options.includes,
            vec![
                "**/*.ts",
                "**/*.tsx",
                "**/*.js",
                "**/*.jsx",
                "**/*.rs",
                "**/*.py",
                "**/*.go",
                "**/*.java",
                "**/*.c",
                "**/*.cpp",
                "**/*.cc",
                "**/*.cs",
                "**/*.kt",
                "**/*.php",
                "**/*.rb",
                "**/*.swift",
                "**/*.prisma",
                "**/*.sql",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
        );
        for pattern in [
            "**/node_modules/**",
            "**/dist/**",
            "**/target/**",
            "**/.fnscope/**",
            "**/__pycache__/**",
            "**/*.test.ts",
            "**/*.test.tsx",
            "**/*.spec.ts",
            "**/*.spec.tsx",
            "**/.*/**",
        ] {
            assert!(options.excludes.iter().any(|value| value == pattern));
        }
    }

    #[test]
    fn helpers_choose_adapter_module_and_absolute_call_line() {
        let registry = registry();
        for (extension, id) in [
            ("ts", "typescript"),
            ("tsx", "tsx"),
            ("js", "javascript"),
            ("jsx", "jsx"),
            ("rs", "rust"),
            ("RS", "rust"),
        ] {
            assert_eq!(
                registry
                    .for_extension(extension)
                    .map(|adapter| adapter.id()),
                Some(id)
            );
        }
        assert!(registry.for_extension("json").is_none());
        assert_eq!(module_for_relative("nlp/roles.ts"), "nlp");
        assert_eq!(module_for_relative("main.ts"), "main");
        // The third argument is the function's absolute start line, so the
        // result is an absolute file line (99 + two newlines before the call).
        assert_eq!(call_line("first\nsecond\nfoo()", "foo()", 99), 101);
        assert_eq!(call_line("no match", "foo()", 7), 7);
    }

    /// Temp directory removed on drop so the test leaves no scratch files behind.
    struct TempScanDir {
        path: PathBuf,
    }

    impl TempScanDir {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let path =
                std::env::temp_dir().join(format!("fnscope-{tag}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temp scan dir");
            Self { path }
        }
    }

    impl Drop for TempScanDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// A minimal adapter claiming a novel extension.
    struct FakeAdapter;

    impl LanguageAdapter for FakeAdapter {
        fn id(&self) -> &'static str {
            "fake"
        }

        fn extensions(&self) -> &'static [&'static str] {
            &["zig"]
        }

        fn discover(&self, _source: &str, _relative_path: &str) -> Vec<DiscoveredFn> {
            vec![DiscoveredFn {
                name: "zeta".to_owned(),
                qualified_name: "zeta".to_owned(),
                kind: fnscope_parser::FnKind::Declaration,
                line: 1,
                end_line: 1,
                source_code: "pub fn zeta() {}".to_owned(),
                parameters: Vec::new(),
                returns: ReturnShape {
                    type_: "void".to_owned(),
                    fields: Vec::new(),
                },
                doc_description: None,
                tags: Vec::new(),
                is_async: false,
                class_name: None,
            }]
        }

        fn analyze(
            &self,
            _found: &DiscoveredFn,
            _source: &str,
            _known_names: &[String],
        ) -> BodyAnalysis {
            BodyAnalysis::default()
        }

        fn collect_types(&self, _source: &str) -> BTreeMap<String, ReturnShape> {
            BTreeMap::new()
        }

        fn resolve_return_fields(
            &self,
            _found: &mut DiscoveredFn,
            _types: &BTreeMap<String, ReturnShape>,
        ) {
        }
    }

    /// A registered adapter is selected by core for an extension it uniquely claims.
    #[test]
    fn injected_adapter_is_selected_for_a_novel_extension() {
        let temp = TempScanDir::new("adapter-registry");
        std::fs::write(temp.path.join("main.zig"), "pub fn zeta() {}").expect("write fixture");
        let options = ScanOptions {
            target_dir: temp.path.clone(),
            includes: vec!["**/*.zig".to_owned()],
            ..ScanOptions::default()
        };

        // The built-in registry alone cannot scan this extension.
        let (builtin, _) = scan(
            &options,
            Path::new(".fnscope"),
            "2026-11-26T00:00:00Z".to_owned(),
        )
        .expect("built-in scan");
        assert!(builtin.functions.is_empty());

        let mut registry = Registry::new();
        registry.register(Box::new(FakeAdapter));
        let (graph, report) = scan_with_registry(
            &options,
            Path::new(".fnscope"),
            "2026-11-26T00:00:00Z".to_owned(),
            &registry,
        )
        .expect("injected scan");

        assert_eq!(report.function_count, 1);
        assert_eq!(report.file_count, 1);
        assert_eq!(graph.functions.len(), 1);
        assert_eq!(graph.functions[0].name, "zeta");
        assert_eq!(graph.functions[0].file_path, "main.zig");
    }

    #[test]
    fn scan_collects_schemas_and_links_without_changing_the_graph() {
        let temp = TempScanDir::new("schema-scan");
        std::fs::create_dir_all(temp.path.join("src")).expect("src dir");
        std::fs::write(
            temp.path.join("src/models.ts"),
            "export interface User { id: string; email: string }\n\
             export function deleteUser(user: User): void { return; }\n",
        )
        .expect("write ts");
        std::fs::write(
            temp.path.join("schema.prisma"),
            "model Account {\n  id String @id\n  email String\n}\n\
             model Wallet {\n  id String @id\n  balance Int\n  owner Account @relation(\"Owner\")\n}\n",
        )
        .expect("write prisma");
        std::fs::write(
            temp.path.join("db.sql"),
            "CREATE TABLE orders (id INTEGER PRIMARY KEY, user_id UUID REFERENCES users(id));",
        )
        .expect("write sql");

        let options = ScanOptions {
            target_dir: temp.path.clone(),
            ..ScanOptions::default()
        };
        let (graph, report) = scan(
            &options,
            Path::new(".fnscope"),
            "2026-12-09T00:00:00Z".to_owned(),
        )
        .expect("schema scan");

        assert_eq!(graph.schema_version, "1.0.0");
        let user = report
            .schemas
            .iter()
            .find(|schema| schema.name == "User")
            .expect("User schema");
        assert_eq!(user.origin, "scanned");
        assert_eq!(user.source_file.as_deref(), Some("src/models.ts"));
        let account = report
            .schemas
            .iter()
            .find(|schema| schema.name == "Account")
            .expect("Account schema");
        let wallet = report
            .schemas
            .iter()
            .find(|schema| schema.name == "Wallet")
            .expect("Wallet schema");
        assert!(wallet
            .relations
            .iter()
            .any(|relation| relation.target_schema_id == account.id));
        assert!(report
            .schema_links
            .iter()
            .any(|link| link.fn_id == graph.functions[0].id
                && link.schema_id == user.id
                && link.kind == "deletes"));
    }

    #[test]
    fn ignored_directories_are_pruned_before_walking() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-prune-{stamp}"));
        for dir in [
            "src",
            "target/nested",
            "node_modules/pkg",
            "dist",
            "build",
            "__pycache__",
            ".venv",
            ".git",
        ] {
            std::fs::create_dir_all(root.join(dir)).expect("fixture dir");
        }
        std::fs::write(root.join("src/lib.rs"), "pub fn visible() {}\n").expect("visible");
        for path in [
            "target/nested/generated.rs",
            "node_modules/pkg/index.ts",
            "dist/bundle.js",
            "build/out.py",
            "__pycache__/cache.py",
            ".venv/env.py",
            ".git/hook.rs",
        ] {
            std::fs::write(root.join(path), "pub fn hidden() {}\n").expect("hidden");
        }
        let options = ScanOptions {
            target_dir: root.clone(),
            ..ScanOptions::default()
        };
        let (graph, report) = scan(
            &options,
            &root.join(".fnscope"),
            "2026-12-13T00:00:00Z".to_owned(),
        )
        .expect("scan");
        assert_eq!(report.file_count, 1, "only src/lib.rs is authored");
        assert_eq!(graph.functions.len(), 1);
        assert_eq!(graph.functions[0].name, "visible");
        assert!(
            report.warnings.is_empty(),
            "pruned directories must not warn: {:?}",
            report.warnings
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let target = root.join("target");
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o000))
                .expect("lock target");
            let (_, locked) = scan(
                &options,
                &root.join(".fnscope"),
                "2026-12-13T00:00:00Z".to_owned(),
            )
            .expect("scan with a locked target");
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
                .expect("unlock target");
            assert!(
                !locked
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("target")),
                "the walker must not descend into target: {:?}",
                locked.warnings
            );
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn walk_source_files_shares_the_scanner_rules() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-walk-{stamp}"));
        std::fs::create_dir_all(root.join("src")).expect("src");
        std::fs::create_dir_all(root.join("node_modules/pkg")).expect("modules");
        std::fs::write(root.join("src/lib.rs"), "pub fn a() {}\n").expect("visible");
        std::fs::write(root.join("src/readme.md"), "not source\n").expect("filtered");
        std::fs::write(root.join("node_modules/pkg/index.ts"), "export {};\n").expect("hidden");
        let options = ScanOptions {
            target_dir: root.clone(),
            ..ScanOptions::default()
        };
        let mut seen = Vec::new();
        walk_source_files(&root, &options, &mut |path, _| {
            seen.push(
                path.strip_prefix(&root)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        })
        .expect("walk");
        assert_eq!(seen, vec!["src/lib.rs".to_owned()]);
        let _ = std::fs::remove_dir_all(root);
    }
}
