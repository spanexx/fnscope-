//! Schema-enforced `.agents/strategy.yaml` manifest types, validation and defaults.
//!
//! The manifest only points at skills and route requirements; it never duplicates
//! skill instructions. Structural validation lives here so every crate and API
//! rejects the same malformed documents with the same clear messages.

use super::{GoalState, SkillRecord, PIPELINE_STRATEGY_ID, SURGICAL_STRATEGY_ID};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Project-relative path of the canonical strategy manifest.
pub const STRATEGY_FILE_PATH: &str = ".agents/strategy.yaml";
/// Only schema revision accepted by the strict manifest parser.
pub const STRATEGY_SCHEMA_VERSION: u32 = 1;
/// Stable id of the built-in default strategy manifest (zero-file fallback).
pub const DEFAULT_STRATEGY_MANIFEST_ID: &str = "default-feature-pipeline";
/// Canonical route key for new features and multi-patch plans.
pub const ROUTE_NEW_FEATURE: &str = "new_feature";
/// Canonical route key for bugs, drift and small doc-synced fixes.
pub const ROUTE_BUG_OR_GAP: &str = "bug_or_gap";
/// Document names allowed in route `required_docs`.
pub const STRATEGY_REQUIRED_DOCS: [&str; 3] = ["GRILL", "PRD-TRD", "IMPL"];

/// One route in a strategy manifest: the pointed skill, docs and doc sync flag.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StrategyRoute {
    /// Skill slug (builtin id or `.agents/skills/<slug>/SKILL.md`).
    #[serde(default)]
    pub skill: String,
    /// Required feature documents; only GRILL, PRD-TRD and IMPL are valid.
    #[serde(default, rename = "required_docs")]
    pub required_docs: Vec<String>,
    /// Whether docs must be synced with the code change for this route.
    #[serde(default, rename = "sync_docs")]
    pub sync_docs: bool,
}

impl StrategyRoute {
    /// Validates one route and names the route in every error.
    pub fn validate(&self, route: &str) -> Result<(), String> {
        if !is_valid_skill_slug(&self.skill) {
            return Err(format!(
                "routes.{route}.skill must be a safe lowercase skill slug"
            ));
        }
        let mut seen = BTreeSet::new();
        for doc in &self.required_docs {
            if !STRATEGY_REQUIRED_DOCS.contains(&doc.as_str()) {
                return Err(format!(
                    "routes.{route}.required_docs allows only GRILL, PRD-TRD and IMPL (got {doc:?})"
                ));
            }
            if !seen.insert(doc.as_str()) {
                return Err(format!(
                    "routes.{route}.required_docs lists {doc} more than once"
                ));
            }
        }
        Ok(())
    }
}

/// The two required routes of every strategy manifest.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StrategyRoutes {
    /// New feature / multi-patch route.
    #[serde(default, rename = "new_feature")]
    pub new_feature: StrategyRoute,
    /// Bug, drift or small doc-synced route.
    #[serde(default, rename = "bug_or_gap")]
    pub bug_or_gap: StrategyRoute,
}

impl StrategyRoutes {
    /// True when neither route names a skill (legacy strategy records).
    pub fn is_empty(&self) -> bool {
        self.new_feature.skill.trim().is_empty() && self.bug_or_gap.skill.trim().is_empty()
    }

    /// Reads a route by its manifest key.
    pub fn route(&self, route: &str) -> Option<&StrategyRoute> {
        match route {
            ROUTE_NEW_FEATURE => Some(&self.new_feature),
            ROUTE_BUG_OR_GAP => Some(&self.bug_or_gap),
            _ => None,
        }
    }

    /// Iterates routes in stable manifest order paired with their keys.
    pub fn entries(&self) -> [(&'static str, &StrategyRoute); 2] {
        [
            (ROUTE_NEW_FEATURE, &self.new_feature),
            (ROUTE_BUG_OR_GAP, &self.bug_or_gap),
        ]
    }
}

/// Strict `.agents/strategy.yaml` document. Instructions stay in pointed skills.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StrategyManifest {
    /// Manifest schema version; must be 1.
    #[serde(default, rename = "schemaVersion")]
    pub schema_version: u32,
    /// Stable URL-safe strategy id shown in selectors and change blueprints.
    #[serde(default)]
    pub id: String,
    /// Human display name.
    #[serde(default)]
    pub name: String,
    /// Short description shown in the plan workspace.
    #[serde(default)]
    pub description: String,
    /// Required new-feature and bug-or-gap routes.
    #[serde(default)]
    pub routes: StrategyRoutes,
    /// Additional skills the active workflow may use; unique safe slugs.
    #[serde(default, rename = "supporting_skills")]
    pub supporting_skills: Vec<String>,
}

