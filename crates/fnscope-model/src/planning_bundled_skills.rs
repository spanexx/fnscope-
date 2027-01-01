//! Bundled read-only project skills copied verbatim from the local skill library.
//!
//! `feature-pipeline` (plus its two FORMAT files) and `surgical-change` are
//! anchor content; every local skill they reference is bundled so built-in
//! skills resolve without external files. Bytes are included as-is.

use super::SkillRecord;

/// One file belonging to a bundled built-in skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledSkillFile {
    /// Relative path inside `.agents/skills/<slug>/`.
    pub path: &'static str,
    /// Exact file bytes, including Markdown frontmatter and trailing newlines.
    pub bytes: &'static [u8],
}

/// One bundled built-in skill and every file materialized with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledSkillAsset {
    /// Built-in skill id and folder slug.
    pub slug: &'static str,
    /// `SKILL.md` first, then any local supporting files it references.
    pub files: &'static [BundledSkillFile],
}

macro_rules! asset_file {
    ($path:literal, $bytes:literal) => {
        BundledSkillFile {
            path: $path,
            bytes: include_bytes!($bytes),
        }
    };
}

static FEATURE_PIPELINE_FILES: &[BundledSkillFile] = &[
    asset_file!("SKILL.md", "skills/feature-pipeline/SKILL.md"),
    asset_file!(
        "PRD-TRD-FORMAT.md",
        "skills/feature-pipeline/PRD-TRD-FORMAT.md"
    ),
    asset_file!("IMPL-FORMAT.md", "skills/feature-pipeline/IMPL-FORMAT.md"),
];
static SURGICAL_CHANGE_FILES: &[BundledSkillFile] =
    &[asset_file!("SKILL.md", "skills/surgical-change/SKILL.md")];
static AGENT_NOTIFY_FILES: &[BundledSkillFile] = &[
    asset_file!("SKILL.md", "skills/agent-notify/SKILL.md"),
    asset_file!(
        "references/delivery-poke-format.md",
        "skills/agent-notify/references/delivery-poke-format.md"
    ),
    asset_file!(
        "references/wayfinder-map-ops.md",
        "skills/agent-notify/references/wayfinder-map-ops.md"
    ),
];
static CAVEMAN_FILES: &[BundledSkillFile] = &[asset_file!("SKILL.md", "skills/caveman/SKILL.md")];
static CLINE_ONE_FILES: &[BundledSkillFile] =
    &[asset_file!("SKILL.md", "skills/cline-one/SKILL.md")];
static DRIFT_FILES: &[BundledSkillFile] = &[asset_file!("SKILL.md", "skills/drift/SKILL.md")];
static EXECUTE_PACK_FILES: &[BundledSkillFile] =
    &[asset_file!("SKILL.md", "skills/execute-pack/SKILL.md")];
static FEATURE_PIPELINE_REVIEW_FILES: &[BundledSkillFile] = &[asset_file!(
    "SKILL.md",
    "skills/feature-pipeline-review/SKILL.md"
)];
static GRILL_WITH_DOCS_FILES: &[BundledSkillFile] = &[
    asset_file!("SKILL.md", "skills/grill-with-docs/SKILL.md"),
    asset_file!("ADR-FORMAT.md", "skills/grill-with-docs/ADR-FORMAT.md"),
    asset_file!(
        "CONTEXT-FORMAT.md",
        "skills/grill-with-docs/CONTEXT-FORMAT.md"
    ),
];
static HANDOFF_FILES: &[BundledSkillFile] = &[asset_file!("SKILL.md", "skills/handoff/SKILL.md")];
static OPENSRC_FILES: &[BundledSkillFile] = &[asset_file!("SKILL.md", "skills/opensrc/SKILL.md")];
static PLAIN_ENGLISH_FILES: &[BundledSkillFile] = &[
    asset_file!("SKILL.md", "skills/plain-english-first/SKILL.md"),
    asset_file!(
        "QUICK-REFERENCE.md",
        "skills/plain-english-first/QUICK-REFERENCE.md"
    ),
];
static SAY_FILES: &[BundledSkillFile] = &[asset_file!("SKILL.md", "skills/say/SKILL.md")];
static SITUATION_AWARENESS_FILES: &[BundledSkillFile] = &[asset_file!(
    "SKILL.md",
    "skills/situation-awareness/SKILL.md"
)];
static SPEECHSPARK_FILES: &[BundledSkillFile] =
    &[asset_file!("SKILL.md", "skills/speechspark/SKILL.md")];
static TDD_FILES: &[BundledSkillFile] = &[
    asset_file!("SKILL.md", "skills/tdd/SKILL.md"),
    asset_file!("deep-modules.md", "skills/tdd/deep-modules.md"),
    asset_file!("interface-design.md", "skills/tdd/interface-design.md"),
    asset_file!("mocking.md", "skills/tdd/mocking.md"),
    asset_file!("refactoring.md", "skills/tdd/refactoring.md"),
    asset_file!("tests.md", "skills/tdd/tests.md"),
];

