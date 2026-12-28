//! PHP operator classification shared by body and discovery analysis.

/// Whether a PHP binary operator yields a boolean rather than a numeric/string value.
pub(super) fn is_comparison_operator(operator: &str) -> bool {
    matches!(
        operator,
        "==" | "==="
            | "!="
            | "!=="
            | "<>"
            | "<"
            | ">"
            | "<="
            | ">="
            | "<=>"
            | "&&"
            | "||"
            | "and"
            | "or"
            | "xor"
            | "instanceof"
    )
}