impl StrategyManifest {
    /// Enforces the strict manifest contract before any file or DB write.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != STRATEGY_SCHEMA_VERSION {
            return Err(format!(
                "schemaVersion must be {STRATEGY_SCHEMA_VERSION} (got {})",
                self.schema_version
            ));
        }
        if !is_valid_strategy_slug(&self.id) {
            return Err("id must be a safe lowercase slug (letters, digits, - or _)".to_owned());
        }
        if self.name.trim().is_empty() {
            return Err("name is required".to_owned());
        }
        self.routes.new_feature.validate(ROUTE_NEW_FEATURE)?;
        self.routes.bug_or_gap.validate(ROUTE_BUG_OR_GAP)?;
        let mut seen = BTreeSet::new();
        for skill in &self.supporting_skills {
            if !is_valid_skill_slug(skill) {
                return Err(format!(
                    "supporting_skills contains invalid skill slug {skill:?}"
                ));
            }
            if !seen.insert(skill.as_str()) {
                return Err(format!("supporting_skills lists {skill} more than once"));
            }
        }
        Ok(())
    }

    /// Unique skill slugs referenced by routes and supporting skills, in order.
    pub fn referenced_skills(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut skills = Vec::new();
        for skill in [
            self.routes.new_feature.skill.as_str(),
            self.routes.bug_or_gap.skill.as_str(),
        ]
        .into_iter()
        .chain(self.supporting_skills.iter().map(String::as_str))
        {
            if !skill.is_empty() && seen.insert(skill) {
                skills.push(skill.to_owned());
            }
        }
        skills
    }

    /// True when `slug` is a route skill or a supporting skill of this manifest.
    pub fn references_skill(&self, slug: &str) -> bool {
        self.referenced_skills().iter().any(|item| item == slug)
    }
}

/// Resolved availability of one manifest skill slug in a project.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StrategySkillBinding {
    /// Slug written in the manifest.
    pub slug: String,
    /// Concrete skill id (`feature-pipeline` or `skill_...`), empty when missing.
    pub skill_id: String,
    /// Display name, empty when missing.
    pub name: String,
    /// `builtin`, `project` or `missing`.
    pub source: String,
    /// True when the skill resolves to an active non-archived skill.
    pub available: bool,
}

/// Status and validation view of the manifest selected for one project.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StrategyManifestStatus {
    /// `default` when `.agents/strategy.yaml` is absent, else `project`.
    pub source: String,
    /// True when `.agents/strategy.yaml` exists on disk.
    pub present: bool,
    /// Project-relative manifest path (always present for inspection).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// True when the active manifest is structurally valid and every skill resolves.
    pub valid: bool,
    /// Clear validation error when the manifest is invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Parsed manifest (default manifest when absent; None on parse failure).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<StrategyManifest>,
    /// Resolved bindings for every referenced skill slug.
    #[serde(default)]
    pub resolved_skills: Vec<StrategySkillBinding>,
    /// Referenced skill slugs that are missing or archived.
    #[serde(default)]
    pub missing_skills: Vec<String>,
}

/// Result of saving or replacing `.agents/strategy.yaml`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StrategySaveOutcome {
    /// Manifest status after the write.
    pub manifest: StrategyManifestStatus,
    /// Effective goal state after the write.
    pub state: GoalState,
    /// Project custom skills archived because the new manifest no longer references them.
    #[serde(default)]
    pub archived_skills: Vec<SkillRecord>,
    /// True when a previous manifest file existed and was replaced.
    pub replaced: bool,
}

/// Result of detaching `.agents/strategy.yaml` and returning to the default.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StrategyDetachOutcome {
    /// True when a manifest file was removed.
    pub detached: bool,
    /// Default manifest status after detach.
    pub manifest: StrategyManifestStatus,
    /// Effective goal state after detach (built-in default strategy).
    pub state: GoalState,
    /// Project custom skills archived because the default manifest does not reference them.
    #[serde(default)]
    pub archived_skills: Vec<SkillRecord>,
}

/// Validates a safe lowercase strategy id or skill slug (1..=64 safe chars).
pub fn is_valid_strategy_slug(value: &str) -> bool {
    is_safe_slug(value)
}

/// Validates a safe lowercase skill slug (1..=64 safe chars).
pub fn is_valid_skill_slug(value: &str) -> bool {
    is_safe_slug(value)
}

