//! Deterministic goal areas, quote validation and plan progress helpers.

use super::{GoalRecord, PlanRecord};
use serde::{Deserialize, Deserializer, Serialize};

/// One deterministic area extracted from the approved goal text.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalArea {
    /// Stable content-hash id (`goal_area_<hex>`).
    #[serde(default)]
    pub id: String,
    /// Short human label derived from the quote.
    #[serde(default)]
    pub title: String,
    /// Exact quote from the approved goal.
    #[serde(default)]
    pub quote: String,
}

/// One quoted reference from a plan patch back to the approved goal.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GoalRef {
    /// Verbatim goal quote (whitespace-normalized for comparison).
    #[serde(default)]
    pub quote: String,
    /// Optional deterministic area id the quote belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_id: Option<String>,
}

impl<'de> Deserialize<'de> for GoalRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Input {
            Text(String),
            Object {
                #[serde(default)]
                quote: String,
                #[serde(default, rename = "areaId")]
                area_id: Option<String>,
            },
        }
        Ok(match Input::deserialize(deserializer)? {
            Input::Text(quote) => GoalRef {
                quote,
                area_id: None,
            },
            Input::Object { quote, area_id } => GoalRef { quote, area_id },
        })
    }
}

/// Collapses whitespace and lowercases text so goal quotes compare reliably.
pub fn normalize_goal_quote(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Stable short content hash for a deterministic goal area id.
fn area_hash(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Strips Markdown list/numbering/heading markers from one goal line.
fn strip_goal_marker(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let list = ["- ", "* ", "+ "]
        .iter()
        .find_map(|marker| trimmed.strip_prefix(marker));
    if let Some(rest) = list {
        let rest = rest.trim();
        return (!rest.is_empty()).then(|| rest.to_owned());
    }
    let digit_count = trimmed.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digit_count > 0 {
        let rest = &trimmed[digit_count..];
        if let Some(rest) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            let rest = rest.trim();
            return (!rest.is_empty()).then(|| rest.to_owned());
        }
    }
    None
}

/// Extracts a heading's text after its `#` markers.
fn strip_heading(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with('#') {
        return None;
    }
    let rest = trimmed.trim_start_matches('#').trim();
    (!rest.is_empty()).then(|| rest.to_owned())
}

/// Deterministically splits the approved goal into identifiable areas.
///
/// List/numbered items win when present, then headings, then blank-line paragraphs;
/// every constraint joins the list and a title-only goal yields one fallback area.
pub fn goal_areas(goal: &GoalRecord) -> Vec<GoalArea> {
    let mut quotes: Vec<String> = Vec::new();
    let intent_lines: Vec<&str> = goal.intent.lines().collect();
    let list_items: Vec<String> = intent_lines
        .iter()
        .filter_map(|line| strip_goal_marker(line))
        .collect();
    if !list_items.is_empty() {
        quotes.extend(list_items);
    } else {
        let headings: Vec<String> = intent_lines
            .iter()
            .filter_map(|line| strip_heading(line))
            .collect();
        if !headings.is_empty() {
            quotes.extend(headings);
        } else {
            for paragraph in goal.intent.split("\n\n") {
                let collapsed = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
                if collapsed.chars().count() >= 3 {
                    quotes.push(collapsed);
                }
            }
        }
    }
    for constraint in &goal.constraints {
        let collapsed = constraint.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            quotes.push(collapsed);
        }
    }
    if quotes.is_empty() {
        let fallback = goal.title.trim();
        if !fallback.is_empty() {
            quotes.push(fallback.to_owned());
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut areas = Vec::new();
    for quote in quotes {
        let normalized = normalize_goal_quote(&quote);
        if normalized.is_empty() || !seen.insert(normalized.clone()) {
            continue;
        }
        let title: String = quote.chars().take(80).collect();
        areas.push(GoalArea {
            id: format!(
                "goal_area_{:012x}",
                area_hash(&normalized) & 0xffff_ffff_ffff
            ),
            title,
            quote,
        });
    }
    areas
}

/// Validates one `goalRef` against the approved goal and returns a readable error.
pub fn goal_ref_error(goal: &GoalRecord, reference: &GoalRef) -> Option<String> {
    let quote = normalize_goal_quote(&reference.quote);
    if quote.is_empty() {
        return Some("goalRef quote is required".to_owned());
    }
    let intent = normalize_goal_quote(&goal.intent);
    let constraints = goal
        .constraints
        .iter()
        .map(|item| normalize_goal_quote(item))
        .collect::<Vec<_>>();
    if !intent.contains(&quote) && !constraints.iter().any(|item| item.contains(&quote)) {
        return Some(format!(
            "goalRef quote does not appear in approved goal revision {}: {}",
            goal.revision,
            reference.quote.trim()
        ));
    }
    if let Some(area_id) = reference
        .area_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    {
        let areas = goal_areas(goal);
        let Some(area) = areas.iter().find(|area| area.id == area_id.trim()) else {
            return Some(format!("goalRef references unknown goal area: {area_id}"));
        };
        if !normalize_goal_quote(&area.quote).contains(&quote) {
            return Some(format!(
                "goalRef quote does not belong to goal area {area_id}: {}",
                reference.quote.trim()
            ));
        }
    }
    None
}

/// True when a quoted reference covers one deterministic goal area.
pub fn goal_area_covered(area: &GoalArea, references: &[GoalRef]) -> bool {
    let area_norm = normalize_goal_quote(&area.quote);
    references.iter().any(|reference| {
        let quote = normalize_goal_quote(&reference.quote);
        !quote.is_empty() && area_norm.contains(&quote)
    })
}

/// Deterministic plan progress and goal coverage shown by UI and watchers.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanProgress {
    /// Done patches.
    pub done_patches: usize,
    /// Total patches.
    pub total_patches: usize,
    /// Done patches percentage (0-100).
    pub patch_percent: usize,
    /// Goal areas covered by at least one patch quote.
    pub covered_areas: usize,
    /// Total deterministic goal areas.
    pub total_areas: usize,
    /// Covered goal areas percentage (0-100).
    pub coverage_percent: usize,
}

/// Computes patch completion and goal coverage for one plan and goal.
pub fn plan_progress(goal: &GoalRecord, plan: &PlanRecord) -> PlanProgress {
    let total_patches = plan.patches.len();
    let done_patches = plan
        .patches
        .iter()
        .filter(|patch| patch.status == "done")
        .count();
    let areas = goal_areas(goal);
    let covered_areas = areas
        .iter()
        .filter(|area| {
            plan.patches
                .iter()
                .any(|patch| goal_area_covered(area, &patch.goal_refs))
        })
        .count();
    let percent = |part: usize, total: usize| {
        if total == 0 {
            0
        } else {
            (part * 100) / total
        }
    };
    PlanProgress {
        done_patches,
        total_patches,
        patch_percent: percent(done_patches, total_patches),
        covered_areas,
        total_areas: areas.len(),
        coverage_percent: percent(covered_areas, areas.len()),
    }
}
