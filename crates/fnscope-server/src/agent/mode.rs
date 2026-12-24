//! Canonical turn mode and access-level normalization.
//!
//! Request validation happens at each HTTP boundary, but internal callers
//! (tests, OpenCode config, the watcher later) may spell a value differently.
//! Every policy comparison goes through these helpers so `" PLAN "` cannot
//! become a different permission decision from `"plan"`.

/// True when `mode` selects the read-only plan policy.
pub(crate) fn is_plan_mode(mode: &str) -> bool {
    mode.trim().eq_ignore_ascii_case("plan")
}

/// Canonical stored mode: `plan` or `build`.
pub(crate) fn normalize_mode(mode: &str) -> String {
    if is_plan_mode(mode) {
        "plan".to_owned()
    } else {
        "build".to_owned()
    }
}

/// True when `access` selects the approval-asking limited policy.
pub(crate) fn is_limited_access(access: &str) -> bool {
    access.trim().eq_ignore_ascii_case("limited")
}

/// Canonical stored access: `limited` or `full`.
pub(crate) fn normalize_access(access: &str) -> String {
    if is_limited_access(access) {
        "limited".to_owned()
    } else {
        "full".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_and_access_compare_case_and_whitespace_insensitively() {
        assert!(is_plan_mode("plan"));
        assert!(is_plan_mode("  PLAN\t"));
        assert!(!is_plan_mode("build"));
        assert_eq!(normalize_mode(" PLAN "), "plan");
        assert_eq!(normalize_mode("anything"), "build");

        assert!(is_limited_access("limited"));
        assert!(is_limited_access(" Limited\n"));
        assert!(!is_limited_access("full"));
        assert_eq!(normalize_access(" LIMITED "), "limited");
        assert_eq!(normalize_access("anything"), "full");
    }
}