/// Shared slug check: lowercase ASCII alnum, `-` or `_`, starting alphanumeric.
fn is_safe_slug(value: &str) -> bool {
    let trimmed = value.trim();
    value == trimmed
        && !trimmed.is_empty()
        && trimmed.len() <= 64
        && trimmed
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

/// Built-in zero-file manifest used when no project manifest is selected.
pub fn default_strategy_manifest() -> StrategyManifest {
    StrategyManifest {
        schema_version: STRATEGY_SCHEMA_VERSION,
        id: DEFAULT_STRATEGY_MANIFEST_ID.to_owned(),
        name: "Feature Pipeline & Surgical Change".to_owned(),
        description: "Default workflow using GRILL, PRD-TRD/IMPL, and doc-synced surgical edits."
            .to_owned(),
        routes: StrategyRoutes {
            new_feature: StrategyRoute {
                skill: PIPELINE_STRATEGY_ID.to_owned(),
                required_docs: STRATEGY_REQUIRED_DOCS
                    .iter()
                    .map(|doc| (*doc).to_owned())
                    .collect(),
                sync_docs: false,
            },
            bug_or_gap: StrategyRoute {
                skill: SURGICAL_STRATEGY_ID.to_owned(),
                required_docs: Vec::new(),
                sync_docs: true,
            },
        },
        supporting_skills: vec![
            PIPELINE_STRATEGY_ID.to_owned(),
            SURGICAL_STRATEGY_ID.to_owned(),
        ],
    }
}

/// Parses and validates YAML strictly; errors name the manifest problem.
pub fn parse_strategy_manifest(text: &str) -> Result<StrategyManifest, String> {
    let manifest: StrategyManifest = serde_yaml::from_str(text)
        .map_err(|error| format!("invalid strategy manifest: {error}"))?;
    manifest
        .validate()
        .map_err(|error| format!("invalid strategy manifest: {error}"))?;
    Ok(manifest)
}

/// Renders a canonical YAML manifest ending with a newline.
pub fn render_strategy_manifest(manifest: &StrategyManifest) -> Result<String, String> {
    let mut text = serde_yaml::to_string(manifest)
        .map_err(|error| format!("could not render strategy manifest: {error}"))?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

/// Short pointer instructions for a manifest-backed strategy record.
///
/// It names routes and skills only; full instructions stay in the pointed skill.
pub fn strategy_manifest_instructions(manifest: &StrategyManifest) -> String {
    let mut out = format!(
        "Follow `.agents/strategy.yaml` (strategy `{}` — {}) through its route skills; do not bypass them.\n",
        manifest.id,
        manifest.name.trim()
    );
    for (key, route) in manifest.routes.entries() {
        let docs = if route.required_docs.is_empty() {
            "none".to_owned()
        } else {
            route.required_docs.join(", ")
        };
        out.push_str(&format!(
            "- {key} -> skill `{}`; required docs: {docs}; sync docs: {}.\n",
            route.skill, route.sync_docs
        ));
    }
    if manifest.supporting_skills.is_empty() {
        out.push_str("Supporting skills: none.\n");
    } else {
        out.push_str(&format!(
            "Supporting skills: {}.\n",
            manifest.supporting_skills.join(", ")
        ));
    }
    out.push_str(
        "Read the route skill at `.agents/skills/<slug>/SKILL.md` or call `skill.get` before planning or implementing.",
    );
    out
}

/// Status of the built-in default manifest without touching a project root.
pub fn default_strategy_manifest_status() -> StrategyManifestStatus {
    let manifest = default_strategy_manifest();
    let mut resolved_skills = Vec::new();
    let mut missing_skills = Vec::new();
    for slug in manifest.referenced_skills() {
        match crate::builtin_skill(&slug) {
            Some(skill) if crate::is_builtin_skill_id(&slug) => {
                resolved_skills.push(StrategySkillBinding {
                    slug: slug.clone(),
                    skill_id: skill.id,
                    name: skill.name,
                    source: "builtin".to_owned(),
                    available: true,
                });
            }
            _ => {
                missing_skills.push(slug.clone());
                resolved_skills.push(StrategySkillBinding {
                    slug: slug.clone(),
                    skill_id: String::new(),
                    name: String::new(),
                    source: "missing".to_owned(),
                    available: false,
                });
            }
        }
    }
    StrategyManifestStatus {
        source: "default".to_owned(),
        present: false,
        path: Some(STRATEGY_FILE_PATH.to_owned()),
        valid: missing_skills.is_empty(),
        error: (!missing_skills.is_empty()).then(|| {
            format!(
                "default strategy manifest is missing skills: {}",
                missing_skills.join(", ")
            )
        }),
        manifest: Some(manifest),
        resolved_skills,
        missing_skills,
    }
}
