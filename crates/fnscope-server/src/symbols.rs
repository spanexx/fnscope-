//! Workspace-wide symbol linking, shared by the scan and refresh routes.
//!
//! Each scan only knows its own root, so the breadcrumb index is rebuilt from
//! every registered root after every scan.

use fnscope_model::BreadcrumbInput;
use fnscope_store::Store;
use std::path::{Path, PathBuf};

/// One registered root and the scope id the UI uses for it.
pub type RootScope = (String, PathBuf);

/// Rebuilds `symbol_breadcrumbs` for every registered root.
pub fn relink_roots(roots: &[RootScope], store: &Store) -> anyhow::Result<usize> {
    let mut inputs = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (scope_id, root) in roots {
        let key = root.to_string_lossy().replace('\\', "/");
        if !seen.insert(key.clone()) {
            continue;
        }
        let Some(graph) = store.load_graph(Path::new(root))? else {
            continue;
        };
        inputs.push(BreadcrumbInput {
            scope_id: scope_id.clone(),
            root: key,
            graph,
        });
    }
    let rows = fnscope_core::link_breadcrumbs(&inputs);
    store.replace_symbol_breadcrumbs(&rows)?;
    Ok(rows.len())
}

/// Maps every stored project to the same scope id the workspace registry uses.
pub fn roots_from_store(store: &Store) -> anyhow::Result<Vec<RootScope>> {
    Ok(store
        .list_projects()?
        .into_iter()
        .map(|project| {
            (
                crate::workspace::scope_id_for_root(&project.root),
                PathBuf::from(&project.root),
            )
        })
        .collect())
}
