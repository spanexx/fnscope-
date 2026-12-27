//! Tool-name resolution shared by discovery, MCP dispatch and the OpenCode labels.
//!
//! Hosts spell the same tool several ways (`blueprint.upsertSchema`,
//! `fnscope_blueprint_upsertSchema`, `blueprint_upsertSchema`); one resolver keeps
//! every entry point agreeing on the canonical catalog name.

/// Resolves a canonical, MCP-prefixed or underscore tool name against known names.
///
/// Exact names win; `fnscope_` is stripped; a missing dot is recovered by replacing
/// the first underscore; finally an unambiguous case-insensitive suffix match is
/// accepted. Ambiguous input returns `None` rather than guessing a namespace.
pub fn resolve_tool_name(raw: &str, known: &[String]) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(name) = known.iter().find(|name| name.as_str() == trimmed) {
        return Some(name.clone());
    }
    let candidate = trimmed.strip_prefix("fnscope_").unwrap_or(trimmed);
    if let Some(name) = known.iter().find(|name| name.as_str() == candidate) {
        return Some(name.clone());
    }
    if !candidate.contains('.') {
        if let Some((namespace, tail)) = candidate.split_once('_') {
            let dotted = format!("{namespace}.{tail}");
            if let Some(name) = known.iter().find(|name| name.as_str() == dotted.as_str()) {
                return Some(name.clone());
            }
        }
    }
    let segment = last_segment(candidate);
    let mut suffix_matches: Vec<&String> = known
        .iter()
        .filter(|name| {
            name.as_str()
                .rsplit('.')
                .next()
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(segment))
        })
        .collect();
    suffix_matches.sort();
    suffix_matches.dedup();
    if suffix_matches.len() == 1 {
        return Some((*suffix_matches[0]).clone());
    }
    if suffix_matches.len() > 1 {
        return None;
    }
    // Last resort: a unique case-insensitive match of the whole candidate.
    let mut whole: Vec<&String> = known
        .iter()
        .filter(|name| name.as_str().eq_ignore_ascii_case(candidate))
        .collect();
    whole.sort();
    whole.dedup();
    if whole.len() == 1 {
        Some((*whole[0]).clone())
    } else {
        None
    }
}

/// Converts a canonical tool name into a provider-safe OpenAI function name.
///
/// Strict OpenAI-compatible providers only accept `[A-Za-z0-9_-]`, while the
/// canonical catalog uses dotted names (`code.run`, `workspace.read_file`).
/// Mapping every other character to `_` keeps the wire valid; callers resolve
/// returned names back with [`resolve_tool_name`].
pub fn wire_tool_name(name: &str) -> String {
    name.trim()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

/// Text after the final namespace separator, whether dotted or underscored.
fn last_segment(value: &str) -> &str {
    value
        .rsplit(|character| character == '.' || character == '_')
        .next()
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn exact_names_win() {
        let known = known(&["blueprint.upsertSchema", "blueprint.upsertDraft"]);
        assert_eq!(
            resolve_tool_name("blueprint.upsertSchema", &known).as_deref(),
            Some("blueprint.upsertSchema")
        );
    }

    #[test]
    fn mcp_prefix_and_underscore_spellings_resolve() {
        let known = known(&["blueprint.upsertSchema", "blueprint.upsertDraft"]);
        assert_eq!(
            resolve_tool_name("fnscope_blueprint_upsertSchema", &known).as_deref(),
            Some("blueprint.upsertSchema")
        );
        assert_eq!(
            resolve_tool_name("blueprint_upsertSchema", &known).as_deref(),
            Some("blueprint.upsertSchema")
        );
    }

    #[test]
    fn unambiguous_suffixes_resolve() {
        let known = known(&["blueprint.upsertSchema", "blueprint.upsertDraft"]);
        assert_eq!(
            resolve_tool_name("fnscope_upsertDraft", &known).as_deref(),
            Some("blueprint.upsertDraft")
        );
        assert_eq!(
            resolve_tool_name("upsertSchema", &known).as_deref(),
            Some("blueprint.upsertSchema")
        );
    }

    #[test]
    fn ambiguous_and_unknown_names_return_none() {
        let known = known(&["blueprint.get", "workspace.get"]);
        assert_eq!(resolve_tool_name("get", &known), None);
        assert_eq!(resolve_tool_name("no.such.tool", &known), None);
        assert_eq!(resolve_tool_name("   ", &known), None);
    }

    #[test]
    fn wire_tool_names_are_provider_safe_and_resolve_back() {
        let known = known(&["code.run", "workspace.read_file", "blueprint.upsertSchema"]);
        for name in ["code.run", "workspace.read_file", "blueprint.upsertSchema"] {
            let wire = wire_tool_name(name);
            assert!(
                wire.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{wire} is not provider-safe"
            );
            assert_eq!(resolve_tool_name(&wire, &known).as_deref(), Some(name));
        }
        assert_eq!(wire_tool_name("code.run"), "code_run");
        assert_eq!(wire_tool_name("workspace.read_file"), "workspace_read_file");
        assert_eq!(wire_tool_name("code-run"), "code-run");
    }
}
