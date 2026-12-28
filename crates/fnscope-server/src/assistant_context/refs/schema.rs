//! Schema context block: fields, linked type and touching drafts.

use fnscope_model::{type_name_key, DraftFnRecord, SchemaRecord};
use fnscope_store::Store;
use std::path::Path;

pub(super) fn schema_block(store: &Store, root: &Path, schema: &SchemaRecord) -> String {
    let mut out = format!(
        "Context target: schema \"{}\" (id {})\n",
        schema.name, schema.id
    );
    if let Some(description) = &schema.description {
        if !description.trim().is_empty() {
            out.push_str(&format!("Description: {}\n", description.trim()));
        }
    }
    if schema.fields.is_empty() {
        out.push_str("Fields: none\n");
    } else {
        out.push_str("Fields:\n");
        for field in &schema.fields {
            out.push_str(&format!(
                "- {}: {} ({})\n",
                field.name,
                field.field_type,
                if field.required {
                    "required"
                } else {
                    "optional"
                }
            ));
        }
    }
    if let Ok(types) = store.list_types(root) {
        let schema_key = type_name_key(&schema.name);
        if let Some(linked) = types
            .iter()
            .find(|entry| type_name_key(&entry.name) == schema_key)
        {
            out.push_str(&format!(
                "Matching type/model: \"{}\" (id {})\n",
                linked.name, linked.id
            ));
        }
    }
    if !schema.relations.is_empty() {
        out.push_str("Relations:\n");
        for relation in &schema.relations {
            out.push_str(&format!(
                "- {} -> {} ({})\n",
                relation.kind, relation.target_schema_id, relation.id
            ));
        }
    }
    if let Ok(drafts) = store.list_drafts(root) {
        let touching: Vec<&DraftFnRecord> = drafts
            .iter()
            .filter(|draft| {
                draft
                    .edges
                    .iter()
                    .any(|edge| edge.targets_schema() && edge.target_id == schema.id)
            })
            .collect();
        if !touching.is_empty() {
            out.push_str("Drafts touching it: ");
            out.push_str(
                &touching
                    .iter()
                    .map(|draft| format!("{} ({})", draft.name, draft.id))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            out.push('\n');
        }
    }
    out
}
