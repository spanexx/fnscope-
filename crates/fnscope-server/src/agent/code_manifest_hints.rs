//! Compact return-shape hints for the Code Mode signature index.
//!
//! Kept apart from the renderer so the manifest module stays under its
//! modularity ceiling; each hint mirrors the handler's `ToolResult::done` data.

/// Compact return-shape hints for tools whose handlers wrap their payload.
/// Only workflow-critical read/list/result shapes are annotated.
pub(super) fn return_hint(name: &str) -> Option<&'static str> {
    match name {
        "blueprint.listSchemas" => Some("->{schemas:Schema[]}"),
        "blueprint.listDrafts" => Some("->{drafts:Draft[]}"),
        "blueprint.getSchema" => Some("->{schemaId,schema:Schema}"),
        "blueprint.getDraft" => Some("->{fnId,draft:Draft}"),
        "blueprint.upsertSchema" => Some("->{schemaId,name,status,fieldCount,relationCount}"),
        "blueprint.upsertDraft" => Some("->{fnId,name,status,stepCount,edgeCount}"),
        // `blueprint.upsertEdge` is the same handler; the wireEdge hint covers it.
        "blueprint.wireEdge" => Some("->{fnId,name,edgeId,targetKind,targetId,kind}"),
        "workspace.generateCode" => {
            Some("->{dryRun,files,created,updated,blocked} dryRun defaults true; false writes")
        }
        "workspace.read_file" => Some("->{path,text,truncated}"),
        "workspace.list_dir" => Some("->{entries:str[]}"),
        "workspace.checkBlueprint" => Some("->{findings:Finding[],checked}"),
        "workspace.inspectBlueprint" => Some("->{issues,checked}"),
        "plan.upsert" => Some("->{planId,title,patchCount}"),
        "tools.discover" => Some("->{tools,missing}"),
        _ => None,
    }
}