/// Display names for the two strategy anchor skills; other skills use frontmatter.
const BUNDLED_SKILLS: &[BundledSkillAsset] = &[
    BundledSkillAsset {
        slug: "feature-pipeline",
        files: FEATURE_PIPELINE_FILES,
    },
    BundledSkillAsset {
        slug: "surgical-change",
        files: SURGICAL_CHANGE_FILES,
    },
    BundledSkillAsset {
        slug: "agent-notify",
        files: AGENT_NOTIFY_FILES,
    },
    BundledSkillAsset {
        slug: "caveman",
        files: CAVEMAN_FILES,
    },
    BundledSkillAsset {
        slug: "cline-one",
        files: CLINE_ONE_FILES,
    },
    BundledSkillAsset {
        slug: "drift",
        files: DRIFT_FILES,
    },
    BundledSkillAsset {
        slug: "execute-pack",
        files: EXECUTE_PACK_FILES,
    },
    BundledSkillAsset {
        slug: "feature-pipeline-review",
        files: FEATURE_PIPELINE_REVIEW_FILES,
    },
    BundledSkillAsset {
        slug: "grill-with-docs",
        files: GRILL_WITH_DOCS_FILES,
    },
    BundledSkillAsset {
        slug: "handoff",
        files: HANDOFF_FILES,
    },
    BundledSkillAsset {
        slug: "opensrc",
        files: OPENSRC_FILES,
    },
    BundledSkillAsset {
        slug: "plain-english-first",
        files: PLAIN_ENGLISH_FILES,
    },
    BundledSkillAsset {
        slug: "say",
        files: SAY_FILES,
    },
    BundledSkillAsset {
        slug: "situation-awareness",
        files: SITUATION_AWARENESS_FILES,
    },
    BundledSkillAsset {
        slug: "speechspark",
        files: SPEECHSPARK_FILES,
    },
    BundledSkillAsset {
        slug: "tdd",
        files: TDD_FILES,
    },
];

/// Every bundled built-in skill in display order.
pub fn bundled_skill_assets() -> &'static [BundledSkillAsset] {
    BUNDLED_SKILLS
}

/// Resolves one bundled skill asset by slug.
pub fn bundled_skill_asset(slug: &str) -> Option<&'static BundledSkillAsset> {
    BUNDLED_SKILLS.iter().find(|asset| asset.slug == slug)
}

/// Reads one exact bundled skill file by slug and relative path.
pub fn bundled_skill_file(slug: &str, path: &str) -> Option<&'static [u8]> {
    bundled_skill_asset(slug)?
        .files
        .iter()
        .find(|file| file.path == path)
        .map(|file| file.bytes)
}

/// True when `slug` names a code-owned bundled local skill.
pub fn is_bundled_skill_slug(slug: &str) -> bool {
    bundled_skill_asset(slug).is_some()
}

/// Parses one bundled `SKILL.md` into a read-only skill record.
pub fn bundled_skill_record(slug: &str) -> Option<SkillRecord> {
    let bytes = bundled_skill_file(slug, "SKILL.md")?;
    let text = std::str::from_utf8(bytes).ok()?;
    let (frontmatter_name, description, body) = split_skill_markdown(text);
    let name = match slug {
        "feature-pipeline" => "Feature Pipeline".to_owned(),
        "surgical-change" => "Surgical Change".to_owned(),
        _ if !frontmatter_name.trim().is_empty() => frontmatter_name.trim().to_owned(),
        _ => slug.to_owned(),
    };
    Some(SkillRecord {
        id: slug.to_owned(),
        name,
        description: description.trim().to_owned(),
        instructions: body.to_owned(),
        builtin: true,
        archived: false,
        created_at: String::new(),
        updated_at: String::new(),
    })
}

/// Every bundled local skill as a read-only record in display order.
pub fn bundled_skill_records() -> Vec<SkillRecord> {
    BUNDLED_SKILLS
        .iter()
        .filter_map(|asset| bundled_skill_record(asset.slug))
        .collect()
}

/// Splits YAML frontmatter from the Markdown body, preserving body bytes.
fn split_skill_markdown(text: &str) -> (String, String, &str) {
    let normalized = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return (String::new(), String::new(), normalized);
    };
    let mut name = String::new();
    let mut description = String::new();
    let mut consumed = 0usize;
    let mut closed = false;
    for line in rest.split_inclusive('\n') {
        consumed += line.len();
        let trimmed = line.trim_end_matches('\n').trim_end_matches('\r');
        if trimmed == "---" {
            closed = true;
            break;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let value = serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_owned());
        match key.trim().to_ascii_lowercase().as_str() {
            "name" => name = value.trim().to_owned(),
            "description" => description = value.trim().to_owned(),
            _ => {}
        }
    }
    if !closed {
        return (String::new(), String::new(), normalized);
    }
    let body = rest.get(consumed..).unwrap_or("");
    let body = body.strip_prefix('\n').unwrap_or(body);
    (name, description, body)
}
