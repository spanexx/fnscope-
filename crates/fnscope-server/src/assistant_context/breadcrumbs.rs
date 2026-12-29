//! Cross-scope breadcrumb section for the selected function.

use std::sync::Arc;

use fnscope_model::SymbolTrace;
use fnscope_store::Store;

/// Cross-scope breadcrumbs for the selected function, skipping caller rows
/// already listed in the function's Callers block.
pub(super) fn breadcrumbs_section(
    store: &Arc<Store>,
    name: &str,
    selected_callers: &[(String, String)],
) -> Option<(String, Option<String>)> {
    let rows = store.symbol_breadcrumbs(name, None).ok()?;
    let trace = SymbolTrace::from_rows(name, rows);
    if !(trace.external > 0 || trace.indirect > 0 || !trace.exports.is_empty() || trace.untrusted) {
        return None;
    }
    let mut body = format!("Cross-scope breadcrumbs for `{name}`:\n");
    let mut lines = 0usize;
    for export in &trace.exports {
        body.push_str(&format!(
            "- export via {} ({})\n",
            export.caller_file.as_deref().unwrap_or(&export.def_file),
            export.detail.as_deref().unwrap_or("exported")
        ));
        lines += 1;
    }
    let mut skipped = 0usize;
    for caller in &trace.callers {
        let file = caller.caller_file.as_deref().unwrap_or("?");
        let line = caller.caller_line.unwrap_or(0);
        let caller_name = caller.caller_name.as_deref().unwrap_or("external");
        let site = format!("{file}:{line}");
        if selected_callers
            .iter()
            .any(|(call_site, known)| call_site == &site && known == caller_name)
        {
            skipped += 1;
            continue;
        }
        let boundary = caller
            .boundary_kind
            .as_deref()
            .map(|kind| format!(" [untrusted {kind}]"))
            .unwrap_or_default();
        let kind = if caller.kind == "caller" {
            "caller"
        } else {
            caller.kind.as_str()
        };
        body.push_str(&format!(
            "- {kind} {file}:{line} {caller_name} — {}{boundary}\n",
            caller.preview.as_deref().unwrap_or("")
        ));
        lines += 1;
    }
    let note = (skipped > 0)
        .then(|| format!("breadcrumb callers ({skipped} already listed in the function callers)"));
    if lines == 0 {
        return note.map(|note| (String::new(), Some(note)));
    }
    Some((body, note))
}
